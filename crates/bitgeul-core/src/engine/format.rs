//! 글자·문단 모양과 스타일 명령(M3d, 계획서 "모양 모형").
//!
//! - 범위 규칙은 `DeleteRange`와 같다(같은 그릇, `start ≤ end`). 걸친 문단은 가장 안쪽 문단 번호
//!   `start..=end`다(`paras_in_range`). 글자 명령은 첫 문단 `start.offset..끝`, 가운데 문단 전부, 끝 문단
//!   `0..end.offset`에 입히고 빈 구간은 건너뛴다(`targets`). 문단 명령은 걸친 문단 전부다.
//! - 실행(`exec_targets`)은 이어진 문단 무리 하나를 한 번에 한다: 문서를 보는 검사(글꼴) → 문단마다
//!   `ParaSave` 잡기 → 편집 지도 `touch` → rhwp 부르기(본문 `*_native`, 칸 `*_by_path`) → 잡아 둔 것과
//!   견주어 `Executed`. rhwp 호출이 중간에 실패하면 이미 바꾼 문단을 되살리고 오류로 답한다.
//! - 잠긴 문단은 `DocEngine`(engine/mod.rs `exec_format`)이 걸러 낸다. 걸러 낸 자리에서 무리가 끊기므로
//!   열린 무리마다 `Applied` 하나다. 무리의 `forward`는 그 무리만 덮는 명령이어서 다시 하기(앞 명령을
//!   다시 실행)도 잠긴 문단을 건드리지 않는다.
//! - 되돌리기(`Undo::Restyle`)는 입히기 **전에** 갈무리한 모형 값(`LayoutSave`)을 그대로 되살린다: 모양을 입힐
//!   최상위 문단(칸이면 그 칸을 품은 최상위 문단) 전체와, 명령 때문에 줄 배치가 바뀐 다른 문단들의 줄 배치다.
//!   rhwp는 크기·줄 간격 따위를 입히면 그 문단을 다시 재고 뒤 문단들의 줄 세로 자리를 민다. 받은 파일의 줄 배치는
//!   한컴이 잰 값이라 rhwp가 다시 재어서는 같은 수가 나오지 않으므로, 되돌리기는 다시 재지 않고 잡아 둔 값을
//!   넣는다(그래야 되돌린 뒤 저장이 받은 바이트와 같다). 갈무리는 입힌 문단과 줄 배치가 실제로 바뀐 문단 것만
//!   남긴다. 같은 값이어서 기록하지 않는 명령(`Executed::Unchanged`)과 중간에 실패한 명령도 같은 길로 되살린다.
//! - `ApplyStyle`과 번호·글머리표·수준(`ParaProps.head`)은 `engine/style.rs`가 판단·실행한다(T3). 이 둘은
//!   문단마다 rhwp를 부르기 **전에** 지금 값과 견주어 같으면 그 문단을 건드리지 않는다(`plan_one`).

use rhwp::model::control::Control;
use rhwp::model::paragraph::{CellGrid, LineSeg, Paragraph, SpaceMetric};
use rhwp::model::table::Table;
use rhwp::{DocumentCore, HwpError};
use serde_json::{json, Map, Value};

use super::caret::{cmp_pos, same_container};
use super::cell;
use super::edit::{self, Applied, Undo};
use super::error::EngineError;
use super::journal::EditJournal;
use super::style;
use crate::protocol::{
    Align, CharProps, EditCmd, ErrorCode, HeadSet, LineSpacing, ParaProps, TextPos, FIXED_FONTS,
    INDENT_MAX_HU, LEVEL_MAX, LINE_PCT_MAX, MARGIN_MAX_HU, RATIO_MAX, RATIO_MIN, SIZE_MAX_HU,
    SIZE_MIN_HU, SPACING_MAX, SPACING_MIN,
};

/// rhwp 글자 모양의 언어 칸 수(자간·장평은 칸마다 같은 값을 넣는다).
const LANGS: usize = 7;

/// 모양 명령 전에 잡아 두는 문단 하나의 값. `at`은 그 문단의 처음(offset 0), `runs`는 문단 전체의
/// 글자 모양 구간 JSON(`get_char_shape_runs*` 그대로).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ParaSave {
    pub at: TextPos,
    pub runs: String,
    pub para_shape: u16,
    pub style: u8,
}

/// 모양 명령 하나의 되돌리기 값: 문단마다의 값(`ParaSave`, 무엇을 바꿨는지 견주기·시험 보기)과 입히기 전 모형
/// 갈무리(`LayoutSave`, 되돌리기는 이것으로 한다). 할 일이 없던 명령은 둘 다 비었다.
#[derive(Debug, Clone, PartialEq, Default)]
pub(crate) struct Saves {
    pub paras: Vec<ParaSave>,
    pub layout: Option<Box<LayoutSave>>,
}

impl std::ops::Deref for Saves {
    type Target = [ParaSave];
    fn deref(&self) -> &[ParaSave] {
        &self.paras
    }
}

/// 문단 하나의 줄 배치 값: 저장 줄(`line_segs`)과 rhwp가 줄을 다시 잴 때 함께 바꾸는 배치 표지들.
/// 직렬화에 쓰이는 것(`line_segs`·`source_line_seg_vertical_pos` 등)과 조판만 쓰는 표지를 모두 담는다.
#[derive(Debug, Clone, PartialEq)]
struct Frame {
    line_segs: Vec<LineSeg>,
    hwp3_saved_space_corrections: Vec<(u32, i16)>,
    layout_space_metrics: Vec<(u32, SpaceMetric)>,
    layout_object_projection: bool,
    layout_float_band: bool,
    layout_only_fill_lines: usize,
    source_line_seg_vertical_pos: Option<Vec<i32>>,
    rebuilt_source_line_frame: bool,
    layout_stored_first_origin: Option<i32>,
    layout_rebased_body_axis: bool,
    layout_cell_grid: Option<CellGrid>,
    stored_text_partition_dirty: bool,
    cell_format_vpos_dirty: bool,
    cell_vpos_reset: Option<bool>,
    stored_flow_shifted: bool,
    cell_lines_edited: bool,
}

impl Frame {
    fn of(p: &Paragraph) -> Frame {
        Frame {
            line_segs: p.line_segs.clone(),
            hwp3_saved_space_corrections: p.hwp3_saved_space_corrections.clone(),
            layout_space_metrics: p.layout_space_metrics.clone(),
            layout_object_projection: p.layout_object_projection,
            layout_float_band: p.layout_float_band,
            layout_only_fill_lines: p.layout_only_fill_lines,
            source_line_seg_vertical_pos: p.source_line_seg_vertical_pos.clone(),
            rebuilt_source_line_frame: p.rebuilt_source_line_frame,
            layout_stored_first_origin: p.layout_stored_first_origin,
            layout_rebased_body_axis: p.layout_rebased_body_axis,
            layout_cell_grid: p.layout_cell_grid,
            stored_text_partition_dirty: p.stored_text_partition_dirty,
            cell_format_vpos_dirty: p.cell_format_vpos_dirty,
            cell_vpos_reset: p.cell_vpos_reset,
            stored_flow_shifted: p.stored_flow_shifted,
            cell_lines_edited: p.cell_lines_edited,
        }
    }

    /// `Frame::of`와 같은 값인가(잡지 않고 견준다: 구역 전체를 볼 때 줄 배치를 베끼지 않게).
    fn same(&self, p: &Paragraph) -> bool {
        self.line_segs == p.line_segs
            && self.hwp3_saved_space_corrections == p.hwp3_saved_space_corrections
            && self.layout_space_metrics == p.layout_space_metrics
            && self.layout_object_projection == p.layout_object_projection
            && self.layout_float_band == p.layout_float_band
            && self.layout_only_fill_lines == p.layout_only_fill_lines
            && self.source_line_seg_vertical_pos == p.source_line_seg_vertical_pos
            && self.rebuilt_source_line_frame == p.rebuilt_source_line_frame
            && self.layout_stored_first_origin == p.layout_stored_first_origin
            && self.layout_rebased_body_axis == p.layout_rebased_body_axis
            && self.layout_cell_grid == p.layout_cell_grid
            && self.stored_text_partition_dirty == p.stored_text_partition_dirty
            && self.cell_format_vpos_dirty == p.cell_format_vpos_dirty
            && self.cell_vpos_reset == p.cell_vpos_reset
            && self.stored_flow_shifted == p.stored_flow_shifted
            && self.cell_lines_edited == p.cell_lines_edited
    }

    fn put(&self, p: &mut Paragraph) {
        let f = self.clone();
        p.line_segs = f.line_segs;
        p.hwp3_saved_space_corrections = f.hwp3_saved_space_corrections;
        p.layout_space_metrics = f.layout_space_metrics;
        p.layout_object_projection = f.layout_object_projection;
        p.layout_float_band = f.layout_float_band;
        p.layout_only_fill_lines = f.layout_only_fill_lines;
        p.source_line_seg_vertical_pos = f.source_line_seg_vertical_pos;
        p.rebuilt_source_line_frame = f.rebuilt_source_line_frame;
        p.layout_stored_first_origin = f.layout_stored_first_origin;
        p.layout_rebased_body_axis = f.layout_rebased_body_axis;
        p.layout_cell_grid = f.layout_cell_grid;
        p.stored_text_partition_dirty = f.stored_text_partition_dirty;
        p.cell_format_vpos_dirty = f.cell_format_vpos_dirty;
        p.cell_vpos_reset = f.cell_vpos_reset;
        p.stored_flow_shifted = f.stored_flow_shifted;
        p.cell_lines_edited = f.cell_lines_edited;
    }
}

/// 모양 명령 전 구역 모형 갈무리. `hosts`는 모양을 입힐 최상위 문단들(이어진 무리, 칸이면 그 칸을 품은 문단 하나)의
/// 입히기 전 값 전체, `frames`는 그 밖의 문단 가운데 명령 때문에 줄 배치가 바뀐 문단들의 입히기 전 줄 배치다.
/// `count`는 잡을 때 구역의 문단 수(되살릴 때 같아야 한다).
#[derive(Clone)]
pub(crate) struct LayoutSave {
    section: u32,
    count: usize,
    hosts: Vec<(usize, Paragraph)>,
    frames: Vec<(usize, Frame)>,
}

impl std::fmt::Debug for LayoutSave {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let hosts: Vec<usize> = self.hosts.iter().map(|(i, _)| *i).collect();
        let frames: Vec<usize> = self.frames.iter().map(|(i, _)| *i).collect();
        f.debug_struct("LayoutSave")
            .field("section", &self.section)
            .field("count", &self.count)
            .field("hosts", &hosts)
            .field("frames", &frames)
            .finish()
    }
}

impl PartialEq for LayoutSave {
    fn eq(&self, o: &Self) -> bool {
        // rhwp `Paragraph`는 `PartialEq`가 없다. 시험 보기에만 쓰이므로 `Debug` 글로 견준다.
        self.section == o.section
            && self.count == o.count
            && self.frames == o.frames
            && self.hosts.len() == o.hosts.len()
            && self.hosts.iter().zip(&o.hosts).all(|(a, b)| a.0 == b.0 && format!("{:?}", a.1) == format!("{:?}", b.1))
    }
}

/// 모양을 입히는 동안의 갈무리: 입히기 전 `hosts`와 구역 모든 문단의 줄 배치(입힌 뒤 견주어 바뀐 것만 남긴다).
struct Pending {
    section: u32,
    count: usize,
    hosts: Vec<(usize, Paragraph)>,
    before: Vec<Frame>,
}

impl Pending {
    /// 구역 `section`의 최상위 문단 `first..=last`를 모양 대상으로 잡는다. 미뤄 둔 칸 줄 자리는 먼저 맞춘다
    /// (`document_mut`가 rhwp `flush_cell_format_vpos`를 부른다).
    fn begin(core: &mut DocumentCore, section: u32, first: usize, last: usize) -> Result<Pending, EngineError> {
        let sec = core.document_mut().sections.get(section as usize).ok_or_else(EngineError::bad_position)?;
        let hosts = sec
            .paragraphs
            .get(first..=last)
            .ok_or_else(EngineError::bad_position)?
            .iter()
            .enumerate()
            .map(|(k, p)| (first + k, p.clone()))
            .collect();
        let before = sec.paragraphs.iter().map(Frame::of).collect();
        Ok(Pending { section, count: sec.paragraphs.len(), hosts, before })
    }

    /// 입힌 뒤: 대상 밖 문단 가운데 줄 배치가 바뀐 것만 남긴다.
    fn finish(self, core: &mut DocumentCore) -> LayoutSave {
        let Pending { section, count, hosts, before } = self;
        let (first, last) = (hosts.first().map_or(0, |h| h.0), hosts.last().map_or(0, |h| h.0));
        let frames = match core.document_mut().sections.get(section as usize) {
            Some(sec) if sec.paragraphs.len() == count => before
                .into_iter()
                .zip(&sec.paragraphs)
                .enumerate()
                .filter(|(i, (f, p))| !(first..=last).contains(i) && !f.same(p))
                .map(|(i, (f, _))| (i, f))
                .collect(),
            // 문단 수가 바뀌는 모양 명령은 없다. 그래도 바뀌었으면 모두 둔다(되살리기가 문단 수를 보고 거절한다).
            _ => before.into_iter().enumerate().filter(|(i, _)| !(first..=last).contains(i)).collect(),
        };
        LayoutSave { section, count, hosts, frames }
    }
}

impl LayoutSave {
    /// 잡아 둔 값을 되살린다: 대상 문단은 통째로(표는 rhwp가 상자 주소로 기억하는 것이 있어 상자를 그대로 두고 안만
    /// 바꾼다), 그 밖의 문단은 줄 배치만. 그다음 rhwp 파생 상태(스타일 해석·문단 조합)를 줄을 다시 재지 않고 맞춘다
    /// (`refresh_section_native`, 배치 안이면 쪽 나누기는 배치 끝에서). 문단 수가 다르면 아무것도 바꾸지 않고 Err.
    fn put(&self, core: &mut DocumentCore) -> Result<(), EngineError> {
        let sec = core.document_mut().sections.get_mut(self.section as usize).ok_or_else(EngineError::bad_position)?;
        if sec.paragraphs.len() != self.count {
            return Err(EngineError::edit_failed("되돌리기: 모양 명령 뒤 문단 수가 다름"));
        }
        for (i, saved) in &self.hosts {
            if let Some(live) = sec.paragraphs.get_mut(*i) {
                put_paragraph(live, saved);
            }
        }
        for (i, f) in &self.frames {
            if let Some(live) = sec.paragraphs.get_mut(*i) {
                f.put(live);
            }
        }
        sec.raw_stream = None;
        core.refresh_section_native(self.section as usize).map_err(rhwp_err("되돌리기: 구역 다시 맞추기"))
    }
}

/// `live`를 `saved` 값으로 바꾸되 표 상자(`Box<Table>`)는 `live` 것을 그대로 쓴다(안쪽 표까지).
fn put_paragraph(live: &mut Paragraph, saved: &Paragraph) {
    let mut fresh = saved.clone();
    let mut old = std::mem::take(&mut live.controls);
    for (n, o) in fresh.controls.iter_mut().zip(old.iter_mut()) {
        if let (Control::Table(nt), Control::Table(ot)) = (n, o) {
            put_table(ot, nt);
            std::mem::swap(nt, ot);
        }
    }
    *live = fresh;
}

/// `live` 상자에 `saved` 값을 넣는다. 안쪽 표 상자는 `live` 것을 옮겨 쓴다. `saved`에는 쓰지 않을 값이 남는다.
fn put_table(live: &mut Table, saved: &mut Table) {
    for (sc, lc) in saved.cells.iter_mut().zip(live.cells.iter_mut()) {
        for (sp, lp) in sc.paragraphs.iter_mut().zip(lc.paragraphs.iter_mut()) {
            for (n, o) in sp.controls.iter_mut().zip(lp.controls.iter_mut()) {
                if let (Control::Table(nt), Control::Table(ot)) = (n, o) {
                    put_table(ot, nt);
                    std::mem::swap(nt, ot);
                }
            }
        }
    }
    std::mem::swap(live, saved);
}

/// 모양 명령을 실행해 보니 문서가 바뀌었는가. `Unchanged`면 기록하지 않고 수정 번호도 올리지 않는다.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Executed {
    Changed,
    Unchanged,
}

/// 모양을 입힐 문단 하나. `pos`는 문단 처음(offset 0), `span`은 글자 명령의 `[s, e)`(문단 명령은 `(0, 0)`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Target {
    pub pos: TextPos,
    pub span: (u32, u32),
}

pub(crate) fn is_format_cmd(cmd: &EditCmd) -> bool {
    matches!(cmd, EditCmd::FormatChars { .. } | EditCmd::FormatParas { .. } | EditCmd::ApplyStyle { .. })
}

fn bad_args(code: ErrorCode) -> EngineError {
    EngineError::new(code, "모양 값이 범위 밖이거나 비었음")
}

/// `#rrggbb`(소문자).
fn color_ok(c: &str) -> bool {
    c.len() == 7
        && c.starts_with('#')
        && c[1..].bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

/// 글자 값 검사(문서를 보지 않는다). 모두 None이거나 범위 밖이면 `BadArgs`.
pub(crate) fn check_char_props(p: &CharProps) -> Result<(), ErrorCode> {
    if *p == CharProps::default() {
        return Err(ErrorCode::BadArgs);
    }
    let ok = p.font.as_ref().is_none_or(|f| !f.trim().is_empty())
        && p.size.is_none_or(|s| (SIZE_MIN_HU..=SIZE_MAX_HU).contains(&s))
        && p.color.as_deref().is_none_or(color_ok)
        && p.spacing.is_none_or(|s| (SPACING_MIN..=SPACING_MAX).contains(&s))
        && p.ratio.is_none_or(|r| (RATIO_MIN..=RATIO_MAX).contains(&r));
    if ok {
        Ok(())
    } else {
        Err(ErrorCode::BadArgs)
    }
}

/// 문단 값 검사(문서를 보지 않는다). 모두 None이거나 범위 밖이면 `BadArgs`.
pub(crate) fn check_para_props(p: &ParaProps) -> Result<(), ErrorCode> {
    if *p == ParaProps::default() {
        return Err(ErrorCode::BadArgs);
    }
    let margin = |v: Option<i32>| v.is_none_or(|v| (0..=MARGIN_MAX_HU).contains(&v));
    let ok = p.line_spacing.is_none_or(|l| match l {
        LineSpacing::Percent(n) => n <= LINE_PCT_MAX,
        LineSpacing::Fixed(hu) => hu <= SIZE_MAX_HU,
    }) && p.indent.is_none_or(|v| (-INDENT_MAX_HU..=INDENT_MAX_HU).contains(&v))
        && margin(p.margin_left)
        && margin(p.margin_right)
        && margin(p.space_before)
        && margin(p.space_after)
        && p.head.is_none_or(|h| !matches!(h, HeadSet::Level(n) if n >= LEVEL_MAX));
    if ok {
        Ok(())
    } else {
        Err(ErrorCode::BadArgs)
    }
}

/// 모양 명령의 문서를 보지 않는 검사: 범위 규칙(같은 그릇, `start ≤ end`)은 `BAD_POSITION`, 값은 `BAD_ARGS`.
pub(crate) fn precheck(cmd: &EditCmd) -> Result<(), EngineError> {
    let range = |start: &TextPos, end: &TextPos| {
        if same_container(start, end) && cmp_pos(start, end).is_le() {
            Ok(())
        } else {
            Err(EngineError::bad_position())
        }
    };
    match cmd {
        EditCmd::FormatChars { start, end, props } => {
            range(start, end)?;
            check_char_props(props).map_err(bad_args)
        }
        EditCmd::FormatParas { start, end, props } => {
            range(start, end)?;
            check_para_props(props).map_err(bad_args)
        }
        // 스타일 id가 문서에 있는지는 잠금 뒤에 본다(`check_doc`).
        EditCmd::ApplyStyle { start, end, .. } => range(start, end),
        _ => Ok(()),
    }
}

/// 가장 안쪽 문단 번호(본문이면 최상위 문단, 칸이면 마지막 칸 단계의 문단).
fn leaf(p: &TextPos) -> u32 {
    p.cell.last().map_or(p.para, |s| s.para)
}

/// 같은 그릇의 문단 `para`, 글자 `offset`.
fn with_leaf(p: &TextPos, para: u32, offset: u32) -> TextPos {
    let mut q = TextPos { offset, ..p.clone() };
    match q.cell.last_mut() {
        Some(s) => s.para = para,
        None => q.para = para,
    }
    q
}

/// 범위가 걸친 문단들의 처음 자리(offset 0), 문서 차례. 같은 그릇의 범위만 온다(`precheck`).
pub(crate) fn paras_in_range(_core: &DocumentCore, start: &TextPos, end: &TextPos) -> Vec<TextPos> {
    (leaf(start)..=leaf(end)).map(|p| with_leaf(start, p, 0)).collect()
}

/// 모양 명령이 입힐 문단들(문서 차례). 글자 명령은 빈 구간 문단을 뺀다. 위치 검사를 마친 명령만 온다.
pub(crate) fn targets(core: &DocumentCore, cmd: &EditCmd) -> Result<Vec<Target>, EngineError> {
    match cmd {
        EditCmd::FormatChars { start, end, .. } => {
            let (first, last) = (leaf(start), leaf(end));
            let mut out = Vec::new();
            for pos in paras_in_range(core, start, end) {
                let p = leaf(&pos);
                let len = edit::container_len(core, &pos)?.1;
                let s = if p == first { start.offset } else { 0 };
                let e = if p == last { end.offset } else { len };
                if s < e {
                    out.push(Target { pos, span: (s, e) });
                }
            }
            Ok(out)
        }
        EditCmd::FormatParas { start, end, .. } | EditCmd::ApplyStyle { start, end, .. } => {
            Ok(paras_in_range(core, start, end).into_iter().map(|pos| Target { pos, span: (0, 0) }).collect())
        }
        _ => Ok(Vec::new()),
    }
}

/// 이 문서에서 글꼴을 바꿔도 되는가. `base`는 그 문서의 `PreserveBase.font_addable`(hwp는 늘 참)이다.
/// 시험은 `set_font_addable_for_test`로 이 스레드에서만 바꿔 끼울 수 있고, 끼워 두었으면 그 값이 앞선다.
pub(crate) fn base_font_addable(base: bool) -> bool {
    #[cfg(feature = "testkit")]
    if let Some(v) = FONT_ADDABLE_FOR_TEST.with(std::cell::Cell::get) {
        return v;
    }
    base
}

#[cfg(feature = "testkit")]
thread_local! {
    static FONT_ADDABLE_FOR_TEST: std::cell::Cell<Option<bool>> = const { std::cell::Cell::new(None) };
}

/// 시험용: 이 스레드의 `base_font_addable()` 값을 바꿔 끼운다(None이면 자리 함수 그대로).
#[cfg(feature = "testkit")]
#[doc(hidden)]
pub fn set_font_addable_for_test(v: Option<bool>) {
    FONT_ADDABLE_FOR_TEST.with(|c| c.set(v));
}

/// 글꼴 후보인가: 문서 한글 칸(`font_faces[0]`)에 있거나 고정 목록(`FIXED_FONTS`)에 있다.
pub(crate) fn font_known(core: &DocumentCore, name: &str) -> bool {
    FIXED_FONTS.contains(&name)
        || core.document().doc_info.font_faces.first().is_some_and(|l| l.iter().any(|f| f.name == name))
}

/// 문서를 보는 검사(바꾸기 전). 글꼴을 바꿀 수 없는 문서(`font_addable`이 거짓)면 글꼴 바꾸기 전부가
/// `FONT_NOT_ALLOWED`다(문서에 있는 이름이어도: hwpx fontface의 빈 언어 칸에 rhwp가 같은 이름을 새로 넣어
/// 머리 병합이 거절된다, T6 확인). 바꿀 수 있으면 글꼴 후보에 없을 때 `FONT_NOT_FOUND`.
/// 스타일은 문서의 문단 스타일이어야 하고(`STYLE_NOT_FOUND`), 글머리표·번호는 문서에 그 모양이 있어야 한다
/// (`NO_BULLET`·`NO_NUMBERING`, `style.rs`).
fn check_doc(core: &DocumentCore, cmd: &EditCmd, font_addable: bool) -> Result<(), EngineError> {
    match cmd {
        EditCmd::ApplyStyle { style, .. } => return style::check_style(core, *style),
        EditCmd::FormatParas { props: ParaProps { head: Some(h), .. }, .. } => return style::check_head(core, *h),
        _ => {}
    }
    if let EditCmd::FormatChars { props: CharProps { font: Some(name), .. }, .. } = cmd {
        if !base_font_addable(font_addable) {
            return Err(EngineError::new(ErrorCode::FontNotAllowed, format!("글꼴을 바꿀 수 없는 문서: {name}")));
        }
        if !font_known(core, name) {
            return Err(EngineError::new(ErrorCode::FontNotFound, format!("모르는 글꼴: {name}")));
        }
    }
    Ok(())
}

fn align_name(a: Align) -> &'static str {
    match a {
        Align::Left => "left",
        Align::Center => "center",
        Align::Right => "right",
        Align::Justify => "justify",
        Align::Distribute => "distribute",
        Align::Split => "split",
    }
}

/// rhwp `apply_char_format*`에 줄 JSON(document_core/helpers.rs `parse_char_shape_mods`의 키).
fn char_json(p: &CharProps) -> String {
    let mut m = Map::new();
    if let Some(v) = &p.font {
        m.insert("fontName".into(), json!(v));
    }
    if let Some(v) = p.size {
        m.insert("fontSize".into(), json!(v));
    }
    if let Some(v) = p.bold {
        m.insert("bold".into(), json!(v));
    }
    if let Some(v) = p.italic {
        m.insert("italic".into(), json!(v));
    }
    if let Some(v) = p.underline {
        m.insert("underline".into(), json!(v));
    }
    if let Some(v) = &p.color {
        m.insert("textColor".into(), json!(v));
    }
    if let Some(v) = p.spacing {
        m.insert("spacings".into(), json!(vec![v; LANGS]));
    }
    if let Some(v) = p.ratio {
        m.insert("ratios".into(), json!(vec![v; LANGS]));
    }
    Value::Object(m).to_string()
}

/// rhwp `apply_para_format*`에 줄 키(helpers.rs `parse_para_shape_mods`). `head`는 문단마다 다르므로
/// 빼고(`plan_one`이 `style::head_json`으로 더한다).
fn para_keys(p: &ParaProps) -> Map<String, Value> {
    let mut m = Map::new();
    if let Some(a) = p.align {
        m.insert("alignment".into(), json!(align_name(a)));
    }
    if let Some(l) = p.line_spacing {
        let (v, kind) = match l {
            LineSpacing::Percent(n) => (n, "Percent"),
            LineSpacing::Fixed(hu) => (hu, "Fixed"),
        };
        m.insert("lineSpacing".into(), json!(v));
        m.insert("lineSpacingType".into(), json!(kind));
    }
    for (key, v) in [
        ("indent", p.indent),
        ("marginLeft", p.margin_left),
        ("marginRight", p.margin_right),
        ("spacingBefore", p.space_before),
        ("spacingAfter", p.space_after),
    ] {
        if let Some(v) = v {
            m.insert(key.into(), json!(v));
        }
    }
    m
}

fn rhwp_err(what: &'static str) -> impl Fn(HwpError) -> EngineError {
    move |e| EngineError::edit_failed(format!("{what}: {e}"))
}

/// rhwp 칸 길 `(control, cell, para)`.
fn path_of(pos: &TextPos) -> Vec<(usize, usize, usize)> {
    pos.cell.iter().map(|s| (s.control as usize, s.cell as usize, s.para as usize)).collect()
}

/// `pos`가 가리키는 문단(본문 또는 칸 길 끝). 없으면 `BAD_POSITION`.
pub(crate) fn paragraph<'a>(core: &'a DocumentCore, pos: &TextPos) -> Result<&'a Paragraph, EngineError> {
    if !pos.cell.is_empty() {
        return cell::cell_paragraph(core, pos);
    }
    core.document()
        .sections
        .get(pos.section as usize)
        .and_then(|s| s.paragraphs.get(pos.para as usize))
        .ok_or_else(EngineError::bad_position)
}

/// 문단 하나의 지금 값.
fn capture(core: &mut DocumentCore, at: &TextPos) -> Result<ParaSave, EngineError> {
    let p = paragraph(core, at)?;
    let (len, para_shape, style) = (p.char_offsets.len(), p.para_shape_id, p.style_id);
    let (sec, parent) = (at.section as usize, at.para as usize);
    let runs = if at.cell.is_empty() {
        core.get_char_shape_runs_native(sec, parent, 0, len)
    } else {
        core.get_char_shape_runs_in_cell_by_path_native(sec, parent, &path_of(at), 0, len)
    }
    .map_err(rhwp_err("모양 구간 잡기"))?;
    Ok(ParaSave { at: at.clone(), runs, para_shape, style })
}

/// 편집 지도를 처음이면 항등으로 만든다(본문은 구역, 칸은 구역과 그 칸 목록).
fn touch(core: &DocumentCore, journal: &mut EditJournal, at: &TextPos) -> Result<(), EngineError> {
    if at.cell.is_empty() {
        edit::touch(core, journal, at.section)
    } else {
        cell::touch(core, journal, at)
    }
}

/// 문단 하나에 할 일: rhwp에 줄 JSON(스타일은 빈 글), 지금 값과 같아 할 일이 없으면 None.
/// 글자 명령과 머리 없는 문단 명령은 늘 부르고(T2: 부른 뒤 견준다), 스타일과 머리는 부르기 전에 견준다.
fn plan_one(core: &DocumentCore, cmd: &EditCmd, t: &Target, shared: &str) -> Result<Option<String>, EngineError> {
    match cmd {
        EditCmd::ApplyStyle { style, .. } => {
            Ok((!style::style_same(paragraph(core, &t.pos)?, *style)).then(String::new))
        }
        EditCmd::FormatParas { props: props @ ParaProps { head: Some(h), .. }, .. } => {
            let mut m = para_keys(props);
            m.extend(style::head_json(core, paragraph(core, &t.pos)?, *h));
            Ok((!m.is_empty()).then(|| Value::Object(m).to_string()))
        }
        _ => Ok(Some(shared.to_owned())),
    }
}

/// 문단 하나에 명령을 입힌다.
fn apply_one(core: &mut DocumentCore, cmd: &EditCmd, t: &Target, json: &str) -> Result<(), EngineError> {
    if let EditCmd::ApplyStyle { style: id, .. } = cmd {
        return style::apply_style(core, t, *id);
    }
    let (sec, parent, path) = (t.pos.section as usize, t.pos.para as usize, path_of(&t.pos));
    let (s, e) = (t.span.0 as usize, t.span.1 as usize);
    let body = path.is_empty();
    match cmd {
        EditCmd::FormatChars { .. } if body => core.apply_char_format_native(sec, parent, s, e, json),
        EditCmd::FormatChars { .. } => core.apply_char_format_in_cell_by_path(sec, parent, &path, s, e, json),
        EditCmd::FormatParas { .. } if body => core.apply_para_format_native(sec, parent, json),
        EditCmd::FormatParas { .. } => core.apply_para_format_in_cell_by_path(sec, parent, &path, json),
        _ => return Err(EngineError::bad_position()),
    }
    .map(drop)
    .map_err(rhwp_err("모양 입히기"))
}

/// 이어진 문단 무리(`targets`, 비지 않음)만 덮는 명령. 글자 명령은 첫 문단 `span.0`부터 끝 문단 `span.1`까지.
fn forward_of(cmd: &EditCmd, targets: &[Target]) -> EditCmd {
    let (Some(first), Some(last)) = (targets.first(), targets.last()) else {
        return cmd.clone();
    };
    let start = TextPos { offset: first.span.0, ..first.pos.clone() };
    let end = TextPos { offset: last.span.1, ..last.pos.clone() };
    match cmd {
        EditCmd::FormatChars { props, .. } => EditCmd::FormatChars { start, end, props: props.clone() },
        EditCmd::FormatParas { props, .. } => EditCmd::FormatParas { start, end, props: props.clone() },
        EditCmd::ApplyStyle { style, .. } => EditCmd::ApplyStyle { start, end, style: *style },
        other => other.clone(),
    }
}

/// 명령의 결과 커서: 범위 끝.
fn caret_of(cmd: &EditCmd) -> TextPos {
    match cmd {
        EditCmd::FormatChars { end, .. } | EditCmd::FormatParas { end, .. } | EditCmd::ApplyStyle { end, .. } => {
            end.clone()
        }
        other => edit::start_pos(other),
    }
}

/// 이어진 문단 무리 하나에 모양 명령을 입힌다(잠금은 부르는 쪽이 이미 걸렀다). 무리가 비면 할 일이 없다.
/// `font_addable`은 그 문서의 `PreserveBase.font_addable`이다. 결과 `Applied.forward`는 이 무리만 덮는 명령, 역연산은 `Undo::Restyle`.
pub(crate) fn exec_targets(
    core: &mut DocumentCore,
    journal: &mut EditJournal,
    cmd: &EditCmd,
    targets: &[Target],
    font_addable: bool,
) -> Result<(Applied, Executed), EngineError> {
    let forward = forward_of(cmd, targets);
    let caret = caret_of(&forward);
    let (Some(first), Some(last)) = (targets.first(), targets.last()) else {
        let undo = Undo::Restyle { saves: Saves::default() };
        return Ok((Applied { forward, undo, caret }, Executed::Unchanged));
    };
    check_doc(core, cmd, font_addable)?;
    let shared = match cmd {
        EditCmd::FormatChars { props, .. } => char_json(props),
        EditCmd::FormatParas { props, .. } => Value::Object(para_keys(props)).to_string(),
        EditCmd::ApplyStyle { .. } => String::new(),
        _ => return Err(EngineError::bad_position()),
    };
    let jobs = targets.iter().map(|t| plan_one(core, cmd, t, &shared)).collect::<Result<Vec<_>, _>>()?;
    if jobs.iter().all(Option::is_none) {
        // 모두 이미 그 값이다. 모형도 편집 지도도 건드리지 않는다.
        let undo = Undo::Restyle { saves: Saves::default() };
        return Ok((Applied { forward, undo, caret }, Executed::Unchanged));
    }
    let saves = targets.iter().map(|t| capture(core, &t.pos)).collect::<Result<Vec<_>, _>>()?;
    touch(core, journal, &first.pos)?;
    // 대상은 한 그릇 안의 이어진 문단이다: 본문이면 최상위 문단 first..=last, 칸이면 그 칸을 품은 최상위 문단 하나.
    let pending = Pending::begin(core, first.pos.section, first.pos.para as usize, last.pos.para as usize)?;
    for (t, job) in targets.iter().zip(&jobs) {
        let Some(json) = job else { continue };
        if let Err(e) = apply_one(core, cmd, t, json) {
            // 이미 바꾼 문단(일부 바뀌었을 수 있다)과 그 때문에 줄 배치가 바뀐 문단을 입히기 전으로 되살린다.
            if let Err(re) = pending.finish(core).put(core) {
                eprintln!("빛글: 실패한 모양 입히기 되살리기 실패: {}", re.detail);
            }
            return Err(e);
        }
    }
    let layout = pending.finish(core);
    let mut executed = Executed::Unchanged;
    for s in &saves {
        if capture(core, &s.at)? != *s {
            executed = Executed::Changed;
            break;
        }
    }
    if executed == Executed::Unchanged {
        // 값은 같지만 rhwp가 줄 배치를 다시 쟀을 수 있다(크기 같은 값 등). 기록하지 않으므로 모형도 입히기 전으로.
        layout.put(core)?;
    }
    let saves = Saves { paras: saves, layout: Some(Box::new(layout)) };
    Ok((Applied { forward, undo: Undo::Restyle { saves }, caret }, executed))
}

/// 잠금을 보지 않고 명령 전체를 실행한다(다시 하기·실패 뒤 다시 맞추기, `edit::exec`·`cell::exec`가 부른다).
/// 다시 하는 명령은 이미 열린 무리만 덮는다(`exec_targets`의 `forward`).
pub(crate) fn exec_plain(
    core: &mut DocumentCore,
    journal: &mut EditJournal,
    cmd: &EditCmd,
) -> Result<Applied, EngineError> {
    precheck(cmd)?;
    let all = targets(core, cmd)?;
    // 다시 하기·되맞추기: 이미 받은 명령이므로 글꼴 검사는 `true`로 지나간다.
    exec_targets(core, journal, cmd, &all, true).map(|(a, _)| a)
}

/// 잡아 둔 문단 값으로 되살린다(거꾸로 차례, 지금 값과 다른 것만). 모형 갈무리(`LayoutSave`)를 쓸 수 없을 때만
/// 쓰는 길이다(줄 배치는 rhwp가 다시 잰 값이 된다).
fn restore(core: &mut DocumentCore, saves: &[ParaSave]) -> Result<(), EngineError> {
    for s in saves.iter().rev() {
        let now = capture(core, &s.at)?;
        if now == *s {
            continue;
        }
        let (sec, parent, path) = (s.at.section as usize, s.at.para as usize, path_of(&s.at));
        let body = path.is_empty();
        if now.runs != s.runs {
            let len = paragraph(core, &s.at)?.char_offsets.len();
            if body {
                core.set_char_shape_runs_native(sec, parent, 0, len, &s.runs)
            } else {
                core.set_char_shape_runs_in_cell_by_path_native(sec, parent, &path, 0, len, &s.runs)
            }
            .map_err(rhwp_err("되돌리기: 글자 모양 구간"))?;
        }
        let style_changed = now.style != s.style;
        if style_changed {
            // 스타일 id는 rhwp에 되살리는 길이 없어 모형을 직접 고친다. 화면은 아래 문단 모양 되살리기가 다시 짠다.
            set_style_id(core, &s.at, s.style)?;
        }
        if now.para_shape != s.para_shape || style_changed {
            if body {
                core.set_para_shape_id_native(sec, parent, s.para_shape)
            } else {
                core.set_cell_para_shape_id_by_path(sec, parent, &path, s.para_shape)
            }
            .map_err(rhwp_err("되돌리기: 문단 모양"))?;
        }
    }
    Ok(())
}

/// 문단 스타일 id를 모형에서 직접 바꾼다.
fn set_style_id(core: &mut DocumentCore, at: &TextPos, style: u8) -> Result<(), EngineError> {
    let doc = core.document_mut();
    let section = doc.sections.get_mut(at.section as usize).ok_or_else(EngineError::bad_position)?;
    let mut p = section.paragraphs.get_mut(at.para as usize).ok_or_else(EngineError::bad_position)?;
    for step in &at.cell {
        let Some(Control::Table(t)) = p.controls.get_mut(step.control as usize) else {
            return Err(EngineError::bad_position());
        };
        p = t
            .cells
            .get_mut(step.cell as usize)
            .and_then(|c| c.paragraphs.get_mut(step.para as usize))
            .ok_or_else(EngineError::bad_position)?;
    }
    p.style_id = style;
    section.raw_stream = None;
    Ok(())
}

/// `Undo::Restyle` 실행: 입히기 전에 잡아 둔 모형 값(`LayoutSave`)으로 되살린다. 갈무리가 없거나 문단 수가 달라 쓸 수
/// 없으면 문단마다 잡아 둔 구간·문단 모양 id·스타일 id로 되살린다. 커서는 첫 문단 처음.
pub(crate) fn undo_restyle(
    core: &mut DocumentCore,
    journal: &mut EditJournal,
    saves: &Saves,
) -> Result<TextPos, EngineError> {
    let Some(first) = saves.first() else {
        return Err(EngineError::edit_failed("되돌리기: 빈 모양 기록"));
    };
    touch(core, journal, &first.at)?;
    match saves.layout.as_deref().map(|l| l.put(core)) {
        Some(Ok(())) => {}
        Some(Err(e)) => {
            eprintln!("빛글: 모양 되돌리기 갈무리를 쓸 수 없음(문단 값으로 되살림): {}", e.detail);
            restore(core, saves)?;
        }
        None => restore(core, saves)?,
    }
    Ok(first.at.clone())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn char_props_ranges() {
        assert_eq!(check_char_props(&CharProps::default()), Err(ErrorCode::BadArgs));
        let ok = CharProps { size: Some(SIZE_MIN_HU), ratio: Some(RATIO_MAX), color: Some("#0a0b0c".into()), ..Default::default() };
        assert_eq!(check_char_props(&ok), Ok(()));
        for bad in ["#0A0B0C", "0a0b0c0", "#0a0b0", "#0a0b0g"] {
            let p = CharProps { color: Some(bad.into()), ..Default::default() };
            assert_eq!(check_char_props(&p), Err(ErrorCode::BadArgs), "{bad}");
        }
    }

    #[test]
    fn para_props_ranges() {
        assert_eq!(check_para_props(&ParaProps::default()), Err(ErrorCode::BadArgs));
        let lvl = |n| ParaProps { head: Some(HeadSet::Level(n)), ..Default::default() };
        assert_eq!(check_para_props(&lvl(LEVEL_MAX - 1)), Ok(()));
        assert_eq!(check_para_props(&lvl(LEVEL_MAX)), Err(ErrorCode::BadArgs));
        let fixed = ParaProps { line_spacing: Some(LineSpacing::Fixed(SIZE_MAX_HU)), ..Default::default() };
        assert_eq!(check_para_props(&fixed), Ok(()));
    }

    /// 갈무리는 문서 크기에 비례하지 않는다: 120쪽(1,200문단) 문서에서 200문단 굵게는 대상 200문단만 잡고 다른 문단의
    /// 줄 배치는 남기지 않는다. 크기는 줄 배치가 바뀐 뒤 문단만 남긴다.
    #[test]
    fn layout_save_keeps_only_changed() {
        use super::super::DocEngine;
        let mut e = DocEngine::open(&crate::testkit::hwp_fixture(120)).unwrap();
        let n = e.core.document().sections[0].paragraphs.len();
        assert!(n >= 1_000, "{n}");
        let at = |para| TextPos { section: 0, para, offset: 0, cell: Vec::new() };
        let saved = |e: &mut DocEngine, cmd: &EditCmd| {
            let all = targets(&e.core, cmd).unwrap();
            e.core.begin_batch_native().unwrap();
            let (a, _) = exec_targets(&mut e.core, &mut e.journal, cmd, &all, true).unwrap();
            e.core.end_batch_native().unwrap();
            let Undo::Restyle { saves } = a.undo else { panic!("모양 역연산") };
            *saves.layout.expect("갈무리")
        };
        let bold = EditCmd::FormatChars {
            start: at(0),
            end: TextPos { offset: 3, ..at(199) },
            props: CharProps { bold: Some(true), ..Default::default() },
        };
        let l = saved(&mut e, &bold);
        assert_eq!((l.hosts.len(), l.frames.len()), (200, 0), "굵게");
        let size = EditCmd::FormatChars {
            start: at(n as u32 - 3),
            end: TextPos { offset: 3, ..at(n as u32 - 3) },
            props: CharProps { size: Some(3000), ..Default::default() },
        };
        let l = saved(&mut e, &size);
        assert_eq!(l.hosts.len(), 1, "크기");
        assert!(l.frames.len() <= 2 && l.frames.iter().all(|(i, _)| *i > n - 3), "크기: 뒤 문단만 {:?}", l);
    }

    #[test]
    fn json_keys_follow_rhwp() {
        let c = char_json(&CharProps { bold: Some(true), spacing: Some(-3), size: Some(1200), ..Default::default() });
        let v: Value = serde_json::from_str(&c).unwrap();
        assert_eq!(v["bold"], true);
        assert_eq!(v["fontSize"], 1200);
        assert_eq!(v["spacings"], json!([-3, -3, -3, -3, -3, -3, -3]));
        let v = Value::Object(para_keys(&ParaProps { align: Some(Align::Split), line_spacing: Some(LineSpacing::Fixed(2000)), ..Default::default() }));
        assert_eq!(v["alignment"], "split");
        assert_eq!(v["lineSpacing"], 2000);
        assert_eq!(v["lineSpacingType"], "Fixed");
    }
}
