//! 最小 ZIP 读/写（CDR 包用到的部分）：
//!   - 读：走中央目录，支持 stored(0) / deflate(8)，不支持 ZIP64/加密。
//!   - 写：模仿转换器输出的写法（flag=0x0808，本地头 crc/大小为 0，数据后跟 16 字节数据描述符）。
use flate2::read::DeflateDecoder;
use flate2::write::DeflateEncoder;
use flate2::Compression;
use crate::progress::Phase;
use std::io::{Read, Write};

fn rd_u16(b: &[u8], o: usize) -> u16 {
    u16::from_le_bytes([b[o], b[o + 1]])
}
fn rd_u32(b: &[u8], o: usize) -> u32 {
    u32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]])
}

/// 读一个 zip（字节切片）→ [(name, data)]，按中央目录顺序。
/// `ph`：读取/解压阶段进度（按各条目声明的解压后大小加权，分块上报）。
pub fn read_zip(buf: &[u8], ph: &Phase) -> Result<Vec<(String, Vec<u8>)>, String> {
    if buf.len() < 22 {
        return Err("zip: 文件过小".into());
    }
    // 从尾部找 EOCD（PK\x05\x06）
    let min = buf.len().saturating_sub(65557);
    let mut eocd = None;
    let mut i = buf.len() - 22;
    loop {
        if &buf[i..i + 4] == b"PK\x05\x06" {
            eocd = Some(i);
            break;
        }
        if i == min {
            break;
        }
        i -= 1;
    }
    let e = eocd.ok_or_else(|| "zip: 找不到 EOCD".to_string())?;
    let total = rd_u16(buf, e + 10) as usize;
    let cd_off = rd_u32(buf, e + 16) as usize;

    // 先扫一遍中央目录：算总解压大小（进度权重）与每条目的头部信息
    struct Ent {
        name: String,
        method: u16,
        csize: usize,
        usize_: usize,
        dstart: usize,
    }
    let mut ents: Vec<Ent> = Vec::with_capacity(total);
    let mut p = cd_off;
    let mut total_out: usize = 0;
    for _ in 0..total {
        if p + 46 > buf.len() || &buf[p..p + 4] != b"PK\x01\x02" {
            return Err("zip: 中央目录损坏".into());
        }
        let method = rd_u16(buf, p + 10);
        let csize = rd_u32(buf, p + 20) as usize;
        let usize_ = rd_u32(buf, p + 24) as usize;
        let nlen = rd_u16(buf, p + 28) as usize;
        let elen = rd_u16(buf, p + 30) as usize;
        let clen = rd_u16(buf, p + 32) as usize;
        let loff = rd_u32(buf, p + 42) as usize;
        let name = String::from_utf8_lossy(&buf[p + 46..p + 46 + nlen]).into_owned();
        p += 46 + nlen + elen + clen;
        // 本地头
        if loff + 30 > buf.len() || &buf[loff..loff + 4] != b"PK\x03\x04" {
            return Err(format!("zip: 本地头损坏 {}", name));
        }
        let lnlen = rd_u16(buf, loff + 26) as usize;
        let lelen = rd_u16(buf, loff + 28) as usize;
        let dstart = loff + 30 + lnlen + lelen;
        if dstart + csize > buf.len() {
            return Err(format!("zip: 数据越界 {}", name));
        }
        total_out += usize_.max(1);
        ents.push(Ent { name, method, csize, usize_, dstart });
    }

    let mut out = Vec::with_capacity(total);
    let mut done_prev = 0usize;
    ph.at(0, total_out);
    for ent in &ents {
        let raw = &buf[ent.dstart..ent.dstart + ent.csize];
        let weight = ent.usize_.max(1);
        let data = match ent.method {
            0 => {
                // 大条目（如未压缩存放的 Bitmaps.dat）也要分块拷贝并上报，否则进度会长时间停在原地
                let mut v = Vec::with_capacity(ent.usize_);
                for c in raw.chunks(256 * 1024) {
                    v.extend_from_slice(c);
                    ph.at(done_prev + v.len().min(weight), total_out);
                }
                v
            }
            8 => {
                let mut dec = DeflateDecoder::new(raw);
                let mut v = Vec::with_capacity(ent.usize_);
                let mut chunk = [0u8; 1 << 16];
                // 每累计解压出 128KB 上报一次（read 的返回字节数不保证对齐，必须用阈值而不是取模）
                let mut next_tick: usize = 128 * 1024;
                loop {
                    let n = dec
                        .read(&mut chunk)
                        .map_err(|e| format!("zip: inflate 失败 {}: {}", ent.name, e))?;
                    if n == 0 {
                        break;
                    }
                    v.extend_from_slice(&chunk[..n]);
                    if v.len() >= next_tick {
                        ph.at(done_prev + v.len().min(weight), total_out);
                        next_tick = v.len().saturating_add(128 * 1024);
                    }
                }
                v
            }
            m => return Err(format!("zip: 不支持的压缩方法 {} ({})", m, ent.name)),
        };
        done_prev += weight;
        ph.at(done_prev, total_out);
        out.push((ent.name.clone(), data));
    }
    Ok(out)
}

pub struct ZipIn {
    pub names: Vec<String>,
    pub data: Vec<Vec<u8>>,
}

impl ZipIn {
    pub fn get(&self, name: &str) -> Option<&[u8]> {
        self.names.iter().position(|n| n == name).map(|i| self.data[i].as_slice())
    }
    pub fn has(&self, name: &str) -> bool {
        self.names.iter().any(|n| n == name)
    }
}

pub fn read_zip_indexed(buf: &[u8], ph: &Phase) -> Result<ZipIn, String> {
    let v = read_zip(buf, ph)?;
    let mut names = Vec::with_capacity(v.len());
    let mut data = Vec::with_capacity(v.len());
    for (n, d) in v {
        names.push(n);
        data.push(d);
    }
    Ok(ZipIn { names, data })
}

/// 分块 deflate：每 128KB 上报一次进度（`done` 为全局已处理字节）。
fn deflate_raw(data: &[u8], ph: &Phase, done: &mut usize, total: usize) -> Result<Vec<u8>, String> {
    let mut enc = DeflateEncoder::new(Vec::new(), Compression::new(6));
    const CHUNK: usize = 128 * 1024;
    for c in data.chunks(CHUNK) {
        enc.write_all(c).map_err(|e| e.to_string())?;
        *done += c.len();
        ph.at(*done, total);
    }
    enc.finish().map_err(|e| e.to_string())
}

fn dos_time(y: u32, mo: u32, d: u32, h: u32, mi: u32, s: u32) -> (u16, u16) {
    let t = ((h << 11) | (mi << 5) | (s / 2)) as u16;
    let dt = (((y - 1980) << 9) | (mo << 5) | d) as u16;
    (t, dt)
}

/// entries: (name, data, method)  method: 0=stored, 8=deflate
/// `ph`：写包阶段进度（按各条目未压缩数据大小加权，deflate 分块上报）。
pub fn write_zip(
    entries: &[(String, Vec<u8>, u16)],
    when: Option<(u32, u32, u32, u32, u32, u32)>,
    ph: &Phase,
) -> Result<Vec<u8>, String> {
    let w = when.unwrap_or_else(|| {
        // 当前本地时间（UTC+8 由系统时区给出；wasm 下 JS Date 会经 polyfill/默认 0 处理）
        #[cfg(not(target_arch = "wasm32"))]
        {
            use std::time::{SystemTime, UNIX_EPOCH};
            let secs = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0);
            let days = secs.div_euclid(86400);
            let rem = secs.rem_euclid(86400);
            let (y, mo, d) = civil_from_days(days);
            (y as u32, mo as u32, d as u32, (rem / 3600) as u32, ((rem % 3600) / 60) as u32, (rem % 60) as u32)
        }
        #[cfg(target_arch = "wasm32")]
        {
            (2026, 1, 1, 0, 0, 0)
        }
    });
    let (dtime, ddate) = dos_time(w.0, w.1, w.2, w.3, w.4, w.5);
    let mut body: Vec<u8> = Vec::new();
    let mut cd: Vec<u8> = Vec::new();
    let mut offsets: Vec<u32> = Vec::with_capacity(entries.len());
    let mut crcs: Vec<u32> = Vec::with_capacity(entries.len());
    let mut csize: Vec<u32> = Vec::with_capacity(entries.len());
    let total_w: usize = entries.iter().map(|e| e.1.len().max(1)).sum();
    let mut done = 0usize;
    ph.at(0, total_w);
    for (name, data, method) in entries {
        let nb = name.as_bytes();
        let crc = crc32fast::hash(data);
        let payload: Vec<u8> = if *method == 0 {
            done += data.len().max(1);
            ph.at(done, total_w);
            data.clone()
        } else {
            deflate_raw(data, ph, &mut done, total_w)?
        };
        let cs = payload.len() as u32;
        let ver: u16 = if *method == 8 { 20 } else { 0 };
        let off = body.len() as u32;
        body.extend_from_slice(b"PK\x03\x04");
        body.extend_from_slice(&ver.to_le_bytes());
        body.extend_from_slice(&0x0808u16.to_le_bytes());
        body.extend_from_slice(&method.to_le_bytes());
        body.extend_from_slice(&dtime.to_le_bytes());
        body.extend_from_slice(&ddate.to_le_bytes());
        body.extend_from_slice(&0u32.to_le_bytes());
        body.extend_from_slice(&0u32.to_le_bytes());
        body.extend_from_slice(&0u32.to_le_bytes());
        body.extend_from_slice(&(nb.len() as u16).to_le_bytes());
        body.extend_from_slice(&0u16.to_le_bytes());
        body.extend_from_slice(nb);
        body.extend_from_slice(&payload);
        body.extend_from_slice(b"PK\x07\x08");
        body.extend_from_slice(&crc.to_le_bytes());
        body.extend_from_slice(&cs.to_le_bytes());
        body.extend_from_slice(&0u32.to_le_bytes());
        offsets.push(off);
        crcs.push(crc);
        csize.push(cs);
    }
    for (i, (name, data, method)) in entries.iter().enumerate() {
        let nb = name.as_bytes();
        cd.extend_from_slice(b"PK\x01\x02");
        cd.extend_from_slice(&0u16.to_le_bytes()); // made by
        cd.extend_from_slice(&0u16.to_le_bytes()); // needed
        cd.extend_from_slice(&0x0808u16.to_le_bytes());
        cd.extend_from_slice(&method.to_le_bytes());
        cd.extend_from_slice(&dtime.to_le_bytes());
        cd.extend_from_slice(&ddate.to_le_bytes());
        cd.extend_from_slice(&crcs[i].to_le_bytes());
        cd.extend_from_slice(&csize[i].to_le_bytes());
        cd.extend_from_slice(&(data.len() as u32).to_le_bytes());
        cd.extend_from_slice(&(nb.len() as u16).to_le_bytes());
        cd.extend_from_slice(&0u16.to_le_bytes()); // extra
        cd.extend_from_slice(&0u16.to_le_bytes()); // comment
        cd.extend_from_slice(&0u16.to_le_bytes()); // disk
        cd.extend_from_slice(&0u16.to_le_bytes()); // int attrs
        cd.extend_from_slice(&0u32.to_le_bytes()); // ext attrs
        cd.extend_from_slice(&offsets[i].to_le_bytes());
        cd.extend_from_slice(nb);
    }
    let mut out = body;
    let cd_off = out.len() as u32;
    out.extend_from_slice(&cd);
    let cd_size = cd.len() as u32;
    out.extend_from_slice(b"PK\x05\x06");
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&(entries.len() as u16).to_le_bytes());
    out.extend_from_slice(&(entries.len() as u16).to_le_bytes());
    out.extend_from_slice(&cd_size.to_le_bytes());
    out.extend_from_slice(&cd_off.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    ph.done();
    Ok(out)
}

#[cfg(not(target_arch = "wasm32"))]
fn civil_from_days(z: i64) -> (i64, u32, u32) {
    // Howard Hinnant 的 civil_from_days
    let z = z + 719468;
    let era = if z >= 0 { z } else { z - 146096 } / 146097;
    let doe = (z - era * 146097) as i64;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    let y = if m <= 2 { y + 1 } else { y };
    (y, m, d)
}