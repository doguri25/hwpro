//! hwp를 hwpx로, hwpx를 hwp로 바꾼 파일을 만들고 바꾸면 달라지는 것을 찾는다('다른 형식으로 저장').
//!
//! 바꾸는 것은 rhwp가 한다. 여기서는 바꾼 파일을 정말로 다시 열어 바꾸기 전과 견준다: 쪽 수, 모든 문단의 글과 모양, 표·그림·메모 같은 것의 수와
//! 자리, 쪽마다 그려진 모습. 달라진 것은 막지 않고 말한다(`ConvertNote`). 원본은 그대로 있고 바꾼 것은 새 파일이기 때문이다. 다시 열리지 않는
//! 파일만 내주지 않는다.
//!
//! 그린 모습은 숫자마다 [`NEAR_PX`]까지 봐준다. 형식마다 줄의 자리를 적는 법이 달라, 눈에 보이지 않는 만큼은 늘 움직인다.
//!
//! 견줄 수 없는 것도 있다. 파일에는 있는데 rhwp가 읽지 않는 것(변경 내용 추적, 스크립트, 전자 서명 따위)은 받은 파일에서 따로 찾아
//! 말한다(`left_behind`).

use std::collections::BTreeMap;
use std::io::Read;

use rhwp::model::control::{Control, Field, FieldType};
use rhwp::model::document::Document;
use rhwp::model::shape::ShapeObject;
use rhwp::parser::tags::HWPTAG_TRACK_CHANGE;
use rhwp::DocumentCore;

use crate::engine::{DocEngine, EngineError, Spelled};
use crate::preserve::{self, field_walk, format_walk, memo_walk, picture_walk, records, slot_walk, unpen};
use crate::protocol::{ConvertNote, ConvertThing, DocFormat, ErrorCode};

/// 그린 모습을 견줄 때 봐주는 거리(px. 0.4mm쯤).
const NEAR_PX: f64 = 1.5;

/// 바꾼 파일.
#[derive(Debug, Clone)]
pub struct Converted {
    pub to: DocFormat,
    pub bytes: Vec<u8>,
    /// 바꾸면 달라지는 것. 비어 있으면 모두 그대로다.
    pub notes: Vec<ConvertNote>,
}

/// 바꿔 저장할 형식. 이 길이 없는 형식이면 `None`.
pub fn other(format: DocFormat) -> Option<DocFormat> {
    match format {
        DocFormat::Hwp => Some(DocFormat::Hwpx),
        DocFormat::Hwpx => Some(DocFormat::Hwp),
        _ => None,
    }
}

/// `bytes`(hwp나 hwpx)를 다른 쪽 형식으로 바꾸고 견준다. 바꾸지 못하거나 다시 열리지 않으면 `CONVERT_FAILED`.
pub fn convert(bytes: &[u8]) -> Result<Converted, EngineError> {
    let failed = |what: &str, e: &dyn std::fmt::Display| EngineError::new(ErrorCode::ConvertFailed, format!("{what}: {e}"));
    let mut was = DocEngine::open(bytes)?;
    was.ensure_editable()?;
    let to = other(was.format()).ok_or_else(|| EngineError::new(ErrorCode::NotEditable, "바꿔 저장할 수 없는 형식"))?;

    let mut core = preserve::open_core(bytes).map_err(|e| failed("다시 읽기", &e))?;
    // 적지 않으면 문서 정보가 만든 프로그램의 것으로 바뀐다. 없는 날짜는 빈 글로 지운다.
    let mut summary = core.document_summary();
    for date in [&mut summary.created_at, &mut summary.last_saved_at] {
        date.get_or_insert_with(String::new);
    }
    core.update_document_summary(summary);
    let out = match to {
        DocFormat::Hwpx => preserve::export_hwpx(&Spelled::new(&mut core, DocFormat::Hwpx)),
        _ => core.export_hwp_with_adapter_snapshot(),
    }
    .map_err(|e| failed("내보내기", &e))?;

    let mut now = DocEngine::open(&out).map_err(|e| failed("바꾼 파일 열기", &e))?;
    if now.format() != to || !now.editability().editable {
        return Err(failed("바꾼 파일", &"형식이나 편집 여부가 다름"));
    }
    let mut notes = compare(&mut was, &mut now)?;
    let left = left_behind(bytes, &out);
    let at = notes.iter().position(|n| !matches!(n, ConvertNote::Text { .. } | ConvertNote::Lost { .. })).unwrap_or(notes.len());
    notes.splice(at..at, left.into_iter().map(|what| ConvertNote::Dropped { what }));
    Ok(Converted { to, bytes: out, notes })
}

/// 두 문서를 견준다. 큰 것부터 차례로 적는다.
fn compare(was: &mut DocEngine, now: &mut DocEngine) -> Result<Vec<ConvertNote>, EngineError> {
    let mut notes = Vec::new();
    let (a, b) = (was.core_ref(), now.core_ref());
    let count = |x: &[String], y: &[String]| differing(x, y);
    let text = count(&texts(a), &texts(b));
    if text > 0 {
        notes.push(ConvertNote::Text { count: text });
    }
    let (mine, theirs) = (tally(a.document()), tally(b.document()));
    for (what, n) in &mine {
        let left = theirs.get(what).copied().unwrap_or(0);
        if left < *n {
            notes.push(ConvertNote::Lost { what: *what, count: n - left });
        }
    }
    let same = |what: ConvertThing| mine.get(&what) == theirs.get(&what);
    // 수는 같은데 자리나 내용이 달라진 것.
    let moved = [
        (ConvertThing::Slot, count(&slot_walk(a), &slot_walk(b))),
        (ConvertThing::Memo, count(&memo_walk(a), &memo_walk(b))),
        (ConvertThing::Link, count(&field_walk(a), &field_walk(b))),
        (ConvertThing::Picture, count(&hashes(a), &hashes(b))),
    ];
    for (what, n) in moved {
        if n > 0 && text == 0 && same(what) {
            notes.push(ConvertNote::Moved { what, count: n });
        }
    }
    let looks = if text == 0 { count(&format_walk(a), &format_walk(b)) } else { 0 };
    if looks > 0 {
        notes.push(ConvertNote::Looks { count: looks });
    }
    let (from, to) = (was.page_count(), now.page_count());
    if from != to {
        notes.push(ConvertNote::Pages { from, to });
    } else {
        // 큰 사진이 여럿인 쪽은 화면에 보낼 수 있는 크기를 넘는다. 견주기만 하므로 가리지 않는다.
        was.uncap_svg();
        now.uncap_svg();
        let mut pages = Vec::new();
        for p in 0..from {
            let same = match (was.render_svg(p), now.render_svg(p)) {
                (Ok(a), Ok(b)) => near(&a, &b),
                // 어느 쪽도 그리지 못하면 달라진 것이 없다.
                (a, b) => a.is_err() == b.is_err(),
            };
            if !same {
                pages.push(p);
            }
        }
        if !pages.is_empty() {
            notes.push(ConvertNote::Drawn { pages });
        }
    }
    Ok(notes)
}

/// 차례로 놓은 두 목록에서 다른 줄의 수. 길이가 다르면 한쪽에만 있는 줄을 센다(가운데가 빠진 것을 그 뒤 모두가 다르다고 하지 않게).
fn differing(x: &[String], y: &[String]) -> u32 {
    let n = if x.len() == y.len() {
        x.iter().zip(y).filter(|(a, b)| a != b).count()
    } else {
        let mut left: BTreeMap<&str, i64> = BTreeMap::new();
        x.iter().for_each(|s| *left.entry(s).or_default() += 1);
        y.iter().for_each(|s| *left.entry(s).or_default() -= 1);
        let gone: i64 = left.values().filter(|n| **n > 0).sum();
        let new: i64 = -left.values().filter(|n| **n < 0).sum::<i64>();
        gone.max(new) as usize
    };
    u32::try_from(n).unwrap_or(u32::MAX)
}

/// 문서의 모든 문단 글: 본문, 칸, 글상자, 머리말, 각주, 메모, 캡션, 바탕쪽.
fn texts(core: &DocumentCore) -> Vec<String> {
    let mut out = Vec::new();
    unpen::once(core.document(), &mut |p| out.push(p.text.clone()));
    out
}

fn hashes(core: &DocumentCore) -> Vec<String> {
    picture_walk(core).iter().map(|h| format!("{h:?}")).collect()
}

/// 종류마다의 수.
fn tally(doc: &Document) -> BTreeMap<ConvertThing, u32> {
    let mut out = BTreeMap::new();
    unpen::once(doc, &mut |p| {
        for c in &p.controls {
            if let Control::Shape(s) = c {
                shapes(s, &mut out);
            } else if let Some(what) = thing(c) {
                *out.entry(what).or_default() += 1;
            }
        }
    });
    let sheets = doc.sections.iter().map(|s| s.section_def.master_pages.len()).sum::<usize>();
    if sheets > 0 {
        out.insert(ConvertThing::MasterPage, sheets as u32);
    }
    out
}

fn shapes(s: &ShapeObject, out: &mut BTreeMap<ConvertThing, u32>) {
    let what = match s {
        ShapeObject::Group(g) => {
            g.children.iter().for_each(|c| shapes(c, out));
            ConvertThing::Shape
        }
        ShapeObject::Picture(_) => ConvertThing::Picture,
        ShapeObject::Chart(_) => ConvertThing::Chart,
        ShapeObject::Ole(_) => ConvertThing::Ole,
        s if s.drawing().is_some_and(|d| d.text_box.is_some()) => ConvertThing::Box,
        _ => ConvertThing::Shape,
    };
    *out.entry(what).or_default() += 1;
}

/// 컨트롤의 종류. 구역과 단처럼 사람이 세지 않는 것은 `None`(달라지면 쪽의 모습으로 드러난다).
fn thing(c: &Control) -> Option<ConvertThing> {
    Some(match c {
        Control::Table(_) => ConvertThing::Table,
        Control::Picture(_) => ConvertThing::Picture,
        Control::Equation(_) => ConvertThing::Equation,
        Control::Header(_) | Control::Footer(_) => ConvertThing::HeadFoot,
        Control::Footnote(_) | Control::Endnote(_) => ConvertThing::Note,
        Control::Bookmark(_) => ConvertThing::Bookmark,
        Control::Hyperlink(_) => ConvertThing::Link,
        Control::Field(f) => field(f),
        Control::Form(_) => ConvertThing::Form,
        Control::AutoNumber(_) | Control::NewNumber(_) | Control::PageNumberPos(_) | Control::PageNumCtrl(_) | Control::PageHide(_) => ConvertThing::Number,
        Control::Ruby(_) | Control::CharOverlap(_) => ConvertThing::Ruby,
        Control::HiddenComment(_) | Control::IndexMark(_) | Control::Unknown(_) => ConvertThing::Other,
        Control::SectionDef(_) | Control::ColumnDef(_) | Control::Shape(_) => return None,
    })
}

fn field(f: &Field) -> ConvertThing {
    match f.field_type {
        FieldType::Memo => ConvertThing::Memo,
        _ if f.command.starts_with("MEMO/") => ConvertThing::Memo,
        FieldType::ClickHere => ConvertThing::Slot,
        FieldType::Hyperlink => ConvertThing::Link,
        FieldType::Bookmark => ConvertThing::Bookmark,
        _ => ConvertThing::Field,
    }
}

/// 받은 파일에는 있는데 바꾼 파일에는 없는, 문서 모형에 드러나지 않는 것.
fn left_behind(was: &[u8], now: &[u8]) -> Vec<ConvertThing> {
    let (a, b) = (parts(was), parts(now));
    let named = |p: &Parts, word: &str| p.iter().any(|(k, v)| k.to_ascii_lowercase().contains(word) && !v.is_empty());
    let holds = |p: &Parts| {
        [
            (ConvertThing::Tracked, tracked(p)),
            (ConvertThing::Script, scripted(p)),
            (ConvertThing::History, named(p, "history")),
            (ConvertThing::Signature, named(p, "signature")),
        ]
    };
    holds(&a).into_iter().zip(holds(&b)).filter(|((_, was), (_, now))| *was && !now).map(|((what, _), _)| what).collect()
}

/// 파일 안의 조각들(hwp의 스트림, hwpx의 항목). 읽지 못한 것은 없는 것으로 친다.
type Parts = BTreeMap<String, Vec<u8>>;

fn parts(file: &[u8]) -> Parts {
    if let Ok(streams) = records::cfb_streams(file) {
        return streams;
    }
    let Ok(mut z) = zip::ZipArchive::new(std::io::Cursor::new(file)) else { return Parts::new() };
    let mut out = Parts::new();
    for i in 0..z.len() {
        let Ok(f) = z.by_index(i) else { continue };
        let Ok(name) = f.name().map(|n| n.to_string()) else { continue };
        let mut v = Vec::new();
        if f.take(PART_MAX).read_to_end(&mut v).is_ok() {
            out.insert(name, v);
        }
    }
    out
}

/// 조각 하나에서 읽는 양의 한도.
const PART_MAX: u64 = 256 * 1024 * 1024;

/// 변경 내용 추적 기록이 있는가. 켜고 끄는 설정(`trackchageConfig`)만 있는 문서는 아니다.
fn tracked(p: &Parts) -> bool {
    let head = |x: &Vec<u8>| {
        let x = String::from_utf8_lossy(x);
        x.contains(":trackChange ") || x.contains(":trackChange>")
    };
    let info = || {
        let raw = records::plain(p, "/DocInfo", records::compressed(p).ok()?).ok()?;
        Some(records::parse_recs(&raw).ok()?.iter().any(|r| r.tag == HWPTAG_TRACK_CHANGE))
    };
    p.get("Contents/header.xml").is_some_and(head) || info().unwrap_or(false)
}

/// 한글이 새 문서마다 넣어 두는 빈 스크립트(빈칸을 뺀 것).
const BARE_SCRIPT: [&str; 4] =
    ["varDocuments=XHwpDocuments;", "varDocument=Documents.Active_XHwpDocument;", "functionOnDocument_New(){//todo:}", "functionOnDocument_Open(){//todo:}"];

/// 사람이 넣은 스크립트가 있는가.
fn scripted(p: &Parts) -> bool {
    let wide = |b: &[u8]| String::from_utf16_lossy(&b.as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes(*c)).collect::<Vec<_>>());
    let mut code = String::new();
    if let Some(raw) = p.get("/Scripts/DefaultJScript") {
        let raw = records::inflate(raw).unwrap_or_else(|_| raw.clone());
        // 머리와 몸이 저마다 글자 수(u32) 뒤에 온다.
        let mut rest = raw.as_slice();
        for _ in 0..2 {
            let Some((n, tail)) = rest.split_first_chunk::<4>() else { break };
            let (text, tail) = tail.split_at((u32::from_le_bytes(*n) as usize).saturating_mul(2).min(tail.len()));
            code.push_str(&wide(text));
            rest = tail;
        }
    }
    for b in p.iter().filter(|(k, _)| k.starts_with("Scripts/")).map(|(_, v)| v) {
        code.push_str(&if b.contains(&0) { wide(b) } else { String::from_utf8_lossy(b).into_owned() });
    }
    let mut code: String = code.chars().filter(|c| !c.is_whitespace() && !c.is_control() && *c != '\u{feff}').collect();
    BARE_SCRIPT.iter().for_each(|b| code = code.replace(b, ""));
    !code.is_empty()
}

/// 두 그림이 사람 눈에 같은가: 숫자가 아닌 글은 같고, 자리와 크기를 적는 숫자(태그 안의 것)는 [`NEAR_PX`] 안에서 같다. 쪽 번호나 목록 번호처럼 글로
/// 그려진 숫자는 똑같아야 한다. 그리는 차례로 붙는 이름의 번호(`cell-clip-16`)는 보지 않는다.
fn near(a: &str, b: &str) -> bool {
    if a == b {
        return true;
    }
    let (mut a, mut b) = (a.as_bytes(), b.as_bytes());
    let mut tag = false;
    loop {
        let (x, y) = (word(&mut a), word(&mut b));
        if x != y {
            return false;
        }
        if let Some(edge) = x.iter().rfind(|c| matches!(c, b'<' | b'>')) {
            tag = *edge == b'<';
        }
        match (number(&mut a), number(&mut b)) {
            (None, None) if a.is_empty() && b.is_empty() => return true,
            (Some(m), Some(n)) if m == n || tag && ((m - n).abs() <= NEAR_PX || matches!(x, [.., b'a'..=b'z', b'-'])) => {}
            _ => return false,
        }
    }
}

/// 숫자 앞까지의 글을 떼어 낸다. 빼기표는 글로 본다(부호가 다르면 다른 그림이다. 0 언저리의 떨림은 드물다).
fn word<'a>(s: &mut &'a [u8]) -> &'a [u8] {
    let n = s.iter().position(u8::is_ascii_digit).unwrap_or(s.len());
    let (head, tail) = s.split_at(n);
    *s = tail;
    head
}

fn number(s: &mut &[u8]) -> Option<f64> {
    let n = s.iter().position(|c| !c.is_ascii_digit() && *c != b'.').unwrap_or(s.len());
    let (head, tail) = s.split_at(n);
    *s = tail;
    std::str::from_utf8(head).ok()?.trim_end_matches('.').parse().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn near_forgives_small_moves_only() {
        let at = |y: &str| format!("<text x=\"10\" y=\"{y}\" fill=\"#000000\">글 1</text>");
        assert!(near(&at("164.93"), &at("164.27")));
        assert!(near(&at("164"), &at("164.")));
        assert!(!near(&at("164.93"), &at("171.2")));
        assert!(!near(&at("164.93"), &at("-164.93")));
        assert!(!near(&at("1"), &at("1").replace('글', "말")));
        assert!(!near(&at("1"), &format!("{}<rect/>", at("1"))));
        assert!(!near("a1", "a"));
        // 글로 그려진 숫자는 하나만 달라도 다르다.
        assert!(!near(&at("1"), &at("1").replace("글 1", "글 2")));
        assert!(!near("<text x=\"1\">1</text>", "<text x=\"1\">2</text>"));
        assert!(near("<text x=\"1\">12</text><text x=\"3\"/>", "<text x=\"2\">12</text><text x=\"3.5\"/>"));
        assert!(near("<clipPath id=\"cell-clip-16\">", "<clipPath id=\"cell-clip-24\">"));
        assert!(!near("<path d=\"M0 0L-16 3\"/>", "<path d=\"M0 0L-24 3\"/>"));
    }

    /// 화면에 보낼 수 없을 만큼 큰 쪽도 견준다.
    #[test]
    fn a_page_too_big_to_show_is_compared() {
        let bytes = crate::testkit::hwp_fixture(2);
        let mut two = [&bytes, &bytes].map(|b| DocEngine::open(b).unwrap());
        two.iter_mut().for_each(|e| e.set_svg_cap_for_test(16));
        assert!(two[0].render_svg(0).is_err());
        let [was, now] = &mut two;
        assert_eq!(compare(was, now).unwrap(), []);
    }

    #[test]
    fn differing_counts_what_is_gone() {
        let v = |s: &str| s.split(' ').map(str::to_string).collect::<Vec<_>>();
        assert_eq!(differing(&v("가 나 다"), &v("가 나 다")), 0);
        assert_eq!(differing(&v("가 나 다"), &v("가 라 다")), 1);
        assert_eq!(differing(&v("가 나 다 라"), &v("나 다 라")), 1);
        assert_eq!(differing(&v("가"), &v("가 가 나")), 2);
    }

    fn wide(s: &str) -> Vec<u8> {
        s.encode_utf16().flat_map(u16::to_le_bytes).collect()
    }

    fn stream(head: &str, body: &str) -> Vec<u8> {
        let one = |s: &str| [&(s.encode_utf16().count() as u32).to_le_bytes()[..], &wide(s)].concat();
        records::deflate(&[one(head), one(body), vec![0; 8], vec![0xff; 4]].concat())
    }

    #[test]
    fn a_bare_script_is_not_a_script() {
        const HEAD: &str = "var Documents = XHwpDocuments;\r\nvar Document = Documents.Active_XHwpDocument;\r\n";
        const BODY: &str = "function OnDocument_New()\r\n{\r\n\t//todo : \r\n}\r\n\r\nfunction OnDocument_Open()\r\n{\r\n\t//todo : \r\n}\r\n\r\n";
        let hwp = |head: &str, body: &str| Parts::from([("/Scripts/DefaultJScript".to_string(), stream(head, body))]);
        let hwpx = |head: &str, body: &str| Parts::from([("Scripts/headerScripts".to_string(), wide(head)), ("Scripts/sourceScripts.js".to_string(), wide(body))]);
        for make in [&hwp as &dyn Fn(&str, &str) -> Parts, &hwpx] {
            assert!(!scripted(&make("", "")));
            assert!(!scripted(&make(HEAD, BODY)));
            assert!(scripted(&make(HEAD, &format!("{BODY}function 인사() {{ }}"))));
        }
        assert!(!scripted(&Parts::new()));
    }
}
