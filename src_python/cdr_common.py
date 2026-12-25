"""Shared low-level CDR helpers for the X4 down-converter prototype (no side effects on import)."""
import zipfile, zlib, struct


def inflate_blobs(path):
    """Return the raw (inflated) CPng blobs of content/riffData.cdr in file order."""
    z = zipfile.ZipFile(path)
    b = z.read('content/riffData.cdr')
    out = []
    pos = 0
    while True:
        j = b.find(b'CPng', pos)
        if j < 0:
            break
        d = zlib.decompressobj()
        raw = d.decompress(b[j + 8:])
        out.append(raw)
        pos = j + 4
    return out


def find_doc(blobs):
    for b in blobs:
        if b[:20].find(b'doc ') > 0:
            return b
    return None


def leaf_ids(root):
    ids = set()
    p = 12
    while p + 8 <= len(root):
        cid = root[p:p + 4]
        sz = struct.unpack_from('<I', root, p + 4)[0]
        ids.add(cid)
        if cid == b'LIST':
            ids.add(root[p + 8:p + 12])
            p += 12
        else:
            p += 8 + sz + (sz & 1)
    return ids - {b'LIST'}


def walk_tree(root):
    """Parse root.dat into a nested node tree.

    node = dict(name='loda'|'LIST:doc ', payload=bytes|None, children=[...])
    """
    def rec(a, e):
        nodes = []
        p = a
        while p + 8 <= e:
            cid = root[p:p + 4]
            sz = struct.unpack_from('<I', root, p + 4)[0]
            if cid == b'LIST':
                form = root[p + 8:p + 12]
                node = dict(name='LIST:' + form.decode('latin1'), payload=None, children=None)
                node['children'] = rec(p + 12, min(p + 8 + sz, e))
                nodes.append(node)
                p = p + 8 + sz + (sz & 1)
            else:
                nodes.append(dict(name=cid.decode('latin1'), payload=root[p + 8:p + 8 + sz], children=None))
                p = p + 8 + sz + (sz & 1)
        return nodes
    return rec(12, len(root))


def parse_target_flat(doc, ids):
    cands = []
    for p in range(len(doc) - 8):
        w = doc[p:p + 4]
        if w == b'LIST':
            seq = struct.unpack_from('<I', doc, p + 4)[0]
            if seq < 100000:
                cands.append((p, 'LIST:' + doc[p + 8:p + 12].decode('latin1'), seq, 12))
        elif w in ids:
            seq = struct.unpack_from('<I', doc, p + 4)[0]
            if seq < 100000:
                cands.append((p, w.decode('latin1'), seq, 8))
    recs = []
    expect = 0
    for (p, name, seq, hdr) in cands:
        if seq == expect:
            recs.append(dict(pos=p, name=name, seq=seq, hdr=hdr))
            expect += 1
    n = len(recs)
    for i, r in enumerate(recs):
        r['pay'] = (recs[i + 1]['pos'] if i + 1 < n else len(doc)) - (r['pos'] + r['hdr'])
    return recs


def unpack_descriptor(pay16):
    return struct.unpack('<4I', pay16)