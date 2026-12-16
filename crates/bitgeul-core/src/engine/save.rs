//! 저장용 내보내기(문서 작업 스레드에서 부른다). 병합·검증·쓰기는 저장 스레드 몫이다.
//!
//! 병합 기준(`PreserveBase`)은 첫 고침 때 `ensure_base`가 만들어 `save_slot`에 둔다. 고치지 않고 저장하면
//! 여기서 만든다(지금 문서가 곧 원본 상태다).
//! 조합 중(`is_composing()`)이면 임시 글이 저장되지 않도록 거절한다(`EDIT_FAILED`, 세부 "composing").
//! hwp 내보내기(R1)는 기준보다 뒤에 덧붙은 꼬리 모양 가운데 쓰이지 않는 것을 잠시 뗀 문서로 한다(M3d,
//! `preserve::shape_use::TrimGuard`). 내보낸 뒤 도로 붙이므로 살아 있는 모형·되돌리기 기록은 그대로다.

use std::sync::Arc;

use super::error::EngineError;
use super::journal::EditJournal;
use super::DocEngine;
use crate::preserve::shape_use::TrimGuard;
use crate::preserve::{format_expect, picture_walk, text_walk, FormatExpect, PictureHash, PreserveBase};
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
    /// 검증용 그림 지문(`preserve::picture_walk`).
    pub pictures: Vec<PictureHash>,
    /// 검증용 글자·문단 모양 값(`preserve::format_expect`: 문단마다 한 줄과 범위 밖 참조 수).
    pub shapes: FormatExpect,
    pub format: DocFormat,
}

/// 문서가 저장 사이에 들고 있는 것.
#[derive(Debug, Default)]
pub(crate) struct SaveSlot {
    base: Option<Arc<PreserveBase>>,
}

impl SaveSlot {
    pub(crate) fn base(&self) -> Option<Arc<PreserveBase>> {
        self.base.clone()
    }

    pub(crate) fn set_base(&mut self, base: Arc<PreserveBase>) {
        self.base = Some(base);
    }
}

impl DocEngine {
    /// R1·지도·글을 담은 저장 한 벌. 처음이면 R0'로 병합 기준을 만든다.
    pub fn export_for_save(&mut self) -> Result<SaveSnapshot, EngineError> {
        self.ensure_editable()?;
        if self.is_composing() {
            return Err(EngineError::edit_failed("composing"));
        }
        let base = match self.save_slot.base() {
            Some(b) => b,
            None => {
                // 아직 고치지 않았으면 지금 문서가 곧 원본 상태다. 기준을 지금 만든다.
                let base = Arc::new(self.build_base()?);
                self.save_slot.set_base(base.clone());
                base
            }
        };
        let r1 = {
            // 꼬리를 뗀 동안만 내보낸다(놓을 때 되붙는다, 실패해도).
            let doc = TrimGuard::new(&mut self.core, base.o_counts.as_ref());
            match self.format {
                DocFormat::Hwpx => doc.export_hwpx_native(),
                _ => doc.export_hwp_native(),
            }
        }
        .map_err(|e| EngineError::edit_failed(format!("저장 내보내기: {e}")))?;
        Ok(SaveSnapshot {
            revision: self.revision,
            base,
            r1,
            journal: self.journal.clone(),
            text: text_walk(&self.core),
            pictures: picture_walk(&self.core),
            shapes: format_expect(&self.core),
            format: self.format,
        })
    }
}
