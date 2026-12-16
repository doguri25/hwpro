//! hwpx 단위 안 세 갈래 병합(M3a). T1은 자리만 만든다(T7이 채운다).

use super::locks::{InnerUnit, UnitAt};
use super::{PreserveError, PreserveOptions};

/// O 단위·기준의 Inner·R1 단위(`Fixer::fix`로 O 꼴로 고친 것) → 병합한 단위 XML. 마디 규칙을 못 따르면 `InnerConflict`.
pub(crate) fn merge_unit(
    _o: &str,
    _inner: &InnerUnit,
    _r1: &str,
    at: UnitAt<'_>,
    _opt: &PreserveOptions,
) -> Result<String, PreserveError> {
    Err(PreserveError::InnerConflict { section: at.section, why: "아직" })
}
