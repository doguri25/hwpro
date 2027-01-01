//! 보존 저장본 검증(조사 2.6): 보존본이 열린다 / 보존본 쪽 수 = R1을 다시 연 쪽 수(되돌려 받은 그대로인 구역은 빼고, `verify_with`) / 문단 글 = 지금 문서.
//!
//! 다시 열기는 메모리를 문서 하나만큼 더 쓰므로 앱 전체에서 한 번에 하나(`VERIFY_SLOT`)만 하고,
//! 보존본을 열어 재고 닫은 뒤 R1을 연다(둘을 같이 들지 않는다).
//! 그림은 수와 참조 바이트의 SHA-256을 `picture_walk` 순서로 견준다(M3c T6).
//! 모양은 모양 번호가 아니라 풀어 낸 값(`format_walk`)을 견주고, 모양 참조가 개수 범위 안인지 본다(M3d T7).
//! 표는 보존본과 R1을 다시 연 `table_walk`(표 지도)를 견준다. 테두리·배경은 번호가 아니라 풀어 낸 값이다(M3e T1).
//! 표의 모양 값(칸 글의 세로 맞춤, 실제 안 여백, 제목 칸, 쪽 나눔, 제목 줄 되풀이)은 거기에 더해 저장 직전 화면의 모형과도
//! 견준다(`table_look_walk`): rhwp가 저장하며 값을 흘리면 보존본과 R1이 똑같이 틀려 앞의 견주기로는 보이지 않는다.
//! 쪽의 생김새(쪽·단 나눔, 용지·여백, 머리말·꼬리말·쪽 번호·각주·미주)는 저장 직전 화면의 모형(`LayoutExpect`)과
//! 보존본을 다시 연 모형을 견준다. 앞의 견주기가 모두 맞은 저장본만 여기까지 오므로 거절을 더할 뿐이다(두 번째 바퀴 N1).
//! 본문을 새 폭으로 다시 접은 구역(`EditJournal::refolded`)이 있으면 그 구역의 쪽 수와 쪽마다 글자의 차례·자리도 화면과 견준다
//! (`look_walk`, 두 번째 바퀴 N3). 줄 배치가 통째로 바뀌는 고침은 이것뿐이고, rhwp는 줄 배치를 다시 잰 화면과 다시 연 문서를
//! 다르게 놓을 때가 있어서 모형만 견주면 놓친다.
//! 머리말·꼬리말·각주·미주 안의 글자·문단 모양은 본문과 따로 맨 끝에 견준다(`note_format_walk`, 두 번째 바퀴 N5 ⑤). 본문의
//! 문단 번호가 밀리지 않아 거절 까닭이 본문인지 안쪽인지 갈리고, 앞의 까닭으로 거절되던 저장본은 까닭까지 그대로다.
//! 본문과 표 칸에 붙은 글상자의 글과 모양, 컨트롤 수, 도형의 선과 배경은 그 뒤에 견준다(`box_walk`, 글자리 넓히기).
//! 누름틀의 자리와 든 글은 그 뒤에 견준다(`slot_walk`). 문단 글이 같아도 값이 틀 밖으로 나간 저장본을 거른다.
//! 메모는 그 뒤에 견준다(`memo_walk`). 메모는 글이 아니라 필드라서, 통째로 빠져도 앞의 견주기로는 보이지 않는다.
//! 링크 같은 나머지 필드의 자리는 맨 끝이다(`field_walk`). 엉뚱한 글을 품게 된 링크를 거른다.

use std::collections::HashMap;
use std::fmt::Write as _;
use std::sync::Mutex;
use std::time::Instant;

use sha2::{Digest, Sha256};

use rhwp::document_core::DocumentCore;
use rhwp::model::bin_data::BinDataContent;
use rhwp::model::control::{AutoNumber, AutoNumberType, Control, Field, FieldType, Parameter};
use rhwp::model::shape::{Caption, DrawingObjAttr};
use rhwp::model::paragraph::{ColumnBreakType, FieldRange, LineSeg, Paragraph};
use rhwp::error::HwpError;
use rhwp::model::table::{Cell, Table};
use rhwp::model::style::{Alignment, CharShape, FillType, HeadType, LineSpacingType, ParaShape, UnderlineType};
use rhwp::parser::FileFormat;

use super::unguide::unguide;
use super::unpen::{self, unpen};
use crate::engine::pages::section_of;

/// 검증용 다시 열기 자리. 앱 전체에서 하나.
pub static VERIFY_SLOT: Mutex<()> = Mutex::new(());

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VerifyReport {
    /// 보존본을 다시 연 쪽 수.
    pub page_count: u32,
    /// R1을 다시 연 쪽 수.
    pub r1_page_count: u32,
    /// 쪽 수가 줄 배치 때문에 달라 받은 것인가("줄만 다름" 규칙).
    pub by_lines: bool,
    /// 검증에 든 시간(자리 기다림 제외).
    pub ms: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VerifyFailure {
    /// 보존본(또는 비교용 R1)을 rhwp가 열지 못함.
    DoesNotOpen,
    PageCount { preserved: u32, r1: u32 },
    /// `index`번째 글(`text_walk` 순서)이 다름. 글 수가 다르면 짧은 쪽 길이.
    Text { index: usize },
    /// `index`번째 그림(`picture_walk` 순서)의 바이트 해시가 다름. 그림 수가 다르면 짧은 쪽 길이. hwp에서 받은 파일의 그림 스트림이 까닭 없이
    /// 바뀌었으면 받은 파일의 그 스트림 차례, hwpx에서 받은 묶음의 파일이 그랬으면 묶음의 그 파일 차례(`unit_check`, `unit_pack`).
    Pictures { index: usize },
    /// `index`번째 문단(`format_walk` 순서)의 글자·문단 모양 값이나 스타일 이름이 다름. 문단 수가 다르면 짧은 쪽 길이.
    Format { index: usize },
    /// 문단·글자 구간·스타일·모양이 가리키는 모양 번호(글자·문단 모양, 스타일, 글꼴, 번호·글머리표)가 개수 범위 밖.
    Refs,
    /// `index`번째 표(`table_walk` 순서)의 지도가 R1과 다름. `what`은 `"수"`·`"줄칸"`·`"칸자리"`·`"크기"`·`"테두리"`·`"배경"`·`"글"`
    /// ·`"맞춤"`·`"여백"`·`"제목칸"`·`"쪽나눔"`·`"되풀이"` 가운데 하나다. 뒤의 다섯은 R1과 같아도 화면과 다르면 `"화면 맞춤"`처럼
    /// 앞에 "화면"이 붙는다. 표 수가 다르면 `index`는 짧은 쪽 길이다.
    Tables { index: usize, what: &'static str },
    /// 병합한 단위의 나무 모양이 R1과 다름, hwp LIST_HEADER 문단 수 ≠ 실제 수, 레코드 level 열이 틀림.
    Structure { section: u32, unit: u32 },
    /// 고친 곳 밖의 바이트가 O와 다름(허용 필드·줄 배치·심은 용지 값 말고), 잠긴 단위가 O가 아님, 또는 본문 폭이 바뀐 구역의
    /// 줄 배치가 R1과 다름(hwpx는 그 밖의 줄 배치가 없어진 것도).
    Outside { section: u32, unit: u32 },
    /// hwpx의 머리가 받은 파일의 것에 바꾼 모양만 표 끝에 덧붙인 것이 아님(`unit_header`).
    Header,
    /// `index`번째 본문 문단(`break_walk` 순서)의 쪽·단 나눔 표시가 화면과 다름. 문단 수가 다르면 짧은 쪽 길이.
    Breaks { index: usize },
    /// 구역의 용지(폭·높이·방향·여백·제본)·시작 쪽 번호·감추기가 화면과 다름. 구역 수가 다르면 짧은 쪽 길이.
    Page { section: u32 },
    /// `index`번째 머리말·꼬리말·각주·미주·번호 컨트롤(`note_walk` 순서)이 화면과 다름. 수가 다르면 짧은 쪽 길이.
    Notes { index: usize },
    /// 본문을 새 폭으로 다시 접은 구역의 쪽(0부터)에 놓인 글자의 차례나 자리가 화면과 다름. 그 구역들의 쪽 수가 다르면 처음
    /// 어긋난 쪽.
    Look { page: u32 },
    /// 머리말·꼬리말·각주·미주 안의 문단이 가리키는 모양 번호(글자·문단 모양, 스타일)가 개수 범위 밖.
    NoteRefs,
    /// 머리말·꼬리말·각주·미주 안의 `index`번째 문단(`note_format_walk` 순서)의 글자·문단 모양 값이나 스타일 이름이 화면과 다름.
    /// 문단 수가 다르면 짧은 쪽 길이.
    NoteFormat { index: usize },
    /// 본문이나 표 칸에 붙은 글상자 안의 `index`번째 문단(`box_walk` 순서)의 글, 모양 값, 컨트롤 수나 그 도형의 선과 배경이 화면과 다름. 문단 수가 다르면 짧은 쪽
    /// 길이.
    Boxes { index: usize },
    /// `index`번째 누름틀(`slot_walk` 순서)의 시작·끝 자리나 든 글이 화면과 다름. 틀의 수가 다르면 짧은 쪽 길이.
    Slots { index: usize },
    /// `index`번째 메모(`memo_walk` 순서)가 화면과 다름: 걸린 자리, 쓴 이, 명령, 글과 그 모양. 메모 수가 다르면 짧은 쪽 길이.
    Memos { index: usize },
    /// `index`번째 필드(누름틀과 메모 말고. `field_walk` 순서)의 종류나 시작·끝 자리가 화면과 다름. 필드 수가 다르면 짧은 쪽 길이.
    Fields { index: usize },
    /// 갈아 쓴 미리보기가 지금 문서의 것이 아니거나, 그 밖의 파일이 함께 바뀜. `what`은 `"글"`·`"그림"`·`"다른 파일"` 가운데 하나다(`preview_check`).
    Preview { what: &'static str },
}

pub use super::unit_check::{verify_bare_units, verify_units};

/// 최상위 문단 글, 그 문단의 표 칸 글(재귀)을 문서 순서로.
pub fn text_walk(core: &DocumentCore) -> Vec<String> {
    let mut out = Vec::new();
    for section in &core.document().sections {
        for para in &section.paragraphs {
            walk_para(para, &mut out);
        }
    }
    out
}

fn walk_para(para: &Paragraph, out: &mut Vec<String>) {
    out.push(para.text.clone());
    for control in &para.controls {
        if let Control::Table(table) = control {
            for cell in &table.cells {
                for p in &cell.paragraphs {
                    walk_para(p, out);
                }
            }
        }
    }
}

/// 문단 글자 구간 하나: 글자 `[lo, hi)`(스칼라 순번)와 글자 모양 번호.
type Run = (usize, usize, u32);

/// 문단의 글자 구간(겹침·빈 구간 없음). 구간 표가 없으면 모양 0이 글 전체다. 첫 구간 앞의 글자는 첫 구간 것이다
/// (rhwp `char_shape_runs`와 같다). 글자가 없는 문단은 빈 열.
fn para_runs(p: &Paragraph) -> Vec<Run> {
    let n = p.char_offsets.len();
    if n == 0 {
        return Vec::new();
    }
    if p.char_shapes.is_empty() {
        return vec![(0, n, 0)];
    }
    let mut out = Vec::with_capacity(p.char_shapes.len());
    for (i, r) in p.char_shapes.iter().enumerate() {
        let lo = if i == 0 { 0 } else { p.char_offsets.partition_point(|&o| o < r.start_pos) };
        let hi = p.char_shapes.get(i + 1).map_or(n, |next| p.char_offsets.partition_point(|&o| o < next.start_pos));
        if lo < hi {
            out.push((lo, hi, r.char_shape_id));
        }
    }
    out
}

fn align_name(a: Alignment) -> &'static str {
    match a {
        Alignment::Left => "left",
        Alignment::Right => "right",
        Alignment::Center => "center",
        Alignment::Justify => "justify",
        Alignment::Distribute => "distribute",
        Alignment::Split => "split",
    }
}

/// 색 값 한 토막. 높은 바이트가 0이 아니면 모두 "없음"이다(HWP의 색 규칙). 흰색은 흰색으로 둔다.
fn color_word(color: u32) -> String {
    if color >> 24 == 0 {
        format!("#{color:06x}")
    } else {
        "none".to_string()
    }
}

/// 글자 꾸밈 값: `밑줄 모양:색|취소선 모양:색|첨자|음영`. 밑줄과 취소선의 모양·색은 켜져 있을 때만 적는다. 꺼진 자리의
/// 값은 파일마다 제각각이고(취소선은 모양 15나 `3D`가 자리표다) 화면에도 나오지 않아, 견주면 멀쩡한 저장을 막는다.
fn deco_line(cs: &CharShape) -> String {
    let line = |on: bool, shape: u8, color: u32| if on { format!("{shape}:{}", color_word(color)) } else { "-".to_string() };
    let script = match (cs.superscript, cs.subscript) {
        (false, false) => "-",
        (true, false) => "super",
        (false, true) => "sub",
        (true, true) => "super+sub",
    };
    format!(
        "{}|{}|{script}|{}",
        line(!matches!(cs.underline_type, UnderlineType::None), cs.underline_shape, cs.underline_color),
        line(cs.strikethrough, cs.strike_shape, cs.strike_color),
        color_word(cs.shade_color),
    )
}

/// 글자 모양 값 한 줄: `글꼴(한글)|크기|굵게|기울임|밑줄|색|자간(한글)|장평(한글)|꾸밈(deco_line)`.
fn char_line(core: &DocumentCore, cs: &CharShape) -> String {
    let font = core
        .document()
        .doc_info
        .font_faces
        .first()
        .and_then(|l| l.get(usize::from(cs.font_ids[0])))
        .map_or("", |f| f.name.as_str());
    format!(
        "{font}|{}|{}|{}|{}|#{:06x}|{}|{}|{}",
        cs.base_size,
        cs.bold,
        cs.italic,
        !matches!(cs.underline_type, UnderlineType::None),
        cs.text_color & 0x00FF_FFFF,
        cs.spacings[0],
        cs.ratios[0],
        deco_line(cs),
    )
}

/// 문단 모양 값 한 줄: `정렬|줄간격종류:값|들여쓰기|왼|오른|위|아래|머리종류:수준`.
fn para_line(ps: &ParaShape) -> String {
    let kind = match ps.line_spacing_type {
        LineSpacingType::Percent => "percent",
        LineSpacingType::Fixed => "fixed",
        LineSpacingType::SpaceOnly => "space_only",
        LineSpacingType::Minimum => "minimum",
    };
    let head = match ps.head_type {
        HeadType::None => "none",
        HeadType::Outline => "outline",
        HeadType::Number => "number",
        HeadType::Bullet => "bullet",
    };
    format!(
        "{}|{kind}:{}|{}|{}|{}|{}|{}|{head}:{}",
        align_name(ps.alignment),
        ps.line_spacing,
        ps.indent,
        ps.margin_left,
        ps.margin_right,
        ps.spacing_before,
        ps.spacing_after,
        ps.para_level,
    )
}

/// 모양 번호 → 풀어 낸 값. 번호마다 한 번만 푼다(문서가 커도 문단 수에 비례해 한 번 걷는다).
struct ShapeValues<'a> {
    core: &'a DocumentCore,
    chars: HashMap<u32, String>,
    paras: HashMap<u16, String>,
}

impl<'a> ShapeValues<'a> {
    fn char_of(&mut self, id: u32) -> &str {
        let core = self.core;
        self.chars.entry(id).or_insert_with(|| match core.document().doc_info.char_shapes.get(id as usize) {
            Some(cs) => char_line(core, cs),
            None => "?".to_string(),
        })
    }

    fn para_of(&mut self, id: u16) -> &str {
        let core = self.core;
        self.paras.entry(id).or_insert_with(|| match core.document().doc_info.para_shapes.get(usize::from(id)) {
            Some(ps) => para_line(ps),
            None => "?".to_string(),
        })
    }

    /// 문단 한 줄: `[시작,끝)글자모양값;…/문단모양값/스타일 이름`. 값이 같은 이웃 구간은 하나로 묶는다
    /// (저장이 모양 번호를 합치거나 나눠도 값이 같으면 같은 줄이다). 글자가 없는 문단은 첫 구간 모양을 `∅`로 적는다.
    fn line(&mut self, p: &Paragraph) -> String {
        let mut line = String::new();
        let runs = para_runs(p);
        let mut open: Option<(usize, usize, String)> = None;
        for (lo, hi, id) in runs {
            let v = self.char_of(id).to_string();
            match &mut open {
                Some((_, end, last)) if *end == lo && *last == v => *end = hi,
                _ => {
                    if let Some((s, e, last)) = open.take() {
                        line.push_str(&format!("[{s},{e}){last};"));
                    }
                    open = Some((lo, hi, v));
                }
            }
        }
        if let Some((s, e, last)) = open {
            line.push_str(&format!("[{s},{e}){last};"));
        } else {
            let id = p.char_shapes.first().map_or(0, |r| r.char_shape_id);
            line.push_str(&format!("∅{};", self.char_of(id)));
        }
        let style = self
            .core
            .document()
            .doc_info
            .styles
            .get(usize::from(p.style_id))
            .map_or_else(|| "?".to_string(), |s| s.local_name.clone());
        let para = self.para_of(p.para_shape_id).to_string();
        format!("{line}/{para}/{style}")
    }
}

/// 문단과 그 안 표 칸의 문단(재귀)을 `text_walk`와 같은 순서로 돌린다.
fn for_each_para(core: &DocumentCore, f: &mut impl FnMut(&Paragraph)) {
    fn rec(p: &Paragraph, f: &mut impl FnMut(&Paragraph)) {
        f(p);
        for control in &p.controls {
            if let Control::Table(table) = control {
                for cell in &table.cells {
                    for q in &cell.paragraphs {
                        rec(q, f);
                    }
                }
            }
        }
    }
    for section in &core.document().sections {
        for p in &section.paragraphs {
            rec(p, f);
        }
    }
}

/// 문단마다 한 줄: 글 차례(`text_walk`와 같다)로 글자 모양 구간 값, 문단 모양 값, 스타일 이름. 모양 번호가 아니라
/// 풀어 낸 값이라 번호가 달라도 값이 같으면 같다. 모양 번호마다 값을 한 번만 푼다.
pub fn format_walk(core: &DocumentCore) -> Vec<String> {
    let mut values = ShapeValues { core, chars: HashMap::new(), paras: HashMap::new() };
    let mut out = Vec::new();
    for_each_para(core, &mut |p| out.push(values.line(p)));
    out
}

/// 머리말·꼬리말·각주·미주 안의 문단을(그 안 표 칸까지, 재귀) 문서 차례로 돌린다: 놓인 본문 문단(구역, 최상위 순번), 바로 바깥 것의
/// 이름, 문단. 어디까지 보는지는 `note_walk`와 같다: 표 칸 안의 각주는 보고 글상자(도형) 안은 보지 않는다.
fn for_each_note_para(core: &DocumentCore, f: &mut impl FnMut((usize, usize), &'static str, &Paragraph)) {
    fn rec(
        p: &Paragraph,
        at: (usize, usize),
        kind: Option<&'static str>,
        f: &mut impl FnMut((usize, usize), &'static str, &Paragraph),
    ) {
        if let Some(kind) = kind {
            f(at, kind, p);
        }
        for control in &p.controls {
            let (kind, inside) = match control {
                Control::Table(table) => {
                    for q in table.cells.iter().flat_map(|c| &c.paragraphs) {
                        rec(q, at, kind, f);
                    }
                    continue;
                }
                Control::Header(h) => ("머리말", &h.paragraphs),
                Control::Footer(h) => ("꼬리말", &h.paragraphs),
                Control::Footnote(n) => ("각주", &n.paragraphs),
                Control::Endnote(n) => ("미주", &n.paragraphs),
                _ => continue,
            };
            for q in inside {
                rec(q, at, Some(kind), f);
            }
        }
    }
    for (si, section) in core.document().sections.iter().enumerate() {
        for (pi, p) in section.paragraphs.iter().enumerate() {
            rec(p, (si, pi), None, f);
        }
    }
}

/// 머리말·꼬리말·각주·미주 안의 문단마다 한 줄: `구역:문단 종류 `(놓인 본문 문단과 바로 바깥 것) 뒤에 `format_walk`의 줄.
///
/// 정돈은 하지 않는다: 편집 중의 쪽 번호·전체 쪽수 표지 글자는 저장본에서 공백과 자동 번호 컨트롤이 되지만 둘 다 한 글자라 구간이
/// 같다. 글자 수가 바뀌는 파일 이름 표지는 빛글이 넣지 않는다(받은 파일의 것은 화면에도 필드로 있다).
pub fn note_format_walk(core: &DocumentCore) -> Vec<String> {
    let mut values = ShapeValues { core, chars: HashMap::new(), paras: HashMap::new() };
    let mut out = Vec::new();
    for_each_note_para(core, &mut |(s, p), kind, para| out.push(format!("{s}:{p} {kind} {}", values.line(para))));
    out
}

/// 본문 문단과 표 칸에 붙은 글상자(묶음 안의 것도)의 문단마다, 그 안 표 칸까지(재귀) 한 줄: `구역:문단:컨트롤:글상자 `(표 칸의 것이면 칸의
/// 길이 앞에 온다), 도형의 선과 배경, 컨트롤 수, `format_walk`의 줄, 글. 범위 밖 모양 번호는 `?`로 적히므로 새로 깨진 참조도 여기서
/// 드러난다.
pub fn box_walk(core: &DocumentCore) -> Vec<String> {
    fn rec(values: &mut ShapeValues<'_>, at: &str, paras: &[Paragraph], out: &mut Vec<String>) {
        for p in paras {
            out.push(format!("{at} {} {} {}", p.controls.len(), values.line(p), p.text));
            for c in &p.controls {
                if let Control::Table(t) = c {
                    t.cells.iter().for_each(|c| rec(values, at, &c.paragraphs, out));
                }
            }
        }
    }
    /// 선의 종류·굵기·색과 채우기의 종류·색.
    fn look(d: &DrawingObjAttr) -> String {
        let (l, solid) = (&d.border_line, d.fill.solid.filter(|_| d.fill.fill_type != FillType::None));
        let line = (l.attr & 0x3f != 0).then_some((l.attr & 0x3f, l.width, l.color));
        format!("{line:?} {:?} {:?}", d.fill.fill_type, solid.map(|s| (s.background_color, s.pattern_type.max(-1))))
    }
    fn hosts(values: &mut ShapeValues<'_>, at: &str, p: &Paragraph, out: &mut Vec<String>) {
        for (ci, c) in p.controls.iter().enumerate() {
            match c {
                Control::Table(t) => {
                    for (k, cell) in t.cells.iter().enumerate() {
                        cell.paragraphs.iter().enumerate().for_each(|(q, p)| hosts(values, &format!("{at}:{ci}.{k}.{q}"), p, out));
                    }
                }
                Control::Shape(shape) => {
                    for b in 0..shape.textbox_shape_count() {
                        let Some(d) = shape.textbox_shape_at(b).and_then(|s| s.drawing()) else { continue };
                        let paras = d.text_box.as_ref().map_or(&[][..], |t| &t.paragraphs);
                        rec(values, &format!("{at}:{ci}:{b} {}", look(d)), paras, out);
                    }
                }
                _ => {}
            }
        }
    }
    let mut values = ShapeValues { core, chars: HashMap::new(), paras: HashMap::new() };
    let mut out = Vec::new();
    for (si, section) in core.document().sections.iter().enumerate() {
        for (pi, p) in section.paragraphs.iter().enumerate() {
            hosts(&mut values, &format!("{si}:{pi}"), p, &mut out);
        }
    }
    out
}

/// 문단 하나의 범위 밖 참조 수: 문단 모양, 스타일, 구간의 글자 모양.
fn para_bad_refs(core: &DocumentCore, p: &Paragraph) -> usize {
    let info = &core.document().doc_info;
    usize::from(usize::from(p.para_shape_id) >= info.para_shapes.len())
        + usize::from(usize::from(p.style_id) >= info.styles.len())
        + p.char_shapes.iter().filter(|r| (r.char_shape_id as usize) >= info.char_shapes.len()).count()
}

/// 머리말·꼬리말·각주·미주 안의 문단들의 범위 밖 모양 참조 수. `format_bad_refs`에는 들지 않는다.
pub fn note_bad_refs(core: &DocumentCore) -> usize {
    let mut bad = 0;
    for_each_note_para(core, &mut |_, _, p| bad += para_bad_refs(core, p));
    bad
}

/// 범위 밖 모양 참조의 수: 본문과 표 칸 문단의 글자 모양·문단 모양·스타일, 구간의 글자 모양, 글자 모양의 글꼴 번호(언어마다.
/// 글꼴 목록이 빈 언어는 어떤 번호도 범위 밖이다), 스타일이 가리키는 문단·글자 모양, 머리가 번호·글머리표인 문단
/// 모양의 순번(1부터. 0은 없음, 개요는 보지 않는다). 받은 파일에 처음부터 있던 것도 세므로, 검증은 저장 전 수와 견준다.
pub fn format_bad_refs(core: &DocumentCore) -> usize {
    let info = &core.document().doc_info;
    let (n_char, n_para) = (info.char_shapes.len(), info.para_shapes.len());
    let mut bad = 0;
    for cs in &info.char_shapes {
        for (lang, &id) in cs.font_ids.iter().enumerate() {
            bad += usize::from(usize::from(id) >= info.font_faces.get(lang).map_or(0, Vec::len));
        }
    }
    for s in &info.styles {
        bad += usize::from(usize::from(s.para_shape_id) >= n_para) + usize::from(usize::from(s.char_shape_id) >= n_char);
    }
    for ps in &info.para_shapes {
        let n = match ps.head_type {
            HeadType::Number => info.numberings.len(),
            HeadType::Bullet => info.bullets.len(),
            HeadType::None | HeadType::Outline => continue,
        };
        bad += usize::from(usize::from(ps.numbering_id) > n);
    }
    for_each_para(core, &mut |p| bad += para_bad_refs(core, p));
    bad
}

/// 저장 검증이 견줄 모양 기대값: 저장 직전 모형의 `format_walk`와 범위 밖 참조 수, 쪽의 생김새.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FormatExpect {
    pub lines: Vec<String>,
    pub bad_refs: usize,
    /// 저장 사본(`SaveSnapshot`)을 작게 두려고 상자에 넣는다.
    pub layout: Box<LayoutExpect>,
}

pub fn format_expect(core: &DocumentCore) -> FormatExpect {
    FormatExpect { lines: format_walk(core), bad_refs: format_bad_refs(core), layout: Box::new(layout_expect(core)) }
}

/// 저장 검증이 견줄 쪽의 생김새(두 번째 바퀴 N1): 저장 직전 화면의 모형에서 뜬 걷기들.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LayoutExpect {
    pub breaks: Vec<u8>,
    pub pages: Vec<String>,
    pub notes: Vec<String>,
    /// 표의 모양 값(`table_look_walk`).
    pub tables: Vec<TableLook>,
    /// 머리말·꼬리말·각주·미주 안의 모양(`note_format_walk`)과 범위 밖 참조 수(`note_bad_refs`).
    pub note_shapes: Vec<String>,
    pub note_bad_refs: usize,
    /// 본문과 표 칸에 붙은 글상자의 글과 모양, 선과 배경(`box_walk`).
    pub boxes: Vec<String>,
    /// 누름틀의 자리와 든 글(`slot_walk`).
    pub slots: Vec<String>,
    /// 메모의 자리와 쓴 이와 글(`memo_walk`).
    pub memos: Vec<String>,
    /// 나머지 필드(링크 따위)의 자리(`field_walk`).
    pub fields: Vec<String>,
    /// 본문을 새 폭으로 다시 접은 구역들. 비었으면 쪽마다의 글자 자리는 견주지 않는다.
    pub refolded: Vec<u32>,
    /// 그 구역들의 `look_walk`.
    pub look: Vec<PageLook>,
}

pub fn layout_expect(core: &DocumentCore) -> LayoutExpect {
    LayoutExpect {
        breaks: break_walk(core),
        pages: page_walk(core),
        notes: note_walk(core),
        tables: table_look_walk(core),
        note_shapes: note_format_walk(core),
        note_bad_refs: note_bad_refs(core),
        boxes: box_walk(core),
        slots: slot_walk(core),
        memos: memo_walk(core),
        fields: field_walk(core),
        ..LayoutExpect::default()
    }
}

impl LayoutExpect {
    /// 다시 접은 구역들의 쪽 모습을 화면에서 떠 둔다. 저장 직전 화면의 모형을 준다.
    pub fn expect_look(&mut self, core: &mut DocumentCore, refolded: Vec<u32>) {
        self.look = look_walk(core, &refolded);
        self.refolded = refolded;
    }
}

/// 쪽 하나에 놓인 글자: 문서 전체 쪽 순번과, 그린 차례대로 (글자, 가로, 세로). 자리는 px의 10배. 빈칸은 세지 않는다.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PageLook {
    pub page: u32,
    pub glyphs: Vec<(char, i32, i32)>,
}

/// 글자 자리가 이만큼(px의 10배)까지 어긋난 것은 같다고 본다: 가로는 반올림 차이만(다른 줄·다른 자간은 걸린다), 세로는 한 줄보다
/// 적게(다시 연 rhwp는 같은 쪽 나눔에서도 표 둘레를 조금 다르게 놓는다).
const LOOK_X: u32 = 4;
const LOOK_Y: u32 = 199;

/// 구역 `sections`의 쪽마다 글자의 차례와 자리(머리말·꼬리말·쪽 번호·각주·표 칸 글도 든다). 읽지 못한 쪽은 글자가 없는 것으로 둔다.
pub fn look_walk(core: &mut DocumentCore, sections: &[u32]) -> Vec<PageLook> {
    if sections.is_empty() {
        return Vec::new();
    }
    let of = |p: &u32| {
        let info = core.get_page_info_native(*p).ok().and_then(json);
        let section = info.as_ref().and_then(|v| v.get("sectionIndex")?.as_u64());
        section.is_none_or(|s| sections.iter().any(|x| u64::from(*x) == s))
    };
    let pages: Vec<u32> = (0..core.page_count()).filter(of).collect();
    look_pages(core, &pages)
}

fn json(s: String) -> Option<serde_json::Value> {
    serde_json::from_str(&s).ok()
}

/// 쪽 `pages`마다 글자의 차례와 자리(`look_walk`와 같다).
pub fn look_pages(core: &mut DocumentCore, pages: &[u32]) -> Vec<PageLook> {
    // 읽는 동안 문서가 바뀌지 않으므로 한 번만 훑는다.
    let copies = crate::redraw::copies_tables(core.document());
    pages
        .iter()
        .map(|&page| {
            if copies {
                crate::redraw::forget(core);
            }
            let v = core.get_page_text_layout_native(page).ok().and_then(json);
            let runs = v.as_ref().and_then(|v| v.get("runs")?.as_array()).map(Vec::as_slice).unwrap_or(&[]);
            PageLook { page, glyphs: runs.iter().flat_map(run_glyphs).collect() }
        })
        .collect()
}

/// 글 토막(`get_page_text_layout_native`의 `runs` 하나)의 글자들.
fn run_glyphs(run: &serde_json::Value) -> Vec<(char, i32, i32)> {
    let num = |k: &str| run.get(k).and_then(serde_json::Value::as_f64).unwrap_or(0.0);
    let tenth = |v: f64| (v * 10.0).round() as i32;
    let xs = run.get("charX").and_then(|v| v.as_array()).map(Vec::as_slice).unwrap_or(&[]);
    let text = run.get("text").and_then(|v| v.as_str()).unwrap_or("");
    text.chars()
        .enumerate()
        .filter(|(_, c)| !c.is_whitespace())
        .map(|(i, c)| {
            let dx = xs.get(i).and_then(serde_json::Value::as_f64).unwrap_or(0.0);
            (c, tenth(num("x") + dx), tenth(num("y")))
        })
        .collect()
}

/// 저장본을 다시 연 모습 `got`이 `want`와 저장 검사의 여유(`LOOK_X`·`LOOK_Y`) 안에서 같은가.
pub(crate) fn looks_alike(got: &[PageLook], want: &[PageLook]) -> bool {
    first_look_diff(got, want).is_none()
}

/// 글자가 모두 그 줄 그 자리에 있는가. 가로만 반올림(`LOOK_X`)만큼 봐준다.
pub(crate) fn on_the_same_lines(got: &[PageLook], want: &[PageLook]) -> bool {
    look_diff(got, want, 0).is_none()
}

/// 두 쪽 모습이 처음 다른 쪽.
fn first_look_diff(got: &[PageLook], want: &[PageLook]) -> Option<u32> {
    look_diff(got, want, LOOK_Y)
}

/// `first_look_diff`와 같되 세로는 `look_y`만큼 봐준다.
fn look_diff(got: &[PageLook], want: &[PageLook], look_y: u32) -> Option<u32> {
    let same = |a: &PageLook, b: &PageLook| {
        a.page == b.page
            && a.glyphs.len() == b.glyphs.len()
            && a.glyphs.iter().zip(&b.glyphs).all(|(p, q)| {
                p.0 == q.0 && p.1.abs_diff(q.1) <= LOOK_X && p.2.abs_diff(q.2) <= look_y
            })
    };
    let at = got.iter().zip(want).position(|(a, b)| !same(a, b));
    let at = at.or_else(|| (got.len() != want.len()).then(|| got.len().min(want.len())))?;
    want.get(at).or(got.get(at)).map(|l| l.page)
}

/// `break_walk`의 비트: 이 문단에서 새 쪽·새 단이 시작한다(hwp 문단 머리의 나눔 비트와 같은 값).
pub const BREAK_PAGE: u8 = 0x04;
pub const BREAK_COLUMN: u8 = 0x08;

/// 본문 문단 하나의 쪽·단 나눔 표시(`BREAK_PAGE`·`BREAK_COLUMN`).
///
/// rhwp 모형은 같은 표시를 두 칸(`raw_break_type` 비트와 `column_type`)에 나눠 들고, 어느 쪽만 켜진 것도 저장할 때는 켜진
/// 것으로 쓴다. 그래서 둘을 합쳐 하나로 정돈한다. hwp 3.0에서 만들어 넣은 가짜 나눔(`page_break_synthesized`)은 저장되지
/// 않으므로 세지 않는다. 구역·다단 나눔(0x01·0x02)은 구역·단 정의가 있다는 표시일 뿐이라 보지 않는다.
pub fn para_breaks(p: &Paragraph) -> u8 {
    let mut b = p.raw_break_type & (BREAK_PAGE | BREAK_COLUMN);
    match p.column_type {
        ColumnBreakType::Page => b |= BREAK_PAGE,
        ColumnBreakType::Column => b |= BREAK_COLUMN,
        _ => {}
    }
    if p.page_break_synthesized {
        b &= !BREAK_PAGE;
    }
    b
}

/// 최상위 문단마다 쪽·단 나눔 표시를 문서 차례로. 칸 안 문단은 세지 않는다(칸 안에서는 쪽을 나누지 못한다).
pub fn break_walk(core: &DocumentCore) -> Vec<u8> {
    core.document().sections.iter().flat_map(|s| &s.paragraphs).map(para_breaks).collect()
}

/// 구역마다 한 줄: 용지 폭·높이·방향, 여백 일곱, 제본, 시작 쪽 번호, 감추기.
///
/// 보지 않는 것: 용지 속성의 원본 비트(`PageDef.attr`. 방향·제본은 풀어 낸 값으로 본다)와 rhwp 조판이 스스로 정하는 아래쪽
/// 허용치(`pagination_bottom_tolerance`, 파일에 없는 값). 각주 구분선, 쪽 테두리, 바탕쪽, 단은 아직 고칠 수 없어 보지 않는다.
pub fn page_walk(core: &DocumentCore) -> Vec<String> {
    core.document()
        .sections
        .iter()
        .map(|s| {
            let d = &s.section_def;
            let p = &d.page_def;
            format!(
                "용지 {}x{} 가로 {} 여백 {}/{}/{}/{}/{}/{}/{} 제본 {:?} 시작 {}/{} 감추기 {:?}",
                p.width,
                p.height,
                p.landscape,
                p.margin_left,
                p.margin_right,
                p.margin_top,
                p.margin_bottom,
                p.margin_header,
                p.margin_footer,
                p.margin_gutter,
                p.binding,
                d.page_num,
                d.page_num_type,
                [
                    d.hide_header,
                    d.hide_footer,
                    d.hide_master_page,
                    d.hide_border,
                    d.hide_fill,
                    d.first_page_border,
                    d.first_page_fill,
                    d.hide_empty_line,
                ],
            )
        })
        .collect()
}

/// 머리말·꼬리말·각주·미주·자동 번호·새 번호·쪽 번호 자리·쪽 감추기마다 한 줄을 문서 차례로: 놓인 문단(최상위 순번),
/// 종류와 속성, 안의 글(안의 표 칸 글까지). 본문 문단과 표 칸(재귀)에 있는 것, 그리고 머리말·각주 안에 든 것(쪽 번호
/// 따위)을 본다. 글상자(도형) 안은 `text_walk`와 같이 보지 않는다.
/// 자동 번호의 숫자(`number`·`assigned_number`)는 rhwp가 문서를 열 때 앞에서부터 다시 매기는 값이라 적지 않는다.
pub fn note_walk(core: &DocumentCore) -> Vec<String> {
    let mut out = Vec::new();
    for (si, section) in core.document().sections.iter().enumerate() {
        for (pi, para) in section.paragraphs.iter().enumerate() {
            notes_in_para(para, &format!("{si}:{pi}"), false, &mut out);
        }
    }
    out
}

// rhwp는 편집 중인 머리말·꼬리말의 쪽 번호·전체 쪽수·파일 이름을 표지 글자 하나로 들고 있다가, 저장할 때 앞의 둘은
// 자리표 공백과 자동 번호 컨트롤로, 파일 이름은 그때 파일 이름이 든 필드로 바꾼다(`lower_header_footer_field_markers`).
// 그래서 화면과 저장본을 다시 연 것을 같은 꼴로 정돈한다: 쪽 번호·전체 쪽수 표지는 공백과 자동 번호 한 줄로, 파일 이름
// 필드의 글은 표지 글자로.
const HF_PAGE: char = '\u{15}';
const HF_TOTAL: char = '\u{16}';
const HF_FILE: char = '\u{17}';

/// 머리말·꼬리말 문단의 정돈한 글(위 설명).
fn hf_text(p: &Paragraph) -> String {
    let mut chars: Vec<char> = p.text.chars().map(|c| if matches!(c, HF_PAGE | HF_TOTAL) { ' ' } else { c }).collect();
    let mut names: Vec<(usize, usize)> = p
        .field_ranges
        .iter()
        .filter(|r| {
            matches!(p.controls.get(r.control_idx), Some(Control::Field(f)) if f.field_type == FieldType::Path && f.command == "$F")
        })
        .map(|r| (r.start_char_idx, r.end_char_idx))
        .filter(|&(a, b)| a <= b && b <= chars.len())
        .collect();
    names.sort_unstable();
    for (a, b) in names.into_iter().rev() {
        chars.splice(a..b, [HF_FILE]);
    }
    chars.into_iter().collect()
}

fn auto_number_line(n: &AutoNumber) -> String {
    format!(
        "자동 번호 {:?} {} {} {:?}/{:?}/{:?}",
        n.number_type, n.format, n.superscript, n.user_symbol, n.prefix_char, n.suffix_char
    )
}

/// 문단 하나의 줄들. `hf`면 머리말·꼬리말의 문단이라 표지 글자도 자동 번호로 적는다.
fn notes_in_para(para: &Paragraph, at: &str, hf: bool, out: &mut Vec<String>) {
    // 각주·미주는 글 속 자리도 보이는 것이라 함께 적는다. 자리 셈은 그런 컨트롤이 있는 문단에서만 한다.
    let mut positions: Option<Vec<usize>> = None;
    let mut spot = |ci: usize| {
        let all = positions.get_or_insert_with(|| para.control_text_positions());
        all.get(ci).copied().unwrap_or(usize::MAX)
    };
    let mut markers = para
        .text
        .chars()
        .enumerate()
        .filter_map(|(i, c)| match c {
            HF_PAGE => Some((i, AutoNumberType::Page)),
            HF_TOTAL => Some((i, AutoNumberType::TotalPage)),
            _ => None,
        })
        .filter(|_| hf)
        .peekable();
    let marker_line = |kind| {
        let n = AutoNumber { number_type: kind, ..Default::default() };
        format!("{at} {} []", auto_number_line(&n))
    };
    for (ci, control) in para.controls.iter().enumerate() {
        // 저장할 때 표지의 컨트롤은 같은 자리까지의 컨트롤 뒤에 놓인다.
        while let Some((_, kind)) = markers.next_if(|(i, _)| *i < spot(ci)) {
            out.push(marker_line(kind));
        }
        let (line, inside): (String, &[Paragraph]) = match control {
            Control::Table(table) => {
                for cell in &table.cells {
                    for p in &cell.paragraphs {
                        notes_in_para(p, at, false, out);
                    }
                }
                continue;
            }
            Control::Header(h) => (format!("머리말 {:?}", h.apply_to), &h.paragraphs),
            Control::Footer(f) => (format!("꼬리말 {:?}", f.apply_to), &f.paragraphs),
            Control::Footnote(n) => (
                format!(
                    "각주 {} {}/{}/{} 자리 {}",
                    n.number, n.before_decoration_letter, n.after_decoration_letter, n.number_shape, spot(ci)
                ),
                &n.paragraphs,
            ),
            Control::Endnote(n) => (
                format!(
                    "미주 {} {}/{}/{} 자리 {}",
                    n.number, n.before_decoration_letter, n.after_decoration_letter, n.number_shape, spot(ci)
                ),
                &n.paragraphs,
            ),
            Control::AutoNumber(n) => (auto_number_line(n), &[]),
            Control::NewNumber(n) => (format!("새 번호 {:?} {}", n.number_type, n.number), &[]),
            Control::PageNumberPos(n) => (
                format!(
                    "쪽 번호 자리 {} {} {:?}/{:?}/{:?}/{:?}",
                    n.position, n.format, n.user_symbol, n.prefix_char, n.suffix_char, n.dash_char
                ),
                &[],
            ),
            Control::PageHide(n) => (
                format!(
                    "쪽 감추기 {:?}",
                    [n.hide_header, n.hide_footer, n.hide_master_page, n.hide_border, n.hide_fill, n.hide_page_num]
                ),
                &[],
            ),
            Control::PageNumCtrl(n) => (format!("번호 시작 쪽 {:?}", n.page_starts_on), &[]),
            _ => continue,
        };
        let inside_hf = matches!(control, Control::Header(_) | Control::Footer(_));
        let mut text = Vec::new();
        for p in inside {
            let own = text.len();
            walk_para(p, &mut text);
            if inside_hf {
                text[own] = hf_text(p);
            }
        }
        out.push(format!("{at} {line} {text:?}"));
        for p in inside {
            notes_in_para(p, at, inside_hf, out);
        }
    }
    for (_, kind) in markers {
        out.push(marker_line(kind));
    }
}

/// 보존본의 쪽 생김새가 화면과 처음 다른 곳.
fn first_layout_diff(core: &mut DocumentCore, want: &LayoutExpect) -> Option<VerifyFailure> {
    if let Some(index) = first_mismatch(&break_walk(core), &want.breaks) {
        return Some(VerifyFailure::Breaks { index });
    }
    if let Some(section) = first_mismatch(&page_walk(core), &want.pages) {
        return Some(VerifyFailure::Page { section: section as u32 });
    }
    if let Some(index) = first_mismatch(&note_walk(core), &want.notes) {
        return Some(VerifyFailure::Notes { index });
    }
    let names = ["화면 맞춤", "화면 여백", "화면 제목칸", "화면 쪽나눔", "화면 되풀이"];
    if let Some((index, what)) = first_look_diff_in_tables(&table_look_walk(core), &want.tables, names) {
        return Some(VerifyFailure::Tables { index, what });
    }
    first_look_diff(&look_walk(core, &want.refolded), &want.look).map(|page| VerifyFailure::Look { page })
}

/// 보존본의 머리말·꼬리말·각주·미주 안의 모양이 화면과 처음 다른 곳. 받은 파일에 처음부터 있던 깨진 참조는 저장 전 수에 들어 있다.
fn first_note_shape_diff(core: &DocumentCore, want: &LayoutExpect) -> Option<VerifyFailure> {
    if note_bad_refs(core) > want.note_bad_refs {
        return Some(VerifyFailure::NoteRefs);
    }
    first_mismatch(&note_format_walk(core), &want.note_shapes).map(|index| VerifyFailure::NoteFormat { index })
}

/// 보존본의 글상자 글이 화면과 처음 다른 곳.
fn first_box_diff(core: &DocumentCore, want: &LayoutExpect) -> Option<VerifyFailure> {
    first_mismatch(&box_walk(core), &want.boxes).map(|index| VerifyFailure::Boxes { index })
}

/// 한 문단 안에서 끝나는 누름틀(본문, 칸, 글상자. 재귀)마다 한 줄: 문단의 차례, 시작과 끝 글자, 든 글. 글은 같고 틀의 끝만 다른
/// 저장본은 문단 글만 견주면 드러나지 않는다.
pub fn slot_walk(core: &DocumentCore) -> Vec<String> {
    fn rec(paras: &[Paragraph], nth: &mut usize, out: &mut Vec<String>) {
        for p in paras {
            *nth += 1;
            let click = |r: &&FieldRange| matches!(p.controls.get(r.control_idx), Some(Control::Field(f)) if f.field_type == FieldType::ClickHere);
            let mut ranges: Vec<_> = p.field_ranges.iter().filter(click).collect();
            ranges.sort_by_key(|r| r.control_idx);
            for r in ranges {
                let (a, b) = (r.start_char_idx, r.end_char_idx);
                let text: String = p.text.chars().skip(a).take(b.saturating_sub(a)).collect();
                out.push(format!("{nth} {a}-{b} {text}"));
            }
            for c in &p.controls {
                match c {
                    Control::Table(t) => t.cells.iter().for_each(|c| rec(&c.paragraphs, nth, out)),
                    Control::Shape(s) => {
                        let boxes = (0..s.textbox_shape_count()).filter_map(|b| s.textbox_shape_at(b)?.drawing()?.text_box.as_ref());
                        boxes.for_each(|t| rec(&t.paragraphs, nth, out));
                    }
                    _ => {}
                }
            }
        }
    }
    let (mut nth, mut out) = (0, Vec::new());
    core.document().sections.iter().for_each(|s| rec(&s.paragraphs, &mut nth, &mut out));
    out
}

/// 보존본의 누름틀이 화면과 처음 다른 곳.
fn first_slot_diff(core: &DocumentCore, want: &LayoutExpect) -> Option<VerifyFailure> {
    first_mismatch(&slot_walk(core), &want.slots).map(|index| VerifyFailure::Slots { index })
}

/// 메모(본문, 칸, 글상자, 캡션, 머리말·꼬리말, 각주·미주, 숨은 설명. 재귀)마다 문서 차례로 한 줄: 걸린 문단(`구역:문단`, 안쪽이면
/// `/개체.그릇.문단`을 잇는다. 글을 품은 개체만 세므로 저장이 겹친 쪽 번호 컨트롤을 접어도 밀리지 않는다)과 시작·끝 글자, 쓴 이,
/// 명령(메모 모양, 번호, 단 때), 메모의 문단마다 컨트롤 수와 `format_walk`의 줄과 글(메모 안 표의 칸까지). 다른 문단에서 끝나는 메모는
/// 시작 자리만 적고, 끝나는 문단이 `끝` 줄을 따로 낸다.
///
/// 메모가 함께 감싼 각주·그림의 수(`inner_slot_count`)는 보지 않는다. 글 끝에 붙은 개체는 rhwp가 hwp로 쓸 때 메모 밖으로 내고, 개체만
/// 걸린 메모의 바로 앞에 글을 치면 두 형식 모두 그렇다. 걸린 글과 메모의 글은 그대로이므로 저장을 막지 않는다.
pub fn memo_walk(core: &DocumentCore) -> Vec<String> {
    fn note(values: &mut ShapeValues<'_>, paras: &[Paragraph], line: &mut String) {
        for p in paras {
            let _ = write!(line, "\n{} {} {:?}", p.controls.len(), values.line(p), p.text);
            for c in &p.controls {
                if let Control::Table(t) = c {
                    t.cells.iter().for_each(|c| note(values, &c.paragraphs, line));
                }
            }
        }
    }
    fn rec(values: &mut ShapeValues<'_>, at: &str, paras: &[Paragraph], out: &mut Vec<String>) {
        for (i, p) in paras.iter().enumerate() {
            let (at, mut nth) = (format!("{at}{i}"), 0);
            for (c, control) in p.controls.iter().enumerate() {
                match control {
                    Control::Field(f) if is_memo(f) => {
                        let mut line = format!("{at} {} {:?} {:?}", field_place(p, c), memo_author(f), f.command);
                        note(values, &f.memo_paragraphs, &mut line);
                        out.push(line);
                    }
                    _ => {
                        let lists = inside(control);
                        nth += usize::from(!lists.is_empty());
                        lists.into_iter().for_each(|(k, paras)| rec(values, &format!("{at}/{nth}.{k}."), paras, out));
                    }
                }
            }
            let ends = p.orphan_field_ends.iter().filter(|e| e.memo_index > 0);
            out.extend(ends.map(|e| format!("{at} 끝 {} {}", e.char_idx, e.memo_index)));
        }
    }
    let mut values = ShapeValues { core, chars: HashMap::new(), paras: HashMap::new() };
    let mut out = Vec::new();
    for (si, section) in core.document().sections.iter().enumerate() {
        rec(&mut values, &format!("{si}:"), &section.paragraphs, &mut out);
    }
    out
}

/// 컨트롤이 품은 그릇마다 (순번, 문단들). 캡션은 순번이 -1이다.
fn inside(c: &Control) -> Vec<(i32, &[Paragraph])> {
    fn caption(c: &Option<Caption>) -> Option<(i32, &[Paragraph])> {
        c.as_ref().map(|c| (-1, c.paragraphs.as_slice()))
    }
    match c {
        Control::Table(t) => (0..).zip(t.cells.iter().map(|c| c.paragraphs.as_slice())).chain(caption(&t.caption)).collect(),
        Control::Shape(s) => {
            let text = |k| Some((k as i32, s.textbox_shape_at(k)?.drawing()?.text_box.as_ref()?.paragraphs.as_slice()));
            (0..s.textbox_shape_count()).filter_map(text).chain(s.drawing().and_then(|d| caption(&d.caption))).collect()
        }
        Control::Picture(p) => caption(&p.caption).into_iter().collect(),
        Control::Header(h) => vec![(0, &h.paragraphs)],
        Control::Footer(h) => vec![(0, &h.paragraphs)],
        Control::Footnote(n) => vec![(0, &n.paragraphs)],
        Control::Endnote(n) => vec![(0, &n.paragraphs)],
        Control::HiddenComment(h) => vec![(0, &h.paragraphs)],
        _ => vec![],
    }
}

/// 컨트롤 `c`인 필드의 시작·끝 글자(`7-9`). 다른 문단에서 끝나면 시작만이다(`7-`).
fn field_place(p: &Paragraph, c: usize) -> String {
    match p.field_ranges.iter().find(|r| r.control_idx == c) {
        Some(r) => format!("{}-{}", r.start_char_idx, r.end_char_idx),
        None => format!("{}-", p.control_text_positions().get(c).copied().unwrap_or(0)),
    }
}

fn is_memo(f: &Field) -> bool {
    f.field_type == FieldType::Memo || f.command.starts_with("MEMO/")
}

/// 메모를 쓴 이. hwpx는 이름을 인자(`Author`)로 따로 적고, 그 인자가 없으면 명령의 여섯째 칸이다.
fn memo_author(f: &Field) -> String {
    let named = f.parameters.items.iter().find_map(|p| match p {
        Parameter::String { name: Some(name), value, .. } if name == "Author" => Some(value.as_str()),
        _ => None,
    });
    named.or_else(|| f.command.split('/').nth(5)).unwrap_or_default().to_string()
}

/// 보존본의 메모가 화면과 처음 다른 곳.
fn first_memo_diff(core: &DocumentCore, want: &LayoutExpect) -> Option<VerifyFailure> {
    first_mismatch(&memo_walk(core), &want.memos).map(|index| VerifyFailure::Memos { index })
}

/// 누름틀과 메모가 아닌 필드(링크, 책갈피, 날짜, 경로, 상호 참조 따위)마다 문서 차례로 한 줄: 걸린 문단(`memo_walk`와 같다), 시작·끝 글자,
/// 종류. 필드의 끝이 옮겨 가도 문단 글은 그대로라 앞의 견주기로는 보이지 않는다. 다른 문단에서 시작한 필드의 끝(메모의 끝 말고)은 `끝` 줄이다.
pub fn field_walk(core: &DocumentCore) -> Vec<String> {
    fn rec(at: &str, paras: &[Paragraph], out: &mut Vec<String>) {
        for (i, p) in paras.iter().enumerate() {
            let mut nth = 0;
            for (c, control) in p.controls.iter().enumerate() {
                match control {
                    Control::Field(f) if is_memo(f) || f.field_type == FieldType::ClickHere => {}
                    Control::Field(f) => out.push(format!("{at}{i} {} {:?}", field_place(p, c), f.field_type)),
                    _ => {
                        let lists = inside(control);
                        nth += usize::from(!lists.is_empty());
                        lists.into_iter().for_each(|(k, paras)| rec(&format!("{at}{i}/{nth}.{k}."), paras, out));
                    }
                }
            }
            let ends = p.orphan_field_ends.iter().filter(|e| e.memo_index == 0);
            out.extend(ends.map(|e| format!("{at}{i} 끝 {}", e.char_idx)));
        }
    }
    let mut out = Vec::new();
    core.document().sections.iter().enumerate().for_each(|(si, s)| rec(&format!("{si}:"), &s.paragraphs, &mut out));
    out
}

/// 보존본의 그 필드가 화면과 처음 다른 곳.
fn first_field_diff(core: &DocumentCore, want: &LayoutExpect) -> Option<VerifyFailure> {
    first_mismatch(&field_walk(core), &want.fields).map(|index| VerifyFailure::Fields { index })
}

/// 그림 하나의 지문: 참조한 묶음 바이트의 SHA-256. 묶음을 찾지 못하면 `None`.
pub type PictureHash = Option<[u8; 32]>;

/// 본문·표 칸(재귀) 문단의 `Control::Picture`마다 지문을 `text_walk`와 같은 순서로. 도형 안 그림은 세지 않는다.
pub fn picture_walk(core: &DocumentCore) -> Vec<PictureHash> {
    let doc = core.document();
    let mut out = Vec::new();
    for section in &doc.sections {
        for para in &section.paragraphs {
            pictures_in_para(&doc.bin_data_content, para, &mut out);
        }
    }
    out
}

fn pictures_in_para(contents: &[BinDataContent], para: &Paragraph, out: &mut Vec<PictureHash>) {
    for control in &para.controls {
        match control {
            Control::Picture(pic) => out.push(picture_hash(contents, pic.image_attr.bin_data_id)),
            Control::Table(table) => {
                for cell in &table.cells {
                    for p in &cell.paragraphs {
                        pictures_in_para(contents, p, out);
                    }
                }
            }
            _ => {}
        }
    }
}

/// rhwp `model::bin_data::content_index`와 같은 규칙: 먼저 1부터의 순번, 없으면 저장 id.
fn picture_hash(contents: &[BinDataContent], id: u16) -> PictureHash {
    let index = usize::from(id.checked_sub(1)?);
    let content = contents.get(index).or_else(|| contents.iter().find(|c| c.id == id))?;
    Some(Sha256::digest(content.data.load_shared()).into())
}

/// 테두리 한 변: (선 종류, 굵기 번호, 색).
pub type Side = (u8, u8, u32);

/// 표 칸 하나의 지도. 테두리·배경은 `border_fill_id`를 DocInfo에서 풀어 낸 값이다(번호가 아니다).
/// 높이(`common.height`)와 칸 `height`는 견주지 않는다. rhwp가 열 때 내용에 맞춰 다시 정하는 값이라(표본 hwp #687: 파일 282 → 연 값 46519)
/// 근거가 못 된다. 파일의 높이는 `verify_units`가 지킨다.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CellMap {
    pub row: u16,
    pub col: u16,
    pub row_span: u16,
    pub col_span: u16,
    pub width: u32,
    pub height: u32,
    /// 왼쪽, 오른쪽, 위, 아래.
    pub border: [Side; 4],
    /// 단색 배경색(0xRRGGBB 아래 24비트). 단색이 아니면 `None`.
    pub fill: Option<u32>,
    /// 칸 문단 글을 줄바꿈으로 이은 것.
    pub text: String,
    pub look: CellLook,
}

/// 칸 하나의 모양 값: 글의 세로 맞춤, 실제로 쓰는 안 여백(왼쪽, 오른쪽, 위, 아래. 칸 것이 없으면 표 것), 제목 칸.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CellLook {
    pub align: u8,
    pub pad: [i16; 4],
    pub header: bool,
}

/// 표 하나의 모양 값: 쪽 나눔, 제목 줄 되풀이, 칸마다의 값(모형 차례).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TableLook {
    pub split: u8,
    pub repeat: bool,
    pub cells: Vec<CellLook>,
}

/// 표 하나의 지도.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TableMap {
    /// 자리: 본문 표는 `구역:문단.컨트롤`, 칸 안 표는 바깥 자리 뒤에 `>칸순번:문단.컨트롤`을 잇는다.
    pub path: String,
    pub rows: u16,
    pub cols: u16,
    pub split: u8,
    pub repeat: bool,
    pub cells: Vec<CellMap>,
}

fn cell_look(table: &Table, cell: &Cell) -> CellLook {
    let side = |own: i16, all: i16| if cell.use_cell_padding_axis(own, all) { own } else { all };
    let (c, t) = (&cell.padding, &table.padding);
    CellLook {
        align: cell.vertical_align as u8,
        pad: [side(c.left, t.left), side(c.right, t.right), side(c.top, t.top), side(c.bottom, t.bottom)],
        header: cell.is_header,
    }
}

fn cell_map(core: &DocumentCore, table: &Table, cell: &Cell) -> CellMap {
    let fills = &core.document().doc_info.border_fills;
    let bf = usize::from(cell.border_fill_id).checked_sub(1).and_then(|i| fills.get(i));
    let side = |i: usize| bf.and_then(|b| b.borders.get(i)).map_or((0, 0, 0), |l| (l.line_type as u8, l.width, l.color));
    let fill = bf.and_then(|b| match (b.fill.fill_type, &b.fill.solid) {
        (rhwp::model::style::FillType::Solid, Some(s)) => Some(s.background_color & 0x00FF_FFFF),
        _ => None,
    });
    let text = cell.paragraphs.iter().map(|p| p.text.as_str()).collect::<Vec<_>>().join("\n");
    CellMap {
        row: cell.row,
        col: cell.col,
        row_span: cell.row_span,
        col_span: cell.col_span,
        width: cell.width,
        height: cell.height,
        border: [side(0), side(1), side(2), side(3)],
        fill,
        text,
        look: cell_look(table, cell),
    }
}

fn tables_in_para(core: &DocumentCore, para: &Paragraph, path: &str, out: &mut Vec<TableMap>) {
    for (ci, control) in para.controls.iter().enumerate() {
        let Control::Table(table) = control else { continue };
        let here = format!("{path}.{ci}");
        out.push(TableMap {
            path: here.clone(),
            rows: table.row_count,
            cols: table.col_count,
            split: table.page_break as u8,
            repeat: table.repeat_header,
            cells: table.cells.iter().map(|c| cell_map(core, table, c)).collect(),
        });
        for (k, cell) in table.cells.iter().enumerate() {
            for (pi, p) in cell.paragraphs.iter().enumerate() {
                tables_in_para(core, p, &format!("{here}>{k}:{pi}"), out);
            }
        }
    }
}

/// 본문·표 칸(재귀)의 표마다 지도를 문서 차례(바깥 표, 그 칸 안 표들, 다음 표)로. 범위는 `text_walk`와 같다.
pub fn table_walk(core: &DocumentCore) -> Vec<TableMap> {
    let mut out = Vec::new();
    for (si, section) in core.document().sections.iter().enumerate() {
        for (pi, para) in section.paragraphs.iter().enumerate() {
            tables_in_para(core, para, &format!("{si}:{pi}"), &mut out);
        }
    }
    out
}

/// 표마다의 모양 값. 차례와 범위는 `table_walk`와 같다.
pub fn table_look_walk(core: &DocumentCore) -> Vec<TableLook> {
    fn visit(para: &Paragraph, out: &mut Vec<TableLook>) {
        for control in &para.controls {
            let Control::Table(table) = control else { continue };
            let cells = table.cells.iter().map(|c| cell_look(table, c)).collect();
            out.push(TableLook { split: table.page_break as u8, repeat: table.repeat_header, cells });
            table.cells.iter().flat_map(|c| &c.paragraphs).for_each(|p| visit(p, out));
        }
    }
    let mut out = Vec::new();
    core.document().sections.iter().flat_map(|s| &s.paragraphs).for_each(|p| visit(p, &mut out));
    out
}

/// 표의 모양 값이 처음 다른 곳을 `(표 순번, 까닭)`으로. `names`는 맞춤·여백·제목칸·쪽나눔·되풀이의 차례다.
fn first_look_diff_in_tables(got: &[TableLook], want: &[TableLook], names: [&'static str; 5]) -> Option<(usize, &'static str)> {
    let [align, pad, header, split, repeat] = names;
    let cell = |a: &CellLook, b: &CellLook| {
        [(a.align != b.align, align), (a.pad != b.pad, pad), (a.header != b.header, header)].into_iter().find(|x| x.0)
    };
    for (i, (a, b)) in got.iter().zip(want).enumerate() {
        let table = [(a.split != b.split, split), (a.repeat != b.repeat, repeat)].into_iter().find(|x| x.0);
        if let Some((_, what)) = a.cells.iter().zip(&b.cells).find_map(|(a, b)| cell(a, b)).or(table) {
            return Some((i, what));
        }
    }
    None
}

/// 표 지도의 줄 투영: 어느 칸도 시작하지 않는 줄(위 칸이 모두 덮어 가로 금이 없는 숨은 줄)을 빼고 줄 번호·줄 수·
/// 줄 걸침을 다시 센다. 칸의 자리·너비·테두리·배경·글은 그대로다.
///
/// rhwp hwpx 쓰개는 그런 숨은 줄을 한컴이 읽는 표에서 빼고(실제 칸 경계만 투영) 원래 격자를 자기만 읽는 곁 항목
/// (`META-INF/rhwp-table-row-grids.json`)에 따로 적는다. 보존 병합은 O에 없던 그 항목을 넣지 않으므로(한컴이 버리는
/// rhwp 사설 정보), 저장본을 다시 열면 숨은 줄이 없는 투영 표가 된다. 숨은 줄은 칸 높이 말고는 보이는 것이 없고 칸
/// 높이는 견주지 않으므로, 견주기는 양쪽 다 투영으로 한다(M3e T9).
pub fn project_rows(t: &TableMap) -> TableMap {
    let starts: std::collections::BTreeSet<u16> = t.cells.iter().map(|c| c.row).collect();
    if starts.len() == usize::from(t.rows) {
        return t.clone();
    }
    let rank = |r: u16| starts.range(..r).count() as u16;
    let cells = t
        .cells
        .iter()
        .map(|c| {
            let end = c.row.saturating_add(c.row_span.max(1));
            CellMap { row: rank(c.row), row_span: rank(end) - rank(c.row), ..c.clone() }
        })
        .collect();
    TableMap { path: t.path.clone(), rows: starts.len() as u16, cells, ..*t }
}

/// 두 표 지도 열을 견줘 처음 다른 곳을 `(표 순번, 까닭)`으로. 같으면 `None`. 줄은 투영(`project_rows`)으로 견준다.
fn first_table_diff(got: &[TableMap], want: &[TableMap]) -> Option<(usize, &'static str)> {
    if got.len() != want.len() {
        return Some((got.len().min(want.len()), "수"));
    }
    for (i, (a, b)) in got.iter().zip(want).enumerate() {
        let (a, b) = (&project_rows(a), &project_rows(b));
        if (a.rows, a.cols, a.cells.len()) != (b.rows, b.cols, b.cells.len()) {
            return Some((i, "줄칸"));
        }
        for (x, y) in a.cells.iter().zip(&b.cells) {
            let what = if (x.row, x.col, x.row_span, x.col_span) != (y.row, y.col, y.row_span, y.col_span) {
                "칸자리"
            } else if x.width != y.width {
                "크기"
            } else if x.border != y.border {
                "테두리"
            } else if x.fill != y.fill {
                "배경"
            } else if x.text != y.text {
                "글"
            } else {
                continue;
            };
            return Some((i, what));
        }
    }
    let look = |t: &TableMap| TableLook { split: t.split, repeat: t.repeat, cells: t.cells.iter().map(|c| c.look).collect() };
    let (got, want): (Vec<_>, Vec<_>) = (got.iter().map(look).collect(), want.iter().map(look).collect());
    first_look_diff_in_tables(&got, &want, ["맞춤", "여백", "제목칸", "쪽나눔", "되풀이"])
}

/// 빛글이 문서를 여는 길: `DocEngine::open`과 저장 검증이 함께 쓴다(견주는 두 화면은 같은 길로 열려야 한다).
///
/// rhwp는 문서를 열 때와 그 뒤(사본 되살리기, 글자 모양 더하기)에 스타일을 다른 함수로 풀어, 위·아래 첨자의 크기(0.7배와
/// 0.64배)와 홀로 선 가운뎃소리·끝소리의 폭이 달라진다. 연 채로 두면 되돌리기 한 번이나 굵게 한 번에 첨자 있는 줄이 옆으로
/// 움직이고, 용지를 바꾼 문서는 그때부터 저장본의 모습과 달라 저장되지 않는다. 그런 글자가 있는 문서만 열자마자 뒤의 함수로 한
/// 번 더 푼다(첨자 0.64배는 rhwp가 한/글 2020·2024 인쇄와 견줘 고른 값이다). 그 문서는 여는 시간이 두 배쯤 든다.
///
/// hwpx에서 형광펜 뒤에 있는 필드는 rhwp가 자리를 밀어 읽는다. 여기서 바로잡고(`unpen`) 그런 문단이 있는 문서만 다시 조판한다. 걷힌
/// 안내문 뒤에 남은 표지도 여기서 당긴다(`unguide`. 두 형식 모두). 화면, 다시 연 저장본, R1, 저장 기준이 모두 이 함수로 열려야 한쪽만 바로잡히는 일이 없다. 제품 코드는 rhwp의 여는 함수를 바로 부르지
/// 않는다(`tests/pen_fields.rs`가 본다).
pub fn open_core(bytes: &[u8]) -> Result<DocumentCore, HwpError> {
    let mut core = DocumentCore::from_bytes(bytes)?;
    let moved = rhwp::parser::detect_format(bytes) == FileFormat::Hwpx && unpen(core.document_mut(), || rhwp::parser::parse_document(bytes).ok());
    let moved = unguide(core.document_mut()) || moved;
    if moved || resolved_twice(&core) {
        let doc = std::mem::take(core.document_mut());
        core.set_document(doc);
    }
    for p in core.document_mut().sections.iter_mut().flat_map(|s| &mut s.paragraphs).filter(|p| split_row(&p.line_segs)) {
        p.layout_float_band = true;
    }
    Ok(core)
}

/// 한 높이에 놓인 두 조각으로 갈린 줄이 있는가. 개체가 글 가운데 있으면 그 양쪽의 글이 이런 줄이 된다.
pub(crate) fn split_row(lines: &[LineSeg]) -> bool {
    let end = |l: &LineSeg| l.column_start.saturating_add(l.segment_width);
    lines.windows(2).any(|w| {
        w[0].vertical_pos == w[1].vertical_pos && w.iter().all(|l| l.segment_width > 0) && (w[1].column_start >= end(&w[0]) || w[0].column_start >= end(&w[1]))
    })
}

/// rhwp가 열 때와 뒤에 다르게 푸는 글자(첨자 모양, 조합하지 않은 첫가끝 가운뎃소리·끝소리)가 있는가.
fn resolved_twice(core: &DocumentCore) -> bool {
    let mark = |c: char| matches!(c, '\u{1160}'..='\u{11FF}' | '\u{D7B0}'..='\u{D7FF}');
    core.document().doc_info.char_shapes.iter().any(|c| c.superscript || c.subscript)
        || text_walk(core).iter().any(|t| t.contains(mark))
}

/// 바이트를 연다(`open_core`). 열지 못하거나 패닉하면 `None`.
fn open(bytes: &[u8]) -> Option<DocumentCore> {
    std::panic::catch_unwind(|| open_core(bytes)).ok()?.ok()
}

/// `VERIFY_SLOT`을 잡고 보존본 → R1 순서로 하나씩 열고 닫는다.
pub fn verify(
    preserved: &[u8],
    r1: &[u8],
    expected: &[String],
    expected_pictures: &[PictureHash],
    expected_shapes: &FormatExpect,
) -> Result<VerifyReport, VerifyFailure> {
    verify_with(preserved, r1, expected, expected_pictures, expected_shapes, |_| Vec::new(), |_| {})
}

/// `verify`와 같고, 다시 연 보존본이 견주기를 지나면 닫기 전에 `look`에도 보인다(큰 문서를 한 번 더 열지 않게). `look`은 검사의
/// 답을 바꾸지 못한다.
///
/// "받은 그대로" 규칙: 쪽 수가 R1과 다르면 구역마다 견주고, `received`(저장본의 구역마다의 쪽 수를 받아, 저장본에서 받은 그대로이고
/// R1에서는 고치기 전과 줄 배치만 다른 구역을 고른다)가 고른 구역의 쪽 수는 달라도 받는다. 고쳤다가 되돌리면 rhwp가 그 문단의 줄을 다시
/// 재어, 받은 파일에 적힌 줄과 다르면 화면과 R1의 쪽만 달라진다. 그 구역은 받은 파일의 것이므로 달라지게 한 것이 없다. 쪽 수 말고는 그대로
/// 본다(글, 그림, 참조, 서식, 표).
///
/// "줄만 다름" 규칙(`only_lines`): hwp 저장본은 새로 잰 줄을 그대로 적지 못할 때가 있다(rhwp의 표지가 남지 않고, 그림이 든 문단에서는
/// 줄을 뺀다: `hwp.rs`). 꽉 찬 쪽에서는 그것만으로 rhwp가 쪽을 다르게 나눈다. 저장본의 줄을 R1에 옮겨 놓고 다시 나눈 쪽 수가 구역마다
/// 저장본과 같으면 달라진 까닭이 줄뿐이므로 받는다.
pub(crate) fn verify_with(
    preserved: &[u8],
    r1: &[u8],
    expected: &[String],
    expected_pictures: &[PictureHash],
    expected_shapes: &FormatExpect,
    received: impl FnOnce(&[u32]) -> Vec<bool>,
    look: impl FnOnce(&mut DocumentCore),
) -> Result<VerifyReport, VerifyFailure> {
    let _slot = VERIFY_SLOT.lock().unwrap_or_else(|p| p.into_inner());
    let t = Instant::now();
    let (page_count, pages, preserved_tables, lines, layout_diff) = {
        let mut core = open(preserved).ok_or(VerifyFailure::DoesNotOpen)?;
        let got = text_walk(&core);
        if let Some(index) = first_mismatch(&got, expected) {
            return Err(VerifyFailure::Text { index });
        }
        if let Some(index) = first_mismatch(&picture_walk(&core), expected_pictures) {
            return Err(VerifyFailure::Pictures { index });
        }
        // 저장이 참조를 새로 깨뜨렸는가(받은 파일에 처음부터 있던 깨진 참조는 저장 전 수에 들어 있다).
        if format_bad_refs(&core) > expected_shapes.bad_refs {
            return Err(VerifyFailure::Refs);
        }
        if let Some(index) = first_mismatch(&format_walk(&core), &expected_shapes.lines) {
            return Err(VerifyFailure::Format { index });
        }
        look(&mut core);
        let layout = &expected_shapes.layout;
        let diff = first_layout_diff(&mut core, layout)
            .or_else(|| first_note_shape_diff(&core, layout))
            .or_else(|| first_box_diff(&core, layout))
            .or_else(|| first_slot_diff(&core, layout))
            .or_else(|| first_memo_diff(&core, layout))
            .or_else(|| first_field_diff(&core, layout));
        (core.page_count(), section_pages(&core), table_walk(&core), saved_lines(&core), diff)
    };
    let mut r1_core = open(r1).ok_or(VerifyFailure::DoesNotOpen)?;
    let (r1_page_count, r1_pages) = (r1_core.page_count(), section_pages(&r1_core));
    if let Some((index, what)) = first_table_diff(&preserved_tables, &table_walk(&r1_core)) {
        return Err(VerifyFailure::Tables { index, what });
    }
    let mut by_lines = false;
    if page_count != r1_page_count {
        let let_go = received(&pages);
        let same = |k: usize| pages[k] == r1_pages[k] || let_go.get(k) == Some(&true);
        let known = !pages.is_empty() && pages.len() == r1_pages.len();
        if known && !(0..pages.len()).all(same) {
            by_lines = only_lines(&mut r1_core, &lines, &pages);
        }
        if !known || !by_lines && !(0..pages.len()).all(same) {
            return Err(VerifyFailure::PageCount { preserved: page_count, r1: r1_page_count });
        }
    }
    // 쪽의 생김새는 맨 뒤에 본다: 앞의 까닭으로 거절되던 저장본은 까닭까지 그대로다.
    if let Some(e) = layout_diff {
        return Err(e);
    }
    let ms = t.elapsed().as_millis().min(u32::MAX as u128) as u32;
    Ok(VerifyReport { page_count, r1_page_count, by_lines, ms })
}

/// 구역마다, 모든 문단(칸과 개체 안까지, `unpen::list_mut`의 차례)의 줄.
type SavedLines = Vec<Vec<Vec<LineSeg>>>;

fn saved_lines(core: &DocumentCore) -> SavedLines {
    let of = |paras: &[Paragraph]| {
        let mut out = Vec::new();
        unpen::list_ref(paras, &mut |p| out.push(p.line_segs.clone()));
        out
    };
    core.document().sections.iter().map(|s| of(&s.paragraphs)).collect()
}

/// "줄만 다름" 규칙(`verify_with`). 한쪽에 줄이 없거나 두 줄이 같아야 한다: 크기나 자리가 다른 줄은 잘못 적은 것이므로 거절한다.
/// (R1에만 없는 줄은 손대지 않은 문단의 받은 줄이다. 그런 문단이 받은 그대로인지는 `unit_check`가 본다.) 받은 줄인가 잰 줄인가의 표지(비트 31)만 달라도 된다. `r1`은 고친 채로 둔다.
fn only_lines(r1: &mut DocumentCore, saved: &SavedLines, pages: &[u32]) -> bool {
    let same = |a: &LineSeg, b: &LineSeg| {
        let bare = |l: &LineSeg| LineSeg { tag: l.tag & !LineSeg::TAG_IMPLEMENTATION_PROPERTY, ..l.clone() };
        bare(a) == bare(b)
    };
    if saved.len() != r1.document().sections.len() {
        return false;
    }
    let mut fits = true;
    for (section, lines) in r1.document_mut().sections.iter_mut().zip(saved) {
        let mut lines = lines.iter();
        unpen::list_mut(&mut section.paragraphs, &mut |p| {
            let Some(l) = lines.next() else { return fits = false };
            fits &= l.is_empty() || p.line_segs.is_empty() || l.len() == p.line_segs.len() && l.iter().zip(&p.line_segs).all(|(a, b)| same(a, b));
            p.line_segs.clone_from(l);
        });
        fits &= lines.next().is_none();
    }
    fits && (0..saved.len()).all(|s| r1.refresh_section_native(s).is_ok()) && section_pages(r1) == pages
}

/// 구역마다의 쪽 수. 어느 구역의 쪽인지 읽지 못하면 비었다.
pub(super) fn section_pages(core: &DocumentCore) -> Vec<u32> {
    let mut out = vec![0; core.document().sections.len()];
    if out.len() == 1 {
        return vec![core.page_count()];
    }
    for page in 0..core.page_count() {
        let section = core.get_page_info_native(page).ok().and_then(|json| section_of(&json).ok());
        let Some(n) = section.and_then(|s| out.get_mut(s as usize)) else { return Vec::new() };
        *n += 1;
    }
    out
}

fn first_mismatch<T: PartialEq>(got: &[T], want: &[T]) -> Option<usize> {
    if let Some(i) = got.iter().zip(want).position(|(a, b)| a != b) {
        return Some(i);
    }
    (got.len() != want.len()).then(|| got.len().min(want.len()))
}

#[cfg(all(test, feature = "testkit"))]
mod line_tests {
    use super::*;
    use crate::testkit::e2e_pictures_fixture;

    fn core() -> DocumentCore {
        open(&e2e_pictures_fixture(false)).unwrap()
    }

    /// "줄만 다름" 규칙은 줄이 없거나 표지만 다르고, 그 줄로 다시 나눈 쪽 수가 저장본과 같을 때만 받는다.
    #[test]
    fn only_known_line_differences_are_let_go() {
        let lines = saved_lines(&core());
        let pages = section_pages(&core());
        let says = |lines: &SavedLines, pages: &[u32]| only_lines(&mut core(), lines, pages);
        assert!(says(&lines, &pages));
        // 줄이 빠지거나 표지만 다른 저장본.
        let with = |f: &dyn Fn(&mut Vec<LineSeg>)| {
            let mut x = lines.clone();
            f(&mut x[0][2]);
            x
        };
        assert!(says(&with(&|l| l.clear()), &pages));
        assert!(says(&with(&|l| l[0].tag ^= LineSeg::TAG_IMPLEMENTATION_PROPERTY), &pages));
        // 까닭이 줄이 아니다: 그 줄로 나누어도 저장본의 쪽 수가 되지 않는다.
        assert!(!says(&lines, &[pages[0] + 1]));
        assert!(!says(&with(&|l| l.clear()), &[pages[0] + 1]));
        // 잘못 적은 줄.
        assert!(!says(&with(&|l| l[0].line_height += 1), &pages));
        assert!(!says(&with(&|l| l[0].vertical_pos += 1), &pages));
        assert!(!says(&with(&|l| l[0].segment_width -= 1), &pages));
        assert!(!says(&with(&|l| l.extend_from_within(..)), &pages));
        // 문단이나 구역의 수가 다르다.
        let mut short = lines.clone();
        short[0].pop();
        assert!(!says(&short, &pages));
        let mut long = lines.clone();
        long[0].push(Vec::new());
        assert!(!says(&long, &pages));
        long = lines.clone();
        long.push(Vec::new());
        assert!(!says(&long, &pages));
    }
}
