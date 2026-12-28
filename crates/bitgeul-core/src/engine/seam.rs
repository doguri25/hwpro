//! 글을 이어 넣을 자리가 누름틀의 안인가 밖인가.
//!
//! 고른 글 위에 치면 화면은 지우기와 넣기를 보낸다(조합은 지우기가 따로 먼저 온다). 글을 지우면 앞뒤의 틀이 그 자리로 모이므로, 넣을
//! 글이 어느 틀의 것인지는 남은 문단만 봐서 알 수 없다. 그래서 지운 글이 표지들 사이의 어디에 있었는지 적어 두고([`Seam`]), 그 자리에 이어
//! 넣는 글을 거기에 끼운다. 편집 지도(`EditJournal`)가 들고 다니며 지도의 사본에도 들어, 되돌리기와 다시 하기가 같은 쪽을 고른다.
//!
//! 번호와 틀이 한 자리에 모이면 커서가 번호의 어느 쪽인지도 보아야 한다. 적어 둔 자리가 커서와 다른 쪽이면 쓰지 않고 `gap.rs`가 고른다.
//!
//! 여러 줄 넣기도 여기서 본다([`Lines`]): 틀 안에 붙인 줄은 문단을 나누지 않고 빈칸으로 이어 틀 안에 둔다.

use std::borrow::Cow;
use std::cmp::Ordering;
use std::collections::VecDeque;

use rhwp::model::paragraph::{CharShapeRef, MarkpenMark, Paragraph};
use rhwp::DocumentCore;

use super::caret::same_container;
use super::edit::{positions_of, Applied};
use super::error::EngineError;
use super::journal::EditJournal;
use super::rich::Paste;
use super::swap::width;
use super::{gap, leaf, note_make, para_at, slot, with_leaf};
use crate::protocol::{EditCmd, TextPos};

/// 이어 넣을 자리와, 그 자리의 표지 가운데 넣을 글보다 앞에 있는 것.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Seam {
    at: TextPos,
    ahead: Ahead,
    /// 넣을 글의 첫 칸(utf16 자리).
    raw: u32,
    /// 첫 글의 글자 모양(지운 첫 글자의 것). 없으면 앞 글자를 잇는다.
    shape: Option<u32>,
    /// 글을 넣었거나 넣겠다고 알린 자리인가. 아니면 요청이 끝날 때 잊는다: 커서만 두고 옆 글자를 지운 것은 덮어쓰기가 아니다.
    used: bool,
}

/// 컨트롤마다 (시작이나 개체, 끝 표지)가 넣을 글보다 앞에 있는가. 적지 않은 것은 뒤에 있다.
#[derive(Debug, Clone, Default, PartialEq)]
pub(super) struct Ahead(pub(super) Vec<(bool, bool)>);

impl Ahead {
    fn of(p: &Paragraph, at: usize) -> Ahead {
        let spots = positions_of(p);
        let one = |c: usize| match p.field_ranges.iter().find(|r| r.control_idx == c) {
            Some(r) => (r.start_char_idx <= at, r.end_char_idx <= at),
            None => (spots[c] <= at, spots[c] <= at),
        };
        Ahead((0..spots.len()).map(one).collect())
    }

    fn get(&self, control: usize) -> (bool, bool) {
        self.0.get(control).copied().unwrap_or_default()
    }
}

/// 글 명령 `run`을 하면서 이어 넣을 자리를 적거나, 옮기거나, 잊는다. 처음 하기와 다시 하기가 모두 지난다.
pub(super) fn following(
    core: &mut DocumentCore,
    journal: &mut EditJournal,
    cmd: &EditCmd,
    run: impl FnOnce(&mut DocumentCore, &mut EditJournal) -> Result<Applied, EngineError>,
) -> Result<Applied, EngineError> {
    let cut = match cmd {
        EditCmd::DeleteRange { from, to } if from != to => {
            // 덮어쓰던 글을 Backspace로 물리는 중이면 아직 덮어쓰는 자리다.
            let used = journal.seam.as_ref().is_some_and(|s| s.used && s.at == *to);
            Seam::at_cut(core, from, to, used)
        }
        _ => None,
    };
    journal.meet_seam(core, cmd);
    let done = run(core, journal)?;
    match cut {
        // 누름틀이 닿지 않았거나 개체까지 지웠으면 적지 않는다.
        Some(cut) => {
            journal.seam = para_at(core, &cut.at).is_ok_and(|p| p.controls.len() == cut.ahead.0.len() && slot::touches(p, cut.at.offset)).then(|| Box::new(cut));
        }
        None => journal.follow_seam(cmd),
    }
    Ok(done)
}

/// 글이 드는 자리를 바꾸지 않는 명령인가. 아니면 적어 둔 자리를 믿을 수 없다(그림이나 표가 컨트롤의 차례를 민다).
pub(super) fn keeps(cmd: &EditCmd) -> bool {
    matches!(
        cmd,
        EditCmd::InsertText { .. }
            | EditCmd::InsertTextAfter { .. }
            | EditCmd::DeleteRange { .. }
            | EditCmd::ReplaceRange { .. }
            | EditCmd::SplitParagraph { .. }
            | EditCmd::JoinWithPrevious { .. }
            | EditCmd::FormatChars { .. }
            | EditCmd::FormatParas { .. }
            | EditCmd::SetBlockKind { .. }
    )
}

impl Seam {
    pub(super) fn new(at: &TextPos, ahead: Ahead, raw: u32) -> Seam {
        Seam { at: at.clone(), ahead, raw, shape: None, used: false }
    }

    /// 첫 글의 모양을 정한 자리.
    pub(super) fn looking(self, shape: Option<u32>) -> Seam {
        Seam { shape, ..self }
    }

    /// 첫 글의 모양. 정하지 않았으면 `None`이다.
    pub(super) fn look(&self) -> Option<u32> {
        self.shape
    }

    /// 이 자리가 커서와 같은 쪽인가: `after`까지의 각주는 앞에, 나머지는 뒤에 있다.
    fn beside(&self, core: &DocumentCore, after: Option<u32>) -> bool {
        note_make::notes_at(core, &self.at).into_iter().all(|n| self.ahead.get(n as usize).0 == after.is_some_and(|k| n <= k))
    }

    /// `from`부터 `to`까지 지우기 전의, 지울 첫 글자가 있는 자리. 여러 문단이면 끝 문단의 남는 것이 첫 문단에 붙는데(사이 문단은 통째로 없어진다)
    /// 그것은 모두 넣을 글보다 뒤에 있다. 문단 끝에서 시작했으면 지울 첫 글자는 줄바꿈이다: 문단 끝의 틀은 그 앞에 있으므로 새 글은 틀 밖이다.
    fn at_cut(core: &DocumentCore, from: &TextPos, to: &TextPos, used: bool) -> Option<Seam> {
        if !slot::reaches(core, from) || !same_container(from, to) {
            return None;
        }
        let p = para_at(core, from).ok()?;
        let joined = if leaf(from) == leaf(to) { None } else { Some(para_at(core, to).ok()?) };
        if p.field_ranges.is_empty() && joined.is_none_or(|p| p.field_ranges.is_empty()) {
            return None;
        }
        let a = from.offset as usize;
        let mut ahead = Ahead::of(p, a);
        ahead.0.resize(p.controls.len() + joined.map_or(0, |p| p.controls.len()), (false, false));
        let raw = p.char_offsets.get(a).copied().unwrap_or(p.char_count.saturating_sub(1));
        Some(Seam { at: from.clone(), ahead, raw, shape: p.char_shape_id_at(a).filter(|_| a < p.char_offsets.len()), used })
    }

    /// `control`의 틀이 넣을 글보다 앞에서 시작했는가.
    pub(super) fn passed(&self, control: usize) -> bool {
        self.ahead.get(control).0
    }

    /// 여기에 넣는 글이 들 누름틀(컨트롤 순번).
    pub(crate) fn home(&self, p: &Paragraph) -> Option<usize> {
        let at = self.at.offset as usize;
        slot::innermost_where(p, |r| {
            let (start, end) = self.ahead.get(r.control_idx);
            (r.start_char_idx < at || (r.start_char_idx == at && start)) && (r.end_char_idx > at || (r.end_char_idx == at && !end))
        })
    }

    /// 넣을 글의 첫 칸.
    pub(super) fn raw(&self) -> u32 {
        self.raw
    }

    /// `n`글자(`grown`칸)를 끼운 뒤의 형광펜 표지. 형광펜은 컨트롤이 아니라 칸도 차례도 없으므로 저마다의 칸으로 앞뒤를 가른다. 넣을 글과 같은 칸에
    /// 있거나 칸을 모르면 어느 쪽의 것인지 알 수 없다(`None`).
    fn pens(&self, was: &[MarkpenMark], n: usize, grown: u32) -> Option<Vec<MarkpenMark>> {
        let a = self.at.offset as usize;
        let one = |m: &MarkpenMark| {
            let after = match m.char_idx.cmp(&a) {
                Ordering::Equal => m.utf16_pos.filter(|&u| u != self.raw)? > self.raw,
                order => order.is_gt(),
            };
            let mut m = m.clone();
            if after {
                m.char_idx += n;
                m.utf16_pos = m.utf16_pos.map(|u| u + grown);
            }
            Some(m)
        };
        was.iter().map(one).collect()
    }

    /// 글을 이 자리에 끼운다. 표지와 개체가 뜻대로 놓이지 않으면 `false`다(문단은 부르는 쪽이 되살린다).
    pub(crate) fn put(&self, p: &mut Paragraph, text: &str) -> bool {
        let (a, n) = (self.at.offset as usize, text.chars().count());
        let grown: u32 = text.chars().map(width).sum();
        let was = p.clone();
        let next = was.char_offsets.get(a).copied().unwrap_or(was.char_count.saturating_sub(1));
        // 자리를 글자로만 아는 표지가 여기 있으면 그것이 어느 쪽의 것인지 모른다.
        let marked = was.orphan_field_ends.iter().any(|e| e.char_idx == a)
            || was.title_marks.iter().any(|m| m.char_idx == a)
            || was.range_tags.iter().any(|t| (self.raw..=next).contains(&t.start) || (self.raw..=next).contains(&t.end));
        let Some(pens) = self.pens(&was.markpen_marks, n, grown).filter(|_| !marked && a <= was.char_offsets.len() && self.raw <= next) else {
            return false;
        };
        // rhwp가 글과 탭, 빈칸 표기를 맞추고, 자리는 여기서 정한다.
        p.insert_text_at(a, text);
        let spot = |x: usize, ahead: bool| if x < a || (x == a && ahead) { x } else { x + n };
        for (r, old) in p.field_ranges.iter_mut().zip(&was.field_ranges) {
            let (start, end) = self.ahead.get(old.control_idx);
            (r.start_char_idx, r.end_char_idx) = (spot(old.start_char_idx, start), spot(old.end_char_idx, end));
        }
        let new = text.chars().scan(self.raw, |at, c| Some(std::mem::replace(at, *at + width(c))));
        p.char_offsets = was.char_offsets[..a].iter().copied().chain(new).chain(was.char_offsets[a..].iter().map(|o| o + grown)).collect();
        p.char_count = was.char_count + grown;
        p.char_shapes = self.shapes(&was, a, grown);
        p.markpen_marks = pens;

        let landed = positions_of(p);
        // 글이 없는 문단에서는 자리가 컨트롤의 차례다.
        let len = was.text.chars().count();
        let kept = |(c, x): (usize, usize)| landed.get(c) == Some(&spot(x.min(len), self.ahead.get(c).0));
        p.controls.len() == was.controls.len()
            && p.field_ranges.len() == was.field_ranges.len()
            && p.char_offsets.is_sorted()
            && positions_of(&was).into_iter().enumerate().all(kept)
    }

    /// 넣은 뒤의 글자 모양 구간.
    fn shapes(&self, was: &Paragraph, a: usize, grown: u32) -> Vec<CharShapeRef> {
        let old = &was.char_shapes;
        // 앞 글자가 없으면 바로 앞 표지의 모양이다.
        let front = || old.iter().rfind(|r| r.start_pos < self.raw.max(1)).or(old.first()).map(|r| r.char_shape_id);
        let mine = self.shape.or_else(|| a.checked_sub(1).map_or_else(front, |i| was.char_shape_id_at(i)));
        parted(old, self.raw, grown, mine)
    }
}

/// `raw`에 `grown`칸의 글을 `mine` 모양으로 끼운 뒤의 구간: 넣은 글은 한 모양이고 뒤에 남은 것은 제 모양을 잇는다.
fn parted(old: &[CharShapeRef], raw: u32, grown: u32, mine: Option<u32>) -> Vec<CharShapeRef> {
    let run = |start_pos, char_shape_id| CharShapeRef { start_pos, char_shape_id };
    let mut out: Vec<CharShapeRef> = old.iter().filter(|r| r.start_pos < raw).cloned().collect();
    if let Some(id) = mine.filter(|&id| out.last().is_none_or(|r| r.char_shape_id != id)) {
        out.push(run(raw, id));
    }
    let rest: Vec<CharShapeRef> = old.iter().filter(|r| r.start_pos >= raw).map(|r| run(r.start_pos + grown, r.char_shape_id)).collect();
    if rest.first().is_none_or(|r| r.start_pos > raw + grown) {
        let here = old.iter().rfind(|r| r.start_pos <= raw).or(old.first()).map(|r| r.char_shape_id);
        if let Some(id) = here.filter(|&id| Some(id) != out.last().map(|r| r.char_shape_id)) {
            out.push(run(raw + grown, id));
        }
    }
    out.extend(rest);
    out
}

/// 글자 `[a, a + n)`를 rhwp로 누름틀에 넣은 문단 `p`에서, rhwp가 두고 간 글자 모양 구간을 바로잡는다(`was`는 넣기 전). 바로잡았으면 `true`다.
/// 넣은 글은 `mine` 모양이고, 없으면 rhwp가 준 모양이다.
///
/// rhwp는 글을 다음 글자 바로 앞에 넣었다가 틀 안으로 당기면서 글자를 덮는 구간만 함께 옮긴다. 친 글과 다음 글자 사이의 표지들(그 틀의 끝 표지,
/// 맞붙은 다음 틀의 시작 표지)에서 시작하는 구간은 옛 자리에 남는다. 그래서 뒤 표지의 모양이 글에 묻고, 문단의 첫 글자 앞이면 구간의 차례가
/// 뒤바뀐다(`0, 8, 16, 8`). 뒤바뀐 구간은 읽는 쪽마다 다르게 읽어 저장 검증이 거절한다.
///
/// 글이 문단의 마지막 글자 바로 뒤에 들면 거꾸로다. 문단 끝의 빈 틀에 넣은 글은 시작 표지 앞에 들었다가 틀 안으로 밀리는데, 뒤 표지의 구간도 그
/// 여덟 칸을 함께 밀린다. 여기서 세운 구간은 넣은 글을 지우는 것으로는 돌아오지 않으므로 넣기 전의 것을 적어 둔다(`look::look_to_type`).
pub(super) fn settle_shapes(was: &Paragraph, p: &mut Paragraph, (a, n): (usize, usize), mine: Option<u32>) -> bool {
    let grown: u32 = p.text.chars().skip(a).take(n).map(width).sum();
    let ends = || was.char_offsets.get(a..).unwrap_or_default().iter().map(|o| o + grown);
    // 표지의 자리가 넣기 전과 다르게 세어졌으면 옛 구간의 새 자리를 모른다.
    let known = p.char_count == was.char_count + grown
        && p.char_offsets.iter().take(a).eq(was.char_offsets.iter().take(a))
        && p.char_offsets.iter().skip(a + n).copied().eq(ends());
    let Some(&raw) = p.char_offsets.get(a).filter(|_| known && !was.char_shapes.is_empty()) else { return false };
    // 겹친 구간은 뒤의 것이, 이어진 같은 모양은 앞의 것이 말한다.
    let plain = |runs: &[CharShapeRef]| {
        let mut out: Vec<CharShapeRef> = Vec::new();
        for r in runs {
            out.pop_if(|last| last.start_pos == r.start_pos);
            if out.last().is_none_or(|last| last.char_shape_id != r.char_shape_id) {
                out.push(r.clone());
            }
        }
        out
    };
    let key = |runs: &[CharShapeRef]| runs.iter().map(|r| (r.start_pos, r.char_shape_id)).collect::<Vec<_>>();
    let want = plain(&parted(&was.char_shapes, raw, grown, mine.or_else(|| p.char_shape_id_at(a))));
    let wrong = key(&plain(&p.char_shapes)) != key(&want);
    if wrong {
        p.char_shapes = want;
    }
    wrong
}

// ---- 편집 지도가 들고 있는 자리 ----

impl EditJournal {
    /// `at`이 적어 둔 자리면 그것.
    pub(crate) fn seam_at(&self, at: &TextPos) -> Option<&Seam> {
        self.seam.as_deref().filter(|s| s.at == *at)
    }

    /// 커서가 `at`(`after`가 있으면 그 각주의 번호 뒤)에 있을 때, 적어 둔 자리가 커서와 같은 쪽이면 그것.
    pub(super) fn seam_kept(&self, core: &DocumentCore, at: &TextPos, after: Option<u32>) -> Option<&Seam> {
        self.seam_at(at).filter(|s| s.beside(core, after))
    }

    /// 커서가 `at`(`after`가 있으면 그 각주의 번호 뒤)에 있을 때 넣을 글의 자리. 적어 둔 자리가 커서와 같은 쪽이면 그것이고, 아니면 번호와 틀이
    /// 모인 자리에서 고른 곳이거나 글이 비워진 필드의 안이다(`gap.rs`). 모두 아니면 `None`이고 rhwp의 넣기에 맡긴다.
    pub(crate) fn seam_for(&self, core: &DocumentCore, at: &TextPos, after: Option<u32>) -> Option<Seam> {
        let kept = self.seam_kept(core, at, after).cloned();
        kept.or_else(|| gap::emptied(core, at, after)).or_else(|| gap::landing(core, at, after))
    }

    /// 다시 하는 요청이 처음 할 때 이어 넣던 자리에서 시작한다.
    pub(super) fn start_seam(&mut self, seam: Option<Seam>) {
        self.seam = seam.map(Box::new);
    }

    pub(crate) fn forget_seam(&mut self) {
        self.seam = None;
    }

    /// 요청이 끝났다: 덮어쓰는 자리가 아니면 잊는다.
    pub(crate) fn settle_seam(&mut self) {
        self.seam = self.seam.take().filter(|s| s.used);
    }

    /// 글 명령을 하기 전: 다른 자리의 명령이거나 번호의 다른 쪽에 넣는 것이면 적어 둔 것을 잊는다. 빈 넣기는 이어 치겠다고 알릴 뿐 어느 쪽인지는
    /// 말하지 않는다.
    fn meet_seam(&mut self, core: &DocumentCore, cmd: &EditCmd) {
        let ours = |s: &Seam| match cmd {
            EditCmd::InsertText { at, text } => *at == s.at && (text.is_empty() || s.beside(core, None)),
            EditCmd::InsertTextAfter { at, control, text } => *at == s.at && (text.is_empty() || s.beside(core, Some(*control))),
            EditCmd::SplitParagraph { at } => *at == s.at,
            _ => false,
        };
        self.seam = self.seam.take().filter(|s| ours(s));
        if self.seam.is_none() {
            // 비워진 필드를 채우기 시작한다. 날짜나 링크 안의 필드는 끝에 친 글을 밖에 두므로, 적어 두지 않으면 첫 글자만 안에 든다.
            self.seam = match cmd {
                EditCmd::InsertText { at, text } if !text.is_empty() => gap::emptied(core, at, None),
                EditCmd::InsertTextAfter { at, control, text, .. } if !text.is_empty() => gap::emptied(core, at, Some(*control)),
                _ => None,
            }
            .map(Box::new);
        }
    }

    /// 글 명령을 한 뒤: 넣은 글 뒤로 옮기고, 넣다가 나눈 줄이면 다음 줄의 처음으로 옮긴다.
    fn follow_seam(&mut self, cmd: &EditCmd) {
        let Some(mut s) = self.seam.take() else { return };
        self.seam = match cmd {
            EditCmd::InsertText { text, .. } | EditCmd::InsertTextAfter { text, .. } => {
                if !text.is_empty() {
                    s.at.offset += text.chars().count() as u32;
                    s.raw += text.chars().map(width).sum::<u32>();
                    s.shape = None;
                }
                s.used = true;
                Some(s)
            }
            // 나눈 자리의 틀은 통째로 다음 줄로 간다.
            EditCmd::SplitParagraph { at } if s.used => {
                Some(Box::new(Seam::new(&with_leaf(at, leaf(at) + 1), Ahead::default(), 0)))
            }
            _ => None,
        };
    }
}

// ---- 여러 줄 넣기 ----

/// 여러 줄을 넣는 묶음(붙이기)의 명령을 차례로 다듬는다. 화면은 줄마다 넣기와 나누기를 보내는데, 누름틀의 값은 한 문단이다.
/// - 틀 안에 넣던 줄이면 나누지 않고 빈칸으로 잇는다. 그 뒤 명령의 자리는 나누지 않은 만큼 옮긴다.
/// - 글이 든 틀로 시작하는 문단의 맨 앞이면 틀보다 앞에 넣는다. 값이 넣은 줄에 딸려 나뉘지 않는다.
#[derive(Debug, Default)]
pub(crate) struct Lines {
    /// 여러 줄을 넣는 묶음인가.
    many: bool,
    /// 바로 앞 명령이 글을 넣고 간 자리.
    typed: Option<TextPos>,
    /// 나누지 않고 이은 줄 가운데 뒤에 줄이 더 있던 것.
    told: u32,
    /// 정말 한 명령들과, 그 가운데 받은 것과 다르게 한 것(나누지 않은 줄)이 있는가. 여러 줄일 때만 모으고, 엔진이 붙인 모양은 뺀다. 서식까지
    /// 붙인 것은 모으지 않는다: 화면이 답의 커서로 안다.
    ran: Vec<EditCmd>,
    turned: bool,
}

impl Lines {
    /// 앞으로 할 명령들을 본다. 서식까지 붙이기를 풀면 다시 부른다.
    pub(crate) fn expect(&mut self, todo: &VecDeque<Cow<'_, EditCmd>>) {
        let types = |(i, c): (usize, &Cow<'_, EditCmd>)| match &**c {
            EditCmd::InsertText { text, .. } => !text.is_empty(),
            EditCmd::InsertTextAfter { at, text, .. } => !text.is_empty() && !takes_back(todo.get(i + 2).map(Cow::as_ref), at, &end_of(at, text)),
            _ => false,
        };
        let types = todo.iter().enumerate().any(types);
        let splits = todo.iter().any(|c| matches!(&**c, EditCmd::SplitParagraph { .. }));
        self.many = types && splits;
    }

    /// 나누지 않고 이은 줄 수(`EditResult.joined`). 글 끝의 줄바꿈은 세지 않는다.
    pub(crate) fn told(&self) -> u32 {
        self.told
    }

    /// 정말 한 명령들(`EditResult.ran`). 모두 받은 그대로 했으면 비어 있다.
    pub(crate) fn ran(self) -> Vec<EditCmd> {
        if self.turned { self.ran } else { Vec::new() }
    }

    /// `cmd`를 지금 문서에서 할 명령으로 바꾼다. `todo`는 그 뒤에 할 명령들이고 `paste`는 이것들을 푼 서식까지 붙이기다. 나누지 않았으면 그
    /// 자리들도 옮긴다.
    pub(crate) fn next<'a>(
        &mut self,
        core: &DocumentCore,
        journal: &mut EditJournal,
        cmd: Cow<'a, EditCmd>,
        todo: &mut VecDeque<Cow<'a, EditCmd>>,
        paste: Option<&mut Paste>,
    ) -> Cow<'a, EditCmd> {
        meet_front(core, journal, &cmd, todo.iter().map(Cow::as_ref));
        if !self.many {
            return cmd;
        }
        let own = paste.is_none();
        let cmd = match self.join(core, journal, &cmd, todo, paste) {
            Some(instead) => Cow::Owned(instead),
            None => cmd,
        };
        if own && !matches!(&*cmd, EditCmd::FormatChars { props, .. } if props.brush.is_some()) {
            self.ran.push(cmd.clone().into_owned());
        }
        cmd
    }

    /// 틀 안에서 나누려는 것이면 나누기 대신 할 넣기.
    fn join(
        &mut self,
        core: &DocumentCore,
        journal: &mut EditJournal,
        cmd: &EditCmd,
        todo: &mut VecDeque<Cow<'_, EditCmd>>,
        paste: Option<&mut Paste>,
    ) -> Option<EditCmd> {
        if is_look(cmd) {
            return None;
        }
        let typed = self.typed.take();
        let at = match cmd {
            // 둘째 것은 각주 번호 뒤에 붙인 첫 줄이다.
            EditCmd::InsertText { at, text } | EditCmd::InsertTextAfter { at, text, .. } if !text.is_empty() => {
                self.typed = Some(end_of(at, text));
                return None;
            }
            EditCmd::SplitParagraph { at } if slot::reaches(core, at) => at,
            _ => return None,
        };
        let p = para_at(core, at).ok()?;
        let home = journal.seam_for(core, at, None).map_or_else(|| slot::slot_at(p, at.offset), |s| s.home(p));
        if !(slot::splits(p, at.offset) || (typed.as_ref() == Some(at) && home.is_some())) {
            return None;
        }
        let more = todo.iter().any(|c| matches!(&**c, EditCmd::InsertText { at: next, text } if !text.is_empty() && same_container(next, at)));
        let gap = p.text.chars().take(at.offset as usize).last().is_some_and(|c| !c.is_whitespace());
        self.told += u32::from(more);
        self.turned = true;
        // 번호 뒤에서 나누려고 넣은 빈칸은 지우지 않고 잇는 빈칸으로 쓴다.
        let blank = at.offset > 0 && takes_back(todo.front().map(Cow::as_ref), &TextPos { offset: at.offset - 1, ..at.clone() }, at);
        if blank {
            todo.pop_front();
        }
        let text = if more && gap { " " } else { "" };
        let end = end_of(at, text);
        // 이은 줄은 제 문단이 아니다: 그 줄들에 입힐 문단 모양과 빈 줄의 글자 모양은 입힐 데가 없다.
        todo.retain_mut(|c| !is_look(c) || kept_look(c, at));
        todo.iter_mut().for_each(|c| moved(c.to_mut(), at, end.offset));
        if let Some(p) = paste {
            shift(&mut p.next.at, at, end.offset);
            p.laid.retain(|(b, chars)| *chars || todo.iter().any(|c| matches!(&**c, EditCmd::FormatParas { props, .. } if props.brush.as_ref() == Some(b))));
        }
        self.typed = Some(end);
        Some(EditCmd::InsertText { at: at.clone(), text: text.into() })
    }
}

/// 넣은 글에 입히는 모양 명령인가. 글의 자리를 바꾸지 않는다.
fn is_look(cmd: &EditCmd) -> bool {
    matches!(cmd, EditCmd::FormatChars { .. } | EditCmd::FormatParas { .. })
}

/// `at`의 줄부터 한 문단으로 이을 때 남는 모양 명령인가. 앞의 문단에도 걸친 문단 모양은 거기까지만 남긴다.
fn kept_look(cmd: &mut Cow<'_, EditCmd>, at: &TextPos) -> bool {
    match cmd.as_ref() {
        EditCmd::FormatChars { start, end, .. } => start != end || !same_container(start, at) || leaf(start) < leaf(at),
        EditCmd::FormatParas { start, end, .. } if same_container(start, at) && leaf(end) >= leaf(at) => {
            let before = leaf(start) < leaf(at);
            if let (true, EditCmd::FormatParas { end, .. }) = (before, cmd.to_mut()) {
                *end = TextPos { offset: 0, ..with_leaf(end, leaf(at) - 1) };
            }
            before
        }
        _ => true,
    }
}

fn end_of(at: &TextPos, text: &str) -> TextPos {
    TextPos { offset: at.offset + text.chars().count() as u32, ..at.clone() }
}

/// 넣은 글(`from`부터 `to`까지)을 도로 지우는 명령인가. 각주 번호 뒤의 Enter는 번호 뒤에 빈칸을 넣고 거기서 나눈 뒤 지운다(`behindNote`).
fn takes_back(cmd: Option<&EditCmd>, from: &TextPos, to: &TextPos) -> bool {
    matches!(cmd, Some(EditCmd::DeleteRange { from: a, to: b }) if a == from && b == to)
}

/// 글을 넣고(`cmd`) 바로 그 끝에서 나눌(`rest`의 처음, 넣은 글의 모양은 건너뛴다) 것이면 다음 두 곳에서는 틀보다 앞에 넣는다. 다시 하기도 부른다.
/// - 글이 든 틀로 시작하는 문단의 맨 앞.
/// - 각주 번호 뒤의 Enter([`takes_back`]). 빈칸이 틀에 들면 값을 나누는 것이 된다.
pub(super) fn meet_front<'a>(core: &DocumentCore, journal: &mut EditJournal, cmd: &EditCmd, rest: impl IntoIterator<Item = &'a EditCmd>) {
    let (at, text, after) = match cmd {
        EditCmd::InsertText { at, text } => (at, text, None),
        EditCmd::InsertTextAfter { at, control, text } => (at, text, Some(*control)),
        _ => return,
    };
    let mut rest = rest.into_iter().filter(|c| !is_look(c));
    let end = end_of(at, text);
    if text.is_empty() || !matches!(rest.next(), Some(EditCmd::SplitParagraph { at }) if *at == end) {
        return;
    }
    let taken_back = takes_back(rest.next(), at, &end);
    let seam = match after {
        Some(control) if taken_back => gap::outside(core, at, control),
        _ if journal.seam_at(at).is_none() => gap::front(core, at, after),
        _ => None,
    };
    if let Some(seam) = seam {
        journal.seam = Some(Box::new(seam));
    }
}

/// `at`에서 나누지 않고 다음 줄을 그 문단의 `offset`부터 이었을 때의 `pos`.
fn shift(pos: &mut TextPos, at: &TextPos, offset: u32) {
    if !same_container(pos, at) || leaf(pos) <= leaf(at) {
        return;
    }
    let o = if leaf(pos) == leaf(at) + 1 { pos.offset + offset } else { pos.offset };
    *pos = TextPos { offset: o, ..with_leaf(pos, leaf(pos) - 1) };
}

/// 명령의 자리들을 옮긴다([`shift`]).
fn moved(cmd: &mut EditCmd, at: &TextPos, offset: u32) {
    let shift = |pos: &mut TextPos| shift(pos, at, offset);
    match cmd {
        EditCmd::InsertText { at, .. } | EditCmd::InsertTextAfter { at, .. } | EditCmd::SplitParagraph { at } | EditCmd::JoinWithPrevious { at } => shift(at),
        EditCmd::DeleteRange { from, to } => [from, to].into_iter().for_each(shift),
        EditCmd::ReplaceRange { start, end, .. }
        | EditCmd::PasteFormat { start, end, .. }
        | EditCmd::FormatChars { start, end, .. }
        | EditCmd::FormatParas { start, end, .. }
        | EditCmd::ApplyStyle { start, end, .. }
        | EditCmd::SetBlockKind { start, end, .. } => [start, end].into_iter().for_each(shift),
        _ => {}
    }
}
