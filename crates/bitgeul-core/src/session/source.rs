//! 문서의 원문 형식 갈래(첫 바퀴 C3, ODT는 F3). 한컴 문서(hwp·hwpx 등)는 지금 길을 그대로 부르고, 마크다운·ODT는
//! 원문 지도 위에서 고친 조각만 바꿔 끼운다(ODT의 길은 아래 "ODT" 절 머리 주석). 세션(`mod.rs`·`worker.rs`·`save.rs`)은 형식 갈래를 이 파일로 넘기는 줄만 가진다.
//!
//! 마크다운 문서의 길:
//! - 열기: 확장자(`.md`·`.markdown`, 대소문자 무시)로 고른다(rhwp의 형식 판별보다 앞). 원문 지도(`SourceMap`) →
//!   블록 → `DocEngine::from_marked_blocks`(문서 작업 스레드에서). 블록 하나 = 최상위 문단 하나. 지은 직후의 문단 글과
//!   글자 표시(굵게·링크 따위, W3 `engine/marks.rs`)를 블록마다 적어 두고(`base`), 지도가 고칠 수 있다고 한 조각 가운데
//!   글도 표시도 원문에서 읽은 것과 같은 것만 고칠 수 있다.
//!   지문·받은 원본 보관·바깥 변경 감지는 원문 md 바이트로 한다(엔진의 `original()`은 지은 hwpx 바이트라 쓰지 않는다).
//! - 편집: 엔진을 바꾸기 **전에** 묶음 전체를 본다(`check_edit`). 글 넣기·지우기·바꾸기·문단 나누기·합치기·종류 바꾸기는
//!   건드리는 문단이 모두 고칠 수 있는 조각이거나 새 문단이면 받고, 잠긴 조각이면 `PART_LOCKED`. 글자 모양은 굵게·기울임·
//!   취소선·코드만 받는다(W3). 다른 모양·그림·표 명령은 `MD_EDIT_UNSUPPORTED`. 표시가 든 문단은 고친 뒤의 글을 그 문단만
//!   적어 보고(`markdown::writable`, 저장과 같은 쓰기) 적을 수 없으면 `MD_EDIT_UNSUPPORTED`. 하나라도 거절이면 묶음 전체를 거절한다. 나누기·합치기는 제목·목록에 맞게 종류 명령을 끼워
//!   돌려준다(W2, `md_blocks.rs`).
//! - 저장: 지금 문단 글·표시·종류와 일지의 원본 번호(`journal().origin`)로 "블록마다의 문단 무리"를 만든다(원본 문단 하나와 그
//!   뒤의 새 문단들). 빈 문단은 마크다운에 없으므로 건너뛰고, 무리에서 원래와 글·표시·종류가 같은 문단(없으면 종류가 같은 첫
//!   문단, 없으면 첫 문단)이 그 조각이 되고 나머지는 그 앞뒤의 새 조각이 된다. 무리가 모두 비었거나 원본 문단이
//!   사라졌으면(합치기) 그 조각을 지운다. → `markdown::write_checked`(쓰기 + 검증) →
//!   단계 쓰기(다시 읽기 → 지문 확인 → 받은 원본 보관 → 바꿔 넣기 → 색인).
//!   쓰기 기준은 늘 연 원문 지도다: 엔진의 일지가 연 때의 문단 번호를 기준으로 하고 저장해도 다시 세지 않기 때문이다
//!   (한컴 문서가 늘 받은 원본에 병합하는 것과 같다). 고친 조각은 화면 글로 늘 같은 바이트가 나오므로, 지난 저장 뒤
//!   그대로인 조각은 다시 써도 바이트가 같다. 저장한 바이트의 새 지도는 `disk`에 두어 "바꿀 것이 없음"을 가린다.

use std::cell::OnceCell;
use std::collections::{BTreeMap, BTreeSet};
use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use sha2::{Digest, Sha256};

use crate::archive::archive_id;
use crate::engine::bare::{Place, Tie};
use crate::engine::looks::CharLook;
use crate::engine::journal::Origin;
use crate::engine::marks::only_marks;
use crate::engine::md_pic::{build_pic, BuildPic};
use crate::engine::md_table::MdTable;
use crate::engine::{BuildBlock, BuildCell, BuildTable, DocEngine, EngineError, Extras, Judge, ListPlace, ParaKind, SaveSnapshot};
use crate::fsio::{self, CommitError, DiskStamp, StageError};
use crate::markdown::{self, link_address, Block, FragKind, Grid, GridRow, LinkSpan, Mark, MdEdits, NewFrag, Pic, Rich, SourceMap, Span, VerifyFail};
use crate::odt::{self, OdtMap, SaveError as OdtSaveError};
use crate::protocol::{TABLE_MAX_COLS, BlockKind, ConvertNote, ConvertThing, DocBookmarks, DocFormat, DocSource, EditCmd, ErrorCode, FindMatch, HistorySource, PagePictures, SaveReason, SourceLine, TextPos};

use super::odt_blocks::Part;
use super::{md_blocks, md_cells, md_links, md_pics, md_toc, odt_blocks};
use super::save::{archive_guard, keep_version, relink_new_doc, ArchiveInfo, Dest, HistoryKept, SaveCtx, SaveDoc, SaveOutcome};

/// 문서의 원문 형식.
#[derive(Debug, Clone)]
pub(crate) enum SourceKind {
    /// hwp·hwpx·hwp3·hml: rhwp가 읽고 `preserve`가 병합한다(지금 길 그대로).
    Hancom,
    Markdown(Arc<MdDoc>),
    Odt(Arc<OdtDoc>),
}

/// 아직 형식을 정하지 않은 문서(열기 전)가 보는 값.
pub(crate) static HANCOM: SourceKind = SourceKind::Hancom;

impl SourceKind {
    /// 화면에 보일 형식. 한컴 문서는 엔진이 바이트로 판별한 것을 쓴다(`None`).
    pub(crate) fn format(&self) -> Option<DocFormat> {
        match self {
            SourceKind::Hancom => None,
            SourceKind::Markdown(_) => Some(DocFormat::Markdown),
            SourceKind::Odt(_) => Some(DocFormat::Odt),
        }
    }

    /// 지은 문서에 없어 따로 세는 문단 수. odt의 각주·글상자·머리글이고 원문 지도가 센다.
    pub(crate) fn unseen(&self) -> u32 {
        match self {
            SourceKind::Odt(odt) => u32::try_from(odt.body.map.unseen()).unwrap_or(u32::MAX),
            _ => 0,
        }
    }

    /// 열린 형식을 한 번 적어 두는 칸(작업 스레드의 `SaveSide`).
    pub(crate) fn cell() -> OnceCell<SourceKind> {
        OnceCell::new()
    }
}

/// 열린 마크다운 문서 하나.
#[derive(Debug)]
pub(crate) struct MdDoc {
    /// 연 원문의 지도(쓰기 기준).
    pub map: Arc<SourceMap>,
    /// 블록마다 `map.spans` 안의 조각 자리.
    pub(super) frags: Vec<usize>,
    /// 블록마다 문단 종류.
    pub(super) kinds: Vec<ParaKind>,
    /// 블록마다 지은 직후의 문단 글과 표시(링크 번호는 `links`의 것이다).
    base: Vec<Rich>,
    /// 블록마다 잠김.
    pub(super) locked: Vec<bool>,
    /// 표인 블록마다 지은 직후의 모습. 잠긴 표에는 없다.
    pub(super) tables: BTreeMap<usize, MdBase>,
    /// 그림으로 보인 블록마다(잠긴 것도) 지은 직후의 그림 번호(`engine/md_pic.rs`).
    pub(super) pics: BTreeMap<usize, u16>,
    /// 그 가운데 문서 폴더 밖에서 읽은 것.
    outside: BTreeSet<usize>,
    /// 링크 표: 원문의 것(`map.links`) 뒤에 새로 건 것을 잇는다. 더하기만 하므로 번호는 문서를 닫을 때까지 같다. 끝 잠금.
    links: Mutex<Arc<Vec<String>>>,
    /// 열 때 그림을 찾은 폴더.
    folder: Option<PathBuf>,
    /// 새 그림의 파일 이름. 끝 잠금.
    pub(super) placed: Mutex<md_pics::Placed>,
    /// 마지막으로 읽거나 쓴 바이트의 지도(바꿀 것이 없는지 가린다). 끝 잠금(다른 잠금을 쥔 채 잡지 않는다).
    disk: Mutex<Arc<SourceMap>>,
}

/// 고칠 수 있는 원문의 표 하나.
#[derive(Debug)]
pub(super) struct MdBase {
    /// 지은 직후의 모습.
    pub grid: Grid,
    /// 칸(줄 차례)마다 잠김.
    pub locked: Vec<bool>,
}

/// 화면의 표를 저장할 모습으로. `cols`는 원본 표의 세로줄 수다(새 표면 None). 줄이나 세로줄의 원본은 거기 남은 칸으로 안다.
pub(super) fn grid_of(t: &MdTable, cols: Option<usize>) -> Grid {
    let n = t.cols;
    let from = |i: usize| cols.and_then(|c| t.cells[i].0.map(|o| (o as usize / c, o as usize % c)));
    let rows = t.cells.len() / n;
    let col = |c: usize| (0..rows).find_map(|r| from(r * n + c)).map(|f| f.1);
    let row = |r: usize| GridRow {
        from: (0..n).find_map(|c| from(r * n + c)).map(|f| f.0),
        cells: t.cells[r * n..(r + 1) * n].iter().map(|c| c.1.clone()).collect(),
    };
    Grid { cols: (0..n).map(|c| (col(c), t.aligns[c])).collect(), rows: (0..rows).map(row).collect() }
}

impl MdDoc {
    /// 다른 폴더에 쓰는 글(`map`)이 가리키는 받은 그림을 그 옆에 함께 둔다. 문서가 지금 있는 폴더가 `here`다.
    fn carry(&self, beside: &mut md_pics::Beside, map: &SourceMap, here: Option<PathBuf>, target: &Path, again: bool) {
        let folders: Vec<PathBuf> = self.folder.iter().cloned().chain(here).collect();
        let to = target.parent().unwrap_or(Path::new(""));
        if folders.iter().any(|f| f != to) {
            beside.carry(&map.image_addresses(), &folders, to, again);
        }
    }

    /// 지금의 링크 표.
    pub(super) fn links(&self) -> Arc<Vec<String>> {
        self.links.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    /// 글자에 표시가 없는 링크: 읽지 못해 잠긴 문단과 칸(인용, 참조식, 각주 따위)과 글로만 보인 표의 것. 화면에서 자리를 모르는 것은 수만 센다.
    pub(super) fn hidden_links(&self, engine: &DocEngine) -> (Vec<Tie>, u32) {
        let (mut found, mut dead) = (Vec::new(), 0);
        let table = self.links();
        for (para, shown) in (0..).zip(engine.para_riches()) {
            let Ok(Some(b)) = engine.orig_para(0, para) else { continue };
            let Some(b) = self.map.block_list().get(b as usize) else { continue };
            let mut add = |cell: Option<usize>, known: bool, at: usize, links: &[LinkSpan]| {
                for (from, to, address) in links {
                    if known && from < to {
                        let place = Place { para: para as usize, cell: cell.map(|c| (c, 0)) };
                        found.push((place, at + *from as usize, at + *to as usize, address.clone()));
                    } else {
                        dead += 1;
                    }
                }
            };
            let Some(t) = &b.table else {
                add(None, b.pic.is_none() && shown.text == b.text, 0, &b.links);
                continue;
            };
            let of = |o: usize| t.rows.get(o / t.aligns.len()).and_then(|r| r.cells.get(o % t.aligns.len()));
            if let Some(now) = engine.md_table(para) {
                for (i, (from, rich)) in now.cells.iter().enumerate() {
                    if let Some(cell) = from.and_then(|o| of(o as usize)) {
                        add(Some(i), rich.text == cell.text, 0, &cell.links);
                    }
                }
                continue;
            }
            // 글로 보인 표에서는 고칠 수 있던 칸의 링크에도 표시가 없다.
            let known = shown.text == table_text(t);
            let mut at = 0;
            for r in &t.rows {
                for (i, cell) in r.cells.iter().enumerate() {
                    at += if i > 0 { CELL_GAP.len() } else { 0 };
                    add(None, known, at, &cell.links);
                    add(None, known, at, &marked_links(&cell.runs, &table));
                    at += cell.text.chars().count();
                }
                at += 1;
            }
        }
        (found, dead)
    }

    /// 이 원문(`](주소 "제목")`)의 번호(1부터). 없으면 표에 더한다. 표가 가득 찼으면 `None`.
    pub(super) fn link_number(&self, tail: String) -> Option<u16> {
        let mut links = self.links.lock().unwrap_or_else(|e| e.into_inner());
        let at = links.iter().position(|l| *l == tail).unwrap_or_else(|| {
            Arc::make_mut(&mut links).push(tail);
            links.len() - 1
        });
        u16::try_from(at + 1).ok()
    }

    /// 문단이 태그나 그림이 든 원문의 제목이면 그것을 뺀 글. 그런 제목은 잠겨 있어 연 그대로다.
    pub(super) fn bare_head(&self, engine: &DocEngine, para: u32) -> Option<&markdown::map::BareHead> {
        match engine.journal().origin(0, para, &[]) {
            Origin::Orig { para: b, cell } if cell.is_empty() && self.locked.get(b as usize) == Some(&true) => self.map.bare_head(b as usize),
            _ => None,
        }
    }

    fn disk(&self) -> Arc<SourceMap> {
        self.disk.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    fn set_disk(&self, map: SourceMap) {
        *self.disk.lock().unwrap_or_else(|e| e.into_inner()) = Arc::new(map);
    }
}

/// 이름(파일 이름·경로)의 확장자가 마크다운인가.
pub(crate) fn wants_markdown(name: &OsStr) -> bool {
    Path::new(name)
        .extension()
        .and_then(OsStr::to_str)
        .is_some_and(|e| e.eq_ignore_ascii_case("md") || e.eq_ignore_ascii_case("markdown"))
}

/// 칸 안 여백과 테두리에 드는 너비(HU)와, 글자 반 칸의 너비(본문 11pt의 반).
const CELL_PAD_HU: usize = 1_400;
const HALF_HU: usize = 560;

/// 원문의 표를 짓는 표로. 마크다운에는 너비가 없으므로 세로줄마다 가장 긴 글에 맞춘다(넘치면 짓는 쪽이 줄인다).
fn build_table(t: &markdown::Table) -> BuildTable {
    let cols = t.aligns.len();
    let wide = |c: usize| t.rows.iter().flat_map(|r| r.cells[c].text.split('\n')).map(markdown::columns).max().unwrap_or(0).max(4);
    let cells = t.rows.iter().enumerate().flat_map(|(r, row)| {
        row.cells.iter().zip(&t.aligns).enumerate().map(move |(c, (cell, align))| BuildCell {
            row: r as u16,
            col: c as u16,
            row_span: 1,
            col_span: 1,
            paras: vec![BuildBlock::Para { text: cell.text.clone() }],
            runs: cell.runs.clone(),
            align: *align,
        })
    });
    BuildTable {
        rows: t.rows.len() as u16,
        cols: cols as u16,
        widths: (0..cols).map(|c| (CELL_PAD_HU + HALF_HU * wide(c)) as u32).collect(),
        cells: cells.collect(),
        marked: true,
    }
}

/// 표로 짓는 한도. 넘는 표는 글로만 보인다(칸이 많으면 화면을 짜는 데 오래 걸린다, ODT의 표와 같다).
const MAX_COLS: usize = TABLE_MAX_COLS as usize;
const MAX_CELLS: usize = 5_000;

/// 표마다 진짜 표로 지을 수 있는가: 앞에서부터 세어 칸이 `MAX_CELLS`를 넘기는 표부터는 글로 보인다.
fn tables_fit(blocks: &[Block]) -> Vec<bool> {
    let mut room = MAX_CELLS;
    let fits = blocks.iter().map(|b| {
        let Some(t) = &b.table else { return false };
        let n = t.aligns.len() * t.rows.len();
        let ok = t.aligns.len() <= MAX_COLS && n <= room;
        room -= if ok { n } else { 0 };
        ok
    });
    fits.collect()
}

/// 표로 짓지 않는 표의 칸 사이.
const CELL_GAP: &str = " | ";

/// 표로 짓지 않는 표의 글: 줄마다 칸 사이에 [`CELL_GAP`].
fn table_text(t: &markdown::Table) -> String {
    let row = |r: &markdown::table::Row| r.cells.iter().map(|c| c.text.replace('\n', " ")).collect::<Vec<_>>().join(CELL_GAP);
    t.rows.iter().map(row).collect::<Vec<_>>().join("\n")
}

/// 모양 구간에 든 링크. `table`은 문서의 링크 표다.
fn marked_links(runs: &[(u32, Mark)], table: &[String]) -> Vec<LinkSpan> {
    let mut out: Vec<LinkSpan> = Vec::new();
    let (mut at, mut last) = (0, 0);
    for (n, m) in runs {
        match out.last_mut().filter(|_| m.link == last) {
            Some(l) if last > 0 => l.1 = at + n,
            _ => out.extend(m.link.checked_sub(1).and_then(|i| link_address(table.get(usize::from(i))?)).map(|a| (at, at + n, a))),
        }
        (at, last) = (at + n, m.link);
    }
    out
}

/// 지도의 블록 하나를 짓는 블록으로. 목록 안 문단은 목록 들여쓰기로, 목록 안 표의 줄·HTML·머리말·원문 조각은 잠긴 글로 보인다. `table`: 표를 진짜 표로 짓는가.
fn build_block(b: &Block, table: bool) -> BuildBlock {
    let text = b.text.clone();
    let depth = b.depth.saturating_sub(1);
    match &b.kind {
        FragKind::Heading { level, .. } => BuildBlock::Heading { level: *level, text },
        FragKind::Para if b.depth == 0 => BuildBlock::Para { text },
        FragKind::Para => BuildBlock::ListPara { depth, text },
        FragKind::ListItemPara { marker } => {
            BuildBlock::ListItem { depth, ordered: marker.starts_with(|c: char| c.is_ascii_digit()), text }
        }
        FragKind::CodeBlock => BuildBlock::Code { text },
        FragKind::Rule => BuildBlock::Locked { text: "―――".to_string() },
        FragKind::Table => match &b.table {
            Some(t) if table => BuildBlock::Table(build_table(t)),
            Some(t) => BuildBlock::Locked { text: table_text(t) },
            None => BuildBlock::Locked { text },
        },
        FragKind::TableRow | FragKind::Html | FragKind::FrontMatter | FragKind::Raw => BuildBlock::Locked { text },
    }
}

/// 그림 문단을 짓는 블록. 보일 수 있으면 글이 빈 문단(그림은 짓는 쪽이 놓는다), 없으면 경로를 적은 잠긴 글. 그림 문단이 아니면 None.
fn build_pic_block(b: &Block, shown: bool) -> Option<BuildBlock> {
    let pic = b.pic.as_ref()?;
    if !shown {
        let alt = if pic.alt.is_empty() { String::new() } else { format!("{} ", pic.alt) };
        return Some(BuildBlock::Locked { text: format!("[그림] {alt}({})", pic.path) });
    }
    Some(match build_block(&Block { text: String::new(), ..b.clone() }, false) {
        BuildBlock::Locked { .. } => BuildBlock::Para { text: String::new() },
        block => block,
    })
}

/// 블록의 목록 자리: 겹 깊이와, 번호 항목이면 원문 기호의 번호와 뒤 글자(화면 번호가 원문 첫 번호에서 이어진다).
fn list_place(b: &Block) -> ListPlace {
    let number = match &b.kind {
        FragKind::ListItemPara { marker } => {
            let digits = marker.trim_end_matches(['.', ')']);
            digits.parse().ok().zip(marker[digits.len()..].chars().next())
        }
        _ => None,
    };
    ListPlace { depth: b.depth, number }
}

/// 열 때 고르는 형식 갈래(확장자로).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum OpenAs {
    Hancom,
    Markdown,
    Odt,
}

/// 이름(파일 이름·경로)의 확장자로 형식 갈래를 고른다(rhwp의 형식 판별보다 앞).
pub(crate) fn open_as(name: &OsStr) -> OpenAs {
    if wants_markdown(name) {
        OpenAs::Markdown
    } else if wants_odt(name) {
        OpenAs::Odt
    } else {
        OpenAs::Hancom
    }
}

/// 이미 연 문서의 형식으로 그 지난 모습을 여는 길.
pub(crate) fn open_as_format(format: DocFormat) -> OpenAs {
    match format {
        DocFormat::Markdown => OpenAs::Markdown,
        DocFormat::Odt => OpenAs::Odt,
        _ => OpenAs::Hancom,
    }
}

/// 받은 바이트로 엔진을 연다. 한컴 문서는 지금 길(`DocEngine::open_owned`) 그대로.
/// 마크다운: UTF-8이 아니면 `NOT_UTF8`, 너무 크면 `TOO_LARGE`, 짓기 실패는 `EDIT_FAILED`.
/// ODT: `OdtMap::parse`의 거절(`ODT_ENCRYPTED`·`CORRUPT`·`TOO_LARGE`·`UNSUPPORTED_FORMAT`) 그대로.
/// `folder`: 문서가 있는 폴더(마크다운의 그림을 여기서 찾는다). 모르면 그림은 경로를 적은 글로 보인다.
pub(crate) fn open(kind: OpenAs, bytes: Vec<u8>, folder: Option<&Path>) -> Result<(DocEngine, SourceKind), EngineError> {
    match kind {
        OpenAs::Hancom => {
            // 원본 바이트는 엔진이 들고 있는다(저장의 보존 병합·보관함).
            let owned: Arc<[u8]> = Arc::from(bytes);
            return DocEngine::open_owned(owned).map(|e| (e, SourceKind::Hancom));
        }
        OpenAs::Odt => return open_odt(bytes),
        OpenAs::Markdown => {}
    }
    let map = SourceMap::parse(&bytes).map_err(|code| EngineError::new(code, "마크다운 원문 지도"))?;
    drop(bytes);
    let blocks = map.blocks();
    let fits = tables_fit(&blocks);
    let (shown, outside) = md_pics::load(&blocks, folder);
    let build: Vec<BuildBlock> = blocks.iter().zip(&fits).enumerate().map(|(i, (b, t))| build_pic_block(b, shown.contains_key(&i)).unwrap_or_else(|| build_block(b, *t))).collect();
    let runs: Vec<_> = blocks.iter().map(|b| b.runs.clone()).collect();
    let quote = |b: &Block| match map.spans.get(b.frag) {
        Some(Span::Frag(f)) => f.prefix.matches('>').count(),
        _ => 0,
    };
    let quotes = blocks.iter().map(quote).enumerate().filter(|q| q.1 > 0).map(|(i, n)| (i, n.min(255) as u8)).collect();
    let (mut engine, links) =
        DocEngine::from_marked_blocks(&build, &runs, &Extras { pics: shown, quotes, ..Extras::default() }).map_err(|code| EngineError::new(code, "마크다운 문서 짓기"))?;
    if links.len() != blocks.len() || links.iter().enumerate().any(|(i, l)| l.block != i || l.para as usize != i) {
        return Err(EngineError::new(ErrorCode::EditFailed, "블록과 문단 대응이 어긋남"));
    }
    engine.set_markdown();
    engine.set_list_places(blocks.iter().map(list_place).collect());
    let mut texts = engine.para_riches().into_iter();
    let mut base = Vec::with_capacity(blocks.len());
    let mut locked = Vec::with_capacity(blocks.len());
    let mut tables = BTreeMap::new();
    let mut pics = BTreeMap::new();
    for (i, b) in blocks.iter().enumerate() {
        let text = texts.next().unwrap_or_default();
        if let (Some(t), true) = (&b.table, fits[i]) {
            let sound = matches!(map.spans.get(b.frag), Some(Span::Frag(f)) if f.editable);
            let grid = engine.md_table(i as u32).filter(|_| sound).map(|g| grid_of(&g, Some(t.aligns.len())));
            let cells = || t.rows.iter().flat_map(|r| &r.cells);
            // 화면에서 되읽은 모습이 원문 것과 같아야 저장이 견줄 수 있다. 읽지 못한 칸은 그 칸만 잠근다.
            let same = |g: &Grid| {
                g.cols == t.grid().cols
                    && g.rows.iter().flat_map(|r| &r.cells).zip(cells()).all(|(now, was)| !was.editable || *now == was.rich())
            };
            let table = grid.filter(same).map(|grid| MdBase { grid, locked: cells().map(|c| !c.editable).collect() });
            locked.push(table.is_none());
            table.map(|t| tables.insert(i, t));
            base.push(text);
            continue;
        }
        if b.pic.is_some() {
            // 그림은 지울 수만 있다. 보이지 못한 그림은 잠근다.
            let bin = engine.md_picture(i as u32);
            locked.push(bin.is_none() || !matches!(map.spans.get(b.frag), Some(Span::Frag(f)) if f.editable));
            bin.map(|n| pics.insert(i, n));
            base.push(text);
            continue;
        }
        let editable = match map.spans.get(b.frag) {
            Some(Span::Frag(f)) => {
                f.editable
                    && matches!(f.kind, FragKind::Heading { .. } | FragKind::Para | FragKind::ListItemPara { .. })
            }
            _ => false,
        };
        // 화면에서 되읽은 글과 표시가 원문 것과 그대로 같을 때만 고칠 수 있다(다르면 저장이 맞출 수 없다).
        locked.push(!(editable && text == b.rich()));
        base.push(text);
    }
    let frags = blocks.iter().map(|b| b.frag).collect();
    let links = Mutex::new(Arc::new(map.links().to_vec()));
    let map = Arc::new(map);
    let kinds = build.iter().map(BuildBlock::kind).collect();
    let folder = folder.map(Path::to_path_buf);
    let doc = MdDoc { map: map.clone(), frags, kinds, base, locked, tables, pics, outside, links, folder, placed: Mutex::default(), disk: Mutex::new(map) };
    Ok((engine, SourceKind::Markdown(Arc::new(doc))))
}

// ───────────────────────── 편집 거절 ─────────────────────────

/// 문단 하나가 고칠 수 있는가(고칠 수 있는 조각이거나 새 문단).
fn para_states(md: &MdDoc, engine: &DocEngine) -> Vec<bool> {
    let free = |b: u32| -> bool {
        let b = b as usize;
        if md.frags.is_empty() {
            // 빈 문서: 지은 빈 문단 하나에 쓰면 맨 앞에 새 조각이 된다.
            return b == 0;
        }
        md.locked.get(b).is_some_and(|l| !l)
    };
    // 표나 그림이 든 문단에는 글을 칠 수 없다. 칸은 따로 본다(`md_cells.rs`).
    let mut states: Vec<bool> = match engine.journal().section(0) {
        None => (0..md.frags.len().max(1) as u32).map(free).collect(),
        Some(map) => map.iter().map(|o| o.is_none_or(free)).collect(),
    };
    states.iter_mut().zip(0..).for_each(|(s, p)| *s = *s && !engine.has_table(p) && !engine.has_picture(p));
    states
}

pub(super) fn unsupported() -> EngineError {
    EngineError::new(ErrorCode::MdEditUnsupported, "마크다운으로 적을 수 없는 고침")
}

/// 범위 `a..=b`의 문단이 모두 고칠 수 있는지. 자리가 맞지 않으면(구역·범위 밖·거꾸로) `None` — 엔진이 거절하게 둔다.
fn need(states: &[bool], a: &TextPos, b: &TextPos) -> Option<Result<(), EngineError>> {
    need_but(states, a, b, |_| false)
}

/// `need`와 같되 `skip`인 문단은 있어도 된다.
fn need_but(states: &[bool], a: &TextPos, b: &TextPos, skip: impl Fn(u32) -> bool) -> Option<Result<(), EngineError>> {
    if a.section != 0 || b.section != 0 || b.para < a.para || b.para as usize >= states.len() {
        return None;
    }
    if !a.cell.is_empty() || !b.cell.is_empty() {
        return Some(Err(EngineError::part_locked(a.section, a.para)));
    }
    match (a.para..=b.para).find(|p| !states[*p as usize] && !skip(*p)) {
        Some(p) => Some(Err(EngineError::part_locked(0, p))),
        None => Some(Ok(())),
    }
}

/// 편집 묶음을 엔진에 넣기 전에 본다(마크다운·ODT). 마크다운에 적을 수 없는 모양·그림·표 명령은 `MD_EDIT_UNSUPPORTED`, 잠긴 조각을 건드리면
/// `PART_LOCKED`. 종류 바꾸기(`SetBlockKind`)는 마크다운과 ODT만 받는다(ODT는 제목으로 바꾸지 않는다). 엔진에 넣을 묶음을 돌려준다(나누기·합치기는 종류 명령이
/// 끼워진다, 마크다운은 `md_blocks::expand`, ODT는 `odt_blocks::expand`).
pub(crate) fn check_edit(kind: &SourceKind, engine: &DocEngine, cmds: Vec<EditCmd>) -> Result<Vec<EditCmd>, EngineError> {
    let md = match kind {
        SourceKind::Hancom if cmds.iter().any(|c| matches!(c, EditCmd::SetBlockKind { .. })) => {
            return Err(EngineError::new(ErrorCode::BadArgs, "문단 종류는 마크다운에서만 바꾼다"));
        }
        SourceKind::Hancom => return Ok(cmds),
        SourceKind::Odt(odt) => return odt_blocks::expand(odt, engine, cmds),
        SourceKind::Markdown(md) => md,
    };
    if let [EditCmd::MakeToc { at, depth, refresh }] = &cmds[..] {
        return md_toc::expand(md, engine, at, *depth, *refresh);
    }
    if cmds.iter().any(crate::engine::table::is_table_cmd) {
        return md_cells::check_table(md, engine, &cmds).map(|()| cmds);
    }
    if cmds.iter().any(crate::engine::picture::is_picture_cmd) {
        return md_pics::expand(md, engine, &cmds);
    }
    // 표 칸에서는 Enter가 칸 안의 줄 나눔(`<br>`)이고 정렬은 세로줄 전체의 것이다.
    let cmds = md_links::spell(md, engine, md_cells::spell(engine, cmds))?;
    let text_cmd = |c: &EditCmd| {
        matches!(
            c,
            EditCmd::InsertText { .. }
                | EditCmd::DeleteRange { .. }
                | EditCmd::SplitParagraph { .. }
                | EditCmd::JoinWithPrevious { .. }
                | EditCmd::ReplaceRange { .. }
                | EditCmd::SetBlockKind { .. }
        ) || matches!(c, EditCmd::FormatChars { props, .. } if only_marks(props))
            || md_cells::is_align(c)
    };
    if !cmds.iter().all(text_cmd) {
        return Err(unsupported());
    }
    if cmds.iter().any(md_blocks::is_structural) {
        if cmds.iter().any(|c| md_cells::cell_of(c).is_some()) {
            // 문단이 늘거나 줄면 표가 든 문단의 번호가 밀린다.
            return Err(unsupported());
        }
        return md_blocks::expand(md, engine, &cmds);
    }
    // 글자 치기: 문단이 늘거나 줄지 않으므로 건드리는 문단만 본다.
    let states = para_states(md, engine);
    let mut trial = md_blocks::Trial::new(md, engine);
    for cmd in &cmds {
        let (a, b) = match cmd {
            EditCmd::InsertText { at, .. } => (at, at),
            EditCmd::DeleteRange { from: a, to: b }
            | EditCmd::ReplaceRange { start: a, end: b, .. }
            | EditCmd::FormatChars { start: a, end: b, .. }
            | EditCmd::FormatParas { start: a, end: b, .. } => (a, b),
            _ => return Err(unsupported()),
        };
        if md_cells::cell_of(cmd).is_some() {
            if a.cell != b.cell || a.para != b.para {
                return Err(unsupported());
            }
            md_cells::need(md, engine, a)?;
            trial.act(cmd, a, b);
            continue;
        }
        // 여러 문단에 입히는 글자 모양은 그 사이의 표를 건너뛴다(칸의 글은 그대로다).
        let over = |p: u32| a.para < b.para && matches!(cmd, EditCmd::FormatChars { .. }) && md_cells::open_table(md, engine, p);
        match need_but(&states, a, b, over) {
            Some(r) => r?,
            // 자리가 틀렸다: 엔진이 묶음 전체를 거절한다(그 뒤 명령은 볼 필요가 없다).
            None => return Ok(cmds),
        }
        trial.act(cmd, a, b);
    }
    trial.check()?;
    Ok(cmds)
}

/// 원문이 잠가 건너뛸 문단의 수(`EditResult.skipped`에 더한다). 한컴 문서의 잠긴 문단은 엔진이 센다.
pub(crate) fn skipped(kind: &SourceKind, engine: &DocEngine, cmds: &[EditCmd]) -> u32 {
    match kind {
        SourceKind::Odt(odt) => odt_blocks::shut(odt, engine, cmds),
        SourceKind::Hancom | SourceKind::Markdown(_) => 0,
    }
}

/// 한 뒤에야 적을 수 있는지 알 수 있는 묶음(ODT의 글자 모양과 문단의 종류와 그림, 표의 줄·칸 넣기와 빼기: 합친 칸이 어떻게 늘고 주는지는 rhwp가 정한다)을 엔진이 다 한 뒤에
/// 본다. 마크다운의 차례(`toc`)는 풀 때 이미 저장까지 해 보았지만(`md_toc`), 줄이 많이 바뀌므로 엔진의 문서로 한 번 더 해 본다. 거절하면 엔진이 되돌린다.
/// 볼 것이 없으면 None.
pub(crate) fn judge<'a>(kind: &'a SourceKind, cmds: &[EditCmd], toc: bool) -> Option<Box<Judge<'a>>> {
    match kind {
        SourceKind::Markdown(md) if toc => Some(Box::new(move |e| write_paras(md, &md_paras(md, e), None).map(drop).map_err(|_| unsupported()))),
        SourceKind::Odt(odt) if cmds.iter().any(|c| crate::engine::table::is_table_cmd(c) || crate::engine::picture::is_picture_cmd(c) || odt_blocks::is_ink(c) || odt_blocks::is_kind(c)) => Some(Box::new(move |e| odt_blocks::fits(odt, e))),
        _ => None,
    }
}

/// 원문이 잠가 모양을 바꿀 수 없는 글뿐인가(ODT). 한컴 문서의 잠금은 엔진이 안다.
pub(crate) fn looks_shut(kind: &SourceKind, engine: &DocEngine, start: &TextPos, end: &TextPos) -> bool {
    let SourceKind::Odt(_) = kind else { return false };
    let cmd = EditCmd::FormatChars { start: start.clone(), end: end.clone(), props: Default::default() };
    check_edit(kind, engine, vec![cmd]).is_err()
}

/// 찾은 곳 가운데 원문의 잠긴 조각에 든 것을 잠긴 곳으로 한다(마크다운·ODT). 엔진은 원문의 조각을 모르므로, 그대로 두면 모두 바꾸기가
/// 그 한 곳 때문에 통째로 거절된다. 같은 문단의 것은 한 번만 본다(찾은 곳은 문서 차례다).
pub(crate) fn lock_found(kind: &SourceKind, engine: &DocEngine, found: &mut [FindMatch]) {
    if matches!(kind, SourceKind::Hancom) {
        return;
    }
    for run in found.chunk_by_mut(|a, b| a.start.para == b.start.para && a.start.cell == b.start.cell) {
        let Some(m) = run.iter().find(|m| !m.locked) else { continue };
        // 같은 글로 바꾸어 본다. 잠긴 조각인지만 갈린다.
        let same = EditCmd::ReplaceRange { start: m.start.clone(), end: m.end.clone(), text: m.text.clone(), expect: m.text.clone() };
        if check_edit(kind, engine, vec![same]).is_err() {
            run.iter_mut().for_each(|m| m.locked = true);
        }
    }
}

/// 원문의 잠긴 자리(인용 안 따위)의 그림을 잠긴 것으로 한다. 엔진은 원문을 모른다.
pub(crate) fn lock_pictures(kind: &SourceKind, engine: &DocEngine, found: &mut PagePictures) {
    let SourceKind::Markdown(md) = kind else { return };
    for item in found.pages.iter_mut().flat_map(|p| &mut p.pictures) {
        let origin = engine.journal().origin(item.at.section, item.at.para, &[]);
        item.locked |= matches!(origin, Origin::Orig { para, cell } if cell.is_empty() && md.locked.get(para as usize) == Some(&true));
    }
}

/// 범위의 문단 종류(`FormatState.block`). 한컴 문서거나 바꿀 수 없으면 None.
pub(crate) fn block_state(kind: &SourceKind, engine: &DocEngine, start: &TextPos, end: &TextPos) -> Option<BlockKind> {
    match kind {
        SourceKind::Markdown(md) => md_blocks::block_state(md, engine, start, end),
        SourceKind::Odt(odt) => odt_blocks::block_state(odt, engine, start, end),
        SourceKind::Hancom => None,
    }
}

/// 그 점에 그려진 링크의 주소(문서에 적힌 그대로).
pub(crate) fn link_at(kind: &SourceKind, engine: &mut DocEngine, page: u32, x: f32, y: f32) -> Result<Option<String>, EngineError> {
    match kind {
        SourceKind::Markdown(md) => {
            let n = engine.link_mark_at(page, x, y)?;
            Ok(n.and_then(|n| md.links().get(usize::from(n) - 1).cloned()).and_then(|tail| markdown::link_address(&tail)))
        }
        SourceKind::Hancom | SourceKind::Odt(_) => engine.link_at(page, x, y),
    }
}

/// 범위에 닿은 링크 하나의 주소(`FormatState.link`). 한글 문서의 것은 엔진이 이미 답했다.
pub(crate) fn link_state(kind: &SourceKind, engine: &DocEngine, start: &TextPos, end: &TextPos) -> Option<String> {
    let SourceKind::Markdown(md) = kind else { return None };
    md_links::state(md, engine, start, end)
}

/// `#이름`으로 가는 링크의 자리: 한글 문서는 책갈피, 마크다운은 제목.
pub(crate) fn link_target(kind: &SourceKind, engine: &DocEngine, name: &str) -> Option<TextPos> {
    match kind {
        SourceKind::Markdown(md) => md_links::heading_named(md, engine, name).map(|h| TextPos { section: 0, para: h.para, offset: 0, cell: vec![] }),
        SourceKind::Hancom | SourceKind::Odt(_) => engine.bookmark_named(name),
    }
}

/// 문서 안에서 링크가 갈 수 있는 자리의 목록: 한글 문서는 책갈피, 마크다운은 제목(달고 지우는 것이 아니라 `fixed`다).
pub(crate) fn bookmarks(kind: &SourceKind, engine: &mut DocEngine) -> Result<DocBookmarks, EngineError> {
    let SourceKind::Markdown(md) = kind else { return engine.bookmarks() };
    let at = |para| TextPos { section: 0, para, offset: 0, cell: vec![] };
    let found = md_links::headings(md, engine).into_iter().map(|h| (h.text, at(h.para), false)).collect();
    Ok(engine.bookmark_list(found))
}

/// 조합 글(입력기)을 넣기 전에 본다(마크다운·ODT). 잠긴 조각이면 `PART_LOCKED`. 빈 글(취소)은 늘 받는다.
pub(crate) fn check_compose(kind: &SourceKind, engine: &DocEngine, at: &TextPos, text: &str) -> Result<(), EngineError> {
    let md = match kind {
        SourceKind::Hancom => return Ok(()),
        SourceKind::Odt(odt) => return odt_blocks::check_compose(odt, engine, at, text),
        SourceKind::Markdown(md) => md,
    };
    if text.is_empty() {
        return Ok(());
    }
    if !at.cell.is_empty() {
        return md_cells::need(md, engine, at);
    }
    need(&para_states(md, engine), at, at).unwrap_or(Ok(()))
}

/// 문단이 원문의 잠긴 조각에 들었는지 묻는 것(마크다운·ODT의 잠김은 병합 기준이 모른다). 여러 문단을 물어도 문서는 한 번만 살핀다.
pub(crate) fn source_lock<'a>(kind: &'a SourceKind, engine: &'a DocEngine) -> Box<dyn Fn(&TextPos) -> bool + 'a> {
    let locked = |r: Result<(), EngineError>| r.is_err_and(|e| e.code == ErrorCode::PartLocked);
    match kind {
        SourceKind::Hancom => Box::new(|_| false),
        SourceKind::Odt(odt) => Box::new(move |at| locked(odt_blocks::check_compose(odt, engine, at, "가"))),
        SourceKind::Markdown(md) => {
            let states = para_states(md, engine);
            Box::new(move |at| {
                locked(if at.cell.is_empty() { need(&states, at, at).unwrap_or(Ok(())) } else { md_cells::need(md, engine, at) })
            })
        }
    }
}

// ───────────────────────── 저장 ─────────────────────────

/// 저장 스레드로 넘기는 한 벌.
pub(crate) enum SaveBody {
    Hancom(Box<SaveSnapshot>),
    Markdown(MdSnap),
    Odt(OdtSnap),
}

impl SaveBody {
    /// 저장 길과 같은 병합·검증을 거친, `target`에 쓸 파일 바이트와 그 옆에 둔 그림. 문서와 저장 상태는 건드리지 않는다(사본 저장).
    /// `here`는 문서가 지금 있는 폴더다.
    pub(crate) fn bytes(&self, target: &Path, here: Option<PathBuf>) -> Result<(Vec<u8>, md_pics::Beside), SaveReason> {
        let mut beside = md_pics::Beside::default();
        let bytes = match self {
            SaveBody::Hancom(snap) => {
                let bytes = snap.merged_and_drawn().map_err(|e| {
                    eprintln!("빛글: {e}");
                    e.reason()
                })?;
                snap.check(&bytes).map_err(|e| {
                    eprintln!("빛글: {e}");
                    e.reason()
                })?;
                bytes
            }
            SaveBody::Markdown(snap) => {
                // 문서 옆에 그림 파일을 둔다(사본이면 사본의 옆).
                let (names, assets) = md_pics::assign(&snap.doc, target, &snap.pics);
                let (bytes, map) = write_paras(&snap.doc, &snap.paras, Some(&names))?;
                beside.put(&assets)?;
                snap.doc.carry(&mut beside, &map, here, target, false);
                bytes
            }
            SaveBody::Odt(snap) => {
                let odt = &snap.doc;
                let edits = odt_blocks::edits_of(odt, &snap.page).map_err(|_| SaveReason::VerifyFailed)?;
                odt::save(&odt.orig, &odt.body.map, &edits).map_err(|_| SaveReason::VerifyFailed)?
            }
        };
        Ok((bytes, beside))
    }
}

/// 마크다운 문서의 지금 최상위 문단 하나.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct MdPara {
    /// 원본 블록 번호.
    pub origin: Origin,
    /// 글과 표시. 표가 든 문단이면 비어 있다.
    pub text: Rich,
    pub kind: ParaKind,
    /// 표가 든 문단이면 그 표.
    pub grid: Option<Grid>,
    /// 그림이 든 문단이면 그 그림의 번호.
    pub pic: Option<u16>,
}

impl MdPara {
    /// 저장할 것이 없는 문단.
    fn is_blank(&self) -> bool {
        !self.holds() && self.text.is_void()
    }

    /// 표나 그림이 차지한 문단인가.
    fn holds(&self) -> bool {
        self.grid.is_some() || self.pic.is_some()
    }

    /// 원본 블록의 문단이면 그 번호.
    pub(super) fn block(&self) -> Option<usize> {
        match &self.origin {
            Origin::Orig { para, cell } if cell.is_empty() => Some(*para as usize),
            _ => None,
        }
    }
}

/// 문단 `p`의 표. 원본 표가 있던 문단이면 줄과 칸마다 어디서 왔는지도 적는다.
pub(super) fn grid_at(md: &MdDoc, engine: &DocEngine, p: u32, origin: &Origin) -> Option<Grid> {
    let was = match origin {
        Origin::Orig { para, cell } if cell.is_empty() => md.tables.get(&(*para as usize)),
        _ => None,
    };
    engine.md_table(p).map(|t| grid_of(&t, was.map(|b| b.grid.cols.len())))
}

/// 마크다운 문서의 저장 한 벌.
pub(crate) struct MdSnap {
    pub doc: Arc<MdDoc>,
    pub revision: u64,
    pub paras: Vec<MdPara>,
    /// 새로 넣은 그림.
    pub pics: Vec<md_pics::NewPic>,
}

/// 지금 화면의 문단들.
fn md_paras(md: &MdDoc, engine: &DocEngine) -> Vec<MdPara> {
    let journal = engine.journal();
    let paras = engine.para_riches().into_iter().zip(0..);
    paras
        .map(|(text, p)| {
            let origin = journal.origin(0, p, &[]);
            let grid = grid_at(md, engine, p, &origin);
            MdPara { origin, text, kind: engine.para_kind(p).unwrap_or(ParaKind::Body), grid, pic: engine.md_picture(p) }
        })
        .collect()
}

/// 다른 형식으로 바꿀 때 그림에 일어나는 일: 화면에 그림으로 보이지 않아 가지 못하는 것(인터넷 주소이거나 읽지 못한 것, 글이나 표 칸에 섞인 것)과
/// 문서 폴더 밖에서 읽어 와 문서 안에 들어가는 것의 수.
pub(super) fn picture_notes(md: &MdDoc, engine: &DocEngine) -> Vec<ConvertNote> {
    let blocks = md.map.block_list();
    let images = md.map.images();
    let held = |frag: usize| {
        let r = md.map.spans[frag].range();
        images.iter().filter(|at| r.contains(at)).count()
    };
    // 나눈 문단들은 한 블록에서 왔다.
    let paras = md_paras(md, engine);
    let left: BTreeSet<usize> = paras.iter().filter(|p| p.pic.is_none()).filter_map(MdPara::block).collect();
    let count = left.iter().filter_map(|b| blocks.get(*b)).map(|b| held(b.frag)).sum::<usize>() as u32;
    let outside = paras.iter().filter(|p| md_pics::is_given(md, p) && p.block().is_some_and(|b| md.outside.contains(&b))).count() as u32;
    let lost = (count > 0).then_some(ConvertNote::Lost { what: ConvertThing::Picture, count });
    lost.into_iter().chain((outside > 0).then_some(ConvertNote::Outside { count: outside })).collect()
}

/// 저장할 한 벌을 뜬다(문서 작업 스레드). 한컴 문서는 지금 길(`export_for_save`) 그대로.
pub(crate) fn export(kind: &SourceKind, engine: &mut DocEngine) -> Result<SaveBody, EngineError> {
    match kind {
        SourceKind::Hancom => engine.export_for_save().map(|snap| SaveBody::Hancom(Box::new(snap))),
        SourceKind::Markdown(md) => {
            if engine.is_composing() {
                return Err(EngineError::edit_failed("composing"));
            }
            let paras = md_paras(md, engine);
            let pics = md_pics::fresh(md, engine, &paras)?;
            Ok(SaveBody::Markdown(MdSnap { doc: md.clone(), revision: engine.revision(), paras, pics }))
        }
        SourceKind::Odt(odt) => {
            if engine.is_composing() {
                return Err(EngineError::edit_failed("composing"));
            }
            let page = odt_blocks::snap(odt, engine)?;
            Ok(SaveBody::Odt(OdtSnap { doc: odt.clone(), revision: engine.revision(), page }))
        }
    }
}

/// 지금 문단들을 원문 고침으로 옮긴다. 낱말 끝 빈칸에만 걸린 굵게·기울임·취소선은 떼고 적는다(`Rich::tidy`). 옮길 수 없으면(잠긴 조각이 바뀜·사라짐, 지도 밖 문단, 차례가 뒤집힘) 그 이유.
/// `names`는 새 그림의 주소다. 없으면 적을 수 있는지만 해 보는 것이라 아무 주소나 적는다.
pub(crate) fn plan(md: &MdDoc, paras: &[MdPara], names: Option<&md_pics::Names>) -> Result<MdEdits, &'static str> {
    let n = md.frags.len();
    // (원본 블록, 그 무리의 문단들). 원본 블록이 `None`이면 문서 맨 앞에 놓인다.
    type Run<'a> = (Option<usize>, Vec<&'a MdPara>);
    let mut runs: Vec<Run> = Vec::new();
    let mut seen = vec![false; n];
    let mut last = None;
    for para in paras {
        match &para.origin {
            Origin::Orig { para: b, cell } if cell.is_empty() => {
                let b = *b as usize;
                if n == 0 {
                    if b != 0 || !runs.is_empty() {
                        return Err("빈 문서의 지도 밖 문단");
                    }
                    runs.push((None, vec![para]));
                    continue;
                }
                if b >= n || seen[b] || last.is_some_and(|l| l >= b) {
                    return Err("원본 문단 차례가 어긋남");
                }
                seen[b] = true;
                last = Some(b);
                runs.push((Some(b), vec![para]));
            }
            Origin::New => match runs.last_mut() {
                Some(run) => run.1.push(para),
                None => runs.push((None, vec![para])),
            },
            _ => return Err("지도 밖 문단"),
        }
    }
    let name_of = |b: u16| names.and_then(|n| n.get(&b));
    if names.is_some() && paras.iter().any(|p| !md_pics::is_given(md, p) && p.pic.is_some_and(|b| name_of(b).is_none())) {
        return Err("이름 없는 새 그림");
    }
    let mut edits = MdEdits { links: md.links().to_vec(), ..MdEdits::default() };
    for b in (0..n).filter(|b| !seen[*b]) {
        if md.locked[b] {
            return Err("잠긴 조각이 사라짐");
        }
        edits.removed.push(md.frags[b]);
    }
    let mut add = |after: Option<usize>, leads: bool, paras: &[&MdPara]| {
        let after = after.map(|b| md.frags[b]);
        edits.added.extend(paras.iter().filter(|p| !p.is_blank()).map(|p| NewFrag {
            after,
            kind: if p.holds() { ParaKind::Body } else { p.kind },
            text: p.text.tidy(),
            grid: p.grid.as_ref().map(Grid::tidy),
            pic: p.pic.map(|b| name_of(b).cloned().unwrap_or_else(|| Pic { path: "그림.png".into(), alt: "그림".into() })),
            leads,
        }));
    };
    for (anchor, paras) in runs {
        let Some(b) = anchor else {
            add(None, false, &paras);
            continue;
        };
        let (frag, base, kind) = (md.frags[b], &md.base[b], md.kinds[b]);
        if md.locked[b] {
            if paras[0].text.text != base.text {
                return Err("잠긴 조각의 글이 바뀜");
            }
            add(Some(b), false, &paras[1..]);
            continue;
        }
        if md.pics.contains_key(&b) {
            // 받은 그림이 남은 문단이 그 조각이다. 남지 않았으면 지운 그림이다.
            let Some(k) = paras.iter().position(|p| md_pics::is_given(md, p)) else {
                add(Some(b), false, &paras);
                edits.removed.push(frag);
                continue;
            };
            add(b.checked_sub(1), true, &paras[..k]);
            add(Some(b), false, &paras[k + 1..]);
            continue;
        }
        if let Some(table) = md.tables.get(&b) {
            // 원본의 줄이 하나라도 남은 표가 그 조각이다. 남지 않았으면 지운 표다.
            let stays = |p: &&MdPara| p.grid.as_ref().is_some_and(|g| g.rows.iter().any(|r| r.from.is_some()));
            let Some(k) = paras.iter().position(stays) else {
                add(Some(b), false, &paras);
                edits.removed.push(frag);
                continue;
            };
            add(b.checked_sub(1), true, &paras[..k]);
            add(Some(b), false, &paras[k + 1..]);
            if let Some(g) = paras[k].grid.as_ref().filter(|g| !g.same_look(&table.grid)) {
                edits.tables.push((frag, g.tidy()));
            }
            continue;
        }
        // 원래 조각으로 볼 문단: 글과 종류가 그대로인 것, 없으면 글이 그대로인 것, 없으면 글을 조금 고친 첫 글, 없으면 종류가 같은 첫 글, 없으면
        // 첫 글. 딸린 문단은 앞에 새 글을 두면 매달릴 항목이 없을 수 있어(`- - 가`) 늘 첫 글이 그 자리를 잇는다.
        let find = |f: &dyn Fn(&MdPara) -> bool| paras.iter().position(|p| !p.is_blank() && !p.holds() && f(p));
        let same = |p: &MdPara| p.kind == kind;
        let alone = !matches!(kind, ParaKind::Follow { .. } | ParaKind::Item { depth: 1.., .. });
        let first = find(&|_| true);
        let own = find(&|p| alone && same(p) && p.text.same_look(base)).or_else(|| find(&|p| p.text.same_look(base)).filter(|k| alone || first == Some(*k)));
        let near = first.filter(|k| alike(&paras[*k].text.text, &base.text));
        let Some(k) = own.or(near).or_else(|| find(&same)).or(first) else {
            add(Some(b), false, &paras);
            edits.removed.push(frag);
            continue;
        };
        add(b.checked_sub(1), true, &paras[..k]);
        add(Some(b), false, &paras[k + 1..]);
        let (text, now) = (&paras[k].text, paras[k].kind);
        if now != kind {
            edits.rekind.push((frag, now, text.tidy()));
        } else if !text.same_look(base) {
            edits.edited.push((frag, text.tidy()));
        }
    }
    edits.removed.sort_unstable();
    Ok(edits)
}

/// 종류를 정했는데 비어 있는 문단을 `with`로 채운다. 명령을 받을 때(`md_blocks::can_save`)와 저장(`write_paras`)이 같은 자리를
/// 채워야 받은 구조는 늘 저장된다.
pub(crate) fn fill_blanks(md: &MdDoc, paras: &[MdPara], with: &str) -> Vec<MdPara> {
    let locked = |o: &Origin| matches!(o, Origin::Orig { para, .. } if md.locked.get(*para as usize) == Some(&true));
    paras
        .iter()
        .map(|p| {
            let fill = p.is_blank() && p.kind != ParaKind::Body && !locked(&p.origin);
            MdPara { text: if fill { with.into() } else { p.text.clone() }, ..p.clone() }
        })
        .collect()
}

/// 바깥 항목이 지워져 매달릴 곳이 없는 안쪽 항목·딸린 문단 앞에, 빠진 층마다 빈칸 항목을 하나씩 놓는다.
fn bridge(paras: &[MdPara]) -> Vec<MdPara> {
    let mut out = Vec::with_capacity(paras.len() + 2);
    let mut open = 0;
    for p in paras {
        let (need, now) = match p.kind {
            _ if p.is_blank() => (0, open),
            _ if p.holds() => (0, 0),
            ParaKind::Item { depth, .. } => (depth, depth + 1),
            ParaKind::Follow { depth } => (depth + 1, depth + 1),
            _ => (0, 0),
        };
        let layer = |depth| MdPara { origin: Origin::New, text: " ".into(), kind: ParaKind::Item { depth, ordered: false }, grid: None, pic: None };
        out.extend((open..need).map(layer));
        out.push(p.clone());
        open = now;
    }
    out
}

/// 앞뒤에서 같은 글자 수(겹치지 않는다).
pub(super) fn ends(a: &str, b: &str) -> (usize, usize) {
    let head = a.chars().zip(b.chars()).take_while(|(x, y)| x == y).count();
    let room = a.chars().count().min(b.chars().count()) - head;
    (head, a.chars().rev().zip(b.chars().rev()).take(room).take_while(|(x, y)| x == y).count())
}

/// 이름을 조금 고친 글로 보이는가: 앞뒤의 같은 글자가 긴 쪽의 절반 이상이다.
pub(super) fn alike(a: &str, b: &str) -> bool {
    let (head, tail) = ends(a, b);
    (head + tail) * 2 >= a.chars().count().max(b.chars().count())
}

/// 앞 문단을 지우며 뒤 문단이 그 자리를 이어받은 것(문서 맨 앞이나 표 바로 뒤의 줄을 지울 때 그렇다)을, 글이 그대로인(종류까지 같으면 먼저) 제 조각으로
/// 본다. 그러지 않으면 고치지 않은 줄을 새로 쓰게 된다. 볼 것이 없으면 None.
fn settle(md: &MdDoc, paras: &[MdPara]) -> Option<Vec<MdPara>> {
    let plain = |b: usize| !md.locked[b] && !md.tables.contains_key(&b) && !md.pics.contains_key(&b);
    let mut out: Option<Vec<MdPara>> = None;
    let mut stop = md.frags.len();
    for (i, p) in paras.iter().enumerate().rev() {
        let Some(b) = p.block().filter(|b| *b < md.frags.len()) else { continue };
        let is = |b: &usize| plain(*b) && p.text.same_look(&md.base[*b]);
        let gone = b + 1..std::mem::replace(&mut stop, b);
        if !plain(b) || p.is_blank() || p.holds() || is(&b) {
            continue;
        }
        if let Some(own) = gone.clone().find(|b| is(b) && md.kinds[*b] == p.kind).or_else(|| gone.clone().find(is)) {
            out.get_or_insert_with(|| paras.to_vec())[i].origin = Origin::Orig { para: own as u32, cell: Vec::new() };
        }
    }
    out
}

/// 문단마다, 연 원문의 어느 블록이 그것인가: 자리를 지킨 문단이 그대로이거나 조금만 고친 것이면 그것, 아니면 글이 그대로인 문단. 새로 온 문단은
/// `None`이다. 글 앞에서 나누면 원래 자리는 앞의 문단이 이어받지만 글이 있는 뒤 문단이 그것이다. 제목이나 목록 항목이 본문이 된 것(또는 그 반대)은 다른 것이
/// 없을 때만 고른다.
pub(super) fn homes(md: &MdDoc, paras: &[MdPara]) -> Vec<Option<usize>> {
    let settled = settle(md, paras);
    let paras = settled.as_deref().unwrap_or(paras);
    let mut out = vec![None; paras.len()];
    let mut from = 0;
    for run in paras.chunk_by(|_, next| next.block().is_none()) {
        if let Some(b) = run[0].block().filter(|b| *b < md.frags.len()) {
            let base = &md.base[b];
            let sort = |p: &MdPara| !p.is_blank() && std::mem::discriminant(&p.kind) == std::mem::discriminant(&md.kinds[b]);
            let same = |p: &MdPara| !p.is_blank() && p.text.same_look(base);
            // 조금 고친 것으로 보이는가.
            let kin = |p: &MdPara| sort(p) && !base.text.is_empty() && (p.text.text.contains(&base.text) || alike(&p.text.text, &base.text));
            let first = |ok: bool| ok.then_some(0);
            let own = first(kin(&run[0])).or_else(|| run.iter().position(|p| sort(p) && same(p))).or(first(sort(&run[0])));
            let own = own.or_else(|| run.iter().position(kin)).or_else(|| run.iter().position(same)).or(first(!run[0].is_blank()));
            if let Some(k) = own {
                out[from + k] = Some(b);
            }
        }
        from += run.len();
    }
    out
}

/// 지금 문단들을 원문 고침으로 옮겨 쓰고 검증한다. 빈 항목은 파일에 적지 않는데, 그러면 딸린 글이 매달릴 곳을 잃어 어긋날
/// 때가 있다. 그때는 빈 항목에 빈칸 하나(`&#32;`)를 두고, 그래도 안 되면 빠진 층을 이어(`bridge`) 다시 쓴다. 글이 디스크에
/// 못 가는 것보다 보이지 않는 빈 항목이 남는 쪽이 낫다. `names`가 없으면 저장되는지 해 보는 것이다(`plan`).
pub(super) fn write_paras(md: &MdDoc, paras: &[MdPara], names: Option<&md_pics::Names>) -> Result<(Vec<u8>, SourceMap), SaveReason> {
    let say = |what: std::fmt::Arguments| {
        if names.is_some() {
            eprintln!("빛글: {what}");
        }
    };
    let attempt = |paras: &[MdPara]| {
        let edits = plan(md, paras, names).map_err(|why| {
            say(format_args!("마크다운 고침을 원문으로 옮기지 못함: {why}"));
            SaveReason::MergeFailed
        })?;
        markdown::write_checked(&md.map, &edits).map_err(|f| match f {
            VerifyFail::Write(code) => {
                say(format_args!("마크다운 쓰기 실패: {code:?}"));
                SaveReason::MergeFailed
            }
            f => {
                say(format_args!("마크다운 저장본 검증 실패: {f:?}"));
                SaveReason::VerifyFailed
            }
        })
    };
    let settled = settle(md, paras).and_then(|paras| plan(md, &paras, names).ok()).and_then(|edits| {
        let bytes = markdown::write(&md.map, &edits).ok()?;
        let map = markdown::verify(&md.map, &bytes, &edits).ok()?;
        Some((bytes, map))
    });
    if let Some(done) = settled {
        return Ok(done);
    }
    let first = match attempt(paras) {
        Ok(done) => return Ok(done),
        Err(e) => e,
    };
    let filled = fill_blanks(md, paras, " ");
    let bridged = bridge(&filled);
    let mut last = paras;
    for next in [&filled, &bridged] {
        if next.as_slice() != last {
            if let Ok(done) = attempt(next) {
                return Ok(done);
            }
        }
        last = next;
    }
    Err(first)
}

/// 원문 보기에 한 번에 싣는 줄 수와 글의 바이트.
const SOURCE_LINES: usize = 20_000;
const SOURCE_BYTES: usize = 2 << 20;

/// 마크다운 원문 보기: 지금 문단들을 저장과 같은 길로 써서 줄마다 어느 문단의 것인지 단다. 문서는 바꾸지 않는다. 조합 중인 임시 글도 든다.
pub(crate) fn source_text(kind: &SourceKind, engine: &DocEngine, target: Option<&Path>) -> Result<DocSource, EngineError> {
    let SourceKind::Markdown(md) = kind else { return Err(EngineError::new(ErrorCode::BadArgs, "마크다운이 아님")) };
    let paras = md_paras(md, engine);
    let paras = settle(md, &paras).unwrap_or(paras);
    // 아직 자리가 없는 문서에는 새 그림이 없다(`worker::need_place`).
    let (names, _) = md_pics::assign(md, target.unwrap_or(Path::new("")), &md_pics::fresh(md, engine, &paras)?);
    let (bytes, map) = write_paras(md, &paras, Some(&names)).map_err(|e| EngineError::edit_failed(format!("원문 보기: {e:?}")))?;
    let text = std::str::from_utf8(&bytes).map_err(|_| EngineError::edit_failed("원문 보기: UTF-8"))?;
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let skipped = bytes.len() - text.len();
    // 줄 끝은 CRLF와 LF, 홀로 선 CR이다.
    let ends = text.bytes().enumerate().filter(|(i, b)| *b == b'\n' || (*b == b'\r' && text.as_bytes().get(i + 1) != Some(&b'\n')));
    let mut starts: Vec<usize> = std::iter::once(0).chain(ends.map(|(i, _)| i + 1)).collect();
    if starts.len() > 1 && starts.last() == Some(&text.len()) {
        starts.pop();
    }
    let mut lines: Vec<SourceLine> = (0..starts.len())
        .map(|i| {
            let end = starts.get(i + 1).copied().unwrap_or(text.len());
            SourceLine { text: text[starts[i]..end].trim_end_matches(['\n', '\r']).to_owned(), para: None, changed: false }
        })
        .collect();
    // 빈 문단은 적히지 않으므로, 빈 것끼리만 맞추며 차례로 짝짓는다.
    let old = md.map.blocks();
    let mut p = 0;
    for b in map.blocks() {
        let empty = b.text.is_empty() && b.table.is_none() && b.pic.is_none() && b.kind != FragKind::Rule;
        while !empty && paras.get(p).is_some_and(|x| x.text.chars().all(|(c, _)| c.is_whitespace()) && !x.holds()) {
            p += 1;
        }
        let Some(para) = paras.get(p) else { break };
        let slice = map.slice(&map.spans[b.frag]);
        let same = match &para.origin {
            Origin::Orig { para, cell } if cell.is_empty() => old.get(*para as usize).is_some_and(|o| md.map.slice(&md.map.spans[o.frag]) == slice),
            _ => false,
        };
        let r = map.spans[b.frag].range();
        let (from, to) = (r.start.saturating_sub(skipped), r.end.saturating_sub(skipped));
        let first = starts.partition_point(|s| *s <= from).saturating_sub(1);
        for (i, l) in lines.iter_mut().enumerate().skip(first).take_while(|(i, _)| starts[*i] < to.max(from + 1)) {
            // 조각 끝의 줄바꿈 뒤는 다음 줄이다.
            if starts[i] < to || i == first {
                l.para.get_or_insert(p as u32);
                l.changed |= !same;
            }
        }
        p += 1;
    }
    let mut room = SOURCE_BYTES;
    let keep = lines.iter().take(SOURCE_LINES).take_while(|l| room.checked_sub(l.text.len() + 1).map(|r| room = r).is_some()).count();
    let more = (lines.len() - keep) as u32;
    lines.truncate(keep);
    Ok(DocSource { doc_id: String::new(), revision: engine.revision(), lines, more })
}

/// 마크다운 저장 한 번(저장 스레드): 고침 옮기기 → 쓰기 → 검증 → (바꿀 것이 없으면 여기서 끝) → 단계 쓰기 → 다시 읽기 →
/// 디스크 지문 확인 → (처음이면) 받은 원본 보관 → 바꿔 넣기 → 색인 → 지난 모습 남기기. 어디서 멈춰도 대상 파일은 그대로다.
pub(crate) fn save_markdown(ctx: &SaveCtx, doc: &SaveDoc, snap: &MdSnap, dest: &Dest, sources: &BTreeSet<HistorySource>) -> SaveOutcome {
    use SaveOutcome::Problem;
    let md = &snap.doc;
    let force_fail = force_verify_failure(doc);
    let (target, expect) = match resolve_target(doc, dest) {
        Ok(t) => t,
        Err(out) => return out,
    };

    let (names, assets) = md_pics::assign(md, &target, &snap.pics);
    let (bytes, new_map) = match write_paras(md, &snap.paras, Some(&names)) {
        Ok(done) => done,
        Err(reason) => return Problem(reason),
    };
    if force_fail {
        return Problem(SaveReason::VerifyFailed);
    }
    // 디스크에 이미 같은 바이트가 있으면 쓰지 않는다(그 자리 저장만).
    if let (Dest::InPlace, Some(e)) = (dest, &expect) {
        if md.disk().bytes() == bytes.as_slice() {
            return SaveOutcome::Saved { stamp: e.clone(), revision: snap.revision, history: None };
        }
    }
    // 그림이 먼저다: 문서가 없는 그림을 가리키는 때가 없다.
    let mut beside = md_pics::Beside::default();
    if let Err(reason) = beside.put(&assets) {
        return Problem(reason);
    }
    md.carry(&mut beside, &new_map, doc.folder(), &target, matches!(dest, Dest::InPlace));
    // 받은 원본은 연 md 바이트다.
    let (stamp, history) = match commit_bytes(ctx, doc, &target, expect.as_ref(), (&bytes, md.map.bytes()), sources, "마크다운") {
        Ok(s) => s,
        Err(out) => {
            beside.failed(&target, &bytes);
            return out;
        }
    };
    let left = beside.keep();
    doc.lock().pictures_left = left;
    md.set_disk(new_map);
    SaveOutcome::Saved { stamp, revision: snap.revision, history }
}

/// 시험용 "검증 실패" 표시.
fn force_verify_failure(doc: &SaveDoc) -> bool {
    #[cfg(any(test, feature = "testkit"))]
    let force_fail = doc.lock().force_verify_failure;
    #[cfg(not(any(test, feature = "testkit")))]
    let force_fail = {
        let _ = doc;
        false
    };
    force_fail
}

/// 쓸 곳과 그 자리의 기대 지문. 자리를 정할 수 없으면 자리 필요 결과.
fn resolve_target(doc: &SaveDoc, dest: &Dest) -> Result<(PathBuf, Option<DiskStamp>), SaveOutcome> {
    use SaveOutcome::NeedsLocation;
    let (location, expect, untitled) = {
        let g = doc.lock();
        (g.location.clone(), g.expect.clone(), g.untitled.as_ref().map(|u| u.path.clone()))
    };
    match dest {
        Dest::InPlace => match (location, untitled) {
            (Some(loc), _) => match expect {
                Some(e) => Ok((loc.canonical, Some(e))),
                None => Err(NeedsLocation(SaveReason::ChangedOnDisk)),
            },
            (None, Some(path)) => Ok((path, expect)),
            (None, None) => Err(NeedsLocation(SaveReason::NoLocation)),
        },
        Dest::SaveAs { target, expect } => Ok((target.clone(), expect.clone())),
    }
}

/// 검증을 지난 바이트를 쓴다: 단계 쓰기 → 다시 읽기 → 디스크 지문 확인 → (처음이면) 받은 원본(`orig`) 보관 →
/// 바꿔 넣기 → 색인 → 지난 모습 남기기. 새 문서(M3f)는 받은 원본이 없어 보관·색인·지난 모습 대신 녹음만 옮겨 적는다(`save::save_one`과 같다). 어디서 멈춰도 대상 파일은 그대로다. `what`은 로그에 적을 형식 이름.
fn commit_bytes(
    ctx: &SaveCtx,
    doc: &SaveDoc,
    target: &Path,
    expect: Option<&DiskStamp>,
    (bytes, orig): (&[u8], &[u8]),
    sources: &BTreeSet<HistorySource>,
    what: &str,
) -> Result<(DiskStamp, Option<HistoryKept>), SaveOutcome> {
    use SaveOutcome::{NeedsLocation, Problem};
    let (archive, kept, new_doc) = {
        let g = doc.lock();
        (g.archive.clone(), g.original_kept, g.new_doc)
    };
    let staged = match fsio::stage(target, bytes) {
        Ok(s) => s,
        Err(StageError::ReadOnly) => return Err(NeedsLocation(SaveReason::ReadOnly)),
        Err(StageError::Write(_)) => return Err(Problem(SaveReason::WriteFailed)),
    };
    match staged.read_back() {
        Ok(back) if back == bytes => {}
        Ok(_) => {
            eprintln!("빛글: {what} 저장본을 다시 읽은 바이트가 쓴 것과 다름");
            return Err(Problem(SaveReason::VerifyFailed));
        }
        Err(_) => return Err(Problem(SaveReason::WriteFailed)),
    }
    match expect {
        Some(e) => match fsio::stamp(target) {
            Ok(now) if now.same_content(e) => {}
            Ok(_) => return Err(NeedsLocation(SaveReason::ChangedOnDisk)),
            Err(ErrorCode::NotFound) => return Err(NeedsLocation(SaveReason::Missing)),
            Err(_) => return Err(Problem(SaveReason::WriteFailed)),
        },
        None if std::fs::symlink_metadata(target).is_ok() => return Err(NeedsLocation(SaveReason::ChangedOnDisk)),
        None => {}
    }
    // 받은 원본을 처음 한 번 보관한다.
    let info = (!new_doc).then(|| {
        archive.unwrap_or_else(|| {
            let sha: [u8; 32] = Sha256::digest(orig).into();
            ArchiveInfo { id: archive_id(&sha), orig_sha: sha }
        })
    });
    if let (Some(info), false) = (&info, kept) {
        let _g = archive_guard();
        if let Err(code) = ctx.archive.keep_original(&info.id, orig) {
            eprintln!("빛글: 받은 원본 보관 실패: {code:?}");
            return Err(Problem(SaveReason::ArchiveFailed));
        }
    }
    // AI를 끈 문서면 쓸 파일의 번호부터 적는다(`save::save_one`과 같다).
    ctx.follow_file(doc, || Sha256::digest(bytes).into(), || {});
    // 기대 지문이 없으면 비어 있어야 하는 이름이다.
    let committed = match expect {
        Some(e) => staged.commit(Some(e)),
        None => staged.commit_new(),
    };
    let stamp = match committed {
        Ok(s) => s,
        Err(CommitError::ChangedOnDisk) => return Err(NeedsLocation(SaveReason::ChangedOnDisk)),
        Err(CommitError::Missing) => return Err(NeedsLocation(SaveReason::Missing)),
        Err(CommitError::Io(_)) => return Err(Problem(SaveReason::WriteFailed)),
    };
    let Some(info) = info else {
        relink_new_doc(ctx, doc, &stamp);
        return Ok((stamp, None));
    };
    {
        let _g = archive_guard();
        if let Err(code) = ctx.archive.note_saved(&info.id, &info.orig_sha, &stamp.sha256, ctx.now()) {
            eprintln!("빛글: 보관함 색인 적기 실패: {code:?}");
        }
    }
    // `ARCHIVE_LOCK`을 놓은 뒤에 남긴다. 실패해도 파일은 이미 바뀌었다(`history_failed`만 선다).
    let history = keep_version(ctx, &info.id, bytes, &stamp.sha256, sources);
    doc.update(|g| g.archive = Some(info));
    Ok((stamp, Some(history)))
}

// ───────────────────────── ODT(첫 바퀴 F3) ─────────────────────────
//
// ODT 문서의 길(마크다운과 같은 틀, 다른 점만 적는다):
// - 열기: 확장자 `.odt`로 고른다. `OdtMap::parse`(암호 → `ODT_ENCRYPTED`) → `blocks()` → `DocEngine::from_blocks`.
//   블록 하나 = 최상위 문단 하나 = 조각 하나. 조각이 고칠 수 있고(`editable`, 문단·제목) 지은 문단 글이 조각의 화면 글과
//   글자 그대로 같을 때만 그 문단을 고칠 수 있다. 표는 진짜 표로 짓고(`engine/build_table.rs`) 칸마다 본문과 같은 꼴의 줄기
//   (`Part`: 칸 지도, 조각, 처음 글)를 둔다. 지은 표의 칸 차례가 원문과 어긋나거나 원문이 잠근 칸(`odt/table.rs`)은 통째로 잠근다.
// - 편집: 글 넣기·지우기·바꾸기와 문단 나누기·합치기를 본문과 표 칸에서 받는다(O2, `odt_blocks.rs`). 묶음을 다 한 뒤의 문단들을
//   저장과 같은 함수로 고침(`OdtEdits`)으로 옮겨 `odt::can_write`가 참일 때만 엔진에 넘긴다. 글자 모양과 표의 줄·칸은 엔진이 다 한 뒤에 본다.
//   적을 수 없는 고침과 문단 모양·그림, 다른 표 명령은 `ODT_EDIT_UNSUPPORTED`, 잠긴 조각·칸은 `PART_LOCKED`.
// - 저장: 지금 본문과 고친 칸의 문단들(일지의 원본 번호, 글, 종류) → `odt_blocks::edits_of` → `odt::save`(쓰기 + 검증) → 단계 쓰기. 거절·검증
//   실패면 파일 그대로, 저장 상태는 문제(`VerifyFailed`). 쓰기 기준은 늘 받은 원본 바이트와 그 지도다(고친 조각은 화면 글로 늘
//   같은 바이트가 나온다). 지문·받은 원본 보관·바깥 변경 감지는 받은 `.odt` 바이트로 한다. 지난 모습은 남기지 않는다(G5).
// - 새 문서(O2): 받은 원본이 `odt::new_doc()`의 빈 문서일 뿐 같은 길이다. 보관은 하지 않는다(`commit_bytes`).

/// 열린 ODT 문서 하나.
/// 원문에서 글자를 감싼 스타일들과 그 모양(본 쪽까지).
pub(super) type Root = (Arc<[String]>, Arc<(CharLook, usize)>);

#[derive(Debug)]
pub(crate) struct OdtDoc {
    /// 받은 `.odt` 바이트(쓰기 기준, 받은 원본 보관).
    orig: Arc<[u8]>,
    /// 본문. 지도는 받은 바이트의 것이다.
    pub(super) body: Part,
    /// 화면 표의 칸마다: (표가 든 원본 블록, 컨트롤, 칸) → 그 칸의 문단들.
    pub(super) cells: BTreeMap<(u32, u32, u32), Part>,
    /// 줄과 칸을 넣고 뺄 수 있는 표: 표가 든 원본 블록 → (컨트롤, 표 조각).
    pub(super) tables: BTreeMap<u32, (u32, usize)>,
    /// 새로 생긴 칸의 문단들.
    pub(super) fresh: Part,
    /// 화면의 글자 모양 번호(`engine::looks::Shade::look`)마다 그 글이 받은 것.
    pub(super) roots: Vec<Root>,
    /// 마지막으로 읽거나 쓴 바이트(바꿀 것이 없는지 가린다). 끝 잠금.
    disk: Mutex<Arc<[u8]>>,
}

impl OdtDoc {
    /// 받은 파일의 제목과 지은이.
    pub(super) fn about(&self) -> crate::convert::About {
        crate::convert::About::of_odt(&self.orig)
    }

    /// 화면에 보이지 않아 다른 형식으로 가지 못하는 것.
    pub(super) fn unseen(&self) -> Vec<ConvertNote> {
        let mut out = std::str::from_utf8(self.body.map.content_xml()).map_or_else(|_| Vec::new(), crate::convert::unseen_in_odt);
        // 화면에 보이는 그림은 함께 간다.
        let shown = self.body.shown_images();
        out.retain_mut(|n| match n {
            ConvertNote::Lost { what: ConvertThing::Picture, count } => {
                *count = count.saturating_sub(shown);
                *count > 0
            }
            _ => true,
        });
        let count = u32::try_from(self.body.map.head_foot()).unwrap_or(u32::MAX);
        out.extend((count > 0).then_some(ConvertNote::Lost { what: ConvertThing::HeadFoot, count }));
        out
    }

    fn disk(&self) -> Arc<[u8]> {
        self.disk.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    fn set_disk(&self, bytes: Arc<[u8]>) {
        *self.disk.lock().unwrap_or_else(|e| e.into_inner()) = bytes;
    }
}

/// 이름(파일 이름·경로)의 확장자가 ODT인가.
pub(crate) fn wants_odt(name: &OsStr) -> bool {
    Path::new(name).extension().and_then(OsStr::to_str).is_some_and(|e| e.eq_ignore_ascii_case("odt"))
}

/// 화면에 보일 그림들(블록 → 그림).
fn odt_pictures(map: &OdtMap, bytes: &[u8], blocks: &[(usize, BuildBlock)]) -> BTreeMap<usize, BuildPic> {
    let files = map.picture_bytes(bytes);
    let one = |(i, (frag, _)): (usize, &(usize, BuildBlock))| {
        let (pic, bytes) = (map.picture(*frag)?, files.get(frag)?);
        let built = build_pic(bytes.to_vec(), &pic.alt)?;
        // 바르게 자르고 돌릴 수 없으면 보이지 않는다. 틀린 그림을 보이는 것보다 낫다.
        Some((i, BuildPic { size: pic.width.zip(pic.height), ..built }.turned(&map.picture_turn(*frag)?)?))
    };
    blocks.iter().enumerate().filter_map(one).collect()
}

fn open_odt(bytes: Vec<u8>) -> Result<(DocEngine, SourceKind), EngineError> {
    let map = OdtMap::parse(&bytes).map_err(|code| EngineError::new(code, "ODT 원문 지도"))?;
    let blocks = map.blocks();
    let pics = odt_pictures(&map, &bytes, &blocks);
    // 그림을 보일 수 있는 문단은 잠긴 글이 아니라 빈 본문으로 짓고 그림을 놓는다.
    let shown = |(i, (_, b)): (usize, &(usize, BuildBlock))| if pics.contains_key(&i) { BuildBlock::Para { text: String::new() } } else { b.clone() };
    let build: Vec<BuildBlock> = blocks.iter().enumerate().map(shown).collect();
    let (looks, roots) = map.looks();
    let columns = blocks.iter().zip(0..).filter_map(|((frag, _), i)| Some((i, map.table(*frag)?.columns()))).collect();
    let extras = Extras { pics, columns, ..Extras::default() };
    let (mut engine, links) = DocEngine::from_looked_blocks(&build, &looks, &extras).map_err(|code| EngineError::new(code, "ODT 문서 짓기"))?;
    if links.len() != blocks.len() || links.iter().enumerate().any(|(i, l)| l.block != i || l.para as usize != i) {
        return Err(EngineError::new(ErrorCode::EditFailed, "블록과 문단 대응이 어긋남"));
    }
    let map = Arc::new(map);
    let grids = engine.para_grids();
    let mut cells = BTreeMap::new();
    let mut tables = BTreeMap::new();
    for (i, (frag, _)) in blocks.iter().enumerate() {
        let (Some(t), Some((control, built)), Some((_, texts))) = (map.table(*frag), engine.built_table(i), grids.get(i)) else { continue };
        let fits = built.len() == t.grid.len() && built.iter().zip(&t.grid).all(|(b, g)| *b == (g.row, g.col));
        if !fits {
            eprintln!("빛글: 지은 표의 칸 차례가 원문과 달라 표를 잠금");
        } else {
            tables.insert(i as u32, (control, *frag));
        }
        for (k, texts) in texts.iter().enumerate() {
            let source = t.grid.get(k).filter(|_| fits).and_then(|g| g.cell);
            let part = match source.map(|c| (c, &t.cells[c])) {
                Some((c, cell)) => Part::cell(cell.map.clone(), (*frag, c), cell.locked, texts.clone()),
                None => Part::pad(map.clone(), texts.clone()),
            };
            let at = (i as u32, control, k as u32);
            cells.insert(at, part.framed(&engine, Some(at)));
        }
    }
    let roots = roots.into_iter().map(|r| (r.chain, Arc::new((r.look, r.side)))).collect();
    let fresh = Part::fresh(map.clone());
    let body = Part::body(map, grids.into_iter().map(|g| g.0).collect()).framed(&engine, None);
    // 나누기·합치기에서 종류를 맞추는 명령(`SetBlockKind`)을 엔진이 받게 한다. 번호 목록은 없다.
    engine.set_list_places(Vec::new());
    let orig: Arc<[u8]> = Arc::from(bytes);
    let doc = OdtDoc { orig: orig.clone(), body, cells, tables, fresh, roots, disk: Mutex::new(orig) };
    Ok((engine, SourceKind::Odt(Arc::new(doc))))
}

/// ODT 문서의 저장 한 벌.
pub(crate) struct OdtSnap {
    pub doc: Arc<OdtDoc>,
    pub revision: u64,
    pub page: odt_blocks::Page,
}

/// ODT 저장 한 번(저장 스레드): 고침 옮기기 → `odt::save`(쓰기 + 검증) → (바꿀 것이 없으면 여기서 끝) → 단계 쓰기.
/// 거절·검증 실패면 대상 파일은 그대로이고 저장 상태는 문제(`VerifyFailed`). 지난 모습은 남기지 않는다.
pub(crate) fn save_odt(ctx: &SaveCtx, doc: &SaveDoc, snap: &OdtSnap, dest: &Dest, sources: &BTreeSet<HistorySource>) -> SaveOutcome {
    use SaveOutcome::Problem;
    let odt = &snap.doc;
    let force_fail = force_verify_failure(doc);
    let (target, expect) = match resolve_target(doc, dest) {
        Ok(t) => t,
        Err(out) => return out,
    };
    let edits = match odt_blocks::edits_of(odt, &snap.page) {
        Ok(edits) => edits,
        Err(code) => {
            eprintln!("빛글: ODT 고침을 원문으로 옮기지 못함: {code:?}");
            return Problem(SaveReason::VerifyFailed);
        }
    };
    let bytes: Arc<[u8]> = match odt::save(&odt.orig, &odt.body.map, &edits) {
        Ok(b) => Arc::from(b),
        Err(OdtSaveError::Refused(code)) => {
            eprintln!("빛글: ODT 쓰기 거절: {code:?}");
            return Problem(SaveReason::VerifyFailed);
        }
        Err(OdtSaveError::VerifyFailed(m)) => {
            eprintln!("빛글: ODT 저장본 검증 실패: {}", m.0);
            return Problem(SaveReason::VerifyFailed);
        }
    };
    if force_fail {
        return Problem(SaveReason::VerifyFailed);
    }
    // 디스크에 이미 같은 바이트가 있으면 쓰지 않는다(그 자리 저장만).
    if let (Dest::InPlace, Some(e)) = (dest, &expect) {
        if *odt.disk() == *bytes {
            return SaveOutcome::Saved { stamp: e.clone(), revision: snap.revision, history: None };
        }
    }
    let (stamp, history) = match commit_bytes(ctx, doc, &target, expect.as_ref(), (&bytes, &odt.orig), sources, "ODT") {
        Ok(s) => s,
        Err(out) => return out,
    };
    odt.set_disk(bytes);
    SaveOutcome::Saved { stamp, revision: snap.revision, history }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn markdown_extensions() {
        for (name, want) in [("a.md", true), ("a.MD", true), ("가.markdown", true), ("a.hwpx", false), ("md", false)] {
            assert_eq!(wants_markdown(OsStr::new(name)), want, "{name}");
        }
    }

    #[test]
    fn odt_extension() {
        for (name, want) in [("a.odt", OpenAs::Odt), ("가.ODT", OpenAs::Odt), ("a.md", OpenAs::Markdown), ("a.hwp", OpenAs::Hancom), ("odt", OpenAs::Hancom)] {
            assert_eq!(open_as(OsStr::new(name)), want, "{name}");
        }
    }
}
