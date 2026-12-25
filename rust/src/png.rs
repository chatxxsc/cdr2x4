//! 缩略图 PNG -> 24 位 BGR 自底向上 BMP（移植自 x4_pack.py: png_decode / png_to_bmp）。
//! 只支持 8 位 RGB(ct=2)/RGBA(ct=6)/灰度(ct=0) 非隔行 PNG（与 Python 版一致）。
use flate2::read::ZlibDecoder;
use std::io::Read;

fn be_u32(b: &[u8], o: usize) -> u32 {
    u32::from_be_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]])
}

pub fn png_decode(d: &[u8]) -> Result<(usize, usize, usize, Vec<u8>), String> {
    if d.len() < 8 || &d[..8] != b"\x89PNG\r\n\x1a\n" {
        return Err("png: 签名不符".into());
    }
    let mut o = 8usize;
    let mut idat: Vec<u8> = Vec::new();
    let mut w = 0usize;
    let mut h = 0usize;
    let mut ct: i32 = -1;
    while o + 8 <= d.len() {
        let l = be_u32(d, o) as usize;
        let ty = &d[o + 4..o + 8];
        if o + 12 + l > d.len() {
            break;
        }
        let c = &d[o + 8..o + 8 + l];
        o += 12 + l;
        if ty == b"IHDR" {
            if l < 13 {
                return Err("png: IHDR 过短".into());
            }
            w = be_u32(c, 0) as usize;
            h = be_u32(c, 4) as usize;
            let bd = c[8];
            let cct = c[9];
            let il = c[12];
            if bd != 8 || il != 0 || !(cct == 0 || cct == 2 || cct == 6) {
                return Err(format!("png: 不支持的格式 bd={} ct={} il={}", bd, cct, il));
            }
            ct = cct as i32;
        } else if ty == b"IDAT" {
            idat.extend_from_slice(c);
        } else if ty == b"IEND" {
            break;
        }
    }
    if ct < 0 {
        return Err("png: 缺少 IHDR".into());
    }
    let bpp: usize = match ct {
        0 => 1,
        2 => 3,
        _ => 4,
    };
    let stride = w * bpp;
    let mut dec = ZlibDecoder::new(&idat[..]);
    let mut raw: Vec<u8> = Vec::with_capacity(h * (stride + 1));
    dec.read_to_end(&mut raw).map_err(|e| format!("png: IDAT 解压失败: {}", e))?;
    if raw.len() < h * (stride + 1) {
        return Err("png: 像素数据不足".into());
    }
    let mut out: Vec<u8> = Vec::with_capacity(h * stride);
    let mut prev: Vec<u8> = vec![0u8; stride];
    let mut p = 0usize;
    for _ in 0..h {
        let f = raw[p];
        p += 1;
        let mut line: Vec<u8> = raw[p..p + stride].to_vec();
        p += stride;
        match f {
            1 => {
                for i in bpp..stride {
                    line[i] = line[i].wrapping_add(line[i - bpp]);
                }
            }
            2 => {
                for i in 0..stride {
                    line[i] = line[i].wrapping_add(prev[i]);
                }
            }
            3 => {
                for i in 0..stride {
                    let a = if i >= bpp { line[i - bpp] as u16 } else { 0 };
                    line[i] = line[i].wrapping_add(((a + prev[i] as u16) >> 1) as u8);
                }
            }
            4 => {
                for i in 0..stride {
                    let a = if i >= bpp { line[i - bpp] as i32 } else { 0 };
                    let b = prev[i] as i32;
                    let c = if i >= bpp { prev[i - bpp] as i32 } else { 0 };
                    let pa = (b - c).abs();
                    let pb = (a - c).abs();
                    let pc = (a + b - 2 * c).abs();
                    let pr = if pa <= pb && pa <= pc { a } else if pb <= pc { b } else { c };
                    line[i] = line[i].wrapping_add(pr as u8);
                }
            }
            _ => {}
        }
        out.extend_from_slice(&line);
        prev = line;
    }
    Ok((w, h, bpp, out))
}

pub fn png_to_bmp(png_bytes: &[u8]) -> Result<Vec<u8>, String> {
    let (w, h, bpp, px) = png_decode(png_bytes)?;
    let row_bytes = ((w * 3) + 3) & !3;
    let mut pix: Vec<u8> = Vec::with_capacity(row_bytes * h);
    for y in (0..h).rev() {
        let base = y * w * bpp;
        let mut row: Vec<u8> = Vec::with_capacity(row_bytes);
        for x in 0..w {
            if bpp >= 3 {
                let i = base + x * bpp;
                row.push(px[i + 2]);
                row.push(px[i + 1]);
                row.push(px[i]);
            } else {
                let v = px[base + x];
                row.push(v);
                row.push(v);
                row.push(v);
            }
        }
        while row.len() < row_bytes {
            row.push(0);
        }
        pix.extend_from_slice(&row);
    }
    let mut hdr: Vec<u8> = Vec::with_capacity(54);
    hdr.extend_from_slice(b"BM");
    hdr.extend_from_slice(&((54 + pix.len()) as u32).to_le_bytes());
    hdr.extend_from_slice(&0u16.to_le_bytes());
    hdr.extend_from_slice(&0u16.to_le_bytes());
    hdr.extend_from_slice(&54u32.to_le_bytes());
    hdr.extend_from_slice(&40u32.to_le_bytes());
    hdr.extend_from_slice(&(w as i32).to_le_bytes());
    hdr.extend_from_slice(&(h as i32).to_le_bytes());
    hdr.extend_from_slice(&1u16.to_le_bytes());
    hdr.extend_from_slice(&24u16.to_le_bytes());
    hdr.extend_from_slice(&0u32.to_le_bytes());
    hdr.extend_from_slice(&(pix.len() as u32).to_le_bytes());
    hdr.extend_from_slice(&0i32.to_le_bytes());
    hdr.extend_from_slice(&0i32.to_le_bytes());
    hdr.extend_from_slice(&0u32.to_le_bytes());
    hdr.extend_from_slice(&0u32.to_le_bytes());
    hdr.extend_from_slice(&pix);
    Ok(hdr)
}