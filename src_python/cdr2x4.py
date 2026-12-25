"""Minimal reproduction of the 'CDR -> X4 (1400)' downgrade performed by
`64位CDR版本转换器351.exe` (佛山芃程科技 / cdrviewer.com).

Input : a CorelDRAW source .cdr (ZIP) with version >= 1700 (CDRH/CDRJ/...)
Output: an X4-style .cdr (CDRE / 1400) reconstructed from the source

This prototype implements the format rules recovered black-box from two
(source, manually-exported X4) sample pairs.
"""
import zipfile, zlib, struct, sys, os

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from cdr_common import walk_tree, leaf_ids, inflate_blobs, find_doc, parse_target_flat, unpack_descriptor
from loda_lib import loda_x4
from txsm_x4 import txsm_x4

TARGET_VER_BYTES = b'\x78\x05'            # vrsn = 0x0578 = 1400
TARGET_CDR_FORM = b'CDRE'


# --------------------------------------------------------------------------- #
# bmpt container
# --------------------------------------------------------------------------- #
def build_bmpt(bmpt_children, bitmaps_dat):
    out = bytearray(b'LIST' + b'\x00\x00\x00\x00' + b'bmpt')
    index = []
    for i, ch in enumerate(bmpt_children):
        A, B, C, D = unpack_descriptor(ch['payload'])
        data = bitmaps_dat[C:C + B]
        assert len(data) == B, (len(data), B)
        out += b'bmp ' + struct.pack('<I', i + 1) + data
        index.append(B)
    blob = bytes(out)
    aux = struct.pack('<I', len(blob) - 8) + b''.join(struct.pack('<I', n) for n in index)
    return blob, aux


# --------------------------------------------------------------------------- #
# doc record stream
# --------------------------------------------------------------------------- #
class Rec:
    __slots__ = ('name', 'kind', 'payload', 'children', 'seq', 'span')

    def __init__(self, name, kind='leaf'):
        self.name = name
        self.kind = kind           # 'leaf' | 'list' | 'list_stlt'
        self.payload = b''
        self.children = []
        self.seq = -1
        self.span = 0


def build_target_tree(tree):
    out = []
    for n in tree:
        if n['name'] in ('fver', 'vrsn', 'LIST:bmpt'):
            continue
        r = _conv(n)
        if r is not None:
            out.append(r)
    return out


def _conv(n):
    if n['children'] is None:
        if n['name'] == 'spid':
            return None
        if n['name'] == 'stlt':
            r = Rec('stlt', 'list_stlt')
            r.payload = n['payload']
            return r
        r = Rec(n['name'], 'leaf')
        r.payload = n['payload']
        return r
    r = Rec(n['name'][5:], 'list')
    r.children = [k for k in (_conv(c) for c in n['children']) if k is not None]
    return r


def collect(node, acc):
    acc.append(node)
    for c in node.children:
        collect(c, acc)
    return acc


def resolve(desc, pools):
    A, B, C, D = unpack_descriptor(desc)
    if A == 0xffffffff:
        return struct.pack('<I', C)
    if A in pools:
        return pools[A][C:C + B]
    raise ValueError('unknown pool A=%d' % A)


def transform(rec_name, pay, ctx):
    """Per-record payload patching done by the converter (trfd / loda / txsm)."""
    if rec_name == 'trfd' and len(pay) >= 32:
        # 2 fields: build/target version 1740 -> 1300 and flags 56 -> 0
        b = bytearray(pay)
        struct.pack_into('<I', b, 24, 1300)
        struct.pack_into('<I', b, 28, 0)
        return bytes(b)
    if rec_name == 'loda':
        return loda_x4(pay)
    if rec_name == 'txsm':
        return txsm_x4(pay, ctx.get('fonts') if ctx else None)
    return pay


def emit_doc(roots, pools, ctx=None):
    flat = []
    for r in roots:
        collect(r, flat)
    for i, r in enumerate(flat):
        r.seq = i
    # resolve (and transform) the payload of every leaf-like node first
    for r in flat:
        if r.kind in ('leaf', 'list_stlt'):
            r.payload = transform(r.name, resolve(r.payload, pools), ctx)

    def measure(r):
        if r.kind == 'leaf':
            r.span = 8 + len(r.payload) + (len(r.payload) & 1)
        elif r.kind == 'list_stlt':
            r.span = 12 + len(r.payload) + (len(r.payload) & 1)
        else:
            r.span = 12 + sum(measure(c) for c in r.children)
        return r.span
    for r in roots:
        measure(r)

    doc = bytearray()
    table = []

    def write(r):
        if r.kind in ('leaf', 'list_stlt'):
            pay = r.payload
            body = pay + (b'\x00' if len(pay) & 1 else b'')
            if r.kind == 'leaf':
                doc.extend(r.name.encode('latin1'))
                doc.extend(struct.pack('<I', r.seq))
                table.append(len(pay))
            else:
                doc.extend(b'LIST')
                doc.extend(struct.pack('<I', r.seq))
                doc.extend(r.name.encode('latin1'))
                table.append(len(pay) + 4)
            doc.extend(body)
        else:
            doc.extend(b'LIST')
            doc.extend(struct.pack('<I', r.seq))
            doc.extend(r.name.encode('latin1'))
            table.append(4 + sum(c.span for c in r.children))
            for c in r.children:
                write(c)

    for r in roots:
        write(r)
    return bytes(doc), b''.join(struct.pack('<I', v) for v in table), flat


# --------------------------------------------------------------------------- #
# riffData.cdr wrapper
# --------------------------------------------------------------------------- #
def cpng(raw):
    z = zlib.compressobj(6, zlib.DEFLATED, 15, 8, zlib.Z_DEFAULT_STRATEGY)
    c = z.compress(raw) + z.flush()
    return b'CPng' + b'\x01\x00\x04\x00' + c


def cmpr_container(raw1, raw2):
    c1 = cpng(raw1)
    c2 = cpng(raw2)
    body = struct.pack('<4I', len(c1), len(raw1), len(c2), len(raw2))
    inner = body + c1 + c2
    return b'LIST' + struct.pack('<I', len(inner) + 4) + b'cmpr' + inner


def build_riffdata(bmpt_blob, aux, doc, table):
    body = bytearray(b'RIFF' + b'\x00\x00\x00\x00' + TARGET_CDR_FORM)
    body += b'vrsn' + struct.pack('<I', 2) + TARGET_VER_BYTES
    for raw1, raw2 in ((bmpt_blob, aux), (doc, table)):
        c = cmpr_container(raw1, raw2)
        body += c
        if len(c) & 1:
            body += b'\x00'
    struct.pack_into('<I', body, 4, len(body) - 8)
    return bytes(body)


def build_fontmap(roots, pools):
    """font 记录：头 18 字节（前 4 字节是字体 id），18 起为 UTF-16LE 名称。"""
    out = {}
    stack = list(roots)
    while stack:
        r = stack.pop()
        stack.extend(r.children)
        if r.name == 'font':
            try:
                p = resolve(r.payload, pools)
            except Exception:
                continue
            if len(p) > 20:
                name = p[18:].decode('utf-16-le', 'ignore').split('\x00')[0]
                if name and name not in out:
                    out[name] = p[:4]
    return out


# --------------------------------------------------------------------------- #
def convert(src_path, out_path=None):
    z = zipfile.ZipFile(src_path)
    root = z.read('content/root.dat')
    tree = walk_tree(root)
    pools = {
        1: z.read('content/data/data1.dat'),
        2: z.read('content/data/masterPage.dat'),
        3: z.read('content/data/page1.dat'),
    }
    bitmaps = b''
    if 'content/data/Bitmaps.dat' in z.namelist():
        bitmaps = z.read('content/data/Bitmaps.dat')
    bmpt_children = []
    for n in tree:
        if n['name'] == 'LIST:bmpt':
            bmpt_children = n['children']
    bmpt_blob, aux = build_bmpt(bmpt_children, bitmaps)
    roots = build_target_tree(tree)
    ctx = {'fonts': build_fontmap(roots, pools)}
    doc, table, flat = emit_doc(roots, pools, ctx)
    riff = build_riffdata(bmpt_blob, aux, doc, table)
    return dict(riff=riff, doc=doc, table=table, bmpt=bmpt_blob, aux=aux, flat=flat)


if __name__ == '__main__':
    for sp, dp in [(r"F:\Temp\Zworld\60x90cm锦旗各一面.cdr", r"F:\Temp\Zworld\60x90cm锦旗各一面.X4.cdr"),
                   (r"F:\Temp\Zworld\10.28锦旗.cdr", r"F:\Temp\Zworld\10.28锦旗.X4.cdr")]:
        res = convert(sp)
        rb = inflate_blobs(dp)
        doc_ref = find_doc(rb)
        tab_ref = [b for b in rb if b is not doc_ref][-1]
        print("=" * 70)
        print(dp.split('\\')[-1])
        for nm, a, b in (('bmpt', res['bmpt'], rb[0]), ('aux', res['aux'], rb[1]),
                         ('doc', res['doc'], doc_ref), ('table', res['table'], tab_ref)):
            same = a == b
            n = min(len(a), len(b))
            pre = next((i for i in range(n) if a[i] != b[i]), n)
            print("  %-6s len %d vs %d  %s  first_diff=%d" % (nm, len(a), len(b), 'SAME' if same else 'DIFF', pre))
