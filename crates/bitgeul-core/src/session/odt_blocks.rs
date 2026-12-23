//! ODT 편집을 엔진에 넣기 전에 보기(O2). 화면이 보낸 묶음을 지금 문단들에 흉내 내어 보고, 그 뒤의 문단들을 저장과 **같은
//! 함수**(`edits_of`)로 고침(`OdtEdits`)으로 옮겨 `odt::can_write`가 참일 때만 엔진에 넘긴다. 판정은 늘 처음 연 원본에 견준
//! 결과만 보므로, 받은 고침은 저장에서 거절되지 않고 되돌리기·다시 하기로 가는 상태도 모두 저장된다.
//!
//! 원본 문단 하나와 뒤따르는 새 문단들, 그 뒤에서 사라진 원본 문단들이 한 무리다. 무리를 고침으로 나누는 일은 `odt::divide`가
//! 한다. 잠긴 조각은 글이 그대로 있어야 하고 사라질 수 없다.
//!
//! 명령 풀기(`expand`). 화면의 모양이 저장본과 어긋나지 않게 종류 명령(`SetBlockKind`)을 끼운다(요청 하나가 되돌리기 한
//! 묶음이라 함께 되돌아간다):
//! - Enter: 제목 끝이면 새 문단은 본문이다. 글이 있는 문단의 맨 앞이면 앞 문단 끝에서 나눈다 — 원래 문단은 태그까지 그대로 있고
//!   위에 빈 본문이 생긴다. 잠긴 조각의 앞뒤에서도 된다.
//! - 합치기·여러 문단 지우기: 앞에 글이 남으면 앞 문단을 따른다. 앞에 남는 글이 없으면(빈 줄 지우기, 줄째로 지우기) 뒤 문단이
//!   그대로 남게 앞 문단 끝부터 지운다. 문서의 첫 문단이면 뒤 문단의 종류를 따른다.
//! - 저장본이 제목으로 적을 수 없는 문단은 본문으로 맞춘다(`divide`가 돌려주는 수준).
//!
//! 글자 치기는 문서 전체를 다시 셈하지 않는다: 건드린 문단이 든 무리만 읽고 그 무리의 고침만 물어본다. 무리끼리는 서로 영향을
//! 주지 않는다(`OdtEdits::runs`).

use crate::engine::journal::Origin;
use crate::engine::{DocEngine, EngineError, ParaKind};
use crate::odt::{self, OdtEdits, Run};
use crate::protocol::{BlockKind, EditCmd, ErrorCode, TextPos};

use super::source::OdtDoc;

/// 지금 최상위 문단 하나.
#[derive(Debug, Clone)]
pub(crate) struct Row {
    /// 원본 블록 번호. 새 문단이면 `None`.
    block: Option<usize>,
    text: String,
    /// 제목 수준. 본문이면 `None`.
    level: Option<u8>,
}

fn unsupported() -> EngineError {
    refuse(ErrorCode::OdtEditUnsupported)
}

fn refuse(code: ErrorCode) -> EngineError {
    EngineError::new(code, "ODT 원본 서식대로 적을 수 없는 고침")
}

fn level_of(kind: ParaKind) -> Option<u8> {
    match kind {
        ParaKind::Heading(n) => Some(n),
        _ => None,
    }
}

fn kind_of(level: Option<u8>) -> BlockKind {
    level.map_or(BlockKind::Body, BlockKind::Heading)
}

/// 글자 자리 → 바이트 자리. 글보다 뒤면 `None`.
fn byte_at(s: &str, chars: u32) -> Option<usize> {
    s.char_indices().map(|(i, _)| i).chain([s.len()]).nth(chars as usize)
}

fn char_len(s: &str) -> u32 {
    s.chars().count() as u32
}

/// 문단 `p`를 읽는다. 조합 중 임시 글은 뺀다(편집 자리는 임시 글이 없는 문서 기준이다).
fn row(odt: &OdtDoc, engine: &DocEngine, p: usize) -> Result<Row, EngineError> {
    let block = match engine.journal().origin(0, p as u32, &[]) {
        // 보일 조각이 없는 문서의 빈 문단은 새 문단과 같다.
        Origin::Orig { cell, .. } if cell.is_empty() && odt.frags.is_empty() => None,
        Origin::Orig { para, cell } if cell.is_empty() && (para as usize) < odt.frags.len() => Some(para as usize),
        Origin::New => None,
        _ => return Err(unsupported()),
    };
    let mut text = engine.top_text(p).ok_or_else(EngineError::bad_position)?;
    if let Some((at, len)) = engine.composition_span() {
        if at.section == 0 && at.cell.is_empty() && at.para as usize == p {
            let end = at.offset.saturating_add(len);
            if let (Some(a), Some(b)) = (byte_at(&text, at.offset), byte_at(&text, end)) {
                text.replace_range(a..b, "");
            }
        }
    }
    let was = block.map(|b| (odt.kinds[b], odt.locked[b]));
    let kind = match was {
        Some((kind, true)) => kind,
        _ => engine.para_kind(p as u32).or(was.map(|w| w.0)).unwrap_or(ParaKind::Body),
    };
    Ok(Row { block, text, level: level_of(kind) })
}

/// 지금 최상위 문단 모두.
pub(super) fn rows(odt: &OdtDoc, engine: &DocEngine) -> Result<Vec<Row>, EngineError> {
    (0..engine.top_count()).map(|p| row(odt, engine, p)).collect()
}

/// 무리 하나(`rows`의 첫 문단이 머리)를 고침으로. `next`는 그 뒤에 남아 있는 첫 원본 블록이다. 문단마다 저장될 제목 수준을 준다.
fn run_edits(odt: &OdtDoc, rows: &[Row], next: usize, out: &mut OdtEdits) -> Result<Vec<Option<u8>>, ErrorCode> {
    let Some(head) = rows.first() else { return Ok(Vec::new()) };
    let paras: Vec<odt::Para> = rows.iter().map(|r| (r.text.as_str(), r.level)).collect();
    let Some(b) = head.block else {
        // 보일 조각이 없는 문서.
        if paras.len() > 1 || !head.text.is_empty() {
            out.added.extend(paras.iter().map(|p| (None, p.0.to_owned())));
        }
        return Ok(vec![None; paras.len()]);
    };
    let locked = odt.locked[b];
    if next <= b {
        return Err(ErrorCode::OdtEditUnsupported);
    }
    if odt.locked[b + 1..next].contains(&true) || (locked && head.text != odt.base[b]) {
        return Err(ErrorCode::PartLocked);
    }
    let pinned = b > 0 || odt.front_fixed;
    if rows.len() == 1 && next == b + 1 && head.text == odt.base[b] && (locked || pinned || head.level == level_of(odt.kinds[b])) {
        return Ok(vec![if locked { head.level } else { level_of(odt.kinds[b]) }]);
    }
    out.runs.insert(odt.frags[b]);
    if !locked {
        let run = Run { after: None, frags: &odt.frags[b..next], paras: &paras, pinned };
        return Ok(odt::divide(&odt.map, &run, out));
    }
    let run = Run { after: Some(odt.frags[b]), frags: &odt.frags[b + 1..next], paras: &paras[1..], pinned: false };
    let mut levels = vec![head.level];
    levels.extend(odt::divide(&odt.map, &run, out));
    Ok(levels)
}

/// 지금 문단들을 고침으로 옮긴다. 편집 전 검사와 저장이 함께 쓴다. 문단마다 저장될 제목 수준도 준다. 옮길 수 없으면 까닭
/// (잠긴 조각이 바뀌거나 사라지면 `PART_LOCKED`).
pub(super) fn edits_of(odt: &OdtDoc, rows: &[Row]) -> Result<(OdtEdits, Vec<Option<u8>>), ErrorCode> {
    let n = odt.frags.len();
    let mut out = OdtEdits::default();
    let mut levels = Vec::with_capacity(rows.len());
    if n > 0 && rows.first().and_then(|r| r.block) != Some(0) {
        return Err(ErrorCode::OdtEditUnsupported);
    }
    let mut at = 0;
    while at < rows.len() {
        let end = (at + 1..rows.len()).find(|i| rows[*i].block.is_some()).unwrap_or(rows.len());
        let next = rows.get(end).and_then(|r| r.block).unwrap_or(n);
        levels.extend(run_edits(odt, &rows[at..end], next, &mut out)?);
        at = end;
    }
    Ok((out, levels))
}

/// 문단 안 글 바꾸기 하나(넣기·지우기·바꾸기)의 자리와 새 글. 그 밖의 명령은 `None`.
fn text_step(cmd: &EditCmd) -> Option<(&TextPos, &TextPos, &str)> {
    match cmd {
        EditCmd::InsertText { at, text } => Some((at, at, text)),
        EditCmd::DeleteRange { from, to } if from.para == to.para => Some((from, to, "")),
        EditCmd::ReplaceRange { start, end, text, .. } => Some((start, end, text)),
        _ => None,
    }
}

/// 본문(구역 0) 문단 자리인가. 칸 안이면 `PART_LOCKED`, 없는 자리면 `BAD_POSITION`.
fn place(at: &TextPos, count: usize) -> Result<usize, EngineError> {
    let p = at.para as usize;
    if !at.cell.is_empty() {
        Err(EngineError::part_locked(at.section, at.para))
    } else if at.section != 0 || p >= count {
        Err(EngineError::bad_position())
    } else {
        Ok(p)
    }
}

/// 문단 안 글을 바꾼다.
fn put(text: &mut String, a: &TextPos, b: &TextPos, new: &str) -> Result<(), EngineError> {
    match (byte_at(text, a.offset), byte_at(text, b.offset)) {
        (Some(x), Some(y)) if a.para == b.para && x <= y => {
            text.replace_range(x..y, new);
            Ok(())
        }
        _ => Err(EngineError::bad_position()),
    }
}

/// 글자 치기: 건드린 문단이 든 무리만 읽어 본다. 종류를 맞춰야 하거나 한도 가까이 큰 문서면 거짓 — 전체를 보는 길로 간다.
fn typing_fits(odt: &OdtDoc, engine: &DocEngine, cmds: &[EditCmd]) -> Result<bool, EngineError> {
    // 크기 한도는 고침을 모두 더해야 안다.
    if odt.map.content_xml().len() as u64 > odt::MAX_CONTENT_BYTES / 2 {
        return Ok(false);
    }
    let count = engine.top_count();
    let journal = engine.journal();
    let origin = |p: usize| match journal.section(0) {
        None => Some(p as u32),
        Some(map) => map.get(p).copied().flatten(),
    };
    // (첫 문단 번호, 문단들, 다음 원본 블록)
    let mut runs: Vec<(usize, Vec<Row>, usize)> = Vec::new();
    for cmd in cmds {
        let Some((a, b, new)) = text_step(cmd) else { return Ok(false) };
        let p = place(a, count)?;
        place(b, count)?;
        let k = match runs.iter().position(|r| (r.0..r.0 + r.1.len()).contains(&p)) {
            Some(k) => k,
            None => {
                let head = (0..=p).rev().find(|i| origin(*i).is_some()).unwrap_or(0);
                let end = (p + 1..count).find(|i| origin(*i).is_some()).unwrap_or(count);
                let next = (end < count).then(|| origin(end)).flatten().map_or(odt.frags.len(), |b| b as usize);
                runs.push((head, (head..end).map(|i| row(odt, engine, i)).collect::<Result<_, _>>()?, next));
                runs.len() - 1
            }
        };
        let (head, rows, _) = &mut runs[k];
        let row = &mut rows[p - *head];
        if row.block.is_some_and(|b| odt.locked[b]) {
            return Err(EngineError::part_locked(0, a.para));
        }
        put(&mut row.text, a, b, new)?;
    }
    let mut edits = OdtEdits::default();
    for (_, rows, next) in &runs {
        let levels = run_edits(odt, rows, *next, &mut edits).map_err(refuse)?;
        if !levels.into_iter().eq(rows.iter().map(|r| r.level)) {
            return Ok(false);
        }
    }
    odt::can_write(&odt.map, &edits).map_err(refuse)?;
    Ok(true)
}

/// 묶음을 보고 풀어 돌려준다(머리 주석). 거절이면 엔진은 그대로다.
pub(super) fn expand(odt: &OdtDoc, engine: &DocEngine, cmds: Vec<EditCmd>) -> Result<Vec<EditCmd>, EngineError> {
    let known = |c: &EditCmd| {
        text_step(c).is_some()
            || matches!(c, EditCmd::DeleteRange { .. } | EditCmd::SplitParagraph { .. } | EditCmd::JoinWithPrevious { .. })
    };
    // 모양·종류·그림·표 명령은 아직 받지 않는다.
    if !cmds.iter().all(known) {
        return Err(unsupported());
    }
    if cmds.iter().all(|c| text_step(c).is_some()) && typing_fits(odt, engine, &cmds)? {
        return Ok(cmds);
    }
    let start = TextPos { section: 0, para: 0, offset: 0, cell: vec![] };
    let mut w = Walk { odt, rows: rows(odt, engine)?, out: Vec::with_capacity(cmds.len() + 3), caret: start.clone(), left: start };
    for cmd in cmds {
        w.step(cmd)?;
    }
    w.finish()
}

/// 조합 글: 확정되면 들어갈 글로 같은 판정을 한다. 빈 글(취소)은 늘 받는다.
pub(super) fn check_compose(odt: &OdtDoc, engine: &DocEngine, at: &TextPos, text: &str) -> Result<(), EngineError> {
    if text.is_empty() {
        return Ok(());
    }
    expand(odt, engine, vec![EditCmd::InsertText { at: at.clone(), text: text.to_owned() }]).map(drop)
}

fn at(para: usize, offset: u32) -> TextPos {
    TextPos { section: 0, para: para as u32, offset, cell: vec![] }
}

/// 묶음을 따라가며 문단들을 옮기고 엔진에 넣을 명령을 모은다.
struct Walk<'a> {
    odt: &'a OdtDoc,
    rows: Vec<Row>,
    out: Vec<EditCmd>,
    /// 묶음이 끝난 뒤 커서가 있어야 할 자리.
    caret: TextPos,
    /// 지금까지의 명령이 엔진의 커서를 두는 자리.
    left: TextPos,
}

impl Walk<'_> {
    fn locked(&self, p: usize) -> bool {
        self.rows[p].block.is_some_and(|b| self.odt.locked[b])
    }

    fn len(&self, p: usize) -> u32 {
        char_len(&self.rows[p].text)
    }

    /// 종류 명령을 끼운다. 이미 그 종류면 엔진은 커서만 옮긴다.
    fn set(&mut self, pos: TextPos, level: Option<u8>) {
        self.left = pos.clone();
        self.out.push(EditCmd::SetBlockKind { start: pos.clone(), end: pos, block: kind_of(level) });
    }

    fn push(&mut self, cmd: EditCmd, caret: TextPos) {
        self.out.push(cmd);
        self.left = caret.clone();
        self.caret = caret;
    }

    fn step(&mut self, cmd: EditCmd) -> Result<(), EngineError> {
        let count = self.rows.len();
        if let Some((a, b, new)) = text_step(&cmd) {
            let p = place(a, count)?;
            place(b, count)?;
            if self.locked(p) {
                return Err(EngineError::part_locked(0, a.para));
            }
            put(&mut self.rows[p].text, a, b, new)?;
            let caret = at(p, a.offset + char_len(new));
            self.push(cmd, caret);
            return Ok(());
        }
        match &cmd {
            EditCmd::SplitParagraph { at } => self.split(place(at, count)?, at.offset),
            EditCmd::JoinWithPrevious { at: from } => {
                let q = place(from, count)?;
                if from.offset != 0 {
                    return Err(EngineError::bad_position());
                }
                match q.checked_sub(1) {
                    Some(p) => self.merge(p, self.len(p), q, 0, cmd),
                    // 문서 맨 앞: 할 일이 없다.
                    None => {
                        self.push(cmd, at(0, 0));
                        Ok(())
                    }
                }
            }
            EditCmd::DeleteRange { from, to } => {
                let (p, q, x, y) = (place(from, count)?, place(to, count)?, from.offset, to.offset);
                if q < p {
                    return Err(EngineError::bad_position());
                }
                self.merge(p, x, q, y, cmd)
            }
            _ => Err(unsupported()),
        }
    }

    fn split(&mut self, p: usize, offset: u32) -> Result<(), EngineError> {
        let row = &self.rows[p];
        let k = byte_at(&row.text, offset).ok_or_else(EngineError::bad_position)?;
        let level = row.level;
        let empty = Row { block: None, text: String::new(), level: None };
        if k == 0 && !row.text.is_empty() && p > 0 {
            // 원래 문단을 건드리지 않고 위에 빈 문단을 둔다.
            let prev = at(p - 1, self.len(p - 1));
            self.out.push(EditCmd::SplitParagraph { at: prev });
            self.left = at(p, 0);
            if self.rows[p - 1].level.is_some() {
                self.set(at(p, 0), None);
            }
            self.rows.insert(p, empty);
            self.caret = at(p + 1, 0);
            return Ok(());
        }
        if self.locked(p) && k < row.text.len() {
            return Err(EngineError::part_locked(0, p as u32));
        }
        let tail = self.rows[p].text.split_off(k);
        let (no_head, no_tail) = (self.rows[p].text.is_empty(), tail.is_empty());
        self.push(EditCmd::SplitParagraph { at: at(p, offset) }, at(p + 1, 0));
        let mut new = Row { text: tail, level, ..empty };
        if level.is_some() {
            if no_tail {
                new.level = None;
                self.set(at(p + 1, 0), None);
            } else if no_head {
                self.rows[p].level = None;
                self.set(at(p, 0), None);
            }
        }
        self.rows.insert(p + 1, new);
        Ok(())
    }

    /// 문단 `p`의 앞 `x`글자와 문단 `q`의 `y`글자 뒤를 한 문단으로. `cmd`는 그 일을 하는 명령이다.
    fn merge(&mut self, p: usize, x: u32, q: usize, y: u32, cmd: EditCmd) -> Result<(), EngineError> {
        let bad = EngineError::bad_position;
        let (head, tail) = (byte_at(&self.rows[p].text, x).ok_or_else(bad)?, byte_at(&self.rows[q].text, y).ok_or_else(bad)?);
        let locked = |p: usize| Err(EngineError::part_locked(0, p as u32));
        if let Some(l) = (p + 1..q).find(|l| self.locked(*l)) {
            return locked(l);
        }
        let (keeps_all, no_tail) = (head == self.rows[p].text.len(), tail == self.rows[q].text.len());
        // 앞에 남는 글이 없으면 뒤 문단을 그대로 살린다. 뒤가 같은 종류의 새 문단이면 앞 문단(원본일 수 있다)을 살린다.
        let like = self.rows[q].block.is_none() && self.rows[p].level == self.rows[q].level;
        let lift = x == 0 && p > 0 && !self.locked(p) && if self.locked(q) { y == 0 } else { !no_tail && !like };
        if self.locked(p) && !(keeps_all && no_tail) {
            return locked(p);
        }
        if self.locked(q) && !lift {
            return locked(q);
        }
        if lift {
            self.same_level(p - 1, q - 1);
            let from = at(p - 1, self.len(p - 1));
            self.left = from.clone();
            self.out.push(EditCmd::DeleteRange { from, to: at(q - 1, self.len(q - 1)) });
            self.rows.drain(p..q);
            if y > 0 {
                self.out.push(EditCmd::DeleteRange { from: at(p, 0), to: at(p, y) });
                self.left = at(p, 0);
                self.rows[p].text.replace_range(..tail, "");
            }
            self.caret = at(p, 0);
            return Ok(());
        }
        if x == 0 && p == 0 && !no_tail && self.rows[0].level != self.rows[q].level {
            self.rows[0].level = self.rows[q].level;
            self.set(at(0, 0), self.rows[0].level);
        }
        self.same_level(p, q);
        self.push(cmd, at(p, x));
        let rest = self.rows[q].text.split_off(tail);
        let row = &mut self.rows[p];
        row.text.truncate(head);
        row.text.push_str(&rest);
        self.rows.drain(p + 1..=q);
        Ok(())
    }

    /// 문단 `p` 뒤부터 `q`까지가 `p`에 합쳐지기 전에 종류를 맞춘다. 뒤가 비었어도 그 글자 모양이 앞 문단 끝에 남고, 사이의 빈
    /// 문단은 되돌릴 때 앞 문단의 글자 모양을 물려받는다(종류 명령의 되돌리기는 문단마다 제 모양을 기억한다).
    fn same_level(&mut self, p: usize, q: usize) {
        let level = self.rows[p].level;
        if self.rows[p + 1..=q].iter().any(|r| r.level != level) {
            self.left = at(q, 0);
            self.out.push(EditCmd::SetBlockKind { start: at(p + 1, 0), end: at(q, 0), block: kind_of(level) });
        }
    }

    /// 다 한 뒤의 문단들을 저장할 수 있는지 보고, 저장본과 종류가 다른 문단을 맞춘 뒤 커서를 제자리에 둔다.
    fn finish(mut self) -> Result<Vec<EditCmd>, EngineError> {
        // 종류를 맞추면 무리 나누기가 달라질 수 있어 그대로일 때까지 본다. 본문으로만 바뀌므로 곧 끝난다.
        for _ in 0..4 {
            let (edits, levels) = edits_of(self.odt, &self.rows).map_err(refuse)?;
            let off: Vec<usize> = (0..levels.len()).filter(|p| levels[*p] != self.rows[*p].level).collect();
            if off.is_empty() {
                odt::can_write(&self.odt.map, &edits).map_err(refuse)?;
                if self.left != self.caret {
                    let level = self.rows[self.caret.para as usize].level;
                    self.set(self.caret.clone(), level);
                }
                return Ok(self.out);
            }
            for p in off {
                self.rows[p].level = levels[p];
                self.set(at(p, 0), levels[p]);
            }
        }
        Err(unsupported())
    }
}
