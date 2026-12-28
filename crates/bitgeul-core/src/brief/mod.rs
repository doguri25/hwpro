//! 받은 공문에서 뽑는 것(`/공문`). 통신 없는 순수 함수만 둔다.

mod date;
mod due;
mod judge;
mod table;
#[cfg(test)]
mod tests;
mod words;

pub use due::{find, Cell, Due, Para};
