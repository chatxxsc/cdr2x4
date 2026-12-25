# -*- coding: utf-8 -*-
"""x4_pack —— 把 cdr2x4.convert() 的产物打成一个 X4(1400) 的 .cdr 包。

包结构（来自两对样本的对拍结论）：
    content/riffData.cdr        stored   ← convert()['riff']
    mimetype                    stored   ← 常量 "application/x-vnd.corel.draw.document+zip"
    font/*  embed/*             deflate  ← 源包内同名条目原样拷贝（按源顺序）
    metadata/thumbnails/*.bmp   deflate  ← previews/*.png 解码成 24 位 BGR 自底向上 BMP
    metadata/textinfo.xml       deflate  ← META-INF/textinfo.xml 原文
    metadata/metadata.xml       deflate  ← x4_meta.transform(META-INF/metadata.xml)
    links.xml                   deflate  ← META-INF/links.xml 原文
    metadata/container.xml      deflate  ← META-INF/container.xml 原文

zip 容器写法模仿参考文件：flag=0x0808（bit3 数据描述符 + UTF-8 文件名），
stored 条目 version-needed=0，deflate 条目 version-needed=20，无 extra，
本地头 crc/大小为 0，条目数据后跟 16 字节数据描述符（crc, csize, 0）。
（参考文件里 deflate 流不是 zlib 默认参数产出的，压缩字节数会略有出入，
  但解压结果逐字节一致。）
"""
import struct
import sys
import zipfile
import zlib

from cdr2x4 import convert
from x4_meta import transform

MIMETYPE_X4 = b"application/x-vnd.corel.draw.document+zip"


# ---------------------------------------------------------------- PNG -> BMP
def png_decode(d):
    """只支持 8 位 RGB(ct=2)/RGBA(ct=6)/灰度(ct=0) 非隔行 PNG。返回 (w, h, bpp, 像素字节)。"""
    if d[:8] != b"\x89PNG\r\n\x1a\n":
        raise ValueError("not png")
    o = 8
    idat = b""
    w = h = ct = None
    while o < len(d):
        L = struct.unpack_from(">I", d, o)[0]
        t = d[o + 4:o + 8]
        c = d[o + 8:o + 8 + L]
        o += 12 + L
        if t == b"IHDR":
            w, h, bd, ct, _, _, il = struct.unpack(">IIBBBBB", c)
            if bd != 8 or il != 0 or ct not in (0, 2, 6):
                raise ValueError("unsupported png: bd=%d ct=%d il=%d" % (bd, ct, il))
        elif t == b"IDAT":
            idat += c
        elif t == b"IEND":
            break
    if ct is None:
        raise ValueError("no IHDR")
    raw = zlib.decompress(idat)
    bpp = {0: 1, 2: 3, 6: 4}[ct]
    stride = w * bpp
    out = bytearray()
    prev = bytearray(stride)
    p = 0
    for _ in range(h):
        f = raw[p]
        p += 1
        line = bytearray(raw[p:p + stride])
        p += stride
        if f == 1:
            for i in range(bpp, stride):
                line[i] = (line[i] + line[i - bpp]) & 255
        elif f == 2:
            for i in range(stride):
                line[i] = (line[i] + prev[i]) & 255
        elif f == 3:
            for i in range(stride):
                a = line[i - bpp] if i >= bpp else 0
                line[i] = (line[i] + ((a + prev[i]) >> 1)) & 255
        elif f == 4:
            for i in range(stride):
                a = line[i - bpp] if i >= bpp else 0
                b = prev[i]
                c = prev[i - bpp] if i >= bpp else 0
                pa, pb, pc = abs(b - c), abs(a - c), abs(a + b - 2 * c)
                pr = a if (pa <= pb and pa <= pc) else (b if pb <= pc else c)
                line[i] = (line[i] + pr) & 255
        out += line
        prev = line
    return w, h, bpp, bytes(out)


def png_to_bmp(png_bytes):
    w, h, bpp, px = png_decode(png_bytes)
    rows = []
    for y in range(h - 1, -1, -1):
        base = y * w * bpp
        r = bytearray()
        for x in range(w):
            if bpp >= 3:
                r += bytes((px[base + x * bpp + 2], px[base + x * bpp + 1], px[base + x * bpp]))
            else:
                v = px[base + x]
                r += bytes((v, v, v))
        r += b"\0" * (-len(r) % 4)
        rows.append(bytes(r))
    pix = b"".join(rows)
    hdr = (b"BM" + struct.pack("<IHHI", 54 + len(pix), 0, 0, 54)
           + struct.pack("<IiiHHIIiiII", 40, w, h, 1, 24, 0, len(pix), 0, 0, 0, 0))
    return hdr + pix


# ---------------------------------------------------------------- 条目组装
def build_entries(src_path):
    """返回 [(name, data, method)], method: 0=stored, 8=deflate。"""
    zs = zipfile.ZipFile(src_path)
    names = zs.namelist()
    conv = convert(src_path)

    entries = [("content/riffData.cdr", conv["riff"], 0),
               ("mimetype", MIMETYPE_X4, 0)]
    # 字体表 / 嵌入字体：原样拷贝，保持源顺序
    for n in names:
        if n.startswith("font/") or n.startswith("embed/"):
            entries.append((n, zs.read(n), 8))
    # 缩略图：previews/*.png -> metadata/thumbnails/*.bmp
    for n in names:
        if n.startswith("previews/") and n.lower().endswith(".png") and "/" not in n[len("previews/"):]:
            base = n.rsplit("/", 1)[1][:-4]
            entries.append(("metadata/thumbnails/" + base + ".bmp", png_to_bmp(zs.read(n)), 8))
    # 元数据 / 链接 / 容器
    entries.append(("metadata/textinfo.xml", zs.read("META-INF/textinfo.xml"), 8))
    entries.append(("metadata/metadata.xml",
                    transform(zs.read("META-INF/metadata.xml").decode("utf-8")).encode("utf-8"), 8))
    entries.append(("links.xml", zs.read("META-INF/links.xml"), 8))
    entries.append(("metadata/container.xml", zs.read("META-INF/container.xml"), 8))
    return entries


# ---------------------------------------------------------------- zip 写出
def _deflate(data):
    c = zlib.compressobj(6, zlib.DEFLATED, -15)
    return c.compress(data) + c.flush()


def _dos_time(y, mo, d, h, mi, s):
    return ((y - 1980) << 9 | mo << 5 | d), (h << 11 | mi << 5 | (s // 2))


def write_cdr(entries, out_path, when=None):
    """when = (y, mo, d, h, mi, s)；缺省用当前本地时间。"""
    import time
    if when is None:
        t = time.localtime()
        when = (t.tm_year, t.tm_mon, t.tm_mday, t.tm_hour, t.tm_min, t.tm_sec)
    dtime, ddate = _dos_time(*when)
    body = bytearray()
    cd = bytearray()
    for name, data, method in entries:
        nb = name.encode("utf-8")
        crc = zlib.crc32(data) & 0xffffffff
        payload = data if method == 0 else _deflate(data)
        csize = len(payload)
        ver = 20 if method == 8 else 0
        off = len(body)
        body += struct.pack("<4sHHHHHIIIHH", b"PK\x03\x04", ver, 0x0808, method,
                            dtime, ddate, 0, 0, 0, len(nb), 0) + nb + payload
        body += struct.pack("<4sIII", b"PK\x07\x08", crc, csize, 0)
        cd += struct.pack("<4sHHHHHHIIIHHHHHII", b"PK\x01\x02", 0, 0, 0x0808, method,
                          dtime, ddate, crc, csize, len(data), len(nb), 0, 0, 0, 0, 0, off) + nb
    eocd = struct.pack("<4sHHHHIIH", b"PK\x05\x06", 0, 0, len(entries), len(entries),
                       len(cd), len(body), 0)
    with open(out_path, "wb") as f:
        f.write(body + cd + eocd)
    return out_path


def build(src_path, out_path):
    return write_cdr(build_entries(src_path), out_path)


if __name__ == "__main__":
    src = sys.argv[1]
    out = sys.argv[2] if len(sys.argv) > 2 else src.rsplit(".", 1)[0] + ".rebuilt.X4.cdr"
    build(src, out)
    print("written", out)