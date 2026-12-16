//! 보존 저장본 검증(조사 2.6): 보존본이 열린다 / 보존본 쪽 수 = R1을 다시 연 쪽 수 / 문단 글 = 지금 문서.
//!
//! 다시 열기는 메모리를 문서 하나만큼 더 쓰므로 앱 전체에서 한 번에 하나(`VERIFY_SLOT`)만 하고,
//! 보존본을 열어 재고 닫은 뒤 R1을 연다(둘을 같이 들지 않는다).

use std::sync::Mutex;
use std::time::Instant;

use rhwp::document_core::DocumentCore;
use rhwp::model::control::Control;
use rhwp::model::paragraph::Paragraph;

/// 검증용 다시 열기 자리. 앱 전체에서 하나.
pub static VERIFY_SLOT: Mutex<()> = Mutex::new(());

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VerifyReport {
    /// 보존본을 다시 연 쪽 수.
    pub page_count: u32,
    /// R1을 다시 연 쪽 수.
    pub r1_page_count: u32,
    /// 검증에 든 시간(자리 기다림 제외).
    pub ms: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VerifyFailure {
    /// 보존본(또는 비교용 R1)을 rhwp가 열지 못함.
    DoesNotOpen,
    PageCount { preserved: u32, r1: u32 },
    /// `index`번째 글(`text_walk` 순서)이 다름. 글 수가 다르면 짧은 쪽 길이.
    Text { index: usize },
    /// 병합한 단위의 나무 모양이 R1과 다름, hwp LIST_HEADER 문단 수 ≠ 실제 수, 레코드 level 열이 틀림.
    Structure { section: u32, unit: u32 },
    /// 고친 곳 밖의 바이트가 O와 다름(허용 필드·줄 배치 말고), 또는 잠긴 단위가 O가 아님.
    Outside { section: u32, unit: u32 },
}

pub use super::unit_check::verify_units;

/// 최상위 문단 글, 그 문단의 표 칸 글(재귀)을 문서 순서로.
pub fn text_walk(core: &DocumentCore) -> Vec<String> {
    let mut out = Vec::new();
    for section in &core.document().sections {
        for para in &section.paragraphs {
            walk_para(para, &mut out);
        }
    }
    out
}

fn walk_para(para: &Paragraph, out: &mut Vec<String>) {
    out.push(para.text.clone());
    for control in &para.controls {
        if let Control::Table(table) = control {
            for cell in &table.cells {
                for p in &cell.paragraphs {
                    walk_para(p, out);
                }
            }
        }
    }
}

/// 바이트를 rhwp로 연다. 열지 못하거나 패닉하면 `None`.
fn open(bytes: &[u8]) -> Option<DocumentCore> {
    std::panic::catch_unwind(|| DocumentCore::from_bytes(bytes)).ok()?.ok()
}

/// `VERIFY_SLOT`을 잡고 보존본 → R1 순서로 하나씩 열고 닫는다.
pub fn verify(preserved: &[u8], r1: &[u8], expected: &[String]) -> Result<VerifyReport, VerifyFailure> {
    let _slot = VERIFY_SLOT.lock().unwrap_or_else(|p| p.into_inner());
    let t = Instant::now();
    let page_count = {
        let core = open(preserved).ok_or(VerifyFailure::DoesNotOpen)?;
        let got = text_walk(&core);
        if let Some(index) = first_mismatch(&got, expected) {
            return Err(VerifyFailure::Text { index });
        }
        core.page_count()
    };
    let r1_page_count = open(r1).ok_or(VerifyFailure::DoesNotOpen)?.page_count();
    if page_count != r1_page_count {
        return Err(VerifyFailure::PageCount { preserved: page_count, r1: r1_page_count });
    }
    let ms = t.elapsed().as_millis().min(u32::MAX as u128) as u32;
    Ok(VerifyReport { page_count, r1_page_count, ms })
}

fn first_mismatch(got: &[String], want: &[String]) -> Option<usize> {
    if let Some(i) = got.iter().zip(want).position(|(a, b)| a != b) {
        return Some(i);
    }
    (got.len() != want.len()).then(|| got.len().min(want.len()))
}
