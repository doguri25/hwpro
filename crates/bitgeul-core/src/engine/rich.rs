//! 서식까지 붙이기(`doc_copy_rich`, `EditCmd::PasteRich`).
//!
//! 고른 글을 문단마다 (글 토막, 글자 모양)들과 문단 모양으로 기억했다가([`Clip`]) 글 넣기·문단 나누기·모양 명령으로 풀어 넣는다. 모양은
//! [`Brush`]라 다른 문서에도 입히고, 복사한 문서를 닫아도 된다. 되돌리기 기록에는 푼 명령이 남으므로 다시 하기는 기억에 기대지 않는다.
//!
//! - **문단 모양은 붙인 글뿐인 문단에만 입힌다.** 앞이나 뒤에 원래 글이나 개체가 남은 문단은 그것의 모양을 지킨다. 그래서 빈 문단에
//!   붙이면 첫 문단도, 글 가운데에 여러 문단을 붙이면 사이의 문단만 복사한 모양이 된다. 한 문단의 일부만 복사한 것은 글자 모양만 옮긴다.
//! - 글자 모양은 붙인 글에만 입힌다. rhwp에서 친 글은 앞 글자의 모양을 물려받으므로, 붙인 바로 뒤에 치는 글에는 붙이기 전 그 자리의
//!   모양을 입힌다([`NextLook`]).
//! - 표·그림·각주와 필드의 껍데기는 옮기지 않고 센다([`Dropped`]). 필드는 보이는 글이 남는다. 문단 안 줄 나눔은 줄 나눔으로 넣는다.

use std::collections::HashMap;
use std::sync::Arc;

use rhwp::model::control::Control;
use rhwp::DocumentCore;

use super::edit::{self, LINE_BREAK};
use super::error::EngineError;
use super::format::{self, leaf, with_leaf};
use super::{brush, slot, zone, Brush, DocEngine};
use crate::protocol::{CharProps, Dropped, EditCmd, ErrorCode, ParaProps, TextPos, RICH_TEXT_MAX};

/// 기억한 글. 화면에는 가지 않는다(`EditCmd::PasteRich`의 숨은 값).
#[derive(Debug, Clone)]
pub struct Rich {
    clip: Arc<Clip>,
    /// 복사한 그 문서에 붙이는가.
    here: bool,
}

impl PartialEq for Rich {
    fn eq(&self, o: &Self) -> bool {
        self.here == o.here && Arc::ptr_eq(&self.clip, &o.clip)
    }
}

impl Eq for Rich {}

impl Rich {
    /// 다른 문서에 붙일 것.
    pub fn away(&self) -> Rich {
        Rich { here: false, ..self.clone() }
    }

    fn brush(&self, b: &Brush) -> Brush {
        if self.here { b.clone() } else { b.away() }
    }
}

#[derive(Debug)]
struct Clip {
    paras: Vec<ClipPara>,
    /// 문단 하나의 일부다: 문단 모양을 옮기지 않는다.
    part: bool,
}

#[derive(Debug)]
struct ClipPara {
    /// 글 토막과 그 글자 모양(글의 차례). 글이 없는 문단이면 빈 토막 하나다.
    runs: Vec<(String, Brush)>,
    /// 고른 끝이 이 문단의 맨 앞이면 이 문단의 것은 아무것도 고르지 않은 것이라 `None`이다.
    look: Option<Brush>,
}

/// 붙인 바로 뒤에 치는 글의 모양: 그 자리와, 붙이기 전 그 자리의 모양.
#[derive(Debug, Clone)]
pub(crate) struct NextLook {
    pub at: TextPos,
    pub brush: Brush,
}

/// 붙인 뒤의 글 고치기 묶음이 물려받은 [`NextLook`].
#[derive(Debug, Clone)]
pub(crate) struct Carry {
    pub look: NextLook,
    /// 그 자리를 떠나지 않았는가: 커서가 그 자리에 있거나, 거기에 방금 단 각주를 이어 쓰고 있다. 다른 데서 쓰다가 돌아온 것이면 그 자리에
    /// 치는 글은 여느 자리처럼 앞 글자의 모양을 잇는다.
    pub stays: bool,
}

/// 나누어도 글과 함께 가지 않는 것(구역 정의, 머리말, 책갈피 따위)이 아닌 개체인가. 그런 개체가 있는 문단은 원래 것이 남은 문단이다.
fn is_content(c: &Control) -> bool {
    edit::is_split_movable(c)
}

/// 옮기지 않는 컨트롤을 센다. 구역·단 정의, 머리말, 책갈피처럼 글에 보이지 않는 것과 글자로 남는 번호는 세지 않는다.
fn drop_one(d: &mut Dropped, c: &Control) {
    let n = match c {
        Control::Table(_) => &mut d.tables,
        Control::Picture(_) => &mut d.pictures,
        Control::Footnote(_) | Control::Endnote(_) => &mut d.notes,
        Control::Field(_) => &mut d.fields,
        Control::AutoNumber(_) => return,
        _ if edit::is_split_movable(c) => &mut d.others,
        _ => return,
    };
    *n += 1;
}

/// 넣을 수 있는 글자인가(`edit::precheck`와 같다). 개체의 자리표도 뺀다.
fn plain(c: char) -> bool {
    (!c.is_control() || c == '\t' || c == '\n') && c != '\u{FFFC}'
}

impl NextLook {
    /// 이 자리와 그 앞을 그대로 두는 글 고치기인가(치기, 나누기, 지우기, 합치기, 각주 넣고 지우기). `k`는 묶음 안의 차례다: 모양 명령은 넣은
    /// 글에 붙은 것만 온다.
    pub fn survives(&self, k: usize, cmd: &EditCmd) -> bool {
        let start = edit::start_pos(cmd);
        match cmd {
            // 이 자리가 문단 맨 앞이면 앞 문단에 붙어 사라진다.
            EditCmd::JoinWithPrevious { .. } => self.depth(&start).is_some_and(|(p, _)| p > leaf(&self.at)),
            EditCmd::InsertText { .. }
            | EditCmd::InsertTextAfter { .. }
            | EditCmd::SplitParagraph { .. }
            | EditCmd::PageBreak { .. }
            | EditCmd::DeleteRange { .. }
            | EditCmd::MakeNote { .. }
            | EditCmd::DropNote { .. }
            | EditCmd::MakeEndnote { .. }
            | EditCmd::DropEndnote { .. } => self.is_behind(&start),
            EditCmd::FormatChars { .. } => k > 0 && self.is_behind(&start),
            _ => false,
        }
    }

    /// `p`가 이 자리의 문단에 달린 것(각주 따위) 안이면 그 컨트롤 순번.
    pub fn hung(&self, p: &TextPos) -> Option<u32> {
        self.depth(p).filter(|(para, _)| *para == leaf(&self.at)).and_then(|_| Some(p.cell.get(self.at.cell.len())?.control))
    }

    fn is_behind(&self, p: &TextPos) -> bool {
        self.depth(p).is_some_and(|(para, inside)| (para, inside || p.offset >= self.at.offset) >= (leaf(&self.at), true))
    }

    /// `p`가 이 자리와 같은 그릇의 문단이나 그 문단에 달린 것(각주, 칸) 안이면 그 문단 번호와 달린 것 안인가.
    fn depth(&self, p: &TextPos) -> Option<(u32, bool)> {
        let n = self.at.cell.len();
        let same = TextPos { offset: 0, cell: p.cell.get(..n)?.to_vec(), ..p.clone() };
        (with_leaf(&same, leaf(&self.at), self.at.offset) == self.at).then(|| (leaf(&same), p.cell.len() > n))
    }

    /// 붙인 바로 뒤에 글을 넣는 명령이면 넣은 글에, 문단을 나누는 명령이면 새로 생긴 빈 문단에 입힐 모양 명령. 원래 글이나 개체가 새 문단으로
    /// 따라가면 그것의 모양을 지킨다.
    pub fn follow(&self, core: &DocumentCore, cmd: &EditCmd) -> Option<EditCmd> {
        let (start, end) = match cmd {
            EditCmd::InsertText { at, text } | EditCmd::InsertTextAfter { at, text, .. } if *at == self.at && !text.is_empty() => {
                (at.clone(), TextPos { offset: at.offset + text.chars().count() as u32, ..at.clone() })
            }
            // 문단 맨 앞에서 쪽을 나누면 새 문단이 생기지 않는다.
            EditCmd::SplitParagraph { at } | EditCmd::PageBreak { at, on: true } if *at == self.at && at.offset > 0 => {
                let (_, tail) = around(core, at, None).ok()?;
                let next = with_leaf(at, leaf(at) + 1, 0);
                (!tail).then(|| (next.clone(), next))?
            }
            _ => return None,
        };
        Some(format_chars(start, end, self.brush.clone()))
    }
}

/// 푼 것.
pub(super) struct Paste {
    pub cmds: Vec<EditCmd>,
    /// 입힐 모양들과 그것이 글자 모양인가(아니면 문단 모양). 같은 것은 한 번만 있다.
    pub laid: Vec<(Brush, bool)>,
    pub next: NextLook,
}

fn format_chars(start: TextPos, end: TextPos, b: Brush) -> EditCmd {
    EditCmd::FormatChars { start, end, props: CharProps { brush: Some(b), ..CharProps::default() } }
}

impl DocEngine {
    /// `from`과 `to` 사이의 글을 모양까지 기억한다(`doc_copy_rich`). 글은 `text`와 같다. 기억할 수 없으면(마크다운·odt, 조합 중, 빈 글,
    /// `RICH_TEXT_MAX`를 넘는 글) `None`. 보기 전용 문서에서도 된다.
    pub fn copy_rich(&mut self, from: &TextPos, to: &TextPos) -> Result<Option<(Rich, String, Dropped)>, EngineError> {
        if self.has_blocks() || self.is_composing() {
            return Ok(None);
        }
        let text = self.text(from, to)?;
        if text.is_empty() || text.encode_utf16().count() > RICH_TEXT_MAX {
            return Ok(None);
        }
        let (start, end) = self.text_range(from, to)?;
        let (first, last) = (leaf(&start), leaf(&end));
        let mut dropped = Dropped::default();
        let mut paras = Vec::with_capacity((last - first + 1) as usize);
        let (mut chars, mut looks) = (HashMap::new(), HashMap::new());
        let mut part = false;
        for k in first..=last {
            let at = with_leaf(&start, k, 0);
            let p = format::paragraph(&self.core, &at)?;
            let len = p.text.chars().count() as u32;
            let s = if k == first { start.offset } else { 0 };
            let e = if k == last { end.offset.min(len) } else { len };
            // 문단의 글 끝까지 골랐으면 그 끝에 달린 것(각주 번호 따위)도 고른 것이다. 다음 문단의 맨 앞까지만 고른 것은 그 문단의 것이 아니다.
            for (c, i) in p.controls.iter().zip(edit::positions_of(p)) {
                if i as u32 >= s && (e == len || (i as u32) < e) {
                    drop_one(&mut dropped, c);
                }
            }
            let floor = zone::floor(&self.core, &at);
            part = first == last && (s > floor || e < len);
            let mut runs = Vec::new();
            let letters: Vec<char> = p.text.chars().collect();
            for (a, b, id) in brush::runs(p, s, e) {
                let text: String = letters[a as usize..b as usize].iter().copied().filter(|c| plain(*c)).collect();
                let brush = match chars.get(&id) {
                    Some(b) => Brush::clone(b),
                    None => chars.entry(id).or_insert(self.brush_of(id, p.para_shape_id)?).clone(),
                };
                runs.push((text, brush));
            }
            // 글 끝에서 시작했거나 맨 앞에서 끝나 고른 글이 없는 문단.
            let none = s >= e && len > 0;
            let look = match looks.get(&p.para_shape_id) {
                _ if none && k == last && k > first => None,
                Some(b) => Some(Brush::clone(b)),
                None => {
                    let id = p.char_shapes.first().map_or(0, |r| r.char_shape_id);
                    Some(looks.entry(p.para_shape_id).or_insert(self.brush_of(id, p.para_shape_id)?).clone())
                }
            };
            paras.push(ClipPara { runs, look });
        }
        Ok(Some((Rich { clip: Arc::new(Clip { paras, part }), here: true }, text, dropped)))
    }

    /// `PasteRich`를 지금 문서에서 할 명령들로 푼다. 붙인 바로 뒤에 칠 글의 모양은 지금 이 자리에 칠 글의 모양이다. `next`는 앞서
    /// 붙인 것에서 이어진 그 모양.
    pub(super) fn unfold_rich(&self, cmd: &EditCmd, next: Option<&NextLook>) -> Result<Paste, EngineError> {
        let EditCmd::PasteRich { at, after, rich, .. } = cmd else { return Err(EngineError::bad_position()) };
        let bad = |why: &str| EngineError::new(ErrorCode::BadArgs, why);
        if self.has_blocks() {
            return Err(bad("서식을 옮길 수 없는 형식"));
        }
        let rich = rich.as_ref().ok_or_else(|| bad("기억한 글이 없음"))?;
        let own = match next.filter(|n| n.at == *at) {
            Some(n) => n.brush.clone(),
            None => match slot::place_look(&self.core, &self.journal, at, *after) {
                Some(id) => self.brush_of(id, format::paragraph(&self.core, at)?.para_shape_id)?,
                None => self.copy_format(at, at)?,
            },
        };
        let (head, tail) = around(&self.core, at, *after)?;
        let paras = &rich.clip.paras;
        let last = paras.len() - 1;

        let mut texts = Vec::new();
        // 붙인 글 토막: (처음, 끝, 모양). 글이 없는 문단은 처음과 끝이 같다.
        let mut spans: Vec<(TextPos, TextPos, &Brush)> = Vec::new();
        let mut looks: Vec<(TextPos, TextPos, &Brush)> = Vec::new();
        let mut cur = at.clone();
        for (k, p) in paras.iter().enumerate() {
            let begin = cur.clone();
            let ours = (k > 0 || !head) && (k < last || !tail) && !rich.clip.part;
            for (text, brush) in &p.runs {
                let from = cur.clone();
                for piece in pieces(text) {
                    texts.push(EditCmd::InsertText { at: cur.clone(), text: piece.to_string() });
                    cur.offset += piece.chars().count() as u32;
                }
                // 빈 문단의 모양은 이어 칠 글의 모양이다. 마지막 문단에는 붙이는 자리의 것을 둔다.
                if from != cur || (ours && k < last) {
                    extend(&mut spans, from, cur.clone(), brush);
                }
            }
            if let Some(look) = p.look.as_ref().filter(|_| ours) {
                extend(&mut looks, begin, cur.clone(), look);
            }
            if k < last {
                texts.push(EditCmd::SplitParagraph { at: cur.clone() });
                cur = with_leaf(&cur, leaf(&cur) + 1, 0);
            }
        }
        let mut cmds = behind_note(texts, *after);
        let mut laid = Vec::new();
        let mut lay = |b: &Brush, chars| {
            let b = rich.brush(b);
            if !laid.contains(&(b.clone(), chars)) {
                laid.push((b.clone(), chars));
            }
            b
        };
        for (start, end, b) in looks {
            let props = ParaProps { brush: Some(lay(b, false)), ..ParaProps::default() };
            cmds.push(EditCmd::FormatParas { start, end, props });
        }
        for (start, end, b) in spans {
            cmds.push(format_chars(start, end, lay(b, true)));
        }
        // 할 일이 없는 넣기로 커서를 붙인 글 뒤에 둔다.
        cmds.push(EditCmd::InsertText { at: cur.clone(), text: String::new() });
        Ok(Paste { cmds, laid, next: NextLook { at: cur, brush: own } })
    }
}

/// 앞 토막에 바로 이어지고 모양이 같으면 늘리고, 아니면 덧붙인다.
fn extend<'a>(list: &mut Vec<(TextPos, TextPos, &'a Brush)>, start: TextPos, end: TextPos, brush: &'a Brush) {
    match list.last_mut() {
        Some(l) if l.2 == brush => l.1 = end,
        _ => list.push((start, end, brush)),
    }
}

/// 넣기 명령 하나씩의 글. 줄 나눔은 홀로 간다(`edit::precheck`).
fn pieces(text: &str) -> impl Iterator<Item = &str> {
    text.split_inclusive(LINE_BREAK).flat_map(|t| match t.strip_suffix(LINE_BREAK) {
        Some(t) => [t, LINE_BREAK],
        None => [t, ""],
    })
    .filter(|t| !t.is_empty())
}

/// `at`(`after`가 있으면 그 각주 번호 뒤) 앞과 뒤에 그 문단의 글이나 개체가 있는가.
fn around(core: &DocumentCore, at: &TextPos, after: Option<u32>) -> Result<(bool, bool), EngineError> {
    let p = format::paragraph(core, at)?;
    let (at_, len) = (at.offset as usize, p.text.chars().count());
    let mut head = at.offset > zone::floor(core, at) || after.is_some();
    let mut tail = at_ < len;
    for (i, (c, pos)) in p.controls.iter().zip(edit::positions_of(p)).enumerate() {
        if !is_content(c) || matches!(c, Control::AutoNumber(_)) {
            continue;
        }
        let before = pos < at_ || after.is_some_and(|n| i <= n as usize);
        if before { head = true } else { tail = true }
    }
    Ok((head, tail))
}

/// 각주 번호 `after`의 바로 뒤에서 하는 글 고치기로 바꾼다(화면의 `behindNote`와 같다): 첫 넣기만 번호 뒤에 한다. 나누기로 시작하면
/// 번호가 다음 문단으로 따라가므로 빈칸 하나를 넣고 그 뒤에서 나눈 다음 빈칸을 지운다.
fn behind_note(mut cmds: Vec<EditCmd>, after: Option<u32>) -> Vec<EditCmd> {
    let Some(control) = after else { return cmds };
    let first = match cmds.first() {
        Some(EditCmd::InsertText { at, text }) => vec![EditCmd::InsertTextAfter { at: at.clone(), control, text: text.clone() }],
        Some(EditCmd::SplitParagraph { at }) => {
            let next = TextPos { offset: at.offset + 1, ..at.clone() };
            vec![
                EditCmd::InsertTextAfter { at: at.clone(), control, text: " ".into() },
                EditCmd::SplitParagraph { at: next.clone() },
                EditCmd::DeleteRange { from: at.clone(), to: next },
            ]
        }
        _ => return cmds,
    };
    cmds.splice(..1, first);
    cmds
}
