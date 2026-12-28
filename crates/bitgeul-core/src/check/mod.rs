//! 공문 표기 검사(두 번째 바퀴 K1). 문단 글을 받아 틀린 표기와 고친 글을 내는 **순수 함수**다.
//! 엔진도 파일도 모른다(문서에서 글을 꺼내 자리를 붙이는 일은 `engine/check.rs`).
//!
//! 기준은 「행정업무의 운영 및 혁신에 관한 규정」(아래 "영")과 그 시행규칙, 행정안전부 「행정업무운영 편람」이다.
//! 규칙마다 근거를 그 규칙 파일의 머리에 적는다:
//!
//! | 규칙 | 파일 |
//! |---|---|
//! | 날짜·요일 | `date.rs` |
//! | 시각 | `time.rs` |
//! | 항목 번호 | `items.rs` |
//! | 붙임·"끝." | `closing.rs` |
//!
//! 지키는 것:
//! - 잘못 고치는 것이 못 찾는 것보다 나쁘다. 헷갈리면 내지 않거나, 내더라도 `sure`를 끈다.
//! - `sure`가 켜진 것만 "모두 고치기"에 들어간다. `fix`가 없는 것은 알리기만 한다.
//! - 찾은 곳끼리 겹치지 않고, 고치기가 있는 범위는 비지 않는다(고친 글이 그 자리 첫 글자의 모양을 잇는다).

mod closing;
mod date;
mod items;
pub(crate) mod scan;

pub(crate) use date::{boundary as date_boundary, full_end as full_date_end};
mod time;

use std::ops::Range;

use serde::{Deserialize, Serialize};

/// 검사할 문단 하나. 문서 차례대로 준다(표 칸의 문단은 그 표를 품은 문단 바로 뒤).
#[derive(Debug, Clone, Copy)]
pub struct Para<'a> {
    pub text: &'a str,
    /// 0이면 본문, 아니면 표 칸마다 다른 번호. 항목 번호는 같은 곳 안에서만 잇는다.
    pub place: u32,
    /// 자동 번호·개요 문단. 번호가 글에 없으므로 항목 번호를 보지 않는다.
    pub auto: bool,
    /// 표를 품은 문단인가.
    pub table: bool,
    /// 문단 모양 번호. 모양이 다르면 같은 목록이 아닐 수 있다고 본다.
    pub shape: u32,
}

/// 규칙의 갈래.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Rule {
    Date,
    Weekday,
    Time,
    Item,
    Attach,
    End,
}

/// 찾은 곳 하나. `range`는 `para`번째 문단 글의 [시작, 끝) 스칼라 순번이다.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Finding {
    pub id: u32,
    pub rule: Rule,
    pub para: usize,
    pub range: Range<u32>,
    pub message: String,
    /// 고친 글. 없으면 알리기만 한다.
    pub fix: Option<String>,
    /// "모두 고치기"에 넣어도 될 만큼 확실한가.
    pub sure: bool,
}

impl Finding {
    fn new(rule: Rule, para: usize, range: Range<usize>, message: impl Into<String>, fix: Option<String>, sure: bool) -> Self {
        let sure = sure && fix.is_some();
        Self { id: 0, rule, para, range: range.start as u32..range.end as u32, message: message.into(), fix, sure }
    }
}

/// 문단들을 모든 규칙으로 살핀다. 문서 차례로 늘어놓고 번호(`id`)를 0부터 붙인다.
pub fn run(paras: &[Para]) -> Vec<Finding> {
    let lines: Vec<Vec<char>> = paras.iter().map(|p| p.text.chars().collect()).collect();
    let mut out = Vec::new();
    for (i, line) in lines.iter().enumerate() {
        date::check(i, line, &mut out);
        time::check(i, line, &mut out);
    }
    let official = closing::is_official(paras, &lines);
    items::check(paras, &lines, official, &mut out);
    closing::check(paras, &lines, official, &mut out);
    out.sort_by_key(|f| (f.para, f.range.start, f.range.end, f.rule));
    // 같은 글자를 두 규칙이 함께 바꾸지 않게 한다. 뒤의 것은 앞의 것을 고친 뒤 다시 검사하면 나온다.
    let mut kept: Vec<Finding> = Vec::with_capacity(out.len());
    for f in out {
        // `오후 3시(×)`처럼 틀린 보기로 적은 것은 그대로 둔다.
        if scan::wrong_example(&lines[f.para], f.range.end as usize) {
            continue;
        }
        if kept.last().is_some_and(|k| k.para == f.para && f.range.start < k.range.end) {
            continue;
        }
        kept.push(Finding { id: kept.len() as u32, ..f });
    }
    kept
}

#[cfg(test)]
mod tests;
