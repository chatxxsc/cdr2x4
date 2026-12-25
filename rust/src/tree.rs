//! content/root.dat 的嵌套节点树解析（移植自 cdr_common.py: walk_tree）。

#[derive(Debug, Clone)]
pub struct Node {
    /// LIST 节点为 "LIST:<form>"，叶子为 4 字符记录名（latin1）
    pub name: String,
    pub payload: Vec<u8>,
    pub children: Option<Vec<Node>>,
}

fn latin1(b: &[u8]) -> String {
    b.iter().map(|&c| c as char).collect()
}

fn rec(root: &[u8], a: usize, e: usize, nodes: &mut Vec<Node>) {
    let mut p = a;
    let e = e.min(root.len());
    while p + 8 <= e {
        let cid = &root[p..p + 4];
        let sz = u32::from_le_bytes([root[p + 4], root[p + 5], root[p + 6], root[p + 7]]) as usize;
        if cid == b"LIST" {
            let form = if p + 12 <= root.len() { &root[p + 8..p + 12] } else { &b"    "[..] };
            let end = (p + 8).saturating_add(sz).min(e);
            let mut ch = Vec::new();
            rec(root, p + 12, end, &mut ch);
            nodes.push(Node { name: format!("LIST:{}", latin1(form)), payload: Vec::new(), children: Some(ch) });
            p = p + 8 + sz + (sz & 1);
        } else {
            let end = (p + 8).saturating_add(sz).min(root.len());
            let payload = if p + 8 <= end { root[p + 8..end].to_vec() } else { Vec::new() };
            nodes.push(Node { name: latin1(cid), payload, children: None });
            p = p + 8 + sz + (sz & 1);
        }
    }
}

pub fn walk_tree(root: &[u8]) -> Vec<Node> {
    let mut out = Vec::new();
    if root.len() >= 12 {
        rec(root, 12, root.len(), &mut out);
    }
    out
}