//! loda 记录（懒加载属性表）的新版 → X4 改写（移植自 loda_lib.py）。
//!
//! 布局: [size][cnt][pA=20][pB][x] + offsets[cnt+1] + vals[cnt] + chunks[cnt]

pub const ZERO4: [u8; 4] = [0, 0, 0, 0];
const K43_TAG: [u8; 4] = [0x01, 0x0c, 0x00, 0x00];

struct Loda {
    vals: Vec<u32>,
    chunks: Vec<Vec<u8>>,
    x: u32,
}

fn rd_u32(b: &[u8], o: usize) -> u32 {
    u32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]])
}

fn parse_loda(b: &[u8]) -> Option<Loda> {
    if b.len() < 20 {
        return None;
    }
    let size = rd_u32(b, 0) as usize;
    let cnt = rd_u32(b, 4) as usize;
    let pa = rd_u32(b, 8);
    let pb = rd_u32(b, 12) as usize;
    let x = rd_u32(b, 16);
    if pa != 20 || pb != 20 + 4 * (cnt + 1) {
        return None;
    }
    if size > b.len() || cnt > 4096 {
        return None;
    }
    if 20 + 4 * (cnt + 1) > b.len() || pb + 4 * cnt > b.len() {
        return None;
    }
    let mut sub: Vec<u32> = (0..=cnt).map(|i| rd_u32(b, 20 + 4 * i)).collect();
    if *sub.last()? as usize != size {
        return None;
    }
    let vals: Vec<u32> = (0..cnt).map(|i| rd_u32(b, pb + 4 * i)).collect();
    let mut chunks: Vec<Vec<u8>> = Vec::with_capacity(cnt);
    for i in 0..cnt {
        let s = sub[i] as usize;
        let e = sub[i + 1] as usize;
        if s > e || e > b.len() {
            return None;
        }
        chunks.push(b[s..e].to_vec());
    }
    // sub 必须单调不减
    let sorted = sub.windows(2).all(|w| w[0] <= w[1]);
    if !sorted {
        return None;
    }
    Some(Loda { vals, chunks, x })
}

fn build_loda(vals: &[u32], chunks: &[Vec<u8>], x: u32) -> Vec<u8> {
    let cnt = vals.len();
    let pb = 20 + 4 * (cnt + 1);
    let mut off = pb + 4 * cnt;
    let mut offs: Vec<u32> = Vec::with_capacity(cnt + 1);
    for c in chunks {
        offs.push(off as u32);
        off += c.len();
    }
    let size = off as u32;
    offs.push(size);
    let mut out: Vec<u8> = Vec::with_capacity(size as usize);
    out.extend_from_slice(&size.to_le_bytes());
    out.extend_from_slice(&(cnt as u32).to_le_bytes());
    out.extend_from_slice(&20u32.to_le_bytes());
    out.extend_from_slice(&(pb as u32).to_le_bytes());
    out.extend_from_slice(&x.to_le_bytes());
    for v in &offs {
        out.extend_from_slice(&v.to_le_bytes());
    }
    for v in vals {
        out.extend_from_slice(&v.to_le_bytes());
    }
    for c in chunks {
        out.extend_from_slice(c);
    }
    out
}

fn is_json(c: &[u8]) -> bool {
    if c.len() < 9 {
        return false;
    }
    let a = rd_u32(c, 0);
    let b = rd_u32(c, 4) as usize;
    a == 1 && b == c.len() - 8 && c[8] == b'{'
}

fn get<'a>(d: &'a [(u32, &'a [u8])], k: u32) -> Option<&'a [u8]> {
    d.iter().find(|(kk, _)| *kk == k).map(|(_, v)| *v)
}

fn has(d: &[(u32, &[u8])], k: u32) -> bool {
    d.iter().any(|(kk, _)| *kk == k)
}

/// 按 python dict 语义（存在即原位替换、否则追加）写入有序表
fn set_map(out: &mut Vec<(u32, Vec<u8>)>, k: u32, v: Vec<u8>) {
    if let Some(slot) = out.iter_mut().find(|(kk, _)| *kk == k) {
        slot.1 = v;
    } else {
        out.push((k, v));
    }
}

fn emit(mut pairs: Vec<(u32, Vec<u8>)>, x: u32) -> Vec<u8> {
    pairs.sort_by_key(|(k, _)| *k);
    let vals: Vec<u32> = pairs.iter().map(|(k, _)| *k).collect();
    let chunks: Vec<Vec<u8>> = pairs.into_iter().map(|(_, c)| c).collect();
    build_loda(&vals, &chunks, x)
}

fn plus8(mut c: Vec<u8>) -> Vec<u8> {
    c.extend_from_slice(&[0u8; 8]);
    c
}

pub fn loda_x4(pay: &[u8]) -> Vec<u8> {
    let p = match parse_loda(pay) {
        Some(p) => p,
        None => return pay.to_vec(),
    };
    let vals = &p.vals;
    let chunks = &p.chunks;
    let x = p.x;
    let d: Vec<(u32, &[u8])> = vals.iter().cloned().zip(chunks.iter().map(|c| c.as_slice())).collect();

    if has(&d, 201) {
        // fallback / x==0 共用：JSON -> 零4 ; 201 -> 12000（覆盖已有 12000）
        let fallback = |d: &[(u32, &[u8])], vals: &[u32], chunks: &[Vec<u8>]| -> Vec<u8> {
            let mut out: Vec<(u32, Vec<u8>)> = Vec::new();
            for (k, c) in vals.iter().zip(chunks.iter()) {
                let kk = if *k == 201 { 12000 } else { *k };
                let cc = if is_json(c) { ZERO4.to_vec() } else { c.clone() };
                set_map(&mut out, kk, cc);
            }
            let c201 = get(d, 201).unwrap();
            set_map(&mut out, 12000, if is_json(c201) { ZERO4.to_vec() } else { c201.to_vec() });
            emit(out, x)
        };

        if x == 0 {
            return fallback(&d, vals, chunks);
        }

        if x == 3 {
            let j = vals.iter().cloned().find(|k| is_json(get(&d, *k).unwrap_or(&[])));
            if let Some(j) = j {
                if j == 12000 {
                    // P4: JSON@12000 -> 零4; 删 201; 几何块(40000)尾补 8 个 0
                    let big: u32 = if has(&d, 40000) {
                        40000
                    } else {
                        let mut bk = 0u32;
                        let mut bl = 0usize;
                        for (k, c) in d.iter() {
                            if *k != 12000 && !is_json(c) && c.len() > bl {
                                bl = c.len();
                                bk = *k;
                            }
                        }
                        bk
                    };
                    let mut pairs: Vec<(u32, Vec<u8>)> = Vec::new();
                    for (k, c) in vals.iter().zip(chunks.iter()) {
                        if *k == 201 {
                            continue;
                        }
                        let mut cc = c.clone();
                        if *k == 12000 {
                            cc = ZERO4.to_vec();
                        } else if *k == big {
                            cc = plus8(cc);
                        }
                        pairs.push((*k, cc));
                    }
                    return emit(pairs, x);
                }
                if j == 100 && has(&d, 12000) && !is_json(get(&d, 12000).unwrap()) && get(&d, 201).map(|c| c.len() == 4).unwrap_or(false) {
                    // P2: JSON@100 <- 201's value ; outline blob @12000 gets +8 zero bytes
                    let mut pairs: Vec<(u32, Vec<u8>)> = Vec::new();
                    for (k, c) in vals.iter().zip(chunks.iter()) {
                        if *k == 201 {
                            continue;
                        }
                        let cc = if *k == 100 {
                            get(&d, 201).unwrap().to_vec()
                        } else if *k == 12000 {
                            plus8(c.clone())
                        } else {
                            c.clone()
                        };
                        pairs.push((*k, cc));
                    }
                    return emit(pairs, x);
                }
                if j == 30 && get(&d, 201).map(|c| c.len() > 4).unwrap_or(false) {
                    // P3: chain shift (100 -> 30), outline blob from 201 -> 100 (+8)
                    let mut pairs: Vec<(u32, Vec<u8>)> = Vec::new();
                    for (k, c) in vals.iter().zip(chunks.iter()) {
                        if *k == 201 {
                            continue;
                        }
                        let cc = if *k == 30 {
                            get(&d, 100).unwrap_or(&[]).to_vec()
                        } else if *k == 100 {
                            plus8(get(&d, 201).unwrap().to_vec())
                        } else {
                            c.clone()
                        };
                        pairs.push((*k, cc));
                    }
                    return emit(pairs, x);
                }
                if j == 20
                    && get(&d, 100).map(|c| c.len() > 4).unwrap_or(false)
                    && get(&d, 201).map(|c| c.len() == 4).unwrap_or(false)
                    && !has(&d, 12000)
                {
                    // P1: JSON@20 -> zero ; outline blob @100 (+8) ; 201 -> 12000
                    let mut pairs: Vec<(u32, Vec<u8>)> = Vec::new();
                    for (k, c) in vals.iter().zip(chunks.iter()) {
                        let mut kk = *k;
                        let mut cc = c.clone();
                        if *k == 20 {
                            cc = ZERO4.to_vec();
                        } else if *k == 100 {
                            cc = plus8(cc);
                        } else if *k == 201 {
                            kk = 12000;
                        }
                        pairs.push((kk, cc));
                    }
                    return emit(pairs, x);
                }
            }
        }

        if x == 4 || x == 5 {
            let j = vals.iter().cloned().find(|k| is_json(get(&d, *k).unwrap_or(&[])));
            if let Some(j) = j {
                if j == 100 && has(&d, 201) && has(&d, 12000) {
                    // P5: JSON@100 丢弃 -> 100 <- 201 ; 删 201 ; 其余(含 12000 的 8B 块)原样
                    let mut pairs: Vec<(u32, Vec<u8>)> = Vec::new();
                    for (k, c) in vals.iter().zip(chunks.iter()) {
                        if *k == 201 {
                            continue;
                        }
                        let cc = if *k == 100 { get(&d, 201).unwrap().to_vec() } else { c.clone() };
                        pairs.push((*k, cc));
                    }
                    return emit(pairs, x);
                }
                if j == 30 && get(&d, 201).map(|c| c.len() > 4).unwrap_or(false) {
                    let mut pairs: Vec<(u32, Vec<u8>)> = Vec::new();
                    for (k, c) in vals.iter().zip(chunks.iter()) {
                        if *k == 201 {
                            continue;
                        }
                        let cc = if *k == 30 {
                            get(&d, 100).unwrap_or(&[]).to_vec()
                        } else if *k == 100 {
                            get(&d, 201).unwrap().to_vec()
                        } else {
                            c.clone()
                        };
                        pairs.push((*k, cc));
                    }
                    return emit(pairs, x);
                }
            }
        }

        return fallback(&d, vals, chunks);
    }

    // 没有 201：在 K43 描边块前插零块，并加 (12000, 零4)
    if !has(&d, 201) && !has(&d, 12000) {
        if let Some(idx) = chunks.iter().position(|c| c.len() >= 4 && c[..4] == K43_TAG) {
            let mut chunks2: Vec<Vec<u8>> = Vec::with_capacity(chunks.len() + 1);
            chunks2.extend_from_slice(&chunks[..idx]);
            chunks2.push(ZERO4.to_vec());
            chunks2.extend_from_slice(&chunks[idx..]);
            let mut vals2: Vec<u32> = vals.clone();
            vals2.push(12000);
            vals2.sort_unstable();
            return build_loda(&vals2, &chunks2, x);
        }
    }
    pay.to_vec()
}