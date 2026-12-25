//! META-INF/metadata.xml (新版) -> metadata/metadata.xml (X4/1400) 文本变换（移植自 x4_meta.py）。
use regex::{Captures, Regex};

const PREFIXES: &str = "cdrinfo|cdr|crl|cdt|inEff|inObj|inTxt|inFill|inOtl|inCrv|inClr|rect";
const DEFAULT_NS: &str = "xmlns=\"http://namespace.corel.com/Cdr/metadata\"";

pub fn transform(src: &str) -> String {
    let mut t = src.replace("\r\n", "\n");
    if t.ends_with('\n') {
        t.pop();
    }
    let p = PREFIXES;

    // 3) rdf:Description 起始标签追加默认命名空间（只改第一个）
    let re_desc = Regex::new(r"<rdf:Description[^>]*>").unwrap();
    if let Some(m) = re_desc.find(&t) {
        let s = m.as_str();
        let repl = format!("{} {}{}", &s[..s.len() - 1], DEFAULT_NS, ">");
        t = format!("{}{}{}", &t[..m.start()], repl, &t[m.end()..]);
    }

    // 5) OLE / Symbol 合并（缩进沿用，内层 +4 空格）
    let re_ole = Regex::new(&format!(
        r"(?P<ind>[ ]*)<(?:{p}):OLELinked>(?P<a>[^<]*)</(?:{p}):OLELinked>\n[ ]*<(?:{p}):OLEEmbedded>(?P<b>[^<]*)</(?:{p}):OLEEmbedded>"
    ))
    .unwrap();
    t = re_ole
        .replace_all(&t, |c: &Captures| {
            let ind = c.name("ind").map(|m| m.as_str()).unwrap_or("");
            let a = c.name("a").map(|m| m.as_str()).unwrap_or("");
            let b = c.name("b").map(|m| m.as_str()).unwrap_or("");
            format!("{ind}<OLE>\n{ind}    <Linked>{a}</Linked><Embedded>{b}</Embedded>\n{ind}</OLE>")
        })
        .into_owned();

    let re_sym = Regex::new(&format!(
        r"(?P<ind>[ ]*)<(?:{p}):SymbolDefinitions>(?P<a>[^<]*)</(?:{p}):SymbolDefinitions>\n[ ]*<(?:{p}):SymbolInstances>(?P<b>[^<]*)</(?:{p}):SymbolInstances>"
    ))
    .unwrap();
    t = re_sym
        .replace_all(&t, |c: &Captures| {
            let ind = c.name("ind").map(|m| m.as_str()).unwrap_or("");
            let a = c.name("a").map(|m| m.as_str()).unwrap_or("");
            let b = c.name("b").map(|m| m.as_str()).unwrap_or("");
            format!("{ind}<Symbol>\n{ind}    <Definitions>{a}</Definitions><Instances>{b}</Instances>\n{ind}</Symbol>")
        })
        .into_owned();

    // 2) 删除不再使用的 xmlns 声明
    for ns in ["xmlns:inCrv", "xmlns:rect", "xmlns:inClr"] {
        let re = Regex::new(&format!(r#"\s{ns}="[^"]*""#)).unwrap();
        t = re.replace_all(&t, "").into_owned();
    }

    // 1) 去前缀（标签名与属性名）
    let re_tag = Regex::new(&format!(r"</?(?:{p}):")).unwrap();
    t = re_tag
        .replace_all(&t, |c: &Captures| {
            if c.get(0).unwrap().as_str().starts_with("</") {
                "</".to_string()
            } else {
                "<".to_string()
            }
        })
        .into_owned();
    // Rust regex 不支持前瞻：把 (?=[A-Za-z_]) 改写成消费该字符再原样放回
    let re_attr = Regex::new(&format!(r"([\s])(?:{p}):([A-Za-z_])")).unwrap();
    t = re_attr.replace_all(&t, "${1}${2}").into_owned();

    // 4) 自闭合标签
    let re_sc = Regex::new(r"\s*/>").unwrap();
    t = re_sc.replace_all(&t, "/>").into_owned();

    // 4b) 去前缀后的元素改名
    for (old, new) in [("FillInfo", "Fills"), ("OutlineInfo", "Outlines")] {
        t = t.replace(&format!("<{old} "), &format!("<{new} ")).replace(&format!("</{old}>"), &format!("</{new}>"));
    }

    // 6) 取值改写
    for (tag, val) in [
        ("CoreVersion", "1400"),
        ("AppVersion", "1400"),
        ("ProductName", "CorelDRAW X4"),
        ("LastAuthor", "cdrviewer.com"),
    ] {
        let re = Regex::new(&format!(r"<{tag}>[^<]*</{tag}>")).unwrap();
        t = re.replace_all(&t, format!("<{tag}>{val}</{tag}>").as_str()).into_owned();
    }
    t
}