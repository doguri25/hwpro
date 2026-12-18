//! 마크다운 쓰기와 검증(첫 바퀴 C3). 원문 지도(`map`) 위에서 고친 말단 조각의 범위만 새 글로 바꿔 끼우고,
//! 나머지 바이트(빈틈·안 고친 조각)는 원문 그대로 둔다.
//!
//! - 글 바꾸기: 고칠 수 있는 조각(`Frag.editable`, 한 줄)의 `range`만 이스케이프한 새 글로 바꾼다. 줄머리(`# `·`- `·
//!   들여쓰기)와 줄 끝은 빈틈에 있어 그대로다.
//! - 새 조각: 이웃 조각의 마지막 줄 끝(줄바꿈 앞)에 넣는다. 목록 항목 뒤면 같은 줄머리(기호·들여쓰기)로 바로 다음
//!   줄에 새 항목, 그 밖은 빈 줄 하나를 둔 새 문단(이웃 줄머리가 공백뿐이면 그 들여쓰기를 따른다). 뒤 줄이 글이면
//!   빈 줄을 하나 더 둬 붙지 않게 한다. 맨 앞(`None`)이면 BOM 뒤 첫머리.
//! - 지우기: 고칠 수 있는 조각의 줄(Setext면 밑줄 줄까지)을 지우고, 앞뒤가 모두 빈 줄이면 빈 줄 하나를 함께 지운다.
//!   마지막 줄이면 앞의 줄바꿈·빈 줄을 지워 끝 줄바꿈 유무를 지킨다.
//! - 줄 끝은 그 자리 것(이웃 줄의 줄 끝, 없으면 `SourceMap::new_line`). BOM·끝 줄바꿈 유무는 건드리지 않는다.
//! - 이스케이프: 줄 안 문법·꺼 둔 확장의 글자(`\` `` ` `` `*` `_` `[` `]` `<` `>` `&` `|` `~` `#` `$` `^`)는 언제나,
//!   줄 앞의 `-`·`+`·`=`·번호 뒤 `.`/`)`는 그 자리에서 역빗금으로 막는다. 앞뒤 공백·탭은 문자 참조(`&#32;`·`&#9;`)로
//!   쓴다(파서가 앞뒤 공백을 걷어 내므로). 기준은 "다시 파싱한 그 조각의 글이 화면 글과 같다"이고, 넘치게 막아도 된다.
//!
//! 검증(`verify`) 넷: ① 새 지도의 구간을 이으면 출력과 같다 ② 안 고친 조각의 바이트(해시)가 원래와 같고, 차례가
//! 그대로인 이웃 조각 사이·맨 앞·맨 끝 빈틈 바이트도 원래와 같다 ③ 다시 파싱한 고친·새 조각의 글이 화면 글과 같고
//! 조각 수·차례·종류가 기대와 같다 ④ 줄 끝 종류·BOM·끝 줄바꿈이 같다.

use std::collections::BTreeMap;
use std::ops::Range;

use super::map::{Frag, FragKind, SourceMap, Span};
use crate::protocol::ErrorCode;

/// 저장할 고침. 조각 번호는 `SourceMap::spans` 안의 자리(그 자리는 늘 `Span::Frag`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MdEdits {
    /// 글을 바꿀 조각(고칠 수 있는 조각만)과 새 글.
    pub edited: Vec<(usize, String)>,
    /// 새 조각: 이 조각 뒤(`None` = 문서 맨 앞)에 놓을 글(빈 글은 안 된다). 같은 자리는 적은 차례대로 놓인다.
    pub added: Vec<(Option<usize>, String)>,
    /// 지울 조각(고칠 수 있는 조각만).
    pub removed: Vec<usize>,
}

impl MdEdits {
    pub fn is_empty(&self) -> bool {
        self.edited.is_empty() && self.added.is_empty() && self.removed.is_empty()
    }
}

/// 검증에서 어긋난 곳(로그용).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum VerifyFail {
    /// 출력을 다시 파싱하지 못함.
    Parse(ErrorCode),
    /// ① 새 지도의 구간을 이은 것이 출력과 다름.
    Concat,
    /// ④ 줄 끝·BOM·끝 줄바꿈이 다름.
    LineEnds,
    /// ③ 조각 수가 기대와 다름(기대, 실제).
    FragCount(usize, usize),
    /// ② 안 고친 조각(원래 조각 번호)의 바이트가 다름.
    Untouched(usize),
    /// ③ 고친·새 조각(기대 차례)의 글이나 종류가 다름.
    Text(usize),
    /// ② 빈틈(기대 차례, 그 앞 빈틈)이 다름. 맨 끝 빈틈은 조각 수.
    Gap(usize),
}

/// 글자 그대로 쓰면 줄 안 문법이 될 수 있는 글자(지도의 잠금 기준 `RISKY`와 같고 표 칸 `|`를 더했다).
const SPECIAL: &[char] = &['\\', '`', '*', '_', '[', ']', '<', '>', '&', '|', '~', '#', '$', '^'];

fn frag(map: &SourceMap, i: usize) -> Result<&Frag, ErrorCode> {
    match map.spans.get(i) {
        Some(Span::Frag(f)) => Ok(f),
        _ => Err(ErrorCode::BadArgs),
    }
}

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
    let chars: Vec<char> = text.chars().collect();
    let ws = |c: &char| *c == ' ' || *c == '\t';
    let lead = chars.iter().take_while(|c| ws(c)).count();
    let trail = if lead == chars.len() { 0 } else { chars.iter().rev().take_while(|c| ws(c)).count() };
    // 줄 앞 자리에서 뜻을 갖는 글자: 맨 앞(앞 공백이 없을 때)의 -·+·=, 번호(1~9자리) 뒤 .·).
    let mut block_mark: Option<usize> = None;
    if lead == 0 {
        match chars.first() {
            Some('-' | '+' | '=') => block_mark = Some(0),
            Some(c) if c.is_ascii_digit() => {
                let digits = chars.iter().take_while(|c| c.is_ascii_digit()).count();
                if digits <= 9 && matches!(chars.get(digits), Some('.' | ')')) {
                    block_mark = Some(digits);
                }
            }
            _ => {}
        }
    }
    let mut out = String::with_capacity(text.len() + 8);
    for (i, c) in chars.iter().enumerate() {
        if i < lead || i >= chars.len() - trail {
            out.push_str(if *c == '\t' { "&#9;" } else { "&#32;" });
        } else if SPECIAL.contains(c) || block_mark == Some(i) {
            out.push('\\');
            out.push(*c);
        } else {
            out.push(*c);
        }
    }
    out
}

/// 바꿀 곳 하나. 같은 자리면 넣기(빈 범위)가 먼저다.
struct Op {
    range: Range<usize>,
    text: String,
}

/// 조각 하나를 지울 범위(그 줄 + 필요한 빈 줄).
fn removal_range(map: &SourceMap, f: &Frag, off: usize) -> Range<usize> {
    let src = map.bytes();
    let s = line_start(src, f.range.start, off);
    let content_end = last_line_end(src, f);
    let e = content_end + eol_len(src, content_end);
    let prev_blank = s == off || {
        let ps = line_start(src, s.saturating_sub(1), off);
        let pe = line_end(src, ps);
        is_blank(&src[ps..pe])
    };
    if e >= src.len() {
        // 마지막 줄: 앞의 빈 줄(들)과, 끝 줄바꿈이 없으면 앞 줄의 줄바꿈까지 지워 끝 모양을 지킨다.
        let mut start = s;
        loop {
            if start <= off {
                return off..src.len();
            }
            let ps = line_start(src, start - 1, off);
            let pe = line_end(src, ps);
            if is_blank(&src[ps..pe]) {
                start = ps;
                continue;
            }
            // `ps..pe`는 글이 있는 앞 줄. 끝 줄바꿈이 없던 줄을 지우면 그 줄의 줄바꿈부터 지운다.
            let had_final = content_end < src.len();
            return if had_final { start..src.len() } else { pe..src.len() };
        }
    }
    let next_blank = {
        let ne = line_end(src, e);
        is_blank(&src[e..ne])
    };
    if prev_blank && next_blank {
        let ne = line_end(src, e);
        return s..(ne + eol_len(src, ne));
    }
    s..e
}

/// 조각 `i` 뒤에 넣을 글(`texts` 차례대로)과 그 자리.
fn insert_after(map: &SourceMap, f: &Frag, texts: &[&str]) -> Op {
    let src = map.bytes();
    let p = last_line_end(src, f);
    let eol = eol_at(map, p);
    let mut s = String::new();
    if let FragKind::ListItemPara { .. } = f.kind {
        for t in texts {
            s.push_str(eol);
            s.push_str(&f.prefix);
            s.push_str(&escape(t));
        }
    } else {
        let indent = if f.prefix.chars().all(|c| c == ' ' || c == '\t') { f.prefix.as_str() } else { "" };
        for t in texts {
            s.push_str(eol);
            s.push_str(eol);
            s.push_str(indent);
            s.push_str(&escape(t));
        }
        let n = eol_len(src, p);
        if n > 0 && p + n < src.len() {
            let ne = line_end(src, p + n);
            if !is_blank(&src[p + n..ne]) {
                s.push_str(eol);
            }
        }
    }
    Op { range: p..p, text: s }
}

/// 문서 맨 앞에 넣을 글.
fn insert_first(map: &SourceMap, off: usize, texts: &[&str]) -> Op {
    let src = map.bytes();
    let eol = map.new_line();
    let mut s = String::new();
    for (k, t) in texts.iter().enumerate() {
        if k > 0 {
            s.push_str(eol);
            s.push_str(eol);
        }
        s.push_str(&escape(t));
    }
    if off < src.len() {
        let le = line_end(src, off);
        if is_blank(&src[off..le]) {
            // 첫 줄이 빈 줄이면 그 앞에 줄바꿈 하나만 두면 된다.
            if le > off || eol_len(src, le) == 0 {
                s.push_str(eol);
            }
        } else {
            s.push_str(eol);
            s.push_str(eol);
        }
    }
    Op { range: off..off, text: s }
}

fn bom_len(map: &SourceMap) -> usize {
    if map.bom {
        '\u{feff}'.len_utf8()
    } else {
        0
    }
}

/// 고침을 원문에 끼운 바이트. 고칠 수 없는 조각을 고치거나 지우려 하면, 조각 번호가 틀리면, 새 글이 비었거나
/// 바꿀 곳이 겹치면 `BAD_ARGS`.
pub fn write(map: &SourceMap, edits: &MdEdits) -> Result<Vec<u8>, ErrorCode> {
    let src = map.bytes();
    let off = bom_len(map);
    let mut ops: Vec<Op> = Vec::new();
    for (i, text) in &edits.edited {
        let f = frag(map, *i)?;
        if !f.editable || text.is_empty() || text.contains(['\n', '\r']) {
            return Err(ErrorCode::BadArgs);
        }
        ops.push(Op { range: f.range.clone(), text: escape(text) });
    }
    let mut removals: Vec<Range<usize>> = Vec::new();
    for i in &edits.removed {
        let f = frag(map, *i)?;
        if !f.editable || edits.edited.iter().any(|(e, _)| e == i) {
            return Err(ErrorCode::BadArgs);
        }
        removals.push(removal_range(map, f, off));
    }
    // 지우기 범위는 겹치면 합친다(지우는 것은 지울 조각의 줄과 빈 줄뿐이다).
    removals.sort_by_key(|r| r.start);
    let mut merged: Vec<Range<usize>> = Vec::new();
    for r in removals {
        match merged.last_mut() {
            Some(last) if r.start <= last.end => last.end = last.end.max(r.end),
            _ => merged.push(r),
        }
    }
    ops.extend(merged.into_iter().map(|range| Op { range, text: String::new() }));
    let mut groups: BTreeMap<Option<usize>, Vec<&str>> = BTreeMap::new();
    for (after, text) in &edits.added {
        if text.is_empty() || text.contains(['\n', '\r']) {
            return Err(ErrorCode::BadArgs);
        }
        groups.entry(*after).or_default().push(text);
    }
    for (after, texts) in groups {
        ops.push(match after {
            None => insert_first(map, off, &texts),
            Some(i) => insert_after(map, frag(map, i)?, &texts),
        });
    }
    // 같은 자리면 넣기(빈 범위)가 먼저.
    ops.sort_by_key(|o| (o.range.start, !o.range.is_empty()));
    let mut out = Vec::with_capacity(src.len() + 64);
    let mut cursor = 0;
    for op in ops {
        if op.range.start < cursor || op.range.end > src.len() {
            return Err(ErrorCode::BadArgs);
        }
        out.extend_from_slice(&src[cursor..op.range.start]);
        out.extend_from_slice(op.text.as_bytes());
        cursor = op.range.end;
    }
    out.extend_from_slice(&src[cursor..]);
    Ok(out)
}

/// 기대 조각 하나.
enum Exp<'a> {
    /// 안 고친 원래 조각.
    Same(usize),
    /// 글을 바꾼 원래 조각.
    Edited(usize, &'a str),
    /// 새 조각.
    New(&'a str),
}

impl Exp<'_> {
    fn orig(&self) -> Option<usize> {
        match self {
            Exp::Same(i) | Exp::Edited(i, _) => Some(*i),
            Exp::New(_) => None,
        }
    }
}

/// 빈틈이 원래와 같은가. 글을 바꾼 조각이 막은 글자(`\-` 등)로 시작하면 파서가 조각을 그 글자부터 잡아 역빗금 하나가
/// 앞 빈틈에 붙는다 — 그것 하나만 더 받는다.
fn gap_ok(orig: &[u8], new: &[u8], next: &Exp) -> bool {
    orig == new
        || matches!(next, Exp::Edited(_, t) if escape(t).starts_with('\\')
            && new.len() == orig.len() + 1
            && new.starts_with(orig)
            && new.ends_with(b"\\"))
}

fn same_kind(a: &FragKind, b: &FragKind) -> bool {
    a == b
}

/// 쓴 바이트를 검증하고 그 바이트의 새 지도를 준다(다음 저장의 기준). 넷 가운데 하나라도 어긋나면 `Err`.
pub fn verify(orig: &SourceMap, out: &[u8], edits: &MdEdits) -> Result<SourceMap, VerifyFail> {
    let new = SourceMap::parse(out).map_err(VerifyFail::Parse)?;
    // ①
    if new.concat() != out {
        return Err(VerifyFail::Concat);
    }
    // ④
    if new.eol != orig.eol || new.bom != orig.bom || new.final_newline != orig.final_newline {
        return Err(VerifyFail::LineEnds);
    }
    // 기대 차례.
    let orig_frags: Vec<usize> =
        orig.spans.iter().enumerate().filter(|(_, s)| matches!(s, Span::Frag(_))).map(|(i, _)| i).collect();
    let edited: BTreeMap<usize, &str> = edits.edited.iter().map(|(i, t)| (*i, t.as_str())).collect();
    let added_at = |at: Option<usize>| edits.added.iter().filter(move |(a, _)| *a == at).map(|(_, t)| Exp::New(t));
    let mut exp: Vec<Exp> = added_at(None).collect();
    for &i in &orig_frags {
        if !edits.removed.contains(&i) {
            exp.push(match edited.get(&i) {
                Some(t) => Exp::Edited(i, t),
                None => Exp::Same(i),
            });
        }
        // 지운 조각 뒤에 새 조각은 오지 않지만 오면 그대로 기대한다.
        exp.extend(added_at(Some(i)));
    }
    let new_frags: Vec<(usize, &Frag)> = new
        .spans
        .iter()
        .enumerate()
        .filter_map(|(i, s)| match s {
            Span::Frag(f) => Some((i, f)),
            _ => None,
        })
        .collect();
    if new_frags.len() != exp.len() {
        return Err(VerifyFail::FragCount(exp.len(), new_frags.len()));
    }
    let new_texts: BTreeMap<usize, String> = new.blocks().into_iter().map(|b| (b.frag, b.text)).collect();
    let osrc = orig.bytes();
    // ②·③ 조각마다.
    for (k, (e, (ni, nf))) in exp.iter().zip(new_frags.iter()).enumerate() {
        let text = new_texts.get(ni).map(String::as_str);
        match e {
            Exp::Same(i) => {
                let Span::Frag(of) = &orig.spans[*i] else { return Err(VerifyFail::Untouched(*i)) };
                if nf.hash != of.hash || out[nf.range.clone()] != osrc[of.range.clone()] || !same_kind(&nf.kind, &of.kind) {
                    return Err(VerifyFail::Untouched(*i));
                }
            }
            Exp::Edited(i, t) => {
                let Span::Frag(of) = &orig.spans[*i] else { return Err(VerifyFail::Text(k)) };
                if text != Some(*t) || !same_kind(&nf.kind, &of.kind) {
                    return Err(VerifyFail::Text(k));
                }
            }
            Exp::New(t) => {
                if text != Some(*t) || !matches!(nf.kind, FragKind::Para | FragKind::ListItemPara { .. }) {
                    return Err(VerifyFail::Text(k));
                }
            }
        }
    }
    // ② 빈틈: 차례가 그대로인 이웃(둘 다 원래 조각이고 사이에 지운·새 조각이 없음), 맨 앞, 맨 끝.
    let next_orig = |i: usize| orig_frags.iter().position(|&x| x == i).and_then(|p| orig_frags.get(p + 1)).copied();
    let orange = |i: usize| match &orig.spans[i] {
        Span::Frag(f) => f.range.clone(),
        Span::Gap(r) => r.clone(),
    };
    for k in 0..exp.len().saturating_sub(1) {
        let (Some(a), Some(b)) = (exp[k].orig(), exp[k + 1].orig()) else { continue };
        if next_orig(a) != Some(b) {
            continue;
        }
        let og = &osrc[orange(a).end..orange(b).start];
        let ng = &out[new_frags[k].1.range.end..new_frags[k + 1].1.range.start];
        if !gap_ok(og, ng, &exp[k + 1]) {
            return Err(VerifyFail::Gap(k + 1));
        }
    }
    match (exp.first().and_then(Exp::orig), orig_frags.first(), new_frags.first()) {
        (Some(a), Some(&first), Some((_, nf)))
            if a == first && !gap_ok(&osrc[..orange(a).start], &out[..nf.range.start], &exp[0]) =>
        {
            return Err(VerifyFail::Gap(0));
        }
        (_, None, None) if osrc != out => return Err(VerifyFail::Gap(0)),
        _ => {}
    }
    if let (Some(a), Some(&last), Some((_, nf))) = (exp.last().and_then(Exp::orig), orig_frags.last(), new_frags.last()) {
        if a == last && osrc[orange(a).end..] != out[nf.range.end..] {
            return Err(VerifyFail::Gap(exp.len()));
        }
    }
    Ok(new)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frag_of(map: &SourceMap, text: &str) -> usize {
        map.blocks().into_iter().find(|b| b.text == text).map(|b| b.frag).expect(text)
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
                let edits = MdEdits { edited: vec![(frag_of(&map, target), t.to_string())], ..Default::default() };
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
}
