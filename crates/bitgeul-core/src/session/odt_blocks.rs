//! ODT 편집을 엔진에 넣기 전에 보기(O2). 화면이 보낸 묶음을 지금 문단들에 흉내 내어 보고, 그 뒤의 문단들을 저장과 **같은
//! 함수**(`edits_of`)로 고침(`OdtEdits`)으로 옮겨 `odt::can_write`가 참일 때만 엔진에 넘긴다. 판정은 늘 처음 연 원본에 견준
//! 결과만 보므로, 받은 고침은 저장에서 거절되지 않고 되돌리기·다시 하기로 가는 상태도 모두 저장된다.
//!
//! 본문과 표 칸 하나하나가 저마다 문단 줄기(`Part`)다. 규칙은 같고, 한 줄기의 고침은 다른 줄기에 영향을 주지 않는다. 명령 하나는 한
//! 줄기 안에서만 일하지만 묶음은 여러 줄기를 건드릴 수 있다(모두 바꾸기, 여러 칸 비우기). 다만 본문 문단이 늘거나 줄면 표가 든 문단의
//! 번호가 밀리므로 그런 묶음은 칸을 함께 건드리지 못한다.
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
//! - 목록: 항목에서 Enter를 치면 같은 목록의 새 항목이고(항목의 맨 앞이면 위에), 빈 항목에서 Enter를 치면 본문이 되어 목록에서 나온다.
//!   글머리표와 번호 명령은 이웃한 같은 갈래의 목록에 들게 하고, 이웃이 없으면 새 목록을 만든다. 번호는 엔진이 다시 매긴다.
//! - 표 칸 안에는 종류 명령이 없다(화면도 칸 안의 제목을 본문 모양으로 보인다). 칸 문단의 종류는 원본 문단의 것이고 새 문단은
//!   본문이다. 뒤가 새 본문 문단이 되어 제목 서식을 잃는 나누기(제목 가운데, 칸 첫 제목의 맨 앞)는 거절한다.
//!
//! 글자 모양(`FormatChars`)은 잠긴 문단과 표를 건너뛰고 입힌다. 적을 수 있는지는 엔진이 다 한 뒤에 본다(`fits`): 저장할 모양은 화면의 글자
//! 모양에서 되읽는다.
//!
//! 글자 치기는 문서 전체를 다시 셈하지 않는다: 건드린 문단이 든 무리만 읽고 그 무리의 고침만 물어본다. 무리끼리는 서로 영향을
//! 주지 않는다(`OdtEdits::runs`).

use std::collections::BTreeMap;
use std::sync::Arc;

use crate::engine::journal::{ListKey, Origin};
use crate::engine::lists::{ListSpot, FRESH};
use crate::engine::md_pic::PicNow;
use crate::engine::{DocEngine, EngineError, ParaKind};
use crate::odt::{self, FragKind, Ink, Inks, NewFile, NewPicture, Object, OdtEdits, OdtMap, Rank, Run, Seen, ShapeCell, TableShape};
use crate::protocol::{BlockKind, CellStep, CharProps, EditCmd, ErrorCode, PicRef, Placement, TableRef, TextPos};

use super::source::OdtDoc;

/// 표 칸 하나: (표가 든 최상위 문단, 컨트롤, 칸). 문단은 자리에 따라 지금 번호이거나 원본 블록 번호다.
type CellAt = (u32, u32, u32);
/// 지금 문서의 문단 줄기: 본문(`None`)이나 표 칸.
type Spot = Option<CellAt>;

/// 원본의 문단 줄기 하나(본문이나 표 칸 하나).
#[derive(Debug)]
pub(crate) struct Part {
    pub map: Arc<OdtMap>,
    /// 표 칸이면 `OdtEdits::cells`의 열쇠.
    key: Option<(usize, usize)>,
    /// 블록마다 `map.spans` 안의 조각 자리.
    frags: Vec<usize>,
    /// 블록마다 갈래.
    ranks: Vec<Rank>,
    /// 지은 직후의 문단 글. 블록이 없는 줄기면 빈 문단 하나다.
    base: Vec<String>,
    /// 블록마다 잠김.
    locked: Vec<bool>,
    /// 첫 블록 앞에는 문단을 둘 수 없고 그것을 뺄 수도 없다(첫 문단이 쪽 모양을 정하는 문서).
    front_fixed: bool,
    /// 통째로 잠긴 칸이다.
    shut: bool,
    /// 새로 생긴 칸이다. 글은 표의 새 짜임(`TableShape`)에 적는다.
    fresh: bool,
    /// 지은 직후의 문단 모양.
    frames: Vec<Option<odt::Frame>>,
    /// 그 모양마다 새 문단이 이어받을 스타일.
    models: BTreeMap<odt::Frame, odt::Model>,
    /// 블록마다 글 대신 든 것. 본문에만 있다.
    things: Vec<Option<Thing>>,
}

/// 원본 블록에 글 대신 든 것. 통째로 없앨 수 있다.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Thing {
    Table,
    /// 지은 직후의 그림.
    Picture(PicNow),
}

/// 문단 하나에 지금 글 대신 든 것.
#[derive(Debug, Clone, Default)]
enum Held {
    #[default]
    Nothing,
    /// 원본의 것 그대로. 그림의 크기를 바꿨으면 새 크기.
    Given(Option<(u32, u32)>),
    /// 새로 넣은 것. 그림이면 그 파일도 있다(저장할 때만 채운다).
    New(Object, Option<NewFile>),
}

impl Part {
    /// `base`는 지은 직후의 문단 글들이다.
    fn new(map: Arc<OdtMap>, key: Option<(usize, usize)>, base: Vec<String>) -> Part {
        let blocks = map.blocks();
        // 블록이 없으면 지은 문서의 빈 문단 하나가 남는다.
        let shut = base.len() != blocks.len().max(1);
        let open = |(i, (frag, _)): (usize, &(usize, _))| {
            map.frag(*frag).is_some_and(|f| {
                f.editable && matches!(f.kind, FragKind::P | FragKind::H { .. }) && base.get(i) == Some(&f.plain_text)
            })
        };
        let locked = blocks.iter().enumerate().map(|b| !open(b)).collect();
        let ranks = blocks.iter().map(|(f, _)| map.frag(*f).map_or(Rank::Body, Rank::of)).collect();
        let frags = blocks.iter().map(|(f, _)| *f).collect();
        Part { map, key, frags, ranks, base, locked, front_fixed: false, shut, fresh: false, frames: Vec::new(), models: BTreeMap::new(), things: Vec::new() }
    }

    /// 지은 직후의 엔진에서 문단마다의 모양을 읽어 둔다.
    pub fn framed(self, engine: &DocEngine, spot: Spot) -> Part {
        let frames: Vec<_> = (0..self.frags.len()).map(|p| engine.flow_shape(spot, p)).collect();
        let mut models = odt::models(&self.map, &self.frags, &frames);
        if let Some(pid) = engine.spare_shape() {
            models.entry((pid, false)).or_insert_with(|| odt::Model { style: Some(odt::STANDARD.to_owned()), whole: false });
        }
        let things = (0..self.frags.len()).filter(|_| spot.is_none()).map(|p| {
            let frag = self.frags[p];
            let table = self.map.table(frag).is_some() && engine.has_table(p as u32);
            let pic = self.map.picture(frag).and_then(|_| engine.picture_now(p as u32));
            if table { Some(Thing::Table) } else { pic.map(Thing::Picture) }
        });
        let things = things.collect();
        Part { frames, models, things, ..self }
    }

    /// 화면에 그림으로 보이는 원문의 `draw:image` 수(대체 그림까지).
    pub fn shown_images(&self) -> u32 {
        let of = |b: usize| self.map.frag(self.frags[b]).map_or(0, |f| f.count_in(self.map.content_xml(), b"draw:image "));
        (0..self.things.len()).filter(|b| matches!(self.thing(*b), Some(Thing::Picture(_)))).map(of).sum()
    }

    fn thing(&self, block: usize) -> Option<Thing> {
        self.things.get(block).copied().flatten()
    }

    pub fn body(map: Arc<OdtMap>, base: Vec<String>) -> Part {
        let front = OdtEdits { added: vec![(None, String::new())], ..Default::default() };
        let front_fixed = odt::can_write(&map, &front).is_err();
        Part { front_fixed, ..Part::new(map, None, base) }
    }

    /// 원문의 표 칸 `key`(표 조각, 칸).
    pub fn cell(map: Arc<OdtMap>, key: (usize, usize), locked: bool, base: Vec<String>) -> Part {
        let part = Part::new(map, Some(key), base);
        Part { shut: part.shut || locked, ..part }
    }

    /// 원문에 없는 칸(모자란 자리를 채운 빈 칸, 원문과 어긋난 표의 칸). `map`은 쓰지 않는다.
    pub fn pad(map: Arc<OdtMap>, base: Vec<String>) -> Part {
        Part { map, key: None, frags: Vec::new(), ranks: Vec::new(), base, locked: Vec::new(), front_fixed: false, shut: true, fresh: false, frames: Vec::new(), models: BTreeMap::new(), things: Vec::new() }
    }

    /// 새로 생긴 칸. `map`은 쓰지 않는다.
    pub fn fresh(map: Arc<OdtMap>) -> Part {
        Part { shut: false, fresh: true, ..Part::pad(map, vec![String::new()]) }
    }
}

/// 지금 문단 하나.
#[derive(Debug, Clone)]
pub(crate) struct Row {
    /// 원본 블록 번호. 새 문단이면 `None`.
    block: Option<usize>,
    text: String,
    level: Rank,
    /// 글자의 모양. 저장할 때와 모양을 바꾼 뒤에만 읽고(`inks_at`) 그 밖에는 비었다: 모양은 늘 적을 수 있어 받을지를 정하지 않는다.
    inks: Inks,
    /// 문단 모양. 모르면(종류를 바꿨거나 엔진이 새로 고를 문단) `None`.
    frame: Option<odt::Frame>,
    /// 그림이 빠진 문단이면 원문에서 쓰던 스타일.
    given: Option<odt::Model>,
    held: Held,
}

pub(super) fn unsupported() -> EngineError {
    refuse(ErrorCode::OdtEditUnsupported)
}

impl Row {
    fn object(&self) -> Option<&Object> {
        match &self.held {
            Held::New(o, _) => Some(o),
            _ => None,
        }
    }

    fn para(&self) -> odt::Para<'_> {
        (&self.text, self.level, &self.inks, self.frame, self.object(), self.given.as_ref())
    }
}

fn refuse(code: ErrorCode) -> EngineError {
    EngineError::new(code, "ODT 원본 서식대로 적을 수 없는 고침")
}

fn level_of(kind: ParaKind) -> Rank {
    match kind {
        ParaKind::Heading(n) => Rank::Heading(n),
        _ => Rank::Body,
    }
}

/// 글자 자리 → 바이트 자리. 글보다 뒤면 `None`.
fn byte_at(s: &str, chars: u32) -> Option<usize> {
    s.char_indices().map(|(i, _)| i).chain([s.len()]).nth(chars as usize)
}

fn char_len(s: &str) -> u32 {
    s.chars().count() as u32
}

/// 줄기 `spot`의 문단 `para`의 자리.
fn at(spot: Spot, para: usize, offset: u32) -> TextPos {
    let para = para as u32;
    match spot {
        None => TextPos { section: 0, para, offset, cell: vec![] },
        Some((host, control, cell)) => TextPos { section: 0, para: host, offset, cell: vec![CellStep { control, cell, para }] },
    }
}

/// 자리가 든 줄기와 그 안의 문단 번호. 칸 안의 칸이면 `PART_LOCKED`(그런 칸은 고치지 않는다).
fn spot_of(at: &TextPos) -> Result<(Spot, usize), EngineError> {
    match at.cell.as_slice() {
        _ if at.section != 0 => Err(EngineError::bad_position()),
        [] => Ok((None, at.para as usize)),
        [s] => Ok((Some((at.para, s.control, s.cell)), s.para as usize)),
        _ => Err(EngineError::part_locked(at.section, at.para)),
    }
}

/// 지금 줄기 `spot`의 원본. 칸이면 원본 블록 번호와 원본 칸 번호로 적은 자리도 준다(새 칸이면 자리가 없고 `Part::fresh`다). ODT에 없는 자리(표 칸이 아닌 것. 머리말 자리의
/// 꼴도 같다)는 `PART_LOCKED`.
fn part_of<'a>(odt: &'a OdtDoc, engine: &DocEngine, spot: Spot) -> Result<(&'a Part, Spot), EngineError> {
    let Some((para, control, cell)) = spot else { return Ok((&odt.body, None)) };
    let Origin::Orig { para: block, .. } = engine.journal().origin(0, para, &[]) else {
        // 새 문단에 놓은 새 표의 칸.
        return if engine.table_control(para) == Some(control) { Ok((&odt.fresh, None)) } else { Err(EngineError::part_locked(0, para)) };
    };
    let Some(cell) = engine.journal().cell_origin(0, block, control, cell) else {
        return if engine.table_control(para) == Some(control) { Ok((&odt.fresh, None)) } else { Err(EngineError::part_locked(0, para)) };
    };
    let was = (block, control, cell);
    odt.cells.get(&was).map(|p| (p, Some(was))).ok_or_else(|| EngineError::part_locked(0, para))
}

/// 줄기 `spot`(원본 `part`)의 문단 `p`를 읽는다. 조합 중 임시 글은 뺀다(편집 자리는 임시 글이 없는 문서 기준이다).
fn row(part: &Part, engine: &DocEngine, spot: Spot, p: usize) -> Result<Row, EngineError> {
    let pos = at(spot, p, 0);
    let block = match engine.journal().origin(0, pos.para, &pos.cell) {
        // 보일 조각이 없는 문서·칸의 빈 문단은 새 문단과 같다.
        Origin::Orig { .. } if part.frags.is_empty() => None,
        Origin::Orig { para, cell } => Some(cell.last().map_or(para, |s| s.para) as usize).filter(|b| *b < part.frags.len()),
        Origin::New => None,
        Origin::Unknown => return Err(unsupported()),
    };
    let mut text = engine.flow_text(spot, p).ok_or_else(EngineError::bad_position)?;
    if let Some((at, len)) = engine.composition_span() {
        if spot_of(at).is_ok_and(|w| w == (spot, p)) {
            let end = at.offset.saturating_add(len);
            if let (Some(a), Some(b)) = (byte_at(&text, at.offset), byte_at(&text, end)) {
                text.replace_range(a..b, "");
            }
        }
    }
    let held = if spot.is_none() { held(part, engine, p as u32, block) } else { Held::Nothing };
    let frame = engine.flow_shape(spot, p).map(|f| (engine.plain_shape(f.0), f.1));
    let worn = |b: usize| part.frames.get(b).is_none_or(|f| *f == frame);
    // 든 것이 사라졌거나 다른 것이 들어온 문단은 새 문단이다. 그림이 있던 문단이면 그 스타일은 남는다(목록에 들며 이웃의 모양을 입었으면 아니다).
    let was = block;
    let block = block.filter(|b| match held {
        Held::Nothing => part.thing(*b).is_none(),
        Held::Given(_) => true,
        Held::New(..) => false,
    });
    let given = was.filter(|b| block.is_none() && worn(*b) && matches!(part.thing(*b), Some(Thing::Picture(_)))).and_then(|b| part.map.frag(part.frags[b]));
    let given = given.map(|f| odt::Model { style: f.style.clone(), whole: true });
    let was = block.map(|b| (part.ranks[b], part.locked[b]));
    let own = was.map_or(Rank::Body, |w| w.0);
    let level = match was {
        Some((_, true)) => own,
        // 칸 안에서는 종류가 바뀌지 않고 새 문단은 본문이다.
        _ if spot.is_some() => own,
        _ => match engine.list_at(p as u32) {
            Some(at) => Rank::List(at),
            // 목록의 모양이 아니면 목록에서 나온 문단이다. 글자 모양이 섞여 종류를 알 수 없어도 그렇다.
            None => engine.para_kind(p as u32).map(level_of).unwrap_or(if own.spot().is_some() { Rank::Body } else { own }),
        },
    };
    // 목록에 들거나 나거나 옮긴 문단과 본문이 된 제목은 새 문단으로 적는다. 갈래는 제자리로 돌아왔어도 다른 문단의 모양을 입었으면 그렇다.
    let dressed = |b: &usize| spot.is_some() || part.locked[*b] || worn(*b);
    let block = block.filter(|b| level == own && dressed(b));
    Ok(Row { block, text, level, inks: Inks::new(), frame, given, held })
}

/// 본문 문단 `p`(원본 블록 `block`)에 글 대신 든 것. 새 표는 글까지, 새 그림은 크기까지만 읽는다(`dressed`).
fn held(part: &Part, engine: &DocEngine, p: u32, block: Option<usize>) -> Held {
    match block.and_then(|b| part.thing(b).map(|t| (b, t))) {
        Some((b, Thing::Table)) if engine.keeps_table(p, b as u32) => return Held::Given(None),
        Some((_, Thing::Picture(was))) => {
            if let Some(now) = engine.picture_now(p).filter(|n| n.bin == was.bin) {
                return Held::Given(Some((now.width, now.height)).filter(|s| *s != (was.width, was.height)));
            }
        }
        _ => {}
    }
    if let Some(shape) = new_table(None, part, engine, p) {
        return Held::New(Object::Table(shape), None);
    }
    match engine.picture_now(p) {
        // 파일 이름은 저장할 때 바이트에서 정한다. 적을 수 있는지는 이름을 가리지 않는다.
        Some(n) => Held::New(Object::Picture(NewPicture { file: "Pictures/0.png".to_owned(), width: n.width, height: n.height, alt: String::new() }), None),
        None => Held::Nothing,
    }
}

/// 문단 `p`의 새 표. `odt`가 있으면 글자의 모양도 읽는다. 표가 없으면 `None`.
fn new_table(odt: Option<&OdtDoc>, body: &Part, engine: &DocEngine, p: u32) -> Option<TableShape> {
    let (control, rows, cols, spots) = engine.grid_now(p, u32::MAX)?;
    let cells = (0..).zip(spots).map(|(i, ([row, col, row_span, col_span], _))| {
        let spot = Some((p, control, i));
        let n = engine.flow_len(spot)?;
        let paras = (0..n).map(|k| engine.flow_text(spot, k)).collect::<Option<_>>()?;
        let inks = odt.map_or_else(Vec::new, |odt| (0..n).map(|k| inks_at(odt, engine, spot, k)).collect());
        let models = (0..n).map(|k| body.models.get(&engine.flow_shape(spot, k)?).cloned()).collect();
        Some(ShapeCell { row, col, row_span, col_span, from: None, paras, inks, models })
    });
    Some(TableShape { rows, cols, cells: cells.collect::<Option<_>>()? })
}

/// 새로 넣은 것에 저장할 때 드는 것(글자의 모양, 그림 파일)을 채운다.
fn dressed(odt: &OdtDoc, part: &Part, engine: &DocEngine, p: u32, held: Held) -> Result<Held, EngineError> {
    match held {
        Held::New(Object::Table(_), _) => new_table(Some(odt), part, engine, p).map(|t| Held::New(Object::Table(t), None)).ok_or_else(EngineError::bad_position),
        Held::New(Object::Picture(pic), _) => {
            let bytes = engine.picture_now(p).and_then(|n| engine.picture_bytes(n.bin)).ok_or_else(|| EngineError::edit_failed("새 그림의 바이트가 없음"))?;
            let name = format!("Pictures/{}.{}", crate::engine::picture_store::name_of(&bytes.bytes), bytes.ext);
            Ok(Held::New(Object::Picture(NewPicture { file: name.clone(), ..pic }), Some(NewFile { name, bytes: bytes.bytes })))
        }
        held => Ok(held),
    }
}

/// 줄기 하나의 지금 문단 모두.
fn rows(part: &Part, engine: &DocEngine, spot: Spot) -> Result<Vec<Row>, EngineError> {
    let n = engine.flow_len(spot).ok_or_else(EngineError::bad_position)?;
    (0..n).map(|p| row(part, engine, spot, p)).collect()
}

/// 줄기 `spot`의 문단 `p`의 글자마다 모양.
fn inks_at(odt: &OdtDoc, engine: &DocEngine, spot: Spot, p: usize) -> Inks {
    let pos = at(spot, p, 0);
    // 조합 중인 임시 글이 섞인 문단은 글자 수가 맞지 않는다. 조합하는 동안은 저장하지 않는다.
    if engine.composition_span().is_some_and(|(c, _)| spot_of(c).is_ok_and(|w| w == (spot, p))) {
        return Inks::new();
    }
    let one = |s: Option<crate::engine::looks::Shade>, from: usize| {
        let Some((s, root)) = s.and_then(|s| odt.roots.get(s.look).cloned().map(|r| (s, r))) else {
            // 받은 모양이 아닌 글자(앱이 만든 글)는 저장본에서 달리 보일 것을 모두 적는다.
            let Some((look, base)) = engine.bare_look(&pos, from) else { return Ink::default() };
            return Ink { chain: Some(Default::default()), look: Some(Arc::new((look, odt::ASIAN))), base: Some(Arc::new(base)), ..Ink::default() };
        };
        Ink { chain: Some(root.0), look: Some(root.1), tone: s.tone, base: None }
    };
    let mut sides = odt::sides(&engine.flow_text(spot, p).unwrap_or_default()).into_iter();
    let mut out = Inks::new();
    let mut from = 0;
    for (n, s) in engine.shades(&pos) {
        let ink = one(s, from);
        from += n as usize;
        if n == 0 {
            // 빈 줄은 한글 쪽으로 본다(`look.rs`의 `frag`와 같다).
            let look = ink.look.as_ref().map(|l| Arc::new((l.0.clone(), odt::ASIAN)));
            out.push((0, Ink { look, ..ink }));
            continue;
        }
        let mut last = None;
        for _ in 0..n {
            let side = sides.next();
            match out.last_mut() {
                Some((n, _)) if last == Some(side) => *n += 1,
                _ => {
                    let look = ink.look.as_ref().map(|l| match side {
                        Some(s) if s != l.1 => Arc::new((l.0.clone(), s)),
                        _ => l.clone(),
                    });
                    out.push((1, Ink { look, ..ink.clone() }));
                }
            }
            last = Some(side);
        }
    }
    out
}

/// `rows`와 같고 글자의 모양도 읽는다.
fn shown_rows(odt: &OdtDoc, part: &Part, engine: &DocEngine, spot: Spot) -> Result<Vec<Row>, EngineError> {
    let mut out = rows(part, engine, spot)?;
    for (p, r) in out.iter_mut().enumerate() {
        if matches!(r.held, Held::Nothing) {
            r.inks = inks_at(odt, engine, spot, p);
        }
        if spot.is_none() {
            r.held = dressed(odt, part, engine, p as u32, std::mem::take(&mut r.held))?;
        }
    }
    Ok(out)
}

/// 지금 문서: 본문 문단들과, 처음과 달라진 칸들(원본 블록 번호로 적은 자리)의 문단들.
pub(crate) struct Page {
    body: Vec<Row>,
    cells: Vec<(CellAt, Vec<Row>)>,
    /// 줄이나 칸을 넣고 뺀 표(표 조각 → 짜임).
    shapes: BTreeMap<usize, TableShape>,
    /// `cells`의 칸마다 지금 자리.
    spots: Vec<CellAt>,
    /// 달라진 문단과 표가 보이는 모양. 저장할 때만 뜬다(`snap`).
    seen: Option<Arc<Seen>>,
}

/// 저장할 문서를 읽는다: `page`와, 달라진 문단과 표가 화면에 보이는 모양. 저장은 저장본을 다시 읽어 그 모양과 견준다.
pub(super) fn snap(odt: &OdtDoc, engine: &DocEngine) -> Result<Page, EngineError> {
    let page = page(odt, engine, true)?;
    let seen = seen(odt, engine, &page).ok_or_else(|| EngineError::edit_failed("화면의 모양을 읽지 못함"))?;
    Ok(Page { seen: Some(Arc::new(seen)), ..page })
}

fn seen(odt: &OdtDoc, engine: &DocEngine, page: &Page) -> Option<Seen> {
    let mut out = Seen { basics: engine.basics()?, paras: Vec::new(), tables: Vec::new(), heads: engine.heads_seen()? };
    for (p, r) in page.body.iter().enumerate() {
        let reshaped = || r.block.is_some_and(|b| page.shapes.contains_key(&odt.body.frags[b]));
        match &r.held {
            Held::New(Object::Table(_), _) => out.tables.push((p, engine.table_seen(p as u32)?)),
            Held::Given(_) if reshaped() => out.tables.push((p, engine.table_seen(p as u32)?)),
            Held::Given(_) => {}
            Held::Nothing | Held::New(..) if differs(&odt.body, r) => out.paras.push((p, None, 0, engine.para_seen(None, p)?)),
            _ => {}
        }
    }
    for ((was, rows), spot) in page.cells.iter().zip(&page.spots) {
        // 줄과 칸을 바꾼 표는 통째로 떴다.
        if odt.tables.get(&was.0).is_some_and(|t| page.shapes.contains_key(&t.1)) {
            continue;
        }
        for (k, _) in rows.iter().enumerate().filter(|(_, r)| odt.cells.get(was).is_none_or(|part| differs(part, r))) {
            out.paras.push((spot.0 as usize, Some(spot.2 as usize), k, engine.para_seen(Some(*spot), k)?));
        }
    }
    Some(out)
}

/// 원본 문단이 아니거나 글이나 모양이 원본과 달라진 문단인가.
fn differs(part: &Part, r: &Row) -> bool {
    let Some(b) = r.block else { return true };
    let kept = || part.map.frag(part.frags[b]).is_some_and(|f| odt::untouched(&part.map, f, &r.inks));
    let framed = part.frames.get(b).is_none_or(|f| *f == r.frame);
    !part.locked[b] && !(r.text == part.base[b] && r.level == part.ranks[b] && framed && kept())
}

/// 지금 문서를 읽는다. 잠긴 칸이 달라졌으면 `PART_LOCKED`(편집 전 검사가 막으므로 있을 수 없는 일이다). `looks`면 글자의 모양도 읽는다.
pub(super) fn page(odt: &OdtDoc, engine: &DocEngine, looks: bool) -> Result<Page, EngineError> {
    let read = |part: &Part, spot: Spot| if looks { shown_rows(odt, part, engine, spot) } else { rows(part, engine, spot) };
    let body = read(&odt.body, None)?;
    let (mut cells, mut spots) = (Vec::new(), Vec::new());
    let mut shapes = BTreeMap::new();
    for (p, block) in body.iter().enumerate().filter_map(|(p, r)| Some((p as u32, r.block? as u32))) {
        let mut now: BTreeMap<u32, u32> = BTreeMap::new();
        let table = odt.tables.get(&block).filter(|t| engine.journal().regridded(0, block, t.0));
        if let Some((_, frag)) = table {
            let (shape, places) = shape_of(odt, engine, p, block, looks).ok_or_else(EngineError::bad_position)?;
            if odt.body.map.table(*frag).is_none_or(|t| TableShape::of(t) != shape) {
                shapes.insert(*frag, shape);
            }
            now = places;
        }
        for (was, part) in odt.cells.range((block, 0, 0)..=(block, u32::MAX, u32::MAX)) {
            // 없어진 칸은 볼 것이 없다.
            let Some(cell) = (if table.is_some() { now.get(&was.2).copied() } else { Some(was.2) }) else { continue };
            let spot = Some((p, was.1, cell));
            let n = engine.flow_len(spot).ok_or_else(EngineError::bad_position)?;
            let look = |i: usize| match part.frags.get(i).and_then(|f| part.map.frag(*f)) {
                Some(f) if looks && !part.shut && !part.locked[i] => odt::untouched(&part.map, f, &inks_at(odt, engine, spot, i)),
                _ => true,
            };
            let same = |i: usize| engine.flow_text(spot, i).as_ref() == part.base.get(i) && look(i);
            if n == part.base.len() && (0..n).all(same) && !shuffled(engine, *was) {
                continue;
            }
            if part.shut {
                return Err(EngineError::part_locked(0, p));
            }
            cells.push((*was, read(part, spot)?));
            spots.push((p, was.1, cell));
        }
    }
    Ok(Page { body, cells, shapes, spots, seen: None })
}

/// 문단 `p`(원본 블록 `block`)의 표의 지금 짜임과, 남아 있는 원본 칸마다 지금 번호.
fn shape_of(odt: &OdtDoc, engine: &DocEngine, p: u32, block: u32, looks: bool) -> Option<(TableShape, BTreeMap<u32, u32>)> {
    let (control, rows, cols, spots) = engine.grid_now(p, block)?;
    let mut now = BTreeMap::new();
    let mut cells = Vec::with_capacity(spots.len());
    for (i, ([row, col, row_span, col_span], from)) in (0..).zip(spots) {
        let (mut paras, mut inks) = (Vec::new(), Vec::new());
        match from {
            Some(o) => drop(now.insert(o, i)),
            None => {
                let spot = Some((p, control, i));
                let n = engine.flow_len(spot)?;
                paras = (0..n).map(|k| engine.flow_text(spot, k)).collect::<Option<_>>()?;
                if looks {
                    inks = (0..n).map(|k| inks_at(odt, engine, spot, k)).collect();
                }
            }
        }
        cells.push(ShapeCell { row, col, row_span, col_span, from: from.map(|o| o as usize), paras, inks, models: Vec::new() });
    }
    Some((TableShape { rows, cols, cells }, now))
}

/// 지금 문서에 남아 있는 원본 조각 하나. 다른 형식으로 저장할 때 그 링크와 책갈피를 찾는다.
pub(super) struct Given<'a> {
    pub para: usize,
    /// 표 칸이면 (칸, 칸 안의 문단).
    pub cell: Option<(usize, usize)>,
    pub map: &'a OdtMap,
    pub frag: &'a odt::Frag,
    /// 글이 받은 그대로다.
    pub same: bool,
}

pub(super) fn given<'a>(odt: &'a OdtDoc, engine: &DocEngine) -> Vec<Given<'a>> {
    let one = |part: &'a Part, spot: Spot, p: usize| {
        let r = row(part, engine, spot, p).ok()?;
        let block = r.block?;
        let frag = part.map.frag(*part.frags.get(block)?)?;
        let (para, cell) = spot.map_or((p, None), |s| (s.0 as usize, Some((s.2 as usize, p))));
        Some((block as u32, Given { para, cell, map: &part.map, frag, same: r.text == frag.plain_text }))
    };
    let mut out = Vec::new();
    for p in 0..engine.flow_len(None).unwrap_or(0) {
        let Some((block, own)) = one(&odt.body, None, p) else { continue };
        let Some((control, _, _, spots)) = engine.grid_now(p as u32, block) else {
            out.push(own);
            continue;
        };
        // 표는 칸마다의 조각으로 본다.
        for (i, was) in (0..).zip(spots).filter_map(|(i, s)| Some((i, s.1?))) {
            let Some(part) = odt.cells.get(&(block, control, was)) else { continue };
            let spot = Some((p as u32, control, i));
            out.extend((0..engine.flow_len(spot).unwrap_or(0)).filter_map(|k| Some(one(part, spot, k)?.1)));
        }
    }
    out
}

fn list_key((para, control, cell): CellAt) -> ListKey {
    ListKey { section: 0, para, outer: Vec::new(), control, cell }
}

/// 칸 문단들이 원본 차례 그대로가 아닌가(글이 같아도 새 문단이 섞였을 수 있다).
fn shuffled(engine: &DocEngine, was: CellAt) -> bool {
    engine.journal().cell_list(&list_key(was)).is_some_and(|m| m.iter().zip(0..).any(|(o, i)| *o != Some(i)))
}

/// 무리 하나(`rows`의 첫 문단이 머리)를 고침으로. `next`는 그 뒤에 남아 있는 첫 원본 블록이다. 문단마다 저장될 갈래를 준다.
fn run_edits(part: &Part, rows: &[Row], next: usize, out: &mut OdtEdits) -> Result<Vec<Rank>, ErrorCode> {
    if part.fresh {
        // 적을 수 있는 글인지만 본다. 글은 표의 짜임에 든다(`shape_of`).
        let ok = rows.iter().all(|r| odt::plain_ok(&r.text));
        return if ok { Ok(vec![Rank::Body; rows.len()]) } else { Err(ErrorCode::OdtEditUnsupported) };
    }
    let Some(head) = rows.first() else { return Ok(Vec::new()) };
    let paras: Vec<odt::Para> = rows.iter().map(Row::para).collect();
    let Some(b) = head.block else {
        // 보일 조각이 없는 문서·칸.
        if part.frags.is_empty() && paras.len() == 1 && head.text.is_empty() && head.object().is_none() {
            return Ok(vec![Rank::Body]);
        }
        // 첫 원본들이 사라졌다. 마지막에 사라진 것이 표나 그림이면 그 뒤의 조각들과 견준다.
        let gone = (0..next).rev().find(|b| part.thing(*b).is_some());
        let from = gone.map_or(0, |g| g + 1);
        drop_things(part, 0..from, out)?;
        if part.locked[from..next].contains(&true) {
            return Err(ErrorCode::PartLocked);
        }
        out.runs.extend(part.frags.first());
        let run = Run { after: gone.map(|g| part.frags[g]), frags: &part.frags[from..next], paras: &paras, pinned: false, frames: part.frames.get(from..next).unwrap_or_default(), models: &part.models };
        return Ok(odt::divide(&part.map, &run, out));
    };
    let locked = part.locked[b];
    if next <= b {
        return Err(ErrorCode::OdtEditUnsupported);
    }
    // 표나 그림이 사라졌으면 그 앞의 조각들만 견준다. 그 뒤에서 사라진 조각의 글은 새 문단으로 적는다(글자의 모양은 따로 적는다).
    let end = (b + 1..next).find(|k| part.thing(*k).is_some()).unwrap_or(next);
    drop_things(part, end..next, out)?;
    if part.locked[b + 1..end].contains(&true) || (locked && head.text != part.base[b]) {
        return Err(ErrorCode::PartLocked);
    }
    if let Held::Given(Some(size)) = head.held {
        out.sized.insert(part.frags[b], size);
    }
    let pinned = b > 0 || part.front_fixed;
    let kept = || locked || part.map.frag(part.frags[b]).is_some_and(|f| odt::untouched(&part.map, f, &head.inks));
    if rows.len() == 1 && next == b + 1 && head.text == part.base[b] && kept() && (locked || pinned || head.level == part.ranks[b]) {
        return Ok(vec![part.ranks[b]]);
    }
    out.runs.insert(part.frags[b]);
    if !locked {
        let run = Run { after: None, frags: &part.frags[b..end], paras: &paras, pinned, frames: part.frames.get(b..end).unwrap_or_default(), models: &part.models };
        return Ok(odt::divide(&part.map, &run, out));
    }
    let run = Run { after: Some(part.frags[b]), frags: &part.frags[b + 1..end], paras: &paras[1..], pinned: false, frames: part.frames.get(b + 1..end).unwrap_or_default(), models: &part.models };
    let mut levels = vec![head.level];
    levels.extend(odt::divide(&part.map, &run, out));
    Ok(levels)
}

/// 사라진 블록들 `gone`을 뺀다: 표와 그림은 통째로, 문단은 그대로.
fn drop_things(part: &Part, gone: std::ops::Range<usize>, out: &mut OdtEdits) -> Result<(), ErrorCode> {
    for b in gone {
        match part.thing(b) {
            Some(_) => out.dropped.push(part.frags[b]),
            None if part.locked[b] => return Err(ErrorCode::PartLocked),
            None => out.removed.push(part.frags[b]),
        }
    }
    Ok(())
}

/// 줄기 하나의 지금 문단들을 고침으로 옮긴다. 문단마다 저장될 갈래도 준다.
fn part_edits(part: &Part, rows: &[Row]) -> Result<(OdtEdits, Vec<Rank>), ErrorCode> {
    let n = part.frags.len();
    let mut out = OdtEdits { inked: true, ..OdtEdits::default() };
    let mut levels = Vec::with_capacity(rows.len());
    let mut at = 0;
    while at < rows.len() {
        let end = (at + 1..rows.len()).find(|i| rows[*i].block.is_some()).unwrap_or(rows.len());
        let next = rows.get(end).and_then(|r| r.block).unwrap_or(n);
        levels.extend(run_edits(part, &rows[at..end], next, &mut out)?);
        at = end;
    }
    Ok((out, levels))
}

/// 줄기마다의 고침을 문서의 고침 하나로 모은다.
fn collect(parts: Vec<(Option<(usize, usize)>, OdtEdits)>) -> OdtEdits {
    let mut out = OdtEdits { inked: true, ..OdtEdits::default() };
    for (key, edits) in parts {
        match key {
            Some(_) if edits.is_empty() => {}
            Some(key) => drop(out.cells.insert(key, edits)),
            // 새 칸의 고침은 늘 비어 있다.
            None if edits.is_empty() => {}
            None => out = OdtEdits { cells: out.cells, ..edits },
        }
    }
    out
}

/// 지금 문서를 고침으로 옮긴다. 편집 전 검사와 저장이 함께 쓴다. 옮길 수 없으면 까닭(잠긴 조각이 바뀌거나 사라지면 `PART_LOCKED`).
pub(super) fn edits_of(odt: &OdtDoc, page: &Page) -> Result<OdtEdits, ErrorCode> {
    Ok(whole(odt, page)?.0)
}

/// `edits_of`와 같고 본문 문단마다 저장될 갈래도 준다.
fn whole(odt: &OdtDoc, page: &Page) -> Result<(OdtEdits, Vec<Rank>), ErrorCode> {
    let (body, levels) = part_edits(&odt.body, &page.body)?;
    let mut parts = vec![(None, body)];
    for (was, rows) in &page.cells {
        let part = odt.cells.get(was).ok_or(ErrorCode::OdtEditUnsupported)?;
        parts.push((part.key, part_edits(part, rows)?.0));
    }
    let mut files: Vec<NewFile> = Vec::new();
    for r in &page.body {
        if let Held::New(_, Some(f)) = &r.held {
            if !files.contains(f) {
                files.push(f.clone());
            }
        }
    }
    Ok((OdtEdits { shapes: page.shapes.clone(), files, seen: page.seen.clone(), ..collect(parts) }, levels))
}

/// 표나 그림 명령, 글자 모양을 바꾸는 명령을 한 뒤의 문서를 화면에 보이는 대로 저장할 수 있는가(`source::judge`).
pub(super) fn fits(odt: &OdtDoc, engine: &DocEngine) -> Result<(), EngineError> {
    let page = page(odt, engine, true)?;
    let (edits, levels) = whole(odt, &page).map_err(refuse)?;
    // 새 쪽에서 시작하는 문단이 다른 문단의 모양을 입었으면, 그 모양으로 새 쪽을 여는 스타일이 원문에 없다. 받으면 저장에서 막힌다.
    let torn = |(p, r): (usize, &Row)| {
        let plain = r.block.is_none() && r.given.is_none() && matches!(r.held, Held::Nothing) && !r.level.heading();
        p > 0 && plain && r.frame.is_some_and(|f| f.1 && !odt.body.models.contains_key(&f))
    };
    if !levels.into_iter().eq(page.body.iter().map(|r| r.level)) || page.body.iter().enumerate().any(torn) {
        return Err(unsupported());
    }
    odt::can_write(&odt.body.map, &edits).map_err(refuse)
}

/// 문단 안 글 바꾸기 하나(넣기·지우기·바꾸기)의 자리와 새 글. 그 밖의 명령은 `None`.
fn text_step(cmd: &EditCmd) -> Option<(&TextPos, &TextPos, &str)> {
    match cmd {
        EditCmd::InsertText { at, text } => Some((at, at, text)),
        EditCmd::DeleteRange { from, to } if from.para == to.para && from.cell == to.cell => Some((from, to, "")),
        EditCmd::ReplaceRange { start, end, text, .. } => Some((start, end, text)),
        _ => None,
    }
}

/// 명령이 일하는 자리(처음과 끝). 받지 않는 명령이면 `None`.
fn ends(cmd: &EditCmd) -> Option<(&TextPos, &TextPos)> {
    match cmd {
        EditCmd::DeleteRange { from, to } => Some((from, to)),
        EditCmd::SplitParagraph { at } | EditCmd::JoinWithPrevious { at } => Some((at, at)),
        EditCmd::FormatChars { start, end, .. } if is_ink(cmd) => Some((start, end)),
        EditCmd::SetBlockKind { start, end, block: BlockKind::Body | BlockKind::Bullet | BlockKind::Number } if start.cell.is_empty() && end.cell.is_empty() => Some((start, end)),
        _ => text_step(cmd).map(|(a, b, _)| (a, b)),
    }
}

/// 원문에 적을 수 있는 글자 모양만 주는 명령인가.
pub(super) fn is_ink(cmd: &EditCmd) -> bool {
    matches!(cmd, EditCmd::FormatChars { props, .. } if props.code.is_none() && props.link.is_none() && props.brush.is_none())
}

/// 문단의 종류를 바꾸는 명령인가.
pub(super) fn is_kind(cmd: &EditCmd) -> bool {
    matches!(cmd, EditCmd::SetBlockKind { .. })
}

/// 범위의 문단이 모두 목록에 들고 날 수 있고 같은 종류면 그 종류(`FormatState.block`). 깊이는 가리지 않는다.
pub(super) fn block_state(odt: &OdtDoc, engine: &DocEngine, a: &TextPos, b: &TextPos) -> Option<BlockKind> {
    let (None, p, q) = place(a, b).ok()? else { return None };
    let one = |k: usize| {
        let r = row(&odt.body, engine, None, k).ok()?;
        let free = matches!(r.held, Held::Nothing) && !r.block.is_some_and(|b| odt.body.locked[b]) && !odt.body.shut;
        match r.level {
            _ if !free => None,
            Rank::Body => Some(BlockKind::Body),
            Rank::Heading(n) => Some(BlockKind::Heading(n)),
            Rank::List(s) if s.follow => None,
            Rank::List(s) => Some(if s.ordered { BlockKind::Number } else { BlockKind::Bullet }),
        }
    };
    let first = one(p.min(q))?;
    (p.min(q) + 1..=p.max(q)).all(|k| one(k) == Some(first)).then_some(first)
}

/// 글자 모양 명령들이 건너뛸 잠긴 문단의 수.
pub(super) fn shut(odt: &OdtDoc, engine: &DocEngine, cmds: &[EditCmd]) -> u32 {
    let one = |cmd: &EditCmd| -> usize {
        let EditCmd::FormatChars { start, end, .. } = cmd else { return 0 };
        let Ok((spot, p, q)) = place(start, end) else { return 0 };
        let Ok((part, _)) = part_of(odt, engine, spot) else { return q.saturating_sub(p) + 1 };
        let rows = (p..=q).filter_map(|k| row(part, engine, spot, k).ok());
        rows.filter(|r| !r.text.is_empty() && (part.shut || r.block.is_some_and(|b| part.locked[b]))).count()
    };
    if cmds.iter().all(is_ink) { cmds.iter().map(one).sum::<usize>() as u32 } else { 0 }
}

/// 자리 `a`~`b`가 든 줄기와 두 문단 번호. 줄기가 다르면 `BAD_POSITION`.
fn place(a: &TextPos, b: &TextPos) -> Result<(Spot, usize, usize), EngineError> {
    let ((spot, p), (other, q)) = (spot_of(a)?, spot_of(b)?);
    if spot == other {
        Ok((spot, p, q))
    } else {
        Err(EngineError::bad_position())
    }
}

/// 문단 안 글을 바꾼다.
fn put(text: &mut String, a: u32, b: u32, new: &str) -> Result<(), EngineError> {
    match (byte_at(text, a), byte_at(text, b)) {
        (Some(x), Some(y)) if x <= y => {
            text.replace_range(x..y, new);
            Ok(())
        }
        _ => Err(EngineError::bad_position()),
    }
}

/// 글자를 치는 무리 하나.
struct TypedRun<'a> {
    part: &'a Part,
    spot: Spot,
    /// 첫 문단 번호.
    head: usize,
    rows: Vec<Row>,
    /// 다음 원본 블록.
    next: usize,
}

/// 글자 치기: 건드린 문단이 든 무리만 읽어 본다. 종류를 맞춰야 하거나 한도 가까이 큰 문서면 거짓 — 전체를 보는 길로 간다.
fn typing_fits(odt: &OdtDoc, engine: &DocEngine, cmds: &[EditCmd]) -> Result<bool, EngineError> {
    // 크기 한도는 고침을 모두 더해야 안다.
    if odt.body.map.content_xml().len() as u64 > odt::MAX_CONTENT_BYTES / 2 {
        return Ok(false);
    }
    let mut runs: Vec<TypedRun> = Vec::new();
    for cmd in cmds {
        let Some((a, b, new)) = text_step(cmd) else { return Ok(false) };
        let (spot, p, q) = place(a, b)?;
        let k = match runs.iter().position(|r| r.spot == spot && (r.head..r.head + r.rows.len()).contains(&p)) {
            Some(k) => k,
            None => {
                let (part, was) = part_of(odt, engine, spot)?;
                let count = engine.flow_len(spot).filter(|n| p < *n).ok_or_else(EngineError::bad_position)?;
                if part.shut {
                    return Err(EngineError::part_locked(0, a.para));
                }
                let origins = match was {
                    None => engine.journal().section(0),
                    Some(was) => engine.journal().cell_list(&list_key(was)),
                };
                // 새 칸의 문단은 모두 새 문단이다.
                let origin = |p: usize| if part.fresh { None } else { origins.map_or(Some(p as u32), |m| m.get(p).copied().flatten()) };
                let head = (0..=p).rev().find(|i| origin(*i).is_some()).unwrap_or(0);
                let end = (p + 1..count).find(|i| origin(*i).is_some()).unwrap_or(count);
                let next = (end < count).then(|| origin(end)).flatten().map_or(part.frags.len(), |b| b as usize);
                let rows = (head..end).map(|i| row(part, engine, spot, i)).collect::<Result<_, _>>()?;
                runs.push(TypedRun { part, spot, head, rows, next });
                runs.len() - 1
            }
        };
        let run = &mut runs[k];
        let row = &mut run.rows[p - run.head];
        if row.block.is_some_and(|b| run.part.locked[b]) {
            return Err(EngineError::part_locked(0, a.para));
        }
        if p != q {
            return Err(EngineError::bad_position());
        }
        put(&mut row.text, a.offset, b.offset, new)?;
    }
    // 표와 그림이 새로 들거나 빠진 곳은 전체를 보는 길로 간다.
    for run in runs.iter().filter(|r| r.spot.is_none()) {
        let from = run.rows.first().and_then(|r| r.block).unwrap_or(0);
        let things = run.rows.iter().any(|r| matches!(r.held, Held::New(..))) || (from + 1..run.next).any(|b| run.part.thing(b).is_some());
        let head = run.part.frags.is_empty() || run.rows.first().is_some_and(|r| r.block.is_some());
        if things || !head || (run.next < run.part.frags.len() && run.part.thing(run.next).is_some() && row(run.part, engine, None, run.head + run.rows.len())?.block.is_none()) {
            return Ok(false);
        }
    }
    let mut parts: Vec<(Option<(usize, usize)>, OdtEdits)> = Vec::new();
    for run in &runs {
        let k = parts.iter().position(|e| e.0 == run.part.key).unwrap_or_else(|| {
            parts.push((run.part.key, OdtEdits { inked: true, ..OdtEdits::default() }));
            parts.len() - 1
        });
        let levels = run_edits(run.part, &run.rows, run.next, &mut parts[k].1).map_err(refuse)?;
        if !levels.into_iter().eq(run.rows.iter().map(|r| r.level)) {
            return Ok(false);
        }
    }
    let edits = collect(parts);
    // 목록의 태그와 번호는 문서 전체를 보아야 정해진다.
    if odt::weaves(&odt.body.map, &edits) {
        return Ok(false);
    }
    odt::can_write(&odt.body.map, &edits).map_err(refuse)?;
    Ok(true)
}

/// 묶음을 보고 풀어 돌려준다(머리 주석). 거절이면 엔진은 그대로다.
pub(super) fn expand(odt: &OdtDoc, engine: &DocEngine, cmds: Vec<EditCmd>) -> Result<Vec<EditCmd>, EngineError> {
    // 표와 그림의 명령. 적을 수 있는지는 한 뒤에 본다(`fits`).
    match &cmds[..] {
        [EditCmd::TableInsertRow { table, .. }
        | EditCmd::TableInsertCol { table, .. }
        | EditCmd::TableDeleteRows { table, .. }
        | EditCmd::TableDeleteCols { table, .. }] => return open_table(odt, engine, table, false).and_then(|()| keeps_shape(odt, engine, &cmds[0])).map(|()| cmds),
        [EditCmd::TableDelete { table }] => return open_table(odt, engine, table, true).map(|()| cmds),
        [EditCmd::DeletePicture { target }] => return open_picture(odt, engine, target).map(|()| cmds),
        [EditCmd::SetPicture { target, dx: 0, dy: 0, placement: None | Some(Placement::Inline), .. }] => return open_picture(odt, engine, target).map(|()| cmds),
        [EditCmd::TableCreate { at, .. } | EditCmd::InsertPicture { at, .. }] => return room_for(odt, engine, at, &cmds[0]),
        _ => {}
    }
    // 문단 모양·종류와 다른 표·그림 명령은 아직 받지 않는다.
    if !cmds.iter().all(|c| ends(c).is_some()) {
        return Err(unsupported());
    }
    if cmds.iter().all(|c| text_step(c).is_some()) && typing_fits(odt, engine, &cmds)? {
        return Ok(cmds);
    }
    let mut now = page(odt, engine, false)?;
    // 건드린 줄기들. 마지막으로 건드린 것이 끝에 온다: 커서는 그 줄기에 남는다.
    let mut walks: Vec<Walk> = Vec::new();
    // 모양만 입힐 때는 잠긴 칸을 건너뛴다. 모두 잠겼으면 거절한다.
    let looks = cmds.iter().all(is_ink);
    // 사람이 친 Enter 하나인가. 붙여 넣은 여러 줄의 빈 줄은 목록을 끝내지 않는다.
    let typed = cmds.len() == 1;
    let mut closed = None;
    for cmd in cmds {
        let (a, b) = ends(&cmd).ok_or_else(unsupported)?;
        if looks && place(a, b).is_ok_and(|w| part_of(odt, engine, w.0).map_or(true, |p| p.0.shut)) {
            closed.get_or_insert(a.para);
            continue;
        }
        let (spot, p, q) = place(a, b)?;
        let mut w = match walks.iter().position(|w| w.spot == spot) {
            Some(k) => walks.remove(k),
            // 표가 든 문단의 번호가 밀렸다(머리 주석).
            None if walks.iter().any(|w| w.spot.is_none() && w.moved) => return Err(unsupported()),
            None => {
                let (part, was) = part_of(odt, engine, spot)?;
                if part.shut {
                    return Err(EngineError::part_locked(0, a.para));
                }
                let rows = match was {
                    None if part.fresh => rows(part, engine, spot)?,
                    None => std::mem::take(&mut now.body),
                    Some(was) => match now.cells.iter().position(|c| c.0 == was) {
                        Some(k) => now.cells.swap_remove(k).1,
                        None => rows(part, engine, spot)?,
                    },
                };
                let start = at(spot, 0, 0);
                Walk { part, spot, rows, out: Vec::new(), caret: start.clone(), left: start, moved: false, typed, followed: false }
            }
        };
        if p.max(q) >= w.rows.len() {
            return Err(EngineError::bad_position());
        }
        w.step(cmd, p, q)?;
        walks.push(w);
    }
    if let Some(p) = closed.or(walks.first().map(|w| w.caret.para)).filter(|_| looks && walks.iter().all(|w| w.out.is_empty())) {
        return Err(EngineError::part_locked(0, p));
    }
    let body = walks.iter().find(|w| w.spot.is_none());
    if walks.len() > 1 && body.is_some_and(|w| w.moved) {
        return Err(unsupported());
    }
    let mut parts = Vec::new();
    if body.is_none() {
        parts.push((None, part_edits(&odt.body, &now.body).map_err(refuse)?.0));
    }
    for (was, rows) in &now.cells {
        let part = odt.cells.get(was).ok_or_else(unsupported)?;
        parts.push((part.key, part_edits(part, rows).map_err(refuse)?.0));
    }
    let mut out = Vec::new();
    for w in walks {
        let key = w.part.key;
        let (cmds, edits) = w.finish()?;
        out.extend(cmds);
        parts.push((key, edits));
    }
    let shapes = std::mem::take(&mut now.shapes);
    odt::can_write(&odt.body.map, &OdtEdits { shapes, ..collect(parts) }).map_err(refuse)?;
    Ok(out)
}

/// 줄과 칸을 넣고 빼거나(`whole`이면 통째로 지우거나) 할 수 있는 표인가.
fn open_table(odt: &OdtDoc, engine: &DocEngine, table: &TableRef, whole: bool) -> Result<(), EngineError> {
    let shut = || EngineError::part_locked(table.section, table.para);
    if table.section != 0 || !table.cell.is_empty() || engine.table_control(table.para) != Some(table.control) {
        return Err(shut());
    }
    let row = row(&odt.body, engine, None, table.para as usize)?;
    let open = match (&row.held, row.block) {
        (Held::New(..), _) => true,
        (Held::Given(_), Some(b)) => whole || odt.tables.get(&(b as u32)).is_some_and(|t| t.0 == table.control),
        _ => false,
    };
    if open { Ok(()) } else { Err(shut()) }
}

/// 받은 표에서 지워도 되는 줄과 칸인가. 받은 칸이 하나도 남지 않으면 표의 모양을 적을 데가 없고, 화면에 보이지 않는 것이 든 칸은 말없이 지우지
/// 않는다.
fn keeps_shape(odt: &OdtDoc, engine: &DocEngine, cmd: &EditCmd) -> Result<(), EngineError> {
    let (table, by_row, from, to) = match cmd {
        EditCmd::TableDeleteRows { table, top, bottom } => (table, true, *top, *bottom),
        EditCmd::TableDeleteCols { table, left, right } => (table, false, *left, *right),
        _ => return Ok(()),
    };
    let row = row(&odt.body, engine, None, table.para as usize)?;
    let (Held::Given(_), Some(b)) = (&row.held, row.block) else { return Ok(()) };
    let Some((_, rows, cols, spots)) = engine.grid_now(table.para, b as u32) else { return Ok(()) };
    let end = to.saturating_add(1);
    if from == 0 && end >= if by_row { rows } else { cols } {
        return Ok(()); // 엔진이 까닭을 대며 거절한다(`LAST_ROW`·`LAST_COL`).
    }
    // 범위 밖에 걸친 칸은 줄어들 뿐 남는다.
    let (gone, left): (Vec<_>, Vec<_>) = spots.iter().filter_map(|(at, was)| Some((at, (*was)? as usize))).partition(|(at, _)| {
        let (at, n) = if by_row { (at[0], at[2]) } else { (at[1], at[3]) };
        at >= from && at + n <= end
    });
    let given = odt.body.map.table(odt.body.frags[b]);
    let unseen = |i: usize| given.and_then(|t| t.cells.get(t.grid.get(i)?.cell?)).is_some_and(|c| c.unseen);
    if gone.iter().any(|g| unseen(g.1)) {
        return Err(EngineError::new(ErrorCode::SideEffectLocked, "지울 줄이나 칸에 보이지 않는 것이 있음"));
    }
    if left.is_empty() { Err(unsupported()) } else { Ok(()) }
}

/// 지우거나 크기를 바꿀 수 있는 그림인가.
fn open_picture(odt: &OdtDoc, engine: &DocEngine, target: &PicRef) -> Result<(), EngineError> {
    let there = target.section == 0 && target.cell.is_empty() && engine.picture_now(target.para).is_some_and(|n| n.control == target.control);
    let row = if there { Some(row(&odt.body, engine, None, target.para as usize)?) } else { None };
    if row.is_some_and(|r| !matches!(r.held, Held::Nothing)) { Ok(()) } else { Err(EngineError::part_locked(target.section, target.para)) }
}

/// 그림이나 새 표는 새 본문 문단 하나를 차지한다: 글 가운데면 문단을 나누고 그 사이에 둔다. 자리를 만드는 명령들과 `cmd`를 준다.
fn room_for(odt: &OdtDoc, engine: &DocEngine, pos: &TextPos, cmd: &EditCmd) -> Result<Vec<EditCmd>, EngineError> {
    if pos.section != 0 || !pos.cell.is_empty() {
        return Err(unsupported());
    }
    let start = at(None, 0, 0);
    let rows = rows(&odt.body, engine, None)?;
    let mut w = Walk { part: &odt.body, spot: None, rows, out: Vec::new(), caret: start.clone(), left: start, moved: false, typed: false, followed: true };
    let p = pos.para as usize;
    if p >= w.rows.len() || pos.offset > w.len(p) {
        return Err(EngineError::bad_position());
    }
    // 테두리는 화면에 그리지 않는다. 테두리를 두른 문단 곁에 난 자리가 그 모양을 이으면 표의 칸마다 상자가 생기므로, 테두리 없는 본문이 있으면 그
    // 모양으로 둔다. 테두리를 두른 빈 줄(구분선)은 표로 바꾸지 않고 그 아래에 놓는다.
    let plain = engine.plain_body(p);
    let boxed = |f: Option<odt::Frame>| f.is_some_and(|f| engine.edged(f.0));
    let keep = plain.is_some() && matches!(cmd, EditCmd::TableCreate { .. }) && boxed(w.rows[p].frame);
    let had = w.rows.len();
    let k = w.room(p, pos.offset, keep)?;
    let more = w.rows.len() - had;
    let worn = w.rows[k].frame.or_else(|| k.checked_sub(1).and_then(|b| w.rows[b].frame));
    if let Some(n) = plain.filter(|_| more > 0 && boxed(worn)).map(|n| if n < k { n } else { n + more }) {
        w.set(at(None, k, 0), BlockKind::Same(n as u32));
        w.rows[k].frame = w.rows[n].frame.map(|f| (f.0, false));
    }
    let (mut out, _) = w.finish()?;
    let mut put = cmd.clone();
    if let EditCmd::TableCreate { at: to, .. } | EditCmd::InsertPicture { at: to, .. } = &mut put {
        *to = at(None, k, 0);
    }
    if let EditCmd::InsertPicture { placement, .. } = &mut put {
        *placement = Placement::Inline;
    }
    out.push(put);
    Ok(out)
}

/// 조합 글: 확정되면 들어갈 글로 같은 판정을 한다. 빈 글(취소)은 늘 받는다.
pub(super) fn check_compose(odt: &OdtDoc, engine: &DocEngine, at: &TextPos, text: &str) -> Result<(), EngineError> {
    if text.is_empty() {
        return Ok(());
    }
    expand(odt, engine, vec![EditCmd::InsertText { at: at.clone(), text: text.to_owned() }]).map(drop)
}

/// 묶음에서 줄기 하나를 건드리는 명령들을 따라가며 문단들을 옮기고 엔진에 넣을 명령을 모은다.
struct Walk<'a> {
    part: &'a Part,
    spot: Spot,
    rows: Vec<Row>,
    out: Vec<EditCmd>,
    /// 묶음이 끝난 뒤 커서가 있어야 할 자리.
    caret: TextPos,
    /// 지금까지의 명령이 엔진의 커서를 두는 자리.
    left: TextPos,
    /// 문단을 나누거나 합쳤다.
    moved: bool,
    /// 사람이 친 Enter다.
    typed: bool,
    /// 뒤에 오는 명령이 커서를 옮긴다: 커서만 옮기는 명령을 끼우지 않는다.
    followed: bool,
}

impl Walk<'_> {
    fn locked(&self, p: usize) -> bool {
        self.rows[p].block.is_some_and(|b| self.part.locked[b]) || self.rows[p].object().is_some()
    }

    /// 문단 `p`의 `offset` 자리에 빈 본문 문단 하나를 마련하고 그 번호를 준다. 이미 비었으면 그것이다(`keep`이면 두고 그 아래에 마련한다).
    fn room(&mut self, p: usize, offset: u32, keep: bool) -> Result<usize, EngineError> {
        // 쪽 모양을 정하는 첫 문단은 그 자리에 있어야 한다.
        let fixed = p == 0 && self.part.front_fixed;
        let (len, locked) = (self.len(p), self.locked(p));
        if len == 0 && !locked && !fixed && !keep && self.rows[p].level == Rank::Body {
            return Ok(p);
        }
        self.moved = true;
        self.split(p, offset)?;
        // 글의 맨 앞이면 앞에 빈 문단이 생긴다.
        let k = if offset == 0 && len > 0 && !fixed { p } else { p + 1 };
        if k > p && (self.len(k) > 0 || self.locked(k)) {
            self.split(k, 0)?;
        }
        if self.rows[k].level != Rank::Body {
            self.turn(k, Rank::Body);
            self.set(self.at(k, 0), BlockKind::Body);
        }
        Ok(k)
    }

    fn at(&self, p: usize, offset: u32) -> TextPos {
        at(self.spot, p, offset)
    }

    /// 문단 `p`를 건드리면 안 된다.
    fn refuse<T>(&self, p: usize) -> Result<T, EngineError> {
        Err(EngineError::part_locked(0, self.at(p, 0).para))
    }

    fn len(&self, p: usize) -> u32 {
        char_len(&self.rows[p].text)
    }

    /// 종류 명령을 끼운다. 이미 그 종류면 엔진은 커서만 옮긴다. 본문에서만 부른다.
    fn set(&mut self, pos: TextPos, block: BlockKind) {
        self.left = pos.clone();
        self.out.push(EditCmd::SetBlockKind { start: pos.clone(), end: pos, block });
    }

    /// 문단 `p`의 갈래로 만드는 종류 명령. 목록이면 그 문단을 가리킨다.
    fn kind(&self, p: usize) -> BlockKind {
        match self.rows[p].level {
            Rank::Body => BlockKind::Body,
            Rank::Heading(n) => BlockKind::Heading(n),
            Rank::List(_) => BlockKind::Same(p as u32),
        }
    }

    /// 문단 `p`의 갈래를 바꾼다. 목록에 들거나 나면 새 문단으로 적는다.
    fn turn(&mut self, p: usize, level: Rank) {
        let row = &mut self.rows[p];
        if row.level != level {
            row.block = None;
        }
        row.level = level;
    }

    /// 문단 `p`~`q`를 본문이나 목록 항목으로 만든다.
    fn block(&mut self, p: usize, q: usize, block: BlockKind) -> Result<(), EngineError> {
        if let Some(l) = (p..=q).find(|k| self.locked(*k)) {
            return self.refuse(l);
        }
        let mut runs: Vec<(usize, usize, BlockKind)> = Vec::new();
        for k in p..=q {
            let (to, how) = match block {
                BlockKind::Bullet | BlockKind::Number => self.item(k, q + 1, block == BlockKind::Number),
                _ => (Rank::Body, BlockKind::Body),
            };
            if self.rows[k].level == to {
                continue;
            }
            self.turn(k, to);
            // 이어진 문단들은 명령 하나로 바꾼다. 바로 앞 문단을 닮는 것은 그것이 닮은 문단을 닮는 것과 같다.
            let alike = |r: &(usize, usize, BlockKind)| r.2 == how || (matches!(r.2, BlockKind::Same(_)) && how == BlockKind::Same(r.1 as u32));
            match runs.last_mut().filter(|r| r.1 + 1 == k && alike(r)) {
                Some(r) => r.1 = k,
                None => runs.push((k, k, how)),
            }
        }
        for (a, b, block) in runs {
            self.left = self.at(b, 0);
            self.out.push(EditCmd::SetBlockKind { start: self.at(a, 0), end: self.left.clone(), block });
        }
        Ok(())
    }

    /// 문단 `k`가 될 항목: 이미 그런 항목이면 그대로고, 바로 앞이나 뒤(`next`까지. 그 사이도 모두 항목이 된다)의 받은 목록이 같은 갈래면 거기 든다. 없으면 새 목록이다.
    /// 새 쪽에서 시작하는 본문도 새 목록이다: 이웃을 닮으면 쪽 나눔을 적을 스타일이 없다.
    fn item(&self, k: usize, next: usize, ordered: bool) -> (Rank, BlockKind) {
        let given = |p: usize| self.rows.get(p).and_then(|r| r.level.spot()).filter(|s| s.ordered == ordered);
        let whole = |s: &ListSpot| !s.follow && s.list != FRESH;
        if let Some(s) = given(k).filter(|s| !s.follow) {
            return (Rank::List(s), BlockKind::Same(k as u32));
        }
        let cuts = self.rows[k].level == Rank::Body && self.rows[k].frame.is_some_and(|f| f.1);
        // 이어지는 문단 뒤면 그 항목을 닮는다.
        let above = k.checked_sub(1).and_then(given).and_then(|s| {
            let of = |p: &usize| given(*p).is_some_and(|t| whole(&t) && (t.list, t.depth) == (s.list, s.depth));
            (0..k).rev().take_while(|p| given(*p).is_some()).find(of)
        });
        match above.or_else(|| (k + 1..=next).find(|p| given(*p).is_some_and(|s| whole(&s)))).filter(|_| !cuts) {
            Some(p) => (self.rows[p].level.fresh(), BlockKind::Same(p as u32)),
            None => (Rank::List(ListSpot { list: FRESH, depth: 0, ordered, follow: false, style: 0, start: None }), if ordered { BlockKind::Number } else { BlockKind::Bullet }),
        }
    }

    fn push(&mut self, cmd: EditCmd, caret: TextPos) {
        self.out.push(cmd);
        self.left = caret.clone();
        self.caret = caret;
    }

    /// 명령 하나. `p`·`q`는 그 처음과 끝이 든 문단이다(있는 문단인지는 부르는 쪽이 본다).
    fn step(&mut self, cmd: EditCmd, p: usize, q: usize) -> Result<(), EngineError> {
        if let Some((a, b, new)) = text_step(&cmd).filter(|_| p == q) {
            // 고른 글을 지운 자리에 붙어 오는 빈 넣기는 잠긴 문단에 닿아도 아무것도 고치지 않는다.
            if self.locked(p) && !(a == b && new.is_empty()) {
                return self.refuse(p);
            }
            put(&mut self.rows[p].text, a.offset, b.offset, new)?;
            let caret = self.at(p, a.offset + char_len(new));
            self.push(cmd, caret);
            return Ok(());
        }
        if let EditCmd::FormatChars { start, end, props } = &cmd {
            return self.ink(start.offset, end.offset, p, q, props);
        }
        if let EditCmd::SetBlockKind { block, .. } = cmd {
            let caret = self.at(q, 0);
            self.block(p.min(q), p.max(q), block)?;
            self.caret = caret;
            return Ok(());
        }
        self.moved = true;
        match &cmd {
            // 빈 항목에서 친 Enter는 목록에서 나온다.
            EditCmd::SplitParagraph { .. } if self.typed && self.rows[p].text.is_empty() && self.rows[p].level.spot().is_some() => {
                self.caret = self.at(p, 0);
                self.block(p, p, BlockKind::Body)
            }
            EditCmd::SplitParagraph { at } => self.split(p, at.offset),
            EditCmd::JoinWithPrevious { at: from } => {
                if from.offset != 0 {
                    return Err(EngineError::bad_position());
                }
                match q.checked_sub(1) {
                    Some(p) => self.merge(p, self.len(p), q, 0, cmd),
                    // 줄기 맨 앞: 할 일이 없다.
                    None => {
                        let caret = self.at(0, 0);
                        self.push(cmd, caret);
                        Ok(())
                    }
                }
            }
            EditCmd::DeleteRange { from, to } if p < q => {
                let (x, y) = (from.offset, to.offset);
                self.merge(p, x, q, y, cmd)
            }
            _ => Err(EngineError::bad_position()),
        }
    }

    /// 문단 `p`의 `x`글자부터 문단 `q`의 `y`글자까지 모양을 입힌다. 잠긴 문단은 건너뛴다.
    fn ink(&mut self, x: u32, y: u32, p: usize, q: usize, props: &CharProps) -> Result<(), EngineError> {
        if p > q || (p == q && x > y) || x > self.len(p) || y > self.len(q) {
            return Err(EngineError::bad_position());
        }
        let caret = self.at(q, y);
        let mut k = p;
        while k <= q {
            let end = (k..=q).find(|i| self.locked(*i)).unwrap_or(q + 1);
            if k < end {
                let start = self.at(k, if k == p { x } else { 0 });
                let last = self.at(end - 1, if end - 1 == q { y } else { self.len(end - 1) });
                self.out.push(EditCmd::FormatChars { start, end: last.clone(), props: props.clone() });
                self.left = last;
            }
            k = end + 1;
        }
        self.caret = if self.left.para == caret.para && self.left.cell == caret.cell { caret } else { self.left.clone() };
        Ok(())
    }

    fn split(&mut self, p: usize, offset: u32) -> Result<(), EngineError> {
        let row = &self.rows[p];
        let k = byte_at(&row.text, offset).ok_or_else(EngineError::bad_position)?;
        let level = row.level;
        let empty = Row { block: None, text: String::new(), level: Rank::Body, inks: Inks::new(), frame: None, given: None, held: Held::Nothing };
        if k == 0 && !row.text.is_empty() && p > 0 {
            // 원래 문단을 건드리지 않고 위에 빈 문단을 둔다.
            let prev = self.at(p - 1, self.len(p - 1));
            self.out.push(EditCmd::SplitParagraph { at: prev });
            self.left = self.at(p, 0);
            // 목록이면 위에 빈 항목이 생기고, 그 밖은 빈 본문이다.
            let level = if level.spot().is_some() { level.fresh() } else { Rank::Body };
            let differs = self.rows[p - 1].level.fresh() != level;
            self.rows.insert(p, Row { level, ..empty });
            if differs && self.spot.is_none() {
                self.set(self.at(p, 0), if level == Rank::Body { BlockKind::Body } else { BlockKind::Same(p as u32 + 1) });
            }
            self.caret = self.at(p + 1, 0);
            return Ok(());
        }
        if self.locked(p) && k < row.text.len() {
            return self.refuse(p);
        }
        if self.spot.is_some() && level != Rank::Body && k < row.text.len() {
            return Err(unsupported());
        }
        let tail = self.rows[p].text.split_off(k);
        let (no_head, no_tail) = (self.rows[p].text.is_empty(), tail.is_empty());
        self.push(EditCmd::SplitParagraph { at: self.at(p, offset) }, self.at(p + 1, 0));
        let mut new = Row { text: tail, level: level.fresh(), frame: self.rows[p].frame.map(|f| (f.0, false)), ..empty };
        if self.spot.is_some() {
            new.level = Rank::Body;
        } else if level.heading() {
            if no_tail {
                new.level = Rank::Body;
                self.set(self.at(p + 1, 0), BlockKind::Body);
            } else if no_head {
                self.rows[p].level = Rank::Body;
                self.set(self.at(p, 0), BlockKind::Body);
            }
        }
        self.rows.insert(p + 1, new);
        Ok(())
    }

    /// 문단 `p`의 앞 `x`글자와 문단 `q`의 `y`글자 뒤를 한 문단으로. `cmd`는 그 일을 하는 명령이다.
    fn merge(&mut self, p: usize, x: u32, q: usize, y: u32, cmd: EditCmd) -> Result<(), EngineError> {
        let bad = EngineError::bad_position;
        let (head, tail) = (byte_at(&self.rows[p].text, x).ok_or_else(bad)?, byte_at(&self.rows[q].text, y).ok_or_else(bad)?);
        if let Some(l) = (p + 1..q).find(|l| self.locked(*l)) {
            return self.refuse(l);
        }
        let (keeps_all, no_tail) = (head == self.rows[p].text.len(), tail == self.rows[q].text.len());
        // 앞에 남는 글이 없으면 뒤 문단을 그대로 살린다. 뒤가 같은 종류와 모양의 새 문단이면 앞 문단(원본일 수 있다)을 살린다.
        let level = self.rows[p].level.fresh() == self.rows[q].level.fresh();
        let shape = self.rows[p].frame.zip(self.rows[q].frame).is_none_or(|(a, b)| a.0 == b.0);
        let like = self.rows[q].block.is_none() && level && shape;
        let lift = x == 0 && p > 0 && !self.locked(p) && if self.locked(q) { y == 0 } else { !no_tail && !like };
        if self.locked(p) && !(keeps_all && no_tail) {
            return self.refuse(p);
        }
        if self.locked(q) && !lift {
            return self.refuse(q);
        }
        if lift {
            self.same_level(p - 1, q - 1);
            let from = self.at(p - 1, self.len(p - 1));
            self.left = from.clone();
            self.out.push(EditCmd::DeleteRange { from, to: self.at(q - 1, self.len(q - 1)) });
            self.rows.drain(p..q);
            if y > 0 {
                self.out.push(EditCmd::DeleteRange { from: self.at(p, 0), to: self.at(p, y) });
                self.left = self.at(p, 0);
                self.rows[p].text.replace_range(..tail, "");
            }
            self.caret = self.at(p, 0);
            return Ok(());
        }
        // 뒤 글의 종류와 모양을 따른다: 앞 문단만 두른 테두리처럼 화면에 보이지 않는 것도 남지 않아야 한다. 첫 문단이 자리를 떠날 수 없는 문서면 제 것으로 남는다.
        // 새 쪽에서 시작하던 본문의 모양은 쪽을 나누지 않는 첫 문단에 옮길 수 없다.
        let stays = self.part.front_fixed && self.rows[0].block.is_some();
        let worn = self.rows[q].frame.filter(|f| !shape && !f.1 && self.rows[q].level.spot().is_none());
        if self.spot.is_none() && x == 0 && p == 0 && !no_tail && !stays && (!level || worn.is_some()) {
            self.set(self.at(0, 0), if worn.is_some() { BlockKind::Same(q as u32) } else { self.kind(q) });
            self.turn(0, self.rows[q].level.fresh());
            // 종류 명령으로 바뀐 모양은 엔진이 고른다. 앞 문단의 옛 모양이 아니다.
            self.rows[0].frame = worn;
        }
        self.same_level(p, q);
        self.push(cmd, self.at(p, x));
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
        let level = self.rows[p].level.fresh();
        if self.spot.is_none() && self.rows[p + 1..=q].iter().any(|r| r.level.fresh() != level) {
            self.left = self.at(q, 0);
            self.out.push(EditCmd::SetBlockKind { start: self.at(p + 1, 0), end: self.at(q, 0), block: self.kind(p) });
        }
    }

    /// 다 한 뒤의 문단들을 고침으로 옮기고, 저장본과 종류가 다른 문단을 맞춘 뒤 커서를 제자리에 둔다. (엔진에 넣을 명령들, 고침)을
    /// 준다. 저장할 수 있는지는 부르는 쪽이 문서 전체로 묻는다.
    fn finish(mut self) -> Result<(Vec<EditCmd>, OdtEdits), EngineError> {
        // 종류를 맞추면 무리 나누기가 달라질 수 있어 그대로일 때까지 본다. 본문으로만 바뀌므로 곧 끝난다.
        for _ in 0..4 {
            let (edits, levels) = part_edits(self.part, &self.rows).map_err(refuse)?;
            let off: Vec<usize> = (0..levels.len()).filter(|p| levels[*p] != self.rows[*p].level).collect();
            if off.is_empty() {
                // 할 일이 없는 명령(이미 그 종류인 문단)도 커서는 옮긴다.
                if !self.followed && (self.left != self.caret || self.out.is_empty()) {
                    match self.spot {
                        None if self.rows[self.caret.para as usize].level.spot().is_none() => self.set(self.caret.clone(), self.kind(self.caret.para as usize)),
                        // 빈 글 넣기는 커서만 옮긴다.
                        _ => self.out.push(EditCmd::InsertText { at: self.caret, text: String::new() }),
                    }
                }
                return Ok((self.out, edits));
            }
            // 칸 안에서는 종류를 맞출 길이 없다.
            if self.spot.is_some() {
                break;
            }
            for p in off {
                self.rows[p].level = levels[p];
                self.set(self.at(p, 0), self.kind(p));
            }
        }
        Err(unsupported())
    }
}
