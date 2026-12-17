//! 보존 저장본 검증(조사 2.6): 보존본이 열린다 / 보존본 쪽 수 = R1을 다시 연 쪽 수 / 문단 글 = 지금 문서.
//!
//! 다시 열기는 메모리를 문서 하나만큼 더 쓰므로 앱 전체에서 한 번에 하나(`VERIFY_SLOT`)만 하고,
//! 보존본을 열어 재고 닫은 뒤 R1을 연다(둘을 같이 들지 않는다).
//! 그림은 수와 참조 바이트의 SHA-256을 `picture_walk` 순서로 견준다(M3c T6).
//! 모양은 모양 번호가 아니라 풀어 낸 값(`format_walk`)을 견주고, 모양 참조가 개수 범위 안인지 본다(M3d T7).
//! 표는 보존본과 R1을 다시 연 `table_walk`(표 지도)를 견준다. 테두리·배경은 번호가 아니라 풀어 낸 값이다(M3e T1).

use std::collections::HashMap;
use std::sync::Mutex;
use std::time::Instant;

use sha2::{Digest, Sha256};

use rhwp::document_core::DocumentCore;
use rhwp::model::bin_data::BinDataContent;
use rhwp::model::control::Control;
use rhwp::model::paragraph::Paragraph;
use rhwp::model::style::{Alignment, CharShape, HeadType, LineSpacingType, ParaShape, UnderlineType};

/// 검증용 다시 열기 자리. 앱 전체에서 하나.
pub static VERIFY_SLOT: Mutex<()> = Mutex::new(());

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VerifyReport {
    /// 보존본을 다시 연 쪽 수.
    pub page_count: u32,
    /// R1을 다시 연 쪽 수.
    pub r1_page_count: u32,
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
    /// `index`번째 그림(`picture_walk` 순서)의 바이트 해시가 다름. 그림 수가 다르면 짧은 쪽 길이.
    Pictures { index: usize },
    /// `index`번째 문단(`format_walk` 순서)의 글자·문단 모양 값이나 스타일 이름이 다름. 문단 수가 다르면 짧은 쪽 길이.
    Format { index: usize },
    /// 문단·글자 구간·스타일·모양이 가리키는 모양 번호(글자·문단 모양, 스타일, 글꼴, 번호·글머리표)가 개수 범위 밖.
    Refs,
    /// `index`번째 표(`table_walk` 순서)의 지도가 R1과 다름. `what`은 `"수"`·`"줄칸"`·`"칸자리"`·`"크기"`·`"테두리"`·`"배경"`·`"글"`
    /// 가운데 하나다. 표 수가 다르면 `index`는 짧은 쪽 길이다.
    Tables { index: usize, what: &'static str },
    /// 병합한 단위의 나무 모양이 R1과 다름, hwp LIST_HEADER 문단 수 ≠ 실제 수, 레코드 level 열이 틀림.
    Structure { section: u32, unit: u32 },
    /// 고친 곳 밖의 바이트가 O와 다름(허용 필드·줄 배치 말고), 또는 잠긴 단위가 O가 아님.
    Outside { section: u32, unit: u32 },
}

pub use super::unit_check::verify_units;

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

/// 글자 모양 값 한 줄: `글꼴(한글)|크기|굵게|기울임|밑줄|색|자간(한글)|장평(한글)`.
fn char_line(core: &DocumentCore, cs: &CharShape) -> String {
    let font = core
        .document()
        .doc_info
        .font_faces
        .first()
        .and_then(|l| l.get(usize::from(cs.font_ids[0])))
        .map_or("", |f| f.name.as_str());
    format!(
        "{font}|{}|{}|{}|{}|#{:06x}|{}|{}",
        cs.base_size,
        cs.bold,
        cs.italic,
        !matches!(cs.underline_type, UnderlineType::None),
        cs.text_color & 0x00FF_FFFF,
        cs.spacings[0],
        cs.ratios[0],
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

/// 범위 밖 모양 참조의 수: 문단의 글자 모양·문단 모양·스타일, 구간의 글자 모양, 글자 모양의 글꼴 번호(언어마다.
/// 글꼴 목록이 빈 언어는 어떤 번호도 범위 밖이다), 스타일이 가리키는 문단·글자 모양, 머리가 번호·글머리표인 문단
/// 모양의 순번(1부터. 0은 없음, 개요는 보지 않는다). 받은 파일에 처음부터 있던 것도 세므로, 검증은 저장 전 수와 견준다.
pub fn format_bad_refs(core: &DocumentCore) -> usize {
    let info = &core.document().doc_info;
    let (n_char, n_para, n_style) = (info.char_shapes.len(), info.para_shapes.len(), info.styles.len());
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
    for_each_para(core, &mut |p| {
        bad += usize::from(usize::from(p.para_shape_id) >= n_para)
            + usize::from(usize::from(p.style_id) >= n_style)
            + p.char_shapes.iter().filter(|r| (r.char_shape_id as usize) >= n_char).count();
    });
    bad
}

/// 저장 검증이 견줄 모양 기대값: 저장 직전 모형의 `format_walk`와 범위 밖 참조 수.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FormatExpect {
    pub lines: Vec<String>,
    pub bad_refs: usize,
}

pub fn format_expect(core: &DocumentCore) -> FormatExpect {
    FormatExpect { lines: format_walk(core), bad_refs: format_bad_refs(core) }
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
}

/// 표 하나의 지도.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TableMap {
    /// 자리: 본문 표는 `구역:문단.컨트롤`, 칸 안 표는 바깥 자리 뒤에 `>칸순번:문단.컨트롤`을 잇는다.
    pub path: String,
    pub rows: u16,
    pub cols: u16,
    pub cells: Vec<CellMap>,
}

fn cell_map(core: &DocumentCore, cell: &rhwp::model::table::Cell) -> CellMap {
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
            cells: table.cells.iter().map(|c| cell_map(core, c)).collect(),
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
    TableMap { path: t.path.clone(), rows: starts.len() as u16, cols: t.cols, cells }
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
    None
}

/// 바이트를 rhwp로 연다. 열지 못하거나 패닉하면 `None`.
fn open(bytes: &[u8]) -> Option<DocumentCore> {
    std::panic::catch_unwind(|| DocumentCore::from_bytes(bytes)).ok()?.ok()
}

/// `VERIFY_SLOT`을 잡고 보존본 → R1 순서로 하나씩 열고 닫는다.
pub fn verify(
    preserved: &[u8],
    r1: &[u8],
    expected: &[String],
    expected_pictures: &[PictureHash],
    expected_shapes: &FormatExpect,
) -> Result<VerifyReport, VerifyFailure> {
    let _slot = VERIFY_SLOT.lock().unwrap_or_else(|p| p.into_inner());
    let t = Instant::now();
    let page_count = {
        let core = open(preserved).ok_or(VerifyFailure::DoesNotOpen)?;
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
        (core.page_count(), table_walk(&core))
    };
    let (page_count, preserved_tables) = page_count;
    let r1_core = open(r1).ok_or(VerifyFailure::DoesNotOpen)?;
    let r1_page_count = r1_core.page_count();
    if let Some((index, what)) = first_table_diff(&preserved_tables, &table_walk(&r1_core)) {
        return Err(VerifyFailure::Tables { index, what });
    }
    drop(r1_core);
    if page_count != r1_page_count {
        return Err(VerifyFailure::PageCount { preserved: page_count, r1: r1_page_count });
    }
    let ms = t.elapsed().as_millis().min(u32::MAX as u128) as u32;
    Ok(VerifyReport { page_count, r1_page_count, ms })
}

fn first_mismatch<T: PartialEq>(got: &[T], want: &[T]) -> Option<usize> {
    if let Some(i) = got.iter().zip(want).position(|(a, b)| a != b) {
        return Some(i);
    }
    (got.len() != want.len()).then(|| got.len().min(want.len()))
}
