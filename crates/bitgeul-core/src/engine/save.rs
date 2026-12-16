//! 저장용 내보내기(문서 작업 스레드에서 부른다). 병합·검증·쓰기는 저장 스레드 몫이다.
//!
//! 처음 저장할 때 R0' 바이트(`self.r0`)로 `PreserveBase`(단위 해시)를 만들어 `save_slot`에 두고 바이트는 버린다.
//! `self.r0_captured`는 건드리지 않는다(R0'를 다시 만들지 않게 하는 표시).
//! 조합 중(`is_composing()`)이면 임시 글이 저장되지 않도록 거절한다(`EDIT_FAILED`, 세부 "composing").

use std::sync::Arc;

use super::error::EngineError;
use super::journal::EditJournal;
use super::DocEngine;
use crate::preserve::{text_walk, BaseFormat, PreserveBase};
use crate::protocol::DocFormat;

/// 저장 스레드로 넘기는 한 벌.
#[derive(Debug, Clone)]
pub struct SaveSnapshot {
    pub revision: u64,
    pub base: Arc<PreserveBase>,
    /// 지금 문서를 rhwp로 내보낸 것(R1).
    pub r1: Vec<u8>,
    pub journal: EditJournal,
    /// 검증용 문단 글(`preserve::text_walk`).
    pub text: Vec<String>,
    pub format: DocFormat,
}

/// 문서가 저장 사이에 들고 있는 것.
#[derive(Debug, Default)]
pub(crate) struct SaveSlot {
    base: Option<Arc<PreserveBase>>,
}

impl DocEngine {
    /// R1·지도·글을 담은 저장 한 벌. 처음이면 R0'로 병합 기준을 만든다.
    pub fn export_for_save(&mut self) -> Result<SaveSnapshot, EngineError> {
        self.ensure_editable()?;
        if self.is_composing() {
            return Err(EngineError::edit_failed("composing"));
        }
        let base_format = match self.format {
            DocFormat::Hwp => BaseFormat::Hwp,
            DocFormat::Hwpx => BaseFormat::Hwpx,
            DocFormat::Hwp3 | DocFormat::Hml => return Err(EngineError::not_editable()),
        };
        let base = match &self.save_slot.base {
            Some(b) => b.clone(),
            None => {
                // 아직 고치지 않았으면 지금 문서가 곧 원본 상태다. R0'를 지금 만든다.
                self.ensure_r0()?;
                let r0 = self
                    .r0
                    .as_deref()
                    .ok_or_else(|| EngineError::edit_failed("저장 기준: R0'가 없음"))?;
                let base = PreserveBase::capture(base_format, self.original.clone(), r0)
                    .map_err(|e| EngineError::edit_failed(format!("저장 기준 만들기: {e}")))?;
                let base = Arc::new(base);
                // 기준을 만든 뒤에만 R0' 바이트를 버린다(실패하면 다음 저장에서 다시 해 본다).
                self.r0 = None;
                self.save_slot.base = Some(base.clone());
                base
            }
        };
        let r1 = match self.format {
            DocFormat::Hwpx => self.core.export_hwpx_native(),
            _ => self.core.export_hwp_native(),
        }
        .map_err(|e| EngineError::edit_failed(format!("저장 내보내기: {e}")))?;
        Ok(SaveSnapshot {
            revision: self.revision,
            base,
            r1,
            journal: self.journal.clone(),
            text: text_walk(&self.core),
            format: self.format,
        })
    }
}
