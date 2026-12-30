//! 그림과 표의 캡션: 달기, 글과 자리 고치기, 없애기(`PictureCaption`·`TableCaption`)와 번호 다시 세기.
//!
//! 캡션은 개체에 딸린 문단이다. 새로 달면 "그림 1"이나 "표 1"처럼 이름과 자동 번호로 시작하고, 그 뒤가 사용자가 적는 글이다. 번호는 캡션이
//! 아니라 개체를 센다: 캡션이 없는 표도 표 번호 하나를 쓴다. 그래서 개체를 넣고 옮기고 지우면 뒤 캡션의 번호가 달라진다. rhwp는 문서를 열
//! 때만 세므로 묶음의 끝마다 같은 차례로 다시 센다([`recount`]). 고치는 것은 보이는 번호(`assigned_number`)뿐이고, 파일에 적혀 온 값
//! (`number`)은 그대로 둔다: 손대지 않은 문단의 바이트가 바뀌지 않고, 한/글도 우리도 열 때 다시 센다. 새로 단 캡션에는 표([`FRESH`])를 두었다가
//! 저장하는 동안만 보이는 번호로 바꾼다([`Numbered`]). hwp에 적힌 값 없이 온 번호는 rhwp가 보이는 번호로 저장하므로, 열 때 읽은 번호로 못박는다
//! ([`pin`]).
//!
//! 문단이 하나이고 번호 말고 다른 것이 없는 캡션의 글만 고친다. 그 밖의 캡션(`fixed`)은 없애기만 한다.

use rhwp::model::control::{AutoNumber, AutoNumberType, Control};
use rhwp::model::document::Document;
use rhwp::model::paragraph::{CharShapeRef, Paragraph};
use rhwp::model::shape::{Caption, CaptionDirection, ObjectNumberingType, ShapeObject};
use rhwp::DocumentCore;

use super::edit::positions_of;
use super::error::EngineError;
use crate::protocol::{CaptionInfo, CaptionSet, CaptionSide, ErrorCode, CAPTION_MAX_CHARS};

/// 새 캡션의 간격(3mm)과, 왼쪽·오른쪽에 둘 때의 너비(30mm). 한/글의 처음 값이다.
pub(super) const GAP: i16 = 850;
pub(super) const WIDTH: u32 = 8_504;

pub(super) fn direction_of(side: CaptionSide) -> CaptionDirection {
    match side {
        CaptionSide::Left => CaptionDirection::Left,
        CaptionSide::Right => CaptionDirection::Right,
        CaptionSide::Top => CaptionDirection::Top,
        CaptionSide::Bottom => CaptionDirection::Bottom,
    }
}

fn side_of(c: &Caption) -> CaptionSide {
    match c.direction {
        CaptionDirection::Left => CaptionSide::Left,
        CaptionDirection::Right => CaptionSide::Right,
        CaptionDirection::Top => CaptionSide::Top,
        CaptionDirection::Bottom => CaptionSide::Bottom,
    }
}

/// 새로 단 캡션의 번호: 저장할 때 보이는 번호를 적는다.
const FRESH: u16 = u16::MAX;

fn counts(n: &AutoNumber) -> bool {
    matches!(n.number_type, AutoNumberType::Picture | AutoNumberType::Table | AutoNumberType::Equation)
}

/// 고칠 수 있는 캡션이면 사용자가 적는 글이 시작하는 자리(번호의 바로 뒤, 번호가 없으면 0).
fn tail(c: &Caption) -> Option<usize> {
    let [p] = c.paragraphs.as_slice() else { return None };
    let plain = p.field_ranges.is_empty() && p.orphan_field_ends.is_empty();
    match p.controls.as_slice() {
        [] if plain => Some(0),
        [Control::AutoNumber(n)] if plain && counts(n) => Some((positions_of(p).first()? + 1).min(p.text.chars().count())),
        _ => None,
    }
}

pub(crate) fn info_of(c: Option<&Caption>) -> Option<CaptionInfo> {
    let c = c?;
    let at = tail(c);
    let text = match at {
        Some(at) => c.paragraphs[0].text.chars().skip(at).collect::<String>().trim_start().to_string(),
        None => c.paragraphs.iter().map(|p| p.text.trim()).filter(|t| !t.is_empty()).collect::<Vec<_>>().join(" "),
    };
    Some(CaptionInfo { text, side: side_of(c), fixed: at.is_none() })
}

/// 문서를 보지 않는 검사: 글은 한 줄이고 너무 길지 않다.
pub(super) fn precheck(set: Option<&CaptionSet>) -> Result<(), EngineError> {
    let bad = |t: &String| t.chars().any(char::is_control) || t.chars().count() > CAPTION_MAX_CHARS;
    if set.and_then(|s| s.text.as_ref()).is_some_and(bad) {
        return Err(EngineError::new(ErrorCode::BadArgs, "캡션의 글"));
    }
    Ok(())
}

/// 지금 캡션 `now`를 `set`대로 하면 어떻게 되는가. 달라지지 않으면 None. 고칠 수 없는 캡션이면 `BAD_ARGS`.
pub(super) fn plan(now: Option<&CaptionInfo>, set: &CaptionSet, side: CaptionSide) -> Result<Option<CaptionInfo>, EngineError> {
    let text = set.text.as_ref().map(|t| t.trim().to_string());
    let want = match now {
        Some(now) => CaptionInfo { text: text.unwrap_or_else(|| now.text.clone()), side: set.side.unwrap_or(now.side), fixed: false },
        None => CaptionInfo { text: text.unwrap_or_default(), side: set.side.unwrap_or(side), fixed: false },
    };
    let same = now.is_some_and(|n| n.text == want.text && n.side == want.side);
    if !same && now.is_some_and(|n| n.fixed) {
        return Err(EngineError::new(ErrorCode::BadArgs, "글을 고칠 수 없는 캡션"));
    }
    Ok((!same).then_some(want))
}

/// 캡션의 글을 `text`로 바꾼다. 글이 그대로면 두고, 바뀌면 달라진 글자만 간다. `fresh`면 문서의 캡션 스타일(없으면 바탕글)을 입힌다.
pub(super) fn write(doc_info: Look, c: &mut Caption, text: &str, fresh: bool) -> Result<(), EngineError> {
    let at = tail(c).ok_or_else(|| EngineError::edit_failed("캡션: 고칠 수 없는 글"))?;
    let p = &mut c.paragraphs[0];
    if fresh {
        (p.style_id, p.para_shape_id) = (doc_info.style, doc_info.para);
        p.char_shapes = vec![CharShapeRef { start_pos: 0, char_shape_id: doc_info.chars }];
        for c in &mut p.controls {
            if let Control::AutoNumber(n) = c {
                n.number = FRESH;
            }
        }
    }
    let was: Vec<char> = p.text.chars().skip(at).collect();
    let lead = was.iter().take_while(|c| c.is_whitespace()).count();
    if was[lead..].iter().copied().eq(text.chars()) {
        return Ok(());
    }
    // 번호와 글 사이는 받은 대로 둔다("그림 1. 제목", "<표 1> 제목"). 이어 붙던 글을 다른 말로 바꾸면 띄운다.
    let joined = lead == 0 && !was.is_empty() && was.first().copied() == text.chars().next();
    let gap: String = match lead {
        0 if at == 0 || joined => String::new(),
        0 => " ".into(),
        n => was[..n].iter().collect(),
    };
    let new: Vec<char> = if text.is_empty() { Vec::new() } else { gap.chars().chain(text.chars()).collect() };
    // 달라진 데만 갈아, 글자마다의 모양을 지킨다.
    let head = was.iter().zip(&new).take_while(|(a, b)| a == b).count();
    let foot = was[head..].iter().rev().zip(new[head..].iter().rev()).take_while(|(a, b)| a == b).count();
    let (gone, put) = (was.len() - head - foot, new[head..new.len() - foot].iter().collect::<String>());
    let from = at + head;
    // 새 글은 지우는 첫 글자의 모양을 잇는다: rhwp는 넣는 자리 바로 앞 글자의 모양을 쓴다.
    let first = usize::from(gone > 0);
    if !put.is_empty() {
        p.insert_text_at(from + first, &put);
    }
    p.delete_text_at(from + first + put.chars().count(), gone - first);
    p.delete_text_at(from, first);
    Ok(())
}

/// 새 캡션의 모양.
#[derive(Debug, Clone, Copy, Default)]
pub(super) struct Look {
    style: u8,
    para: u16,
    chars: u32,
}

/// 문서의 "캡션" 스타일, 없으면 첫 스타일(바탕글).
pub(super) fn look(core: &DocumentCore) -> Look {
    let styles = &core.document().doc_info.styles;
    let named = styles.iter().position(|s| s.english_name == "Caption" || s.local_name == "캡션").filter(|i| *i < 256);
    let at = named.unwrap_or(0);
    styles.get(at).map_or_else(Look::default, |s| Look { style: at as u8, para: s.para_shape_id, chars: u32::from(s.char_shape_id) })
}

// ---- 번호 ----

/// 개체를 문서 차례로 세는 셈. rhwp가 문서를 열 때 하는 것(`parser::auto_numbers`)과 같다.
struct Counter<F> {
    /// 그림, 표, 수식의 지금까지의 수.
    count: [u16; 3],
    /// 마지막으로 센 개체의 번호.
    last: [Option<u16>; 3],
    visit: F,
}

fn slot(kind: AutoNumberType) -> Option<usize> {
    match kind {
        AutoNumberType::Picture => Some(0),
        AutoNumberType::Table => Some(1),
        AutoNumberType::Equation => Some(2),
        _ => None,
    }
}

impl<F: FnMut(&mut AutoNumber, u16)> Counter<F> {
    /// 개체 하나를 센 번호. 번호를 매기지 않는 개체의 캡션은 늘 1이다.
    fn enter(&mut self, c: &Control) -> u16 {
        let kind = match c {
            Control::Table(t) if t.common.numbering_type == ObjectNumberingType::None && (t.common.attr >> 26) & 7 == 6 => ObjectNumberingType::Table,
            Control::Table(t) => t.common.numbering_type,
            Control::Picture(p) => p.common.numbering_type,
            Control::Shape(s) => s.common().numbering_type,
            Control::Equation(e) => e.common.numbering_type,
            _ => return 1,
        };
        let i = match kind {
            ObjectNumberingType::None => return 1,
            ObjectNumberingType::Picture => 0,
            ObjectNumberingType::Table => 1,
            ObjectNumberingType::Equation => 2,
        };
        self.count[i] = self.count[i].saturating_add(1);
        self.last[i] = Some(self.count[i]);
        self.count[i]
    }

    fn paras(&mut self, paras: &mut [Paragraph], of: Option<u16>) {
        paras.iter_mut().filter(|p| !p.controls.is_empty()).for_each(|p| self.controls(&mut p.controls, of));
    }

    fn caption(&mut self, c: &mut Option<Caption>, number: u16) {
        if let Some(c) = c {
            self.paras(&mut c.paragraphs, Some(number));
        }
    }

    fn shape(&mut self, s: &mut ShapeObject, number: u16) {
        // 묶음 안의 도형은 rhwp도 세지 않는다.
        match s {
            ShapeObject::Group(g) => return self.caption(&mut g.caption, number),
            ShapeObject::Picture(p) => return self.caption(&mut p.caption, number),
            ShapeObject::Chart(c) if c.caption.is_some() => self.caption(&mut c.caption, number),
            ShapeObject::Ole(o) if o.caption.is_some() => self.caption(&mut o.caption, number),
            _ => {
                if let Some(d) = s.drawing_mut() {
                    self.caption(&mut d.caption, number);
                }
            }
        }
        if let Some(t) = s.drawing_mut().and_then(|d| d.text_box.as_mut()) {
            self.paras(&mut t.paragraphs, None);
        }
    }

    fn controls(&mut self, controls: &mut [Control], of: Option<u16>) {
        for c in controls {
            let number = self.enter(c);
            match c {
                Control::AutoNumber(n) => {
                    if let Some(i) = slot(n.number_type) {
                        let want = of.or(self.last[i]).unwrap_or(1);
                        (self.visit)(n, want);
                    }
                }
                Control::Table(t) => {
                    t.cells.iter_mut().for_each(|c| self.paras(&mut c.paragraphs, None));
                    self.caption(&mut t.caption, number);
                }
                Control::Picture(p) => self.caption(&mut p.caption, number),
                Control::Shape(s) => self.shape(s, number),
                Control::Header(h) => self.paras(&mut h.paragraphs, None),
                Control::Footer(f) => self.paras(&mut f.paragraphs, None),
                Control::Footnote(n) => self.paras(&mut n.paragraphs, None),
                Control::Endnote(n) => self.paras(&mut n.paragraphs, None),
                Control::NewNumber(n) => {
                    if let Some(i) = slot(n.number_type) {
                        self.count[i] = n.number.saturating_sub(1);
                    }
                }
                _ => {}
            }
        }
    }
}

/// 그림·표·수식 번호 필드마다 지금 있어야 할 번호를 준다.
fn count(doc: &mut Document, visit: impl FnMut(&mut AutoNumber, u16)) {
    let p = &doc.doc_properties;
    let start = [p.picture_start_num, p.table_start_num, p.equation_start_num].map(|n| n.saturating_sub(1));
    let mut counter = Counter { count: start, last: [None; 3], visit };
    for s in &mut doc.sections {
        let d = &s.section_def;
        for (now, start) in counter.count.iter_mut().zip([d.picture_num, d.table_num, d.equation_num]) {
            if start > 0 {
                *now = start - 1;
            }
        }
        counter.paras(&mut s.paragraphs, None);
    }
}

/// 보이는 번호를 다시 센다. 하나라도 달라졌으면 참. 묶음의 끝에서 부른다.
pub(super) fn recount(core: &mut DocumentCore) -> bool {
    let mut changed = false;
    count(core.document_mut(), |n, want| {
        changed |= n.assigned_number != want;
        n.assigned_number = want;
    });
    changed
}

/// 새로 단 캡션의 번호를 보이는 번호로 적어 둔 동안 바뀐 것들의 차례. 내보낸 뒤 [`Numbered::undo`]로 되돌린다.
pub(super) struct Numbered(Vec<usize>);

impl Numbered {
    pub(super) fn put(core: &mut DocumentCore) -> Numbered {
        let (mut at, mut changed) = (0, Vec::new());
        count(core.document_mut(), |n, _| {
            if n.number == FRESH {
                n.number = n.assigned_number;
                changed.push(at);
            }
            at += 1;
        });
        Numbered(changed)
    }

    pub(super) fn undo(&self, core: &mut DocumentCore) {
        let (mut at, mut next) = (0, self.0.iter().peekable());
        if self.0.is_empty() {
            return;
        }
        count(core.document_mut(), |n, _| {
            if next.next_if(|i| **i == at).is_some() {
                n.number = FRESH;
            }
            at += 1;
        });
    }
}

/// hwp를 연 뒤: 적힌 값 없이 온 번호를 읽은 번호로 적는다. 그래야 번호를 다시 세어도 손대지 않은 문단의 저장 바이트가 그대로다.
pub(super) fn pin(core: &mut DocumentCore) {
    count(core.document_mut(), |n, _| {
        if n.number == 0 {
            n.number = n.assigned_number;
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn numbers(doc: &mut Document) -> Vec<(u16, u16)> {
        let mut out = Vec::new();
        count(doc, |n, want| out.push((n.assigned_number, want)));
        out
    }

    /// 셈은 rhwp가 문서를 열 때와 같다: 막 연 문서에서는 모두 같은 번호가 나온다.
    #[test]
    fn counting_agrees_with_a_freshly_opened_document() {
        for hwpx in [false, true] {
            let bytes = crate::testkit::numbered_fixture(hwpx);
            let mut core = DocumentCore::from_bytes(&bytes).unwrap();
            let got = numbers(core.document_mut());
            assert!(got.len() == 4, "{got:?}");
            assert!(got.iter().all(|(now, want)| now == want), "hwpx {hwpx}: {got:?}");
        }
    }

    /// 받은 캡션을 고쳐도 번호와 글 사이는 그대로이고, 바뀐 글자만 갈려 다른 글자의 모양이 남는다.
    #[test]
    fn editing_a_received_caption_keeps_the_rest_of_it() {
        let core = DocumentCore::from_bytes(&crate::testkit::numbered_fixture(false)).unwrap();
        let picture = |c: &Control| if let Control::Picture(p) = c { p.caption.clone() } else { None };
        let given = core.document().sections[0].paragraphs[1].controls.iter().find_map(picture).unwrap();
        let tail_of = |c: &Caption| tail(c).unwrap();
        let at = tail_of(&given);
        // 번호까지는 1번, 그 뒤는 2번, 그 `look3`째 글자부터는 3번 모양인 캡션.
        let caption = |text: &str, look3: usize| {
            let mut c = given.clone();
            let p = &mut c.paragraphs[0];
            p.delete_text_at(at, p.text.chars().count() - at);
            p.insert_text_at(at, text);
            let start = |i: usize| p.char_offsets[i];
            p.char_shapes = [(0, 1), (start(at), 2), (start(at + look3), 3)].map(|(start_pos, char_shape_id)| CharShapeRef { start_pos, char_shape_id }).to_vec();
            c
        };
        let shown = |c: &Caption| {
            let p = &c.paragraphs[0];
            let at = tail_of(c);
            let look = |i: usize| p.char_shapes.iter().rev().find(|s| s.start_pos <= p.char_offsets[i]).unwrap().char_shape_id;
            p.text.chars().enumerate().skip(at).map(|(i, c)| (c, look(i))).collect::<Vec<_>>()
        };
        let looks = |t: &str, ids: &str| t.chars().zip(ids.bytes().map(|b| u32::from(b - b'0'))).collect::<Vec<_>>();
        for (tail, look3, text, want, ids) in [
            (". 학교 전경", 5, ". 학교 정문", ". 학교 정문", "2222233"),
            (". 학교 전경", 5, "정문", " 정문", "222"),
            ("> 예산", 2, "> 결산", "> 결산", "2233"),
            (" 하나 둘", 4, "하나 셋", " 하나 셋", "22223"),
            ("  하나 둘", 5, "하나 둘", "  하나 둘", "222223"),
            (" 하나 둘", 4, "", "", ""),
        ] {
            let mut c = caption(tail, look3);
            write(Look::default(), &mut c, text, false).unwrap();
            assert_eq!(shown(&c), looks(want, ids), "{tail:?} -> {text:?}");
        }
    }
}
