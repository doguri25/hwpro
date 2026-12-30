//! AI에 보낼 것을 짠다(`Job::AiPrepare`). 통신은 없다. 문서의 작업 스레드에서 고른 글이나 요청이 가리키는 문단을 읽어 가리고 지시문까지
//! 짜 둔다([`Ready`]). 관리자는 그것을 들고 있다가 화면이 번호를 주면 그대로 보낸다(`DocManager::ai_send`).
//!
//! 차례는 찾기와 같다: 치다 만 글자를 치우고 → 원본을 지킬 기준을 만들고 → 읽는다. 기준을 만들 수 없는 문서는 이때 보기만으로 바뀌므로
//! 부르는 쪽이 문서 상태를 다시 알려야 한다(`NOT_EDITABLE`). 글을 치는 동안 저절로 물은 것(`typing`)이면 치다 만 글자를 치우지 않고
//! 물러난다(`AI_STALE`).
//!
//! 추리는 곳은 본문과 표 칸이다. 머리말, 각주, 글상자의 글은 보내지 않는다.

use rhwp::model::control::Control;
use rhwp::model::document::Document;
use rhwp::model::paragraph::Paragraph;
use rhwp::model::style::{BorderFill, FillType};

use super::ai_look::faint;
use super::source::{source_lock, SourceKind};
use crate::ai::context::{review_request, reviewable, ParaRef, MAX_PARAS};
use crate::ai::pick::{self, CellAt, Kind, Miss, Spot};
use crate::ai::ready::{Aim, AiRest, AskKind, MissWhy, PartRole};
use crate::ai::{AiPart, Digest, ParaText, Ready, SuggestReq};
use crate::engine::{DocEngine, EngineError};
use crate::form::{self, FormSheet};
use crate::preserve::Need;
use crate::protocol::{CellSel, CellStep, ErrorCode, FindOptions, TextPos};

/// 화면이 묻는 것(`ai_prepare`).
#[derive(Clone)]
pub struct AiAsk {
    pub request: String,
    /// 커서, 또는 고른 글의 한쪽 끝.
    pub from: Option<TextPos>,
    /// 고른 글의 다른 끝. 없거나 `from`과 같으면 고르지 않은 것이다.
    pub to: Option<TextPos>,
    /// 고른 칸들. 있으면 `from`과 `to`는 보지 않는다.
    pub cells: Option<CellSel>,
    /// 고른 글에 앞뒤 문단을 붙이지 않는다. 화면이 그 문단을 다 보이지 못한 채 보내라는 말을 들었다.
    pub bare: bool,
    /// 글을 치는 동안 화면이 저절로 묻는다. 문서도 운영체제도 건드리지 않는다.
    pub typing: bool,
    /// 맞춤법과 문장 검토. 고른 것이 없으면 문서 전체를 보고, `from`만 있으면 그 문단부터 본다. `request`는 덧붙인 말이고 비어도 된다.
    pub review: bool,
    /// 나눠 보던 검토를 `from`부터 이어 볼 때, 그때 남아 있던 문단의 수. 그 뒤 문서를 고쳤어도 보지 않은 문단을 건너뛰지 않게 한다.
    pub left: Option<u32>,
}

/// 요청 말은 `Debug`에 싣지 않는다.
impl std::fmt::Debug for AiAsk {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AiAsk").field("from", &self.from).field("to", &self.to).field("cells", &self.cells).field("bare", &self.bare).field("typing", &self.typing).field("review", &self.review).field("left", &self.left).finish()
    }
}

/// 짜 둔 것.
#[derive(Debug)]
pub(crate) struct Prep {
    pub ready: Ready,
    pub kind: AskKind,
    pub confirm: bool,
    /// 잠겨서 싣지 않은 문단의 수.
    pub locked: u32,
    /// 화면에 보일 문단들.
    pub parts: Vec<AiPart>,
    /// 문서가 길어 싣지 않은 뒤쪽(검토만).
    pub rest: Option<AiRest>,
}

/// 추리지 못한 까닭.
#[derive(Debug)]
pub(crate) struct NotFound {
    pub why: MissWhy,
    pub word: Option<String>,
    pub count: Option<u32>,
}

/// 수정 번호와 짜 둔 것(또는 추리지 못한 까닭).
pub(crate) type Prepared = (u64, Result<Prep, NotFound>);

fn failed(code: ErrorCode) -> EngineError {
    EngineError::new(code, "AI에 보낼 글 짜기")
}

pub(crate) fn prepare(kind: &SourceKind, engine: &mut DocEngine, ask: &AiAsk) -> Result<Prepared, EngineError> {
    engine.ensure_editable()?;
    if ask.typing && engine.is_composing() {
        return Err(failed(ErrorCode::AiStale));
    }
    engine.clear_composition()?;
    engine.ensure_base()?;
    let (aim, request) = if ask.review { (Aim::Review, review_request(&ask.request)) } else { (Aim::Edit, ask.request.clone()) };
    let kind_of = |edit| if ask.review { AskKind::Review } else { edit };
    let made = match (&ask.cells, &ask.from, &ask.to) {
        (Some(cells), ..) => {
            let paras = celled(kind, engine, cells)?;
            if paras.is_empty() {
                Err(NotFound { why: MissWhy::Blank, word: None, count: None })
            } else {
                let ready = Ready::cells(paras, &request, aim).map_err(failed)?;
                Ok(chosen(engine.document(), ready, kind_of(AskKind::Cells)))
            }
        }
        (None, Some(from), Some(to)) if from != to => {
            let miss = |why| Err(NotFound { why, word: None, count: None });
            // 검토는 앞뒤 문단 없이 고른 글만 본다.
            match Ready::selected(&selected(kind, engine, from, to, &request)?, ask.bare || ask.review, aim) {
                Err(ErrorCode::AiNotFound) => miss(MissWhy::NoTarget),
                ready => {
                    let ready = ready.map_err(failed)?;
                    if ready.picks_only_a_masked_part() {
                        miss(MissWhy::Masked)
                    } else {
                        Ok(chosen(engine.document(), ready, kind_of(AskKind::Selection)))
                    }
                }
            }
        }
        (None, from, _) if ask.review => reviewed(kind, engine, from.as_ref().map(|at| (at, ask.left)), &request)?,
        (None, from, _) => picked(kind, engine, from.as_ref(), &ask.request, ask.typing)?,
    };
    Ok((engine.revision(), made))
}

/// 양식의 빈칸과, 자료에서 규칙이 찾은 값. 고칠 수 있는 문서여야 한다. 잠긴 빈칸은 빼고 센다. 둘째는 빈칸마다 그 이름이 종이에서 잘 보이지 않는
/// 글인가다.
pub(crate) fn sheet(kind: &SourceKind, engine: &mut DocEngine, text: &str) -> Result<(FormSheet, Vec<bool>), EngineError> {
    engine.ensure_editable()?;
    engine.clear_composition()?;
    let base = engine.ensure_base()?;
    let all = engine.named_blanks();
    let total = all.len();
    let doc = engine.document();
    let (blanks, faints): (Vec<_>, Vec<_>) = {
        let shut = source_lock(kind, engine);
        let open = all.into_iter().filter(|n| !(engine.pos_locked(&base, &n.blank.at, Need::Text) || shut(&n.blank.at)));
        open.map(|n| (n.blank, n.from.iter().any(|at| faint(doc, at)))).unzip()
    };
    let form::Matched { fills, unclear, spare, over } = form::fill(&blanks, &form::read(text));
    Ok((FormSheet { doc_id: String::new(), revision: engine.revision(), locked: (total - blanks.len()) as u32, blanks, fills, unclear, spare, over }, faints))
}

/// 받은 공문 정리에 보낼 문서 글 전체.
#[derive(Debug)]
pub(crate) struct Letter {
    pub digest: Digest,
    pub parts: Vec<AiPart>,
    /// 살피지 않은 글의 문단 수.
    pub outside: u32,
}

/// 본문과 표 칸의 글을 모두 읽어 짠다. 읽기만 하므로 보기만 되는 문서에서도 되고, 잠긴 문단도 싣고, 원본을 지킬 기준도 만들지 않는다. 문서에서
/// 한글을 조합하고 있으면(치다 만 글자가 든 글이다) 엔진을 건드리지 않고 `AI_STALE`.
pub(crate) fn letter(kind: &SourceKind, engine: &DocEngine) -> Result<(u64, Result<Letter, NotFound>), EngineError> {
    if engine.is_composing() {
        return Err(failed(ErrorCode::AiStale));
    }
    let (paras, found) = engine.letter()?;
    let made = match Digest::new(paras, found.dues) {
        Err(ErrorCode::AiNotFound) => Err(NotFound { why: MissWhy::Blank, word: None, count: None }),
        digest => {
            let digest = digest.map_err(failed)?;
            let doc = engine.document();
            let parts = digest.parts().into_iter().map(|p| AiPart { faint: faint(doc, &p.at), ..p }).collect();
            Ok(Letter { digest, parts, outside: found.outside.saturating_add(kind.unseen()) })
        }
    };
    Ok((engine.revision(), made))
}

/// 종이에서 고른 것.
fn chosen(doc: &Document, ready: Ready, kind: AskKind) -> Prep {
    Prep { parts: parts(doc, &ready), locked: ready.context().locked, ready, kind, confirm: false, rest: None }
}

/// 화면에 보일 문단들.
fn parts(doc: &Document, ready: &Ready) -> Vec<AiPart> {
    ready.parts().into_iter().map(|p| AiPart { faint: faint(doc, &p.at), ..p }).collect()
}

/// 고른 범위와 앞뒤 문단.
fn selected(kind: &SourceKind, engine: &mut DocEngine, from: &TextPos, to: &TextPos, request: &str) -> Result<SuggestReq, EngineError> {
    let (mut paras, from, to) = engine.ai_paras(from, to)?;
    lock(kind, engine, &mut paras)?;
    Ok(SuggestReq { paras, from, to, prompt: request.to_owned() })
}

/// 고른 칸들의 글이 있는 문단.
fn celled(kind: &SourceKind, engine: &mut DocEngine, cells: &CellSel) -> Result<Vec<ParaText>, EngineError> {
    let mut paras = engine.ai_cells(cells)?;
    lock(kind, engine, &mut paras)?;
    Ok(paras)
}

/// 잠긴 문단에 표시한다. 한도를 넘으면 어차피 보내지 않으므로(`context::check_size`) 보지 않는다.
fn lock(kind: &SourceKind, engine: &mut DocEngine, paras: &mut [ParaText]) -> Result<(), EngineError> {
    let base = engine.ensure_base()?;
    if paras.len() <= MAX_PARAS {
        let shut = source_lock(kind, engine);
        for p in paras {
            let at = p.at.pos(0);
            p.locked = engine.pos_locked(&base, &at, Need::Text) || shut(&at);
        }
    }
    Ok(())
}

/// 검토를 한 번에 보내는 양(글자 수와 문단 수). 답이 한 번에 50곳까지라 길게 보내도 다 보이지 못한다. 넘으면 남은 곳을 알리고 이어서 본다.
const REVIEW_CHARS: usize = 20_000;
const REVIEW_PARAS: usize = 400;

/// 검토할 문단들: 본문과 표 칸의 글을 문서 차례로, `from`의 문단부터. 함께 온 수(`AiAsk::left`)가 있으면 끝에서 그만큼 앞의 문단과 견주어 더
/// 앞에서 시작한다. 앞의 문단을 지웠으면 `from`이 뒤로 밀려 있고, 뒤의 문단을 지웠으면 센 자리가 앞으로 밀려 있다.
fn reviewed(kind: &SourceKind, engine: &mut DocEngine, from: Option<(&TextPos, Option<u32>)>, request: &str) -> Result<Result<Prep, NotFound>, EngineError> {
    let base = engine.ensure_base()?;
    let miss = |why| Ok(Err(NotFound { why, word: None, count: None }));
    let (paras, locked, rest) = {
        let w = Walk::new(engine.document());
        let start = match from {
            None => 0,
            Some((at, left)) => {
                let at = ParaRef::of(at);
                let here = w.at.iter().position(|a| *a == at);
                let counted = left.map(|n| {
                    let all: Vec<usize> = (0..w.at.len()).filter(|&i| reviewable(w.spots[i].text)).collect();
                    all.get(all.len().saturating_sub(n as usize)).copied().unwrap_or(w.at.len())
                });
                here.into_iter().chain(counted).min().ok_or_else(EngineError::bad_position)?
            }
        };
        let shut = source_lock(kind, engine);
        let (mut paras, mut locked, mut chars, mut rest) = (Vec::new(), 0u32, 0usize, None::<AiRest>);
        for (at, spot) in w.at.iter().zip(&w.spots).skip(start).filter(|(_, s)| reviewable(s.text)) {
            if let Some(rest) = &mut rest {
                rest.count += 1;
                continue;
            }
            let pos = at.pos(0);
            let size = spot.text.chars().count();
            if !paras.is_empty() && (paras.len() == REVIEW_PARAS || chars + size > REVIEW_CHARS) {
                rest = Some(AiRest { count: 1, at: pos });
                continue;
            }
            if engine.pos_locked(&base, &pos, Need::Text) || shut(&pos) {
                locked += 1;
                continue;
            }
            chars += size;
            paras.push(ParaText { at: at.clone(), text: spot.text.to_owned(), locked: false });
        }
        (paras, locked, rest)
    };
    if paras.is_empty() {
        return miss(if locked > 0 { MissWhy::Locked } else { MissWhy::Blank });
    }
    let ready = Ready::review(paras, locked, request).map_err(failed)?;
    Ok(Ok(Prep { rest, ..chosen(engine.document(), ready, AskKind::Review) }))
}

/// 요청이 가리키는 문단들.
fn picked(
    kind: &SourceKind,
    engine: &mut DocEngine,
    caret: Option<&TextPos>,
    request: &str,
    typing: bool,
) -> Result<Result<Prep, NotFound>, EngineError> {
    let base = engine.ensure_base()?;
    let miss = {
        let w = Walk::new(engine.document());
        let caret = caret.map(ParaRef::of).and_then(|c| w.at.iter().position(|a| *a == c));
        let shut = source_lock(kind, engine);
        let mut locked = |i: usize| {
            let at = w.at[i].pos(0);
            engine.pos_locked(&base, &at, Need::Text) || shut(&at)
        };
        match pick::pick(request, &w.spots, caret, &mut locked) {
            Ok(found) => {
                let one = |i: &usize, target| (ParaText { at: w.at[*i].clone(), text: w.spots[*i].text.to_owned(), locked: false }, target);
                let mut list: Vec<(usize, (ParaText, bool))> = found.target.iter().map(|i| (*i, one(i, true))).collect();
                list.extend(found.label.iter().map(|i| (*i, one(i, false))));
                list.sort_by_key(|(i, _)| *i);
                let (order, list): (Vec<usize>, Vec<_>) = list.into_iter().unzip();
                let ready = Ready::picked(list, found.kind == Kind::Caret, request).map_err(failed)?;
                let mut parts = parts(engine.document(), &ready);
                for (part, i) in parts.iter_mut().zip(&order).filter(|(p, _)| p.role == PartRole::Target) {
                    let names = found.names(&w.spots, *i);
                    part.labels = names.iter().filter_map(|n| order.binary_search(n).ok()).map(|k| k as u32).collect();
                }
                let kind = match found.kind {
                    Kind::Whole => AskKind::Whole,
                    Kind::Sort(_) => AskKind::Sort,
                    Kind::Word => AskKind::Word,
                    Kind::Caret => AskKind::Caret,
                };
                return Ok(Ok(Prep { ready, kind, confirm: found.confirm, locked: found.locked as u32, parts, rest: None }));
            }
            Err(miss) => miss,
        }
    };
    let told = |why, word, count: Option<usize>| NotFound { why, word, count: count.map(|n| u32::try_from(n).unwrap_or(u32::MAX)) };
    Ok(Err(match miss {
        Miss::None { word, tried } => {
            // 치는 동안에는 알리지 않으므로 찾아보지도 않는다.
            let aside = !typing && only_aside(engine, &tried)?;
            told(if aside { MissWhy::ZoneOnly } else { MissWhy::None }, Some(word), None)
        }
        Miss::Many { word, count } => told(MissWhy::Many, Some(word), Some(count)),
        Miss::TooMany { count } => told(MissWhy::TooMany, None, Some(count)),
        Miss::Blank { word } => told(MissWhy::Blank, Some(word), None),
        Miss::NoTarget => told(MissWhy::NoTarget, None, None),
        Miss::Locked { word } => told(MissWhy::Locked, word, None),
    }))
}

/// 본문과 표에 없는 말이 머리말, 각주, 글상자에는 있는가.
fn only_aside(engine: &mut DocEngine, words: &[String]) -> Result<bool, EngineError> {
    let opts = FindOptions { ignore_space: true, ..FindOptions::default() };
    for w in words {
        if engine.find_with(w, &opts, 0)?.matches.iter().any(|m| m.zone.is_some()) {
            return Ok(true);
        }
    }
    Ok(false)
}

/// 본문과 표 칸의 문단을 문서 차례로 모은다(표기 검사의 걷기와 같은 차례).
struct Walk<'d> {
    fills: &'d [BorderFill],
    spots: Vec<Spot<'d>>,
    at: Vec<ParaRef>,
    lists: u32,
    tables: u32,
}

impl<'d> Walk<'d> {
    fn new(doc: &'d Document) -> Self {
        let mut w = Walk { fills: &doc.doc_info.border_fills, spots: Vec::new(), at: Vec::new(), lists: 0, tables: 0 };
        for (si, section) in (0u32..).zip(&doc.sections) {
            w.lists += 1;
            let list = w.lists;
            for (pi, p) in (0u32..).zip(&section.paragraphs) {
                w.para((si, pi), &mut Vec::new(), (list, None), p);
            }
        }
        w
    }

    fn para(&mut self, top: (u32, u32), path: &mut Vec<CellStep>, (list, cell): (u32, Option<CellAt>), p: &'d Paragraph) {
        self.spots.push(Spot { text: &p.text, list, cell });
        self.at.push(ParaRef { section: top.0, para: top.1, cell: path.clone() });
        for (ci, control) in (0u32..).zip(&p.controls) {
            let Control::Table(t) = control else { continue };
            self.tables += 1;
            let table = self.tables;
            for (k, c) in (0u32..).zip(&t.cells) {
                let place = CellAt {
                    table,
                    row: c.row.into(),
                    col: c.col.into(),
                    rows: c.row_span.max(1).into(),
                    cols: c.col_span.max(1).into(),
                    shade: self.shade(c.border_fill_id),
                };
                self.lists += 1;
                let list = self.lists;
                for (pi, cp) in (0u32..).zip(&c.paragraphs) {
                    path.push(CellStep { control: ci, cell: k, para: pi });
                    self.para(top, path, (list, Some(place)), cp);
                    path.pop();
                }
            }
        }
    }

    /// 칸 바탕색을 견줄 수. 칠하지 않았거나 흰색이면 0.
    fn shade(&self, id: u16) -> u32 {
        const WHITE: u32 = 0x00ff_ffff;
        let Some(fill) = usize::from(id).checked_sub(1).and_then(|i| self.fills.get(i)).map(|b| &b.fill) else { return 0 };
        match (&fill.fill_type, &fill.solid) {
            (FillType::None, _) => 0,
            (FillType::Solid, Some(s)) if matches!(s.background_color, WHITE | u32::MAX) => 0,
            (FillType::Solid, Some(s)) => (s.background_color & WHITE) + 1,
            _ => u32::MAX - u32::from(id),
        }
    }
}
