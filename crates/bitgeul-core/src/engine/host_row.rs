//! 글자처럼 놓인 표가 자라거나 줄 때 그 표가 놓인 줄과 뒤 문단을 함께 옮기는 일. 두 가지를 맡는다.
//!
//! **고칠 때**([`Watch`], [`finish`]). 칸의 줄이 늘거나 줄면 rhwp는 배치 끝에서 표의 높이를 새로 잰 값으로 적고, 표가 놓인 줄과 뒤 문단을
//! 그만큼 옮긴다(`tac_host_rows`). 그런데 고쳤다고 표시해 둔 문단의 표만 앞서 잰 값과 견준다. 구역을 통째로 다시 조판하면(서식, 그림,
//! 그림 옆 본문, 개체 지우기, 번호 매기기) 그 표시가 지워져, 표만 자라고 줄과 뒤 문단은 옛 자리에 남는다. 그래서 배치마다 요청이 고칠
//! 표를 적어 두었다가, 표시를 잃었을 수 있으면 배치를 끝내는 한곳에서 표시를 되살려 맞춘다.
//!
//! **되돌릴 때**([`Before`]). 받은 파일의 높이는 잰 값과 반올림만큼(10 HWPUNIT 안) 다를 수 있어서, 칸을 되돌려도 높이는 처음 값이 아니라
//! 잰 값이 된다. 그러면 화면은 같아도 저장본이 받은 파일과 달라진다. 그래서 고치기 전의 값을 적어 두었다가 되돌린 뒤 그대로 놓는다.

use std::collections::BTreeMap;

use rhwp::model::control::Control;
use rhwp::model::document::{Document, Section};
use rhwp::model::paragraph::{ColumnBreakType, LineSeg, Paragraph};
use rhwp::model::provenance::SourceFormat;
use rhwp::model::table::{Cell, Table};
use rhwp::renderer::render_tree::{RenderNode, RenderNodeType};
use rhwp::DocumentCore;

use super::band::{body_rows, common, keep_beside, keep_own, slide, stand_in, Beside, Kept, Marked, Watched};
use super::cell::{cell_paragraph, cell_paragraphs};
use super::cell_frames::CellFrames;
use super::deco;
use super::edit::{rhwp_err, start_pos};
use super::error::EngineError;
use super::flow;
use super::format::{seg_end, shift_following, Frame};
use super::journal::{EditJournal, JournalSnapshot, Origin};
use super::note_make;
use super::like_saved::{self, Pages};
use super::page_fit::{lines_on_open, put_heights, Adopted, MADE};
use super::page_lines::Starts;
use super::picture::is_picture_cmd;
use super::seam::Seam;
use super::spill::{self, Crossed, Spilt};
use super::swap::width;
use super::table::height::set_total;
use super::table::is_table_cmd;
use super::tall::Tall;
use super::zone_edit::walk;
use crate::protocol::{CellStep, EditCmd, PicRef, TableRef, TextPos, HU_PER_PX};

/// 요청 하나를 하기 전의 상태.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Before {
    map: JournalSnapshot,
    rows: Vec<HostRow>,
    /// 그 표가 있는 구역과 그 문단들의 자리.
    stood: Vec<(u32, Vec<Stood>)>,
    /// 둘러싸기 그림이나 도형 옆 문단들의 줄(`band.rs`).
    bands: Vec<Beside>,
    /// 개체를 놓거나 바꿀 구역의, rhwp가 잰 줄이라는 표지.
    marks: Vec<Marked>,
    /// 쪽 수가 달라졌는지 볼 것(`like_saved.rs`).
    pages: Pages,
    /// 글을 고칠 칸들의 줄(`cell_frames.rs`).
    cells: CellFrames,
    /// 글자처럼 놓인 표와 글이 함께 있는 문단들의 줄(`tall.rs`).
    tall: Vec<Tall>,
    /// 명령이 가리킨 문단들의 줄(`band::keep_own`).
    own: Vec<(TextPos, Frame)>,
    /// 고칠 구역의 줄마다의 자리(`flow.rs`).
    flow: Vec<flow::Kept>,
    /// 고칠 구역에서 개체 옆의 글이 쪽을 넘어가 있던 자리와, 배치 끝에서 다시 접은 줄들의 앞 모습(`spill.rs`).
    crossed: Vec<Crossed>,
    pub(super) spilt: Vec<Spilt>,
}

/// 명령들이 가리키는 문단.
fn own<'a>(cmds: impl IntoIterator<Item = &'a EditCmd>) -> Vec<TextPos> {
    let mut out: Vec<TextPos> = cmds.into_iter().map(|c| TextPos { offset: 0, ..host_pos(c) }).collect();
    out.dedup();
    out
}

/// 문단의 첫 줄 자리와, 표를 따라 옮긴 적이 있는가(`stored_flow_shifted`: 그런 문단이 쪽 맨 앞에 오면 rhwp가 저장할 때 쪽 경계를 적는다).
type Stood = (Option<i32>, bool);

fn stood(core: &DocumentCore, section: u32) -> Vec<Stood> {
    let of = |p: &Paragraph| (p.line_segs.first().map(|l| l.vertical_pos), p.stored_flow_shifted);
    core.document().sections.get(section as usize).map_or_else(Vec::new, |s| s.paragraphs.iter().map(of).collect())
}

impl Before {
    /// `adopted`는 다시 접은 구역의 표에 옮겨 둔 높이를 놓기 전의 값이다(`page_fit`).
    pub(crate) fn of<'a>(core: &DocumentCore, journal: &EditJournal, adopted: &[Adopted], reach: &[u32], cmds: impl IntoIterator<Item = &'a EditCmd> + Clone) -> Before {
        let map = journal.snapshot(reach);
        let flow = reach.iter().filter_map(|s| flow::Kept::of(core, journal, *s, cmds.clone())).collect();
        let pages = Pages::of(core, journal, reach, cmds.clone());
        let bands = Beside::of(core, cmds.clone());
        let tall = Tall::of(core, cmds.clone());
        let marks = cmds.clone().into_iter().filter_map(|c| Marked::of(core, c)).collect();
        let cells = CellFrames::of(core, &map, cmds.clone());
        let mut rows: Vec<HostRow> = Vec::new();
        let frame = |at: TextPos| walk(core, at.section, at.para, &at.cell).map(Frame::of).map(|f| (at, f));
        let own: Vec<(TextPos, Frame)> = own(cmds.clone()).into_iter().filter_map(frame).collect();
        let first = |s: u32| cmds.clone().into_iter().map(host_pos).filter(|at| at.section == s).map(|at| at.para as usize).min();
        let crossed = reach.iter().filter_map(|s| Some(Crossed::of(core, journal, *s, first(*s)?))).collect();
        for pos in cmds.into_iter().map(host_pos) {
            if !rows.iter().rev().any(|r| r.holds(&pos)) {
                rows.extend(HostRow::before_batch(core, journal, adopted, &pos));
            }
        }
        let mut sections: Vec<u32> = rows.iter().map(|r| r.section).collect();
        sections.sort_unstable();
        sections.dedup();
        let stood = sections.into_iter().map(|s| (s, stood(core, s))).collect();
        Before { map, rows, stood, bands, marks, pages, cells, tall, own, flow, crossed, spilt: Vec::new() }
    }

    /// 이 요청이 시작할 때 이어 넣던 자리.
    pub(super) fn seam(&self) -> Option<&Seam> {
        self.map.seam()
    }

    /// `cmds`를 하는(또는 다시 하는) 배치가 지켜볼 것. 칸에 달린 각주나 칸 안 글상자의 글, 꾸밈만 주는 명령은 표의 높이와 상관없다.
    pub(crate) fn watch<'a>(&self, core: &DocumentCore, cmds: impl IntoIterator<Item = &'a EditCmd> + Clone) -> Watch {
        let bands = self.bands.iter().filter_map(|b| b.watch(core)).collect();
        let marks = self.marks.clone();
        let own = Own {
            paras: own(cmds.clone()),
            objects: cmds.clone().into_iter().any(|c| is_picture_cmd(c) || note_make::is_note_cmd(c)),
            tables: cmds.clone().into_iter().filter(|c| is_table_cmd(c) && !matches!(c, EditCmd::TableCreate { .. } | EditCmd::TablePasteNew { .. })).map(host_pos).map(|at| (at.section, at.para, None)).collect(),
        };
        let flow = self.flow.iter().filter_map(|k| k.watch(core)).collect();
        if self.rows.is_empty() {
            return Watch { own, bands, marks, pages: self.pages.clone(), tall: self.tall.clone(), flow, crossed: self.crossed.clone(), ..Watch::default() };
        }
        let reaches = |c: &&EditCmd| !deco::only(c) && (note_make::is_note_cmd(c) || in_table(core, &host_pos(c)));
        let mut cells: Vec<TextPos> = cmds.into_iter().filter(reaches).map(host_pos).collect();
        cells.dedup_by_key(|at| (at.section, at.para));
        let rows = self.rows.iter().filter(|r| cells.iter().any(|at| r.holds(at)));
        Watch { rows: rows.filter_map(|r| Seen::of(core, r.clone(), None)).collect(), lost: false, bands, marks, pages: self.pages.clone(), tall: self.tall.clone(), own, flow, crossed: self.crossed.clone() }
    }

    /// 역연산을 모두 한 뒤에 부른다. 적어 둔 값을 그대로 놓으므로 배치 끝에서 맞출 것이 없다.
    pub(crate) fn restore(&self, core: &mut DocumentCore, journal: &mut EditJournal) {
        journal.watch = Watch::default();
        // 번호는 되돌린 문서의 것이다.
        journal.recount.clear();
        journal.restore(&self.map);
        if let Err(e) = self.cells.put(core) {
            eprintln!("빛글: 칸의 줄 되돌리기 실패: {}", e.detail);
        }
        let ready: Vec<Vec<Stood>> = self.stood.iter().map(|(s, _)| stood(core, *s)).collect();
        for row in &self.rows {
            if let Err(e) = row.put(core) {
                eprintln!("빛글: 표 높이 되돌리기 실패: {}", e.detail);
            }
        }
        for ((s, was), ready) in self.stood.iter().zip(ready) {
            if ready.len() != was.len() || stood(core, *s) == *was {
                continue;
            }
            let paras = &mut core.document_mut().sections[*s as usize].paragraphs;
            for ((p, was), ready) in paras.iter_mut().zip(was).zip(ready) {
                p.stored_flow_shifted = was.1;
                // 모양을 되돌리며 이미 제자리에 놓인 문단까지 표를 따라 옮겼으면 도로 놓는다.
                if let Some(top) = was.0.filter(|_| ready.0 == was.0) {
                    slide(p, top);
                }
            }
        }
        for tall in &self.tall {
            if let Err(e) = tall.put(core) {
                eprintln!("빛글: 표가 놓인 줄 되돌리기 실패: {}", e.detail);
            }
        }
        // 이어 친 글의 뒤 명령이 적은 것일 수 있어, 처음 것을 놓는 둘레보다 먼저 놓는다.
        if let Err(e) = spill::put(core, &self.spilt) {
            eprintln!("빛글: 쪽을 넘은 줄 되돌리기 실패: {}", e.detail);
        }
        for band in &self.bands {
            if let Err(e) = band.put(core) {
                eprintln!("빛글: 그림 옆 줄 되돌리기 실패: {}", e.detail);
            }
        }
        if let Err(e) = self.pages.put(core) {
            eprintln!("빛글: 저장본의 쪽에 맞춘 줄 되돌리기 실패: {}", e.detail);
        }
        for (at, was) in &self.own {
            let Ok(p) = note_make::host_mut(core, at) else { continue };
            // 줄은 되돌아왔는데 표지만 다르다.
            if was.same(p) || Frame::of(p).stamped(false) != was.clone().stamped(false) {
                continue;
            }
            was.put(p);
            if let Err(e) = core.refresh_section_native(at.section as usize) {
                eprintln!("빛글: 개체가 든 문단의 표지 되돌리기 실패: {e}");
            }
        }
        for flow in &self.flow {
            if let Err(e) = flow.put(core) {
                eprintln!("빛글: 쪽의 자리 되돌리기 실패: {}", e.detail);
            }
        }
    }
}

impl From<JournalSnapshot> for Before {
    fn from(map: JournalSnapshot) -> Before {
        Before { map, rows: Vec::new(), stood: Vec::new(), bands: Vec::new(), marks: Vec::new(), pages: Pages::default(), cells: CellFrames::default(), tall: Vec::new(), own: Vec::new(), flow: Vec::new(), crossed: Vec::new(), spilt: Vec::new() }
    }
}

/// 배치 하나 동안 지켜보는 것.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct Watch {
    /// 요청이 칸을 고칠, 글자처럼 놓인 표의 문단들. 번호는 지금 것이고 나머지는 배치를 시작할 때의 값이다.
    rows: Vec<Seen>,
    /// rhwp가 고친 문단의 표시를 잃었을 수 있다.
    lost: bool,
    /// 요청이 고칠, 둘러싸기 그림이나 도형 옆의 본문 문단들.
    bands: Vec<Watched>,
    /// 개체를 놓거나 바꿀 구역의, rhwp가 잰 줄이라는 표지.
    marks: Vec<Marked>,
    /// 배치를 시작하기 전의 쪽 수.
    pages: Pages,
    /// 요청이 고칠, 글자처럼 놓인 표가 있는 본문 문단들.
    tall: Vec<Tall>,
    own: Own,
    /// 배치를 시작하기 전의 줄들(`flow.rs`).
    flow: Vec<flow::Was>,
    /// 배치를 시작하기 전에 쪽을 넘어가 있던 개체 옆의 글(`spill.rs`).
    crossed: Vec<Crossed>,
}

/// 요청의 명령이 가리키는 문단들(`band::keep_own`).
#[derive(Debug, Clone, Default, PartialEq)]
struct Own {
    paras: Vec<TextPos>,
    /// 개체나 주를 다루는 명령이 있는가.
    objects: bool,
    /// 명령이 바꾼 표와 만든 표들(`like_saved::unmark_cells`).
    tables: Vec<(u32, u32, Option<u32>)>,
}

impl Watch {
    /// `at`에 글을 넣거나 거기서 빼는 배치(조합)가 지켜볼 것. `row`는 표의 지금과, 조합을 시작하기 전의 그 표들이다.
    pub(crate) fn at(core: &DocumentCore, at: &TextPos, row: Option<(HostRow, Option<HostRow>)>, beside: Option<&Beside>, tall: Option<&Tall>, flow: Option<&flow::Kept>, crossed: Crossed) -> Watch {
        let row = row.filter(|_| in_table(core, at));
        let bands = beside.and_then(|b| b.watch(core)).into_iter().collect();
        Watch { rows: row.and_then(|(now, held)| Seen::of(core, now, held)).into_iter().collect(), lost: false, bands, marks: Vec::new(), pages: Pages::default(), tall: tall.cloned().into_iter().collect(), own: Own::default(), flow: flow.and_then(|f| f.watch(core)).into_iter().collect(), crossed: vec![crossed] }
    }

    /// 이 배치가 본문 문단 `para`의 표를 고치는가.
    pub(super) fn sees(&self, section: u32, para: u32) -> bool {
        self.rows.iter().any(|r| (r.row.section, r.row.para) == (section, para))
    }

    /// 명령을 하기 전에 부른다.
    pub(crate) fn see(&mut self, core: &DocumentCore, cmd: &EditCmd) {
        self.lost |= !self.rows.is_empty() && !keeps_marks(core, cmd);
    }

    /// 새 표를 만들었다. 칸 안에 만들었으면 바깥 표의 줄도 새로 잰다.
    pub(crate) fn made(&mut self, table: &TableRef) {
        self.own.tables.push((table.section, table.para, table.cell.is_empty().then_some(table.control)));
    }

    pub(crate) fn lose(&mut self) {
        self.lost = true;
    }

    /// 배치를 끝낸다(rhwp가 쪽을 다시 나눈다). 지켜보던 표가 표시를 잃었을 수 있으면 되살려 표가 놓인 줄을 맞추게 하고, 되살린 문단만
    /// 다시 재었으므로 구역을 온전히 한 번 더 조판한다.
    pub(super) fn end(&mut self, core: &mut DocumentCore) -> Result<(), EngineError> {
        self.close(core, &mut Ledger(None))
    }

    fn close(&mut self, core: &mut DocumentCore, ledger: &mut Ledger<'_>) -> Result<(), EngineError> {
        let end = |core: &mut DocumentCore| core.end_batch_native().map(drop).map_err(rhwp_err("배치 끝"));
        let mut used = BTreeMap::new();
        let goals: Vec<Vec<Goal>> = self.rows.iter().map(|seen| seen.release(core, ledger, &mut used)).collect();
        self.lost |= goals.iter().flatten().any(|g| g.moved);
        let note = |rows: &[Seen], core: &DocumentCore, ledger: &mut Ledger<'_>| {
            rows.iter().zip(&goals).for_each(|(seen, goals)| seen.note(core, ledger, goals));
        };
        if !std::mem::take(&mut self.lost) || self.rows.is_empty() {
            end(core)?;
            note(&self.rows, core, ledger);
            return Ok(());
        }
        for Seen { row, .. } in &self.rows {
            row.follow(core);
            row.mark(core)?;
        }
        end(core)?;
        note(&self.rows, core, ledger);
        core.begin_batch_native().map_err(rhwp_err("배치 다시 시작"))?;
        let mut sections: Vec<u32> = self.rows.iter().map(|r| r.row.section).collect();
        sections.dedup();
        let again = sections.iter().try_for_each(|s| core.refresh_section_native(*s as usize).map_err(rhwp_err("구역 다시 맞추기")));
        self.rows = self.rows.iter().filter_map(|r| Seen::of(core, r.row.now(core)?, r.held.clone())).collect();
        end(core).and(again)
    }

    /// 최상위 문단 `gone`개가 `at`에서 사라지고 그 자리에 `new`개가 생겼다. 표가 놓인 문단 자신이 사라졌으면 그만 지켜본다.
    pub(super) fn shift(&mut self, section: u32, at: u32, gone: u32, new: u32) {
        self.rows.retain(|r| r.row.section != section || !(at..at.saturating_add(gone)).contains(&r.row.para));
        for r in self.rows.iter_mut().map(|r| &mut r.row).filter(|r| r.section == section && r.para >= at) {
            r.para = r.para - gone + new;
        }
        self.bands.iter_mut().for_each(|b| b.shift(section, at, gone, new));
    }
}

/// 늘인 표 하나에서 다음 셈에 쓸 것(HWPUNIT). 글을 늘렸다 도로 줄이면 표가 처음 높이로 돌아오게 한다.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Grown {
    /// 늘이기 전의 높이. 도로 줄여도 이보다 낮아지지 않는다.
    floor: i64,
    /// 그때 rhwp가 눌러 담던 만큼. 자란 뒤에도 이만큼은 눌린 채 둔다.
    pressed: i64,
    /// 마지막으로 놓은 높이. 그 뒤에 다른 일(줄 넣기, 높이 고치기)이 높이를 바꾸었으면 이 기억을 쓰지 않는다.
    last: u32,
}

/// 늘인 표의 열쇠: (구역, 원본 문단, 그 문단에 글자처럼 놓인 표의 수, 그 가운데 몇째). 개체 번호로 적으면 같은 문단에 메모나 각주를 달 때 밀려,
/// 늘인 표의 처음 높이를 잊는다. 표가 늘거나 줄면 차례를 믿을 수 없으므로 수까지 본다.
pub(super) type GrownKey = (u32, u32, usize, usize);

/// 편집 지도에서 표의 높이에 관한 것. 명령 하나를 하는 가운데에는 보지 않는다.
struct Ledger<'a>(Option<&'a mut EditJournal>);

impl Ledger<'_> {
    fn key(&self, row: &HostRow, control: usize) -> Option<GrownKey> {
        match self.0.as_ref()?.origin(row.section, row.para, &[]) {
            Origin::Orig { para, .. } => Some((row.section, para, row.tables.len(), row.tables.iter().position(|t| t.control == control)?)),
            _ => None,
        }
    }

    /// 저장이 적힌 높이를 지키는 표인가(`KeptHeights`).
    fn keeps(&self, row: &HostRow, control: usize, now: &Table) -> bool {
        let key = self.key(row, control).zip(self.0.as_ref());
        key.is_some_and(|((section, para, ..), journal)| journal.kept_heights.holds(section, para, control, now))
    }

    fn grown(&self, row: &HostRow, control: usize) -> Option<Grown> {
        self.0.as_ref()?.grown.get(&self.key(row, control)?).copied()
    }
}

/// 지켜보는 줄과, 지켜보기 시작할 때의 그 문단.
#[derive(Debug, Clone, PartialEq)]
struct Seen {
    row: HostRow,
    was: Kept,
    /// 조합하는 동안에는 조합을 시작하기 전의 줄. 높이는 늘 여기서 셈해, 글자를 확정한 것과 같게 한다.
    held: Option<HostRow>,
}

/// 배치 끝에서 표 하나에 정한 높이.
struct Goal {
    control: usize,
    /// 셈의 바탕이 된 높이.
    base: i64,
    grown: Grown,
    /// 저장이 적힌 높이를 지키는 표다.
    keeps: bool,
    /// 높이를 고쳐 적었다.
    moved: bool,
}

impl Seen {
    fn of(core: &DocumentCore, row: HostRow, held: Option<HostRow>) -> Option<Seen> {
        let was = Kept(vec![row.live(core)?.clone()]);
        Some(Seen { held: held.filter(|h| h.controls == row.controls), row, was })
    }

    /// 칸의 글이 자랐는데 rhwp가 적힌 높이에 눌러 담을 표에 자란 높이를 적고, 그렇게 늘인 표의 글이 줄면 도로 줄인다.
    ///
    /// rhwp는 글자처럼 놓인 표의 줄이 적힌 높이를 1.5배까지 넘으면 다른 줄의 빈 자리를 빼앗아 적힌 높이에 맞춘다(한/글이 일부러 눌러 둔
    /// 표를 위한 규칙이다). 고치는 동안에는 그러지 않는데, 우리는 다시 연 저장본과 같게 놓으려고 고친 문서라는 표시를 떼어 둔다
    /// (`DocEngine::begin_batch`). 높이를 적지 않으면 그 줄이 자란 만큼 다른 줄이 줄고 표는 그대로다. 받을 때부터 눌려 있던 표는 눌린 만큼은
    /// 두고 자란 만큼만 더한다.
    ///
    /// 화면과 다시 연 저장본이 달라질 세 때는 늘이지 않는다: 저장이 적힌 높이를 지키는 표(`KeptHeights`), 표가 놓인 줄이 따라오지 못하는 표
    /// ([`line_growth`]), 자라면 받은 쪽의 끝을 넘기는 표([`room`]). 뒤의 둘도 눌러서 글이 잘리게 되면 글을 담는 높이까지는 늘인다. `used`는 이 배치에서 쪽(구역, 쪽의 첫 문단)마다 이미 늘인 만큼이다.
    fn release(&self, core: &mut DocumentCore, ledger: &Ledger<'_>, used: &mut BTreeMap<(u32, usize), i64>) -> Vec<Goal> {
        let (s, p) = (self.row.section as usize, self.row.para as usize);
        let was = &self.was.0[0];
        let Some(live) = self.row.live(core).filter(|p| p.controls.len() == self.row.controls) else { return Vec::new() };
        let pair = |control: usize| Some((inline(live.controls.get(control)?)?, inline(was.controls.get(control)?)?));
        let wanted = |h: &Height| {
            let (now, was) = pair(h.control)?;
            let base = i64::from(self.held.as_ref().and_then(|r| r.height(h.control)).unwrap_or(h.height));
            let known = ledger.grown(&self.row, h.control).filter(|g| i64::from(g.last) == base);
            let keeps = ledger.keeps(&self.row, h.control, now);
            let moves = i64::from(h.height) != base || known.is_some() && texts(now) != texts(was) || !keeps && swells(now, was);
            // 표 높이를 고쳐 적는 명령은 스스로 맞춘다.
            (now.common.height == h.height && moves).then_some((h.control, i64::from(h.height), base, known, keeps))
        };
        let wanted: Vec<_> = self.row.tables.iter().filter_map(wanted).collect();
        if wanted.is_empty() {
            return Vec::new();
        }
        let bases: BTreeMap<usize, i64> = wanted.iter().map(|w| (w.0, w.2)).collect();
        // 눌러 담지 않은 높이와, 고치기 전에 눌려 있던 만큼.
        let Some(free) = measured(core, s, live, |_| Some(0)) else { return Vec::new() };
        let pressed: BTreeMap<usize, i64> = if wanted.iter().all(|w| w.3.is_some()) {
            BTreeMap::new()
        } else {
            let Some(loose) = measured(core, s, was, |_| Some(0)) else { return Vec::new() };
            let tight = loose.iter().any(|(c, high)| bases.get(c).is_some_and(|b| *high > b + ROUNDING));
            let drawn = tight.then(|| measured(core, s, was, |c| bases.get(&c).copied())).flatten().unwrap_or_default();
            drawn.iter().filter_map(|(c, high)| Some((*c, (loose.get(c)? - high).max(0)))).collect()
        };
        // (지금 높이, 눌러 담지 않은 높이, 정한 높이, 나머지).
        let mut goals: Vec<(i64, i64, i64, Goal)> = Vec::new();
        for (control, high, base, known, keeps) in wanted {
            let Some(free) = free.get(&control).copied() else { continue };
            let grown = known.unwrap_or(Grown { floor: base, pressed: pressed.get(&control).copied().unwrap_or(0), last: 0 });
            let to = if keeps { grown.floor } else { grown.floor.max(free - grown.pressed) };
            goals.push((high, free, to, Goal { control, base, grown, keeps, moved: false }));
        }
        // 눌러 담길 줄 알았는데 rhwp가 누르지 않는 표(모자란 만큼이 작거나 다른 줄에 빈 자리가 없다)는 그려질 높이로 한다.
        // 저장이 적힌 높이를 지키는 표는 어떻게 그려지든 적힌 높이를 둔다.
        if goals.iter().any(|(_, free, to, g)| !g.keeps && *free > to + ROUNDING) {
            let tight: BTreeMap<usize, i64> = goals.iter().map(|(_, _, to, g)| (g.control, *to)).collect();
            let drawn = measured(core, s, live, |c| tight.get(&c).copied()).unwrap_or_default();
            for (_, _, to, g) in goals.iter_mut().filter(|(.., g)| !g.keeps) {
                *to = drawn.get(&g.control).copied().filter(|high| *high > *to + ROUNDING).unwrap_or(*to);
            }
        }
        let room = goals.iter().any(|(high, _, to, _)| to > high).then(|| room(core, s, p)).flatten();
        for (high, _, to, g) in &mut goals {
            if *to > *high {
                let more = |to: i64| line_growth(core.document(), live, g.control, *high, to);
                let mut left = room.map(|(first, left)| (used.entry((self.row.section, first)).or_default(), left));
                let fits = more(*to).is_some_and(|more| more == 0 || left.as_ref().is_none_or(|(used, left)| **used + more <= *left));
                if !fits {
                    *to = g.base;
                    // 다른 줄에 빼앗을 빈 자리가 모자라면 rhwp는 모든 줄을 고르게 줄여 글을 자른다. 글이 사라지는 것보다는 줄이 안 따라오거나
                    // 쪽이 밀리는 것이 낫다. 1.5배를 넘어 누르지 않는 표는 rhwp가 글대로 그리고 그 높이를 적으므로 그대로 둔다.
                    let least = pair(g.control).filter(|_| !g.keeps).map_or(0, |(now, _)| text_rows(now));
                    if least > g.base + ROUNDING {
                        let drawn = measured(core, s, live, |c| (c == g.control).then_some(g.base));
                        if drawn.and_then(|d| d.get(&g.control).copied()).is_some_and(|high| high + ROUNDING < least) {
                            *to = least;
                        }
                    }
                }
                if let Some((used, _)) = &mut left {
                    **used += more(*to).unwrap_or(0).max(0);
                }
            }
            g.moved = (*to - *high).abs() > ROUNDING || *to != *high && *to == g.grown.floor;
        }
        let Some(live) = core.document_mut().sections.get_mut(s).and_then(|sec| sec.paragraphs.get_mut(p)) else { return Vec::new() };
        for (_, _, to, g) in goals.iter().filter(|(.., g)| g.moved) {
            if let Some(Control::Table(t)) = live.controls.get_mut(g.control) {
                set_total(t, *to);
            }
        }
        goals.into_iter().map(|(.., g)| g).collect()
    }

    /// 배치를 끝낸 뒤 늘인 표를 적어 둔다. 처음 높이로 돌아온 표는 잊는다. 조합하는 글은 문서에 남지 않으므로 적지 않는다.
    fn note(&self, core: &DocumentCore, ledger: &mut Ledger<'_>, goals: &[Goal]) {
        if self.held.is_some() {
            return;
        }
        let Some(now) = self.row.now(core).filter(|r| r.controls == self.row.controls) else { return };
        for g in goals {
            let (Some(key), Some(high)) = (ledger.key(&self.row, g.control), now.height(g.control)) else { continue };
            let Some(journal) = ledger.0.as_mut() else { return };
            if i64::from(high) > g.grown.floor + ROUNDING {
                journal.grown.insert(key, Grown { last: high, ..g.grown });
            } else {
                journal.grown.remove(&key);
            }
        }
    }
}

/// rhwp가 같다고 보는 두 높이의 차이(HWPUNIT).
pub(super) const ROUNDING: i64 = 10;

/// `p`번 문단이 놓인 쪽의 첫 문단과, 그 쪽에서 자라도 되는 만큼(HWPUNIT). 뒤에 받은 쪽 경계가 없으면 `None`이다.
///
/// 받은 문서는 쪽 첫 문단의 세로 자리가 쪽 맨 위로 되감겨 있다. 앞 쪽의 문단이 그 쪽으로 밀려나면 화면은 둘을 잇지만, 저장본은 밀려난
/// 문단과 되감긴 문단에서 쪽을 두 번 나눈다(rhwp `write_page_starts`).
fn room(core: &DocumentCore, s: usize, p: usize) -> Option<(usize, i64)> {
    let section = core.document().sections.get(s)?;
    let (above, below) = body_rows(section);
    let paras = &section.paragraphs;
    // 같은 쪽의 앞 문단들: 각주가 본문의 자리를 줄인다.
    let top = |k: usize| paras[k].line_segs.first().map(|l| l.vertical_pos);
    let first = (1..=p).rev().find(|k| paras[*k].column_type != ColumnBreakType::None || top(*k) < top(*k - 1)).unwrap_or(0);
    let mut left = None;
    let (mut used, mut end) = (0, i32::MIN);
    for (k, para) in paras.iter().enumerate().skip(p) {
        let Some(at) = top(k) else { continue };
        if k > p && para.column_type != ColumnBreakType::None {
            return None;
        }
        let bottom = para.line_segs.iter().map(|l| l.vertical_pos.saturating_add(l.line_height)).max().unwrap_or(at);
        let back = at < end;
        if k > p && (back || bottom > below - above) {
            let notes: i64 = paras[first..k].iter().map(|p| note_rows(p, section)).sum();
            left = left.or(Some(i64::from(below - above) - notes - i64::from(used)));
        }
        if back {
            return left.map(|left| (first, left));
        }
        (used, end) = (used.max(bottom), seg_end(para).unwrap_or(end));
    }
    None
}

/// 문단과 그 칸들에 달린 각주가 쪽에서 차지하는 높이.
fn note_rows(p: &Paragraph, section: &Section) -> i64 {
    let shape = &section.section_def.footnote_shape;
    let around = i64::from(shape.separator_margin_top) + i64::from(shape.separator_margin_bottom) + i64::from(shape.note_spacing);
    let rows = |p: &Paragraph| p.line_segs.iter().map(|l| i64::from(l.line_height) + i64::from(l.line_spacing)).sum::<i64>();
    let of = |c: &Control| match c {
        Control::Footnote(n) => around + n.paragraphs.iter().map(rows).sum::<i64>(),
        Control::Table(t) => t.cells.iter().flat_map(|c| &c.paragraphs).map(|p| note_rows(p, section)).sum(),
        _ => 0,
    };
    p.controls.iter().map(of).sum()
}

/// 칸마다 글과 위아래 여백의 높이.
fn texts(t: &Table) -> Vec<i64> {
    let text = |c: &Cell| {
        let end = c.paragraphs.iter().flat_map(|p| &p.line_segs).map(|l| i64::from(l.vertical_pos) + i64::from(l.line_height)).max();
        end.unwrap_or(0) + i64::from(c.effective_vertical_padding_hu(&t.padding))
    };
    t.cells.iter().map(text).collect()
}

/// 글이 잘리지 않는 가장 낮은 높이: 줄마다 가장 높은 글(여백까지)의 합. 여러 줄에 걸친 칸은 걸친 줄들로 모자라는 만큼을 마지막 줄에 더한다.
fn text_rows(t: &Table) -> i64 {
    let mut rows = vec![0; usize::from(t.row_count)];
    let mut cells: Vec<(&Cell, i64)> = t.cells.iter().zip(texts(t)).collect();
    cells.sort_by_key(|(c, _)| c.row_span);
    for (c, text) in cells {
        let from = usize::from(c.row);
        let Some(over) = rows.get_mut(from..from + usize::from(c.row_span.max(1))) else { continue };
        let short = text - over.iter().sum::<i64>();
        if let Some(last) = over.last_mut() {
            *last += short.max(0);
        }
    }
    rows.iter().sum::<i64>() + i64::from(t.cell_spacing) * i64::from(t.row_count.saturating_sub(1))
}

/// 글이 자라 칸에 적힌 높이를 넘긴 칸이 있는가.
fn swells(now: &Table, was: &Table) -> bool {
    let highs = texts(now);
    now.cells.len() == was.cells.len() && highs.iter().zip(texts(was)).zip(&now.cells).any(|((n, w), c)| *n > i64::from(c.height) && *n > w)
}

/// 문단에 글자처럼 놓인 표마다 그려지는 높이. 표에 `high`가 준 높이가 적혀 있을 때의 값이다(0이면 눌러 담거나 늘여 채우지 않는다). 그 문단만
/// 든 작은 문서에서 잰다.
fn measured(core: &DocumentCore, s: usize, p: &Paragraph, high: impl Fn(usize) -> Option<i64>) -> Option<BTreeMap<usize, i64>> {
    fn walk(node: &RenderNode, out: &mut BTreeMap<usize, i64>) {
        if let RenderNodeType::Table(t) = &node.node_type {
            // 칸 안의 표는 보지 않는다.
            if let Some(control) = t.control_index {
                out.insert(control, (node.bbox.height * f64::from(HU_PER_PX)).round() as i64);
            }
            return;
        }
        node.children.iter().for_each(|c| walk(c, out));
    }
    let doc = core.document();
    let mut p = p.clone();
    for (k, c) in p.controls.iter_mut().enumerate() {
        if let (Control::Table(t), Some(high)) = (c, high(k)) {
            t.common.height = u32::try_from(high).unwrap_or(0);
        }
    }
    let section = Section { section_def: doc.sections.get(s)?.section_def.clone(), paragraphs: vec![p], ..Section::default() };
    let small = stand_in(doc, vec![section]);
    // 여러 쪽에 걸친 표는 재지 못한다.
    let tree = (small.page_count() == 1).then(|| small.build_page_render_tree(0).ok())??;
    let mut out = BTreeMap::new();
    walk(&tree.root, &mut out);
    Some(out)
}

/// 명령이 높이를 바꿀 수 있는 자리. 그림과 표의 명령은 `start_pos`가 최상위 문단만 가리키므로 칸 길까지 준다. 표의 모양을 고치는 명령은
/// 그 표의 첫 칸을 가리킨다. 칠하고 줄 긋는 명령은 높이를 바꾸지 않는다.
fn host_pos(cmd: &EditCmd) -> TextPos {
    let within = |r: &PicRef| TextPos { section: r.section, para: r.para, offset: 0, cell: r.cell.clone() };
    let of_table = |t: &TableRef| {
        let top = CellStep { control: t.control, cell: 0, para: 0 };
        TextPos { cell: if t.cell.is_empty() { vec![top] } else { t.cell.clone() }, ..within(t) }
    };
    match cmd {
        EditCmd::SetPicture { target, .. } | EditCmd::ShapePicture { target, .. } | EditCmd::PictureCaption { target, .. } | EditCmd::DeletePicture { target } => within(target),
        // 놓는 방식까지 바꾸면 줄을 새로 짠다.
        EditCmd::TableDelete { table } | EditCmd::TableSet { table, placement: Some(_), .. } | EditCmd::TableMove { table, .. } => within(table),
        EditCmd::TableInsertRow { table, .. }
        | EditCmd::TableInsertCol { table, .. }
        | EditCmd::TableDeleteRows { table, .. }
        | EditCmd::TableDeleteCols { table, .. }
        | EditCmd::TableMerge { table, .. }
        | EditCmd::TableSplit { table, .. }
        | EditCmd::TableMoveLine { table, .. }
        | EditCmd::TablePad { table, .. }
        | EditCmd::TableRowHeight { table, .. }
        | EditCmd::TableEqualize { table, .. }
        | EditCmd::TableSet { table, .. }
        | EditCmd::TableCaption { table, .. }
        | EditCmd::TablePaste { table, .. } => of_table(table),
        _ => start_pos(cmd),
    }
}

/// 표의 칸(표 안의 표까지)에 바로 든 문단인가.
fn in_table(core: &DocumentCore, at: &TextPos) -> bool {
    !at.cell.is_empty() && cell_paragraph(core, at).is_ok()
}

/// 구역을 다시 조판하지 않는 것이 분명한 명령인가: 표 칸의 글을 치거나, 개체도 표시도 없는 칸 문단을 지우고 나누고 합치는 것. 그
/// 밖의 명령은 표시를 잃는다고 본다(잃지 않았으면 헛되이 맞춰 볼 뿐이다).
fn keeps_marks(core: &DocumentCore, cmd: &EditCmd) -> bool {
    let plain = |from: &TextPos, to: u32| {
        let Some(at) = from.cell.last().map(|s| s.para as usize) else { return false };
        let paras = cell_paragraphs(core, from).ok().and_then(|list| list.get(at..=to as usize));
        paras.is_some_and(|list| list.iter().all(|p| p.controls.is_empty()))
    };
    let last = |p: &TextPos| p.cell.last().map_or(0, |s| s.para);
    match cmd {
        EditCmd::InsertText { at, .. } | EditCmd::InsertTextAfter { at, .. } => in_table(core, at),
        EditCmd::SplitParagraph { at } => plain(at, last(at)),
        EditCmd::JoinWithPrevious { at } => last(at).checked_sub(1).is_some_and(|prev| {
            let mut from = at.clone();
            from.cell.iter_mut().last().into_iter().for_each(|s| s.para = prev);
            plain(&from, prev + 1)
        }),
        EditCmd::DeleteRange { from, to } => plain(from, last(to)),
        EditCmd::ReplaceRange { start, end, .. } => plain(start, last(end)),
        _ => false,
    }
}

/// 배치를 끝낸다([`Watch::end`]). 배치 가운데서 쪽을 나눌 때도 이것을 부른다: rhwp가 견주는 앞서 잰 값은 쪽을 나눌 때마다 새것이 된다.
pub(crate) fn finish(core: &mut DocumentCore, journal: &mut EditJournal) -> Result<(), EngineError> {
    let mut watch = std::mem::take(&mut journal.watch);
    // 용지를 바꿔 다시 접은 구역은 `page_fit`이 저장본과 맞춘다. 원본 바이트가 남은 구역은 고친 것이 없다(할 일 없던 명령). 다시 짜면
    // 바이트만 잃어 rhwp가 본문의 자리를 다른 규칙으로 놓는다(`DocEngine::begin_batch`).
    let edited = |s: u32| core.document().sections.get(s as usize).is_some_and(|sec| sec.raw_stream.is_none());
    watch.rows.retain(|r| edited(r.row.section));
    let (refolded, rows) = std::mem::take(&mut watch.rows).into_iter().partition(|r| journal.refolded(r.row.section));
    watch.rows = rows;
    let refolded = follow_refolded(core, refolded);
    let bands = std::mem::take(&mut watch.bands);
    for band in bands.iter().filter(|b| !journal.refolded(b.section())) {
        match band.settle(core, watch.flow.iter().any(|f| f.section() == band.section())) {
            Ok(changed) => watch.lost |= changed,
            // 글은 이미 들어갔다. 줄만 rhwp가 잰 대로 남는다.
            Err(e) => eprintln!("빛글: 그림 옆 줄 맞추기 실패: {}", e.detail),
        }
    }
    for tall in std::mem::take(&mut watch.tall).iter().filter(|t| !journal.refolded(t.section())) {
        match tall.fit(core) {
            Ok(changed) => watch.lost |= changed,
            Err(e) => eprintln!("빛글: 표가 놓인 줄 맞추기 실패: {}", e.detail),
        }
    }
    for marks in std::mem::take(&mut watch.marks).iter().filter(|m| !journal.hwpx && !journal.signed.contains(&m.section()) && !journal.refolded(m.section())) {
        match marks.settle(core) {
            Ok(changed) => watch.lost |= changed,
            Err(e) => eprintln!("빛글: 옆 줄의 표지 떼기 실패: {}", e.detail),
        }
    }
    let pages = std::mem::take(&mut watch.pages);
    let mut done = watch.close(core, &mut Ledger(Some(journal)));
    match refolded {
        Ok(rows) => watch.rows.extend(rows),
        Err(e) => done = done.and(Err(e)),
    }
    let own = std::mem::take(&mut watch.own);
    if done.is_ok() {
        done = keep_beside(core, journal, &bands, &own.paras);
    }
    if done.is_ok() {
        done = keep_own(core, journal, &own.paras, own.objects).and_then(|()| like_saved::unmark_cells(core, journal, &own.tables));
    }
    if done.is_ok() {
        done = pages.settle(core, journal);
    }
    let near: Vec<u32> = bands.iter().map(Watched::section).collect();
    let crossed = std::mem::take(&mut watch.crossed);
    let starts = Starts::default();
    // 넘어간 줄을 다시 접으면 뒤 쪽이 달라지고, 쪽을 다시 정하면 넘어간 줄이 달라질 수 있다.
    for round in 0..4 {
        let turned = done.is_ok() && spill::settle(core, journal, &bands, &crossed, &starts).unwrap_or_else(|e| {
            eprintln!("빛글: 쪽을 넘은 줄 다시 접기 실패: {}", e.detail);
            false
        });
        if round > 0 && !turned {
            break;
        }
        if done.is_ok() && own.objects {
            starts.forget();
            done = like_saved::count_as_saved(core, journal, &own.paras, &near);
        }
        if done.is_ok() {
            done = flow::settle(core, journal, &watch.flow, &starts);
        }
    }
    watch.flow.clear();
    journal.watch = watch;
    done
}

/// 다시 접은 구역의 표들(`rows`)이 놓인 줄과 뒤 문단을 다시 열 때 잴 줄에 맞춘다. 배치 안에서 부른다. 돌려주는 것은 맞춘 뒤의 것이다.
///
/// 다시 접은 줄은 모두 rhwp가 잰 것이라 rhwp는 옮기지 않는다. hwpx에는 그 줄이 적히지 않아 다시 열 때 자란 표에 맞춰 놓인다. 그 밖의 문서는
/// `page_fit`이 줄을 비우므로 옮길 것이 없다. 높이는 `page_fit`이 이미 저장이 적을 것으로 옮겨 두었다.
fn follow_refolded(core: &mut DocumentCore, rows: Vec<Seen>) -> Result<Vec<Seen>, EngineError> {
    let mut moved: Vec<u32> = rows.iter().filter(|r| r.row.reopen(core).unwrap_or_else(|| r.row.follow(core))).map(|r| r.row.section).collect();
    moved.dedup();
    moved.iter().try_for_each(|s| core.refresh_section_native(*s as usize).map(drop).map_err(rhwp_err("표를 따라 줄 옮기기")))?;
    Ok(rows.into_iter().filter_map(|r| Seen::of(core, r.row.now(core)?, r.held)).collect())
}

/// 글자처럼 놓인 표를 품은 최상위 문단 하나의 줄 배치와 표마다의 높이.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct HostRow {
    section: u32,
    para: u32,
    /// 문단의 개체 수.
    controls: usize,
    frame: Frame,
    /// 줄이 맞춰져 있는 높이.
    tables: Vec<Height>,
    settled: Settled,
}

/// 표의 높이를 누가 정하는가.
#[derive(Debug, Clone, PartialEq)]
enum Settled {
    /// 고칠 때마다 여기서 정한다.
    Here,
    /// 다시 접은 구역이라 배치를 끝낼 때마다 `page_fit`이 저장이 적을 높이를 옮겨 두고, 배치를 시작할 때 도로 놓는다. 옮기지 않은 표와 칸의
    /// 높이(옮긴 것이 있을 때만).
    OnSaving(Option<Vec<u32>>),
}

/// 문단의 `control`번 표에 적힌 높이. hwp는 개체 머리(`raw`)에도 같은 값이 있다.
#[derive(Debug, Clone, PartialEq)]
struct Height {
    control: usize,
    height: u32,
    raw: Vec<u8>,
}

pub(super) fn inline(c: &Control) -> Option<&Table> {
    match c {
        Control::Table(t) if t.common.treat_as_char => Some(t),
        _ => None,
    }
}

impl Height {
    /// 표의 높이는 바뀌었는데 옛 높이로 남은 줄: (줄, 그 줄의 높이). 표가 그 줄을 다 차지할 때만(rhwp `move_host_row`와 같다).
    fn line_left_behind(&self, p: &Paragraph, unsaved: bool) -> Option<(usize, i32)> {
        p.controls.get(self.control).and_then(inline).filter(|t| t.common.height != self.height)?;
        line_held(p, self.control, i64::from(self.height), unsaved)
    }
}

/// 저장본에 줄 배치가 적히지 않는 문단인가: 줄이 없거나, hwpx에서 rhwp가 줄을 모두 재었다.
fn unsaved(doc: &Document, p: &Paragraph) -> bool {
    p.line_segs.is_empty() || doc.provenance.format == SourceFormat::Hwpx && p.line_segs.iter().all(|l| l.tag & MADE != 0)
}

/// 위아래 바깥 여백까지 `high` 높이인 `control`번 표가 줄을 다 차지하고 있으면 (줄, 그 줄의 높이). 표의 높이가 바뀌면 그 줄도 따라 바뀔 수
/// 있다. 캡션이 달린 표와, rhwp가 잰 줄이 저장본에 적히는 문단(`unsaved`가 아닌)은 따라가지 않는다.
fn line_held(p: &Paragraph, control: usize, high: i64, unsaved: bool) -> Option<(usize, i32)> {
    let t = p.controls.get(control).and_then(inline).filter(|t| t.caption.is_none())?;
    let band = i32::try_from(high + around(t)).ok().filter(|b| *b > 0)?;
    let row = line_of(p, control)?;
    p.line_segs.get(row).filter(|l| (unsaved || l.tag & MADE == 0) && l.text_height == band)?;
    Some((row, band))
}

/// `control`번 표가 `from`에서 `to`로 자랄 때 그 표가 놓인 줄이 자랄 만큼. 더 높은 것이 있는 줄 안에서 자라면 0이고, 줄이 따라올 수 없으면
/// `None`이다. 저장본에 줄이 적히지 않는 문단은 다시 열 때 자란 표에 맞춰 잰다.
fn line_growth(doc: &Document, p: &Paragraph, control: usize, from: i64, to: i64) -> Option<i64> {
    let t = p.controls.get(control).and_then(inline).filter(|t| t.caption.is_none())?;
    let unsaved = unsaved(doc, p);
    if unsaved || line_held(p, control, from, unsaved).is_some() {
        return Some(to - from);
    }
    let line = p.line_segs.get(line_of(p, control)?)?;
    (to + around(t) <= i64::from(line.text_height)).then_some(0)
}

/// 표의 위아래 바깥 여백.
pub(super) fn around(t: &Table) -> i64 {
    i64::from(t.outer_margin_top) + i64::from(t.outer_margin_bottom)
}

/// `control`번 개체가 놓인 줄: 줄이 시작하는 자리가 개체의 자리를 넘지 않는 마지막 줄(rhwp `control_line_seg_index`와 같다).
pub(super) fn line_of(p: &Paragraph, control: usize) -> Option<usize> {
    /// 개체 하나가 문단 글줄에서 차지하는 칸.
    const SLOT: usize = 8;
    let at = p.control_text_positions();
    let slot = match (*at.get(control)?, p.char_offsets.is_empty()) {
        (_, true) => control * SLOT,
        (k, false) => {
            // 같은 글자 앞의 개체들은 앞 글자 바로 뒤에 차례로 있다.
            let before = at[..control].iter().filter(|x| **x == k).count() * SLOT;
            let last = k.checked_sub(1).and_then(|i| Some((*p.char_offsets.get(i)? as usize, p.text.chars().nth(i)?)));
            last.map_or(0, |(from, c)| from + width(c) as usize) + before
        }
    };
    (0..p.line_segs.len()).rev().find(|i| p.line_seg_text_start(*i) as usize <= slot)
}

/// 글자처럼 놓인 표들의 높이가 같은가.
pub(super) fn same_heights(a: &Paragraph, b: &Paragraph) -> bool {
    let of = |p: &Paragraph| p.controls.iter().map(|c| inline(c).map(|t| t.common.height)).collect::<Vec<_>>();
    of(a) == of(b)
}

fn heights(p: &Paragraph) -> Vec<Height> {
    let of = |(control, c)| inline(c).map(|t| Height { control, height: t.common.height, raw: t.raw_ctrl_data.clone() });
    p.controls.iter().enumerate().filter_map(of).collect()
}

impl HostRow {
    /// `pos`가 표의 칸이고 그 최상위 문단에 글자처럼 놓인 표가 있을 때만.
    pub(crate) fn of(core: &DocumentCore, pos: &TextPos) -> Option<HostRow> {
        let step = pos.cell.first()?;
        let p = core.document().sections.get(pos.section as usize)?.paragraphs.get(pos.para as usize)?;
        inline(p.controls.get(step.control as usize)?)?;
        Some(HostRow::seen(pos.section, pos.para, p))
    }

    fn seen(section: u32, para: u32, p: &Paragraph) -> HostRow {
        HostRow { section, para, controls: p.controls.len(), frame: Frame::of(p), tables: heights(p), settled: Settled::Here }
    }

    /// 배치를 시작하기 전에 본다. 다시 접은 구역에서는 그때의 높이에 줄이 맞아 있다.
    pub(crate) fn before_batch(core: &DocumentCore, journal: &EditJournal, adopted: &[Adopted], pos: &TextPos) -> Option<HostRow> {
        let row = HostRow::of(core, pos)?;
        let settled = match journal.refolded(row.section) {
            true => Settled::OnSaving(adopted.iter().find(|(s, p, _)| (*s, *p) == (row.section, row.para)).map(|a| a.2.clone())),
            false => Settled::Here,
        };
        Some(HostRow { settled, ..row })
    }

    /// 배치 안에서 `pos`의 표를 본다. 다시 접은 구역이면 줄이 맞춰져 있는 높이는 배치를 시작하기 전에 본 `stood`의 것이다.
    pub(crate) fn in_batch(core: &DocumentCore, stood: Option<&HostRow>, pos: &TextPos) -> Option<HostRow> {
        let row = HostRow::of(core, pos)?;
        let stood = stood.filter(|s| s.holds(pos) && s.controls == row.controls && s.settled != Settled::Here);
        Some(stood.map(|s| HostRow { tables: s.tables.clone(), settled: s.settled.clone(), ..row.clone() }).unwrap_or(row))
    }

    fn live<'a>(&self, core: &'a DocumentCore) -> Option<&'a Paragraph> {
        core.document().sections.get(self.section as usize)?.paragraphs.get(self.para as usize)
    }

    /// `control`번 표에 적힌 높이.
    fn height(&self, control: usize) -> Option<u32> {
        self.tables.iter().find(|h| h.control == control).map(|h| h.height)
    }

    /// 같은 문단의 지금 값.
    fn now(&self, core: &DocumentCore) -> Option<HostRow> {
        self.live(core).map(|p| HostRow { settled: self.settled.clone(), ..HostRow::seen(self.section, self.para, p) })
    }

    /// 본문의 표 `table`이 글자처럼 놓였을 때.
    pub(super) fn of_table(core: &DocumentCore, table: &TableRef) -> Option<HostRow> {
        let step = CellStep { control: table.control, cell: 0, para: 0 };
        let at = TextPos { section: table.section, para: table.para, offset: 0, cell: vec![step] };
        HostRow::of(core, &at).filter(|_| table.cell.is_empty())
    }

    /// 표 명령 하나를 한 바로 뒤에: rhwp는 줄 높이나 안 여백을 고치면 표가 놓인 문단의 줄을 버린다. 문단의 글은 그대로이므로 줄을 도로
    /// 놓는다. 높이는 배치 끝에서 맞춘다.
    pub(super) fn relay(&self, core: &mut DocumentCore) {
        let sec = core.document_mut().sections.get_mut(self.section as usize);
        let Some(live) = sec.and_then(|s| s.paragraphs.get_mut(self.para as usize)) else { return };
        if live.line_segs.is_empty() && live.controls.len() == self.controls {
            self.frame.put(live);
        }
    }

    /// 저장본에 줄이 적히지 않는 문단의 줄을 다시 열 때 잴 높이로 두고 뒤 문단을 민다. 표에 적힌 높이를 따라가는 것([`HostRow::follow`])으로는
    /// 모자란다: 적힌 높이에 눌러 그리는 표의 줄도 다시 열 때는 누르지 않은 높이로 잰다. 옮긴 것이 있으면 참, 잴 수 없으면 `None`.
    fn reopen(&self, core: &mut DocumentCore) -> Option<bool> {
        let live = self.live(core).filter(|p| p.controls.len() == self.controls && unsaved(core.document(), p))?;
        let fresh = lines_on_open(core, self.section as usize, live)?;
        let size = |l: &LineSeg| (l.line_height, l.text_height, l.baseline_distance, l.line_spacing);
        if live.line_segs.iter().map(size).eq(fresh.iter().map(size)) {
            return Some(false);
        }
        let (live, rest) = core.document_mut().sections.get_mut(self.section as usize)?.paragraphs.get_mut(self.para as usize..)?.split_first_mut()?;
        let was = seg_end(live);
        let mut by = 0;
        for (k, (l, new)) in live.line_segs.iter_mut().zip(&fresh).enumerate() {
            l.vertical_pos += by;
            if let Some(y) = live.source_line_seg_vertical_pos.as_mut().and_then(|v| v.get_mut(k)) {
                *y += by;
            }
            by += new.line_height + new.line_spacing - l.line_height - l.line_spacing;
            (l.line_height, l.text_height, l.baseline_distance, l.line_spacing) = size(new);
        }
        let n = shift_following(rest, was, seg_end(live));
        rest[..n].iter_mut().for_each(|p| p.stored_flow_shifted = true);
        Some(true)
    }

    /// 표의 높이만 바뀌고 표가 놓인 줄은 그대로면 줄과 뒤 문단을 그 높이에 맞춘다. 칸에 그림을 넣거나 그림의 크기를 바꿀 때가 그렇다.
    /// 줄이 표의 높이와 어긋나 있으면 `tac_host_rows`는 그 표를 맞추지 않는다. 받을 때부터 어긋난 줄은 건드리지 않는다. 한 줄에 여럿이
    /// 놓였으면 가장 높은 것에 맞춘다. 옮긴 것이 있으면 참.
    fn follow(&self, core: &mut DocumentCore) -> bool {
        // 문단에 개체가 끼거나 빠졌으면 번호로 표를 짝지을 수 없다.
        let same = |p: &Paragraph| p.controls.len() == self.controls;
        let tallest = |p: &Paragraph, row: usize| {
            let high = |c: &Control| match (inline(c), common(c)?) {
                (Some(t), c) => Some(i64::from(c.height) + around(t)),
                (None, c) => c.treat_as_char.then(|| i64::from(c.height) + i64::from(c.margin.top) + i64::from(c.margin.bottom)),
            };
            let on_row = p.controls.iter().enumerate().filter(|(k, _)| line_of(p, *k) == Some(row));
            i32::try_from(on_row.filter_map(|(_, c)| high(c)).max().unwrap_or(0)).unwrap_or(i32::MAX)
        };
        let unsaved = self.live(core).is_some_and(|p| unsaved(core.document(), p));
        let moved = |p: &Paragraph| {
            let left: BTreeMap<usize, i32> = self.tables.iter().filter(|_| same(p)).filter_map(|h| h.line_left_behind(p, unsaved)).collect();
            left.into_iter().map(|(row, band)| (row, band, tallest(p, row) - band)).filter(|m| m.2 != 0).collect::<Vec<_>>()
        };
        if self.live(core).is_none_or(|p| moved(p).is_empty()) {
            return false;
        }
        let sec = core.document_mut().sections.get_mut(self.section as usize);
        let paras = sec.and_then(|s| s.paragraphs.get_mut(self.para as usize..));
        let Some((live, rest)) = paras.and_then(<[_]>::split_first_mut) else { return false };
        let was = seg_end(live);
        for (row, band, delta) in moved(live) {
            let base = i64::from(live.line_segs[row].baseline_distance) * i64::from(band + delta) + i64::from(band) / 2;
            live.line_segs[row].baseline_distance = (base / i64::from(band)) as i32;
            live.line_segs[row].text_height += delta;
            // 한/글은 문단의 모든 줄에 가장 높은 줄의 높이를 적는다.
            live.line_segs.iter_mut().filter(|l| l.line_height == band).for_each(|l| l.line_height += delta);
            let stored = live.source_line_seg_vertical_pos.iter_mut().flat_map(|v| v.iter_mut().skip(row + 1));
            live.line_segs.iter_mut().skip(row + 1).map(|l| &mut l.vertical_pos).chain(stored).for_each(|y| *y += delta);
        }
        let n = shift_following(rest, was, seg_end(live));
        rest[..n].iter_mut().for_each(|p| p.stored_flow_shifted = true);
        true
    }

    /// 이 문단을 "고친 문단"으로 다시 표시한다. rhwp에서 지워진 표시를 되살리는 공개된 길은 문단을 끼우거나 뺄 때뿐이라 바로 뒤에 빈
    /// 문단을 끼웠다 뺀다. 그동안 줄을 다시 재므로 문서의 문단들은 빼 두고, 이 문단의 사본과 빈 문단들로 한다.
    fn mark(&self, core: &mut DocumentCore) -> Result<(), EngineError> {
        let (s, p) = (self.section as usize, self.para as usize);
        let sec = core.document_mut().sections.get_mut(s).ok_or_else(EngineError::bad_position)?;
        let host = sec.paragraphs.get(p).cloned().ok_or_else(EngineError::bad_position)?;
        let mut stand: Vec<Paragraph> = (0..sec.paragraphs.len()).map(|_| Paragraph::new_empty()).collect();
        stand[p] = host;
        let real = std::mem::replace(&mut sec.paragraphs, stand);
        let done = core.insert_paragraph_native(s, p + 1).and_then(|_| core.delete_paragraph_native(s, p + 1));
        core.document_mut().sections[s].paragraphs = real;
        done.map(drop).map_err(rhwp_err("고친 문단 표시"))
    }

    pub(crate) fn holds(&self, pos: &TextPos) -> bool {
        (self.section, self.para) == (pos.section, pos.para)
    }

    /// 높이가 달라져 있으면 적어 둔 높이와 줄을 놓고, 그만큼 뒤 문단을 되민다. 다시 재지 않는다.
    pub(crate) fn put(&self, core: &mut DocumentCore) -> Result<(), EngineError> {
        let (s, p) = (self.section as usize, self.para as usize);
        let live = core.document().sections.get(s).and_then(|sec| sec.paragraphs.get(p)).ok_or_else(EngineError::bad_position)?;
        // 다시 접은 구역에서는 높이가 배치를 시작할 때 이미 제자리로 갔어도 줄은 자란 표에 맞아 있다.
        if heights(live) == self.tables && (self.settled == Settled::Here || self.frame.same(live)) {
            return Ok(());
        }
        let sec = core.document_mut().sections.get_mut(s).ok_or_else(EngineError::bad_position)?;
        let Some((live, rest)) = sec.paragraphs.get_mut(p..).and_then(<[_]>::split_first_mut) else {
            return Err(EngineError::bad_position());
        };
        for saved in &self.tables {
            let Some(Control::Table(t)) = live.controls.get_mut(saved.control) else {
                return Err(EngineError::edit_failed("되돌리기: 표가 제자리에 없음"));
            };
            t.common.height = saved.height;
            t.raw_ctrl_data.clone_from(&saved.raw);
        }
        if let Settled::OnSaving(Some(high)) = &self.settled {
            put_heights(live, high);
        }
        let was = seg_end(live);
        self.frame.put(live);
        shift_following(rest, was, seg_end(live));
        core.refresh_section_native(s).map_err(rhwp_err("되돌리기: 구역 다시 맞추기"))
    }
}
