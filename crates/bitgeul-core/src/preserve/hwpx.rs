//! HWPX(zip + XML) 보존 병합(계획서 Task 10, 조사 3절).
//!
//! 보존 단위는 구역 XML(`Contents/sectionN.xml`)의 최상위 `<hp:p>` 요소 하나다(표·글상자 안 문단은 그 안에 든다).
//! 규칙은 HWP와 같다: R1 단위의 해시가 R0' 단위와 같으면 O 단위, 줄 배치(`<hp:linesegarray>`)만 다르면 O 단위에
//! R1의 줄 배치를 끼움, 아니면 R1 단위. 구역 XML은 O의 첫 단위 앞·끝 단위 뒤를 그대로 둔다.
//! 출력 zip은 O의 항목을 원래 순서·압축 그대로 `raw_copy_file`로 옮기고, 다시 짠 구역 XML만 원래 압축 방식으로 쓴다.
//! R1에만 있는 항목(`META-INF/rhwp-*` 등)은 버린다. 단, 고친 단위가 가리키는 묶음 항목 가운데 같은 바이트의 O 항목이
//! 없는 것(새 그림)은 새 항목으로 출력 끝에 더하고 `content.hpf` 매니페스트에 한 줄씩 끼운다(M3c, `Fixer::new_item`).
//! 머리 정보(`Contents/header.xml`)는 O 것이다. R1의 것이 R0'와 다르면(서식이 바뀜) `hwpx_header::augment_header`가
//! O에 덧붙은 요소만 끼운 O'를 만들어 쓰고(M3d), 그럴 수 없으면 `HeaderChanged`로 거절한다.
//!
//! rhwp는 `<hp:p id="…">`를 문서 전체 일련번호로 다시 매기므로(나누기 한 번이면 뒤 문단 번호가 모두 밀린다)
//! 단위 해시는 문단 `id` 값을 보지 않는다. 문단 `id`는 내용이 아니고 한컴 문서에서도 겹친다.
//!
//! R1에서 가져오는 조각(고친 단위, 이식한 줄 배치)은 O에 맞게 고쳐 넣고, 확신이 서지 않으면 거절한다:
//! - 이름공간 접두어는 O 구역 뿌리에서 같은 URI의 접두어로 바꾼다(한컴 문서는 `hp` 대신 `ns1` 등을 쓰기도 한다).
//!   그런 접두어가 없거나 조각 안에 이름공간 선언이 있으면 거절.
//! - 묶음 항목 참조(`binaryItemIDRef`, 바탕쪽 `idRef`)는 R1에서 가리키는 바이트와 같은 바이트의 O 항목 id로 바꾼다
//!   (rhwp는 `image{n}`으로 다시 매긴다). 그런 항목이 없으면 병합은 새 항목을 만들고, 기준 만들기는 거절한다.
//!   경로 참조(`chartIDRef`)는 O와 R1 바이트가 같아야 한다.
//! - 머리 정보 참조(`charPrIDRef` 등)의 표는 O와 R1에서 `id` 열이 같거나, rhwp가 O 요소를 `id` 자리에 놓은 것이
//!   확실하고(O에 빈 번호가 있어 R1이 그 자리를 메운 경우) 쓰는 번호가 O에 있어야 한다.
//! - 문서 안 교차 참조(누름틀 `fieldBegin id`·`beginIDRef`, 글상자 연결 등)는 바뀐 O 단위에 있던 값만 쓴다. 새로 단 메모의 번호만
//!   따로 확인해 받는다(`new_memo`).
//! - 바뀐 O 단위에 변경 추적 표지가 없다.
//!
//! 문단 사이 O 원문은 빈칸과 주석만 허용하고, 원본에서 이웃한 두 단위 사이면 그대로 둔다.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::io::{Cursor, Read, Write};
use std::ops::Range;

use sha2::{Digest, Sha256};
use zip::write::SimpleFileOptions;
use zip::{ZipArchive, ZipWriter};

use super::bin_items::{self, plain_name};
use super::hwpx_header::augment_header;
use super::locks::{open_ends, open_heads, open_notes, root_lock};
use super::new_memo::{new_fields, Highest};
use super::note_num::{self, HwpxNotes, NoteGates};
use super::page_def::{self, PageVals};
use super::tree::{hwpx_tree, Item, Node};
use super::{
    inner_hwpx, CaptureOptions, Captured, EditedLineSeg, InnerUnit, LayoutPolicy, MergeReport, ModelShape, ParaShape,
    PreserveBase, PreserveError, PreserveOptions, UnitAt, UnitHash, UnitLock, HEADER_APPEND,
};
use crate::engine::journal::EditJournal;

pub const HEADER_XML: &str = "Contents/header.xml";
pub const CONTENT_HPF: &str = "Contents/content.hpf";
/// 문단 이름공간(OWPML 2011).
pub const NS_PARAGRAPH: &str = "http://www.hancom.co.kr/hwpml/2011/paragraph";
/// 그림과 도형의 안쪽 요소(`hc:img`, `hc:pt0`)가 쓰는 이름공간.
pub(super) const NS_CORE: &str = "http://www.hancom.co.kr/hwpml/2011/core";
/// `NS_CORE`를 쓰는 개체 요소. 글 묶음(`run`)에 바로 놓인다.
const DRAWN: [&str; 13] =
    ["pic", "rect", "line", "ellipse", "arc", "polygon", "curve", "connectLine", "container", "equation", "ole", "textart", "video"];
/// 묶음 항목 하나를 읽는 상한(zip 폭탄 막이). rhwp가 여는 문서는 이보다 훨씬 작다.
const MAX_ENTRY_BYTES: u64 = 512 * 1024 * 1024;
/// 구역 뿌리 요소를 찾으려고 읽는 앞부분 상한(열 때 검사).
const ROOT_PEEK_BYTES: u64 = 256 * 1024;

/// 머리 정보 참조 속성 → 머리 정보에서 그 `id`가 붙는 요소(접두어 없는 이름).
const HEADER_REFS: &[(&str, &str)] = &[
    ("charPrIDRef", "charPr"),
    ("paraPrIDRef", "paraPr"),
    ("styleIDRef", "style"),
    ("borderFillIDRef", "borderFill"),
    ("tabPrIDRef", "tabPr"),
    ("numberingIDRef", "numbering"),
    ("outlineShapeIDRef", "numbering"),
    ("bulletIDRef", "bullet"),
    ("memoShapeIDRef", "memoPr"),
];
/// 묶음 항목을 매니페스트 `id`로 가리키는 속성.
const MANIFEST_REFS: &[&str] = &["binaryItemIDRef", "idRef"];
/// 묶음 항목을 경로로 가리키는 속성.
const PATH_REFS: &[&str] = &["chartIDRef"];
/// `subList`의 연결 목록 참조. 값 "0"은 이어진 목록이 없다는 뜻이라 교차 참조로 세지 않는다(`cross_refs`).
const LINK_LIST_REFS: &[&str] = &["linkListIDRef", "linkListNextIDRef"];
/// 변경 추적 표지(요소 이름, 접두어 없이).
const TRACK_MARKS: &[&str] = &["insertBegin", "insertEnd", "deleteBegin", "deleteEnd"];

fn perr(s: impl Into<String>) -> PreserveError {
    PreserveError::Parse(s.into())
}

// ---- XML 훑기(요소 경계만 본다. 해석기가 아니다) ----

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum TagKind {
    Open,
    Close,
    Empty,
}

/// 태그 하나: 원문 `[start, end)`(`<`부터 `>`까지), 이름 `[start+1|2, name_end)`.
#[derive(Debug, Clone, Copy)]
pub(super) struct Tag {
    pub(super) start: usize,
    pub(super) end: usize,
    pub(super) name: (usize, usize),
    pub(super) kind: TagKind,
}

impl Tag {
    pub(super) fn name<'a>(&self, x: &'a str) -> &'a str {
        &x[self.name.0..self.name.1]
    }
}

fn find_from(x: &str, from: usize, pat: &str) -> Result<usize, PreserveError> {
    x.get(from..)
        .and_then(|r| r.find(pat))
        .map(|p| from + p)
        .ok_or_else(|| perr(format!("XML: `{pat}`가 닫히지 않음({from})")))
}

/// 요소 태그들(주석·CDATA·처리 지시·DOCTYPE은 건너뜀). 따옴표 안의 `>`는 태그 끝이 아니다.
pub(super) fn scan_tags(x: &str) -> Result<Vec<Tag>, PreserveError> {
    let b = x.as_bytes();
    let mut out = Vec::new();
    let mut i = 0usize;
    while let Some(p) = memchr(b'<', b, i) {
        i = p;
        let rest = &x[i..];
        if rest.starts_with("<!--") {
            i = find_from(x, i + 4, "-->")? + 3;
            continue;
        }
        if rest.starts_with("<![CDATA[") {
            i = find_from(x, i + 9, "]]>")? + 3;
            continue;
        }
        if rest.starts_with("<?") {
            i = find_from(x, i + 2, "?>")? + 2;
            continue;
        }
        if rest.starts_with("<!") {
            i = find_from(x, i + 2, ">")? + 1;
            continue;
        }
        let close = rest.starts_with("</");
        let name_start = i + if close { 2 } else { 1 };
        let mut j = name_start;
        while j < b.len() && !b[j].is_ascii_whitespace() && b[j] != b'>' && b[j] != b'/' {
            j += 1;
        }
        if j == name_start {
            return Err(perr(format!("XML: 이름 없는 태그({i})")));
        }
        let name = (name_start, j);
        let mut quote: Option<u8> = None;
        while j < b.len() {
            match (quote, b[j]) {
                (None, b'"' | b'\'') => quote = Some(b[j]),
                (Some(q), c) if c == q => quote = None,
                (None, b'>') => break,
                _ => {}
            }
            j += 1;
        }
        if j >= b.len() {
            return Err(perr(format!("XML: 태그가 닫히지 않음({i})")));
        }
        let kind = if close {
            TagKind::Close
        } else if b[j - 1] == b'/' {
            TagKind::Empty
        } else {
            TagKind::Open
        };
        out.push(Tag { start: i, end: j + 1, name, kind });
        i = j + 1;
    }
    Ok(out)
}

fn memchr(c: u8, b: &[u8], from: usize) -> Option<usize> {
    b.get(from..)?.iter().position(|x| *x == c).map(|p| from + p)
}

/// 태그 안 속성들: (이름 범위, 값 범위). 범위는 `x` 기준.
pub(super) fn attr_spans(x: &str, t: &Tag) -> Vec<(Range<usize>, Range<usize>)> {
    let b = x.as_bytes();
    let mut out = Vec::new();
    let mut i = t.name.1;
    let end = t.end - 1;
    while i < end {
        while i < end && (b[i].is_ascii_whitespace() || b[i] == b'/') {
            i += 1;
        }
        let ns = i;
        while i < end && b[i] != b'=' && !b[i].is_ascii_whitespace() && b[i] != b'/' {
            i += 1;
        }
        if ns == i {
            break;
        }
        let name = ns..i;
        while i < end && b[i].is_ascii_whitespace() {
            i += 1;
        }
        if i >= end || b[i] != b'=' {
            continue;
        }
        i += 1;
        while i < end && b[i].is_ascii_whitespace() {
            i += 1;
        }
        if i >= end || (b[i] != b'"' && b[i] != b'\'') {
            break;
        }
        let q = b[i];
        let vs = i + 1;
        let Some(ve) = memchr(q, &b[..end], vs) else { break };
        out.push((name, vs..ve));
        i = ve + 1;
    }
    out
}

/// 태그 안 속성들: (이름, 값 범위). 범위는 `x` 기준.
fn attrs(x: &str, t: &Tag) -> Vec<(String, Range<usize>)> {
    attr_spans(x, t).into_iter().map(|(n, v)| (x[n].to_string(), v)).collect()
}

pub(super) fn local(name: &str) -> &str {
    name.rsplit(':').next().unwrap_or(name)
}

pub(super) fn prefix(name: &str) -> Option<&str> {
    name.split_once(':').map(|(p, _)| p)
}

/// 첫 요소(뿌리)의 이름공간 선언: 접두어 → URI. 뿌리 태그까지만 훑으므로 뒤가 잘린 앞부분에도 쓴다.
pub(super) fn root_namespaces(x: &str) -> Result<BTreeMap<String, String>, PreserveError> {
    let mut from = 0usize;
    let p = loop {
        let p = memchr(b'<', x.as_bytes(), from).ok_or_else(|| perr("XML: 뿌리 요소가 없음"))?;
        let rest = &x[p..];
        from = if rest.starts_with("<!--") {
            find_from(x, p + 4, "-->")? + 3
        } else if rest.starts_with("<?") {
            find_from(x, p + 2, "?>")? + 2
        } else if rest.starts_with("<!") {
            find_from(x, p + 2, ">")? + 1
        } else {
            break p;
        };
    };
    let head = &x[..root_tag_end(x, p)?];
    let tags = scan_tags(head)?;
    let root = tags.iter().find(|t| t.kind != TagKind::Close).ok_or_else(|| perr("XML: 뿌리 요소가 없음"))?;
    Ok(attrs(head, root)
        .into_iter()
        .filter_map(|(n, v)| n.strip_prefix("xmlns:").map(|p| (p.to_string(), head[v].to_string())))
        .collect())
}

fn root_tag_end(x: &str, p: usize) -> Result<usize, PreserveError> {
    let b = x.as_bytes();
    let mut quote: Option<u8> = None;
    for (j, c) in b.iter().enumerate().skip(p) {
        match (quote, *c) {
            (None, b'"' | b'\'') => quote = Some(*c),
            (Some(q), c) if c == q => quote = None,
            (None, b'>') => return Ok(j + 1),
            _ => {}
        }
    }
    Err(perr("XML: 뿌리 태그가 닫히지 않음"))
}

/// 구역 XML의 문단 요소 이름(`hp:p`의 `hp` 자리는 문서마다 다를 수 있다).
pub(super) fn para_prefix(ns: &BTreeMap<String, String>) -> Result<String, PreserveError> {
    ns.iter()
        .find(|(_, uri)| uri.as_str() == NS_PARAGRAPH)
        .map(|(p, _)| p.clone())
        .ok_or_else(|| perr("구역 XML에 문단 이름공간 접두어가 없음"))
}

/// 구역 XML 뿌리에 선언된 문단 이름공간 접두어(보통 `hp`).
pub fn section_prefix(x: &str) -> Result<String, PreserveError> {
    para_prefix(&root_namespaces(x)?)
}

/// content.hpf가 가리키는 구역 XML 경로들(rhwp가 읽는 순서).
pub fn section_paths(hwpx: &[u8]) -> Result<Vec<String>, PreserveError> {
    Ok(package(&mut open_zip(hwpx)?)?.sections)
}

/// 최상위 문단 단위들의 `[start, end)`. 문단 이름은 `{pfx}:p`.
pub fn top_units(x: &str, pfx: &str) -> Result<Vec<Range<usize>>, PreserveError> {
    let p_name = format!("{pfx}:p");
    let mut out = Vec::new();
    let mut depth = 0usize;
    let mut start = 0usize;
    for t in scan_tags(x)? {
        if t.name(x) != p_name {
            continue;
        }
        match t.kind {
            TagKind::Open => {
                if depth == 0 {
                    start = t.start;
                }
                depth += 1;
            }
            TagKind::Empty => {
                if depth == 0 {
                    out.push(t.start..t.end);
                }
            }
            TagKind::Close => {
                depth = depth.checked_sub(1).ok_or_else(|| perr("XML: 짝 없는 문단 닫힘"))?;
                if depth == 0 {
                    out.push(start..t.end);
                }
            }
        }
    }
    if depth != 0 {
        return Err(perr("XML: 문단이 닫히지 않음"));
    }
    Ok(out)
}

/// 단위 안 줄 배치 요소(`{pfx}:linesegarray`)들의 범위.
pub(super) fn lineseg_spans(u: &str, tags: &[Tag], pfx: &str) -> Result<Vec<Range<usize>>, PreserveError> {
    let name = format!("{pfx}:linesegarray");
    let mut out = Vec::new();
    let mut open: Option<usize> = None;
    for t in tags.iter().filter(|t| t.name(u) == name) {
        match (t.kind, open) {
            (TagKind::Empty, None) => out.push(t.start..t.end),
            (TagKind::Open, None) => open = Some(t.start),
            (TagKind::Close, Some(s)) => {
                out.push(s..t.end);
                open = None;
            }
            _ => return Err(perr("XML: 줄 배치 요소가 겹치거나 짝이 없음")),
        }
    }
    if open.is_some() {
        return Err(perr("XML: 줄 배치 요소가 닫히지 않음"));
    }
    Ok(out)
}

/// 문단 시작 태그들의 `id` 값 범위.
fn para_id_spans(u: &str, tags: &[Tag], pfx: &str) -> Vec<Range<usize>> {
    let name = format!("{pfx}:p");
    tags.iter()
        .filter(|t| t.kind != TagKind::Close && t.name(u) == name)
        .filter_map(|t| attrs(u, t).into_iter().find(|(n, _)| n == "id").map(|(_, r)| r))
        .collect()
}

/// 이어진 두 글자 묶음(`<hp:run …>`)의 시작 태그가 글자 그대로 같으면 그 경계(`</hp:run><hp:run …>`) 범위.
/// rhwp는 나눈 문단을 다시 합쳐도 묶음을 둘로 둔다(같은 글자 모양이 이어짐). 뜻은 한 묶음과 같다.
fn run_seams(u: &str, tags: &[Tag], pfx: &str) -> Vec<Range<usize>> {
    let name = format!("{pfx}:run");
    let mut out = Vec::new();
    let mut open_text: Option<&str> = None;
    for (i, t) in tags.iter().enumerate() {
        if t.name(u) != name {
            continue;
        }
        match t.kind {
            TagKind::Open => open_text = Some(&u[t.start..t.end]),
            TagKind::Empty => open_text = None,
            TagKind::Close => {
                if let (Some(next), Some(prev)) = (tags.get(i + 1), open_text) {
                    let same = next.kind == TagKind::Open
                        && next.name(u) == name
                        && next.start == t.end
                        && &u[next.start..next.end] == prev;
                    if same {
                        out.push(t.start..next.end);
                    }
                }
            }
        }
    }
    out
}

/// `skip` 범위(정렬, 겹치지 않음)를 뺀 글에서 이어진 글 조각 경계(`</hp:t><hp:t>`)를 지운 것의 해시.
fn hash_without(u: &str, skip: &[Range<usize>], pfx: &str) -> [u8; 32] {
    let mut s = String::with_capacity(u.len());
    let mut at = 0usize;
    for r in skip {
        s.push_str(&u[at..r.start]);
        at = r.end;
    }
    s.push_str(&u[at..]);
    let seam = format!("</{pfx}:t><{pfx}:t>");
    Sha256::digest(s.replace(&seam, "").as_bytes()).into()
}

/// 단위 해시. full = 문단 `id` 값과, 뜻이 같은 묶음 경계(같은 시작 태그로 이어진 `<hp:run>`, 이어진 `<hp:t>`)를 뺀 것.
/// masked = 거기에 줄 배치 요소를 통째로(있고 없음까지) 뺀 것.
pub fn unit_hash(u: &str, pfx: &str) -> Result<UnitHash, PreserveError> {
    let tags = scan_tags(u)?;
    let segs = lineseg_spans(u, &tags, pfx)?;
    let inside_seg = |r: &Range<usize>| segs.iter().any(|s| s.start <= r.start && r.end <= s.end);
    let mut plain: Vec<Range<usize>> = para_id_spans(u, &tags, pfx);
    plain.extend(run_seams(u, &tags, pfx));
    plain.sort_by_key(|r| r.start);
    let full = hash_without(u, &plain, pfx);
    let mut both: Vec<Range<usize>> = plain.into_iter().filter(|r| !inside_seg(r)).collect();
    both.extend(segs);
    both.sort_by_key(|r| r.start);
    Ok(UnitHash { full, masked: hash_without(u, &both, pfx) })
}

// ---- 정규화 토큰열(잠김 판정) ----
//
// O 단위와 R0' 단위가 "뜻이 같은가"를 엄격하게 본다. 토큰은 여는 태그(접두어 뺀 이름 + 이름순 속성들),
// 닫는 태그, 글. 빈 요소는 여는 태그 + 닫는 태그. 빼는 것: `xmlns*` 속성, 문단 `p@id`, 줄 배치 요소
// (`linesegarray`)와 그 안. 속성 없는 `t`는 태그만 빼고 글을 이어 붙인다(속성 있는 `t`는 둔다).
// `t` 밖의 빈칸뿐인 글은 뺀다. 글과 속성 값은 참조를 푼 뒤 비교한다. 속성 값이 글자로 다르면 같은 것으로 보는
// 경우는 `attr_value_eq`의 수 규칙뿐이다.

#[derive(Debug, Clone, PartialEq)]
pub(super) enum Tok {
    Open(String, Vec<(String, String)>),
    Close(String),
    Text(String),
}

/// XML 참조(`&amp; &lt; &gt; &quot; &apos; &#N; &#xN;`)를 푼다. 모르는 참조는 글자 그대로 둔다.
pub(super) fn unescape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(p) = rest.find('&') {
        out.push_str(&rest[..p]);
        let after = &rest[p..];
        let decoded = after.find(';').and_then(|e| {
            let name = &after[1..e];
            let c = match name {
                "amp" => Some('&'),
                "lt" => Some('<'),
                "gt" => Some('>'),
                "quot" => Some('"'),
                "apos" => Some('\''),
                _ => {
                    let n = if let Some(h) = name.strip_prefix("#x") {
                        (!h.is_empty() && h.bytes().all(|b| b.is_ascii_hexdigit()))
                            .then(|| u32::from_str_radix(h, 16).ok())
                            .flatten()
                    } else if let Some(d) = name.strip_prefix('#') {
                        (!d.is_empty() && d.bytes().all(|b| b.is_ascii_digit())).then(|| d.parse::<u32>().ok()).flatten()
                    } else {
                        None
                    };
                    n.and_then(char::from_u32)
                }
            };
            c.map(|c| (c, e))
        });
        match decoded {
            Some((c, e)) => {
                out.push(c);
                rest = &after[e + 1..];
            }
            None => {
                out.push('&');
                rest = &after[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

/// 태그 사이 원문의 글: 주석·처리 지시는 빼고, CDATA는 글자 그대로, 나머지는 참조를 푼다.
fn text_of(raw: &str) -> Result<String, PreserveError> {
    let mut out = String::new();
    let mut i = 0usize;
    while let Some(p) = memchr(b'<', raw.as_bytes(), i) {
        out.push_str(&unescape(&raw[i..p]));
        let rest = &raw[p..];
        i = if let Some(c) = rest.strip_prefix("<![CDATA[") {
            let e = c.find("]]>").ok_or_else(|| perr("XML: CDATA가 닫히지 않음"))?;
            out.push_str(&c[..e]);
            p + 9 + e + 3
        } else if rest.starts_with("<!--") {
            find_from(raw, p + 4, "-->")? + 3
        } else if rest.starts_with("<?") {
            find_from(raw, p + 2, "?>")? + 2
        } else {
            return Err(perr("XML: 태그 사이에 알 수 없는 `<`"));
        };
    }
    out.push_str(&unescape(&raw[i..]));
    Ok(out)
}

fn is_xml_space(s: &str) -> bool {
    s.chars().all(|c| matches!(c, ' ' | '\t' | '\r' | '\n'))
}

fn push_text(toks: &mut Vec<Tok>, s: String) {
    if s.is_empty() {
        return;
    }
    match toks.last_mut() {
        Some(Tok::Text(t)) => t.push_str(&s),
        _ => toks.push(Tok::Text(s)),
    }
}

/// 단위 하나의 정규화 토큰열.
pub(super) fn norm_tokens(u: &str) -> Result<Vec<Tok>, PreserveError> {
    let tags = scan_tags(u)?;
    let mut toks = Vec::with_capacity(tags.len());
    let mut skip = 0usize; // 줄 배치 요소 안 깊이
    let mut t_dropped: Vec<bool> = Vec::new(); // 열린 `t`마다 태그를 뺐는가
    let mut at = 0usize;
    for t in &tags {
        let raw = &u[at..t.start];
        at = t.end;
        if skip == 0 && !raw.is_empty() {
            let text = text_of(raw)?;
            if !t_dropped.is_empty() || !is_xml_space(&text) {
                push_text(&mut toks, text);
            }
        }
        let name = local(t.name(u));
        if name == "linesegarray" {
            match t.kind {
                TagKind::Open => skip += 1,
                TagKind::Close => {
                    skip = skip.checked_sub(1).ok_or_else(|| perr("XML: 짝 없는 줄 배치 닫힘"))?;
                }
                TagKind::Empty => {}
            }
            continue;
        }
        if skip > 0 {
            continue;
        }
        let attrs_of = || -> Vec<(String, String)> {
            let mut a: Vec<(String, String)> = attr_spans(u, t)
                .into_iter()
                .filter_map(|(nr, vr)| {
                    let n = &u[nr];
                    if n == "xmlns" || n.starts_with("xmlns:") || (name == "p" && local(n) == "id") {
                        return None;
                    }
                    Some((local(n).to_string(), unescape(&u[vr])))
                })
                .collect();
            a.sort();
            a
        };
        match t.kind {
            TagKind::Open => {
                let a = attrs_of();
                if name == "t" {
                    t_dropped.push(a.is_empty());
                    if !a.is_empty() {
                        toks.push(Tok::Open(name.to_string(), a));
                    }
                } else {
                    toks.push(Tok::Open(name.to_string(), a));
                }
            }
            TagKind::Close => {
                if name == "t" {
                    let dropped = t_dropped.pop().ok_or_else(|| perr("XML: 짝 없는 글 닫힘"))?;
                    if !dropped {
                        toks.push(Tok::Close(name.to_string()));
                    }
                } else {
                    toks.push(Tok::Close(name.to_string()));
                }
            }
            TagKind::Empty => {
                let a = attrs_of();
                if !(name == "t" && a.is_empty()) {
                    toks.push(Tok::Open(name.to_string(), a));
                    toks.push(Tok::Close(name.to_string()));
                }
            }
        }
    }
    if skip != 0 || !t_dropped.is_empty() {
        return Err(perr("XML: 단위 안 요소가 닫히지 않음"));
    }
    let tail = text_of(&u[at..])?;
    if !is_xml_space(&tail) {
        push_text(&mut toks, tail);
    }
    Ok(toks)
}

/// 정수 표기(부호와 숫자).
fn is_int(s: &str) -> bool {
    let d = s.strip_prefix(['+', '-']).unwrap_or(s);
    !d.is_empty() && d.bytes().all(|b| b.is_ascii_digit())
}

/// 소수 표기(부호, 숫자, 점 하나, 숫자; 숫자가 하나는 있음).
fn is_decimal(s: &str) -> bool {
    let d = s.strip_prefix(['+', '-']).unwrap_or(s);
    match d.split_once('.') {
        Some((a, b)) => {
            (!a.is_empty() || !b.is_empty())
                && a.bytes().all(|c| c.is_ascii_digit())
                && b.bytes().all(|c| c.is_ascii_digit())
        }
        None => false,
    }
}

/// 수로 같은가: 둘 다 정수 표기면 정수로(`-0` = `0`), 하나라도 소수 표기면 둘 다 f32로. 그 밖은 false.
fn number_eq(a: &str, b: &str) -> bool {
    if is_int(a) && is_int(b) {
        let norm = |s: &str| {
            let neg = s.starts_with('-');
            let d = s.trim_start_matches(['+', '-']).trim_start_matches('0');
            (neg && !d.is_empty(), d.to_string())
        };
        return norm(a) == norm(b);
    }
    let numeric = |s: &str| is_int(s) || is_decimal(s);
    if numeric(a) && numeric(b) && (is_decimal(a) || is_decimal(b)) {
        return matches!((a.parse::<f32>(), b.parse::<f32>()), (Ok(x), Ok(y)) if x == y);
    }
    false
}

/// 값을 (수 부분, 단위 앞 빈칸, 단위)로 나눈다. 단위는 숫자·빈칸이 없는 글이고 빈칸은 없거나 하나.
fn split_unit(s: &str) -> Option<(&str, &str, &str)> {
    let n = s.find(|c: char| !(c.is_ascii_digit() || matches!(c, '+' | '-' | '.'))).unwrap_or(s.len());
    let (num, rest) = s.split_at(n);
    let (sp, unit) = match rest.strip_prefix(' ') {
        Some(u) => (" ", u),
        None => ("", rest),
    };
    let ok = !num.is_empty()
        && !unit.is_empty()
        && !unit.chars().any(|c| c.is_ascii_digit() || c.is_whitespace() || matches!(c, '+' | '-' | '.'));
    ok.then_some((num, sp, unit))
}

/// 속성 값이 같은가: 글자로 같거나, 수 규칙(`number_eq`)으로 같거나, 같은 단위 글(빈칸까지 같음)에 수 부분이 같다.
/// u32와 음수 표기(`4294967295`와 `-1`)는 다르다.
fn attr_value_eq(a: &str, b: &str) -> bool {
    if a == b || number_eq(a, b) {
        return true;
    }
    match (split_unit(a), split_unit(b)) {
        (Some((x, sx, ux)), Some((y, sy, uy))) => sx == sy && ux == uy && (x == y || number_eq(x, y)),
        _ => false,
    }
}

pub(super) fn tok_eq(a: &Tok, b: &Tok) -> bool {
    match (a, b) {
        (Tok::Open(n, x), Tok::Open(m, y)) => {
            n == m
                && x.len() == y.len()
                && x.iter().zip(y).all(|((k1, v1), (k2, v2))| k1 == k2 && attr_value_eq(v1, v2))
        }
        (Tok::Close(n), Tok::Close(m)) => n == m,
        (Tok::Text(x), Tok::Text(y)) => x == y,
        _ => false,
    }
}

/// 두 단위의 정규화 토큰열이 같은가.
fn same_norm(o: &str, r: &str) -> Result<bool, PreserveError> {
    Ok(toks_eq(&norm_tokens(o)?, &norm_tokens(r)?))
}

// ---- zip ----

pub(super) type Zip<'a> = ZipArchive<Cursor<&'a [u8]>>;

fn open_zip(b: &[u8]) -> Result<Zip<'_>, PreserveError> {
    ZipArchive::new(Cursor::new(b)).map_err(|e| perr(format!("zip 열기: {e}")))
}

fn entry_index(z: &Zip<'_>, name: &str) -> Option<usize> {
    let n = name.trim_start_matches("./").trim_start_matches('/');
    z.index_for_name(n)
}

fn read_entry_limited(z: &mut Zip<'_>, name: &str, limit: u64) -> Result<Vec<u8>, PreserveError> {
    let i = entry_index(z, name).ok_or_else(|| perr(format!("묶음에 {name}가 없음")))?;
    let f = z.by_index(i).map_err(|e| perr(format!("{name} 열기: {e}")))?;
    let mut v = Vec::new();
    let mut f = f.take(limit + 1);
    f.read_to_end(&mut v).map_err(|e| perr(format!("{name} 읽기: {e}")))?;
    Ok(v)
}

/// 묶음 바이트의 `Contents/header.xml` 글.
pub(super) fn read_header(b: &[u8]) -> Result<String, PreserveError> {
    read_text(&mut open_zip(b)?, HEADER_XML)
}

fn read_entry(z: &mut Zip<'_>, name: &str) -> Result<Vec<u8>, PreserveError> {
    let v = read_entry_limited(z, name, MAX_ENTRY_BYTES)?;
    if v.len() as u64 > MAX_ENTRY_BYTES {
        return Err(perr(format!("{name}가 너무 큼")));
    }
    Ok(v)
}

pub(super) fn read_text(z: &mut Zip<'_>, name: &str) -> Result<String, PreserveError> {
    String::from_utf8(read_entry(z, name)?).map_err(|_| perr(format!("{name}가 UTF-8이 아님")))
}

/// content.hpf에서 읽은 것: 구역 XML 경로(rhwp가 읽는 순서), 매니페스트 id → 경로, id → `media-type`.
pub(super) struct Package {
    sections: Vec<String>,
    items: HashMap<String, String>,
    media: HashMap<String, String>,
}

fn package(z: &mut Zip<'_>) -> Result<Package, PreserveError> {
    let hpf = read_text(z, CONTENT_HPF)?;
    let info = rhwp::parser::hwpx::content::parse_content_hpf(&hpf)
        .map_err(|e| perr(format!("content.hpf: {e}")))?;
    if info.section_files.is_empty() {
        return Err(perr("content.hpf에 구역이 없음"));
    }
    let mut items = HashMap::new();
    let mut media = HashMap::new();
    for t in scan_tags(&hpf)? {
        if t.kind == TagKind::Close || local(t.name(&hpf)) != "item" {
            continue;
        }
        let a = attrs(&hpf, &t);
        let get = |k: &str| a.iter().find(|(n, _)| n == k).map(|(_, r)| hpf[r.clone()].to_string());
        if let (Some(id), Some(href)) = (get("id"), get("href")) {
            if let Some(m) = get("media-type") {
                media.insert(id.clone(), m);
            }
            items.insert(id, href);
        }
    }
    Ok(Package { sections: info.section_files, items, media })
}

// ---- 열 때 검사 ----

/// 원본만 보고 보존 병합의 입력이 될 수 있는지(열 때, 싸게): zip이 열린다, content.hpf에 구역이 있다,
/// `Contents/header.xml`과 구역 XML 항목이 있다, 구역 XML 뿌리에 문단 이름공간 접두어가 선언돼 있다
/// (뿌리 태그만 읽고 구역 전체는 풀지 않는다).
pub(crate) fn precheck(orig: &[u8]) -> Result<(), PreserveError> {
    let mut z = open_zip(orig)?;
    let pkg = package(&mut z)?;
    entry_index(&z, HEADER_XML).ok_or_else(|| perr("header.xml이 없음"))?;
    for s in &pkg.sections {
        let head = read_entry_limited(&mut z, s, ROOT_PEEK_BYTES)?;
        // 잘린 앞부분이라 UTF-8 끝이 깨졌을 수 있다. 뿌리 태그까지만 본다.
        let text = match std::str::from_utf8(&head) {
            Ok(t) => t,
            Err(e) => std::str::from_utf8(&head[..e.valid_up_to()]).unwrap_or(""),
        };
        para_prefix(&root_namespaces(text)?)?;
    }
    Ok(())
}

// ---- 기준 ----

/// O·R0' 바이트 → 기준(구역마다 R0' 단위 해시, R0'의 header.xml, O 단위마다 잠김, 문단 단위 수).
/// O와 R0'의 구역 수나 구역의 단위 수가 다르면 오류. O 단위가 잠기는 것은(`unit_locked`):
/// 변경 추적 표지가 있다, R0' 단위를 O에 맞게 고칠 수 없다(접두어·묶음 항목·경로 참조), 고친 R0' 단위의
/// 정규화 토큰열이 O 단위와 다르다, 또는 그 머리 정보 참조·교차 참조를 저장이 받지 않는다.
/// 정규화 토큰열만 다른 단위는 `opt.inner`이고 `model`(R0'를 만든 모형의 모양)이 있으면 단위 안 지도를 만들어 본다
/// (`inner_lock`, 열 칸 문단이 있으면 `Inner`, `Inner.r0`은 O 꼴로 고친 R0' 단위). 그 밖은 잠김이다.
pub(crate) fn capture(
    orig: &[u8],
    r0: &[u8],
    model: Option<&ModelShape>,
    opt: CaptureOptions,
) -> Result<Captured, PreserveError> {
    let mut oz = open_zip(orig)?;
    let mut rz = open_zip(r0)?;
    let o_pkg = package(&mut oz)?;
    let r_pkg = package(&mut rz)?;
    let header = read_entry(&mut rz, HEADER_XML)?;
    let n = r_pkg.sections.len();
    if o_pkg.sections.len() != n {
        return Err(perr(format!("구역 수: O {}, R0' {n}", o_pkg.sections.len())));
    }
    let o_header = read_text(&mut oz, HEADER_XML)?;
    let r_header = std::str::from_utf8(&header).map_err(|_| perr("R0' header.xml이 UTF-8이 아님"))?;
    let tables = (header_id_tables(&o_header)?, header_id_tables(r_header)?);
    let mut fx = Fixer {
        oz,
        rz,
        o_pkg,
        r_pkg,
        prefixes: BTreeMap::new(),
        declares: None,
        items: BTreeMap::new(),
        o_digests: None,
        paths: BTreeSet::new(),
        allow_new: false,
        added: Vec::new(),
    };
    let mut out = Captured {
        sections: Vec::with_capacity(n),
        docinfo_r0: Vec::new(),
        locks: Vec::new(),
        paras: Vec::new(),
        pages: Vec::new(),
        notes: Vec::new(),
        highest: Highest::default(),
        tails: Vec::new(),
    };
    for k in 0..n {
        let r_path = fx.r_pkg.sections[k].clone();
        let rx = read_text(&mut fx.rz, &r_path)?;
        let r_ns = root_namespaces(&rx)?;
        let r_pfx = para_prefix(&r_ns)?;
        let ur = top_units(&rx, &r_pfx)?;
        let hashes = ur.iter().map(|r| unit_hash(&rx[r.clone()], &r_pfx)).collect::<Result<Vec<_>, _>>()?;
        let o_path = fx.o_pkg.sections[k].clone();
        let ox = read_text(&mut fx.oz, &o_path)?;
        let o_ns = root_namespaces(&ox)?;
        let uo = top_units(&ox, &para_prefix(&o_ns)?)?;
        if uo.len() != ur.len() {
            return Err(PreserveError::UnitCount { section: k as u32 });
        }
        out.highest.see(&ox)?;
        fx.set_prefixes(&o_ns, &r_ns);
        let mut locks = Vec::with_capacity(uo.len());
        for (i, (a, b)) in uo.iter().zip(&ur).enumerate() {
            // 단위 안 지도는 모형 문단이 있을 때만 만든다(없으면 짝을 못 짓는다).
            let shape = model.filter(|_| opt.inner).and_then(|m| m.sections.get(k)?.get(i));
            let o_unit = &ox[a.clone()];
            locks.push(match unit_verdict(o_unit, &rx[b.clone()], &mut fx, &tables, shape.is_some())? {
                Verdict::Open => UnitLock::Open,
                Verdict::Locked => UnitLock::Locked,
                Verdict::Differs(fixed) => {
                    shape.and_then(|m| inner_lock(o_unit, &fixed, m, opt)).unwrap_or(UnitLock::Locked)
                }
            });
        }
        let pairs: Vec<(&str, &str, bool)> = uo
            .iter()
            .zip(&ur)
            .zip(&locks)
            .map(|((a, b), l)| (&ox[a.clone()], &rx[b.clone()], matches!(l, UnitLock::Open)))
            .collect();
        out.pages.push(page_def::hwpx_gate(&pairs));
        out.notes.push(note_num::gates::<HwpxNotes>(uo.iter().zip(&ur).map(|(a, b)| (&ox[a.clone()], &rx[b.clone()]))));
        out.sections.push(hashes);
        out.paras.push(uo.len());
        out.locks.push(locks);
    }
    out.docinfo_r0 = header;
    Ok(out)
}

type Tables = BTreeMap<String, Vec<String>>;

/// O 단위 하나의 판정(`unit_verdict`).
enum Verdict {
    /// 고친 R0' 단위가 O와 같은 뜻이고 참조도 받는다(M2의 열림).
    Open,
    /// 변경 추적 표지, 조각 고치기 실패, 머리 정보·교차 참조 거절, 단위를 해석하지 못함.
    Locked,
    /// 다른 까닭은 없고 정규화 토큰열만 다르다. 값은 O 꼴로 고친 R0' 단위(단위 안 지도를 만들어 본다).
    Differs(String),
}

/// O 단위 `o`(R0' 단위 `r`과 짝)의 판정. 단위 안을 해석하지 못하면 잠김. `inner`가 거짓이면 M2와 같이
/// 정규화 토큰열이 다를 때 곧바로 `Locked`(참조 검사를 하지 않는다).
fn unit_verdict(
    o: &str,
    r: &str,
    fx: &mut Fixer<'_, '_>,
    tables: &(Tables, Tables),
    inner: bool,
) -> Result<Verdict, PreserveError> {
    let Ok(tags) = scan_tags(o) else { return Ok(Verdict::Locked) };
    if tags.iter().any(|t| TRACK_MARKS.contains(&local(t.name(o)))) {
        return Ok(Verdict::Locked);
    }
    // R0' 단위를 저장이 쓰는 꼴(O 접두어·O 항목 id)로 고친 뒤 O와 비교한다(rhwp가 다시 매긴 그림 id 등은 다름이 아니다).
    let Ok(fixed) = fx.fix(r) else { return Ok(Verdict::Locked) };
    // 뿌리에 없는 접두어를 우리처럼 개체에 선언해 둔 단위만(우리가 저장한 것) 받는다. 달리 선언한 것은 무엇을 가리키는지 견주지 않는다.
    if fx.declares.is_some() {
        let tags_r = scan_tags(&fixed)?;
        let ours = declared(&fixed, &tags_r);
        if !ours.is_empty() && ours != declared(o, &tags) {
            return Ok(Verdict::Locked);
        }
    }
    let same = same_norm(o, &fixed).unwrap_or(false);
    if !same && !inner {
        return Ok(Verdict::Locked);
    }
    let fixed = [fixed];
    // 토큰열이 다른 단위는 참조를 풀지 못해도 문서 전체를 거절하지 않고 그 단위만 잠근다.
    let refs_ok = if same {
        header_refs_ok(&used_header_refs(&fixed)?, &tables.0, &tables.1)
    } else {
        used_header_refs(&fixed).is_ok_and(|u| header_refs_ok(&u, &tables.0, &tables.1))
    };
    if !refs_ok || check_cross_refs(&fixed, &[o.to_string()]).is_err() {
        return Ok(Verdict::Locked);
    }
    let [fixed] = fixed;
    Ok(if same { Verdict::Open } else { Verdict::Differs(fixed) })
}

/// O 단위 XML `o`와 O 꼴로 고친 R0' 단위 `b`의 단위 안 지도. 두 나무를 세울 수 없거나 모양이 다르거나 열린 글이
/// 없으면 `None`. 자기 부분은 자식 자리를 빈 표지로 바꾼 글의 정규화 토큰열로, 하위 나무는 그 범위의 정규화
/// 토큰열로 견준다(줄 배치·문단 `id`·접두어를 보지 않는다).
fn inner_lock(o: &str, b: &str, model: &ParaShape, opt: CaptureOptions) -> Option<UnitLock> {
    let (to, tb) = (hwpx_tree(o)?, hwpx_tree(b)?);
    let mut eq = |x: &Node, y: &Node| {
        let text = matches!((own_tokens(x, o), own_tokens(y, b)), (Some(p), Some(q)) if toks_eq(&p, &q));
        let whole = text
            && matches!((o.get(x.span()), b.get(y.span())), (Some(p), Some(q)) if same_norm(p, q).unwrap_or(false));
        (text, whole)
    };
    let mut root = root_lock(&to, &tb, model, opt, &mut eq)?;
    let heads = open_heads(&to, &tb, model, |n| inner_hwpx::head_kinds(n, b), |x, y| inner_hwpx::opens_head(x, o, y, b));
    open_notes(&mut root, &to, &tb, model, |n| inner_hwpx::note_count(n, b), |x, y| inner_hwpx::takes_whole(x, o, y, b));
    let ends = open_ends(&to, &tb, model, |n| usize::from(inner_hwpx::is_endnote(n, b)), |x, y| inner_hwpx::opens_endnote(x, o, y, b));
    Some(UnitLock::Inner(Box::new(InnerUnit { r0: b.as_bytes().into(), root, heads, ends })))
}

/// 마디 자기 부분의 정규화 토큰열. 자식 마디 자리는 빈 표지 요소 하나로 둔다(자식 차례를 지킨다).
fn own_tokens(n: &Node, x: &str) -> Option<Vec<Tok>> {
    let mut s = String::new();
    for it in &n.items {
        match it {
            Item::Own(r) => s.push_str(x.get(r.clone())?),
            Item::Child(_) => s.push_str("<_hole/>"),
        }
    }
    norm_tokens(&s).ok()
}

fn toks_eq(a: &[Tok], b: &[Tok]) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|(x, y)| tok_eq(x, y))
}

// ---- 병합 ----

/// 다시 짠 구역 하나에서 R1에서 가져온 조각과 버린 O 단위.
#[derive(Default)]
pub(super) struct Taken {
    /// 고친 단위(R1, O에 맞게 고친 뒤).
    pub(super) rewritten: Vec<String>,
    /// 출력에 그대로 들지 않은 O 단위.
    pub(super) replaced: Vec<String>,
}

/// R1 조각을 O 안에서 같은 뜻이 되게 고친다: 이름공간 접두어를 O 구역 뿌리에서 같은 URI의 접두어로,
/// 묶음 항목 id(`binaryItemIDRef` 등)를 같은 바이트를 가진 O 항목의 id로. 그럴 수 없으면 거절한다.
pub(super) struct Fixer<'o, 'r> {
    pub(super) oz: Zip<'o>,
    pub(super) rz: Zip<'r>,
    pub(super) o_pkg: Package,
    pub(super) r_pkg: Package,
    /// R1 접두어 → O 접두어(구역마다 다시 정한다).
    pub(super) prefixes: BTreeMap<String, String>,
    /// 받은 구역의 뿌리에 `NS_CORE`의 접두어가 없을 때(다른 도구가 만든 파일), 그것을 쓰는 개체마다 여는 태그에 선언할 접두어.
    pub(super) declares: Option<String>,
    /// R1 항목 id → O 항목 id.
    pub(super) items: BTreeMap<String, String>,
    /// O 항목 (id, 바이트 해시), id 순. 처음 쓸 때 만든다.
    pub(super) o_digests: Option<Vec<(String, [u8; 32])>>,
    /// 같은 바이트임을 확인한 경로 참조 값.
    pub(super) paths: BTreeSet<String>,
    /// 같은 바이트의 O 항목이 없는 R1 항목을 새 항목으로 받는가(병합만. 기준을 만들 때는 거절한다).
    pub(super) allow_new: bool,
    /// 이 병합에서 만든 새 항목(만든 차례). 같은 바이트는 하나만.
    pub(super) added: Vec<Added>,
}

/// 병합이 출력에 더할 새 묶음 항목(R1에만 있는 바이트).
pub(super) struct Added {
    /// 출력 매니페스트 id.
    pub(super) id: String,
    /// 출력 zip 경로(= 매니페스트 `href`).
    pub(super) href: String,
    /// 바이트를 읽을 R1 경로.
    pub(super) r_path: String,
    pub(super) media_type: String,
    pub(super) digest: [u8; 32],
}

/// 속성 값에 그대로 넣어도 되는 글(비지 않고 XML 특수 문자가 없다).
fn attr_safe(s: &str) -> bool {
    !s.is_empty() && !s.contains(['"', '\'', '<', '>', '&'])
}

impl Fixer<'_, '_> {
    pub(super) fn set_prefixes(&mut self, o_ns: &BTreeMap<String, String>, r_ns: &BTreeMap<String, String>) {
        self.prefixes.clear();
        for (p, uri) in r_ns {
            let q = if o_ns.get(p) == Some(uri) {
                Some(p.clone())
            } else {
                o_ns.iter().find(|(_, u)| *u == uri).map(|(q, _)| q.clone())
            };
            if let Some(q) = q {
                self.prefixes.insert(p.clone(), q);
            }
        }
        // 받은 뿌리는 고치지 않는다. 그 접두어가 받은 뿌리에서 다른 것을 가리키면 쓰지 않는다.
        let core = r_ns.iter().find(|(p, uri)| *uri == NS_CORE && !self.prefixes.contains_key(*p) && !o_ns.contains_key(*p));
        self.declares = core.map(|(p, _)| p.clone());
    }

    fn prefix_for(&self, p: &str) -> Result<String, PreserveError> {
        self.prefixes.get(p).cloned().ok_or(PreserveError::Unsupported)
    }

    fn item_for(&mut self, v: &str) -> Result<String, PreserveError> {
        if let Some(o) = self.items.get(v) {
            return Ok(o.clone());
        }
        let r_path = self.r_pkg.items.get(v).ok_or(PreserveError::Unsupported)?.clone();
        let rb = read_entry(&mut self.rz, &r_path).map_err(|_| PreserveError::Unsupported)?;
        let same_id = match self.o_pkg.items.get(v).cloned() {
            Some(o_path) => read_entry(&mut self.oz, &o_path).is_ok_and(|ob| ob == rb),
            None => false,
        };
        let found = if same_id {
            v.to_string()
        } else {
            if self.o_digests.is_none() {
                let mut ids: Vec<(String, String)> =
                    self.o_pkg.items.iter().map(|(a, b)| (a.clone(), b.clone())).collect();
                ids.sort();
                let mut d = Vec::with_capacity(ids.len());
                for (id, path) in ids {
                    if let Ok(b) = read_entry(&mut self.oz, &path) {
                        d.push((id, Sha256::digest(&b).into()));
                    }
                }
                self.o_digests = Some(d);
            }
            let want: [u8; 32] = Sha256::digest(&rb).into();
            let o_id = self.o_digests.iter().flatten().find(|(_, h)| *h == want).map(|(id, _)| id.clone());
            let id = match o_id {
                Some(id) => id,
                None if self.allow_new => self.new_item(v, &r_path, want)?,
                None => return Err(PreserveError::Unsupported),
            };
            // 속성 값에 그대로 넣으므로 특수 문자가 든 id는 쓰지 않는다.
            if !attr_safe(&id) {
                return Err(PreserveError::Unsupported);
            }
            id
        };
        self.items.insert(v.to_string(), found.clone());
        Ok(found)
    }

    /// R1 항목 `v`(경로 `r_path`, 바이트 해시 `digest`, 같은 바이트의 O 항목 없음)의 새 항목 id. 같은 바이트의 새 항목이
    /// 이미 있으면 그 id. 아니면 id는 `v`가 O·새 항목에 없으면 `v`, 있으면 비어 있는 `bitgeulN`(N은 1부터). 경로는 R1 경로가
    /// O 묶음·매니페스트·새 항목에 없으면 그 경로, 있으면 비어 있는 `BinData/bitgeulN.<R1 확장자>`. 결정적이다.
    fn new_item(&mut self, v: &str, r_path: &str, digest: [u8; 32]) -> Result<String, PreserveError> {
        if let Some(a) = self.added.iter().find(|a| a.digest == digest) {
            return Ok(a.id.clone());
        }
        let media_type = self.r_pkg.media.get(v).cloned().ok_or(PreserveError::Unsupported)?;
        let r_path = r_path.trim_start_matches("./").trim_start_matches('/').to_string();
        if !attr_safe(&media_type) || !attr_safe(&r_path) {
            return Err(PreserveError::Unsupported);
        }
        let id_taken = |me: &Self, id: &str| me.o_pkg.items.contains_key(id) || me.added.iter().any(|a| a.id == id);
        let path_taken = |me: &Self, p: &str| {
            entry_index(&me.oz, p).is_some()
                || me.o_pkg.items.values().any(|h| h.trim_start_matches("./").trim_start_matches('/') == p)
                || me.added.iter().any(|a| a.href == p)
        };
        let id = if attr_safe(v) && !id_taken(self, v) {
            v.to_string()
        } else {
            (1u32..)
                .map(|n| format!("bitgeul{n}"))
                .find(|id| !id_taken(self, id))
                .ok_or(PreserveError::Unsupported)?
        };
        let href = if !path_taken(self, &r_path) {
            r_path.clone()
        } else {
            let ext = r_path
                .rsplit_once('/')
                .map_or(r_path.as_str(), |(_, f)| f)
                .rsplit_once('.')
                .map(|(_, e)| e)
                .filter(|e| !e.is_empty())
                .ok_or(PreserveError::Unsupported)?
                .to_string();
            (1u32..)
                .map(|n| format!("BinData/bitgeul{n}.{ext}"))
                .find(|p| !path_taken(self, p))
                .ok_or(PreserveError::Unsupported)?
        };
        if !attr_safe(&href) {
            return Err(PreserveError::Unsupported);
        }
        self.added.push(Added { id: id.clone(), href, r_path, media_type, digest });
        Ok(id)
    }

    fn check_path(&mut self, v: &str) -> Result<(), PreserveError> {
        if self.paths.contains(v) {
            return Ok(());
        }
        match (read_entry(&mut self.oz, v), read_entry(&mut self.rz, v)) {
            (Ok(a), Ok(b)) if a == b => {
                self.paths.insert(v.to_string());
                Ok(())
            }
            _ => Err(PreserveError::Unsupported),
        }
    }

    /// R1 조각 하나를 O에 맞게 고친다. 받은 뿌리에 없는 접두어(`declares`)는 그것을 쓰는 개체의 여는 태그에 선언한다: 문단의 태그에 적으면
    /// 단위 안만 바꾸는 병합이 개체만 옮길 때 선언을 잃는다.
    pub(super) fn fix(&mut self, f: &str) -> Result<String, PreserveError> {
        let mut edits: Vec<(Range<usize>, String)> = Vec::new();
        // 열린 요소마다 (이름, 이름이 끝나는 자리, 선언했는가).
        let mut open: Vec<(&str, usize, bool)> = Vec::new();
        let declares = self.declares.clone();
        for t in scan_tags(f)? {
            if t.kind != TagKind::Close {
                open.push((local(t.name(f)), t.name.1, false));
            }
            let core = |n: &str| declares.is_some() && prefix(n) == declares.as_deref();
            if t.kind != TagKind::Close && (core(t.name(f)) || attr_spans(f, &t).iter().any(|(n, _)| core(&f[n.clone()]))) {
                let k = (1..open.len()).rev().find(|k| open[k - 1].0 == "run").ok_or(PreserveError::Unsupported)?;
                let (name, end, done) = &mut open[k];
                if !DRAWN.contains(name) {
                    return Err(PreserveError::Unsupported);
                }
                if !std::mem::replace(done, true) {
                    edits.push((*end..*end, format!(" xmlns:{}=\"{NS_CORE}\"", declares.as_deref().unwrap_or_default())));
                }
            }
            if t.kind != TagKind::Open {
                open.pop();
            }
            if let Some(p) = prefix(t.name(f)).filter(|p| Some(*p) != declares.as_deref()) {
                let q = self.prefix_for(p)?;
                if q != p {
                    edits.push((t.name.0..t.name.0 + p.len(), q));
                }
            }
            if t.kind == TagKind::Close {
                continue;
            }
            for (nr, vr) in attr_spans(f, &t) {
                let n = &f[nr.clone()];
                // 조각 안 이름공간 선언은 다루지 않는다.
                if n == "xmlns" || n.starts_with("xmlns:") {
                    return Err(PreserveError::Unsupported);
                }
                if let Some(p) = prefix(n).filter(|p| Some(*p) != declares.as_deref()) {
                    if p != "xml" {
                        let q = self.prefix_for(p)?;
                        if q != p {
                            edits.push((nr.start..nr.start + p.len(), q));
                        }
                    }
                }
                let (a, v) = (local(n), &f[vr.clone()]);
                if v.is_empty() {
                    continue;
                }
                if MANIFEST_REFS.contains(&a) {
                    let o = self.item_for(v)?;
                    if o != v {
                        edits.push((vr, o));
                    }
                } else if PATH_REFS.contains(&a) {
                    self.check_path(v)?;
                }
            }
        }
        edits.sort_by_key(|(r, _)| r.start);
        let mut out = String::with_capacity(f.len() + edits.len() * 4);
        let mut at = 0usize;
        for (r, s) in edits {
            out.push_str(&f[at..r.start]);
            out.push_str(&s);
            at = r.end;
        }
        out.push_str(&f[at..]);
        Ok(out)
    }
}

/// 이름공간 선언마다 (그것이 적힌 요소, 선언, 주소).
fn declared<'x>(x: &'x str, tags: &[Tag]) -> Vec<(&'x str, &'x str, &'x str)> {
    let of = |t: &Tag| {
        let spans = attr_spans(x, t).into_iter().map(|(n, v)| (&x[n], &x[v]));
        spans.filter(|(n, _)| *n == "xmlns" || n.starts_with("xmlns:")).map(|(n, v)| (local(t.name(x)), n, v)).collect::<Vec<_>>()
    };
    tags.iter().filter(|t| t.kind != TagKind::Close).flat_map(of).collect()
}

/// 빈칸과 XML 주석뿐인지(문단 사이에 두어도 뜻이 없는 것).
fn blank_or_comments(s: &str) -> bool {
    let mut s = s.trim_start();
    while let Some(rest) = s.strip_prefix("<!--") {
        match rest.find("-->") {
            Some(e) => s = rest[e + 3..].trim_start(),
            None => return false,
        }
    }
    s.is_empty()
}

pub(crate) fn merge(
    base: &PreserveBase,
    r1: &[u8],
    journal: &EditJournal,
    opt: &PreserveOptions,
) -> Result<(Vec<u8>, MergeReport), PreserveError> {
    // 줄 배치 빼기·bit 31 지우기는 HWP 한컴 꾸러미 전용이다.
    if opt.edited_lineseg != EditedLineSeg::Keep {
        return Err(PreserveError::Unsupported);
    }
    let mut oz = open_zip(&base.orig)?;
    let mut rz = open_zip(r1)?;
    let o_pkg = package(&mut oz)?;
    let r_pkg = package(&mut rz)?;

    // 머리 정보: R1이 R0'와 같으면(글만 고쳤다) 출력은 O 것. 다르면 O에 덧붙은 요소만 끼운 O'(M3d).
    let r_header = read_entry(&mut rz, HEADER_XML)?;
    let mut augmented: Option<(String, Vec<(String, u32)>)> = None;
    let header_differs = r_header != base.docinfo_r0;
    if header_differs {
        let o_header = read_text(&mut oz, HEADER_XML)?;
        let r0 = std::str::from_utf8(&base.docinfo_r0).map_err(|_| PreserveError::HeaderChanged)?;
        let r1h = std::str::from_utf8(&r_header).map_err(|_| PreserveError::HeaderChanged)?;
        // 덧붙은 요소의 쓰임은 R1 본문 전체로 센다.
        let mut r_sections = Vec::with_capacity(r_pkg.sections.len());
        for p in &r_pkg.sections {
            r_sections.push(read_text(&mut rz, p)?);
        }
        let used = used_header_refs(&r_sections)?;
        let aug = augment_header(&o_header, r0, r1h, &used, HEADER_APPEND).map_err(|_| PreserveError::HeaderChanged)?;
        if aug.header != o_header {
            augmented = Some((aug.header, aug.appended));
        }
    }
    let n = base.sections.len();
    if r_pkg.sections.len() > n {
        return Err(PreserveError::NewSection);
    }
    // rhwp는 header의 secCnt만큼 앞 구역만 읽는다. 그 뒤 O 구역은 손대지 않고 둔다.
    if r_pkg.sections.len() != n || o_pkg.sections.len() < n {
        return Err(perr(format!(
            "구역 수: O {}, 기준 {n}, R1 {}",
            o_pkg.sections.len(),
            r_pkg.sections.len()
        )));
    }

    let mut fx = Fixer {
        oz,
        rz,
        o_pkg,
        r_pkg,
        prefixes: BTreeMap::new(),
        declares: None,
        items: BTreeMap::new(),
        o_digests: None,
        paths: BTreeSet::new(),
        allow_new: true,
        added: Vec::new(),
    };
    let mut report = MergeReport { docinfo_original: augmented.is_none(), ..MergeReport::default() };
    let mut replace: BTreeMap<String, String> = BTreeMap::new();
    if let Some((h, appended)) = &augmented {
        let name = fx
            .oz
            .file_names()
            .filter_map(|n| n.ok().map(|c| c.into_owned()))
            .find(|n| n.trim_start_matches("./").trim_start_matches('/') == HEADER_XML)
            .unwrap_or_else(|| HEADER_XML.to_string());
        replace.insert(name, h.clone());
        report.header_appended = appended.clone();
    }
    let mut taken = Taken::default();
    for k in 0..n {
        let r_path = fx.r_pkg.sections[k].clone();
        let rx = read_text(&mut fx.rz, &r_path)?;
        let r_ns = root_namespaces(&rx)?;
        let r_pfx = para_prefix(&r_ns)?;
        let ur = top_units(&rx, &r_pfx)?;
        let map = journal.section(k as u32);
        // 손대지 않은 구역이고 R1 단위가 R0'와 모두 같으면(문단 id만 밀린 것 포함) O 구역 그대로.
        if map.is_none() && ur.len() == base.sections[k].len() {
            let same = ur
                .iter()
                .zip(&base.sections[k])
                .map(|(r, h)| unit_hash(&rx[r.clone()], &r_pfx).map(|x| x.full == h.full))
                .collect::<Result<Vec<bool>, _>>()?;
            if same.iter().all(|s| *s) {
                continue;
            }
        }
        let o_path = fx.o_pkg.sections[k].clone();
        let ox = read_text(&mut fx.oz, &o_path)?;
        let o_ns = root_namespaces(&ox)?;
        let o_pfx = para_prefix(&o_ns)?;
        fx.set_prefixes(&o_ns, &r_ns);
        let merged = merge_section(
            k as u32,
            Side { x: &ox, pfx: &o_pfx },
            Base {
                hashes: &base.sections[k],
                locks: base.locks.get(k).map(Vec::as_slice).unwrap_or(&[]),
                page: base.pages.get(k).and_then(|g| g.vals),
                notes: base.notes.get(k),
            },
            Side { x: &rx, pfx: &r_pfx },
            map,
            journal,
            opt,
            &mut report,
            &mut taken,
            &mut fx,
        )?;
        if merged != ox {
            replace.insert(o_path, merged);
        }
    }

    let o_names: BTreeSet<String> =
        fx.oz.file_names().filter_map(|n| n.ok().map(|c| c.into_owned())).collect();
    let taken_r: BTreeSet<&str> = fx.added.iter().map(|a| a.r_path.as_str()).collect();
    report.dropped_streams = fx
        .rz
        .file_names()
        .filter_map(|n| n.ok().map(|c| c.into_owned()))
        .filter(|n| !o_names.contains(n) && !taken_r.contains(n.as_str()))
        .collect();

    // 지운 그림의 파일과 목록 항목(`bin_items`).
    let gone = bin_items::dropped(&mut fx.oz, &replace);
    let hpf_name = fx
        .oz
        .file_names()
        .filter_map(|n| n.ok().map(|c| c.into_owned()))
        .find(|n| plain_name(n) == CONTENT_HPF)
        .unwrap_or_else(|| CONTENT_HPF.to_string());
    if let Some(hpf) = gone.hpf {
        replace.insert(hpf_name.clone(), hpf);
    }

    // 새 묶음 항목: R1 바이트를 다시 읽어 해시를 확인하고, content.hpf에 한 줄씩 더한다.
    let mut extra: Vec<NewEntry> = Vec::with_capacity(fx.added.len());
    if !fx.added.is_empty() {
        for a in &fx.added {
            let data = read_entry(&mut fx.rz, &a.r_path)?;
            if <[u8; 32]>::from(Sha256::digest(&data)) != a.digest {
                return Err(perr(format!("R1 {}의 바이트가 달라짐", a.r_path)));
            }
            let i = entry_index(&fx.rz, &a.r_path).ok_or_else(|| perr(format!("R1에 {}가 없음", a.r_path)))?;
            let f = fx.rz.by_index_raw(i).map_err(|e| perr(format!("{} 열기: {e}", a.r_path)))?;
            extra.push(NewEntry { name: a.href.clone(), data, method: f.compression(), modified: f.last_modified() });
            report.added_items.push(a.href.clone());
        }
        let items: Vec<NewItem> = fx
            .added
            .iter()
            .map(|a| NewItem { id: a.id.clone(), href: a.href.clone(), media_type: a.media_type.clone() })
            .collect();
        let hpf = match replace.remove(&hpf_name) {
            Some(cut) => cut,
            None => read_text(&mut fx.oz, CONTENT_HPF)?,
        };
        replace.insert(hpf_name, insert_manifest_items(&hpf, &items)?);
    }

    if replace.is_empty() {
        return Ok((base.orig.to_vec(), report));
    }
    if !taken.rewritten.is_empty() {
        // 덧붙이기를 했으면 O' 기준으로 본다(O'의 표는 R1 표의 앞부분이다).
        let o_header = match &augmented {
            Some((h, _)) => h.clone(),
            None => read_text(&mut fx.oz, HEADER_XML)?,
        };
        let r_header = String::from_utf8(r_header).map_err(|_| perr("R1 header.xml이 UTF-8이 아님"))?;
        check_header_refs(&taken.rewritten, &taken.replaced, &o_header, &r_header, header_differs)?;
        if check_cross_refs(&taken.rewritten, &taken.replaced).is_err() {
            // 늘어난 참조가 새 메모와 새 필드의 것뿐이면 받는다(`new_memo`).
            let paths = fx.o_pkg.sections.clone();
            let was = paths.iter().map(|p| read_text(&mut fx.oz, p)).collect::<Result<Vec<_>, _>>()?;
            let now: Vec<String> = paths.iter().zip(&was).map(|(p, x)| replace.get(p).unwrap_or(x).clone()).collect();
            check_refs_but(&new_fields(&was, &now)?, &taken.rewritten, &taken.replaced)?;
        }
        for u in &taken.replaced {
            let tags = scan_tags(u)?;
            if tags.iter().any(|t| TRACK_MARKS.contains(&local(t.name(u)))) {
                return Err(PreserveError::Unsupported);
            }
        }
    }
    write_zip(&mut fx.oz, &replace, &gone.files, &extra).map(|out| (out, report))
}

#[derive(Clone, Copy)]
struct Side<'a> {
    x: &'a str,
    pfx: &'a str,
}

/// 구역 하나의 기준: R0' 단위 해시, O 단위 잠금, R0'의 용지 값(`page_def`. 읽지 못했으면 `None`이고 예전 규칙만 쓴다), R0'의
/// 각주·미주 번호(`note_num`).
struct Base<'a> {
    hashes: &'a [UnitHash],
    locks: &'a [UnitLock],
    page: Option<PageVals>,
    notes: Option<&'a NoteGates>,
}

/// 구역 XML 하나 병합. `map`이 `None`이면 항등 지도.
/// 잠긴 O 단위를 R1 단위로 바꾸거나 빼야 하면 `Locked`(이중 안전).
#[allow(clippy::too_many_arguments)]
fn merge_section(
    section: u32,
    o: Side<'_>,
    base: Base<'_>,
    r: Side<'_>,
    map: Option<&[Option<u32>]>,
    journal: &EditJournal,
    opt: &PreserveOptions,
    report: &mut MergeReport,
    taken: &mut Taken,
    fx: &mut Fixer<'_, '_>,
) -> Result<String, PreserveError> {
    let (h0, locks) = (base.hashes, base.locks);
    let uo = top_units(o.x, o.pfx)?;
    let ur = top_units(r.x, r.pfx)?;
    if uo.len() != h0.len() || locks.len() != uo.len() || uo.is_empty() || ur.is_empty() {
        return Err(PreserveError::UnitCount { section });
    }
    // 단위 사이 원문은 빈칸·주석뿐이어야 한다(그 밖의 것을 잃지 않게).
    for w in uo.windows(2) {
        if !blank_or_comments(&o.x[w[0].end..w[1].start]) {
            return Err(perr(format!("구역 {section}: 문단 사이에 다른 것이 있음")));
        }
    }
    for w in ur.windows(2) {
        if !r.x[w[0].end..w[1].start].trim().is_empty() {
            return Err(perr(format!("구역 {section}: R1 문단 사이에 다른 것이 있음")));
        }
    }
    let identity: Vec<Option<u32>>;
    let map = match map {
        Some(m) => m,
        None => {
            identity = (0..uo.len() as u32).map(Some).collect();
            &identity
        }
    };
    if map.len() != ur.len() {
        return Err(PreserveError::UnitCount { section });
    }
    let mut last: Option<u32> = None;
    for oi in map.iter().flatten() {
        if *oi as usize >= uo.len() {
            return Err(PreserveError::UnitCount { section });
        }
        if last.is_some_and(|l| l >= *oi) {
            return Err(perr(format!("구역 {section} 편집 지도의 원본 번호가 늘어나지 않음")));
        }
        last = Some(*oi);
    }

    let layout = super::untouched_layout(section, journal, opt);
    // 본문 폭이 바뀐(또는 바뀌었다가 돌아온) 구역인가(`page_def`): 원본에서 온 단위의 줄 배치를 R1에 맞춘다.
    let r_page = page_def::hwpx_vals(&r.x[ur[0].clone()]);
    let wide = journal.refolded(section)
        || matches!((base.page, r_page), (Some(b), Some(v)) if b.body_width() != v.body_width());
    // 각주나 미주를 넣거나 지워 다시 매긴 번호의 종류들(`note_num`).
    let misfit = |why| PreserveError::InnerConflict { section, why };
    let renoted = note_num::renoted(journal, section, base.notes).map_err(misfit)?;
    let mut used = vec![false; uo.len()];
    let mut out = String::with_capacity(o.x.len().max(r.x.len()));
    out.push_str(&o.x[..uo[0].start]);
    for (i, m) in map.iter().enumerate() {
        let r_unit = &r.x[ur[i].clone()];
        // R1의 번호를 R0' 것으로 되돌려 놓고 고른 뒤, 고른 조각에 R1의 번호를 심는다.
        let back = m.and_then(|oi| note_num::all_back::<HwpxNotes>(r_unit, base.notes, &renoted, oi));
        let r_unit = back.as_ref().map_or(r_unit, |(u, _)| u.as_str());
        let mut from_o = false;
        let mut piece: String = match m {
            Some(oi) => {
                let oi = *oi as usize;
                let o_unit = &o.x[uo[oi].clone()];
                let h = unit_hash(r_unit, r.pfx)?;
                if h.full == h0[oi].full {
                    report.kept += 1;
                    from_o = true;
                    o_unit.to_string()
                } else if h.masked == h0[oi].masked {
                    from_o = true;
                    // 이식하지 않을 때는 `graft`를 부르지 않는다(`Fixer`에 R1 조각을 들이지 않게).
                    let grafted = match layout {
                        LayoutPolicy::Graft => graft(o_unit, o.pfx, r_unit, r.pfx, fx)?,
                        LayoutPolicy::KeepOriginal => None,
                    };
                    match (layout, grafted) {
                        (LayoutPolicy::Graft, Some(g)) => {
                            report.grafted += 1;
                            g
                        }
                        // 이식할 수 없으면 원본 줄 배치를 둔다. 글은 같다.
                        _ => {
                            report.kept += 1;
                            o_unit.to_string()
                        }
                    }
                } else if let Some(p) = base.page.and_then(|b| page_def::hwpx_plant(o_unit, &b, &h0[oi], r_unit, r.pfx)) {
                    // 바뀐 것이 용지 값뿐이다: 잠긴 단위라도 원본에 값만 심는다.
                    from_o = true;
                    report.planted += 1;
                    match layout {
                        LayoutPolicy::Graft => graft(&p, o.pfx, r_unit, r.pfx, fx)?.unwrap_or(p),
                        LayoutPolicy::KeepOriginal => p,
                    }
                } else {
                    match &locks[oi] {
                        UnitLock::Open => {
                            report.rewritten += 1;
                            let fixed = fx.fix(r_unit)?;
                            taken.rewritten.push(fixed.clone());
                            fixed
                        }
                        UnitLock::Locked => return Err(PreserveError::Locked { section }),
                        UnitLock::Inner(inner) => {
                            // R1 단위를 O 꼴로 고친 뒤 세 갈래로 병합한다. 병합본·O 단위는 머리 참조·교차 참조 검사를 받는다.
                            let fixed = fx.fix(r_unit)?;
                            let at = UnitAt { section, para: oi as u32, journal };
                            let merged = inner_hwpx::merge_unit(o_unit, inner, &fixed, at, opt, wide)?;
                            report.inner += 1;
                            from_o = true;
                            taken.rewritten.push(merged.clone());
                            taken.replaced.push(o_unit.to_string());
                            merged
                        }
                    }
                }
            }
            None => {
                report.rewritten += 1;
                let fixed = fx.fix(r_unit)?;
                taken.rewritten.push(fixed.clone());
                fixed
            }
        };
        if wide && from_o {
            match page_def::hwpx_relayout(&piece, r_unit, &mut |s| fx.fix(s)) {
                Some(p) if p == piece => {}
                Some(p) => {
                    report.relaid += 1;
                    piece = p;
                }
                // 통째로 열린 단위는 R1과 뜻이 같으므로 R1을 쓴다.
                None if m.is_some_and(|oi| matches!(locks[oi as usize], UnitLock::Open)) => {
                    report.rewritten += 1;
                    from_o = false;
                    piece = fx.fix(r_unit)?;
                    taken.rewritten.push(piece.clone());
                }
                None => return Err(PreserveError::InnerConflict { section, why: "줄 배치" }),
            }
        }
        if let Some((_, v)) = &back {
            let p = note_num::plant::<HwpxNotes>(piece.clone(), v).map_err(misfit)?;
            report.renumbered += u32::from(from_o && p != piece);
            piece = p;
        }
        if i > 0 {
            // 원본에서 이웃한 단위 사이면 O 원문(주석 포함), 아니면 R1의 사이 빈칸.
            let gap = match (map[i - 1], *m) {
                (Some(a), Some(b)) if b == a + 1 => &o.x[uo[a as usize].end..uo[b as usize].start],
                _ => &r.x[ur[i - 1].end..ur[i].start],
            };
            out.push_str(gap);
        }
        if let (true, Some(oi)) = (from_o, m) {
            used[*oi as usize] = true;
        }
        out.push_str(&piece);
    }
    out.push_str(&o.x[uo[uo.len() - 1].end..]);
    if used.iter().zip(locks).any(|(u, l)| !u && !matches!(l, UnitLock::Open)) {
        return Err(PreserveError::Locked { section });
    }
    for (oi, u) in used.iter().zip(&uo) {
        if !oi {
            taken.replaced.push(o.x[u.clone()].to_string());
        }
    }
    Ok(out)
}

/// 단위 바로 아래에 있는(최상위 문단의) 줄 배치 요소가 `spans`의 몇째인가.
fn own_span(tags: &[Tag], spans: &[Range<usize>]) -> Option<usize> {
    let mut depth = 0usize;
    let mut own = None;
    for t in tags {
        if t.kind == TagKind::Close {
            depth = depth.saturating_sub(1);
            continue;
        }
        if depth == 1 && own.is_none() {
            own = spans.iter().position(|s| s.start == t.start);
        }
        depth += usize::from(t.kind == TagKind::Open);
    }
    own
}

/// O 단위의 줄 배치 요소들을 R1 단위의 것(O에 맞게 고친 것)으로 차례로 바꾼다. 수가 다르면(칸을 고쳤다 되돌려 칸 문단에 줄이 생겼다) 최상위 문단의
/// 것만 바꾼다. 그마저 받은 것으로 두면 위에서 밀린 만큼 자리가 어긋난다. 줄이 없이 온 최상위 문단에 R1이 줄을 적었으면(그림이 옆에 와서 비켜 간
/// 줄이다) 그것을 넣는다. R1의 그 문단에 없으면 `None`.
fn graft(
    o: &str,
    o_pfx: &str,
    r: &str,
    r_pfx: &str,
    fx: &mut Fixer<'_, '_>,
) -> Result<Option<String>, PreserveError> {
    let (to, tr) = (scan_tags(o)?, scan_tags(r)?);
    let (mut so, mut sr) = (lineseg_spans(o, &to, o_pfx)?, lineseg_spans(r, &tr, r_pfx)?);
    // 최상위 문단의 것은 단위 바로 아래의 자식이다. 흔히 맨 끝이지만 뒤에 주석이나 글 묶음이 더 오거나 맨 앞에 있기도 하다.
    let own_o = own_span(&to, &so).map(|i| so.remove(i));
    let own_r = own_span(&tr, &sr).map(|i| sr.remove(i));
    let mut pairs: Vec<(Range<usize>, Range<usize>)> = match (own_o, own_r) {
        (Some(_), None) => return Ok(None),
        (None, None) => Vec::new(),
        (Some(a), Some(b)) => vec![(a, b)],
        (None, Some(b)) => o.rfind("</").map(|end| (end..end, b)).into_iter().collect(),
    };
    if so.len() == sr.len() {
        pairs.extend(so.into_iter().zip(sr));
        pairs.sort_by_key(|(a, _)| a.start);
    }
    if pairs.is_empty() {
        return Ok(None);
    }
    let mut out = String::with_capacity(o.len() + r.len() / 4);
    let mut at = 0usize;
    for (a, b) in pairs {
        out.push_str(&o[at..a.start]);
        out.push_str(&fx.fix(&r[b.clone()])?);
        at = a.end;
    }
    out.push_str(&o[at..]);
    Ok(Some(out))
}

/// 머리 정보 표마다(접두어 없는 이름) `id` 값 열.
fn header_id_tables(h: &str) -> Result<BTreeMap<String, Vec<String>>, PreserveError> {
    let wanted: BTreeSet<&str> = HEADER_REFS.iter().map(|(_, e)| *e).collect();
    let mut out: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for t in scan_tags(h)? {
        if t.kind == TagKind::Close {
            continue;
        }
        let name = local(t.name(h));
        if !wanted.contains(name) {
            continue;
        }
        if let Some((_, r)) = attrs(h, &t).into_iter().find(|(n, _)| n == "id") {
            out.entry(name.to_string()).or_default().push(h[r].to_string());
        }
    }
    Ok(out)
}

/// rhwp가 O 표를 `id` 자리에 놓았다(빈 번호는 기본값으로 메움)고 알 수 있고, 고친 단위가 쓰는 번호가 모두
/// O에 있는 번호인지. O `id`는 겹치지 않는 수, R1은 0이나 1부터 O의 가장 큰 번호까지 빈틈없는 열이어야 한다.
/// 차례로 놓았다면 R1 길이는 O 요소 수이므로, O가 차례대로가 아니면 두 길이가 달라야 놓은 방식이 가려진다.
fn placed_by_id(o: &[String], r: &[String], used: &BTreeSet<String>) -> bool {
    let num = |v: &[String]| v.iter().map(|s| s.parse::<u64>().ok()).collect::<Option<Vec<u64>>>();
    let (Some(o), Some(r)) = (num(o), num(r)) else { return false };
    let mut sorted = o.clone();
    sorted.sort_unstable();
    sorted.dedup();
    let (Some(&o_min), Some(&o_max), Some(&r0)) = (sorted.first(), sorted.last(), r.first()) else { return false };
    let in_order = o.windows(2).all(|w| w[0] < w[1]);
    sorted.len() == o.len()
        && r0 <= 1
        && r.windows(2).all(|w| w[1] == w[0] + 1)
        && r.last() == Some(&o_max)
        && o_min >= r0
        && (in_order || r.len() != o.len())
        && used.iter().all(|u| u.parse::<u64>().is_ok_and(|u| sorted.binary_search(&u).is_ok()))
}

/// 고친 단위가 쓰는 머리 정보 참조는 O와 R1에서 같은 요소를 가리켜야 한다: 표의 `id` 열이 같거나,
/// rhwp가 O 요소를 `id` 자리에 그대로 놓은 것이 확실하고 쓰는 번호가 O에 있어야 한다.
/// `augmented`면 `o_header`는 덧붙이기를 거친 머리(O', 넣을 것이 없었으면 O)이고, R1 표 끝에서 넣지 않은
/// (쓰이지 않는) 요소는 R1 표에서 뗀다.
///
/// "처음부터 빈 참조" 규칙: 받은 파일의 단위(`replaced`)가 이미 쓰던 번호로, O'에도 떼기 전 R1 표에도 없는 것은 받는다. 처음부터
/// 가리키는 것이 없던 번호(1부터 세는 표를 가리키는 "0" 따위)를 옮겨 적었을 뿐이다. 넣지 않은 요소를 가리키면 R1 표에는 있으므로
/// 거절이고, 받은 파일이 쓰지 않던 빈 번호도 거절이다. 글만 고친 저장(`augmented`가 아님)은 예전부터 이런 번호를 그대로 둔다.
fn check_header_refs(
    rewritten: &[String],
    replaced: &[String],
    o_header: &str,
    r_header: &str,
    augmented: bool,
) -> Result<(), PreserveError> {
    let used = used_header_refs(rewritten)?;
    if used.is_empty() {
        return Ok(());
    }
    let o = header_id_tables(o_header)?;
    let mut r = header_id_tables(r_header)?;
    if augmented {
        // 처음부터 빈 참조: 표마다 받은 단위가 쓰던 번호 가운데 R1 표에도 없는 것.
        let mut empty = used_header_refs(replaced)?;
        for (t, vals) in &mut empty {
            vals.retain(|v| !r.get(*t).is_some_and(|rv| rv.contains(v)));
        }
        for (t, ov) in &o {
            if let Some(rv) = r.get_mut(t) {
                if rv.len() > ov.len() && rv.starts_with(ov) {
                    rv.truncate(ov.len());
                }
            }
        }
        // 뗀 뒤에는 쓰는 번호가 O' 표에 있어야 한다.
        let was_empty = |t: &str, v: &String| empty.get(t).is_some_and(|vals| vals.contains(v));
        let missing =
            used.iter().any(|(t, vals)| o.get(*t).is_some_and(|ov| vals.iter().any(|v| !ov.contains(v) && !was_empty(t, v))));
        if missing {
            return Err(PreserveError::HeaderChanged);
        }
    }
    if header_refs_ok(&used, &o, &r) {
        Ok(())
    } else {
        Err(PreserveError::HeaderChanged)
    }
}

/// 단위들이 쓰는 머리 정보 참조: 표 이름 → 쓰는 번호들.
fn used_header_refs(units: &[String]) -> Result<BTreeMap<&'static str, BTreeSet<String>>, PreserveError> {
    let mut used: BTreeMap<&'static str, BTreeSet<String>> = BTreeMap::new();
    for u in units {
        for t in scan_tags(u)?.iter().filter(|t| t.kind != TagKind::Close) {
            for (n, v) in attrs(u, t) {
                if let Some((_, e)) = HEADER_REFS.iter().find(|(a, _)| *a == local(&n)) {
                    used.entry(e).or_default().insert(u[v].to_string());
                }
            }
        }
    }
    Ok(used)
}

fn header_refs_ok(used: &BTreeMap<&'static str, BTreeSet<String>>, o: &Tables, r: &Tables) -> bool {
    used.iter().all(|(t, vals)| {
        let (ot, rt) = (o.get(*t), r.get(*t));
        ot == rt || matches!((ot, rt), (Some(a), Some(b)) if placed_by_id(a, b, vals))
    })
}

/// 문서 안 교차 참조 값(모르는 `…IDRef`, 누름틀 시작 `id`)의 모음. 빈 값은 가리키는 것이 없어 뺀다.
fn cross_refs(units: &[String]) -> Result<BTreeMap<(String, String), usize>, PreserveError> {
    let mut out: BTreeMap<(String, String), usize> = BTreeMap::new();
    for u in units {
        for t in scan_tags(u)?.iter().filter(|t| t.kind != TagKind::Close) {
            let el = local(t.name(u)).to_string();
            for (n, v) in attrs(u, t) {
                let a = local(&n);
                if u[v.clone()].is_empty() {
                    continue;
                }
                let known = HEADER_REFS.iter().any(|(h, _)| *h == a)
                    || MANIFEST_REFS.contains(&a)
                    || PATH_REFS.contains(&a);
                let cross = (a.ends_with("IDRef") && !known) || (el == "fieldBegin" && a == "id");
                // rhwp가 새 칸(줄·칸 넣기, 나누기, 새 표)의 `subList`에 쓰는 빈 연결 목록 참조("0" = 이어진 목록 없음)는
                // 가리키는 것이 없다. 다른 값이나 다른 요소는 지금처럼 센다(M3e T9).
                let empty_link = el == "subList" && LINK_LIST_REFS.contains(&a) && &u[v.clone()] == "0";
                if cross && !empty_link {
                    *out.entry((format!("{el}@{a}"), u[v].to_string())).or_default() += 1;
                }
            }
        }
    }
    Ok(out)
}

/// 고친 단위들의 교차 참조 값은 바뀐 O 단위들에 있던 것이어야 한다(같은 값이 같은 수 이하로).
/// 지우기로 참조가 줄어드는 것은 R1과 같은 결과다. 새 값이나 늘어난 값은 rhwp가 번호를 다시 매긴 것일 수 있어 거절.
fn check_cross_refs(rewritten: &[String], replaced: &[String]) -> Result<(), PreserveError> {
    check_refs_but(&BTreeSet::new(), rewritten, replaced)
}

/// `check_cross_refs`와 같되, 새 메모나 새 필드로 확인된 번호(`fields`)의 시작과 끝만 세지 않는다.
fn check_refs_but(fields: &BTreeSet<String>, rewritten: &[String], replaced: &[String]) -> Result<(), PreserveError> {
    let (a, b) = (cross_refs(rewritten)?, cross_refs(replaced)?);
    let fresh = |(at, v): &(String, String)| matches!(at.as_str(), "fieldBegin@id" | "fieldEnd@beginIDRef") && fields.contains(v);
    if a.iter().filter(|(k, _)| !fresh(k)).all(|(k, n)| b.get(k).is_some_and(|m| m >= n)) {
        Ok(())
    } else {
        Err(PreserveError::Unsupported)
    }
}


/// content.hpf 매니페스트에 더할 항목 한 줄.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct NewItem {
    pub(super) id: String,
    pub(super) href: String,
    pub(super) media_type: String,
}

/// O content.hpf 글 `hpf`의 매니페스트 끝 태그 앞에 `items`마다 한 줄을 끼운다. 다른 바이트는 그대로다.
/// 줄은 매니페스트의 접두어와 첫 `item` 줄 앞 공백을 따른다: `<{p}:item id="…" href="…" media-type="…" isEmbeded="1"/>`.
/// 끝 태그가 제 줄에 있으면 그 줄 앞에 `{공백}{줄}\n`을, 아니면(한 줄짜리) 끝 태그 바로 앞에 `{줄}`을 끼운다.
/// 매니페스트(여는 태그와 끝 태그)를 못 찾거나, 접두어가 선언되지 않았거나, 값에 XML 특수 문자가 있으면 `Unsupported`.
pub(super) fn insert_manifest_items(hpf: &str, items: &[NewItem]) -> Result<String, PreserveError> {
    if items.is_empty() {
        return Ok(hpf.to_string());
    }
    if items.iter().any(|i| !attr_safe(&i.id) || !attr_safe(&i.href) || !attr_safe(&i.media_type)) {
        return Err(PreserveError::Unsupported);
    }
    let tags = scan_tags(hpf).map_err(|_| PreserveError::Unsupported)?;
    let (k, open) = tags
        .iter()
        .enumerate()
        .find(|(_, t)| t.kind != TagKind::Close && local(t.name(hpf)) == "manifest")
        .ok_or(PreserveError::Unsupported)?;
    if open.kind != TagKind::Open {
        return Err(PreserveError::Unsupported);
    }
    let name = open.name(hpf);
    let close = tags[k + 1..]
        .iter()
        .find(|t| t.kind == TagKind::Close && t.name(hpf) == name)
        .ok_or(PreserveError::Unsupported)?;
    let pfx = prefix(name);
    if let Some(p) = pfx {
        let declared = |t: &Tag| attrs(hpf, t).iter().any(|(n, _)| n.strip_prefix("xmlns:") == Some(p));
        let in_root = root_namespaces(hpf).is_ok_and(|ns| ns.contains_key(p));
        if !in_root && !declared(open) {
            return Err(PreserveError::Unsupported);
        }
    }
    let item_name = match pfx {
        Some(p) => format!("{p}:item"),
        None => "item".to_string(),
    };
    // 줄 앞 공백: 첫 `item` 태그가 놓인 줄의 앞(공백뿐일 때).
    let line_indent = |at: usize| -> Option<&str> {
        let start = hpf[..at].rfind('\n')? + 1;
        let ws = &hpf[start..at];
        ws.chars().all(|c| c == ' ' || c == '\t').then_some(ws)
    };
    let indent = tags[k + 1..]
        .iter()
        .take_while(|t| t.start < close.start)
        .find(|t| t.kind != TagKind::Close && t.name(hpf) == item_name)
        .and_then(|t| line_indent(t.start))
        .unwrap_or("");
    let line = |i: &NewItem| {
        format!(r#"<{item_name} id="{}" href="{}" media-type="{}" isEmbeded="1"/>"#, i.id, i.href, i.media_type)
    };
    let (at, text) = match line_indent(close.start) {
        // 끝 태그가 제 줄에 있다: 그 줄 앞에 한 줄씩.
        Some(ws) => {
            let at = close.start - ws.len();
            (at, items.iter().map(|i| format!("{indent}{}\n", line(i))).collect::<String>())
        }
        None => (close.start, items.iter().map(line).collect::<String>()),
    };
    let mut out = String::with_capacity(hpf.len() + text.len());
    out.push_str(&hpf[..at]);
    out.push_str(&text);
    out.push_str(&hpf[at..]);
    Ok(out)
}

/// 출력 zip 끝에 더할 새 항목(R1 바이트, R1 항목의 압축 방식).
struct NewEntry {
    name: String,
    data: Vec<u8>,
    method: zip::CompressionMethod,
    modified: Option<zip::DateTime>,
}

/// O 항목을 순서·압축 그대로 옮기고 `replace`에 든 항목만 새로 쓰고 `gone`은 뺀 뒤, `extra`를 끝에 더한다.
fn write_zip<B: AsRef<[u8]>>(
    oz: &mut Zip<'_>,
    replace: &BTreeMap<String, B>,
    gone: &BTreeSet<String>,
    extra: &[NewEntry],
) -> Result<Vec<u8>, PreserveError> {
    let zerr = |e: zip::result::ZipError| perr(format!("zip 쓰기: {e}"));
    let mut zw = ZipWriter::new(Cursor::new(Vec::new()));
    let mut done = 0usize;
    for i in 0..oz.len() {
        let f = oz.by_index_raw(i).map_err(zerr)?;
        let name = f.name().map_err(zerr)?.into_owned();
        if gone.contains(&name) {
            continue;
        }
        match replace.get(&name).or_else(|| replace.get(&format!("./{name}"))) {
            Some(data) => {
                let data = data.as_ref();
                let mut opts = SimpleFileOptions::default().compression_method(f.compression());
                if let Some(t) = f.last_modified() {
                    opts = opts.last_modified_time(t);
                }
                if let Some(m) = f.unix_mode() {
                    opts = opts.unix_permissions(m);
                }
                if data.len() as u64 >= u32::MAX as u64 {
                    opts = opts.large_file(true);
                }
                drop(f);
                zw.start_file(name, opts).map_err(zerr)?;
                zw.write_all(data).map_err(|e| perr(format!("zip 쓰기: {e}")))?;
                done += 1;
            }
            None => zw.raw_copy_file(f).map_err(zerr)?,
        }
    }
    if done != replace.len() {
        return Err(perr("다시 쓸 구역 항목을 찾지 못함"));
    }
    for e in extra {
        let mut opts = SimpleFileOptions::default().compression_method(e.method);
        if let Some(t) = e.modified {
            opts = opts.last_modified_time(t);
        }
        if e.data.len() as u64 >= u32::MAX as u64 {
            opts = opts.large_file(true);
        }
        zw.start_file(e.name.as_str(), opts).map_err(zerr)?;
        zw.write_all(&e.data).map_err(|e| perr(format!("zip 쓰기: {e}")))?;
    }
    zw.set_raw_comment(oz.comment().into()).map_err(zerr)?;
    Ok(zw.finish().map_err(zerr)?.into_inner())
}

/// 묶음 `file`에서 이름이 `head`로 시작하는 파일들.
pub(super) fn files_under(file: &[u8], head: &str) -> Result<Vec<(String, Vec<u8>)>, PreserveError> {
    let mut z = open_zip(file)?;
    let names: Vec<String> = (0..z.len()).filter_map(|i| Some(z.by_index_raw(i).ok()?.name().ok()?.into_owned())).filter(|n| n.starts_with(head)).collect();
    names.into_iter().map(|n| read_entry(&mut z, &n).map(|v| (n, v))).collect()
}

/// 묶음 `file`에서 `new`의 파일만 갈아 쓴 것.
pub(super) fn swap_files(file: &[u8], new: &BTreeMap<String, Vec<u8>>) -> Result<Vec<u8>, PreserveError> {
    write_zip(&mut open_zip(file)?, new, &BTreeSet::new(), &[])
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v(x: &[u64]) -> Vec<String> {
        x.iter().map(|n| n.to_string()).collect()
    }

    fn used(x: &[u64]) -> BTreeSet<String> {
        x.iter().map(|n| n.to_string()).collect()
    }

    /// 처음부터 빈 참조(`check_header_refs`): 받은 단위가 쓰던 빈 번호만 받는다.
    #[test]
    fn a_new_empty_reference_is_refused() {
        let head = |n: usize| -> String { (1..=n).map(|i| format!("<hh:borderFill id=\"{i}\"/>")).collect() };
        let unit = |n: usize| vec![format!("<hp:p borderFillIDRef=\"{n}\"/>")];
        // 받은 표는 둘, R1의 표는 `r1`개(뒤의 것은 넣지 않은 요소). 고친 단위가 `now`를, 받은 단위가 `was`를 가리킨다.
        let ok = |now, was, r1| check_header_refs(&unit(now), &unit(was), &head(2), &head(r1), true).is_ok();
        assert!(ok(1, 1, 2) && ok(0, 0, 2) && ok(0, 0, 3), "있던 번호와 처음부터 빈 번호");
        assert!(!ok(0, 1, 2), "받은 단위가 쓰지 않던 빈 번호");
        assert!(!ok(3, 1, 3) && !ok(3, 3, 3), "넣지 않은 요소를 가리킴");
        assert!(!ok(4, 0, 3), "다른 빈 번호");
    }

    #[test]
    fn placed_by_id_rules() {
        let dense = |n: u64| (0..n).collect::<Vec<u64>>();
        // 빈 번호가 있는 O, R1이 그 자리를 메움.
        assert!(placed_by_id(&v(&[0, 2, 5]), &v(&dense(6)), &used(&[2, 5])));
        // 빈 번호(메운 자리)를 쓰면 거절.
        assert!(!placed_by_id(&v(&[0, 2, 5]), &v(&dense(6)), &used(&[3])));
        // 차례가 아니어도 길이로 가려지면 받는다.
        assert!(placed_by_id(&v(&[5, 0, 2]), &v(&dense(6)), &used(&[0])));
        // 차례가 아니고 빈틈이 없으면 어느 쪽인지 모른다.
        assert!(!placed_by_id(&v(&[1, 0]), &v(&dense(2)), &used(&[0])));
        // 번호가 겹치면 거절.
        assert!(!placed_by_id(&v(&[0, 1, 1, 3]), &v(&dense(4)), &used(&[0])));
        // R1이 차례로 놓았으면(길이 = O 수) 거절.
        assert!(!placed_by_id(&v(&[1, 7, 951]), &v(&[1, 2, 3]), &used(&[2])));
        // 수가 아닌 id.
        assert!(!placed_by_id(&["a".to_string()], &v(&[0]), &used(&[0])));
    }

    fn item(id: &str) -> NewItem {
        NewItem { id: id.into(), href: format!("BinData/{id}.png"), media_type: "image/png".into() }
    }

    #[test]
    fn manifest_line_follows_prefix_and_indent() {
        const NS: &str = r#"<opf:package xmlns:opf="http://www.idpf.org/2007/opf/">"#;
        let line = r#"<opf:item id="bitgeul1" href="BinData/bitgeul1.png" media-type="image/png" isEmbeded="1"/>"#;
        // 여러 줄: 첫 item 줄의 공백을 따라 끝 태그 줄 앞에 한 줄.
        let hpf = format!("{NS}\n<opf:manifest>\n  <opf:item id=\"a\" href=\"a.xml\"/>\n</opf:manifest></opf:package>");
        let got = insert_manifest_items(&hpf, &[item("bitgeul1")]).unwrap();
        assert_eq!(got, hpf.replace("</opf:manifest>", &format!("  {line}\n</opf:manifest>")));
        // 끝 태그도 들여 썼으면 그 줄 앞에 끼워 끝 태그의 들여쓰기를 지킨다.
        let hpf = format!("{NS}\n <opf:manifest>\n    <opf:item id=\"a\" href=\"a.xml\"/>\n </opf:manifest></opf:package>");
        let got = insert_manifest_items(&hpf, &[item("bitgeul1"), item("b")]).unwrap();
        let b = line.replace("bitgeul1", "b");
        assert_eq!(got, hpf.replace(" </opf:manifest>", &format!("    {line}\n    {b}\n </opf:manifest>")));
        // 한 줄짜리: 끝 태그 바로 앞.
        let hpf = format!("{NS}<opf:manifest><opf:item id=\"a\" href=\"a.xml\"/></opf:manifest></opf:package>");
        let got = insert_manifest_items(&hpf, &[item("bitgeul1")]).unwrap();
        assert_eq!(got, hpf.replace("</opf:manifest>", &format!("{line}</opf:manifest>")));
        // 접두어 없는 매니페스트.
        let hpf = r#"<package xmlns="http://www.idpf.org/2007/opf/"><manifest><item id="a" href="a.xml"/></manifest></package>"#;
        let got = insert_manifest_items(hpf, &[item("bitgeul1")]).unwrap();
        assert_eq!(got, hpf.replace("</manifest>", &format!("{}</manifest>", line.replace("opf:", ""))));
        // 매니페스트 없음, 빈 매니페스트, 선언되지 않은 접두어, 값에 따옴표: 거절.
        let none = format!("{NS}<opf:spine/></opf:package>");
        assert_eq!(insert_manifest_items(&none, &[item("x")]), Err(PreserveError::Unsupported));
        let empty = format!("{NS}<opf:manifest/></opf:package>");
        assert_eq!(insert_manifest_items(&empty, &[item("x")]), Err(PreserveError::Unsupported));
        let undeclared = "<package><x:manifest></x:manifest></package>";
        assert_eq!(insert_manifest_items(undeclared, &[item("x")]), Err(PreserveError::Unsupported));
        let ok = format!("{NS}<opf:manifest></opf:manifest></opf:package>");
        assert_eq!(insert_manifest_items(&ok, &[item("a\"b")]), Err(PreserveError::Unsupported));
        // 더할 것이 없으면 그대로.
        assert_eq!(insert_manifest_items(&none, &[]).unwrap(), none);
    }

    #[test]
    fn blank_or_comments_rules() {
        assert!(blank_or_comments(" \r\n "));
        assert!(blank_or_comments("\n<!-- a --> <!--b-->\n"));
        assert!(!blank_or_comments("<!-- a"));
        assert!(!blank_or_comments("<hp:x/>"));
        assert!(!blank_or_comments("text"));
    }

    fn same(a: &str, b: &str) -> bool {
        same_norm(a, b).unwrap()
    }

    #[test]
    fn norm_drops_ns_para_id_and_lineseg() {
        // xmlns 속성, 문단 id, 줄 배치 요소(안까지)는 보지 않는다. 접두어도 보지 않는다.
        assert!(same(
            r#"<hp:p id="1" xmlns:hp="u"><hp:run charPrIDRef="0"><hp:t>가</hp:t></hp:run><hp:linesegarray><hp:lineseg a="1"/></hp:linesegarray></hp:p>"#,
            r#"<ns1:p id="99"><ns1:run charPrIDRef="0"><ns1:t>가</ns1:t></ns1:run></ns1:p>"#,
        ));
        // 문단이 아닌 요소의 id는 본다.
        assert!(!same(r#"<hp:p><hp:x id="1"/></hp:p>"#, r#"<hp:p><hp:x id="2"/></hp:p>"#));
        // 속성 차례는 보지 않는다.
        assert!(same(r#"<hp:p><hp:x a="1" b="2"/></hp:p>"#, r#"<hp:p><hp:x b="2" a="1"></hp:x></hp:p>"#));
        // 속성이 빠지면 다르다.
        assert!(!same(r#"<hp:p><hp:x a="1" b="2"/></hp:p>"#, r#"<hp:p><hp:x a="1"/></hp:p>"#));
    }

    #[test]
    fn norm_plain_t_merges_text_but_keeps_order() {
        // 속성 없는 t는 태그를 빼고 글을 잇는다.
        assert!(same(
            r#"<hp:p><hp:run><hp:t>가</hp:t><hp:t>나</hp:t></hp:run></hp:p>"#,
            r#"<hp:p><hp:run><hp:t>가나</hp:t></hp:run></hp:p>"#,
        ));
        assert!(same(r#"<hp:p><hp:run><hp:t/></hp:run></hp:p>"#, r#"<hp:p><hp:run></hp:run></hp:p>"#));
        // 속성 있는 t는 지우지 않는다.
        assert!(!same(
            r#"<hp:p><hp:run><hp:t charStyleIDRef="1">가</hp:t></hp:run></hp:p>"#,
            r#"<hp:p><hp:run><hp:t>가</hp:t></hp:run></hp:p>"#,
        ));
        // 글과 인라인 요소의 차례를 지킨다.
        assert!(!same(
            r#"<hp:p><hp:run><hp:t>가<hp:tab/>나</hp:t></hp:run></hp:p>"#,
            r#"<hp:p><hp:run><hp:t>가나<hp:tab/></hp:t></hp:run></hp:p>"#,
        ));
        // 글이 다르면 다르다.
        assert!(!same(r#"<hp:p><hp:t>가</hp:t></hp:p>"#, r#"<hp:p><hp:t>나</hp:t></hp:p>"#));
    }

    #[test]
    fn norm_whitespace_and_escapes() {
        // t 밖 빈칸뿐인 글은 뺀다.
        assert!(same("<hp:p>\n  <hp:run>\n<hp:t>가</hp:t>\n</hp:run>\n</hp:p>", "<hp:p><hp:run><hp:t>가</hp:t></hp:run></hp:p>"));
        // t 안 빈칸은 글이다.
        assert!(!same(r#"<hp:p><hp:t> 가</hp:t></hp:p>"#, r#"<hp:p><hp:t>가</hp:t></hp:p>"#));
        // t 밖이라도 빈칸이 아닌 글은 둔다.
        assert!(!same(r#"<hp:p><hp:x>가</hp:x></hp:p>"#, r#"<hp:p><hp:x/></hp:p>"#));
        // 참조는 풀어서 비교한다.
        assert!(same(r#"<hp:p><hp:t>&lt;&amp;&#44032;&#xAC00;&quot;&apos;&gt;</hp:t></hp:p>"#, "<hp:p><hp:t>&lt;&amp;가가\"'></hp:t></hp:p>"));
        assert!(same(r#"<hp:p><hp:x a="&#49;"/></hp:p>"#, r#"<hp:p><hp:x a="1"/></hp:p>"#));
        assert!(!same(r#"<hp:p><hp:t>&amp;</hp:t></hp:p>"#, r#"<hp:p><hp:t>&amp;amp;</hp:t></hp:p>"#));
    }

    #[test]
    fn attr_value_rules() {
        // 정수 표기: 수로 같으면 같다.
        assert!(attr_value_eq("-0", "0"));
        assert!(attr_value_eq("007", "7"));
        assert!(attr_value_eq("+3", "3"));
        assert!(!attr_value_eq("3", "4"));
        // u32와 음수 표기는 다르다.
        assert!(!attr_value_eq("4294967295", "-1"));
        // 소수 표기가 하나라도 있으면 f32로.
        assert!(attr_value_eq("-139.265625", "-139.26563"));
        assert!(attr_value_eq("4", "4.0"));
        assert!(!attr_value_eq("0.1", "0.2"));
        // 정수끼리는 f32로 보지 않는다(f32로는 같은 두 큰 정수).
        assert!(!attr_value_eq("16777217", "16777216"));
        // 같은 단위 글이면 수 부분으로.
        assert!(attr_value_eq("4 mm", "4.0 mm"));
        assert!(attr_value_eq("10pt", "10.0pt"));
        assert!(!attr_value_eq("4 mm", "4 cm"));
        assert!(!attr_value_eq("4 mm", "4mm"));
        assert!(!attr_value_eq("4 mm", "5 mm"));
        // 수가 아닌 값은 글자 그대로.
        assert!(attr_value_eq("LEFT", "LEFT"));
        assert!(!attr_value_eq("LEFT", "left"));
        assert!(!attr_value_eq("1e2", "100"));
        assert!(!attr_value_eq("", "0"));
    }

    /// 새 칸 `subList`의 빈 연결 목록 참조("0")는 세지 않는다. 다른 값, 다른 요소의 "0"은 지금처럼 센다(M3e T9).
    #[test]
    fn linklist_zero_on_sublist_not_counted() {
        let u = |s: &str| vec![s.to_string()];
        let zero = r#"<hp:subList id="" linkListIDRef="0" linkListNextIDRef="0"/>"#;
        assert!(cross_refs(&u(zero)).unwrap().is_empty());
        assert_eq!(check_cross_refs(&u(zero), &[]), Ok(()), "빈 연결 목록만 있는 새 칸은 받는다");
        let seven = r#"<hp:subList linkListIDRef="7" linkListNextIDRef="0"/>"#;
        let got = cross_refs(&u(seven)).unwrap();
        assert_eq!(got.get(&("subList@linkListIDRef".to_string(), "7".to_string())), Some(&1), "0 아닌 값은 센다");
        assert_eq!(check_cross_refs(&u(seven), &[]), Err(PreserveError::Unsupported), "새 0 아닌 연결은 거절 그대로");
        let other = r#"<hp:other linkListIDRef="0"/>"#;
        assert_eq!(cross_refs(&u(other)).unwrap().len(), 1, "subList 밖 요소의 0은 센다");
    }
}
