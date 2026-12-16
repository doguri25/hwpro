//! hwp 단위 안 세 갈래 병합(M3a). T1은 자리만 만든다(T6이 채운다).

use super::locks::{InnerUnit, UnitAt};
use super::{PreserveError, PreserveOptions};

/// O 단위·기준의 Inner·R1 단위 → 병합한 단위 바이트. 마디 규칙을 못 따르면 `InnerConflict`.
pub(crate) fn merge_unit(
    _o: &[u8],
    _inner: &InnerUnit,
    _r1: &[u8],
    at: UnitAt<'_>,
    _opt: &PreserveOptions,
) -> Result<Vec<u8>, PreserveError> {
    Err(PreserveError::InnerConflict { section: at.section, why: "아직" })
}
