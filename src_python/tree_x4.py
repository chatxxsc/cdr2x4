# -*- coding: utf-8 -*-
"""X4 doc 流的嵌套树（与 rust tree.rs walk_tree 同构）→ Node(name, payload, children)。"""
import struct, sys, os
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from cdr_common import inflate_blobs, find_doc


class Node:
    __slots__ = ('name', 'payload', 'children')

    def __init__(self, name, payload=None, children=None):
        self.name = name; self.payload = payload; self.children = children

    def __repr__(self):
        return 'Node(%s, %d ch)' % (self.name, len(self.children or []))


def walk_tree(path):
    blobs = inflate_blobs(path)
    doc = find_doc(blobs)
    tab = [x for x in blobs if x is not doc][-1]
    sizes = list(struct.unpack('<%dI' % (len(tab) // 4), tab))
    pos = [0]

    def rec(end):
        out = []
        while pos[0] + 8 <= end:
            p = pos[0]
            cid = doc[p:p + 4]
            sz = sizes.pop(0) if sizes else 0
            if cid == b'LIST':
                form = doc[p + 8:p + 12].decode('latin1')
                if form == 'stlt':
                    pay = doc[p + 12:p + 12 + sz - 4]
                    out.append(Node('stlt', pay, None))
                    pos[0] = p + 12 + (sz - 4) + ((sz - 4) & 1)
                else:
                    pos[0] = p + 12
                    ch = rec(pos[0] + sz - 4)
                    out.append(Node('LIST:' + form, None, ch))
                    pos[0] = p + 8 + sz + (sz & 1)
            else:
                pay = doc[p + 8:p + 8 + sz]
                out.append(Node(cid.decode('latin1'), pay, None))
                pos[0] = p + 8 + sz + (sz & 1)
        return out

    return rec(len(doc))


def outline(nodes, depth=0, maxdepth=3, maxkids=12):
    for i, n in enumerate(nodes):
        if depth <= maxdepth:
            extra = ''
            if n.name == 'LIST:obj' or n.name == 'LIST:gobj':
                # 概要：子记录名序列
                names = [c.name for c in (n.children or [])]
                extra = ' [' + ','.join(names[:14]) + ']'
            print('  ' * depth + '%d %s (%d)' % (i, n.name, len(n.children or [])) + extra)
        if n.children and depth < maxdepth:
            outline(n.children, depth + 1, maxdepth, maxkids)


if __name__ == '__main__':
    tr = walk_tree(sys.argv[1])
    outline(tr, 0, int(sys.argv[2]) if len(sys.argv) > 2 else 2)