# -*- coding: utf-8 -*-
"""CDR→SVG 取证探针（第2版）：loda(type=3) 曲线几何 + trfd 变换 → 世界坐标 bbox，与 COM 对拍。"""
import struct, sys, math
from flatten_x4 import flatten_x4

def u32(b, o): return struct.unpack_from('<I', b, o)[0]
def i32(b, o): return struct.unpack_from('<i', b, o)[0]

def parse_loda_full(p):
    if len(p) < 20: return None
    size, cnt, pa, pb, x = struct.unpack_from('<5I', p, 0)
    if pa != 20 or pb != 20 + 4 * (cnt + 1) or cnt > 8192 or size > len(p):
        return None
    sub = struct.unpack_from('<%dI' % (cnt + 1), p, 20)
    if sub[-1] != size: return None
    vals = struct.unpack_from('<%dI' % cnt, p, pb)
    chunks = [p[sub[i]:sub[i + 1]] for i in range(cnt)]
    return vals, chunks, x

def find_geom(l):
    """几何块：长度最大、且满足 [u16 n][u16 pad] + n*(s32,s32) + n*u8 + 8B 尾巴 的 chunk。"""
    vals, chunks, x = l
    best = None
    for v, c in zip(vals, chunks):
        if len(c) >= 4 + 9 * 2:
            n = struct.unpack_from('<H', c, 0)[0]
            if n >= 2 and 4 + 9 * n <= len(c) and len(c) - (4 + 9 * n) < 16:
                if best is None or len(c) > len(best[1]):
                    best = (v, c, n)
    return best

def parse_curve_geom(g):
    v, c, n = g
    pts = [struct.unpack_from('<ii', c, 4 + 8 * i) for i in range(n)]
    types = list(c[4 + 8 * n: 4 + 8 * n + n])
    return pts, types

def parse_trfd(p):
    """libcdr readTrfd (v>=1300): [chunkLength][numOfArgs][startOfArgs]；arg: skip8 + u16 tmpType + skip6 + 6 doubles"""
    chunkLength, numOfArgs, startOfArgs = struct.unpack_from('<3I', p, 0)
    out = []
    for i in range(min(numOfArgs, 16)):
        off = u32(p, startOfArgs + 4 * i) if startOfArgs + 4 * i + 4 <= len(p) else 0
        q = off + 8
        if q + 2 > len(p): continue
        t = struct.unpack_from('<H', p, q)[0]
        if t == 8 and q + 8 + 48 <= len(p):
            v0, v1, x0, v3, v4, y0 = struct.unpack_from('<6d', p, q + 8)
            out.append((v0, v1, x0 / 254000.0, v3, v4, y0 / 254000.0))
    return out

def decode_path(pts, types):
    """按类型字节解码：0xC0 控制点；0x80 曲线段终点；0x40 直线段终点；0x08 子路径闭合；(need_move) 起点。"""
    subs = []
    cur = None
    ctrls = []
    need_move = True
    for (pt, t) in zip(pts, types):
        x, y = pt
        if (t & 0xC0) == 0xC0:
            ctrls.append((x, y))
            continue
        if need_move:
            cur = [('M', x, y)]
            need_move = False
            ctrls.clear()
            continue  # 起点上的 0x08 只表示“此子路径闭合”，不在这里收尾
        if (t & 0x80) and len(ctrls) >= 2:
            cur.append(('C', ctrls[0][0], ctrls[0][1], ctrls[1][0], ctrls[1][1], x, y))
        elif t & 0x40:
            cur.append(('L', x, y))
        else:
            # 无直线/曲线标志的锚点 = 新子路径起点（上一子路径未闭合）
            subs.append(cur)
            cur = [('M', x, y)]
        ctrls.clear()
        if t & 0x08:
            cur.append(('Z',))
            subs.append(cur)
            cur = None
            need_move = True
    if cur is not None:
        subs.append(cur)
    return subs

def bbox_of(subs):
    xs, ys = [], []
    for sp in subs:
        for s in sp:
            if s[0] == 'Z': continue
            xs += list(s[1::2]); ys += list(s[2::2])
    if not xs: return (0, 0, 0, 0)
    return (min(xs), min(ys), max(xs), max(ys))

def apply_tr(tr, x, y):
    v0, v1, x0, v3, v4, y0 = tr
    return (v0 * x + v1 * y + x0, v3 * x + v4 * y + y0)

def world_subs(tr, subs):
    out = []
    for sp in subs:
        nsp = []
        for s in sp:
            if s[0] == 'Z': nsp.append(s); continue
            vals = []
            for k in range(1, len(s), 2):
                wx, wy = apply_tr(tr, s[k] / 254000.0, s[k + 1] / 254000.0)
                vals += [wx, wy]
            nsp.append((s[0],) + tuple(vals))
        out.append(nsp)
    return out

def world_bbox(tr, subs):
    xs, ys = [], []
    for sp in subs:
        for s in sp:
            if s[0] == 'Z': continue
            for k in range(1, len(s), 2):
                wx, wy = apply_tr(tr, s[k] / 254000.0, s[k + 1] / 254000.0)
                xs.append(wx); ys.append(wy)
    if not xs: return (0, 0, 0, 0)
    return (min(xs), min(ys), max(xs), max(ys))

def collect_shapes(path):
    """返回 [(loda_idx, tr6, subs_local, bbox_local)]；trfd 取同一 LIST:obj 内 loda 之后的 trfd。"""
    fl = flatten_x4(path)
    res = []
    n = len(fl)
    for i, (nm, pay) in enumerate(fl):
        if nm != 'loda' or not pay: continue
        l = parse_loda_full(pay)
        if not l or l[2] != 3: continue
        g = find_geom(l)
        if not g: continue
        pts, types = parse_curve_geom(g)
        subs = decode_path(pts, types)
        tr = None
        for j in range(i + 1, min(i + 8, n)):
            if fl[j][0] == 'trfd' and fl[j][1]:
                t = parse_trfd(fl[j][1])
                if t: tr = t[0]
                break
            if fl[j][0] in ('LIST:obj', 'LIST:page'): break
        res.append((i, tr, subs, bbox_of(subs)))
    return res

if __name__ == '__main__':
    for path in sys.argv[1:]:
        print('==', path)
        sh = collect_shapes(path)
        print('curve shapes:', len(sh))
        for (i, tr, subs, bb) in sh[:5]:
            wb = world_bbox(tr, subs)
            print('loda@%d subs=%d trfd=%s' % (i, len(subs), None if tr is None else [round(v, 5) for v in tr]))
            print('   local %.0f..%.0f x %.0f..%.0f -> world L=%.4f T=%.4f W=%.4f H=%.4f' % (
                bb[0], bb[2], bb[1], bb[3], wb[0], wb[1], wb[2] - wb[0], wb[3] - wb[1]))