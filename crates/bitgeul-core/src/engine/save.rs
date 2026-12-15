//! 저장용 내보내기. T2는 자리만 만들고 T7이 채운다.
//!
//! T7이 할 일: `SaveSnapshot`에 `pub base: Arc<preserve::PreserveBase>`를 더하고, `export_for_save`에서
//! 처음이면 `self.r0.take()`(R0' 바이트)로 `PreserveBase`를 만들어 `self.save_slot`에 두고(바이트는 버림),
//! R1(`export_hwp_native`/`export_hwpx_native`)·`self.journal.clone()`·`text_walk`를 담는다.
//! 조합 중(`is_composing()`)이면 `EngineError::edit_failed("composing")`.
//! `self.r0_captured`는 건드리지 않는다(R0'를 다시 만들지 않게 하는 표시).

use super::error::EngineError;
use super::journal::EditJournal;
use super::DocEngine;
use crate::protocol::DocFormat;

/// 저장 스레드로 넘기는 한 벌.
#[derive(Debug, Clone)]
pub struct SaveSnapshot {
    pub revision: u64,
    pub r1: Vec<u8>,
    pub journal: EditJournal,
    pub text: Vec<String>,
    pub format: DocFormat,
}

/// 문서가 저장 사이에 들고 있는 것(T7이 `PreserveBase` 등을 넣는다).
#[derive(Debug, Default)]
pub(crate) struct SaveSlot {}

impl DocEngine {
    pub fn export_for_save(&mut self) -> Result<SaveSnapshot, EngineError> {
        let _ = &self.save_slot;
        Err(EngineError::unsupported())
    }
}
