# -*- coding: utf-8 -*-
"""把 X4 目标（或重建结果）的 doc 流按大小表递归展开为 [(name, payload|None)]。"""
import sys, os, struct

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from cdr_common import inflate_blobs, find_doc


def flatten_x4(path):
    blobs = inflate_blobs(path)
    doc = find_doc(blobs)
    tab = [x for x in blobs if x is not doc][-1]
    sizes = list(struct.unpack('<%dI' % (len(tab) // 4), tab))
    out = []
    it = iter(sizes)
    # 用显式栈按字节推进
    pos = 0
    n = len(doc)

    def walk(end):
        nonlocal pos
        while pos < end:
            cid = doc[pos:pos + 4]
            sz = next(it)
            if cid == b'LIST':
                form = doc[pos + 8:pos + 12].decode('latin1')
                out.append(('LIST:' + form, None))
                if form == 'stlt ' or form == 'stlt':
                    pay = doc[pos + 12:pos + 12 + sz - 4]
                    out[-1] = ('stlt', pay)
                    pos += 12 + (sz - 4) + ((sz - 4) & 1)
                else:
                    pos += 12
                    walk(pos + sz - 4)
            else:
                pay = doc[pos + 8:pos + 8 + sz]
                out.append((cid.decode('latin1'), pay))
                pos += 8 + sz + (sz & 1)

    walk(n)
    return out


if __name__ == '__main__':
    import loda_lib as L
    from probe_loda_prof3 import kinds_str
    for path in sys.argv[1:]:
        print('#' * 10, os.path.basename(path))
        for i, (n, pay) in enumerate(flatten_x4(path)):
            if n == 'loda':
                p = L.parse_loda(pay) or L.parse_loda(pay[:-1])
                print('  %3d %s' % (i, kinds_str(p) if p else 'parsefail %d' % len(pay)))