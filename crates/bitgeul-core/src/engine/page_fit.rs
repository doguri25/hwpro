//! 용지를 바꾼 뒤 화면과 저장본을 같게 맞추기(두 번째 바퀴 N3).
//!
//! 본문 폭이 바뀐 구역을 rhwp가 다시 접은 화면과, 그 문서를 저장해 다시 연 화면은 그대로 두면 다르다. 까닭은 넷이다(첨자 크기는
//! 여는 길이 맞춘다: `preserve::open_core`).
//! 1. **스스로 잰 줄.** 다시 접은 문단은 rhwp가 잰 줄 배치(비트 31)를 모형에 지니지만, 한/글이 쓴 구역의 저장본에서는 병합이
//!    그 줄을 뺀다(`preserve::page_def` "hwp의 표지"). rhwp는 줄 배치가 없는 문단을 다르게 놓는다(문단 위 간격, 표 둘레).
//!    `settle_pages`가 모형에서도 그 줄을 비운다. 글을 고치면 그 문단에 다시 생기므로 고칠 때마다 비운다. rhwp가 쓴(표지가 인증하는)
//!    구역에서는 줄이 저장본에 남지만, 원본에 줄이 없던 문단에는 병합이 줄을 넣지 않으므로 그런 문단만 비운다.
//!    칸 안의 줄은 저장본에도 남지만 표지는 rhwp가 열 때 지우므로 화면에서도 표지만 지운다. 다만 원본에 줄이 없던 칸 문단을 고치지
//!    않았으면 저장본에도 없으므로 처음 열었을 때의 상태로 둔다(글이 있으면 줄 없음, 빈 문단이면 rhwp가 잰 줄과 표지).
//! 2. **고친 문서 표시.** rhwp는 원본 구역 바이트의 봉인(`raw_provenance`)만 남고 바이트가 없는 구역이 하나라도 있으면 이
//!    세션에서 고친 문서로 보고(`session_edited`) 문서 전체의 세로 자리를 다른 규칙으로 놓는다. 다시 연 저장본에는 그런 표시가
//!    없다. 고치는 묶음이 봉인을 떼고 시작해 바이트가 남은 구역에만 돌려놓는다(`DocEngine::begin_batch`. 봉인은 바이트를 다시 쓸지
//!    정할 때만 쓰므로 저장 바이트는 같다).
//! 3. **표 높이.** 칸의 글을 고친 표를 내보낼 때 rhwp는 저장 사본에만 표 높이를 잰 값으로 키워 적고(`grown_table_heights`) 화면의
//!    표에는 옛 높이를 둔다. `settle_pages`가 그 높이를 화면의 표로 옮겨 두었다가 다음 배치를 시작할 때 도로 놓는다(rhwp의 명령은
//!    늘 옛 높이에서 시작한다). 저장이 원본 높이를 지키는 표는 옮기지 않는다: 손대지 않은 표와, 단위 안 병합을 하는데 줄 수가
//!    그대로인 표(`preserve::inner_hwp`·`inner_hwpx` "높이 규칙"). odt와 마크다운은 거꾸로다. 저장본을 열 때 문서를 새로 지으므로, 지을 때(`build.rs`)와
//!    고칠 때 모두 키우지 않은 높이를 둔다(`level_tables`).
//! 4. **열 때 새로 재는 줄.** hwpx(와 rhwp가 hwpx에서 만든 hwp)는 줄 배치가 없는 문단을 열 때 문서 차례대로 새로 잰다. 그 결과가
//!    다시 접은 것과 다른 문서가 드물게 있고(그림 옆 글), 같더라도 다시 접은 줄은 문단마다 자리 0에서 시작해 다음 고침에 쪽이 달리
//!    나뉜다. 시험 저장본을 다시 열어 그 줄을 옮긴다(`adopt_lines`). 그 뒤에 위아래로 뜬 표나 그림 바로 아래의 문단을 고치면 rhwp가 그 문단을 개체의 높이만큼 위로 당겨 놓는다. 고칠 때마다 다시
//!    내린다(`below_floats`).
//!
//! 그래도 저장이 거절할 문서는 용지를 바꾸지 않는다: `fit_to_saved`가 저장 스레드와 같은 병합·검증(`SaveSnapshot::merged`,
//! `check`)을 파일 없이 해 보고, 거절이면 `apply`가 실행 전 사본으로 되돌려 `NOT_EDITABLE`로 답한다.

use std::collections::hash_map::DefaultHasher;
use std::collections::BTreeMap;
use std::hash::{Hash, Hasher};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::Arc;

use rhwp::model::control::Control;
use rhwp::model::document::{Document, Section};
use rhwp::model::paragraph::{ColumnBreakType, LineSeg, Paragraph};
use rhwp::model::shape::{TextWrap, VertRelTo};
use rhwp::model::style::ParaShape;
use rhwp::model::table::{Cell, Table};
use rhwp::model::Padding;
use rhwp::DocumentCore;

use super::band::{common, stand_in};
use super::edit::rhwp_err;
use super::error::EngineError;
use super::format::{seg_end, Frame};
use super::host_row::{around, inline, line_of, ROUNDING};
use super::journal::Origin;
use super::save::Refusal;
use super::slot::{self, Bare, ReceivedLooks};
use super::table::height::set_total;
use super::DocEngine;
use crate::preserve::{look_walk, looks_alike, open_core, PreserveBase, UnitLock, VerifyFailure};
use crate::protocol::{CellStep, DocFormat, ErrorCode, HU_PER_PX};

/// rhwp가 스스로 잰 줄의 표지(줄 속성의 비트 31).
pub(super) const MADE: u32 = 0x8000_0000;

/// rhwp가 다시 접는 문단들: 문단 자신과 그 문단에 바로 달린 각주의 문단.
fn refolds(p: &Paragraph) -> impl Iterator<Item = &Paragraph> {
    let notes = p.controls.iter().filter_map(|c| match c {
        Control::Footnote(n) => Some(&n.paragraphs),
        _ => None,
    });
    std::iter::once(p).chain(notes.flatten())
}

/// `p`(와 바로 달린 각주)에서 스스로 잰 줄을 지닌 문단의 줄 배치를 비운다. 줄과 함께 정해진 배치 표지도 처음 값으로 둔다. 표 칸은
/// 건드리지 않는다(`settle_cells`). 바꾼 것이 있으면 참.
fn drop_made(p: &mut Paragraph) -> bool {
    let mut changed = p.line_segs.iter().any(|l| l.tag & MADE != 0) && clear_lines(p);
    for c in &mut p.controls {
        if let Control::Footnote(n) = c {
            n.paragraphs.iter_mut().for_each(|p| changed |= drop_made(p));
        }
    }
    changed
}

/// 줄 배치와, 줄과 함께 정해진 배치 표지를 처음 값으로 비운다. 비운 줄이 있으면 참.
pub(super) fn clear_lines(p: &mut Paragraph) -> bool {
    p.layout_space_metrics.clear();
    p.layout_object_projection = false;
    p.layout_float_band = false;
    p.layout_only_fill_lines = 0;
    !std::mem::take(&mut p.line_segs).is_empty()
}

/// `paras`의 표 칸들(안쪽 표까지)에 받은 줄 배치가 하나도 없는가.
pub(super) fn cells_are_bare(paras: &[Paragraph]) -> bool {
    let own = |p: &Paragraph| if p.text.is_empty() { p.line_segs.iter().all(|l| l.tag & MADE != 0) } else { p.line_segs.is_empty() };
    let mut tables = paras.iter().flat_map(|p| &p.controls).filter_map(|c| match c {
        Control::Table(t) => Some(t),
        _ => None,
    });
    tables.all(|t| t.cells.iter().all(|c| c.paragraphs.iter().all(own) && cells_are_bare(&c.paragraphs)))
}

/// 스스로 잰 줄이 새로 열 때 짜는 줄과 같은 문단인가. 줄바꿈이 든 글에서는 글자가 없는 줄의 높이를 달리 센다.
fn folds_alike(p: &Paragraph) -> bool {
    !p.text.contains('\n')
}

/// 줄 배치를 받지 않은 구역에서, 스스로 잰 줄을 비우지 않고 둘 문단(칸)의 수.
const KEPT: usize = 4;

/// 줄 배치를 받지 않은 칸들에서, 고치며 생긴 줄을 저장본을 새로 열 때처럼 둔다: 글이 있는 문단은 줄이 없고 빈 문단은 스스로 잰 줄이 있다. 문단이
/// 하나인 칸은 표지만 단다. `few`면 줄이 있는 칸이 [`KEPT`]개까지일 때만(보통의 글 치기) 그런다. 다시 짜야 하면 참.
fn drop_cell_lines(p: &mut Paragraph, few: bool) -> bool {
    let mut changed = false;
    for c in &mut p.controls {
        let Control::Table(t) = c else { continue };
        let keeps = !few || t.cells.iter().filter(|c| c.paragraphs.iter().any(|p| !p.text.is_empty() && !p.line_segs.is_empty())).count() <= KEPT;
        for c in &mut t.cells {
            let alone = keeps && c.paragraphs.len() == 1 && c.paragraphs.iter().all(folds_alike);
            for p in &mut c.paragraphs {
                // 고친 칸이라는 표시가 남으면 줄이 같아도 높이를 달리 센다.
                changed |= std::mem::take(&mut p.cell_lines_edited) && !alone;
                p.cell_vpos_reset = None;
                if !p.text.is_empty() && !alone {
                    changed |= !p.line_segs.is_empty() && clear_lines(p);
                }
                for l in p.line_segs.iter_mut().filter(|l| l.tag & MADE == 0) {
                    l.tag |= MADE;
                    changed |= l.vertical_pos != 0 && !alone;
                    if !alone {
                        l.vertical_pos = 0;
                    }
                }
                changed |= drop_cell_lines(p, few);
            }
        }
    }
    changed
}

/// 표에 적힌 높이를 줄마다 적힌 높이의 합으로 둔다(안쪽 표까지, 글자처럼 놓인 표는 빼고). 바꾼 것이 있으면 참. rhwp는 글에 맞추어 자란 높이를 내보낼
/// 때만 적는다. 지은 문서(odt와 마크다운)에서 그대로 두면 새로 연 문서의 표에만 그 높이가 있어, 쪽의 처음이나 끝에 놓인 표와 그 뒤의 글이 화면과
/// 다른 자리에 놓인다.
pub(super) fn level_tables(p: &mut Paragraph) -> bool {
    let mut changed = false;
    for c in &mut p.controls {
        let Control::Table(t) = c else { continue };
        if let Some(own) = own_height(t) {
            set_total(t, own);
            changed = true;
        }
        for p in t.cells.iter_mut().flat_map(|c| &mut c.paragraphs) {
            changed |= level_tables(p);
        }
    }
    changed
}

/// 줄마다 적힌 높이의 합. 표에 적힌 높이가 이미 그것이거나 글자처럼 놓인 표면 `None`.
fn own_height(t: &Table) -> Option<i64> {
    let own = t.get_row_heights().into_iter().map(i64::from).sum::<i64>().clamp(1, i64::from(u32::MAX));
    (!t.common.treat_as_char && own != i64::from(t.common.height)).then_some(own)
}

/// 칸 문단의 줄이 다시 연 저장본에서 지닐 상태.
#[derive(Clone, Copy)]
enum CellState {
    /// 줄이 없다.
    Bare,
    /// 줄이 있고 "스스로 잼" 표지가 서 있다(참)/없다(거짓).
    Lines(bool),
    /// 지금 그대로다.
    AsIs,
}

/// `p`의 칸 문단(안쪽 표까지)마다 줄을 `state`가 말하는 상태로 둔다. `path`는 `p`까지의 칸 길. 바꾼 것이 있으면 참.
fn settle_cells(p: &mut Paragraph, path: &mut Vec<CellStep>, state: &impl Fn(&[CellStep], &Paragraph) -> CellState) -> bool {
    let mut changed = false;
    for (control, c) in (0u32..).zip(&mut p.controls) {
        let Control::Table(t) = c else { continue };
        for (cell, c) in (0u32..).zip(&mut t.cells) {
            for (para, p) in (0u32..).zip(&mut c.paragraphs) {
                path.push(CellStep { control, cell, para });
                match state(path, p) {
                    CellState::Bare => changed |= clear_lines(p),
                    CellState::Lines(made) => {
                        for l in p.line_segs.iter_mut().filter(|l| (l.tag & MADE != 0) != made) {
                            l.tag ^= MADE;
                            changed = true;
                        }
                    }
                    CellState::AsIs => {}
                }
                changed |= settle_cells(p, path, state);
                path.pop();
            }
        }
    }
    changed
}

/// (구역, 원본 문단) → 그 문단의 컨트롤마다 표의 줄 수.
type HostTables = BTreeMap<(u32, u32), Vec<Option<CellLines>>>;

/// 단위 안 병합을 하는 문단의 표마다 받은 줄 수. 저장은 줄 수가 그대로인 표의 적힌 높이를 지킨다(`preserve::inner_hwp`·`inner_hwpx`
/// "높이 규칙").
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct KeptHeights {
    hwpx: bool,
    tables: Arc<HostTables>,
    /// 비운 누름틀의 문단을 가리는 것([`slot::leaves_lines_out`]).
    bare: Bare,
}

impl KeptHeights {
    /// 지금 저장하면 원본 문단 `para`의 `control`번 표 `t`의 적힌 높이가 받은 값으로 남는가.
    pub(super) fn holds(&self, section: u32, para: u32, control: usize, t: &Table) -> bool {
        let was = self.tables.get(&(section, para)).and_then(|v| v.get(control)?.as_ref());
        was.is_some_and(|o| same_lines(t, o, &|p, o| self.same_count(p, o)))
    }

    /// 병합이 세는 줄 수가 같은가. hwpx에는 rhwp가 잰 줄을 적지 않고, 적힌 줄이 없으면 글과 모양이 그대로여야 한다. 받은 값을 비운 누름틀의
    /// 문단은 줄을 빼고 내보내지만 병합이 화면의 줄 수를 따로 받는다(`EditJournal::unlined`).
    fn same_count(&self, p: &Paragraph, o: &CellPara) -> bool {
        if !self.hwpx {
            return p.line_segs.len() == o.lines;
        }
        match o.unstored {
            Some(was) => para_digest(p) == was,
            None => p.line_segs.len() == o.lines && (p.line_segs.iter().all(|l| l.tag & MADE == 0) || slot::leaves_lines_out(p, &self.bare)),
        }
    }
}

/// 고치기 전 모형(파일 머리 1·3): 구역 → 최상위 문단(원본 번호). 기준을 만들 때 적는다.
#[derive(Default)]
pub(super) struct Before(Vec<Vec<ParaBefore>>);

struct ParaBefore {
    /// 문단이나 바로 달린 각주에 줄 배치 없는 문단이 있다.
    bare: bool,
    /// 표를 품었으면 그 표들.
    host: Option<HostPara>,
}

/// 표를 품은 최상위 문단 하나.
struct HostPara {
    /// 줄 배치 없이 와서 rhwp가 열 때 칸 글을 잰 문단이면 칸들의 지문(`cells_digest`): 지문이 그대로인 동안 병합은 원본 단위를 쓴다.
    cells: Option<u64>,
    /// 그렇게 잰 칸 가운데 rhwp가 내보낼 때 높이를 다시 재는 것이 있었다(`has_reflowed_cells`).
    reflowed: bool,
    tables: Vec<Option<CellLines>>,
}

/// 표 하나: 칸마다 그 문단들.
#[derive(Clone, Debug, PartialEq)]
struct CellLines(Vec<Vec<CellPara>>);

/// 칸 문단 하나.
#[derive(Clone, Debug, PartialEq)]
struct CellPara {
    lines: usize,
    /// 원본에 줄 배치가 없던 문단이면(줄이 없거나 rhwp가 열 때 쟀다) 그 글의 지문(`para_digest`).
    unstored: Option<u64>,
    tables: Vec<Option<CellLines>>,
}

/// 화면에 옮겨 둔 높이를 도로 놓을 것: 구역, 문단, 그 문단의 표·칸 높이(`heights` 차례).
pub(super) type Adopted = (u32, u32, Vec<u32>);

impl Before {
    pub(super) fn of(doc: &Document) -> Before {
        let host = |p: &Paragraph| {
            p.controls.iter().any(is_table).then(|| {
                let (reflowed, tables) = (has_reflowed_cells(p), tables_of(p));
                HostPara { cells: (reflowed || any_unstored(&tables)).then(|| cells_digest(p)), reflowed, tables }
            })
        };
        let para = |p: &Paragraph| ParaBefore { bare: refolds(p).any(|p| p.line_segs.is_empty()), host: host(p) };
        Before(doc.sections.iter().map(|s| s.paragraphs.iter().map(para).collect()).collect())
    }

    fn at(&self, section: u32, para: u32) -> Option<&ParaBefore> {
        self.0.get(section as usize)?.get(para as usize)
    }

    fn host(&self, section: u32, para: u32) -> Option<&HostPara> {
        self.at(section, para)?.host.as_ref()
    }

    /// 기준 `base`로 저장할 때 적힌 높이를 지킬 수 있는 표들. 없으면 처음 값이라, 되돌린 편집 지도가 처음과 같다.
    pub(super) fn kept_heights(&self, base: &PreserveBase, hwpx: bool, received: &ReceivedLooks) -> KeptHeights {
        let mut tables = BTreeMap::new();
        for (s, paras) in (0u32..).zip(&self.0) {
            for (p, host) in (0u32..).zip(paras).filter_map(|(p, b)| Some((p, b.host.as_ref()?))) {
                if matches!(base.unit_lock(s, p), UnitLock::Inner(_)) {
                    tables.insert((s, p), host.tables.clone());
                }
            }
        }
        if tables.is_empty() {
            return KeptHeights::default();
        }
        KeptHeights { hwpx, tables: Arc::new(tables), bare: received.bare() }
    }
}

impl HostPara {
    /// 원본 칸 길 `path`의 문단.
    fn cell_para(&self, path: &[CellStep]) -> Option<&CellPara> {
        let mut tables = &self.tables;
        let mut at = None;
        for s in path {
            let t = tables.get(s.control as usize)?.as_ref()?;
            let p = t.0.get(s.cell as usize)?.get(s.para as usize)?;
            tables = &p.tables;
            at = Some(p);
        }
        at
    }
}

fn any_unstored(tables: &[Option<CellLines>]) -> bool {
    tables.iter().flatten().flat_map(|t| t.0.iter().flatten()).any(|p| p.unstored.is_some() || any_unstored(&p.tables))
}

/// 문단 하나의 글과 그 모양의 지문(줄 배치와 안쪽 표는 보지 않는다).
fn para_digest(p: &Paragraph) -> u64 {
    let mut h = DefaultHasher::new();
    hash_para(p, &mut h);
    h.finish()
}

fn hash_para(p: &Paragraph, h: &mut DefaultHasher) {
    (&p.text, p.para_shape_id, p.style_id, p.controls.len()).hash(h);
    p.char_shapes.iter().for_each(|s| (s.start_pos, s.char_shape_id).hash(h));
}

/// 표와 칸의 모양·크기, 칸 글과 그 모양의 지문(안쪽 표까지). 병합과 같이 줄 배치는 보지 않는다.
fn cells_digest(p: &Paragraph) -> u64 {
    fn walk(p: &Paragraph, h: &mut DefaultHasher) {
        for c in &p.controls {
            let Control::Table(t) = c else { continue };
            let pad = |p: &Padding| (p.left, p.right, p.top, p.bottom);
            (t.cells.len(), t.common.width, t.common.height, t.border_fill_id, t.cell_spacing, pad(&t.padding)).hash(h);
            for c in &t.cells {
                (c.row, c.col, c.row_span, c.col_span, c.width, c.height, c.border_fill_id, pad(&c.padding)).hash(h);
                (c.vertical_align as u8, c.paragraphs.len()).hash(h);
                for p in &c.paragraphs {
                    hash_para(p, h);
                    walk(p, h);
                }
            }
        }
    }
    let mut h = DefaultHasher::new();
    walk(p, &mut h);
    h.finish()
}

fn is_table(c: &Control) -> bool {
    matches!(c, Control::Table(_))
}

/// 표가 없는 문단은 빈 열이다(대부분이다).
fn tables_of(p: &Paragraph) -> Vec<Option<CellLines>> {
    let para = |p: &Paragraph| CellPara {
        lines: p.line_segs.len(),
        unstored: (p.line_segs.is_empty() || p.line_segs.iter().any(|l| l.tag & MADE != 0)).then(|| para_digest(p)),
        tables: tables_of(p),
    };
    let cell = |c: &Cell| c.paragraphs.iter().map(para).collect();
    let lines = |c: &Control| match c {
        Control::Table(t) => Some(CellLines(t.cells.iter().map(cell).collect())),
        _ => None,
    };
    match p.controls.iter().any(is_table) {
        true => p.controls.iter().map(lines).collect(),
        false => Vec::new(),
    }
}

/// 표 안(모든 깊이)의 문단 수와 줄 수(`same`)가 `o`와 같은가: 그러면 단위 안 병합이 원본 높이를 지킨다.
fn same_lines(t: &Table, o: &CellLines, same: &impl Fn(&Paragraph, &CellPara) -> bool) -> bool {
    let inner = |(c, o): (&Control, &Option<CellLines>)| match (c, o) {
        (Control::Table(t), Some(o)) => same_lines(t, o, same),
        (c, o) => o.is_none() && !is_table(c),
    };
    let para = |(p, o): (&Paragraph, &CellPara)| {
        same(p, o)
            && match o.tables.is_empty() {
                true => !p.controls.iter().any(is_table),
                false => p.controls.len() == o.tables.len() && p.controls.iter().zip(&o.tables).all(inner),
            }
    };
    let cell = |(c, ps): (&Cell, &Vec<CellPara>)| c.paragraphs.len() == ps.len() && c.paragraphs.iter().zip(ps).all(para);
    t.cells.len() == o.0.len() && t.cells.iter().zip(&o.0).all(cell)
}

/// 문단의 표마다 표 높이와 칸 높이들에 차례로 `f`를 부른다(안쪽 표까지, 깊이 먼저).
fn heights(p: &mut Paragraph, f: &mut impl FnMut(&mut u32)) {
    for c in &mut p.controls {
        let Control::Table(t) = c else { continue };
        f(&mut t.common.height);
        for c in &mut t.cells {
            f(&mut c.height);
            c.paragraphs.iter_mut().for_each(|p| heights(p, f));
        }
    }
}

/// `heights` 차례로 적어 둔 높이를 놓는다.
pub(super) fn put_heights(p: &mut Paragraph, high: &[u32]) {
    let mut high = high.iter();
    heights(p, &mut |h| *h = high.next().copied().unwrap_or(*h));
}

/// 칸 글을 다시 짠 표가 있는가(rhwp가 내보낼 때 높이를 다시 재는 표, `has_reflowed_cell_text`와 같은 판정).
fn has_reflowed_cells(p: &Paragraph) -> bool {
    let made = |p: &Paragraph| p.layout_space_metrics.iter().zip(&p.line_segs).any(|((at, _), l)| *at == l.text_start);
    p.controls.iter().any(|c| match c {
        Control::Table(t) => t.cells.iter().flat_map(|c| &c.paragraphs).any(|p| made(p) || has_reflowed_cells(p)),
        _ => false,
    })
}

/// 저장 사본의 문단 `out`에서 표와 칸의 높이를 옮긴다. `kept`(단위 안 병합을 하는 문단의 원본 줄 수)와 줄 수가 같은 표는 둔다.
/// 바꾼 것이 있으면 참.
fn adopt_heights(p: &mut Paragraph, out: &Paragraph, kept: &[Option<CellLines>]) -> bool {
    let mut changed = false;
    for (k, (c, o)) in p.controls.iter_mut().zip(&out.controls).enumerate() {
        let (Control::Table(t), Control::Table(u)) = (c, o) else { continue };
        let was = kept.get(k).and_then(Option::as_ref);
        let keep = was.is_some_and(|o| same_lines(t, o, &|p, o| p.line_segs.len() == o.lines));
        if !keep {
            changed |= std::mem::replace(&mut t.common.height, u.common.height) != u.common.height;
        }
        for (i, (c, d)) in t.cells.iter_mut().zip(&u.cells).enumerate() {
            if !keep {
                changed |= std::mem::replace(&mut c.height, d.height) != d.height;
            }
            let was = was.and_then(|o| o.0.get(i));
            for (j, (p, q)) in c.paragraphs.iter_mut().zip(&d.paragraphs).enumerate() {
                let inner = was.and_then(|o| o.get(j)).map_or(&[][..], |o| o.tables.as_slice());
                changed |= adopt_heights(p, q, inner);
            }
        }
    }
    changed
}

/// 지금 모형의 줄 배치로 문서를 다시 짜고 쪽을 나눈다. 용지가 그대로면 rhwp는 문단을 다시 접지 않는다.
fn recompose(core: &mut DocumentCore, section: u32) -> Result<(), EngineError> {
    match catch_unwind(AssertUnwindSafe(|| core.set_page_def_native(section as usize, "{}"))) {
        Ok(r) => r.map(drop).map_err(|e| EngineError::edit_failed(format!("화면 맞추기: {e}"))),
        Err(_) => Err(EngineError::edit_failed("화면 맞추기 중 패닉")),
    }
}

/// 줄 배치가 적히지 않은 문단 `p`에 저장본을 열 때 놓일 줄. 그 문단만 든 작은 문서를 본문 폭을 바꾸어 다시 접는다. 지금 줄과 다르게 나뉘면(옆의 개체
/// 따위) `None`.
pub(super) fn lines_on_open(core: &DocumentCore, s: usize, p: &Paragraph) -> Option<Vec<LineSeg>> {
    let doc = core.document();
    let mut section_def = doc.sections.get(s)?.section_def.clone();
    let right = section_def.page_def.margin_right;
    section_def.page_def.margin_right = right + HU_PER_PX;
    let refold = || {
        let mut small = stand_in(doc, vec![Section { section_def, paragraphs: vec![p.clone()], ..Section::default() }]);
        small.set_page_def_native(0, &format!("{{\"marginRight\":{right}}}")).ok()?;
        Some(std::mem::take(&mut small.document_mut().sections.first_mut()?.paragraphs.first_mut()?.line_segs))
    };
    let fresh = catch_unwind(AssertUnwindSafe(refold)).ok().flatten()?;
    (!fresh.is_empty() && p.line_segs.iter().map(|l| l.text_start).eq(fresh.iter().map(|l| l.text_start))).then_some(fresh)
}

/// 구역의 문단마다(그 문단의 각주까지) 줄의 틀.
type Frames = Vec<Vec<Frame>>;

fn frames_of(doc: &Document, section: u32) -> Option<Frames> {
    let s = doc.sections.get(section as usize)?;
    Some(s.paragraphs.iter().map(|p| refolds(p).map(Frame::of).collect()).collect())
}

/// 다시 연 저장본 `saved`의 줄을 화면의 구역 `sections`로 옮긴다. 문단의 짝이 맞지 않거나 다시 조판하지 못하면 거짓.
fn adopt_lines(core: &mut DocumentCore, saved: &DocumentCore, sections: &[u32]) -> bool {
    let all: Option<Vec<(u32, Frames)>> = sections.iter().map(|&s| Some((s, frames_of(saved.document(), s)?))).collect();
    all.is_some_and(|all| put_frames(core, all))
}

fn put_frames(core: &mut DocumentCore, all: Vec<(u32, Frames)>) -> bool {
    let shape = |v: &Frames| v.iter().map(Vec::len).collect::<Vec<_>>();
    let Some(&(first, _)) = all.first() else { return false };
    if all.iter().any(|(s, f)| frames_of(core.document(), *s).is_none_or(|live| shape(&live) != shape(f))) {
        return false;
    }
    for (s, frames) in all {
        let paras = &mut core.document_mut().sections[s as usize].paragraphs;
        for (p, frames) in paras.iter_mut().zip(frames) {
            let mut frames = frames.iter();
            if let Some(f) = frames.next() {
                f.put(p);
            }
            let notes = p.controls.iter_mut().filter_map(|c| match c {
                Control::Footnote(n) => Some(&mut n.paragraphs),
                _ => None,
            });
            notes.flatten().zip(frames).for_each(|(p, f)| f.put(p));
        }
    }
    recompose(core, first).is_ok()
}

/// 위아래로 뜬 표나 그림을 품은 문단 `host`가, 줄 없는 문단을 열 때 다음 줄(제자리 `y`, 높이 `height`)을 아래로 미는 만큼. rhwp가 열며 세로 자리를
/// 매기는 셈(`document.rs`의 `running_vpos`)과 같다: 문단 기준으로 내려 놓은 개체는 그 띠에 걸치는 줄만 밀고, 그 밖의 개체는 제 높이에서 글줄을 뺀 만큼 민다.
fn pushed(host: &Paragraph, y: i32, height: i32) -> i32 {
    let Some(top) = host.line_segs.first().map(|l| l.vertical_pos) else { return 0 };
    let lines: i32 = host.line_segs.iter().map(|l| l.line_height.saturating_add(l.line_spacing)).fold(0, i32::saturating_add);
    let (mut by, mut band): (i32, Option<(i32, i32)>) = (0, None);
    for c in &host.controls {
        let (common, margins) = match c {
            Control::Table(t) => (&t.common, i32::from(t.outer_margin_top) + i32::from(t.outer_margin_bottom)),
            Control::Picture(p) => (&p.common, 0),
            _ => continue,
        };
        if common.treat_as_char || common.text_wrap != TextWrap::TopAndBottom || common.height == 0 {
            continue;
        }
        let offset = common.vertical_offset as i32;
        let total = (common.height as i32).saturating_add(offset).saturating_add(margins);
        if total <= lines {
            continue;
        }
        if common.vert_rel_to == VertRelTo::Para && offset > 0 {
            let (from, to) = (top.saturating_add(offset), top.saturating_add(total));
            band = Some(band.map_or((from, to), |(a, b)| (a.min(from), b.max(to))));
        } else {
            by = by.saturating_add(total - lines);
        }
    }
    match band {
        Some((from, to)) if y.saturating_add(by).saturating_add(height) > from => by.max(to.saturating_sub(y)),
        _ => by,
    }
}

/// 옮겨 놓은 줄(`adopt_lines`)이 있는 구역에서, rhwp가 고치며 뜬 개체를 품은 문단의 줄에 바로 이어 놓은 문단을 개체 아래로 내린다. 옮긴 것이 있으면 참.
fn below_floats(paras: &mut [Paragraph], shapes: &[ParaShape]) -> bool {
    let gaps = |p: &Paragraph| shapes.get(usize::from(p.para_shape_id)).map_or((0, 0), |s| (s.spacing_before / 2, s.spacing_after / 2));
    let mut moved = false;
    for i in 1..paras.len() {
        let (above, rest) = paras.split_at_mut(i);
        let (host, next) = (&above[i - 1], &rest[0]);
        let (Some(end), Some(first)) = (seg_end(host), next.line_segs.first()) else { continue };
        if next.column_type != ColumnBreakType::None {
            continue;
        }
        let y = end.saturating_add(gaps(host).1).saturating_add(gaps(next).0);
        let by = pushed(host, y, first.line_height);
        // 반올림으로 하나쯤 다를 수 있다.
        if by > 1 && first.vertical_pos.abs_diff(y) <= 1 {
            rest.iter_mut().flat_map(|p| &mut p.line_segs).for_each(|l| l.vertical_pos = l.vertical_pos.saturating_add(by));
            moved = true;
        }
    }
    moved
}

/// 시험 저장의 거절: 까닭과, 검증까지 갔으면 그 병합본.
pub(super) struct Refused {
    pub(super) why: Refusal,
    merged: Option<Vec<u8>>,
}

impl DocEngine {
    /// 다시 접은 구역이 있는 문서의 화면을 저장본과 같은 상태로 둔다(파일 머리 1~3). 문서를 고치는 모든 길이 지나는 자리(`end_batch`,
    /// 배치를 끝내기 전)에서 부른다. 다시 접은 구역이 없으면 아무것도 하지 않고, 바꾼 것이 없으면 다시 짜지 않는다.
    pub(super) fn settle_pages(&mut self) -> Result<(), EngineError> {
        let refolded = self.journal.refolded_sections();
        let (Some(&first), Some(base)) = (refolded.first(), self.save_slot.base()) else { return Ok(()) };
        let drops = !self.measured_on_open();
        let left = self.core.document().sections.iter().filter(|s| s.raw_stream.is_some()).count();
        let mut changed = std::mem::take(&mut self.heights_released) | (left < self.raw_sections);
        let doc = self.core.document_mut();
        for (i, s) in (0u32..).zip(&mut doc.sections) {
            if !refolded.contains(&i) {
                continue;
            }
            if !drops {
                changed |= self.journal.laid(i) && below_floats(&mut s.paragraphs, &doc.doc_info.para_shapes);
                continue;
            }
            let certified = base.keeps_made_lines(i);
            for (k, p) in (0u32..).zip(&mut s.paragraphs) {
                let orig = match self.journal.origin(i, k, &[]) {
                    Origin::Orig { para, .. } => Some(para),
                    _ => None,
                };
                if !certified || orig.and_then(|o| self.before.at(i, o)).is_some_and(|w| w.bare) {
                    changed |= drop_made(p);
                }
                if !p.controls.iter().any(is_table) {
                    continue;
                }
                // 저장본의 칸 문단이 원본에서 오는가: 손대지 않은 단위이거나, 단위 안 병합에서 글이 그대로인 문단.
                let was = orig.and_then(|o| Some((o, self.before.host(i, o)?))).filter(|(o, w)| {
                    w.cells.is_some_and(|d| d == cells_digest(p)) || matches!(base.unit_lock(i, *o), UnitLock::Inner(_))
                });
                let as_opened = |path: &[CellStep], p: &Paragraph| {
                    let Origin::Orig { cell, .. } = self.journal.origin(i, k, path) else { return None };
                    let o = was?.1.cell_para(&cell)?;
                    let lines = if o.lines == 0 { CellState::Bare } else { CellState::Lines(true) };
                    (o.unstored? == para_digest(p)).then_some(lines)
                };
                let other = if certified { CellState::AsIs } else { CellState::Lines(false) };
                changed |= settle_cells(p, &mut Vec::new(), &|path, p| as_opened(path, p).unwrap_or(other));
            }
        }
        let touched = self.touched_tables(&refolded);
        if changed || !touched.is_empty() {
            recompose(&mut self.core, first)?;
        }
        if touched.is_empty() || !self.adopt_saved_heights(&base, &touched)? {
            return Ok(());
        }
        if drops {
            return recompose(&mut self.core, first);
        }
        // 용지로 다시 짜는 것만으로는 눌러 그리던 표를 새 높이로 다시 재지 않는다(`fill_lines`). 구역을 다시 재게 해 두면 배치를 끝낼 때 쪽까지 나뉘므로
        // 여기서 문서를 한 번 더 짜지 않는다.
        let mut sections: Vec<u32> = self.adopted.iter().map(|a| a.0).collect();
        sections.dedup();
        sections.iter().try_for_each(|s| self.core.refresh_section_native(*s as usize).map_err(rhwp_err("늘인 표 다시 재기")))
    }

    /// 줄 배치를 하나도 받지 않은 hwpx 구역(odt와 마크다운도 그렇다)에서, 고치며 생긴 줄을 저장본처럼 비운다. rhwp가 문단을 나누며 잰
    /// 줄에는 "스스로 잼" 표지가 없어, 위의 문단이 다시 밀리면 그 줄을 받은 파일의 쪽 바뀜으로 읽고 뒤의 글을 다음 쪽으로 보낸다.
    ///
    /// 줄이 있는 문단이 개체 없이 잇닿은 [`KEPT`]개까지이고 바로 아래도 개체가 아니면 표지만 달고 둔다. 그 줄은 어디에 놓일지에 끼어들지 않고, 구역을 모두 다시 짜지
    /// 않으므로 긴 문서에서 글을 치는 빠르기가 그대로다.
    pub(super) fn drop_own_lines(&mut self) -> Result<(), EngineError> {
        // 표를 글에 맞추어 놓는 규칙은 원문을 따로 두는 문서에만 쓴다. hwpx는 저장본도 화면의 문서에서 나온다.
        let built = self.journal.sourced();
        for (i, _) in self.journal.bare.iter().enumerate().filter(|(_, bare)| **bare) {
            let Some(s) = self.core.document_mut().sections.get_mut(i) else { continue };
            let cells = self.journal.bare_cells.get(i) == Some(&true);
            let mut dropped = false;
            if cells {
                for p in &mut s.paragraphs {
                    dropped |= drop_cell_lines(p, built);
                    dropped |= built && level_tables(p);
                }
            }
            let lined = |p: &Paragraph| !p.line_segs.is_empty();
            if let Some((first, last)) = s.paragraphs.iter().position(lined).zip(s.paragraphs.iter().rposition(lined)) {
                // 바로 아래가 개체를 품은 줄 없는 문단이면 두지 않는다. rhwp는 그 문단의 자리를 위 문단의 줄이 있을 때 달리 정한다.
                let next = !built || s.paragraphs.get(last + 1).is_none_or(|p| p.controls.is_empty());
                let run = &mut s.paragraphs[first..=last];
                if next && run.len() <= KEPT && run.iter().all(|p| lined(p) && p.controls.is_empty() && folds_alike(p)) {
                    run.iter_mut().flat_map(|p| &mut p.line_segs).for_each(|l| l.tag |= MADE);
                } else {
                    for p in run {
                        dropped |= clear_lines(p);
                    }
                }
            }
            if dropped {
                self.core.refresh_section_native(i).map_err(rhwp_err("스스로 잰 줄 비우기"))?;
            }
        }
        Ok(())
    }

    /// rhwp가 이 문서를 다시 열 때 줄 배치가 없는 본문 문단을 새로 재는가(rhwp `from_parsed_document`의 `include_empty`와 같은
    /// 조건).
    fn measured_on_open(&self) -> bool {
        let doc = self.core.document();
        let p = doc.layout_profile();
        let xml_lines = match self.format {
            DocFormat::Hwpx => doc.hwpx_origin_hwp_line_rules().is_none(),
            _ => doc.hwpx_origin_keeps_source_lines(),
        };
        xml_lines && !p.hwp5_origin_hwpx() && !p.hwp3_native_layout()
    }

    /// 지금 최상위 문단의 원본 번호. 새 문단과 지도 밖은 `None`.
    fn orig(&self, section: u32, para: u32) -> Option<u32> {
        self.orig_para(section, para).ok().flatten()
    }

    /// 구역 `refolded`의 문단 가운데 칸 글을 고친 표를 품어 저장이 표 높이를 다시 적을 것.
    fn touched_tables(&self, refolded: &[u32]) -> Vec<(u32, u32)> {
        let mut out = Vec::new();
        for (i, s) in (0u32..).zip(&self.core.document().sections).filter(|(i, _)| refolded.contains(i)) {
            for (k, p) in (0u32..).zip(&s.paragraphs).filter(|(_, p)| has_reflowed_cells(p)) {
                let was = self.orig(i, k).and_then(|o| self.before.host(i, o));
                if !was.filter(|w| w.reflowed).and_then(|w| w.cells).is_some_and(|d| d == cells_digest(p)) {
                    out.push((i, k));
                }
            }
        }
        out
    }

    /// 문단 `touched`의 표 높이를 저장이 적을 값으로 옮긴다(파일 머리 3). 바꾼 것이 있으면 참. rhwp는 마지막으로 짠 결과에서 높이를
    /// 재므로 먼저 `recompose`해야 한다.
    fn adopt_saved_heights(&mut self, base: &PreserveBase, touched: &[(u32, u32)]) -> Result<bool, EngineError> {
        // 이름과 달리 hwp 문서에도 같은 저장 사본(높이를 키운 것)을 준다.
        let out = catch_unwind(AssertUnwindSafe(|| self.core.hwpx_export_expected_document()))
            .map_err(|_| EngineError::edit_failed("저장 사본 만들기 중 패닉"))?;
        for &(i, k) in touched {
            let orig = self.orig(i, k);
            let inner = orig.is_some_and(|o| matches!(base.unit_lock(i, o), UnitLock::Inner(_)));
            let was = orig.filter(|_| inner).and_then(|o| self.before.host(i, o));
            let kept = was.map_or(&[][..], |w| w.tables.as_slice());
            let (s, k_) = (i as usize, k as usize);
            let paras = self.core.document_mut().sections.get_mut(s).map(|s| &mut s.paragraphs);
            let saved = out.sections.get(s).and_then(|s| s.paragraphs.get(k_));
            let (Some(p), Some(q)) = (paras.and_then(|v| v.get_mut(k_)), saved) else { continue };
            let mut old = Vec::new();
            heights(p, &mut |h| old.push(*h));
            if adopt_heights(p, q, kept) {
                self.adopted.push((i, k, old));
            }
        }
        if self.measured_on_open() {
            touched.iter().for_each(|&(i, k)| self.fill_lines(i, k));
        }
        Ok(!self.adopted.is_empty())
    }

    /// 칸 글을 고친, 글자처럼 놓인 표를 다시 열 때 그 줄이 지닐 높이까지 늘인다. rhwp는 글이 적힌 높이를 조금 넘는 표는 다른 줄의 빈 자리를 빼앗아 적힌
    /// 높이에 눌러 그리는데, 줄이 적히지 않은 문단의 줄은 누르지 않은 높이로 잰다. 그대로 두면 줄만 자라고 표는 그 안에 눌려 떠 있는다. 저장이 적힌
    /// 높이를 지키는 표와, 줄을 다른 개체와 나눠 쓰는 표는 둔다.
    fn fill_lines(&mut self, section: u32, para: u32) {
        let (s, k) = (section as usize, para as usize);
        let Some(p) = self.core.document().sections.get(s).and_then(|s| s.paragraphs.get(k)) else { return };
        let orig = self.orig(section, para);
        let free = |control: usize, t: &Table| t.caption.is_none() && !orig.is_some_and(|o| self.journal.kept_heights.holds(section, o, control, t));
        let tables: Vec<usize> = p.controls.iter().enumerate().filter_map(|(c, t)| inline(t).filter(|t| free(c, t)).map(|_| c)).collect();
        if tables.is_empty() {
            return;
        }
        // 이 배치가 고치지 않은 표의 줄은 앞 배치가 이미 맞추어 두었다.
        let fresh = self.journal.watch.sees(section, para).then(|| lines_on_open(&self.core, s, p)).flatten();
        let lines = fresh.as_ref().unwrap_or(&p.line_segs);
        let rows: Vec<Option<usize>> = (0..p.controls.len()).map(|c| common(&p.controls[c]).filter(|o| o.treat_as_char).and_then(|_| line_of(p, c))).collect();
        let high = |c: usize| {
            let t = inline(&p.controls[c])?;
            let row = rows[c].filter(|r| rows.iter().filter(|x| **x == Some(*r)).count() == 1)?;
            let high = i64::from(lines.get(row)?.text_height) - around(t);
            (high > i64::from(t.common.height) + ROUNDING).then_some((c, u32::try_from(high).ok()?))
        };
        let grown: Vec<(usize, u32)> = tables.into_iter().filter_map(high).collect();
        if grown.is_empty() {
            return;
        }
        let Some(p) = self.core.document_mut().sections.get_mut(s).and_then(|s| s.paragraphs.get_mut(k)) else { return };
        if !self.adopted.iter().any(|(s, p, _)| (*s, *p) == (section, para)) {
            let mut old = Vec::new();
            heights(p, &mut |h| old.push(*h));
            self.adopted.push((section, para, old));
        }
        for (c, high) in grown {
            if let Some(Control::Table(t)) = p.controls.get_mut(c) {
                t.common.height = high;
            }
        }
    }

    /// 화면에 옮겨 둔 표 높이를 도로 놓는다(파일 머리 3). 배치를 시작할 때마다 부른다.
    pub(super) fn release_heights(&mut self) {
        for (i, k, old) in std::mem::take(&mut self.adopted) {
            let paras = self.core.document_mut().sections.get_mut(i as usize).map(|s| &mut s.paragraphs);
            if let Some(p) = paras.and_then(|v| v.get_mut(k as usize)) {
                put_heights(p, &old);
                self.heights_released = true;
            }
        }
    }

    /// 지금 문서를 저장이 받는지 저장과 똑같이 해 본다(파일은 쓰지 않는다). 받으면 `None`.
    pub(super) fn trial_save(&mut self) -> Result<Option<Refused>, EngineError> {
        Ok(self.try_saving()?.err())
    }

    /// 시험 저장: 받으면 그 병합본, 받지 않으면 까닭.
    fn try_saving(&mut self) -> Result<Result<Vec<u8>, Refused>, EngineError> {
        let run = |e: &mut DocEngine| {
            let snap = e.export_for_trial()?;
            Ok(match snap.body() {
                Ok(bytes) => match snap.check(&bytes) {
                    Ok(_) => Ok(bytes),
                    Err(why) => Err(Refused { why, merged: Some(bytes) }),
                },
                Err(why) => Err(Refused { why, merged: None }),
            })
        };
        catch_unwind(AssertUnwindSafe(|| run(self))).unwrap_or_else(|_| Err(EngineError::edit_failed("시험 저장 중 패닉")))
    }

    /// 저장할 수 있는 화면에도 다시 연 저장본의 줄을 옮긴다. 다시 접은 문단의 줄은 모두 자리 0에서 시작해, 그 뒤에 한 문단을 고치면 거기서부터만 제자리를
    /// 얻어 쪽이 저장본과 달리 나뉜다. 옮긴 모습이 저장본과 다르면 그대로 둔다.
    fn lay_as_saved(&mut self, merged: &[u8]) {
        let refolded = self.journal.refolded_sections();
        if refolded.is_empty() || !self.measured_on_open() {
            return;
        }
        let (Ok(saved), Some(own)) = (open_core(merged), self.own_frames(&refolded)) else { return };
        let was = look_walk(&mut self.core, &refolded);
        if adopt_lines(&mut self.core, &saved, &refolded) && looks_alike(&look_walk(&mut self.core, &refolded), &was) {
            refolded.iter().for_each(|s| self.journal.mark_laid(*s));
        } else {
            put_frames(&mut self.core, own);
        }
    }

    fn own_frames(&self, sections: &[u32]) -> Option<Vec<(u32, Frames)>> {
        sections.iter().map(|&s| Some((s, frames_of(self.core.document(), s)?))).collect()
    }

    /// 용지를 바꾼 지금 문서를 저장할 수 있는가. 다시 열 때 줄을 새로 재는 문서에서 모습만 다르면 저장본의 줄로 맞추고 한 번 더
    /// 본다. 저장할 수 없으면 `NOT_EDITABLE`(부른 쪽이 되돌린다).
    pub(super) fn fit_to_saved(&mut self) -> Result<(), EngineError> {
        #[cfg(feature = "testkit")]
        if let Some(base) = self.save_slot.base() {
            self.side_effect_hook(&base);
        }
        let Refused { why, merged } = match self.try_saving()? {
            Ok(bytes) => {
                self.lay_as_saved(&bytes);
                return Ok(());
            }
            Err(refused) => refused,
        };
        let looks = matches!(why, Refusal::Saved(VerifyFailure::Look { .. } | VerifyFailure::PageCount { .. }));
        let refolded = self.journal.refolded_sections();
        if looks && !refolded.is_empty() && self.measured_on_open() {
            let saved = merged.and_then(|b| open_core(&b).ok());
            if saved.is_some_and(|d| adopt_lines(&mut self.core, &d, &refolded)) && self.trial_save()?.is_none() {
                refolded.iter().for_each(|s| self.journal.mark_laid(*s));
                return Ok(());
            }
        }
        Err(EngineError::new(ErrorCode::NotEditable, format!("이 용지로는 저장할 수 없음: {why}")))
    }

    /// 용지 바꾸기를 다시 한 뒤. 다시 하기는 이미 저장을 해 본 상태에서 같은 명령을 되풀이하므로(사이에 다른 편집이 끼면 다시 할 것이
    /// 없어진다) 또 해 보지 않는다. 다만 저장본의 줄로 맞추는 문서는 그 맞춤까지 되풀이해야 같은 화면이 된다.
    pub(super) fn refit_after_redo(&mut self) {
        if self.measured_on_open() && !self.journal.refolded_sections().is_empty() {
            if let Err(e) = self.fit_to_saved() {
                eprintln!("빛글: 다시 한 용지를 저장본과 맞추지 못함: {}", e.detail);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 받은 값을 비운 누름틀의 문단은 rhwp가 잰 줄이라도 줄 수로만 견준다: 병합이 화면의 줄 수를 따로 받는다. 값이 든 틀과 받을 때부터 빈
    /// 틀의 문단은 hwpx에 줄이 적히지 않으므로 같다고 하지 못한다.
    #[test]
    fn an_emptied_slot_is_counted_by_its_lines() {
        let mut core = DocumentCore::new_empty();
        core.create_blank_document_native().expect("빈 문서");
        core.insert_text_native(0, 0, 0, "가나다라").expect("글");
        core.insert_click_here_field_at(0, 0, 1, "안내", "", "틀", true).expect("누름틀");
        let fill = |core: &mut DocumentCore, end: usize| core.document_mut().sections[0].paragraphs[0].field_ranges[0].end_char_idx = end;
        let kept = |core: &DocumentCore, hwpx: bool| KeptHeights { hwpx, bare: ReceivedLooks::of(core).bare(), ..KeptHeights::default() };
        let same = |k: &KeptHeights, core: &DocumentCore, lines: usize| {
            let mut p = core.document().sections[0].paragraphs[0].clone();
            assert!(!p.line_segs.is_empty(), "줄");
            p.line_segs.iter_mut().for_each(|l| l.tag |= MADE);
            let lines = p.line_segs.len() + lines;
            k.same_count(&p, &CellPara { lines, unstored: None, tables: Vec::new() })
        };
        let bare = kept(&core, true);
        assert!(!same(&bare, &core, 0), "받을 때부터 빈 틀");
        fill(&mut core, 3);
        let (hwpx, hwp) = (kept(&core, true), kept(&core, false));
        assert!(!same(&hwpx, &core, 0), "값이 든 틀");
        assert!(same(&hwp, &core, 0), "hwp는 줄 수만 본다");
        fill(&mut core, 1);
        assert!(same(&hwpx, &core, 0), "비운 틀");
        assert!(!same(&hwpx, &core, 1), "비운 틀이라도 줄 수가 다르면 아니다");
    }
}
