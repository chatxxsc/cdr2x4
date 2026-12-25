//! cdr2x4: 高版本 CorelDRAW .cdr -> X4(1400) 降级转换
//!
//! Rust 移植自 Python 原型（src_python/），对外只暴露一个纯函数：
//!     convert_cdr(src_bytes) -> Result<out_bytes, err>
//! 同一套代码同时编出：
//!   - 本地 CLI（src/main.rs, bin `cdr2x4`）
//!   - wasm 网页入口（src/wasm.rs 的 C ABI，手写 JS 胶水即可用）
//!
//! 进度：所有阶段通过 [`progress::report`] 上报 (stage, 总进度千分比)；
//! wasm 下经 import `env.cdr_progress(stage, permille)` 回调 JS（见 cdr2x4.js）。
pub mod doc;
pub mod loda;
pub mod meta;
pub mod png;
pub mod progress;
pub mod svg;
pub mod tree;
pub mod txsm;
pub mod wasm;
pub mod ziprw;

use progress::{Phase, ST_PACK, ST_READ_ZIP, ST_RESOLVE, ST_SVG, ST_TREE, ST_WRITE_DOC, ST_WRITE_ZIP};

pub const MIMETYPE_X4: &[u8] = b"application/x-vnd.corel.draw.document+zip";

/// 整体进度区间（千分比 0..=1000）。
/// 说明：SVG 导出（convert_to_svg）在重建 doc 流后跳过「压缩打包 / 写 ZIP」，
/// 直接把剩余区间给 SVG 阶段，所以它的 JS 侧阶段标签会从 1..4 直接跳到 7。
const R_READ: (u32, u32) = (0, 100);
const R_TREE: (u32, u32) = (100, 112);
const R_RESOLVE: (u32, u32) = (112, 380);
const R_WRITE: (u32, u32) = (380, 420);
const R_PACK: (u32, u32) = (420, 900);
const R_ZIP: (u32, u32) = (900, 1000);
const R_SVG_FULL: (u32, u32) = (100, 1000); // X4 原生：读完直接出 SVG
const R_SVG_TAIL: (u32, u32) = (420, 1000); // 高版本：重建完 doc 流后出 SVG

fn doc_phases(tree: (u32, u32), resolve: (u32, u32), write: (u32, u32), pack: (u32, u32)) -> doc::Phases {
    doc::Phases {
        tree: Phase::new(ST_TREE, tree.0, tree.1),
        resolve: Phase::new(ST_RESOLVE, resolve.0, resolve.1),
        write: Phase::new(ST_WRITE_DOC, write.0, write.1),
        pack: Phase::new(ST_PACK, pack.0, pack.1),
    }
}

// ---------------------------------------------------------------- X4 原生（已是 X4 的 .cdr）支持
//
// X4 原生（或本工具重建出来）的 .cdr 是「无 content/root.dat」的 zip 布局：
//   content/riffData.cdr = RIFF CDRE，内含若干 CPng(zlib) blob，顺序为 [bmpt, aux, doc, table]。
// 高版本源（1600+）是 root.dat + data 池布局，走 doc::convert_doc / doc::convert_zip 重建。

/// 读 riffData.cdr：扫出所有 "CPng" 的 zlib 数据并解压，按出现顺序返回原始 blob 列表。
/// `ph`：按压缩流已消费字节 / riff 总长上报进度。
fn x4_blobs_from_riff(riff: &[u8], ph: &Phase) -> Vec<Vec<u8>> {
    use std::io::Read;
    let mut blobs: Vec<Vec<u8>> = Vec::new();
    let mut pos = 0usize;
    let mut chunk = [0u8; 1 << 16];
    while pos + 8 <= riff.len() {
        let idx = match riff[pos..].windows(4).position(|w| w == b"CPng") {
            Some(i) => pos + i,
            None => break,
        };
        let mut d = flate2::read::ZlibDecoder::new(&riff[idx + 8..]);
        let mut out: Vec<u8> = Vec::new();
        loop {
            match d.read(&mut chunk) {
                Ok(0) => break,
                Ok(n) => out.extend_from_slice(&chunk[..n]),
                Err(_) => break, // 读到 zlib 流结束即停（后面是别的 chunk）
            }
        }
        ph.at(idx + d.total_in() as usize, riff.len());
        if !out.is_empty() {
            blobs.push(out);
        }
        pos = idx + 4;
    }
    ph.done();
    blobs
}

/// 从 blob 列表里取 (doc 流, 大小表)：doc = 前 20B 内含 "doc " 的那个；table = 最后一个非 doc blob。
fn doc_table_from_blobs(blobs: &[Vec<u8>]) -> Option<(Vec<u8>, Vec<u8>)> {
    let di = blobs
        .iter()
        .position(|b| b.len() >= 20 && b[..20].windows(4).any(|w| w == b"doc "))?;
    let ti = blobs.iter().enumerate().rev().find(|(i, _)| *i != di)?.0;
    if blobs[ti].is_empty() || blobs[ti].len() % 4 != 0 {
        return None;
    }
    Some((blobs[di].clone(), blobs[ti].clone()))
}

/// riffData.cdr 的 vrsn：RIFF + size + form + "vrsn" + u32 size(=2) + u16 value（X4 = 1400）。
fn riff_version(riff: &[u8]) -> Option<u16> {
    if riff.len() >= 22 && &riff[12..16] == b"vrsn" && u32::from_le_bytes([riff[16], riff[17], riff[18], riff[19]]) == 2 {
        Some(u16::from_le_bytes([riff[20], riff[21]]))
    } else {
        None
    }
}

/// 输入：源 `.cdr` 文件全部字节；输出：可直接落盘的 X4 `.cdr` 文件全部字节。
pub fn convert_cdr(src: &[u8]) -> Result<Vec<u8>, String> {
    let z = ziprw::read_zip_indexed(src, &Phase::new(ST_READ_ZIP, R_READ.0, R_READ.1))?;
    // 已是 X4 原生（或本工具重建）的 .cdr：无 root.dat，riffData 里直接有 doc 流 → 原样输出
    if z.get("content/root.dat").is_none() {
        if let Some(riff) = z.get("content/riffData.cdr") {
            let svg_ph = Phase::new(ST_SVG, R_SVG_FULL.0, R_SVG_FULL.1);
            if let Some(ver) = riff_version(riff) {
                if ver == 1400 && doc_table_from_blobs(&x4_blobs_from_riff(riff, &svg_ph)).is_some() {
                    progress::report(ST_SVG, 1000);
                    return Ok(src.to_vec());
                }
                if ver != 1400 {
                    return Err(format!("文件为 CDR 版本 {}，不是 X4(1400)，无法处理", ver));
                }
            }
        }
    }
    let ph = doc_phases(R_TREE, R_RESOLVE, R_WRITE, R_PACK);
    let conv = doc::convert_zip(&z, &ph)?;

    let zip_ph = Phase::new(ST_WRITE_ZIP, R_ZIP.0, R_ZIP.1);
    zip_ph.at(0, 8);

    let mut entries: Vec<(String, Vec<u8>, u16)> = Vec::new();
    entries.push(("content/riffData.cdr".to_string(), conv.riff, 0));
    entries.push(("mimetype".to_string(), MIMETYPE_X4.to_vec(), 0));
    // 字体表 / 嵌入字体：原样拷贝，保持源顺序
    for (i, n) in z.names.iter().enumerate() {
        if n.starts_with("font/") || n.starts_with("embed/") {
            entries.push((n.clone(), z.data[i].clone(), 8));
        }
    }
    // 缩略图：previews/*.png -> metadata/thumbnails/*.bmp
    for (i, n) in z.names.iter().enumerate() {
        if let Some(rest) = n.strip_prefix("previews/") {
            if rest.to_ascii_lowercase().ends_with(".png") && !rest.contains('/') {
                let base = &n["previews/".len()..n.len() - 4];
                let bmp = png::png_to_bmp(&z.data[i])?;
                entries.push((format!("metadata/thumbnails/{}.bmp", base), bmp, 8));
            }
        }
    }
    let need = |name: &str| -> Result<&[u8], String> { z.get(name).ok_or_else(|| format!("源包缺少 {}", name)) };
    let textinfo = need("META-INF/textinfo.xml")?.to_vec();
    let metadata = need("META-INF/metadata.xml")?;
    let meta_str = std::str::from_utf8(metadata).map_err(|_| "metadata.xml 不是 UTF-8".to_string())?;
    let meta_out = meta::transform(meta_str).into_bytes();
    let links = need("META-INF/links.xml")?.to_vec();
    let container = need("META-INF/container.xml")?.to_vec();

    entries.push(("metadata/textinfo.xml".to_string(), textinfo, 8));
    entries.push(("metadata/metadata.xml".to_string(), meta_out, 8));
    entries.push(("links.xml".to_string(), links, 8));
    entries.push(("metadata/container.xml".to_string(), container, 8));

    ziprw::write_zip(&entries, None, &zip_ph)
}

/// 输入：源 `.cdr` 文件全部字节；输出：只含曲线对象（路径）的 SVG 文本（UTF-8）。
/// 两种输入都支持：
///   - 高版本源（1600+，content/root.dat 布局）：convert_doc 重建出 doc 流/大小表（跳过 zlib 打包与写包）→ build_svg；
///   - 已是 X4 的 .cdr（无 root.dat，riffData.cdr 里直接是 doc/table）：解 CPng blob → build_svg。
pub fn convert_to_svg(src: &[u8]) -> Result<String, String> {
    let z = ziprw::read_zip_indexed(src, &Phase::new(ST_READ_ZIP, R_READ.0, R_READ.1))?;
    if z.get("content/root.dat").is_some() {
        let ph = doc_phases(R_TREE, R_RESOLVE, R_WRITE, (R_WRITE.1, R_WRITE.1));
        let d = doc::convert_doc(&z, &ph)?;
        return Ok(svg::build_svg(&d.doc, &d.table, &Phase::new(ST_SVG, R_SVG_TAIL.0, R_SVG_TAIL.1)));
    }
    let span = R_SVG_FULL.1 - R_SVG_FULL.0;
    if let Some(riff) = z.get("content/riffData.cdr") {
        let blobs = x4_blobs_from_riff(riff, &Phase::new(ST_SVG, R_SVG_FULL.0, R_SVG_FULL.0 + span / 5));
        let sub = Phase::new(ST_SVG, R_SVG_FULL.0 + span / 5, R_SVG_FULL.1);
        if let Some((doc, table)) = doc_table_from_blobs(&blobs) {
            return Ok(svg::build_svg(&doc, &table, &sub));
        }
        return Err("riffData.cdr 里没找到 doc/table（不是可解析的 X4 文档流）".to_string());
    }
    Err("源包缺少 content/root.dat（也不是 X4 原生 .cdr）".to_string())
}