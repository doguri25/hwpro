//! 글자·문단 모양과 스타일 명령(M3d, 계획서 "모양 모형").
//!
//! - 범위 규칙은 `DeleteRange`와 같다(같은 그릇, `start ≤ end`). 걸친 문단은 가장 안쪽 문단 번호
//!   `start..=end`다(`paras_in_range`). 글자 명령은 첫 문단 `start.offset..끝`, 가운데 문단 전부, 끝 문단
//!   `0..end.offset`에 입히고 빈 구간은 건너뛴다(`targets`). 문단 명령은 걸친 문단 전부다.
//! - 실행(`exec_targets`)은 이어진 문단 무리 하나를 한 번에 한다: 문서를 보는 검사(글꼴) → 문단마다
//!   `ParaSave` 잡기 → 편집 지도 `touch` → rhwp 부르기(본문 `*_native`, 칸 `*_by_path`) → 잡아 둔 것과
//!   견주어 `Executed`. rhwp 호출이 중간에 실패하면 이미 바꾼 문단을 되살리고 오류로 답한다.
//! - 본문 문단 모양·스타일을 여러 문단에 줄 때는 문단마다 구역을 작은 창으로 줄여 rhwp를 부르고 무리 끝에 구역을
//!   한 번만 다시 짠다(`Window`). rhwp 본문 문단 모양·스타일 호출은 배치 안에서도 문단마다 구역 전체를 다시 짠다.
//! - 서식까지 붙인 글의 잇단 모양들은 한 번에 입힌다(`exec_looks`): 결과는 하나씩 한 것과 같고 구역은 한 번만 다시 맞춘다.
//! - 잠긴 문단은 `DocEngine`(engine/mod.rs `open_targets`)이 걸러 낸다. 걸러 낸 자리에서 무리가 끊기므로
//!   열린 무리마다 `Applied` 하나다. 무리의 `forward`는 그 무리만 덮는 명령이어서 다시 하기(앞 명령을
//!   다시 실행)도 잠긴 문단을 건드리지 않는다.
//! - 되돌리기(`Undo::Restyle`)는 입히기 **전에** 갈무리한 모형 값(`LayoutSave`)을 그대로 되살린다: 모양을 입힐
//!   최상위 문단(칸이면 그 칸을 품은 최상위 문단) 전체와, 명령 때문에 줄 배치가 바뀐 다른 문단들의 줄 배치다.
//!   rhwp는 크기·줄 간격 따위를 입히면 그 문단을 다시 재고 뒤 문단들의 줄 세로 자리를 민다. 받은 파일의 줄 배치는
//!   한컴이 잰 값이라 rhwp가 다시 재어서는 같은 수가 나오지 않으므로, 되돌리기는 다시 재지 않고 잡아 둔 값을
//!   넣는다(그래야 되돌린 뒤 저장이 받은 바이트와 같다). 갈무리는 입힌 문단과 줄 배치가 실제로 바뀐 문단 것만
//!   남긴다.
//! - 갈무리는 한 배치에서 이어지는 모양 명령들이 함께 쓴다(`Run`). 고른 칸마다 명령이 하나씩 오기 때문이다. 같은 값이어서 기록하지
//!   않는 명령(`Executed::Unchanged`)과 중간에 실패한 명령은 그 명령이 건드린 것만 따로 되살린다(`Own`).
//! - 머리말·꼬리말·각주(칸 길의 첫 걸음이 그 컨트롤)는 값과 대상까지만 여기서 정하고 입히기와 되돌리기는 글 고치기와 같은 길로 한다
//!   (`zone_edit::restyle`, `Undo::Paras`).
//! - `ApplyStyle`과 번호·글머리표·수준(`ParaProps.head`)은 `engine/style.rs`가 판단·실행한다(T3). 이 둘은
//!   문단마다 rhwp를 부르기 **전에** 지금 값과 견주어 같으면 그 문단을 건드리지 않는다(`plan_one`).

use std::collections::BTreeMap;
use std::sync::{Arc, OnceLock};

use rhwp::model::control::Control;
use rhwp::model::paragraph::{CellGrid, LineSeg, Paragraph, SpaceMetric};
use rhwp::model::style::HeadType;
use rhwp::model::table::Table;
use rhwp::{DocumentCore, HwpError};
use serde_json::{json, Map, Value};

use super::caret::{cmp_pos, same_container};
use super::build::{self, ParaKind};
use super::cell;
use super::edit::{self, Applied, Undo};
use super::error::EngineError;
use super::host_row;
use super::journal::EditJournal;
use super::page_fit::MADE;
use super::{brush, deco, like_saved, looks, marks, quick, style, zone, zone_edit};
use crate::preserve::split_row;
use crate::protocol::{
    Align, BlockKind, CharProps, EditCmd, ErrorCode, HeadSet, LineSpacing, ParaProps, TextPos, FIXED_FONTS,
    INDENT_MAX_HU, LEVEL_MAX, LINE_PCT_MAX, MARGIN_MAX_HU, RATIO_MAX, RATIO_MIN, SIZE_MAX_HU,
    SIZE_MIN_HU, SPACING_MAX, SPACING_MIN,
};

/// rhwp 글자 모양의 언어 칸 수(자간·장평은 칸마다 같은 값을 넣는다).
const LANGS: usize = 7;

/// 모양 명령 전에 잡아 두는 문단 하나의 값. `at`은 그 문단의 처음(offset 0), `runs`는 문단 전체의
/// 글자 모양 구간 JSON(`get_char_shape_runs*` 그대로). 글이 없는 문단은 구간이 없어 이어 칠 글의 모양을 `tail`에 적는다.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ParaSave {
    pub at: TextPos,
    pub runs: String,
    pub tail: Option<u32>,
    pub para_shape: u16,
    pub style: u8,
}

/// 모양 명령 하나의 되돌리기 값: 문단마다의 값(`ParaSave`, 무엇을 바꿨는지 견주기·시험 보기)과 입히기 전 모형
/// 갈무리(`LayoutSave`, 되돌리기는 이것으로 한다). 할 일이 없던 명령은 둘 다 비었다. 이어진 명령들은 갈무리 하나를 함께 가리키고,
/// 갈무리는 이어짐이 끝날 때 채워진다(`close`).
#[derive(Debug, Clone, PartialEq, Default)]
pub(crate) struct Saves {
    pub paras: Vec<ParaSave>,
    pub layout: Option<Arc<OnceLock<LayoutSave>>>,
}

impl Saves {
    /// `older`와 갈무리를 함께 쓰는가. 그러면 `older`를 되돌릴 때 이 명령까지 되돌아간다.
    pub(crate) fn shares(&self, older: &Saves) -> bool {
        matches!((&self.layout, &older.layout), (Some(a), Some(b)) if Arc::ptr_eq(a, b))
    }

    /// 시험용: 갈무리가 있으면 통째로 든 최상위 문단 수.
    #[cfg(feature = "testkit")]
    pub(super) fn copied(&self) -> Option<usize> {
        self.layout.as_ref()?.get().map(|l| l.hosts.len())
    }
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
pub(super) struct Frame {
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
    pub(super) fn of(p: &Paragraph) -> Frame {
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

    pub(super) fn lines(&self) -> &[LineSeg] {
        &self.line_segs
    }

    /// 줄마다 "rhwp가 잰 줄" 표지를 달거나(`made`) 뗀다. 개체 옆이라는 표지는 rhwp가 잰 줄에만 뜻이 있다.
    pub(super) fn stamped(mut self, made: bool) -> Frame {
        let mark = LineSeg::TAG_IMPLEMENTATION_PROPERTY;
        self.line_segs.iter_mut().for_each(|l| l.tag = if made { l.tag | mark } else { l.tag & !mark });
        self.layout_float_band = if made { self.layout_float_band } else { split_row(&self.line_segs) };
        self
    }

    /// `Frame::of`와 같은 값인가(잡지 않고 견준다: 구역 전체를 볼 때 줄 배치를 베끼지 않게).
    pub(super) fn same(&self, p: &Paragraph) -> bool {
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

    /// rhwp가 잰 줄이 있는가.
    pub(super) fn made(&self) -> bool {
        self.line_segs.iter().any(|l| l.tag & LineSeg::TAG_IMPLEMENTATION_PROPERTY != 0)
    }

    /// `wide`에서는 줄이 모두 같은 너비인 문단을 여기서는 더 좁혀 놓았는가.
    pub(super) fn pinches(&self, wide: &Frame) -> bool {
        let Some(full) = wide.line_segs.first().map(|l| l.segment_width) else { return false };
        wide.line_segs.iter().all(|l| l.segment_width == full) && self.line_segs.iter().any(|l| l.segment_width + 200 < full)
    }

    pub(super) fn put(&self, p: &mut Paragraph) {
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

/// 모양 명령 전 구역 모형 갈무리. `hosts`는 모양을 입힐 최상위 문단들(칸이면 그 칸을 품은 문단)의
/// 입히기 전 값 전체, `frames`는 그 밖의 문단 가운데 명령 때문에 줄 배치가 바뀐 문단들의 입히기 전 줄 배치다.
/// `count`는 잡을 때 구역의 문단 수(되살릴 때 같아야 한다). `later`는 이 갈무리를 함께 쓰는 둘째 명령부터의 문단 값이다(갈무리를
/// 쓸 수 없을 때만 쓴다).
#[derive(Clone)]
pub(crate) struct LayoutSave {
    section: u32,
    count: usize,
    hosts: Vec<(usize, Paragraph)>,
    frames: Vec<(usize, Frame)>,
    later: Vec<ParaSave>,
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
#[derive(Debug, Clone)]
struct Pending {
    section: u32,
    hosts: BTreeMap<usize, Paragraph>,
    before: Vec<Frame>,
}

impl Pending {
    /// 구역 `section`의 줄 배치를 잡는다. 미뤄 둔 칸 줄 자리는 먼저 맞춘다(`document_mut`가 rhwp `flush_cell_format_vpos`를 부른다).
    fn begin(core: &mut DocumentCore, section: u32) -> Result<Pending, EngineError> {
        let sec = core.document_mut().sections.get(section as usize).ok_or_else(EngineError::bad_position)?;
        Ok(Pending { section, hosts: BTreeMap::new(), before: sec.paragraphs.iter().map(Frame::of).collect() })
    }

    /// `first`에서 `last`까지를 품은 최상위 문단들을 모양 대상으로 잡는다(`begin`과 `cover`).
    fn of(core: &mut DocumentCore, first: &TextPos, last: &TextPos) -> Result<Pending, EngineError> {
        let mut p = Pending::begin(core, first.section)?;
        p.cover(core, first.para as usize, last.para as usize)?;
        Ok(p)
    }

    /// 최상위 문단 `first..=last`를 모양 대상으로 잡는다. 이미 잡은 문단은 다시 베끼지 않는다. 앞 명령들은 대상 밖 문단의 줄 배치만
    /// 바꾸므로, 지금 값에 `begin` 때의 줄 배치를 넣으면 처음 값이다.
    fn cover(&mut self, core: &mut DocumentCore, first: usize, last: usize) -> Result<(), EngineError> {
        let sec = core.document_mut().sections.get(self.section as usize).ok_or_else(EngineError::bad_position)?;
        let live = sec.paragraphs.get(first..=last).ok_or_else(EngineError::bad_position)?;
        for (i, p) in (first..).zip(live) {
            let frame = self.before.get(i).ok_or_else(EngineError::bad_position)?;
            self.hosts.entry(i).or_insert_with(|| {
                let mut p = p.clone();
                frame.put(&mut p);
                p
            });
        }
        Ok(())
    }

    /// 입힌 뒤 본문 문단의 줄을 제자리에 둔다. 줄이 그대로면 받은 배치를 건드리지 않는다.
    /// - 스타일을 입히면 rhwp는 그 문단의 줄을 쪽 맨 위(0)에서부터 적고 뒤 문단은 그대로 둔다. 앞에 그림이 있으면 새 쪽으로 읽혀 저장이
    ///   거절된다. 입히기 전 자리로 내리고, 높이가 바뀐 만큼 뒤 문단을 민다.
    /// - hwp의 병합은 스타일이 바뀐 문단에서 rhwp가 잰 줄을 뺀다(`preserve/hwp.rs`의 `restyled`). 제자리에 둔 줄은 저장본에도 남게 표지를 뗀다.
    fn settle_lines(&self, core: &mut DocumentCore, hwpx: bool) {
        let top = |p: &Paragraph| p.line_segs.first().map_or(0, |l| l.vertical_pos);
        let Some(sec) = core.document().sections.get(self.section as usize) else { return };
        let was_now = || self.hosts.iter().filter_map(|(para, was)| Some((*para, was, sec.paragraphs.get(*para)?)));
        // 처음부터 맨 위이던 문단은 뒤 문단이 그대로인가로 안다: 스타일이 아닌 모양은 rhwp가 뒤 문단까지 민다.
        let stuck = |para: usize, was: &Paragraph, now: &Paragraph| {
            let next = self.before.get(para + 1).and_then(|f| f.line_segs.first()).zip(sec.paragraphs.get(para + 1));
            let left = next.is_some_and(|(b, n)| seg_end(was).is_some_and(|end| b.vertical_pos >= end) && (top(n) == b.vertical_pos || top(n) == 0));
            left && seg_end(was) != seg_end(now)
        };
        let fell = |para: usize, was: &Paragraph, now: &Paragraph| !now.line_segs.is_empty() && top(now) == 0 && (top(was) > 0 || stuck(para, was, now));
        let fallen: Vec<(usize, &Paragraph)> = was_now().filter(|(para, was, now)| fell(*para, was, now)).map(|(para, was, _)| (para, was)).collect();
        let shapes = &core.document().doc_info.para_shapes;
        let gaps = |p: &Paragraph| shapes.get(p.para_shape_id as usize).map(|s| (s.spacing_before, s.spacing_after));
        // 위아래 간격까지 바뀌었으면 rhwp가 앞뒤 문단과 다시 이어야 한다.
        let again: Vec<usize> = was_now().filter(|(para, was, now)| fell(*para, was, now) && gaps(was) != gaps(now)).map(|(para, ..)| para).collect();
        if !fallen.is_empty() {
            let paras = &mut core.document_mut().sections[self.section as usize].paragraphs;
            // 뒤에서부터: 뒤 문단들이 새 높이로 이어져 있어야 한꺼번에 밀린다.
            for (para, was) in fallen.into_iter().rev() {
                let (head, rest) = paras.split_at_mut(para + 1);
                let now = &mut head[para];
                now.line_segs.iter_mut().for_each(|l| l.vertical_pos = l.vertical_pos.saturating_add(top(was)));
                // 쪽을 넘기던 문단은 끝이 처음보다 위다. 뒤 문단은 이미 새 쪽의 자리다.
                shift_following(rest, seg_end(was).filter(|end| *end >= top(was)), seg_end(now));
            }
            // rhwp가 쪽을 나눌 때 보는 줄은 입힐 때 짠 것이다. 다시 재지는 않는다.
            if let Err(e) = core.refresh_section_native(self.section as usize) {
                eprintln!("빛글: 줄 자리 되놓기 실패: {e}");
            }
        }
        let headed: Vec<usize> = {
            let paras = core.document().sections.get(self.section as usize).map_or(&[][..], |sec| &sec.paragraphs);
            let fresh = |(para, was): (&usize, &Paragraph)| paras.get(*para).is_some_and(|now| style::renumbered(core, (was.para_shape_id, was.style_id), now));
            self.hosts.iter().filter(|(para, was)| !again.contains(para) && fresh((para, was))).map(|(para, _)| *para).collect()
        };
        for para in again {
            edit::remeasure(core, &TextPos { section: self.section, para: para as u32, offset: 0, cell: Vec::new() });
        }
        if let Err(e) = style::refold(core, self.section, &headed) {
            eprintln!("빛글: 번호가 붙은 문단 다시 접기 실패: {}", e.detail);
        }
        if !hwpx {
            self.write_restyled(core);
        }
    }

    /// 스타일이 바뀐 본문 문단의 줄에서 "rhwp가 잰 줄" 표지를 뗀다. 떼어도 저장본에 적히지 않을 줄은 둔다.
    fn write_restyled(&self, core: &mut DocumentCore) {
        let Some(sec) = core.document_mut().sections.get_mut(self.section as usize) else { return };
        let mut lines = Vec::new();
        for (i, p) in sec.paragraphs.iter_mut().enumerate() {
            if self.hosts.get(&i).is_some_and(|was| was.style_id != p.style_id) && !like_saved::omitted(p) {
                lines.extend(p.line_segs.iter_mut().filter(|l| l.tag & MADE != 0));
            }
        }
        if lines.is_empty() {
            return;
        }
        lines.into_iter().for_each(|l| l.tag &= !MADE);
        if let Err(e) = core.refresh_section_native(self.section as usize) {
            eprintln!("빛글: 스타일을 입힌 문단의 줄 남기기 실패: {e}");
        }
    }

    /// 입힌 뒤: 대상 밖 문단 가운데 줄 배치가 바뀐 것만 남긴다.
    fn finish(self, core: &mut DocumentCore) -> LayoutSave {
        let Pending { section, hosts, before } = self;
        let count = before.len();
        // 문단 수가 바뀌는 모양 명령은 없다. 그래도 바뀌었으면 모두 둔다(되살리기가 문단 수를 보고 거절한다).
        let live = core.document_mut().sections.get(section as usize).map(|s| &s.paragraphs).filter(|ps| ps.len() == count);
        let frames = before
            .into_iter()
            .enumerate()
            .filter(|(i, f)| !hosts.contains_key(i) && live.is_none_or(|ps| !f.same(&ps[*i])))
            .collect();
        LayoutSave { section, count, hosts: hosts.into_iter().collect(), frames, later: Vec::new() }
    }
}

/// 한 배치에서 같은 구역의 모양 명령이 이어지는 동안의 갈무리와 미뤄 둔 일. 고른 칸마다 명령이 하나씩 오는데, 그때마다 표를 품은
/// 문단을 베끼면 기록이 칸 수와 표 크기의 곱으로 자라고, 그때마다 구역을 다시 조판하면 그만큼 느리다. 그래서 최상위 문단마다 사본을 한 번만
/// 뜨고, 다시 조판은 닫을 때 한 번 한다. 모양이 아닌 명령이나 되돌리기 앞에서, 그리고 배치가 끝날 때 닫는다(`close`). 그 칸이 든 표의
/// 높이는 배치 끝에서 맞춘다(`host_row`).
#[derive(Debug, Clone)]
pub(crate) struct Run {
    pending: Pending,
    /// 닫을 때 채울 자리. 이어진 명령들의 `Saves.layout`이 이것을 가리킨다.
    layout: Arc<OnceLock<LayoutSave>>,
    /// `LayoutSave.later`.
    later: Vec<ParaSave>,
    /// 값을 바꾼 명령이 있는가.
    changed: bool,
    /// 줄을 다시 재지 않고 모형만 바꾼 칸이 있다: 구역을 다시 조판해야 한다.
    redraw: bool,
    /// 번호가 새로 붙은 칸 문단들. 닫을 때 줄을 다시 접는다([`style::refold_cells`]).
    headed: Vec<TextPos>,
}

impl PartialEq for Run {
    fn eq(&self, o: &Self) -> bool {
        Arc::ptr_eq(&self.layout, &o.layout)
    }
}

impl Run {
    /// 구역 `section`의 열린 갈무리를 꺼낸다. 없으면 새로 연다(다른 구역의 것은 닫는다).
    fn open(core: &mut DocumentCore, journal: &mut EditJournal, section: u32) -> Result<Box<Run>, EngineError> {
        match journal.take_run() {
            Some(run) if run.pending.section == section => return Ok(run),
            other => journal.put_run(other),
        }
        close(core, journal)?;
        Ok(Box::new(Run { pending: Pending::begin(core, section)?, layout: Arc::default(), later: Vec::new(), changed: false, redraw: false, headed: Vec::new() }))
    }
}

/// 이어진 모양 명령이 끝났다: 미뤄 둔 다시 조판을 하고 갈무리를 채운다. 다시 조판이 실패해도 되돌릴 수 있게 갈무리는 채운다.
pub(crate) fn close(core: &mut DocumentCore, journal: &mut EditJournal) -> Result<(), EngineError> {
    let Some(run) = journal.take_run() else { return Ok(()) };
    let done = if run.redraw { redraw(core, journal, run.pending.section) } else { Ok(()) };
    refold_cells(core, &run.headed);
    if run.changed {
        let save = LayoutSave { later: run.later, ..run.pending.finish(core) };
        // 이어짐 하나는 한 번만 닫힌다.
        let _ = run.layout.set(save);
    }
    done
}

/// `was`(입히기 전 값)의 문단 가운데 번호가 새로 붙은 것들.
fn headed(core: &DocumentCore, was: &[ParaSave]) -> Vec<TextPos> {
    let fresh = |p: &&ParaSave| paragraph(core, &p.at).is_ok_and(|now| style::renumbered(core, (p.para_shape, p.style), now));
    was.iter().filter(fresh).map(|p| p.at.clone()).collect()
}

fn refold_cells(core: &mut DocumentCore, headed: &[TextPos]) {
    if let Err(e) = style::refold_cells(core, headed) {
        eprintln!("빛글: 번호가 붙은 칸 다시 접기 실패: {}", e.detail);
    }
}

/// 명령 하나가 실패했거나 바꾼 것이 없을 때 되살릴 값.
enum Own {
    /// 이어짐의 첫 명령이고 본문이다: 갈무리가 곧 그 값이다.
    Run,
    /// 본문 문단들.
    Body(Pending),
    /// 바깥 표의 그 칸 문단들. 칸의 모양은 그 칸 밖을 건드리지 않는다(표 높이는 배치 끝에서 맞춘다).
    Cell(Vec<Paragraph>),
}

impl Own {
    fn of(core: &mut DocumentCore, run: &Run, first: &TextPos, last: &TextPos) -> Result<Own, EngineError> {
        Ok(match (first.cell.is_empty(), run.pending.hosts.is_empty()) {
            (true, true) => Own::Run,
            (true, false) => Own::Body(Pending::of(core, first, last)?),
            (false, _) => Own::Cell(outer_cell(core, first)?.clone()),
        })
    }

    /// 본문이면 이 명령 전의 갈무리.
    fn pending<'a>(&'a self, run: &'a Run) -> Option<&'a Pending> {
        match self {
            Own::Run => Some(&run.pending),
            Own::Body(p) => Some(p),
            Own::Cell(_) => None,
        }
    }

    fn put(self, core: &mut DocumentCore, run: &mut Run, at: &TextPos) -> Result<(), EngineError> {
        let pending = match self {
            Own::Cell(saved) => {
                for (live, saved) in outer_cell(core, at)?.iter_mut().zip(&saved) {
                    put_paragraph(live, saved);
                }
                run.redraw = true;
                return Ok(());
            }
            Own::Body(p) => p,
            Own::Run => run.pending.clone(),
        };
        pending.finish(core).put(core)
    }
}

/// 칸 길의 첫 걸음이 가리키는, 본문에 놓인 표의 칸 문단들.
fn outer_cell<'a>(core: &'a mut DocumentCore, at: &TextPos) -> Result<&'a mut Vec<Paragraph>, EngineError> {
    let bad = EngineError::bad_position;
    let step = at.cell.first().ok_or_else(bad)?;
    let sec = core.document_mut().sections.get_mut(at.section as usize).ok_or_else(bad)?;
    let host = sec.paragraphs.get_mut(at.para as usize).ok_or_else(bad)?;
    match host.controls.get_mut(step.control as usize) {
        Some(Control::Table(t)) => t.cells.get_mut(step.cell as usize).map(|c| &mut c.paragraphs).ok_or_else(bad),
        _ => Err(bad()),
    }
}

impl LayoutSave {
    /// 잡아 둔 값을 되살리고([`Self::lay`]) rhwp 파생 상태(스타일 해석·문단 조합)를 줄을 다시 재지 않고 맞춘다
    /// (`refresh_section_native`, 배치 안이면 쪽 나누기는 배치 끝에서).
    fn put(&self, core: &mut DocumentCore) -> Result<(), EngineError> {
        self.lay(core)?;
        core.refresh_section_native(self.section as usize).map_err(rhwp_err("되돌리기: 구역 다시 맞추기"))
    }

    /// 잡아 둔 값을 되살린다: 대상 문단은 통째로(표는 rhwp가 상자 주소로 기억하는 것이 있어 상자를 그대로 두고 안만
    /// 바꾼다), 그 밖의 문단은 줄 배치만. 문단 수가 다르면 아무것도 바꾸지 않고 Err.
    fn lay(&self, core: &mut DocumentCore) -> Result<(), EngineError> {
        let sec = core.document_mut().sections.get_mut(self.section as usize).ok_or_else(EngineError::bad_position)?;
        if sec.paragraphs.len() != self.count {
            return Err(EngineError::edit_failed("되돌리기: 모양 명령 뒤 문단 수가 다름"));
        }
        for (i, saved) in &self.hosts {
            if let Some((live, rest)) = sec.paragraphs.get_mut(*i..).and_then(<[_]>::split_first_mut) {
                // 글자처럼 놓인 표의 높이와 그 줄, 뒤 문단의 자리는 명령이 아니라 배치 끝에서 맞았다. 앞의 둘은 문단째 돌아오므로 뒤
                // 문단만 되민다. 명령이 옮긴 문단은 아래에서 저마다 돌아온다.
                let was = seg_end(live).filter(|_| !host_row::same_heights(live, saved));
                put_paragraph(live, saved);
                if was.is_some() {
                    shift_following(rest, was, seg_end(live));
                }
            }
        }
        for (i, f) in &self.frames {
            if let Some(live) = sec.paragraphs.get_mut(*i) {
                f.put(live);
            }
        }
        sec.raw_stream = None;
        Ok(())
    }

    /// 바로 뒤에 한 모양 명령의 갈무리를 합친다: 문단마다 더 오래된 값이 남아, 한 번에 두 명령 전으로 돌아간다.
    fn absorb(&mut self, later: LayoutSave) {
        for (i, mut p) in later.hosts {
            let Err(k) = self.hosts.binary_search_by_key(&i, |h| h.0) else { continue };
            // 앞 명령은 이 문단의 줄 배치만 바꾸었다.
            if let Ok(f) = self.frames.binary_search_by_key(&i, |f| f.0) {
                self.frames.remove(f).1.put(&mut p);
            }
            self.hosts.insert(k, (i, p));
        }
        for (i, f) in later.frames {
            if self.hosts.binary_search_by_key(&i, |h| h.0).is_ok() {
                continue;
            }
            if let Err(k) = self.frames.binary_search_by_key(&i, |f| f.0) {
                self.frames.insert(k, (i, f));
            }
        }
    }
}

/// 실행한 명령을 `done`에 잇는다. 바로 앞이 같은 구역의 모양 명령이면 되돌릴 값을 그것에 합치고 이것은 비운다(`Undo::Held`): 모양을
/// 수천 번 입혀도 되돌릴 때 구역을 한 번만 다시 짜고, 뒤 문단의 줄 자리를 한 벌만 든다.
pub(crate) fn gather(done: &mut Vec<Applied>, mut a: Applied) {
    let head = done.iter_mut().rev().find(|d| !matches!(d.undo, Undo::Held)).map(|d| &mut d.undo);
    if let (Some(Undo::Restyle { saves: old }), Undo::Restyle { saves: new }) = (head, &mut a.undo) {
        // 이어진 명령들이 함께 쓰는 갈무리(`Run`)는 이미 하나다.
        let mut one = new.shares(old);
        if let Some(was) = old.layout.as_mut().and_then(Arc::get_mut).and_then(OnceLock::get_mut) {
            let same = |n: &mut Arc<OnceLock<LayoutSave>>| Arc::get_mut(n).and_then(|n| n.get_mut()).is_some_and(|n| (n.section, n.count) == (was.section, was.count));
            if let Some(now) = new.layout.take_if(same).and_then(Arc::into_inner).and_then(OnceLock::into_inner) {
                was.absorb(now);
                one = true;
            }
        }
        if one {
            old.paras.append(&mut new.paras);
            a.undo = Undo::Held;
        }
    }
    done.push(a);
}

/// 모형만 바꾼 구역의 파생 상태를 맞춘다. 미루는 배치면 끝에 한 번만(`DocEngine::end_batch`).
fn redraw(core: &mut DocumentCore, journal: &mut EditJournal, section: u32) -> Result<(), EngineError> {
    if journal.redraw_later(section) {
        return Ok(());
    }
    core.refresh_section_native(section as usize).map_err(rhwp_err("모양: 구역 다시 맞추기"))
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
pub(super) fn put_table(live: &mut Table, saved: &mut Table) {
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

/// 문단 하나에 할 일.
#[derive(Debug, Clone, PartialEq)]
pub(super) enum Job {
    /// rhwp 서식 함수에 줄 JSON(스타일은 빈 글).
    Json(String),
    /// 정해 둔 모양 번호(서식 옮기기).
    Look(brush::Stroke),
    /// 정해 둔 문단 모양과 바탕 글자 모양(문단의 종류).
    Frame(u16, u32),
}

/// 모양만 바꾸는 명령인가(서식 붙이기까지). 이어지는 동안 갈무리를 함께 쓴다(`Run`).
pub(crate) fn is_look(cmd: &EditCmd) -> bool {
    is_format_cmd(cmd) || matches!(cmd, EditCmd::PasteFormat { .. })
}

pub(crate) fn is_format_cmd(cmd: &EditCmd) -> bool {
    matches!(
        cmd,
        EditCmd::FormatChars { .. }
            | EditCmd::FormatParas { .. }
            | EditCmd::ApplyStyle { .. }
            | EditCmd::SetBlockKind { .. }
    )
}

fn bad_args(code: ErrorCode) -> EngineError {
    EngineError::new(code, "모양 값이 범위 밖이거나 비었음")
}

/// `#rrggbb`(소문자).
pub(super) fn color_ok(c: &str) -> bool {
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
        && p.shade.as_deref().is_none_or(deco::shade_ok)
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
        EditCmd::PasteFormat { start, end, .. } => range(start, end),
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
        EditCmd::SetBlockKind { start, end, block } => {
            range(start, end)?;
            // 본문 문단에만 있는 명령이다(마크다운에는 고칠 수 있는 칸이 없다).
            if !start.cell.is_empty() {
                return Err(EngineError::bad_position());
            }
            // 다른 문단을 닮게 하는 종류는 문서를 보아야 안다(`exec_block`).
            if matches!(block, BlockKind::Same(_)) { Ok(()) } else { block_target(*block).map(drop) }
        }
        _ => Ok(()),
    }
}

/// 가장 안쪽 문단 번호(본문이면 최상위 문단, 칸이면 마지막 칸 단계의 문단).
pub(super) fn leaf(p: &TextPos) -> u32 {
    p.cell.last().map_or(p.para, |s| s.para)
}

/// 같은 그릇의 문단 `para`, 글자 `offset`.
pub(super) fn with_leaf(p: &TextPos, para: u32, offset: u32) -> TextPos {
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

/// 모양 명령이 입힐 문단들(문서 차례). 글자 명령은 빈 구간 문단을 뺀다. 다만 서식을 옮길 때는 글이 없는 문단에도 이어 칠 글의 모양을
/// 입힌다. 위치 검사를 마친 명령만 온다.
pub(crate) fn targets(core: &DocumentCore, cmd: &EditCmd) -> Result<Vec<Target>, EngineError> {
    match cmd {
        EditCmd::FormatChars { start, end, props } => {
            let (first, last) = (leaf(start), leaf(end));
            let mut out = Vec::new();
            for pos in paras_in_range(core, start, end) {
                let p = leaf(&pos);
                let len = para_len(core, &pos)?;
                let s = if p == first { start.offset } else { 0 };
                let e = if p == last { end.offset } else { len };
                if s < e || (len == 0 && props.brush.is_some()) {
                    out.push(Target { pos, span: (s, e) });
                }
            }
            Ok(out)
        }
        EditCmd::FormatParas { start, end, .. }
        | EditCmd::ApplyStyle { start, end, .. }
        | EditCmd::SetBlockKind { start, end, .. } => {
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

/// `pos`가 가리키는 문단(본문, 칸 길 끝, 머리말·꼬리말·각주). 없거나 모양을 묻지 않는 자리(미주 따위)면 `BAD_POSITION`.
pub(crate) fn paragraph<'a>(core: &'a DocumentCore, pos: &TextPos) -> Result<&'a Paragraph, EngineError> {
    if zone_edit::is_in(core, pos) {
        return zone::paragraphs(core, pos)?.get(leaf(pos) as usize).ok_or_else(EngineError::bad_position);
    }
    if !pos.cell.is_empty() {
        return cell::cell_paragraph(core, pos);
    }
    core.document()
        .sections
        .get(pos.section as usize)
        .and_then(|s| s.paragraphs.get(pos.para as usize))
        .ok_or_else(EngineError::bad_position)
}

/// `pos`가 가리키는 문단의 글자 수. 없는 자리는 `paragraph`와 같다.
pub(crate) fn para_len(core: &DocumentCore, pos: &TextPos) -> Result<u32, EngineError> {
    if zone_edit::is_in(core, pos) {
        return Ok(paragraph(core, pos)?.text.chars().count() as u32);
    }
    Ok(edit::container_len(core, pos)?.1)
}

/// 문단 하나의 지금 값.
fn capture(core: &mut DocumentCore, at: &TextPos) -> Result<ParaSave, EngineError> {
    let p = paragraph(core, at)?;
    let (len, para_shape, style) = (p.char_offsets.len(), p.para_shape_id, p.style_id);
    let tail = (len == 0).then(|| p.char_shapes.first().map_or(0, |r| r.char_shape_id));
    let (sec, parent) = (at.section as usize, at.para as usize);
    let runs = if at.cell.is_empty() {
        core.get_char_shape_runs_native(sec, parent, 0, len)
    } else {
        core.get_char_shape_runs_in_cell_by_path_native(sec, parent, &path_of(at), 0, len)
    }
    .map_err(rhwp_err("모양 구간 잡기"))?;
    Ok(ParaSave { at: at.clone(), runs, tail, para_shape, style })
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

/// 문단 하나에 모양을 입히는 일 `f`를 한다. 줄 없이 받은 본문 문단이면 새로 잰 줄을 있던 자리에 놓는다: rhwp는 세로 자리 0에서 재고, 그대로 두면
/// 위에서 문단을 나눌 때 그 아래가 벌어진다. 마크다운(종류 명령)은 줄을 받은 문단이 없어 볼 것이 없다.
///
/// 옮긴 줄은 그 뒤에 구역을 다시 맞추어야 화면에 든다. 그래야 하면 참을 준다.
fn seated(core: &mut DocumentCore, cmd: &EditCmd, t: &Target, f: impl FnOnce(&mut DocumentCore) -> Result<(), EngineError>) -> Result<bool, EngineError> {
    let at = &t.pos;
    let bare = core.document().sections.get(at.section as usize).and_then(|s| s.paragraphs.get(at.para as usize)).is_some_and(|p| p.line_segs.is_empty());
    if bare && at.cell.is_empty() && !matches!(cmd, EditCmd::SetBlockKind { .. }) {
        return edit::with_below_at(core, at, f).map(|()| true);
    }
    f(core).map(|()| false)
}

/// 문단 하나에 할 일을 한다(본문, 칸, 글상자).
pub(super) fn apply_job(core: &mut DocumentCore, cmd: &EditCmd, t: &Target, job: &Job) -> Result<(), EngineError> {
    match job {
        Job::Json(json) => apply_one(core, cmd, t, json),
        Job::Look(stroke) => brush::apply(core, t, stroke),
        Job::Frame(pid, cid) => {
            let (sec, para) = (t.pos.section as usize, t.pos.para as usize);
            looks::rebase(core, sec, para, *cid);
            core.set_para_shape_id_native(sec, para, *pid).map(drop).map_err(rhwp_err("종류 바꾸기"))
        }
    }
}

/// 문단 하나에 명령을 입힌다.
pub(super) fn apply_one(core: &mut DocumentCore, cmd: &EditCmd, t: &Target, json: &str) -> Result<(), EngineError> {
    if let EditCmd::ApplyStyle { style: id, .. } = cmd {
        return style::apply_style(core, t, *id);
    }
    let (sec, parent, path) = (t.pos.section as usize, t.pos.para as usize, path_of(&t.pos));
    let (s, e) = (t.span.0 as usize, t.span.1 as usize);
    let body = path.is_empty();
    if let EditCmd::SetBlockKind { block, .. } = cmd {
        let kind = block_target(*block)?;
        let (pid, _) = build::ids_of(core, kind).ok_or_else(|| bad_args(ErrorCode::BadArgs))?;
        marks::rebase(core, sec, parent, kind)?;
        // 문단 모양이 같아도(제목 ↔ 본문) 부른다: 글자 크기가 달라져 줄을 다시 재야 한다.
        return core.set_para_shape_id_native(sec, parent, pid).map(drop).map_err(rhwp_err("종류 바꾸기"));
    }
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

/// 본문 문단 모양·스타일을 문단마다 부를 때 구역을 작은 창으로 줄여 부르는 길.
///
/// rhwp `apply_para_format_native`(document_core/commands/formatting.rs:1752)와 `apply_style_native`(같은 파일
/// :2441)는 배치 안에서도 문단마다 `rebuild_section`(구역 전체 다시 짜기 + 쪽 나누기, queries/rendering.rs:9055)을
/// 부른다. 그래서 N문단이면 구역 전체를 N번 다시 짠다. 창은 그 호출 동안 구역의 문단 목록을 그 호출이 모형 값을
/// 정할 때 읽는 문단만으로 바꿔 끼워, 다시 짜기를 창 크기로 줄이고 명령 끝에 구역을 한 번 맞춘다(`finish`).
///
/// 창에 넣는 문단(rhwp 0.9.2 소스로 확인):
/// - `0..=col`: 첫 단 정의를 가진 문단까지(`find_initial_column_def`가 앞에서부터 찾는다).
/// - 대상 `i` 앞의 마지막 줄 있는 문단 `lo`(`recalculate_section_vpos`가 앞 문단으로 읽는 것)와 `i` 뒤 첫 줄 있는
///   문단 `k`. `i`와 `k` 사이의 줄 없는 문단은 있다는 것만 읽히므로 하나만 넣는다.
///
/// 창 밖 뒤 문단의 세로 자리는 rhwp `recalculate_section_vpos`(renderer/composer/line_breaking.rs:7734)가
/// 바뀌지 않은 문단에 하는 이어 밀기를 그대로 따라 한다(`carry_vpos`). `k` 다음부터는 앞 문단이 대상이 아니므로
/// 그 갈래만 탄다. 창 안 호출의 스타일 다시 풀기(`rebuild_resolved_styles`)가 번호 문자열(`numbering_marker`)을
/// 창만 보고 다시 매기므로 창 문단의 것은 호출 뒤 되돌려 놓는다(명령 끝 `finish`가 문서 전체로 다시 매긴다).
///
/// 창을 쓰지 않고 구역 그대로 부르는 경우:
/// - 원고지 구역(`cell_grid`): `fit_body_paragraph`가 구역 모든 문단의 줄 간격을 맞춘다.
/// - 스타일·머리 명령(종류 명령은 빼고)에서 대상 문단에 이미 머리(글머리표·번호·개요)가 있을 때: 스타일은 문서 전체에서 같은
///   스타일 문단을 찾고(`find_reference_para_shape_for_style`, formatting.rs:2220), 번호 문자열은 앞 문단들의 머리
///   바뀜을 따라 달라진다. 이때는 그때까지 창으로 바꾼 것을 먼저 구역 전체로 맞춘다. 본보기는 모양 번호를 바로 주므로 번호가 번호로
///   바뀔 때만 그렇다: 줄을 잴 때 번호 문자열을 보는 것은 새 모양이 번호일 때뿐이다(`list_marker_geometry`).
struct Window {
    section: u32,
    /// 창에 늘 넣는 앞 문단 수(`0..keep`).
    keep: usize,
    /// 창으로 부른 뒤 아직 구역 전체를 다시 맞추지 않았다.
    dirty: bool,
}

/// 줄 한 개의 세로 전진량(rhwp `recalculate_section_vpos`의 `seg_advance`와 같은 셈).
pub(super) fn seg_advance(ls: &LineSeg) -> i32 {
    let height = if ls.line_height > ls.text_height && ls.text_height > 0 { ls.text_height } else { ls.line_height };
    height.saturating_add(ls.line_spacing)
}

pub(super) fn seg_end(p: &Paragraph) -> Option<i32> {
    p.line_segs.last().map(|ls| ls.vertical_pos.saturating_add(seg_advance(ls)))
}

/// 앞 문단의 줄 끝이 `was`에서 `now`로 바뀐 만큼, 그 문단에 이어진 뒤 문단들의 줄을 민다. 앞 문단 끝보다 위에서 시작하는 문단(새 쪽이나
/// 단)부터는 그대로 둔다. rhwp가 글자처럼 놓인 표의 줄을 맞출 때 하는 셈과 같다(`tac_host_rows::shift_following`). 민 문단까지의 수를
/// 돌려준다.
pub(super) fn shift_following(rest: &mut [Paragraph], was: Option<i32>, now: Option<i32>) -> usize {
    let (Some(mut end), Some(now)) = (was, now) else { return 0 };
    let delta = now.saturating_sub(end);
    if delta == 0 {
        return 0;
    }
    let n = rest.len();
    for (i, p) in rest.iter_mut().enumerate() {
        let Some(first) = p.line_segs.first() else { continue };
        if first.vertical_pos < end {
            return i;
        }
        end = seg_end(p).unwrap_or(end);
        let stored = p.source_line_seg_vertical_pos.iter_mut().flatten();
        p.line_segs.iter_mut().map(|l| &mut l.vertical_pos).chain(stored).for_each(|y| *y = y.saturating_add(delta));
    }
    n
}

/// rhwp `recalculate_section_vpos`가 대상도 대상 바로 뒤도 아닌 문단에 하는 일(리셋 감지, 줄 없는 문단 건너뛰기,
/// 여러 쪽 문단의 첫 쪽만 밀기)을 `paras`에 이어 한다. 들어오는 상태는 바로 앞 줄 있는 문단을 처리한 뒤의 값이다:
/// `next_vpos`(밀린 뒤 끝), `orig_prev_end`(밀리기 전 끝), `prev_delta`(그 문단의 꼬리 이동량).
pub(super) fn carry_vpos(paras: &mut [Paragraph], mut next_vpos: i32, mut orig_prev_end: Option<i32>, mut prev_delta: i32) {
    let mut skipped_unlined = false;
    for p in paras {
        if prev_delta == 0 && !skipped_unlined && orig_prev_end == Some(next_vpos) {
            // 더 밀 것이 없다(뒤 문단은 모두 이동량 0이 된다).
            return;
        }
        let Some(first) = p.line_segs.first() else {
            skipped_unlined = true;
            continue;
        };
        let current_start = first.vertical_pos;
        let is_original = first.tag & LineSeg::TAG_IMPLEMENTATION_PROPERTY == 0;
        let is_reset = is_original && orig_prev_end.is_some_and(|bound| current_start < bound);
        let delta = if is_reset {
            0
        } else if skipped_unlined {
            orig_prev_end.map_or(0, |end| next_vpos - end)
        } else {
            prev_delta
        };
        let orig_end = seg_end(p);
        let mut tail_delta = delta;
        if delta != 0 {
            let mut saved_line_end: Option<i32> = None;
            for seg in &mut p.line_segs {
                if is_original
                    && seg.tag & LineSeg::TAG_IMPLEMENTATION_PROPERTY == 0
                    && saved_line_end.is_some_and(|end| seg.vertical_pos < end)
                {
                    tail_delta = 0;
                    break;
                }
                saved_line_end = Some(seg.vertical_pos.saturating_add(seg_advance(seg)));
                seg.vertical_pos = seg.vertical_pos.saturating_add(delta);
            }
        }
        if let Some(end) = orig_end {
            next_vpos = end.saturating_add(tail_delta);
        }
        orig_prev_end = orig_end;
        prev_delta = tail_delta;
        skipped_unlined = false;
    }
}

impl Window {
    /// 본문 문단의 문단 모양·스타일 명령이고 원고지 구역이 아니면 창을 쓴다.
    fn new(core: &DocumentCore, cmd: &EditCmd, first: &TextPos) -> Option<Window> {
        if !style::format_window_enabled()
            || !first.cell.is_empty()
            || !matches!(cmd, EditCmd::FormatParas { .. } | EditCmd::ApplyStyle { .. } | EditCmd::SetBlockKind { .. })
        {
            return None;
        }
        let sec = core.document().sections.get(first.section as usize)?;
        if sec.section_def.cell_grid().is_some() {
            return None;
        }
        let col = sec
            .paragraphs
            .iter()
            .position(|p| p.controls.iter().any(|c| matches!(c, Control::ColumnDef(_))))
            .unwrap_or(0);
        Some(Window { section: first.section, keep: col + 1, dirty: false })
    }

    /// 이 문단은 구역 그대로 불러야 하는가(머리 있는 문단에 스타일·머리 명령).
    fn needs_full(core: &DocumentCore, cmd: &EditCmd, p: &Paragraph, job: &Job) -> bool {
        let head = |id: u16| core.document().doc_info.para_shapes.get(usize::from(id)).map(|s| s.head_type);
        if let Job::Look(brush::Stroke::Para { id, .. }) = job {
            let numbered = |id| matches!(head(id), None | Some(HeadType::Number | HeadType::Outline));
            return numbered(p.para_shape_id) && numbered(*id);
        }
        let head_cmd = match cmd {
            EditCmd::ApplyStyle { .. } => true,
            EditCmd::FormatParas { props, .. } => props.head.is_some(),
            // 모양 id를 바로 준다: 다른 문단을 찾지 않고, 번호는 배치 끝에 엔진이 다시 매긴다(`DocEngine::renumber`).
            EditCmd::SetBlockKind { .. } => false,
            _ => true,
        };
        head_cmd && head(p.para_shape_id) != Some(HeadType::None)
    }

    /// 지금까지 창으로 바꾼 것을 구역 전체로 다시 맞춘다(스타일 풀기·번호 문자열·문단 조합, 쪽 나누기는 배치 끝).
    fn settle(&mut self, core: &mut DocumentCore) -> Result<(), EngineError> {
        if self.dirty {
            self.dirty = false;
            core.refresh_section_native(self.section as usize).map_err(rhwp_err("모양 입히기: 구역 다시 맞추기"))?;
        }
        Ok(())
    }

    fn finish(mut self, core: &mut DocumentCore) -> Result<(), EngineError> {
        self.settle(core)
    }

    /// 본문 문단 `t` 하나에 명령을 입힌다(창 또는 구역 그대로).
    fn apply(&mut self, core: &mut DocumentCore, cmd: &EditCmd, t: &Target, job: &Job) -> Result<(), EngineError> {
        let moved = seated(core, cmd, t, |core| self.put(core, cmd, t, job))?;
        self.dirty |= moved;
        Ok(())
    }

    fn put(&mut self, core: &mut DocumentCore, cmd: &EditCmd, t: &Target, job: &Job) -> Result<(), EngineError> {
        if matches!(job, Job::Look(stroke) if !stroke.flows()) {
            // 줄도 뒤 문단도 그대로다.
            self.dirty = true;
            return apply_job(core, cmd, t, job);
        }
        let (s, i) = (self.section as usize, t.pos.para as usize);
        let sec = core.document().sections.get(s).ok_or_else(EngineError::bad_position)?;
        let p = sec.paragraphs.get(i).ok_or_else(EngineError::bad_position)?;
        if Self::needs_full(core, cmd, p, job) {
            self.settle(core)?;
            return apply_job(core, cmd, t, job);
        }
        let lined = |p: &Paragraph| !p.line_segs.is_empty();
        let n = sec.paragraphs.len();
        let lo = sec.paragraphs[..i].iter().rposition(lined).unwrap_or(i);
        let k = sec.paragraphs[i + 1..].iter().position(lined).map(|d| i + 1 + d);
        let hi = k.map_or(n, |k| k + 1);
        // 창 문단 번호(구역 차례): 앞 `keep`개, `lo`, `i`, `k`. 사이의 줄 없는 문단은 "건너뛴 문단이 있다"로만 읽히므로
        // `i` 바로 뒤 하나만 넣는다(마크다운으로 지은 문서는 고친 문단에만 줄이 있어, 다 넣으면 창이 문서 전체가 된다).
        let gap = k.filter(|&k| k > i + 1).map(|_| i + 1);
        let mut slots: Vec<usize> = (0..self.keep.min(n)).chain([lo, i]).chain(gap).chain(k).collect();
        slots.sort_unstable();
        slots.dedup();
        let i_w = slots.iter().position(|&x| x == i).ok_or_else(EngineError::bad_position)?;
        let k_before = k.and_then(|k| {
            let p = &sec.paragraphs[k];
            Some((seg_end(p)?, p.line_segs.last()?.vertical_pos, p.line_segs.len()))
        });

        // 창으로 바꿔 끼운다: 구역 문단 목록을 통째로 꺼내 창 문단만 옮겨 담는다(나머지 자리는 빈 문단).
        let doc = core.document_mut();
        let section = doc.sections.get_mut(s).ok_or_else(EngineError::bad_position)?;
        let mut all = std::mem::take(&mut section.paragraphs);
        let window: Vec<Paragraph> = slots.iter().map(|&x| std::mem::take(&mut all[x])).collect();
        let markers: Vec<_> = window.iter().map(|p| p.numbering_marker.clone()).collect();
        section.paragraphs = window;
        self.dirty = true;
        let tw = Target { pos: TextPos { para: i_w as u32, ..t.pos.clone() }, span: t.span };
        let done = apply_job(core, cmd, &tw, job);

        // 되돌려 끼운다(실패했어도).
        let section = core.document_mut().sections.get_mut(s).ok_or_else(EngineError::bad_position)?;
        let window = std::mem::take(&mut section.paragraphs);
        let count_ok = window.len() == slots.len();
        for ((&x, mut p), m) in slots.iter().zip(window).zip(markers) {
            p.numbering_marker = m;
            all[x] = p;
        }
        if let (Some(k), Some((end_before, last_before, segs_before))) = (k, k_before) {
            let pk = &all[k];
            match pk.line_segs.last() {
                Some(last) if pk.line_segs.len() == segs_before => {
                    let tail = last.vertical_pos.saturating_sub(last_before);
                    if tail != 0 {
                        carry_vpos(&mut all[hi..], end_before.saturating_add(tail), Some(end_before), tail);
                    }
                }
                // 대상 뒤 문단은 줄 수가 바뀌지 않는다(세로 자리만 민다). 그래도 바뀌었으면 거절한다.
                _ => {
                    section.paragraphs = all;
                    return done.and(Err(EngineError::edit_failed("모양 입히기: 뒤 문단 줄 수가 바뀜")));
                }
            }
        }
        section.paragraphs = all;
        if !count_ok {
            return done.and(Err(EngineError::edit_failed("모양 입히기: 문단 수가 바뀜")));
        }
        done
    }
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
        EditCmd::SetBlockKind { block, .. } => EditCmd::SetBlockKind { start, end, block: *block },
        other => other.clone(),
    }
}

/// 명령의 결과 커서: 범위 끝.
fn caret_of(cmd: &EditCmd) -> TextPos {
    match cmd {
        EditCmd::FormatChars { end, .. }
        | EditCmd::FormatParas { end, .. }
        | EditCmd::ApplyStyle { end, .. }
        | EditCmd::SetBlockKind { end, .. } => end.clone(),
        other => edit::start_pos(other),
    }
}

/// 이어진 문단 무리 하나에 모양 명령을 입힌다(잠금은 부르는 쪽이 이미 걸렀다). 무리가 비면 할 일이 없다.
/// `font_addable`은 그 문서의 `PreserveBase.font_addable`이고 `seen`은 꾸밈을 주기 전의 구간이다. 결과 `Applied.forward`는 이 무리만 덮는 명령, 역연산은 `Undo::Restyle`(머리말·꼬리말·각주는 `Undo::Paras`).
pub(crate) fn exec_targets(
    core: &mut DocumentCore,
    journal: &mut EditJournal,
    cmd: &EditCmd,
    targets: &[Target],
    font_addable: bool,
    seen: &mut deco::Seen,
) -> Result<(Applied, Executed), EngineError> {
    let forward = forward_of(cmd, targets);
    let caret = caret_of(&forward);
    let Some(first) = targets.first() else {
        let undo = Undo::Restyle { saves: Saves::default() };
        return Ok((Applied { forward, undo, caret }, Executed::Unchanged));
    };
    if let EditCmd::SetBlockKind { block, .. } = cmd {
        close(core, journal)?;
        let (undo, executed) = exec_block(core, journal, cmd, *block, targets)?;
        return Ok((Applied { forward, undo, caret }, executed));
    }
    if let (EditCmd::FormatChars { props, .. }, true) = (cmd, journal.marked()) {
        close(core, journal)?;
        let (undo, executed) = exec_marks(core, journal, props, targets)?;
        return Ok((Applied { forward, undo, caret }, executed));
    }
    check_doc(core, cmd, font_addable)?;
    let looks = match brush::plan(core, cmd, targets)? {
        None => deco::plan(core, cmd, targets, seen)?,
        looks => looks,
    };
    let jobs = match looks {
        Some(jobs) => jobs,
        None => {
            let shared = match cmd {
                EditCmd::FormatChars { props, .. } => char_json(props),
                EditCmd::FormatParas { props, .. } => Value::Object(para_keys(props)).to_string(),
                EditCmd::ApplyStyle { .. } => String::new(),
                _ => return Err(EngineError::bad_position()),
            };
            targets.iter().map(|t| Ok(plan_one(core, cmd, t, &shared)?.map(Job::Json))).collect::<Result<Vec<_>, EngineError>>()?
        }
    };
    if jobs.iter().all(Option::is_none) {
        // 모두 이미 그 값이다. 모형도 편집 지도도 건드리지 않는다.
        let undo = Undo::Restyle { saves: Saves::default() };
        return Ok((Applied { forward, undo, caret }, Executed::Unchanged));
    }
    if zone_edit::is_in(core, &first.pos) {
        close(core, journal)?;
        let (undo, executed) = zone_edit::restyle(core, journal, cmd, targets, &jobs)?;
        return Ok((Applied { forward, undo, caret }, executed));
    }
    let paras = targets.iter().map(|t| capture(core, &t.pos)).collect::<Result<Vec<_>, _>>()?;
    let mut run = Run::open(core, journal, first.pos.section)?;
    let done = paint(core, journal, &mut run, cmd, targets, &jobs, &paras);
    let layout = matches!(done, Ok(Executed::Changed)).then(|| run.layout.clone());
    journal.put_run(Some(run));
    Ok((Applied { forward, undo: Undo::Restyle { saves: Saves { paras, layout } }, caret }, done?))
}

/// 열린 갈무리 안에서 문단 무리 하나에 할 일을 한다. `paras`는 입히기 전의 문단 값이다. 실패하거나 바뀐 값이 없으면 이 명령이 건드린 것을 되살린다.
fn paint(
    core: &mut DocumentCore,
    journal: &mut EditJournal,
    run: &mut Run,
    cmd: &EditCmd,
    targets: &[Target],
    jobs: &[Option<Job>],
    paras: &[ParaSave],
) -> Result<Executed, EngineError> {
    let (Some(Target { pos: first, .. }), Some(last)) = (targets.first(), targets.last()) else {
        return Ok(Executed::Unchanged);
    };
    let body = first.cell.is_empty();
    // 줄을 다시 재지 않는 일. rhwp가 하지 않으므로 끝에 구역을 다시 조판한다.
    let still = |job: &Job| matches!(job, Job::Look(stroke) if !stroke.flows());
    let todo: Vec<(&Target, &Job)> = targets.iter().zip(jobs).filter_map(|(t, job)| Some((t, job.as_ref()?))).collect();
    let quiet = todo.iter().any(|(_, job)| still(job));
    touch(core, journal, first)?;
    // 대상은 한 그릇 안의 이어진 문단이다: 본문이면 최상위 문단 first..=last, 칸이면 그 칸을 품은 최상위 문단 하나.
    let own = Own::of(core, run, first, &last.pos)?;
    run.pending.cover(core, first.para as usize, last.pos.para as usize)?;
    // 부를 문단이 둘 이상일 때만 창을 쓴다(하나면 구역을 한 번 다시 짜는 것은 같다).
    let mut window = if todo.len() > 1 { Window::new(core, cmd, first) } else { None };
    let mut moved = false;
    let mut done = todo.iter().try_for_each(|(t, job)| match window.as_mut() {
        Some(w) => w.apply(core, cmd, t, job),
        None => seated(core, cmd, t, |core| apply_job(core, cmd, t, job)).map(|m| moved |= m),
    });
    if moved && done.is_ok() {
        done = core.refresh_section_native(first.section as usize).map(drop).map_err(rhwp_err("모양 입히기: 줄 자리"));
    }
    done = done.and_then(|()| match window {
        Some(w) => w.finish(core),
        None if body && quiet => redraw(core, journal, first.section),
        None => Ok(()),
    });
    run.redraw |= quiet && !body;
    let same = done.and_then(|()| {
        if body && todo.iter().any(|(_, job)| !still(job)) {
            own.pending(run).into_iter().for_each(|p| p.settle_lines(core, journal.hwpx));
        }
        paras.iter().try_fold(true, |same, p| Ok(same && capture(core, &p.at)? == *p))
    });
    if matches!(same, Ok(false)) {
        if run.changed {
            run.later.extend_from_slice(paras);
        }
        run.changed = true;
        if !body {
            run.headed.extend(headed(core, paras));
        }
        return Ok(Executed::Changed);
    }
    // 실패했거나(일부 바뀌었을 수 있다), 값은 같지만 rhwp가 줄 배치를 다시 쟀을 수 있다(크기 같은 값 등). 기록하지 않으므로 모형도
    // 입히기 전으로 되살린다.
    let back = own.put(core, run, first);
    match (same, back) {
        (Ok(_), back) => back.map(|()| Executed::Unchanged),
        (Err(e), back) => {
            if let Err(re) = back {
                eprintln!("빛글: 실패한 모양 입히기 되살리기 실패: {}", re.detail);
            }
            Err(e)
        }
    }
}

/// 모형의 번호만 바꾼 모양을 푼다. 칸이면 구역을 통째로 다시 조판하지 않는다: 글자처럼 놓인 표의 높이를 맞출 표시가 지워진다
/// (`left_marks::carrying`). 줄을 다시 재도 되는 문단 `t`에 지금 문단 모양을 다시 입히면 새 모양이 풀리고 표시도 남는다.
fn settle_quiet(core: &mut DocumentCore, t: &TextPos) -> Result<(), EngineError> {
    let s = t.section as usize;
    let failed = rhwp_err("서식 옮기기: 구역 다시 맞추기");
    if t.cell.is_empty() {
        return core.refresh_section_native(s).map_err(failed);
    }
    let shape = brush::para_mut(core, t)?.para_shape_id;
    core.set_cell_para_shape_id_by_path(s, t.para as usize, &path_of(t), shape).map(drop).map_err(failed)
}

/// 여러 모양을 이어 입히는 동안 구역을 다시 맞추는 일을 끝으로 미룬다.
struct Coat {
    /// 본문 문단 모양을 입힐 창(원고지 구역이면 없다).
    window: Option<Window>,
    /// 모형의 번호만 바꾸어 풀어 둔 모양이 낡았다.
    stale: bool,
}

impl Coat {
    fn lay(&mut self, core: &mut DocumentCore, cmd: &EditCmd, t: &Target, job: &Job) -> Result<(), EngineError> {
        if matches!(job, Job::Look(stroke) if !stroke.flows()) {
            self.stale = true;
            return apply_job(core, cmd, t, job);
        }
        match (cmd, &mut self.window) {
            (EditCmd::FormatParas { .. }, Some(w)) => return w.apply(core, cmd, t, job),
            // 본문의 글자 모양은 구역의 문단 조합에서 그 문단만 고친다: 창으로 줄어 있으면 먼저 맞춘다.
            (_, Some(w)) => w.settle(core)?,
            _ => {}
        }
        apply_job(core, cmd, t, job)?;
        // 칸의 문단은 조합이 따로 없어 모양을 새로 풀기만 하면 되고, 줄을 다시 재는 길이 그것을 한다.
        self.stale &= t.pos.cell.is_empty();
        Ok(())
    }

    /// `last`는 마지막으로 모양을 입힌 문단이다. 방금 넣은 글이라 줄을 다시 재도 된다.
    fn finish(self, core: &mut DocumentCore, last: &Target) -> Result<(), EngineError> {
        if self.stale || self.window.is_some_and(|w| w.dirty) {
            return settle_quiet(core, &last.pos);
        }
        Ok(())
    }
}

/// `cmds`의 맨 앞에서 이어지는 본보기 모양 명령 가운데 [`exec_looks`]로 한 번에 입힐 수(한 그릇의 것만). 머리말·꼬리말·각주는 글
/// 고치기와 같은 길로 하나씩 입힌다. 창을 끈 시험에서는 0이다.
pub(crate) fn run_of_looks<'a>(core: &DocumentCore, cmds: impl IntoIterator<Item = &'a EditCmd>) -> usize {
    let start = |cmd: &'a EditCmd| match cmd {
        EditCmd::FormatChars { start, props: CharProps { brush: Some(_), .. }, .. } => Some(start),
        EditCmd::FormatParas { start, props: ParaProps { brush: Some(_), .. }, .. } => Some(start),
        _ => None,
    };
    let mut cmds = cmds.into_iter().map_while(start).peekable();
    let Some(first) = cmds.peek().copied().filter(|at| style::format_window_enabled() && !zone_edit::is_in(core, at)) else { return 0 };
    cmds.take_while(|at| same_container(first, at)).count()
}

/// 방금 넣은 글에 잇단 본보기 모양 명령들을 한 번에 입힌다. 문서와 되돌릴 값은 하나씩 [`exec_targets`]로 입혀 [`gather`]로 모은 것과 같다. 모양이
/// 번갈아 나오는 긴 글은 명령이 수천 개라, 구역을 명령마다 다시 맞추지 않고 끝에 한 번만 맞춘다. 글자처럼 놓인 표의 칸이면 그 글로 바뀐 줄에 표의
/// 높이를 맞출 표시가 남아 있어야 하므로 명령이 하나여도 이 길로 한다([`settle_quiet`]). `runs`는 (명령, 그 명령이 입힐 이어진 문단 무리)이고
/// 모두 한 그릇의 것이다([`run_of_looks`]). 바꾼 것이 없는 명령은 답에 없다. 실패하면 모두 되살린다. `stop`은 시험 고리: 그 순번에서
/// 실패를 흉내 낸다.
pub(crate) fn exec_looks(
    core: &mut DocumentCore,
    journal: &mut EditJournal,
    runs: &[(&EditCmd, Vec<Target>)],
    stop: Option<usize>,
) -> Result<Vec<Applied>, EngineError> {
    let all = || runs.iter().flat_map(|(_, targets)| targets);
    let (Some(low), Some(last)) = (all().min_by_key(|t| t.pos.para), all().max_by_key(|t| t.pos.para)) else { return Ok(Vec::new()) };
    let (first, last) = (&low.pos, &last.pos);
    let window = runs.iter().find(|(cmd, _)| matches!(cmd, EditCmd::FormatParas { .. })).and_then(|(cmd, _)| Window::new(core, cmd, first));
    let mut coat = Coat { window, stale: false };
    let (mut pending, mut paras, mut out) = (None, Vec::new(), Vec::<Applied>::new());
    let lay = |core: &mut DocumentCore| {
        let mut end = low;
        for (k, (cmd, targets)) in runs.iter().enumerate() {
            if stop == Some(k) {
                return Err(EngineError::edit_failed("시험 고리: 실패 흉내"));
            }
            let jobs = brush::plan(core, cmd, targets)?.ok_or_else(EngineError::bad_position)?;
            if jobs.iter().all(Option::is_none) {
                continue;
            }
            for t in targets {
                paras.push(capture(core, &t.pos)?);
            }
            touch(core, journal, first)?;
            if pending.is_none() {
                pending = Some(Pending::of(core, first, last)?);
            }
            for (t, job) in targets.iter().zip(&jobs) {
                if let Some(job) = job {
                    coat.lay(core, cmd, t, job)?;
                    end = t;
                }
            }
            let forward = forward_of(cmd, targets);
            out.push(Applied { caret: caret_of(&forward), forward, undo: Undo::Held });
        }
        coat.finish(core, end)
    };
    let done = lay(core);
    if let (Ok(()), Some(p)) = (&done, &pending) {
        if first.cell.is_empty() {
            p.settle_lines(core, journal.hwpx);
        } else {
            let headed = headed(core, &paras);
            if !headed.is_empty() {
                // 번호를 정하려고 구역을 다시 짜면 표의 높이를 맞출 표시가 지워진다. 배치 끝에서 되살려 맞춘다.
                journal.watch.lose();
                refold_cells(core, &headed);
            }
        }
    }
    let layout = pending.map(|p| p.finish(core));
    if let Err(e) = done {
        if let Some(Err(re)) = layout.map(|l| l.put(core)) {
            eprintln!("빛글: 실패한 모양 입히기 되살리기 실패: {}", re.detail);
        }
        return Err(e);
    }
    if let Some(head) = out.first_mut() {
        head.undo = Undo::Restyle { saves: Saves { paras, layout: layout.map(|l| Arc::new(l.into())) } };
    }
    Ok(out)
}

/// 화면에서 온 종류를 지은 문서의 문단 종류로. 제목 수준이 1~6 밖이면 `BAD_ARGS`.
pub(crate) fn block_target(block: BlockKind) -> Result<ParaKind, EngineError> {
    Ok(match block {
        BlockKind::Body => ParaKind::Body,
        BlockKind::Heading(n) if (1..=6).contains(&n) => ParaKind::Heading(n),
        BlockKind::Heading(_) => return Err(bad_args(ErrorCode::BadArgs)),
        BlockKind::Bullet => ParaKind::Item { depth: 0, ordered: false },
        BlockKind::Nested(depth) if depth <= build::MAX_LIST_DEPTH => ParaKind::Item { depth, ordered: false },
        BlockKind::Nested(_) => return Err(bad_args(ErrorCode::BadArgs)),
        BlockKind::Number => ParaKind::Item { depth: 0, ordered: true },
        BlockKind::Same(_) => return Err(bad_args(ErrorCode::BadArgs)),
    })
}

/// 마크다운 문서의 `FormatChars` 하나(W3): 문단마다 표시(`marks.rs`)를 바꿔 글자 모양 구간을 다시 입힌다. 이미 그 값인
/// 문단은 건드리지 않는다. 되돌리기는 다른 모양 명령과 같은 갈무리(`Undo::Restyle`)다.
fn exec_marks(
    core: &mut DocumentCore,
    journal: &mut EditJournal,
    props: &CharProps,
    targets: &[Target],
) -> Result<(Undo, Executed), EngineError> {
    let todo: Vec<_> = targets.iter().filter_map(|t| marks::plan(core, &t.pos, t.span, props).map(|new| (&t.pos, new))).collect();
    let (Some((first, _)), Some((last, _))) = (todo.first(), todo.last()) else {
        return Ok((Undo::Restyle { saves: Saves::default() }, Executed::Unchanged));
    };
    let paras = todo.iter().map(|(pos, _)| capture(core, pos)).collect::<Result<Vec<_>, _>>()?;
    touch(core, journal, first)?;
    if todo.iter().all(|(pos, _)| quick::takes(core, journal, pos)) {
        todo.iter().try_for_each(|(pos, new)| quick::mark(core, journal, pos, new))?;
        return Ok((Undo::Held, Executed::Changed));
    }
    quick::catch_up(core, journal)?;
    let pending = Pending::of(core, first, last)?;
    let done = todo.iter().try_for_each(|(pos, new)| marks::put(core, pos, new));
    if let Err(e) = done {
        if let Err(re) = pending.finish(core).put(core) {
            eprintln!("빛글: 실패한 표시 입히기 되살리기 실패: {}", re.detail);
        }
        return Err(e);
    }
    let saves = Saves { paras, layout: Some(Arc::new(pending.finish(core).into())) };
    Ok((Undo::Restyle { saves }, Executed::Changed))
}

/// `SetBlockKind` 하나(W2): 문단마다 글자의 바탕을 그 종류의 글자 모양으로 두고(표시는 그대로, W3) 문단 모양을 바꾼다. 모양 id는 문서의 모양
/// 표에서 찾는다(`build::ids_of`. 없으면 지은 문서가 아니므로 거절). 이미 그 종류인 문단은 건드리지 않는다. 되돌리기는
/// 다른 모양 명령과 같은 갈무리(`Undo::Restyle`)다. 고칠 수 있는 문서인지는 부르는 쪽(`DocEngine::exec_format`)이 본다.
fn exec_block(
    core: &mut DocumentCore,
    journal: &mut EditJournal,
    cmd: &EditCmd,
    block: BlockKind,
    targets: &[Target],
) -> Result<(Undo, Executed), EngineError> {
    let mut todo = Vec::new();
    // 받은 모양을 입힌 문서(ODT)면 문단마다 입을 모양. 다른 문단을 보고 정하므로 창(`Window`)으로 줄이기 전에 정한다.
    let mut frames: Vec<(u16, u32)> = Vec::new();
    let mut plain = None;
    if let BlockKind::Same(n) = block {
        let like = looks::frame_of(core, n as usize).ok_or_else(|| bad_args(ErrorCode::BadArgs))?;
        for t in targets {
            if paragraph(core, &t.pos)?.para_shape_id != like.0 {
                todo.push(t);
                frames.push(like);
            }
        }
    } else {
        let kind = block_target(block)?;
        if build::ids_of(core, kind).is_none() {
            return Err(bad_args(ErrorCode::BadArgs));
        }
        for t in targets {
            if build::kind_of(core, paragraph(core, &t.pos)?) != Some(kind) {
                todo.push(t);
            }
        }
        frames = looks::frames_for(core, todo.iter().map(|t| &t.pos), kind, journal);
        // 마크다운의 빠른 길은 종류만 바꾼다.
        plain = frames.is_empty().then_some(kind);
    }
    let (Some(first), Some(last)) = (todo.first(), todo.last()) else {
        return Ok((Undo::Restyle { saves: Saves::default() }, Executed::Unchanged));
    };
    let paras = todo.iter().map(|t| capture(core, &t.pos)).collect::<Result<Vec<_>, _>>()?;
    touch(core, journal, &first.pos)?;
    if let Some(kind) = plain.filter(|_| todo.iter().all(|t| quick::takes(core, journal, &t.pos))) {
        todo.iter().try_for_each(|t| quick::retype(core, journal, &t.pos, kind))?;
        return Ok((Undo::Held, Executed::Changed));
    }
    quick::catch_up(core, journal)?;
    let pending = Pending::of(core, &first.pos, &last.pos)?;
    let mut window = if todo.len() > 1 { Window::new(core, cmd, &first.pos) } else { None };
    let mut done = Ok(());
    for (i, t) in todo.iter().enumerate() {
        let job = frames.get(i).map_or_else(|| Job::Json(String::new()), |f| Job::Frame(f.0, f.1));
        done = match window.as_mut() {
            Some(w) => w.apply(core, cmd, t, &job),
            None => apply_job(core, cmd, t, &job),
        };
        if done.is_err() {
            break;
        }
    }
    if let (Ok(()), Some(w)) = (&done, window) {
        done = w.finish(core);
    }
    if let Err(e) = done {
        if let Err(re) = pending.finish(core).put(core) {
            eprintln!("빛글: 실패한 종류 바꾸기 되살리기 실패: {}", re.detail);
        }
        return Err(e);
    }
    let saves = Saves { paras, layout: Some(Arc::new(pending.finish(core).into())) };
    Ok((Undo::Restyle { saves }, Executed::Changed))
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
    exec_targets(core, journal, cmd, &all, true, &mut deco::Seen::default()).map(|(a, _)| a)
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
        if let Some(id) = s.tail.filter(|_| now.tail != s.tail) {
            brush::para_mut(core, &s.at)?.apply_char_shape_range(0, 0, id);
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
    let layout = saves.layout.as_ref().and_then(|l| l.get());
    match layout.map(|l| l.lay(core).and_then(|()| redraw(core, journal, l.section))) {
        Some(Ok(())) => return Ok(first.at.clone()),
        Some(Err(e)) => eprintln!("빛글: 모양 되돌리기 갈무리를 쓸 수 없음(문단 값으로 되살림): {}", e.detail),
        None => {}
    }
    restore(core, layout.map_or(&[], |l| &l.later))?;
    restore(core, saves)?;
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
            let (a, _) = exec_targets(&mut e.core, &mut e.journal, cmd, &all, true, &mut e.undecorated).unwrap();
            close(&mut e.core, &mut e.journal).unwrap();
            e.core.end_batch_native().unwrap();
            let Undo::Restyle { saves } = a.undo else { panic!("모양 역연산") };
            saves.layout.and_then(Arc::into_inner).and_then(OnceLock::into_inner).expect("갈무리")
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
