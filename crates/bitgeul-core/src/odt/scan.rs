//! 바이트 범위를 지키는 작은 XML 훑개(첫 바퀴 F1). XML을 트리로 풀었다 다시 쓰지 않고, 낱말(여는·닫는 태그, 글,
//! 주석, CDATA, 처리 지시, DOCTYPE)마다 원문 바이트 범위를 준다. `preserve/hwpx.rs`의 손으로 쓴 훑기와 같은 생각이다.
//!
//! 남이 만든 파일을 읽으므로 패닉하지 않고 모두 오류 코드로 돌려준다:
//! - 짝이 안 맞는 태그, 끝나지 않는 태그·주석·CDATA·처리 지시, 뿌리 밖의 글, 뿌리 둘 → `CORRUPT`.
//! - 겹침이 `MAX_XML_DEPTH`보다 깊으면 `CORRUPT`(되부름을 쓰지 않으므로 스택이 넘치지는 않지만 한도를 둔다).
//! - DOCTYPE에 내부 부분 집합(`[...]`, 곧 엔티티 정의)이 있으면 `CORRUPT`. 바깥 DTD·엔티티는 읽지 않는다.
//! - 엔티티는 미리 정해진 다섯(`&amp; &lt; &gt; &quot; &apos;`)과 숫자 참조(`&#…;`·`&#x…;`)만 푼다. 그 밖은 `CORRUPT`.
//!
//! 이름공간: 접두어를 선언(`xmlns:p="…"`)에서 찾아, 아는 ODF 이름공간이면 표준 접두어 이름(`text:p`)으로 맞춘다
//! (`canon`). 모르는 이름공간은 `{URI}이름`, 선언되지 않은 접두어는 원문 이름 그대로 둔다(너그럽게 읽는다).
//! 기본 이름공간(`xmlns="…"`)은 아는 것이면 접두어 없는 요소에 붙인다.
//!
//! 구분 글자가 모두 ASCII라 범위는 늘 UTF-8 글자 경계에 떨어진다.

use std::ops::Range;

use crate::protocol::ErrorCode;

/// 요소 겹침 한도. LibreOffice가 쓰는 문서는 수십 겹 안이다.
pub const MAX_XML_DEPTH: usize = 256;

/// 엔티티 이름·숫자 참조의 가장 긴 길이(`&` 뒤부터 `;` 앞까지).
const MAX_REF_LEN: usize = 10;

/// `text:` 이름공간.
pub(super) const TEXT_NS: &str = "urn:oasis:names:tc:opendocument:xmlns:text:1.0";

/// 표준 접두어와 이름공간 URI.
const KNOWN_NS: &[(&str, &str)] = &[
    ("office", "urn:oasis:names:tc:opendocument:xmlns:office:1.0"),
    ("text", TEXT_NS),
    ("table", "urn:oasis:names:tc:opendocument:xmlns:table:1.0"),
    ("draw", "urn:oasis:names:tc:opendocument:xmlns:drawing:1.0"),
    ("style", "urn:oasis:names:tc:opendocument:xmlns:style:1.0"),
    ("fo", "urn:oasis:names:tc:opendocument:xmlns:xsl-fo-compatible:1.0"),
    ("svg", "urn:oasis:names:tc:opendocument:xmlns:svg-compatible:1.0"),
    ("manifest", "urn:oasis:names:tc:opendocument:xmlns:manifest:1.0"),
    ("form", "urn:oasis:names:tc:opendocument:xmlns:form:1.0"),
    ("dc", "http://purl.org/dc/elements/1.1/"),
    ("xlink", "http://www.w3.org/1999/xlink"),
    ("loext", "urn:org:documentfoundation:names:experimental:office:xmlns:loext:1.0"),
];

/// 훑은 낱말 하나.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EvKind {
    /// 여는 태그(빈 요소 `<a/>`면 `empty`). `qname`은 원문 이름, `name`은 맞춘 이름, `attrs`는 (맞춘 이름, 푼 값).
    Open {
        qname: String,
        name: String,
        attrs: Vec<(String, String)>,
        empty: bool,
    },
    /// 닫는 태그. 이름은 짝인 여는 태그의 것.
    Close { qname: String, name: String },
    /// 글(엔티티를 풀지 않은 원문). 푸는 것은 `decode_text`.
    Text,
    /// CDATA. `inner`는 `<![CDATA[`와 `]]>` 사이.
    CData { inner: Range<usize> },
    Comment,
    Pi,
    Doctype,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ev {
    pub kind: EvKind,
    /// 낱말 전체의 원문 범위.
    pub range: Range<usize>,
    /// 둘러싼 열린 요소 수. 여는·닫는 태그는 그 요소의 부모까지 센다(뿌리 요소는 0).
    pub depth: usize,
}

struct Elem {
    qname: Range<usize>,
    name: String,
    /// 이 요소가 더한 이름공간 선언 수.
    ns_pushed: usize,
}

/// 원문을 앞에서부터 한 번 훑는다. `next_ev`가 `Ok(None)`이면 끝까지 온전히 읽은 것이다.
pub struct Walker<'a> {
    src: &'a str,
    pos: usize,
    stack: Vec<Elem>,
    /// (접두어, URI). 기본 이름공간은 접두어 "".
    ns: Vec<(String, String)>,
    root_seen: bool,
    root_closed: bool,
    done: bool,
}

impl<'a> Walker<'a> {
    /// 문서 가운데의 요소 하나만 훑는다. `ns`는 그 자리에 걸린 이름공간(`ns_in_scope`).
    pub(super) fn with_ns(src: &'a str, ns: &[(String, String)]) -> Walker<'a> {
        Walker { ns: ns.to_vec(), ..Walker::new(src) }
    }

    /// 지금 열린 요소들까지 걸린 이름공간(접두어, URI). 같은 접두어는 뒤의 것이 이긴다.
    pub(super) fn ns_in_scope(&self) -> &[(String, String)] {
        &self.ns
    }

    pub fn new(src: &'a str) -> Walker<'a> {
        let pos = if src.starts_with('\u{feff}') { '\u{feff}'.len_utf8() } else { 0 };
        Walker {
            src,
            pos,
            stack: Vec::new(),
            ns: Vec::new(),
            root_seen: false,
            root_closed: false,
            done: false,
        }
    }

    /// 다음 낱말. 원문이 잘못됐으면 `Err`, 끝이면 `Ok(None)`.
    pub fn next_ev(&mut self) -> Result<Option<Ev>, ErrorCode> {
        if self.done {
            return Ok(None);
        }
        let b = self.src.as_bytes();
        let start = self.pos;
        if start >= b.len() {
            self.done = true;
            if !self.root_seen || !self.stack.is_empty() {
                return Err(ErrorCode::Corrupt);
            }
            return Ok(None);
        }
        let depth = self.stack.len();
        if b[start] != b'<' {
            let end = find_byte(b, start, b'<').unwrap_or(b.len());
            self.pos = end;
            if self.stack.is_empty() && !is_ws(&b[start..end]) {
                return Err(ErrorCode::Corrupt);
            }
            return Ok(Some(Ev { kind: EvKind::Text, range: start..end, depth }));
        }
        let rest = &b[start..];
        if rest.starts_with(b"<!--") {
            let end = find_seq(b, start + 4, b"-->").ok_or(ErrorCode::Corrupt)? + 3;
            self.pos = end;
            return Ok(Some(Ev { kind: EvKind::Comment, range: start..end, depth }));
        }
        if rest.starts_with(b"<![CDATA[") {
            if self.stack.is_empty() {
                return Err(ErrorCode::Corrupt);
            }
            let inner_start = start + 9;
            let close = find_seq(b, inner_start, b"]]>").ok_or(ErrorCode::Corrupt)?;
            self.pos = close + 3;
            return Ok(Some(Ev {
                kind: EvKind::CData { inner: inner_start..close },
                range: start..close + 3,
                depth,
            }));
        }
        if rest.starts_with(b"<!DOCTYPE") {
            if self.root_seen {
                return Err(ErrorCode::Corrupt);
            }
            let gt = find_byte(b, start, b'>').ok_or(ErrorCode::Corrupt)?;
            // 내부 부분 집합(엔티티 정의 자리)은 받지 않는다.
            if b[start..gt].contains(&b'[') {
                return Err(ErrorCode::Corrupt);
            }
            self.pos = gt + 1;
            return Ok(Some(Ev { kind: EvKind::Doctype, range: start..gt + 1, depth }));
        }
        if rest.starts_with(b"<?") {
            let end = find_seq(b, start + 2, b"?>").ok_or(ErrorCode::Corrupt)? + 2;
            self.pos = end;
            return Ok(Some(Ev { kind: EvKind::Pi, range: start..end, depth }));
        }
        if rest.starts_with(b"</") {
            let name_start = start + 2;
            let name_end = scan_name(b, name_start);
            if name_end == name_start {
                return Err(ErrorCode::Corrupt);
            }
            let gt = skip_ws(b, name_end);
            if b.get(gt) != Some(&b'>') {
                return Err(ErrorCode::Corrupt);
            }
            let elem = self.stack.pop().ok_or(ErrorCode::Corrupt)?;
            if b[elem.qname.clone()] != b[name_start..name_end] {
                return Err(ErrorCode::Corrupt);
            }
            let keep = self.ns.len().saturating_sub(elem.ns_pushed);
            self.ns.truncate(keep);
            if self.stack.is_empty() {
                self.root_closed = true;
            }
            self.pos = gt + 1;
            return Ok(Some(Ev {
                kind: EvKind::Close {
                    qname: self.src[elem.qname].to_owned(),
                    name: elem.name,
                },
                range: start..gt + 1,
                depth: self.stack.len(),
            }));
        }
        if rest.starts_with(b"<!") {
            return Err(ErrorCode::Corrupt);
        }
        self.open_tag(start)
    }

    fn open_tag(&mut self, start: usize) -> Result<Option<Ev>, ErrorCode> {
        let b = self.src.as_bytes();
        if self.root_closed {
            return Err(ErrorCode::Corrupt);
        }
        let name_start = start + 1;
        let name_end = scan_name(b, name_start);
        if name_end == name_start {
            return Err(ErrorCode::Corrupt);
        }
        let mut raw_attrs: Vec<(Range<usize>, Range<usize>)> = Vec::new();
        let mut i = name_end;
        let (end, empty) = loop {
            let j = skip_ws(b, i);
            match b.get(j) {
                None => return Err(ErrorCode::Corrupt),
                Some(b'>') => break (j + 1, false),
                Some(b'/') => {
                    if b.get(j + 1) != Some(&b'>') {
                        return Err(ErrorCode::Corrupt);
                    }
                    break (j + 2, true);
                }
                Some(_) => {}
            }
            // 속성 앞에는 공백이 있어야 한다.
            if j == i {
                return Err(ErrorCode::Corrupt);
            }
            let an_end = scan_name(b, j);
            if an_end == j {
                return Err(ErrorCode::Corrupt);
            }
            let eq = skip_ws(b, an_end);
            if b.get(eq) != Some(&b'=') {
                return Err(ErrorCode::Corrupt);
            }
            let q = skip_ws(b, eq + 1);
            let quote = match b.get(q) {
                Some(&c @ (b'"' | b'\'')) => c,
                _ => return Err(ErrorCode::Corrupt),
            };
            let close = find_byte(b, q + 1, quote).ok_or(ErrorCode::Corrupt)?;
            if b[q + 1..close].contains(&b'<') {
                return Err(ErrorCode::Corrupt);
            }
            raw_attrs.push((j..an_end, q + 1..close));
            i = close + 1;
        };

        // 이 요소의 이름공간 선언을 먼저 넣는다(자기 이름·속성에도 걸린다).
        let mut pushed = 0;
        for (n, v) in &raw_attrs {
            let an = &self.src[n.clone()];
            let prefix = if an == "xmlns" {
                Some("")
            } else {
                an.strip_prefix("xmlns:")
            };
            if let Some(p) = prefix {
                let uri = decode_attr(&self.src[v.clone()])?;
                self.ns.push((p.to_owned(), uri));
                pushed += 1;
            }
        }
        let qname = &self.src[name_start..name_end];
        let name = self.canon(qname, true);
        let mut attrs = Vec::with_capacity(raw_attrs.len());
        for (n, v) in &raw_attrs {
            let an = &self.src[n.clone()];
            if an == "xmlns" || an.starts_with("xmlns:") {
                continue;
            }
            attrs.push((self.canon(an, false), decode_attr(&self.src[v.clone()])?));
        }
        let depth = self.stack.len();
        self.pos = end;
        self.root_seen = true;
        if empty {
            let keep = self.ns.len() - pushed;
            self.ns.truncate(keep);
            if depth == 0 {
                self.root_closed = true;
            }
        } else {
            if depth >= MAX_XML_DEPTH {
                return Err(ErrorCode::Corrupt);
            }
            self.stack.push(Elem {
                qname: name_start..name_end,
                name: name.clone(),
                ns_pushed: pushed,
            });
        }
        Ok(Some(Ev {
            kind: EvKind::Open {
                qname: qname.to_owned(),
                name,
                attrs,
                empty,
            },
            range: start..end,
            depth,
        }))
    }

    /// 원문 이름을 맞춘 이름으로. 속성은 기본 이름공간을 받지 않는다.
    fn canon(&self, qname: &str, element: bool) -> String {
        let (prefix, local) = match qname.split_once(':') {
            Some((p, l)) => (p, l),
            None if element => ("", qname),
            None => return qname.to_owned(),
        };
        if prefix == "xml" {
            return qname.to_owned();
        }
        let Some((_, uri)) = self.ns.iter().rev().find(|(p, _)| p == prefix) else {
            return qname.to_owned();
        };
        match KNOWN_NS.iter().find(|(_, u)| u == uri) {
            Some((p, _)) => format!("{p}:{local}"),
            None => format!("{{{uri}}}{local}"),
        }
    }
}

/// 여는 태그 하나의 속성마다 (이름 범위, 이름부터 닫는 따옴표까지 범위). `Walker`가 받아들인 태그만 온다.
pub(super) fn attr_spans(tag: &str) -> Vec<(Range<usize>, Range<usize>)> {
    let b = tag.as_bytes();
    let mut out = Vec::new();
    let mut i = skip_ws(b, scan_name(b, 1));
    loop {
        let name = i..scan_name(b, i);
        if name.is_empty() {
            return out;
        }
        let q = skip_ws(b, skip_ws(b, name.end) + 1);
        let Some(end) = b.get(q).and_then(|c| find_byte(b, q + 1, *c)) else { return out };
        out.push((name.clone(), name.start..end + 1));
        i = skip_ws(b, end + 1);
    }
}

/// 이름(접두어 포함)의 끝. XML 이름 규칙을 다 따지지 않고, 구분 글자가 나올 때까지를 이름으로 본다.
fn scan_name(b: &[u8], from: usize) -> usize {
    let mut i = from;
    while let Some(&c) = b.get(i) {
        if c.is_ascii_whitespace()
            || matches!(c, b'/' | b'>' | b'<' | b'=' | b'"' | b'\'' | b'&' | b'!' | b'?')
        {
            break;
        }
        i += 1;
    }
    i
}

fn skip_ws(b: &[u8], from: usize) -> usize {
    let mut i = from;
    while b.get(i).is_some_and(|c| c.is_ascii_whitespace()) {
        i += 1;
    }
    i
}

fn is_ws(b: &[u8]) -> bool {
    b.iter().all(|c| matches!(c, b' ' | b'\t' | b'\r' | b'\n'))
}

fn find_byte(b: &[u8], from: usize, c: u8) -> Option<usize> {
    b.get(from..)?.iter().position(|&x| x == c).map(|p| from + p)
}

fn find_seq(b: &[u8], from: usize, pat: &[u8]) -> Option<usize> {
    b.get(from..)?
        .windows(pat.len())
        .position(|w| w == pat)
        .map(|p| from + p)
}

/// 글의 엔티티를 풀어 `out`에 잇는다. 잘못된 참조는 `CORRUPT`.
pub fn decode_text(raw: &str, out: &mut String) -> Result<(), ErrorCode> {
    let mut rest = raw;
    while let Some(amp) = rest.find('&') {
        out.push_str(&rest[..amp]);
        let after = &rest[amp + 1..];
        let semi = after
            .bytes()
            .take(MAX_REF_LEN + 1)
            .position(|c| c == b';')
            .ok_or(ErrorCode::Corrupt)?;
        out.push(resolve_ref(&after[..semi])?);
        rest = &after[semi + 1..];
    }
    out.push_str(rest);
    Ok(())
}

/// 속성 값을 푼다. 속성 값 정규화(탭·줄바꿈 → 공백)도 한다.
pub fn decode_attr(raw: &str) -> Result<String, ErrorCode> {
    let mut s = String::with_capacity(raw.len());
    if raw.contains(['\t', '\r', '\n']) {
        let norm: String = raw
            .chars()
            .map(|c| if matches!(c, '\t' | '\r' | '\n') { ' ' } else { c })
            .collect();
        decode_text(&norm, &mut s)?;
    } else {
        decode_text(raw, &mut s)?;
    }
    Ok(s)
}

fn resolve_ref(name: &str) -> Result<char, ErrorCode> {
    let c = match name {
        "amp" => '&',
        "lt" => '<',
        "gt" => '>',
        "quot" => '"',
        "apos" => '\'',
        _ => {
            let num = name.strip_prefix('#').ok_or(ErrorCode::Corrupt)?;
            let v = match num.strip_prefix('x') {
                Some(hex) => u32::from_str_radix(hex, 16),
                None => num.parse::<u32>(),
            }
            .map_err(|_| ErrorCode::Corrupt)?;
            let c = char::from_u32(v).ok_or(ErrorCode::Corrupt)?;
            // XML에서 쓸 수 없는 글자(탭·줄바꿈·CR 빼고 제어 문자 아래쪽)는 받지 않는다.
            if (c as u32) < 0x20 && !matches!(c, '\t' | '\n' | '\r') {
                return Err(ErrorCode::Corrupt);
            }
            c
        }
    };
    Ok(c)
}

/// 맞춘 이름의 이름 부분(접두어·`{URI}` 뒤).
pub fn local(name: &str) -> &str {
    let after_ns = name.rsplit_once('}').map_or(name, |(_, l)| l);
    after_ns.rsplit_once(':').map_or(after_ns, |(_, l)| l)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn all(src: &str) -> Result<Vec<Ev>, ErrorCode> {
        let mut w = Walker::new(src);
        let mut v = Vec::new();
        while let Some(e) = w.next_ev()? {
            v.push(e);
        }
        Ok(v)
    }

    #[test]
    fn ranges_cover_source() {
        let src = "<?xml version=\"1.0\"?>\n<a xmlns:t=\"urn:oasis:names:tc:opendocument:xmlns:text:1.0\"><t:p x='1'>가&amp;<![CDATA[<b>]]><!-- c --></t:p><t:s/></a>\n";
        let evs = all(src).unwrap();
        let mut cur = 0;
        for e in &evs {
            assert_eq!(e.range.start, cur);
            cur = e.range.end;
        }
        assert_eq!(cur, src.len());
        let names: Vec<&str> = evs
            .iter()
            .filter_map(|e| match &e.kind {
                EvKind::Open { name, .. } => Some(name.as_str()),
                _ => None,
            })
            .collect();
        assert_eq!(names, ["a", "text:p", "text:s"]);
    }

    #[test]
    fn attr_spans_follow_source() {
        let tag = "<t:p a = '1>' xmlns:q=\"u\"\n b=\"가\"/>";
        let got: Vec<(&str, &str)> = attr_spans(tag).into_iter().map(|(n, a)| (&tag[n], &tag[a])).collect();
        assert_eq!(got, [("a", "a = '1>'"), ("xmlns:q", "xmlns:q=\"u\""), ("b", "b=\"가\"")]);
        assert!(attr_spans("<t:p/>").is_empty() && attr_spans("<t:p >").is_empty());
    }

    #[test]
    fn malformed_is_corrupt() {
        for bad in [
            "<a><b></a></b>",
            "<a>",
            "<a><!-- x </a>",
            "<a><![CDATA[x</a>",
            "<a b=c/>",
            "<a b='<'/>",
            "<a/><b/>",
            "text<a/>",
            "<!DOCTYPE a [<!ENTITY x \"y\">]><a/>",
            "<a>&bogus;</a>",
            "",
        ] {
            let r = all(bad).map(|_| ());
            let decoded = if r.is_ok() {
                // 엔티티는 풀 때 거른다.
                let mut s = String::new();
                decode_text(bad, &mut s).map(|_| ())
            } else {
                r
            };
            assert_eq!(decoded, Err(ErrorCode::Corrupt), "{bad}");
        }
    }

    #[test]
    fn refs_decode() {
        let mut s = String::new();
        decode_text("&lt;&gt;&amp;&quot;&apos;&#44032;&#xAC01;", &mut s).unwrap();
        assert_eq!(s, "<>&\"'가각");
        assert!(decode_text("&#0;", &mut String::new()).is_err());
        assert!(decode_text("&#x110000;", &mut String::new()).is_err());
        assert!(decode_text("& b", &mut String::new()).is_err());
    }
}
