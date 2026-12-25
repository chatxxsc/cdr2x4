# -*- coding: utf-8 -*-
"""CDR → SVG（路径子集）Python 原型：只导出曲线对象（loda chunkType=3），纯 <path>。
坐标：loda 点(/254000) → trfd 仿射 → x 英寸 → ×25.4 = mm；Y 取反（SVG y 向下）。
viewBox 取全部路径的紧致包围盒（+0.5mm 边距）。
"""
import struct, sys, math
from tree_x4 import walk_tree
from cdr_svg_probe import parse_loda_full, find_geom, parse_curve_geom, parse_trfd, decode_path

MM = 25.4

def parse_fild(p):
    """fild 布局有两种实测变体（10.28/高档 短版；60x90 多 24B 头：8B+16B GUID）：
    短版 fillType@12, model@27, palette@29, skip4, value@35；
    长版整体 +24（fillType@36, model@51, value@59）。"""
    fillId = struct.unpack_from('<I', p, 0)[0]
    if len(p) <= 40:
        return fillId, 0, None, 0
    shift = 0
    if struct.unpack_from('<H', p, 12)[0] != 1 and len(p) >= 62 and struct.unpack_from('<H', p, 36)[0] == 1:
        shift = 24
    ft = struct.unpack_from('<H', p, 12 + shift)[0]
    if ft == 1 and len(p) >= 62 + shift:
        model = struct.unpack_from('<H', p, 27 + shift)[0]
        val = struct.unpack_from('<I', p, 35 + shift)[0]
        return fillId, ft, model, val
    return fillId, ft, None, 0

def color_to_rgb(model, val):
    """实测标定（COM 对照）：CMYK 通道按 LE 字节序 c=val&255, m=>>8, y=>>16, k=>>24；model2 取值 0..100，model3 0..255。"""
    if model is None: return None
    if model in (2, 3, 17):
        c = val & 0xff; m = (val >> 8) & 0xff; y = (val >> 16) & 0xff; k = (val >> 24) & 0xff
        sc = 100.0 if model == 2 else 255.0
        c, m, y, k = c / sc, m / sc, y / sc, k / sc
        r = 255 * (1 - c) * (1 - k); g = 255 * (1 - m) * (1 - k); b = 255 * (1 - y) * (1 - k)
        return '#%02x%02x%02x' % (int(round(r)), int(round(g)), int(round(b)))
    if model == 5:  # RGB255：LE: B? 按 CDR 约定 value = B<<16|G<<8|R —— 仅占位，未见样本
        r = val & 0xff; g = (val >> 8) & 0xff; b = (val >> 16) & 0xff
        return '#%02x%02x%02x' % (r, g, b)
    if model == 9:  # GRAY
        g = val & 0xff
        return '#%02x%02x%02x' % (g, g, g)
    return '#000000'

def fmt(v):
    s = ('%.3f' % v).rstrip('0').rstrip('.')
    return s if s not in ('-0', '') else '0'

def build_svg(path):
    tr = walk_tree(path)
    fills = {}
    paths = []
    xs, ys = [], []

    def walk(nodes):
        for n in nodes:
            if n.name.strip() == 'fild' and n.payload:
                fid, ft, model, val = parse_fild(n.payload)
                fills[fid] = color_to_rgb(model, val) if ft == 1 else None
            if n.name.startswith('LIST:obj'):
                scan_obj(n)
            if n.children:
                walk(n.children)

    def scan_obj(obj):
        loda = trfd = None
        def scan(ns):
            nonlocal loda, trfd
            for c in (ns or []):
                if c.name == 'loda' and loda is None and c.payload:
                    l = parse_loda_full(c.payload)
                    if l and l[2] == 3: loda = (c.payload, l)
                if c.name == 'trfd' and trfd is None and c.payload:
                    t = parse_trfd(c.payload)
                    if t: trfd = t[0]
                if c.children: scan(c.children)
        scan(obj.children)
        if loda is None: return
        pay, l = loda
        g = find_geom(l)
        if not g: return
        pts, types = parse_curve_geom(g)
        subs = decode_path(pts, types)
        if trfd is None: trfd = (1, 0, 0, 0, 1, 0)
        v0, v1, x0, v3, v4, y0 = trfd
        def tw(x, y):
            wx = v0 * (x / 254000.0) + v1 * (y / 254000.0) + x0
            wy = v3 * (x / 254000.0) + v4 * (y / 254000.0) + y0
            X = wx * MM; Y = -wy * MM
            xs.append(X); ys.append(Y)
            return X, Y
        d = []
        for sp in subs:
            for s in sp:
                if s[0] == 'Z': d.append('Z'); continue
                if s[0] == 'M':
                    X, Y = tw(s[1], s[2]); d.append('M%s %s' % (fmt(X), fmt(Y)))
                elif s[0] == 'L':
                    X, Y = tw(s[1], s[2]); d.append('L%s %s' % (fmt(X), fmt(Y)))
                elif s[0] == 'C':
                    X1, Y1 = tw(s[1], s[2]); X2, Y2 = tw(s[3], s[4]); X, Y = tw(s[5], s[6])
                    d.append('C%s %s %s %s %s %s' % (fmt(X1), fmt(Y1), fmt(X2), fmt(Y2), fmt(X), fmt(Y)))
        # fillId：loda argTypes 倒序配对，type==20 → fillId
        vals, chunks, x = l
        cnt = len(vals)
        fillId = 0
        for j in range(cnt):
            if vals[cnt - 1 - j] == 20 and len(chunks[j]) >= 4:
                fillId = struct.unpack_from('<I', chunks[j], 0)[0]; break
        fill = fills.get(fillId, '#000000') if fillId else '#000000'
        if fill is None: fill = 'none'
        paths.append((' '.join(d), fill))

    walk(tr)
    if not xs:
        return '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 100 100"></svg>'
    pad = 0.5
    minx, maxx = min(xs) - pad, max(xs) + pad
    miny, maxy = min(ys) - pad, max(ys) + pad
    w, h = maxx - minx, maxy - miny
    out = ['<svg xmlns="http://www.w3.org/2000/svg" viewBox="%s %s %s %s" width="%smm" height="%smm">' % (
        fmt(minx), fmt(miny), fmt(w), fmt(h), fmt(w), fmt(h))]
    out.append('<g fill-rule="evenodd">')
    for d, fill in paths:
        out.append('<path fill="%s" d="%s"/>' % (fill, d))
    out.append('</g></svg>')
    return '\n'.join(out)

if __name__ == '__main__':
    src, dst = sys.argv[1], sys.argv[2]
    svg = build_svg(src)
    open(dst, 'w', encoding='utf-8').write(svg)
    print('wrote', dst, len(svg), 'bytes, paths', svg.count('<path'))