//! 高版本 CDR → X4(1400) 核心转换（移植自 cdr2x4.py + cdr_common.py）。
use crate::loda::loda_x4;
use crate::progress::Phase;
use crate::tree::{walk_tree, Node};
use crate::txsm::txsm_x4;
use crate::ziprw::ZipIn;
use flate2::write::ZlibEncoder;
use flate2::Compression;
use std::collections::HashMap;
use std::io::Write;

pub const TARGET_VER_BYTES: [u8; 2] = [0x78, 0x05]; // 0x0578 = 1400
pub const TARGET_CDR_FORM: [u8; 4] = *b"CDRE";

fn rd_u32(b: &[u8], o: usize) -> u32 {
    u32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]])
}
fn wr_u32(v: &mut Vec<u8>, x: u32) {
    v.extend_from_slice(&x.to_le_bytes());
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Leaf,
    List,
    ListStlt,
}

pub struct Rec {
    pub name: String,
    pub kind: Kind,
    pub payload: Vec<u8>,
    pub children: Vec<Rec>,
    pub seq: usize,
    pub span: usize,
}

pub struct Ctx {
    pub fonts: HashMap<String, [u8; 4]>,
}

// ---------------------------------------------------------------- bmpt
fn build_bmpt(bmpt_children: &[Node], bitmaps: &[u8]) -> Result<(Vec<u8>, Vec<u8>), String> {
    let total: usize = bmpt_children
        .iter()
        .map(|c| if c.payload.len() >= 16 { rd_u32(&c.payload, 4) as usize } else { 0 })
        .sum();
    let mut out: Vec<u8> = Vec::with_capacity(12 + total);
    out.extend_from_slice(b"LIST");
    out.extend_from_slice(&0u32.to_le_bytes());
    out.extend_from_slice(b"bmpt");
    let mut index: Vec<u32> = Vec::new();
    for (i, ch) in bmpt_children.iter().enumerate() {
        if ch.payload.len() < 16 {
            return Err("bmpt: 描述符长度不足".into());
        }
        let a = rd_u32(&ch.payload, 0);
        let b = rd_u32(&ch.payload, 4) as usize;
        let c = rd_u32(&ch.payload, 8) as usize;
        let d = rd_u32(&ch.payload, 12);
        let _ = (a, d);
        if c + b > bitmaps.len() {
            return Err(format!("bmpt: 位图数据越界 (c={} b={} len={})", c, b, bitmaps.len()));
        }
        let data = &bitmaps[c..c + b];
        out.extend_from_slice(b"bmp ");
        out.extend_from_slice(&((i + 1) as u32).to_le_bytes());
        out.extend_from_slice(data);
        index.push(b as u32);
    }
    let blob_len = (out.len() - 8) as u32;
    let mut aux: Vec<u8> = Vec::with_capacity(4 + 4 * index.len());
    aux.extend_from_slice(&blob_len.to_le_bytes());
    for n in &index {
        aux.extend_from_slice(&n.to_le_bytes());
    }
    Ok((out, aux))
}

// ---------------------------------------------------------------- target tree
pub fn build_target_tree(tree: &[Node]) -> Vec<Rec> {
    let mut out = Vec::new();
    for n in tree {
        if n.name == "fver" || n.name == "vrsn" || n.name == "LIST:bmpt" {
            continue;
        }
        if let Some(r) = conv_node(n) {
            out.push(r);
        }
    }
    out
}

fn conv_node(n: &Node) -> Option<Rec> {
    match &n.children {
        None => {
            if n.name == "spid" {
                return None;
            }
            let kind = if n.name == "stlt" { Kind::ListStlt } else { Kind::Leaf };
            Some(Rec { name: n.name.clone(), kind, payload: n.payload.clone(), children: Vec::new(), seq: 0, span: 0 })
        }
        Some(ch) => {
            let name: String = n.name.chars().skip(5).collect();
            let children = ch.iter().filter_map(conv_node).collect();
            Some(Rec { name, kind: Kind::List, payload: Vec::new(), children, seq: 0, span: 0 })
        }
    }
}

fn resolve(desc: &[u8], pools: &HashMap<u32, &[u8]>) -> Result<Vec<u8>, String> {
    if desc.len() < 16 {
        // 不足 16 字节按原样（Python unpack 会报错；这里宽松返回原样）
        return Ok(desc.to_vec());
    }
    let a = rd_u32(desc, 0);
    let b = rd_u32(desc, 4) as usize;
    let c32 = rd_u32(desc, 8);
    let c = c32 as usize;
    if a == 0xffff_ffff {
        return Ok(c32.to_le_bytes().to_vec());
    }
    if let Some(pool) = pools.get(&a) {
        if c + b > pool.len() {
            return Err(format!("resolve: 越界 A={} C={} B={} pool={}", a, c, b, pool.len()));
        }
        return Ok(pool[c..c + b].to_vec());
    }
    Err(format!("resolve: 未知池 A={}", a))
}

fn transform(name: &str, pay: &[u8], ctx: &Ctx) -> Result<Vec<u8>, String> {
    if name == "trfd" && pay.len() >= 32 {
        let mut b = pay.to_vec();
        b[24..28].copy_from_slice(&1300u32.to_le_bytes());
        b[28..32].copy_from_slice(&0u32.to_le_bytes());
        return Ok(b);
    }
    if name == "loda" {
        return Ok(loda_x4(pay));
    }
    if name == "txsm" {
        return txsm_x4(pay, &ctx.fonts);
    }
    Ok(pay.to_vec())
}

fn utf16_name(p: &[u8]) -> String {
    let mut u: Vec<u16> = Vec::new();
    let mut i = 18;
    while i + 1 < p.len() {
        let c = u16::from_le_bytes([p[i], p[i + 1]]);
        if c == 0 {
            break;
        }
        u.push(c);
        i += 2;
    }
    String::from_utf16_lossy(&u)
}

pub fn build_fontmap(roots: &[Rec], pools: &HashMap<u32, &[u8]>) -> HashMap<String, [u8; 4]> {
    let mut out: HashMap<String, [u8; 4]> = HashMap::new();
    let mut stack: Vec<&Rec> = roots.iter().collect();
    while let Some(r) = stack.pop() {
        for c in r.children.iter() {
            stack.push(c);
        }
        if r.name == "font" {
            if let Ok(p) = resolve(&r.payload, pools) {
                if p.len() > 20 {
                    let name = utf16_name(&p);
                    if !name.is_empty() && !out.contains_key(&name) {
                        out.insert(name, [p[0], p[1], p[2], p[3]]);
                    }
                }
            }
        }
    }
    out
}

fn assign_seq(r: &mut Rec, counter: &mut usize) {
    r.seq = *counter;
    *counter += 1;
    for c in r.children.iter_mut() {
        assign_seq(c, counter);
    }
}

// ---------------------------------------------------------------- resolve / measure / write
fn count_work(r: &Rec) -> usize {
    match r.kind {
        Kind::Leaf | Kind::ListStlt => 1,
        Kind::List => r.children.iter().map(count_work).sum(),
    }
}

fn resolve_all(
    r: &mut Rec,
    pools: &HashMap<u32, &[u8]>,
    ctx: &Ctx,
    ph: &Phase,
    done: &mut usize,
    total: usize,
) -> Result<(), String> {
    match r.kind {
        Kind::Leaf | Kind::ListStlt => {
            let raw = resolve(&r.payload, pools)?;
            r.payload = transform(&r.name, &raw, ctx)?;
            *done += 1;
            ph.at(*done, total);
        }
        Kind::List => {
            for c in r.children.iter_mut() {
                resolve_all(c, pools, ctx, ph, done, total)?;
            }
        }
    }
    Ok(())
}

fn measure(r: &mut Rec) -> usize {
    match r.kind {
        Kind::Leaf => r.span = 8 + r.payload.len() + (r.payload.len() & 1),
        Kind::ListStlt => r.span = 12 + r.payload.len() + (r.payload.len() & 1),
        Kind::List => {
            let sum: usize = r.children.iter_mut().map(measure).sum();
            r.span = 12 + sum;
        }
    }
    r.span
}

fn write_rec(r: &Rec, doc: &mut Vec<u8>, table: &mut Vec<u8>, ph: &Phase, done: &mut usize, total: usize) {
    match r.kind {
        Kind::Leaf | Kind::ListStlt => {
            if r.kind == Kind::Leaf {
                doc.extend_from_slice(r.name.as_bytes());
                doc.extend_from_slice(&(r.seq as u32).to_le_bytes());
                table.extend_from_slice(&(r.payload.len() as u32).to_le_bytes());
            } else {
                doc.extend_from_slice(b"LIST");
                doc.extend_from_slice(&(r.seq as u32).to_le_bytes());
                doc.extend_from_slice(r.name.as_bytes());
                table.extend_from_slice(&((r.payload.len() + 4) as u32).to_le_bytes());
            }
            doc.extend_from_slice(&r.payload);
            if r.payload.len() & 1 == 1 {
                doc.push(0);
            }
            *done += r.span;
            ph.at(*done, total);
        }
        Kind::List => {
            doc.extend_from_slice(b"LIST");
            doc.extend_from_slice(&(r.seq as u32).to_le_bytes());
            doc.extend_from_slice(r.name.as_bytes());
            table.extend_from_slice(&(4 + r.children.iter().map(|c| c.span).sum::<usize>() as u32).to_le_bytes());
            for c in r.children.iter() {
                write_rec(c, doc, table, ph, done, total);
            }
        }
    }
}

// ---------------------------------------------------------------- riff
fn cpng(raw: &[u8], ph: &Phase) -> Result<Vec<u8>, String> {
    let mut enc = ZlibEncoder::new(Vec::with_capacity(raw.len() / 8 + 64), Compression::new(6));
    const CHUNK: usize = 128 * 1024;
    let mut done = 0usize;
    if raw.is_empty() {
        ph.done();
    } else {
        for c in raw.chunks(CHUNK) {
            enc.write_all(c).map_err(|e| e.to_string())?;
            done += c.len();
            ph.at(done, raw.len());
        }
    }
    let c = enc.finish().map_err(|e| e.to_string())?;
    let mut out = Vec::with_capacity(8 + c.len());
    out.extend_from_slice(b"CPng");
    out.extend_from_slice(&[0x01, 0x00, 0x04, 0x00]);
    out.extend_from_slice(&c);
    Ok(out)
}

fn cmpr_container(raw1: &[u8], raw2: &[u8], ph: &Phase) -> Result<Vec<u8>, String> {
    let w1 = raw1.len().max(1) as f64;
    let w2 = raw2.len().max(1) as f64;
    let mid = ph.lo + ((ph.hi - ph.lo) as f64 * (w1 / (w1 + w2))) as u32;
    let c1 = cpng(raw1, &Phase::new(ph.stage, ph.lo, mid))?;
    let c2 = cpng(raw2, &Phase::new(ph.stage, mid, ph.hi))?;
    let inner_len = 16 + c1.len() + c2.len();
    let mut out = Vec::with_capacity(12 + inner_len);
    out.extend_from_slice(b"LIST");
    out.extend_from_slice(&((inner_len + 4) as u32).to_le_bytes());
    out.extend_from_slice(b"cmpr");
    out.extend_from_slice(&(c1.len() as u32).to_le_bytes());
    out.extend_from_slice(&(raw1.len() as u32).to_le_bytes());
    out.extend_from_slice(&(c2.len() as u32).to_le_bytes());
    out.extend_from_slice(&(raw2.len() as u32).to_le_bytes());
    out.extend_from_slice(&c1);
    out.extend_from_slice(&c2);
    Ok(out)
}

pub struct ConvertOut {
    pub riff: Vec<u8>,
    pub doc: Vec<u8>,
    pub table: Vec<u8>,
    pub aux: Vec<u8>,
}

/// 只做「源包 → X4 doc 流 + 大小表 + bmpt 原始 blob」（不压缩、不拼 riff、不写 zip）。
/// SVG 导出只需要 doc/table，走这里可跳过很贵的 zlib 打包与 zip 重写。
pub struct DocOut {
    pub doc: Vec<u8>,
    pub table: Vec<u8>,
    pub aux: Vec<u8>,
    pub bmpt_blob: Vec<u8>,
}

/// 各阶段进度区间（千分比，属于整次调用 0..=1000）
#[derive(Clone, Copy)]
pub struct Phases {
    pub tree: Phase,    // 阶段 2：walk/build_bmpt/目标树/字体表/seq
    pub resolve: Phase, // 阶段 3：resolve+transform 全部叶记录
    pub write: Phase,   // 阶段 4：measure + 写 doc/table
    pub pack: Phase,    // 阶段 5：zlib 压缩 bmpt + doc（仅 convert_zip）
}

pub fn convert_doc(z: &ZipIn, ph: &Phases) -> Result<DocOut, String> {
    let root = z.get("content/root.dat").ok_or_else(|| "源包缺少 content/root.dat".to_string())?;
    ph.tree.at(0, 3);
    let tree = walk_tree(root);
    let mut pools: HashMap<u32, &[u8]> = HashMap::new();
    pools.insert(1, z.get("content/data/data1.dat").unwrap_or(&[]));
    pools.insert(2, z.get("content/data/masterPage.dat").unwrap_or(&[]));
    pools.insert(3, z.get("content/data/page1.dat").unwrap_or(&[]));
    let bitmaps: &[u8] = z.get("content/data/Bitmaps.dat").unwrap_or(&[]);

    let mut bmpt_children: &[Node] = &[];
    for n in &tree {
        if n.name == "LIST:bmpt" {
            if let Some(ch) = &n.children {
                bmpt_children = ch.as_slice();
            }
        }
    }
    ph.tree.at(1, 3);
    let (bmpt_blob, aux) = build_bmpt(bmpt_children, bitmaps)?;
    ph.tree.at(2, 3);

    let mut roots = build_target_tree(&tree);
    let fonts = build_fontmap(&roots, &pools);
    let ctx = Ctx { fonts };

    // seq
    let mut counter = 0usize;
    for r in roots.iter_mut() {
        assign_seq(r, &mut counter);
    }
    ph.tree.done();

    // resolve + transform
    let work: usize = roots.iter().map(count_work).sum();
    let mut done = 0usize;
    for r in roots.iter_mut() {
        resolve_all(r, &pools, &ctx, &ph.resolve, &mut done, work)?;
    }
    ph.resolve.done();

    // measure
    for r in roots.iter_mut() {
        measure(r);
    }
    // write
    let total_doc: usize = roots.iter().map(|r| r.span).sum();
    let mut doc: Vec<u8> = Vec::with_capacity(total_doc);
    let mut table: Vec<u8> = Vec::with_capacity(total_doc / 2 + 16);
    ph.write.at(0, total_doc.max(1));
    let mut wdone = 0usize;
    for r in roots.iter() {
        write_rec(r, &mut doc, &mut table, &ph.write, &mut wdone, total_doc.max(1));
    }
    ph.write.done();

    Ok(DocOut { doc, table, aux, bmpt_blob })
}

pub fn convert_zip(z: &ZipIn, ph: &Phases) -> Result<ConvertOut, String> {
    let d = convert_doc(z, ph)?;
    let DocOut { doc, table, aux, bmpt_blob } = d;

    // riff
    // zlib 耗时 ≈ 与输入字节数成正比：按 bmpt blob 与 doc+table 的字节数把 pack 区间切成两段
    let w_bmpt = bmpt_blob.len().max(1) as f64;
    let w_doc = (doc.len() + table.len()).max(1) as f64;
    let mid = ph.pack.lo + ((ph.pack.hi - ph.pack.lo) as f64 * (w_bmpt / (w_bmpt + w_doc))) as u32;
    let c_bmpt = cmpr_container(&bmpt_blob, &aux, &Phase::new(ph.pack.stage, ph.pack.lo, mid))?;
    drop(bmpt_blob);
    let c_doc = cmpr_container(&doc, &table, &Phase::new(ph.pack.stage, mid, ph.pack.hi))?;
    ph.pack.done();
    let mut body: Vec<u8> = Vec::with_capacity(12 + 12 + c_bmpt.len() + 1 + c_doc.len() + 1);
    body.extend_from_slice(b"RIFF");
    body.extend_from_slice(&0u32.to_le_bytes());
    body.extend_from_slice(&TARGET_CDR_FORM);
    body.extend_from_slice(b"vrsn");
    body.extend_from_slice(&2u32.to_le_bytes());
    body.extend_from_slice(&TARGET_VER_BYTES);
    body.extend_from_slice(&c_bmpt);
    if c_bmpt.len() & 1 == 1 {
        body.push(0);
    }
    body.extend_from_slice(&c_doc);
    if c_doc.len() & 1 == 1 {
        body.push(0);
    }
    let riff_len = (body.len() - 8) as u32;
    body[4..8].copy_from_slice(&riff_len.to_le_bytes());

    Ok(ConvertOut { riff: body, doc, table, aux })
}