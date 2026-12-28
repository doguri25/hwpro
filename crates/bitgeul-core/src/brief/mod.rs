//! 받은 공문에서 뽑는 것(`/공문`). 통신 없는 순수 함수만 둔다.

mod date;
mod due;
mod judge;
mod table;
#[cfg(test)]
mod table_tests;
#[cfg(test)]
mod tests;
mod words;

pub use due::{Cell, Due, Para};

/// 문서의 문단에서 기한을 찾는다.
pub fn find(paras: &[Para<'_>]) -> Vec<Due> {
    // 규칙은 고른 글자로 본다. 글자 수가 그대로라 자리는 받은 글의 것이다.
    let plain: Vec<String> = paras.iter().map(|p| p.text.chars().map(evened).collect()).collect();
    let even: Vec<Para<'_>> = paras.iter().zip(&plain).map(|(p, text)| Para { text, cell: p.cell }).collect();
    let mut out = due::find(&even);
    table::prune(&even, &mut out);
    // 날짜 글은 적힌 대로 보인다(빈칸만 고른다).
    for d in &mut out {
        let written = paras[d.para].text.chars().skip(d.range.start as usize).take(d.range.len());
        let written: String = written.map(|c| if c.is_whitespace() || c.is_control() { ' ' } else { c }).collect();
        d.text = written.trim().to_string();
    }
    out
}

/// 줄 나눔·탭이 아닌 빈칸은 모두 빈칸으로, 전각 숫자는 숫자로.
fn evened(c: char) -> char {
    match c {
        '\n' | '\t' => c,
        '０'..='９' => char::from(b'0' + (u32::from(c) - u32::from('０')) as u8),
        _ if c.is_whitespace() => ' ',
        _ => c,
    }
}
