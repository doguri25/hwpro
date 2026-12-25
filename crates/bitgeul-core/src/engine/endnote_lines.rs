//! 본문 문단에 바로 달린 미주의 줄 배치(docs/dev/M5-글자리-넓히기.md 18절).
//!
//! rhwp의 각주 글 함수는 미주도 고치지만, 미주는 문서 끝의 본문 단 안에 그려지는데도 각주처럼 다룬다. 그래서 세 가지를 여기서 거든다.
//! - 폭: 줄을 용지의 적힌 너비(가로로 놓은 용지도 짧은 변)에서 여백을 뺀 폭으로 접는다. 고치는 동안만 용지를 바꾸어 미주가 놓이는
//!   단의 폭(`columns`)으로 접게 한다.
//! - 뒤 문단: 고친 문단이 길어지거나 짧아져도 같은 미주의 뒤 문단은 옛 세로 자리에 둔다. 달라진 만큼 민다.
//! - 번호: 첫 문단은 번호를 글 앞에 붙여 그리는데 접을 때는 그 폭을 세지 않는다. 번호를 글로 넣은 사본을 접어 그 줄을 옮겨 적는다.

use rhwp::model::control::{AutoNumber, AutoNumberType, Control};
use rhwp::model::document::Section;
use rhwp::model::footnote::Endnote;
use rhwp::model::page::ColumnDef;
use rhwp::model::paragraph::{ColumnBreakType, Paragraph};
use rhwp::renderer::page_layout::PageLayoutInfo;
use rhwp::renderer::{format_number, NumberFormat};
use rhwp::DocumentCore;

use super::error::EngineError;
use super::zone_edit::{note_insert, paras_mut};
use super::zone;
use crate::protocol::{TextPos, HU_PER_PX};

/// 첫 문단의 글 맨 앞에 놓인 번호 필드. rhwp가 모르는 번호 모양이면 필드가 없는 것과 같다(`note_marker::leading`).
fn field(p: &Paragraph) -> Option<&AutoNumber> {
    p.controls.iter().zip(p.control_text_positions()).find_map(|(c, at)| match c {
        Control::AutoNumber(a) if at == 0 && a.number_type == AutoNumberType::Endnote && matches!(a.format, 0..=16 | 0x80 | 0x81) => Some(a),
        _ => None,
    })
}

/// 첫 문단에 번호를 붙여 그릴 때 rhwp가 지우는 앞 글자 수: 번호 필드의 자리표, 필드가 없으면 앞 빈칸들.
pub(super) fn lead(first: &Paragraph) -> usize {
    match field(first) {
        Some(_) => usize::from(first.text.starts_with(' ')),
        None => first.text.chars().take_while(|c| matches!(c, ' ' | '\u{a0}' | '\u{2007}')).count(),
    }
}

/// 첫 문단 앞에 붙여 그리는 번호의 글(rhwp의 `endnote_marker_prefix`).
fn number(n: &Endnote, first: &Paragraph) -> String {
    let some = |c: char| Some(c).filter(|c| *c != '\0');
    let letter = |c: u16| char::from_u32(u32::from(c)).and_then(some);
    let count = |format: u8, own: char| match format {
        // 쓰는 이가 정한 글자를 번호만큼 되풀이한다.
        0x81 => some(own).map_or_else(String::new, |c| c.to_string().repeat(n.number.into())),
        _ => format_number(n.number, NumberFormat::from_hwp_format(format)),
    };
    let (before, count, after, gap) = match field(first) {
        Some(a) => (some(a.prefix_char), count(a.format, a.user_symbol), some(a.suffix_char), None),
        None => {
            let after = letter(n.after_decoration_letter).unwrap_or(')');
            (letter(n.before_decoration_letter), count(n.number_shape as u8, '\0'), Some(after), Some(' '))
        }
    };
    before.into_iter().chain(count.chars()).chain(after).chain(gap).collect()
}

/// `at`이 든 미주.
pub(super) fn note_at<'a>(core: &'a DocumentCore, at: &TextPos) -> Option<&'a Endnote> {
    let host = core.document().sections.get(at.section as usize)?.paragraphs.get(at.para as usize)?;
    match host.controls.get(at.cell.first()?.control as usize)? {
        Control::Endnote(n) => Some(n),
        _ => None,
    }
}

/// 번호를 글로 넣은 첫 문단과 그 번호의 글자 수. 화면의 런은 이 문단의 글이다.
pub(super) fn drawn(n: &Endnote) -> Option<(Paragraph, usize)> {
    let mut p = n.paragraphs.first()?.clone();
    let (number, lead, shape) = (number(n, &p), lead(&p), p.char_shape_id_at(0));
    let len = number.chars().count();
    p.delete_text_at(0, lead);
    p.insert_text_at(0, &number);
    if let Some(id) = shape {
        p.apply_char_shape_range(0, len, id);
    }
    Some((p, len))
}

/// 문단의 아래 끝(HWPUNIT, 줄 간격까지). 줄이 없으면 None.
fn bottom(p: &Paragraph) -> Option<i32> {
    p.line_segs.last().map(|l| l.vertical_pos.saturating_add(l.line_height).saturating_add(l.line_spacing))
}

fn top(p: &Paragraph) -> Option<i32> {
    p.line_segs.first().map(|l| l.vertical_pos)
}

fn slide(p: &mut Paragraph, by: i32) {
    p.line_segs.iter_mut().for_each(|l| l.vertical_pos = l.vertical_pos.saturating_add(by));
}

/// 문단들을 `by`만큼 민다. 세로 자리가 되감기는 곳(받은 문서에서 단이나 쪽이 바뀐 곳)에서 멈춘다.
fn push(paras: &mut [Paragraph], by: i32) {
    let mut last = i32::MIN;
    for l in paras.iter_mut().flat_map(|p| &mut p.line_segs) {
        if l.vertical_pos < last {
            return;
        }
        last = l.vertical_pos;
        l.vertical_pos = l.vertical_pos.saturating_add(by);
    }
}

/// `at`의 미주에서 문단 `para`의 자리(글자 0).
fn spot(at: &TextPos, para: usize) -> TextPos {
    let mut pos = TextPos { offset: 0, ..at.clone() };
    if let Some(s) = pos.cell.last_mut() {
        s.para = para as u32;
    }
    pos
}

/// 문단 `para`의 줄을 다시 접는다(글은 그대로).
fn fold(core: &mut DocumentCore, at: &TextPos, para: usize) -> Result<(), EngineError> {
    if para > 0 {
        return note_insert(core, &spot(at, para), "");
    }
    let (shown, len) = note_at(core, at).and_then(drawn).ok_or_else(EngineError::bad_position)?;
    let mut kept = std::mem::replace(&mut paras_mut(core, at)?[0], shown);
    let done = note_insert(core, &spot(at, 0), "");
    let shown = &mut paras_mut(core, at)?[0];
    // 번호가 차지한 만큼 줄의 시작을 당긴다.
    let own = kept.char_offsets.get(lead(&kept));
    let by = shown.char_offsets.get(len).zip(own).map_or(0, |(there, here)| there.saturating_sub(*here));
    kept.line_segs = std::mem::take(&mut shown.line_segs);
    kept.line_segs.iter_mut().skip(1).for_each(|l| l.text_start = l.text_start.saturating_sub(by));
    kept.stored_text_partition_dirty = shown.stored_text_partition_dirty;
    *shown = kept;
    done
}

/// 줄 없이 받은 문단 `para`의 줄을 재어 이웃 문단에 맞는 세로 자리에 둔다: 뒤 문단 바로 위, 뒤에 줄이 없으면 앞 문단 바로 아래.
fn measure(core: &mut DocumentCore, at: &TextPos, para: usize) -> Result<(), EngineError> {
    fold(core, at, para)?;
    let paras = paras_mut(core, at)?;
    let own = (top(&paras[para]), bottom(&paras[para]));
    let below = paras.get(para + 1).and_then(top).zip(own.1).map(|(to, own)| to.saturating_sub(own));
    let above = || para.checked_sub(1).and_then(|i| bottom(&paras[i])).zip(own.0).map(|(to, own)| to.saturating_sub(own));
    let by = below.or_else(above).unwrap_or(0);
    slide(&mut paras[para], by);
    Ok(())
}

/// 구역의 글이 끝나는 곳의 단마다의 폭(px). 미주는 그 단들에 이어 그려진다.
///
/// 마지막 쪽의 정보(`get_page_info_native`)는 그 쪽이 시작할 때의 단이라 쪽 가운데에서 단이 바뀐 문서에서 틀린다. 그래서 rhwp가 쪽을 나눌
/// 때처럼 단 정의를 차례로 따라간다(`typeset/section/entry.rs`): 구역의 첫 정의에서 시작해 다단·쪽·구역 나누기에 놓인 정의로 바뀌고, 단
/// 나누기에 놓인 것은 단의 수나 종류가 다를 때만 바뀐다. 그린 단과 같은지는 `endnote_gate`의 `endnote_columns`가 표본에서 본다.
pub(super) fn columns(section: &Section) -> Vec<f64> {
    let mut now: Option<&ColumnDef> = None;
    for p in &section.paragraphs {
        let Some(def) = p.controls.iter().find_map(|c| if let Control::ColumnDef(d) = c { Some(d) } else { None }) else { continue };
        let turns = |now: &ColumnDef| match p.column_type {
            ColumnBreakType::None => false,
            ColumnBreakType::Column => (def.column_count.max(1), def.column_type) != (now.column_count.max(1), now.column_type),
            ColumnBreakType::MultiColumn | ColumnBreakType::Page | ColumnBreakType::Section => true,
        };
        if now.is_none_or(turns) {
            now = Some(def);
        }
    }
    let layout = PageLayoutInfo::from_page_def_default(&section.section_def.page_def, now.unwrap_or(&ColumnDef::default()));
    layout.column_areas.iter().map(|c| c.width).collect()
}

/// `f`가 접는 줄의 폭을 미주가 놓이는 단의 폭으로 바꾼 채로 `f`를 한다. 배치(`begin_batch`) 안에서만 부른다: 그 사이 쪽을 나누면 안 된다.
fn in_column<T>(core: &mut DocumentCore, at: &TextPos, f: impl FnOnce(&mut DocumentCore) -> Result<T, EngineError>) -> Result<T, EngineError> {
    let s = at.section as usize;
    let section = core.document_mut().sections.get_mut(s).ok_or_else(EngineError::bad_position)?;
    let width = columns(section).into_iter().fold(f64::INFINITY, f64::min);
    if !(width.is_finite() && width > 0.0) {
        return Err(EngineError::edit_failed("미주: 단 너비를 읽지 못함"));
    }
    // rhwp는 이 셋으로만 폭을 센다(`reflow_footnote_paragraph`).
    let page = &mut section.section_def.page_def;
    let was = (page.width, page.margin_right);
    (page.width, page.margin_right) = (page.margin_left.saturating_add((width * f64::from(HU_PER_PX)).round() as u32), 0);
    let out = f(core);
    let page = &mut core.document_mut().sections[s].section_def.page_def;
    (page.width, page.margin_right) = was;
    out
}

/// 미주의 문단 `touched`(차례대로)를 고치는 `f`를 하고 줄을 맞춘다.
pub(super) fn keeping<T>(
    core: &mut DocumentCore,
    at: &TextPos,
    touched: &[usize],
    f: impl FnOnce(&mut DocumentCore) -> Result<T, EngineError>,
) -> Result<T, EngineError> {
    let (Some(&first), Some(&last)) = (touched.first(), touched.last()) else { return f(core) };
    in_column(core, at, |core| {
        // 뒤 문단과 겹쳐 줄을 비워 둔 첫 문단은 비운 채로 둔다(`part_endnotes`): 글자마다 겹치고 다시 놓이지 않게 한다.
        let bare = first == 0 && zone::paragraphs(core, at)?.first().is_some_and(|p| p.line_segs.is_empty());
        for i in first..=last {
            if zone::paragraphs(core, at)?.get(i).is_some_and(|p| p.line_segs.is_empty()) {
                measure(core, at, i)?;
            }
        }
        let paras = zone::paragraphs(core, at)?;
        let (count, old) = (paras.len(), paras.get(last).and_then(bottom));
        let out = f(core)?;
        if first == 0 {
            fold(core, at, 0)?;
        }
        let paras = paras_mut(core, at)?;
        let last = (last + paras.len()).saturating_sub(count).min(paras.len() - 1);
        // 나눈 뒤 문단은 앞 문단의 아래에서 시작한다.
        for i in first + 1..=last {
            if let Some((to, own)) = bottom(&paras[i - 1]).zip(top(&paras[i])) {
                slide(&mut paras[i], to.saturating_sub(own));
            }
        }
        if let Some((now, old)) = bottom(&paras[last]).zip(old) {
            push(&mut paras[last + 1..], now.saturating_sub(old));
        }
        paras[0].stored_text_partition_dirty |= bare;
        Ok(out)
    })
}
