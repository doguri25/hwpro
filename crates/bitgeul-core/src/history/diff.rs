//! 지난 모습과 지금 견주기(M3g T6, 계획서 "견주는 글"·"견줌 → 자리").
//!
//! - 견주는 단위는 문단 글 한 줄(`DocEngine::para_texts`)이고, 구역 경계는 `SECTION_BREAK` 한 줄로 넣어 한 열로 견준다.
//!   글 줄에는 구분 글자가 없어(`engine::para_text`) 경계 줄은 경계 줄하고만 같다. 경계 줄의 더함·지움은 세지도
//!   짝짓지도 않는다.
//! - Myers O((N+M)D)를 앞뒤 같은 줄을 먼저 떼고 돌린다. `D > DIFF_MAX_D`이거나 `budget`이 지나면 포기한다(`None`).
//! - 같은 자리(같은 덩이)의 지움과 더함은 짝지은 만큼 `Changed`, 남은 더함은 `Added`, 남은 지움은 `Removed`다.
//!   `Removed`의 `before`는 바로 뒤 지금 줄(없으면 마지막 줄)이다.
//! - 지금 문서 쪽(`diff_engine`)은 문서 작업 스레드에서 돈다. 수는 끝까지 세고, 자리(`caret_rect`)는
//!   `DIFF_MAX_MARKS`개 띠까지만 잰다. 이웃한 같은 종류는 한 띠로 합친다.
//! - 지난 모습 글은 믿지 않는 입력이다. 색인은 `get`으로만 한다.

use std::collections::HashMap;
use std::ops::Range;
use std::time::{Duration, Instant};

use crate::engine::para_text::ParaRow;
use crate::engine::DocEngine;
use crate::protocol::{DiffKind, DiffMark, HistoryDiff, TextPos};

/// 견주기 시간 한도(ms).
pub(crate) const DIFF_TIME_MS: u64 = 300;
/// 저장 알약의 수를 문서 작업 스레드에서 세는 시간 한도(ms). 넘으면 수를 말하지 않는다.
pub(crate) const COUNT_TIME_MS: u64 = 50;
/// 다른 줄 수(편집 거리) 한도.
pub(crate) const DIFF_MAX_D: usize = 2_000;
/// 자리를 재는 띠 수 한도(수는 끝까지 센다).
pub(crate) const DIFF_MAX_MARKS: usize = 500;

/// 구역 경계 줄(`engine::para_text::SECTION_SEP` 하나).
pub(crate) const SECTION_BREAK: &str = "\u{1E}";

/// 바뀐 문단. 수는 지금 쪽 줄 차례다(구역 경계 줄 포함).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ParaChange {
    Added(usize),
    Changed(usize),
    Removed { before: usize },
}

/// (구역, 문단, 글) 열을 견주는 줄로: 구역이 바뀔 때마다 경계 줄 하나. 각 줄이 몇 번째 문단인지(경계는 `None`)도 준다.
pub(crate) fn layout<'a>(paras: impl IntoIterator<Item = (u32, &'a str)>) -> (Vec<&'a str>, Vec<Option<usize>>) {
    let mut rows = Vec::new();
    let mut index = Vec::new();
    let mut last: Option<u32> = None;
    for (i, (section, text)) in paras.into_iter().enumerate() {
        if last.is_some_and(|s| s != section) {
            rows.push(SECTION_BREAK);
            index.push(None);
        }
        last = Some(section);
        rows.push(text);
        index.push(Some(i));
    }
    (rows, index)
}

/// 지난 모습 엔진의 견주는 줄(미리 보기 스레드에서 부른다).
pub(crate) fn past_rows(engine: &DocEngine) -> Vec<String> {
    let paras = engine.para_texts();
    let (rows, _) = layout(paras.iter().map(|(s, _, t)| (*s, t.as_str())));
    rows.into_iter().map(str::to_string).collect()
}

/// 줄 열 둘을 견준다. 지금 쪽 차례로 바뀐 문단을 준다. 한도를 넘으면 `None`.
pub(crate) fn diff_paras<A: AsRef<str>, B: AsRef<str>>(
    past: &[A],
    now: &[B],
    budget: Duration,
) -> Option<Vec<ParaChange>> {
    let deadline = Instant::now() + budget;
    // 줄을 번호로 바꿔 견준다(같은 글 = 같은 번호).
    let mut ids: HashMap<&str, u32> = HashMap::new();
    let mut a = Vec::with_capacity(past.len());
    for s in past {
        let n = ids.len() as u32;
        a.push(*ids.entry(s.as_ref()).or_insert(n));
    }
    let mut b = Vec::with_capacity(now.len());
    for s in now {
        let n = ids.len() as u32;
        b.push(*ids.entry(s.as_ref()).or_insert(n));
    }
    let brk = ids.get(SECTION_BREAK).copied();
    drop(ids);

    // 앞뒤 같은 줄을 뗀다.
    let pre = a.iter().zip(&b).take_while(|(x, y)| x == y).count();
    let suf = a[pre..].iter().rev().zip(b[pre..].iter().rev()).take_while(|(x, y)| x == y).count();
    let (am, bm) = (&a[pre..a.len() - suf], &b[pre..b.len() - suf]);
    let ops = myers(am, bm, DIFF_MAX_D, Some(deadline))?;

    let is_break = |id: u32| brk == Some(id);
    let mut out = Vec::new();
    let (mut i, mut j) = (pre, pre);
    let mut dels: Vec<usize> = Vec::new();
    let mut ins: Vec<usize> = Vec::new();
    let flush = |dels: &mut Vec<usize>, ins: &mut Vec<usize>, j: usize, out: &mut Vec<ParaChange>| {
        dels.retain(|&x| a.get(x).is_some_and(|&id| !is_break(id)));
        ins.retain(|&y| b.get(y).is_some_and(|&id| !is_break(id)));
        let pairs = dels.len().min(ins.len());
        for &y in &ins[..pairs] {
            out.push(ParaChange::Changed(y));
        }
        for &y in &ins[pairs..] {
            out.push(ParaChange::Added(y));
        }
        let before = if j < b.len() { j } else { b.len().saturating_sub(1) };
        for _ in pairs..dels.len() {
            out.push(ParaChange::Removed { before });
        }
        dels.clear();
        ins.clear();
    };
    for op in ops {
        match op {
            Op::Same => {
                if !dels.is_empty() || !ins.is_empty() {
                    flush(&mut dels, &mut ins, j, &mut out);
                }
                i += 1;
                j += 1;
            }
            Op::Del => {
                dels.push(i);
                i += 1;
            }
            Op::Ins => {
                ins.push(j);
                j += 1;
            }
        }
    }
    if !dels.is_empty() || !ins.is_empty() {
        flush(&mut dels, &mut ins, j, &mut out);
    }
    Some(out)
}

/// 번호 열 둘에서 다른 덩이들: (앞 열 범위, 뒤 열 범위). 차례대로이고 이웃한 덩이 사이에는 같은 것이 하나는 있다.
/// 다른 수가 `max_d`를 넘으면 `None`.
pub(crate) fn hunks(a: &[u32], b: &[u32], max_d: usize) -> Option<Vec<(Range<usize>, Range<usize>)>> {
    let mut out: Vec<(Range<usize>, Range<usize>)> = Vec::new();
    let (mut i, mut j) = (0, 0);
    let mut open = false;
    for op in myers(a, b, max_d, None)? {
        if op == Op::Same {
            (i, j, open) = (i + 1, j + 1, false);
            continue;
        }
        if !open {
            out.push((i..i, j..j));
            open = true;
        }
        if op == Op::Del {
            i += 1;
        } else {
            j += 1;
        }
        if let Some(last) = out.last_mut() {
            (last.0.end, last.1.end) = (i, j);
        }
    }
    Some(out)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Op {
    Same,
    Del,
    Ins,
}

/// Myers 최단 편집. 대각선마다 그 d에서 닿은 x를 남겨(`trace[d]`는 k = -d..=d) 거꾸로 따라간다.
/// 다른 수가 `max_d`를 넘거나 `deadline`이 지나면 `None`.
fn myers(a: &[u32], b: &[u32], max_d: usize, deadline: Option<Instant>) -> Option<Vec<Op>> {
    let (n, m) = (a.len() as i64, b.len() as i64);
    if n == 0 && m == 0 {
        return Some(Vec::new());
    }
    let max_d = (n + m).min(max_d as i64);
    let off = max_d + 1;
    let mut v = vec![0i64; (2 * max_d + 3) as usize];
    let mut trace: Vec<Vec<i32>> = Vec::new();
    let at = |k: i64| (k + off) as usize;
    for d in 0..=max_d {
        if deadline.is_some_and(|d| Instant::now() > d) {
            return None;
        }
        let mut done = false;
        let mut k = -d;
        while k <= d {
            let mut x = if k == -d || (k != d && v[at(k - 1)] < v[at(k + 1)]) { v[at(k + 1)] } else { v[at(k - 1)] + 1 };
            let mut y = x - k;
            while x < n && y < m && a[x as usize] == b[y as usize] {
                x += 1;
                y += 1;
            }
            v[at(k)] = x;
            if x >= n && y >= m {
                done = true;
                break;
            }
            k += 2;
        }
        trace.push((-d..=d).map(|k| v[at(k)] as i32).collect());
        if done {
            return Some(backtrack(&trace, n, m));
        }
    }
    None
}

fn backtrack(trace: &[Vec<i32>], n: i64, m: i64) -> Vec<Op> {
    let mut ops = Vec::new();
    let (mut x, mut y) = (n, m);
    for d in (0..trace.len()).rev() {
        let d = d as i64;
        if d == 0 {
            while x > 0 && y > 0 {
                ops.push(Op::Same);
                x -= 1;
                y -= 1;
            }
            break;
        }
        let prev = &trace[(d - 1) as usize];
        let get = |k: i64| -> i64 { prev.get((k + d - 1) as usize).map_or(0, |&v| i64::from(v)) };
        let k = x - y;
        let down = k == -d || (k != d && get(k - 1) < get(k + 1));
        let pk = if down { k + 1 } else { k - 1 };
        let px = get(pk);
        let py = px - pk;
        let (mx, my) = if down { (px, py + 1) } else { (px + 1, py) };
        while x > mx && y > my {
            ops.push(Op::Same);
            x -= 1;
            y -= 1;
        }
        ops.push(if down { Op::Ins } else { Op::Del });
        x = px;
        y = py;
    }
    ops.reverse();
    ops
}

/// (더함, 바뀜, 지움)의 문단 수.
fn tally(changes: &[ParaChange]) -> (u32, u32, u32) {
    let (mut added, mut changed, mut removed) = (0u32, 0u32, 0u32);
    for c in changes {
        let n = match c {
            ParaChange::Added(_) => &mut added,
            ParaChange::Changed(_) => &mut changed,
            ParaChange::Removed { .. } => &mut removed,
        };
        *n = n.saturating_add(1);
    }
    (added, changed, removed)
}

/// `diff_engine`의 수(더함·바뀜·지움의 합)만 센다. 자리는 재지 않는다. 글 줄 뽑기까지 `budget` 안에 끝나지 않으면 `None`.
pub(crate) fn count_engine(engine: &DocEngine, past: &[String], budget: Duration) -> Option<u32> {
    let started = Instant::now();
    let now = past_rows(engine);
    let changes = diff_paras(past, &now, budget.checked_sub(started.elapsed())?)?;
    let (added, changed, removed) = tally(&changes);
    Some(added.saturating_add(changed).saturating_add(removed))
}

/// 지금 문서(작업 스레드의 엔진)와 지난 모습 줄 `past`를 견준다. `doc_id`·`version`은 부른 쪽이 채운다.
/// 문서를 바꾸지 않는다(수정 번호·되돌리기 기록 그대로).
pub(crate) fn diff_engine(engine: &mut DocEngine, past: &[String]) -> HistoryDiff {
    let revision = engine.revision();
    let rows = engine.para_rows();
    let (now, index) = layout(rows.iter().map(|r| (r.section, r.text.as_str())));
    let mut out = HistoryDiff {
        doc_id: String::new(),
        version: 0,
        revision,
        too_many: false,
        added: 0,
        changed: 0,
        removed: 0,
        marks: Vec::new(),
    };
    let Some(changes) = diff_paras(past, &now, Duration::from_millis(DIFF_TIME_MS)) else {
        out.too_many = true;
        return out;
    };
    drop(now);
    (out.added, out.changed, out.removed) = tally(&changes);
    for band in bands(&changes) {
        if out.marks.len() >= DIFF_MAX_MARKS {
            break;
        }
        if let Some(mark) = measure(engine, &rows, &index, band) {
            out.marks.push(mark);
        }
    }
    out
}

/// 한 띠: 종류와 지금 줄 범위(지움은 `before` 하나).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Band {
    kind: DiffKind,
    first: usize,
    last: usize,
}

/// 이웃한 같은 종류를 한 띠로 합친다(더함·바뀜은 잇닿은 줄, 지움은 같은 `before`).
fn bands(changes: &[ParaChange]) -> Vec<Band> {
    let mut out: Vec<Band> = Vec::new();
    for c in changes {
        let (kind, row) = match *c {
            ParaChange::Added(r) => (DiffKind::Added, r),
            ParaChange::Changed(r) => (DiffKind::Changed, r),
            ParaChange::Removed { before } => (DiffKind::Removed, before),
        };
        if let Some(last) = out.last_mut() {
            let next = match kind {
                DiffKind::Removed => row == last.last,
                _ => row == last.last + 1,
            };
            if last.kind == kind && next {
                last.last = row;
                continue;
            }
        }
        out.push(Band { kind, first: row, last: row });
    }
    out
}

/// 줄 `row`의 문단. 경계 줄이면 뒤 문단(없으면 앞 문단).
fn para_at<'a>(rows: &'a [ParaRow], index: &[Option<usize>], row: usize) -> Option<&'a ParaRow> {
    let after = index.get(row..).into_iter().flatten().flatten().next();
    let found = after.or_else(|| index.get(..row.min(index.len())).into_iter().flatten().flatten().next_back());
    found.and_then(|&i| rows.get(i))
}

fn start_of(p: &ParaRow) -> TextPos {
    TextPos { section: p.section, para: p.para, offset: 0, cell: Vec::new() }
}

/// 띠의 자리. 처음 문단 처음과 끝 문단 끝의 커서 사각형으로 쪽·y·높이(같은 쪽이 아니면 처음 쪽 한 줄 높이).
/// 지움은 바로 뒤 문단 처음, 높이 0. 자리를 못 재면 `None`(띠를 빼고 수는 그대로).
fn measure(engine: &mut DocEngine, rows: &[ParaRow], index: &[Option<usize>], band: Band) -> Option<DiffMark> {
    let first = para_at(rows, index, band.first)?;
    let at = start_of(first);
    let start = engine.rect_of(&at).ok().flatten()?;
    let height = match band.kind {
        DiffKind::Removed => 0.0,
        _ => {
            let last = para_at(rows, index, band.last).unwrap_or(first);
            let end_pos = TextPos { offset: last.own_len, ..start_of(last) };
            match engine.rect_of(&end_pos).ok().flatten() {
                Some(end) if end.page == start.page && end.y >= start.y => end.y + end.height - start.y,
                _ => start.height,
            }
        }
    };
    Some(DiffMark { kind: band.kind, at, page: start.page, y: start.y, height })
}

#[cfg(test)]
mod tests {
    use super::*;

    const MS: Duration = Duration::from_secs(5);

    fn s(v: &[&str]) -> Vec<String> {
        v.iter().map(|x| x.to_string()).collect()
    }

    #[test]
    fn same_is_empty() {
        assert_eq!(diff_paras(&s(&["가", "나"]), &s(&["가", "나"]), MS).unwrap(), vec![]);
        assert_eq!(diff_paras::<String, String>(&[], &[], MS).unwrap(), vec![]);
    }

    #[test]
    fn added_changed_removed() {
        let d = diff_paras(&s(&["가", "나", "다"]), &s(&["가", "나!", "라", "다"]), MS).unwrap();
        assert_eq!(d, vec![ParaChange::Changed(1), ParaChange::Added(2)]);
        let d = diff_paras(&s(&["가", "나", "다", "마"]), &s(&["가", "나!", "마"]), MS).unwrap();
        assert_eq!(d, vec![ParaChange::Changed(1), ParaChange::Removed { before: 2 }]);
        let d = diff_paras(&s(&["가"]), &s(&["가", "나"]), MS).unwrap();
        assert_eq!(d, vec![ParaChange::Added(1)]);
        let d = diff_paras(&s(&[]), &s(&["가", "나"]), MS).unwrap();
        assert_eq!(d, vec![ParaChange::Added(0), ParaChange::Added(1)]);
    }

    #[test]
    fn removed_points_to_next_now_para() {
        let d = diff_paras(&s(&["가", "나", "다"]), &s(&["가", "다"]), MS).unwrap();
        assert_eq!(d, vec![ParaChange::Removed { before: 1 }]);
        let d = diff_paras(&s(&["가", "나", "다"]), &s(&["다"]), MS).unwrap();
        assert_eq!(d, vec![ParaChange::Removed { before: 0 }, ParaChange::Removed { before: 0 }]);
    }

    #[test]
    fn removed_at_end_points_to_last() {
        let d = diff_paras(&s(&["가", "나", "다"]), &s(&["가", "나"]), MS).unwrap();
        assert_eq!(d, vec![ParaChange::Removed { before: 1 }]);
        // 지금이 비었으면 0.
        let d = diff_paras(&s(&["가"]), &s(&[]), MS).unwrap();
        assert_eq!(d, vec![ParaChange::Removed { before: 0 }]);
    }

    #[test]
    fn diff_gives_up_with_too_many() {
        let a: Vec<String> = (0..20_000).map(|i| format!("{i}")).collect();
        let b: Vec<String> = (0..20_000).map(|i| format!("x{i}")).collect();
        let started = Instant::now();
        assert!(diff_paras(&a, &b, Duration::from_millis(50)).is_none());
        assert!(started.elapsed() < Duration::from_secs(2), "{:?}", started.elapsed());
        // 시간이 넉넉해도 D가 한도를 넘으면 포기한다.
        assert!(diff_paras(&a[..1500], &b[..1500], MS).is_none());
        // 한도 안이면 답한다.
        let d = diff_paras(&a[..900], &b[..900], MS).unwrap();
        assert_eq!(d.len(), 900);
        assert!(d.iter().all(|c| matches!(c, ParaChange::Changed(_))));
    }

    #[test]
    fn many_changes_in_long_lists_are_found() {
        let a: Vec<String> = (0..5_000).map(|i| format!("{i}")).collect();
        let mut b = a.clone();
        for i in (0..5_000).step_by(10) {
            b[i] = format!("바뀜{i}");
        }
        b.insert(2_500, "더함".into());
        b.remove(4_002);
        let d = diff_paras(&a, &b, MS).unwrap();
        let changed = d.iter().filter(|c| matches!(c, ParaChange::Changed(_))).count();
        let added = d.iter().filter(|c| matches!(c, ParaChange::Added(_))).count();
        let removed = d.iter().filter(|c| matches!(c, ParaChange::Removed { .. })).count();
        assert_eq!((changed, added, removed), (500, 1, 1), "{:?}", &d[..10.min(d.len())]);
        // 지금 쪽 차례.
        let rows: Vec<usize> = d
            .iter()
            .map(|c| match *c {
                ParaChange::Added(r) | ParaChange::Changed(r) => r,
                ParaChange::Removed { before } => before,
            })
            .collect();
        assert!(rows.windows(2).all(|w| w[0] <= w[1]));
    }

    /// 글상자의 글만 고친 문서도 다르다고 센다.
    #[cfg(feature = "testkit")]
    #[test]
    fn a_changed_box_is_counted() {
        use crate::protocol::EditCmd;
        use crate::testkit::{box_fixture, BoxSpot};
        let mut e = DocEngine::open(&box_fixture(false, false)).unwrap();
        let past = past_rows(&e);
        let at = BoxSpot::Plain.find(e.core_for_test());
        e.apply(&[EditCmd::InsertText { at, text: "새 ".into() }], 0).unwrap();
        let d = diff_engine(&mut e, &past);
        assert_eq!((d.added, d.changed, d.removed), (0, 1, 0));
    }

    #[test]
    fn section_break_rows_never_match_text() {
        let b = SECTION_BREAK;
        // 경계가 빠지고 글이 들어옴: 바뀜으로 짝짓지 않고 더함만.
        let d = diff_paras(&s(&["가", b, "나"]), &s(&["가", "다", "나"]), MS).unwrap();
        assert_eq!(d, vec![ParaChange::Added(1)]);
        // 경계만 늘거나 줄면 세지 않는다.
        assert_eq!(diff_paras(&s(&["가", "나"]), &s(&["가", b, "나"]), MS).unwrap(), vec![]);
        assert_eq!(diff_paras(&s(&["가", b, "나"]), &s(&["가", "나"]), MS).unwrap(), vec![]);
        // 경계 줄을 보고 짝지은 지움은 다음 줄을 가리킨다.
        let d = diff_paras(&s(&["가", "다", b, "나"]), &s(&["가", b, "나"]), MS).unwrap();
        assert_eq!(d, vec![ParaChange::Removed { before: 1 }]);
    }

    #[test]
    fn layout_puts_breaks_between_sections() {
        let (rows, index) = layout([(0, "가"), (0, "나"), (1, "다"), (3, "라")]);
        assert_eq!(rows, vec!["가", "나", SECTION_BREAK, "다", SECTION_BREAK, "라"]);
        assert_eq!(index, vec![Some(0), Some(1), None, Some(2), None, Some(3)]);
    }

    #[test]
    fn bands_fold_neighbours() {
        use ParaChange::*;
        let b = bands(&[Changed(1), Changed(2), Added(3), Added(5), Removed { before: 6 }, Removed { before: 6 }]);
        let got: Vec<(DiffKind, usize, usize)> = b.iter().map(|b| (b.kind, b.first, b.last)).collect();
        assert_eq!(
            got,
            vec![
                (DiffKind::Changed, 1, 2),
                (DiffKind::Added, 3, 3),
                (DiffKind::Added, 5, 5),
                (DiffKind::Removed, 6, 6)
            ]
        );
    }

    #[test]
    fn para_at_skips_break_rows() {
        let rows: Vec<ParaRow> = (0..2)
            .map(|i| ParaRow { section: i, para: 0, own_len: 0, text: String::new() })
            .collect();
        let index = vec![Some(0), None, Some(1)];
        assert_eq!(para_at(&rows, &index, 1).map(|p| p.section), Some(1));
        let index = vec![Some(0), Some(1), None];
        assert_eq!(para_at(&rows, &index, 2).map(|p| p.section), Some(1));
        assert_eq!(para_at(&rows, &index, 9).map(|p| p.section), Some(1));
        assert!(para_at(&rows, &[], 0).is_none());
    }
}
