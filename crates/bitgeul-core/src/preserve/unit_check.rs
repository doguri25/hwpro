//! 병합본의 단위 검사 `verify_units`(M3a). T1은 자리만 만든다(T8이 채운다).

use super::{PreserveBase, VerifyFailure};
use crate::engine::journal::EditJournal;

/// 병합본의 단위 검사(파일을 쓰기 전에 부른다). `unit`은 R1(=병합본) 단위 순번.
pub fn verify_units(
    _base: &PreserveBase,
    _merged: &[u8],
    _r1: &[u8],
    _journal: &EditJournal,
) -> Result<(), VerifyFailure> {
    Ok(())
}
