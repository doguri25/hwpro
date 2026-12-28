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
    let mut out = due::find(paras);
    table::prune(paras, &mut out);
    out
}
