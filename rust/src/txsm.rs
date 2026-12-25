//! txsm（文本样式表）新版 → X4(1400) 改写（移植自 txsm_x4.py）。
//! 规则说明见 txsm_x4.py 顶部注释 / 最小复刻_原型对拍结果.md。

use std::collections::HashMap;

const CHC: [u8; 6] = *b"C\x00H\x00C\x00";
const ENU: [u8; 6] = *b"E\x00N\x00U\x00";
#[allow(dead_code)]
const _UNUSED: [u8; 6] = ENU;

const JSON_OFF: usize = 119;
const BLOCK_TEMPLATE: [u8; 80] = [
    0x08, 0x00, 0xff, 0x08, 0x50, 0x0e, 0x86, 0x00, 0x40, 0x00, 0x00, 0x00, 0x0f, 0x13, 0x08, 0x00,
    0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
    0x01, 0, 0, 0,
    0, 0, 0, 0, 0, 0, 0xf0, 0x3f,
    0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
    0, 0, 0, 0, 0, 0, 0, 0,
    0, 0, 0, 0, 0, 0, 0xf0, 0x3f,
    0, 0, 0, 0, 0, 0, 0, 0,
];

fn rd_u32(b: &[u8], o: usize) -> u32 {
    u32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]])
}

struct Tail {
    off: usize,
}

fn tail_candidate(a: &[u8], p: usize) -> Option<Tail> {
    let n = a.len();
    if p + 4 > n {
        return None;
    }
    let cnt = rd_u32(a, p) as usize;
    if cnt > 4096 {
        return None;
    }
    let q0 = p + 4 + cnt.checked_mul(8)?;
    if q0 + 4 > n {
        return None;
    }
    let sl = rd_u32(a, q0) as usize;
    let q = q0 + 4;
    if sl > n - q {
        return None;
    }
    let end = q + sl;
    if n - end > 3 {
        return None;
    }
    if !a[end..].iter().all(|&x| x == 0) {
        return None;
    }
    Some(Tail { off: p })
}

fn find_tail(a: &[u8], start: usize) -> Option<Tail> {
    if a.len() < 12 {
        return None;
    }
    for p in start..a.len() - 11 {
        if let Some(t) = tail_candidate(a, p) {
            return Some(t);
        }
    }
    None
}

fn font_of_name<'a>(fonts: &'a HashMap<String, [u8; 4]>, name: &str) -> Option<&'a [u8; 4]> {
    if let Some(v) = fonts.get(name) {
        return Some(v);
    }
    let n0 = name.trim_start_matches('@');
    for (k, v) in fonts {
        if k.trim_start_matches('@') == n0 {
            return Some(v);
        }
    }
    None
}

fn make_block(b0: u8, fontid: Option<&[u8; 4]>, weight: u32, size: u32) -> [u8; 80] {
    let mut blk = BLOCK_TEMPLATE;
    blk[0] = b0;
    if let Some(f) = fontid {
        blk[4..8].copy_from_slice(f);
    }
    blk[8..12].copy_from_slice(&weight.to_le_bytes());
    blk[12..16].copy_from_slice(&size.to_le_bytes());
    blk
}

fn json_field(fe: &serde_json::Value, key: &str) -> Option<String> {
    match fe.get(key) {
        Some(serde_json::Value::String(s)) => Some(s.clone()),
        Some(serde_json::Value::Number(n)) => Some(n.to_string()),
        _ => None,
    }
}

pub fn txsm_x4(a: &[u8], fonts: &HashMap<String, [u8; 4]>) -> Result<Vec<u8>, String> {
    if a.len() < 200 || a[16..20] != [0x08, 0x00, 0x00, 0x00] {
        return Err("txsm: 头部格式不符".into());
    }
    let json_len = rd_u32(a, JSON_OFF) as usize;
    let je = JSON_OFF + 4 + json_len;
    if je > a.len() {
        return Err("txsm: JSON 越界".into());
    }
    let rest = &a[je..];
    if rest.len() < 24 || rest[14..20] != CHC {
        return Err("txsm: rest 段布局不符".into());
    }
    let a_val = rd_u32(rest, 0);
    let b_val = rd_u32(rest, 4);
    let d_val = rd_u32(rest, 10);
    let j1 = rd_u32(rest, 20) as usize;
    let q = 24 + j1;

    let mut block: Option<[u8; 80]> = None;
    let mut d2: u32 = 0;
    let mut loc2: [u8; 6] = [0; 6];
    let tail_off: usize;

    if q + 20 <= rest.len() && rest[q + 2..q + 4] == [0xff, 0x3f] {
        let b0 = rest[q];
        d2 = rd_u32(rest, q + 6);
        loc2.copy_from_slice(&rest[q + 10..q + 16]);
        let j2len = rd_u32(rest, q + 16) as usize;
        if q + 20 + j2len > rest.len() {
            return Err("txsm: json2 越界".into());
        }
        let j2 = &rest[q + 20..q + 20 + j2len];
        tail_off = je + q + 20 + j2len;

        let mut fontid: Option<[u8; 4]> = None;
        let mut weight: u32 = 0x40;
        let mut size: u32 = 0;
        if let Ok(v) = serde_json::from_slice::<serde_json::Value>(j2) {
            if let Some(fe) = v.get("character").and_then(|c| c.get("farEast")) {
                if let Some(fname) = json_field(fe, "font") {
                    if let Some(f) = font_of_name(fonts, &fname) {
                        fontid = Some(*f);
                    }
                }
                if let Some(w) = json_field(fe, "weight").and_then(|s| s.parse::<u32>().ok()) {
                    weight = w;
                }
                if let Some(s) = json_field(fe, "size").and_then(|s| s.parse::<u32>().ok()) {
                    size = s;
                }
            }
        }
        block = Some(make_block(b0, fontid.as_ref(), weight, size));
    } else {
        tail_off = je + q;
    }

    let tail = match tail_candidate(a, tail_off) {
        Some(t) => t,
        None => match find_tail(a, je + q) {
            Some(t) => t,
            None => return Err("txsm: 找不到尾部块".into()),
        },
    };
    let tail_off = tail.off;

    let k_raw = rd_u32(a, 44) / 0x100;
    let k = if k_raw == 0 { 1 } else { k_raw };

    let mut out: Vec<u8> = Vec::with_capacity(a.len() - tail_off + 260);
    out.extend_from_slice(&a[0..20]);
    out.extend_from_slice(&9u32.to_le_bytes());
    out.extend_from_slice(&a[24..36]);
    out.extend_from_slice(&1u32.to_le_bytes());
    out.extend_from_slice(&k.to_le_bytes());
    out.extend_from_slice(&a[49..97]);
    out.extend_from_slice(&0u32.to_le_bytes());
    out.extend_from_slice(&1u32.to_le_bytes());
    out.extend_from_slice(&a[113..117]);
    out.extend_from_slice(&[0u8, 0u8]);
    out.extend_from_slice(&a_val.to_le_bytes());
    out.extend_from_slice(&(0x0800_0000u32 | b_val).to_le_bytes());
    out.extend_from_slice(&d_val.to_le_bytes());
    out.extend_from_slice(&CHC);
    if let Some(blk) = block {
        out.extend_from_slice(&blk);
        out.extend_from_slice(&d2.to_le_bytes());
        out.extend_from_slice(&d2.to_le_bytes());
        out.extend_from_slice(&loc2);
    }
    out.extend_from_slice(&a[tail_off..]);
    Ok(out)
}