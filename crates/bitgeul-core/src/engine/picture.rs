//! 그림 명령 검사·실행·역연산·그려 보기·번호 밀림 검사(M3c T3, 계획서 "명령 실행"·"되돌리기"·"배치 표"·"잠금"·"그려 보기").
//!
//! - 그림 명령(`InsertPicture`·`SetPicture`·`DeletePicture`)은 요청에 혼자 온다(`DocEngine::apply`가 본다).
//! - 위치: 넣기는 글 자리(본문 또는 표 칸), 바꾸기·지우기는 `PicRef`(최상위 문단 + 칸 길 + 가장 안쪽 문단의 컨트롤
//!   순번)가 `Control::Picture`를 가리켜야 한다(아니면 `BAD_POSITION`). 도형 안 그림·글상자 안은 다루지 않는다.
//! - 편집 지도: 최상위 문단 수는 바뀌지 않으므로 구역 지도는 `touch`만 하고, 컨트롤 순번이 바뀔 수 있는 그 최상위
//!   문단의 칸 목록 지도는 버린다(`forget_cell_lists`, 계획 "M3a와 맞물림" 6). 되돌리기는 `JournalSnapshot`이 되살린다.
//! - 되돌리기: 셋 다 `PicRestore` — 그 최상위 문단 하나를 명령 **전에** 잡은 rhwp 조각과 뒤 문단들의 배치 표지
//!   (`LayoutMarks`)로 되살린다. 그림을 지우거나 변형만 맞바꿔 되돌리면 rhwp가 둘레 문단의 줄 배치를 다시 재어
//!   화면이 명령 전과 달라진다(T3b). 조각은 줄 배치까지 명령 전 그대로다.
//! - 단위: 크기·오프셋은 HWPUNIT, 쪽 좌표는 px@96dpi, 1px = 75HU(`HU_PER_PX`).

use rhwp::model::control::Control;
use rhwp::model::image::Picture;
use rhwp::model::paragraph::{Paragraph, SpaceMetric};
use rhwp::model::shape::{HorzRelTo, ShapeObject, TextWrap, VertRelTo};
use rhwp::DocumentCore;
use serde_json::{json, Map, Value};

use super::edit::{self, Applied, Undo};
use super::error::EngineError;
use super::format;
use super::journal::EditJournal;
use super::picture_store::PictureStore;
use super::DocEngine;
use crate::protocol::{CellStep, EditCmd, ErrorCode, PicRef, Placement, TextPos, HU_PER_PX, PICTURE_MIN_HU};

/// 그려 보기·자리 찾기에서 앵커 쪽부터 더 볼 쪽 수.
const SEARCH_PAGES: u32 = 3;

fn rhwp_err(what: &'static str) -> impl Fn(rhwp::HwpError) -> EngineError {
    move |e| EngineError::edit_failed(format!("{what}: {e}"))
}

/// 그림 명령인가.
pub(crate) fn is_picture_cmd(cmd: &EditCmd) -> bool {
    matches!(cmd, EditCmd::InsertPicture { .. } | EditCmd::SetPicture { .. } | EditCmd::DeletePicture { .. })
}

/// 명령이 가리키는 그림(바꾸기·지우기).
pub(crate) fn target_of(cmd: &EditCmd) -> Option<&PicRef> {
    match cmd {
        EditCmd::SetPicture { target, .. } | EditCmd::DeletePicture { target } => Some(target),
        _ => None,
    }
}

/// 크기 둘은 같이 오거나 같이 없어야 하고, 한 변이 `PICTURE_MIN_HU` 이상, `i32` 안이어야 한다.
fn size_ok(width: Option<u32>, height: Option<u32>) -> bool {
    let ok = |v: u32| (PICTURE_MIN_HU..=i32::MAX as u32).contains(&v);
    match (width, height) {
        (None, None) => true,
        (Some(w), Some(h)) => ok(w) && ok(h),
        _ => false,
    }
}

/// 문서를 보지 않는 검사(크기 규칙, `natural`과 크기를 함께 주지 않음). 틀리면 `BAD_POSITION`.
pub(crate) fn precheck(cmd: &EditCmd) -> Result<(), EngineError> {
    let ok = match cmd {
        EditCmd::InsertPicture { width, height, .. } => size_ok(*width, *height),
        EditCmd::SetPicture { width, height, natural, .. } => {
            size_ok(*width, *height) && !(*natural && width.is_some())
        }
        _ => true,
    };
    if ok {
        Ok(())
    } else {
        Err(EngineError::bad_position())
    }
}

/// 바꾸기·지우기가 할 일이 없는가(바꿀 것을 하나도 주지 않음).
pub(crate) fn is_noop(cmd: &EditCmd) -> bool {
    matches!(
        cmd,
        EditCmd::SetPicture { width: None, height: None, natural: false, dx: 0, dy: 0, placement: None, .. }
    )
}

/// `r`이 가리키는 그림의 가장 안쪽 문단(본문이면 최상위 문단, 칸이면 칸 길 끝의 칸 문단). 표 칸만 따라간다.
fn host_para<'a>(core: &'a DocumentCore, section: u32, para: u32, cell: &[CellStep]) -> Option<&'a Paragraph> {
    let mut p = core.document().sections.get(section as usize)?.paragraphs.get(para as usize)?;
    for s in cell {
        let Some(Control::Table(t)) = p.controls.get(s.control as usize) else { return None };
        p = t.cells.get(s.cell as usize)?.paragraphs.get(s.para as usize)?;
    }
    Some(p)
}

/// `r`이 가리키는 그림. 문단·칸·컨트롤이 없거나 `Control::Picture`가 아니면 `BAD_POSITION`.
pub(crate) fn resolve<'a>(core: &'a DocumentCore, r: &PicRef) -> Result<&'a Picture, EngineError> {
    let p = host_para(core, r.section, r.para, &r.cell).ok_or_else(EngineError::bad_position)?;
    match p.controls.get(r.control as usize) {
        Some(Control::Picture(pic)) => Ok(pic),
        _ => Err(EngineError::bad_position()),
    }
}

/// 그림 컨트롤의 글 자리(앵커). 컨트롤 글 자리를 모르면 글 끝.
pub(crate) fn anchor_of(core: &DocumentCore, r: &PicRef) -> TextPos {
    let offset = host_para(core, r.section, r.para, &r.cell)
        .and_then(|p| edit::positions_of(p).get(r.control as usize).copied())
        .unwrap_or(0) as u32;
    TextPos { section: r.section, para: r.para, offset, cell: r.cell.clone() }
}

/// 모형 그림의 배치. 글 뒤(`BehindText`)는 목록에 없는 배치라 `None`.
pub(crate) fn placement_of(p: &Picture) -> Option<Placement> {
    if p.common.treat_as_char {
        return Some(Placement::Inline);
    }
    match p.common.text_wrap {
        TextWrap::Square | TextWrap::Tight | TextWrap::Through | TextWrap::TopAndBottom => Some(Placement::Wrap),
        TextWrap::InFrontOfText => Some(Placement::Front),
        TextWrap::BehindText => None,
    }
}

/// 칸 길 JSON(`[{"controlIndex","cellIndex","cellParaIndex"}]`).
fn cell_path_json(r: &PicRef) -> String {
    let steps: Vec<Value> = r
        .cell
        .iter()
        .map(|s| json!({"controlIndex": s.control, "cellIndex": s.cell, "cellParaIndex": s.para}))
        .collect();
    Value::Array(steps).to_string()
}

fn path_of(cell: &[CellStep]) -> Vec<(usize, usize, usize)> {
    cell.iter().map(|s| (s.control as usize, s.cell as usize, s.para as usize)).collect()
}

/// 픽셀 크기를 HU로 바꾸고, `max`(HU)보다 넓으면 비율을 지켜 그 너비로 줄인다(키우지 않는다).
pub(crate) fn fit_size(width_px: u32, height_px: u32, max: Option<u32>) -> (u32, u32) {
    let clamp = |v: u64| v.clamp(1, i32::MAX as u64) as u32;
    let w = u64::from(width_px) * u64::from(HU_PER_PX);
    let h = u64::from(height_px) * u64::from(HU_PER_PX);
    match max.map(u64::from) {
        Some(m) if m > 0 && w > m => (clamp(m), clamp((h * m + w / 2) / w)),
        _ => (clamp(w), clamp(h)),
    }
}

/// 최상위 문단 `(section, para)`가 놓인 쪽의 길잡이(첫 쪽 후보, 끝 쪽 후보). 쪽마다 첫 문단(`get_position_of_page_native`)을
/// 이분 탐색한다. 못 읽으면 (0, 0).
fn page_range(core: &DocumentCore, section: u32, para: u32) -> (u32, u32) {
    let count = core.page_count();
    let start = |i: u32| -> Option<(u32, u32)> {
        let v: Value = serde_json::from_str(&core.get_position_of_page_native(i as usize).ok()?).ok()?;
        Some((u32::try_from(v.get("sec")?.as_u64()?).ok()?, u32::try_from(v.get("para")?.as_u64()?).ok()?))
    };
    let key = (section, para);
    // 첫 문단이 `key` 이하인 쪽 수(쪽 차례로 늘어난다).
    let (mut lo, mut hi) = (0u32, count);
    while lo < hi {
        let mid = lo + (hi - lo) / 2;
        match start(mid) {
            Some(s) if s <= key => lo = mid + 1,
            Some(_) => hi = mid,
            None => return (0, 0),
        }
    }
    let last = lo.saturating_sub(1);
    // 그 쪽이 이 문단으로 시작하면 문단이 앞 쪽에서 이어졌을 수 있다.
    let first = if last > 0 && start(last) == Some(key) { last - 1 } else { last };
    (first, last)
}

/// 쪽 `page` 정보의 단 너비 가운데 가장 좁은 것(HU). 못 읽으면 None.
fn column_width_hu(core: &DocumentCore, page: u32) -> Option<u32> {
    let v: Value = serde_json::from_str(&core.get_page_info_native(page).ok()?).ok()?;
    let min = v
        .get("columns")?
        .as_array()?
        .iter()
        .filter_map(|c| c.get("width")?.as_f64())
        .filter(|w| w.is_finite() && *w > 0.0)
        .fold(f64::INFINITY, f64::min);
    min.is_finite().then(|| (min * f64::from(HU_PER_PX)).round() as u32)
}

/// 칸 길 끝 칸의 글 너비(칸 너비 − 왼쪽·오른쪽 안 여백, HU). 못 찾으면 None.
fn cell_width_hu(core: &DocumentCore, at: &TextPos) -> Option<u32> {
    let mut p = core.document().sections.get(at.section as usize)?.paragraphs.get(at.para as usize)?;
    let mut width = None;
    for s in &at.cell {
        let Some(Control::Table(t)) = p.controls.get(s.control as usize) else { return None };
        let cell = t.cells.get(s.cell as usize)?;
        let pad = if cell.apply_inner_margin { &cell.padding } else { &t.padding };
        let inner = i64::from(cell.width) - i64::from(pad.left) - i64::from(pad.right);
        width = Some(inner.clamp(0, i64::from(u32::MAX)) as u32);
        p = cell.paragraphs.get(s.para as usize)?;
    }
    width
}

/// 기본 크기(계획 "명령 실행"): 원래 크기(픽셀 × 75), 놓일 자리 너비보다 넓으면 그 너비로 줄인다.
/// 본문은 그 문단이 놓인 쪽의 단 너비, 칸은 칸 너비 − 안 여백.
pub(crate) fn default_size(core: &DocumentCore, at: &TextPos, width_px: u32, height_px: u32) -> (u32, u32) {
    let max = if at.cell.is_empty() {
        let (first, _) = page_range(core, at.section, at.para);
        column_width_hu(core, first)
    } else {
        cell_width_hu(core, at)
    };
    fit_size(width_px, height_px, max)
}

/// 모형 그림의 원래 픽셀 크기. 묶음 바이트 머리를 읽고(PNG·JPEG·GIF·BMP 등 `image`가 읽는 것), 못 읽으면
/// 모형의 원래 크기(HU)를 75로 나눈다. 둘 다 없으면 None.
pub(crate) fn natural_px(core: &DocumentCore, pic: &Picture) -> Option<(u32, u32)> {
    let from_bytes = usize::from(pic.image_attr.bin_data_id)
        .checked_sub(1)
        .and_then(|i| core.document().bin_data_content.get(i))
        .and_then(|c| {
            let bytes = c.data.load();
            image::ImageReader::new(std::io::Cursor::new(bytes)).with_guessed_format().ok()?.into_dimensions().ok()
        })
        .filter(|(w, h)| *w > 0 && *h > 0);
    from_bytes.or_else(|| {
        let (w, h) = (pic.shape_attr.original_width / HU_PER_PX, pic.shape_attr.original_height / HU_PER_PX);
        (w > 0 && h > 0).then_some((w, h))
    })
}

/// 쪽 개체 목록에서 `r` 그림의 네모(쪽, x, y, w; px). 앵커 쪽 근처(`page_range`의 첫 쪽 − 0 .. 끝 쪽 + 3)를 본다.
pub(crate) fn find_rect(core: &DocumentCore, r: &PicRef) -> Option<(u32, [f64; 4])> {
    let (first, last) = page_range(core, r.section, r.para);
    let end = (last + SEARCH_PAGES).min(core.page_count().saturating_sub(1));
    (first..=end).find_map(|page| rect_on_page(core, page, r).map(|rect| (page, rect)))
}

/// 쪽 `page`의 개체 목록에서 `r` 그림의 네모.
fn rect_on_page(core: &DocumentCore, page: u32, r: &PicRef) -> Option<[f64; 4]> {
    let v: Value = serde_json::from_str(&core.get_page_control_layout_native(page).ok()?).ok()?;
    let num = |c: &Value, k: &str| c.get(k).and_then(Value::as_u64);
    v.get("controls")?.as_array()?.iter().find_map(|c| {
        if c.get("type")?.as_str()? != "image" || c.get("headerFooter").is_some() {
            return None;
        }
        if num(c, "secIdx")? != u64::from(r.section) || num(c, "controlIdx")? != u64::from(r.control) {
            return None;
        }
        let same = match c.get("cellPath").and_then(Value::as_array) {
            None => r.cell.is_empty() && num(c, "paraIdx")? == u64::from(r.para),
            Some(path) => {
                num(c, "parentParaIdx")? == u64::from(r.para)
                    && path.len() == r.cell.len()
                    && path.iter().zip(&r.cell).all(|(e, s)| {
                        num(e, "controlIndex") == Some(u64::from(s.control))
                            && num(e, "cellIndex") == Some(u64::from(s.cell))
                            && num(e, "cellParaIndex") == Some(u64::from(s.para))
                    })
            }
        };
        if !same {
            return None;
        }
        let f = |k: &str| c.get(k).and_then(Value::as_f64);
        Some([f("x")?, f("y")?, f("w")?, f("h")?])
    })
}

/// 뒤 문단들의 배치 표지(`layout_float_band`·`layout_object_projection`·`layout_space_metrics`). rhwp는 떠 있는 그림
/// 둘레(어울림 띠) 문단에 이 표지를 쓰는데, 조각 복원은 뒤 문단의 줄·좌표만 되살리고 이 표지는 두므로 화면이
/// 명령 전과 달라진다(T3b, hwpx 둘러싸기 넣기 되돌리기). 그래서 따로 잡아 두었다가 복원 직전에 되돌린다.
/// 기본값(거짓·거짓·빈 열)이 아닌 문단만 담는다.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct LayoutMarks {
    /// 조각으로 잡은 최상위 문단(이 뒤 문단들의 표지를 담는다).
    para: u32,
    /// 잡을 때 구역의 문단 수(복원 전제와 같은 수일 때만 되돌린다).
    count: usize,
    marks: Vec<ParaMarks>,
}

/// 문단 하나의 배치 표지: (문단 번호, 띠, 투영, 공백 측정).
type ParaMarks = (usize, bool, bool, Vec<(u32, SpaceMetric)>);

impl LayoutMarks {
    fn of(core: &DocumentCore, section: u32, para: u32) -> LayoutMarks {
        let ps = core.document().sections.get(section as usize).map_or(&[][..], |s| &s.paragraphs[..]);
        let marks = ps
            .iter()
            .enumerate()
            .skip(para as usize + 1)
            .filter(|(_, p)| p.layout_float_band || p.layout_object_projection || !p.layout_space_metrics.is_empty())
            .map(|(i, p)| (i, p.layout_float_band, p.layout_object_projection, p.layout_space_metrics.clone()))
            .collect();
        LayoutMarks { para, count: ps.len(), marks }
    }

    /// 잡은 문단 뒤 문단들의 표지를 잡을 때 값으로 되돌린다. 문단 수가 다르면 하지 않는다(복원이 거절된다).
    fn put(&self, core: &mut DocumentCore, section: u32) {
        let para = self.para;
        if core.document().sections.get(section as usize).map(|s| s.paragraphs.len()) != Some(self.count) {
            return;
        }
        let Some(sec) = core.document_mut().sections.get_mut(section as usize) else { return };
        let mut it = self.marks.iter().peekable();
        for (i, p) in sec.paragraphs.iter_mut().enumerate().skip(para as usize + 1) {
            match it.peek() {
                Some((k, band, proj, metrics)) if *k == i => {
                    p.layout_float_band = *band;
                    p.layout_object_projection = *proj;
                    p.layout_space_metrics = metrics.clone();
                    it.next();
                }
                _ => {
                    p.layout_float_band = false;
                    p.layout_object_projection = false;
                    p.layout_space_metrics.clear();
                }
            }
        }
    }
}

/// 그림 명령 전에 되돌리기를 잡는다: 최상위 문단 하나의 rhwp 조각과 뒤 문단들의 배치 표지.
fn capture(core: &mut DocumentCore, section: u32, para: u32) -> Result<(u32, LayoutMarks), EngineError> {
    let marks = LayoutMarks::of(core, section, para);
    let frag = core
        .capture_delete_range_native(section as usize, para as usize, para as usize)
        .map_err(rhwp_err("조각 잡기"))?;
    Ok((frag, marks))
}

/// `capture`로 잡은 것을 되살린다(표지 → 조각 순서: 조각 복원이 조판을 다시 한다). 성공하면 조각은 소비된다.
fn restore(core: &mut DocumentCore, section: u32, frag: u32, marks: &LayoutMarks) -> Result<(), EngineError> {
    marks.put(core, section);
    core.restore_delete_fragment_native(frag).map(drop).map_err(rhwp_err("되돌리기: 그림 명령 전 조각"))
}

/// rhwp 결과 JSON의 `controlIdx`.
fn control_idx(json: &str) -> Option<u32> {
    let v: Value = serde_json::from_str(json).ok()?;
    u32::try_from(v.get("controlIdx")?.as_u64()?).ok()
}

/// 구역 지도 `touch`와, 컨트롤 순번이 바뀔 수 있는 최상위 문단의 칸 목록 지도 버리기.
fn touch(core: &DocumentCore, journal: &mut EditJournal, section: u32, para: u32) -> Result<(), EngineError> {
    let count = core.get_paragraph_count_native(section as usize).map_err(rhwp_err("문단 수"))?;
    journal.touch(section, count as u32);
    journal.forget_cell_lists(section, para);
    Ok(())
}

/// 그림 속성 JSON 입히기(본문·칸).
fn set_props(core: &mut DocumentCore, r: &PicRef, props: &Value) -> Result<(), EngineError> {
    let json = props.to_string();
    if r.cell.is_empty() {
        core.set_picture_properties_native(r.section as usize, r.para as usize, r.control as usize, &json)
            .map(drop)
            .map_err(rhwp_err("그림 속성"))
    } else {
        core.set_cell_picture_properties_by_path_native(
            r.section as usize,
            r.para as usize,
            &cell_path_json(r),
            r.control as usize,
            &json,
        )
        .map(drop)
        .map_err(rhwp_err("칸 그림 속성"))
    }
}

/// 그림 지우기(본문·칸).
fn delete(core: &mut DocumentCore, r: &PicRef) -> Result<(), EngineError> {
    if r.cell.is_empty() {
        core.delete_picture_control_native(r.section as usize, r.para as usize, r.control as usize)
            .map(drop)
            .map_err(rhwp_err("그림 지우기"))
    } else {
        core.delete_cell_picture_control_by_path_native(
            r.section as usize,
            r.para as usize,
            &cell_path_json(r),
            r.control as usize,
        )
        .map(drop)
        .map_err(rhwp_err("칸 그림 지우기"))
    }
}

/// 본문 그림이면 그 최상위 문단의 저장 줄 끝(세로 자리 + 전진량, HWPUNIT). 칸 그림·줄 없는 문단은 `None`.
fn body_end(core: &DocumentCore, r: &PicRef) -> Option<i32> {
    if !r.cell.is_empty() {
        return None;
    }
    format::seg_end(core.document().sections.get(r.section as usize)?.paragraphs.get(r.para as usize)?)
}

/// 본문 그림을 지운 뒤 뒤 문단들의 줄 세로 자리를 그 문단의 줄 끝이 바뀐 만큼 민다.
///
/// rhwp `delete_picture_control_native`(object_ops/picture.rs:1465)는 그 문단의 줄만 다시 재고
/// (`reflow_paragraph_line_segs_after_control_delete`) 뒤 문단의 세로 자리(`recalculate_section_vpos`)는 다시 맞추지
/// 않는다. 넣기·크기 바꾸기(`set_picture_properties_native`)는 맞추므로, 글자처럼 놓인 그림을 넣고 지우면 뒤 문단이
/// 넣었을 때 자리에 남는다. 엔진 화면은 다시 조판해 문제가 없어 보이지만 저장 줄이 틀려, hwpx 보존 병합이 이 줄
/// 배치를 O 단위에 끼우면 다시 연 문서가 쪽이 늘었다(M3c 결함: `PageCount { preserved: 2, r1: 1 }`).
/// 미는 셈은 모양 명령 창(`format::carry_vpos`, rhwp `recalculate_section_vpos`의 이어 밀기)과 같다.
fn shift_after_delete(core: &mut DocumentCore, r: &PicRef, end_before: Option<i32>) -> Result<(), EngineError> {
    let (Some(before), Some(after)) = (end_before, body_end(core, r)) else { return Ok(()) };
    let delta = after.saturating_sub(before);
    if delta == 0 {
        return Ok(());
    }
    let Some(sec) = core.document_mut().sections.get_mut(r.section as usize) else { return Ok(()) };
    let Some(rest) = sec.paragraphs.get_mut(r.para as usize + 1..) else { return Ok(()) };
    format::carry_vpos(rest, after, Some(before), delta);
    core.refresh_section_native(r.section as usize).map_err(rhwp_err("그림 지우기: 구역 다시 맞추기"))
}

/// 배치 바꾸기 속성(계획 "배치 표"). `from`이 글자처럼이고 `to`가 떠 있는 배치면 지금 쪽 위 자리를 오프셋으로 준다
/// (본문: 쪽 기준, 쪽 개체 목록 네모 x·y px × 75. 칸: 기준은 그대로, 오프셋 0). 오프셋을 준 값을 돌려준다.
fn placement_props(
    core: &DocumentCore,
    r: &PicRef,
    from: Option<Placement>,
    to: Placement,
    props: &mut Map<String, Value>,
) -> Option<(i64, i64)> {
    match to {
        Placement::Inline => {
            props.insert("treatAsChar".into(), json!(true));
            return None;
        }
        Placement::Wrap => {
            props.insert("treatAsChar".into(), json!(false));
            props.insert("textWrap".into(), json!("Square"));
        }
        Placement::Front => {
            props.insert("treatAsChar".into(), json!(false));
            props.insert("textWrap".into(), json!("InFrontOfText"));
        }
    }
    if from != Some(Placement::Inline) {
        return None;
    }
    if !r.cell.is_empty() {
        props.insert("horzOffset".into(), json!(0));
        props.insert("vertOffset".into(), json!(0));
        return Some((0, 0));
    }
    let (_, [x, y, _, _]) = find_rect(core, r)?;
    let hu = |px: f64| (px * f64::from(HU_PER_PX)).round().max(0.0) as i64;
    let (x, y) = (hu(x), hu(y));
    props.insert("vertRelTo".into(), json!("Paper"));
    props.insert("horzRelTo".into(), json!("Paper"));
    props.insert("horzOffset".into(), json!(x));
    props.insert("vertOffset".into(), json!(y));
    Some((x, y))
}

/// 명령 하나를 실행한다(그림 명령은 여기, 나머지는 `edit::exec`). 되돌리기 기록의 다시 하기·다시 맞추기도 이 길을 쓴다.
pub(crate) fn exec_cmd(
    core: &mut DocumentCore,
    journal: &mut EditJournal,
    pics: &PictureStore,
    cmd: &EditCmd,
) -> Result<Applied, EngineError> {
    if !is_picture_cmd(cmd) {
        return edit::exec(core, journal, cmd);
    }
    match cmd {
        EditCmd::InsertPicture { at, name, width, height, placement } => {
            let entry = pics.get(name).ok_or_else(|| EngineError::new(ErrorCode::BadArgs, "그림 표에 없는 이름"))?;
            let (w, h) = match (width, height) {
                (Some(w), Some(h)) => (*w, *h),
                _ => default_size(core, at, entry.info.width_px, entry.info.height_px),
            };
            let (s, p, off) = (at.section as usize, at.para as usize, at.offset as usize);
            // 되돌리기는 넣기 전 문단 조각으로 한다(지우기로 되돌리면 rhwp가 아래 문단 줄 배치를 다시 재어 화면이 달라진다).
            let (frag, marks) = capture(core, at.section, at.para)?;
            if let Err(e) = touch(core, journal, at.section, at.para) {
                core.discard_delete_fragment_native(frag);
                return Err(e);
            }
            let (wpx, hpx) = (entry.info.width_px, entry.info.height_px);
            let inserted = if at.cell.is_empty() {
                core.insert_picture_native(s, p, off, &[], &entry.bytes, w, h, wpx, hpx, entry.ext, "", None, None)
            } else {
                core.insert_picture_in_cell_native(
                    s,
                    p,
                    off,
                    &path_of(&at.cell),
                    &entry.bytes,
                    w,
                    h,
                    wpx,
                    hpx,
                    entry.ext,
                    "",
                    None,
                    None,
                )
            }
            .map_err(rhwp_err("그림 넣기"))
            .and_then(|json| {
                control_idx(&json).ok_or_else(|| EngineError::edit_failed("그림 넣기: 컨트롤 번호 없음"))
            })
            .map(|control| PicRef { section: at.section, para: at.para, cell: at.cell.clone(), control })
            .and_then(|target| place_new(core, &target, *placement).map(|()| target));
            match inserted {
                Ok(target) => {
                    let undo = Undo::PicRestore { section: at.section, frag, marks, inserted: Some(target) };
                    Ok(Applied { forward: cmd.clone(), undo, caret: at.clone() })
                }
                Err(e) => {
                    // 넣기·배치 어디서 실패했든 넣기 전 문단으로 되살린다(조각은 소비된다).
                    if let Err(r) = restore(core, at.section, frag, &marks) {
                        eprintln!("빛글: 실패한 그림 넣기 되살리기 실패: {}", r.detail);
                    }
                    core.discard_delete_fragment_native(frag);
                    Err(e)
                }
            }
        }
        EditCmd::DeletePicture { target } => {
            resolve(core, target)?;
            let caret = anchor_of(core, target);
            let (frag, marks) = capture(core, target.section, target.para)?;
            let end_before = body_end(core, target);
            if let Err(e) = touch(core, journal, target.section, target.para)
                .and_then(|()| delete(core, target))
                .and_then(|()| shift_after_delete(core, target, end_before))
            {
                core.discard_delete_fragment_native(frag);
                return Err(e);
            }
            Ok(Applied { forward: cmd.clone(), undo: Undo::PicRestore { section: target.section, frag, marks, inserted: None }, caret })
        }
        EditCmd::SetPicture { target, .. } => exec_set(core, journal, cmd, target),
        _ => Err(EngineError::bad_position()),
    }
}

/// 새로 넣은 그림(본문: 쪽 기준 떠 있음, 칸: 단·문단 기준 떠 있음, 둘 다 `Square`)에 배치를 입힌다.
/// 본문의 떠 있는 배치는 먼저 글자처럼 두어 글 자리에 놓은 뒤 그 쪽 위 자리를 오프셋으로 떠 있게 바꾼다.
fn place_new(core: &mut DocumentCore, r: &PicRef, placement: Placement) -> Result<(), EngineError> {
    let mut props = Map::new();
    match (placement, r.cell.is_empty()) {
        (Placement::Inline, _) => {
            placement_props(core, r, Some(Placement::Wrap), Placement::Inline, &mut props);
        }
        (Placement::Wrap, false) => return Ok(()),
        (Placement::Front, false) => {
            placement_props(core, r, Some(Placement::Wrap), Placement::Front, &mut props);
        }
        (to, true) => {
            set_props(core, r, &json!({"treatAsChar": true}))?;
            placement_props(core, r, Some(Placement::Inline), to, &mut props);
        }
    }
    set_props(core, r, &Value::Object(props))
}

/// `SetPicture`: 바뀌는 것만 남긴 명령(`forward`)으로 고치고, 역연산을 잡은 뒤 속성 JSON 한 번으로 입힌다.
fn exec_set(
    core: &mut DocumentCore,
    journal: &mut EditJournal,
    cmd: &EditCmd,
    target: &PicRef,
) -> Result<Applied, EngineError> {
    let EditCmd::SetPicture { width, height, natural, dx, dy, placement, .. } = cmd else {
        return Err(EngineError::bad_position());
    };
    let pic = resolve(core, target)?;
    let caret = anchor_of(core, target);
    let current = placement_of(pic);
    let (cur_w, cur_h) = (pic.common.width, pic.common.height);
    let (cur_x, cur_y) = (pic.common.horizontal_offset as i32, pic.common.vertical_offset as i32);
    let paper = (pic.common.horz_rel_to == HorzRelTo::Paper, pic.common.vert_rel_to == VertRelTo::Paper);

    let size = if *natural {
        let (wpx, hpx) = natural_px(core, pic).ok_or_else(|| EngineError::edit_failed("그림 원래 크기를 모름"))?;
        Some(default_size(core, &caret, wpx, hpx))
    } else {
        width.zip(*height)
    }
    .filter(|s| *s != (cur_w, cur_h));
    let place = placement.filter(|p| Some(*p) != current);
    let floating = place.or(current) != Some(Placement::Inline);
    let (dx, dy) = if floating { (*dx, *dy) } else { (0, 0) };

    let forward = EditCmd::SetPicture {
        target: target.clone(),
        width: size.map(|s| s.0),
        height: size.map(|s| s.1),
        natural: false,
        dx,
        dy,
        placement: place,
    };
    if is_noop(&forward) {
        return Ok(Applied { forward, undo: Undo::Delete { from: caret.clone(), to: caret.clone() }, caret });
    }

    let mut props = Map::new();
    if let Some((w, h)) = size {
        props.insert("width".into(), json!(w));
        props.insert("height".into(), json!(h));
    }
    let placed = match place {
        Some(to) => placement_props(core, target, current, to, &mut props),
        None => None,
    };
    if (dx, dy) != (0, 0) {
        let (bx, by) = placed.unwrap_or((i64::from(cur_x), i64::from(cur_y)));
        let paper = if placed.is_some() { (true, true) } else { paper };
        let shift = |base: i64, d: i32, on_paper: bool| {
            let v = (base + i64::from(d)).clamp(i64::from(i32::MIN), i64::from(i32::MAX));
            if on_paper {
                v.max(0)
            } else {
                v
            }
        };
        props.insert("horzOffset".into(), json!(shift(bx, dx, paper.0)));
        props.insert("vertOffset".into(), json!(shift(by, dy, paper.1)));
    }

    // 배치·크기·자리 어느 것이든 조각으로 되돌린다. rhwp 변형 보관(swap)은 크기·오프셋만 되돌리고 둘레 문단의
    // 줄 배치는 다시 재므로 화면이 바꾸기 전과 달라진다(T3b 시험 `other_picture_commands_undo_restores_every_page_svg`).
    let (frag, marks) = capture(core, target.section, target.para)?;
    let undo = Undo::PicRestore { section: target.section, frag, marks, inserted: None };
    if let Err(e) =
        touch(core, journal, target.section, target.para).and_then(|()| set_props(core, target, &Value::Object(props)))
    {
        // 속성 입히기는 모형을 반쯤 바꾸지 않는다(JSON 해석 뒤 한 번에 입힌다). 잡은 것만 버린다.
        edit::discard_undo(core, &undo);
        return Err(e);
    }
    Ok(Applied { forward, undo, caret })
}

/// 그림 역연산 실행(`edit::exec_undo`가 넘긴다). 그 뒤 커서를 돌려준다.
pub(crate) fn exec_undo(core: &mut DocumentCore, journal: &mut EditJournal, u: &Undo) -> Result<TextPos, EngineError> {
    match u {
        Undo::PicRestore { section, frag, marks, inserted } => {
            let caret = match inserted {
                Some(target) => {
                    resolve(core, target)?;
                    anchor_of(core, target)
                }
                None => TextPos { section: *section, para: marks.para, offset: 0, cell: Vec::new() },
            };
            touch(core, journal, *section, marks.para)?;
            restore(core, *section, *frag, marks)?;
            Ok(caret)
        }
        _ => Err(EngineError::edit_failed("그림 역연산이 아님")),
    }
}

// ---- 번호 밀림(계획 "잠금" 3) ----

/// 묶음 번호 참조가 사는 곳.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum RefAt {
    /// 구역 `section`의 최상위 문단 `para`(본문·칸·머리말·각주·글상자·바탕쪽 등 그 문단 안 어디든).
    Para(u32, u32),
    /// DocInfo(테두리 채우기·그림 글머리표) 또는 구역 정의의 바탕쪽(문단 밖).
    Outside(u32),
}

/// 문서의 모든 묶음 번호 참조(rhwp `bin_data_prune.rs` `visit_bin_data_refs`와 같은 그릇 목록, 읽기만).
fn bin_refs(core: &DocumentCore) -> Vec<(u16, RefAt)> {
    use rhwp::model::shape::{DrawingObjAttr, OleShape};

    fn drawing(d: &DrawingObjAttr, f: &mut dyn FnMut(u16)) {
        if let Some(img) = &d.fill.image {
            f(img.bin_data_id);
        }
        if let Some(tb) = &d.text_box {
            paragraphs(&tb.paragraphs, f);
        }
        if let Some(c) = &d.caption {
            paragraphs(&c.paragraphs, f);
        }
    }
    fn ole(o: &OleShape, f: &mut dyn FnMut(u16)) {
        drawing(&o.drawing, f);
        if let Some(c) = &o.caption {
            paragraphs(&c.paragraphs, f);
        }
        if let Ok(id) = u16::try_from(o.bin_data_id) {
            f(id);
        }
        if let Some(fb) = &o.chart_switch_fallback {
            ole(fb, f);
        }
    }
    fn shape(s: &ShapeObject, f: &mut dyn FnMut(u16)) {
        match s {
            ShapeObject::Picture(p) => {
                f(p.image_attr.bin_data_id);
                if let Some(c) = &p.caption {
                    paragraphs(&c.paragraphs, f);
                }
            }
            ShapeObject::Group(g) => {
                for child in &g.children {
                    shape(child, f);
                }
                if let Some(c) = &g.caption {
                    paragraphs(&c.paragraphs, f);
                }
            }
            ShapeObject::Chart(c) => {
                drawing(&c.drawing, f);
                if let Some(cap) = &c.caption {
                    paragraphs(&cap.paragraphs, f);
                }
            }
            ShapeObject::Ole(o) => ole(o, f),
            _ => {
                if let Some(d) = s.drawing() {
                    drawing(d, f);
                }
            }
        }
    }
    fn controls(cs: &[Control], f: &mut dyn FnMut(u16)) {
        for c in cs {
            match c {
                Control::Picture(p) => {
                    f(p.image_attr.bin_data_id);
                    if let Some(cap) = &p.caption {
                        paragraphs(&cap.paragraphs, f);
                    }
                }
                Control::Shape(s) => shape(s, f),
                Control::Table(t) => {
                    for cell in &t.cells {
                        paragraphs(&cell.paragraphs, f);
                    }
                    if let Some(cap) = &t.caption {
                        paragraphs(&cap.paragraphs, f);
                    }
                }
                Control::Header(h) => paragraphs(&h.paragraphs, f),
                Control::Footer(h) => paragraphs(&h.paragraphs, f),
                Control::Footnote(n) => paragraphs(&n.paragraphs, f),
                Control::Endnote(n) => paragraphs(&n.paragraphs, f),
                Control::HiddenComment(c) => paragraphs(&c.paragraphs, f),
                Control::Field(field) => paragraphs(&field.memo_paragraphs, f),
                Control::SectionDef(sd) => {
                    for m in &sd.master_pages {
                        paragraphs(&m.paragraphs, f);
                    }
                }
                _ => {}
            }
        }
    }
    fn paragraphs(ps: &[Paragraph], f: &mut dyn FnMut(u16)) {
        for p in ps {
            controls(&p.controls, f);
        }
    }

    let doc = core.document();
    let mut out = Vec::new();
    for (s, section) in doc.sections.iter().enumerate() {
        for (p, para) in section.paragraphs.iter().enumerate() {
            controls(&para.controls, &mut |id| out.push((id, RefAt::Para(s as u32, p as u32))));
        }
        for m in &section.section_def.master_pages {
            paragraphs(&m.paragraphs, &mut |id| out.push((id, RefAt::Outside(s as u32))));
        }
    }
    for bf in &doc.doc_info.border_fills {
        if let Some(img) = &bf.fill.image {
            out.push((img.bin_data_id, RefAt::Outside(0)));
        }
    }
    for b in &doc.doc_info.bullets {
        if let Some(id) = b.image_reference() {
            out.push((id, RefAt::Outside(0)));
        }
    }
    out
}

/// hwp에서 그림 `target`을 지우면 내보낼 때 번호가 한 칸씩 당겨지는 참조들의 자리(계획 "잠금" 3).
/// 같은 묶음 번호를 쓰는 다른 참조가 있으면(정리되지 않으므로) 빈 열. 가리키는 것이 그림이 아니면 빈 열.
pub(crate) fn renumbered_refs(core: &DocumentCore, target: &PicRef) -> Vec<RefAt> {
    let Ok(pic) = resolve(core, target) else { return Vec::new() };
    let n = pic.image_attr.bin_data_id;
    let refs = bin_refs(core);
    if refs.iter().filter(|(id, _)| *id == n).count() > 1 {
        return Vec::new();
    }
    let mut out: Vec<RefAt> = refs.into_iter().filter(|(id, _)| *id > n).map(|(_, at)| at).collect();
    out.dedup();
    out
}

// ---- 엔진 쪽 ----

impl DocEngine {
    /// 그림 `r`이 사는 단위가 통째로 열려 있지 않은가(계획 "잠금" 1. 쪽 그림 목록 `locked`도 이 질문을 쓴다).
    pub(crate) fn picture_locked(&self, base: &crate::preserve::PreserveBase, r: &PicRef) -> bool {
        self.pos_locked(base, &edit::pic_para_pos(r), crate::preserve::Need::Whole)
    }

    /// hwp 그림 지우기의 번호 밀림 검사: 당겨질 참조가 열리지 않은 최상위 문단(또는 문단 밖)에 있으면 `PART_LOCKED`.
    pub(crate) fn check_renumber(&self, base: &crate::preserve::PreserveBase, target: &PicRef) -> Result<(), EngineError> {
        if self.format != crate::protocol::DocFormat::Hwp {
            return Ok(());
        }
        for at in renumbered_refs(&self.core, target) {
            let (section, para, locked) = match at {
                RefAt::Para(s, p) => (s, p, self.picture_locked(base, &PicRef { section: s, para: p, cell: vec![], control: 0 })),
                RefAt::Outside(s) => (s, 0, true),
            };
            if locked {
                let o = self.orig_para(section, para).ok().flatten().unwrap_or(para);
                return Err(EngineError::part_locked(section, o));
            }
        }
        Ok(())
    }

    /// 넣은 그림이 놓인 쪽을 그릴 수 있는가(계획 "그려 보기"). 놓인 쪽을 못 찾으면 앵커 쪽과 다음 쪽을 그려 본다.
    /// 그리기가 `RENDER_FAILED`일 때만 거짓(쪽 범위 밖 같은 다른 실패는 막지 않는다).
    pub(crate) fn picture_renders(&mut self, r: &PicRef) -> bool {
        let pages: Vec<u32> = match find_rect(&self.core, r) {
            Some((page, _)) => vec![page],
            None => {
                let (first, _) = page_range(&self.core, r.section, r.para);
                vec![first, first + 1]
            }
        };
        let count = self.page_count();
        pages.into_iter().filter(|p| *p < count).all(|p| {
            !matches!(self.render_svg(p), Err(e) if e.code == ErrorCode::RenderFailed)
        })
    }

    /// 시험용: 그림 `r`이 사는 단위가 통째로 열려 있지 않은가(기준을 먼저 만든다).
    #[cfg(feature = "testkit")]
    #[doc(hidden)]
    pub fn picture_locked_for_test(&mut self, r: &PicRef) -> Result<bool, EngineError> {
        let base = self.ensure_base_for_test()?;
        Ok(self.picture_locked(&base, r))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fit_size_shrinks_only() {
        assert_eq!(fit_size(40, 30, Some(100_000)), (3000, 2250));
        assert_eq!(fit_size(4000, 3000, Some(30_000)), (30_000, 22_500));
        assert_eq!(fit_size(40, 30, None), (3000, 2250));
    }

    #[test]
    fn precheck_sizes() {
        let r = PicRef { section: 0, para: 0, cell: vec![], control: 0 };
        let set = |w: Option<u32>, h: Option<u32>, natural| EditCmd::SetPicture {
            target: r.clone(),
            width: w,
            height: h,
            natural,
            dx: 0,
            dy: 0,
            placement: None,
        };
        assert!(precheck(&set(Some(600), Some(600), false)).is_ok());
        assert!(precheck(&set(Some(599), Some(600), false)).is_err());
        assert!(precheck(&set(Some(600), None, false)).is_err());
        assert!(precheck(&set(Some(600), Some(600), true)).is_err());
        assert!(precheck(&set(None, None, true)).is_ok());
        assert!(is_noop(&set(None, None, false)));
        assert!(!is_noop(&set(None, None, true)));
    }
}
