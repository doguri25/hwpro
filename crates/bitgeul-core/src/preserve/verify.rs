//! 보존 저장본 검증(조사 2.6): 보존본이 열린다 / 보존본 쪽 수 = R1을 다시 연 쪽 수 / 문단 글 = 지금 문서.
//!
//! 다시 열기는 메모리를 문서 하나만큼 더 쓰므로 앱 전체에서 한 번에 하나(`VERIFY_SLOT`)만 하고,
//! 보존본을 열어 재고 닫은 뒤 R1을 연다(둘을 같이 들지 않는다).
//! 그림은 수와 참조 바이트의 SHA-256을 `picture_walk` 순서로 견준다(M3c T6).

use std::sync::Mutex;
use std::time::Instant;

use sha2::{Digest, Sha256};

use rhwp::document_core::DocumentCore;
use rhwp::model::bin_data::BinDataContent;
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
    /// `index`번째 그림(`picture_walk` 순서)의 바이트 해시가 다름. 그림 수가 다르면 짧은 쪽 길이.
    Pictures { index: usize },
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

/// 그림 하나의 지문: 참조한 묶음 바이트의 SHA-256. 묶음을 찾지 못하면 `None`.
pub type PictureHash = Option<[u8; 32]>;

/// 본문·표 칸(재귀) 문단의 `Control::Picture`마다 지문을 `text_walk`와 같은 순서로. 도형 안 그림은 세지 않는다.
pub fn picture_walk(core: &DocumentCore) -> Vec<PictureHash> {
    let doc = core.document();
    let mut out = Vec::new();
    for section in &doc.sections {
        for para in &section.paragraphs {
            pictures_in_para(&doc.bin_data_content, para, &mut out);
        }
    }
    out
}

fn pictures_in_para(contents: &[BinDataContent], para: &Paragraph, out: &mut Vec<PictureHash>) {
    for control in &para.controls {
        match control {
            Control::Picture(pic) => out.push(picture_hash(contents, pic.image_attr.bin_data_id)),
            Control::Table(table) => {
                for cell in &table.cells {
                    for p in &cell.paragraphs {
                        pictures_in_para(contents, p, out);
                    }
                }
            }
            _ => {}
        }
    }
}

/// rhwp `model::bin_data::content_index`와 같은 규칙: 먼저 1부터의 순번, 없으면 저장 id.
fn picture_hash(contents: &[BinDataContent], id: u16) -> PictureHash {
    let index = usize::from(id.checked_sub(1)?);
    let content = contents.get(index).or_else(|| contents.iter().find(|c| c.id == id))?;
    Some(Sha256::digest(content.data.load_shared()).into())
}

/// 바이트를 rhwp로 연다. 열지 못하거나 패닉하면 `None`.
fn open(bytes: &[u8]) -> Option<DocumentCore> {
    std::panic::catch_unwind(|| DocumentCore::from_bytes(bytes)).ok()?.ok()
}

/// `VERIFY_SLOT`을 잡고 보존본 → R1 순서로 하나씩 열고 닫는다.
pub fn verify(
    preserved: &[u8],
    r1: &[u8],
    expected: &[String],
    expected_pictures: &[PictureHash],
) -> Result<VerifyReport, VerifyFailure> {
    let _slot = VERIFY_SLOT.lock().unwrap_or_else(|p| p.into_inner());
    let t = Instant::now();
    let page_count = {
        let core = open(preserved).ok_or(VerifyFailure::DoesNotOpen)?;
        let got = text_walk(&core);
        if let Some(index) = first_mismatch(&got, expected) {
            return Err(VerifyFailure::Text { index });
        }
        if let Some(index) = first_mismatch(&picture_walk(&core), expected_pictures) {
            return Err(VerifyFailure::Pictures { index });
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

fn first_mismatch<T: PartialEq>(got: &[T], want: &[T]) -> Option<usize> {
    if let Some(i) = got.iter().zip(want).position(|(a, b)| a != b) {
        return Some(i);
    }
    (got.len() != want.len()).then(|| got.len().min(want.len()))
}
