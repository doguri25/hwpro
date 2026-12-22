//! 마크다운 편집 명령 풀기(W2): 화면이 보낸 편집 묶음을 엔진에 넣기 전에 보고, 제목·목록에 맞게 종류 명령(`SetBlockKind`)을
//! 끼워 돌려준다. 요청 하나가 되돌리기 한 묶음이므로 끼운 명령도 함께 되돌아간다. 판단이 화면과 핵심부에 나뉘지 않도록
//! Enter·합치기 뒤의 종류는 모두 여기서 정한다.
//!
//! - Enter(`SplitParagraph`): 제목 끝이면 새 문단은 본문이다. 제목 맨 앞이면 위에 생기는 빈 문단이 본문이다. 빈 목록
//!   항목(맨 위 목록)이면 나누지 않고 본문으로 바꾼다(그 Enter 하나만 온 묶음에서만). 그 밖(목록 항목, 제목 가운데)은 둘 다 같은 종류다.
//! - 합치기(`JoinWithPrevious`, 여러 문단 `DeleteRange`): 앞 문단의 종류를 따르고, 앞에 남는 글이 없으면 뒤 문단의 종류를
//!   따른다. 제목이 끼면 글자 크기가 섞이지 않게 합치기 전에 종류를 맞춘다.
//! - `SetBlockKind`: 범위의 문단이 모두 바꿀 수 있어야 한다(`Row::turnable`). 잠긴 조각이면 `PART_LOCKED`, 겹 목록·밑줄
//!   제목·딸린 글이 있는 항목이면 `MD_BLOCK_KIND`. 받기 전에 저장까지 미리 해 보고(`markdown::write_checked`) 적을 수
//!   없으면 거절한다. 그래서 받은 종류 바꾸기 때문에 저장이 막히지 않는다.

use crate::engine::journal::Origin;
use crate::engine::{DocEngine, EngineError, ParaKind};
use crate::markdown;
use crate::protocol::{BlockKind, EditCmd, ErrorCode, TextPos};

use super::source::{fill_blanks, plan, unsupported, MdDoc};

/// 지금 문단 하나(명령을 따라 옮기며 본다).
#[derive(Clone)]
struct Row {
    origin: Origin,
    text: String,
    kind: ParaKind,
    /// 고칠 수 있는 조각이거나 새 문단.
    free: bool,
    /// 다른 항목에 딸린 문단(겹 항목, 이어지는 문단, 목록 안 제목·코드 따위). 앞 항목의 종류를 바꾸면 자리를 잃는다.
    inner: bool,
    /// 종류를 바꿀 수 없는 조각(밑줄로 그은 제목, 목록 안 제목).
    fixed: bool,
}

impl Row {
    fn new_after(&self, text: String) -> Row {
        let inner = self.kind.list_depth().is_some_and(|d| d > 0 || matches!(self.kind, ParaKind::Follow { .. }));
        Row { origin: Origin::New, text, kind: self.kind, free: true, inner, fixed: false }
    }

    /// 화면에서 고르는 종류. 겹 항목·이어지는 문단·코드는 없다.
    fn block(&self) -> Option<BlockKind> {
        match self.kind {
            ParaKind::Body => Some(BlockKind::Body),
            ParaKind::Heading(n) => Some(BlockKind::Heading(n)),
            ParaKind::Item { depth: 0, ordered: false } => Some(BlockKind::Bullet),
            ParaKind::Item { depth: 0, ordered: true } => Some(BlockKind::Number),
            ParaKind::Item { .. } | ParaKind::Follow { .. } | ParaKind::Code => None,
        }
    }

    fn turnable(&self) -> bool {
        self.free && !self.fixed && self.block().is_some()
    }

    /// 글자 크기·굵기가 본문과 다른가.
    fn heading(&self) -> bool {
        matches!(self.kind, ParaKind::Heading(_))
    }
}

/// 원래 블록 하나의 성질.
fn row_of(md: &MdDoc, block: usize) -> (ParaKind, bool, bool) {
    let b = &md.map.block_list()[block];
    let kind = md.kinds[block];
    let top_item = matches!(kind, ParaKind::Item { .. }) && b.depth == 1;
    let setext = matches!(b.kind, markdown::FragKind::Heading { setext: true, .. });
    // 목록 안 제목은 항목의 첫 글일 수도 있어 앞 항목에 딸린 것으로 본다.
    (kind, b.depth > 0 && !top_item, setext || (b.depth > 0 && matches!(kind, ParaKind::Heading(_))))
}

fn rows(md: &MdDoc, engine: &DocEngine) -> Vec<Row> {
    let journal = engine.journal();
    let texts = engine.para_texts().into_iter().filter(|r| r.0 == 0);
    texts
        .map(|(_, p, text)| {
            let origin = journal.origin(0, p, &[]);
            let kind = engine.para_kind(p);
            let block = match &origin {
                Origin::Orig { para, cell } if cell.is_empty() && !md.frags.is_empty() => Some(*para as usize),
                _ => None,
            };
            match block.filter(|b| *b < md.kinds.len()) {
                Some(b) => {
                    let (was, inner, fixed) = row_of(md, b);
                    let kind = if md.locked[b] { was } else { kind.unwrap_or(was) };
                    // 종류를 바꾼 원래 문단은 이제 딸린 문단이 아니다.
                    Row { origin, text, kind, free: !md.locked[b], inner: inner && kind == was, fixed: fixed && kind == was }
                }
                None => {
                    let free = matches!(origin, Origin::New) || md.frags.is_empty();
                    let row = Row { origin: Origin::New, text: String::new(), kind: kind.unwrap_or(ParaKind::Body), free, inner: false, fixed: false };
                    Row { origin, ..row.new_after(text) }
                }
            }
        })
        .collect()
}

fn denied() -> EngineError {
    EngineError::new(ErrorCode::MdBlockKind, "종류를 바꿀 수 없는 문단")
}

fn at(para: usize) -> TextPos {
    TextPos { section: 0, para: para as u32, offset: 0, cell: vec![] }
}

/// 끼우는 종류 명령. 묶음의 맨 앞이면 되돌린 뒤 커서가 이 문단 처음에 온다(합치기를 친 자리).
fn set(para: usize, block: BlockKind) -> EditCmd {
    EditCmd::SetBlockKind { start: at(para), end: at(para), block }
}

fn to_kind(block: BlockKind) -> Option<ParaKind> {
    crate::engine::block_target(block).ok()
}

/// 글자 자리 → 바이트 자리.
fn byte_at(s: &str, chars: u32) -> usize {
    s.char_indices().nth(chars as usize).map_or(s.len(), |(i, _)| i)
}

/// 이 묶음에 문단 구조를 바꾸는 명령이 있는가. 없으면(글자 치기) 문단을 훑지 않는다.
pub(super) fn is_structural(cmd: &EditCmd) -> bool {
    match cmd {
        EditCmd::SplitParagraph { .. } | EditCmd::JoinWithPrevious { .. } | EditCmd::SetBlockKind { .. } => true,
        EditCmd::DeleteRange { from, to } => from.para != to.para,
        _ => false,
    }
}

/// 지금 문단들을 저장까지 해 볼 수 있는가. 종류를 정했는데 비어 있는 문단은 글이 들어올 자리이므로 채워서 본다.
fn can_save(md: &MdDoc, rows: &[Row]) -> bool {
    let paras: Vec<_> = rows.iter().map(|r| (r.origin.clone(), r.text.clone(), r.kind)).collect();
    plan(md, &fill_blanks(md, &paras, "가")).is_ok_and(|e| markdown::write_checked(&md.map, &e).is_ok())
}

/// 묶음을 보고 풀어 돌려준다. 자리가 틀린 명령은 그대로 두어 엔진이 묶음 전체를 거절하게 한다.
pub(super) fn expand(md: &MdDoc, engine: &DocEngine, cmds: &[EditCmd]) -> Result<Vec<EditCmd>, EngineError> {
    let mut rows = rows(md, engine);
    let mut out = Vec::with_capacity(cmds.len() + 2);
    let mut chosen = false;
    // 사람이 친 Enter(고른 글을 지우며 칠 수 있다). 여러 줄 넣기의 나누기는 문단을 꼭 하나 늘려야 뒤 명령의 자리가 맞는다.
    let typed = matches!(cmds.split_last(), Some((EditCmd::SplitParagraph { .. }, rest)) if rest.iter().all(|c| matches!(c, EditCmd::DeleteRange { .. })));
    for (i, cmd) in cmds.iter().enumerate() {
        let (a, b) = match cmd {
            EditCmd::InsertText { at, .. } | EditCmd::SplitParagraph { at } => (at.clone(), at.clone()),
            EditCmd::JoinWithPrevious { at } => {
                (TextPos { para: at.para.saturating_sub(1), offset: 0, ..at.clone() }, at.clone())
            }
            EditCmd::DeleteRange { from: a, to: b }
            | EditCmd::ReplaceRange { start: a, end: b, .. }
            | EditCmd::SetBlockKind { start: a, end: b, .. } => (a.clone(), b.clone()),
            _ => return Err(unsupported()),
        };
        let (p, q) = (a.para as usize, b.para as usize);
        if a.section != 0 || b.section != 0 || q < p || q >= rows.len() {
            out.extend_from_slice(&cmds[i..]);
            return Ok(out);
        }
        if !a.cell.is_empty() || !b.cell.is_empty() {
            return Err(EngineError::part_locked(0, a.para));
        }
        if let Some(l) = (p..=q).find(|l| !rows[*l].free) {
            return Err(EngineError::part_locked(0, l as u32));
        }
        match cmd {
            EditCmd::InsertText { text, .. } => {
                let k = byte_at(&rows[p].text, a.offset);
                rows[p].text.insert_str(k, text);
                out.push(cmd.clone());
            }
            EditCmd::ReplaceRange { text, .. } => {
                // 한 문단 안에서만 온다. 여러 문단이면 엔진이 거절한다.
                let r = byte_at(&rows[p].text, a.offset)..byte_at(&rows[p].text, b.offset);
                if p == q && r.start <= r.end {
                    rows[p].text.replace_range(r, text);
                }
                out.push(cmd.clone());
            }
            EditCmd::DeleteRange { .. } if p == q => {
                let r = byte_at(&rows[p].text, a.offset)..byte_at(&rows[p].text, b.offset);
                if r.start <= r.end {
                    rows[p].text.replace_range(r, "");
                }
                out.push(cmd.clone());
            }
            EditCmd::DeleteRange { .. } => {
                let tail = rows[q].text[byte_at(&rows[q].text, b.offset)..].to_owned();
                merge(&mut rows, p, q, a.offset, tail, &mut out);
                out.push(cmd.clone());
            }
            EditCmd::JoinWithPrevious { .. } => {
                if p < q {
                    let (keep, tail) = (rows[p].text.chars().count() as u32, rows[q].text.clone());
                    merge(&mut rows, p, q, keep, tail, &mut out);
                }
                out.push(cmd.clone());
            }
            EditCmd::SplitParagraph { .. } => split(md, &mut rows, p, a.offset, typed, &mut out)?,
            EditCmd::SetBlockKind { block, .. } => {
                let kind = to_kind(*block).ok_or_else(|| EngineError::new(ErrorCode::BadArgs, "제목 수준"))?;
                for l in p..=q {
                    if rows[l].kind == kind {
                        continue;
                    }
                    // 뒤 문단은 비어 있어도 본다(글이 들어오면 저장될 자리다).
                    if !rows[l].turnable() || rows.get(l + 1).is_some_and(|n| n.inner) {
                        return Err(denied());
                    }
                    rows[l].kind = kind;
                    chosen = true;
                }
                out.push(cmd.clone());
            }
            _ => return Err(unsupported()),
        }
    }
    if chosen && !can_save(md, &rows) {
        return Err(denied());
    }
    Ok(out)
}

/// 문단 `p`의 앞 `keep`글자와 문단 `q`의 남은 글 `tail`이 한 문단이 된다. 필요하면 종류 명령을 먼저 붙인다.
fn merge(rows: &mut Vec<Row>, p: usize, q: usize, keep: u32, tail: String, out: &mut Vec<EditCmd>) {
    let follow_tail = keep == 0 && !tail.is_empty() && rows[p].turnable();
    match rows[q].block().filter(|_| follow_tail && !rows[q].fixed) {
        Some(b) => {
            if rows[p].kind != rows[q].kind {
                out.push(set(p, b));
                rows[p].kind = rows[q].kind;
            }
        }
        // 앞 종류로 남는다. 본문·목록은 글자 모양이 같아 제목이 낄 때만 뒤 문단의 글자를 앞에 맞춘다(뒤 문단이 비었어도
        // 그 글자 모양이 앞 문단 끝에 붙는다).
        None if rows[p].kind != rows[q].kind && (rows[p].heading() || rows[q].heading()) => {
            out.push(set(q, rows[p].block().unwrap_or(BlockKind::Body)));
        }
        None => {}
    }
    let k = byte_at(&rows[p].text, keep);
    rows[p].text.truncate(k);
    rows[p].text.push_str(&tail);
    rows.drain(p + 1..=q);
}

/// 문단 나누기 하나를 푼다(머리 주석). `typed`: 사람이 친 Enter라 빈 항목이면 목록을 끝낸다.
fn split(md: &MdDoc, rows: &mut Vec<Row>, p: usize, offset: u32, typed: bool, out: &mut Vec<EditCmd>) -> Result<(), EngineError> {
    let cut = EditCmd::SplitParagraph { at: TextPos { offset, ..at(p) } };
    let k = byte_at(&rows[p].text, offset);
    let (head, tail) = (rows[p].text[..k].to_owned(), rows[p].text[k..].to_owned());
    let inner_next = rows.get(p + 1).is_some_and(|n| n.inner);
    let row = &rows[p];
    if row.fixed && row.inner && inner_next {
        // 목록 안 제목 뒤의 새 문단은 목록 밖으로 나가므로 딸린 글이 있으면 자리를 잃는다.
        return Err(denied());
    }
    if typed && matches!(row.kind, ParaKind::Item { .. }) && row.text.is_empty() && row.turnable() && !inner_next {
        let mut next = rows.clone();
        next[p].kind = ParaKind::Body;
        if can_save(md, &next) {
            *rows = next;
            out.push(set(p, BlockKind::Body));
            return Ok(());
        }
    }
    let mut new = row.new_after(tail);
    if row.heading() {
        let block = row.block().unwrap_or(BlockKind::Body);
        out.push(cut);
        if new.text.is_empty() {
            new.kind = ParaKind::Body;
            out.push(set(p + 1, BlockKind::Body));
        } else if head.is_empty() {
            // 위에 생긴 빈 문단이 원래 자리를 이어받지만 저장은 글이 같은 뒤 문단을 원래 조각으로 본다(`plan`).
            rows[p].kind = ParaKind::Body;
            (rows[p].inner, rows[p].fixed) = (false, false);
            out.push(set(p, BlockKind::Body));
            // 할 일은 없고 커서만 뒤 문단에 둔다.
            out.push(set(p + 1, block));
        }
    } else {
        out.push(cut);
    }
    rows[p].text = head;
    rows.insert(p + 1, new);
    Ok(())
}

/// 범위의 문단이 모두 종류를 바꿀 수 있고 같은 종류면 그 종류(`FormatState.block`).
pub(super) fn block_state(md: &MdDoc, engine: &DocEngine, a: &TextPos, b: &TextPos) -> Option<BlockKind> {
    if a.section != 0 || b.section != 0 || !a.cell.is_empty() || !b.cell.is_empty() {
        return None;
    }
    let rows = rows(md, engine);
    let (p, q) = (a.para.min(b.para) as usize, a.para.max(b.para) as usize);
    let picked = rows.get(p..=q)?;
    let first = picked.first()?.block()?;
    let same = picked.iter().all(|r| r.turnable() && r.kind == picked[0].kind);
    let nested = (p..=q).any(|l| rows.get(l + 1).is_some_and(|n| n.inner));
    (same && !nested).then_some(first)
}
