//! 원문 지도: 원문 바이트를 빈틈없이 덮는 구간 목록. 구간을 차례로 이으면 원문 바이트와 정확히 같다.
//! pulldown-cmark 0.13.6 `into_offset_iter` 실험으로 확인한 것(2026-12-18):
//! - 문단·제목·HTML·표 행·가로줄 범위는 끝 줄바꿈(LF·CRLF·CR)까지 든다. 울타리 코드·머리말은 닫는 줄에서 끝나고(줄바꿈 빠짐), 들여쓴 코드는 첫 줄 들여쓰기 뒤에서 시작한다.
//! - 인용·목록 안 문단은 첫 줄 줄머리(`> `·`- `·들여쓰기) 뒤에서 시작하나 다음 줄들의 줄머리는 범위 안에 든다. 빽빽한 목록 항목은 Paragraph 없이 글 이벤트가 Item 바로 안에 온다.
//! - 표는 머리 행·행마다 범위가 나오고(칸 범위도 나옴) 정렬 줄(`|---|`)은 어느 행에도 들지 않는다. CRLF 문서도 바이트 범위가 그대로 맞는다.
//! - YAML(`---`) 머리말은 문서 가운데서도 잡히므로 맨 앞 것만 FrontMatter로 본다. 링크 참조 정의(꺼 둔 각주 정의 `[^1]:` 포함)는 이벤트가 없다. CJK 강조 옵션은 0.13.6에 없다.
//!
//! 약속(뒤 과제용):
//! - `Frag.range`는 줄머리도 끝 줄바꿈도 **포함하지 않는다**. 제목·문단·목록 항목 문단은 화면 글의 첫 바이트부터
//!   끝 바이트까지다(ATX의 `# `와 닫는 `#`, 끝 공백, Setext 밑줄 줄은 빈틈에 든다). 그 밖의 조각은 블록 첫 바이트부터
//!   마지막 줄 끝(줄바꿈 앞)까지다.
//! - `Frag.prefix`는 같은 줄에서 `range.start` 앞에 있는 바이트(목록 기호·들여쓰기·`> `·`# `)를 베낀 것이다. 그 바이트는 빈틈에 있다.
//! - `editable`인 조각은 한 줄이고 `range`의 바이트가 화면 글과 글자 그대로 같다. 그래서 그 범위만 새 글로 바꿔 끼우면 된다.

use std::ops::Range;

use pulldown_cmark::{Event, Options, Parser, Tag};
use sha2::{Digest, Sha256};

use crate::protocol::ErrorCode;

/// 지도를 만들 수 있는 가장 큰 파일. 파일 읽기 한도(`fsio::MAX_FILE_BYTES`, 256MiB)와 같게 둔다
/// (`TOO_LARGE` 문구가 그 수를 적는다). 20MB를 디버그 빌드에서 몇 초 안에 읽는다.
pub const MAX_MD_BYTES: usize = crate::fsio::MAX_FILE_BYTES as usize;

/// 목록·인용이 이보다 깊게 겹친 조각은 잠근다.
const MAX_EDIT_DEPTH: usize = 3;

/// 이 글자가 하나라도 든 조각은 첫 바퀴에서 잠근다. 줄 안 문법이거나, 꺼 둔 확장(각주·수식·위키링크)의 시작일 수 있다.
const RISKY: &[char] = &[
    '*', '_', '`', '[', ']', '<', '>', '&', '\\', '|', '~', '$', '^', '#',
];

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
    /// 표의 머리 행과 몸 행. 정렬 줄은 빈틈에 든다.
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

/// 화면에 보일 조각 하나(C2가 받는다).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Block {
    /// `SourceMap::spans` 안의 자리. 그 자리는 늘 `Span::Frag`다.
    pub frag: usize,
    pub kind: FragKind,
    /// 화면 글. 줄 안 기호를 걷어 냈고 줄바꿈은 `\n`이다. 잠긴 조각도 글은 준다.
    pub text: String,
    /// 목록 겹 깊이(목록 밖 0, 맨 위 목록 1).
    pub depth: u8,
    /// 가장 바깥이 목록이면 그 목록이 문서에서 몇 번째인가(같은 목록의 조각은 같은 수). 목록 밖·인용 안이면 None.
    pub list: Option<u32>,
}

#[derive(Debug, Clone)]
pub struct SourceMap {
    pub spans: Vec<Span>,
    pub eol: Eol,
    pub bom: bool,
    pub final_newline: bool,
    src: String,
    blocks: Vec<Block>,
    crlf_count: usize,
    lf_count: usize,
}

impl SourceMap {
    /// 원문 바이트로 지도를 만든다. UTF-8이 아니면 `NOT_UTF8`, 너무 크면 `TOO_LARGE`.
    /// 만든 뒤 구간이 원문을 빈틈없이 차례로 덮는지 검사하고, 어긋나면 `CORRUPT`.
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
        let (spans, blocks) = assemble(&src, body_start, pieces);
        let map = SourceMap {
            spans,
            eol,
            bom,
            final_newline,
            src,
            blocks,
            crlf_count: crlf,
            lf_count: lf + cr,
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

    /// 새 조각에 쓸 줄 끝: 문서에서 더 많이 쓴 것.
    pub fn new_line(&self) -> &'static str {
        if self.crlf_count > self.lf_count {
            "\r\n"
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

/// 조각 후보(해시·줄머리를 붙이기 전).
struct Piece {
    range: Range<usize>,
    kind: FragKind,
    editable: bool,
    text: String,
    depth: u8,
    list: Option<u32>,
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
    plain: bool,
    nest: u32,
    /// 빽빽한 목록 항목처럼 Paragraph 없이 시작한 글 덩어리.
    implicit: bool,
    locked: bool,
    depth: u8,
    list: Option<u32>,
    cells: usize,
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

    for (ev, r) in Parser::new_ext(body, options()).into_offset_iter() {
        let r = (r.start + off)..(r.end + off);
        if let Some(mut leaf) = cur.take() {
            match feed(&mut leaf, &ev, &r) {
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
                Tag::Table(_) => ctx.push(Ctx::Table),
                t if is_inline_tag(&t) => {
                    let kind = para_kind(&mut ctx);
                    let mut leaf = new_leaf(kind, r.clone(), &ctx, true);
                    feed(&mut leaf, &Event::Start(t), &r);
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
                    editable: false,
                    text: String::new(),
                    depth: list_depth(&ctx),
                    list: top_list(&ctx),
                });
            }
            other => {
                // 빽빽한 목록 항목의 글: Paragraph 없이 온다.
                let kind = para_kind(&mut ctx);
                let mut leaf = new_leaf(kind, r.clone(), &ctx, true);
                feed(&mut leaf, &other, &r);
                cur = Some(leaf);
            }
        }
    }
    if let Some(leaf) = cur {
        finish(src, leaf, &mut pieces);
    }
    (pieces, top)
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
    Leaf {
        kind,
        block,
        inline: None,
        text: String::new(),
        plain: true,
        nest: 0,
        implicit,
        locked,
        depth: list_depth(ctx),
        list: top_list(ctx),
        cells: 0,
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

/// 목록 항목 범위의 첫 낱말(기호). 길어도 열 글자까지만.
fn marker_at(src: &str, start: usize) -> String {
    src.get(start..)
        .unwrap_or("")
        .trim_start_matches([' ', '\t'])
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

fn feed(leaf: &mut Leaf, ev: &Event, r: &Range<usize>) -> Fed {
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
            } else {
                leaf.plain = false;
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
        Event::Code(s)
        | Event::InlineMath(s)
        | Event::DisplayMath(s)
        | Event::Html(s)
        | Event::InlineHtml(s) => {
            extend(&mut leaf.inline, r);
            leaf.text.push_str(s);
            leaf.plain = false;
        }
        Event::FootnoteReference(s) => {
            extend(&mut leaf.inline, r);
            leaf.text.push_str("[^");
            leaf.text.push_str(s);
            leaf.text.push(']');
            leaf.plain = false;
        }
        Event::SoftBreak => {
            extend(&mut leaf.inline, r);
            leaf.text.push(' ');
            leaf.plain = false;
        }
        Event::HardBreak => {
            extend(&mut leaf.inline, r);
            leaf.text.push('\n');
            leaf.plain = false;
        }
        Event::TaskListMarker(done) => {
            extend(&mut leaf.inline, r);
            leaf.text.push_str(if *done { "☑ " } else { "☐ " });
            leaf.plain = false;
        }
    }
    Fed::Continue
}

/// 화면 글의 줄바꿈을 `\n`으로 맞춘다.
fn normalize_eol(s: &str) -> String {
    s.replace("\r\n", "\n").replace('\r', "\n")
}

fn finish(src: &str, leaf: Leaf, pieces: &mut Vec<Piece>) {
    let text_kind = matches!(
        leaf.kind,
        FragKind::Heading { .. } | FragKind::Para | FragKind::ListItemPara { .. }
    );
    let range = match (&leaf.inline, text_kind) {
        (Some(r), true) => trim_eol(src, r.clone()),
        _ => trim_eol(src, leaf.block.clone()),
    };
    let Some(slice) = src.get(range.clone()) else {
        return; // 범위가 이상하면 조각을 만들지 않는다(바이트는 빈틈에 남는다).
    };
    if range.is_empty() {
        return;
    }
    let editable = text_kind
        && !leaf.locked
        && leaf.plain
        && leaf.inline.is_some()
        && slice == leaf.text
        && !slice.contains(['\n', '\r'])
        && !slice.contains(RISKY)
        && !slice.chars().any(|c| c.is_control() && c != '\t');
    let text = match leaf.kind {
        FragKind::CodeBlock | FragKind::FrontMatter => {
            let t = normalize_eol(&leaf.text);
            t.strip_suffix('\n').map(str::to_owned).unwrap_or(t)
        }
        FragKind::Html | FragKind::Raw => normalize_eol(slice),
        _ => normalize_eol(&leaf.text),
    };
    pieces.push(Piece {
        range,
        kind: leaf.kind,
        editable,
        text,
        depth: leaf.depth,
        list: leaf.list,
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
                            editable: false,
                            text: s.to_owned(),
                            depth: 0,
                            list: None,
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
fn assemble(src: &str, off: usize, mut pieces: Vec<Piece>) -> (Vec<Span>, Vec<Block>) {
    pieces.sort_by_key(|p| p.range.start);
    let mut merged: Vec<Piece> = Vec::with_capacity(pieces.len());
    for p in pieces {
        if let Some(last) = merged.last_mut() {
            if p.range.start < last.range.end {
                last.range.end = last.range.end.max(p.range.end);
                last.kind = FragKind::Raw;
                last.editable = false;
                last.text = normalize_eol(src.get(last.range.clone()).unwrap_or(""));
                continue;
            }
        }
        merged.push(p);
    }
    let mut spans = Vec::with_capacity(merged.len() * 2 + 1);
    let mut blocks = Vec::with_capacity(merged.len());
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
        spans.push(Span::Frag(Frag {
            range: p.range,
            kind: p.kind.clone(),
            hash,
            prefix,
            editable: p.editable,
        }));
        blocks.push(Block {
            frag: spans.len() - 1,
            kind: p.kind,
            text: p.text,
            depth: p.depth,
            list: p.list,
        });
    }
    if cursor < src.len() {
        spans.push(Span::Gap(cursor..src.len()));
    }
    (spans, blocks)
}
