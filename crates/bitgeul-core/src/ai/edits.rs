//! 제안 하나에서 **정말 바뀌는 글자만** 뽑는다.
//!
//! 바꾼 글자의 모양은 옛 글자의 모양을 자리대로 잇는다(새 글자 i = 옛 글자 `min(i, 끝)`). 그래서 문단을 통째로 바꾸면
//! 글자 수가 달라진 뒤부터 굵기와 색이 옮겨 간다. 모델은 긴 구간을 통째로 적어 보내곤 하므로, 같은 글은 남기고 다른
//! 곳만 여러 `ReplaceRange`로 나눈다.
//!
//! - 낱말 조각(글자 이어짐, 숫자 이어짐, 빈칸 이어짐, 그 밖은 하나씩)으로 견주고(`history::diff`), 다른 덩이마다 앞뒤의 같은
//!   글자를 한 번 더 뗀다. 자르는 자리는 늘 **글자 묶음(grapheme) 경계**다.
//! - 넣기만 남은 덩이는 빈 범위라 문서가 받지 않는다. 왼쪽 묶음 하나(없거나 줄바꿈이거나 앞 덩이가 썼으면 오른쪽)를 닻으로
//!   함께 바꾼다. 새 글자는 닻의 모양을 잇는다. 닻은 늘 제안의 범위 안이라 다른 제안과 겹치지 않는다.
//! - 조각이 [`MAX_DIFF`]개 넘게 다르면 견주지 않고 앞뒤만 뗀다(거의 새로 쓴 글이라 남길 것이 없다).

use std::collections::HashMap;
use std::ops::Range;

use unicode_segmentation::UnicodeSegmentation;

use super::{ParaRef, SuggestEdit};
use crate::history::diff;

/// 견줄 때 다를 수 있는 낱말 조각 수.
const MAX_DIFF: usize = 1_000;

/// 문단 `at`(글 `para`)의 글자 `[start, end)`를 `new`로 바꿀 때 문서에 넣을 것들(문서 차례).
/// 범위가 비었거나 글자 묶음을 가르면 `None`.
pub fn edits(at: &ParaRef, para: &str, start: u32, end: u32, new: &str) -> Option<Vec<SuggestEdit>> {
    // 문단 전체에서 묶음을 나눈다: 범위 글만 보면 앞 글자에 붙은 결합 글자를 홀로 선 것으로 잘못 본다.
    let mut old = Units::default();
    let mut n = 0u32;
    for g in para.graphemes(true) {
        let next = n + g.chars().count() as u32;
        if n < end && next > start {
            if n < start || next > end {
                return None;
            }
            old.push(g, n);
        }
        n = next;
    }
    if old.list.is_empty() || n < end {
        return None;
    }
    let mut fresh = Units::default();
    new.graphemes(true).for_each(|g| fresh.push(g, 0));

    let mut out: Vec<(Range<usize>, String)> = Vec::new();
    for (a, b) in changed(&old, &fresh) {
        let used = out.last().map_or(0, |(r, _)| r.end);
        let text = fresh.text(b);
        if !a.is_empty() {
            out.push((a, text));
        } else if a.start > used && !(old.breaks(a.start - 1) && a.start < old.list.len()) {
            out.push((a.start - 1..a.start, old.text(a.start - 1..a.start) + &text));
        } else if a.start < old.list.len() {
            out.push((a.start..a.start + 1, text + &old.text(a.start..a.start + 1)));
        } else if let Some((_, last)) = out.last_mut() {
            last.push_str(&text);
        }
    }
    let edit = |(r, text): (Range<usize>, String)| {
        let from = old.at[r.start];
        let expect = old.text(r);
        SuggestEdit { start: at.pos(from), end: at.pos(from + expect.chars().count() as u32), text, expect }
    };
    Some(out.into_iter().map(edit).collect())
}

/// 글자 묶음들과 그 자리(문단 안 글자 순번).
#[derive(Default)]
struct Units<'a> {
    list: Vec<&'a str>,
    at: Vec<u32>,
}

impl<'a> Units<'a> {
    fn push(&mut self, g: &'a str, at: u32) {
        self.list.push(g);
        self.at.push(at);
    }

    fn text(&self, r: Range<usize>) -> String {
        self.list[r].concat()
    }

    fn breaks(&self, i: usize) -> bool {
        self.list[i].contains(['\n', '\r'])
    }

    /// 낱말 조각들(묶음 범위).
    fn words(&self) -> Vec<Range<usize>> {
        let kind = |g: &str| match g.chars().next() {
            Some(c) if c.is_whitespace() => 1,
            Some(c) if c.is_numeric() => 2,
            Some(c) if c.is_alphabetic() => 3,
            _ => 0,
        };
        let mut out: Vec<Range<usize>> = Vec::new();
        let mut last = 0;
        for (i, g) in self.list.iter().enumerate() {
            let k = kind(g);
            match out.last_mut() {
                Some(r) if k != 0 && k == last => r.end = i + 1,
                _ => out.push(i..i + 1),
            }
            last = k;
        }
        out
    }
}

/// 다른 덩이들: (옛 묶음 범위, 새 묶음 범위). 앞뒤의 같은 묶음은 뗐다.
fn changed(old: &Units, new: &Units) -> Vec<(Range<usize>, Range<usize>)> {
    let (a, b) = (old.words(), new.words());
    let mut ids: HashMap<String, u32> = HashMap::new();
    let mut id = |s: String| {
        let n = ids.len() as u32;
        *ids.entry(s).or_insert(n)
    };
    let x: Vec<u32> = a.iter().map(|r| id(old.text(r.clone()))).collect();
    let y: Vec<u32> = b.iter().map(|r| id(new.text(r.clone()))).collect();
    let whole = || vec![(0..a.len(), 0..b.len())];
    // 조각 번호 → 묶음 번호.
    let unit = |words: &[Range<usize>], i: usize| words.get(i).map_or(words.last().map_or(0, |r| r.end), |r| r.start);
    diff::hunks(&x, &y, MAX_DIFF)
        .unwrap_or_else(whole)
        .into_iter()
        .map(|(p, q)| (unit(&a, p.start)..unit(&a, p.end), unit(&b, q.start)..unit(&b, q.end)))
        .map(|(p, q)| {
            let (l, r) = (&old.list[p.clone()], &new.list[q.clone()]);
            let head = l.iter().zip(r).take_while(|(x, y)| x == y).count();
            let tail = l[head..].iter().rev().zip(r[head..].iter().rev()).take_while(|(x, y)| x == y).count();
            (p.start + head..p.end - tail, q.start + head..q.end - tail)
        })
        .collect()
}
