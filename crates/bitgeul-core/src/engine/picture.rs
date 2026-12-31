//! 그림 명령 검사·실행·역연산·그려 보기·번호 밀림 검사(M3c T3, 계획서 "명령 실행"·"되돌리기"·"배치 표"·"잠금"·"그려 보기").
//!
//! - 그림 명령(`InsertPicture`·`SetPicture`·`DeletePicture`)은 요청에 혼자 온다(`DocEngine::apply`가 본다).
//! - 위치: 넣기는 글 자리(본문 또는 표 칸), 바꾸기·지우기는 `PicRef`(최상위 문단 + 칸 길 + 가장 안쪽 문단의 컨트롤
//!   순번)가 `Control::Picture`를 가리켜야 한다(아니면 `BAD_POSITION`). 도형 안 그림·글상자 안은 다루지 않는다.
//! - 편집 지도: 최상위 문단 수는 바뀌지 않으므로 구역 지도는 `touch`만 하고, 컨트롤 순번이 바뀔 수 있는 그 최상위
//!   문단의 칸 목록 지도는 버린다(`forget_cell_lists`, 계획 "M3a와 맞물림" 6). 되돌리기는 `JournalSnapshot`이 되살린다.
//! - 되돌리기: 셋 다 `PicRestore` — 그 최상위 문단 하나를 명령 **전에** 잡은 rhwp 조각과, 옆에 그림이 있는 앞 문단들의 줄,
//!   뒤 문단들의 배치 표지(`LayoutMarks`)로 되살린다. 그림을 지우거나 변형만 맞바꿔 되돌리면 rhwp가 둘레 문단의 줄 배치를 다시 재어
//!   화면이 명령 전과 달라진다(T3b). 조각은 줄 배치까지 명령 전 그대로다.
//! - 단위: 크기·오프셋은 HWPUNIT, 쪽 좌표는 px@96dpi, 1px = 75HU(`HU_PER_PX`).

use rhwp::model::control::{AutoNumber, Control};
use rhwp::model::document::DocInfo;
use rhwp::model::image::Picture;
use rhwp::model::paragraph::{LineSeg, Paragraph, SpaceMetric};
use rhwp::model::shape::{CommonObjAttr, HorzAlign, HorzRelTo, ShapeObject, TextWrap, VertAlign, VertRelTo};
use rhwp::model::table::{Cell, Table};
use rhwp::DocumentCore;
use serde_json::{json, Map, Value};

use super::band;
use super::caption;
use super::crop::{self, Reshape};
use super::cut_slot;
use super::edit::{self, Applied, Undo};
use super::error::EngineError;
use super::format::{self, Frame};
use super::hold;
use super::journal::{EditJournal, NoteKind};
use super::picture_store::PictureStore;
use super::place::{self, page_range};
use super::{boxes, note_make, DocEngine};
use crate::protocol::{BoxEdge, BoxFill, CaptionSet, CaptionSide, CellStep, EditCmd, ErrorCode, PicCrop, PicFlip, PicRef, PicShape, Placement, TextPos, HU_PER_PX, PICTURE_MIN_HU};
use crate::redraw;

/// 그려 보기·자리 찾기에서 앵커 쪽부터 더 볼 쪽 수.
const SEARCH_PAGES: u32 = 3;

fn rhwp_err(what: &'static str) -> impl Fn(rhwp::HwpError) -> EngineError {
    move |e| EngineError::edit_failed(format!("{what}: {e}"))
}

/// 그림 명령인가.
pub(crate) fn is_picture_cmd(cmd: &EditCmd) -> bool {
    matches!(
        cmd,
        EditCmd::InsertPicture { .. } | EditCmd::InsertBox { .. } | EditCmd::SetPicture { .. } | EditCmd::ShapePicture { .. } | EditCmd::PictureCaption { .. } | EditCmd::SetBox { .. } | EditCmd::DeletePicture { .. }
    )
}

/// 명령이 가리키는 그림(바꾸기·지우기).
pub(crate) fn target_of(cmd: &EditCmd) -> Option<&PicRef> {
    match cmd {
        EditCmd::SetPicture { target, .. } | EditCmd::ShapePicture { target, .. } | EditCmd::PictureCaption { target, .. } | EditCmd::SetBox { target, .. } | EditCmd::DeletePicture { target } => Some(target),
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
        EditCmd::InsertBox { width, height, .. } => size_ok(Some(*width), Some(*height)),
        EditCmd::SetPicture { width, height, natural, .. } => {
            size_ok(*width, *height) && !(*natural && width.is_some())
        }
        EditCmd::ShapePicture { crop, angle, .. } if !crop::precheck(crop.as_ref(), *angle) => {
            return Err(EngineError::new(ErrorCode::BadArgs, "그림을 자를 몫이나 각도"));
        }
        EditCmd::PictureCaption { caption, .. } => return super::caption::precheck(caption.as_ref()),
        EditCmd::SetBox { edge, fill, .. } if !boxes::precheck(edge.as_ref(), fill.as_ref()) => {
            return Err(EngineError::new(ErrorCode::BadArgs, "글상자의 선 굵기나 색"));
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
            | EditCmd::ShapePicture { crop: None, angle: None, flip: None, .. }
            | EditCmd::SetBox { edge: None, fill: None, .. }
    )
}

/// `r`이 가리키는 그림의 가장 안쪽 문단(본문이면 최상위 문단, 칸이면 칸 길 끝의 칸 문단). 표 칸과 글상자를 따라간다.
fn host_para<'a>(core: &'a DocumentCore, section: u32, para: u32, cell: &[CellStep]) -> Option<&'a Paragraph> {
    super::zone_edit::walk(core, section, para, cell)
}

/// `r`이 가리키는 그림. 문단·칸·컨트롤이 없거나 `Control::Picture`가 아니면 `BAD_POSITION`.
pub(crate) fn resolve<'a>(core: &'a DocumentCore, r: &PicRef) -> Result<&'a Picture, EngineError> {
    let p = host_para(core, r.section, r.para, &r.cell).ok_or_else(EngineError::bad_position)?;
    match p.controls.get(r.control as usize) {
        Some(Control::Picture(pic)) => Ok(pic),
        _ => Err(EngineError::bad_position()),
    }
}

/// 자리와 크기를 바꾸고 지울 수 있는 개체: 본문이나 표 칸의 그림과 글상자.
pub(crate) enum Object<'a> {
    Picture(&'a Picture),
    Box(&'a ShapeObject),
}

impl Object<'_> {
    pub(crate) fn common(&self) -> &CommonObjAttr {
        match self {
            Object::Picture(p) => &p.common,
            Object::Box(s) => s.common(),
        }
    }
}

/// 글이 든 도형인가. 묶음은 아니다(안의 글상자마다 자리가 따로라 통째로 다루지 않는다).
fn is_box(s: &ShapeObject) -> bool {
    !matches!(s, ShapeObject::Group(_)) && s.drawing().is_some_and(|d| d.text_box.is_some())
}

/// `r`이 가리키는 그림이나 글상자. 없거나 다른 것이면 `BAD_POSITION`.
pub(crate) fn object<'a>(core: &'a DocumentCore, r: &PicRef) -> Result<Object<'a>, EngineError> {
    let p = host_para(core, r.section, r.para, &r.cell).ok_or_else(EngineError::bad_position)?;
    match p.controls.get(r.control as usize) {
        Some(Control::Picture(pic)) => Ok(Object::Picture(pic)),
        Some(Control::Shape(s)) if is_box(s) => Ok(Object::Box(s)),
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

/// 개체의 배치. 글 뒤(`BehindText`)는 목록에 없는 배치라 `None`.
pub(crate) fn placement_of(c: &CommonObjAttr) -> Option<Placement> {
    if c.treat_as_char {
        return Some(Placement::Inline);
    }
    match c.text_wrap {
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

/// 기본 크기(계획 "명령 실행"): 원래 크기(픽셀 × 75), 놓일 자리 너비보다 넓으면 그 너비로 줄인다.
/// 본문은 그 문단이 놓인 쪽의 단 너비, 칸은 칸 너비 − 안 여백.
pub(crate) fn default_size(core: &DocumentCore, at: &TextPos, width_px: u32, height_px: u32) -> (u32, u32) {
    fit_size(width_px, height_px, place::place_width(core, at).ok())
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
pub(crate) fn find_rect(core: &mut DocumentCore, r: &PicRef) -> Option<(u32, [f64; 4])> {
    let (first, last) = page_range(core, r.section, r.para);
    let end = (last + SEARCH_PAGES).min(core.page_count().saturating_sub(1));
    (first..=end).find_map(|page| {
        redraw::settle(core);
        rect_on_page(core, page, r).map(|rect| (page, rect))
    })
}

/// 쪽 `page`의 개체 목록에서 `r` 그림의 네모.
fn rect_on_page(core: &DocumentCore, page: u32, r: &PicRef) -> Option<[f64; 4]> {
    let v: Value = serde_json::from_str(&core.get_page_control_layout_native(page).ok()?).ok()?;
    let controls = v.get("controls")?.as_array()?;
    let at = super::pictures::refs(core, controls).iter().position(|at| at.as_ref() == Some(r))?;
    let f = |k: &str| controls[at].get(k).and_then(Value::as_f64);
    Some([f("x")?, f("y")?, f("w")?, f("h")?])
}

/// 조각이 되살리지 않는 줄 배치: 앞 문단들의 줄과 뒤 문단들의 표지.
///
/// 앞 문단들: 그림을 글자처럼 넣거나 바꾸면 rhwp는 앞에 있는 둘러싸기 그림의 문단부터 줄을 다시 잰다([`band::first_redone`]). 조각은 그림을
/// 넣은 문단과 그 뒤만 잡으므로 앞 문단의 줄은 따로 잡는다.
///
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
    /// `para` 바로 앞까지의 줄 배치.
    before: Vec<Frame>,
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
        let end = (para as usize).min(ps.len());
        let before = ps[band::first_redone(ps, end)..end].iter().map(Frame::of).collect();
        LayoutMarks { para, count: ps.len(), marks, before }
    }

    /// 앞 문단들의 줄과 뒤 문단들의 표지를 잡을 때 값으로 되돌린다. 문단 수가 다르면 하지 않는다(복원이 거절된다).
    fn put(&self, core: &mut DocumentCore, section: u32) {
        let para = self.para;
        if core.document().sections.get(section as usize).map(|s| s.paragraphs.len()) != Some(self.count) {
            return;
        }
        let Some(sec) = core.document_mut().sections.get_mut(section as usize) else { return };
        let first = para as usize - self.before.len();
        self.before.iter().zip(&mut sec.paragraphs[first..]).filter(|(f, p)| !f.same(p)).for_each(|(f, p)| f.put(p));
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

/// 그림 명령 전에 되돌리기를 잡는다: 최상위 문단 하나의 rhwp 조각과 앞뒤 문단들의 줄 배치.
fn capture(core: &mut DocumentCore, section: u32, para: u32) -> Result<(u32, LayoutMarks), EngineError> {
    let marks = LayoutMarks::of(core, section, para);
    let frag = core
        .capture_delete_range_native(section as usize, para as usize, para as usize)
        .map_err(rhwp_err("조각 잡기"))?;
    Ok((frag, marks))
}

/// `capture`로 잡은 것을 되살린다(줄 배치 → 조각 순서: 조각 복원이 조판을 다시 한다). 성공하면 조각은 소비된다.
fn restore(core: &mut DocumentCore, section: u32, frag: u32, marks: &LayoutMarks) -> Result<(), EngineError> {
    marks.put(core, section);
    core.restore_delete_fragment_native(frag).map(drop).map_err(rhwp_err("되돌리기: 그림 명령 전 조각"))
}

/// rhwp 결과 JSON의 `controlIdx`.
pub(super) fn control_idx(json: &str) -> Option<u32> {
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

/// 그림을 넣거나 고치기 전의, 본문 표의 칸에 적힌 높이와 표의 크기, 표가 놓인 첫 줄.
///
/// rhwp는 그때마다 칸의 높이를 그 그림의 높이로 적고 표의 크기를 다시 더한다(`sync_direct_owner_cell_for_picture`). 그대로 두면
/// 넉넉히 둔 칸이 작은 그림 하나로 줄어든다. 그래서 칸의 높이는 앞서 그 그림에 맞춰 적힌 것일 때만 그림을 따라 줄게 하고, 아니면 받은
/// 높이보다 낮추지 않는다. 글자처럼 놓인 표에 글자처럼 놓인 그림은 줄의 높이로 재어 배치 끝에서 표를 맞추므로(`host_row.rs`) 받은
/// 높이를 그대로 둔다: 그림을 지우면 칸도 돌아온다. 표의 높이는 받은 값에 그 줄이 실제로 자란 만큼만 더한다(`grown`).
struct CellSize {
    at: (usize, usize, usize, usize),
    cell: u32,
    /// 칸의 높이가 그 그림에 맞춰 적혔다.
    fitted: bool,
    table: (u32, u32),
    raw: Vec<u8>,
    rows: Rows,
    line: Option<LineSeg>,
}

/// 표에 적힌 줄 높이(칸 높이에서 나온다).
struct Rows {
    /// 모든 줄의 합.
    sum: i64,
    /// 그 칸이 든 줄.
    own: i64,
    /// 그 줄의 글이 차지하는 높이([`text_height`]).
    need: Option<i64>,
}

impl Rows {
    fn of(t: &Table, cell: usize) -> Option<Rows> {
        let heights = t.get_row_heights();
        let own = i64::from(*heights.get(usize::from(t.cells.get(cell)?.row))?);
        Some(Rows { sum: heights.iter().map(|h| i64::from(*h)).sum(), own, need: None })
    }

    /// 높이가 `table`이던 표가 자란 만큼. 표가 적힌 줄 높이의 합보다 높으면 글이 줄을 키운 것이라, 글에 가린 만큼은 자라지 않는다. 글의
    /// 높이를 모르면 넘치지 않게만 적는다(모자란 것은 저장할 때 rhwp가 잰 높이로 키우고, 넘친 것은 그대로 남는다).
    fn grown(&self, now: &Rows, table: u32, fitted: bool) -> i64 {
        let (table, plain) = (i64::from(table), now.sum - self.sum);
        match self.need {
            _ if table <= self.sum => plain,
            Some(need) => now.own.max(need) - self.own.max(need),
            None if fitted || plain <= 0 => plain,
            None => (now.sum - table).max(0),
        }
    }
}

/// 표의 `cell`번 칸이 든 줄의 글이 차지하는 높이. 칸이 여러 줄에 걸치면 모른다. 줄 배치가 없는 문단(hwpx)은 한 줄로 보고, 그렇게 셈한
/// 모든 줄의 합이 표의 높이(`table`에 그 높이를 주면 표의 높이)와 맞을 때만 믿는다.
fn text_height(info: &DocInfo, t: &Table, cell: usize, table: impl Fn(i64) -> i64) -> Option<i64> {
    let letters = |p: &Paragraph| {
        let shape = info.char_shapes.get(p.char_shapes.first()?.char_shape_id as usize)?;
        Some(i64::from(shape.base_size))
    };
    // 높이와, 줄 배치로 안 것인가.
    let bottom = |c: &Cell| {
        let last = c.paragraphs.last()?.line_segs.last();
        match last.filter(|_| c.paragraphs.iter().all(|p| !p.line_segs.is_empty())) {
            Some(l) => Some((i64::from(l.vertical_pos) + i64::from(l.line_height) + pads(c), true)),
            None if c.paragraphs.len() == 1 => Some((letters(&c.paragraphs[0])? + pads(c), false)),
            None => None,
        }
    };
    let row = |r: u16| {
        let cells = t.cells.iter().filter(|c| c.row == r && c.row_span == 1);
        let all = cells.map(bottom).collect::<Option<Vec<_>>>()?;
        Some((all.iter().map(|b| b.0).max()?, all.iter().all(|b| b.1)))
    };
    let own = t.cells.get(cell).filter(|c| c.row_span == 1)?.row;
    let (need, sure) = row(own)?;
    let fits = || {
        let heights = t.get_row_heights();
        let real = (0u16..).zip(&heights).map(|(r, h)| Some(row(r)?.0.max(i64::from(*h)))).sum::<Option<i64>>();
        real.is_some_and(|real| (real - table(need)).abs() <= 10)
    };
    (sure || fits()).then_some(need)
}

/// 칸의 개체가 칸의 글 자리 위에서부터 차지하는 높이. rhwp는 칸을 그림에 맞출 때 바깥 여백을 세지 않는다.
fn held(c: &CommonObjAttr) -> i64 {
    i64::from((c.vertical_offset as i32).max(0)) + i64::from(c.height)
}

/// 글상자의 [`held`]. 바깥 여백까지다.
fn held_box(c: &CommonObjAttr) -> i64 {
    held(c) + i64::from(c.margin.top.max(0)) + i64::from(c.margin.bottom.max(0))
}

/// 칸의 위아래 안 여백.
fn pads(c: &Cell) -> i64 {
    i64::from(c.padding.top.max(0)) + i64::from(c.padding.bottom.max(0))
}

/// 표의 높이를 받은 바이트에도 적는다.
fn note_height(t: &mut Table) {
    if let Some(raw) = t.raw_ctrl_data.get_mut(16..20) {
        raw.copy_from_slice(&t.common.height.to_le_bytes());
    }
}

impl CellSize {
    /// `cell`이 본문 표의 칸일 때만. `pic`은 고칠 그림(새로 넣으면 없음)이다.
    fn of(core: &DocumentCore, section: u32, para: u32, cell: &[CellStep], pic: Option<u32>) -> Option<CellSize> {
        let [step] = cell else { return None };
        let at = (section as usize, para as usize, step.control as usize, step.cell as usize);
        let p = core.document().sections.get(at.0)?.paragraphs.get(at.1)?;
        let Control::Table(t) = p.controls.get(at.2)? else { return None };
        let c = t.cells.get(at.3)?;
        let fitted = |i: u32| match c.paragraphs.get(step.para as usize).and_then(|p| p.controls.get(i as usize)) {
            Some(Control::Picture(pic)) => i64::from(c.height) == held(&pic.common) + pads(c),
            Some(Control::Shape(s)) => i64::from(c.height) == held_box(s.common()) + pads(c),
            _ => false,
        };
        let (table, raw) = ((t.common.width, t.common.height), t.raw_ctrl_data.clone());
        let line = p.line_segs.first().cloned();
        let rows = Rows { need: text_height(&core.document().doc_info, t, at.3, |_| i64::from(t.common.height)), ..Rows::of(t, at.3)? };
        Some(CellSize { at, cell: c.height, fitted: pic.is_some_and(fitted), table, raw, rows, line })
    }

    /// 칸의 높이를 높이가 `high`인 개체에 맞춰 적고 표의 크기를 다시 더한다.
    fn hold(&self, core: &mut DocumentCore, high: i64) {
        let (s, i, c, k) = self.at;
        let paras = core.document_mut().sections.get_mut(s).map(|s| &mut s.paragraphs);
        let Some(Control::Table(t)) = paras.and_then(|p| p.get_mut(i)).and_then(|p| p.controls.get_mut(c)) else { return };
        if let Some(cell) = t.cells.get_mut(k) {
            cell.height = u32::try_from(high + pads(cell)).unwrap_or(cell.height);
        }
        t.update_ctrl_dimensions();
    }

    /// `inline`은 그 그림이 이제 글자처럼 놓였는가.
    fn put(&self, core: &mut DocumentCore, inline: bool) {
        let (s, p, c, k) = self.at;
        let Some(p) = core.document_mut().sections.get_mut(s).and_then(|s| s.paragraphs.get_mut(p)) else { return };
        p.line_segs.iter_mut().zip(&self.line).for_each(|(l, was)| *l = was.clone());
        let Some(Control::Table(t)) = p.controls.get_mut(c) else { return };
        let by_line = inline && t.common.treat_as_char;
        if !self.fitted {
            t.cells.get_mut(k).into_iter().for_each(|c| c.height = if by_line { self.cell } else { c.height.max(self.cell) });
        }
        let more = Rows::of(t, k).map_or(0, |now| self.rows.grown(&now, self.table.1, self.fitted));
        let height = u32::try_from(i64::from(self.table.1) + more).unwrap_or(self.table.1);
        (t.common.width, t.common.height) = (self.table.0, height);
        t.raw_ctrl_data = self.raw.clone();
        note_height(t);
    }

    /// 칸 문단의 줄을 다시 잰 뒤: 글자처럼 놓인 그림은 제 줄이 글의 높이라, 줄기 전의 줄로 셈한 표는 그림이 작아져도 줄지 않는다. 그 줄의 글
    /// 높이를 앞뒤로 다 알면 달라진 만큼만 고친다. 고쳤으면 참.
    fn trim(&self, core: &mut DocumentCore) -> bool {
        let (s, p, c, k) = self.at;
        let Some(was) = self.rows.need.filter(|_| i64::from(self.table.1) > self.rows.sum) else { return false };
        let table = |core: &DocumentCore| match core.document().sections.get(s)?.paragraphs.get(p)?.controls.get(c)? {
            Control::Table(t) => {
                let own = Rows::of(t, k)?.own;
                let want = |need: i64| i64::from(self.table.1) + own.max(need) - self.rows.own.max(was);
                let want = want(text_height(&core.document().doc_info, t, k, want)?);
                u32::try_from(want).ok().filter(|w| *w < t.common.height)
            }
            _ => None,
        };
        let Some(want) = table(core) else { return false };
        let paras = core.document_mut().sections.get_mut(s).map(|s| &mut s.paragraphs);
        let Some(Control::Table(t)) = paras.and_then(|x| x.get_mut(p)).and_then(|p| p.controls.get_mut(c)) else { return false };
        t.common.height = want;
        note_height(t);
        true
    }
}

/// 칸의 그림을 넣거나 고친 뒤: 칸과 표의 크기를 바로잡고(`CellSize`), 그림이 글자처럼 놓였거나 놓였었으면(`was_inline`) 그 문단의 줄을
/// 다시 잰다. rhwp는 그림의 배치나 크기를 바꿀 때 칸 문단의 줄을 다시 재지 않아, 글자처럼 놓인 그림의 높이가 줄에 없다.
fn settle_cell(core: &mut DocumentCore, r: &PicRef, size: Option<CellSize>, was_inline: bool) -> Result<(), EngineError> {
    if r.cell.is_empty() {
        return Ok(());
    }
    let it = object(core, r)?;
    let inline = it.common().treat_as_char;
    // rhwp는 칸의 그림만 그 높이에 맞춰 칸을 적는다. 글상자도 같게 한다.
    let boxed = matches!(it, Object::Box(_)).then(|| held_box(it.common()));
    if let (Some(s), Some(high)) = (&size, boxed) {
        s.hold(core, high);
    }
    if let Some(s) = &size {
        s.put(core, inline);
    }
    if !inline && !was_inline {
        return Ok(());
    }
    note_make::reflow(core, &TextPos { section: r.section, para: r.para, offset: 0, cell: r.cell.clone() })?;
    if size.is_some_and(|s| s.trim(core)) {
        core.refresh_section_native(r.section as usize).map_err(rhwp_err("칸 그림: 구역 다시 맞추기"))?;
    }
    Ok(())
}

/// 그림 속성 JSON 입히기(본문·칸).
fn set_props(core: &mut DocumentCore, r: &PicRef, props: &Value) -> Result<(), EngineError> {
    if matches!(object(core, r)?, Object::Box(_)) {
        // rhwp는 글상자의 자리를 0 이상의 수로만 읽고, 0보다 작으면 말없이 지나친다(0.9.2). 모형이 담는 꼴(같은 비트의 u32)로 준다.
        let mut props = props.clone();
        for key in ["horzOffset", "vertOffset"] {
            if let Some(v) = props.get(key).and_then(Value::as_i64).filter(|v| *v < 0) {
                props[key] = json!(v as i32 as u32);
            }
        }
        let json = props.to_string();
        let (s, p, c) = (r.section as usize, r.para as usize, r.control as usize);
        return if r.cell.is_empty() {
            core.set_shape_properties_native(s, p, c, &json)
        } else {
            core.set_cell_shape_properties_by_path_native(s, p, &cell_path_json(r), c, &json)
        }
        .map(drop)
        .map_err(rhwp_err("글상자 속성"));
    }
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
    cut_slot::cut(core, r, |c| host_para(c, r.section, r.para, &r.cell), |c| delete_native(c, r))
}

fn delete_native(core: &mut DocumentCore, r: &PicRef) -> Result<(), EngineError> {
    if matches!(object(core, r)?, Object::Box(_)) {
        let (s, p, c) = (r.section as usize, r.para as usize, r.control as usize);
        return if r.cell.is_empty() {
            core.delete_shape_control_native(s, p, c)
        } else {
            core.delete_cell_shape_control_by_path_native(s, p, &cell_path_json(r), c)
        }
        .map(drop)
        .map_err(rhwp_err("글상자 지우기"));
    }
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

/// 개체를 지운 문단에 다른 개체가 남아 있으면 글자를 칠 때와 같은 길로 줄을 다시 잰다. rhwp의 지우기는 그런 문단에서 첫 줄의 높이만 남은 개체에 맞추어, 글이
/// 지운 개체를 셈한 채 일찍 꺾이고 뒤 줄은 높은 채로 남는다.
fn measure_rest(core: &mut DocumentCore, r: &PicRef) -> Result<(), EngineError> {
    let high = |c: &Control| matches!(c, Control::Picture(_) | Control::Shape(_) | Control::Equation(_));
    if !host_para(core, r.section, r.para, &r.cell).is_some_and(|p| p.controls.iter().any(high)) {
        return Ok(());
    }
    note_make::reflow(core, &TextPos { section: r.section, para: r.para, offset: 0, cell: r.cell.clone() })
}

/// 배치 바꾸기 속성(계획 "배치 표"). `from`이 글자처럼이고 `to`가 떠 있는 배치면 지금 쪽 위 자리를 오프셋으로 준다
/// (본문: 쪽 기준, 쪽 개체 목록 네모 x·y px × 75. 칸: 기준은 그대로, 오프셋 0). 오프셋을 준 값을 돌려준다.
fn placement_props(
    core: &mut DocumentCore,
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
    // 글자처럼 놓인 동안에는 쓰이지 않던 맞춤이 남아 있으면(가운데 따위) 오프셋을 거기서 재므로 왼쪽 위로 되돌린다.
    props.insert("horzAlign".into(), json!("Left"));
    props.insert("vertAlign".into(), json!("Top"));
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
    if !format::is_look(cmd) {
        format::close(core, journal)?;
    }
    if !is_picture_cmd(cmd) {
        let ready = hold::before(core, journal, cmd)?;
        let mut done = edit::exec(core, journal, cmd);
        match &mut done {
            Ok(a) => ready.done(core, journal, std::slice::from_mut(a)),
            Err(_) => ready.failed(core, journal),
        }
        return done;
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
            let size = CellSize::of(core, at.section, at.para, &at.cell, None);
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
            .and_then(|target| {
                place_new(core, &target, *placement)?;
                settle_cell(core, &target, size, false)?;
                Ok(target)
            });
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
        EditCmd::InsertBox { at, .. } if !boxes::takes(core, at) => Err(EngineError::bad_position()),
        EditCmd::InsertBox { at, width, height, placement } => {
            let (frag, marks) = capture(core, at.section, at.para)?;
            if let Err(e) = touch(core, journal, at.section, at.para) {
                core.discard_delete_fragment_native(frag);
                return Err(e);
            }
            // 먼저 글자처럼 놓은 뒤 그 자리에서 배치를 바꾼다(그림과 같다).
            let size = CellSize::of(core, at.section, at.para, &at.cell, None);
            let put = if at.cell.is_empty() {
                core.create_shape_control_native(
                    at.section as usize, at.para as usize, at.offset as usize, *width, *height, 0, 0, true, "Square", "textbox", false, false, &[],
                )
                .map_err(rhwp_err("글상자 넣기"))
                .and_then(|json| control_idx(&json).ok_or_else(|| EngineError::edit_failed("글상자 넣기: 컨트롤 번호 없음")))
                .map(|control| PicRef { section: at.section, para: at.para, cell: Vec::new(), control })
            } else {
                boxes::put_in_cell(core, at, *width, *height)
            };
            let made = put.and_then(|target| {
                if *placement != Placement::Inline {
                    let mut props = Map::new();
                    placement_props(core, &target, Some(Placement::Inline), *placement, &mut props);
                    set_props(core, &target, &Value::Object(props))?;
                }
                settle_cell(core, &target, size, true)?;
                Ok(target)
            });
            match made {
                Ok(target) => {
                    let mut caret = TextPos { offset: 0, ..at.clone() };
                    caret.cell.push(CellStep { control: target.control, cell: 0, para: 0 });
                    let undo = Undo::PicRestore { section: at.section, frag, marks, inserted: Some(target) };
                    Ok(Applied { forward: cmd.clone(), undo, caret })
                }
                Err(e) => {
                    if let Err(r) = restore(core, at.section, frag, &marks) {
                        eprintln!("빛글: 실패한 글상자 넣기 되살리기 실패: {}", r.detail);
                    }
                    core.discard_delete_fragment_native(frag);
                    Err(e)
                }
            }
        }
        EditCmd::DeletePicture { target } => {
            object(core, target)?;
            let caret = anchor_of(core, target);
            let (frag, marks) = capture(core, target.section, target.para)?;
            let end_before = body_end(core, target);
            if let Err(e) = touch(core, journal, target.section, target.para)
                .and_then(|()| delete(core, target))
                .and_then(|()| shift_after_delete(core, target, end_before))
                .and_then(|()| measure_rest(core, target))
            {
                core.discard_delete_fragment_native(frag);
                return Err(e);
            }
            Ok(Applied { forward: cmd.clone(), undo: Undo::PicRestore { section: target.section, frag, marks, inserted: None }, caret })
        }
        EditCmd::SetPicture { target, .. } => exec_set(core, journal, cmd, target),
        EditCmd::ShapePicture { target, crop, angle, flip } => exec_shape(core, journal, target, *crop, *angle, *flip),
        EditCmd::PictureCaption { target, caption } => exec_caption(core, journal, cmd, target, caption.as_ref()),
        EditCmd::SetBox { target, edge, fill } => exec_look(core, journal, target, edge.as_ref(), fill.as_ref()),
        _ => Err(EngineError::bad_position()),
    }
}

/// 새로 넣은 그림(본문: 쪽 기준 떠 있음, 칸: 단·문단 기준 떠 있음, 둘 다 `Square`)에 배치를 입힌다.
/// 본문의 떠 있는 배치는 먼저 글자처럼 두어 글 자리에 놓은 뒤 그 쪽 위 자리를 오프셋으로 떠 있게 바꾼다.
pub(super) fn place_new(core: &mut DocumentCore, r: &PicRef, placement: Placement) -> Result<(), EngineError> {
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

/// 갓 글자처럼 놓은 그림을 받은 모양(`Reshape::laid`)대로 자르고 돌리고 뒤집는다.
pub(super) fn shape_new(core: &mut DocumentCore, r: &PicRef, size: (u32, u32), shape: &PicShape) -> Result<(), EngineError> {
    let reshape = Reshape::laid(core, resolve(core, r)?, size, shape).ok_or_else(|| EngineError::edit_failed("자를 수 없는 그림"))?;
    let mut props = Map::new();
    props.insert("horzFlip".into(), json!(shape.flip.horz));
    props.insert("vertFlip".into(), json!(shape.flip.vert));
    reshape.ready(picture_mut(core, r)?);
    reshape.props(&mut props);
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
    let it = object(core, target)?;
    let caret = anchor_of(core, target);
    let common = it.common();
    let current = placement_of(common);
    let (cur_w, cur_h) = (common.width, common.height);
    let (cur_x, cur_y) = (common.horizontal_offset as i32, common.vertical_offset as i32);
    let paper = (common.horz_rel_to == HorzRelTo::Paper, common.vert_rel_to == VertRelTo::Paper);
    let align = (common.horz_align, common.vert_align);

    let size = if *natural {
        let Object::Picture(pic) = it else { return Err(EngineError::bad_position()) };
        let (wpx, hpx) = crop::natural_shown(core, pic).ok_or_else(|| EngineError::edit_failed("그림 원래 크기를 모름"))?;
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

    // 돌아간 그림은 바로 세운 크기와 각도로 바꿔 준다(`crop.rs`).
    let turned = |core: &DocumentCore| match object(core, target) {
        Ok(Object::Picture(pic)) => crop::angle_of(pic) != 0,
        _ => false,
    };
    let turned = size.is_some() && turned(core);
    let mut props = Map::new();
    if let Some((w, h)) = size.filter(|_| !turned) {
        props.insert("width".into(), json!(w));
        props.insert("height".into(), json!(h));
    }
    let placed = match place {
        Some(to) => placement_props(core, target, current, to, &mut props),
        None => None,
    };
    let base = placed.unwrap_or((i64::from(cur_x), i64::from(cur_y)));
    let grow = size.map_or((0, 0), |s| (i64::from(s.0) - i64::from(cur_w), i64::from(s.1) - i64::from(cur_h)));
    let (paper, align) = if placed.is_some() { ((true, true), Default::default()) } else { (paper, align) };
    let offset = if floating { crop::moved(align, base, (i64::from(dx), i64::from(dy)), grow) } else { base };
    let bound = |v: i64, was: i64, paper: bool, centered: bool| if v == was { v } else { crop::on_paper(v, paper, centered) }.clamp(i64::from(i32::MIN), i64::from(i32::MAX));
    let centered = (align.0 == HorzAlign::Center, align.1 == VertAlign::Center);
    let offset = (bound(offset.0, base.0, paper.0, centered.0), bound(offset.1, base.1, paper.1, centered.1));
    if offset != base {
        props.insert("horzOffset".into(), json!(offset.0));
        props.insert("vertOffset".into(), json!(offset.1));
    }
    let reshape = match (size, object(core, target)?) {
        (Some(to), Object::Picture(pic)) if turned => Some(Reshape::sized(pic, to, offset)),
        _ => None,
    };

    let undo = put(core, journal, target, reshape.as_ref(), props, current == Some(Placement::Inline))?;
    Ok(Applied { forward, undo, caret })
}

/// 크기나 모양, 자리를 바꾼다. 역연산을 잡은 뒤 한 번에 입히고, 칸과 줄을 바로잡는다. 실패하면 하기 전으로 되살린다.
///
/// 배치·크기·자리 어느 것이든 조각으로 되돌린다. rhwp 변형 보관(swap)은 크기·오프셋만 되돌리고 둘레 문단의
/// 줄 배치는 다시 재므로 화면이 바꾸기 전과 달라진다(T3b 시험 `other_picture_commands_undo_restores_every_page_svg`).
fn put(
    core: &mut DocumentCore,
    journal: &mut EditJournal,
    target: &PicRef,
    reshape: Option<&Reshape>,
    mut props: Map<String, Value>,
    was_inline: bool,
) -> Result<Undo, EngineError> {
    put_with(core, journal, target, was_inline, |core| {
        if let Some(reshape) = reshape {
            reshape.ready(picture_mut(core, target)?);
            reshape.props(&mut props);
        }
        set_props(core, target, &Value::Object(props))
    })
}

/// `put`과 같다. 입히는 일은 `op`가 한다.
fn put_with(
    core: &mut DocumentCore,
    journal: &mut EditJournal,
    target: &PicRef,
    was_inline: bool,
    op: impl FnOnce(&mut DocumentCore) -> Result<(), EngineError>,
) -> Result<Undo, EngineError> {
    let (frag, marks) = capture(core, target.section, target.para)?;
    let cell = CellSize::of(core, target.section, target.para, &target.cell, Some(target.control));
    let put = touch(core, journal, target.section, target.para).and_then(|()| {
        op(core)?;
        settle_cell(core, target, cell, was_inline)
    });
    if let Err(e) = put {
        if let Err(r) = restore(core, target.section, frag, &marks) {
            eprintln!("빛글: 실패한 그림 바꾸기 되살리기 실패: {}", r.detail);
        }
        core.discard_delete_fragment_native(frag);
        return Err(e);
    }
    Ok(Undo::PicRestore { section: target.section, frag, marks, inserted: None })
}

fn picture_mut<'a>(core: &'a mut DocumentCore, r: &PicRef) -> Result<&'a mut Picture, EngineError> {
    let at = TextPos { section: r.section, para: r.para, offset: 0, cell: r.cell.clone() };
    match note_make::host_mut(core, &at)?.controls.get_mut(r.control as usize) {
        Some(Control::Picture(pic)) => Ok(pic),
        _ => Err(EngineError::bad_position()),
    }
}

/// `ShapePicture`: 지금과 다른 것만 남겨 자르고 돌리고 뒤집는다.
fn exec_shape(
    core: &mut DocumentCore,
    journal: &mut EditJournal,
    target: &PicRef,
    crop: Option<PicCrop>,
    angle: Option<u32>,
    flip: Option<PicFlip>,
) -> Result<Applied, EngineError> {
    let pic = resolve(core, target)?;
    let now = crop::shape_of(core, pic);
    let (crop, angle, flip) = (crop.filter(|c| Some(*c) != now.crop), angle.filter(|a| *a != now.angle), flip.filter(|f| *f != now.flip));
    let caret = anchor_of(core, target);
    let forward = EditCmd::ShapePicture { target: target.clone(), crop, angle, flip };
    if is_noop(&forward) {
        return Ok(Applied { forward, undo: Undo::Delete { from: caret.clone(), to: caret.clone() }, caret });
    }
    let reshape = Reshape::shaped(core, pic, crop, angle).ok_or_else(|| EngineError::new(ErrorCode::BadArgs, "자를 수 없는 그림이거나 남는 것이 너무 작음"))?;
    let was_inline = pic.common.treat_as_char;
    let mut props = Map::new();
    if let Some(f) = flip {
        props.insert("horzFlip".into(), json!(f.horz));
        props.insert("vertFlip".into(), json!(f.vert));
    }
    let undo = put(core, journal, target, Some(&reshape), props, was_inline)?;
    Ok(Applied { forward, undo, caret })
}

/// `PictureCaption`: 캡션을 달고 고치고 없앤다.
///
/// rhwp는 캡션의 너비가 달라질 때만 캡션의 줄을 다시 잰다. 그래서 먼저 아주 좁게 옆에 두었다가 제자리로 옮긴다.
fn exec_caption(core: &mut DocumentCore, journal: &mut EditJournal, cmd: &EditCmd, target: &PicRef, set: Option<&CaptionSet>) -> Result<Applied, EngineError> {
    let pic = resolve(core, target)?;
    let now = caption::info_of(pic.caption.as_ref());
    let was_inline = pic.common.treat_as_char;
    let (gap, width) = pic.caption.as_ref().map_or((caption::GAP, caption::WIDTH), |c| (c.spacing, c.width));
    let caret = anchor_of(core, target);
    let want = match set {
        Some(set) => caption::plan(now.as_ref(), set, CaptionSide::Bottom)?,
        None => None,
    };
    if want.is_none() && (set.is_some() || now.is_none()) {
        return Ok(Applied { forward: EditCmd::InsertText { at: caret.clone(), text: String::new() }, undo: Undo::Delete { from: caret.clone(), to: caret.clone() }, caret });
    }
    let look = caption::look(core);
    let undo = put_with(core, journal, target, was_inline, |core| {
        let Some(want) = &want else { return set_props(core, target, &json!({ "hasCaption": false })) };
        set_props(core, target, &json!({ "hasCaption": true, "captionDirection": "Left", "captionWidth": 1 }))?;
        let made = picture_mut(core, target)?.caption.as_mut().ok_or_else(|| EngineError::edit_failed("그림의 캡션이 없음"))?;
        caption::write(look, made, &want.text, now.is_none())?;
        let side = format!("{:?}", caption::direction_of(want.side));
        set_props(core, target, &json!({ "hasCaption": true, "captionDirection": side, "captionWidth": width, "captionSpacing": gap }))
    })?;
    Ok(Applied { forward: cmd.clone(), undo, caret })
}

/// `SetBox`: 지금과 다른 것만 속성 JSON 한 번으로 입힌다. 줄은 다시 재지 않는다.
fn exec_look(
    core: &mut DocumentCore,
    journal: &mut EditJournal,
    target: &PicRef,
    edge: Option<&BoxEdge>,
    fill: Option<&BoxFill>,
) -> Result<Applied, EngineError> {
    let Object::Box(shape) = object(core, target)? else { return Err(EngineError::bad_position()) };
    let props = boxes::props(shape, edge, fill);
    let caret = anchor_of(core, target);
    if props.is_empty() {
        let forward = boxes::forward(target, None, None);
        return Ok(Applied { forward, undo: Undo::Delete { from: caret.clone(), to: caret.clone() }, caret });
    }
    let (frag, marks) = capture(core, target.section, target.para)?;
    let undo = Undo::PicRestore { section: target.section, frag, marks, inserted: None };
    if let Err(e) = touch(core, journal, target.section, target.para).and_then(|()| set_props(core, target, &Value::Object(props))).and_then(|()| boxes::settle(core, target)) {
        edit::discard_undo(core, &undo);
        return Err(e);
    }
    Ok(Applied { forward: boxes::forward(target, edge, fill), undo, caret })
}

/// 그림 역연산 실행(`edit::exec_undo`가 넘긴다). 그 뒤 커서를 돌려준다.
pub(crate) fn exec_undo(core: &mut DocumentCore, journal: &mut EditJournal, u: &Undo) -> Result<TextPos, EngineError> {
    match u {
        Undo::PicRestore { section, frag, marks, inserted } => {
            let caret = match inserted {
                Some(target) => {
                    object(core, target)?;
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

/// 컨트롤 안 어디엔가 든 것.
pub(crate) enum Held<'a> {
    /// 묶음 번호 참조.
    Bin(u16),
    /// 번호 필드.
    Number(&'a AutoNumber),
    /// 각주나 미주와 그 번호.
    Note(NoteKind, u16),
}

/// 컨트롤들 안(표 칸·글상자·캡션·머리말·각주까지)의 묶음 번호 참조와 번호 필드와 각주·미주를 모두 만난다(rhwp `bin_data_prune.rs`
/// `visit_bin_data_refs`와 같은 그릇 목록, 읽기만).
pub(crate) fn visit_held(cs: &[Control], f: &mut dyn FnMut(Held<'_>)) {
    use rhwp::model::shape::{DrawingObjAttr, OleShape};

    fn drawing(d: &DrawingObjAttr, f: &mut dyn FnMut(Held<'_>)) {
        if let Some(img) = &d.fill.image {
            f(Held::Bin(img.bin_data_id));
        }
        if let Some(tb) = &d.text_box {
            paragraphs(&tb.paragraphs, f);
        }
        if let Some(c) = &d.caption {
            paragraphs(&c.paragraphs, f);
        }
    }
    fn ole(o: &OleShape, f: &mut dyn FnMut(Held<'_>)) {
        drawing(&o.drawing, f);
        if let Some(c) = &o.caption {
            paragraphs(&c.paragraphs, f);
        }
        if let Ok(id) = u16::try_from(o.bin_data_id) {
            f(Held::Bin(id));
        }
        if let Some(fb) = &o.chart_switch_fallback {
            ole(fb, f);
        }
    }
    fn shape(s: &ShapeObject, f: &mut dyn FnMut(Held<'_>)) {
        match s {
            ShapeObject::Picture(p) => {
                f(Held::Bin(p.image_attr.bin_data_id));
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
    fn controls(cs: &[Control], f: &mut dyn FnMut(Held<'_>)) {
        for c in cs {
            match c {
                Control::Picture(p) => {
                    f(Held::Bin(p.image_attr.bin_data_id));
                    if let Some(cap) = &p.caption {
                        paragraphs(&cap.paragraphs, f);
                    }
                }
                Control::Shape(s) => shape(s, f),
                Control::AutoNumber(n) => f(Held::Number(n)),
                // 파일에서는 캡션이 칸보다 앞에 온다.
                Control::Table(t) => {
                    if let Some(cap) = &t.caption {
                        paragraphs(&cap.paragraphs, f);
                    }
                    for cell in &t.cells {
                        paragraphs(&cell.paragraphs, f);
                    }
                }
                Control::Header(h) => paragraphs(&h.paragraphs, f),
                Control::Footer(h) => paragraphs(&h.paragraphs, f),
                Control::Footnote(n) => {
                    f(Held::Note(NoteKind::Foot, n.number));
                    paragraphs(&n.paragraphs, f);
                }
                Control::Endnote(n) => {
                    f(Held::Note(NoteKind::End, n.number));
                    paragraphs(&n.paragraphs, f);
                }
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
    fn paragraphs(ps: &[Paragraph], f: &mut dyn FnMut(Held<'_>)) {
        for p in ps {
            controls(&p.controls, f);
        }
    }

    controls(cs, f);
}

fn visit_bins(cs: &[Control], f: &mut dyn FnMut(u16)) {
    visit_held(cs, &mut |h| {
        if let Held::Bin(id) = h {
            f(id);
        }
    });
}

/// 문서의 모든 묶음 번호 참조.
fn bin_refs(core: &DocumentCore) -> Vec<(u16, RefAt)> {
    let doc = core.document();
    let mut out = Vec::new();
    for (s, section) in doc.sections.iter().enumerate() {
        for (p, para) in section.paragraphs.iter().enumerate() {
            visit_bins(&para.controls, &mut |id| out.push((id, RefAt::Para(s as u32, p as u32))));
        }
        for m in &section.section_def.master_pages {
            m.paragraphs.iter().for_each(|p| visit_bins(&p.controls, &mut |id| out.push((id, RefAt::Outside(s as u32)))));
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

/// hwp에서 그림 `target`을 지우면 내보낼 때 번호가 한 칸씩 당겨지는 참조들의 자리(계획 "잠금" 3). 가리키는 것이 그림이 아니면 빈 열.
pub(crate) fn renumbered_refs(core: &DocumentCore, target: &PicRef) -> Vec<RefAt> {
    resolve(core, target).map_or_else(|_| Vec::new(), |pic| renumbered_without(core, &[pic.image_attr.bin_data_id]))
}

/// 참조 `gone`(같은 번호를 두 번 쓰면 두 번 든다)이 사라지면 내보낼 때 번호가 당겨지는 참조들의 자리. 다른 곳에서도 쓰는 묶음은
/// 정리되지 않으므로 아무것도 당기지 않는다.
fn renumbered_without(core: &DocumentCore, gone: &[u16]) -> Vec<RefAt> {
    if gone.is_empty() {
        return Vec::new();
    }
    let refs = bin_refs(core);
    let count = |v: &mut dyn Iterator<Item = u16>, id: u16| v.filter(|x| *x == id).count();
    let pruned = |id: &u16| count(&mut refs.iter().map(|r| r.0), *id) <= count(&mut gone.iter().copied(), *id);
    let Some(first) = gone.iter().copied().filter(pruned).min() else { return Vec::new() };
    let mut out: Vec<RefAt> = refs.iter().filter(|(id, _)| *id > first && !pruned(id)).map(|(_, at)| *at).collect();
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
        if let Ok(Object::Box(_)) = object(&self.core, target) {
            // 글상자를 지우면 안에 든 그림도 함께 사라진다.
            let gone = host_para(&self.core, target.section, target.para, &target.cell).and_then(|p| p.controls.get(target.control as usize));
            return gone.map_or(Ok(()), |c| self.check_dropped(base, c));
        }
        self.open_when_renumbered(base, || renumbered_refs(&self.core, target))
    }

    /// `check_renumber`와 같은 검사를, 안에 든 그림까지 함께 사라지는 컨트롤에 한다.
    pub(crate) fn check_dropped(&self, base: &crate::preserve::PreserveBase, gone: &Control) -> Result<(), EngineError> {
        self.open_when_renumbered(base, || {
            let mut bins = Vec::new();
            visit_bins(std::slice::from_ref(gone), &mut |id| bins.push(id));
            renumbered_without(&self.core, &bins)
        })
    }

    /// `check_renumber`와 같은 검사를, 칸을 붙이거나 줄, 칸을 지워 사라지는 그림들에 한다. 붙이는 칸이 다시 쓰는 그림은 사라지지 않는다.
    pub(crate) fn check_replaced(&self, base: &crate::preserve::PreserveBase, cmd: &EditCmd) -> Result<(), EngineError> {
        let Some((gone, new)) = super::table::clip::replaced(&self.core, cmd) else { return Ok(()) };
        self.open_when_renumbered(base, || {
            let bins = |cells: &[&rhwp::model::table::Cell]| {
                let mut out = Vec::new();
                cells.iter().flat_map(|c| &c.paragraphs).for_each(|p| visit_bins(&p.controls, &mut |id| out.push(id)));
                out
            };
            let (mut gone, new) = (bins(&gone), bins(&new));
            gone.retain(|id| !new.contains(id));
            renumbered_without(&self.core, &gone)
        })
    }

    fn open_when_renumbered(
        &self,
        base: &crate::preserve::PreserveBase,
        refs: impl FnOnce() -> Vec<RefAt>,
    ) -> Result<(), EngineError> {
        if self.format != crate::protocol::DocFormat::Hwp {
            return Ok(());
        }
        for at in refs() {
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
        let pages: Vec<u32> = match find_rect(&mut self.core, r) {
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

    /// 글이 칸에 적힌 높이보다 높던 줄은 그림이 그 글을 넘긴 만큼만 자란다.
    #[test]
    fn a_row_grows_by_what_the_picture_adds() {
        let rows = |own: i64, need| Rows { sum: own + 282, own, need };
        let grown = |need, table, to, fitted| rows(282, need).grown(&rows(to, None), table, fitted);
        assert_eq!(grown(Some(1282), 2564, 3882, false), 2600);
        assert_eq!(grown(Some(1282), 2564, 1000, false), 0);
        // 글의 높이를 모르면 적힌 줄들의 합까지만 키운다. 앞서 그림에 맞춘 줄이면 자란 만큼이다.
        assert_eq!(grown(None, 2564, 3882, false), 1600);
        assert_eq!(grown(None, 2564, 3882, true), 3600);
        // 표의 높이가 줄들의 합이면 적힌 그대로다.
        assert_eq!(grown(Some(1282), 564, 3882, false), 3600);
        assert_eq!(rows(3882, Some(1282)).grown(&rows(1000, None), 5164, true), -2600);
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
