//! 줄과 칸을 넣고 뺀 표에서 새 칸이 누구를 닮는가. ODT의 쓰기(`odt/reshape.rs`)와 화면(`looks.rs`)이 같은 규칙을 쓴다.

/// 한 방향의 지금 자리마다 원본 자리: 그 자리에서 시작하는 옛 칸들의 원본 시작 자리. 차례가 어긋나는 것은 새 것으로 본다.
/// `pairs`는 옛 칸마다 (지금 자리, 원본 자리)다.
pub(crate) fn lineage(n: usize, pairs: impl Iterator<Item = (usize, usize)>) -> Vec<Option<usize>> {
    let mut out = vec![None; n];
    for (now, was) in pairs {
        if let Some(o) = out.get_mut(now) {
            // 합친 칸은 앞이 잘렸을 수 있다. 가장 뒤의 것이 그 줄(열)이다.
            *o = Some(o.map_or(was, |x: usize| x.max(was)));
        }
    }
    let mut last = None;
    for o in &mut out {
        if o.is_some_and(|w| last.is_some_and(|l| w <= l)) {
            *o = None;
        }
        last = o.or(last);
    }
    out
}

/// 새 칸 `at`(줄, 열)이 닮을 옛 칸의 원본 번호. 새 줄의 칸은 위아래 칸을, 새 열의 칸은 양옆 칸을 닮는다(위와 왼쪽이 먼저다).
/// `old`는 옛 칸마다 (지금 자리, 원본 번호)다.
pub(crate) fn model(new_row: bool, at: (u16, u16), old: impl Iterator<Item = ((u16, u16), usize)>) -> Option<usize> {
    let key = |(row, col): (u16, u16)| {
        let (r, k) = (row.abs_diff(at.0), col.abs_diff(at.1));
        (if new_row { (k, r) } else { (r, k) }, row > at.0, col > at.1)
    };
    old.min_by_key(|(p, _)| key(*p)).map(|(_, from)| from)
}
