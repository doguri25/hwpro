//! hwp 구역 끝 목록의 병합(메모의 글).
//!
//! hwp는 메모의 자리와 글을 따로 적는다. 자리는 걸린 문단의 필드이고, 글은 마지막 구역의 끝에 문서의 메모가 모두 모인 목록이다
//! (`records::tail_start`). rhwp는 메모가 하나라도 늘거나 없어지거나 글이 바뀌면 이 목록을 모형에서 통째로 다시 쓴다. 그러면 고치지 않은 메모의
//! 바이트도 달라지므로, 여기서 메모마다 원본의 것과 짝지어 고친 메모만 R1의 것을 쓴다.
//! - 원본의 차례를 지킨다. 새 메모는 원본의 마지막 메모 뒤에(메모가 없으면 목록의 끝에) R1의 차례로 붙인다.
//! - R1에도 있는 메모: 편집 지도가 고쳤다고 적었고(`EditJournal::mark_memo`) 글과 글자 모양이 원본과 다르면 R1의 것, 아니면 원본의 것이다.
//! - R1에 없는 메모: 그 번호의 필드가 받은 문서에 있었고 R1에 없으면(메모를 지웠다) 뺀다. 필드가 처음부터 없던 것(변경 추적으로 숨은
//!   메모)은 원본대로 둔다.
//! - 메모가 아닌 목록(바탕쪽)은 원본과 R1이 차례까지 같아야 한다.
//! - 번호가 겹치는 메모(받은 파일이 그런 것뿐이다)는 번호로 짝짓지 못하므로 고치지 않는다(`MemoFixed::Locked`). 필드의 수가 그대로면 모두
//!   원본대로 두고, 줄었으면 남은 글(R1)과 차례대로 짝짓지 못한 것을 뺀다.
//!
//! 짝이 서지 않으면(필드 없는 새 목록, 겹친 메모의 글이 남은 것과 다름) 받지 않는다. 독립 검사(`unit_check.rs`)는 이 파일을 부르지 않는다.

use std::collections::BTreeMap;

use super::new_memo::Highest;
use super::records::{parse_recs, Rec, TAG_CTRL_HEADER, TAG_LIST_HEADER, TAG_MEMO_LIST, TAG_PARA_HEADER, TAG_PARA_TEXT};
use super::PreserveError;

const TAG_PARA_CHAR_SHAPE: u16 = 68;
/// 메모 필드 시작 글자의 ctrl id(`%%me`)가 레코드에 놓인 바이트.
const MEMO_ID: &[u8] = b"em%%";

/// 구역 끝 목록의 묶음 하나: 메모의 글이면 그 번호.
struct Group<'a> {
    memo: Option<u32>,
    bytes: &'a [u8],
}

fn u32_at(b: &[u8], at: usize) -> Option<u32> {
    b.get(at..at + 4).map(|x| u32::from_le_bytes([x[0], x[1], x[2], x[3]]))
}

/// 목록을 묶음으로 자른다(rhwp `model/section_tail.rs`의 `record_groups`와 같은 셈).
fn groups(b: &[u8]) -> Result<Vec<Group<'_>>, PreserveError> {
    let recs = parse_recs(b)?;
    let head = |r: &Rec| r.level == 1 && matches!(r.tag, TAG_LIST_HEADER | TAG_MEMO_LIST);
    let mut out = Vec::new();
    let mut i = 0;
    while let Some(first) = recs.get(i) {
        let number = u32_at(&b[first.body..first.end], 0).filter(|_| head(first) && first.tag == TAG_MEMO_LIST);
        let memo = number.filter(|_| recs.get(i + 1).is_some_and(|r| r.level == 1 && r.tag == TAG_LIST_HEADER));
        let from = i + if memo.is_some() { 2 } else { 1 };
        i = recs[from.min(recs.len())..].iter().position(head).map_or(recs.len(), |n| from + n);
        out.push(Group { memo, bytes: &b[first.start..recs[i - 1].end] });
    }
    Ok(out)
}

/// 필드 하나: 필드 번호와, 메모면 메모 번호.
struct FieldNo {
    id: u32,
    memo: Option<u32>,
}

/// 구역 스트림의 필드들(문서 차례, 안쪽 문단까지). 필드 컨트롤의 몸은 ctrl id, 속성(4), 기타 속성(1), 명령 길이(2), 명령, 필드 번호(4), 메모
/// 번호(4)다. 한컴은 메모의 ctrl id를 `%unk`로 적고 명령(`MEMO/모양/번호/…`)으로만 메모임을 말한다.
fn fields(b: &[u8]) -> Result<Vec<FieldNo>, PreserveError> {
    let mut out = Vec::new();
    for r in parse_recs(b)?.iter().filter(|r| r.tag == TAG_CTRL_HEADER) {
        let body = &b[r.body..r.end];
        if body.get(3) != Some(&b'%') {
            continue;
        }
        let len = body.get(9..11).map_or(0, |n| usize::from(u16::from_le_bytes([n[0], n[1]])));
        let units: Vec<u16> = body.get(11..11 + 2 * len).unwrap_or_default().as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes(*c)).collect();
        let command = String::from_utf16_lossy(&units);
        let named = || command.split('/').nth(2).and_then(|n| n.parse().ok()).unwrap_or(0);
        let memo = (body.starts_with(MEMO_ID) || command.starts_with("MEMO/"))
            .then(|| u32_at(body, 15 + 2 * len).filter(|n| *n != 0).unwrap_or_else(named));
        out.push(FieldNo { id: u32_at(body, 11 + 2 * len).unwrap_or(0), memo });
    }
    Ok(out)
}

/// 메모 번호마다의 필드 수.
pub(super) type Count = BTreeMap<u32, usize>;

/// 구역들의 메모 필드가 쓰는 메모 번호.
pub(super) fn memo_numbers<'a>(sections: impl IntoIterator<Item = &'a [u8]>) -> Result<Count, PreserveError> {
    let mut out = Count::new();
    for b in sections {
        fields(b)?.iter().filter_map(|f| f.memo).for_each(|n| *out.entry(n).or_default() += 1);
    }
    Ok(out)
}

/// 받은 구역 하나(끝 목록까지)를 가장 큰 번호에 더한다. 필드 없이 남은 목록의 번호도 새 메모가 쓰지 않는다.
pub(super) fn see(highest: &mut Highest, b: &[u8]) -> Result<(), PreserveError> {
    for f in fields(b)? {
        highest.field = highest.field.max(f.id);
        highest.memo = highest.memo.max(f.memo.unwrap_or(0));
    }
    let lists = parse_recs(b)?.into_iter().filter(|r| r.tag == TAG_MEMO_LIST).filter_map(|r| u32_at(&b[r.body..r.end], 0)).max();
    highest.memo = highest.memo.max(lists.unwrap_or(0));
    Ok(())
}

/// 메모의 글과 글자 모양(문단마다의 머리는 있고 없음만).
fn words(b: &[u8]) -> Result<Vec<(u16, &[u8])>, PreserveError> {
    let kept = |r: &Rec| matches!(r.tag, TAG_PARA_HEADER | TAG_PARA_TEXT | TAG_PARA_CHAR_SHAPE);
    Ok(parse_recs(b)?.iter().filter(|r| kept(r)).map(|r| (r.tag, if r.tag == TAG_PARA_HEADER { &b[..0] } else { &b[r.body..r.end] })).collect())
}

/// 번호 하나를 함께 쓰는 원본의 글 `old`에서 남길 것. `new`는 R1에 남은 글이다. 어느 것이 남았는지 모르면 `None`이다.
fn kept(old: &[&Group<'_>], new: &[&Group<'_>], had: usize, has: usize) -> Result<Option<Vec<bool>>, PreserveError> {
    if has == had {
        return Ok(Some(vec![true; old.len()]));
    }
    let mut left = new.iter();
    let mut next = left.next();
    let mut out = Vec::with_capacity(old.len());
    for g in old {
        let stays = next.map(|x| Ok(words(x.bytes)? == words(g.bytes)?)).transpose()?.unwrap_or(false);
        if stays {
            next = left.next();
        }
        out.push(stays);
    }
    Ok((next.is_none() && old.len() == had && new.len() == has).then_some(out))
}

/// 원본의 목록 `o`와 R1의 목록 `r`을 합친다. `had`와 `has`는 받은 문서와 R1에서 메모 필드가 쓰는 번호, `edited`는 글을 고친 메모인가.
/// 받지 못하면 `Ok(None)`.
pub(super) fn merge(o: &[u8], r: &[u8], had: &Count, has: &Count, edited: impl Fn(u32) -> bool) -> Result<Option<Vec<u8>>, PreserveError> {
    let (old, new) = (groups(o)?, groups(r)?);
    let others = |g: &[Group<'_>]| g.iter().filter(|g| g.memo.is_none()).map(|g| g.bytes.to_vec()).collect::<Vec<_>>();
    let of = |n: u32| (old.iter().filter(|g| g.memo == Some(n)).collect::<Vec<_>>(), new.iter().filter(|g| g.memo == Some(n)).collect::<Vec<_>>());
    let fields = |c: &Count, n: u32| c.get(&n).copied().unwrap_or(0);
    // 새 메모는 받은 문서의 어떤 메모와도 번호가 겹치지 않고, 그 필드가 하나다.
    let fresh_ok = |n: u32| fields(had, n) == 0 && fields(has, n) == 1 && of(n).1.len() == 1;
    let known = |n: u32| !of(n).0.is_empty();
    if others(&old) != others(&new) || new.iter().filter_map(|g| g.memo).any(|n| fields(has, n) == 0 || !known(n) && !fresh_ok(n)) {
        return Ok(None);
    }
    let mut stays: BTreeMap<u32, std::vec::IntoIter<bool>> = BTreeMap::new();
    let mut out = Vec::with_capacity(o.len().max(r.len()));
    let mut after = 0;
    for g in &old {
        let Some(n) = g.memo else {
            out.extend_from_slice(g.bytes);
            continue;
        };
        let (was, now) = of(n);
        let (had, has) = (fields(had, n), fields(has, n));
        if was.len() > 1 || now.len() > 1 {
            if let std::collections::btree_map::Entry::Vacant(e) = stays.entry(n) {
                let Some(v) = kept(&was, &now, had, has)? else { return Ok(None) };
                e.insert(v.into_iter());
            }
            if stays.get_mut(&n).and_then(Iterator::next) == Some(true) {
                out.extend_from_slice(g.bytes);
            }
        } else {
            match now.first() {
                Some(x) if edited(n) && words(x.bytes)? != words(g.bytes)? => out.extend_from_slice(x.bytes),
                None if had > 0 && has == 0 => {}
                _ => out.extend_from_slice(g.bytes),
            }
        }
        after = out.len();
    }
    let fresh: Vec<u8> = new.iter().filter(|g| g.memo.is_some_and(|n| !known(n))).flat_map(|g| g.bytes).copied().collect();
    let at = if old.iter().all(|g| g.memo.is_none()) { out.len() } else { after };
    out.splice(at..at, fresh);
    Ok(Some(out))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rec(tag: u16, level: u16, body: &[u8]) -> Vec<u8> {
        let head = u32::from(tag) | u32::from(level) << 10 | (body.len() as u32) << 20;
        [&head.to_le_bytes()[..], body].concat()
    }

    /// `n`번 메모의 글. `mark`는 rhwp가 다시 쓰면 달라지는 목록 머리의 바이트다.
    fn memo(n: u32, text: &str, mark: u8) -> Vec<u8> {
        let text: Vec<u8> = text.encode_utf16().flat_map(u16::to_le_bytes).collect();
        [rec(TAG_MEMO_LIST, 1, &n.to_le_bytes()), rec(TAG_LIST_HEADER, 1, &[1, mark]), rec(TAG_PARA_HEADER, 1, &[0]), rec(TAG_PARA_TEXT, 2, &text)].concat()
    }

    fn page(mark: u8) -> Vec<u8> {
        [rec(TAG_LIST_HEADER, 1, &[9, mark]), rec(TAG_PARA_HEADER, 1, &[0])].concat()
    }

    fn set(v: &[u32]) -> Count {
        v.iter().fold(Count::new(), |mut c, n| {
            *c.entry(*n).or_default() += 1;
            c
        })
    }

    #[test]
    fn only_the_edited_memo_is_rewritten() {
        let o = [memo(1, "가", 0), page(0), memo(5, "나", 0), page(1)].concat();
        let r = [page(0), page(1), memo(5, "나", 7), memo(6, "새", 7), memo(1, "라", 7)].concat();
        let got = |edited: &[u32], had: &[u32], has: &[u32]| merge(&o, &r, &set(had), &set(has), |n| edited.contains(&n)).expect("병합");
        // 글이 바뀐 메모라도 고쳤다고 적히지 않았으면 원본이고, 적혔어도 글이 같으면 원본이다. 새 메모는 마지막 메모 뒤다.
        for (edited, one) in [(&[1, 5][..], memo(1, "라", 7)), (&[5], memo(1, "가", 0))] {
            let want = [one, page(0), memo(5, "나", 0), memo(6, "새", 7), page(1)].concat();
            assert_eq!(got(edited, &[1, 5], &[1, 5, 6]), Some(want));
        }
        // 필드 없는 새 글, 받은 필드가 쓰던 번호의 새 글.
        assert_eq!(got(&[], &[1, 5], &[1, 5]), None);
        assert_eq!(got(&[], &[1, 5, 6], &[1, 5, 6]), None);
    }

    #[test]
    fn a_deleted_memo_goes_and_a_hidden_one_stays() {
        let o = [memo(1, "가", 0), memo(2, "숨은", 0), memo(3, "다", 0)].concat();
        let r = memo(3, "다", 7);
        assert_eq!(merge(&o, &r, &set(&[1, 3]), &set(&[3]), |_| false).expect("병합"), Some([memo(2, "숨은", 0), memo(3, "다", 0)].concat()));
        assert_eq!(merge(&memo(1, "가", 0), &[], &set(&[1]), &set(&[]), |_| false).expect("병합"), Some(Vec::new()));
        // 필드가 남았는데 글만 없어지면 원본의 글을 둔다.
        assert_eq!(merge(&memo(1, "가", 0), &[], &set(&[1]), &set(&[1]), |_| false).expect("병합"), Some(memo(1, "가", 0)));
    }

    #[test]
    fn unpaired_lists_are_refused() {
        let all = set(&[1, 2]);
        assert_eq!(merge(&memo(1, "가", 0), &[memo(1, "가", 0), memo(1, "나", 0)].concat(), &set(&[1]), &set(&[1, 1]), |_| false).expect("병합"), None);
        assert_eq!(merge(&page(0), &[page(1), memo(2, "새", 0)].concat(), &set(&[]), &all, |_| false).expect("병합"), None);
        assert_eq!(merge(&page(0), &[page(0), memo(2, "새", 0)].concat(), &set(&[]), &all, |_| false).expect("병합"), Some([page(0), memo(2, "새", 0)].concat()));
        assert_eq!(merge(&[], &memo(2, "새", 0), &set(&[]), &all, |_| false).expect("병합"), Some(memo(2, "새", 0)));
    }
    /// 받은 파일의 번호가 겹치면 원본의 글을 둔다. 하나를 지웠으면 남은 글과 짝짓지 못한 것이 빠진다.
    #[test]
    fn memos_that_share_a_number_keep_their_bytes() {
        let o = [memo(1, "가", 0), memo(1, "나", 0), memo(2, "다", 0), memo(1, "가", 3)].concat();
        let had = set(&[1, 1, 1, 2]);
        let got = |r: &[Vec<u8>], has: &[u32]| merge(&o, &r.concat(), &had, &set(has), |_| true).expect("병합");
        let all = [memo(1, "가", 7), memo(1, "나", 7), memo(2, "다", 7), memo(1, "가", 7), memo(3, "새", 7)];
        assert_eq!(got(&all, &[1, 1, 1, 2, 3]), Some([o.clone(), memo(3, "새", 7)].concat()));
        assert_eq!(got(&[memo(1, "나", 7), memo(2, "다", 7), memo(1, "가", 7)], &[1, 1, 2]), Some(o[memo(1, "가", 0).len()..].to_vec()));
        assert_eq!(got(&[memo(2, "다", 7)], &[2]), Some(memo(2, "다", 0)));
        // 남은 글이 원본에 없거나 차례가 다르면 어느 것이 남았는지 모른다.
        assert_eq!(got(&[memo(1, "라", 7), memo(2, "다", 7)], &[1, 2]), None);
        assert_eq!(got(&[memo(1, "나", 7), memo(1, "나", 7), memo(2, "다", 7)], &[1, 1, 2]), None);
    }
}
