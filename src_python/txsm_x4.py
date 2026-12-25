# -*- coding: utf-8 -*-
"""txsm（文本样式表）新版 → X4(1400) 的最小改写。

规则（经三份样本：【1700】60x90cm锦旗各一面、【2000】高档锦旗+锦盒 的
 源文件 ↔ 商用转换器输出 逐字节对拍得到）：

源 txsm 布局（1700 与 2000 相同）：
    0..20    头（2000 里若干 dword 为 0xffffffff 的空引用，原样保留）
    20..24   u32 = 13（样式种类数）→ 目标写 9
    24..36   常量段
    36..48   [版本号 1500/1700][0x100][0x100 × 对象序号]
    49..97   文本对象仿射矩阵（6 个 double）
    97..109  0
    113..117 常量 1
    113..117 u32  —— 目标里放到 [100:104]
    119..123 u32 json_len（大 JSON 长度）
    123..     大 JSON（character/paragraph/frame 样式表，丢弃）
    —— 以下为 json 之后的 "rest" 段 ——
    rest[0:4]   u32 A        → 目标 [106:110]
    rest[4:8]   u32 B        → 目标 [110:114] = 0x08000000 | B
    rest[8:10]  u16 C（未用）
    rest[10:14] u32 D        → 目标 [114:118]
    rest[14:20] 语言名 "CHC"（6B UTF-16LE 无终止）
    rest[20:24] u32 json1_len，其后 json1（空样式 JSON，丢弃）
    rest[24+j1:...] 可选第二个语言块：
        [+0:2] u16（低字节 b0 → 目标 80B 块的第 0 字节）
        [+2:4] 0xff3f
        [+4:6] u16 C2（未用）
        [+6:10] u32 D2（3）→ 目标块后写两次 u32(D2)
        [+10:16] 语言名（"CHC" / "ENU"）
        [+16:20] u32 json2_len，其后 json2
    第二个语言块之后（或 json1 之后）即 "尾部块"：
        [u32 n][n×8B 逐字符记录][u32 strlen][变宽字符串][0..3B 对齐 0]

目标 txsm（X4）布局：
    0..20  源 0..20（0xffffffff 原样保留）
    20..24 u32(9)
    24..36 源 24..36
    36..40 u32(1)
    40..44 u32(k)，k = 源[44:48] / 0x100（对象序号 1..）
    44..92 源矩阵 49..97
    92..96 u32(0)
    96..100 u32(1)
    100..104 源[117:121]
    104..106 u16(0)
    106..110 u32(A)
    110..114 u32(0x08000000 | B)
    114..118 u32(D)
    118..124 语言名 "CHC"
    —— 仅当源有第二个语言块（json2）时 ——
    124..204 80 字节默认字符样式块：
               [b0, 0x00, 0xff, 0x08] + 字体 id(4B) + weight(4B) + size(4B) + 模板[16:80]
               （字体/字号/字重取自 json2 的 character.farEast：font/size/weight，
                 字体 id 取文档字体表里同名 font 记录的头 4 字节）
    204..212 u32(D2) u32(D2)      （旧样本里为 3,3）
    212..218 源第二个语言块的语言名（"CHC"/"ENU"）
    —— 二者皆可 ——
    尾部块（源样透传；起始偏移直接由长度字段算得）
"""
import json
import struct

CHC = 'CHC'.encode('utf-16-le')   # 6 字节：43 00 48 00 43 00（无终止符）
ENU = 'ENU'.encode('utf-16-le')

# X4 默认字符样式块模板：偏移 0..16 会被逐对象的值覆盖，16..80 为固定内容
BLOCK_TEMPLATE = bytes.fromhex(
    '08 00 ff 08 50 0e 86 00 40 00 00 00 0f 13 08 00'
    '000000000000000000000000'
    '01000000'
    '000000000000f03f'
    '00000000000000000000000000000000'
    '0000000000000000'
    '000000000000f03f'
    '0000000000000000')
BLOCK_DEFAULT = BLOCK_TEMPLATE

JSON_OFF = 119     # 源 txsm 里大 JSON 的长度字段偏移（u32），JSON 本体在 123


def _check(a):
    if len(a) < 200 or a[16:20] != b'\x08\x00\x00\x00':
        raise ValueError('txsm: unexpected header')


def _tail_candidate(a, p):
    """尝试把 a[p:] 解析为尾部块 [u32 n][n×8][u32 slen][str][0..3 pad]。"""
    n = len(a)
    if p + 4 > n:
        return None
    cnt = struct.unpack_from('<I', a, p)[0]
    if cnt > 4096:
        return None
    q = p + 4 + cnt * 8
    if q + 4 > n:
        return None
    sl = struct.unpack_from('<I', a, q)[0]
    q += 4
    if sl > n - q:
        return None
    end = q + sl
    if n - end > 3:
        return None
    if a[end:].count(0) != len(a[end:]):
        return None
    return dict(off=p, cnt=cnt, slen=sl)


def find_tail(a, start):
    """从 start 起找第一个合法的尾部块（取最小的合法偏移）。"""
    for p in range(start, len(a) - 12):
        r = _tail_candidate(a, p)
        if r is not None:
            return r
    return None


def _font_of_name(fontmap, name):
    if not fontmap:
        return None
    if name in fontmap:
        return fontmap[name]
    # 容忍 @ 前缀差异
    for k, v in fontmap.items():
        if k.lstrip('@') == name.lstrip('@'):
            return v
    return None


def _make_block(b0, fontid, weight, size):
    blk = bytearray(BLOCK_TEMPLATE)
    blk[0] = b0
    if fontid is not None:
        blk[4:8] = fontid
    struct.pack_into('<I', blk, 8, weight)
    struct.pack_into('<I', blk, 12, size)
    return bytes(blk)


def txsm_x4(a, fontmap=None):
    """把新版 txsm 载荷改写为 X4(1400) 的 txsm 载荷。失败抛 ValueError。"""
    _check(a)
    json_len = struct.unpack_from('<I', a, JSON_OFF)[0]
    je = JSON_OFF + 4 + json_len
    rest = a[je:]
    if len(rest) < 24 or rest[14:20] != CHC:
        raise ValueError('txsm: unexpected rest layout')

    A, B = struct.unpack_from('<II', rest, 0)
    D = struct.unpack_from('<I', rest, 10)[0]
    j1 = struct.unpack_from('<I', rest, 20)[0]
    q = 24 + j1

    blk = None
    loc2 = None
    D2 = None
    if q + 20 <= len(rest) and rest[q + 2:q + 4] == b'\xff\x3f':
        b0 = rest[q]
        D2 = struct.unpack_from('<I', rest, q + 6)[0]
        loc2 = rest[q + 10:q + 16]
        j2len = struct.unpack_from('<I', rest, q + 16)[0]
        j2 = rest[q + 20:q + 20 + j2len]
        tail_off = je + q + 20 + j2len
        fontid = None
        weight = 0x40
        size = 0
        try:
            ch = json.loads(j2.decode('utf-8', 'ignore')).get('character', {})
            fe = ch.get('farEast') or {}
            fname = fe.get('font')
            if fname:
                fontid = _font_of_name(fontmap, fname)
            if fe.get('weight') is not None:
                weight = int(fe['weight'])
            if fe.get('size') is not None:
                size = int(fe['size'])
        except Exception:
            pass
        blk = _make_block(b0, fontid, weight, size)
    else:
        tail_off = je + q

    tail = _tail_candidate(a, tail_off)
    if tail is None:
        tail = find_tail(a, je + q)
    if tail is None:
        raise ValueError('txsm: tail block not found')
    tail_off = tail['off']

    out = bytearray()
    out += a[0:20]
    out += struct.pack('<I', 9)
    out += a[24:36]
    out += struct.pack('<I', 1)
    k = struct.unpack_from('<I', a, 44)[0] // 0x100
    out += struct.pack('<I', k if k else 1)
    out += a[49:97]
    out += struct.pack('<II', 0, 1)
    out += a[113:117]
    out += b'\x00\x00'
    out += struct.pack('<I', A)
    out += struct.pack('<I', 0x08000000 | B)
    out += struct.pack('<I', D)
    out += CHC
    if blk is not None:
        out += blk
        out += struct.pack('<II', D2, D2)
        out += loc2
    out += a[tail_off:]
    return bytes(out)


if __name__ == '__main__':
    a = open('txsm_src.bin', 'rb').read()
    b = open('txsm_tgt.bin', 'rb').read()
    got = txsm_x4(a, {'方正黑体简体': bytes.fromhex('500e8600')})
    padded = got + (b'\x00' if len(got) & 1 else b'')
    print('sample1: logical len', len(got), 'doc payload', len(padded), 'ref', len(b),
          'MATCH' if padded == b else 'DIFF')
    if padded != b:
        for i in range(min(len(padded), len(b))):
            if padded[i] != b[i]:
                print('  first diff at', i, padded[i:i + 8].hex(' '), b[i:i + 8].hex(' '))
                break
