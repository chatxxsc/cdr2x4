//! CDR → SVG（路径子集）：把文档里所有曲线对象（loda chunkType=3）导出为纯 <path>。
//!
//! 口径（与 CorelDRAW COM 对拍确认，详见 src_python/cdr2svg.py）：
//!   - 几何：loda 里最大的几何 chunk = [u16 n][u16 pad] + n*(s32 x,s32 y) + n*u8 type + 8B 尾；
//!   - 类型字节：0xC0 控制点；0x80 曲线终点；0x40 直线终点；0x08 子路径闭合；(need_move) 起点 = MoveTo；
//!   - 变换：同对象 trfd 的首个 6 个 double（v0,v1,x0,v3,v4,y0），x0/y0 已 /254000；
//!     wx = v0*x + v1*y + x0，wy = v3*x + v4*y + y0（x,y 为点坐标 /254000，单位英寸）；
//!   - 输出坐标：X = wx*25.4，Y = -wy*25.4（单位 mm，SVG y 向下）；viewBox 取内容 bbox + 0.5mm；
//!   - 填充：loda argTypes 倒序配对，找到 type==20 的 4B 小端 fillId → filt/filc/fild 的纯色色表；
//!     fild 两种实测布局（短版 / 多 24B 头长版）；颜色 model 2(CMYK 0..100)/3,17(CMYK 0..255)/5(RGB)/9(GRAY)；
//!   - 输出：按原 z 序逐条 `<path fill="#rrggbb" d="..."/>`，外包 `<g fill-rule="evenodd">`。
use crate::progress::Phase;
use crate::tree::Node;

// ---------------------------------------------------------------- X4 doc 流 → 树

fn latin1(b: &[u8]) -> String {
    b.iter().map(|&c| c as char).collect()
}

/// 把 X4 目标（或重建结果）的 doc 流按 table（u32 大小表）递归展开为树，与 src_python/tree_x4.py 同构。
/// 注意：X4 doc 流里 LIST 记录没有内联 size，必须配合 table。
pub fn walk_x4_doc(doc: &[u8], table: &[u8]) -> Vec<Node> {
    let sizes: Vec<u32> = table
        .chunks_exact(4)
        .map(|c| u32::from_le_bytes([c[0], c[1], c[2], c[3]]))
        .collect();
    let mut idx = 0usize;
    let mut pos = 0usize;
    rec(doc, &sizes, &mut idx, &mut pos, doc.len())
}

fn rec(doc: &[u8], sizes: &[u32], idx: &mut usize, pos: &mut usize, end: usize) -> Vec<Node> {
    let mut out: Vec<Node> = Vec::new();
    let end = end.min(doc.len());
    while *pos + 8 <= end {
        let p = *pos;
        let cid = &doc[p..p + 4];
        let sz = if *idx < sizes.len() {
            let v = sizes[*idx] as usize;
            *idx += 1;
            v
        } else {
            0
        };
        if cid == b"LIST" {
            let form: &[u8] = if p + 12 <= doc.len() { &doc[p + 8..p + 12] } else { b"    " };
            if form == b"stlt" {
                let n = sz.saturating_sub(4);
                let e = (p + 12 + n).min(doc.len());
                let payload = if p + 12 <= e { doc[p + 12..e].to_vec() } else { Vec::new() };
                out.push(Node { name: "stlt".to_string(), payload, children: None });
                *pos = p + 12 + n + (n & 1);
            } else {
                *pos = p + 12;
                let ch_end = p + 8 + sz;
                let ch = rec(doc, sizes, idx, pos, ch_end);
                out.push(Node { name: format!("LIST:{}", latin1(form)), payload: Vec::new(), children: Some(ch) });
                *pos = p + 8 + sz + (sz & 1);
            }
        } else {
            let e = (p + 8 + sz).min(doc.len());
            let payload = if p + 8 <= e { doc[p + 8..e].to_vec() } else { Vec::new() };
            out.push(Node { name: latin1(cid), payload, children: None });
            *pos = p + 8 + sz + (sz & 1);
        }
    }
    out
}

// ---------------------------------------------------------------- loda / 几何 / trfd 解析

fn rd_u32(b: &[u8], o: usize) -> u32 {
    u32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]])
}
fn rd_i32(b: &[u8], o: usize) -> i32 {
    i32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]])
}
fn rd_f64(b: &[u8], o: usize) -> f64 {
    let mut a = [0u8; 8];
    a.copy_from_slice(&b[o..o + 8]);
    f64::from_le_bytes(a)
}

struct Loda {
    vals: Vec<u32>,
    chunks: Vec<Vec<u8>>,
    x: u32,
}

fn parse_loda_full(p: &[u8]) -> Option<Loda> {
    if p.len() < 20 {
        return None;
    }
    let size = rd_u32(p, 0) as usize;
    let cnt = rd_u32(p, 4) as usize;
    let pa = rd_u32(p, 8);
    let pb = rd_u32(p, 12) as usize;
    let x = rd_u32(p, 16);
    if pa != 20 || pb != 20 + 4 * (cnt + 1) || cnt > 8192 || size > p.len() {
        return None;
    }
    if pb + 4 * cnt > p.len() {
        return None;
    }
    let sub: Vec<u32> = (0..=cnt).map(|i| rd_u32(p, 20 + 4 * i)).collect();
    if *sub.last()? as usize != size {
        return None;
    }
    let vals: Vec<u32> = (0..cnt).map(|i| rd_u32(p, pb + 4 * i)).collect();
    let mut chunks: Vec<Vec<u8>> = Vec::with_capacity(cnt);
    for i in 0..cnt {
        let s = sub[i] as usize;
        let e = sub[i + 1] as usize;
        if s > e || e > p.len() {
            return None;
        }
        chunks.push(p[s..e].to_vec());
    }
    Some(Loda { vals, chunks, x })
}

/// 几何块：长度最大、且满足 [u16 n][u16 pad] + n*(s32,s32) + n*u8 + 8B 尾巴 的 chunk。
fn find_geom(l: &Loda) -> Option<usize> {
    let mut best: Option<usize> = None;
    for (j, c) in l.chunks.iter().enumerate() {
        if c.len() >= 4 + 18 {
            let n = u16::from_le_bytes([c[0], c[1]]) as usize;
            if n >= 2 && 4 + 9 * n <= c.len() && c.len() - (4 + 9 * n) < 16 {
                match best {
                    None => best = Some(j),
                    Some(b) => {
                        if c.len() > l.chunks[b].len() {
                            best = Some(j)
                        }
                    }
                }
            }
        }
    }
    best
}

fn parse_curve_geom(c: &[u8]) -> (Vec<(i32, i32)>, Vec<u8>) {
    let n = u16::from_le_bytes([c[0], c[1]]) as usize;
    let mut pts = Vec::with_capacity(n);
    for i in 0..n {
        pts.push((rd_i32(c, 4 + 8 * i), rd_i32(c, 4 + 8 * i + 4)));
    }
    let types = c[4 + 8 * n..4 + 9 * n].to_vec();
    (pts, types)
}

#[derive(Clone, Copy)]
enum Cmd {
    M(f64, f64),
    L(f64, f64),
    C(f64, f64, f64, f64, f64, f64),
    Z,
}

/// 按类型字节解码为子路径（与 cdr_svg_probe.py::decode_path 同状态机）。
fn decode_path(pts: &[(i32, i32)], types: &[u8]) -> Vec<Vec<Cmd>> {
    let mut subs: Vec<Vec<Cmd>> = Vec::new();
    let mut cur: Option<Vec<Cmd>> = None;
    let mut ctrls: Vec<(f64, f64)> = Vec::new();
    let mut need_move = true;
    for (i, &(xi, yi)) in pts.iter().enumerate() {
        let t = types[i];
        let (x, y) = (xi as f64, yi as f64);
        if (t & 0xC0) == 0xC0 {
            ctrls.push((x, y));
            continue;
        }
        if need_move {
            cur = Some(vec![Cmd::M(x, y)]);
            need_move = false;
            ctrls.clear();
            continue;
        }
        if (t & 0x80) != 0 && ctrls.len() >= 2 {
            if let Some(c) = cur.as_mut() {
                c.push(Cmd::C(ctrls[0].0, ctrls[0].1, ctrls[1].0, ctrls[1].1, x, y));
            }
        } else if (t & 0x40) != 0 {
            if let Some(c) = cur.as_mut() {
                c.push(Cmd::L(x, y));
            }
        } else {
            if let Some(c) = cur.take() {
                subs.push(c);
            }
            cur = Some(vec![Cmd::M(x, y)]);
        }
        ctrls.clear();
        if (t & 0x08) != 0 {
            if let Some(mut c) = cur.take() {
                c.push(Cmd::Z);
                subs.push(c);
            }
            need_move = true;
        }
    }
    if let Some(c) = cur {
        subs.push(c);
    }
    subs
}

/// libcdr readTrfd (v>=1300)：[chunkLength][numOfArgs][startOfArgs]；
/// arg: skip8 + u16 tmpType(==8) + skip6 + 6 doubles (v0,v1,x0,v3,v4,y0)，x0/y0 除以 254000。
fn parse_trfd(p: &[u8]) -> Option<(f64, f64, f64, f64, f64, f64)> {
    if p.len() < 12 {
        return None;
    }
    let num = rd_u32(p, 4) as usize;
    let start = rd_u32(p, 8) as usize;
    for i in 0..num.min(16) {
        let o = start + 4 * i;
        if o + 4 > p.len() {
            continue;
        }
        let off = rd_u32(p, o) as usize;
        let q = off + 8;
        if q + 2 > p.len() {
            continue;
        }
        let t = u16::from_le_bytes([p[q], p[q + 1]]);
        if t == 8 && q + 8 + 48 <= p.len() {
            let v0 = rd_f64(p, q + 8);
            let v1 = rd_f64(p, q + 16);
            let x0 = rd_f64(p, q + 24) / 254000.0;
            let v3 = rd_f64(p, q + 32);
            let v4 = rd_f64(p, q + 40);
            let y0 = rd_f64(p, q + 48) / 254000.0;
            return Some((v0, v1, x0, v3, v4, y0));
        }
    }
    None
}

// ---------------------------------------------------------------- fild 颜色

/// 返回 (fillId, fillType, model, value)；非纯色填充 model = None。
/// 实测 fild 两种布局：短版 fillType@12 / model@27 / value@35；长版整体 +24（fillType@36 / model@51 / value@59）。
fn parse_fild(p: &[u8]) -> (u32, u16, Option<u16>, u32) {
    if p.len() < 4 {
        return (0, 0, None, 0);
    }
    let fill_id = rd_u32(p, 0);
    if p.len() <= 40 {
        return (fill_id, 0, None, 0);
    }
    let mut shift = 0usize;
    if u16::from_le_bytes([p[12], p[13]]) != 1
        && p.len() >= 62
        && u16::from_le_bytes([p[36], p[37]]) == 1
    {
        shift = 24;
    }
    let ft = u16::from_le_bytes([p[12 + shift], p[13 + shift]]);
    if ft == 1 && p.len() >= 62 + shift {
        let model = u16::from_le_bytes([p[27 + shift], p[28 + shift]]);
        let val = rd_u32(p, 35 + shift);
        return (fill_id, ft, Some(model), val);
    }
    (fill_id, ft, None, 0)
}

fn color_to_rgb(model: u16, val: u32) -> Option<String> {
    let c = (val & 0xff) as f64;
    let m = ((val >> 8) & 0xff) as f64;
    let y = ((val >> 16) & 0xff) as f64;
    let k = ((val >> 24) & 0xff) as f64;
    match model {
        2 | 3 | 17 => {
            let sc = if model == 2 { 100.0 } else { 255.0 };
            let (c, m, y, k) = (c / sc, m / sc, y / sc, k / sc);
            let r = 255.0 * (1.0 - c) * (1.0 - k);
            let g = 255.0 * (1.0 - m) * (1.0 - k);
            let b = 255.0 * (1.0 - y) * (1.0 - k);
            Some(format!("#{:02x}{:02x}{:02x}", r.round() as i32, g.round() as i32, b.round() as i32))
        }
        5 => Some(format!("#{:02x}{:02x}{:02x}", c as i32, m as i32, y as i32)),
        9 => {
            let g = c as i32;
            Some(format!("#{:02x}{:02x}{:02x}", g, g, g))
        }
        _ => None,
    }
}

// ---------------------------------------------------------------- SVG 生成

fn fmt(v: f64) -> String {
    let mut s = format!("{:.3}", v);
    if s.contains('.') {
        while s.ends_with('0') {
            s.pop();
        }
        if s.ends_with('.') {
            s.pop();
        }
    }
    if s == "-0" || s.is_empty() {
        s = "0".to_string();
    }
    s
}

struct Builder {
    fills: std::collections::HashMap<u32, Option<String>>,
    paths: Vec<(String, String)>, // (d, fill)
    minx: f64,
    maxx: f64,
    miny: f64,
    maxy: f64,
}

impl Builder {
    fn new() -> Self {
        Builder {
            fills: std::collections::HashMap::new(),
            paths: Vec::new(),
            minx: f64::INFINITY,
            maxx: f64::NEG_INFINITY,
            miny: f64::INFINITY,
            maxy: f64::NEG_INFINITY,
        }
    }

    fn walk(&mut self, nodes: &[Node], ph: &Phase, done: &mut usize, total: usize) {
        for n in nodes {
            if n.name.trim() == "fild" && !n.payload.is_empty() {
                let (fid, ft, model, val) = parse_fild(&n.payload);
                let rgb = if ft == 1 { model.and_then(|m| color_to_rgb(m, val)) } else { None };
                self.fills.insert(fid, rgb);
            }
            if n.name.starts_with("LIST:obj") {
                self.scan_obj(n);
            }
            if let Some(ch) = &n.children {
                self.walk(ch, ph, done, total);
            }
            *done += 1;
            ph.at(*done, total);
        }
    }

    fn scan_obj(&mut self, obj: &Node) {
        let mut loda: Option<Loda> = None;
        let mut trfd: Option<(f64, f64, f64, f64, f64, f64)> = None;
        fn scan(
            nodes: &[Node],
            loda: &mut Option<Loda>,
            trfd: &mut Option<(f64, f64, f64, f64, f64, f64)>,
        ) {
            for c in nodes {
                if c.name == "loda" && loda.is_none() && !c.payload.is_empty() {
                    if let Some(l) = parse_loda_full(&c.payload) {
                        if l.x == 3 {
                            *loda = Some(l);
                        }
                    }
                }
                if c.name == "trfd" && trfd.is_none() && !c.payload.is_empty() {
                    if let Some(t) = parse_trfd(&c.payload) {
                        *trfd = Some(t);
                    }
                }
                if let Some(ch) = &c.children {
                    scan(ch, loda, trfd);
                }
            }
        }
        if let Some(ch) = &obj.children {
            scan(ch, &mut loda, &mut trfd);
        }
        let l = match loda {
            Some(l) => l,
            None => return,
        };
        let gj = match find_geom(&l) {
            Some(j) => j,
            None => return,
        };
        let (pts, types) = parse_curve_geom(&l.chunks[gj]);
        let subs = decode_path(&pts, &types);
        let (v0, v1, x0, v3, v4, y0) = trfd.unwrap_or((1.0, 0.0, 0.0, 0.0, 1.0, 0.0));
        let mut tw = |x: f64, y: f64| -> (f64, f64) {
            let lx = x / 254000.0;
            let ly = y / 254000.0;
            let wx = v0 * lx + v1 * ly + x0;
            let wy = v3 * lx + v4 * ly + y0;
            let x_mm = wx * 25.4;
            let y_mm = -wy * 25.4;
            (x_mm, y_mm)
        };
        let mut d: Vec<String> = Vec::new();
        let mut minx = f64::INFINITY;
        let mut maxx = f64::NEG_INFINITY;
        let mut miny = f64::INFINITY;
        let mut maxy = f64::NEG_INFINITY;
        let mut acc = |x: f64, y: f64, minx: &mut f64, maxx: &mut f64, miny: &mut f64, maxy: &mut f64| {
            if x < *minx {
                *minx = x;
            }
            if x > *maxx {
                *maxx = x;
            }
            if y < *miny {
                *miny = y;
            }
            if y > *maxy {
                *maxy = y;
            }
        };
        for sp in &subs {
            for c in sp {
                match *c {
                    Cmd::Z => d.push("Z".to_string()),
                    Cmd::M(x, y) => {
                        let (a, b) = tw(x, y);
                        acc(a, b, &mut minx, &mut maxx, &mut miny, &mut maxy);
                        d.push(format!("M{} {}", fmt(a), fmt(b)));
                    }
                    Cmd::L(x, y) => {
                        let (a, b) = tw(x, y);
                        acc(a, b, &mut minx, &mut maxx, &mut miny, &mut maxy);
                        d.push(format!("L{} {}", fmt(a), fmt(b)));
                    }
                    Cmd::C(x1, y1, x2, y2, x, y) => {
                        let (a1, b1) = tw(x1, y1);
                        let (a2, b2) = tw(x2, y2);
                        let (a, b) = tw(x, y);
                        acc(a1, b1, &mut minx, &mut maxx, &mut miny, &mut maxy);
                        acc(a2, b2, &mut minx, &mut maxx, &mut miny, &mut maxy);
                        acc(a, b, &mut minx, &mut maxx, &mut miny, &mut maxy);
                        d.push(format!(
                            "C{} {} {} {} {} {}",
                            fmt(a1),
                            fmt(b1),
                            fmt(a2),
                            fmt(b2),
                            fmt(a),
                            fmt(b)
                        ));
                    }
                }
            }
        }
        if minx.is_finite() {
            if minx < self.minx {
                self.minx = minx;
            }
            if maxx > self.maxx {
                self.maxx = maxx;
            }
            if miny < self.miny {
                self.miny = miny;
            }
            if maxy > self.maxy {
                self.maxy = maxy;
            }
        }
        // fillId：argTypes 倒序配对，type==20 → fillId
        let cnt = l.vals.len();
        let mut fill_id = 0u32;
        for j in 0..cnt {
            if l.vals[cnt - 1 - j] == 20 && l.chunks[j].len() >= 4 {
                fill_id = rd_u32(&l.chunks[j], 0);
                break;
            }
        }
        let fill: String = if fill_id != 0 {
            match self.fills.get(&fill_id) {
                Some(Some(c)) => c.clone(),
                Some(None) => "none".to_string(),
                None => "#000000".to_string(),
            }
        } else {
            "#000000".to_string()
        };
        self.paths.push((d.join(" "), fill));
    }

    fn finish(&self) -> String {
        if self.paths.is_empty() || !self.minx.is_finite() {
            return "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 100 100\"></svg>".to_string();
        }
        let pad = 0.5;
        let minx = self.minx - pad;
        let maxx = self.maxx + pad;
        let miny = self.miny - pad;
        let maxy = self.maxy + pad;
        let w = maxx - minx;
        let h = maxy - miny;
        let mut out: Vec<String> = Vec::with_capacity(self.paths.len() + 3);
        out.push(format!(
            "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"{} {} {} {}\" width=\"{}mm\" height=\"{}mm\">",
            fmt(minx),
            fmt(miny),
            fmt(w),
            fmt(h),
            fmt(w),
            fmt(h)
        ));
        out.push("<g fill-rule=\"evenodd\">".to_string());
        for (d, fill) in &self.paths {
            out.push(format!("<path fill=\"{}\" d=\"{}\"/>", fill, d));
        }
        out.push("</g></svg>".to_string());
        out.join("\n")
    }
}

fn count_nodes(nodes: &[Node]) -> usize {
    nodes
        .iter()
        .map(|n| 1 + n.children.as_ref().map(|c| count_nodes(c)).unwrap_or(0))
        .sum()
}

/// 从 X4 doc 流 + 大小表生成 SVG 文本。`ph`：SVG 阶段进度（4 步：解析文档流 → 遍历节点 → 拼路径 → 组装文本）。
pub fn build_svg(doc: &[u8], table: &[u8], ph: &Phase) -> String {
    ph.at(0, 4);
    let tree = walk_x4_doc(doc, table);
    ph.at(1, 4);
    let total = count_nodes(&tree).max(1);
    let mut b = Builder::new();
    let mut done = 0usize;
    b.walk(&tree, ph, &mut done, total);
    ph.at(3, 4);
    let s = b.finish();
    ph.done();
    s
}