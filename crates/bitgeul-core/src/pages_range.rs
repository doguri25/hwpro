//! 쪽 범위 글(`"1-3,5,8-"`)을 쪽 번호 목록으로 읽는다(첫 바퀴 B1). PDF 내보내기와 인쇄가 함께 쓴다.
//!
//! 사람이 쓰는 번호는 1부터다. 돌려주는 목록은 **0부터**인 쪽 번호(`page_svg`·rhwp와 같은 셈)이고,
//! 작은 것부터 겹침 없이 늘어선다(`"3,1-2,2"` → `[0, 1, 2]`).
//!
//! 받는 꼴(조각은 쉼표로 나누고, 앞뒤 공백은 무시한다):
//! - `"5"` 한 쪽, `"1-3"` 닫힌 범위, `"8-"` 8쪽부터 끝까지, `"-3"` 처음부터 3쪽까지.
//! - 빈 글(공백만 있어도)은 모든 쪽.
//!
//! 0쪽, 문서 쪽 수를 넘는 번호, 거꾸로 된 범위(`"3-1"`), 빈 조각(`"1,,2"`), 숫자가 아닌 글은 모두 `PAGE_RANGE`.
//! 쪽이 하나도 없는 문서도 `PAGE_RANGE`다(내보낼 쪽이 없다).

use crate::protocol::ErrorCode;

/// 쪽 범위 글을 0부터인 쪽 번호 목록(오름차순, 겹침 없음)으로 읽는다. `page_count`는 문서의 쪽 수.
pub fn parse(s: &str, page_count: u32) -> Result<Vec<u32>, ErrorCode> {
    if page_count == 0 {
        return Err(ErrorCode::PageRange);
    }
    let s = s.trim();
    if s.is_empty() {
        return Ok((0..page_count).collect());
    }
    let mut picked = vec![false; page_count as usize];
    for part in s.split(',') {
        let (first, last) = part_bounds(part.trim(), page_count)?;
        for p in first..=last {
            picked[(p - 1) as usize] = true;
        }
    }
    Ok(picked.iter().enumerate().filter(|(_, on)| **on).map(|(i, _)| i as u32).collect())
}

/// 조각 하나의 (처음, 끝) — 1부터, 둘 다 포함.
fn part_bounds(part: &str, page_count: u32) -> Result<(u32, u32), ErrorCode> {
    let (first, last) = match part.split_once('-') {
        Some((a, b)) => {
            let a = a.trim();
            let b = b.trim();
            if a.is_empty() && b.is_empty() {
                return Err(ErrorCode::PageRange);
            }
            let first = if a.is_empty() { 1 } else { number(a)? };
            let last = if b.is_empty() { page_count } else { number(b)? };
            (first, last)
        }
        None => {
            let n = number(part)?;
            (n, n)
        }
    };
    if first == 0 || first > last || last > page_count {
        return Err(ErrorCode::PageRange);
    }
    Ok((first, last))
}

/// 숫자만으로 된 글(부호·공백 없음). 너무 큰 수도 범위 밖이라 `PAGE_RANGE`.
fn number(s: &str) -> Result<u32, ErrorCode> {
    if s.is_empty() || !s.bytes().all(|b| b.is_ascii_digit()) {
        return Err(ErrorCode::PageRange);
    }
    s.parse().map_err(|_| ErrorCode::PageRange)
}
