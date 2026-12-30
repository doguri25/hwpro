//! 마크다운 쓰기와 검증(첫 바퀴 C3, 종류 바꾸기 W2). 원문 지도(`map`) 위에서 고친 말단 조각의 줄만 새로 쓰고, 나머지
//! 바이트(빈틈·안 고친 조각)는 원문 그대로 둔다.
//!
//! 문서를 조각의 줄(줄머리부터 마지막 줄 끝까지)과 그 사이 빈틈으로 보고 차례로 잇는다.
//! - 글 바꾸기: 고칠 수 있는 조각(`Frag.editable`)의 `range`만 새 줄 안 내용(`inline::write`, W3)으로 바꾼다. 줄머리
//!   (`# `·`- `·들여쓰기)와 줄 끝은 그대로다. 줄 안 내용은 바뀐 글자만 새로 쓰고 나머지 바이트를 지킨다.
//! - 종류 바꾸기: 그 조각의 줄 전체를 새 줄머리와 글로 다시 쓴다(닫는 `#`은 없앤다).
//! - 새 조각: 이웃 조각 다음 줄에 넣는다. 제목은 `#`×수준과 빈칸, 본문은 이웃 문단의 들여쓰기.
//!   글머리표는 이어지는 목록의 기호, 없으면 바로 뒤 목록의 것, 없으면 문서에서 가장 많이 쓴 것, 없으면 `-`.
//!   번호는 앞 항목 + 1(이웃 항목이 모두 같은 번호면 그 번호), 목록의 첫 항목이면 1. 번호 뒤 글자(`.`·`)`)와 들여쓰기도
//!   이웃을 따른다. 뒤 항목의 번호는 고치지 않는다(마크다운은 첫 번호부터 세므로 보이는 번호는 맞다).
//! - 지우기: 고칠 수 있는 조각의 줄(Setext면 밑줄 줄까지)을 지우고, 앞뒤가 모두 빈 줄이면 빈 줄 하나를 함께 지운다.
//!   마지막 줄이면 앞의 빈 줄을 지워 끝 줄바꿈 유무를 지킨다. 지운 자리에서 앞뒤가 한 문단으로 붙게 되면 빈 줄을 둔다.
//! - 빈 줄: 종류를 바꾼 조각과 새 조각에 닿은 빈틈만 고친다. 종류가 다른 이웃 사이에는 빈 줄이 있어야 하고(없으면 하나),
//!   같은 목록의 항목끼리는 그 목록이 빽빽하면 빽빽하게, 성기면 빈 줄을 둔다. 새 항목이 목록에 들어갈 때도 같다.
//! - 줄 끝은 그 자리 것(이웃 줄의 줄 끝, 없으면 `SourceMap::new_line`). BOM·끝 줄바꿈 유무는 건드리지 않는다.
//! - 이스케이프: 줄 안 문법·꺼 둔 확장의 글자(`\` `` ` `` `*` `_` `[` `]` `<` `>` `&` `|` `~` `#` `$` `^`)는 언제나,
//!   줄 앞의 `-`·`+`·`=`·번호 뒤 `.`/`)`는 그 자리에서 역빗금으로 막는다. 앞뒤 공백·탭은 문자 참조(`&#32;`·`&#9;`)로
//!   쓴다(파서가 앞뒤 공백을 걷어 내므로). 기준은 "다시 파싱한 그 조각의 글이 화면 글과 같다"이고, 넘치게 막아도 된다.
//!
//! 검증(`verify`) 넷: ① 새 지도의 구간을 이으면 출력과 같다 ② 안 고친 조각의 바이트(해시)·종류·목록 깊이와 읽은 글·구간이 원래와 같고,
//! 차례가 그대로인 이웃 조각 사이·맨 앞·맨 끝 빈틈 바이트도 원래와 같다. 새 조각·종류를 바꾼 조각·지운 조각에 닿은 빈틈에는
//! 공백·줄바꿈·그 조각의 줄머리와, 원래 거기 있던 글 줄(표 정렬 줄 따위)만 있다 ③ 다시 파싱한 고친·새 조각의 글이 화면
//! 글과, 모양 구간(굵게·기울임·취소선·코드, 링크의 주소·제목 바이트)이 화면 모양과 같고, 종류가 바뀐 조각과 새 조각의 종류·목록 깊이가 정한 것과 정확히 같다. 조각 수와 차례가 기대와 같다
//! ④ 줄 끝 종류·BOM·끝 줄바꿈이 같다.
//!
//! `write_checked`는 쓰고 검증해서, 어긋난 까닭이 지운 조각이면(딸린 목록이 부모를 잃는 따위) 그 조각의 줄머리만 남기거나
//! (`Keep::Marker`) 빈칸 하나짜리 글로 남겨(`Keep::Blank`) 다시 쓴다. 저장이 막혀 글이 디스크에 못 가는 일을 막으려는
//! 것이고, 검증은 느슨해지지 않는다.

use std::collections::BTreeMap;
use std::ops::Range;
use std::sync::LazyLock;

use super::inline::{self, escape_in, Rich, ATX, ITEM};
use super::map::{Block, Frag, FragKind, SourceMap, Span};
use super::pic::{self, Pic};
use super::table::{self, Grid};
use crate::engine::ParaKind;
use crate::protocol::ErrorCode;

/// 저장할 고침. 조각 번호는 `SourceMap::spans` 안의 자리(그 자리는 늘 `Span::Frag`), 링크 번호는 `links`의 것.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MdEdits {
    /// 글을 바꿀 조각(고칠 수 있는 조각만)과 새 글.
    pub edited: Vec<(usize, Rich)>,
    /// 종류를 바꿀 조각(고칠 수 있는 조각만)과 새 종류, 글(그대로여도 적는다).
    pub rekind: Vec<(usize, ParaKind, Rich)>,
    /// 내용이나 짜임을 바꿀 표(고칠 수 있는 표 조각만)와 새 모습.
    pub tables: Vec<(usize, Grid)>,
    /// 새 조각. 같은 자리는 적은 차례대로 놓인다.
    pub added: Vec<NewFrag>,
    /// 지울 조각(고칠 수 있는 조각만).
    pub removed: Vec<usize>,
    /// 지우되 자리를 남길 조각(`removed`에 든 것만). `write_checked`가 정한다.
    pub kept: Vec<(usize, Keep)>,
    /// 링크 표. `SourceMap::links` 뒤에 새로 건 링크를 이은 것이다. 비었으면 지도의 것을 쓴다.
    pub links: Vec<String>,
    /// 새 번호를 앞 번호와 같게 쓴다(자릿수가 늘면 딸린 목록이 어긋날 때). `write_checked`가 정한다.
    pub same_numbers: bool,
}

/// 새 조각 하나: 조각 `after` 뒤(`None` = 문서 맨 앞)에 놓을 글(빈 글은 안 된다)과 종류.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewFrag {
    pub after: Option<usize>,
    pub kind: ParaKind,
    pub text: Rich,
    /// 새 표면 그 모습(`text`는 비고 `kind`는 본문이다).
    pub grid: Option<Grid>,
    /// 새 그림이면 그 주소와 대체 글(`text`는 비고 `kind`는 본문이다).
    pub pic: Option<Pic>,
    /// 바로 뒤에 올 원래 조각에서 나뉜 앞 문단이다: 목록이면 앞 목록이 아니라 그 조각의 목록에 든다.
    pub leads: bool,
}

/// 지운 조각의 자리를 남기는 방법.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Keep {
    /// 줄머리(목록 기호)만 남긴다. 다시 열면 보이지 않는 빈 항목이 된다.
    Marker,
    /// 빈칸 하나(`&#32;`)를 글로 남긴다.
    Blank,
}

impl MdEdits {
    fn links<'a>(&'a self, map: &'a SourceMap) -> &'a [String] {
        if self.links.is_empty() { map.links() } else { &self.links }
    }

    pub fn is_empty(&self) -> bool {
        self.edited.is_empty() && self.rekind.is_empty() && self.tables.is_empty() && self.added.is_empty() && self.removed.is_empty()
    }
}

/// 검증에서 어긋난 곳(로그용).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum VerifyFail {
    /// 고침이 이 지도와 맞지 않아 쓰지 못함(`write`의 거절).
    Write(ErrorCode),
    /// 출력을 다시 파싱하지 못함.
    Parse(ErrorCode),
    /// ① 새 지도의 구간을 이은 것이 출력과 다름.
    Concat,
    /// ④ 줄 끝·BOM·끝 줄바꿈이 다름.
    LineEnds,
    /// ③ 조각 수가 기대와 다름(기대, 실제).
    FragCount(usize, usize),
    /// ② 안 고친 조각(원래 조각 번호)의 바이트·종류·깊이가 다름.
    Untouched(usize),
    /// ③ 고친·새 조각(기대 차례)의 글이나 종류가 다름.
    Text(usize),
    /// ② 빈틈(기대 차례, 그 앞 빈틈)이 다름. 맨 끝 빈틈은 조각 수.
    Gap(usize),
}

/// 지운 조각 자리에 남기는 글(`Keep::Blank`).
static BLANK: LazyLock<Rich> = LazyLock::new(|| Rich::from(" "));

fn is_eol(b: u8) -> bool {
    b == b'\n' || b == b'\r'
}

/// `pos`가 든 줄의 첫 바이트(BOM 뒤를 넘어가지 않는다).
fn line_start(src: &[u8], pos: usize, off: usize) -> usize {
    let mut i = pos.min(src.len());
    while i > off && !is_eol(src[i - 1]) {
        i -= 1;
    }
    i.max(off)
}

/// `pos`부터 처음 만나는 줄바꿈 자리(없으면 끝).
fn line_end(src: &[u8], pos: usize) -> usize {
    let mut i = pos.min(src.len());
    while i < src.len() && !is_eol(src[i]) {
        i += 1;
    }
    i
}

/// `pos`의 줄바꿈 길이(CRLF 2, LF·CR 1, 줄바꿈이 아니면 0).
fn eol_len(src: &[u8], pos: usize) -> usize {
    match (src.get(pos), src.get(pos + 1)) {
        (Some(b'\r'), Some(b'\n')) => 2,
        (Some(b'\n' | b'\r'), _) => 1,
        _ => 0,
    }
}

/// 첫 줄의 길이(줄바꿈 앞까지).
fn line_len(src: &[u8]) -> usize {
    line_end(src, 0)
}

fn is_blank(line: &[u8]) -> bool {
    line.iter().all(|b| *b == b' ' || *b == b'\t')
}

/// 조각의 마지막 줄 끝(줄바꿈 앞). Setext 제목은 밑줄 줄 끝.
fn last_line_end(src: &[u8], f: &Frag) -> usize {
    let e = line_end(src, f.range.end);
    if matches!(f.kind, FragKind::Heading { setext: true, .. }) {
        let n = eol_len(src, e);
        if n > 0 {
            return line_end(src, e + n);
        }
    }
    e
}

/// 줄 끝 자리 `e`의 줄바꿈 글(없으면 문서의 새 줄).
fn eol_at<'a>(map: &SourceMap, e: usize) -> &'a str {
    let src = map.bytes();
    match eol_len(src, e) {
        2 => "\r\n",
        1 if src[e] == b'\r' => "\r",
        1 => "\n",
        _ => map.new_line(),
    }
}

/// 새로 친 글을 마크다운 글로 막는다. 다시 파싱하면 같은 글이 나오게 한다(넘치게 막아도 된다).
pub fn escape(text: &str) -> String {
    escape_in(text, false)
}

/// 줄머리 `kind` 뒤에 이 줄 안 내용을 적을 수 있는가. 고침을 받기 전에 묻는다: 여기서 되면 저장 때도 된다(저장은 원문을
/// 살린 꼴을 먼저 해 보고, 안 되면 여기서 만든 꼴을 쓴다).
pub(crate) fn writable(kind: ParaKind, text: &Rich, links: &[String]) -> bool {
    inline::write(text, None, &inline::Place { head: head_kind(kind), eol: "\n", indent: "", brk: inline::SPACES, links }).is_some()
}

/// 표 칸에 이 글을 적을 수 있는가. 빈 칸은 늘 적을 수 있다.
pub(crate) fn writable_cell(text: &Rich, links: &[String]) -> bool {
    text.is_empty() || inline::write(text, None, &inline::Place { head: inline::CELL, eol: "\n", indent: "", brk: inline::SPACES, links }).is_some()
}

fn head_kind(kind: ParaKind) -> &'static str {
    match kind {
        ParaKind::Heading(_) => ATX,
        ParaKind::Item { .. } => ITEM,
        _ => "",
    }
}

/// 이 원문이 쓰는 줄 나눔의 꼴. 다른 꼴로는 적을 수 없는 자리(글의 앞뒤 끝, 잇단 줄 나눔)의 `<br>`은 고른 것이 아니므로 보지 않는다.
fn break_of(text: &str) -> Option<&'static str> {
    let mut lines = text.split(['\n', '\r']).peekable();
    while let Some(line) = lines.next() {
        let last = lines.peek().is_none();
        let mut rest = line;
        while let Some((before, tag)) = rest.split_once('<') {
            let Some((_, after)) = tag.split_once('>').filter(|(t, _)| inline::is_br(&format!("<{t}>"))) else {
                rest = tag;
                continue;
            };
            rest = after;
            if !is_blank(before.as_bytes()) && !after.trim_start().starts_with('<') {
                match is_blank(after.as_bytes()) {
                    false => return Some(inline::BR),
                    true if !last => return Some(inline::BR_LINE),
                    true => {}
                }
            }
        }
        if !last && line.ends_with(inline::SPACES) {
            return Some(inline::SPACES);
        }
        if !last && line.ends_with(inline::SLASH) {
            return Some(inline::SLASH);
        }
    }
    None
}

/// 문서가 가장 많이 쓰는 줄 나눔의 꼴. 없으면 역빗금이다: 줄 끝의 빈칸은 다른 편집기가 저장하며 떼는 일이 잦다.
fn most_breaks(doc: &Doc) -> &'static str {
    const ALL: [&str; 4] = [inline::BR, inline::BR_LINE, inline::SPACES, inline::SLASH];
    let mut count = [0; 4];
    // 한 줄 제목에는 `<br>`밖에 쓸 수 없다.
    let texts = doc.lines.iter().filter(|l| l.frag.kind != FragKind::CodeBlock && !l.is_atx() && l.block.text.contains('\n'));
    texts.filter_map(|l| break_of(l.text(doc.src))).filter_map(|b| ALL.iter().position(|a| *a == b)).for_each(|i| count[i] += 1);
    // 같으면 뒤의 것.
    (0..ALL.len()).max_by_key(|i| count[*i]).map_or(inline::SLASH, |i| ALL[i])
}

/// 줄머리가 차지하는 칸. 탭은 네 칸 자리까지다.
fn columns(head: &str) -> usize {
    head.chars().fold(0, |n, c| if c == '\t' { n / 4 * 4 + 4 } else { n + 1 })
}

/// 줄머리와 폭이 같은 빈칸(이어지는 줄의 들여쓰기).
fn blank_of(head: &str) -> String {
    head.chars().map(|c| if c == '\t' { '\t' } else { ' ' }).collect()
}

// ───────────────────────── 줄과 빈틈 ─────────────────────────

/// 조각 하나가 차지한 줄: 줄머리부터 마지막 줄 끝(줄바꿈 앞)까지.
struct Line<'a> {
    span: usize,
    frag: &'a Frag,
    block: &'a Block,
    lines: Range<usize>,
}

impl<'a> Line<'a> {
    fn is_item(&self) -> bool {
        matches!(self.frag.kind, FragKind::ListItemPara { .. })
    }

    fn text(&self, src: &'a [u8]) -> &'a str {
        std::str::from_utf8(&src[self.frag.range.clone()]).unwrap_or("")
    }

    /// 빈 줄 없이 다음 블록이 와도 되는 블록(한 줄로 끝나는 제목).
    fn is_atx(&self) -> bool {
        matches!(self.frag.kind, FragKind::Heading { setext: false, .. })
    }
}

/// 원문을 조각의 줄과 그 사이 빈틈으로 본 것. 빈틈 `g`는 줄 `g - 1`의 끝부터 줄 `g`의 처음까지다(0은 문서 앞, 줄 수는 문서 뒤).
struct Doc<'a> {
    map: &'a SourceMap,
    src: &'a [u8],
    off: usize,
    lines: Vec<Line<'a>>,
}

/// 줄 사이 바이트: 앞 줄의 줄바꿈과 그 뒤 온전한 줄들(줄바꿈까지).
#[derive(Default)]
struct Sep<'a> {
    eol: &'a [u8],
    mids: Vec<&'a [u8]>,
}

impl<'a> Doc<'a> {
    fn new(map: &'a SourceMap) -> Self {
        let (src, off) = (map.bytes(), bom_len(map));
        let blocks = map.block_list();
        let frags: Vec<(usize, &Frag, &Block)> = blocks
            .iter()
            .filter_map(|b| match map.spans.get(b.frag) {
                Some(Span::Frag(f)) => Some((b.frag, f, b)),
                _ => None,
            })
            .collect();
        let mut lines = Vec::with_capacity(frags.len());
        for (i, (span, frag, block)) in frags.iter().enumerate() {
            let mut end = last_line_end(src, frag);
            if frag.kind == FragKind::TableRow {
                // 머리 행 바로 아래 정렬 줄은 표의 것이다(그 사이에 새 줄이 끼면 표가 깨진다).
                let next = end + eol_len(src, end);
                let stop = line_end(src, next);
                let free = frags.get(i + 1).is_none_or(|(_, f, _)| f.range.start >= stop);
                if next > end && free && is_align_row(&src[next..stop]) {
                    end = stop;
                }
            }
            lines.push(Line { span: *span, frag, block, lines: line_start(src, frag.range.start, off)..end });
        }
        Doc { map, src, off, lines }
    }

    fn index_of(&self, span: usize) -> Result<usize, ErrorCode> {
        self.lines.binary_search_by_key(&span, |l| l.span).map_err(|_| ErrorCode::BadArgs)
    }

    /// 빈틈 `g`.
    fn gap(&self, g: usize) -> Sep<'a> {
        let end = self.lines.get(g).map_or(self.src.len(), |l| l.lines.start);
        match g.checked_sub(1) {
            None => Sep { eol: &[], mids: split_lines(self.src, self.off..end) },
            Some(p) => {
                let a = self.lines[p].lines.end;
                let n = eol_len(self.src, a);
                Sep { eol: &self.src[a..a + n], mids: split_lines(self.src, (a + n)..end) }
            }
        }
    }

    /// 빈틈 여럿을 사이 줄을 지우고 하나로: 지운 줄의 앞뒤가 모두 빈 줄이면 하나를 함께 지운다.
    fn fold(&self, gaps: Range<usize>) -> Sep<'a> {
        let mut acc = self.gap(gaps.start);
        for g in gaps.start + 1..gaps.end {
            let next = self.gap(g);
            let above = acc.mids.last().map_or(gaps.start == 0, |l| is_blank_line(l));
            let below = next.mids.first().is_some_and(|l| is_blank_line(l));
            if g == self.lines.len() && next.mids.is_empty() {
                // 마지막 줄을 지웠다: 앞의 빈 줄을 지워 끝 모양을 지킨다.
                while acc.mids.last().is_some_and(|l| is_blank_line(l)) {
                    acc.mids.pop();
                }
            }
            acc.mids.extend(next.mids.into_iter().skip(usize::from(above && below)));
        }
        acc
    }

    /// 빈틈에 빈 줄이 있는가.
    fn blank_in(&self, g: usize) -> bool {
        self.gap(g).mids.iter().any(|l| is_blank_line(l))
    }

    /// 줄 `i` 뒤의 줄바꿈(없으면 문서의 새 줄).
    fn eol_after(&self, i: Option<usize>) -> &'static str {
        i.map_or(self.map.new_line(), |i| eol_at(self.map, self.lines[i].lines.end))
    }
}

fn is_align_row(line: &[u8]) -> bool {
    line.contains(&b'-') && line.iter().all(|b| matches!(b, b'|' | b'-' | b':' | b' ' | b'\t' | b'>'))
}

/// 범위를 줄바꿈까지 든 줄들로 나눈다(마지막 줄은 줄바꿈이 없을 수 있다).
fn split_lines(src: &[u8], r: Range<usize>) -> Vec<&[u8]> {
    let mut out = Vec::new();
    let mut i = r.start;
    while i < r.end {
        let e = line_end(src, i);
        let n = (e + eol_len(src, e)).min(r.end);
        out.push(&src[i..n]);
        i = n;
    }
    out
}

fn trim_eol(line: &[u8]) -> &[u8] {
    let n = line.iter().rev().take_while(|b| is_eol(**b)).count();
    &line[..line.len() - n]
}

fn is_blank_line(line: &[u8]) -> bool {
    is_blank(trim_eol(line))
}

fn bom_len(map: &SourceMap) -> usize {
    if map.bom {
        '\u{feff}'.len_utf8()
    } else {
        0
    }
}

// ───────────────────────── 기대 차례 ─────────────────────────

/// 결과에 놓일 것 하나.
#[derive(Clone, Copy)]
enum What<'a> {
    /// 안 고친 원래 조각.
    Same,
    /// 글을 바꾼 원래 조각.
    Edited(&'a Rich),
    /// 종류를 바꾼 원래 조각.
    Rekind(ParaKind, &'a Rich),
    /// 새 조각.
    New(ParaKind, &'a Rich),
    /// 고친 표.
    Table(&'a Grid),
    /// 새 표.
    NewTable(&'a Grid),
    /// 새 그림.
    NewPic(&'a Pic),
    /// 지웠지만 줄머리는 남긴 원래 조각(다시 파싱하면 조각이 아니다).
    Marker,
}

impl What<'_> {
    /// 줄머리와 자리가 원래 그대로인 조각인가.
    fn stays(&self) -> bool {
        matches!(self, What::Same | What::Edited(_) | What::Table(_))
    }
}

struct Exp<'a> {
    /// 원래 조각이면 그 줄 번호(`Doc::lines`).
    orig: Option<usize>,
    what: What<'a>,
    /// 이 앞에 놓일 원래 빈틈들. 비었으면 앞 조각 바로 뒤에 끼운 새 조각이다.
    gaps: Range<usize>,
    /// `NewFrag::leads`.
    leads: bool,
}

impl<'a> Exp<'a> {
    /// 줄머리까지 새로 쓰는 조각인가.
    fn is_fresh(&self) -> bool {
        self.fresh().is_some() || matches!(self.what, What::NewTable(_) | What::NewPic(_))
    }

    /// 줄머리까지 새로 쓰는 조각의 종류와 글.
    fn fresh(&self) -> Option<(ParaKind, &'a Rich)> {
        match self.what {
            What::Rekind(k, t) | What::New(k, t) => Some((k, t)),
            _ => None,
        }
    }

    /// 바로 아랫줄을 글로 이을 수 있는 새 조각인가. 기호뿐인 줄(`-`)이나 링크 정의처럼 조각이 아닌 줄도 그 사이에 빈 줄이 있어야 제 뜻을 지킨다.
    fn runs_on(&self) -> bool {
        matches!(self.what, What::Rekind(ParaKind::Body, _) | What::New(ParaKind::Body, _) | What::NewTable(_) | What::NewPic(_))
    }

    fn is_frag(&self) -> bool {
        !matches!(self.what, What::Marker)
    }

    /// 앞 줄과 원래부터 이웃이고 둘 다 줄머리가 그대로라 빈틈도 그대로여야 하는가.
    fn untouched_after(&self, prev: Option<&Exp>) -> bool {
        let still = |e: &Exp| e.what.stays();
        self.gaps.len() == 1 && still(self) && prev.is_none_or(still)
    }
}

/// 고침대로 했을 때의 차례와, 맨 끝에 놓일 빈틈들.
fn expect<'a>(doc: &Doc, edits: &'a MdEdits) -> Result<(Vec<Exp<'a>>, Range<usize>), ErrorCode> {
    let good = |t: &Rich| !t.is_void() && !t.text.contains('\r');
    let mut change: BTreeMap<usize, Option<What>> = BTreeMap::new();
    let mut put = |span: usize, what: Option<What<'a>>| {
        let i = doc.index_of(span)?;
        if !doc.lines[i].frag.editable || change.insert(i, what).is_some() {
            return Err(ErrorCode::BadArgs);
        }
        Ok(())
    };
    for (i, t) in edits.edited.iter().filter(|(_, t)| good(t)) {
        put(*i, Some(What::Edited(t)))?;
    }
    for (i, k, t) in edits.rekind.iter().filter(|(_, _, t)| good(t)) {
        put(*i, Some(What::Rekind(*k, t)))?;
    }
    for (i, g) in &edits.tables {
        if doc.lines[doc.index_of(*i)?].frag.kind != FragKind::Table {
            return Err(ErrorCode::BadArgs);
        }
        put(*i, Some(What::Table(g)))?;
    }
    for i in &edits.removed {
        let keep = edits.kept.iter().find(|(k, _)| k == i).map(|(_, k)| match k {
            Keep::Marker => What::Marker,
            Keep::Blank => What::Edited(&BLANK),
        });
        // 표의 자리에는 빈칸 하나를 남길 수 없다(표 조각의 글을 바꾸는 꼴이 된다).
        let keep = keep.filter(|_| doc.index_of(*i).is_ok_and(|k| doc.lines[k].frag.kind != FragKind::Table));
        put(*i, keep)?;
    }
    let mut added: BTreeMap<Option<usize>, Vec<(What, bool)>> = BTreeMap::new();
    for n in edits.added.iter().filter(|n| n.grid.is_some() || n.pic.is_some() || good(&n.text)) {
        let at = n.after.map(|s| doc.index_of(s)).transpose()?;
        let what = match (&n.grid, &n.pic) {
            (Some(g), _) => What::NewTable(g),
            (None, Some(p)) => What::NewPic(p),
            (None, None) => What::New(n.kind, &n.text),
        };
        added.entry(at).or_default().push((what, n.leads));
    }
    let fresh = edits.rekind.iter().map(|(_, k, _)| k).chain(edits.added.iter().map(|n| &n.kind));
    let texts = edits.edited.iter().map(|(_, t)| t).chain(edits.rekind.iter().map(|(_, _, t)| t));
    let bad_kind = |k: &ParaKind| matches!(k, ParaKind::Code | ParaKind::Heading(0 | 7..));
    if fresh.into_iter().any(bad_kind)
        || !texts.chain(edits.added.iter().filter(|n| n.grid.is_none() && n.pic.is_none()).map(|n| &n.text)).all(good)
        || edits.kept.iter().any(|(k, _)| !edits.removed.contains(k))
    {
        return Err(ErrorCode::BadArgs);
    }
    let mut out = Vec::with_capacity(doc.lines.len() + edits.added.len());
    let mut used = 0;
    out.extend(added.remove(&None).into_iter().flatten().map(|(what, leads)| Exp { orig: None, what, gaps: 0..0, leads }));
    for i in 0..doc.lines.len() {
        if let Some(what) = change.get(&i).copied().unwrap_or(Some(What::Same)) {
            out.push(Exp { orig: Some(i), what, gaps: used..i + 1, leads: false });
            used = i + 1;
        }
        // 앞 조각이 지워졌으면 첫 새 조각이 그 자리를 이어받는다.
        for (what, leads) in added.remove(&Some(i)).into_iter().flatten() {
            out.push(Exp { orig: None, what, gaps: used..used.max(i + 1), leads });
            used = i + 1;
        }
    }
    Ok((out, used..doc.lines.len() + 1))
}

// ───────────────────────── 줄머리 ─────────────────────────

/// 목록 항목의 줄머리.
#[derive(Clone)]
struct Style {
    ordered: bool,
    /// 글머리표(`-`·`*`·`+`) 또는 번호 뒤 글자(`.`·`)`).
    mark: char,
    number: u32,
    /// 이 목록은 항목이 모두 같은 번호를 쓴다.
    same: bool,
    indent: String,
    pad: String,
    /// 항목 사이에 빈 줄을 두는 목록.
    loose: bool,
}

impl Style {
    fn head(&self) -> String {
        let number = if self.ordered { self.number.to_string() } else { String::new() };
        format!("{}{number}{}{}", self.indent, self.mark, self.pad)
    }

    /// 다음 항목. 번호는 하나 큰 수(아홉 자리를 넘지 않는다).
    fn next(&self, same_numbers: bool) -> Style {
        let up = self.ordered && !self.same && !same_numbers && self.number < 999_999_999;
        Style { number: self.number + u32::from(up), ..self.clone() }
    }
}

/// 원문 기호를 나눈다: 번호(글머리표면 0)와 기호 글자.
fn split_marker(marker: &str) -> Option<(bool, u32, char)> {
    let mark = marker.chars().last()?;
    let digits = &marker[..marker.len() - mark.len_utf8()];
    match digits.is_empty() {
        true => Some((false, 0, mark)),
        false => digits.parse().ok().map(|n| (true, n, mark)),
    }
}

/// 놓은 것 하나가 목록에서 차지한 자리.
struct Place {
    /// 결과의 목록 번호. 목록 밖이면 None.
    list: Option<usize>,
    /// 항목이면 그 깊이(0부터)와 줄머리.
    item: Option<(u8, Style)>,
}

/// 차례대로 놓으며 새 줄머리를 정한다.
struct Layout<'d, 'a> {
    doc: &'d Doc<'d>,
    exps: &'d [Exp<'a>],
    same_numbers: bool,
    places: Vec<Place>,
    /// 원래 목록 → 결과의 목록.
    alias: BTreeMap<u32, usize>,
    lists: usize,
    /// 문서에서 가장 많이 쓴 글머리표와 번호 뒤 글자.
    common: (char, char),
    /// (목록, 깊이)마다 첫 번호, 항목 수, 모두 같은 번호인가.
    numbers: BTreeMap<(u32, u8), (u32, usize, bool)>,
    /// 원래 목록마다 첫 맨 위 항목의 줄.
    tops: BTreeMap<u32, usize>,
    /// 마지막으로 놓은 맨 위 항목의 차례.
    top: Option<usize>,
}

impl<'d, 'a> Layout<'d, 'a> {
    fn new(doc: &'d Doc<'d>, exps: &'d [Exp<'a>], same_numbers: bool) -> Self {
        let mut seen: Vec<(char, usize)> = Vec::new();
        let (mut numbers, mut tops) = (BTreeMap::new(), BTreeMap::new());
        for (i, l) in doc.lines.iter().enumerate() {
            let FragKind::ListItemPara { marker } = &l.frag.kind else { continue };
            let Some((_, number, m)) = split_marker(marker) else { continue };
            match seen.iter_mut().find(|(c, _)| *c == m) {
                Some(s) => s.1 += 1,
                None => seen.push((m, 1)),
            }
            if let Some(list) = l.block.list {
                if l.block.depth == 1 {
                    tops.entry(list).or_insert(i);
                }
                let n = numbers.entry((list, l.block.depth)).or_insert((number, 0, true));
                n.1 += 1;
                n.2 &= n.0 == number;
            }
        }
        let most = |of: &[char], or: char| {
            let best = seen.iter().filter(|(c, _)| of.contains(c)).rev().max_by_key(|(_, n)| *n);
            best.map_or(or, |(c, _)| *c)
        };
        let common = (most(&['-', '*', '+'], '-'), most(&['.', ')'], '.'));
        let places = Vec::with_capacity(exps.len());
        Layout { doc, exps, same_numbers, places, alias: BTreeMap::new(), lists: 0, common, numbers, tops, top: None }
    }

    /// 원래 항목의 줄머리.
    fn style_of(&self, i: usize) -> Option<Style> {
        let l = &self.doc.lines[i];
        let FragKind::ListItemPara { marker } = &l.frag.kind else { return None };
        let list = l.block.list?;
        let (ordered, number, mark) = split_marker(marker)?;
        let head = l.frag.prefix.trim_end_matches([' ', '\t']);
        let pad = &l.frag.prefix[head.len()..];
        // 한 줄에 겹쳐 시작한 목록(`- - 가`)이면 바깥 기호 자리는 빈칸으로 둔다.
        let indent = head.strip_suffix(marker.as_str())?;
        let indent = indent.chars().map(|c| if c == '\t' { '\t' } else { ' ' }).collect();
        let inside = |j: Option<usize>| j.and_then(|j| self.doc.lines.get(j)).is_some_and(|p| p.block.list == Some(list));
        let loose = if inside(i.checked_sub(1)) {
            self.doc.blank_in(i)
        } else {
            inside(Some(i + 1)) && self.doc.blank_in(i + 1)
        };
        let same = self.numbers.get(&(list, l.block.depth)).is_some_and(|n| n.1 > 1 && n.2);
        Some(Style { ordered, mark, number, same, indent, pad: if pad.is_empty() { " ".into() } else { pad.into() }, loose })
    }

    /// 지금 열려 있는 목록과 그 마지막 맨 위 항목.
    fn open(&self) -> Option<(usize, &Style)> {
        let list = self.places.last()?.list?;
        let top = self.places.get(self.top?).filter(|p| p.list == Some(list))?;
        top.item.as_ref().map(|(_, s)| (list, s))
    }

    fn push(&mut self, list: Option<usize>, item: Option<(u8, Style)>) {
        if matches!(item, Some((0, _))) {
            self.top = Some(self.places.len());
        }
        self.places.push(Place { list, item });
    }

    fn fresh_list(&mut self) -> usize {
        self.lists += 1;
        self.lists
    }

    /// 원래 조각을 놓는다.
    fn put_orig(&mut self, i: usize) {
        let l = &self.doc.lines[i];
        let Some(list) = l.block.list else { return self.push(None, None) };
        let item = self.style_of(i).map(|s| (l.block.depth.saturating_sub(1), s));
        let open = self.open().map(|(id, s)| (id, s.ordered, s.mark));
        let id = match (&item, open, self.alias.get(&list)) {
            // 바로 앞 목록과 기호가 같으면 한 목록으로 이어진다.
            (Some((0, s)), Some((id, o, m)), _) if (o, m) == (s.ordered, s.mark) => id,
            (Some((0, _)), None, _) | (_, _, None) => self.fresh_list(),
            (Some((0, _)), Some((id, ..)), Some(a)) if *a != id => self.fresh_list(),
            (_, _, Some(a)) => *a,
        };
        self.alias.insert(list, id);
        self.push(Some(id), item);
    }

    /// 새 줄머리를 정해 놓고 돌려준다. `k`는 차례.
    fn put_fresh(&mut self, k: usize, kind: ParaKind) -> String {
        match kind {
            ParaKind::Heading(n) => {
                self.push(None, None);
                format!("{} ", "#".repeat(usize::from(n)))
            }
            ParaKind::Item { depth: 0, ordered } => {
                // 다른 목록에 있던 항목과, 뒤 조각에서 나뉜 항목은 기호가 다른 앞 목록에 붙지 않는다.
                let e = &self.exps[k];
                let from = e.orig.or_else(|| self.following(k, ordered).filter(|_| e.leads));
                let own = from.and_then(|i| self.top_style(i, ordered));
                let open = self.open().filter(|(_, s)| s.ordered == ordered && own.as_ref().is_none_or(|o| o.mark == s.mark));
                let joined = open.map(|(id, s)| (id, s.next(self.same_numbers)));
                let (id, style) = match joined {
                    Some(j) => j,
                    None => (self.fresh_list(), self.first_style(k, ordered)),
                };
                let head = style.head();
                self.push(Some(id), Some((0, style)));
                head
            }
            ParaKind::Item { depth, ordered } => {
                let list = self.places.last().and_then(|p| p.list);
                let style = self.nested_style(k, depth, ordered);
                let head = style.head();
                self.push(list, Some((depth, style)));
                head
            }
            ParaKind::Follow { depth } => {
                let list = self.places.last().and_then(|p| p.list);
                let head = self.follow_indent(k, depth);
                self.push(list, None);
                head
            }
            ParaKind::Body | ParaKind::Code => {
                self.push(None, None);
                // 이웃 본문의 들여쓰기(네 칸 미만만 본문이다)를 따른다.
                let near = self.near(k).map(|i| &self.doc.lines[i]);
                let body = near.filter(|l| l.frag.kind == FragKind::Para && l.block.depth == 0);
                let indent = body.map_or("", |l| l.frag.prefix.as_str());
                if indent.chars().all(|c| c == ' ') { indent.to_owned() } else { String::new() }
            }
        }
    }

    /// `k` 자리에서 뒤로(자기 포함) 가장 가까운 원래 줄. 지운 것도 본다.
    fn near(&self, k: usize) -> Option<usize> {
        let e = &self.exps[k];
        e.orig.or(e.gaps.end.checked_sub(1))
    }

    /// `k` 뒤에서, 그 목록에 이어지는 줄(같은 종류의 맨 위 항목과 그에 딸린 것) 가운데 처음 만나는, 원래 목록에 있던 줄. 깊이나 글이 바뀐 것도 본다.
    fn following(&self, k: usize, ordered: bool) -> Option<usize> {
        for p in &self.exps[k + 1..] {
            let joins = match p.fresh() {
                None => false,
                Some((ParaKind::Item { depth: 0, ordered: o }, _)) if o == ordered => true,
                Some((ParaKind::Item { depth: 1.., .. } | ParaKind::Follow { .. }, _)) => true,
                Some(_) => return None,
            };
            let was = p.orig.filter(|i| self.doc.lines[*i].block.list.is_some());
            if was.is_some() || !joins {
                return was;
            }
        }
        None
    }

    /// 원래 줄 `i`가 든 목록의 맨 위 줄머리(맨 위 항목이면 제 것). 종류가 다르면 None.
    fn top_style(&self, i: usize, ordered: bool) -> Option<Style> {
        let b = &self.doc.lines[i].block;
        let own = (b.depth == 1).then_some(i).and_then(|i| self.style_of(i));
        own.or_else(|| self.style_of(*self.tops.get(&b.list?)?)).filter(|s| s.ordered == ordered)
    }

    /// `k`의 새 겹 항목이 든 목록이 원래 어느 목록인가(뒤에 이어질 목록이라도).
    fn home(&self, k: usize) -> Option<u32> {
        let now = self.places.last().and_then(|p| p.list)?;
        let was = self.alias.iter().find(|(_, id)| **id == now).map(|(list, _)| *list);
        let ordered = self.open().is_some_and(|(_, s)| s.ordered);
        was.or_else(|| self.doc.lines[self.following(k, ordered)?].block.list)
    }

    /// 새 목록의 첫 항목: 제가 있던 목록이나 바로 뒤에 이어질 같은 종류 목록의 기호, 없으면 문서에서 가장 많이 쓴 것.
    fn first_style(&self, k: usize, ordered: bool) -> Style {
        // 겹 항목이던 줄이 맨 위로 오면 제 목록의 것이 먼저다.
        let own = self.exps[k].orig.and_then(|i| self.top_style(i, ordered));
        match own.or_else(|| self.following(k, ordered).and_then(|i| self.top_style(i, ordered))) {
            Some(s) => Style { number: if s.same { s.number } else { 1 }, ..s },
            None => {
                let mark = if ordered { self.common.1 } else { self.common.0 };
                Style { ordered, mark, number: 1, same: false, indent: String::new(), pad: " ".into(), loose: false }
            }
        }
    }

    /// 겹 항목: 바로 앞 같은 깊이 형제의 다음, 없으면 가까운 원래 형제(지운 것 포함, 같은 목록의 것이 먼저)와 같은 줄머리. 바깥 항목의 글이 시작하는
    /// 칸에 맞지 않는 줄머리는 쓰지 않는다.
    fn nested_style(&self, k: usize, depth: u8, ordered: bool) -> Style {
        let before = self.places.iter().rev().take_while(|p| p.list.is_some()).filter_map(|p| p.item.as_ref());
        let sibling = before.take_while(|(d, _)| *d >= depth).find(|(d, _)| *d == depth);
        if let Some((_, s)) = sibling.filter(|(_, s)| s.ordered == ordered) {
            return s.next(self.same_numbers);
        }
        let near = self.near(k).unwrap_or(0);
        let (wide, home) = (self.parent_width(depth.saturating_sub(1)), self.home(k));
        // 받은 글이 없는 새 문서에는 원래 줄이 없다.
        let like = |i: &usize| self.doc.lines.get(*i).is_some_and(|l| l.block.depth == depth + 1);
        let around = || (0..=near).rev().chain(near + 1..self.doc.lines.len()).filter(like);
        let fits = |s: &Style| s.ordered == ordered && (wide..wide + 4).contains(&columns(&s.indent));
        let ours = around().filter(|i| home.is_some() && self.doc.lines[*i].block.list == home);
        if let Some(s) = ours.chain(around()).filter_map(|i| self.style_of(i)).find(fits) {
            return s;
        }
        let mark = if ordered { self.common.1 } else { self.common.0 };
        let indent = " ".repeat(wide);
        Style { ordered, mark, number: 1, same: false, indent, pad: " ".into(), loose: false }
    }

    /// 항목 안 이어지는 문단의 들여쓰기.
    fn follow_indent(&self, k: usize, depth: u8) -> String {
        let near = self.near(k).unwrap_or(0);
        let around = (0..=near.min(self.doc.lines.len().saturating_sub(1))).rev();
        let like = around.filter_map(|i| self.doc.lines.get(i)).take_while(|l| l.block.depth > depth).find(|l| {
            l.block.depth == depth + 1 && l.frag.kind == FragKind::Para && is_blank(l.frag.prefix.as_bytes())
        });
        match like {
            Some(l) if !l.frag.prefix.is_empty() => l.frag.prefix.clone(),
            _ => " ".repeat(self.parent_width(depth)),
        }
    }

    /// 앞에 놓은 깊이 `depth` 항목의 글이 시작하는 칸.
    fn parent_width(&self, depth: u8) -> usize {
        let items = self.places.iter().rev().filter_map(|p| p.item.as_ref());
        items.take_while(|(d, _)| *d >= depth).find(|(d, _)| *d == depth).map_or(2, |(_, s)| columns(&s.head()))
    }

    /// 지금까지 놓은 마지막 둘 사이에 빈 줄이 어떠해야 하는가.
    fn need(&self, k: usize) -> Need {
        let Some(p) = k.checked_sub(1) else { return Need::Any };
        let (a, b) = (&self.places[p], &self.places[k]);
        let touched = self.exps[p].is_fresh() || self.exps[k].is_fresh();
        match (&b.item, a.list.is_some() && a.list == b.list) {
            (Some((d, s)), true) if touched => {
                let loose = match (&self.exps[k].fresh(), d) {
                    // 원래 항목 앞에 새 항목이 끼면 그 목록의 모양을 따른다.
                    (None, 0) => self.places[p].item.as_ref().map_or(s.loose, |(_, s)| s.loose),
                    _ => s.loose,
                };
                if loose { Need::Blank } else { Need::Tight }
            }
            // 사이 조각만 지워졌다: 앞이 제목이거나 같은 목록의 형제면 그대로도 갈라진다.
            (Some((d, s)), true) if !s.ordered || s.number == 1 || a.item.as_ref().is_some_and(|(ad, _)| ad >= d) => Need::Any,
            _ if !touched && self.exps[p].orig.is_some_and(|i| self.doc.lines[i].is_atx()) => Need::Any,
            _ => Need::Blank,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Need {
    Any,
    Blank,
    Tight,
}

/// 고침을 원문에 끼운 바이트. 고칠 수 없는 조각을 고치거나 지우려 하면, 조각 번호가 틀리면, 새 글이 비었거나 한 조각을
/// 두 번 고치면 `BAD_ARGS`.
pub fn write(map: &SourceMap, edits: &MdEdits) -> Result<Vec<u8>, ErrorCode> {
    let doc = Doc::new(map);
    let (exps, tail) = expect(&doc, edits)?;
    let mut layout = Layout::new(&doc, &exps, edits.same_numbers);
    let links = edits.links(map);
    let brk = most_breaks(&doc);
    let mut out = Vec::with_capacity(doc.src.len() + 64);
    out.extend_from_slice(&doc.src[..doc.off]);
    // 마지막으로 놓은 원래 줄(새 줄의 줄바꿈은 그 줄을 따른다).
    let mut last = None;
    for (k, e) in exps.iter().enumerate() {
        let prev = k.checked_sub(1).map(|p| &exps[p]);
        let line = e.orig.map(|i| &doc.lines[i]);
        let head = match (e.fresh(), e.orig) {
            (Some((kind, _)), _) => layout.put_fresh(k, kind),
            _ if matches!(e.what, What::NewTable(_) | What::NewPic(_)) => {
                layout.push(None, None);
                String::new()
            }
            (None, i) => {
                layout.put_orig(i.ok_or(ErrorCode::BadArgs)?);
                String::new()
            }
        };
        let mut sep = if e.gaps.is_empty() { Sep::default() } else { doc.fold(e.gaps.clone()) };
        let eol = doc.eol_after(last).as_bytes();
        if prev.is_some() && sep.eol.is_empty() {
            sep.eol = eol;
        }
        if !e.untouched_after(prev) {
            let stuck = prev.is_some_and(Exp::runs_on) && sep.mids.first().is_some_and(|l| !is_blank_line(l));
            let blank = !stuck && sep.mids.iter().any(|l| is_blank_line(l));
            match layout.need(k) {
                Need::Tight if sep.mids.iter().all(|l| is_blank_line(l)) => sep.mids.clear(),
                Need::Blank if !blank => sep.mids.insert(0, eol),
                _ => {}
            }
        }
        out.extend_from_slice(sep.eol);
        sep.mids.iter().for_each(|l| out.extend_from_slice(l));
        match (e.what, line) {
            (What::Same, Some(l)) => out.extend_from_slice(&doc.src[l.lines.clone()]),
            (What::Edited(t), Some(l)) => {
                let was = l.text(doc.src);
                let head = if l.is_atx() { ATX } else if l.is_item() { ITEM } else { "" };
                // 이어지는 줄은 원래 이어지던 줄의 줄 끝과 들여쓰기를 따른다.
                let (eol, indent) = match was.find(['\n', '\r']) {
                    Some(p) => {
                        let rest = was[p..].trim_start_matches(['\n', '\r']);
                        let indent = &rest[..rest.len() - rest.trim_start_matches([' ', '\t']).len()];
                        (eol_at(map, l.frag.range.start + p), indent.to_owned())
                    }
                    None => (eol_at(map, l.lines.end), blank_of(&l.frag.prefix)),
                };
                let at = inline::Place { head, eol, indent: &indent, brk: break_of(was).unwrap_or(brk), links };
                let text = inline::write(t, Some((&l.block.rich(), was)), &at).ok_or(ErrorCode::MdEditUnsupported)?;
                out.extend_from_slice(&doc.src[l.lines.start..l.frag.range.start]);
                out.extend_from_slice(text.as_bytes());
                out.extend_from_slice(&doc.src[l.frag.range.end..l.lines.end]);
            }
            (What::Table(g), Some(l)) => {
                let was = l.block.table.as_deref().ok_or(ErrorCode::BadArgs)?;
                let src = std::str::from_utf8(doc.src).map_err(|_| ErrorCode::NotUtf8)?;
                let first = l.frag.range.start + line_len(&doc.src[l.frag.range.clone()]);
                let text = table::write(g, Some((was, src)), links, eol_at(map, first)).ok_or(ErrorCode::MdEditUnsupported)?;
                out.extend_from_slice(&doc.src[l.lines.start..l.frag.range.start]);
                out.extend_from_slice(text.as_bytes());
                out.extend_from_slice(&doc.src[l.frag.range.end..l.lines.end]);
            }
            (What::NewTable(g), _) => {
                let text = table::write(g, None, links, doc.eol_after(last)).ok_or(ErrorCode::MdEditUnsupported)?;
                out.extend_from_slice(text.as_bytes());
            }
            (What::NewPic(p), _) => out.extend_from_slice(pic::write(p).as_bytes()),
            (What::Marker, Some(l)) => out.extend_from_slice(l.frag.prefix.trim_end().as_bytes()),
            (What::Rekind(kind, t) | What::New(kind, t), _) => {
                let at = inline::Place { head: head_kind(kind), eol: doc.eol_after(last), indent: &blank_of(&head), brk, links };
                // 여러 줄이던 글은 들여쓰기가 달라지므로 새로 쓴다.
                let was = line.map(|l| (l.block.rich(), l.text(doc.src))).filter(|(_, w)| !w.contains(['\n', '\r']));
                let text = inline::write(t, was.as_ref().map(|(r, w)| (r, *w)), &at).ok_or(ErrorCode::MdEditUnsupported)?;
                out.extend_from_slice(head.as_bytes());
                out.extend_from_slice(text.as_bytes());
            }
            _ => return Err(ErrorCode::BadArgs),
        }
        last = e.orig.or(last).max(e.gaps.end.checked_sub(1));
    }
    let sep = doc.fold(tail.clone());
    let kept = tail.len() == 1 && exps.last().is_none_or(|e| e.what.stays());
    let ended = !sep.eol.is_empty();
    let mut end: Vec<&[u8]> = std::iter::once(sep.eol).chain(sep.mids).filter(|l| !l.is_empty()).collect();
    if !kept {
        if exps.is_empty() {
            end.retain(|l| !is_blank_line(l));
        } else if let Some(first) = end.first_mut() {
            // 조각이 없던 문서의 첫 줄은 새 글 바로 뒤에 붙는다. 빈칸뿐인 줄이면 그 빈칸이 글 뒤의 빈칸이 되므로 줄바꿈만 남긴다.
            let eol = doc.eol_after(last).as_bytes();
            match *first {
                _ if ended => {}
                l if is_blank_line(l) => *first = &l[trim_eol(l).len()..],
                _ => end.insert(0, eol),
            }
            if exps.last().is_some_and(Exp::runs_on) && end.get(1).is_some_and(|l| !is_blank_line(l)) {
                end.insert(1, eol);
            }
        }
        if !map.final_newline {
            // 끝 줄바꿈이 없던 문서: 빈 줄과 마지막 줄바꿈을 뗀다.
            while end.last().is_some_and(|l| is_blank_line(l)) {
                end.pop();
            }
            if let Some(l) = end.last_mut() {
                *l = trim_eol(l);
            }
        } else if end.last().is_none_or(|l| !l.ends_with(b"\n") && !l.ends_with(b"\r")) {
            end.push(doc.eol_after(last.or(doc.lines.len().checked_sub(1))).as_bytes());
        }
    }
    end.iter().for_each(|l| out.extend_from_slice(l));
    Ok(out)
}

// ───────────────────────── 검증 ─────────────────────────

/// 파일의 줄바꿈 종류(CRLF, LF, 홀로 CR).
fn eol_kinds(src: &[u8]) -> [bool; 3] {
    let mut kinds = [false; 3];
    let mut i = 0;
    while i < src.len() {
        let n = eol_len(src, i);
        if n > 0 {
            kinds[if n == 2 { 0 } else { usize::from(src[i] == b'\r') + 1 }] = true;
        }
        i += n.max(1);
    }
    kinds
}

/// 새로 쓴 줄머리가 그 종류의 꼴인가.
fn head_ok(kind: ParaKind, head: &[u8]) -> bool {
    let Ok(head) = std::str::from_utf8(head) else { return false };
    let ws = |s: &str| s.chars().all(|c| c == ' ' || c == '\t');
    match kind {
        ParaKind::Heading(n) => head == format!("{} ", "#".repeat(usize::from(n))),
        ParaKind::Item { ordered, .. } => {
            let mark = head.trim_matches([' ', '\t']);
            let shape = match split_marker(mark) {
                Some((true, _, '.' | ')')) => ordered,
                Some((false, _, '-' | '*' | '+')) => !ordered,
                _ => false,
            };
            shape && head.ends_with([' ', '\t'])
        }
        ParaKind::Body => ws(head) && head.len() < 4,
        ParaKind::Follow { .. } => ws(head),
        ParaKind::Code => false,
    }
}

/// 다시 파싱한 조각의 종류와 목록 깊이가 정한 것과 정확히 같은가.
fn kind_ok(kind: ParaKind, l: &Line) -> bool {
    let depth = l.block.depth;
    match (kind, &l.frag.kind) {
        (ParaKind::Body, FragKind::Para) => depth == 0,
        (ParaKind::Heading(n), FragKind::Heading { level, setext: false }) => *level == n && depth == 0,
        (ParaKind::Item { depth: d, ordered }, FragKind::ListItemPara { marker }) => {
            depth == d + 1 && marker.starts_with(|c: char| c.is_ascii_digit()) == ordered
        }
        (ParaKind::Follow { depth: d }, FragKind::Para) => depth == d + 1,
        _ => false,
    }
}

/// 조각 하나(③과 ②의 조각 쪽). `links`는 고침의 링크 표.
fn frag_fail(k: usize, e: &Exp, old: &Doc, new: &Doc, l: &Line, links: &[String]) -> Option<VerifyFail> {
    let was = e.orig.map(|i| &old.lines[i]);
    let same_kind = was.is_some_and(|w| w.frag.kind == l.frag.kind && w.block.depth == l.block.depth);
    let bytes = |d: &Doc, l: &Line| d.src[l.frag.range.clone()].to_vec();
    // 글과 모양 구간. 읽지 못해 잠긴 조각은 모양을 모르므로 고친 조각일 수 없다.
    let reads = |t: &Rich| inline::same(&l.block.rich(), new.map.links(), t, links);
    match e.what {
        What::Same => {
            let tables = |w: &Line| match (&w.block.table, &l.block.table) {
                (Some(a), Some(b)) => table::same(&a.grid(), old.map.links(), &b.grid(), new.map.links()),
                (a, b) => a.is_none() && b.is_none(),
            };
            let same = was.is_some_and(|w| {
                tables(w)
                    && w.block.pic == l.block.pic
                    && w.frag.hash == l.frag.hash && bytes(old, w) == bytes(new, l) && w.frag.editable == l.frag.editable && reads(&w.block.rich())
            });
            (!same || !same_kind).then(|| VerifyFail::Untouched(was.map_or(0, |w| w.span)))
        }
        What::Edited(t) => (!l.frag.editable || !reads(t) || !same_kind).then_some(VerifyFail::Text(k)),
        What::Rekind(kind, t) | What::New(kind, t) => {
            (!l.frag.editable || !reads(t) || !kind_ok(kind, l)).then_some(VerifyFail::Text(k))
        }
        What::Table(g) | What::NewTable(g) => {
            let reads = l.block.table.as_ref().is_some_and(|t| table::same(&t.grid(), new.map.links(), g, links));
            (!l.frag.editable || !reads || l.frag.kind != FragKind::Table).then_some(VerifyFail::Text(k))
        }
        What::NewPic(p) => (l.block.pic.as_ref() != Some(p) || !l.frag.editable || l.frag.kind != FragKind::Para || l.block.depth > 0).then_some(VerifyFail::Text(k)),
        What::Marker => Some(VerifyFail::Text(k)),
    }
}

/// 쓴 바이트를 검증하고 그 바이트의 새 지도를 준다(다음 저장의 기준). 넷 가운데 하나라도 어긋나면 `Err`.
pub fn verify(orig: &SourceMap, out: &[u8], edits: &MdEdits) -> Result<SourceMap, VerifyFail> {
    check(orig, out, edits).map_err(|(f, _)| f)
}

/// `verify`의 본체. 어긋난 곳의 차례(`expect`의 자리)를 함께 준다.
fn check(orig: &SourceMap, out: &[u8], edits: &MdEdits) -> Result<SourceMap, (VerifyFail, usize)> {
    let whole = |f: VerifyFail| (f, usize::MAX);
    let new = SourceMap::parse(out).map_err(|c| whole(VerifyFail::Parse(c)))?;
    // ①
    if new.concat() != out {
        return Err(whole(VerifyFail::Concat));
    }
    let (old_doc, new_doc) = (Doc::new(orig), Doc::new(&new));
    let (exps, tail) = expect(&old_doc, edits).map_err(|c| whole(VerifyFail::Write(c)))?;
    // ④ 줄을 지우거나 다시 썼으면(여러 줄이던 문단의 글을 고친 것도) 줄 끝 종류가 줄 수는 있어도 늘지는 않는다.
    let (was, now) = (eol_kinds(orig.bytes()), eol_kinds(out));
    let first_eol = was == [false; 3] && now == [false, true, false];
    let many = |i: &usize| matches!(orig.spans.get(*i), Some(Span::Frag(f)) if orig.bytes()[f.range.clone()].iter().any(|b| is_eol(*b)));
    let cut = !(edits.removed.is_empty() && edits.rekind.is_empty() && edits.tables.is_empty()) || edits.edited.iter().any(|(i, _)| many(i));
    let fewer = cut && was.iter().zip(now).all(|(w, n)| *w || !n);
    if !(was == now || first_eol || fewer) || new.bom != orig.bom || new.final_newline != orig.final_newline {
        return Err(whole(VerifyFail::LineEnds));
    }
    // ②·③ 조각마다.
    let want: Vec<usize> = (0..exps.len()).filter(|k| exps[*k].is_frag()).collect();
    for (n, (k, l)) in want.iter().zip(&new_doc.lines).enumerate() {
        if let Some(f) = frag_fail(n, &exps[*k], &old_doc, &new_doc, l, edits.links(orig)) {
            let f = if want.len() == new_doc.lines.len() { f } else { VerifyFail::FragCount(want.len(), new_doc.lines.len()) };
            return Err((f, *k));
        }
    }
    if want.len() != new_doc.lines.len() {
        return Err((VerifyFail::FragCount(want.len(), new_doc.lines.len()), want.len().min(new_doc.lines.len())));
    }
    // ② 빈틈마다(맨 앞과 맨 끝까지).
    let mut from = 0;
    for n in 0..=want.len() {
        let to = want.get(n).copied().unwrap_or(exps.len());
        if !gap_ok(&old_doc, &new_doc, &exps, &tail, from, to, n) {
            return Err((VerifyFail::Gap(n), to));
        }
        from = to + 1;
    }
    Ok(new)
}

/// 새 문서의 조각 `n - 1`과 `n` 사이. `from..to`는 그 사이에 줄머리만 남긴 것들의 차례, `to`가 조각 `n`의 차례다.
fn gap_ok(old: &Doc, new: &Doc, exps: &[Exp], tail: &Range<usize>, from: usize, to: usize, n: usize) -> bool {
    let (prev, next) = (from.checked_sub(1).map(|k| &exps[k]), exps.get(to));
    let still = |e: &Exp| e.what.stays();
    let end = new.src.len();
    let (a, b) = (n.checked_sub(1).map(|p| &new.lines[p]), new.lines.get(n));
    // 조각 줄의 꼬리와 줄머리.
    let tail_ok = |e: &Exp, l: &Line| {
        let now = &new.src[l.frag.range.end..l.lines.end];
        match e.orig.filter(|_| still(e)).map(|i| &old.lines[i]) {
            Some(w) => now == &old.src[w.frag.range.end..w.lines.end],
            None => now.is_empty(),
        }
    };
    let lead_ok = |e: &Exp, l: &Line| {
        let now = &new.src[l.lines.start..l.frag.range.start];
        match (e.what, e.orig.map(|i| &old.lines[i])) {
            (What::Same | What::Edited(_) | What::Table(_), Some(w)) => now == &old.src[w.lines.start..w.frag.range.start],
            (What::Rekind(k, _) | What::New(k, _), _) => head_ok(k, now),
            (What::NewTable(_) | What::NewPic(_), _) => now.is_empty(),
            _ => false,
        }
    };
    if !prev.zip(a).is_none_or(|(e, l)| tail_ok(e, l)) || !next.zip(b).is_none_or(|(e, l)| lead_ok(e, l)) {
        return false;
    }
    let start = a.map_or(new.off, |l| l.lines.end);
    let stop = b.map_or(end, |l| l.lines.start);
    if start > stop {
        return false;
    }
    let bytes = &new.src[start..stop];
    // 그대로인 이웃 사이는 바이트까지 같다.
    let gaps = next.map_or(tail.clone(), |e| e.gaps.clone());
    let untouched = from == to && gaps.len() == 1 && prev.is_none_or(still) && next.is_none_or(still);
    if untouched {
        let was = old.gap(gaps.start);
        return bytes == [was.eol, was.mids.concat().as_slice()].concat();
    }
    // 그 밖: 줄바꿈과 빈 줄, 그리고 원래 거기 있던 글 줄과 줄머리만 남긴 줄이 차례대로 있을 뿐이다.
    let mut want: Vec<&[u8]> = Vec::new();
    for k in from..=to {
        let gaps = exps.get(k).map_or(tail.clone(), |e| e.gaps.clone());
        gaps.for_each(|g| want.extend(old.gap(g).mids.into_iter().map(trim_eol).filter(|l| !is_blank(l))));
        if let (true, Some(i)) = (k < to, exps.get(k).and_then(|e| e.orig)) {
            want.push(old.lines[i].frag.prefix.trim_end().as_bytes());
        }
    }
    let skip = a.map_or(0, |l| eol_len(new.src, l.lines.end));
    let broken = a.is_some() && b.is_some() && skip == 0;
    let mids = split_lines(new.src, (start + skip).min(stop)..stop);
    !broken && mids.into_iter().map(trim_eol).filter(|l| !is_blank(l)).eq(want)
}

/// 이보다 많이 고쳐 쓰지 않는다(그 뒤에는 지운 조각을 모두 빈칸으로 남겨 한 번 더 해 본다).
const MAX_REWRITES: usize = 24;

/// 쓰고 검증한다. 지운 조각 때문에 뒤 조각의 구조가 바뀌면 그 조각의 줄머리나 빈칸을 남기고 다시 쓴다(머리 주석).
/// 되면 바이트와 그 지도, 끝내 안 되면 처음 어긋난 까닭.
pub fn write_checked(map: &SourceMap, edits: &MdEdits) -> Result<(Vec<u8>, SourceMap), VerifyFail> {
    let attempt = |e: &MdEdits| -> Result<(Vec<u8>, SourceMap), (VerifyFail, usize)> {
        let out = write(map, e).map_err(|c| (VerifyFail::Write(c), usize::MAX))?;
        let new = check(map, &out, e)?;
        Ok((out, new))
    };
    let (first, mut at) = match attempt(edits) {
        Ok(done) => return Ok(done),
        Err(e) => e,
    };
    if matches!(first, VerifyFail::Write(_)) {
        return Err(first);
    }
    let mut e = edits.clone();
    if !e.same_numbers && e.added.iter().map(|n| n.kind).chain(e.rekind.iter().map(|r| r.1)).any(|k| matches!(k, ParaKind::Item { ordered: true, .. })) {
        e.same_numbers = true;
        match attempt(&e) {
            Ok(done) => return Ok(done),
            Err((_, k)) if k > at => at = k,
            Err(_) => e.same_numbers = false,
        }
    }
    for _ in 0..MAX_REWRITES {
        let Some(next) = keep_more(map, &e, at) else { break };
        e = next;
        match attempt(&e) {
            Ok(done) => return Ok(done),
            // 더 앞에서 어긋났으면 방금 남긴 것 때문이다(글 바로 아래 남은 `-`는 밑줄 제목이 된다): 그것을 한 단계 더 올린다.
            Err((_, k)) => at = at.max(k),
        }
    }
    if !edits.removed.is_empty() {
        e.kept = edits.removed.iter().map(|i| (*i, Keep::Blank)).collect();
        if let Ok(done) = attempt(&e) {
            return Ok(done);
        }
    }
    Err(first)
}

/// 어긋난 차례 `at` 앞에서 가장 가까운 지운 조각을 한 단계 더 남긴다. 남길 것이 없으면 `None`.
fn keep_more(map: &SourceMap, e: &MdEdits, at: usize) -> Option<MdEdits> {
    let doc = Doc::new(map);
    let (exps, tail) = expect(&doc, e).ok()?;
    let stop = exps.get(at).map_or(tail.end, |x| x.gaps.end);
    let mut cand: Vec<usize> = e.removed.iter().filter_map(|s| doc.index_of(*s).ok()).filter(|i| *i < stop).collect();
    cand.sort_unstable();
    for i in cand.into_iter().rev() {
        let span = doc.lines[i].span;
        let mut next = e.clone();
        match e.kept.iter().position(|(k, _)| *k == span) {
            None => {
                let keep = if doc.lines[i].is_item() { Keep::Marker } else { Keep::Blank };
                next.kept.push((span, keep));
            }
            Some(p) if e.kept[p].1 == Keep::Marker => next.kept[p].1 = Keep::Blank,
            Some(_) => continue,
        }
        return Some(next);
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frag_of(map: &SourceMap, text: &str) -> usize {
        // 표는 제 글이 없다. 원문이 그 글을 품은 표를 찾는다.
        let is = |b: &Block| b.text == text || b.table.is_some() && String::from_utf8_lossy(map.slice(&map.spans[b.frag])).contains(text);
        map.blocks().into_iter().find(is).map(|b| b.frag).expect(text)
    }

    #[test]
    fn escape_roundtrips_through_parse() {
        for t in [
            "# 제목 아님", "- 목록 아님", "+ 더하기", "1. 번호 아님", "2) 둘", "*별* _밑줄_", "`코드`", "[링크](주소)",
            "<b>굵게</b>", "a & b &amp; c", "칸 | 칸", "~~취소~~", "$수식$", "각주[^1]", "  앞 공백", "뒤 공백  ",
            "\t탭", "===", "---", "***", "> 인용 아님", "\\역빗금", "C# 언어 #", "    네 칸",
        ] {
            let src = format!("{}\n", escape(t));
            let map = SourceMap::parse(src.as_bytes()).unwrap();
            let blocks = map.blocks();
            assert_eq!(blocks.len(), 1, "{t:?} → {src:?}: {blocks:?}");
            assert_eq!(blocks[0].text, t, "{t:?} → {src:?}");
            assert_eq!(blocks[0].kind, FragKind::Para, "{t:?}");
        }
    }

    #[test]
    fn edited_frag_starting_with_escape_or_space_verifies() {
        let src = "# 제목\n\n- 항목\n\n문단 글\n";
        let map = SourceMap::parse(src.as_bytes()).unwrap();
        for t in ["-빼기", "# 샵", "1. 번호", " 앞 공백", "\t탭", "*별*", "뒤 공백 ", "+", "="] {
            for target in ["제목", "항목", "문단 글"] {
                let edits = MdEdits { edited: vec![(frag_of(&map, target), t.into())], ..Default::default() };
                let out = write(&map, &edits).unwrap();
                verify(&map, &out, &edits).unwrap_or_else(|f| panic!("{target} ← {t:?}: {f:?} {:?}", String::from_utf8_lossy(&out)));
            }
        }
    }

    #[test]
    fn remove_last_line_keeps_final_newline_shape() {
        for (src, want) in [
            ("가\n\n나", "가"),
            ("가\n\n나\n", "가\n"),
            ("가\n\n나\n\n다\n", "가\n\n다\n"),
            ("- 가\n- 나\n", "- 가\n"),
            ("나\n\n가\n", "가\n"),
        ] {
            let map = SourceMap::parse(src.as_bytes()).unwrap();
            let i = frag_of(&map, "나");
            let edits = MdEdits { removed: vec![i], ..Default::default() };
            let out = write(&map, &edits).unwrap();
            assert_eq!(String::from_utf8(out.clone()).unwrap(), want, "{src:?}");
            verify(&map, &out, &edits).unwrap();
        }
    }

    const BODY: ParaKind = ParaKind::Body;
    const DASH: ParaKind = ParaKind::Item { depth: 0, ordered: false };
    const NUM: ParaKind = ParaKind::Item { depth: 0, ordered: true };

    /// 글로 조각을 가리켜 고치고, 검증까지 지난 글을 준다.
    #[derive(Default)]
    struct Fix<'a> {
        turn: Vec<(&'a str, ParaKind)>,
        /// (앞 조각의 글, 종류, 새 글). 빈 글이면 문서 맨 앞.
        add: Vec<(&'a str, ParaKind, &'a str)>,
        cut: Vec<&'a str>,
        edit: Vec<(&'a str, &'a str)>,
    }

    fn edits(map: &SourceMap, f: &Fix) -> MdEdits {
        MdEdits {
            edited: f.edit.iter().map(|(a, b)| (frag_of(map, a), Rich::from(*b))).collect(),
            rekind: f.turn.iter().map(|(t, k)| (frag_of(map, t), *k, Rich::from(*t))).collect(),
            added: f
                .add
                .iter()
                .map(|(a, kind, t)| NewFrag { after: (!a.is_empty()).then(|| frag_of(map, a)), kind: *kind, text: Rich::from(*t), grid: None, pic: None, leads: false })
                .collect(),
            removed: f.cut.iter().map(|t| frag_of(map, t)).collect(),
            ..Default::default()
        }
    }

    #[track_caller]
    fn fixed(src: &str, f: Fix) -> String {
        let map = SourceMap::parse(src.as_bytes()).unwrap();
        let e = edits(&map, &f);
        let out = write(&map, &e).unwrap();
        let text = String::from_utf8(out.clone()).unwrap();
        verify(&map, &out, &e).unwrap_or_else(|v| panic!("{src:?} → {text:?}: {v:?}"));
        text
    }

    #[track_caller]
    fn turn(src: &str, t: &str, k: ParaKind, want: &str) {
        assert_eq!(fixed(src, Fix { turn: vec![(t, k)], ..Default::default() }), want, "{src:?}");
    }

    #[track_caller]
    fn add(src: &str, after: &str, k: ParaKind, t: &str, want: &str) {
        assert_eq!(fixed(src, Fix { add: vec![(after, k, t)], ..Default::default() }), want, "{src:?}");
    }

    #[test]
    fn turn_into_heading_and_back() {
        turn("가\n", "가", ParaKind::Heading(1), "# 가\n");
        turn("가\n\n나\n\n다\n", "나", ParaKind::Heading(6), "가\n\n###### 나\n\n다\n");
        // 닫는 #과 끝 공백은 새 줄에 남지 않는다.
        turn("## 가 ##  \n나\n", "가", BODY, "가\n\n나\n");
        turn("# 가\n\n\n나\n", "가", ParaKind::Heading(3), "### 가\n\n\n나\n");
        // 제목 글의 번호는 막지 않고, 본문이 되면 막는다.
        turn("# 1. 개요\n", "1. 개요", ParaKind::Heading(2), "## 1. 개요\n");
        turn("# 1. 개요\n", "1. 개요", BODY, "1\\. 개요\n");
        turn("# - 가\n", "- 가", DASH, "- \\- 가\n");
    }

    #[test]
    fn turn_into_items_follows_neighbours() {
        // 이웃이 없으면 `-`와 `1.`.
        turn("가\n\n나\n", "나", DASH, "가\n\n- 나\n");
        turn("가\n\n나\n", "나", NUM, "가\n\n1. 나\n");
        // 앞 목록의 기호·들여쓰기·간격을 따르고 빽빽하게 붙는다.
        turn("* 가\n* 나\n\n다\n", "다", DASH, "* 가\n* 나\n* 다\n");
        turn(" +   가\n\n나\n\n다\n", "나", DASH, " +   가\n +   나\n\n다\n");
        turn("- 가\n\n- 나\n\n다\n", "다", DASH, "- 가\n\n- 나\n\n- 다\n");
        // 뒤 목록.
        turn("가\n\n* 나\n* 다\n", "가", DASH, "* 가\n* 나\n* 다\n");
        turn("가\n\n3) 나\n4) 다\n", "가", NUM, "1) 가\n3) 나\n4) 다\n");
        // 문서에서 가장 많이 쓴 것.
        turn("+ 가\n+ 나\n\n본문\n\n* 다\n\n## 끝\n\n라\n", "라", DASH, "+ 가\n+ 나\n\n본문\n\n* 다\n\n## 끝\n\n+ 라\n");
        turn("1) 가\n\n본문\n\n나\n", "나", NUM, "1) 가\n\n본문\n\n1) 나\n");
        // 번호는 앞 항목 + 1, 모두 같은 번호면 그 번호.
        turn("4. 가\n5. 나\n\n다\n", "다", NUM, "4. 가\n5. 나\n6. 다\n");
        turn("1. 가\n1. 나\n\n다\n", "다", NUM, "1. 가\n1. 나\n1. 다\n");
        // 종류가 다른 목록에는 붙지 않는다.
        turn("- 가\n\n나\n", "나", NUM, "- 가\n\n1. 나\n");
        turn("- 가\n- 나\n- 다\n", "나", NUM, "- 가\n\n1. 나\n\n- 다\n");
        // 겹 목록이 달린 항목 뒤에서도 맨 위 목록을 잇는다.
        turn("- 가\n  1. 나\n\n다\n", "다", DASH, "- 가\n  1. 나\n- 다\n");
    }

    #[test]
    fn turn_out_of_list_keeps_neighbours_apart() {
        turn("- 가\n- 나\n- 다\n", "나", BODY, "- 가\n\n나\n\n- 다\n");
        turn("1. 가\n2. 나\n3. 다\n", "나", ParaKind::Heading(2), "1. 가\n\n## 나\n\n3. 다\n");
        turn("- 가\n- 나\n", "나", BODY, "- 가\n\n나\n");
        turn("- 가\n- 나", "나", BODY, "- 가\n\n나");
        turn("- 가\n- 나\n", "가", BODY, "가\n\n- 나\n");
        // 그대로인 이웃 사이의 빽빽한 간격은 고치지 않는다.
        turn("# 제목\n글\n- 가\n- 나\n- 다\n", "다", BODY, "# 제목\n글\n- 가\n- 나\n\n다\n");
    }

    #[test]
    fn new_frags_by_kind() {
        add("가\n", "가", ParaKind::Heading(2), "새", "가\n\n## 새\n");
        add("가\n나\n\n다\n", "다", DASH, "새", "가\n나\n\n다\n\n- 새\n");
        add("# 가\n나\n", "가", BODY, "새", "# 가\n\n새\n\n나\n");
        add("  가\n", "가", BODY, "새", "  가\n\n  새\n");
        // 목록 뒤 본문은 이어지는 줄로 빨려 들지 않는다.
        add("- 가\n- 나\n", "가", BODY, "새", "- 가\n\n새\n\n- 나\n");
        // 같은 목록의 새 항목: 번호는 이어지고 뒤 번호는 고치지 않는다.
        add("1. 가\n2. 나\n", "가", NUM, "새", "1. 가\n2. 새\n2. 나\n");
        add("1. 가\n2. 나\n", "나", NUM, "새", "1. 가\n2. 나\n3. 새\n");
        add("1. 가\n1. 나\n", "나", NUM, "새", "1. 가\n1. 나\n1. 새\n");
        add("7) 가\n", "가", NUM, "새", "7) 가\n8) 새\n");
        add("- 가\n\n- 나\n", "나", DASH, "새", "- 가\n\n- 나\n\n- 새\n");
        // 겹 목록의 새 항목과 이어지는 문단.
        let deep = ParaKind::Item { depth: 1, ordered: true };
        add("- 가\n  1. 나\n- 다\n", "나", deep, "새", "- 가\n  1. 나\n  2. 새\n- 다\n");
        add("- - 가\n", "가", ParaKind::Item { depth: 1, ordered: false }, "새", "- - 가\n  - 새\n");
        add("- 가\n\n  나\n- 다\n", "나", ParaKind::Follow { depth: 0 }, "새", "- 가\n\n  나\n\n  새\n- 다\n");
        // 문서 맨 앞과 빈 문서.
        add("가\n", "", ParaKind::Heading(1), "새", "# 새\n\n가\n");
        add("\n가\n", "", BODY, "새", "새\n\n가\n");
        add("- 가\n", "", DASH, "새", "- 새\n- 가\n");
        add("", "", ParaKind::Heading(1), "새", "# 새");
        // 머리 행만 있는 표 뒤: 정렬 줄은 표에 남는다.
        add("| 가 |\n|---|\n", "가", BODY, "새", "| 가 |\n|---|\n\n새\n");
    }

    #[test]
    fn many_new_frags_in_order() {
        let add = vec![("가", ParaKind::Heading(1), "제목"), ("가", DASH, "하나"), ("가", DASH, "둘"), ("가", BODY, "본문")];
        assert_eq!(fixed("가\n\n나\n", Fix { add, ..Default::default() }), "가\n\n# 제목\n\n- 하나\n- 둘\n\n본문\n\n나\n");
        let add = vec![("", ParaKind::Heading(1), "제목"), ("", NUM, "하나"), ("", NUM, "둘")];
        assert_eq!(fixed("", Fix { add, ..Default::default() }), "# 제목\n\n1. 하나\n2. 둘");
    }

    #[test]
    fn cuts_do_not_glue_neighbours() {
        let cut = |src: &str, t: &str| fixed(src, Fix { cut: vec![t], ..Default::default() });
        // 제목만 가르던 두 문단은 지운 뒤에도 두 문단이다.
        assert_eq!(cut("가\n# 제목\n나\n", "제목"), "가\n\n나\n");
        assert_eq!(cut("# 가\n# 제목\n나\n", "제목"), "# 가\n나\n");
        assert_eq!(cut("1. 가\n2. 나\n3. 다\n", "나"), "1. 가\n3. 다\n");
        // 모두 지우면 끝 줄바꿈만 남는다.
        assert_eq!(cut("가\n", "가"), "\n");
        assert_eq!(cut("가", "가"), "");
        assert_eq!(cut("가\r\n\r\n나", "나"), "가");
        // 지운 자리에 새 조각이 들어온다.
        let f = Fix { cut: vec!["나"], add: vec![("나", ParaKind::Heading(2), "새")], ..Default::default() };
        assert_eq!(fixed("가\n\n나\n\n\n다\n", f), "가\n\n## 새\n\n\n다\n");
    }

    #[test]
    fn kinds_keep_line_ends_bom_and_final_shape() {
        turn("가\r\n\r\n나\r\n", "나", DASH, "가\r\n\r\n- 나\r\n");
        turn("- 가\r\n- 나", "나", BODY, "- 가\r\n\r\n나");
        turn("\u{feff}가\n\n나", "가", ParaKind::Heading(1), "\u{feff}# 가\n\n나");
        turn("\u{feff}가", "가", NUM, "\u{feff}1. 가");
        add("가\r\n", "가", DASH, "새", "가\r\n\r\n- 새\r\n");
        add("\u{feff}가", "", DASH, "새", "\u{feff}- 새\n\n가");
        // 섞인 줄 끝: 그 자리의 줄 끝을 따른다.
        add("가\r\n\r\n나\n", "가", BODY, "새", "가\r\n\r\n새\r\n\r\n나\n");
        add("가\r\n\r\n나\n", "나", BODY, "새", "가\r\n\r\n나\n\n새\n");
    }

    /// 규칙마다 하나씩: 어긋난 출력은 거절한다.
    /// 구간의 모양이나 링크 주소가 하나라도 다르면 받지 않는다. 고친 조각도, 고치지 않은 조각도.
    #[test]
    fn verify_refuses_changed_marks_and_addresses() {
        let src = "앞 **굵은** [글](<a b> \"제\") `코드` 뒤\n\n끝 *글*\n";
        let map = SourceMap::parse(src.as_bytes()).unwrap();
        let block = map.blocks().into_iter().next().unwrap();
        let mut text = block.rich();
        text.splice(1, 1, &Rich::from("쪽"));
        let edits = MdEdits { edited: vec![(block.frag, text)], ..Default::default() };
        let good = src.replacen("앞", "앞쪽", 1);
        assert_eq!(String::from_utf8(write(&map, &edits).unwrap()).unwrap(), good);
        verify(&map, good.as_bytes(), &edits).unwrap();
        for (from, to) in [
            ("**굵은**", "굵은"),
            ("**굵은**", "*굵은*"),
            ("**굵은**", "**굵**은"),
            ("**굵은** ", "**굵은 **"),
            ("`코드`", "코드"),
            ("`코드`", "`코`드"),
            ("(<a b>", "(<a c>"),
            ("(<a b>", "(<a  b>"),
            ("\"제\"", "'제'"),
            ("\"제\"", "\"재\""),
            (" \"제\"", ""),
            ("[글](<a b> \"제\")", "글"),
            ("뒤", "~~뒤~~"),
        ] {
            let bad = good.replacen(from, to, 1);
            assert_ne!(bad, good);
            let r = verify(&map, bad.as_bytes(), &edits).map(drop);
            assert_eq!(r, Err(VerifyFail::Text(0)), "{bad:?}");
        }
        // 고치지 않은 조각은 기호의 꼴만 달라도 안 된다.
        let bad = good.replacen("*글*", "_글_", 1);
        assert!(matches!(verify(&map, bad.as_bytes(), &edits).map(drop), Err(VerifyFail::Untouched(_))));
        // 고친 조각의 꼴이 다른 것은 같은 글이다(쓰기는 원래 꼴을 지킨다).
        verify(&map, good.replacen("**굵은**", "__굵은__", 1).as_bytes(), &edits).unwrap();
    }

    #[test]
    fn verify_refuses_wrong_kinds_and_gaps() {
        #[track_caller]
        fn no(src: &str, f: Fix, bad: &str, want: fn(&VerifyFail) -> bool) {
            let map = SourceMap::parse(src.as_bytes()).unwrap();
            match verify(&map, bad.as_bytes(), &edits(&map, &f)) {
                Err(e) if want(&e) => {}
                other => panic!("{bad:?}: {:?}", other.map(|_| "받음")),
            }
        }
        let text = |f: &VerifyFail| matches!(f, VerifyFail::Text(_));
        let gap = |f: &VerifyFail| matches!(f, VerifyFail::Gap(_));
        let turned = |k| Fix { turn: vec![("나", k)], ..Default::default() };
        let added = |k| Fix { add: vec![("가", k, "새")], ..Default::default() };
        // 바꾼 조각의 종류·수준·기호 갈래·깊이가 정한 것과 다르다.
        no("가\n\n나\n", turned(ParaKind::Heading(2)), "가\n\n# 나\n", text);
        no("가\n\n나\n", turned(DASH), "가\n\n1. 나\n", text);
        no("가\n\n나\n", turned(NUM), "가\n\n나\n", text);
        no("가\n\n나\n", turned(ParaKind::Heading(1)), "가\n\n나\n===\n", text);
        no("- 가\n\n나\n", turned(DASH), "- 가\n  - 나\n", text);
        // 새 조각의 종류가 다르다.
        no("가\n", added(DASH), "가\n\n새\n", text);
        no("가\n", added(BODY), "가\n\n# 새\n", text);
        // 바꾸지 않은 조각의 종류·깊이가 딸려 바뀌었다.
        no("- 가\n- 나\n", Fix::default(), "- 가\n  - 나\n", |f| matches!(f, VerifyFail::Untouched(_)));
        no("- 가\n- 나\n", Fix { edit: vec![("나", "새")], ..Default::default() }, "- 가\n  - 새\n", text);
        // 닿지 않은 빈틈이 바뀌었다.
        no("가\n\n나\n\n다\n", Fix { turn: vec![("다", DASH)], ..Default::default() }, "가\n\n\n나\n\n- 다\n", gap);
        // 닿은 빈틈에 공백·줄머리가 아닌 줄(조각이 되지 않는 빈 항목)이 끼었다.
        no("가\n\n나\n", turned(ParaKind::Heading(1)), "가\n\n-\n\n# 나\n", gap);
        // 새 줄머리가 그 종류의 꼴이 아니다(닫는 #이 남았다, 빈칸이 둘이다).
        no("가\n\n나\n", turned(ParaKind::Heading(1)), "가\n\n# 나 #\n", gap);
        no("가\n\n나\n", turned(ParaKind::Heading(1)), "가\n\n#  나\n", gap);
        // 원래 거기 있던 줄(빈 항목)이 사라졌다.
        no("가\n\n-\n\n나\n", turned(ParaKind::Heading(1)), "가\n\n# 나\n", gap);
        // 그대로인 조각의 줄머리가 바뀌었다.
        no("- 가\n- 나\n", turned(BODY), "-  가\n\n나\n", gap);
        // 줄 끝 종류가 늘었다.
        no("가\n\n나\n", turned(DASH), "가\n\r\n- 나\n", |f| *f == VerifyFail::LineEnds);
        no("가\n\n나\n", turned(DASH), "가\n\n- 나", |f| *f == VerifyFail::LineEnds);
    }

    /// 지운 조각에 딸린 목록이 부모를 잃으면 그 줄머리나 빈칸을 남긴다.
    #[test]
    fn removed_parents_leave_a_place() {
        let go = |src: &str, f: Fix| {
            let map = SourceMap::parse(src.as_bytes()).unwrap();
            String::from_utf8(write_checked(&map, &edits(&map, &f)).unwrap().0).unwrap()
        };
        let cut = |t| Fix { cut: vec![t], ..Default::default() };
        assert_eq!(go("- 가\n  - 나\n- 다\n", cut("가")), "-\n  - 나\n- 다\n");
        assert_eq!(go("- 가\n\n  - 나\n", cut("가")), "- &#32;\n\n  - 나\n");
        assert_eq!(go("- 가\n- 나\n", cut("가")), "- 나\n");
        // 자릿수가 늘면 딸린 목록이 어긋나므로 같은 번호를 쓴다.
        let f = Fix { add: vec![("가", NUM, "새")], ..Default::default() };
        assert_eq!(go("9. 가\n   - 나\n", f), "9. 가\n9. 새\n   - 나\n");
    }
}
