//! 스타일 적용과 번호·글머리표·수준(M3d T3, 계획서 "모양 모형 — 번호·글머리표").
//!
//! - `ApplyStyle`은 문서에 있는 **문단** 스타일만 받는다. 글자 스타일(`style_type == 1`, rhwp가 문단 전체에 입혀
//!   한컴과 다르다), 없는 id, 255를 넘는 id(`para.style_id`가 u8)는 `STYLE_NOT_FOUND`다.
//! - 본문은 `apply_style_native`(여러 문단이면 `engine/format.rs` `Window`의 작은 창 안에서), 칸 길 1단계는
//!   `apply_cell_style_native`다. 2단계 이상은 rhwp 길이 없어
//!   건너뛰고 잠김과 같이 `skipped`에 센다(`skips`, engine/mod.rs `exec_format`).
//! - 번호·글머리표는 새 모양을 만들지 않고 문서에 있는 것을 문단 모양 키(`headType`·`numberingId`·`paraLevel`)로
//!   가리킨다. `numberingId`는 `doc_info.bullets`·`numberings`의 **1부터 센 순번**이다(0 = 없음, rhwp 그리기도
//!   `numbering_id - 1`로 찾는다. `tests/format_style.rs` `head_path_probe`가 확인한다).
//! - 같은 값이면 rhwp를 부르지 않는다(`style_same`, `head_json`이 None). 불러 놓고 견주면 rhwp가 줄 배치를
//!   다시 재고 구역 원본 바이트(`raw_stream`)를 비워, 기록에 없는 문단의 저장 바이트가 달라질 수 있다.

use rhwp::model::paragraph::Paragraph;
use rhwp::model::style::{HeadType, ParaShapeMods};
use rhwp::DocumentCore;
use serde_json::{json, Map, Value};

use super::band::slide;
use super::edit::rhwp_err;
use super::error::EngineError;
use super::format::{self, seg_end, shift_following, Frame, Target};
use super::{brush, swap, zone_edit};
use crate::protocol::{ErrorCode, HeadSet, StyleItem, TextPos};

/// 문서의 문단 스타일 목록(id 차례). 글자 스타일과 id가 255를 넘는 스타일은 넣지 않는다(T4 `doc_catalog`가 쓴다).
pub fn para_styles(core: &DocumentCore) -> Vec<StyleItem> {
    core.document()
        .doc_info
        .styles
        .iter()
        .enumerate()
        .filter(|(i, s)| *i <= usize::from(u8::MAX) && s.style_type == 0)
        .map(|(i, s)| StyleItem { id: i as u32, name: s.local_name.clone() })
        .collect()
}

/// 첫 글머리표 모양 id(1부터). 없으면 None(T4 `doc_catalog`가 쓴다).
pub fn first_bullet(core: &DocumentCore) -> Option<u16> {
    (!core.document().doc_info.bullets.is_empty()).then_some(1)
}

/// 첫 번호 모양 id(1부터). 없으면 None.
pub fn first_numbering(core: &DocumentCore) -> Option<u16> {
    (!core.document().doc_info.numberings.is_empty()).then_some(1)
}

/// 스타일 id가 이 문서의 문단 스타일인가. 아니면 `STYLE_NOT_FOUND`.
pub(crate) fn check_style(core: &DocumentCore, style: u32) -> Result<(), EngineError> {
    let ok = style <= u32::from(u8::MAX)
        && core.document().doc_info.styles.get(style as usize).is_some_and(|s| s.style_type == 0);
    if ok {
        Ok(())
    } else {
        Err(EngineError::new(ErrorCode::StyleNotFound, format!("문단 스타일이 아님: {style}")))
    }
}

/// 머리 값이 이 문서에 있는가. 글머리표·번호 모양이 하나도 없으면 `NO_BULLET`·`NO_NUMBERING`,
/// 있는데 id가 범위 밖(0 포함)이면 `BAD_ARGS`.
pub(crate) fn check_head(core: &DocumentCore, head: HeadSet) -> Result<(), EngineError> {
    let info = &core.document().doc_info;
    let (id, count, none) = match head {
        HeadSet::Bullet(id) => (id, info.bullets.len(), ErrorCode::NoBullet),
        HeadSet::Number(id) => (id, info.numberings.len(), ErrorCode::NoNumbering),
        HeadSet::Off | HeadSet::Level(_) => return Ok(()),
    };
    if count == 0 {
        return Err(EngineError::new(none, "머리 모양이 없는 문서"));
    }
    if id == 0 || usize::from(id) > count {
        return Err(EngineError::new(ErrorCode::BadArgs, format!("머리 모양 id 범위 밖: {id}")));
    }
    Ok(())
}

/// 문단이 이미 그 스타일인가(그러면 rhwp를 부르지 않는다).
pub(crate) fn style_same(p: &Paragraph, style: u32) -> bool {
    u32::from(p.style_id) == style
}

/// 이 문단에 머리를 입히려면 더할 rhwp 문단 모양 키. 이미 그 값이면 빈 Map이다.
/// - `Off`: 머리가 있으면 `headType: None`.
/// - `Bullet(id)`·`Number(id)`: 종류와 id가 다르면 `headType`·`numberingId`.
/// - `Level(n)`: 머리가 있는 문단만, 수준이 다르면 `paraLevel`(머리 없는 문단은 건너뛰되 `skipped`에 세지 않는다).
pub(crate) fn head_json(core: &DocumentCore, p: &Paragraph, head: HeadSet) -> Map<String, Value> {
    let ps = core.document().doc_info.para_shapes.get(usize::from(p.para_shape_id));
    let (kind, id, level) = ps.map_or((HeadType::None, 0, 0), |s| (s.head_type, s.numbering_id, s.para_level));
    let mut m = Map::new();
    let mut set = |want: HeadType, name: &str, nid: u16| {
        if kind != want || id != nid {
            m.insert("headType".into(), json!(name));
            m.insert("numberingId".into(), json!(nid));
        }
    };
    match head {
        HeadSet::Off => {
            if kind != HeadType::None {
                m.insert("headType".into(), json!("None"));
            }
        }
        HeadSet::Bullet(nid) => set(HeadType::Bullet, "Bullet", nid),
        HeadSet::Number(nid) => set(HeadType::Number, "Number", nid),
        HeadSet::Level(n) => {
            if kind != HeadType::None && level != n {
                m.insert("paraLevel".into(), json!(n));
            }
        }
    }
    m
}

/// 스타일 명령이 이 문단을 건너뛰는가(칸 길 2단계 이상: rhwp에 스타일 길이 없다).
pub(crate) fn skips(pos: &TextPos) -> bool {
    pos.cell.len() > 1
}

/// 문단 하나에 스타일을 입힌다. 본문은 `apply_style_native`(그 구역을 바로 다시 짠다: 여러 문단이면 부르는 쪽이
/// 구역을 창으로 줄여 둔다, `engine/format.rs` `Window`), 칸 1단계는
/// `apply_cell_style_native`(배치 안에서 미룬다). 2단계 이상은 오지 않는다(`skips`).
pub(crate) fn apply_style(core: &mut DocumentCore, t: &Target, style: u32) -> Result<(), EngineError> {
    let (sec, parent, s) = (t.pos.section as usize, t.pos.para as usize, style as usize);
    if let Some(own) = outlined(core, t) {
        brush::para_mut(core, &t.pos)?.para_shape_id = own;
    }
    match t.pos.cell.as_slice() {
        [] => core.apply_style_native(sec, parent, s),
        [c] => core.apply_cell_style_native(sec, parent, c.control as usize, c.cell as usize, c.para as usize, s),
        _ => return Err(EngineError::bad_position()),
    }
    .map_err(|e| EngineError::edit_failed(format!("스타일 입히기: {e}")))?;
    // 문단 모양을 손댄 제목은 rhwp가 그 모양을 남긴다. 개요 번호까지 남기지는 않는다.
    if left_outline(core, t) {
        let json = json!({ "headType": "None", "paraLevel": 0 }).to_string();
        let (path, bad) = (zone_edit::path_of(&t.pos), |e| EngineError::edit_failed(format!("스타일 입히기: 개요 떼기: {e}")));
        if path.is_empty() { core.apply_para_format_native(sec, parent, &json) } else { core.apply_para_format_in_cell_by_path(sec, parent, &path, &json) }.map_err(bad)?;
    }
    Ok(())
}

/// 스타일이나 머리를 입힌 문단 `now`에 번호가 새로 붙었거나 다른 번호가 되었는가. `was`는 입히기 전의 (문단 모양, 스타일)이다. rhwp는 이런 문단의
/// 줄을 잰 **뒤에** 번호를 정하므로, 잰 줄에 번호의 너비가 들어 있지 않다([`refold`], [`refold_cells`]).
pub(super) fn renumbered(core: &DocumentCore, was: (u16, u8), now: &Paragraph) -> bool {
    let head = |id: u16| core.document().doc_info.para_shapes.get(usize::from(id)).map(|s| (s.head_type, s.para_level, s.numbering_id));
    let now_head = head(now.para_shape_id);
    let numbered = matches!(now_head, Some((HeadType::Number | HeadType::Outline, ..)));
    numbered && !now.line_segs.is_empty() && (now.style_id != was.1 || now_head != head(was.0))
}

/// 번호가 정해진 본문 문단들(`paras`, 차례대로)의 줄을 번호의 너비를 빼고 다시 접는다. 첫 줄의 자리는 그대로고 뒤 문단은 높이가 바뀐 만큼 민다.
/// 문단이 많아도 구역은 두 번만 다시 짠다.
pub(super) fn refold(core: &mut DocumentCore, section: u32, paras: &[usize]) -> Result<(), EngineError> {
    let (Some(first), Some(last)) = (paras.first().copied(), paras.last().copied()) else { return Ok(()) };
    let s = section as usize;
    let failed = || rhwp_err("모양 입히기: 번호 너비로 다시 접기");
    let live = core.document().sections.get(s).and_then(|x| x.paragraphs.get(first..=last)).ok_or_else(EngineError::bad_position)?;
    let was: Vec<(Frame, Option<i32>, Option<i32>)> = live.iter().map(|p| (Frame::of(p), p.line_segs.first().map(|l| l.vertical_pos), seg_end(p))).collect();
    core.reflow_body_paragraph_range_native(s, first..last + 1).map_err(failed())?;
    let list = &mut core.document_mut().sections[s].paragraphs;
    // 뒤에서부터: 뒤 문단들이 새 높이로 이어져 있어야 한꺼번에 밀린다.
    for (k, (frame, top, end)) in was.into_iter().enumerate().rev().map(|(k, w)| (first + k, w)) {
        let (head, rest) = list.split_at_mut(k + 1);
        let p = &mut head[k];
        if paras.binary_search(&k).is_err() {
            frame.put(p);
        } else if let Some(top) = top {
            slide(p, top);
            // 쪽을 넘기던 문단은 끝이 처음보다 위다. 뒤 문단은 이미 새 쪽의 자리다.
            shift_following(rest, end.filter(|end| *end >= top), seg_end(p));
        }
    }
    core.refresh_section_native(s).map_err(failed())
}

/// 번호가 붙은 칸 문단들(한 구역)의 줄을 번호의 너비를 빼고 다시 접는다. 칸의 번호는 구역을 다시 짤 때 정해진다.
pub(super) fn refold_cells(core: &mut DocumentCore, paras: &[TextPos]) -> Result<(), EngineError> {
    let Some(first) = paras.first() else { return Ok(()) };
    core.refresh_section_native(first.section as usize).map_err(rhwp_err("모양 입히기: 칸의 번호 정하기"))?;
    paras.iter().try_for_each(|at| swap::reflow(core, at))
}

/// 개요가 아닌 스타일의 문단에 개요 머리가 남았는가.
fn left_outline(core: &DocumentCore, t: &Target) -> bool {
    let info = &core.document().doc_info;
    let head = |id: u16| info.para_shapes.get(usize::from(id)).is_some_and(|s| s.head_type == HeadType::Outline);
    let Ok(p) = format::paragraph(core, &t.pos) else { return false };
    let Some(style) = info.styles.get(usize::from(p.style_id)) else { return false };
    let named = [&style.local_name, &style.english_name].iter().any(|n| n.starts_with("개요 ") || n.starts_with("Outline "));
    head(p.para_shape_id) && !named && !head(style.para_shape_id)
}

/// 지금 문단 모양이 스타일의 것에 개요 머리만 붙인 것이면 그 스타일의 모양 번호.
///
/// rhwp는 "개요 N" 스타일을 입힐 때 스타일의 모양을 그대로 쓰지 않고 개요 머리를 붙인 새 모양을 쓴다. 그런 문단에 다른 스타일을 입히면 사람이
/// 문단 모양을 바꾼 것으로 보고 그 모양을 남긴다. 그러면 제목을 바탕글로 되돌려도 개요 번호가 붙어 있다.
fn outlined(core: &DocumentCore, t: &Target) -> Option<u16> {
    let p = format::paragraph(core, &t.pos).ok()?;
    let info = &core.document().doc_info;
    let own = info.styles.get(usize::from(p.style_id))?.para_shape_id;
    let (now, base) = (info.para_shapes.get(usize::from(p.para_shape_id))?, info.para_shapes.get(usize::from(own))?);
    let mods = ParaShapeMods { head_type: Some(HeadType::Outline), para_level: Some(now.para_level), numbering_id: Some(0), ..ParaShapeMods::default() };
    (own != p.para_shape_id && now.head_type == HeadType::Outline && mods.apply_to(base) == *now).then_some(own)
}

/// 본문 문단 모양·스타일 명령이 구역을 작은 창으로 줄여 rhwp를 부르는가(`engine/format.rs` `Window`). 늘 참이다.
/// 시험은 `set_format_window_for_test`로 이 스레드에서만 끌 수 있다(창 없이 문단마다 구역 그대로 부른 결과와
/// 견주려고, `tests/format_batch.rs`).
pub(crate) fn format_window_enabled() -> bool {
    #[cfg(feature = "testkit")]
    if let Some(v) = FORMAT_WINDOW_FOR_TEST.with(std::cell::Cell::get) {
        return v;
    }
    true
}

#[cfg(feature = "testkit")]
thread_local! {
    static FORMAT_WINDOW_FOR_TEST: std::cell::Cell<Option<bool>> = const { std::cell::Cell::new(None) };
}

/// 시험용: 이 스레드의 `format_window_enabled()` 값을 바꿔 끼운다(None이면 늘 참).
#[cfg(feature = "testkit")]
#[doc(hidden)]
pub fn set_format_window_for_test(v: Option<bool>) {
    FORMAT_WINDOW_FOR_TEST.with(|c| c.set(v));
}
