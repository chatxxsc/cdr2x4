"""loda record: [size][cnt][pA=20][pB][tag] + offsets[cnt+1] + vals[cnt] + chunks[cnt]

The converter rewrites a few of these records (style/description bags).  The
transform below was derived empirically from the two sample pairs.
"""
import struct

ZERO4 = b'\x00\x00\x00\x00'
K43_TAG = b'\x01\x0c\x00\x00'


def parse_loda(b):
    if len(b) < 20:
        return None
    size, cnt, pA, pB, x = struct.unpack_from('<5I', b, 0)
    if pA != 20 or pB != 20 + 4 * (cnt + 1):
        return None
    if size > len(b) or cnt < 0 or cnt > 4096:
        return None
    sub = list(struct.unpack_from('<%dI' % (cnt + 1), b, pA))
    if sub[-1] != size:
        return None
    vals = list(struct.unpack_from('<%dI' % cnt, b, pB))
    chunks = [b[sub[i]:sub[i + 1]] for i in range(cnt)]
    if any(len(c) < 0 for c in chunks) or sub != sorted(sub):
        return None
    return dict(size=size, cnt=cnt, x=x, vals=vals, chunks=chunks)


def build_loda(vals, chunks, x):
    cnt = len(vals)
    pB = 20 + 4 * (cnt + 1)
    off = pB + 4 * cnt
    offs = []
    for c in chunks:
        offs.append(off)
        off += len(c)
    size = off
    offs.append(size)
    out = bytearray(struct.pack('<5I', size, cnt, 20, pB, x))
    out += struct.pack('<%dI' % (cnt + 1), *offs)
    out += struct.pack('<%dI' % cnt, *vals)
    for c in chunks:
        out += c
    return bytes(out)


def is_json(c):
    if len(c) < 9:
        return False
    a, b = struct.unpack_from('<II', c, 0)
    return a == 1 and b == len(c) - 8 and c[8:9] == b'{'


def loda_x4(pay):
    """Convert a source (1700/1800) loda payload to its X4 form."""
    p = parse_loda(pay)
    if p is None:
        return pay
    vals = list(p['vals'])
    chunks = list(p['chunks'])
    x = p['x']
    d = dict(zip(vals, chunks))

    def emit(pairs):
        pairs.sort(key=lambda kv: kv[0])
        return build_loda([k for k, _ in pairs], [c for _, c in pairs], x)

    if 201 in d:
        if x == 0:
            # JSON blobs -> zero ; 201 is renamed to 12000 (overrides existing 12000)
            out = {}
            for k, c in zip(vals, chunks):
                out[12000 if k == 201 else k] = ZERO4 if is_json(c) else c
            out[12000] = ZERO4 if is_json(d[201]) else d[201]
            return emit(list(out.items()))

        if x == 3:
            j = next((k for k in vals if is_json(d[k])), None)
            if j == 12000 and 201 in d:
                # P4: JSON@12000 -> 零4; 201 删除; 几何块(40000)尾部补 8 个 0
                pairs = [(k, c) for k, c in zip(vals, chunks) if k != 201]
                big = 40000 if 40000 in d else max(
                    (k for k in d if k != 12000 and not is_json(d[k])), key=lambda k: len(d[k]))
                pairs = [(k, (ZERO4 if k == 12000 else (c + b'\0' * 8 if k == big else c)))
                         for k, c in pairs]
                return emit(pairs)
            if j == 100 and 12000 in d and not is_json(d[12000]) and len(d[201]) == 4:
                # P2: JSON@100 <- 201's value ; outline blob @12000 gets +8 zero bytes
                pairs = [(k, c) for k, c in zip(vals, chunks) if k != 201]
                pairs = [(k, (d[201] if k == 100 else (c + b'\0' * 8 if k == 12000 else c)))
                         for k, c in pairs]
                return emit(pairs)
            if j == 30 and len(d[201]) > 4:
                # P3: chain shift (100 -> 30), outline blob from 201 -> 100 (+8)
                pairs = [(k, c) for k, c in zip(vals, chunks) if k != 201]
                pairs = [(k, (d[100] if k == 30 else (d[201] + b'\0' * 8 if k == 100 else c)))
                         for k, c in pairs]
                return emit(pairs)
            if j == 20 and len(d[100]) > 4 and len(d[201]) == 4 and 12000 not in d:
                # P1: JSON@20 -> zero ; outline blob @100 (+8) ; 201 -> 12000
                pairs = []
                for k, c in zip(vals, chunks):
                    if k == 20:
                        c = ZERO4
                    elif k == 100:
                        c = c + b'\0' * 8
                    elif k == 201:
                        k = 12000
                    pairs.append((k, c))
                return emit(pairs)

        if x in (4, 5):
            j = next((k for k in vals if is_json(d[k])), None)
            if j == 100 and 201 in d and 12000 in d:
                # P5: JSON@100 丢弃 -> 100 <- 201 ; 201 删除 ; 其余(含 12000 的 8B 块)原样
                pairs = [(k, (d[201] if k == 100 else c))
                         for k, c in zip(vals, chunks) if k != 201]
                return emit(pairs)
            if j == 30 and len(d[201]) > 4:
                pairs = [(k, c) for k, c in zip(vals, chunks) if k != 201]
                pairs = [(k, (d[100] if k == 30 else (d[201] if k == 100 else c)))
                         for k, c in pairs]
                return emit(pairs)

        # generic: JSON -> zero4 ; 201 -> 12000 (overrides existing 12000)
        out = {}
        for k, c in zip(vals, chunks):
            out[12000 if k == 201 else k] = ZERO4 if is_json(c) else c
        out[12000] = ZERO4 if is_json(d[201]) else d[201]
        return emit(list(out.items()))

    # no 201: insert (12000, zero) and a zero chunk right before the outline block (K43)
    if 201 not in d and 12000 not in d:
        idx = next((i for i, c in enumerate(chunks) if c[:4] == K43_TAG), None)
        if idx is not None:
            chunks2 = chunks[:idx] + [ZERO4] + chunks[idx:]
            vals2 = sorted(vals + [12000])
            return build_loda(vals2, chunks2, x)

    return pay