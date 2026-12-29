//! 글이 아닌 문단 값 지키기: 되돌리기가 되살릴 것([`Look`])과, 문단을 나누고 합쳐도 지킬 빈칸 표기([`keeping_space_marks`]).
//!
//! rhwp의 글 명령은 글과 글자 모양 구간을 옮기지만, 문단을 나누거나 합치거나 글을 다시 넣을 때 아래의 것들을 잃는다. 그러면
//! 고치지 않은 글자의 저장 꼴이 바뀌거나, 되돌린 문서가 받은 문서와 달라진다.

use rhwp::model::control::Control;
use rhwp::model::paragraph::{CharShapeRef, MarkpenMark, Paragraph, RangeTag};
use rhwp::DocumentCore;

use super::edit::{has_fields, is_split_movable, rhwp_err};
use super::error::EngineError;
use super::{cell, erase, format, left_marks, slot, zone, zone_edit};
use crate::protocol::TextPos;

/// 고치기 전 문단에서 글을 다시 넣거나 나누는 것만으로는 돌아오지 않는 값. 되살린 문단의 글자 자리가 그때와 같으면
/// 그대로 되돌려 놓는다([`put_looks`]).
/// - 글자 모양 구간: 빈 줄에는 글이 없어 앞 문단의 모양을 물려받고(글자 크기를 줄인 빈 줄이 커진다), 뒤 문단 앞에는
///   길이 없는 구간이 하나 남는다.
/// - 형광펜·영역 표지: 나누는 자리에 걸친 것을 rhwp가 버린다. 탭의 채움 정보: 다시 넣은 탭에는 없다.
/// - 빈칸 표기([`SPACE_MARKS`]): 다시 넣은 특수 빈칸은 보통 글자로 적힌다.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Look {
    /// 그 그릇(본문·칸) 안의 문단 번호.
    para: u32,
    /// 글자 자리.
    offsets: Vec<u32>,
    runs: Vec<(u32, u32)>,
    /// 영역 표지(시작, 끝, 꼬리표).
    tags: Vec<(u32, u32, u32)>,
    pens: Vec<MarkpenMark>,
    tabs: Vec<[u16; 7]>,
    /// 빈칸 표기: 표시 비트, 보통 글자인 고정폭 빈칸의 자리, 제어 문자인 묶음 빈칸의 자리.
    blanks: (u32, Vec<usize>, Option<Vec<usize>>),
    /// 다시 합치는 것만으로는 돌아오지 않는 문단이면 그 문단째([`look_to_split`]).
    whole: Option<Whole>,
}

/// 나누기 전 문단의 사본.
#[derive(Clone)]
struct Whole(Box<Paragraph>);

impl std::fmt::Debug for Whole {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Whole")
    }
}

impl PartialEq for Whole {
    fn eq(&self, o: &Self) -> bool {
        // rhwp `Paragraph`는 `PartialEq`가 없다. 시험 보기에만 쓰이므로 `Debug` 글로 견준다(`zone_edit::ParasSave`와 같다).
        format!("{:?}", self.0) == format!("{:?}", o.0)
    }
}

/// 문단 표시 비트 가운데 글자를 어떤 꼴로 저장할지 정하는 것: 24는 숨은 하이픈(U+00AD), 30은 묶음 빈칸(U+00A0), 31은 고정폭
/// 빈칸(U+2007)을 한/글의 제어 문자로 쓴다. 없으면 보통 글자로 쓴다. rhwp는 문단을 나누거나 합칠 때 표시 비트를 다시 세면서
/// 24와 31을 빠뜨린다. 그대로 두면 Enter를 친 것만으로 그 문단의 고정폭 빈칸이 다른 글자로 저장된다([`keeping_space_marks`]).
const HYPHEN_MARK: u32 = 1 << 0x18;
const FIGURE_MARK: u32 = 1 << 0x1F;
const SPACE_MARKS: u32 = HYPHEN_MARK | 1 << 0x1E | FIGURE_MARK;

/// 문단의 글자 모양 구간(시작 자리, 글자 모양 id) 그대로. rhwp는 나눌 때 새 문단 처음에 구간을 하나 두고, 다시 합쳐도
/// 앞 구간과 같은 모양의 그 구간을 남긴다. 그러면 Enter를 되돌린 저장본이 받은 바이트와 달라지므로 나누기 전 값을 되살린다.
fn char_runs(p: &Paragraph) -> Vec<(u32, u32)> {
    p.char_shapes.iter().map(|r| (r.start_pos, r.char_shape_id)).collect()
}

fn refs(runs: &[(u32, u32)]) -> Vec<CharShapeRef> {
    runs.iter().map(|&(start_pos, char_shape_id)| CharShapeRef { start_pos, char_shape_id }).collect()
}

/// 나눈 것을 다시 합친 문단 `at`을 나누기 전으로 되돌려 놓는다. 글자 모양 구간은 글자 자리와 상관없이 되살린다.
pub(crate) fn put_joined(core: &mut DocumentCore, at: &TextPos, look: &Look) -> Result<(), EngineError> {
    if let Some(Whole(p)) = &look.whole {
        let i = at.cell.last().map_or(at.para, |step| step.para) as usize;
        let (head, rest) = container_mut(core, at)?.split_at_mut_checked(i + 1).ok_or_else(EngineError::bad_position)?;
        let live = &mut head[i];
        // 합칠 때 rhwp가 잰 줄에 맞춰 뒤 문단을 밀어 두었다. 받은 줄로 바꾸면 그 차이만큼 다시 민다.
        let measured = format::seg_end(live);
        let mut fresh = [Paragraph::clone(p)];
        zone_edit::keep_tables(vec![std::mem::take(live)], &mut fresh);
        [*live] = fresh;
        format::shift_following(rest, measured, format::seg_end(live));
        if !at.cell.is_empty() && !zone_edit::is_in(core, at) {
            // 칸을 고친 표시는 합치기가 남겼다. 여기서 구역을 다시 조판하면 지워져 글자처럼 놓인 표가 줄어들지 않는다(`left_marks`).
            return Ok(());
        }
        return core.refresh_section_native(at.section as usize).map_err(rhwp_err("되돌리기: 구역 다시 맞추기"));
    }
    paragraph_mut(core, at)?.char_shapes = refs(&look.runs);
    put_looks(core, at, std::slice::from_ref(look))
}

/// `at` 문단(본문·칸·머리말·꼬리말·각주).
pub(crate) fn paragraph_mut<'a>(core: &'a mut DocumentCore, at: &TextPos) -> Result<&'a mut Paragraph, EngineError> {
    let para = at.cell.last().map_or(at.para, |step| step.para);
    container_mut(core, at)?.get_mut(para as usize).ok_or_else(EngineError::bad_position)
}

/// `at`이 든 그릇의 문단들([`container`]의 고칠 수 있는 꼴).
pub(super) fn container_mut<'a>(core: &'a mut DocumentCore, at: &TextPos) -> Result<&'a mut Vec<Paragraph>, EngineError> {
    let bad = EngineError::bad_position;
    if zone_edit::is_in(core, at) {
        return zone_edit::paras_mut(core, at);
    }
    let mut paras = &mut core.document_mut().sections.get_mut(at.section as usize).ok_or_else(bad)?.paragraphs;
    let mut para = at.para;
    for step in &at.cell {
        let host = paras.get_mut(para as usize).ok_or_else(bad)?;
        let Some(Control::Table(t)) = host.controls.get_mut(step.control as usize) else { return Err(bad()) };
        paras = &mut t.cells.get_mut(step.cell as usize).ok_or_else(bad)?.paragraphs;
        para = step.para;
    }
    Ok(paras)
}

/// 이어진 문단들(첫 문단의 번호 `first`)의 [`Look`].
pub(crate) fn looks_of(paras: &[Paragraph], first: u32) -> Vec<Look> {
    (first..).zip(paras).map(|(para, p)| look_of(p, para)).collect()
}

/// `para`번 문단 하나의 [`Look`].
fn look_of(p: &Paragraph, para: u32) -> Look {
    Look {
        para,
        offsets: p.char_offsets.clone(),
        runs: char_runs(p),
        tags: tags_of(p),
        pens: p.markpen_marks.clone(),
        tabs: p.tab_extended.clone(),
        blanks: (p.control_mask & SPACE_MARKS, p.literal_figure_spaces.clone(), p.nb_space_control_indices.clone()),
        whole: None,
    }
}

/// `offset`에서 나누기 전 문단의 [`Look`]. 필드 안에서 나누면 rhwp는 필드의 끝을 나눈 자리에 두고, 다시 합쳐도 원래 자리로 돌려놓지
/// 않는다(되돌린 링크가 짧아지고 저장본이 받은 바이트와 달라진다). 커서 뒤의 책갈피 따위도 다시 합치면 자리나 차례가 달라진다
/// ([`left_marks::strays`]). 그런 문단과, 끝의 빈 누름틀을 두고 나누는 문단, 나누는 자리에 글 없는 필드가 있는 문단은 통째로 잡아 둔다.
pub(crate) fn look_to_split(p: &Paragraph, para: u32, offset: u32) -> Look {
    let inside = p.field_ranges.iter().any(|f| f.start_char_idx < offset as usize && (offset as usize) < f.end_char_idx);
    let bare = p.field_ranges.iter().any(|f| (f.start_char_idx, f.end_char_idx) == (offset as usize, offset as usize));
    let hold = inside || bare || left_marks::strays(p, offset) || slot::ends_empty(p, offset);
    Look { whole: hold.then(|| Whole(Box::new(p.clone()))), ..look_of(p, para) }
}

/// 글을 넣을 문단(`at`, 본문·칸)이 넣은 글을 지우는 것만으로는 돌아오지 않으면 그 문단의 [`Look`]. 머리말·꼬리말·각주는 문단째 되살리므로 보지
/// 않는다.
/// - 너비가 적힌 오른쪽 탭(종류 2)이 있으면. rhwp는 글을 넣은 문단에서 그 너비를 지우고(다음에 탭 자리로 다시 잰다) 되돌려 놓지 않는다.
/// - 문단 끝의 누름틀에 넣으면. 문단 끝까지 지우면 rhwp는 한자리에 모인 글자 모양 구간 가운데 앞의 것만 남긴다(`seam::settle_shapes`).
pub(crate) fn look_to_type(core: &DocumentCore, at: &TextPos) -> Option<Look> {
    if zone_edit::is_in(core, at) {
        return None;
    }
    let para = at.cell.last().map_or(at.para, |step| step.para);
    let p = container(core, at).ok()?.get(para as usize)?;
    let tabbed = p.tab_extended.iter().any(|t| t[2] >> 8 == 2 && t[..2] != [0, 0]);
    (tabbed || slot::ends(p, at.offset)).then(|| look_of(p, para))
}

fn tags_of(p: &Paragraph) -> Vec<(u32, u32, u32)> {
    p.range_tags.iter().map(|t| (t.start, t.end, t.tag)).collect()
}

/// 되살린 문단들(`near`와 같은 그릇)에 `looks`를 되돌려 놓고, 바뀐 문단만 줄을 다시 잰다.
pub(crate) fn put_looks(core: &mut DocumentCore, near: &TextPos, looks: &[Look]) -> Result<(), EngineError> {
    let mut stale: Vec<u32> = Vec::new();
    for look in looks {
        let p = paragraph_mut(core, &sibling(near, look.para))?;
        if p.char_offsets != look.offsets {
            continue;
        }
        let (marks, figures, bound) = &look.blanks;
        p.control_mask = (p.control_mask & !SPACE_MARKS) | marks;
        p.literal_figure_spaces.clone_from(figures);
        p.nb_space_control_indices.clone_from(bound);
        if char_runs(p) != look.runs || tags_of(p) != look.tags || p.markpen_marks != look.pens || p.tab_extended != look.tabs {
            p.char_shapes = refs(&look.runs);
            p.range_tags = look.tags.iter().map(|&(start, end, tag)| RangeTag { start, end, tag }).collect();
            p.markpen_marks.clone_from(&look.pens);
            p.tab_extended.clone_from(&look.tabs);
            stale.push(look.para);
        }
    }
    let (sec, para) = (near.section as usize, near.para as usize);
    if near.cell.is_empty() {
        // 0글자를 지우면 줄만 다시 잰다. `reflow_body_paragraph_range_native`는 줄을 비우고 재어 줄 자리가 0이 되고, 뒤 문단과 잇지도 않는다.
        // 그러면 다음 고침이 그 0을 고치기 전의 끝으로 알고 뒤 문단들을 민다.
        // 개체 곁의 문단들은 하나를 재면 rhwp가 문서를 베껴 가며 모두 함께 잰다. 그 문단들은 다시 재지 않는다.
        let mut together = 0..0;
        for q in stale.into_iter().map(|q| q as usize) {
            if !together.contains(&q) {
                core.delete_text_native(sec, q, 0, 0).map_err(rhwp_err("되돌리기: 줄 다시 재기"))?;
                together = q..erase::laid_with(&core.document().sections[sec].paragraphs, q);
            }
        }
        return Ok(());
    }
    for q in stale {
        // 지금 문단 모양을 다시 입히면 그 칸 문단의 줄을 다시 잰다.
        let pos = sibling(near, q);
        let shape = paragraph_mut(core, &pos)?.para_shape_id;
        core.set_cell_para_shape_id_by_path(sec, para, &cell::path_of(&pos), shape).map_err(rhwp_err("되돌리기: 칸 줄 다시 재기"))?;
    }
    Ok(())
}

/// 같은 그릇의 `para`번 문단의 처음.
pub(super) fn sibling(near: &TextPos, para: u32) -> TextPos {
    let mut pos = TextPos { offset: 0, ..near.clone() };
    match pos.cell.last_mut() {
        Some(step) => step.para = para,
        None => pos.para = para,
    }
    pos
}

/// 글과 [`Look`]만으로는 되살릴 수 없는 문단인가: 컨트롤, 다른 문단에서 시작한 필드의 끝, 제목 차례 표시는 글 사이에 자리를 차지한다.
pub(crate) fn needs_fragment(p: &Paragraph) -> bool {
    !p.controls.is_empty() || !p.orphan_field_ends.is_empty() || !p.title_marks.is_empty()
}

/// 앞 문단과 합쳤다가 다시 나누면 이 문단의 것이 모두 돌아오는가. rhwp는 나눌 때 표·그림·각주 따위만 뒤 문단으로 옮기고, 머리말·
/// 책갈피·쪽 번호 자리 같은 것과 필드의 끝은 앞 문단에 남긴다.
pub(crate) fn splits_back(p: &Paragraph) -> bool {
    p.controls.iter().all(is_split_movable) && !has_fields(p) && p.title_marks.is_empty()
}

/// 이 문단들을 하나로 합치거나 나눈 뒤에도 지킬 빈칸 표기. 숨은 하이픈은 문단마다 한 꼴뿐이라, 합치는 문단들이 서로 다르면
/// 보통 글자로 둔다(제어 문자로 바꾸면 한/글이 글로 읽지 않는다). 고정폭 빈칸은 보통 글자인 자리를 rhwp가 따로 적어 둔다.
fn space_marks(paras: &[Paragraph]) -> u32 {
    let figure = paras.iter().fold(0, |m, p| m | p.control_mask) & FIGURE_MARK;
    let mut hyphens = paras.iter().filter(|p| p.text.contains('\u{AD}')).peekable();
    let hyphen = hyphens.peek().is_some() && hyphens.all(|p| p.control_mask & HYPHEN_MARK != 0);
    figure | if hyphen { HYPHEN_MARK } else { 0 }
}

/// 표 칸에서 `from`부터의 글을 지운다. 지울 글에 줄 나눔이 있으면 그 뒤 줄들의 경계를 먼저 잊는다. rhwp는 칸에서 고친 글자가 든 줄부터만
/// 줄을 다시 재는데, 줄 나눔을 지운 자리는 다음 줄의 머리여서 앞줄이 그대로 남고 이어져야 할 글이 두 줄로 선다. 지우지 못하면 줄을 되돌린다.
pub(crate) fn past_line_breaks<T, E>(core: &mut DocumentCore, from: &TextPos, to: &TextPos, run: impl FnOnce(&mut DocumentCore) -> Result<T, E>) -> Result<T, E> {
    let leaf = |p: &TextPos| p.cell.last().map_or(p.para, |s| s.para) as usize;
    let end = if leaf(from) == leaf(to) { to.offset as usize } else { usize::MAX };
    fn para<'a>(core: &'a mut DocumentCore, at: &TextPos, leaf: usize) -> Option<&'a mut Paragraph> {
        container_mut(core, at).ok()?.get_mut(leaf)
    }
    let old = para(core, from, leaf(from)).and_then(|p| {
        let at = p.text.chars().take(end).enumerate().skip(from.offset as usize).find(|(_, c)| *c == '\n')?.0;
        let at = *p.char_offsets.get(at)?;
        let old = p.line_segs.clone();
        p.line_segs.retain(|l| l.text_start <= at);
        (p.line_segs.len() < old.len()).then_some(old)
    });
    let done = run(core);
    if let (Err(_), Some(old), Some(p)) = (&done, old, para(core, from, leaf(from))) {
        p.line_segs = old;
    }
    done
}

/// 문단을 나누거나 합치는 명령 앞뒤로 빈칸 표기를 지킨다. `span`은 명령 앞 `near`의 그릇에서 명령이 닿는 문단들이다.
pub(crate) fn keeping_space_marks<T>(
    core: &mut DocumentCore,
    near: &TextPos,
    span: (u32, u32),
    run: impl FnOnce(&mut DocumentCore) -> Result<T, EngineError>,
) -> Result<T, EngineError> {
    let (first, last) = (span.0 as usize, span.1 as usize);
    let paras = container(core, near)?;
    let (count, marks) = (paras.len(), paras.get(first..=last).map_or(0, space_marks));
    let done = run(core)?;
    if marks != 0 {
        let paras = container_mut(core, near)?;
        // 나눈 만큼 늘고 합친 만큼 준다.
        let end = (last + 1 + paras.len()).saturating_sub(count).min(paras.len());
        for p in paras.get_mut(first..end).unwrap_or_default() {
            for (mark, c) in [(HYPHEN_MARK, '\u{AD}'), (FIGURE_MARK, '\u{2007}')] {
                if marks & mark != 0 && p.text.contains(c) {
                    p.control_mask |= mark;
                }
            }
        }
    }
    Ok(done)
}

/// `at`이 든 그릇(본문·칸·머리말·꼬리말·각주)의 문단들.
pub(super) fn container<'a>(core: &'a DocumentCore, at: &TextPos) -> Result<&'a [Paragraph], EngineError> {
    if at.cell.is_empty() {
        let section = core.document().sections.get(at.section as usize).ok_or_else(EngineError::bad_position)?;
        return Ok(&section.paragraphs);
    }
    if zone_edit::is_in(core, at) { zone::paragraphs(core, at) } else { cell::cell_paragraphs(core, at) }
}
