//! 조합 칸(문서 안 임시 글). T2는 자리만 만들고 T6가 채운다.
//!
//! 이 파일의 `impl DocEngine` 메서드는 `DocEngine`의 공개 API다(시그니처는 계획서 그대로).
//! T6가 쓸 `DocEngine` 도구(engine/mod.rs): `ensure_editable()`, `ensure_r0()`, `begin_batch()`,
//! `end_batch()`, `after_change()`, `edit_result(caret)`, 필드 `composition`.
//! 약속: `apply`·`undo`·`redo`는 시작할 때 `clear_composition()`을 부른다(이미 연결됨).
//! 임시 글은 되돌리기 기록·편집 지도에 넣지 않는다(`journal.touch`도 하지 않는다).

use super::error::EngineError;
use super::DocEngine;
use crate::protocol::{EditResult, TextPos};

/// 문서에 들어가 있는 임시 글: `at`부터 `len`글자(스칼라).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Composition {
    pub at: TextPos,
    pub len: u32,
}

impl DocEngine {
    /// 조합 중 글을 문서에 임시로 넣는다(`""`이면 조합 취소). 위치는 임시 글이 없는 문서 기준(T6).
    pub fn compose(&mut self, at: &TextPos, text: &str) -> Result<EditResult, EngineError> {
        self.ensure_editable()?;
        let _ = (at, text);
        Err(EngineError::unsupported())
    }

    /// 임시 글이 있으면 지운다(배치 하나, `after_change`). 지웠으면 true(T6).
    pub fn clear_composition(&mut self) -> Result<bool, EngineError> {
        if self.composition.is_none() {
            return Ok(false);
        }
        Err(EngineError::unsupported())
    }

    pub fn is_composing(&self) -> bool {
        self.composition.is_some()
    }
}
