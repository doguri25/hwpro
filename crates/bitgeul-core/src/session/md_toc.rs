//! 마크다운의 차례(`EditCmd::MakeToc`): 만들기와 새로 고치기를 여느 편집 명령으로 푼다. 명령이 한 요청이므로 되돌리기 한 번이다.
//!
//! - 차례는 제목으로 가는 링크만 든 겹 글머리표 목록(`- [제목 글](#이름)`)이다. 표시용 주석이나 쪽 번호는 없다.
//! - 깊이는 제목의 겹침으로 센다: 건너뛴 수준은 한 단계만 들어간다. 맨 앞의 제목이 하나뿐인 1수준이면 문서의 이름이라 뺀다.
//! - **있던 차례**는 글로 알아본다: 이어진 목록의 항목이 모두 `#…` 링크 하나뿐이고, 그 절반 이상이 지금 제목의 이름이나 글과 같다.
//!   새로 고칠 때는 달라진 줄만 고치고(가장 긴 같은 줄들은 건드리지 않는다), 그렇게 적을 수 없으면 목록을 통째로 새로 쓴다.
//! - 적을 수 있는지는 엔진에 넣기 전에 뒤의 모습으로 저장까지 해 본다(`md_blocks::can_save`).

use crate::engine::journal::Origin;
use crate::engine::{DocEngine, EngineError, ParaKind};
use crate::markdown::{link_address, link_tail};
use crate::protocol::{BlockKind, CharProps, EditCmd, ErrorCode, TextPos};

use super::md_blocks::{self, Row};
use super::md_links;
use super::source::{unsupported, MdDoc};

/// 묻지 않았을 때 담는 수준.
const DEPTH: u8 = 3;

/// 차례에 놓일 줄 하나가 될 제목.
#[derive(Clone)]
struct Entry {
    /// 1부터.
    depth: u8,
    text: String,
    slug: String,
}

/// 문서의 제목 모두를 차례의 깊이와 함께. 문서의 이름은 뺀다.
fn entries(md: &MdDoc, engine: &DocEngine) -> Vec<Entry> {
    let heads = md_links::headings(md, engine);
    let title = heads.first().is_some_and(|h| h.level == 1) && heads.iter().filter(|h| h.level == 1).count() == 1;
    let mut open: Vec<u8> = Vec::new();
    let one = |h: md_links::Heading| {
        open.retain(|l| *l < h.level);
        open.push(h.level);
        Entry { depth: open.len() as u8, text: h.text, slug: h.slug }
    };
    let mut out: Vec<Entry> = heads.into_iter().skip(usize::from(title)).map(one).collect();
    // 이름이 빈 제목(기호뿐)은 가리킬 수 없다.
    out.retain(|e| !e.slug.is_empty());
    out
}

fn is_list(kind: ParaKind) -> bool {
    kind.list_depth().is_some()
}

/// 저장되지 않는 빈 문단.
fn unseen(row: &Row) -> bool {
    row.is_empty() && row.kind == ParaKind::Body
}

/// 원문의 목록 번호(기호가 바뀌면 다른 목록이다). 새 문단은 모른다.
fn list_of(md: &MdDoc, row: &Row) -> Option<u32> {
    match &row.origin {
        Origin::Orig { para, cell } if cell.is_empty() => md.map.block_list().get(*para as usize)?.list,
        _ => None,
    }
}

/// 항목이 `#…` 링크 하나뿐이면 (가리키는 이름, 링크 원문).
fn link_of(links: &[String], row: &Row) -> Option<(String, String)> {
    if !matches!(row.kind, ParaKind::Item { ordered: false, .. }) || !row.free || row.holds() {
        return None;
    }
    let mut marks = row.text.marks().map(|m| m.link);
    let n = marks.next().filter(|n| *n > 0)?;
    if marks.any(|m| m != n) {
        return None;
    }
    let tail = links.get(usize::from(n) - 1)?;
    let address = link_address(tail)?;
    let name = address.strip_prefix('#')?;
    Some((crate::link::unescaped(name).unwrap_or_else(|| name.to_owned()), tail.clone()))
}

/// 이어진 목록들(빈 문단은 건너뛴다). 맨 위 항목에서 글머리표·번호가 바뀌거나 원문의 목록이 바뀌면 다른 목록이다.
fn lists(md: &MdDoc, rows: &[Row]) -> Vec<Vec<usize>> {
    let mut out: Vec<Vec<usize>> = Vec::new();
    // 열린 목록의 (번호 목록인가, 원문 목록).
    let mut open: Option<(bool, Option<u32>)> = None;
    for (i, row) in rows.iter().enumerate() {
        if unseen(row) {
            continue;
        }
        if !is_list(row.kind) {
            open = None;
            continue;
        }
        let top = matches!(row.kind, ParaKind::Item { depth: 0, .. }).then(|| (matches!(row.kind, ParaKind::Item { ordered: true, .. }), list_of(md, row)));
        let joins = match (open, top) {
            (None, _) => false,
            (Some(_), None) => true,
            (Some((o, a)), Some((p, b))) => o == p && (a.is_none() || b.is_none() || a == b),
        };
        match out.last_mut() {
            Some(list) if joins => list.push(i),
            _ => out.push(vec![i]),
        }
        if let Some((ordered, id)) = top {
            open = Some((ordered, id.or(open.filter(|_| joins).and_then(|o| o.1))));
        } else if open.is_none() {
            open = Some((false, None));
        }
    }
    out
}

/// 있던 차례 하나: 문단들과, 목록이 겹친 깊이(1부터).
struct Old {
    paras: Vec<usize>,
    depth: u8,
}

fn old_tocs(md: &MdDoc, rows: &[Row], all: &[Entry]) -> Vec<Old> {
    let links = md.links();
    let old = |paras: Vec<usize>| {
        let mut hits = 0;
        for &p in &paras {
            let (name, _) = link_of(&links, &rows[p])?;
            let text = &rows[p].text.text;
            hits += usize::from(all.iter().any(|e| e.slug == name || e.text == *text));
        }
        // 제목의 이름이 바뀌어도 담던 깊이가 줄지 않게, 깊이는 목록의 모습에서 읽는다.
        let depth = paras.iter().filter_map(|&p| rows[p].kind.list_depth()).max().map_or(1, |d| d + 1);
        (hits > 0 && hits * 2 >= paras.len()).then_some(Old { paras, depth })
    };
    lists(md, rows).into_iter().filter_map(old).collect()
}

fn at(para: usize, offset: u32) -> TextPos {
    TextPos { section: 0, para: para as u32, offset, cell: vec![] }
}

/// 명령을 만들며 뒤의 문단 모습을 함께 만든다.
struct Plan<'a> {
    md: &'a MdDoc,
    rows: Vec<Row>,
    cmds: Vec<EditCmd>,
}

fn item(depth: u8) -> (BlockKind, ParaKind) {
    let d = depth - 1;
    (BlockKind::Nested(d), ParaKind::Item { depth: d, ordered: false })
}

impl Plan<'_> {
    fn len(&self, p: usize) -> u32 {
        self.rows[p].text.len()
    }

    fn run(&mut self, p: usize, cmd: EditCmd) {
        let row = &mut self.rows[p];
        let (a, b) = match &cmd {
            EditCmd::InsertText { at, .. } => (at.offset, at.offset),
            EditCmd::ReplaceRange { start, end, .. } | EditCmd::FormatChars { start, end, .. } => (start.offset, end.offset),
            _ => (0, 0),
        };
        md_blocks::act(&mut row.text, &mut row.blank, row.kind, &cmd, a, b);
        row.touched = true;
        self.cmds.push(cmd);
    }

    fn kind(&mut self, p: usize, depth: u8) {
        let (block, kind) = item(depth);
        if self.rows[p].kind != kind {
            self.rows[p].kind = kind;
            self.rows[p].touched = true;
            self.cmds.push(EditCmd::SetBlockKind { start: at(p, 0), end: at(p, 0), block });
        }
    }

    /// 문단 `p`를 `#이름` 링크로. `was`는 있던 링크의 원문(제목을 지킨다). `plain`이면 굵게 따위를 뗀다.
    fn link(&mut self, p: usize, slug: &str, was: &str, plain: bool) -> Result<(), EngineError> {
        let tail = link_tail(&format!("#{slug}"), was).ok_or_else(unsupported)?;
        let link = self.md.link_number(tail).ok_or_else(unsupported)?;
        let off = plain.then_some(false);
        let props = CharProps { link: Some(link), bold: off, italic: off, strike: off, code: off, ..CharProps::default() };
        let cmd = EditCmd::FormatChars { start: at(p, 0), end: at(p, self.len(p)), props };
        self.run(p, cmd);
        Ok(())
    }

    /// 빈 문단 `p`를 항목으로 채운다.
    fn fill(&mut self, p: usize, e: &Entry) -> Result<(), EngineError> {
        self.kind(p, e.depth);
        self.run(p, EditCmd::InsertText { at: at(p, 0), text: e.text.clone() });
        self.link(p, &e.slug, "", true)
    }

    /// 문단 `p`의 `offset`에서 나눠 뒤에 빈 문단을 만든다.
    fn open_after(&mut self, p: usize, offset: u32) {
        self.cmds.push(EditCmd::SplitParagraph { at: at(p, offset) });
        let new = self.rows[p].blank_after();
        self.rows.insert(p + 1, new);
    }

    /// 문단 `p` 뒤(`None`이면 문서 맨 앞)에 항목들을 차례로 넣는다.
    fn insert(&mut self, p: Option<usize>, entries: &[Entry]) -> Result<(), EngineError> {
        let Some(mut p) = p else {
            // 맨 앞: 거꾸로, 첫 문단 앞을 나눠 가며 채운다.
            for e in entries.iter().rev() {
                self.open_after(0, 0);
                self.rows.swap(0, 1);
                self.fill(0, e)?;
            }
            return Ok(());
        };
        for e in entries {
            self.open_after(p, self.len(p));
            p += 1;
            self.fill(p, e)?;
        }
        Ok(())
    }

    fn remove(&mut self, p: usize) {
        let before = p.checked_sub(1).filter(|q| !self.rows[*q].holds() || p + 1 == self.rows.len());
        let (from, to) = match before {
            Some(q) => (at(q, self.len(q)), at(p, self.len(p))),
            None => (at(p, 0), at(p + 1, 0)),
        };
        self.cmds.push(EditCmd::DeleteRange { from, to });
        self.rows.remove(p);
    }

    /// 있던 항목 `p`를 `e`로 고친다. 같은 것은 건드리지 않는다.
    fn change(&mut self, p: usize, e: &Entry) -> Result<(), EngineError> {
        let (name, tail) = link_of(&self.md.links(), &self.rows[p]).ok_or_else(unsupported)?;
        let text = self.rows[p].text.text.clone();
        if text != e.text {
            let end = at(p, self.len(p));
            self.run(p, EditCmd::ReplaceRange { start: at(p, 0), end, text: e.text.clone(), expect: text.clone() });
        }
        if text != e.text || name != e.slug {
            self.link(p, &e.slug, &tail, false)?;
        }
        self.kind(p, e.depth);
        Ok(())
    }

    fn same(&self, p: usize, e: &Entry) -> bool {
        self.rows[p].kind == item(e.depth).1 && self.rows[p].text.text == e.text && link_of(&self.md.links(), &self.rows[p]).is_some_and(|l| l.0 == e.slug)
    }

    /// 있던 차례 `old`를 `want`로. 그대로인 줄(가장 긴 공통 차례)은 두고, 그 사이를 짝지어 고치고 남는 것을 넣거나 지운다.
    fn mend(&mut self, old: &[usize], want: &[Entry]) -> Result<(), EngineError> {
        let (n, m) = (old.len(), want.len());
        let mut best = vec![vec![0u32; m + 1]; n + 1];
        for i in (0..n).rev() {
            for j in (0..m).rev() {
                best[i][j] = if self.same(old[i], &want[j]) { best[i + 1][j + 1] + 1 } else { best[i + 1][j].max(best[i][j + 1]) };
            }
        }
        let mut kept = Vec::new();
        let (mut i, mut j) = (0, 0);
        while i < n && j < m {
            if self.same(old[i], &want[j]) {
                kept.push((i, j));
                (i, j) = (i + 1, j + 1);
            } else if best[i + 1][j] >= best[i][j + 1] {
                i += 1;
            } else {
                j += 1;
            }
        }
        kept.push((n, m));
        // 사이마다 뒤에서부터 고친다: 앞 문단의 번호가 그대로다.
        for k in (0..kept.len()).rev() {
            let (a, b) = k.checked_sub(1).map_or((0, 0), |k| (kept[k].0 + 1, kept[k].1 + 1));
            let (olds, news) = (&old[a..kept[k].0], &want[b..kept[k].1]);
            let pairs = olds.len().min(news.len());
            if news.len() > pairs {
                // 앞 줄(짝지은 것이나 그대로인 것) 뒤에, 없으면 첫 항목 앞 문단 뒤에.
                let after = (a + pairs).checked_sub(1).map(|i| old[i]).or_else(|| old[0].checked_sub(1));
                self.insert(after, &news[pairs..])?;
            }
            for &p in olds[pairs..].iter().rev() {
                self.remove(p);
            }
            for x in (0..pairs).rev() {
                self.change(olds[x], &news[x])?;
            }
        }
        Ok(())
    }
}

/// 고침을 받은 뒤 커서를 둘 자리. 빈 글 넣기는 아무것도 바꾸지 않는다.
fn put_caret(pos: TextPos) -> EditCmd {
    EditCmd::InsertText { at: pos, text: String::new() }
}

/// `MakeToc` 하나를 푼다.
pub(super) fn expand(md: &MdDoc, engine: &DocEngine, caret: &TextPos, depth: Option<u8>, refresh: bool) -> Result<Vec<EditCmd>, EngineError> {
    crate::engine::toc_precheck(caret, depth, refresh)?;
    let rows = md_blocks::rows(md, engine);
    let p = caret.para as usize;
    if caret.section != 0 || p >= rows.len() {
        return Err(EngineError::bad_position());
    }
    let all = entries(md, engine);
    let olds = old_tocs(md, &rows, &all);
    let old = match olds.iter().find(|o| caret.cell.is_empty() && o.paras.contains(&p)) {
        None if refresh => Some(olds.first().ok_or_else(|| EngineError::new(ErrorCode::NoToc, "차례로 보이는 목록이 없음"))?),
        old => old,
    };
    let limit = depth.unwrap_or(old.map_or(DEPTH, |o| o.depth));
    let want: Vec<Entry> = all.into_iter().filter(|e| e.depth <= limit).collect();
    if old.is_none() && is_list(rows[p].kind) {
        return Err(EngineError::not_editable());
    }
    if want.is_empty() {
        return Err(EngineError::new(ErrorCode::NoHeadings, "제목이 없음"));
    }
    let Some(old) = old else { return lay(md, rows, p, &want) };
    let (first, last) = (old.paras[0], *old.paras.last().unwrap_or(&old.paras[0]));
    let mut plan = Plan { md, rows: rows.clone(), cmds: Vec::new() };
    plan.mend(&old.paras, &want)?;
    if plan.cmds.is_empty() {
        return Ok(vec![put_caret(caret.clone())]);
    }
    if !md_blocks::can_save(md, &plan.rows) {
        // 남긴 줄의 들여쓰기 따위가 맞지 않는다: 새 목록을 뒤에 넣고 옛 줄을 지운다.
        plan = Plan { md, rows: rows.clone(), cmds: Vec::new() };
        plan.insert(Some(last), &want)?;
        old.paras.iter().rev().for_each(|&p| plan.remove(p));
        if !md_blocks::can_save(md, &plan.rows) {
            return Err(unsupported());
        }
    }
    let mut to = caret.clone();
    if p > last {
        to.para = (p + plan.rows.len() - rows.len()) as u32;
    } else if caret.cell.is_empty() && p >= first {
        to = at(first, 0);
    }
    plan.cmds.push(put_caret(to));
    Ok(plan.cmds)
}

/// 새 차례를 커서 문단 `p`의 뒤에(빈 문단이면 그 자리에) 넣는다.
fn lay(md: &MdDoc, rows: Vec<Row>, p: usize, want: &[Entry]) -> Result<Vec<EditCmd>, EngineError> {
    let here = rows[p].is_empty() && rows[p].free;
    if !here && !rows[p].open() {
        return Err(EngineError::part_locked(0, p as u32));
    }
    // 글머리표 목록 바로 옆에 두면 다시 읽을 때 한 목록이 되어 차례를 알아볼 수 없다.
    let joins = |r: &&Row| is_list(r.kind) && !matches!(r.kind, ParaKind::Item { depth: 0, ordered: true });
    let before = rows[..p + usize::from(!here)].iter().rev().find(|r| !unseen(r));
    let after = rows[p + 1..].iter().find(|r| !unseen(r));
    if before.iter().chain(&after).any(joins) {
        return Err(EngineError::not_editable());
    }
    let mut plan = Plan { md, rows, cmds: Vec::new() };
    let end = if here {
        plan.fill(p, &want[0])?;
        plan.insert(Some(p), &want[1..])?;
        p + want.len()
    } else {
        plan.insert(Some(p), want)?;
        p + want.len() + 1
    };
    if !md_blocks::can_save(md, &plan.rows) {
        return Err(unsupported());
    }
    let caret = if end < plan.rows.len() { at(end, 0) } else { at(end - 1, plan.len(end - 1)) };
    plan.cmds.push(put_caret(caret));
    Ok(plan.cmds)
}
