//! 머리말·꼬리말 만들기·지우기·홀짝·첫 쪽 감추기(두 번째 바퀴 N5 ④, docs/dev/M5-글자리-넓히기.md).
//!
//! - 넷 다 본문 문단에 붙은 컨트롤을 더하거나 빼거나 값을 바꾼다. 글은 그대로이고 너비가 없는 컨트롤이라, 문단의 줄을 다시 짜지
//!   않고 8칸짜리 자리만 열고 닫는다(`open_slot`·`close_slot`). rhwp의 머리말 만들기는 자리를 밀지 않고 문단 끝에 붙이고,
//!   지우기는 문단의 줄을 다시 짠다.
//! - 잠금은 그 컨트롤이 든(놓일) 최상위 문단의 `Need::Whole`이고 고치기 전에 묻는다. 되돌리기는 명령 전 문서 사본이다.
//! - 만든 것은 그 쪽에 정말 보이는지, 감추기는 정말 그렇게 되었는지 조판한 뒤에 본다(`DocEngine::arrange`). 아니면 사본으로
//!   되돌리고 오류로 답한다. 새로 놓을 문단은 쪽 번호와 같은 길(`page_number::place`)로 고른다.
//! - 다시 하기는 기록에 남은 명령(놓은 곳이 적혔다)으로 같은 일을 한다.

use rhwp::model::control::{Control, PageHide};
use rhwp::model::header_footer::{Footer, Header, HeaderFooterApply};
use rhwp::model::paragraph::{CharShapeRef, FieldRange, Paragraph};
use rhwp::model::style::Style;
use rhwp::DocumentCore;
use serde::Deserialize;

use super::control_shift::Controls;
use super::edit::{self, Applied};
use super::error::EngineError;
use super::history::Group;
use super::host_row::Before;
use super::journal::EditJournal;
use super::page_break::with_snapshot;
use super::page_setup::section_start;
use super::zone_edit::ParasSave;
use super::{erase, gap, page_fit, page_number, pages, zone_edit, zone_trial, DocEngine};
use crate::preserve::{Need, PreserveBase};
use crate::protocol::{
    ApplyPages, CellStep, DocFormat, EditCmd, EditResult, ErrorCode, FirstHidden, MarginKind, TextPos, ZoneInfo, ZoneSlot,
};

/// 글 흐름에서 컨트롤 하나가 차지하는 칸.
pub(super) const SLOT: u32 = 8;
/// 새 머리말·꼬리말 문단의 스타일(한/글이 두 곳에 함께 쓰는 것). 문서에 없으면 첫 스타일이다.
const STYLE: &str = "머리말";
/// 꼬리말 글을 상자 아래에 붙인다(목록 속성의 세로 정렬 자리).
const ALIGN_BOTTOM: u32 = 2 << 21;

/// 이 파일이 맡는 명령인가. 저마다 혼자 온다.
pub(crate) fn is_arrange(cmd: &EditCmd) -> bool {
    matches!(
        cmd,
        EditCmd::MakeZone { .. } | EditCmd::DropZone { .. } | EditCmd::SplitOddEven { .. } | EditCmd::HideOnFirst { .. }
    )
}

// ---- 문단 안의 자리 ----

/// 글 흐름의 `at`부터 뒤를 `by`칸 민다. 문단 처음(0)에서 시작하는 줄과 글자 모양은 그대로 처음이다.
pub(super) fn push(p: &mut Paragraph, at: u32, by: u32) {
    let after = |x: u32| x > at || (x == at && x > 0);
    // 줄 시작은 문단에 따라 다른 자로 적혀 있어 견줄 때만 맞춘다.
    let starts = |p: &Paragraph, v: Vec<u32>| v.into_iter().map(|x| after(p.line_seg_text_start_of(x))).collect::<Vec<_>>();
    let lines = starts(p, p.line_segs.iter().map(|l| l.text_start).collect());
    let metrics = starts(p, p.layout_space_metrics.iter().map(|m| m.0).collect());
    let saved = starts(p, p.hwp3_saved_space_corrections.iter().map(|m| m.0).collect());
    p.line_segs.iter_mut().zip(lines).filter(|x| x.1).for_each(|(l, _)| l.text_start += by);
    p.layout_space_metrics.iter_mut().zip(metrics).filter(|x| x.1).for_each(|(m, _)| m.0 += by);
    p.hwp3_saved_space_corrections.iter_mut().zip(saved).filter(|x| x.1).for_each(|(m, _)| m.0 += by);
    p.char_shapes.iter_mut().filter(|c| after(c.start_pos)).for_each(|c| c.start_pos += by);
    let tags = p.range_tags.iter_mut().flat_map(|t| [&mut t.start, &mut t.end]);
    let marks = p.markpen_marks.iter_mut().filter_map(|m| m.utf16_pos.as_mut());
    tags.chain(marks).chain(&mut p.char_offsets).filter(|x| **x >= at).for_each(|x| *x += by);
    p.char_count += by;
}

/// `controls[i]` 자리에 컨트롤을 끼운다(글 흐름의 칸은 `push`가 따로 연다).
pub(super) fn seat(p: &mut Paragraph, i: usize, c: Control) {
    p.align_ctrl_data_records();
    p.controls.insert(i, c);
    p.ctrl_data_records.insert(i, None);
    p.field_ranges.iter_mut().filter(|r| r.control_idx >= i).for_each(|r| r.control_idx += 1);
    p.has_para_text = true;
}

/// 글 흐름의 `raw`칸에 자리를 열고 컨트롤을 `i`째로 놓는다. 그 자리를 품은 필드는 품은 수도 하나 는다: 글이 비면 그 수로 끝 표지를 놓는다.
pub(crate) fn open_slot(p: &mut Paragraph, i: usize, raw: u32, c: Control) {
    let inside = |r: &FieldRange| {
        let empty = r.start_char_idx == r.end_char_idx;
        r.control_idx < i && gap::raw_of(p, r).is_some_and(|[begin, end]| begin < raw && (raw < end || (empty && raw == end)))
    };
    let holders: Vec<bool> = p.field_ranges.iter().map(inside).collect();
    p.field_ranges.iter_mut().zip(holders).filter(|x| x.1).for_each(|(r, _)| r.inner_slot_count += 1);
    push(p, raw, SLOT);
    seat(p, i, c);
}

/// 문단 맨 앞에 늘어선, 글자를 차지하지 않는 쪽 컨트롤의 수. 그 뒤에 새 것을 놓으면 앞엣것들의 순번이 그대로다.
pub(super) fn leading(p: &Paragraph) -> usize {
    let plain = |c: &Control| {
        matches!(
            c,
            Control::SectionDef(_)
                | Control::ColumnDef(_)
                | Control::Header(_)
                | Control::Footer(_)
                | Control::PageNumberPos(_)
                | Control::PageHide(_)
                | Control::NewNumber(_)
        )
    };
    p.controls.iter().zip(p.control_text_positions()).take_while(|(c, at)| *at == 0 && plain(c)).count()
}

/// 맨 앞 컨트롤들 바로 뒤에 놓고 그 순번을 준다.
fn put_leading(p: &mut Paragraph, c: Control) -> usize {
    let i = leading(p);
    open_slot(p, i, i as u32 * SLOT, c);
    i
}

/// `controls[i]`가 글 흐름에서 시작하는 칸. 그 컨트롤은 글자를 차지하지 않는 것이다.
pub(super) fn slot_of(p: &Paragraph, i: usize) -> u32 {
    let at = p.control_text_positions();
    let here = |j: &usize| at[*j] == at[i] && !matches!(p.controls[*j], Control::AutoNumber(_));
    // 뒤 글자가 있으면 그 글자에서 거꾸로 센다. 앞에 다른 표지(필드 끝 따위)가 있어도 어긋나지 않는다.
    if let Some(next) = p.char_offsets.get(at[i]) {
        return next.saturating_sub((i..at.len()).filter(here).count() as u32 * SLOT);
    }
    text_end(p, &at) + (0..i).filter(here).count() as u32 * SLOT
}

/// 마지막 글자가 끝나는 칸. `at`은 컨트롤마다의 글 자리.
pub(super) fn text_end(p: &Paragraph, at: &[usize]) -> u32 {
    let len = p.char_offsets.len();
    let number = |(c, at): (&Control, &usize)| matches!(c, Control::AutoNumber(_)) && at + 1 == len;
    p.text.chars().last().zip(p.char_offsets.last()).map_or(0, |(c, o)| {
        o + if c == '\t' || p.controls.iter().zip(at).any(number) { SLOT } else { c.len_utf16() as u32 }
    })
}

/// `controls[i]`를 빼고 그 자리를 닫는다. 품고 있던 필드의 품은 수도 하나 준다.
pub(super) fn close_slot(p: &mut Paragraph, i: usize) -> Control {
    let from = slot_of(p, i);
    erase::let_go(p, i);
    let to = from + SLOT;
    let back = |x: u32| if x >= to { x - SLOT } else { x.min(from) };
    let starts = |p: &Paragraph, v: Vec<u32>| {
        v.into_iter().map(|x| x - (p.line_seg_text_start_of(x) - back(p.line_seg_text_start_of(x))).min(x)).collect::<Vec<_>>()
    };
    let lines = starts(p, p.line_segs.iter().map(|l| l.text_start).collect());
    let metrics = starts(p, p.layout_space_metrics.iter().map(|m| m.0).collect());
    let saved = starts(p, p.hwp3_saved_space_corrections.iter().map(|m| m.0).collect());
    p.line_segs.iter_mut().zip(lines).for_each(|(l, x)| l.text_start = x);
    p.layout_space_metrics.iter_mut().zip(metrics).for_each(|(m, x)| m.0 = x);
    p.hwp3_saved_space_corrections.iter_mut().zip(saved).for_each(|(m, x)| m.0 = x);
    p.char_shapes.iter_mut().for_each(|c| c.start_pos = back(c.start_pos));
    // 같은 자리로 모인 글자 모양은 그 자리 글자에 쓰이는 뒤엣것만 남긴다.
    p.char_shapes.dedup_by(|later, kept| {
        let same = later.start_pos == kept.start_pos;
        if same {
            kept.char_shape_id = later.char_shape_id;
        }
        same
    });
    let tags = p.range_tags.iter_mut().flat_map(|t| [&mut t.start, &mut t.end]);
    let marks = p.markpen_marks.iter_mut().filter_map(|m| m.utf16_pos.as_mut());
    tags.chain(marks).chain(&mut p.char_offsets).for_each(|x| *x = back(*x));
    p.char_count = p.char_count.saturating_sub(SLOT);
    let c = p.controls.remove(i);
    if i < p.ctrl_data_records.len() {
        p.ctrl_data_records.remove(i);
    }
    p.field_ranges.iter_mut().filter(|r| r.control_idx > i).for_each(|r| r.control_idx -= 1);
    // 빈 글 레코드를 남기면 한/글이 파일이 손상되었다고 한다.
    p.has_para_text &= !p.text.is_empty() || !p.controls.is_empty() || !p.title_marks.is_empty() || !p.orphan_field_ends.is_empty();
    c
}

/// 글자 `at`에 놓인 빈칸을 컨트롤이 차지하는 글자(쪽 번호 필드 따위, 8칸)로 바꾼다.
pub(crate) fn into_field(p: &mut Paragraph, at: usize, c: Control) -> Result<(), EngineError> {
    let raw = *p.char_offsets.get(at).ok_or_else(EngineError::bad_position)?;
    let i = p.control_text_positions().iter().filter(|x| **x <= at).count();
    push(p, raw + 1, SLOT - 1);
    seat(p, i, c);
    Ok(())
}

// ---- 머리말·꼬리말 컨트롤 ----

fn apply_bits(a: HeaderFooterApply) -> u32 {
    match a {
        HeaderFooterApply::Both => 0,
        HeaderFooterApply::Even => 1,
        HeaderFooterApply::Odd => 2,
    }
}

/// 이 종류의 머리말·꼬리말이면 적용 쪽.
fn apply_of(c: &Control, which: MarginKind) -> Option<HeaderFooterApply> {
    match (c, which) {
        (Control::Header(h), MarginKind::Header) => Some(h.apply_to),
        (Control::Footer(f), MarginKind::Footer) => Some(f.apply_to),
        _ => None,
    }
}

/// 문단들과 표 칸에 놓인 머리말·꼬리말마다.
fn each(paras: &[Paragraph], f: &mut dyn FnMut(&Control)) {
    for c in paras.iter().flat_map(|p| &p.controls) {
        match c {
            Control::Table(t) => t.cells.iter().for_each(|c| each(&c.paragraphs, f)),
            Control::Header(_) | Control::Footer(_) => f(c),
            _ => {}
        }
    }
}

/// 구역에 든 이 종류의 적용 쪽들(표 칸에 놓인 것까지).
fn applies(core: &DocumentCore, s: u32, which: MarginKind) -> Vec<HeaderFooterApply> {
    let mut out = Vec::new();
    if let Some(sec) = core.document().sections.get(s as usize) {
        each(&sec.paragraphs, &mut |c| out.extend(apply_of(c, which)));
    }
    out
}

/// 문서의 어떤 머리말·꼬리말과도 겹치지 않는 번호(hwpx의 `id`).
fn next_id(core: &DocumentCore) -> u32 {
    let mut last = 0;
    for s in &core.document().sections {
        each(&s.paragraphs, &mut |c| {
            let extra = match c {
                Control::Header(h) => &h.raw_ctrl_extra,
                Control::Footer(f) => &f.raw_ctrl_extra,
                _ => return,
            };
            if let Some(id) = extra.first_chunk::<4>() {
                last = last.max(u32::from_le_bytes(*id));
            }
        });
    }
    last.saturating_add(1)
}

/// 적용 쪽을 바꾸고, `id`가 있으면 번호도 바꾼다.
fn rename(c: &mut Control, apply: HeaderFooterApply, id: Option<u32>) {
    let (to, attr, extra) = match c {
        Control::Header(h) => (&mut h.apply_to, &mut h.raw_attr, &mut h.raw_ctrl_extra),
        Control::Footer(f) => (&mut f.apply_to, &mut f.raw_attr, &mut f.raw_ctrl_extra),
        _ => return,
    };
    *to = apply;
    *attr = (*attr & !0b11) | apply_bits(apply);
    if let Some(id) = id {
        extra.resize(extra.len().max(4), 0);
        extra[..4].copy_from_slice(&id.to_le_bytes());
    }
}

/// 빈 문단 하나가 든 새 머리말·꼬리말.
fn blank(core: &DocumentCore, s: usize, which: MarginKind, apply: ApplyPages) -> Control {
    let doc = core.document();
    let styles = &doc.doc_info.styles;
    // 없는 모양을 가리키는 스타일도 있다. 그 번호를 쓰면 저장이 막힌다.
    let (shapes, letters) = (doc.doc_info.para_shapes.len(), doc.doc_info.char_shapes.len());
    let whole = |x: &Style| usize::from(x.para_shape_id) < shapes && usize::from(x.char_shape_id) < letters;
    let style = styles.iter().take(256).position(|x| x.style_type == 0 && x.local_name == STYLE && whole(x)).unwrap_or(0);
    let (shape, chars) =
        styles.get(style).filter(|x| whole(x)).map_or((0, 0), |x| (x.para_shape_id, u32::from(x.char_shape_id)));
    let paragraphs = vec![Paragraph {
        char_count: 1,
        para_shape_id: shape,
        style_id: style as u8,
        char_shapes: vec![CharShapeRef { start_pos: 0, char_shape_id: chars }],
        ..Paragraph::default()
    }];
    let d = &doc.sections[s].section_def.page_def;
    let paper = if d.landscape { d.height } else { d.width };
    let text_width = [d.margin_left, d.margin_right, d.margin_gutter].iter().fold(paper, |w, m| w.saturating_sub(*m));
    let mut c = match which {
        MarginKind::Header => {
            Control::Header(Box::new(Header { paragraphs, text_width, text_height: d.margin_header, ..Default::default() }))
        }
        MarginKind::Footer => Control::Footer(Box::new(Footer {
            paragraphs,
            text_width,
            text_height: d.margin_footer,
            list_attr: ALIGN_BOTTOM,
            ..Default::default()
        })),
    };
    let apply = match apply {
        ApplyPages::Both => HeaderFooterApply::Both,
        ApplyPages::Odd => HeaderFooterApply::Odd,
        ApplyPages::Even => HeaderFooterApply::Even,
    };
    rename(&mut c, apply, Some(next_id(core)));
    c
}

/// 이 문단의 줄이 저장본에도 그대로 남는가. rhwp의 내보내기는 스스로 잰 줄, 글과 맞지 않는다고 표시한 줄, 글의 끝을 넘어서 시작하는 줄을
/// 쓰지 않는다.
pub(super) fn keeps_lines(p: &Paragraph) -> bool {
    let made = p.line_segs.iter().any(|l| l.tag & page_fit::MADE != 0);
    let past = p.line_segs.iter().any(|l| p.line_seg_text_start_of(l.text_start) > p.char_count);
    !p.line_segs.is_empty() && !made && !past && !p.stored_text_partition_dirty && p.layout_space_metrics.is_empty()
}

/// 두 벌로 복사해도 되는가: 글과 쪽 번호 필드뿐이다. 표·그림·필드는 저마다의 번호가 겹친다.
fn copies(c: &Control) -> bool {
    let paras = match c {
        Control::Header(h) => &h.paragraphs,
        Control::Footer(f) => &f.paragraphs,
        _ => return false,
    };
    paras.iter().flat_map(|p| &p.controls).all(|c| matches!(c, Control::AutoNumber(_)))
}

/// 그 컨트롤의 처음 자리.
fn head(section: u32, para: u32, control: usize) -> TextPos {
    TextPos { section, para, offset: 0, cell: vec![CellStep { control: control as u32, cell: 0, para: 0 }] }
}

/// `at`이 가리키는 머리말·꼬리말(문단, 컨트롤 순번, 종류).
fn pointed<'a>(core: &'a DocumentCore, at: &TextPos) -> Result<(&'a Control, usize, MarginKind), EngineError> {
    let bad = EngineError::bad_position;
    let [step] = at.cell.as_slice() else { return Err(bad()) };
    let p = core.document().sections.get(at.section as usize).and_then(|s| s.paragraphs.get(at.para as usize)).ok_or_else(bad)?;
    let i = step.control as usize;
    match p.controls.get(i) {
        Some(c @ Control::Header(_)) => Ok((c, i, MarginKind::Header)),
        Some(c @ Control::Footer(_)) => Ok((c, i, MarginKind::Footer)),
        _ => Err(bad()),
    }
}

// ---- 첫 쪽 감추기 ----

/// 감추기 컨트롤 하나의 자리(`path`는 표 칸 길).
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
struct HideAt {
    para: usize,
    #[serde(rename = "cellPath")]
    path: Vec<HideStep>,
    #[serde(rename = "controlIdx")]
    control: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
struct HideStep {
    control_index: usize,
    cell_index: usize,
    cell_para_index: usize,
}

impl HideAt {
    fn owner<'a>(&self, core: &'a mut DocumentCore, s: u32) -> Option<&'a mut Paragraph> {
        let mut p = core.document_mut().sections.get_mut(s as usize)?.paragraphs.get_mut(self.para)?;
        for step in &self.path {
            let Control::Table(t) = p.controls.get_mut(step.control_index)? else { return None };
            p = t.cells.get_mut(step.cell_index)?.paragraphs.get_mut(step.cell_para_index)?;
        }
        Some(p)
    }

    fn value(&self, core: &DocumentCore, s: u32) -> Option<PageHide> {
        let mut p = core.document().sections.get(s as usize)?.paragraphs.get(self.para)?;
        for step in &self.path {
            let Control::Table(t) = p.controls.get(step.control_index)? else { return None };
            p = t.cells.get(step.cell_index)?.paragraphs.get(step.cell_para_index)?;
        }
        match p.controls.get(self.control)? {
            Control::PageHide(h) => Some(h.clone()),
            _ => None,
        }
    }
}

fn flag(h: &mut PageHide, which: MarginKind) -> &mut bool {
    match which {
        MarginKind::Header => &mut h.hide_header,
        MarginKind::Footer => &mut h.hide_footer,
    }
}

fn hides_nothing(h: &PageHide) -> bool {
    !(h.hide_header || h.hide_footer || h.hide_master_page || h.hide_border || h.hide_fill || h.hide_page_num)
}

/// 구역의 첫 쪽. 쪽은 구역 차례로 놓이므로 반씩 좁혀 찾는다. 제 쪽이 없는 구역이면 `None`.
fn first_page(core: &DocumentCore, s: u32) -> Option<u32> {
    let section = |p: u32| core.get_page_info_native(p).ok().and_then(|j| pages::section_of(&j).ok());
    let (mut from, mut to) = (0, core.page_count());
    while from < to {
        let mid = from + (to - from) / 2;
        if section(mid)? < s {
            from = mid + 1;
        } else {
            to = mid;
        }
    }
    (from < core.page_count() && section(from) == Some(s)).then_some(from)
}

/// 쪽에 놓인 감추기들. 여럿이면 마지막 것이 그 쪽을 정한다.
fn hides_on(core: &DocumentCore, page: u32) -> Vec<HideAt> {
    #[derive(Deserialize)]
    struct Raw {
        hides: Vec<HideAt>,
    }
    let json = core.get_page_hides_on_page_native(page).ok();
    json.and_then(|j| serde_json::from_str::<Raw>(&j).ok()).map_or_else(Vec::new, |r| r.hides)
}

/// 구역 `s`에 든 `page`쪽을 감추기 컨트롤이 감추는가.
pub(crate) fn hidden_by_control(core: &DocumentCore, page: u32, s: u32, which: MarginKind) -> bool {
    hides_on(core, page).last().and_then(|h| h.value(core, s)).is_some_and(|mut h| *flag(&mut h, which))
}

/// 구역 첫 쪽의 감추기들.
fn hides(core: &DocumentCore, s: u32) -> Vec<HideAt> {
    first_page(core, s).map_or_else(Vec::new, |p| hides_on(core, p))
}

/// 구역 첫 쪽에서 이 종류를 감추는가.
fn first_hidden(core: &DocumentCore, s: u32, which: MarginKind) -> FirstHidden {
    let fixed = core.document().sections.get(s as usize).is_some_and(|x| match which {
        MarginKind::Header => x.section_def.hide_header,
        MarginKind::Footer => x.section_def.hide_footer,
    });
    if fixed {
        return FirstHidden::Fixed;
    }
    let on = first_page(core, s).is_some_and(|p| hidden_by_control(core, p, s, which));
    if on { FirstHidden::On } else { FirstHidden::Off }
}

// ---- 할 일 ----

enum Act {
    Make(ZoneSlot),
    Drop,
    /// 하나를 홀수용과 짝수용 둘로.
    Split,
    /// 가리킨 것을 양쪽용으로 바꾸고 이것(문단, 컨트롤)을 지운다.
    Join(u32, usize),
    /// 감추기를 새로 놓는다.
    Hide(u32),
    /// 있는 감추기의 값을 바꾼다. 아무것도 감추지 않게 된 하나뿐인 것이면 지운다.
    Flag { at: HideAt, value: PageHide, remove: bool },
}

impl Act {
    /// 고칠 최상위 문단들. `at`은 명령이 가리킨 문단.
    fn paras(&self, at: u32) -> Vec<u32> {
        match self {
            Act::Make(slot) => vec![slot.para],
            Act::Drop | Act::Split => vec![at],
            Act::Join(para, _) => vec![at, *para],
            Act::Hide(para) => vec![*para],
            Act::Flag { at, .. } => vec![at.para as u32],
        }
    }
}

/// 명령이 지금 문서에서 할 일. 이미 그런 상태면 `None`. 놓을 곳이 비었으면 `PART_LOCKED`(`DocEngine::resolve`가 못 찾은 것).
fn plan(core: &DocumentCore, cmd: &EditCmd) -> Result<Option<Act>, EngineError> {
    match cmd {
        EditCmd::MakeZone { spot, .. } => {
            let slot = spot.ok_or_else(|| EngineError::part_locked(0, 0))?;
            Ok(Some(Act::Make(slot)))
        }
        EditCmd::DropZone { at } => pointed(core, at).map(|_| Some(Act::Drop)),
        EditCmd::SplitOddEven { at, on } => {
            let (c, i, which) = pointed(core, at)?;
            let all = applies(core, at.section, which);
            match (apply_of(c, which), on) {
                (Some(HeaderFooterApply::Both), true) if all.len() == 1 && copies(c) => Ok(Some(Act::Split)),
                (Some(HeaderFooterApply::Both), false) if all.len() == 1 => Ok(None),
                (Some(HeaderFooterApply::Both), _) => Err(EngineError::zone_unsupported()),
                (_, true) => Ok(None),
                (_, false) => {
                    // 나머지 하나. 표 칸에 놓였거나 둘 이상이면 무엇을 지울지 정하지 않는다.
                    let paras = &core.document().sections[at.section as usize].paragraphs;
                    let others: Vec<(u32, usize)> = (0u32..)
                        .zip(paras)
                        .flat_map(|(p, x)| x.controls.iter().enumerate().map(move |(j, c)| (p, j, c)))
                        .filter(|(p, j, c)| apply_of(c, which).is_some() && (*p, *j) != (at.para, i))
                        .map(|(p, j, _)| (p, j))
                        .collect();
                    match others.as_slice() {
                        [(p, j)] if all.len() == 2 => Ok(Some(Act::Join(*p, *j))),
                        [] if all.len() == 1 => Ok(Some(Act::Join(at.para, i))),
                        _ => Err(EngineError::zone_unsupported()),
                    }
                }
            }
        }
        EditCmd::HideOnFirst { section, which, on, para } => {
            let now = first_hidden(core, *section, *which);
            if now == FirstHidden::Fixed || first_page(core, *section).is_none() {
                return Err(EngineError::zone_unsupported());
            }
            if (now == FirstHidden::On) == *on {
                return Ok(None);
            }
            let mut all = hides(core, *section);
            let count = all.len();
            match all.pop().and_then(|h| h.value(core, *section).map(|v| (h, v))) {
                Some((at, mut value)) => {
                    *flag(&mut value, *which) = *on;
                    let remove = hides_nothing(&value) && count == 1 && at.path.is_empty();
                    Ok(Some(Act::Flag { at, value, remove }))
                }
                None => Ok(Some(Act::Hide(para.ok_or_else(|| EngineError::part_locked(*section, 0))?))),
            }
        }
        _ => Err(EngineError::bad_position()),
    }
}

/// 할 일을 하고 결과 커서를 준다.
fn run(core: &mut DocumentCore, journal: &mut EditJournal, cmd: &EditCmd, act: Act) -> Result<TextPos, EngineError> {
    let bad = EngineError::bad_position;
    let start = edit::start_pos(cmd);
    let s = start.section;
    // 컨트롤 순번이 밀리므로 그 문단이 품은 칸 목록 지도를 버린다. 통째로 열린 문단이라 저장은 이 지도를 읽지 않는다.
    act.paras(start.para).iter().for_each(|p| journal.forget_cell_lists(s, *p));
    match act {
        Act::Make(slot) => {
            let EditCmd::MakeZone { which, .. } = cmd else { return Err(bad()) };
            let c = blank(core, s as usize, *which, slot.apply);
            let i = put_leading(para_mut(core, s, slot.para)?, c);
            let at = head(s, slot.para, i);
            // 같은 이름의 것이 앞에 있으면 rhwp의 머리말 함수가 그것을 고친다.
            if !zone_edit::is_first(core, &at) {
                return Err(EngineError::zone_unsupported());
            }
            zone_edit::insert(core, &at, "")?;
            Ok(at)
        }
        Act::Drop => {
            let (_, i, _) = pointed(core, &start)?;
            close_slot(para_mut(core, s, start.para)?, i);
            Ok(TextPos { offset: 0, cell: vec![], ..start })
        }
        Act::Split => {
            let (c, i, _) = pointed(core, &start)?;
            let (mut even, id) = (c.clone(), next_id(core));
            rename(&mut even, HeaderFooterApply::Even, Some(id));
            let p = para_mut(core, s, start.para)?;
            rename(&mut p.controls[i], HeaderFooterApply::Odd, None);
            let raw = slot_of(p, i) + SLOT;
            open_slot(p, i + 1, raw, even);
            Ok(head(s, start.para, i))
        }
        Act::Join(para, other) => {
            let (_, mut i, _) = pointed(core, &start)?;
            rename(&mut para_mut(core, s, start.para)?.controls[i], HeaderFooterApply::Both, None);
            if (para, other) != (start.para, i) {
                close_slot(para_mut(core, s, para)?, other);
                if para == start.para && other < i {
                    i -= 1;
                }
            }
            Ok(head(s, start.para, i))
        }
        Act::Hide(para) => {
            let EditCmd::HideOnFirst { which, .. } = cmd else { return Err(bad()) };
            let mut h = PageHide::default();
            *flag(&mut h, *which) = true;
            put_leading(para_mut(core, s, para)?, Control::PageHide(h));
            Ok(start)
        }
        Act::Flag { at, value, remove } => {
            let p = at.owner(core, s).ok_or_else(bad)?;
            if remove {
                close_slot(p, at.control);
            } else {
                p.controls[at.control] = Control::PageHide(value);
            }
            Ok(start)
        }
    }
}

pub(super) fn para_mut(core: &mut DocumentCore, s: u32, p: u32) -> Result<&mut Paragraph, EngineError> {
    let section = core.document_mut().sections.get_mut(s as usize);
    section.and_then(|x| x.paragraphs.get_mut(p as usize)).ok_or_else(EngineError::bad_position)
}

/// 명령을 실행한다. 할 일이 없었으면 `None`. 놓을 곳은 엔진이 채워 보낸다(다시 하기는 기록에 남은 것을 쓴다). 실패하면 사본으로
/// 되돌리고 그 오류로 답한다.
pub(crate) fn exec(core: &mut DocumentCore, journal: &mut EditJournal, cmd: &EditCmd) -> Result<Option<Applied>, EngineError> {
    let Some(act) = plan(core, cmd)? else { return Ok(None) };
    let s = edit::start_pos(cmd).section;
    let (caret, undo) = with_snapshot(core, journal, s, |core, journal| {
        edit::touch(core, journal, s)?;
        let caret = run(core, journal, cmd, act)?;
        // 뒤 구역은 이 구역의 머리말을 이어받는다.
        page_number::refresh(core, s as usize)?;
        Ok(caret)
    })?;
    Ok(Some(Applied { forward: cmd.clone(), undo, caret }))
}

impl DocEngine {
    /// 그 최상위 문단이 통째로 열려 있나.
    pub(super) fn whole_open(&self, base: &PreserveBase, section: u32, para: u32) -> bool {
        #[cfg(feature = "testkit")]
        if self.skip_locks {
            return true;
        }
        !self.pos_locked(base, &TextPos { section, para, offset: 0, cell: vec![] }, Need::Whole)
    }

    /// 새 컨트롤을 놓을 문단(쪽 번호와 같은 길). 지금 줄이 저장본에도 그대로 남을 문단을 먼저 고른다. 그렇지 않은 문단은 다시 열 때
    /// 줄을 새로 재는데, 머리말이 끼면 재는 규칙이 달라진다. 그런 문단뿐이면 거기에 놓아 보고 `saves_the_same_look`이 가린다.
    fn free_para(&self, base: &PreserveBase, section: u32) -> Result<Option<u32>, EngineError> {
        let paras = self.core.document().sections.get(section as usize).map_or(&[][..], |s| &s.paragraphs);
        let open = |p: u32| self.whole_open(base, section, p);
        let kept = page_number::place(&self.core, section, |p| paras.get(p as usize).is_some_and(keeps_lines) && open(p))?;
        if kept.is_some() {
            return Ok(kept);
        }
        page_number::place(&self.core, section, open)
    }

    /// hwp에서 지우면 안에 든 그림의 묶음도 사라져 뒤 묶음 번호가 당겨진다. 그 번호를 쓰는 잠긴 문단이 있으면 `PART_LOCKED`.
    fn check_bins(&self, base: &PreserveBase, act: &Act, at: &TextPos) -> Result<(), EngineError> {
        #[cfg(feature = "testkit")]
        if self.skip_locks {
            return Ok(());
        }
        let here = pointed(&self.core, at).map(|(_, i, _)| (at.para, i));
        let gone = match act {
            Act::Drop => here?,
            Act::Join(para, other) if here? != (*para, *other) => (*para, *other),
            _ => return Ok(()),
        };
        let paras = &self.core.document().sections[at.section as usize].paragraphs;
        self.check_dropped(base, &paras[gone.0 as usize].controls[gone.1])
    }

    /// 놓을 곳을 정한 명령. 이미 있는 쪽에 만들라면 `BAD_ARGS`, 놓을 곳이 없으면 `PART_LOCKED`.
    fn resolve(&self, base: &PreserveBase, cmd: &EditCmd) -> Result<EditCmd, EngineError> {
        let mut out = cmd.clone();
        match &mut out {
            EditCmd::MakeZone { page, which, spot } => {
                let section = pages::section_of(&self.page_info(*page)?)?;
                if self.margin_there(*page, section, *which)? {
                    return Err(EngineError::new(ErrorCode::BadArgs, "이미 머리말·꼬리말이 있는 쪽"));
                }
                let para = self.free_para(base, section)?.ok_or_else(|| EngineError::part_locked(section, 0))?;
                // 다른 홀짝 쪽에만 있으면 이 쪽의 것만 만든다. 양쪽으로 만들면 그쪽 것을 가린다.
                let odd = self.is_odd(*page);
                let apply = match self.margin_under(*page, section, !odd, *which) {
                    Some(_) if odd => ApplyPages::Odd,
                    Some(_) => ApplyPages::Even,
                    None => ApplyPages::Both,
                };
                *spot = Some(ZoneSlot { section, para, apply });
            }
            EditCmd::HideOnFirst { section, para, .. } => *para = self.free_para(base, *section)?,
            _ => {}
        }
        Ok(out)
    }

    /// `page`쪽 본문의 첫 자리.
    fn page_start(&self, page: u32) -> TextPos {
        #[derive(Deserialize)]
        struct At {
            sec: u32,
            para: u32,
        }
        let page = page.min(self.core.page_count().saturating_sub(1));
        let at = self.core.get_position_of_page_native(page as usize).ok().and_then(|j| serde_json::from_str::<At>(&j).ok());
        at.map_or_else(|| section_start(0), |a| TextPos { section: a.sec, para: a.para, offset: 0, cell: vec![] })
    }

    /// 머리말·꼬리말 만들기·지우기·홀짝·첫 쪽 감추기 하나(`apply`가 혼자 온 것을 넘긴다). 잠김 검사 → 실행 → 조판 → 정말 그렇게
    /// 되었는지 확인 → 기록. 어디서든 막히면 문서·기록·수정 번호가 그대로다.
    pub(super) fn arrange(&mut self, cmd: &EditCmd, base: &PreserveBase, now_ms: u64) -> Result<EditResult, EngineError> {
        let view = self.zone_page;
        // 감추기는 글 자리가 없다: 머리말·꼬리말을 보던 중이면 그것의 처음, 아니면 보던 자리를 지킨다.
        let watched = |e: &Self| match cmd {
            EditCmd::HideOnFirst { which, .. } => view.and_then(|p| e.margin_start(p, *which)),
            _ => None,
        };
        let caret_before = match cmd {
            EditCmd::MakeZone { page, .. } => self.page_start(*page),
            _ => watched(self).unwrap_or_else(|| edit::start_pos(cmd)),
        };
        let keep_caret = matches!(cmd, EditCmd::HideOnFirst { .. }) && watched(self).is_none();
        let cmd = self.resolve(base, cmd)?;
        let start = edit::start_pos(&cmd);
        let section = start.section;
        let Some(act) = plan(&self.core, &cmd)? else {
            return Ok(EditResult { keep_caret, ..self.edit_result(caret_before) });
        };
        let paras = act.paras(start.para);
        if let Some(p) = paras.iter().find(|p| !self.whole_open(base, section, **p)) {
            let o = self.orig_para(section, *p).ok().flatten().unwrap_or(*p);
            return Err(EngineError::part_locked(section, o));
        }
        // 시험은 받은 파일에 줄 배치가 없던 표가 든 문단에서만 견줌의 답을 바꿔치기한다.
        let made = |p: &u32| page_number::has_made_lines(&self.core, section, *p);
        let risky = cfg!(feature = "testkit") && self.format != DocFormat::Hwpx && paras.iter().any(made);
        self.check_bins(base, &act, &start)?;
        self.injected_failure(0)?;

        let before = Before::from(self.journal.snapshot(&[section]));
        let was = Controls::of(&self.core, section);
        self.begin_batch()?;
        let done = exec(&mut self.core, &mut self.journal, &cmd);
        // 만든 것에는 견주는 동안만 글을 넣어 둔다(`zone_trial`).
        let sample = match (&done, &cmd) {
            (Ok(Some(d)), EditCmd::MakeZone { .. }) => Some(
                ParasSave::of(&self.core, &d.caret)
                    .and_then(|blank| zone_edit::insert(&mut self.core, &d.caret, zone_trial::SAMPLE).map(|()| blank)),
            ),
            _ => None,
        };
        if let Err(e) = self.end_batch() {
            eprintln!("빛글: 배치 끝내기 실패: {}", e.detail);
        }
        let Some(mut done) = done? else {
            return Ok(EditResult { keep_caret, ..self.edit_result(caret_before) });
        };
        let checked = if !self.took_effect(&cmd, &done.caret) {
            Err(EngineError::zone_unsupported())
        } else if self.answer_for_test(risky).unwrap_or_else(|| self.saves_the_same_look(section)) {
            sample.map_or(Ok(()), |blank| blank?.put(&mut self.core))
        } else {
            Err(EngineError::part_locked(section, paras[0]))
        };
        if let Err(e) = checked {
            if !self.roll_back(std::slice::from_ref(&done), &before) {
                // 문서가 어떤 상태인지 모른다. 화면이 다시 그리도록 수정 번호를 올린다(`apply`와 같다).
                self.after_change();
            }
            return Err(e);
        }
        match &cmd {
            EditCmd::DropZone { .. } => {
                if let Some(p) = view {
                    done.caret = self.page_start(p);
                }
            }
            // 보던 쪽에 걸린 쪽의 것. 짝수용은 홀수용 바로 뒤에 놓았다.
            EditCmd::SplitOddEven { on: true, .. } if view.is_some_and(|p| !self.is_odd(p)) => {
                done.caret.cell.iter_mut().for_each(|s| s.control += 1);
            }
            EditCmd::HideOnFirst { .. } => done.caret = watched(self).unwrap_or(done.caret),
            _ => {}
        }
        #[cfg(feature = "testkit")]
        {
            self.last_applied = vec![done.view()];
        }
        let caret = done.caret.clone();
        let after = self.journal.snapshot(&[section]);
        self.history.record(&mut self.core, Group { items: vec![done], before, after, caret_before, last_ms: now_ms, held: false, next: None, chosen: None, carry: None, starts: Vec::new() });
        self.after_change();
        self.pictures.retain(self.history.picture_names());
        if let EditCmd::MakeZone { page, .. } = cmd {
            self.zone_page = Some(page);
        }
        let shifts = was.shifts(&self.core);
        Ok(EditResult { keep_caret, shifts, ..self.edit_result(caret) })
    }

    /// 시험이 바꿔치기한 견줌의 답(한 번만).
    fn answer_for_test(&mut self, _risky: bool) -> Option<bool> {
        #[cfg(feature = "testkit")]
        if _risky {
            return self.other_pages.take().map(|r| r.unwrap_or(false));
        }
        None
    }

    /// 조판한 뒤 정말 그렇게 되었는가: 만든 것이 그 쪽에 보이고, 첫 쪽의 감추기가 바란 값이다. `made`는 만든 것의 처음 자리.
    fn took_effect(&self, cmd: &EditCmd, made: &TextPos) -> bool {
        match cmd {
            EditCmd::MakeZone { page, which, .. } => {
                let page = (*page).min(self.core.page_count().saturating_sub(1));
                let made = made.cell.first().map(|s| (made.section, made.para, s.control));
                made.is_some() && self.margin_shown(page, *which) == made
            }
            EditCmd::HideOnFirst { section, which, on, .. } => {
                first_hidden(&self.core, *section, *which) == if *on { FirstHidden::On } else { FirstHidden::Off }
            }
            _ => true,
        }
    }

    /// `doc_zone`의 답에 만들기와 정리하기를 더한다. `host`는 글 자리로 가리킬 수 있는 것이 붙은 본문 문단, `hides`는 이 쪽에서
    /// 감추는가.
    pub(super) fn tell_arrange(&mut self, out: &mut ZoneInfo, host: Option<u32>, hides: bool) {
        let (s, which) = (out.section, out.which);
        out.odd_even = applies(&self.core, s, which).iter().any(|a| *a != HeaderFooterApply::Both);
        out.first_hidden = first_hidden(&self.core, s, which);
        if !self.editability.editable || (out.exists && host.is_none()) || (!out.exists && hides) {
            return;
        }
        let Ok(base) = self.ensure_base() else {
            out.locked = true;
            return;
        };
        let free = matches!(self.free_para(&base, s), Ok(Some(_)));
        if !out.exists {
            out.can_make = free;
            return;
        }
        let hide = self::hides(&self.core, s).pop().map_or(free, |h| self.whole_open(&base, s, h.para as u32));
        out.can_arrange = hide && host.is_some_and(|p| self.whole_open(&base, s, p));
    }
}
