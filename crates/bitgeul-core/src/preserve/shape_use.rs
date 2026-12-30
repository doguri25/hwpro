//! 꼬리 모양 잘라 내기(M3d T5, 계획 "꼬리 모양 잘라 내기").
//!
//! 모양을 바꾸면 rhwp는 새 글자 모양·문단 모양·글꼴을 DocInfo 표 **끝에** 덧붙이고, 되돌려도 그 항목은 남는다.
//! 저장 내보내기 바로 앞에서 받은 문서(O)보다 뒤에 붙은 항목 가운데 **끝에서 이어져 쓰이지 않는 것만** 잠시 떼고
//! (`TrimGuard`), 내보낸 뒤 도로 붙인다. 되돌리기 기록이 그 번호를 다시 쓸 수 있으므로 살아 있는 모형은 바꾸지 않는다.
//! 가운데 쓰이지 않는 항목은 번호(자리)를 지키려고 남긴다(hwpx 머리 덧붙이기 `hwpx_header` 규칙 4와 같은 뜻:
//! 굵게 → 되돌리기 → 기울임이면 굵게 모양은 남고 기울임 모양이 그 뒤에 온다).
//!
//! 쓰임(`shape_use`)은 모형 전체에서 센다: 모든 문단(본문, 칸, 글상자, 머리말·꼬리말, 각주·미주, 숨은 설명, 메모,
//! 캡션, 바탕쪽)의 글자 모양 구간·문단 모양, 스타일·번호·글머리표가 가리키는 모양, 글자 겹침·누름틀 안내문의
//! 글자 모양. 글꼴은 남는 글자 모양이, 탭은 남는 문단 모양이 가리키는 것이다. 모르는 컨트롤(`Control::Unknown`)을 만나면 다 세었다고
//! 할 수 없으므로(`complete == false`) 떼지 않는다.
//!
//! hwp만 뗀다. hwpx는 머리 덧붙이기 병합(`hwpx_header` 규칙 4)이 R1 머리에서 쓰이지 않는 꼬리를 이미 빼므로 결과가
//! 같고, R1을 그대로 두어야 그 병합의 시험(`tests/format_save_hwpx.rs`)이 덧붙은 꼬리가 있는 R1을 본다.

use std::collections::BTreeSet;
use std::ops::Deref;

use rhwp::model::control::{Control, FieldType};
use rhwp::model::document::{DocInfo, Document};
use rhwp::model::paragraph::Paragraph;
use rhwp::model::shape::{Caption, ShapeObject};
use rhwp::model::style::{CharShape, Font, HeadType, ParaShape, TabDef};
use rhwp::DocumentCore;

use super::records::parse_recs;

/// 글꼴 언어 칸 수(한글, 영어, 한자, 일어, 기타, 기호, 사용자).
pub const LANGS: usize = 7;

/// DocInfo 태그(`records`에 없는 것).
const TAG_ID_MAPPINGS: u16 = 17;
const TAG_FACE_NAME: u16 = 19;
const TAG_CHAR_SHAPE: u16 = 21;
const TAG_TAB_DEF: u16 = 22;
const TAG_PARA_SHAPE: u16 = 25;

/// 기준(R0', 곧 고치기 전 모형)의 표 크기. 이보다 뒤의 번호만 뗄 수 있다.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OCounts {
    pub char_shapes: usize,
    pub para_shapes: usize,
    pub fonts: [usize; LANGS],
    /// 셀 수 없으면 `usize::MAX`(탭은 떼지 않는다).
    pub tabs: usize,
}

impl OCounts {
    /// 모형의 지금 크기.
    pub fn of(info: &DocInfo) -> OCounts {
        OCounts {
            char_shapes: info.char_shapes.len(),
            para_shapes: info.para_shapes.len(),
            fonts: std::array::from_fn(|l| info.font_faces.get(l).map_or(0, Vec::len)),
            tabs: info.tab_defs.len(),
        }
    }

    /// 풀린 hwp DocInfo 레코드 스트림(R0')에서: ID_MAPPINGS의 수(rhwp가 모형 길이로 쓴다)가 레코드 수와 맞을 때만.
    pub fn from_hwp_docinfo(di: &[u8]) -> Option<OCounts> {
        let recs = parse_recs(di).ok()?;
        let idm = recs.iter().find(|r| r.tag == TAG_ID_MAPPINGS)?;
        let body = di.get(idm.body..idm.end)?;
        let at = |i: usize| -> Option<usize> {
            let b = body.get(i * 4..i * 4 + 4)?;
            Some(u32::from_le_bytes([b[0], b[1], b[2], b[3]]) as usize)
        };
        let mut fonts = [0usize; LANGS];
        for (l, f) in fonts.iter_mut().enumerate() {
            *f = at(1 + l)?;
        }
        let count = |t: u16| recs.iter().filter(|r| r.tag == t).count();
        let tabs = at(10).filter(|n| *n == count(TAG_TAB_DEF)).unwrap_or(usize::MAX);
        let o = OCounts { char_shapes: at(9)?, para_shapes: at(13)?, fonts, tabs };
        (count(TAG_CHAR_SHAPE) == o.char_shapes
            && count(TAG_PARA_SHAPE) == o.para_shapes
            && count(TAG_FACE_NAME) == o.fonts.iter().sum::<usize>())
        .then_some(o)
    }
}

/// 모형 전체의 쓰임. 벡터 길이는 모형 표 길이와 같다.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShapeUse {
    pub char_shapes: Vec<bool>,
    /// 쪽에 글자로 그려지는 글자 모양: 글, 문단의 글머리표·번호, 빈 누름틀의 안내문. 스타일이나 글이 없는 문단만 가리키는 것은 거짓.
    pub lettered: Vec<bool>,
    /// 문단들의 (문단 모양, 문단 끝 글자 모양). 문단 머리를 그리는 글자 모양을 찾는 데 쓴다.
    ends: BTreeSet<(u16, u32)>,
    pub para_shapes: Vec<bool>,
    /// 언어마다: 쓰인 글자 모양이 가리키는 글꼴.
    pub fonts: [Vec<bool>; LANGS],
    /// 모든 참조를 세었다(모르는 컨트롤이 없다). 거짓이면 떼지 않는다.
    pub complete: bool,
}

impl ShapeUse {
    fn char(&mut self, id: u32) {
        if let Some(u) = self.char_shapes.get_mut(id as usize) {
            *u = true;
        }
    }

    fn letters(&mut self, id: u32) {
        if let Some(u) = self.lettered.get_mut(id as usize) {
            *u = true;
        }
    }

    fn para(&mut self, id: u16) {
        if let Some(u) = self.para_shapes.get_mut(id as usize) {
            *u = true;
        }
    }

    fn fonts_of(&mut self, cs: &CharShape) {
        for (l, id) in cs.font_ids.iter().enumerate() {
            if let Some(u) = self.fonts.get_mut(l).and_then(|v| v.get_mut(*id as usize)) {
                *u = true;
            }
        }
    }

    fn paras(&mut self, ps: &[Paragraph]) {
        for p in ps {
            for (i, r) in p.char_shapes.iter().enumerate() {
                self.char(r.char_shape_id);
                // 첫 구간 앞의 글자는 첫 구간의 모양이다.
                let first = if i == 0 { 0 } else { p.char_offsets.partition_point(|&o| o < r.start_pos) };
                let end = p.char_shapes.get(i + 1).map_or(u32::MAX, |n| n.start_pos);
                if p.char_offsets.get(first).is_some_and(|&o| o < end) {
                    self.letters(r.char_shape_id);
                }
            }
            // rhwp는 글이 없는 줄의 안내문을 0번 모양으로 그린다(`layout_click_here_and_bookmark_markers`).
            let guide = |c: &Control| matches!(c, Control::Field(f) if f.field_type == FieldType::ClickHere);
            if (p.char_shapes.is_empty() && !p.char_offsets.is_empty()) || (p.char_offsets.is_empty() && p.controls.iter().any(guide)) {
                self.letters(0);
            }
            self.para(p.para_shape_id);
            self.ends.insert((p.para_shape_id, p.char_shapes.last().map_or(0, |r| r.char_shape_id)));
            for c in &p.controls {
                self.control(c);
            }
        }
    }

    fn caption(&mut self, c: &Option<Caption>) {
        if let Some(c) = c {
            self.paras(&c.paragraphs);
        }
    }

    fn shape(&mut self, s: &ShapeObject) {
        if let Some(d) = s.drawing() {
            if let Some(tb) = &d.text_box {
                self.paras(&tb.paragraphs);
            }
            self.caption(&d.caption);
        }
        match s {
            ShapeObject::Group(g) => {
                for c in &g.children {
                    self.shape(c);
                }
                self.caption(&g.caption);
            }
            ShapeObject::Picture(p) => self.caption(&p.caption),
            ShapeObject::Chart(c) => self.caption(&c.caption),
            ShapeObject::Ole(o) => self.caption(&o.caption),
            ShapeObject::Line(_)
            | ShapeObject::Rectangle(_)
            | ShapeObject::Ellipse(_)
            | ShapeObject::Arc(_)
            | ShapeObject::Polygon(_)
            | ShapeObject::Curve(_) => {}
        }
    }

    /// 컨트롤 하나. 갈래를 모두 적는다(rhwp가 갈래를 더하면 컴파일이 알린다).
    fn control(&mut self, c: &Control) {
        match c {
            Control::SectionDef(d) => {
                for m in &d.master_pages {
                    self.paras(&m.paragraphs);
                }
            }
            Control::Table(t) => {
                for cell in &t.cells {
                    self.paras(&cell.paragraphs);
                }
                self.caption(&t.caption);
            }
            Control::Shape(s) => self.shape(s),
            Control::Picture(p) => self.caption(&p.caption),
            Control::Header(h) => self.paras(&h.paragraphs),
            Control::Footer(f) => self.paras(&f.paragraphs),
            Control::Footnote(f) => self.paras(&f.paragraphs),
            Control::Endnote(e) => self.paras(&e.paragraphs),
            Control::HiddenComment(h) => self.paras(&h.paragraphs),
            Control::CharOverlap(o) => {
                for id in &o.char_shape_ids {
                    self.char(*id);
                    self.letters(*id);
                }
            }
            Control::Field(f) => {
                self.paras(&f.memo_paragraphs);
                if let Some(g) = &f.guide_residue {
                    self.char(g.char_shape_id);
                }
            }
            Control::Unknown(_) => self.complete = false,
            Control::ColumnDef(_)
            | Control::AutoNumber(_)
            | Control::NewNumber(_)
            | Control::PageNumberPos(_)
            | Control::Bookmark(_)
            | Control::IndexMark(_)
            | Control::PageNumCtrl(_)
            | Control::Hyperlink(_)
            | Control::Ruby(_)
            | Control::PageHide(_)
            | Control::Equation(_)
            | Control::Form(_) => {}
        }
    }
}

/// 문단 모양 `s`의 머리(글머리표·번호)를 그리는 글자 모양들. 정의가 모양을 가리키지 않으면 `u32::MAX`(문단 끝 모양으로 그린다).
/// `outlines`는 구역들의 개요 번호 정의다.
fn marker_shapes(info: &DocInfo, outlines: &BTreeSet<u16>, s: &ParaShape) -> Vec<u32> {
    let number = |id: u16| Some(info.numberings.get(usize::from(id).checked_sub(1)?)?.heads.get(usize::from(s.para_level))?.char_shape_id);
    match (s.head_type, s.numbering_id) {
        (HeadType::None, _) => Vec::new(),
        (HeadType::Bullet, id) => usize::from(id).checked_sub(1).and_then(|i| info.bullets.get(i)).map(|b| b.char_shape_id).into_iter().collect(),
        (HeadType::Outline, 0) => outlines.iter().filter_map(|&id| number(id)).collect(),
        (HeadType::Outline | HeadType::Number, id) => number(id).into_iter().collect(),
    }
}

/// 모형 전체의 모양 쓰임(모듈 주석).
pub fn shape_use(doc: &Document) -> ShapeUse {
    let info = &doc.doc_info;
    let mut u = ShapeUse {
        char_shapes: vec![false; info.char_shapes.len()],
        lettered: vec![false; info.char_shapes.len()],
        ends: BTreeSet::new(),
        para_shapes: vec![false; info.para_shapes.len()],
        fonts: std::array::from_fn(|l| vec![false; info.font_faces.get(l).map_or(0, Vec::len)]),
        complete: true,
    };
    for s in &info.styles {
        u.char(u32::from(s.char_shape_id));
        u.para(s.para_shape_id);
    }
    for n in &info.numberings {
        for h in &n.heads {
            u.char(h.char_shape_id);
        }
    }
    for b in &info.bullets {
        u.char(b.char_shape_id);
    }
    for s in &doc.sections {
        for m in &s.section_def.master_pages {
            u.paras(&m.paragraphs);
        }
        u.paras(&s.paragraphs);
    }
    let outlines = doc.sections.iter().map(|s| s.section_def.outline_numbering_id).collect();
    for (para, end) in std::mem::take(&mut u.ends) {
        for id in info.para_shapes.get(usize::from(para)).map_or_else(Vec::new, |s| marker_shapes(info, &outlines, s)) {
            u.letters(if id == u32::MAX { end } else { id });
        }
    }
    for (cs, used) in info.char_shapes.iter().zip(u.char_shapes.clone()) {
        if used {
            u.fonts_of(cs);
        }
    }
    u
}

/// 뗄 수 있는 끝: `o`보다 뒤에서, 끝에서 이어져 쓰이지 않는 것까지. 남길 길이.
fn keep_len(len: usize, o: usize, used: &[bool]) -> usize {
    let mut k = len;
    while k > o && !used.get(k - 1).copied().unwrap_or(true) {
        k -= 1;
    }
    k
}

/// 남길 길이(글자 모양, 문단 모양, 언어마다 글꼴, 탭). 글꼴은 남는 글자 모양 전부가 가리키는 것을 남긴다
/// (가운데라 남는, 쓰이지 않는 글자 모양이 가리키는 새 글꼴도).
fn keep_lens(info: &DocInfo, u: &ShapeUse, o: &OCounts) -> (usize, usize, [usize; LANGS], usize) {
    let kc = keep_len(info.char_shapes.len(), o.char_shapes, &u.char_shapes);
    let kp = keep_len(info.para_shapes.len(), o.para_shapes, &u.para_shapes);
    let mut fu = u.clone();
    for cs in info.char_shapes.iter().take(kc) {
        fu.fonts_of(cs);
    }
    let kf = std::array::from_fn(|l| {
        let len = info.font_faces.get(l).map_or(0, Vec::len);
        keep_len(len, o.fonts[l], &fu.fonts[l])
    });
    let mut tabs = vec![false; info.tab_defs.len()];
    for p in info.para_shapes.iter().take(kp) {
        if let Some(t) = tabs.get_mut(usize::from(p.tab_def_id)) {
            *t = true;
        }
    }
    (kc, kp, kf, keep_len(tabs.len(), o.tabs, &tabs))
}

/// 뗀 꼬리(되붙일 것)와 떼기 전 더러움 표시.
#[derive(Debug, Default)]
pub struct Tails {
    pub char_shapes: Vec<CharShape>,
    pub para_shapes: Vec<ParaShape>,
    pub fonts: [Vec<Font>; LANGS],
    pub tabs: Vec<TabDef>,
    dirty: bool,
}

/// `complete`이면 `o`보다 큰 번호 가운데 끝에서 이어져 쓰이지 않는 것만 뗀다. 가운데 구멍은 두므로 번호가 바뀌지
/// 않는다. 뗀 것을 돌려준다(`restore`로 되붙인다).
pub fn trim_tail(info: &mut DocInfo, u: &ShapeUse, o: &OCounts) -> Tails {
    let mut t = Tails { dirty: info.raw_stream_dirty, ..Tails::default() };
    if !u.complete {
        return t;
    }
    let (kc, kp, kf, kt) = keep_lens(info, u, o);
    t.tabs = info.tab_defs.split_off(kt.min(info.tab_defs.len()));
    t.char_shapes = info.char_shapes.split_off(kc.min(info.char_shapes.len()));
    t.para_shapes = info.para_shapes.split_off(kp.min(info.para_shapes.len()));
    for (l, keep) in kf.iter().enumerate() {
        if let Some(v) = info.font_faces.get_mut(l) {
            t.fonts[l] = v.split_off((*keep).min(v.len()));
        }
    }
    t
}

/// 뗀 꼬리를 같은 차례로 되붙이고 더러움 표시를 떼기 전으로 둔다.
pub fn restore(info: &mut DocInfo, t: Tails) {
    info.char_shapes.extend(t.char_shapes);
    info.para_shapes.extend(t.para_shapes);
    info.tab_defs.extend(t.tabs);
    for (l, f) in t.fonts.into_iter().enumerate() {
        if let Some(v) = info.font_faces.get_mut(l) {
            v.extend(f);
        }
    }
    info.raw_stream_dirty = t.dirty;
}

/// 꼬리를 뗀 동안의 문서. 읽기(내보내기)는 `Deref`로 하고, 놓을 때(`Drop`, 내보내기가 실패하거나 패닉해도) 되붙인다.
/// 뗄 것이 없거나 `o`가 없거나 다 세지 못했으면 모형을 건드리지 않는다(`document_mut`도 부르지 않는다).
pub struct TrimGuard<'a> {
    core: &'a mut DocumentCore,
    tails: Option<Tails>,
}

impl<'a> TrimGuard<'a> {
    pub fn new(core: &'a mut DocumentCore, o: Option<&OCounts>) -> TrimGuard<'a> {
        let plan = o.and_then(|o| {
            let doc = core.document();
            let u = shape_use(doc);
            let info = &doc.doc_info;
            let (kc, kp, kf, kt) = keep_lens(info, &u, o);
            let now = OCounts::of(info);
            let nothing = kc == now.char_shapes && kp == now.para_shapes && kf == now.fonts && kt == now.tabs;
            (u.complete && !nothing).then_some((u, *o))
        });
        let tails = plan.map(|(u, o)| trim_tail(&mut core.document_mut().doc_info, &u, &o));
        TrimGuard { core, tails }
    }

    /// 뗀 수: (글자 모양, 문단 모양, 글꼴 합).
    pub fn trimmed(&self) -> (usize, usize, usize) {
        self.tails.as_ref().map_or((0, 0, 0), |t| {
            (t.char_shapes.len(), t.para_shapes.len(), t.fonts.iter().map(Vec::len).sum())
        })
    }
}

impl Deref for TrimGuard<'_> {
    type Target = DocumentCore;

    fn deref(&self) -> &DocumentCore {
        self.core
    }
}

impl Drop for TrimGuard<'_> {
    fn drop(&mut self) {
        if let Some(t) = self.tails.take() {
            restore(&mut self.core.document_mut().doc_info, t);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keep_len_drops_only_trailing_unused_after_o() {
        // O 3개, 덧붙은 셋 가운데 가운데만 쓰임 → 5까지 남김.
        assert_eq!(keep_len(6, 3, &[true, true, true, false, true, false]), 5);
        // 덧붙은 것이 모두 쓰이지 않음 → O 길이.
        assert_eq!(keep_len(6, 3, &[false; 6]), 3);
        // O 안의 쓰이지 않는 것은 떼지 않는다.
        assert_eq!(keep_len(3, 3, &[false; 3]), 3);
        // 모형이 O보다 짧으면 그대로.
        assert_eq!(keep_len(2, 3, &[false; 2]), 2);
        // 쓰임 벡터가 짧으면(모르는 번호) 쓰인 것으로 본다.
        assert_eq!(keep_len(5, 3, &[false; 3]), 5);
    }

    /// 레코드 하나(머리 4바이트 + 몸).
    fn rec(tag: u16, level: u16, body: &[u8]) -> Vec<u8> {
        let h = u32::from(tag) | (u32::from(level) << 10) | ((body.len() as u32) << 20);
        let mut v = h.to_le_bytes().to_vec();
        v.extend_from_slice(body);
        v
    }

    #[test]
    fn hwp_counts_need_matching_records() {
        let mut idm = vec![0u8; 18 * 4];
        idm[4..8].copy_from_slice(&1u32.to_le_bytes()); // 한글 글꼴 1
        idm[36..40].copy_from_slice(&2u32.to_le_bytes()); // 글자 모양 2
        idm[52..56].copy_from_slice(&1u32.to_le_bytes()); // 문단 모양 1
        let mut di = rec(TAG_ID_MAPPINGS, 0, &idm);
        di.extend(rec(TAG_FACE_NAME, 1, &[1, 2]));
        di.extend(rec(TAG_CHAR_SHAPE, 1, &[0; 4]));
        di.extend(rec(TAG_CHAR_SHAPE, 1, &[0; 4]));
        di.extend(rec(TAG_PARA_SHAPE, 1, &[0; 4]));
        let o = OCounts::from_hwp_docinfo(&di).expect("수가 맞음");
        assert_eq!((o.char_shapes, o.para_shapes, o.fonts[0], o.fonts[1]), (2, 1, 1, 0));
        di.extend(rec(TAG_PARA_SHAPE, 1, &[0; 4]));
        assert_eq!(OCounts::from_hwp_docinfo(&di), None, "문단 모양 레코드가 ID_MAPPINGS보다 많음");
    }
}
