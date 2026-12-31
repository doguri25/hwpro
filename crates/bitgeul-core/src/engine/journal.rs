//! 편집 지도: 구역마다 "지금 최상위 문단 → 원본 최상위 문단 번호(None = 새 문단)".
//!
//! 처음 손댈 때(`touch`) 항등 지도로 만들고, 우리 명령으로만 갱신한다(나누기: 뒤 반쪽 None 끼움,
//! 합치기·여러 문단 지우기: 사라진 문단 지움, 칸 편집: 바꾸지 않음). 손대지 않은 구역은 `None`이다.
//! 저장(T7 `preserve::merge`)이 이 지도로 고치지 않은 문단을 원본 바이트로 되돌린다.
//!
//! 표 칸 목록(`ListKey`)마다도 같은 모양의 지도("지금 칸 문단 → 원본 칸 문단")를 둔다(M3a T4).
//! 열쇠는 모두 **원본** 번호로 잡는다(품은 최상위 문단, 바깥 칸 길의 문단 번호도 원본). 그래야 이웃 문단을
//! 나눠 번호가 밀리거나 바깥 칸 문단이 나뉘어도 같은 목록을 가리킨다. 손대지 않은 목록은 지도가 없고
//! 항등으로 본다. 칸 지도는 구역 지도와 같은 길로(`snapshot`·`restore`) 되살아난다.
//!
//! 본문을 새 폭으로 다시 접은 구역(`mark_refolded`, 두 번째 바퀴 N3)도 적는다. 폭을 바꿨다가 처음 폭으로 되돌려 놓으면 용지
//! 값만 봐서는 줄 배치가 바뀐 것을 알 수 없기 때문이다. 각주나 미주를 넣거나 지워 번호를 다시 매긴 구역(`mark_renoted`, N6 ②)도 적는다.

use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use super::build_table::Columns;
use super::flow::Received;
use super::format::Run;
use super::host_row::{Grown, GrownKey, Watch};
use super::like_saved::Came;
use super::page_lines::Piled;
use super::page_fit::KeptHeights;
use super::seam::Seam;
use super::spill::Spilt;
use crate::preserve::Highest;
use crate::protocol::{CellStep, DocFormat, LeftOut, TextPos};

/// 칸 목록 하나(모두 원본 번호). `outer`는 이 목록을 품은 문단까지의 바깥 칸 길(단계의 `para`도 원본 번호),
/// `control`·`cell`은 품은 문단의 몇째 컨트롤의 몇째 칸인가.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct ListKey {
    pub section: u32,
    pub para: u32,
    pub outer: Vec<CellStep>,
    pub control: u32,
    pub cell: u32,
}

impl PartialOrd for ListKey {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

/// `CellStep`이 `Ord`가 아니라 `derive` 대신 필드 순서(구역, 문단, 바깥 길, 컨트롤, 칸)로 견준다.
impl Ord for ListKey {
    fn cmp(&self, other: &Self) -> Ordering {
        let steps = |k: &ListKey| k.outer.iter().map(|s| (s.control, s.cell, s.para)).collect::<Vec<_>>();
        (self.section, self.para)
            .cmp(&(other.section, other.para))
            .then_with(|| steps(self).cmp(&steps(other)))
            .then_with(|| (self.control, self.cell).cmp(&(other.control, other.cell)))
    }
}

/// 지금 자리의 원본.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Origin {
    /// 원본 문단(최상위 번호와 칸 길, 칸 길의 `para`도 원본 번호).
    Orig { para: u32, cell: Vec<CellStep> },
    /// 길 어디선가 이번에 생긴 문단이다.
    New,
    /// 지도 밖 번호다.
    Unknown,
}

/// 칸 목록 하나의 지도: 지금 칸 문단마다 원본 칸 문단 번호(None = 새 문단).
type ListMap = Vec<Option<u32>>;

/// 표 하나(구역, 원본 최상위 문단, 컨트롤)의 지금 칸마다 원본 칸 번호(None = 새 칸).
type GridMaps = BTreeMap<(u32, u32, u32), Vec<Option<u32>>>;

/// 한 요청의 명령들을 함께 되돌리려고 잡아 둔 것.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) enum Hold {
    #[default]
    None,
    /// 최상위 문단(구역, 문단) 하나의 조각.
    Top((u32, u32)),
    /// 문서 사본.
    All,
}

/// 구역마다 `None`(손대지 않음) 또는 지금 문단마다의 원본 번호.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct EditJournal {
    sections: Vec<Option<Vec<Option<u32>>>>,
    /// 손댄 칸 목록의 지도.
    lists: BTreeMap<ListKey, ListMap>,
    /// 줄·칸을 넣거나 지워 칸 번호가 원본과 달라진 최상위 표들. 원문을 따로 지키는 문서(`sourced`)에만 적는다: 한컴 문서의 병합은 짜임이
    /// 바뀐 표를 품은 문단을 통째로 새로 쓰므로 칸의 원본을 묻지 않는다.
    grids: GridMaps,
    /// 원문을 따로 지키는 문서(마크다운·odt)인가. 지을 때 한 번 정하고 되돌리지 않는다.
    sourced: bool,
    /// 받은 표(원본 최상위 문단)마다의 너비와 열 정의(ODT). 열 때 정하고 되돌리지 않는다.
    pub(super) columns: Arc<BTreeMap<u32, Columns>>,
    /// 본문을 새 폭으로 다시 접은 구역.
    refolded: BTreeSet<u32>,
    /// 그 가운데 다시 연 저장본의 줄을 옮겨 놓은 구역(`page_fit.rs`의 `adopt_lines`).
    laid: BTreeSet<u32>,
    /// 글자 모양에 마크다운 표시(`engine/marks.rs`)를 적는 문서인가. 지을 때 한 번 정하고 되돌리지 않는다.
    marked: bool,
    /// 각주나 미주를 넣거나 지워 그 번호를 다시 매긴 구역.
    renoted: BTreeSet<(u32, NoteKind)>,
    /// 받은 파일의 번호가 우리가 세는 것과 달라, 다시 매기면 저장이 받지 않는 구역(`NoteGate::ok`가 거짓). 저장 기준을 만들 때(첫 고침
    /// 전) 정하고 되돌리지 않는다.
    odd_notes: BTreeSet<(u32, NoteKind)>,
    /// 각주나 미주가 없어졌거나 옮겨져 배치 끝에 번호를 다시 셀 구역(`engine/renote.rs`). 배치 하나 동안만 쓴다.
    pub(super) recount: BTreeSet<(u32, NoteKind)>,
    /// 이번 배치에서 번호가 바뀐 각주나 미주를 품은 최상위 문단(구역, 지금 순번). 이것도 배치 하나 동안만 쓴다.
    pub(super) renumbered: BTreeSet<(u32, u32)>,
    /// 지금 요청에서 되돌리려고 잡아 둔 것과, 처음부터 무엇을 잡을 것인가(`engine/hold.rs`). 지도가 아니라 배치 하나 동안만 쓰는
    /// 값이다.
    held: Hold,
    plan: Hold,
    /// 줄을 다시 재지 않는 모양 바꾸기만 이어지는 배치에서, 끝에 한 번만 다시 조판할 구역들(`None`이면 그때그때 한다).
    redraws: Option<BTreeSet<u32>>,
    /// 모형만 고치고 끝에 한 번 조판하는 배치인가(`engine/quick.rs`).
    quick: bool,
    /// 이어지는 모양 명령들의 열린 갈무리(`engine/format.rs`). 배치 하나 동안만 있다.
    run: Option<Box<Run>>,
    /// 글을 이어 넣을 자리가 누름틀의 안인가 밖인가(`engine/seam.rs`).
    pub(super) seam: Option<Box<Seam>>,
    /// 줄 배치를 빼고 내보낸 문단과 화면의 줄 수. 저장 한 벌이 든 사본에만 적는다([`Self::without_lines`]).
    unlined: Vec<Unlined>,
    /// 이것도 배치 하나 동안만 쓴다: 고치고 있는, 글자처럼 놓인 표(`engine/host_row.rs`).
    pub(super) watch: Watch,
    /// 이번 배치 끝에서 쪽을 넘어 다시 접은 줄들의 앞 모습(`engine/spill.rs`). 배치를 끝낸 쪽이 가져간다.
    pub(super) spilt: Vec<Spilt>,
    /// 저장이 적힌 높이를 지키는 표를 가리는 것. 저장 기준을 만들 때 정하고 되돌리지 않는다.
    pub(super) kept_heights: KeptHeights,
    /// 받은 모양을 입힌 문서에서, 본문이 될 문단이 닮을 본문이 없을 때 쓸 (문단 모양, 글자 모양). 지을 때 정한다.
    pub(super) spare: Option<(u16, u32)>,
    /// 그런 문서의 원본 문단마다, 본문이면 그 (문단 모양, 글자 모양). 목록이 되었던 문단이 본문으로 돌아올 때 쓴다. 이것도 지을 때 정한다.
    pub(super) bodies: Vec<Option<(u16, u32)>>,
    /// 받은 파일의 가장 큰 필드 번호와 메모 번호(`memo_make.rs`의 `dress`). 이것도 저장 기준을 만들 때 정하고 되돌리지 않는다.
    pub(super) highest: Highest,
    /// rhwp가 스스로 잰 줄의 표지가 저장본에도 남는 구역(`PreserveBase::keeps_made_lines`). 이것도 그때 정하고 되돌리지 않는다.
    pub(super) signed: BTreeSet<u32>,
    /// 줄이 적힌 본문 문단이 있는 구역과, 그 구역에서 줄이 없이 온 문단의 원본 번호(`engine/like_saved.rs`). 이것도 그때 정한다.
    pub(super) lined: BTreeMap<u32, BTreeSet<u32>>,
    /// 줄이 적힌 hwpx 구역의 받은 본문 문단들(`like_saved::came`). 이것도 그때 정한다.
    pub(super) came: Arc<Came>,
    /// 줄의 세로 자리가 쪽을 넘어 쌓인 채 온 구역(`engine/page_lines.rs`). 이것도 그때 정한다.
    pub(super) piled: Piled,
    /// 받은 문서에서 쪽이 시작하는 줄들(`engine/flow.rs`). 이것도 그때 정한다.
    pub(super) turns: Arc<Received>,
    /// 받은 줄을 rhwp가 버리고 새로 재는 hwpx 구역(`PreserveBase::drops_lines`). 이것도 그때 정한다.
    pub(super) flat: BTreeSet<u32>,
    /// hwpx 문서인가. 문서를 열 때 정한다.
    pub(super) hwpx: bool,
    /// 구역마다, 본문에 줄 배치를 하나도 받지 않은 hwpx인가(`DocEngine::drop_own_lines`). 문서를 열 때 정하고 되돌리지 않는다.
    pub(super) bare: Vec<bool>,
    /// 그 구역의 표 칸에도 줄 배치를 받은 것이 없는가. 글이 없는 칸의 줄은 rhwp가 열며 스스로 잰 것이다.
    pub(super) bare_cells: Vec<bool>,
    /// 글을 고친 메모의 번호. hwp는 메모의 글을 걸린 문단과 따로 적어, 어느 것을 고쳤는지 문단의 지도로는 알 수 없다. 되돌려도 남는다: 병합은
    /// 글이 정말 다를 때만 고친 것으로 본다(`preserve/memo_tail.rs`).
    memos: BTreeSet<u32>,
    /// 자란 글에 맞추어 높이를 늘인 표들.
    pub(super) grown: BTreeMap<GrownKey, Grown>,
    /// 이번 배치에서 다른 문서의 칸을 붙이며 이 문서에 없어 뺀 것(`table/clip.rs`).
    pub(super) left_out: Vec<LeftOut>,
}

/// 번호가 달린 글의 종류. 각주와 미주는 번호를 따로 센다.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum NoteKind {
    Foot,
    End,
}

/// 원본의 구역, 최상위 문단, 칸 길과 줄 수.
type Unlined = (u32, u32, Vec<CellStep>, usize);

/// 몇 구역의 지도 사본(되돌리기 묶음·실패 되돌리기에서 쓴다). 손대지 않았던 구역은 `None`으로 남는다.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct JournalSnapshot {
    entries: Vec<(u32, Option<Vec<Option<u32>>>)>,
    /// 그 구역들의 칸 목록 지도.
    lists: Vec<(ListKey, ListMap)>,
    grids: GridMaps,
    /// 그 구역들 가운데 다시 접은 구역.
    refolded: Vec<u32>,
    laid: Vec<u32>,
    /// 그 구역들 가운데 번호를 다시 매긴 구역과 그 종류.
    renoted: Vec<(u32, NoteKind)>,
    seam: Option<Box<Seam>>,
    /// 그 구역들의 늘인 표.
    grown: Vec<(GrownKey, Grown)>,
}

impl EditJournal {
    pub fn new(section_count: usize) -> Self {
        EditJournal { sections: vec![None; section_count], ..EditJournal::default() }
    }

    /// 그 형식의 문서를 고치는 지도.
    pub(super) fn of(self, format: DocFormat) -> EditJournal {
        EditJournal { hwpx: format == DocFormat::Hwpx, ..self }
    }

    pub(super) fn with_bare(self, bare: Vec<bool>, bare_cells: Vec<bool>) -> EditJournal {
        EditJournal { bare, bare_cells, ..self }
    }

    pub(crate) fn set_marked(&mut self) {
        self.marked = true;
    }

    pub(crate) fn marked(&self) -> bool {
        self.marked
    }

    pub(crate) fn set_sourced(&mut self) {
        self.sourced = true;
    }

    /// 원문을 따로 지키는 문서(마크다운·odt)인가.
    pub(crate) fn sourced(&self) -> bool {
        self.sourced
    }

    /// 표의 지금 칸 `cell`의 원본 칸(새 칸이면 None).
    pub(crate) fn cell_origin(&self, section: u32, para: u32, control: u32, cell: u32) -> Option<u32> {
        self.grids.get(&(section, para, control)).map_or(Some(cell), |m| m.get(cell as usize).copied().flatten())
    }

    /// 표의 칸 번호가 원본과 달라진 적이 있는가(되돌리면 아니다).
    pub(crate) fn regridded(&self, section: u32, para: u32, control: u32) -> bool {
        self.grids.contains_key(&(section, para, control))
    }

    /// 표의 칸들이 자리를 바꿨다: `from`은 지금 칸마다 바꾸기 전의 칸 번호(None = 새 칸). `para`는 지금 최상위 문단이다.
    pub(crate) fn regrid(&mut self, section: u32, para: u32, control: u32, from: &[Option<u32>]) {
        let Origin::Orig { para, .. } = self.origin(section, para, &[]) else { return };
        let now = from.iter().map(|c| c.and_then(|c| self.cell_origin(section, para, control, c))).collect();
        self.grids.insert((section, para, control), now);
    }

    pub(crate) fn hold(&mut self, what: Hold) {
        self.held = what;
    }

    pub(crate) fn held(&self) -> Hold {
        self.held
    }

    /// 잡아 둔 것이 이 문단을 되살리는가(그러면 역연산을 잡지 않는다).
    pub(crate) fn holds(&self, at: &TextPos) -> bool {
        self.held == Hold::All || self.held == Hold::Top((at.section, at.para))
    }

    pub(crate) fn set_plan(&mut self, plan: Hold) {
        self.plan = plan;
    }

    pub(crate) fn plan(&self) -> Hold {
        self.plan
    }

    /// 이 배치의 다시 조판을 끝으로 미룬다. 배치 전체가 모형에 값을 적기만 할 때 쓴다(고른 칸 수만큼 구역을 다시 조판하지 않는다).
    pub(crate) fn redraw_once(&mut self, once: bool) {
        self.redraws = once.then(BTreeSet::new);
    }

    /// 이 배치를 빠른 길로 한다. 되돌리기는 문서 사본 하나이고 조판은 끝에 한 번이다.
    pub(crate) fn set_quick(&mut self, quick: bool) {
        self.quick = quick;
        if quick {
            self.set_plan(Hold::All);
            self.redraw_once(true);
        }
    }

    pub(crate) fn quick(&self) -> bool {
        self.quick
    }

    /// 미루는 배치면 구역을 적고 참.
    pub(crate) fn redraw_later(&mut self, section: u32) -> bool {
        self.redraws.as_mut().map(|s| s.insert(section)).is_some()
    }

    pub(crate) fn take_run(&mut self) -> Option<Box<Run>> {
        self.run.take()
    }

    pub(crate) fn put_run(&mut self, run: Option<Box<Run>>) {
        self.run = run;
    }

    pub(crate) fn take_redraws(&mut self) -> BTreeSet<u32> {
        self.redraws.take().unwrap_or_default()
    }

    fn slot(&mut self, section: u32) -> &mut Option<Vec<Option<u32>>> {
        let s = section as usize;
        if s >= self.sections.len() {
            self.sections.resize(s + 1, None);
        }
        &mut self.sections[s]
    }

    /// 처음 손대는 구역이면 `para_count`개짜리 항등 지도를 만든다. 이미 있으면 그대로 둔다.
    pub fn touch(&mut self, section: u32, para_count: u32) {
        let slot = self.slot(section);
        if slot.is_none() {
            *slot = Some((0..para_count).map(Some).collect());
        }
    }

    /// 메모 `number`의 글을 고쳤다.
    pub fn mark_memo(&mut self, number: u32) {
        self.memos.insert(number);
    }

    /// 메모 `number`의 글을 고친 적이 있는가.
    pub fn memo_edited(&self, number: u32) -> bool {
        self.memos.contains(&number)
    }

    /// 구역의 본문 폭이 바뀌어 rhwp가 본문을 다시 접었다. `touch`한 구역에만 부른다.
    pub fn mark_refolded(&mut self, section: u32) {
        self.refolded.insert(section);
        self.laid.remove(&section);
    }

    /// 다시 접은 구역에 다시 연 저장본의 줄을 옮겨 놓았다.
    pub(super) fn mark_laid(&mut self, section: u32) {
        self.laid.insert(section);
    }

    pub(super) fn laid(&self, section: u32) -> bool {
        self.laid.contains(&section)
    }

    /// 구역의 본문을 새 폭으로 다시 접은 적이 있는가(되돌리면 아니다).
    pub fn refolded(&self, section: u32) -> bool {
        self.refolded.contains(&section)
    }

    /// 본문을 새 폭으로 다시 접은 구역들.
    pub fn refolded_sections(&self) -> Vec<u32> {
        self.refolded.iter().copied().collect()
    }

    /// 각주(미주)를 넣거나 지워 이 구역의 각주(미주) 번호를 다시 매겼다. `touch`한 구역에만 부른다.
    pub fn mark_renoted(&mut self, section: u32, kind: NoteKind) {
        self.renoted.insert((section, kind));
    }

    /// 각주(미주)를 넣거나 지워 구역의 그 번호를 다시 매긴 적이 있는가(되돌리면 아니다). 저장은 이런 구역에서만, 그 종류의 번호 칸만 원본에
    /// 새로 심는다(`preserve::note_num`).
    pub fn renoted(&self, section: u32, kind: NoteKind) -> bool {
        self.renoted.contains(&(section, kind))
    }

    pub(super) fn set_odd_notes(&mut self, sections: impl IntoIterator<Item = (u32, NoteKind)>) {
        self.odd_notes = sections.into_iter().collect();
    }

    /// 구역의 각주(미주) 번호를 우리가 세는가.
    pub(super) fn counted(&self, section: u32, kind: NoteKind) -> bool {
        !self.odd_notes.contains(&(section, kind))
    }

    /// 문단 `para`를 나눴다: `para + 1` 자리에 새 문단(None)을 끼운다.
    pub fn split(&mut self, section: u32, para: u32) {
        self.watch.shift(section, para + 1, 0, 1);
        if let Some(map) = self.slot(section) {
            let at = (para as usize + 1).min(map.len());
            map.insert(at, None);
        }
    }

    /// 문단 `para` 자리에 새 문단이 놓였다: 그 자리부터 하나씩 밀린다.
    pub(crate) fn insert(&mut self, section: u32, para: u32) {
        self.watch.shift(section, para, 0, 1);
        if let Some(map) = self.slot(section) {
            map.insert((para as usize).min(map.len()), None);
        }
    }

    /// 문단 `para`를 통째로 뺐다. 칸 목록 지도도 버린다.
    pub(crate) fn remove_at(&mut self, section: u32, para: u32) {
        self.forget_cell_lists(section, para);
        self.join(section, para);
    }

    /// 문단 `para`를 앞 문단에 합쳤다: `para` 자리를 지운다.
    pub fn join(&mut self, section: u32, para: u32) {
        self.watch.shift(section, para, 1, 0);
        if let Some(map) = self.slot(section) {
            if (para as usize) < map.len() {
                map.remove(para as usize);
            }
        }
    }

    /// `from_para`부터 `to_para`까지 걸친 지우기: `from_para + 1 ..= to_para` 자리를 지운다.
    pub fn remove(&mut self, section: u32, from_para: u32, to_para: u32) {
        self.watch.shift(section, from_para + 1, to_para.saturating_sub(from_para), 0);
        if let Some(map) = self.slot(section) {
            let start = (from_para as usize + 1).min(map.len());
            let end = (to_para as usize + 1).min(map.len());
            if start < end {
                map.drain(start..end);
            }
        }
    }

    /// 구역의 지도. 손대지 않았거나 없는 구역이면 `None`.
    pub fn section(&self, s: u32) -> Option<&[Option<u32>]> {
        self.sections.get(s as usize).and_then(|m| m.as_deref())
    }

    /// 구역 `s`를 우리 명령이 손대지 않았는가: 구역 지도가 없고(`touch` 전이거나 되돌리기로 손대기 전으로 돌아감)
    /// 그 구역의 칸 목록 지도도 없다. 모든 편집 명령은 rhwp를 부르기 전에 그 구역을 `touch`하므로(칸 명령은 구역도
    /// 함께), 참이면 그 구역의 모형은 열 때(또는 되돌린 뒤 손대기 전) 그대로라는 뜻이다(조판이 다시 잰 줄 배치 말고).
    pub fn section_untouched(&self, s: u32) -> bool {
        self.section(s).is_none() && !self.lists.keys().any(|k| k.section == s)
    }

    /// 한 번이라도 손댄 구역이 있는가.
    pub fn is_touched(&self) -> bool {
        self.sections.iter().any(Option::is_some)
    }

    /// 주어진 구역들의 지도 사본.
    pub fn snapshot(&self, sections: &[u32]) -> JournalSnapshot {
        let mut entries: Vec<(u32, Option<Vec<Option<u32>>>)> = Vec::with_capacity(sections.len());
        for &s in sections {
            if entries.iter().any(|(e, _)| *e == s) {
                continue;
            }
            entries.push((s, self.sections.get(s as usize).cloned().flatten()));
        }
        let lists = self
            .lists
            .iter()
            .filter(|(k, _)| entries.iter().any(|(e, _)| *e == k.section))
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect();
        let refolded = entries.iter().map(|(e, _)| *e).filter(|e| self.refolded.contains(e)).collect();
        let laid = entries.iter().map(|(e, _)| *e).filter(|e| self.laid.contains(e)).collect();
        let renoted = self.renoted.iter().filter(|(s, _)| entries.iter().any(|(e, _)| e == s)).copied().collect();
        let grown = self.grown.iter().filter(|(k, _)| entries.iter().any(|(e, _)| *e == k.0)).map(|(k, v)| (*k, *v)).collect();
        let grids = self.grids.iter().filter(|(k, _)| entries.iter().any(|(e, _)| *e == k.0)).map(|(k, v)| (*k, v.clone())).collect();
        JournalSnapshot { entries, lists, grids, refolded, laid, renoted, grown, seam: self.seam.clone() }
    }

    /// 사본에 든 구역들을 사본 때로 되돌린다(다른 구역은 그대로).
    pub fn restore(&mut self, s: &JournalSnapshot) {
        for (section, map) in &s.entries {
            *self.slot(*section) = map.clone();
            self.lists.retain(|k, _| k.section != *section);
            self.grids.retain(|k, _| k.0 != *section);
            self.refolded.remove(section);
            self.laid.remove(section);
            self.renoted.retain(|(s, _)| s != section);
            self.grown.retain(|k, _| k.0 != *section);
        }
        self.grids.extend(s.grids.iter().map(|(k, v)| (*k, v.clone())));
        self.refolded.extend(&s.refolded);
        self.laid.extend(&s.laid);
        self.renoted.extend(&s.renoted);
        self.grown.extend(s.grown.iter().copied());
        for (k, v) in &s.lists {
            self.lists.insert(k.clone(), v.clone());
        }
        self.seam.clone_from(&s.seam);
    }

    /// 지금 (최상위 문단, 칸 길) → 원본. 길 어디서든 새 문단이면 `New`, 지도 밖이면 `Unknown`.
    /// 손대지 않은 구역·목록은 항등으로 본다.
    pub fn origin(&self, section: u32, para: u32, cell: &[CellStep]) -> Origin {
        let top = match self.sections.get(section as usize).and_then(|m| m.as_deref()) {
            None => para,
            Some(map) => match map.get(para as usize) {
                None => return Origin::Unknown,
                Some(None) => return Origin::New,
                Some(Some(o)) => *o,
            },
        };
        let mut orig: Vec<CellStep> = Vec::with_capacity(cell.len());
        for step in cell {
            // 자리가 바뀐 칸은 최상위 표에만 적는다.
            let at = if orig.is_empty() { self.cell_origin(section, top, step.control, step.cell) } else { Some(step.cell) };
            let Some(at) = at else { return Origin::New };
            let key = ListKey {
                section,
                para: top,
                outer: orig.clone(),
                control: step.control,
                cell: at,
            };
            let p = match self.lists.get(&key) {
                None => step.para,
                Some(map) => match map.get(step.para as usize) {
                    None => return Origin::Unknown,
                    Some(None) => return Origin::New,
                    Some(Some(o)) => *o,
                },
            };
            orig.push(CellStep { control: step.control, cell: at, para: p });
        }
        Origin::Orig { para: top, cell: orig }
    }

    /// 저장에 실을 사본. `paras`는 줄 배치를 빼고 내보낸 문단(지금 자리)과 그 화면의 줄 수다: 저장본에는 줄이 없으므로 병합의 높이 규칙은
    /// 이 수로 견준다.
    pub(crate) fn without_lines<'a>(&self, paras: impl Iterator<Item = (&'a TextPos, usize)>) -> EditJournal {
        let from = |(at, n): (&TextPos, usize)| match self.origin(at.section, at.para, &at.cell) {
            Origin::Orig { para, cell } => Some((at.section, para, cell, n)),
            _ => None,
        };
        EditJournal { unlined: paras.filter_map(from).collect(), ..self.clone() }
    }

    /// 원본 자리의 문단을 줄 배치 없이 내보냈으면 그 화면의 줄 수.
    pub(crate) fn unlined(&self, section: u32, para: u32, cell: &[CellStep]) -> Option<usize> {
        self.unlined.iter().find(|x| (x.0, x.1, x.2.as_slice()) == (section, para, cell)).map(|x| x.3)
    }

    /// 지금 최상위 문단 `para`(구역 `section`)가 품은 칸 목록 지도를 모두 버린다(바깥 칸 길 아래 것까지).
    /// 그림 명령이 그 문단(또는 그 칸 문단)의 컨트롤 순번을 바꿔 열쇠(`ListKey.control`)가 낡을 때 부른다(M3c).
    /// 그림 명령은 통째로 열린 단위(병합이 칸 목록 지도를 읽지 않음)나 새 문단에만 오므로 버려도 병합에 영향이 없다.
    /// 새 문단이거나 지도 밖 번호면 할 일이 없다(그런 문단의 목록에는 지도가 없다).
    pub(crate) fn forget_cell_lists(&mut self, section: u32, para: u32) {
        let o = match self.sections.get(section as usize).and_then(|m| m.as_deref()) {
            None => para,
            Some(map) => match map.get(para as usize) {
                Some(Some(o)) => *o,
                _ => return,
            },
        };
        self.lists.retain(|k, _| !(k.section == section && k.para == o));
        self.grids.retain(|k, _| !(k.0 == section && k.1 == o));
    }

    /// 칸 목록 지도(지금 칸 문단 → 원본 칸 문단). 손대지 않은 목록은 `None`.
    pub fn cell_list(&self, key: &ListKey) -> Option<&[Option<u32>]> {
        self.lists.get(key).map(Vec::as_slice)
    }

    /// 병합용: 지도가 있으면 그것(길이가 `r1_len`이고 원본 번호가 `r0_len` 안에서 차례대로 늘 때만),
    /// 없으면 `r0_len == r1_len`일 때 항등. 길이·순서가 맞지 않으면 `None`.
    pub fn list_map(&self, key: &ListKey, r0_len: u32, r1_len: u32) -> Option<Vec<Option<u32>>> {
        let Some(map) = self.lists.get(key) else {
            return (r0_len == r1_len).then(|| (0..r0_len).map(Some).collect());
        };
        if map.len() != r1_len as usize {
            return None;
        }
        let mut next = 0u32;
        for o in map.iter().flatten() {
            if *o < next || *o >= r0_len {
                return None;
            }
            next = *o + 1;
        }
        Some(map.clone())
    }

    /// `at`가 있는 칸 목록의 열쇠. 품은 문단이 새 문단이거나 지도 밖이면 `None`.
    fn list_key(&self, at: &TextPos) -> Option<ListKey> {
        let (last, holder) = at.cell.split_last()?;
        match self.origin(at.section, at.para, holder) {
            Origin::Orig { para, cell } => Some(ListKey {
                section: at.section,
                para,
                control: last.control,
                cell: if cell.is_empty() { self.cell_origin(at.section, para, last.control, last.cell)? } else { last.cell },
                outer: cell,
            }),
            _ => None,
        }
    }

    /// 칸 명령이 rhwp를 부르기 **전** 그 목록의 지도를 항등으로 만든다(이미 있으면 그대로).
    /// `at`은 지금 자리(칸 길 마지막 단계가 그 목록), `list_len`은 지금 목록의 문단 수.
    pub(crate) fn cell_touch(&mut self, at: &TextPos, list_len: u32) {
        if let Some(key) = self.list_key(at) {
            self.lists.entry(key).or_insert_with(|| (0..list_len).map(Some).collect());
        }
    }

    fn list_mut(&mut self, at: &TextPos) -> Option<&mut ListMap> {
        let key = self.list_key(at)?;
        self.lists.get_mut(&key)
    }

    /// 칸 문단 `at`을 나눴다: 다음 자리에 새 문단(None)을 끼운다.
    pub(crate) fn cell_split(&mut self, at: &TextPos) {
        let Some(p) = at.cell.last().map(|s| s.para as usize) else { return };
        if let Some(map) = self.list_mut(at) {
            let i = (p + 1).min(map.len());
            map.insert(i, None);
        }
    }

    /// 칸 문단 `at`을 앞 문단에 합쳤다: `at` 자리를 지운다.
    pub(crate) fn cell_join(&mut self, at: &TextPos) {
        let Some(p) = at.cell.last().map(|s| s.para as usize) else { return };
        if let Some(map) = self.list_mut(at) {
            if p < map.len() {
                map.remove(p);
            }
        }
    }

    /// `from`부터 칸 문단 `to_para`까지 걸친 지우기: `from` 다음 ..= `to_para` 자리를 지운다.
    pub(crate) fn cell_remove(&mut self, from: &TextPos, to_para: u32) {
        let Some(p) = from.cell.last().map(|s| s.para as usize) else { return };
        if let Some(map) = self.list_mut(from) {
            let start = (p + 1).min(map.len());
            let end = (to_para as usize + 1).min(map.len());
            if start < end {
                map.drain(start..end);
            }
        }
    }
}

impl JournalSnapshot {
    /// 사본에 든 구역 번호들.
    pub fn sections(&self) -> impl Iterator<Item = u32> + '_ {
        self.entries.iter().map(|(s, _)| *s)
    }

    pub(super) fn seam(&self) -> Option<&Seam> {
        self.seam.as_deref()
    }

    /// 지금 최상위 문단 `para`의 칸들을 손댄 것으로 적어 둔 것이 없는가. 표의 짜임을 고치면 칸 목록 지도를 버리므로(`forget_cell_lists`)
    /// 손댄 적이 없다는 뜻은 아니다.
    pub(super) fn cells_unmapped(&self, section: u32, para: u32) -> bool {
        let map = self.entries.iter().find(|(s, _)| *s == section).and_then(|(_, m)| m.as_ref());
        let from = map.map_or(Some(para), |m| m.get(para as usize).copied().flatten());
        !self.lists.iter().any(|(k, _)| k.section == section && Some(k.para) == from)
    }

    /// 지금 최상위 문단 `para`보다 앞에 있던 원본 문단이 지워지거나 합쳐져 빠졌는가. 새로 생긴 문단뿐이라 견줄 원본이 없으면 빠진 것으로 본다.
    pub(super) fn lost_before(&self, section: u32, para: u32) -> bool {
        let Some(map) = self.entries.iter().find(|(s, _)| *s == section).and_then(|(_, m)| m.as_ref()) else { return false };
        let (before, rest) = map.split_at(map.len().min(para as usize));
        rest.iter().flatten().next().is_none_or(|from| *from as usize != before.iter().flatten().count())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn st(control: u32, cell: u32, para: u32) -> CellStep {
        CellStep { control, cell, para }
    }

    fn pos(para: u32, cell: Vec<CellStep>) -> TextPos {
        TextPos { section: 0, para, offset: 0, cell }
    }

    fn key(para: u32) -> ListKey {
        ListKey { section: 0, para, outer: Vec::new(), control: 0, cell: 0 }
    }

    /// 구역 0 지도 [Some(0), None, Some(1)] (원본 문단 1이 지금 2번), 그 문단의 칸 0 지도 [0, None, 1, 2].
    fn journal() -> EditJournal {
        let mut j = EditJournal::new(1);
        j.touch(0, 2);
        j.split(0, 0);
        assert_eq!(j.section(0), Some(&[Some(0), None, Some(1)][..]));
        let at = pos(2, vec![st(0, 0, 0)]);
        j.cell_touch(&at, 3);
        j.cell_split(&at);
        j
    }

    #[test]
    fn origin_follows_top_and_cell_maps() {
        let j = journal();
        assert_eq!(j.cell_list(&key(1)), Some(&[Some(0), None, Some(1), Some(2)][..]));
        assert_eq!(j.origin(0, 2, &[st(0, 0, 3)]), Origin::Orig { para: 1, cell: vec![st(0, 0, 2)] });
        assert_eq!(j.origin(0, 2, &[st(0, 0, 1)]), Origin::New);
        assert_eq!(j.origin(0, 1, &[st(0, 0, 0)]), Origin::New, "새 최상위 문단 안");
        assert_eq!(j.origin(0, 9, &[]), Origin::Unknown);
        assert_eq!(j.origin(0, 2, &[st(0, 0, 9)]), Origin::Unknown, "칸 지도 밖");
        assert_eq!(j.origin(0, 2, &[]), Origin::Orig { para: 1, cell: vec![] });
        // 손대지 않은 칸 목록·구역은 항등.
        assert_eq!(j.origin(0, 2, &[st(0, 1, 5)]), Origin::Orig { para: 1, cell: vec![st(0, 1, 5)] });
        assert_eq!(j.origin(3, 4, &[st(1, 2, 3)]), Origin::Orig { para: 4, cell: vec![st(1, 2, 3)] });
    }

    #[test]
    fn a_paragraph_taken_from_before_is_noticed() {
        let lost = |map: Option<Vec<Option<u32>>>, para| JournalSnapshot { entries: vec![(0, map)], ..Default::default() }.lost_before(0, para);
        assert!(!lost(None, 5), "손대지 않은 구역");
        assert!(!JournalSnapshot::default().lost_before(3, 5), "적힌 것이 없는 구역");
        // 나누어 새로 생긴 것은 빠진 것이 아니다. 표보다 뒤에서 빠진 것도 세지 않는다.
        assert!(!lost(Some(vec![Some(0), None, Some(1), Some(2)]), 2));
        assert!(!lost(Some(vec![Some(0), Some(1), Some(5)]), 1));
        // 앞의 것이 지워지거나 합쳐졌다. 지운 만큼 새로 생겼어도 같다.
        assert!(lost(Some(vec![Some(0), Some(3), Some(4)]), 1));
        assert!(lost(Some(vec![Some(1), Some(2)]), 0));
        assert!(lost(Some(vec![Some(0), None, Some(2)]), 2));
        // 새로 생긴 문단은 그 뒤의 원본으로 견주고, 그것도 없으면 알 수 없다.
        assert!(!lost(Some(vec![Some(0), None, Some(1)]), 1));
        assert!(lost(Some(vec![Some(0), None, Some(2)]), 1));
        assert!(lost(Some(vec![Some(0), None]), 1));
    }

    #[test]
    fn list_map_identity_and_mismatch() {
        let mut j = EditJournal::new(1);
        let k = key(1);
        assert_eq!(j.list_map(&k, 3, 3), Some(vec![Some(0), Some(1), Some(2)]));
        assert_eq!(j.list_map(&k, 3, 4), None);
        let at = pos(1, vec![st(0, 0, 0)]);
        j.cell_touch(&at, 3);
        j.cell_split(&at);
        assert_eq!(j.list_map(&k, 3, 4), Some(vec![Some(0), None, Some(1), Some(2)]));
        assert_eq!(j.list_map(&k, 3, 3), None, "지도 길이가 R1과 다름");
        assert_eq!(j.list_map(&k, 2, 4), None, "원본 번호가 R0 밖");
    }

    #[test]
    fn nested_key_uses_original_outer_path() {
        let mut j = journal();
        // 바깥 칸 0의 문단 1(지금 2번, 원본 1) 안 표의 칸 0을 나눈다.
        let at = pos(2, vec![st(0, 0, 2), st(0, 0, 0)]);
        j.cell_touch(&at, 1);
        j.cell_split(&at);
        let k = ListKey { section: 0, para: 1, outer: vec![st(0, 0, 1)], control: 0, cell: 0 };
        assert_eq!(j.cell_list(&k), Some(&[Some(0), None][..]));
    }

    #[test]
    fn snapshot_restore_roundtrips_cell_maps() {
        let mut j = journal();
        let a = j.snapshot(&[0]);
        let at = pos(2, vec![st(0, 0, 0)]);
        j.cell_join(&at);
        assert_eq!(j.cell_list(&key(1)), Some(&[None, Some(1), Some(2)][..]));
        j.restore(&a);
        assert_eq!(j.cell_list(&key(1)), Some(&[Some(0), None, Some(1), Some(2)][..]));
        // 손대기 전 사본으로 되돌리면 지도가 사라진다.
        let fresh = EditJournal::new(1);
        let before = fresh.snapshot(&[0]);
        j.restore(&before);
        assert_eq!(j.cell_list(&key(1)), None);
        assert_eq!(j.section(0), None);
    }

    #[test]
    fn forget_cell_lists_drops_lists_of_that_top_paragraph() {
        let mut j = journal();
        // 바깥 칸 0 문단 1 안 안쪽 표 목록도 같은 최상위 문단(원본 1) 아래다.
        let inner = pos(2, vec![st(0, 0, 2), st(0, 0, 0)]);
        j.cell_touch(&inner, 1);
        let other = pos(0, vec![st(0, 0, 0)]);
        j.cell_touch(&other, 2);
        j.forget_cell_lists(0, 1);
        assert!(j.cell_list(&key(0)).is_some(), "새 문단(지금 1)은 할 일 없음, 다른 문단 지도는 남는다");
        j.forget_cell_lists(0, 2);
        assert_eq!(j.cell_list(&key(1)), None);
        assert_eq!(j.cell_list(&ListKey { section: 0, para: 1, outer: vec![st(0, 0, 1)], control: 0, cell: 0 }), None);
        assert!(j.cell_list(&key(0)).is_some());
        assert_eq!(j.section(0), Some(&[Some(0), None, Some(1)][..]), "구역 지도는 그대로");
    }
}
