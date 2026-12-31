//! 조각의 줄 안 내용(W3, 표 칸도): 글과 그 모양(굵게·기울임·취소선·코드·링크)의 구간 목록, 원문에서 읽기, 원문으로 쓰기.
//!
//! 읽기(`Reader`)는 파서 이벤트를 따라가며 화면 글자마다 원문 바이트 범위를 적는다(역빗금·문자 참조·줄 안 줄바꿈까지).
//! 이벤트 사이에 설명할 수 없는 바이트가 하나라도 있거나 모르는 문법(그림, `<br>`이 아닌 HTML, 참조 링크,
//! 꺼 둔 확장처럼 보이는 글, 짝을 잃은 `*`·`~`·백틱)이 있으면 그 조각은 읽지 않은 것으로 하고 지도가 잠근다.
//!
//! 쓰기(`write`)는 후보를 차례로 만들어 **그 조각만** 다시 파싱해 보고, 화면과 같은 글자·모양·링크 주소가 나오는 첫
//! 후보를 쓴다. 하나도 없으면 `None`이고, 편집 전 검사와 저장이 모두 이 함수를 부르므로 받은 고침은 저장된다.
//! 1. 바뀐 글자만 원문 사이에 끼운다(표시 기호와 고치지 않은 글자는 바이트 그대로).
//! 2. 바뀐 곳을 감싼, 표시 기호 밖에서 시작하고 끝나는 부분만 새로 쓴다. 안 되면 뒤, 앞, 앞뒤로 한 글자씩 넓혀 본다. 줄 나눔은
//!    맨 나중에만 넘는다: 앞 줄의 표기까지 새로 쓰게 된다.
//!    바뀐 곳이 떨어져 있으면 1·2를 곳마다 한다(`changes`). 그 사이의 줄은 고치지 않은 것이라 바이트 그대로여야 한다. 안 되면 한 덩이로 본다.
//!    바뀐 곳을 여러 가지로 볼 수 있으면 원문의 표기를 더 많이 남기는 쪽을 먼저 해 본다(`sparing`).
//! 3. 줄 안 내용 전체를 새로 쓴다. 기호는 원래 꼴(`Mark`), 안 되면 `**`와 `_`처럼 겹치지 않는 꼴.
//!
//! 기호가 글자에 붙어 뜻을 잃는 자리(`**"인용"**은`)는 빈칸을 넣지 않고 이웃 글자를 문자 참조로 쓴다
//! (`**"인용"**&#51008;`). 어디서 보아도 같은 글이다.
//!
//! 굵게·기울임·취소선의 앞뒤 끝에 걸린 빈칸은 쓰기 전에 모양을 뗀다(`Rich::tidy`): `**가 **나`는 굵게가 되지 않고, 빈칸의
//! 굵기는 보이지 않는다. 줄 안 줄바꿈(soft break)은 화면에 빈칸이고 그 빈칸에 표(`Mark::soft`)를 달아 다시 쓸 때 줄을 나눈다. 바뀐 곳을 찾을 때 친 빈칸과는
//! 다른 글자로 본다.
//!
//! 문단 안의 줄 나눔은 화면 글의 `\n`이다. 원문의 굳은 줄바꿈(빈칸 둘이나 역빗금)과 `<br>`을 모두 그것으로 읽고, 새로 쓸 때는 문서가 쓰던 꼴(`Place::brk`)로
//! 적는다. 굳은 줄바꿈이 뜻을 잃는 자리(글의 처음과 끝, 잇단 줄 나눔, 한 줄 제목, 표 칸)에는 `<br>`을 적는다. 이스케이프된 주소만 든 링크(`<https://…>`)는 주소가 글인 링크로 읽는다.

use std::collections::HashMap;
use std::ops::Range;

use pulldown_cmark::{Event, LinkType, Tag};

use super::map;
use crate::history::diff::hunks;

/// 백틱을 이보다 많이 쓴 코드는 잠근다.
pub(crate) const MAX_TICKS: usize = 7;
/// 한 문서에서 고칠 수 있는 링크 수. 넘으면 그 조각부터 잠근다.
pub(crate) const MAX_LINKS: usize = u16::MAX as usize;

/// 글자 하나의 줄 안 모양과, 그것을 적은 기호의 꼴.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub struct Mark {
    /// 0 아님, 1 `**`, 2 `__`.
    pub bold: u8,
    /// 0 아님, 1 `*`, 2 `_`.
    pub italic: u8,
    /// 0 아님, 1 `~~`, 2 `~`.
    pub strike: u8,
    /// 줄 안 코드면 백틱 개수.
    pub code: u8,
    /// 링크면 문서 링크 표(`SourceMap::links`)의 번호(1부터).
    pub link: u16,
    /// 원문에서 줄바꿈이던 빈칸.
    pub soft: bool,
}

const BOLD: u8 = 1;
const ITALIC: u8 = 2;
const STRIKE: u8 = 4;
const FLAGS: [u8; 3] = [BOLD, ITALIC, STRIKE];

impl Mark {
    /// 기호의 꼴을 뺀, 화면에 보이는 모양.
    pub fn look(self) -> Mark {
        Mark {
            bold: self.bold.min(1),
            italic: self.italic.min(1),
            strike: self.strike.min(1),
            code: self.code.min(1),
            link: self.link,
            soft: false,
        }
    }

    /// 원문에 적은 것이 같은지 볼 모양: 화면에 같은 빈칸이라도 줄바꿈이던 것과 친 것은 다르다.
    fn kept(self) -> Mark {
        Mark { soft: self.soft, ..self.look() }
    }

    fn flags(self) -> u8 {
        let on = |v: u8, f: u8| if v > 0 { f } else { 0 };
        on(self.bold, BOLD) | on(self.italic, ITALIC) | on(self.strike, STRIKE)
    }

    fn without(self, flag: u8) -> Mark {
        match flag {
            BOLD => Mark { bold: 0, ..self },
            ITALIC => Mark { italic: 0, ..self },
            _ => Mark { strike: 0, ..self },
        }
    }
}

/// 글과 모양 구간. 구간의 글자 수를 더하면 글의 글자 수와 같고, 이웃 구간은 모양이 다르며 빈 구간은 없다.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Rich {
    pub text: String,
    runs: Vec<(u32, Mark)>,
}

impl From<&str> for Rich {
    fn from(text: &str) -> Rich {
        Rich::plain(text.to_owned())
    }
}

impl From<String> for Rich {
    fn from(text: String) -> Rich {
        Rich::plain(text)
    }
}

impl FromIterator<(char, Mark)> for Rich {
    fn from_iter<I: IntoIterator<Item = (char, Mark)>>(it: I) -> Rich {
        let mut out = Rich::default();
        for (c, m) in it {
            out.text.push(c);
            out.grow(1, m);
        }
        out
    }
}

fn is_ws(c: char) -> bool {
    c == ' ' || c == '\t'
}

impl Rich {
    pub fn plain(text: String) -> Rich {
        let n = text.chars().count() as u32;
        Rich { text, runs: if n == 0 { Vec::new() } else { vec![(n, Mark::default())] } }
    }

    /// 글과 구간으로 만든다. 구간의 글자 수가 글과 다르면 `None`.
    pub fn new(text: String, runs: &[(u32, Mark)]) -> Option<Rich> {
        let mut out = Rich { text, runs: Vec::with_capacity(runs.len()) };
        runs.iter().for_each(|(n, m)| out.grow(*n, *m));
        (out.runs.iter().map(|r| r.0 as usize).sum::<usize>() == out.text.chars().count()).then_some(out)
    }

    fn grow(&mut self, n: u32, m: Mark) {
        match self.runs.last_mut() {
            _ if n == 0 => {}
            Some(r) if r.1 == m => r.0 += n,
            _ => self.runs.push((n, m)),
        }
    }

    pub fn runs(&self) -> &[(u32, Mark)] {
        &self.runs
    }

    pub fn is_empty(&self) -> bool {
        self.text.is_empty()
    }

    pub fn is_plain(&self) -> bool {
        self.runs.iter().all(|r| r.1 == Mark::default())
    }

    /// 글이 없거나 줄 나눔뿐인가. 마크다운에 적을 것이 없어 빈 문단과 같다.
    pub fn is_void(&self) -> bool {
        self.text.bytes().all(|b| b == b'\n')
    }

    pub(crate) fn has_breaks(&self) -> bool {
        self.text.contains('\n')
    }

    /// 글자마다의 모양.
    pub fn marks(&self) -> impl Iterator<Item = Mark> + '_ {
        self.runs.iter().flat_map(|(n, m)| std::iter::repeat_n(*m, *n as usize))
    }

    pub fn chars(&self) -> impl Iterator<Item = (char, Mark)> + '_ {
        self.text.chars().zip(self.marks())
    }

    /// 글자 수.
    pub fn len(&self) -> u32 {
        self.runs.iter().map(|r| r.0).sum()
    }

    /// 화면에서 같은가(기호의 꼴은 보지 않는다). 링크는 같은 표의 번호로 견준다.
    pub fn same_look(&self, o: &Rich) -> bool {
        self.text == o.text && self.marks().map(Mark::look).eq(o.marks().map(Mark::look))
    }

    /// 글자 `a..b`를 `with`로 바꾼다(넘치는 자리는 끝으로 본다).
    pub(crate) fn splice(&mut self, a: u32, b: u32, with: &Rich) {
        let mut v: Vec<(char, Mark)> = self.chars().collect();
        let b = (b as usize).min(v.len());
        let a = (a as usize).min(b);
        v.splice(a..b, with.chars());
        *self = v.into_iter().collect();
    }

    /// 자리 `at`에서 나눠 뒤쪽을 떼어 준다.
    pub(crate) fn split_off(&mut self, at: u32) -> Rich {
        let tail = self.chars().skip(at as usize).collect();
        *self = self.chars().take(at as usize).collect();
        tail
    }

    /// 글자 `a..b`의 모양을 바꾼다.
    pub(crate) fn update(&mut self, a: u32, b: u32, f: impl Fn(Mark) -> Mark) {
        let on = a as usize..b as usize;
        *self = self.chars().enumerate().map(|(i, (c, m))| (c, if on.contains(&i) { f(m) } else { m })).collect();
    }

    /// 자리 `at`에 친 글의 모양. 앞 글자(맨 앞이면 뒤 글자)를 잇되, 코드와 링크는 그 안에서 칠 때만 잇는다: 끝에서
    /// 이으면 문단 끝의 링크·코드 뒤에 보통 글을 쓸 길이 없다.
    pub(crate) fn typed_mark(&self, at: u32) -> Mark {
        let prev = at.checked_sub(1).and_then(|i| self.marks().nth(i as usize));
        typed_between(prev, self.marks().nth(at as usize))
    }

    /// 굵게·기울임·취소선이 켜진 구간의 앞뒤 끝 빈칸에서 그 모양을 뗀다(머리 주석). 링크와 코드 안의 빈칸은 그대로 둔다. 줄 나눔에는 코드가 없고, 링크의 끝에
    /// 놓인 줄 나눔은 링크 밖의 것이다.
    pub fn tidy(&self) -> Rich {
        if self.is_plain() {
            return self.clone();
        }
        let mut v: Vec<(char, Mark)> = self.chars().collect();
        for i in (0..v.len()).filter(|i| self.has_breaks() && v[*i].0 == '\n').collect::<Vec<_>>() {
            v[i].1.code = 0;
        }
        // 링크의 앞쪽 끝은 앞에서부터, 뒤쪽 끝은 뒤에서부터 보아야 잇단 줄 나눔이 모두 빠진다.
        for (i, near) in (0..v.len()).map(|i| (i, i.checked_sub(1))).chain((0..v.len()).rev().map(|i| (i, Some(i + 1)))) {
            if v[i].0 == '\n' && v[i].1.link != near.and_then(|k| v.get(k)).map_or(0, |x| x.1.link) {
                v[i].1.link = 0;
            }
        }
        for f in FLAGS {
            let loose = |(c, m): (char, Mark)| (is_ws(c) || c == '\n') && m.code == 0 && m.link == 0;
            let mut i = 0;
            while i < v.len() {
                if v[i].1.flags() & f == 0 {
                    i += 1;
                    continue;
                }
                let end = v[i..].iter().position(|x| x.1.flags() & f == 0).map_or(v.len(), |n| i + n);
                let lead = v[i..end].iter().take_while(|x| loose(**x)).count();
                let trail = v[i + lead..end].iter().rev().take_while(|x| loose(**x)).count();
                for x in (i..i + lead).chain(end - trail..end) {
                    v[x].1 = v[x].1.without(f);
                }
                i = end;
            }
        }
        v.into_iter().collect()
    }
}

/// 앞뒤 글자의 모양으로 그 사이에 친 글의 모양을 정한다(`Rich::typed_mark`).
pub(crate) fn typed_between(prev: Option<Mark>, next: Option<Mark>) -> Mark {
    let m = prev.or(next).unwrap_or_default();
    let inside = |same: bool| prev.is_some() && same;
    Mark {
        code: if inside(next.is_some_and(|n| n.code > 0)) { m.code } else { 0 },
        link: if inside(next.is_some_and(|n| n.link == m.link)) { m.link } else { 0 },
        soft: false,
        ..m
    }
}

/// 두 글이 화면에서 같은가. 링크는 저마다의 표에서 주소·제목의 원문 바이트로 견준다.
pub(crate) fn same(a: &Rich, a_links: &[String], b: &Rich, b_links: &[String]) -> bool {
    fn raw(links: &[String], m: Mark) -> Option<&str> {
        // 표에 없는 번호는 아무것과도 같지 않게 한다.
        (m.link > 0).then(|| links.get(usize::from(m.link) - 1).map_or("", String::as_str))
    }
    a.text == b.text
        && a.marks().zip(b.marks()).all(|(x, y)| {
            let (p, q) = (raw(a_links, x), raw(b_links, y));
            Mark { link: 0, ..x.look() } == Mark { link: 0, ..y.look() } && p == q && p != Some("")
        })
}

// ───────────────────────── 읽기 ─────────────────────────

/// 표시 기호 하나(여는 것 또는 닫는 것).
#[derive(Debug, Clone)]
struct Delim {
    /// 다음에 올 글자의 차례.
    at: usize,
    src: Range<usize>,
    /// 여닫는 짝의 번호.
    id: u32,
    open: bool,
    /// 이 기호 뒤의 모양.
    mark: Mark,
}

/// 링크 글 뒤의 원문을 주소와 그 뒤의 것(제목, 앞 빈칸까지)으로 나눈다.
fn split_tail(tail: &str) -> Option<(&str, &str)> {
    let inner = tail.strip_prefix("](")?.strip_suffix(')')?.trim_start_matches(is_ws);
    let (mut deep, mut skip) = (0, false);
    let angle = inner.starts_with('<');
    let end = inner.char_indices().skip(usize::from(angle)).find(|(_, c)| {
        if std::mem::take(&mut skip) {
            return false;
        }
        match c {
            '\\' => skip = true,
            '>' if angle => return true,
            '(' if !angle => deep += 1,
            ')' if !angle => deep -= 1,
            _ => {}
        }
        !angle && (is_ws(*c) || deep < 0)
    });
    let at = end.map_or(inner.len(), |(i, c)| i + if angle { c.len_utf8() } else { 0 });
    Some(inner.split_at(at))
}

/// 주소 `address`로 가는 링크의 글 뒤 원문. `was`는 주소를 바꾸는 링크의 것으로, 제목이 있으면 지킨다. 적을 수 없는 주소면 `None`.
pub(crate) fn link_tail(address: &str, was: &str) -> Option<String> {
    let title = split_tail(was).map_or("", |t| t.1.trim_end_matches(is_ws));
    // 괄호와 꺾쇠, `|`는 원문의 문법과 겹친다. 같은 주소의 `%XX` 꼴로 적는다.
    let safe = |c: char| match c {
        '(' | ')' | '<' | '>' | '|' | '"' | '`' => format!("%{:02X}", c as u32),
        c => c.to_string(),
    };
    let plain: String = address.chars().map(safe).collect();
    if plain.is_empty() || plain.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return None;
    }
    let same = |tail: &String| link_address(tail).as_deref() == Some(plain.as_str());
    [plain.clone(), plain.replace('\\', "\\\\").replace('&', "&amp;")].iter().map(|a| format!("]({a}{title})")).find(same)
}

/// 링크 글 뒤의 원문에 제목(`"…"`)이 있는가.
pub(crate) fn has_title(tail: &str) -> bool {
    split_tail(tail).is_some_and(|t| !t.1.trim_matches(is_ws).is_empty())
}

/// 파서가 읽은 링크의 주소. 꺾쇠로 적은 메일 주소에는 `mailto:`를 붙인다.
pub(crate) fn address_of(tag: &Tag) -> Option<String> {
    let Tag::Link { link_type, dest_url, .. } = tag else { return None };
    let mail = if *link_type == LinkType::Email && !dest_url.starts_with("mailto:") { "mailto:" } else { "" };
    Some(format!("{mail}{dest_url}"))
}

/// 링크 글 뒤의 원문(`](주소 "제목")`)에 적힌 주소.
pub(crate) fn link_address(tail: &str) -> Option<String> {
    pulldown_cmark::Parser::new(&format!("[a{tail}")).find_map(|e| match e {
        Event::Start(Tag::Link { dest_url, .. }) => Some(dest_url.into_string()),
        _ => None,
    })
}

/// 읽은 줄 안 내용. 링크 번호는 `links`(이 조각의 것) 안의 번호다.
#[derive(Debug, Clone, Default)]
pub(crate) struct Read {
    pub rich: Rich,
    /// 링크마다 글 뒤의 원문(`](주소 "제목")`).
    pub links: Vec<String>,
    /// 글자마다 원문 바이트.
    toks: Vec<Range<usize>>,
    delims: Vec<Delim>,
}

/// 글자 사이의 원문 자리 하나: 표시 기호의 안이나 밖.
#[derive(Debug, Clone)]
struct Spot {
    pos: usize,
    /// 열려 있는 짝들.
    stack: Vec<u32>,
    mark: Mark,
}

impl Read {
    /// 원문 자리를 `by`만큼 당긴다.
    pub(super) fn moved(mut self, by: usize) -> Read {
        let ranges = self.toks.iter_mut().chain(self.delims.iter_mut().map(|d| &mut d.src));
        ranges.for_each(|r| *r = r.start - by..r.end - by);
        self
    }

    /// 글자 `i` 앞의 자리들(원문 차례).
    fn spots(&self, i: usize) -> Vec<Spot> {
        let first = self.delims.first().map(|d| d.src.start).into_iter().chain(self.toks.first().map(|t| t.start)).min();
        let pos = i.checked_sub(1).and_then(|p| self.toks.get(p)).map_or(first.unwrap_or(0), |t| t.end);
        let mut now = Spot { pos, stack: Vec::new(), mark: Mark::default() };
        let mut out = Vec::new();
        let mut here = false;
        for d in self.delims.iter().take_while(|d| d.at <= i) {
            if d.at == i && !here {
                here = true;
                out.push(now.clone());
            }
            if d.open {
                now.stack.push(d.id);
            } else {
                now.stack.pop();
            }
            now.mark = d.mark;
            if here {
                now.pos = d.src.end;
                out.push(now.clone());
            }
        }
        if !here {
            out.push(now);
        }
        out
    }
}

struct Frame {
    id: u32,
    before: Mark,
    len: usize,
    link: bool,
}

/// 파서 이벤트로 `Read`를 만든다. 설명할 수 없는 것을 만나면 멈추고(`dead`) 끝에 `None`을 준다.
#[derive(Default)]
pub(crate) struct Reader {
    read: Read,
    stack: Vec<Frame>,
    mark: Mark,
    pos: Option<usize>,
    /// 바로 앞이 줄 안 줄바꿈이다(다음 줄의 들여쓰기를 그 글자에 붙인다).
    soft: bool,
    dead: bool,
    ids: u32,
    /// 표 칸의 글이다: 코드 안의 `\|`는 `|`다.
    cell: bool,
    /// 바로 앞이 `<br>`이다.
    br: bool,
    /// 글자가 주소 그대로인 링크(`<https://…>`)의 자리들. 그 안의 `_`나 `~`는 표시 기호가 아니다.
    bare: Vec<Range<usize>>,
}

/// 굳은 줄바꿈을 쓸 수 없는 자리의 줄 나눔.
pub(crate) const BR: &str = "<br>";
/// `<br>` 뒤에서 원문의 줄도 바꾼 꼴(그 줄바꿈은 줄 나눔에 든다).
pub(crate) const BR_LINE: &str = "<br>\n";

pub(crate) fn is_br(html: &str) -> bool {
    let inner = html.trim_ascii().strip_prefix('<').and_then(|s| s.strip_suffix('>')).map(|s| s.trim_end_matches('/').trim_ascii());
    inner.is_some_and(|s| s.eq_ignore_ascii_case("br"))
}

impl Reader {
    pub(crate) fn in_cell() -> Reader {
        Reader { cell: true, ..Reader::default() }
    }

    pub(crate) fn feed(&mut self, src: &str, ev: &Event, r: &Range<usize>) {
        if !self.dead && self.step(src, ev, r).is_none() {
            self.dead = true;
            self.read = Read::default();
        }
    }

    fn push(&mut self, c: char, mark: Mark, src: Range<usize>) {
        self.read.rich.text.push(c);
        self.read.rich.grow(1, mark);
        self.read.toks.push(src);
    }

    fn delim(&mut self, src: Range<usize>, id: u32, open: bool, mark: Mark) {
        self.read.delims.push(Delim { at: self.read.toks.len(), src, id, open, mark });
        self.mark = mark;
    }

    fn id(&mut self) -> u32 {
        self.ids += 1;
        self.ids
    }

    /// 앞 항목의 끝과 이 항목의 처음 사이를 살피고 이 항목이 시작하는 바이트를 준다. 글이면 막은 역빗금까지 든다.
    fn enter(&mut self, src: &str, start: usize, text: bool) -> Option<usize> {
        let slash = text && start > self.pos.unwrap_or(0) && src.as_bytes().get(start - 1) == Some(&b'\\');
        let begin = start - usize::from(slash);
        let gap = src.get(self.pos.unwrap_or(begin)..begin)?;
        if !gap.is_empty() {
            if !self.soft || !gap.chars().all(is_ws) {
                return None;
            }
            self.read.toks.last_mut()?.end = begin;
        }
        self.soft = false;
        Some(begin)
    }

    fn step(&mut self, src: &str, ev: &Event, r: &Range<usize>) -> Option<()> {
        let after_br = std::mem::take(&mut self.br);
        match ev {
            Event::Text(s) => {
                let mut from = self.enter(src, r.start, true)?;
                let seg = src.get(r.clone())?;
                if seg == &**s {
                    let mut end = r.start;
                    for c in s.chars() {
                        end += c.len_utf8();
                        self.push(c, self.mark, from..end);
                        from = end;
                    }
                } else {
                    let mut it = s.chars();
                    let c = it.next().filter(|c| seg.starts_with('&') && seg.ends_with(';') && *c != '\n')?;
                    if it.next().is_some() {
                        return None;
                    }
                    self.push(c, self.mark, from..r.end);
                }
                self.pos = Some(r.end);
            }
            Event::Code(s) => {
                self.enter(src, r.start, false)?;
                let seg = src.get(r.clone())?;
                let n = seg.bytes().take_while(|b| *b == b'`').count();
                let inner = seg.get(n..seg.len().checked_sub(n)?)?;
                if self.cell && inner.contains("\\|") {
                    return self.code_with_bars(s, inner, r, n);
                }
                let pad = usize::from(inner != &**s);
                if n > MAX_TICKS || inner.contains(['\n', '\r']) || inner.get(pad..inner.len().checked_sub(pad)?)? != &**s {
                    return None;
                }
                let (id, before) = (self.id(), self.mark);
                let code = Mark { code: n as u8, ..before };
                let mut at = r.start + n + pad;
                self.delim(r.start..at, id, true, code);
                for c in s.chars() {
                    self.push(c, code, at..at + c.len_utf8());
                    at += c.len_utf8();
                }
                self.delim(at..r.end, id, false, before);
                self.pos = Some(r.end);
            }
            Event::InlineHtml(s) if is_br(s) => {
                self.enter(src, r.start, false)?;
                self.push('\n', self.mark, r.clone());
                self.pos = Some(r.end);
                self.br = !self.cell;
            }
            Event::HardBreak => {
                let from = self.pos.filter(|_| !self.soft)?;
                let seg = src.get(from..r.end)?.trim_end_matches(['\n', '\r']);
                if !(seg == "\\" || seg.chars().all(is_ws)) {
                    return None;
                }
                self.push('\n', self.mark, from..r.end);
                self.pos = Some(r.end);
                self.soft = true;
            }
            // 할 일의 확인 상자는 글 맨 앞의 두 글자(`CHECKS`와 빈칸)로 읽는다. 쓸 때 되돌린다(`write`).
            Event::TaskListMarker(done) if self.read.toks.is_empty() && self.read.delims.is_empty() => {
                let end = r.end + 1;
                if src.get(r.end..end)? != " " || src.get(r.clone())?.len() != 3 {
                    return None;
                }
                self.push(CHECKS[usize::from(*done)].0, self.mark, r.clone());
                self.push(' ', self.mark, r.end..end);
                self.pos = Some(end);
            }
            Event::SoftBreak => {
                let from = self.pos.filter(|_| !self.soft)?;
                if !src.get(from..r.start)?.chars().all(is_ws) {
                    return None;
                }
                // `<br>` 뒤의 줄바꿈은 그 줄 나눔에 든다.
                if after_br {
                    self.read.toks.last_mut()?.end = r.end;
                } else {
                    self.push(' ', Mark { soft: true, ..self.mark }, from..r.end);
                }
                self.pos = Some(r.end);
                self.soft = true;
            }
            Event::Start(tag) => {
                self.enter(src, r.start, false)?;
                let (before, seg) = (self.mark, src.get(r.clone())?.as_bytes());
                let style = 1 + u8::from(seg.first() == Some(&b'_'));
                // 같은 모양이 겹치면(`**가 *나** 다*`를 파서는 기울임 셋으로 읽는다) 쓴 사람의 뜻을 알 수 없어 잠근다.
                let (len, mark) = match tag {
                    Tag::Emphasis if before.italic == 0 => (1, Mark { italic: style, ..before }),
                    Tag::Strong if before.bold == 0 => (2, Mark { bold: style, ..before }),
                    Tag::Strikethrough if before.strike == 0 => {
                        let two = seg.len() > 4 && seg.starts_with(b"~~") && seg.ends_with(b"~~");
                        (1 + usize::from(two), Mark { strike: 2 - u8::from(two), ..before })
                    }
                    Tag::Link { link_type: LinkType::Autolink | LinkType::Email, .. } if before.link == 0 => {
                        self.read.links.push(link_tail(&address_of(tag)?, "")?);
                        self.bare.push(r.clone());
                        (1, Mark { link: u16::try_from(self.read.links.len()).ok()?, ..before })
                    }
                    Tag::Link { link_type: LinkType::Inline, .. } if before.link == 0 => {
                        self.read.links.push(String::new());
                        (1, Mark { link: u16::try_from(self.read.links.len()).ok()?, ..before })
                    }
                    _ => return None,
                };
                let id = self.id();
                self.stack.push(Frame { id, before, len, link: matches!(tag, Tag::Link { link_type: LinkType::Inline, .. }) });
                self.delim(r.start..r.start + len, id, true, mark);
                self.pos = Some(r.start + len);
            }
            Event::End(_) => {
                let f = self.stack.pop()?;
                let from = self.pos.filter(|_| !self.soft)?;
                let tail = src.get(from..r.end)?;
                if f.link {
                    if !tail.starts_with("](") || !tail.ends_with(')') || tail.contains(['\n', '\r']) {
                        return None;
                    }
                    *self.read.links.last_mut()? = tail.to_owned();
                } else if tail.len() != f.len {
                    return None;
                }
                if self.read.delims.last().is_some_and(|d| d.id == f.id && d.at == self.read.toks.len()) {
                    // 글이 없는 짝(`[](주소)`)은 화면에 없어 지켜 줄 수 없다.
                    return None;
                }
                self.delim(from..r.end, f.id, false, f.before);
                self.pos = Some(r.end);
            }
            _ => return None,
        }
        Some(())
    }

    /// 표 칸의, `|`를 `\|`로 막은 코드.
    fn code_with_bars(&mut self, s: &str, inner: &str, r: &Range<usize>, n: usize) -> Option<()> {
        let plain = inner.replace("\\|", "|");
        let pad = usize::from(plain != s);
        if n > MAX_TICKS || plain.get(pad..plain.len().checked_sub(pad)?)? != s {
            return None;
        }
        let (id, before) = (self.id(), self.mark);
        let code = Mark { code: n as u8, ..before };
        let mut at = r.start + n + pad;
        self.delim(r.start..at, id, true, code);
        let raw = inner.get(pad..)?;
        let mut left = raw;
        for c in s.chars() {
            let len = if left.starts_with("\\|") { 2 } else { c.len_utf8() };
            self.push(c, code, at..at + len);
            at += len;
            left = left.get(len..)?;
        }
        self.delim(at..r.end, id, false, before);
        self.pos = Some(r.end);
        Some(())
    }

    /// 읽은 것이 원문 `r`을 남김없이 설명하면 준다.
    pub(crate) fn finish(self, src: &str, r: &Range<usize>) -> Option<Read> {
        let whole = !self.dead && self.stack.is_empty() && !self.soft && self.pos == Some(r.end) && !self.read.toks.is_empty();
        (whole && self.read.spots(0)[0].pos == r.start && !self.read.suspicious(src, &self.bare)).then_some(self.read)
    }
}

impl Read {
    /// 막지 않은 글자가 꺼 둔 확장(각주·위키 링크·수식·위 첨자·속성)이나 짝을 잃은 표시 기호처럼 보이는가.
    fn suspicious(&self, src: &str, bare: &[Range<usize>]) -> bool {
        let chars: Vec<(char, bool)> = self
            .rich
            .chars()
            .zip(&self.toks)
            .map(|((c, m), t)| (c, m.code == 0 && !bare.iter().any(|b| b.contains(&t.start)) && src.get(t.clone()).is_some_and(|s| s.len() == c.len_utf8() && s.starts_with(c))))
            .collect();
        let raw = |i: usize| chars.get(i).filter(|x| x.1).map(|x| x.0);
        let word = |i: Option<usize>| i.and_then(|i| chars.get(i)).is_some_and(|x| x.0.is_alphanumeric());
        let mut seen = [0; 2];
        for i in 0..chars.len() {
            let pair = (raw(i), raw(i + 1));
            match pair {
                (Some('['), Some('^' | '[')) | (Some(']'), Some('[')) | (Some('{'), Some('#')) => return true,
                (Some('*' | '`'), _) => return true,
                // `3~5명`·`파일_이름`처럼 낱말 사이에 낀 것은 표시 기호가 될 수 없다.
                (Some('_' | '~'), _) if !(word(i.checked_sub(1)) && word(Some(i + 1))) => return true,
                (Some('$'), _) => seen[0] += 1,
                (Some('^'), _) => seen[1] += 1,
                _ => {}
            }
        }
        seen.iter().any(|n| *n > 1)
    }
}

// ───────────────────────── 쓰기 ─────────────────────────

/// 줄 안 내용을 놓을 자리.
#[derive(Clone, Copy)]
pub(crate) struct Place<'a> {
    /// 이 조각만 다시 파싱할 때 앞에 붙일 줄머리: 제목(ATX) `# `, 목록 항목 `- `, 그 밖은 빈 글.
    pub head: &'a str,
    /// 줄 안 줄바꿈의 줄 끝과 다음 줄의 들여쓰기.
    pub eol: &'a str,
    pub indent: &'a str,
    /// 줄 나눔을 적는 꼴: 줄 끝의 빈칸 둘(`SPACES`), 역빗금(`SLASH`), `<br>` 뒤에서 줄을 바꾼 것(`BR_LINE`), 바꾸지 않은 것(`BR`).
    pub brk: &'a str,
    /// 문서의 링크 표.
    pub links: &'a [String],
}

pub(crate) const SPACES: &str = "  ";
pub(crate) const SLASH: &str = "\\";
pub(crate) const ATX: &str = "# ";
pub(crate) const ITEM: &str = "- ";
/// 표의 칸.
pub(crate) const CELL: &str = "| ";

impl Place<'_> {
    /// 줄 안 줄바꿈을 둘 수 있는 자리인가(한 줄 제목과 표 칸에는 없다).
    fn breaks(&self) -> bool {
        self.head != ATX && self.head != CELL
    }
}

/// 글자 그대로 쓰면 줄 안 문법이 될 수 있는 글자.
const SPECIAL: &[char] = &['\\', '`', '*', '_', '[', ']', '<', '>', '&', '|', '~', '#', '$', '^'];

/// 표시 기호 옆 글자를 문자 참조로 쓰는 정도.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Guard {
    /// 기호 안쪽 끝의 빈칸만.
    Space,
    /// 기호가 그 자리에서 여닫히지 못하는 글자만.
    Rule,
    /// 기호에 닿은 글자 모두.
    All,
}

enum Seg<'a> {
    Open(&'static str),
    Close(&'static str),
    Link,
    Unlink(&'a str),
    Code(String),
    /// 글자의 차례와, 문자 참조로 쓸지.
    Ch(usize, bool),
}

/// 새로 쓸 글 한 벌. `chars`는 조각 전체의 글자이고 그 가운데 일부만 쓸 수 있다.
struct Gen<'a> {
    chars: &'a [(char, Mark)],
    at: &'a Place<'a>,
    /// 줄바꿈으로 쓸 글자(빈칸).
    nl: Vec<bool>,
    /// 원문의 줄도 바꿀 줄 나눔(`Place::brk`의 꼴). 나머지 줄 나눔은 `<br>`이다.
    hard: Vec<bool>,
    /// 줄 앞이나 뒤 끝에 있어 문자 참조로 쓸 빈칸.
    edge: Vec<bool>,
}

fn delim_of(flag: u8, hint: Mark, style: usize) -> &'static str {
    let bold = [hint.bold, 1, 1, 2][style];
    let italic = [hint.italic, 1, 2, 1][style];
    match flag {
        BOLD if bold == 2 => "__",
        BOLD => "**",
        ITALIC if italic == 2 => "_",
        ITALIC => "*",
        _ if style == 0 && hint.strike == 2 => "~",
        _ => "~~",
    }
}
const STYLES: Range<usize> = 0..4;

fn code_span(text: &str, hint: usize) -> String {
    let runs: Vec<usize> = text.split(|c| c != '`').map(str::len).collect();
    let mut n = hint.max(1);
    while runs.contains(&n) {
        n += 1;
    }
    let blank = text.chars().all(|c| c == ' ');
    let pad = text.starts_with('`') || text.ends_with('`') || (!blank && text.starts_with(' ') && text.ends_with(' '));
    let (tick, pad) = ("`".repeat(n), if pad { " " } else { "" });
    format!("{tick}{pad}{text}{pad}{tick}")
}

impl<'a> Gen<'a> {
    /// `lines`가 거짓이면 줄 나눔을 모두 `<br>`로 쓴다.
    fn new(chars: &'a [(char, Mark)], at: &'a Place<'a>, lines: bool) -> Gen<'a> {
        let n = chars.len();
        let (mut nl, mut hard) = (vec![false; n], vec![false; n]);
        for i in 1..n.saturating_sub(1) {
            let (c, m) = chars[i];
            // 링크 글의 맨 앞과 맨 끝에서는 줄을 나누지 않는다.
            let inside = m.link == 0 || (chars[i - 1].1.link == m.link && chars[i + 1].1.link == m.link);
            let near = nl[i - 1] || chars[i - 1].0 == '\n';
            nl[i] = at.breaks() && m.soft && c == ' ' && m.code == 0 && !near && inside;
            hard[i] = lines && at.breaks() && at.brk != BR && c == '\n' && !near && inside;
        }
        let mut edge = vec![false; n];
        let ws = |i: usize| is_ws(chars[i].0) && chars[i].1.code == 0 && !nl[i];
        let cut = |i: usize| nl[i] || hard[i];
        let mut on = true;
        for (i, e) in edge.iter_mut().enumerate() {
            on = cut(i) || (on && ws(i));
            *e = on && !cut(i);
        }
        on = true;
        for i in (0..n).rev() {
            on = cut(i) || (on && ws(i));
            edge[i] |= on && !cut(i);
        }
        Gen { chars, at, nl, hard, edge }
    }

    /// 글자 `r`을 덩이로 나눠 기호를 여닫는다. `within`은 바깥에서 이미 켠 모양.
    fn nest(&self, r: Range<usize>, within: u8, in_link: bool, style: usize, out: &mut Vec<Seg<'a>>) -> Option<()> {
        let flags = |i: usize| self.chars[i].1.flags() & !within;
        let run = |i: usize, f: &dyn Fn(usize) -> bool| (i..r.end).find(|k| !f(*k)).unwrap_or(r.end);
        let mut open: Vec<(u8, &'static str)> = Vec::new();
        let mut i = r.start;
        while i < r.end {
            let m = self.chars[i].1;
            let link = !in_link && m.link != 0;
            let (end, need) = if link {
                let end = run(i, &|k| self.chars[k].1.link == m.link);
                (end, (i..end).fold(within ^ 7, |a, k| a & flags(k)))
            } else if m.code > 0 {
                let alike = |k: usize| self.chars[k].1.code > 0 && flags(k) == flags(i) && (in_link || self.chars[k].1.link == 0);
                (run(i, &alike), flags(i))
            } else {
                (i + 1, flags(i))
            };
            while open.iter().any(|(f, _)| need & f == 0) {
                out.push(Seg::Close(open.pop()?.1));
            }
            // 오래 이어지는 모양을 바깥에 둔다.
            let mut add: Vec<u8> = FLAGS.into_iter().filter(|f| need & f != 0 && !open.iter().any(|o| o.0 == *f)).collect();
            add.sort_by_key(|f| std::cmp::Reverse(run(i, &|k| flags(k) & f != 0)));
            for f in add {
                let d = delim_of(f, m, style);
                open.push((f, d));
                out.push(Seg::Open(d));
            }
            if link {
                out.push(Seg::Link);
                self.nest(i..end, within | need, true, style, out)?;
                out.push(Seg::Unlink(self.at.links.get(usize::from(m.link) - 1)?));
            } else if m.code > 0 {
                let text: String = self.chars[i..end].iter().map(|x| x.0).collect();
                let code = code_span(&text, usize::from(m.code));
                out.push(Seg::Code(if self.at.head == CELL { code.replace('|', "\\|") } else { code }));
            } else {
                out.push(Seg::Ch(i, self.edge[i]));
            }
            i = end;
        }
        while let Some((_, d)) = open.pop() {
            out.push(Seg::Close(d));
        }
        Some(())
    }

    /// 표시 기호 무리의 양옆 글자를 보고, 필요하면 그 글자를 문자 참조로 바꾼다.
    fn guard(&self, segs: &mut [Seg], r: &Range<usize>, how: Guard) {
        #[derive(Clone, Copy, PartialEq)]
        enum Near {
            Edge,
            Space,
            Punct,
            Word,
        }
        let of_char = |k: usize| match self.chars[k].0 {
            '\n' if !self.hard[k] => Near::Punct, // `<br>`로 적힌다.
            c if c.is_whitespace() => Near::Space,
            c if c.is_alphanumeric() => Near::Word,
            _ => Near::Punct,
        };
        let near = |segs: &[Seg], i: Option<usize>, out: Option<usize>| match i.and_then(|i| segs.get(i)) {
            Some(Seg::Ch(_, true)) => Near::Punct,
            Some(Seg::Ch(k, false)) => of_char(*k),
            Some(_) => Near::Punct,
            None => out.filter(|k| *k < self.chars.len()).map_or(Near::Edge, of_char),
        };
        let is_delim = |s: &Seg| matches!(s, Seg::Open(_) | Seg::Close(_));
        let mut i = 0;
        while i < segs.len() {
            if !is_delim(&segs[i]) {
                i += 1;
                continue;
            }
            let end = segs[i..].iter().position(|s| !is_delim(s)).map_or(segs.len(), |n| i + n);
            let opens = segs[i..end].iter().any(|s| matches!(s, Seg::Open(_)));
            let closes = segs[i..end].iter().any(|s| matches!(s, Seg::Close(_)));
            // 낱말 안에서 여닫지 못하는 기호.
            let tight = |s: &Seg, open: bool| matches!(s, Seg::Open(d) if open && matches!(*d, "_" | "__" | "~")) || matches!(s, Seg::Close(d) if !open && matches!(*d, "_" | "__" | "~"));
            let (tight_open, tight_close) = (segs[i..end].iter().any(|s| tight(s, true)), segs[i..end].iter().any(|s| tight(s, false)));
            for _ in 0..4 {
                let left = near(segs, i.checked_sub(1), r.start.checked_sub(1));
                let right = near(segs, Some(end), Some(r.end));
                let all = how == Guard::All;
                let rule = how != Guard::Space;
                let fix_left = all
                    || (closes && left == Near::Space)
                    || (rule && left == Near::Word && ((opens && right == Near::Punct) || tight_open));
                let fix_right = all
                    || (opens && right == Near::Space)
                    || (rule && right == Near::Word && ((closes && left == Near::Punct) || tight_close));
                let mut changed = false;
                for (fix, k) in [(fix_left, i.checked_sub(1)), (fix_right, Some(end))] {
                    if let Some(Seg::Ch(_, coded @ false)) = k.filter(|_| fix).and_then(|k| segs.get_mut(k)) {
                        *coded = true;
                        changed = true;
                    }
                }
                if !changed {
                    break;
                }
            }
            i = end;
        }
    }

    fn render(&self, segs: &[Seg], from: usize) -> String {
        let mut out = String::new();
        let mut line_start = from == 0 || self.nl[from - 1] || self.hard[from - 1];
        // 줄 앞 자리의 번호 뒤 글자(1~9자리 수 뒤 `.`·`)`).
        let mut mark_at = None;
        for (k, s) in segs.iter().enumerate() {
            let first = std::mem::take(&mut line_start);
            let (i, coded) = match s {
                Seg::Open(d) | Seg::Close(d) | Seg::Unlink(d) => {
                    out.push_str(d);
                    continue;
                }
                Seg::Link => {
                    out.push('[');
                    continue;
                }
                Seg::Code(c) => {
                    out.push_str(c);
                    continue;
                }
                Seg::Ch(i, coded) => (*i, *coded),
            };
            let c = self.chars[i].0;
            if c == '\n' && !self.hard[i] {
                out.push_str(BR);
                continue;
            }
            if coded {
                out.push_str(&format!("&#{};", c as u32));
                continue;
            }
            if self.nl[i] || self.hard[i] {
                out.push_str(if self.hard[i] { self.at.brk.trim_end_matches('\n') } else { "" });
                out.push_str(self.at.eol);
                out.push_str(self.at.indent);
                line_start = true;
                continue;
            }
            if first && self.at.breaks() {
                let digits = self.chars[i..].iter().take_while(|x| x.0.is_ascii_digit()).count();
                match c {
                    '-' | '+' | '=' => mark_at = Some(i),
                    // 이어지는 줄의 `:--`는 앞줄을 표 머리로 만든다.
                    ':' if i > 0 => mark_at = Some(i),
                    _ if (1..=9).contains(&digits) && matches!(self.chars.get(i + digits), Some(('.' | ')', _))) => mark_at = Some(i + digits),
                    _ => {}
                }
            }
            let image = c == '!' && matches!(segs.get(k + 1), Some(Seg::Link));
            if SPECIAL.contains(&c) || mark_at == Some(i) || image {
                out.push('\\');
            }
            out.push(c);
        }
        out
    }

    /// 글자 `r`을 새로 쓴다. `inside`면 표시 기호 없이 글자만(이미 그 모양 안에 있다).
    fn text(&self, r: Range<usize>, inside: bool, style: usize, how: Guard) -> Option<String> {
        let mut segs = Vec::with_capacity(r.len() + 8);
        self.nest(r.clone(), if inside { 7 } else { 0 }, inside, style, &mut segs)?;
        self.guard(&mut segs, &r, how);
        Some(self.render(&segs, r.start))
    }
}

/// 보통 글을 막아 쓴다. `heading`이면 `# ` 뒤에 올 글이라 줄 앞 자리의 `-`·`1.` 따위를 막지 않는다.
pub(crate) fn escape_in(text: &str, heading: bool) -> String {
    let chars: Vec<(char, Mark)> = text.chars().map(|c| (c, Mark::default())).collect();
    let at = Place { head: if heading { ATX } else { "" }, eol: "\n", indent: "", brk: SPACES, links: &[] };
    Gen::new(&chars, &at, true).text(0..chars.len(), false, 0, Guard::Space).unwrap_or_default()
}

/// 이 원문을 그 자리에서 다시 파싱하면 `want`와 같은가.
fn reads_as(src: &str, want: &Rich, at: &Place) -> bool {
    map::read_alone(at.head, src).is_some_and(|r| same(&r.rich, &r.links, want, at.links))
}

/// 할 일의 확인 상자: 화면의 글자와 원문(하지 않은 것, 한 것).
pub(crate) const CHECKS: [(char, &str); 2] = [('☐', "[ ]"), ('☑', "[x]")];

/// 항목의 글이 확인 상자로 시작하면 그 원문과 상자 뒤의 글.
fn split_check(text: &Rich) -> Option<(&'static str, Rich)> {
    let mut chars = text.chars();
    let (c, space) = (chars.next()?, chars.next()?);
    let mark = CHECKS.iter().find(|k| k.0 == c.0)?.1;
    let rest: Rich = chars.collect();
    let plain = c.1 == Mark::default() && space == (' ', Mark::default());
    (plain && !rest.is_empty()).then_some((mark, rest))
}

/// 목록 항목의 글 `new`가 확인 상자로 시작하면 상자를 `[ ]`로 적고 나머지는 여느 글처럼 적는다. 받은 글이 글자 그대로의 `☐`였으면 그 글자를 둔다.
fn write_check(new: &Rich, old: Option<(&Rich, &str)>, at: &Place) -> Option<String> {
    let (mark, rest) = split_check(new)?;
    let was = old.and_then(|(o, src)| split_check(o).map(|(m, r)| (m, r, src)));
    if was.as_ref().is_some_and(|(.., src)| !src.starts_with('[')) {
        return None;
    }
    // 상태가 그대로면 받은 꼴(`[X]`)을 지킨다.
    let kept = was.as_ref().filter(|(m, ..)| *m == mark).and_then(|(.., src)| src.get(..3)).unwrap_or(mark);
    let tail = was.as_ref().and_then(|(_, r, src)| Some((r, src.get(4..)?)));
    let out = format!("{kept} {}", write(&rest, tail, at)?);
    reads_as(&out, new, at).then_some(out)
}

/// 줄 안 내용 `new`를 적은 원문. `old`는 이 조각의 원래 내용과 원문 바이트(새 조각이면 없음). 적을 수 없으면 `None`.
pub(crate) fn write(new: &Rich, old: Option<(&Rich, &str)>, at: &Place) -> Option<String> {
    if at.head == ITEM {
        if let Some(out) = write_check(new, old, at) {
            return Some(out);
        }
    }
    if at.head != CELL && new.is_plain() && !new.has_breaks() && old.is_none_or(|(o, src)| o.is_plain() && o.text == src && !src.contains(SPECIAL)) {
        return Some(escape_in(&new.text, at.head == ATX));
    }
    let chars: Vec<(char, Mark)> = new.chars().collect();
    // 굳은 줄바꿈으로 안 되면 모두 `<br>`로 해 본다.
    for lines in [true, false].into_iter().take(1 + usize::from(at.breaks() && new.has_breaks())) {
        let gen = Gen::new(&chars, at, lines);
        if let Some(out) = old.and_then(|(o, src)| patch(&gen, new, o, src)) {
            return Some(out);
        }
        for how in [Guard::Space, Guard::Rule, Guard::All] {
            for style in STYLES {
                let out = gen.text(0..chars.len(), false, style, how)?;
                if reads_as(&out, new, at) {
                    return Some(out);
                }
            }
        }
    }
    None
}

/// 바뀐 곳 하나: 옛 글자의 범위와 새 글자의 범위.
type Change = (Range<usize>, Range<usize>);

/// 한 줄 안에서 글자의 차이를 이만큼까지 찾는다. 더 다르면 그 줄의 바뀐 곳은 하나로 본다.
const MAX_CHANGE: usize = 400;

/// 바뀐 곳들을 차례로. 사이에는 같은 글자가 하나는 있다. 줄부터 맞추고, 달라진 줄 안에서 글자를 맞춘다. 줄바꿈이던 빈칸은 친 빈칸과 맞추지 않는다:
/// 맞추면 친 빈칸이 줄바꿈의 자리를 차지하고 원래 줄바꿈이 새로 적힌다.
fn changes(was: &[(char, Mark)], now: &[(char, Mark)]) -> Vec<Change> {
    let same = |a: &(char, Mark), b: &(char, Mark)| a.0 == b.0 && a.1.kept() == b.1.kept();
    // 앞뒤의 같은 글자를 뗀다.
    let trim = |(a, b): Change| {
        let (x, y) = (&was[a.clone()], &now[b.clone()]);
        let head = x.iter().zip(y).take_while(|(p, q)| same(p, q)).count();
        let room = x.len().min(y.len()) - head;
        let tail = x.iter().rev().zip(y.iter().rev()).take(room).take_while(|(p, q)| same(p, q)).count();
        (a.start + head..a.end - tail, b.start + head..b.end - tail)
    };
    let (a, b) = trim((0..was.len(), 0..now.len()));
    if a.is_empty() || b.is_empty() {
        return if a.is_empty() && b.is_empty() { Vec::new() } else { vec![(a, b)] };
    }
    // 토막(줄이나 글자)마다 번호를 매겨 견준다. 같은 토막은 같은 번호다.
    let parts = |(a, b): Change, cut: &dyn Fn(&(char, Mark)) -> bool, max: usize| -> Option<Vec<Change>> {
        let split = |all: &[(char, Mark)], r: &Range<usize>| -> Vec<Range<usize>> {
            let mut end = r.start;
            let next = |part: &[(char, Mark)]| {
                let from = end;
                end += part.len();
                from..end
            };
            all[r.clone()].split_inclusive(|x| cut(x)).map(next).collect()
        };
        let (x, y) = (split(was, &a), split(now, &b));
        let mut ids: HashMap<Vec<(char, Mark)>, u32> = HashMap::new();
        let mut id = |part: &[(char, Mark)]| {
            let n = ids.len() as u32;
            *ids.entry(part.iter().map(|(c, m)| (*c, m.kept())).collect()).or_insert(n)
        };
        let p: Vec<u32> = x.iter().map(|r| id(&was[r.clone()])).collect();
        let q: Vec<u32> = y.iter().map(|r| id(&now[r.clone()])).collect();
        let edge = |parts: &[Range<usize>], i: usize, end: usize| parts.get(i).map_or(end, |r| r.start);
        let whole = |(p, q): Change| (edge(&x, p.start, a.end)..edge(&x, p.end, a.end), edge(&y, q.start, b.end)..edge(&y, q.end, b.end));
        Some(hunks(&p, &q, max)?.into_iter().map(whole).collect())
    };
    let line_end = |x: &(char, Mark)| x.0 == '\n' || x.1.soft;
    let lines = parts((a.clone(), b.clone()), &line_end, MAX_CHANGE).unwrap_or_else(|| vec![(a, b)]);
    let inner = |line: Change| {
        let (a, b) = trim(line);
        let fine = if a.is_empty() || b.is_empty() { None } else { parts((a.clone(), b.clone()), &|_| true, MAX_CHANGE) };
        fine.unwrap_or_else(|| vec![(a, b)])
    };
    lines.into_iter().flat_map(inner).filter_map(|c| settle(was, now, c)).collect()
}

/// 바뀐 곳에서 화면에 같은 앞뒤를 뗀다: 줄바꿈을 지우고 그 자리에 친 빈칸은 원문의 줄바꿈 그대로 둔다. 남는 것이 없으면 `None`.
fn settle(was: &[(char, Mark)], now: &[(char, Mark)], (mut a, mut b): Change) -> Option<Change> {
    let same = |i: usize, j: usize| was[i].0 == now[j].0 && was[i].1.look() == now[j].1.look();
    while !a.is_empty() && !b.is_empty() && same(a.start, b.start) {
        (a.start, b.start) = (a.start + 1, b.start + 1);
    }
    while !a.is_empty() && !b.is_empty() && same(a.end - 1, b.end - 1) {
        (a.end, b.end) = (a.end - 1, b.end - 1);
    }
    (!(a.is_empty() && b.is_empty())).then_some((a, b))
}

/// 이보다 큰 자리(옛 글자 수 × 새 글자 수)에서는 `sparing`을 찾지 않는다.
const MAX_SPARING: usize = 1 << 20;

/// 바뀐 곳들 `found`가 새로 쓰면 표기가 달라질 글자(`odd`)를 품었으면, 그런 글자를 더 많이 남기는 다른 맞춤. 똑같은 줄이 여럿이거나 같은 글자가 많으면 바뀐
/// 곳을 여러 가지로 볼 수 있고, `changes`는 바뀐 글자의 수만 본다.
fn sparing(was: &[(char, Mark)], now: &[(char, Mark)], found: &[Change], odd: impl Fn(usize) -> bool) -> Option<Vec<Change>> {
    let lost = |found: &[Change]| found.iter().flat_map(|c| c.0.clone()).filter(|i| odd(*i)).count();
    let (first, last) = (found.first()?, found.last()?);
    let (x, y) = (first.0.start, first.1.start);
    let (a, b) = (&was[x..last.0.end], &now[y..last.1.end]);
    if found.len() < 2 || lost(found) == 0 || a.len().saturating_mul(b.len()) > MAX_SPARING {
        return None;
    }
    let same = |i: usize, j: usize| a[i].0 == b[j].0 && a[i].1.kept() == b[j].1.kept();
    // `best[i][j]`는 `a[i..]`와 `b[j..]`에서 남길 수 있는 가장 큰 무게다.
    let wide = b.len() + 1;
    let mut best = vec![0u32; (a.len() + 1) * wide];
    let weights: Vec<u32> = (0..a.len()).map(|i| if odd(x + i) { 1024 } else { 1 }).collect();
    let kept = |best: &[u32], i: usize, j: usize| if same(i, j) { weights[i] + best[(i + 1) * wide + j + 1] } else { 0 };
    for i in (0..a.len()).rev() {
        for j in (0..b.len()).rev() {
            best[i * wide + j] = kept(&best, i, j).max(best[(i + 1) * wide + j]).max(best[i * wide + j + 1]);
        }
    }
    let mut out: Vec<Change> = Vec::new();
    let (mut i, mut j, mut open) = (0, 0, false);
    while i < a.len() || j < b.len() {
        let (inside, top) = (i < a.len() && j < b.len(), best[i * wide + j]);
        if inside && same(i, j) && kept(&best, i, j) == top {
            (i, j, open) = (i + 1, j + 1, false);
            continue;
        }
        if !std::mem::replace(&mut open, true) {
            out.push((x + i..x + i, y + j..y + j));
        }
        if j == b.len() || (i < a.len() && best[(i + 1) * wide + j] == top) {
            i += 1;
        } else {
            j += 1;
        }
        if let Some(c) = out.last_mut() {
            (c.0.end, c.1.end) = (x + i, y + j);
        }
    }
    let out: Vec<Change> = out.into_iter().filter_map(|c| settle(was, now, c)).collect();
    (lost(&out) < lost(found)).then_some(out)
}

/// 원문 `src`에서 바뀐 곳만 고친 것(머리 주석의 1·2). 안 되면 `None`.
fn patch(gen: &Gen, new: &Rich, old: &Rich, src: &str) -> Option<String> {
    let at = gen.at;
    let read = map::read_alone(at.head, src).filter(|r| same(&r.rich, &r.links, old, at.links))?;
    let was: Vec<(char, Mark)> = old.chars().collect();
    let found = changes(&was, gen.chars);
    let (Some(first), Some(last)) = (found.first(), found.last()) else { return Some(src.to_owned()) };
    let one = [(first.0.start..last.0.end, first.1.start..last.1.end)];
    let odd = |i: usize| {
        let (c, m) = was[i];
        let raw = read.toks.get(i).and_then(|t| src.get(t.clone()));
        m.link > 0 || c.is_ascii_punctuation() || raw != Some(c.encode_utf8(&mut [0; 4]))
    };
    let patched = sparing(&was, gen.chars, &found, odd).and_then(|found| patch_at(gen, new, &read, &was, src, &found));
    patched.or_else(|| patch_at(gen, new, &read, &was, src, &found)).or_else(|| if found.len() > 1 { patch_at(gen, new, &read, &was, src, &one) } else { None })
}

/// 원문에서 새로 쓸 자리 하나.
struct Cut {
    was: Range<usize>,
    now: Range<usize>,
    src: Range<usize>,
    /// 표시 기호는 그대로 두고 끼울 글. 없으면 표시 기호까지 새로 쓴다(그 자리는 표시 기호 밖에서 시작하고 끝난다).
    text: Option<String>,
}

/// 바뀐 곳을 앞뒤로 한 글자 더 새로 쓰는가. `over`면 줄 나눔도 넘는다.
#[derive(Clone, Copy, Default)]
struct Wide {
    before: bool,
    after: bool,
    over: bool,
}

/// `found`의 곳들만 고친 것. 넓히다가 맞닿은 곳은 하나로 본다.
fn patch_at(gen: &Gen, new: &Rich, read: &Read, was: &[(char, Mark)], src: &str, found: &[Change]) -> Option<String> {
    let (at, now) = (gen.at, gen.chars);
    // 조각 안 링크 번호를 문서의 번호로.
    let number = |n: u16| read.rich.marks().zip(was).find(|(r, _)| r.link == n).map_or(0, |(_, w)| w.1.link);
    let look = |m: Mark| Mark { link: number(m.link), ..m.look() };
    // 표시 기호는 그대로 두고 글자만 끼울 자리와 그 글.
    let inside = |(a, b): &Change| -> Option<Cut> {
        let mid = &now[b.clone()];
        let mark = mid.first().map(|x| x.1.look());
        if !mid.iter().all(|x| Some(x.1.look()) == mark && !x.1.soft) {
            return None;
        }
        // 고칠 곳의 앞뒤 자리 가운데 같은 기호 안에 있고 새 글의 모양과 맞는 것. 가장 바깥 것을 고르면 지울 때 빈 기호가 남지 않는다.
        let (starts, ends) = (read.spots(a.start), read.spots(a.end));
        let pairs = starts.iter().flat_map(|a| ends.iter().map(move |b| (a, b)));
        let fit = pairs.filter(|(a, b)| a.stack == b.stack && a.pos <= b.pos && mark.is_none_or(|m| m == look(a.mark)));
        let (from, to) = fit.min_by_key(|(a, _)| a.stack.len())?;
        let bars = |s: String| if at.head == CELL { s.replace('|', "\\|") } else { s };
        let text = if from.mark.code > 0 { bars(mid.iter().map(|x| x.0).collect()) } else { gen.text(b.clone(), true, 0, Guard::Space)? };
        Some(Cut { was: a.clone(), now: b.clone(), src: from.pos..to.pos, text: Some(text) })
    };
    let spot = |i: usize| read.spots(i).into_iter().find(|s| s.stack.is_empty()).map(|s| (i, s.pos));
    // 표시 기호 밖까지 넓힌 자리. `wide`는 앞과 뒤로 한 글자씩 더 넓히는가다.
    let outside = |(a, b): &Change, wide: Wide| -> Option<Cut> {
        let line_end = |i: usize| was.get(i).is_some_and(|x| x.0 == '\n' || x.1.soft);
        let before = wide.before && a.start > 0 && (wide.over || !line_end(a.start - 1));
        let after = wide.after && a.end < was.len() && (wide.over || !line_end(a.end));
        let (x, from) = (0..=a.start - usize::from(before)).rev().find_map(spot)?;
        let (y, to) = (a.end + usize::from(after)..=was.len()).find_map(spot)?;
        Some(Cut { was: x..y, now: b.start.saturating_sub(a.start - x)..b.end + (y - a.end), src: from..to, text: None })
    };
    let cuts = |of: &dyn Fn(&Change) -> Option<Cut>| -> Option<Vec<Cut>> {
        let mut out: Vec<Cut> = Vec::new();
        for (a, b) in found {
            let cut = of(&(a.clone(), b.clone()))?;
            match out.last_mut().filter(|l| l.was.end >= cut.was.start) {
                Some(l) => {
                    if l.was.end < cut.was.end {
                        (l.was.end, l.src.end) = (cut.was.end, cut.src.end);
                    }
                    (l.now.end, l.text) = (b.end + (l.was.end - a.end), None);
                }
                None => out.push(cut),
            }
        }
        Some(out)
    };
    let put = |cuts: &[Cut], style: usize, how: Guard| -> Option<String> {
        let (mut out, mut from) = (String::with_capacity(src.len() + 16), 0);
        for c in cuts {
            out.push_str(src.get(from..c.src.start)?);
            match &c.text {
                Some(text) => out.push_str(text),
                None => out.push_str(&gen.text(c.now.clone(), false, style, how)?),
            }
            from = c.src.end;
        }
        out.push_str(src.get(from..)?);
        reads_as(&out, new, at).then_some(out)
    };
    let near = cuts(&|c| inside(c).or_else(|| outside(c, Wide::default())))?;
    if near.iter().any(|c| c.text.is_some()) {
        if let Some(out) = put(&near, 0, Guard::Space) {
            return Some(out);
        }
    }
    // 줄 끝은 표시 기호의 뜻을 바꾸지 않는다. 그 너머까지 새로 쓰면 손대지 않은 줄의 표기가 달라지므로 다른 길이 없을 때만 넘는다.
    let mut tried: Vec<Vec<Range<usize>>> = Vec::new();
    for (before, after, over) in [(false, false, false), (false, true, false), (true, false, false), (true, true, false), (true, true, true)] {
        let wide = cuts(&|c| outside(c, Wide { before, after, over }))?;
        let spans = wide.iter().map(|c| c.src.clone()).collect();
        if tried.contains(&spans) {
            continue;
        }
        tried.push(spans);
        for (style, how) in [(0, Guard::Space), (1, Guard::Space), (0, Guard::Rule)] {
            if let Some(out) = put(&wide, style, how) {
                return Some(out);
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    const B: Mark = Mark { bold: 1, italic: 0, strike: 0, code: 0, link: 0, soft: false };
    const I: Mark = Mark { italic: 1, ..NONE };
    const S: Mark = Mark { strike: 1, ..NONE };
    const C: Mark = Mark { code: 1, ..NONE };
    const NONE: Mark = Mark { bold: 0, italic: 0, strike: 0, code: 0, link: 0, soft: false };
    const L: Mark = Mark { link: 1, ..NONE };

    fn rich(parts: &[(&str, Mark)]) -> Rich {
        parts.iter().flat_map(|(t, m)| t.chars().map(|c| (c, *m))).collect()
    }

    fn at<'a>(head: &'a str, links: &'a [String]) -> Place<'a> {
        Place { head, eol: "\n", indent: "", brk: SPACES, links }
    }

    #[track_caller]
    fn read(src: &str) -> Read {
        map::read_alone("", src).unwrap_or_else(|| panic!("읽지 못함: {src:?}"))
    }

    /// 새로 쓴 것. 다시 읽은 것이 같은지도 본다.
    #[track_caller]
    fn fresh(parts: &[(&str, Mark)], links: &[&str]) -> String {
        let links: Vec<String> = links.iter().map(|l| l.to_string()).collect();
        let r = rich(parts);
        let out = write(&r, None, &at("", &links)).unwrap_or_else(|| panic!("적지 못함: {r:?}"));
        assert!(reads_as(&out, &r, &at("", &links)), "{out:?}");
        out
    }

    /// 원문을 읽어 `f`로 고친 뒤 쓴 것.
    #[track_caller]
    fn edited(src: &str, f: impl FnOnce(&mut Rich)) -> String {
        let old = read(src);
        let mut new = old.rich.clone();
        f(&mut new);
        write(&new, Some((&old.rich, src)), &at("", &old.links)).unwrap_or_else(|| panic!("적지 못함: {src:?} → {new:?}"))
    }

    fn put(at: u32, t: &str) -> impl FnOnce(&mut Rich) + '_ {
        move |r| {
            let m = r.typed_mark(at);
            r.splice(at, at, &rich(&[(t, m)]));
        }
    }

    fn cut(a: u32, b: u32) -> impl FnOnce(&mut Rich) {
        move |r| r.splice(a, b, &Rich::default())
    }

    #[test]
    fn reads_runs_and_the_shape_of_marks() {
        let r = read("가 **나** __다__ *라* _마_ ~~바~~ `사` ``아`자`` [차](주소 \"제목\") 카");
        let want = rich(&[
            ("가 ", NONE), ("나", B), (" ", NONE), ("다", Mark { bold: 2, ..NONE }), (" ", NONE), ("라", I), (" ", NONE),
            ("마", Mark { italic: 2, ..NONE }), (" ", NONE), ("바", S), (" ", NONE), ("사", C), (" ", NONE),
            ("아`자", Mark { code: 2, ..NONE }), (" ", NONE), ("차", L), (" 카", NONE),
        ]);
        assert_eq!(r.rich, want);
        assert_eq!(r.links, ["](주소 \"제목\")"]);
        assert_eq!(read("***가*나**").rich, rich(&[("가", Mark { italic: 1, ..B }), ("나", B)]));
        assert_eq!(read("~가~").rich, rich(&[("가", Mark { strike: 2, ..NONE })]));
        // 막은 글자, 문자 참조, 줄 안 줄바꿈.
        assert_eq!(read("\\*가\\* &amp; &#32;").rich, Rich::from("*가* &  "));
        assert_eq!(read("가  \t나").rich, Rich::from("가  \t나"));
        assert_eq!(read("**가\n나**").rich, rich(&[("가", B), (" ", Mark { soft: true, ..B }), ("나", B)]));
        assert_eq!(read("가 \r\n   나").rich, rich(&[("가", NONE), (" ", Mark { soft: true, ..NONE }), ("나", NONE)]));
        assert_eq!(read("3~5명, 파일_이름, 50% & [참고]").rich, Rich::from("3~5명, 파일_이름, 50% & [참고]"));
    }

    #[test]
    fn unknown_or_unpaired_marks_are_not_read() {
        for src in [
            "![그림](a.png)", "가 <b>나</b>", "가&#10;나", "[^1] 각주", "[[위키]]", "[글][이름]",
            "$a$ 수식", "2^3^", "**가 *나** 다*", "**가", "`가", "~~가", "_가", "`가\n나`", "[](주소)", "[가](주소\n\"제목\")", "제목 {#id}",
            "````````가````````", "가 * 나",
        ] {
            assert!(map::read_alone("", src).is_none(), "{src:?}");
        }
        assert_eq!(map::read_alone(ITEM, "[ ] 할 **일**").unwrap().rich, rich(&[("☐ 할 ", NONE), ("일", B)]));
        assert_eq!(map::read_alone(ITEM, "[X] 한 일").unwrap().rich, Rich::from("☑ 한 일"));
    }

    #[test]
    fn typing_keeps_marks_and_the_rest_of_the_bytes() {
        assert_eq!(edited("가 __나다__ &amp; \\*라", put(3, "새")), "가 __나새다__ &amp; \\*라");
        assert_eq!(edited("**가**나", put(1, "새")), "**가새**나");
        assert_eq!(edited("가**나**", put(1, "새")), "가새**나**");
        assert_eq!(edited("_가_", put(1, "*")), "_가\\*_");
        assert_eq!(edited("``가`나``", put(1, "*")), "``가*`나``");
        assert_eq!(edited("`가나`", put(1, "`")), "``가`나``");
        // 코드와 링크의 끝에서 친 글은 밖에, 안에서 친 글은 안에 든다.
        assert_eq!(edited("`가`", put(1, "새")), "`가`새");
        assert_eq!(edited("[가나](주소 '제목')", put(2, "새")), "[가나](주소 '제목')새");
        assert_eq!(edited("[가나](<주 소> '제목')", put(1, "]")), "[가\\]나](<주 소> '제목')");
        // 여러 줄 문단: 고치지 않은 줄바꿈과 들여쓰기는 그대로다.
        assert_eq!(edited("가\n   나 \n다", put(3, "새")), "가\n   나새 \n다");
    }

    #[test]
    fn deleting_leaves_no_empty_marks() {
        assert_eq!(edited("가**나**다", cut(1, 2)), "가다");
        assert_eq!(edited("가[**나**](주소)다", cut(1, 2)), "가다");
        assert_eq!(edited("가 `나` 다", cut(2, 3)), "가  다");
        assert_eq!(edited("**가나**", cut(0, 1)), "**나**");
        assert_eq!(edited("**가** *나*", cut(1, 2)), "**가***나*");
        // 지운 곳의 양옆이 같은 모양이면 하나가 된다.
        assert_eq!(edited("**가** 나 **다**", cut(1, 4)), "**가다**");
        assert_eq!(edited("가\n나", cut(1, 2)), "가나");
    }

    #[test]
    fn marks_next_to_korean_particles() {
        assert_eq!(fresh(&[("인용", B), ("은", NONE)], &[]), "**인용**은");
        assert_eq!(fresh(&[("\"인용\"", B), ("은", NONE)], &[]), "**\"인용\"**&#51008;");
        assert_eq!(fresh(&[("코드", Mark { code: 1, ..B }), ("를", NONE)], &[]), "**`코드`**&#47484;");
        assert_eq!(fresh(&[("이", NONE), ("(가)", I)], &[]), "&#51060;*(가)*");
        assert_eq!(fresh(&[("가", B), ("나", I)], &[]), "**가***나*");
        assert_eq!(edited("_가_", put(1, "나")), "_가나_");
        // 낱말 안에서 닫을 수 없는 `_`는 `*`로 바꾼다.
        assert_eq!(edited("_가나_", |r| r.update(1, 2, |_| NONE)), "*가*나");
        assert_eq!(edited("앞 글 **인용**은 &amp; 뒤", put(6, "\"")), "앞 글 **인용\"**&#51008; &amp; 뒤");
    }

    #[test]
    fn nesting_links_and_code() {
        let link = ["](주소)"];
        assert_eq!(fresh(&[("가", B), ("나", Mark { link: 1, ..B }), ("다", L), ("라", NONE)], &link), "**가**[**나**다](주소)라");
        assert_eq!(fresh(&[("가", B), ("나", Mark { link: 1, ..B }), ("다", B)], &link), "**가[나](주소)다**");
        assert_eq!(fresh(&[("보기!", NONE), ("가", L)], &link), "보기\\![가](주소)");
        assert_eq!(fresh(&[("`", C)], &[]), "`` ` ``");
        assert_eq!(fresh(&[(" a ", C)], &[]), "`  a  `");
        assert_eq!(fresh(&[(" ", C)], &[]), "` `");
        assert_eq!(fresh(&[("*_[&\\", C)], &[]), "`*_[&\\`");
        assert_eq!(fresh(&[("가", I), ("나", Mark { bold: 1, ..I }), ("다", I)], &[]), "*가**나**다*");
        assert_eq!(fresh(&[("가", S), ("나", Mark { bold: 1, ..S })], &[]), "~~가**나**~~");
        // 링크 가운데를 나누면 두 링크, 다시 붙이면 한 링크다.
        let old = read("[가나](주소)");
        let mut a = old.rich.clone();
        let b = a.split_off(1);
        let p = at("", &old.links);
        assert_eq!(write(&a, Some((&old.rich, "[가나](주소)")), &p).unwrap(), "[가](주소)");
        assert_eq!(write(&b, None, &p).unwrap(), "[나](주소)");
        a.splice(1, 1, &b);
        assert_eq!(write(&a, Some((&old.rich, "[가나](주소)")), &p).unwrap(), "[가나](주소)");
    }

    #[test]
    fn soft_breaks_are_written_only_where_they_can_be() {
        let soft = Mark { soft: true, ..NONE };
        let r = rich(&[("가", NONE), (" ", soft), ("- 나", NONE), (" ", soft), (" 다", NONE), (" ", soft)]);
        let p = Place { indent: "  ", ..at(ITEM, &[]) };
        assert_eq!(write(&r, None, &p).unwrap(), "가\n  \\- 나\n  &#32;다&#32;");
        // 한 줄 제목에서는 빈칸이다.
        assert_eq!(write(&rich(&[("가", NONE), (" ", soft), ("나", NONE)]), None, &at(ATX, &[])).unwrap(), "가 나");
    }

    #[test]
    fn tidy_drops_invisible_marks_on_spaces() {
        let t = |parts: &[(&str, Mark)]| rich(parts).tidy();
        assert_eq!(t(&[(" 가 나 ", B), ("다", NONE)]), rich(&[(" ", NONE), ("가 나", B), (" 다", NONE)]));
        assert_eq!(t(&[("가", NONE), (" ", B), ("나", NONE)]), Rich::from("가 나"));
        assert_eq!(t(&[(" ", C), (" ", Mark { link: 1, ..B })]), rich(&[(" ", C), (" ", Mark { link: 1, ..B })]));
        assert_eq!(fresh(&[("가 ", B), ("나", NONE)].map(|(t, m)| (t, m)), &[]), "**가&#32;**&#45208;");
    }

    #[track_caller]
    fn must(now: &Rich, was: Option<(&Rich, &str)>, p: &Place) -> String {
        write(now, was, p).unwrap_or_else(|| {
            let chars: Vec<_> = now.chars().collect();
            let last = Gen::new(&chars, p, true).text(0..chars.len(), false, 1, Guard::All);
            panic!("적지 못함 {:?} {now:?} {last:?}", p.head)
        })
    }

    /// 아무 모양이나 섞어도 적을 수 있고, 다시 읽으면 같다(새로 쓰기와 이어 고치기).
    #[test]
    fn any_mix_of_marks_can_be_written() {
        let mut seed = 0x2545_F491_4F6C_DD1Du64;
        let mut below = move |n: usize| {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            (seed % n as u64) as usize
        };
        let links = ["](a)".to_string(), "](<b c> \"제목\")".to_string()];
        const CHARS: [char; 34] = [
            '\n', '\n', '가', '나', '은', 'a', '1', ' ', ' ', '"', '.', ')', '(', '*', '_', '~', '`', '[', ']', '!', '\\', '&', '-', '#', '…', '\t', ':',
            '|', '<', '>', '=', '$', '^', '{',
        ];
        for round in 0..1500 {
            let head = ["", ATX, ITEM][round % 3];
            let p = at(head, &links);
            let mut piece = |n: usize| -> Rich {
                (0..n)
                    .flat_map(|_| {
                        let on = |k: usize| u8::from(k == 0);
                        let m = Mark {
                            bold: on(below(2)) * (1 + below(2) as u8),
                            italic: on(below(3)) * (1 + below(2) as u8),
                            strike: on(below(4)) * (1 + below(2) as u8),
                            code: on(below(5)) * (1 + below(2) as u8),
                            link: [0, 0, 0, 1, 2][below(5)],
                            soft: below(6) == 0,
                        };
                        (0..1 + below(3)).map(|_| (CHARS[below(CHARS.len())], m)).collect::<Vec<_>>()
                    })
                    .collect()
            };
            let mut now = piece(1 + round % 5).tidy();
            if now.is_void() {
                continue;
            }
            let mut src = must(&now, None, &p);
            for _ in 0..3 {
                let n = now.len() as usize;
                let more = piece(1);
                let was = now.clone();
                let a = more.len() as usize * 7 % (n + 1);
                now.splice(a as u32, (a + round % 3) as u32, &more);
                now = now.tidy();
                if now.is_void() {
                    break;
                }
                src = must(&now, Some((&was, &src)), &p);
                assert!(reads_as(&src, &now, &p), "{src:?} {now:?}");
            }
        }
    }

    /// 굳은 줄바꿈과 `<br>`은 모두 `\n`으로 읽고, 고치지 않은 것은 그 꼴 그대로 둔다.
    #[test]
    fn line_breaks_read_and_write() {
        for src in ["가  \n나", "가\\\n나", "가   \r\n  나", "가<br>나", "가<br/>\n나", "가 <BR />나"] {
            let r = read(src);
            assert_eq!(r.rich.text.replace(' ', ""), "가\n나", "{src:?}");
            assert_eq!(edited(src, |r| r.splice(0, 1, &Rich::from("다"))), src.replace('가', "다"));
        }
        let p = Place { brk: SLASH, indent: "  ", ..at("", &[]) };
        let to = |t: &str| write(&Rich::from(t), None, &p).unwrap();
        assert_eq!(to("가\n나"), "가\\\n  나");
        assert_eq!(to("가\n- 나"), "가\\\n  \\- 나");
        // 굳은 줄바꿈을 쓸 수 없는 자리.
        assert_eq!(to("가\n"), "가<br>");
        assert_eq!(to("\n가"), "<br>가");
        assert_eq!(to("가\n\n나"), "가\\\n  <br>나");
        assert_eq!(write(&Rich::from("가\n나"), None, &Place { head: ATX, ..p }).unwrap(), "가<br>나");
        assert_eq!(write(&Rich::from("\n"), None, &p), None, "줄 나눔뿐인 글은 적을 것이 없다");
        // 표시의 끝에 놓인 줄 나눔은 표시 밖으로 나가고, 안의 것은 그대로다.
        let links = ["](a)".to_string()];
        let tidy = |parts: &[(&str, Mark)]| write(&rich(parts).tidy(), None, &at("", &links)).unwrap();
        assert_eq!(tidy(&[("가\n", B), ("나", NONE)]), "**가**  \n나");
        assert_eq!(tidy(&[("가\n나", B)]), "**가  \n나**");
        assert_eq!(tidy(&[("가\n나\n", L), ("다", NONE)]), "[가  \n나](a)  \n다");
        assert_eq!(tidy(&[("가\n나", C)]), "`가`  \n`나`");
        assert_eq!(edited("가\\\n나", cut(1, 2)), "가나");
    }

    #[test]
    fn bare_addresses_are_links_whose_text_is_the_address() {
        let r = read("보기 <https://a.com/b_c~d> 끝");
        assert_eq!((r.rich.text.as_str(), &r.links[..]), ("보기 https://a.com/b_c~d 끝", &["](https://a.com/b_c~d)".to_string()][..]));
        assert_eq!(read("<a@b.com>").links, ["](mailto:a@b.com)"]);
        assert_eq!(edited("보기 <https://a.com/b_c> 끝", put(0, "새 ")), "새 보기 <https://a.com/b_c> 끝");
        // 글만 바꾸면 주소는 남는다.
        assert_eq!(edited("<https://a.com>", |r| r.splice(0, 8, &Rich::default())), "[a.com](https://a.com)");
    }

    #[test]
    fn tails_keep_the_title_and_guard_the_address() {
        for (address, was, want) in [
            ("https://a.com", "", "](https://a.com)"),
            ("https://a.com/(가)|b", "](x)", "](https://a.com/%28가%29%7Cb)"),
            ("https://a.com?a=1&lt;b", "](x)", "](https://a.com?a=1&amp;lt;b)"),
            ("https://b.com", "](<가 나> \"제목)\")", "](https://b.com \"제목)\")"),
            ("https://b.com", "](a(b)c '제목' )", "](https://b.com '제목')"),
            ("#추진-배경", "](https://b.com)", "](#추진-배경)"),
        ] {
            assert_eq!(link_tail(address, was).as_deref(), Some(want));
        }
        for bad in ["", "a b", "a\nb"] {
            assert_eq!(link_tail(bad, ""), None);
        }
    }

    #[test]
    fn check_boxes_are_written_back() {
        let at = at(ITEM, &[]);
        let to = |src: &str, new: &str| {
            let old = map::read_alone(ITEM, src).unwrap().rich;
            write(&Rich::from(new), Some((&old, src)), &at).unwrap()
        };
        assert_eq!(to("[ ] 할 일", "☑ 할 일"), "[x] 할 일");
        assert_eq!(to("[X] 할 일", "☑ 할 일 둘"), "[X] 할 일 둘");
        assert_eq!(to("[ ] 할 일", "할 일"), "할 일");
        assert_eq!(to("할 일", "☐ 할 일"), "[ ] 할 일");
        assert_eq!(to("☐ 할 일", "☐ 할 일!"), "☐ 할 일!");
        assert_eq!(to("[ ] 할 *일*", "☐ 할 일!"), "[ ] 할 일!");
        assert_eq!(write(&Rich::from("☑ 새 일"), None, &at).unwrap(), "[x] 새 일");
        // 항목이 아니면 글자 그대로다.
        assert_eq!(write(&Rich::from("☑ 새 일"), None, &super::Place { head: "", ..at }).unwrap(), "☑ 새 일");
    }
}
