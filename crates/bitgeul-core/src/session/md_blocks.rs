//! 마크다운 편집 명령 풀기(W2): 화면이 보낸 편집 묶음을 엔진에 넣기 전에 보고, 제목·목록에 맞게 종류 명령(`SetBlockKind`)을
//! 끼워 돌려준다. 요청 하나가 되돌리기 한 묶음이므로 끼운 명령도 함께 되돌아간다. 판단이 화면과 핵심부에 나뉘지 않도록
//! Enter·합치기 뒤의 종류는 모두 여기서 정한다.
//!
//! - Enter(`SplitParagraph`): 제목 끝이면 새 문단은 본문이다. 제목 맨 앞이면 위에 생기는 빈 문단이 본문이다. 빈 목록
//!   항목(맨 위 목록)이면 나누지 않고 본문으로 바꾼다(그 Enter 하나만 온 묶음에서만). 그 밖(목록 항목, 제목 가운데)은 둘 다 같은 종류다.
//! - 합치기(`JoinWithPrevious`, 여러 문단 `DeleteRange`): 앞 문단의 종류를 따르고, 앞에 남는 글이 없으면 뒤 문단의 종류를
//!   따른다. 제목이 끼면 글자 크기가 섞이지 않게 합치기 전에 종류를 맞춘다.
//! - 글자 표시(W3, `FormatChars`의 굵게·기울임·취소선·코드): 문단 구조를 바꾸지 않는다. 표시가 든 문단을 고치는 묶음은 고친
//!   뒤의 글을 미리 만들어(`act`, 엔진이 하는 것과 같은 규칙) 그 문단만 적어 본다(`check_text`). 문서 전체를 파싱하지 않는다.
//! - 표나 그림이 든 문단: 글을 칠 수 없지만 지우는 범위 안에 통째로 들거나, 그 문단에서 Enter를 치거나(아래에 새 본문), 바로 아래 빈 문단을
//!   지울 수는 있다. 칸 안의 편집은 `md_cells.rs`가 본다.
//! - `SetBlockKind`: 범위의 문단이 모두 바꿀 수 있어야 한다(`Row::turnable`). 잠긴 조각이면 `PART_LOCKED`, 겹 목록·밑줄
//!   제목·딸린 글이 있는 항목이면 `MD_BLOCK_KIND`. 받기 전에 저장까지 미리 해 보고(`markdown::write_checked`) 적을 수
//!   없으면 거절한다. 그래서 받은 종류 바꾸기 때문에 저장이 막히지 않는다.

use std::collections::BTreeMap;

use crate::engine::journal::Origin;
use crate::engine::marks::apply_props;
use crate::engine::{DocEngine, EngineError, ParaKind};
use crate::markdown::{self, Grid, Mark, Rich};
use crate::protocol::{BlockKind, CharProps, EditCmd, ErrorCode, TextPos};

use super::source::{self, fill_blanks, plan, unsupported, MdDoc, MdPara};

/// 지금 문단 하나(명령을 따라 옮기며 본다).
#[derive(Clone)]
pub(super) struct Row {
    pub(super) origin: Origin,
    pub(super) text: Rich,
    /// 문단이 비었을 때 칠 글의 표시.
    pub(super) blank: Mark,
    /// 이 묶음이 글이나 종류를 바꿨다.
    pub(super) touched: bool,
    pub(super) kind: ParaKind,
    /// 고칠 수 있는 조각이거나 새 문단.
    pub(super) free: bool,
    /// 다른 항목에 딸린 문단(겹 항목, 이어지는 문단, 목록 안 제목·코드 따위). 앞 항목의 종류를 바꾸면 자리를 잃는다.
    inner: bool,
    /// 종류를 바꿀 수 없는 조각(밑줄로 그은 제목, 목록 안 제목).
    fixed: bool,
    /// 표가 든 문단이면 그 표. `free`는 늘 거짓이다.
    pub(super) grid: Option<Grid>,
    /// 그림이 든 문단이면 그 그림의 번호. `free`는 늘 거짓이다.
    pub(super) pic: Option<u16>,
    /// 고칠 수 있는 표나 그림인가.
    open: bool,
}

impl Row {
    /// 표를 넣거나 지운 뒤의 문단.
    pub(super) fn with_grid(mut self, grid: Option<Grid>) -> Row {
        (self.open, self.free) = (grid.is_some(), grid.is_none());
        self.grid = grid;
        self
    }

    /// 그림을 넣거나 지운 뒤의 문단.
    pub(super) fn with_pic(mut self, pic: Option<u16>) -> Row {
        (self.open, self.free) = (pic.is_some(), pic.is_none());
        self.pic = pic;
        self
    }

    /// 표나 그림이 차지한 문단인가.
    pub(super) fn holds(&self) -> bool {
        self.grid.is_some() || self.pic.is_some()
    }

    /// 글도 표도 그림도 없는 문단인가.
    pub(super) fn is_empty(&self) -> bool {
        !self.holds() && self.text.is_empty()
    }

    pub(super) fn body(self) -> Row {
        Row { kind: ParaKind::Body, inner: false, fixed: false, ..self }
    }

    /// 뒤에 생기는 빈 본문 문단.
    pub(super) fn blank_after(&self) -> Row {
        Row { kind: ParaKind::Body, inner: false, ..self.new_after(Rich::default()) }
    }

    pub(super) fn split_after(&mut self, offset: u32) -> Row {
        let tail = self.text.split_off(offset);
        self.new_after(tail)
    }

    /// 고칠 수 있는 표가 들었거나 고칠 수 있는 문단인가.
    pub(super) fn open(&self) -> bool {
        self.free || self.open
    }

    fn new_after(&self, text: Rich) -> Row {
        let inner = self.kind.list_depth().is_some_and(|d| d > 0 || matches!(self.kind, ParaKind::Follow { .. }));
        Row { origin: Origin::New, text, blank: self.blank, touched: true, kind: self.kind, free: true, inner, fixed: false, grid: None, pic: None, open: false }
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

impl From<&Row> for MdPara {
    fn from(r: &Row) -> MdPara {
        MdPara { origin: r.origin.clone(), text: r.text.clone(), kind: r.kind, grid: r.grid.clone(), pic: r.pic }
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

pub(super) fn rows(md: &MdDoc, engine: &DocEngine) -> Vec<Row> {
    let journal = engine.journal();
    (0..engine.top_count() as u32)
        .map(|p| {
            let (text, blank) = now(engine, &at(p as usize));
            let origin = journal.origin(0, p, &[]);
            let table = engine.has_table(p);
            let kind = engine.para_kind(p);
            let block = match &origin {
                Origin::Orig { para, cell } if cell.is_empty() && !md.frags.is_empty() => Some(*para as usize),
                _ => None,
            };
            let row = match block.filter(|b| *b < md.kinds.len()) {
                Some(b) => {
                    let (was, inner, fixed) = row_of(md, b);
                    let kind = if md.locked[b] { was } else { kind.unwrap_or(was) };
                    // 종류를 바꾼 원래 문단은 이제 딸린 문단이 아니다.
                    let (inner, fixed) = (inner && kind == was, fixed && kind == was);
                    Row { origin, text, blank, touched: false, kind, free: !md.locked[b], inner, fixed, grid: None, pic: None, open: false }
                }
                None => {
                    let free = matches!(origin, Origin::New) || md.frags.is_empty();
                    let kind = kind.unwrap_or(ParaKind::Body);
                    let row = Row { origin: Origin::New, text: Rich::default(), blank, touched: false, kind, free, inner: false, fixed: false, grid: None, pic: None, open: false };
                    Row { origin, touched: false, ..row.new_after(text) }
                }
            };
            if let Some(pic) = engine.md_picture(p) {
                let open = row.free;
                return Row { pic: Some(pic), open, free: false, ..row };
            }
            if !table {
                return row;
            }
            let grid = source::grid_at(md, engine, p, &row.origin);
            let open = row.free && grid.is_some();
            Row { grid, open, free: false, ..row }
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

/// 문단의 지금 글과, 비었을 때 칠 글의 표시. 조합 중인 임시 글은 뺀다(명령의 자리는 그 글이 없는 문서 기준이다).
pub(super) fn now(engine: &DocEngine, p: &TextPos) -> (Rich, Mark) {
    let mut text = engine.rich_at(p).unwrap_or_default();
    if let Some((at, len)) = engine.composition_span().filter(|(at, _)| at.section == 0 && at.para == p.para && at.cell == p.cell) {
        text.splice(at.offset, at.offset + len, &Rich::default());
    }
    (text, engine.empty_mark(p))
}

/// 문단 안 명령 하나(글자 `a..b`)를 그 문단의 글에 해 본다. 엔진의 결과와 같아야 한다(`engine/marks.rs`).
pub(super) fn act(text: &mut Rich, blank: &mut Mark, kind: ParaKind, cmd: &EditCmd, a: u32, b: u32) {
    let b = b.min(text.len());
    if a > b {
        return; // 엔진이 거절한다.
    }
    let with = |t: &str, m: &dyn Fn(usize) -> Mark| t.chars().enumerate().map(|(i, c)| (c, m(i))).collect::<Rich>();
    match cmd {
        EditCmd::InsertText { text: t, .. } => {
            let m = if text.is_empty() { *blank } else { text.typed_mark(a) };
            text.splice(a, a, &with(t, &|_| m));
        }
        EditCmd::ReplaceRange { text: t, .. } => {
            // 새 글자는 바꾼 글자의 표시를 자리대로 잇는다.
            let old: Vec<Mark> = text.marks().skip(a as usize).take((b - a) as usize).collect();
            text.splice(a, b, &with(t, &|i| old.get(i).or(old.last()).copied().unwrap_or_default()));
        }
        EditCmd::DeleteRange { .. } => {
            let first = text.marks().nth(a as usize).unwrap_or_default();
            text.splice(a, b, &Rich::default());
            if text.is_empty() {
                *blank = Mark { code: 0, link: 0, soft: false, ..first };
            }
        }
        EditCmd::FormatChars { props, .. } => {
            let heading = matches!(kind, ParaKind::Heading(_));
            text.update(a, b, |m| apply_props(m, props, heading));
        }
        _ => {}
    }
}

/// 묶음이 건드린 글 하나.
struct Tried {
    text: Rich,
    blank: Mark,
    /// 표 칸이면 None.
    kind: Option<ParaKind>,
}

/// 이 글을 그 종류의 문단으로 적을 수 있는가. 표시도 줄 나눔도 없는 글은 늘 적을 수 있고, 줄 나눔뿐인 글은 빈 문단처럼 적지 않는다.
fn check_text(md: &MdDoc, kind: ParaKind, text: &Rich) -> Result<(), EngineError> {
    if text.is_void() || (text.is_plain() && !text.has_breaks()) || markdown::writable(kind, &text.tidy(), &md.links()) {
        Ok(())
    } else {
        Err(unsupported())
    }
}

/// 문단 수가 그대로인 묶음을 건드린 문단에만 해 본다.
pub(super) struct Trial<'a> {
    md: &'a MdDoc,
    engine: &'a DocEngine,
    /// 최상위 문단과 칸 번호마다.
    paras: BTreeMap<(u32, Option<u32>), Tried>,
}

impl<'a> Trial<'a> {
    pub(super) fn new(md: &'a MdDoc, engine: &'a DocEngine) -> Self {
        Trial { md, engine, paras: BTreeMap::new() }
    }

    /// 자리는 부르는 쪽이 본 것이다(`source::need`).
    pub(super) fn act(&mut self, cmd: &EditCmd, a: &TextPos, b: &TextPos) {
        for p in a.para..=b.para {
            let engine = self.engine;
            let t = self.paras.entry((p, a.cell.first().map(|c| c.cell))).or_insert_with(|| {
                let (text, blank) = now(engine, &TextPos { para: p, ..a.clone() });
                Tried { text, blank, kind: a.cell.is_empty().then(|| engine.para_kind(p).unwrap_or(ParaKind::Body)) }
            });
            let from = if p == a.para { a.offset } else { 0 };
            let to = if p == b.para { b.offset } else { u32::MAX };
            act(&mut t.text, &mut t.blank, t.kind.unwrap_or(ParaKind::Body), cmd, from, to);
        }
    }

    pub(super) fn check(&self) -> Result<(), EngineError> {
        self.paras.values().try_for_each(|t| match t.kind {
            Some(kind) => check_text(self.md, kind, &t.text),
            None if markdown::writable_cell(&t.text.tidy(), &self.md.links()) => Ok(()),
            None => Err(unsupported()),
        })
    }
}

/// 이 묶음에 문단 구조를 바꾸는 명령이 있는가. 없으면(글자 치기) 문단을 훑지 않는다.
pub(super) fn is_structural(cmd: &EditCmd) -> bool {
    match cmd {
        EditCmd::SplitParagraph { .. } | EditCmd::JoinWithPrevious { .. } | EditCmd::SetBlockKind { .. } => true,
        EditCmd::DeleteRange { from, to } => from.para != to.para,
        // 할 일의 상자는 뒤 글의 표시를 떼어야 상자다(`plain_check`).
        EditCmd::InsertText { at, text } => at.cell.is_empty() && at.offset == 0 && is_check(text),
        _ => false,
    }
}

/// 지금 문단들을 저장까지 해 볼 수 있는가. 종류를 정했는데 비어 있는 문단은 글이 들어올 자리이므로 채워서 본다.
pub(super) fn can_save(md: &MdDoc, rows: &[Row]) -> bool {
    let paras: Vec<_> = rows.iter().map(MdPara::from).collect();
    plan(md, &fill_blanks(md, &paras, "가"), None).is_ok_and(|e| markdown::write_checked(&md.map, &e).is_ok())
}

/// 지금 문단들을 저장 길 그대로 써 본 파일의 지도. 저장되지 않으면 `None`.
pub(super) fn try_save(md: &MdDoc, rows: &[Row]) -> Option<markdown::SourceMap> {
    let paras: Vec<_> = rows.iter().map(MdPara::from).collect();
    source::write_paras(md, &paras, None).ok().map(|done| done.1)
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
            | EditCmd::FormatChars { start: a, end: b, .. }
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
        // 표나 그림이 든 문단에 해도 되는 일(머리 주석).
        let whole = |l: usize| match cmd {
            EditCmd::DeleteRange { .. } => p < l && l < q,
            EditCmd::SplitParagraph { .. } => true,
            EditCmd::JoinWithPrevious { .. } => l == p && p < q && rows[q].is_empty(),
            _ => false,
        };
        if let Some(l) = (p..=q).find(|l| !(rows[*l].free || rows[*l].open && whole(*l))) {
            return Err(EngineError::part_locked(0, l as u32));
        }
        match cmd {
            EditCmd::DeleteRange { .. } if p != q => {
                let tail = rows[q].text.split_off(b.offset);
                merge(&mut rows, p, q, a.offset, tail, &mut out);
                out.push(cmd.clone());
            }
            EditCmd::JoinWithPrevious { .. } if rows[p].holds() => {
                rows.remove(q);
                out.push(cmd.clone());
            }
            EditCmd::SplitParagraph { .. } if rows[p].holds() => {
                rows.insert(p + 1, rows[p].blank_after());
                out.push(cmd.clone());
            }
            EditCmd::JoinWithPrevious { .. } => {
                if p < q {
                    let (keep, tail) = (rows[p].text.len(), rows[q].text.clone());
                    merge(&mut rows, p, q, keep, tail, &mut out);
                }
                out.push(cmd.clone());
            }
            // 할 일에서 Enter: 새 항목도 할 일이다. 상자만 있는 항목이면 상자를 지우고 빈 항목의 Enter와 같이 목록을 끝낸다.
            EditCmd::SplitParagraph { .. } if typed && a.offset >= 2 && has_check(&rows[p]) => {
                if rows[p].text.len() == 2 {
                    rows[p].text = Rich::default();
                    rows[p].touched = true;
                    out.push(EditCmd::DeleteRange { from: at(p), to: TextPos { offset: 2, ..at(p) } });
                    split(md, &mut rows, p, 0, typed, &mut out)?;
                } else {
                    let bare = rows[p].text.is_plain();
                    split(md, &mut rows, p, a.offset, typed, &mut out)?;
                    let text = format!("{} ", markdown::CHECKS[0].0);
                    let add = EditCmd::InsertText { at: at(p + 1), text };
                    let row = &mut rows[p + 1];
                    act(&mut row.text, &mut row.blank, row.kind, &add, 0, 0);
                    out.push(add);
                    // 앞 글의 굵게 따위가 상자에 옮으면 상자로 적을 수 없다.
                    if !bare {
                        plain_check(row, p + 1, &mut out);
                    }
                }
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
                    rows[l].touched = true;
                    chosen = true;
                }
                out.push(cmd.clone());
            }
            // 한 문단 안의 글자 고치기와 글자 표시. 여러 문단에 걸친 바꾸기는 엔진이 거절한다.
            _ => {
                for (l, row) in rows.iter_mut().enumerate().take(q + 1).skip(p) {
                    let (from, to) = (if l == p { a.offset } else { 0 }, if l == q { b.offset } else { u32::MAX });
                    act(&mut row.text, &mut row.blank, row.kind, cmd, from, to);
                    row.touched = true;
                }
                out.push(cmd.clone());
                // 할 일로 만들며 넣은 상자가 뒤 글의 굵게 따위를 이으면 상자로 적을 수 없다.
                if matches!(cmd, EditCmd::InsertText { text, .. } if a.offset == 0 && is_check(text)) && !rows[p].text.is_plain() {
                    plain_check(&mut rows[p], p, &mut out);
                }
            }
        }
    }
    for row in rows.iter().filter(|r| r.touched) {
        check_text(md, row.kind, &row.text)?;
    }
    if chosen && !can_save(md, &rows) {
        return Err(denied());
    }
    Ok(out)
}

/// 확인 상자와 빈칸뿐인 글인가.
fn is_check(text: &str) -> bool {
    markdown::CHECKS.iter().any(|k| text.strip_prefix(k.0) == Some(" "))
}

/// 문단 `p` 앞의 상자와 빈칸에서 글자 표시를 뗀다.
fn plain_check(row: &mut Row, p: usize, out: &mut Vec<EditCmd>) {
    let props = CharProps { bold: Some(false), italic: Some(false), strike: Some(false), ..CharProps::default() };
    let clear = EditCmd::FormatChars { start: at(p), end: TextPos { offset: 2, ..at(p) }, props };
    act(&mut row.text, &mut row.blank, row.kind, &clear, 0, 2);
    out.push(clear);
}

/// 확인 상자로 시작하는 목록 항목인가.
fn has_check(row: &Row) -> bool {
    let mut chars = row.text.chars().map(|c| c.0);
    matches!(row.kind, ParaKind::Item { .. }) && chars.next().is_some_and(|c| markdown::CHECKS.iter().any(|k| k.0 == c)) && chars.next() == Some(' ')
}

/// 문단 `p`의 앞 `keep`글자와 문단 `q`의 남은 글 `tail`이 한 문단이 된다. 필요하면 종류 명령을 먼저 붙인다.
fn merge(rows: &mut Vec<Row>, p: usize, q: usize, keep: u32, tail: Rich, out: &mut Vec<EditCmd>) {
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
    rows[p].text.splice(keep, u32::MAX, &tail);
    rows[p].touched = true;
    rows.drain(p + 1..=q);
}

/// 문단 나누기 하나를 푼다(머리 주석). `typed`: 사람이 친 Enter라 빈 항목이면 목록을 끝낸다.
fn split(md: &MdDoc, rows: &mut Vec<Row>, p: usize, offset: u32, typed: bool, out: &mut Vec<EditCmd>) -> Result<(), EngineError> {
    let cut = EditCmd::SplitParagraph { at: TextPos { offset, ..at(p) } };
    let mut head = rows[p].text.clone();
    let tail = head.split_off(offset);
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
    rows[p].touched = true;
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

/// 문단 `p`의 `offset`자리에 표나 그림이 차지할 빈 본문 문단을 만드는 명령과 그 문단의 번호. 빈 문단이면 그 문단을 쓰고, 글 가운데면 나누고 그 사이에 둔다.
pub(super) fn room_for_block(rows: &mut Vec<Row>, p: usize, offset: u32) -> (Vec<EditCmd>, usize) {
    let cut = |para: usize, offset: u32| EditCmd::SplitParagraph { at: TextPos { offset, ..at(para) } };
    let mut out = Vec::new();
    let mut k = p;
    if rows[p].holds() {
        out.push(cut(p, offset));
        rows.insert(p + 1, rows[p].blank_after());
        k = p + 1;
    } else if !rows[p].is_empty() {
        let tail = rows[p].split_after(offset);
        rows[p].touched = true;
        out.push(cut(p, offset));
        rows.insert(p + 1, tail);
        // 맨 앞이면 앞에 생긴 빈 문단을 쓰고, 끝이면 뒤에 생긴 것을 쓴다. 가운데면 하나 더 나눈다.
        if !rows[p].is_empty() {
            k = p + 1;
            if !rows[k].is_empty() {
                let blank = rows[k].new_after(Rich::default());
                out.push(cut(k, 0));
                rows.insert(k, blank);
            }
        }
    }
    if rows[k].kind != ParaKind::Body {
        out.push(set(k, BlockKind::Body));
    }
    (out, k)
}
