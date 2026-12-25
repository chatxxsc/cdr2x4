# -*- coding: utf-8 -*-
"""META-INF/metadata.xml (新版, 1700/1800) -> metadata/metadata.xml (X4, 1400) 文本变换。

规则来自两对样本的逐行对拍（见 样本对分析_X4转换复现.md / 本轮原型测试）：
  1. 去掉元素名/属性名上的命名空间前缀（cdrinfo:, cdr:, crl:, cdt:, inEff:, inObj:,
     inTxt:, inFill:, inOtl:, inCrv:, inClr:, rect:），但 xmlns:inEff/inObj/inTxt/
     inFill/inOtl 这些"声明本身"保留原样；
  2. 去前缀后不再使用的 xmlns 声明（inCrv / rect / inClr）整段删掉；
  3. rdf:Description 上追加默认命名空间 xmlns="http://namespace.corel.com/Cdr/metadata"；
  4. 自闭合标签 `<x />` 写成 `<x/>`；
  5. OLELinked/OLEEmbedded、SymbolDefinitions/SymbolInstances 两组合并成嵌套结构；
  6. 取值改写：CoreVersion/AppVersion -> 1400，ProductName -> CorelDRAW X4，
     LastAuthor -> cdrviewer.com；
  7. 文件末尾不留换行。
"""
import re

PREFIXES = ("cdrinfo", "cdr", "crl", "cdt", "inEff", "inObj", "inTxt", "inFill",
            "inOtl", "inCrv", "inClr", "rect")
_P = "|".join(PREFIXES)

DEFAULT_NS = 'xmlns="http://namespace.corel.com/Cdr/metadata"'


def _pair_to_group(text, outer, a, b, ind):
    """<inObj:A>x</inObj:A>\n<inObj:B>y</inObj:B>  ->  <outer>\n<ind><a>x</a><b>y</b>\n</outer>"""
    pat = re.compile(
        r"<(?:" + _P + r"):" + a + r">(.*?)</(?:" + _P + r"):" + a + r">\n"
        r"[ \t]*<(?:" + _P + r"):" + b + r">(.*?)</(?:" + _P + r"):" + b + r">")
    def repl(m):
        return ("<" + outer + ">\n" + ind + "    <" + a + ">" + m.group(1) + "</" + a + ">"
                "<" + b + ">" + m.group(2) + "</" + b + ">\n" + ind + "</" + outer + ">")
    return pat.sub(repl, text), ind


def transform(src_text: str) -> str:
    t = src_text.replace("\r\n", "\n")
    if t.endswith("\n"):
        t = t[:-1]

    # 3) Description 行追加默认命名空间
    def _desc(m):
        return m.group(0)[:-1] + " " + DEFAULT_NS + ">"
    t = re.sub(r"<rdf:Description[^>]*>", _desc, t, count=1)

    # 5) OLE / Symbol 合并（缩进 16 空格，内层 20 空格）
    t = re.sub(
        r"(?P<ind>[ ]*)<(?:" + _P + r"):OLELinked>(?P<a>[^<]*)</(?:" + _P + r"):OLELinked>\n"
        r"[ ]*<(?:" + _P + r"):OLEEmbedded>(?P<b>[^<]*)</(?:" + _P + r"):OLEEmbedded>",
        lambda m: "%s<OLE>\n%s    <Linked>%s</Linked><Embedded>%s</Embedded>\n%s</OLE>"
                  % (m.group("ind"), m.group("ind"), m.group("a"), m.group("b"), m.group("ind")),
        t)
    t = re.sub(
        r"(?P<ind>[ ]*)<(?:" + _P + r"):SymbolDefinitions>(?P<a>[^<]*)</(?:" + _P + r"):SymbolDefinitions>\n"
        r"[ ]*<(?:" + _P + r"):SymbolInstances>(?P<b>[^<]*)</(?:" + _P + r"):SymbolInstances>",
        lambda m: "%s<Symbol>\n%s    <Definitions>%s</Definitions><Instances>%s</Instances>\n%s</Symbol>"
                  % (m.group("ind"), m.group("ind"), m.group("a"), m.group("b"), m.group("ind")),
        t)

    # 2) 删除不再使用的 xmlns 声明
    for ns in ("xmlns:inCrv", "xmlns:rect", "xmlns:inClr"):
        t = re.sub(r'\s' + ns + r'="[^"]*"', "", t)

    # 1) 去前缀（标签名与属性名）
    t = re.sub(r"</?(?:" + _P + r"):",
               lambda m: "</" if m.group(0).startswith("</") else "<", t)
    t = re.sub(r'([\s])(?:' + _P + r'):(?=[A-Za-z_])', r"\1", t)

    # 4) 自闭合标签
    t = re.sub(r"\s*/>", "/>", t)

    # 4b) 去前缀后的元素改名：FillInfo -> Fills, OutlineInfo -> Outlines
    for old, new in (("FillInfo", "Fills"), ("OutlineInfo", "Outlines")):
        t = t.replace("<" + old + " ", "<" + new + " ").replace("</" + old + ">", "</" + new + ">")

    # 6) 取值改写
    t = re.sub(r"<CoreVersion>[^<]*</CoreVersion>", "<CoreVersion>1400</CoreVersion>", t)
    t = re.sub(r"<AppVersion>[^<]*</AppVersion>", "<AppVersion>1400</AppVersion>", t)
    t = re.sub(r"<ProductName>[^<]*</ProductName>", "<ProductName>CorelDRAW X4</ProductName>", t)
    t = re.sub(r"<LastAuthor>[^<]*</LastAuthor>", "<LastAuthor>cdrviewer.com</LastAuthor>", t)
    if "<LastAuthor>" not in t:
        # 源里没有 LastAuthor 时补在 ProductName 前（若有需要）——两对样本里都存在，此处仅兜底
        pass
    return t