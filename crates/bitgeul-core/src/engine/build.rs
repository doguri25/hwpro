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
//! 24·20·16·14·12·11pt 굵게. 목록 항목은 깊이만큼 왼쪽 여백만 준다(기호·번호는 글에 넣지 않는다 — 빈 문서에 번호
//! 정의는 하나 있으나 글머리표 정의가 없어 모양으로 보이는 길이 얇지 않다). 코드는 고정폭 글꼴 이름을 준다.
//! 코드·잠긴 글의 줄바꿈은 문단 안 줄바꿈이다.

use std::sync::Arc;

use rhwp::model::paragraph::CharShapeRef;
use rhwp::{DocumentCore, HwpError};

use super::DocEngine;
use crate::protocol::ErrorCode;

/// 원문에서 뽑은 블록 하나. 블록 하나가 최상위 문단 하나가 된다.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BuildBlock {
    /// 제목. `level`은 1~6(밖이면 가까운 끝으로 맞춘다).
    Heading { level: u8, text: String },
    Para { text: String },
    /// 목록 항목. `depth`는 0부터(가장 바깥 목록이 0).
    ListItem { depth: u8, ordered: bool, text: String },
    /// 코드 덩어리(보이기만). 줄바꿈은 문단 안 줄바꿈.
    Code { text: String },
    /// 잠긴 조각(표·HTML·머리말 등, 보이기만). 줄바꿈은 문단 안 줄바꿈.
    Locked { text: String },
}

impl BuildBlock {
    fn text(&self) -> &str {
        match self {
            BuildBlock::Heading { text, .. }
            | BuildBlock::Para { text }
            | BuildBlock::ListItem { text, .. }
            | BuildBlock::Code { text }
            | BuildBlock::Locked { text } => text,
        }
    }

    /// 줄바꿈을 문단 안 줄바꿈으로 지키는 블록인가.
    fn keeps_newlines(&self) -> bool {
        matches!(self, BuildBlock::Code { .. } | BuildBlock::Locked { .. })
    }

    fn style(&self) -> Style {
        match self {
            BuildBlock::Heading { level, .. } => Style::Heading((*level).clamp(1, 6) - 1),
            BuildBlock::Para { .. } | BuildBlock::Locked { .. } => Style::Body,
            BuildBlock::ListItem { depth, .. } => Style::List((*depth).min(MAX_LIST_DEPTH)),
            BuildBlock::Code { .. } => Style::Code,
        }
    }
}

/// 최상위 문단(구역 0) `para`가 블록 `block`에서 왔다.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ParaLink {
    pub para: u32,
    pub block: usize,
}

/// 블록 수 상한. 넘으면 `TOO_LARGE`(짓기가 문단 수에 비례해 오래 걸린다).
pub const MAX_BLOCKS: usize = 100_000;

/// 본문 글자 크기(1/100pt).
pub const BODY_SIZE: i32 = 1100;
/// 제목 1~6 글자 크기(1/100pt).
pub const HEADING_SIZES: [i32; 6] = [2400, 2000, 1600, 1400, 1200, 1100];
/// 줄 간격(%).
pub const LINE_SPACING_PCT: i32 = 160;
/// 코드 글꼴 이름. 컴퓨터에 없으면 그리기가 대체 글꼴을 쓴다.
pub const CODE_FONT: &str = "D2Coding";
/// 목록 한 단계 들여쓰기(HU, 약 7mm).
pub const LIST_STEP_HU: i32 = 2000;
/// 이보다 깊은 목록은 이 깊이로 보인다.
pub const MAX_LIST_DEPTH: u8 = 8;

/// mm → HU(1mm = 7200/25.4 HU), 반올림.
fn mm(v: f64) -> u32 {
    (v * 7200.0 / 25.4).round() as u32
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Style {
    Body,
    /// 0~5 = 제목 1~6.
    Heading(u8),
    List(u8),
    Code,
}

impl Style {
    fn char_json(self) -> String {
        match self {
            Style::Body | Style::List(_) => format!("{{\"fontSize\":{BODY_SIZE}}}"),
            Style::Heading(i) => format!("{{\"fontSize\":{},\"bold\":true}}", HEADING_SIZES[usize::from(i)]),
            Style::Code => format!("{{\"fontSize\":{BODY_SIZE},\"fontName\":\"{CODE_FONT}\"}}"),
        }
    }

    fn para_json(self) -> String {
        let left = match self {
            Style::List(d) => LIST_STEP_HU * (i32::from(d) + 1),
            _ => 0,
        };
        format!(
            "{{\"lineSpacing\":{LINE_SPACING_PCT},\"lineSpacingType\":\"Percent\",\"marginLeft\":{left},\"indent\":0}}"
        )
    }
}

/// 모양 키마다 (문단 모양 id, 글자 모양 id).
struct Sheet {
    body: (u16, u32),
    headings: [(u16, u32); 6],
    lists: Vec<(u16, u32)>,
    code: (u16, u32),
}

impl Sheet {
    fn ids(&self, s: Style) -> (u16, u32) {
        match s {
            Style::Body => self.body,
            Style::Heading(i) => self.headings[usize::from(i)],
            Style::List(d) => self.lists[usize::from(d)],
            Style::Code => self.code,
        }
    }

    /// 빈 문서의 첫 문단(비어 있음)에 글자 하나를 넣고 모양 키마다 편집 명령으로 모양을 입혀 rhwp가 정한 id를 읽는다.
    /// 끝나면 첫 문단을 처음 모양·빈 글로 되돌린다.
    fn discover(core: &mut DocumentCore) -> Result<Sheet, ErrorCode> {
        let (pid0, cid0) = {
            let p = &core.document().sections[0].paragraphs[0];
            (p.para_shape_id, p.char_shapes.first().map_or(0, |c| c.char_shape_id))
        };
        core.insert_text_native(0, 0, 0, "가").map_err(fail)?;
        let one = |core: &mut DocumentCore, s: Style| -> Result<(u16, u32), ErrorCode> {
            set_ids(core, 0, (pid0, cid0));
            core.apply_char_format_native(0, 0, 0, 1, &s.char_json()).map_err(fail)?;
            core.apply_para_format_native(0, 0, &s.para_json()).map_err(fail)?;
            let p = &core.document().sections[0].paragraphs[0];
            // 첫 문단 앞머리에는 구역·단 정의 개체가 있어 글자는 마지막 구간에 든다.
            Ok((p.para_shape_id, p.char_shapes.last().map_or(cid0, |c| c.char_shape_id)))
        };
        let body = one(core, Style::Body)?;
        let mut headings = [(0, 0); 6];
        for (i, h) in headings.iter_mut().enumerate() {
            *h = one(core, Style::Heading(i as u8))?;
        }
        let lists = (0..=MAX_LIST_DEPTH).map(|d| one(core, Style::List(d))).collect::<Result<Vec<_>, _>>()?;
        let code = one(core, Style::Code)?;
        set_ids(core, 0, (pid0, cid0));
        core.delete_text_native(0, 0, 0, 1).map_err(fail)?;
        Ok(Sheet { body, headings, lists, code })
    }
}

/// 문단 하나의 문단 모양·글자 모양 id를 모형에서 바로 바꾼다(글이 없거나 글 전체가 한 모양일 때만 부른다).
fn set_ids(core: &mut DocumentCore, para: usize, (pid, cid): (u16, u32)) {
    let p = &mut core.document_mut().sections[0].paragraphs[para];
    p.para_shape_id = pid;
    p.char_shapes = vec![CharShapeRef { start_pos: 0, char_shape_id: cid }];
}

fn fail(e: HwpError) -> ErrorCode {
    eprintln!("빛글: 블록 짓기 실패: {e}");
    ErrorCode::EditFailed
}

/// 블록 글을 문단 글로: 제어 문자(탭 빼고)를 걸러 낸다. 코드·잠긴 글은 줄바꿈(CRLF·CR은 LF로)을 지키고,
/// 다른 블록은 줄바꿈을 공백 하나로 바꾼다(마크다운 문단 안 줄바꿈은 공백으로 보이는 것과 같다).
pub(crate) fn clean_text(text: &str, keep_newlines: bool) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\r' | '\n' => {
                if c == '\r' && chars.peek() == Some(&'\n') {
                    chars.next();
                }
                out.push(if keep_newlines { '\n' } else { ' ' });
            }
            '\t' => out.push('\t'),
            c if c.is_control() => {}
            c => out.push(c),
        }
    }
    out
}

/// 블록을 rhwp 모형으로 짓고 hwpx 바이트로 내보낸다.
fn build_hwpx(blocks: &[BuildBlock]) -> Result<Vec<u8>, ErrorCode> {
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
    let sheet = Sheet::discover(&mut core)?;
    if blocks.is_empty() {
        set_ids(&mut core, 0, sheet.body);
        core.refresh_section_native(0).map_err(fail)?;
        return core.export_hwpx_native().map_err(fail);
    }

    core.begin_batch_native().map_err(fail)?;
    let built = fill(&mut core, &sheet, blocks);
    let ended = core.end_batch_native().map_err(fail);
    built?;
    ended?;
    core.export_hwpx_native().map_err(fail)
}

/// 블록마다: (첫 블록 밖이면) 앞 문단 끝에서 나눠 새 문단을 만들고, 모양 id를 주고, 글을 넣는다.
fn fill(core: &mut DocumentCore, sheet: &Sheet, blocks: &[BuildBlock]) -> Result<(), ErrorCode> {
    for (i, b) in blocks.iter().enumerate() {
        if i > 0 {
            let len = core.get_paragraph_length_native(0, i - 1).map_err(fail)?;
            core.split_paragraph_native(0, i - 1, len, None).map_err(fail)?;
        }
        let ids = sheet.ids(b.style());
        let text = clean_text(b.text(), b.keeps_newlines());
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
        }
    }
    core.refresh_section_native(0).map_err(fail)
}

impl DocEngine {
    /// 블록 목록으로 문서를 짓는다. 블록 하나 = 구역 0의 최상위 문단 하나(차례 그대로). 블록이 없으면 빈 문단 하나와
    /// 빈 대응표. 지은 직후의 엔진은 고친 적 없는 상태다(수정 번호 0, 되돌릴 것 없음). 실패는 `EDIT_FAILED`,
    /// 블록이 `MAX_BLOCKS`를 넘으면 `TOO_LARGE`.
    pub fn from_blocks(blocks: &[BuildBlock]) -> Result<(DocEngine, Vec<ParaLink>), ErrorCode> {
        if blocks.len() > MAX_BLOCKS {
            return Err(ErrorCode::TooLarge);
        }
        let bytes = build_hwpx(blocks)?;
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

    #[test]
    fn clean_text_drops_controls_keeps_tab() {
        assert_eq!(clean_text("가\u{0}나\t다\u{1F}라", false), "가나\t다라");
        assert_eq!(clean_text("a\r\nb\rc\nd", false), "a b c d");
        assert_eq!(clean_text("a\r\nb\rc\nd", true), "a\nb\nc\nd");
    }
}
