//! 원문 지도: 원문 바이트를 빈틈없이 덮는 구간 목록. 구간을 차례로 이으면 원문 바이트와 정확히 같다.
//! pulldown-cmark 0.13.6 `into_offset_iter` 실험으로 확인한 것(2026-12-18):
//! - 문단·제목·HTML·표 행·가로줄 범위는 끝 줄바꿈(LF·CRLF·CR)까지 든다. 울타리 코드·머리말은 닫는 줄에서 끝나고(줄바꿈 빠짐), 들여쓴 코드는 첫 줄 들여쓰기 뒤에서 시작한다.
//! - 인용·목록 안 문단은 첫 줄 줄머리(`> `·`- `·들여쓰기) 뒤에서 시작하나 다음 줄들의 줄머리는 범위 안에 든다. 빽빽한 목록 항목은 Paragraph 없이 글 이벤트가 Item 바로 안에 온다.
//! - 표는 머리 행·행마다 범위가 나오고(칸 범위도 나옴) 정렬 줄(`|---|`)은 어느 행에도 들지 않는다. CRLF 문서도 바이트 범위가 그대로 맞는다.
//! - YAML(`---`) 머리말은 문서 가운데서도 잡히므로 맨 앞 것만 FrontMatter로 본다. 링크 참조 정의(꺼 둔 각주 정의 `[^1]:` 포함)는 이벤트가 없다. CJK 강조 옵션은 0.13.6에 없다.
//!
//! 약속(뒤 과제용):
//! - `Frag.range`는 줄머리도 끝 줄바꿈도 **포함하지 않는다**. 제목·문단·목록 항목 문단은 줄 안 내용의 첫 바이트(표시 기호와
//!   막는 역빗금까지)부터 끝 바이트까지다(ATX의 `# `와 닫는 `#`, 끝 공백, Setext 밑줄 줄은 빈틈에 든다). 그 밖의 조각은
//!   블록 첫 바이트부터 마지막 줄 끝(줄바꿈 앞)까지다.
//! - `Frag.prefix`는 같은 줄에서 `range.start` 앞에 있는 바이트(목록 기호·들여쓰기·`> `·`# `)를 베낀 것이다. 그 바이트는 빈틈에 있다.
//! - `editable`인 조각은 `range`의 바이트를 줄 안 내용(`inline::Read`)이 남김없이 설명한다(W3): 화면 글자마다 원문 자리를 알고,
//!   나머지는 굵게·기울임·취소선·코드·링크의 기호다. 그래서 그 범위만 새 내용으로 바꿔 끼우면 된다. 글과 모양 구간은
//!   `Block.text`·`Block.runs`에, 링크의 주소·제목 원문은 문서의 표 `SourceMap::links`에 있다.

use std::collections::HashMap;
use std::ops::Range;

use pulldown_cmark::{Alignment, Event, Options, Parser, Tag, TagEnd};
use sha2::{Digest, Sha256};

use super::inline::{Mark, Read, Reader, Rich, CELL, MAX_LINKS};
use super::pic::{self, Pic};
use super::table::{self, Table};
use crate::protocol::ErrorCode;

/// 지도를 만들 수 있는 가장 큰 파일. 파일 읽기 한도(`fsio::MAX_FILE_BYTES`, 256MiB)와 같게 둔다
/// (`TOO_LARGE` 문구가 그 수를 적는다). 20MB를 디버그 빌드에서 몇 초 안에 읽는다.
pub const MAX_MD_BYTES: usize = crate::fsio::MAX_FILE_BYTES as usize;

/// 목록·인용이 이보다 깊게 겹친 조각은 잠근다.
const MAX_EDIT_DEPTH: usize = 3;

/// 문서의 줄 끝. 줄바꿈이 하나도 없으면 `Lf`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Eol {
    Lf,
    Crlf,
    /// LF·CRLF·CR(홀로) 가운데 둘 이상, 또는 CR만.
    Mixed,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FragKind {
    Heading {
        level: u8,
        setext: bool,
    },
    Para,
    /// 목록 항목의 첫 문단. `marker`는 원문 기호(`-`·`*`·`+`·`1.`·`2)`).
    ListItemPara {
        marker: String,
    },
    CodeBlock,
    /// 표 하나(머리 줄부터 마지막 줄까지, 정렬 줄도 든다). 내용은 `Block::table`에 있다.
    Table,
    /// 목록·인용 안의 표의 머리 행과 몸 행. 정렬 줄은 빈틈에 든다. 글로만 보인다.
    TableRow,
    Html,
    Rule,
    /// 문서 맨 앞의 YAML(`---`)·TOML(`+++`) 머리말.
    FrontMatter,
    /// 파서가 모르는 문법(링크 참조 정의, 꺼 둔 각주 정의, 문서 가운데의 `---` 덩어리 등). 글자 그대로 보이고 잠긴다.
    Raw,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Frag {
    pub range: Range<usize>,
    pub kind: FragKind,
    /// `range` 바이트의 SHA-256.
    pub hash: [u8; 32],
    pub prefix: String,
    pub editable: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Span {
    /// 그대로 둘 바이트(빈 줄, 줄머리, 표 정렬 줄, 끝 줄바꿈 등).
    Gap(Range<usize>),
    Frag(Frag),
}

impl Span {
    pub fn range(&self) -> Range<usize> {
        match self {
            Span::Gap(r) => r.clone(),
            Span::Frag(f) => f.range.clone(),
        }
    }
}

/// 링크 하나: 글 안의 처음과 끝(글자), 주소. 자리를 모르면 처음과 끝이 같다.
pub type LinkSpan = (u32, u32, String);

/// 화면에 보일 조각 하나(C2가 받는다).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Block {
    /// `SourceMap::spans` 안의 자리. 그 자리는 늘 `Span::Frag`다.
    pub frag: usize,
    pub kind: FragKind,
    /// 화면 글. 줄 안 기호를 걷어 냈고 줄바꿈은 `\n`이다. 잠긴 조각도 글은 준다.
    pub text: String,
    /// 고칠 수 있는 조각이면 글의 모양 구간(글자 수와 모양). 잠긴 조각은 비었다.
    pub runs: Vec<(u32, Mark)>,
    /// 읽지 못해 잠긴 조각의 링크. 고칠 수 있는 조각의 링크는 `runs`에 있다.
    pub links: Vec<LinkSpan>,
    /// 목록 겹 깊이(목록 밖 0, 맨 위 목록 1).
    pub depth: u8,
    /// 가장 바깥이 목록이면 그 목록이 문서에서 몇 번째인가(같은 목록의 조각은 같은 수). 목록 밖·인용 안이면 None.
    pub list: Option<u32>,
    /// 표(`FragKind::Table`)면 그 줄과 칸.
    pub table: Option<Box<Table>>,
    /// 그림 하나만 든 문단이면 그 그림(`text`는 대체 글이다).
    pub pic: Option<Pic>,
}

impl Block {
    /// 줄 안 내용. 잠긴 조각은 모양 없는 글이다.
    pub fn rich(&self) -> Rich {
        Rich::new(self.text.clone(), &self.runs).unwrap_or_else(|| Rich::from(self.text.as_str()))
    }
}

#[derive(Debug, Clone)]
pub struct SourceMap {
    pub spans: Vec<Span>,
    pub eol: Eol,
    pub bom: bool,
    pub final_newline: bool,
    src: String,
    blocks: Vec<Block>,
    links: Vec<String>,
    /// 태그나 그림이 든 제목마다(블록 번호) 그것을 뺀 글.
    heads: HashMap<usize, BareHead>,
    /// 줄 끝의 수: CRLF, LF, 홀로 CR.
    eols: [usize; 3],
}

impl SourceMap {
    /// 원문 바이트로 지도를 만든다. UTF-8이 아니면 `NOT_UTF8`, 너무 크면 `TOO_LARGE`.
    /// 만든 뒤 구간이 원문을 빈틈없이 차례로 덮는지 검사하고, 어긋나면 `CORRUPT`.
    /// 원문의 그림마다 시작하는 자리(글이나 표 칸에 섞인 것까지).
    pub(crate) fn images(&self) -> Vec<usize> {
        let off = if self.bom { '\u{feff}'.len_utf8() } else { 0 };
        let events = Parser::new_ext(&self.src[off..], options()).into_offset_iter();
        events.filter(|(e, _)| matches!(e, Event::Start(Tag::Image { .. }))).map(|(_, r)| r.start + off).collect()
    }

    /// 원문의 그림이 가리키는 주소들(같은 것은 하나로).
    pub(crate) fn image_addresses(&self) -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        for e in Parser::new_ext(&self.src, options()) {
            if let Event::Start(Tag::Image { dest_url, .. }) = e {
                if !out.iter().any(|a| **a == *dest_url) {
                    out.push(dest_url.into_string());
                }
            }
        }
        out
    }

    pub fn parse(bytes: &[u8]) -> Result<SourceMap, ErrorCode> {
        if bytes.len() > MAX_MD_BYTES {
            return Err(ErrorCode::TooLarge);
        }
        let src = std::str::from_utf8(bytes)
            .map_err(|_| ErrorCode::NotUtf8)?
            .to_owned();
        let bom = src.starts_with('\u{feff}');
        let body_start = if bom { '\u{feff}'.len_utf8() } else { 0 };
        let (crlf, lf, cr) = count_eols(bytes);
        let kinds = usize::from(crlf > 0) + usize::from(lf > 0) + usize::from(cr > 0);
        let eol = if kinds > 1 || cr > 0 {
            Eol::Mixed
        } else if crlf > 0 {
            Eol::Crlf
        } else {
            Eol::Lf
        };
        let final_newline = matches!(bytes.last(), Some(b'\n' | b'\r'));

        let (mut pieces, top) = walk(&src, body_start);
        pieces.extend(raw_pieces(&src, body_start, &top));
        let (spans, blocks, links, heads) = assemble(&src, body_start, pieces);
        let map = SourceMap {
            spans,
            eol,
            bom,
            final_newline,
            src,
            blocks,
            links,
            heads,
            eols: [crlf, lf, cr],
        };
        if !map.covers_exactly() {
            return Err(ErrorCode::Corrupt);
        }
        Ok(map)
    }

    /// 원문 바이트 전체(BOM 포함).
    pub fn bytes(&self) -> &[u8] {
        self.src.as_bytes()
    }

    /// 구간 하나의 원문 바이트.
    pub fn slice(&self, span: &Span) -> &[u8] {
        self.src.as_bytes().get(span.range()).unwrap_or(&[])
    }

    /// 구간을 차례로 이은 바이트. 늘 원문과 같다.
    pub fn concat(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(self.src.len());
        for span in &self.spans {
            out.extend_from_slice(self.slice(span));
        }
        out
    }

    /// 화면에 보일 조각 목록(문서 차례).
    pub fn blocks(&self) -> Vec<Block> {
        self.blocks.clone()
    }

    /// `blocks`와 같은 목록을 베끼지 않고 준다(쓰기·검증).
    pub(crate) fn block_list(&self) -> &[Block] {
        &self.blocks
    }

    /// 고칠 수 있는 조각의 링크마다 글 뒤의 원문(`](주소 "제목")`). `Mark::link`가 이 표의 번호(1부터)다.
    pub fn links(&self) -> &[String] {
        &self.links
    }

    /// 블록이 태그나 그림이 든 제목이면 그것을 뺀 글.
    pub(crate) fn bare_head(&self, block: usize) -> Option<&BareHead> {
        self.heads.get(&block)
    }

    /// 새 조각에 쓸 줄 끝: 문서에서 가장 많이 쓴 것. 줄 끝이 없는 문서면 LF다.
    pub fn new_line(&self) -> &'static str {
        let [crlf, lf, cr] = self.eols;
        if crlf > lf && crlf >= cr {
            "\r\n"
        } else if cr > lf {
            "\r"
        } else {
            "\n"
        }
    }

    fn covers_exactly(&self) -> bool {
        let mut cursor = 0;
        for span in &self.spans {
            let r = span.range();
            if r.start != cursor || r.end < r.start || self.src.get(r.clone()).is_none() {
                return false;
            }
            cursor = r.end;
        }
        cursor == self.src.len()
    }
}

/// 제목의 글에서 HTML 태그와 그림(대체 글까지)을 뺀 것. GitHub가 제목의 이름을 짓는 글이다.
#[derive(Debug, Clone, Default)]
pub(crate) struct BareHead {
    /// 줄 나눔은 `\n`이다. 뺀 것 옆의 빈칸은 그대로 있다.
    pub text: String,
    /// `<a name="…">`·`<a id="…">`가 단 이름들.
    pub anchors: Vec<String>,
    /// 뺀 것이 있는가.
    cut: bool,
    /// 열린 그림의 수.
    images: u32,
}

impl BareHead {
    fn feed(&mut self, ev: &Event) {
        match ev {
            Event::Start(Tag::Image { .. }) => (self.cut, self.images) = (true, self.images + 1),
            Event::End(TagEnd::Image) => self.images = self.images.saturating_sub(1),
            _ if self.images > 0 => {}
            Event::Text(s) | Event::Code(s) => self.text.push_str(s),
            Event::InlineHtml(s) if super::inline::is_br(s) => self.text.push('\n'),
            Event::InlineHtml(s) => {
                self.cut = true;
                self.anchors.extend(anchor_of(s));
            }
            Event::SoftBreak | Event::HardBreak if !self.text.ends_with('\n') => self.text.push('\n'),
            _ => {}
        }
    }
}

/// `<a …>` 태그가 단 이름.
fn anchor_of(tag: &str) -> Option<String> {
    let rest = tag.strip_prefix("<a").or_else(|| tag.strip_prefix("<A")).filter(|r| r.starts_with(|c: char| c.is_ascii_whitespace()))?;
    ["name", "id"].iter().find_map(|key| {
        let at = rest.match_indices(key).find(|(i, _)| rest[..*i].ends_with(|c: char| c.is_ascii_whitespace()))?.0;
        let value = rest[at + key.len()..].trim_start().strip_prefix('=')?.trim_start();
        let value = match value.chars().next()? {
            q @ ('"' | '\'') => value[1..].split(q).next()?,
            _ => value.split(|c: char| c.is_ascii_whitespace() || matches!(c, '>' | '/')).next()?,
        };
        (!value.is_empty()).then(|| value.to_owned())
    })
}

/// 조각 후보(해시·줄머리를 붙이기 전).
struct Piece {
    range: Range<usize>,
    kind: FragKind,
    /// 읽은 줄 안 내용. 있으면 고칠 수 있다.
    read: Option<Read>,
    text: String,
    links: Vec<LinkSpan>,
    depth: u8,
    list: Option<u32>,
    table: Option<table::Parsed>,
    /// 그림 하나만 든 문단이면 그 그림과, 지울 수 있는 자리인가.
    pic: Option<(Pic, bool)>,
    /// 태그나 그림이 든 제목이면 그것을 뺀 글.
    bare: Option<BareHead>,
}

/// 읽고 있는 표: 줄마다의 칸들.
struct OpenTable {
    range: Range<usize>,
    aligns: Vec<Alignment>,
    rows: Vec<Vec<table::RawCell>>,
}

enum Ctx {
    /// 문서에서 몇 번째로 시작한 목록인가.
    List(u32),
    Item { marker: String, had_leaf: bool },
    Quote,
    Table,
    Other,
}

struct Leaf {
    kind: FragKind,
    block: Range<usize>,
    inline: Option<Range<usize>>,
    text: String,
    /// 링크마다 `text` 안의 자리(바이트)와 주소.
    links: Vec<(Range<usize>, String)>,
    /// 고칠 수 있는 자리의 글 조각이면 줄 안 내용을 함께 읽는다.
    reader: Option<Reader>,
    nest: u32,
    /// 빽빽한 목록 항목처럼 Paragraph 없이 시작한 글 덩어리.
    implicit: bool,
    depth: u8,
    list: Option<u32>,
    cells: usize,
    /// 표 칸의 글이다.
    cell: bool,
    /// 바로 앞이 `<br>`이다. 이어지는 원문의 줄바꿈은 그 줄 나눔에 든다.
    br: bool,
    pic: pic::Scan,
    /// 제목이면 태그와 그림을 뺀 글.
    bare: Option<BareHead>,
}

enum Fed {
    Continue,
    Done,
    /// 잎이 끝났고, 이 이벤트는 바깥에서 다시 다룬다.
    DoneReprocess,
}

fn count_eols(bytes: &[u8]) -> (usize, usize, usize) {
    let (mut crlf, mut lf, mut cr) = (0, 0, 0);
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'\r' if bytes.get(i + 1) == Some(&b'\n') => {
                crlf += 1;
                i += 1;
            }
            b'\r' => cr += 1,
            b'\n' => lf += 1,
            _ => {}
        }
        i += 1;
    }
    (crlf, lf, cr)
}

fn options() -> Options {
    Options::ENABLE_TABLES
        | Options::ENABLE_STRIKETHROUGH
        | Options::ENABLE_TASKLISTS
        | Options::ENABLE_YAML_STYLE_METADATA_BLOCKS
        | Options::ENABLE_PLUSES_DELIMITED_METADATA_BLOCKS
}

fn is_inline_tag(tag: &Tag) -> bool {
    matches!(
        tag,
        Tag::Emphasis
            | Tag::Strong
            | Tag::Strikethrough
            | Tag::Superscript
            | Tag::Subscript
            | Tag::Link { .. }
            | Tag::Image { .. }
    )
}

/// 파서 이벤트를 따라가며 말단 조각 후보와 맨 위 블록 범위를 모은다. 되부름 없이 스택으로만 돈다.
fn walk(src: &str, off: usize) -> (Vec<Piece>, Vec<Range<usize>>) {
    let body = src.get(off..).unwrap_or("");
    let mut ctx: Vec<Ctx> = Vec::new();
    let mut cur: Option<Leaf> = None;
    let mut pieces = Vec::new();
    let mut top = Vec::new();
    let mut lists = 0;
    let mut open: Option<OpenTable> = None;

    for (ev, r) in Parser::new_ext(body, options()).into_offset_iter() {
        let r = (r.start + off)..(r.end + off);
        if let Some(mut t) = open.take() {
            match (&ev, cur.as_mut()) {
                (Event::End(TagEnd::Table), _) => pieces.push(table_piece(src, t)),
                (Event::Start(Tag::TableHead | Tag::TableRow), _) => {
                    t.rows.push(Vec::new());
                    open = Some(t);
                }
                (Event::Start(Tag::TableCell), _) => {
                    let mut leaf = new_leaf(FragKind::Para, r, &ctx, false);
                    leaf.reader = Some(Reader::in_cell());
                    leaf.cell = true;
                    cur = Some(leaf);
                    open = Some(t);
                }
                (Event::End(TagEnd::TableCell), _) => {
                    if let (Some(leaf), Some(row)) = (cur.take(), t.rows.last_mut()) {
                        row.push(table::RawCell { links: link_spans(&leaf.links, &leaf.text, &leaf.text), text: leaf.text, reader: leaf.reader });
                    }
                    open = Some(t);
                }
                (ev, Some(leaf)) => {
                    feed(src, leaf, ev, &r);
                    open = Some(t);
                }
                _ => open = Some(t),
            }
            continue;
        }
        if let Some(mut leaf) = cur.take() {
            match feed(src, &mut leaf, &ev, &r) {
                Fed::Continue => {
                    cur = Some(leaf);
                    continue;
                }
                Fed::Done => {
                    finish(src, leaf, &mut pieces);
                    continue;
                }
                Fed::DoneReprocess => finish(src, leaf, &mut pieces),
            }
        }
        if ctx.is_empty() && matches!(ev, Event::Start(_) | Event::Rule) {
            top.push(r.clone());
        }
        match ev {
            Event::Start(tag) => match tag {
                Tag::Paragraph => {
                    let kind = para_kind(&mut ctx);
                    cur = Some(new_leaf(kind, r, &ctx, false));
                }
                Tag::Heading { level, .. } => {
                    mark_item_leaf(&mut ctx);
                    let kind = FragKind::Heading {
                        level: level as u8,
                        setext: !is_atx(src, r.start),
                    };
                    cur = Some(new_leaf(kind, r, &ctx, false));
                }
                Tag::CodeBlock(_) => {
                    mark_item_leaf(&mut ctx);
                    cur = Some(new_leaf(FragKind::CodeBlock, r, &ctx, false));
                }
                Tag::HtmlBlock => {
                    mark_item_leaf(&mut ctx);
                    cur = Some(new_leaf(FragKind::Html, r, &ctx, false));
                }
                Tag::MetadataBlock(_) => {
                    let kind = if r.start == off && ctx.is_empty() {
                        FragKind::FrontMatter
                    } else {
                        FragKind::Raw
                    };
                    cur = Some(new_leaf(kind, r, &ctx, false));
                }
                Tag::TableHead | Tag::TableRow => {
                    cur = Some(new_leaf(FragKind::TableRow, r, &ctx, false));
                }
                Tag::List(_) => {
                    ctx.push(Ctx::List(lists));
                    lists += 1;
                }
                Tag::Item => ctx.push(Ctx::Item {
                    marker: marker_at(src, r.start),
                    had_leaf: false,
                }),
                Tag::BlockQuote(_) => ctx.push(Ctx::Quote),
                Tag::Table(aligns) if ctx.is_empty() => open = Some(OpenTable { range: r, aligns, rows: Vec::new() }),
                Tag::Table(_) => ctx.push(Ctx::Table),
                t if is_inline_tag(&t) => {
                    let kind = para_kind(&mut ctx);
                    let mut leaf = new_leaf(kind, r.clone(), &ctx, true);
                    feed(src, &mut leaf, &Event::Start(t), &r);
                    cur = Some(leaf);
                }
                _ => ctx.push(Ctx::Other),
            },
            Event::End(_) => {
                ctx.pop();
            }
            Event::Rule => {
                let range = trim_eol(src, r);
                pieces.push(Piece {
                    range,
                    kind: FragKind::Rule,
                    read: None,
                    text: String::new(),
                    links: Vec::new(),
                    depth: list_depth(&ctx),
                    list: top_list(&ctx),
                    table: None,
                    pic: None,
                    bare: None,
                });
            }
            other => {
                // 빽빽한 목록 항목의 글: Paragraph 없이 온다.
                let kind = para_kind(&mut ctx);
                let mut leaf = new_leaf(kind, r.clone(), &ctx, true);
                feed(src, &mut leaf, &other, &r);
                cur = Some(leaf);
            }
        }
    }
    if let Some(leaf) = cur {
        finish(src, leaf, &mut pieces);
    }
    (pieces, top)
}

/// 다 읽은 표 하나. 원문의 줄과 칸이 파서와 맞지 않으면 원문 글로 보이는 잠긴 조각이 된다.
fn table_piece(src: &str, t: OpenTable) -> Piece {
    let range = trim_eol(src, t.range);
    let table = table::read(src, range.clone(), &t.aligns, t.rows);
    let (kind, text) = match &table {
        Some(_) => (FragKind::Table, String::new()),
        None => (FragKind::Raw, normalize_eol(src.get(range.clone()).unwrap_or(""))),
    };
    Piece { range, kind, read: None, text, links: Vec::new(), depth: 0, list: None, table, pic: None, bare: None }
}

fn list_depth(ctx: &[Ctx]) -> u8 {
    let n = ctx.iter().filter(|c| matches!(c, Ctx::List(_))).count();
    u8::try_from(n).unwrap_or(u8::MAX)
}

fn top_list(ctx: &[Ctx]) -> Option<u32> {
    match ctx.first() {
        Some(Ctx::List(n)) => Some(*n),
        _ => None,
    }
}

fn new_leaf(kind: FragKind, block: Range<usize>, ctx: &[Ctx], implicit: bool) -> Leaf {
    let nested = ctx
        .iter()
        .filter(|c| matches!(c, Ctx::Item { .. } | Ctx::Quote))
        .count();
    let locked = nested > MAX_EDIT_DEPTH
        || ctx
            .iter()
            .any(|c| matches!(c, Ctx::Quote | Ctx::Table | Ctx::Other));
    let reader = (is_text(&kind) && !locked).then(Reader::default);
    let bare = matches!(kind, FragKind::Heading { .. }).then(BareHead::default);
    Leaf {
        kind,
        bare,
        block,
        inline: None,
        text: String::new(),
        links: Vec::new(),
        reader,
        nest: 0,
        implicit,
        depth: list_depth(ctx),
        list: top_list(ctx),
        cells: 0,
        cell: false,
        br: false,
        pic: pic::Scan::default(),
    }
}

fn para_kind(ctx: &mut [Ctx]) -> FragKind {
    if let Some(Ctx::Item { marker, had_leaf }) = ctx.last_mut() {
        if !*had_leaf {
            *had_leaf = true;
            return FragKind::ListItemPara {
                marker: marker.clone(),
            };
        }
    }
    FragKind::Para
}

fn mark_item_leaf(ctx: &mut [Ctx]) {
    if let Some(Ctx::Item { had_leaf, .. }) = ctx.last_mut() {
        *had_leaf = true;
    }
}

/// 목록 항목 범위의 첫 낱말(기호). 길어도 열 글자까지만. 탭 하나를 바깥 항목과 나눠 쓴 겹 항목이면 파서가 주는 범위가 앞 줄의 줄바꿈부터다.
fn marker_at(src: &str, start: usize) -> String {
    src.get(start..)
        .unwrap_or("")
        .trim_ascii_start()
        .chars()
        .take_while(|c| !c.is_whitespace())
        .take(10)
        .collect()
}

/// 제목 범위가 `#` 1~6개와 공백·줄 끝으로 시작하면 ATX.
fn is_atx(src: &str, start: usize) -> bool {
    let s = src.get(start..).unwrap_or("");
    let hashes = s.bytes().take_while(|b| *b == b'#').count();
    (1..=6).contains(&hashes)
        && matches!(
            s.as_bytes().get(hashes),
            None | Some(b' ' | b'\t' | b'\n' | b'\r')
        )
}

fn trim_eol(src: &str, r: Range<usize>) -> Range<usize> {
    let bytes = src.as_bytes();
    let mut end = r.end.min(bytes.len());
    while end > r.start && matches!(bytes.get(end - 1), Some(b'\n' | b'\r')) {
        end -= 1;
    }
    r.start..end
}

fn extend(inline: &mut Option<Range<usize>>, r: &Range<usize>) {
    *inline = Some(match inline.take() {
        None => r.clone(),
        Some(cur) => cur.start.min(r.start)..cur.end.max(r.end),
    });
}

/// 줄 안 내용이 있는 조각의 종류인가.
fn is_text(kind: &FragKind) -> bool {
    matches!(kind, FragKind::Heading { .. } | FragKind::Para | FragKind::ListItemPara { .. })
}

fn feed(src: &str, leaf: &mut Leaf, ev: &Event, r: &Range<usize>) -> Fed {
    let fed = feed_text(leaf, ev, r);
    if matches!(fed, Fed::Continue) {
        match ev {
            Event::Start(tag) => leaf.links.extend(super::inline::address_of(tag).map(|a| (leaf.text.len()..leaf.text.len(), a))),
            Event::End(TagEnd::Link) => leaf.links.last_mut().into_iter().for_each(|l| l.0.end = leaf.text.len()),
            _ => {}
        }
        leaf.pic.feed(ev);
        if let Some(bare) = leaf.bare.as_mut() {
            bare.feed(ev);
        }
    }
    if let (Fed::Continue, Some(reader)) = (&fed, leaf.reader.as_mut()) {
        reader.feed(src, ev, r);
    }
    fed
}

fn feed_text(leaf: &mut Leaf, ev: &Event, r: &Range<usize>) -> Fed {
    let after_br = std::mem::take(&mut leaf.br);
    match ev {
        Event::Start(tag) => {
            if leaf.implicit && leaf.nest == 0 && !is_inline_tag(tag) {
                return Fed::DoneReprocess;
            }
            leaf.nest += 1;
            extend(&mut leaf.inline, r);
            if matches!(tag, Tag::TableCell) {
                if leaf.cells > 0 {
                    leaf.text.push_str(" | ");
                }
                leaf.cells += 1;
            }
        }
        Event::End(_) => {
            if leaf.nest == 0 {
                return if leaf.implicit {
                    Fed::DoneReprocess
                } else {
                    Fed::Done
                };
            }
            leaf.nest -= 1;
        }
        Event::Rule => {
            if leaf.implicit {
                return Fed::DoneReprocess;
            }
        }
        Event::Text(s) => {
            extend(&mut leaf.inline, r);
            leaf.text.push_str(s);
        }
        Event::InlineHtml(s) if super::inline::is_br(s) => {
            extend(&mut leaf.inline, r);
            leaf.text.push('\n');
            leaf.br = !leaf.cell;
        }
        Event::Code(s)
        | Event::InlineMath(s)
        | Event::DisplayMath(s)
        | Event::Html(s)
        | Event::InlineHtml(s) => {
            extend(&mut leaf.inline, r);
            leaf.text.push_str(s);
        }
        Event::FootnoteReference(s) => {
            extend(&mut leaf.inline, r);
            leaf.text.push_str("[^");
            leaf.text.push_str(s);
            leaf.text.push(']');
        }
        Event::SoftBreak => {
            extend(&mut leaf.inline, r);
            leaf.text.push_str(if after_br { "" } else { " " });
        }
        Event::HardBreak => {
            extend(&mut leaf.inline, r);
            leaf.text.push('\n');
        }
        Event::TaskListMarker(done) => {
            extend(&mut leaf.inline, r);
            leaf.text.push_str(if *done { "☑ " } else { "☐ " });
        }
    }
    Fed::Continue
}

/// 읽은 글 `text` 안의 링크를 화면 글 `shown`의 글자 자리로.
fn link_spans(links: &[(Range<usize>, String)], text: &str, shown: &str) -> Vec<LinkSpan> {
    let known = text == shown;
    let (mut byte, mut char) = (0, 0u32);
    let mut to = |at: usize| {
        char += text.get(byte..at).map_or(0, |s| s.chars().count()) as u32;
        byte = at;
        char
    };
    links.iter().map(|(r, a)| if known { (to(r.start), to(r.end), a.clone()) } else { (0, 0, a.clone()) }).collect()
}

/// 화면 글의 줄바꿈을 `\n`으로 맞춘다.
fn normalize_eol(s: &str) -> String {
    s.replace("\r\n", "\n").replace('\r', "\n")
}

fn finish(src: &str, leaf: Leaf, pieces: &mut Vec<Piece>) {
    let mut range = match &leaf.inline {
        Some(r) if is_text(&leaf.kind) => trim_eol(src, r.clone()),
        _ => trim_eol(src, leaf.block.clone()),
    };
    if range.is_empty() {
        return;
    }
    if is_text(&leaf.kind) && leaf.inline.is_some() && range.start > 0 && src.as_bytes()[range.start - 1] == b'\\' {
        // 막은 글자로 시작하면 파서는 역빗금 뒤부터 준다. 줄머리에는 역빗금이 없으므로 이 역빗금은 글의 것이다.
        range.start -= 1;
    }
    let Some(slice) = src.get(range.clone()) else {
        return; // 범위가 이상하면 조각을 만들지 않는다(바이트는 빈틈에 남는다).
    };
    let pic = leaf.pic.done().filter(|_| matches!(leaf.kind, FragKind::Para | FragKind::ListItemPara { .. }) && !leaf.cell);
    let pic = pic.map(|p| (p, leaf.reader.is_some()));
    let read = leaf.reader.and_then(|r| r.finish(src, &range)).filter(|_| pic.is_none());
    let read = read.filter(|r| r.rich.text == leaf.text && !leaf.text.chars().any(|c| c.is_control() && !matches!(c, '\t' | '\n')));
    let text = match leaf.kind {
        FragKind::CodeBlock | FragKind::FrontMatter => {
            let t = normalize_eol(&leaf.text);
            t.strip_suffix('\n').map(str::to_owned).unwrap_or(t)
        }
        FragKind::Html | FragKind::Raw => normalize_eol(slice),
        _ => normalize_eol(&leaf.text),
    };
    // 원문 그대로 보이는 조각에는 주소도 보인다.
    let links = if matches!(leaf.kind, FragKind::Html | FragKind::Raw) { Vec::new() } else { link_spans(&leaf.links, &leaf.text, &text) };
    pieces.push(Piece {
        range,
        kind: leaf.kind,
        read,
        text,
        links,
        depth: leaf.depth,
        list: leaf.list,
        table: None,
        pic,
        bare: leaf.bare.filter(|b| b.cut),
    });
}

/// 맨 위 블록 밖에 남은 글 줄(링크 참조 정의 등)을 Raw 조각으로 만든다.
fn raw_pieces(src: &str, off: usize, top: &[Range<usize>]) -> Vec<Piece> {
    let mut sorted: Vec<Range<usize>> = top.to_vec();
    sorted.sort_by_key(|r| r.start);
    let mut uncovered = Vec::new();
    let mut cursor = off;
    for r in sorted {
        if r.start > cursor {
            uncovered.push(cursor..r.start);
        }
        cursor = cursor.max(r.end);
    }
    if cursor < src.len() {
        uncovered.push(cursor..src.len());
    }
    let bytes = src.as_bytes();
    let mut out = Vec::new();
    for region in uncovered {
        let mut line_start = region.start;
        let mut i = region.start;
        while i <= region.end {
            let at_end = i == region.end;
            let is_eol = !at_end && matches!(bytes.get(i), Some(b'\n' | b'\r'));
            if at_end || is_eol {
                let line = line_start..i;
                let has_text = bytes
                    .get(line.clone())
                    .is_some_and(|l| l.iter().any(|b| !b.is_ascii_whitespace()));
                if has_text {
                    if let Some(s) = src.get(line.clone()) {
                        out.push(Piece {
                            range: line,
                            kind: FragKind::Raw,
                            read: None,
                            text: s.to_owned(),
                            links: Vec::new(),
                            depth: 0,
                            list: None,
                            table: None,
                            pic: None,
                            bare: None,
                        });
                    }
                }
                line_start = i + 1;
            }
            i += 1;
        }
    }
    out
}

fn prefix_of(src: &str, off: usize, start: usize) -> String {
    let line_start = src
        .get(..start)
        .and_then(|s| s.rfind(['\n', '\r']))
        .map_or(off, |i| i + 1)
        .max(off);
    src.get(line_start..start).unwrap_or("").to_owned()
}

/// 후보를 차례로 놓고 사이를 빈틈으로 채운다. 겹치는 후보는 하나의 잠긴 Raw로 합친다.
/// 문서의 링크 표. 원문이 같으면 한 번호다(나눈 링크를 다시 붙이면 하나가 된다).
#[derive(Default)]
struct Links {
    all: Vec<String>,
    seen: HashMap<String, u16>,
}

impl Links {
    /// 이 원문의 번호. 표가 가득 찼으면 `None`.
    fn number(&mut self, raw: &str) -> Option<u16> {
        if let Some(n) = self.seen.get(raw) {
            return Some(*n);
        }
        let n = u16::try_from(self.all.len() + 1).ok().filter(|n| usize::from(*n) <= MAX_LINKS)?;
        self.all.push(raw.to_owned());
        self.seen.insert(raw.to_owned(), n);
        Some(n)
    }

    /// `from`의 번호를 쓴 구간들을 이 표의 번호로.
    fn renumber(&mut self, text: &Rich, from: &[String]) -> Option<Vec<(u32, Mark)>> {
        let mut runs = Vec::with_capacity(text.runs().len());
        for (n, m) in text.runs() {
            let link = match m.link.checked_sub(1) {
                Some(i) => self.number(from.get(usize::from(i))?)?,
                None => 0,
            };
            runs.push((*n, Mark { link, ..*m }));
        }
        Rich::new(text.text.clone(), &runs).map(|r| r.runs().to_vec())
    }
}

impl Links {
    /// 표의 칸마다 읽은 글을 이 표의 링크 번호로 적는다. 링크가 넘치면 그 칸만 잠근다.
    fn adopt(&mut self, t: table::Parsed) -> Table {
        let mut table = t.table;
        for (row, reads) in table.rows.iter_mut().zip(t.reads) {
            for (cell, read) in row.cells.iter_mut().zip(reads) {
                match read.and_then(|r| self.renumber(&r.rich, &r.links)) {
                    Some(runs) => (cell.runs, cell.links) = (runs, Vec::new()),
                    None => cell.editable = false,
                }
            }
        }
        table
    }
}

fn assemble(src: &str, off: usize, mut pieces: Vec<Piece>) -> (Vec<Span>, Vec<Block>, Vec<String>, HashMap<usize, BareHead>) {
    pieces.sort_by_key(|p| p.range.start);
    let mut merged: Vec<Piece> = Vec::with_capacity(pieces.len());
    for p in pieces {
        if let Some(last) = merged.last_mut() {
            if p.range.start < last.range.end {
                last.range.end = last.range.end.max(p.range.end);
                last.kind = FragKind::Raw;
                last.read = None;
                last.links = Vec::new();
                last.table = None;
                last.pic = None;
                last.bare = None;
                last.text = normalize_eol(src.get(last.range.clone()).unwrap_or(""));
                continue;
            }
        }
        merged.push(p);
    }
    let mut spans = Vec::with_capacity(merged.len() * 2 + 1);
    let mut blocks = Vec::with_capacity(merged.len());
    let mut links = Links::default();
    let mut heads = HashMap::new();
    let mut cursor = 0;
    for p in merged {
        let Some(slice) = src.get(p.range.clone()) else {
            continue;
        };
        if p.range.start > cursor {
            spans.push(Span::Gap(cursor..p.range.start));
        }
        let hash: [u8; 32] = Sha256::digest(slice.as_bytes()).into();
        let prefix = prefix_of(src, off, p.range.start);
        cursor = p.range.end;
        // 조각 안 링크 번호를 문서의 번호로.
        let runs = p.read.and_then(|r| links.renumber(&r.rich, &r.links));
        let sound = p.table.as_ref().is_some_and(|t| t.sound);
        let table = p.table.map(|t| Box::new(links.adopt(t)));
        let read = runs.is_some();
        let editable = read || sound || matches!(p.pic, Some((_, true)));
        let runs = runs.unwrap_or_default();
        spans.push(Span::Frag(Frag {
            range: p.range,
            kind: p.kind.clone(),
            hash,
            prefix,
            editable,
        }));
        if let Some(bare) = p.bare {
            heads.insert(blocks.len(), bare);
        }
        blocks.push(Block {
            frag: spans.len() - 1,
            kind: p.kind,
            text: p.text,
            runs,
            links: if read { Vec::new() } else { p.links },
            depth: p.depth,
            list: p.list,
            table,
            pic: p.pic.map(|p| p.0),
        });
    }
    if cursor < src.len() {
        spans.push(Span::Gap(cursor..src.len()));
    }
    (spans, blocks, links.all, heads)
}

/// 줄머리 `head` 뒤에 놓인 줄 안 내용 `text`만 따로 파싱한다. 조각이 꼭 하나이고 그 내용이 `text`를 처음부터 끝까지
/// 설명할 때만 준다(자리는 `text` 안의 것). 편집 전 검사와 쓰기가 문서 전체를 파싱하지 않고 확인하는 길이다.
pub(super) fn read_alone(head: &str, text: &str) -> Option<Read> {
    if head == CELL {
        // 표의 칸: 한 칸짜리 표에 넣어 본다.
        const TOP: &str = "|h|\n|---|\n| ";
        let src = [TOP, text, " |"].concat();
        let t = one_table(&src)?;
        let cell = t.table.rows.get(1).filter(|_| t.sound && t.table.rows.len() == 2)?.cells.first()?;
        let whole = cell.editable && cell.range == (TOP.len()..TOP.len() + text.len());
        return t.reads.into_iter().nth(1)?.into_iter().next()?.filter(|_| whole).map(|r| r.moved(TOP.len()));
    }
    let src = [head, text].concat();
    let (pieces, top) = walk(&src, 0);
    let mut it = pieces.into_iter();
    let p = it.next().filter(|p| it.next().is_none() && top.len() == 1 && p.range == (head.len()..src.len()))?;
    let kind = match head {
        "" => p.kind == FragKind::Para,
        _ if head.starts_with('#') => matches!(p.kind, FragKind::Heading { setext: false, .. }),
        _ => matches!(p.kind, FragKind::ListItemPara { .. }),
    };
    p.read.filter(|_| kind).map(|r| r.moved(head.len()))
}

/// 표 하나로만 된 원문을 읽는다.
fn one_table(src: &str) -> Option<table::Parsed> {
    let (pieces, top) = walk(src, 0);
    let mut it = pieces.into_iter();
    it.next().filter(|p| it.next().is_none() && top.len() == 1 && p.range == (0..src.len()))?.table
}

/// 표 하나로만 된 원문의 표와 그 링크 표. 고칠 수 없게 읽히면 `None`.
pub(super) fn table_alone(src: &str) -> Option<(Table, Vec<String>)> {
    let t = one_table(src).filter(|t| t.sound)?;
    let mut links = Links::default();
    let table = links.adopt(t);
    Some((table, links.all))
}
