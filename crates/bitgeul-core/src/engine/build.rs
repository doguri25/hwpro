//! 블록 목록으로 rhwp 문서 짓기(첫 바퀴 C2) — 마크다운·ODT 공용.
//!
//! 입구 고르기: (가) 빈 문서 + rhwp 편집 명령(글 넣기·문단 나누기·글자/문단 모양)을 골랐다. 문단 나누기 한 번이
//! 문단 하나를 만들어 "블록 하나 = 최상위 문단 하나"가 짓는 순서 그대로 지켜진다. (나) `paste_html_native`는 재 보니
//! (2026-12-18, 디버그 빌드) 블록 201개가 문단 5개가 됐다(`<pre>` 뒤가 한 문단으로 붙고 목록 글 앞에 `• `가 글로
//! 들어간다) — 빠르지만(35ms) 대응이 깨진다. (가)는 같은 빌드에서 200블록 0.56초·1,000블록 2.7초·5,000블록 17초
//! (다시 열기 포함, 시험 `two_hundred_blocks_under_budget`).
//!
//! 지은 문서는 **저장하지 않는 모델**이다(저장은 각 형식 모듈이 원문 바이트를 고쳐서 한다). 짓기는 맨 `DocumentCore`
//! 위에서 하고, 다 지은 것을 hwpx로 내보내 `DocEngine::open_owned`로 다시 연다. 그래서 지은 직후의 엔진은 열기만 한
//! 문서와 같다: 수정 번호 0, 편집 지도·되돌리기 기록 비어 있음, 받은 원본 = 지은 hwpx 바이트(병합 기준도 이것으로 잡힌다).
//!
//! 모양(기술문서 "마크다운 처리" 기본 스타일 시트): A4, 위아래 20mm·좌우 25mm, 본문 11pt, 줄 간격 160%, 제목 1~6은
//! 24·20·16·14·12·11pt 굵게. 목록 항목은 깊이만큼 왼쪽 여백과 글머리표·번호 모양(`headType`·`numberingId`·`paraLevel`)을
//! 준다(기호·번호는 글에 넣지 않는다). 빈 문서에는 글머리표 정의가 없고 번호 정의의 아래 수준은 `가.`·`1)` 꼴이라,
//! 지을 때 글머리표 정의(깊이마다 기호 하나)와 모든 수준이 `1.` 꼴인 번호 정의를 새로 만든다. 목록 안에서 이어지는 문단은
//! 여백만 준다. 코드는 고정폭 글꼴 이름을 준다. 코드·잠긴 글의 줄바꿈은 문단 안 줄바꿈이다.
//!
//! 되읽기(W2): 문단의 종류(`ParaKind`)를 따로 적어 두지 않고 문단 모양·글자 모양에서 되읽는다(`kind_of`). 문단을 나누면
//! 모양이 따라오고 되돌리기·다시 하기도 모양을 되살리므로 종류가 늘 화면과 같다. 거꾸로 종류의 모양 id는 문서의 모양 표에서
//! 찾는다(`ids_of`) — 지은 문서에는 모든 종류의 모양이 들어 있다.
//!
//! 화면 번호(W2): 원문 첫 번호에서 이어 센다. rhwp는 같은 번호 정의를 쓰는 문단을 문서 끝까지 이어 세므로, 목록 무리마다
//! 첫 항목에 "새 번호로 시작"(`Paragraph.numbering_restart`)을 준다. 어느 항목이 무리의 처음인지는 지금 문단들에서 다시
//! 정한다(`DocEngine::renumber`, 고칠 때마다). 이 값은 화면만의 것이고 저장 바이트와 상관없다.

use std::collections::BTreeMap;
use std::sync::Arc;

use rhwp::model::paragraph::{CharShapeRef, NumberingRestart, Paragraph};
use rhwp::model::style::{border_width_index, BorderFill, BorderLine, BorderLineType, CharShape, HeadType, LineSpacingType, ParaShape, NUMBERING_LEVELS};
use rhwp::{DocumentCore, HwpError};

use super::build_table::{self, BuildTable, Columns};
use super::md_pic::BuildPic;
use super::looks::{self, Dress, FlowLook, Looks};
use super::page_fit::level_tables;
use super::{marks, DocEngine};
use crate::markdown::Mark;
use crate::protocol::ErrorCode;

/// 원문에서 뽑은 블록 하나. 블록 하나가 최상위 문단 하나가 된다.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BuildBlock {
    /// 제목. `level`은 1~6(밖이면 가까운 끝으로 맞춘다).
    Heading { level: u8, text: String },
    Para { text: String },
    /// 목록 항목. `depth`는 0부터(가장 바깥 목록이 0).
    ListItem { depth: u8, ordered: bool, text: String },
    /// 목록 항목 안에서 이어지는 문단(첫 문단 뒤). 항목과 같은 여백, 기호 없음.
    ListPara { depth: u8, text: String },
    /// 코드 덩어리(보이기만). 줄바꿈은 문단 안 줄바꿈.
    Code { text: String },
    /// 잠긴 조각(표·HTML·머리말 등, 보이기만). 줄바꿈은 문단 안 줄바꿈.
    Locked { text: String },
    /// 진짜 표(ODT, `build_table.rs`). 표만 든 문단 하나가 되고 그 문단의 글은 비어 있다.
    Table(BuildTable),
}

impl BuildBlock {
    pub(super) fn text(&self) -> &str {
        match self {
            BuildBlock::Heading { text, .. }
            | BuildBlock::Para { text }
            | BuildBlock::ListItem { text, .. }
            | BuildBlock::ListPara { text, .. }
            | BuildBlock::Code { text }
            | BuildBlock::Locked { text } => text,
            BuildBlock::Table(_) => "",
        }
    }

    /// 이 블록의 문단 종류. 잠긴 글은 본문 모양이다.
    pub fn kind(&self) -> ParaKind {
        match self {
            BuildBlock::Heading { level, .. } => ParaKind::Heading((*level).clamp(1, 6)),
            BuildBlock::Para { .. } | BuildBlock::Locked { .. } | BuildBlock::Table(_) => ParaKind::Body,
            BuildBlock::ListItem { depth, ordered, .. } => {
                ParaKind::Item { depth: (*depth).min(MAX_LIST_DEPTH), ordered: *ordered }
            }
            BuildBlock::ListPara { depth, .. } => ParaKind::Follow { depth: (*depth).min(MAX_LIST_DEPTH) },
            BuildBlock::Code { .. } => ParaKind::Code,
        }
    }
}

/// 지은 문서의 문단 종류(모양에서 되읽는다, `kind_of`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ParaKind {
    Body,
    /// 1~6.
    Heading(u8),
    /// 목록 항목. `depth`는 0부터.
    Item { depth: u8, ordered: bool },
    /// 목록 항목 안에서 이어지는 문단.
    Follow { depth: u8 },
    Code,
}

impl ParaKind {
    /// 목록 안의 문단이면 그 깊이(0부터).
    pub fn list_depth(self) -> Option<u8> {
        match self {
            ParaKind::Item { depth, .. } | ParaKind::Follow { depth } => Some(depth),
            _ => None,
        }
    }
}

/// 최상위 문단(구역 0) `para`가 블록 `block`에서 왔다.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ParaLink {
    pub para: u32,
    pub block: usize,
}

/// 블록의 글과 표시 말고 더 입힐 것.
#[derive(Debug, Default)]
pub(crate) struct Extras {
    /// 글이 빈 블록에 놓을 그림(`md_pic.rs`).
    pub pics: BTreeMap<usize, BuildPic>,
    /// 인용 안의 블록과 인용의 겹 수.
    pub quotes: BTreeMap<usize, u8>,
    /// 표 블록의 너비와 열 정의(ODT).
    pub columns: BTreeMap<u32, Columns>,
}

/// 블록 수 상한. 넘으면 `TOO_LARGE`(짓기가 문단 수에 비례해 오래 걸린다).
pub const MAX_BLOCKS: usize = 100_000;

/// 본문의 너비(A4에서 왼쪽·오른쪽 여백을 뺀 것).
const BODY_WIDTH_MM: f64 = 160.0;

/// 본문 글자 크기(1/100pt).
pub const BODY_SIZE: i32 = 1100;
/// 제목 1~6 글자 크기(1/100pt).
pub const HEADING_SIZES: [i32; 6] = [2400, 2000, 1600, 1400, 1200, 1100];
/// 제목 문단의 위·아래 간격(rhwp의 문단 간격 단위: HU의 두 배. 약 10pt·3pt). 이 위 간격이 있으면 제목의 문단 모양이다.
const HEADING_SPACE: (i32, i32) = (2000, 600);
/// 줄 간격(%).
pub const LINE_SPACING_PCT: i32 = 160;
/// 코드 글꼴 이름. 컴퓨터에 없으면 그리기가 대체 글꼴을 쓴다.
pub const CODE_FONT: &str = "D2Coding";
/// 목록 한 단계 들여쓰기(HU, 약 7mm).
pub const LIST_STEP_HU: i32 = 2000;
/// 이어지는 문단이 항목의 기호 뒤 글과 나란하도록 더 들이는 만큼(HU).
const FOLLOW_HU: i32 = 3200;
/// 이보다 깊은 목록은 이 깊이로 보인다.
pub const MAX_LIST_DEPTH: u8 = 8;

/// mm → HU(1mm = 7200/25.4 HU), 반올림.
fn mm(v: f64) -> u32 {
    (v * 7200.0 / 25.4).round() as u32
}

/// 글머리표 기호(깊이 0·1·2부터).
const BULLETS: [char; 3] = ['•', '◦', '▪'];

/// 지은 문서의 머리 정의 id(1부터): 깊이마다의 글머리표와 번호.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Heads {
    bullets: [u16; 3],
    number: u16,
}

impl Heads {
    /// 글머리표 정의 셋과 번호 정의 하나(수준마다 `1.` 꼴)를 만든다.
    fn create(core: &mut DocumentCore) -> Result<Heads, ErrorCode> {
        let mut bullets = [0; 3];
        for (id, c) in bullets.iter_mut().zip(BULLETS) {
            *id = core.create_bullet_native(&format!("{{\"char\":\"{c}\"}}"), None).map_err(fail)?;
        }
        let levels: Vec<String> = (1..=NUMBERING_LEVELS)
            .map(|n| {
                format!(
                    "{{\"format\":\"^{n}.\",\"numberFormat\":0,\"start\":1,\"align\":0,\"useInstWidth\":true,\"autoIndent\":true,\"widthAdjust\":0,\"textOffset\":50}}"
                )
            })
            .collect();
        let number = core.set_numbering_native(0, &format!("{{\"levels\":[{}]}}", levels.join(","))).map_err(fail)?;
        Ok(Heads { bullets, number })
    }
}

/// 목록이 있을 수 있는 모든 종류(모양을 미리 만들어 둔다).
fn all_kinds() -> Vec<ParaKind> {
    let mut v = vec![ParaKind::Body, ParaKind::Code];
    v.extend((1..=6).map(ParaKind::Heading));
    for depth in 0..=MAX_LIST_DEPTH {
        v.push(ParaKind::Item { depth, ordered: false });
        v.push(ParaKind::Item { depth, ordered: true });
        v.push(ParaKind::Follow { depth });
    }
    v
}

fn char_json(kind: ParaKind) -> String {
    match kind {
        ParaKind::Body | ParaKind::Item { .. } | ParaKind::Follow { .. } => format!("{{\"fontSize\":{BODY_SIZE}}}"),
        ParaKind::Heading(n) => {
            format!("{{\"fontSize\":{},\"bold\":true}}", HEADING_SIZES[usize::from(n.clamp(1, 6)) - 1])
        }
        ParaKind::Code => format!("{{\"fontSize\":{BODY_SIZE},\"fontName\":\"{CODE_FONT}\"}}"),
    }
}

fn para_json(kind: ParaKind, heads: &Heads) -> String {
    let step = kind.list_depth().map_or(0, |d| LIST_STEP_HU * (i32::from(d) + 1));
    let left = if matches!(kind, ParaKind::Follow { .. }) { step + FOLLOW_HU } else { step };
    let head = match kind {
        ParaKind::Item { depth, ordered: false } => {
            let id = heads.bullets[usize::from(depth).min(BULLETS.len() - 1)];
            format!("\"headType\":\"Bullet\",\"numberingId\":{id},\"paraLevel\":{depth}")
        }
        ParaKind::Item { depth, ordered: true } => {
            format!("\"headType\":\"Number\",\"numberingId\":{},\"paraLevel\":{depth}", heads.number)
        }
        _ => "\"headType\":\"None\",\"numberingId\":0,\"paraLevel\":0".to_string(),
    };
    let (above, below) = if matches!(kind, ParaKind::Heading(_)) { HEADING_SPACE } else { (0, 0) };
    format!(
        "{{\"lineSpacing\":{LINE_SPACING_PCT},\"lineSpacingType\":\"Percent\",\"marginLeft\":{left},\"indent\":0,\"spacingBefore\":{above},\"spacingAfter\":{below},{head}}}"
    )
}

/// 인용 한 겹의 들여쓰기(HU). 끝 두 자리가 겹 수의 두 배가 되게 목록의 들여쓰기(백의 배수)와 어긋난 수를 쓴다(`unquoted`).
/// 홀수면 rhwp(0.9.2)가 다섯 배로 들여 그린다.
const QUOTE_STEP_HU: i32 = 1702;
/// 이보다 깊은 인용은 이 깊이로 보인다.
const MAX_QUOTE_DEPTH: u8 = 8;
/// 인용 왼쪽 선의 색(#c4c7c5, rhwp 색은 파랑이 위)과 글과의 사이.
const QUOTE_LINE: u32 = 0x00C5_C7C4;
const QUOTE_GAP_HU: i16 = 850;

/// 인용의 들여쓰기를 뺀 왼쪽 여백.
fn unquoted(ps: &ParaShape) -> i32 {
    let n = ps.margin_left % 100 / 2;
    let quoted = ps.border_fill_id > 0 && ps.margin_left % 2 == 0 && (1..=i32::from(MAX_QUOTE_DEPTH)).contains(&n);
    ps.margin_left - if quoted { n * QUOTE_STEP_HU } else { 0 }
}

/// 문단 모양 `base`에서 들여쓰고 왼쪽에 선을 그은 인용의 모양. 종류는 그대로 읽힌다.
fn quoted(core: &mut DocumentCore, base: u16, depth: u8) -> Result<u16, ErrorCode> {
    let info = &mut core.document_mut().doc_info;
    let side = BorderLine { line_type: BorderLineType::Solid, width: border_width_index(0.7), color: QUOTE_LINE };
    let none = BorderLine { line_type: BorderLineType::None, ..side };
    let fill = BorderFill { borders: [side, none, none, none], ..BorderFill::default() };
    let at = info.border_fills.iter().position(|f| f.borders == fill.borders).unwrap_or_else(|| {
        info.border_fills.push(fill);
        info.border_fills.len() - 1
    });
    let border = u16::try_from(at + 1).map_err(|_| ErrorCode::EditFailed)?;
    let shapes = &mut core.document_mut().doc_info.para_shapes;
    let mut new = shapes.get(usize::from(base)).ok_or(ErrorCode::EditFailed)?.clone();
    new.margin_left += QUOTE_STEP_HU * i32::from(depth.clamp(1, MAX_QUOTE_DEPTH));
    (new.border_fill_id, new.border_spacing, new.raw_data) = (border, [QUOTE_GAP_HU, 0, 0, 0], None);
    let at = shapes.iter().position(|s| *s == new).unwrap_or_else(|| {
        shapes.push(new);
        shapes.len() - 1
    });
    u16::try_from(at).map_err(|_| ErrorCode::EditFailed)
}

/// 인용인 블록마다의 문단 모양. 글을 넣기 전에 만든다: 다 지은 문단의 모양을 바꾸면 그때마다 rhwp가 구역 전체를 다시 짠다.
fn quoted_shapes(core: &mut DocumentCore, sheet: &Sheet, blocks: &[BuildBlock], quotes: &BTreeMap<usize, u8>) -> Result<BTreeMap<usize, u16>, ErrorCode> {
    let mut out = BTreeMap::new();
    for (&i, &depth) in quotes {
        let Some(b) = blocks.get(i) else { continue };
        out.insert(i, quoted(core, sheet.ids(b.kind())?.0, depth)?);
    }
    if !out.is_empty() {
        // 새 모양을 rhwp가 줄을 잴 때 보게 한다.
        core.refresh_section_native(0).map_err(fail)?;
    }
    Ok(out)
}

/// 문단 모양이 지은 종류 가운데 어느 것의 것인가. 코드는 글자 모양이 정하므로 본문, 제목은 수준을 글자 모양이 정하므로 `Heading(0)`으로 답한다.
fn shape_kind(ps: &ParaShape) -> Option<ParaKind> {
    if looks::tagged(ps).is_some() {
        return None;
    }
    if ps.line_spacing != LINE_SPACING_PCT || ps.line_spacing_type != LineSpacingType::Percent || ps.indent != 0 {
        return None;
    }
    let left = unquoted(ps);
    let extra = if ps.head_type == HeadType::None && left > 0 { FOLLOW_HU } else { 0 };
    let depth = match left - extra {
        0 if extra == 0 => None,
        m if m % LIST_STEP_HU == 0 && (1..=i32::from(MAX_LIST_DEPTH) + 1).contains(&(m / LIST_STEP_HU)) => {
            Some((m / LIST_STEP_HU - 1) as u8)
        }
        _ => return None,
    };
    match (ps.head_type, depth) {
        (HeadType::None, None) if ps.spacing_before == HEADING_SPACE.0 => Some(ParaKind::Heading(0)),
        (HeadType::None, None) => Some(ParaKind::Body),
        (HeadType::None, Some(depth)) => Some(ParaKind::Follow { depth }),
        (HeadType::Bullet, Some(depth)) if ps.para_level == depth => Some(ParaKind::Item { depth, ordered: false }),
        (HeadType::Number, Some(depth)) if ps.para_level == depth => Some(ParaKind::Item { depth, ordered: true }),
        _ => None,
    }
}

/// 글자 모양이 정하는 종류: 굵으면 제목(크기로 수준), 코드 글꼴이면 코드, 그 밖은 본문. 지은 모양이 아니면 None.
fn font_kind(core: &DocumentCore, cs: &CharShape) -> Option<ParaKind> {
    if let Some((base, _)) = marks::read_tag(cs) {
        // 표시를 단 글자(W3)는 바탕이 적혀 있다.
        return Some(base);
    }
    if looks::is_look(cs) {
        return None;
    }
    let face = core.document().doc_info.font_faces.first().and_then(|l| l.get(usize::from(cs.font_ids[0])));
    let code = face.is_some_and(|f| f.name == CODE_FONT);
    match (cs.bold, code) {
        (true, false) => {
            HEADING_SIZES.iter().position(|s| *s == cs.base_size).map(|i| ParaKind::Heading(i as u8 + 1))
        }
        (false, true) if cs.base_size == BODY_SIZE => Some(ParaKind::Code),
        (false, false) if cs.base_size == BODY_SIZE => Some(ParaKind::Body),
        _ => None,
    }
}

/// 두 모양을 합친 종류. 목록 모양이면 글자는 본문이어야 하고, 제목은 두 모양이 모두 제목이어야 한다.
fn join_kinds(shape: ParaKind, font: ParaKind) -> Option<ParaKind> {
    match (shape, font) {
        (ParaKind::Heading(_), f @ ParaKind::Heading(_)) => Some(f),
        (ParaKind::Heading(_), _) | (ParaKind::Body, ParaKind::Heading(_)) => None,
        (ParaKind::Body, f) => Some(f),
        (s, ParaKind::Body) => Some(s),
        _ => None,
    }
}

/// 문단의 종류를 모양에서 되읽는다. 지은 모양이 아니면 None. 글자 모양은 마지막 구간을 본다(첫 문단 앞머리에는 구역·단
/// 정의 개체의 구간이 있다. 한 문단의 글은 바탕이 늘 하나다).
pub(crate) fn kind_of(core: &DocumentCore, p: &Paragraph) -> Option<ParaKind> {
    let info = &core.document().doc_info;
    if let Some(kind) = looks::tagged(info.para_shapes.get(usize::from(p.para_shape_id))?) {
        return Some(kind);
    }
    let shape = shape_kind(info.para_shapes.get(usize::from(p.para_shape_id))?)?;
    let cid = p.char_shapes.last().map_or(0, |r| r.char_shape_id);
    join_kinds(shape, font_kind(core, info.char_shapes.get(cid as usize)?)?)
}

/// 종류의 (문단 모양 id, 글자 모양 id)를 문서의 모양 표에서 찾는다. 없으면(지은 문서가 아니면) None.
pub(crate) fn ids_of(core: &DocumentCore, kind: ParaKind) -> Option<(u16, u32)> {
    let info = &core.document().doc_info;
    let (shape, font) = match kind {
        ParaKind::Heading(_) => (ParaKind::Heading(0), kind),
        ParaKind::Body | ParaKind::Code => (ParaKind::Body, kind),
        ParaKind::Item { .. } | ParaKind::Follow { .. } => (kind, ParaKind::Body),
    };
    // 글자 모양은 뒤에서부터 찾는다: 바탕 문서의 기본 스타일에 크기가 같고 글꼴이 다른 모양이 먼저 있다. 표시를 단 모양은 뺀다.
    let pid = info.para_shapes.iter().position(|ps| shape_kind(ps) == Some(shape))?;
    let cid = info.char_shapes.iter().rposition(|cs| marks::read_tag(cs).is_none() && font_kind(core, cs) == Some(font))?;
    Some((u16::try_from(pid).ok()?, u32::try_from(cid).ok()?))
}

/// 종류마다 (문단 모양 id, 글자 모양 id).
struct Sheet(Vec<(ParaKind, (u16, u32))>);

impl Sheet {
    fn ids(&self, k: ParaKind) -> Result<(u16, u32), ErrorCode> {
        self.0.iter().find(|(x, _)| *x == k).map(|(_, ids)| *ids).ok_or(ErrorCode::EditFailed)
    }

    /// 빈 문서의 첫 문단(비어 있음)에 글자 하나를 넣고 종류마다 편집 명령으로 모양을 입혀 rhwp가 정한 id를 읽는다.
    /// 끝나면 첫 문단을 처음 모양·빈 글로 되돌린다.
    fn discover(core: &mut DocumentCore) -> Result<Sheet, ErrorCode> {
        let heads = Heads::create(core)?;
        let (pid0, cid0) = {
            let p = &core.document().sections[0].paragraphs[0];
            (p.para_shape_id, p.char_shapes.first().map_or(0, |c| c.char_shape_id))
        };
        core.insert_text_native(0, 0, 0, "가").map_err(fail)?;
        let mut out = Vec::new();
        for k in all_kinds() {
            set_ids(core, 0, (pid0, cid0));
            core.apply_char_format_native(0, 0, 0, 1, &char_json(k)).map_err(fail)?;
            core.apply_para_format_native(0, 0, &para_json(k, &heads)).map_err(fail)?;
            let p = &core.document().sections[0].paragraphs[0];
            // 첫 문단 앞머리에는 구역·단 정의 개체가 있어 글자는 마지막 구간에 든다.
            out.push((k, (p.para_shape_id, p.char_shapes.last().map_or(cid0, |c| c.char_shape_id))));
        }
        set_ids(core, 0, (pid0, cid0));
        core.delete_text_native(0, 0, 0, 1).map_err(fail)?;
        Ok(Sheet(out))
    }
}

/// 문단 하나의 문단 모양·글자 모양 id를 모형에서 바로 바꾼다(글이 없거나 글 전체가 한 모양일 때만 부른다).
fn set_ids(core: &mut DocumentCore, para: usize, (pid, cid): (u16, u32)) {
    core.document_mut().sections[0].paragraphs[para].para_shape_id = pid;
    set_chars(core, 0, para, cid);
}

/// 문단의 글 전체를 글자 모양 하나로 둔다(모형만. 줄을 다시 재는 것은 부르는 쪽).
fn set_chars(core: &mut DocumentCore, section: usize, para: usize, cid: u32) {
    let p = &mut core.document_mut().sections[section].paragraphs[para];
    p.char_shapes = vec![CharShapeRef { start_pos: 0, char_shape_id: cid }];
}

pub(super) fn fail(e: HwpError) -> ErrorCode {
    eprintln!("빛글: 블록 짓기 실패: {e}");
    ErrorCode::EditFailed
}

/// 블록 글을 문단 글로: 제어 문자(탭 빼고)를 걸러 낸다. 줄바꿈(CRLF·CR은 LF로)은 문단 안의 줄 나눔이다. 원문에서 빈칸으로 읽히는 줄바꿈은 부르는 쪽이 이미 빈칸으로 바꿨다.
pub(crate) fn clean_text(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\r' | '\n' => {
                if c == '\r' && chars.peek() == Some(&'\n') {
                    chars.next();
                }
                out.push('\n');
            }
            '\t' => out.push('\t'),
            c if c.is_control() => {}
            c => out.push(c),
        }
    }
    out
}

/// 글머리표와 번호를 본문 글자 모양 `cid`로 그리게 한다. 정하지 않으면 rhwp는 항목 끝 글의 모양을 따라가, 링크로 끝나는
/// 항목의 점이 파랗고 밑줄이 그어진다.
fn plain_heads(core: &mut DocumentCore, cid: u32) {
    let info = &mut core.document_mut().doc_info;
    for b in &mut info.bullets {
        b.char_shape_id = cid;
    }
    for h in info.numberings.iter_mut().flat_map(|n| &mut n.heads) {
        h.char_shape_id = cid;
    }
}

/// 블록을 rhwp 모형으로 짓는다. `runs`가 있으면 글자 표시를 다는 문서(마크다운)다.
fn build_core(blocks: &[BuildBlock], runs: Option<&[Vec<(u32, Mark)>]>, looks: Option<(&Looks, &mut looks::Seeds)>, extras: &Extras) -> Result<DocumentCore, ErrorCode> {
    let mut core = DocumentCore::new_empty();
    core.create_blank_document_native().map_err(fail)?;
    let page = format!(
        "{{\"marginTop\":{},\"marginBottom\":{},\"marginLeft\":{},\"marginRight\":{}}}",
        mm(20.0),
        mm(20.0),
        mm(25.0),
        mm(25.0)
    );
    core.set_page_def_native(0, &page).map_err(fail)?;
    let mut dress = looks.map(|(l, seeds)| Dress::new(l, seeds));
    if let Some(d) = &dress {
        d.page(&mut core)?;
    }
    let sheet = Sheet::discover(&mut core)?;
    if runs.is_some() {
        plain_heads(&mut core, sheet.ids(ParaKind::Body)?.1);
    }
    if blocks.is_empty() {
        set_ids(&mut core, 0, sheet.ids(ParaKind::Body)?);
        core.refresh_section_native(0).map_err(fail)?;
        return Ok(core);
    }

    let quotes = quoted_shapes(&mut core, &sheet, blocks, &extras.quotes)?;
    core.begin_batch_native().map_err(fail)?;
    let built = fill(&mut core, &sheet, blocks, runs.unwrap_or_default(), &mut dress, extras, &quotes)
        .and_then(|()| dress.as_mut().map_or(Ok(()), |d| d.beside(&mut core)));
    let ended = core.end_batch_native().map_err(fail);
    built?;
    ended?;
    Ok(core)
}

/// 지은 문서의 hwpx. rhwp가 내보내며 글에 맞추어 키운 표의 높이는 적지 않는다: 고칠 때는 그 높이가 없다(`level_tables`).
fn export(core: &DocumentCore) -> Result<Vec<u8>, ErrorCode> {
    let mut doc = core.hwpx_export_expected_document();
    for p in doc.sections.iter_mut().flat_map(|s| &mut s.paragraphs) {
        level_tables(p);
    }
    rhwp::serializer::serialize_hwpx(&doc).map_err(|e| fail(HwpError::RenderError(e.to_string())))
}

/// 블록마다(`runs`는 블록마다의 표시 구간, 모자라면 없는 것): (첫 블록 밖이면) 앞 문단 끝에서 나눠 새 문단을 만들고, 모양 id를 주고, 글을 넣는다.
fn fill(core: &mut DocumentCore, sheet: &Sheet, blocks: &[BuildBlock], runs: &[Vec<(u32, Mark)>], dress: &mut Option<Dress>, extras: &Extras, quotes: &BTreeMap<usize, u16>) -> Result<(), ErrorCode> {
    for (i, b) in blocks.iter().enumerate() {
        if i > 0 {
            let len = core.get_paragraph_length_native(0, i - 1).map_err(fail)?;
            core.split_paragraph_native(0, i - 1, len, None).map_err(fail)?;
        }
        let mut ids = sheet.ids(b.kind())?;
        ids.0 = quotes.get(&i).copied().filter(|_| !matches!(b, BuildBlock::Table(_))).unwrap_or(ids.0);
        let text = clean_text(b.text());
        if text.is_empty() {
            // 글이 없으면 줄 배치를 다시 재는 길로 문단 모양을 바꾼다(나누기가 물려준 줄 높이를 고친다).
            let inherited = core.document().sections[0].paragraphs[i].para_shape_id;
            if inherited != ids.0 {
                core.set_para_shape_id_native(0, i, ids.0).map_err(fail)?;
            }
            set_ids(core, i, ids);
        } else {
            set_ids(core, i, ids);
            core.insert_text_native(0, i, 0, &text).map_err(fail)?;
            let runs = runs.get(i).filter(|r| r.iter().any(|(_, m)| *m != Mark::default()));
            // 글이 달라졌으면(제어 문자를 걸렀다) 표시를 달 자리를 모른다. 되읽은 것이 원문과 달라 부르는 쪽이 잠근다.
            if let Some(runs) = runs.filter(|r| r.iter().map(|(n, _)| *n as usize).sum::<usize>() == text.chars().count()) {
                marks::build_runs(core, i, b.kind(), runs).map_err(|e| {
                    eprintln!("빛글: 표시 달기 실패: {}", e.detail);
                    ErrorCode::EditFailed
                })?;
            }
        }
    }
    // 뒤에서부터: 앞 문단들의 번호가 그대로다.
    for (i, b) in blocks.iter().enumerate().rev() {
        let look = dress.as_ref().and_then(|d| d.block(i));
        match (b, look, dress.as_mut()) {
            (BuildBlock::Table(t), Some(FlowLook::Table(cells)), Some(d)) => build_table::place(core, i, t, extras.columns.get(&(i as u32)), Some((d, cells)))?,
            (BuildBlock::Table(t), ..) => build_table::place(core, i, t, extras.columns.get(&(i as u32)), None)?,
            (_, Some(FlowLook::Para(l)), Some(d)) => d.body(core, i, b.kind(), l)?,
            _ => {}
        }
        // 표를 품은 문단은 표를 놓은 뒤에 인용이 된다: 들여쓴 문단에 놓으면 쪽에 걸친 표가 다르게 나뉜다.
        if let (BuildBlock::Table(_), Some(&id)) = (b, quotes.get(&i)) {
            core.document_mut().sections[0].paragraphs[i].para_shape_id = id;
        }
        if let Some(pic) = extras.pics.get(&i) {
            let indent = b.kind().list_depth().map_or(0, |d| (i32::from(d) + 1) * LIST_STEP_HU + FOLLOW_HU) as u32;
            super::md_pic::place(core, i, pic, mm(BODY_WIDTH_MM).saturating_sub(indent))?;
        }
    }
    core.refresh_section_native(0).map_err(fail)
}

/// 원문 블록 하나의 목록 자리(화면 번호를 매길 때 본다). 블록 차례(= 지은 직후의 문단 차례)로 준다.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct ListPlace {
    /// 목록 겹 깊이(목록 밖 0, 맨 위 목록 1).
    pub depth: u8,
    /// 번호 항목이면 원문의 (번호, 번호 뒤 글자).
    pub number: Option<(u32, char)>,
}

impl DocEngine {
    /// 마크다운 문서임을 적고 화면 번호를 원문 첫 번호부터 매긴다(지은 직후 한 번). 이것을 부른 문서만
    /// `SetBlockKind`를 받는다.
    pub(crate) fn set_list_places(&mut self, places: Vec<ListPlace>) {
        let numbered = self.has_lists() || places.iter().any(|l| l.number.is_some());
        self.lists = Some(places);
        // 받은 모양을 입힌 문서(ODT)의 글자 모양은 표시가 아니라 진짜 값이다.
        if !self.looked() {
            self.journal.set_marked();
        }
        self.journal.set_sourced();
        if !numbered {
            return;
        }
        // 고칠 때와 같은 길(배치)로 매긴다. 수정 번호는 그대로다.
        if let Err(e) = self.begin_batch().and_then(|()| self.end_batch()) {
            eprintln!("빛글: 목록 번호 매기기 실패: {}", e.detail);
        }
        match super::collect_pages(&self.core) {
            Ok((pages, ends)) => (self.pages, self.section_ends) = (pages, ends),
            Err(e) => eprintln!("빛글: 목록 번호 뒤 쪽 정보를 모으지 못함: {}", e.detail),
        }
    }

    /// 마크다운 문서임을 적는다: 표의 첫 줄을 머리로 칠한다(`md_table.rs`).
    pub(crate) fn set_markdown(&mut self) {
        self.markdown = true;
    }

    /// 마크다운 표의 머리를 다시 칠한다. 배치가 끝나기 전에 부른다(`end_batch`).
    pub(crate) fn redress(&mut self) {
        self.dress_new();
        if self.looked() {
            self.renumber_lists();
        }
        if !self.markdown || !super::md_table::redress(&mut self.core) {
            return;
        }
        if let Err(e) = self.core.refresh_section_native(0) {
            eprintln!("빛글: 표 머리 다시 칠하기 실패: {e}");
        }
    }

    /// 문단 종류를 고칠 수 있는 문서(마크다운)인가.
    pub(crate) fn has_blocks(&self) -> bool {
        self.lists.is_some()
    }

    /// 지은 문서의 문단 종류. 구역 0 밖이거나 지은 모양이 아니면 None.
    pub fn para_kind(&self, para: u32) -> Option<ParaKind> {
        kind_of(&self.core, self.core.document().sections.first()?.paragraphs.get(para as usize)?)
    }

    /// 목록 무리마다 첫 번호 항목에 "새 번호로 시작"을 준다. 배치가 끝나기 전에 부른다(`end_batch`): 나누기·합치기·
    /// 되돌리기로 무리의 처음이 바뀌었을 수 있다. 무리는 같은 깊이의 이어진 번호 항목이고, 더 안쪽 목록이나 그 항목에
    /// 딸린 글은 끊지 않는다. 원문에서 번호 뒤 글자(`.`·`)`)가 다르면 다른 목록이다. 빈 본문 문단은 저장되지 않으므로 없는
    /// 것으로 본다. 처음 번호는 원문 항목이면 그 번호, 새 항목이면 1이다(쓰기와 같다, `markdown/write.rs`).
    pub(crate) fn renumber(&mut self) {
        let Some(places) = self.lists.as_ref().filter(|_| !self.looked()) else { return };
        let Some(sec) = self.core.document().sections.first() else { return };
        // 깊이마다: 열린 무리의 번호 뒤 글자(모르면 안쪽 None). 바깥 None이면 열린 무리가 없다.
        let mut open: Vec<Option<Option<char>>> = vec![None; usize::from(MAX_LIST_DEPTH) + 2];
        let mut changes: Vec<(usize, Option<NumberingRestart>)> = Vec::new();
        for (i, p) in sec.paragraphs.iter().enumerate() {
            let place = match self.orig_para(0, i as u32) {
                Ok(Some(o)) => places.get(o as usize).copied(),
                _ => None,
            };
            let mut want = None;
            match kind_of(&self.core, p) {
                Some(ParaKind::Item { depth, ordered: true }) => {
                    let mark = place.filter(|l| l.depth.saturating_sub(1).min(MAX_LIST_DEPTH) == depth).and_then(|l| l.number);
                    let d = usize::from(depth);
                    let same = match (open[d], mark) {
                        (Some(Some(a)), Some((_, b))) => a == b,
                        (Some(_), _) => true,
                        (None, _) => false,
                    };
                    if same {
                        open[d] = Some(open[d].flatten().or(mark.map(|m| m.1)));
                    } else {
                        want = Some(NumberingRestart::NewStart(mark.map_or(1, |m| m.0)));
                        open[d] = Some(mark.map(|m| m.1));
                    }
                    open[d + 1..].fill(None);
                }
                Some(ParaKind::Item { depth, ordered: false }) => open[usize::from(depth)..].fill(None),
                Some(ParaKind::Follow { depth }) => open[usize::from(depth) + 1..].fill(None),
                Some(ParaKind::Body) if p.text.is_empty() => {}
                _ => {
                    let d = place.map_or(0, |l| l.depth.min(MAX_LIST_DEPTH));
                    open[usize::from(d)..].fill(None);
                }
            }
            if p.numbering_restart != want {
                changes.push((i, want));
            }
        }
        if changes.is_empty() {
            return;
        }
        self.journal.watch.lose();
        let paras = &mut self.core.document_mut().sections[0].paragraphs;
        for (i, want) in changes {
            paras[i].numbering_restart = want;
        }
        if let Err(e) = self.core.refresh_section_native(0) {
            eprintln!("빛글: 목록 번호 다시 매기기 실패: {e}");
        }
    }

    /// 블록 목록으로 문서를 짓는다. 블록 하나 = 구역 0의 최상위 문단 하나(차례 그대로). 블록이 없으면 빈 문단 하나와
    /// 빈 대응표. 지은 직후의 엔진은 고친 적 없는 상태다(수정 번호 0, 되돌릴 것 없음). 실패는 `EDIT_FAILED`,
    /// 블록이 `MAX_BLOCKS`를 넘으면 `TOO_LARGE`.
    pub fn from_blocks(blocks: &[BuildBlock]) -> Result<(DocEngine, Vec<ParaLink>), ErrorCode> {
        DocEngine::build(blocks, None, None, &Extras::default())
    }

    /// `from_blocks`와 같고 받은 문서의 글자·문단 모양(`looks.rs`)도 입힌다.
    pub(crate) fn from_looked_blocks(blocks: &[BuildBlock], looks: &Looks, extras: &Extras) -> Result<(DocEngine, Vec<ParaLink>), ErrorCode> {
        let mut seeds = looks::Seeds::default();
        let (mut engine, links) = DocEngine::build(blocks, None, Some((looks, &mut seeds)), extras)?;
        engine.set_seeds(seeds);
        engine.journal.columns = Arc::new(extras.columns.clone());
        Ok((engine, links))
    }

    /// `from_blocks`와 같고 블록마다 글자 표시 구간(`marks.rs`)도 입히고, 글이 빈 블록에 그림(`md_pic.rs`)을 놓는다.
    pub(crate) fn from_marked_blocks(blocks: &[BuildBlock], runs: &[Vec<(u32, Mark)>], extras: &Extras) -> Result<(DocEngine, Vec<ParaLink>), ErrorCode> {
        DocEngine::build(blocks, Some(runs), None, extras)
    }

    fn build(blocks: &[BuildBlock], runs: Option<&[Vec<(u32, Mark)>]>, looks: Option<(&Looks, &mut looks::Seeds)>, extras: &Extras) -> Result<(DocEngine, Vec<ParaLink>), ErrorCode> {
        if blocks.len() > MAX_BLOCKS {
            return Err(ErrorCode::TooLarge);
        }
        let bytes = export(&build_core(blocks, runs, looks, extras)?)?;
        let engine = DocEngine::open_owned(Arc::from(bytes)).map_err(|e| {
            eprintln!("빛글: 지은 문서 다시 열기 실패: {}", e.detail);
            ErrorCode::EditFailed
        })?;
        let sections = &engine.core.document().sections;
        let count = sections.first().map_or(0, |s| s.paragraphs.len());
        if sections.len() != 1 || count != blocks.len().max(1) {
            eprintln!("빛글: 지은 문서 문단 수 {count}, 블록 {}개", blocks.len());
            return Err(ErrorCode::EditFailed);
        }
        let links = (0..blocks.len()).map(|i| ParaLink { para: i as u32, block: i }).collect();
        Ok((engine, links))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 지은 것을 되읽으면 같은 종류다(깊이마다, 문단 모양·글자 모양 id를 찾는 것까지).
    #[test]
    fn built_kinds_read_back() {
        let t = || "글".to_string();
        let mut blocks = vec![BuildBlock::Para { text: t() }, BuildBlock::Code { text: t() }, BuildBlock::Locked { text: t() }];
        blocks.extend((1..=6).map(|level| BuildBlock::Heading { level, text: t() }));
        for depth in 0..=MAX_LIST_DEPTH {
            blocks.push(BuildBlock::ListItem { depth, ordered: false, text: t() });
            blocks.push(BuildBlock::ListItem { depth, ordered: true, text: String::new() });
            blocks.push(BuildBlock::ListPara { depth, text: t() });
        }
        let (e, _) = DocEngine::from_blocks(&blocks).unwrap();
        for (i, b) in blocks.iter().enumerate() {
            assert_eq!(e.para_kind(i as u32), Some(b.kind()), "{b:?}");
            let p = &e.core.document().sections[0].paragraphs[i];
            let ids = ids_of(&e.core, b.kind()).unwrap();
            assert_eq!((p.para_shape_id, p.char_shapes.last().unwrap().char_shape_id), ids, "{b:?}");
        }
        assert_eq!(e.para_kind(blocks.len() as u32), None);
        // 지은 모양이 아니면(보통 문서) 종류가 없다.
        let other = DocEngine::open(&crate::testkit::hwpx_fixture(1)).unwrap();
        assert_eq!(ids_of(&other.core, ParaKind::Heading(1)), None);
        assert!(!other.has_blocks());
    }

    /// 여러 문단의 종류를 창으로 바꾼 결과(글자·문단 모양, 줄 배치, 번호)는 문단마다 구역 그대로 부른 결과와 같다.
    #[test]
    fn kinds_in_window_match_full() {
        use crate::engine::style::set_format_window_for_test;
        use crate::protocol::{BlockKind, EditCmd, TextPos};
        let long = "줄이 넘어가는 긴 글입니다. ".repeat(12);
        let blocks: Vec<BuildBlock> = (0..24u8)
            .map(|i| match i % 6 {
                0 => BuildBlock::Heading { level: i % 5 + 1, text: long.clone() },
                1 | 2 => BuildBlock::ListItem { depth: 0, ordered: i % 2 == 0, text: long.clone() },
                3 => BuildBlock::Para { text: String::new() },
                _ => BuildBlock::Para { text: long.clone() },
            })
            .collect();
        let at = |para| TextPos { section: 0, para, offset: 0, cell: Vec::new() };
        let run = |window: bool| {
            set_format_window_for_test(Some(window));
            let (mut e, _) = DocEngine::from_blocks(&blocks).unwrap();
            e.set_list_places(vec![ListPlace::default(); blocks.len()]);
            for para in [2, 13, 22] {
                e.apply(&[EditCmd::InsertText { at: at(para), text: "앞 ".into() }], 0).unwrap();
            }
            let mut seen = Vec::new();
            for (a, b, block) in [(1, 9, BlockKind::Number), (4, 20, BlockKind::Heading(2)), (0, 23, BlockKind::Bullet), (6, 7, BlockKind::Body)] {
                e.apply(&[EditCmd::SetBlockKind { start: at(a), end: at(b), block }], 0).unwrap();
                let paras = &e.core.document().sections[0].paragraphs;
                seen.push(
                    paras
                        .iter()
                        .map(|p| format!("{:?} {:?} {:?} {:?} {:?}", p.para_shape_id, p.char_shapes, p.line_segs, p.numbering_restart, p.numbering_marker))
                        .collect::<Vec<_>>(),
                );
            }
            set_format_window_for_test(None);
            seen
        };
        assert_eq!(run(true), run(false));
    }

    /// 글을 넣기 전에 인용의 모양을 정해도, 다 지은 문단에 rhwp의 명령으로 하나씩 입힌 것과 줄 나눔도 쪽도 같다.
    #[test]
    fn quotes_look_the_same_as_when_dressed_one_by_one() {
        use crate::engine::BuildCell;
        let long = "줄이 넘어가는 긴 글입니다. ".repeat(12);
        let cells = (0..4).map(|i| BuildCell { row: i / 2, col: i % 2, row_span: 1, col_span: 1, paras: vec![BuildBlock::Para { text: long.clone() }], runs: Vec::new(), align: Default::default() }).collect();
        let kinds = [
            BuildBlock::Para { text: long.clone() },
            BuildBlock::Heading { level: 2, text: long.clone() },
            BuildBlock::ListItem { depth: 1, ordered: true, text: long.clone() },
            BuildBlock::ListItem { depth: 0, ordered: false, text: long.clone() },
            BuildBlock::ListPara { depth: 0, text: long.clone() },
            BuildBlock::Code { text: long.clone() },
            BuildBlock::Para { text: String::new() },
            BuildBlock::Table(BuildTable { rows: 2, cols: 2, widths: Vec::new(), cells, marked: false }),
            BuildBlock::Para { text: format!("{long}\n{long}") },
        ];
        // 종류마다 인용이 아닌 것과 한 겹, 두 겹, 열두 겹.
        let blocks: Vec<BuildBlock> = kinds.iter().flat_map(|b| vec![b.clone(); 4]).collect();
        let quotes: BTreeMap<usize, u8> = (0..blocks.len()).filter(|i| i % 4 > 0).map(|i| (i, [1, 2, 12][i % 4 - 1])).collect();
        let seen = |core: &DocumentCore| {
            let e = DocEngine::open_owned(Arc::from(export(core).unwrap())).unwrap();
            let info = &e.core.document().doc_info;
            let look = |p: &Paragraph| {
                let mut shape = info.para_shapes[usize::from(p.para_shape_id)].clone();
                // 테두리의 번호는 만든 차례일 뿐이다.
                let border = std::mem::take(&mut shape.border_fill_id).checked_sub(1).map(|b| info.border_fills[usize::from(b)].borders);
                format!("{:?} {shape:?} {border:?}", p.line_segs)
            };
            let paras: Vec<String> = e.core.document().sections[0].paragraphs.iter().map(look).collect();
            let pages: Vec<String> = (0..e.core.page_count()).map(|p| e.core.render_page_svg_native(p).unwrap()).collect();
            (paras, pages)
        };
        let new = seen(&build_core(&blocks, Some(&[]), None, &Extras { quotes: quotes.clone(), ..Extras::default() }).unwrap());
        let mut core = build_core(&blocks, Some(&[]), None, &Extras::default()).unwrap();
        for (&i, &depth) in quotes.iter().rev() {
            let now = core.document().sections[0].paragraphs[i].para_shape_id;
            let id = quoted(&mut core, now, depth).unwrap();
            core.set_para_shape_id_native(0, i, id).unwrap();
        }
        let old = seen(&core);
        assert!(new.1.len() > 3);
        for (i, (new, old)) in new.0.iter().zip(&old.0).enumerate() {
            assert_eq!(new, old, "{i} {:?}", blocks[i].kind());
        }
        assert!(new.1 == old.1, "쪽의 그림이 다르다");
    }

    /// 인용이 많아도 인용이 없는 문서와 비슷한 시간에 지어진다(앞에는 인용 수의 제곱으로 느렸다).
    #[test]
    fn many_quotes_build_as_fast_as_plain_text() {
        let blocks: Vec<BuildBlock> = (0..800).map(|i| BuildBlock::Para { text: format!("글 {i}") }).collect();
        let time = |quotes| {
            let from = std::time::Instant::now();
            build_core(&blocks, Some(&[]), None, &Extras { quotes, ..Extras::default() }).unwrap();
            from.elapsed()
        };
        let plain = time(BTreeMap::new());
        let quoted = time((0..blocks.len()).step_by(2).map(|i| (i, 1)).collect());
        assert!(quoted < plain * 10 + std::time::Duration::from_millis(500), "{plain:?} {quoted:?}");
    }

    #[test]
    fn clean_text_drops_controls_keeps_tab() {
        assert_eq!(clean_text("가\u{0}나\t다\u{1F}라"), "가나\t다라");
        assert_eq!(clean_text("a\r\nb\rc\nd"), "a\nb\nc\nd");
    }
}
