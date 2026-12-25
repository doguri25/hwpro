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
use rhwp::model::document::Section;
use rhwp::model::paragraph::{ColumnBreakType, Paragraph};
use rhwp::model::table::{Cell, Table};
use rhwp::renderer::render_tree::{RenderNode, RenderNodeType};
use rhwp::DocumentCore;

use super::band::{body_rows, stand_in, Beside, Kept, Watched};
use super::cell::{cell_paragraph, cell_paragraphs};
use super::edit::{rhwp_err, start_pos};
use super::error::EngineError;
use super::format::{seg_end, shift_following, Frame};
use super::journal::{EditJournal, JournalSnapshot, Origin};
use super::note_make;
use super::page_fit::MADE;
use super::swap::width;
use super::table::height::set_total;
use crate::protocol::{CellStep, EditCmd, PicRef, TableRef, TextPos, HU_PER_PX};

/// 요청 하나를 하기 전의 상태.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Before {
    map: JournalSnapshot,
    rows: Vec<HostRow>,
    /// 둘러싸기 그림이나 도형 옆 문단들의 줄(`band.rs`).
    bands: Vec<Beside>,
}

impl Before {
    pub(crate) fn of<'a>(core: &DocumentCore, map: JournalSnapshot, cmds: impl IntoIterator<Item = &'a EditCmd> + Clone) -> Before {
        let bands = Beside::of(core, cmds.clone());
        let mut rows: Vec<HostRow> = Vec::new();
        for pos in cmds.into_iter().map(host_pos) {
            if !rows.iter().rev().any(|r| r.holds(&pos)) {
                rows.extend(HostRow::of(core, &pos));
            }
        }
        Before { map, rows, bands }
    }

    /// `cmds`를 하는(또는 다시 하는) 배치가 지켜볼 것. 칸에 달린 각주나 칸 안 글상자의 글은 표의 높이와 상관없다.
    pub(crate) fn watch<'a>(&self, core: &DocumentCore, cmds: impl IntoIterator<Item = &'a EditCmd>) -> Watch {
        let bands = self.bands.iter().filter_map(|b| b.watch(core)).collect();
        if self.rows.is_empty() {
            return Watch { bands, ..Watch::default() };
        }
        let reaches = |c: &&EditCmd| note_make::is_note_cmd(c) || in_table(core, &host_pos(c));
        let mut cells: Vec<TextPos> = cmds.into_iter().filter(reaches).map(host_pos).collect();
        cells.dedup_by_key(|at| (at.section, at.para));
        let rows = self.rows.iter().filter(|r| cells.iter().any(|at| r.holds(at)));
        Watch { rows: rows.filter_map(|r| Seen::of(core, r.clone())).collect(), lost: false, bands }
    }

    /// 역연산을 모두 한 뒤에 부른다. 적어 둔 값을 그대로 놓으므로 배치 끝에서 맞출 것이 없다.
    pub(crate) fn restore(&self, core: &mut DocumentCore, journal: &mut EditJournal) {
        journal.watch = Watch::default();
        journal.restore(&self.map);
        for row in &self.rows {
            if let Err(e) = row.put(core) {
                eprintln!("빛글: 표 높이 되돌리기 실패: {}", e.detail);
            }
        }
        for band in &self.bands {
            if let Err(e) = band.put(core) {
                eprintln!("빛글: 그림 옆 줄 되돌리기 실패: {}", e.detail);
            }
        }
    }
}

impl From<JournalSnapshot> for Before {
    fn from(map: JournalSnapshot) -> Before {
        Before { map, rows: Vec::new(), bands: Vec::new() }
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
}

impl Watch {
    /// `at`에 글을 넣거나 거기서 빼는 배치(조합)가 지켜볼 것.
    pub(crate) fn at(core: &DocumentCore, at: &TextPos, beside: Option<&Beside>) -> Watch {
        let row = HostRow::of(core, at).filter(|_| in_table(core, at));
        let bands = beside.and_then(|b| b.watch(core)).into_iter().collect();
        Watch { rows: row.and_then(|r| Seen::of(core, r)).into_iter().collect(), lost: false, bands }
    }

    /// 명령을 하기 전에 부른다.
    pub(crate) fn see(&mut self, core: &DocumentCore, cmd: &EditCmd) {
        self.lost |= !self.rows.is_empty() && !keeps_marks(core, cmd);
    }

    pub(crate) fn lose(&mut self) {
        self.lost = true;
    }

    /// 배치를 끝낸다(rhwp가 쪽을 다시 나눈다). 지켜보던 표가 표시를 잃었을 수 있으면 되살려 표가 놓인 줄을 맞추게 하고, 되살린 문단만
    /// 다시 재었으므로 구역을 온전히 한 번 더 조판한다.
    pub(super) fn end(&mut self, core: &mut DocumentCore) -> Result<(), EngineError> {
        self.close(core, &|_, _, _| false)
    }

    /// [`Watch::end`]에, 저장이 적힌 높이를 지키는 표(문단, 개체 번호, 표)를 가려 준다.
    fn close(&mut self, core: &mut DocumentCore, kept: &KeepsHeight<'_>) -> Result<(), EngineError> {
        let end = |core: &mut DocumentCore| core.end_batch_native().map(drop).map_err(rhwp_err("배치 끝"));
        // 구역마다 늘인 만큼.
        let mut grown = BTreeMap::new();
        for seen in &self.rows {
            self.lost |= seen.release(core, kept, grown.entry(seen.row.section).or_default());
        }
        if !std::mem::take(&mut self.lost) || self.rows.is_empty() {
            return end(core);
        }
        for Seen { row, .. } in &self.rows {
            row.follow(core);
            row.mark(core)?;
        }
        end(core)?;
        core.begin_batch_native().map_err(rhwp_err("배치 다시 시작"))?;
        let mut sections: Vec<u32> = self.rows.iter().map(|r| r.row.section).collect();
        sections.dedup();
        let again = sections.iter().try_for_each(|s| core.refresh_section_native(*s as usize).map_err(rhwp_err("구역 다시 맞추기")));
        self.rows = self.rows.iter().filter_map(|r| Seen::of(core, r.row.now(core)?)).collect();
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

/// 저장이 적힌 높이를 지키는 표인가(표가 놓인 줄, 개체 번호, 지금의 표).
type KeepsHeight<'a> = dyn Fn(&HostRow, usize, &Table) -> bool + 'a;

/// 지켜보는 줄과, 지켜보기 시작할 때의 그 문단.
#[derive(Debug, Clone, PartialEq)]
struct Seen {
    row: HostRow,
    was: Kept,
}

impl Seen {
    fn of(core: &DocumentCore, row: HostRow) -> Option<Seen> {
        let was = Kept(vec![row.live(core)?.clone()]);
        Some(Seen { row, was })
    }

    /// 칸의 글이 자랐는데 rhwp가 적힌 높이에 눌러 담을 표에 자란 높이를 적는다. 적은 표가 있으면 `true`다.
    ///
    /// rhwp는 글자처럼 놓인 표의 줄이 적힌 높이를 1.5배까지 넘으면 다른 줄의 빈 자리를 빼앗아 적힌 높이에 맞춘다(한/글이 일부러 눌러 둔
    /// 표를 위한 규칙이다). 고치는 동안에는 그러지 않는데, 우리는 다시 연 저장본과 같게 놓으려고 고친 문서라는 표시를 떼어 둔다
    /// (`DocEngine::begin_batch`). 높이를 적지 않으면 그 줄이 자란 만큼 다른 줄이 줄고 표는 그대로다.
    ///
    /// 다시 연 저장본이 화면과 달라질 두 때는 두고 본다: 저장이 적힌 높이를 지키는 표(`KeptHeights`)와, 자라면 받은 쪽의 끝을 넘기는 표
    /// ([`room`]). `grown`은 이 구역에서 이미 늘인 만큼이다.
    fn release(&self, core: &mut DocumentCore, kept: &KeepsHeight<'_>, grown: &mut i64) -> bool {
        let (s, p) = (self.row.section as usize, self.row.para as usize);
        let was = &self.was.0[0];
        let Some(live) = self.row.live(core).filter(|p| p.controls.len() == self.row.controls) else { return false };
        // 표 높이를 고쳐 적는 명령은 스스로 맞춘다.
        let pair = |h: &Height| Some((inline(live.controls.get(h.control)?)?, inline(was.controls.get(h.control)?)?));
        let swelled = |h: &&Height| pair(h).is_some_and(|(now, was)| now.common.height == h.height && swells(now, was) && !kept(&self.row, h.control, now));
        let swollen: Vec<&Height> = self.row.tables.iter().filter(swelled).collect();
        if swollen.is_empty() {
            return false;
        }
        let (Some(before), Some(after)) = (unpressed(core, s, was), unpressed(core, s, live)) else { return false };
        let tall = |h: &Height| {
            let high = i64::from(h.height);
            let (old, new) = (*before.get(&h.control)?, *after.get(&h.control)?);
            // 1.5배를 넘으면 rhwp도 자란 대로 놓는다. 받을 때부터 눌려 있던 표는 자란 만큼만 더한다.
            let to = high + new - old.max(high);
            (to > high + ROUNDING && new * 2 <= high * 3).then_some((h.control, to))
        };
        let tall: Vec<(usize, i64)> = swollen.iter().filter_map(|h| tall(h)).collect();
        let more = *grown + swollen.iter().zip(&tall).map(|(h, (_, to))| to - i64::from(h.height)).sum::<i64>();
        if room(core, s, p).is_some_and(|left| more > left) {
            return false;
        }
        *grown = more;
        let Some(live) = core.document_mut().sections.get_mut(s).and_then(|sec| sec.paragraphs.get_mut(p)) else { return false };
        for (control, to) in &tall {
            if let Some(Control::Table(t)) = live.controls.get_mut(*control) {
                set_total(t, *to);
            }
        }
        !tall.is_empty()
    }
}

/// rhwp가 같다고 보는 두 높이의 차이(HWPUNIT).
const ROUNDING: i64 = 10;

/// `p`번 문단이 자라도 되는 만큼(HWPUNIT). 뒤에 받은 쪽 경계가 없으면 `None`이다.
///
/// 받은 문서는 쪽 첫 문단의 세로 자리가 쪽 맨 위로 되감겨 있다. 앞 쪽의 문단이 그 쪽으로 밀려나면 화면은 둘을 잇지만, 저장본은 밀려난
/// 문단과 되감긴 문단에서 쪽을 두 번 나눈다(rhwp `write_page_starts`).
fn room(core: &DocumentCore, s: usize, p: usize) -> Option<i64> {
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
            return left;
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

/// 글이 자라 칸에 적힌 높이를 넘긴 칸이 있는가.
fn swells(now: &Table, was: &Table) -> bool {
    let text = |t: &Table, c: &Cell| {
        let end = c.paragraphs.iter().flat_map(|p| &p.line_segs).map(|l| i64::from(l.vertical_pos) + i64::from(l.line_height)).max();
        end.unwrap_or(0) + i64::from(c.effective_vertical_padding_hu(&t.padding))
    };
    now.cells.len() == was.cells.len()
        && now.cells.iter().zip(&was.cells).any(|(n, w)| {
            let high = text(now, n);
            high > i64::from(n.height) && high > text(was, w)
        })
}

/// 문단에 글자처럼 놓인 표마다 눌러 담지 않은 높이. 그 문단만 든 작은 문서에서 잰다.
fn unpressed(core: &DocumentCore, s: usize, p: &Paragraph) -> Option<BTreeMap<usize, i64>> {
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
    // 적힌 높이가 없으면 눌러 담거나 늘여 채우지 않는다.
    p.controls.iter_mut().for_each(|c| {
        if let Control::Table(t) = c {
            t.common.height = 0;
        }
    });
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
        EditCmd::SetPicture { target, .. } | EditCmd::DeletePicture { target } => within(target),
        EditCmd::TableDelete { table } => within(table),
        EditCmd::TableInsertRow { table, .. }
        | EditCmd::TableInsertCol { table, .. }
        | EditCmd::TableDeleteRows { table, .. }
        | EditCmd::TableDeleteCols { table, .. }
        | EditCmd::TableMerge { table, .. }
        | EditCmd::TableSplit { table, .. }
        | EditCmd::TableMoveLine { table, .. }
        | EditCmd::TablePad { table, .. }
        | EditCmd::TableRowHeight { table, .. }
        | EditCmd::TableEqualize { table, .. } => of_table(table),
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
    watch.rows.retain(|r| !journal.refolded(r.row.section) && edited(r.row.section));
    for band in std::mem::take(&mut watch.bands).iter().filter(|b| !journal.refolded(b.section())) {
        match band.settle(core) {
            Ok(changed) => watch.lost |= changed,
            // 글은 이미 들어갔다. 줄만 rhwp가 잰 대로 남는다.
            Err(e) => eprintln!("빛글: 그림 옆 줄 맞추기 실패: {}", e.detail),
        }
    }
    let done = watch.close(core, &|row, control, now| match journal.origin(row.section, row.para, &[]) {
        Origin::Orig { para, .. } => journal.kept_heights.holds(row.section, para, control, now),
        _ => false,
    });
    journal.watch = watch;
    done
}

/// 글자처럼 놓인 표를 품은 최상위 문단 하나의 줄 배치와 표마다의 높이.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct HostRow {
    section: u32,
    para: u32,
    /// 문단의 개체 수.
    controls: usize,
    frame: Frame,
    tables: Vec<Height>,
}

/// 문단의 `control`번 표에 적힌 높이. hwp는 개체 머리(`raw`)에도 같은 값이 있다.
#[derive(Debug, Clone, PartialEq)]
struct Height {
    control: usize,
    height: u32,
    raw: Vec<u8>,
}

fn inline(c: &Control) -> Option<&Table> {
    match c {
        Control::Table(t) if t.common.treat_as_char => Some(t),
        _ => None,
    }
}

impl Height {
    /// 표의 높이는 바뀌었는데 옛 높이로 남은 줄: (줄, 그 줄의 높이, 바뀐 만큼). 표가 그 줄을 다 차지할 때만(rhwp `move_host_row`와 같다).
    fn line_left_behind(&self, p: &Paragraph) -> Option<(usize, i32, i32)> {
        let t = p.controls.get(self.control).and_then(inline)?;
        let delta = i32::try_from(i64::from(t.common.height) - i64::from(self.height)).ok().filter(|d| *d != 0)?;
        let band = i64::from(self.height) + i64::from(t.outer_margin_top) + i64::from(t.outer_margin_bottom);
        let band = i32::try_from(band).ok().filter(|b| *b > 0 && t.caption.is_none())?;
        let row = line_of(p, self.control)?;
        p.line_segs.get(row).filter(|l| l.tag & MADE == 0 && l.text_height == band)?;
        Some((row, band, delta))
    }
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
        HostRow { section, para, controls: p.controls.len(), frame: Frame::of(p), tables: heights(p) }
    }

    fn live<'a>(&self, core: &'a DocumentCore) -> Option<&'a Paragraph> {
        core.document().sections.get(self.section as usize)?.paragraphs.get(self.para as usize)
    }

    /// 같은 문단의 지금 값.
    fn now(&self, core: &DocumentCore) -> Option<HostRow> {
        self.live(core).map(|p| HostRow::seen(self.section, self.para, p))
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

    /// 표의 높이만 바뀌고 표가 놓인 줄은 그대로면 줄과 뒤 문단을 그 높이에 맞춘다. 칸에 그림을 넣거나 그림의 크기를 바꿀 때가 그렇다.
    /// 줄이 표의 높이와 어긋나 있으면 `tac_host_rows`는 그 표를 맞추지 않는다. 받을 때부터 어긋난 줄은 건드리지 않는다.
    fn follow(&self, core: &mut DocumentCore) {
        // 문단에 개체가 끼거나 빠졌으면 번호로 표를 짝지을 수 없다.
        let same = |p: &Paragraph| p.controls.len() == self.controls;
        let moved = |p: &Paragraph| self.tables.iter().filter(|_| same(p)).filter_map(|h| h.line_left_behind(p)).collect::<Vec<_>>();
        if self.live(core).is_none_or(|p| moved(p).is_empty()) {
            return;
        }
        let sec = core.document_mut().sections.get_mut(self.section as usize);
        let paras = sec.and_then(|s| s.paragraphs.get_mut(self.para as usize..));
        let Some((live, rest)) = paras.and_then(<[_]>::split_first_mut) else { return };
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
        if heights(live) == self.tables {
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
        let was = seg_end(live);
        self.frame.put(live);
        shift_following(rest, was, seg_end(live));
        core.refresh_section_native(s).map_err(rhwp_err("되돌리기: 구역 다시 맞추기"))
    }
}
