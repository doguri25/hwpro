//! 저장용 내보내기(문서 작업 스레드에서 부른다). 병합·검증·쓰기는 저장 스레드 몫이다.
//!
//! 병합 기준(`PreserveBase`)은 첫 고침 때 `ensure_base`가 만들어 `save_slot`에 둔다. 고치지 않고 저장하면
//! 여기서 만든다(지금 문서가 곧 원본 상태다).
//! 조합 중(`is_composing()`)이면 임시 글이 저장되지 않도록 거절한다(`EDIT_FAILED`, 세부 "composing").
//! hwp 내보내기(R1)는 기준보다 뒤에 덧붙은 꼬리 모양 가운데 쓰이지 않는 것을 잠시 뗀 문서로 한다(M3d,
//! `preserve::shape_use::TrimGuard`). 내보낸 뒤 도로 붙이므로 살아 있는 모형·되돌리기 기록은 그대로다.
//!
//! 저장본의 미리보기(글과 첫 쪽의 그림)는 규칙 "미리보기"(`preserve/preview.rs`)로 갈아 쓴다. 1·2쪽이 받은 때와 같은지는 기준을 만들 때 그린 쪽과
//! 견주어 안다. 미리보기는 저장을 막지 않는다.

use std::fmt;
use std::ops::{Deref, DerefMut};
use std::sync::Arc;

use rhwp::model::bin_data::BinDataType;
use rhwp::DocumentCore;
use sha2::{Digest, Sha256};

use super::error::EngineError;
use super::journal::EditJournal;
use super::page_lines::{self, PerPage};
use super::slot::{GuideLooks, LinesOut, Spelled};
use super::DocEngine;
use crate::preserve::preview::{self, Drawn};
use crate::preserve::shape_use::TrimGuard;
use crate::preserve::{
    self, format_expect, picture_walk, text_walk, BaseFormat, FirstPage, FormatExpect, PictureHash, PreserveBase, PreserveError, PreserveOptions,
    VerifyFailure, VerifyReport,
};
use crate::protocol::{DocFormat, SaveReason};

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
    /// 미리보기에 그릴 첫 쪽. 시험 저장(`export_for_trial`)이면 모른다.
    pub first: FirstPage,
    /// 미리보기에 적을 글(`preview::text_of`).
    opening: String,
    drawn: Drawn,
}

/// 저장이 이 한 벌을 거절한 까닭.
#[derive(Debug)]
pub enum Refusal {
    /// 병합이 거절했다.
    Merge(PreserveError),
    /// 병합본의 단위 검사에 걸렸다(파일을 쓰기 전).
    Units(VerifyFailure),
    /// 병합본을 다시 열어 견주니 화면과 달랐다.
    Saved(VerifyFailure),
}

impl Refusal {
    pub fn reason(&self) -> SaveReason {
        match self {
            Refusal::Merge(_) => SaveReason::MergeFailed,
            Refusal::Units(_) | Refusal::Saved(_) => SaveReason::VerifyFailed,
        }
    }
}

impl fmt::Display for Refusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Refusal::Merge(e) => write!(f, "{e}"),
            Refusal::Units(e) => write!(f, "병합본 단위 검사 실패: {e:?}"),
            Refusal::Saved(e) => write!(f, "저장본 검증 실패: {e:?}"),
        }
    }
}

/// 저장이 하는 일 가운데 파일을 만지지 않는 두 단계. 저장 스레드와, 용지를 바꾼 뒤의 시험 저장(`page_fit`)이 함께 쓴다.
impl SaveSnapshot {
    /// [`Self::body`]의 미리보기를 지금 문서의 것으로 간 것. 그림은 그리지 않는다: 1·2쪽이 받은 때와 같으면 받은 그림이고 아니면 흰 그림이다.
    pub fn merged(&self) -> Result<Vec<u8>, Refusal> {
        self.previewed(None)
    }

    /// `merged`와 같고, 지금 첫 쪽을 그려 넣는다(한 장에 0.1초쯤). 파일로 쓸 것에 쓴다.
    pub fn merged_and_drawn(&self) -> Result<Vec<u8>, Refusal> {
        self.previewed(Some(&self.drawn))
    }

    fn previewed(&self, drawn: Option<&Drawn>) -> Result<Vec<u8>, Refusal> {
        let body = self.body()?;
        if body == self.base.orig[..] {
            return Ok(body);
        }
        // 한/글은 빈 누름틀의 안내문도 적는다. 그것은 저장본을 읽어야 보인다.
        let opening = self.shapes.layout.slots.is_empty().then_some(self.opening.as_str());
        Ok(with_preview(self.base.format, body, opening, &self.first, drawn))
    }

    /// 병합하고 단위 검사까지 한 병합본. 단위 검사는 단위 안 병합이 고친 곳 밖을 건드리지 않았는지 한 번 더 본다.
    ///
    /// "없던 줄" 규칙(`preserve/hwp.rs`): 줄 배치가 없던 문단에 rhwp가 잰 줄이 생겼고, 그대로는 다시 연 쪽 수가 화면과 다르면 그 줄을 뺀
    /// 것을 쓴다. 뺀 것도 `check`를 지나야 쓰고, 아니면 예전 것을 돌려준다(부른 쪽의 `check`가 예전 까닭으로 거절한다).
    pub(crate) fn body(&self) -> Result<Vec<u8>, Refusal> {
        let (bytes, report) =
            preserve::merge(&self.base, &self.r1, &self.journal, &PreserveOptions::default()).map_err(Refusal::Merge)?;
        preserve::verify_units(&self.base, &bytes, &self.r1, &self.journal).map_err(Refusal::Units)?;
        if report.new_lines > 0 {
            let judged = self.judge(&bytes, |_| {});
            let refused = matches!(judged, Err(Refusal::Saved(VerifyFailure::PageCount { .. })));
            if refused || judged.is_ok_and(|r| r.by_lines) {
                // 줄만 달라 받을 수 있는 것보다 쪽 수까지 맞는 것이 낫다.
                let better = |bare: &Vec<u8>| self.judge(bare, |_| {}).is_ok_and(|r| refused || !r.by_lines);
                return Ok(self.without_new_lines().filter(better).unwrap_or(bytes));
            }
        }
        Ok(bytes)
    }

    /// 줄 배치가 없던 문단에 생긴 줄을 뺀 병합본. 단위 검사까지 지난 것만 준다.
    fn without_new_lines(&self) -> Option<Vec<u8>> {
        let opt = PreserveOptions { drop_new_lines: true, ..PreserveOptions::default() };
        let (bytes, _) = preserve::merge(&self.base, &self.r1, &self.journal, &opt).ok()?;
        preserve::verify_bare_units(&self.base, &bytes, &self.r1, &self.journal).ok()?;
        Some(bytes)
    }

    /// 병합본 `bytes`(저장은 파일에서 다시 읽은 것)를 다시 열어 이 한 벌의 화면과 견준다.
    pub fn check(&self, bytes: &[u8]) -> Result<(), Refusal> {
        self.check_with(bytes, |_| {})
    }

    /// `check`와 같고, 다시 연 병합본을 `look`에도 보인다(`preserve::verify_with`).
    pub(crate) fn check_with(&self, bytes: &[u8], look: impl FnOnce(&mut DocumentCore)) -> Result<(), Refusal> {
        self.judge(bytes, look).map(drop)
    }

    fn judge(&self, bytes: &[u8], look: impl FnOnce(&mut DocumentCore)) -> Result<VerifyReport, Refusal> {
        let received = |pages: &[u32]| preserve::received_sections(&self.base, bytes, &self.r1, pages);
        preserve::verify_with(bytes, &self.r1, &self.text, &self.pictures, &self.shapes, received, look)
            .map_err(Refusal::Saved)
    }
}

/// 묶음 `body`의 미리보기를 글 `opening`과 첫 쪽 `first`로 갈고 확인한 것(규칙 "미리보기"). `drawn`이 없으면 그림을 그리지 않는다.
///
/// 미리보기는 저장을 막지 않는다. 확인을 지나지 못하면 글을 묶음에서 읽어 다시 만들고, 다음에는 글을 비우고, 다음에는 그림도 흰 그림으로 한다.
/// 그것도 안 되면 이미 확인된 `body`를 그대로 쓴다.
pub(crate) fn with_preview(format: BaseFormat, body: Vec<u8>, opening: Option<&str>, first: &FirstPage, drawn: Option<&Drawn>) -> Vec<u8> {
    let renew = |text: &str, first: &FirstPage| match preview::renew(format, &body, text, first, drawn).map_err(Refusal::Merge)? {
        Some((new, same)) => preserve::verify_preview(format, &body, &new, same).map(|_| Some(new)).map_err(Refusal::Units),
        None => Ok(None),
    };
    let done = opening
        .and_then(|t| renew(t, first).ok())
        .or_else(|| preview::opening_in(&body).and_then(|t| renew(&t, first).ok()))
        .or_else(|| renew(preview::BLANK, first).ok())
        .map_or_else(|| renew(preview::BLANK, &FirstPage::default()), Ok);
    match done {
        Ok(new) => new.unwrap_or(body),
        Err(e) => {
            eprintln!("빛글: 미리보기를 갈지 못해 받은 그대로 저장함: {e}");
            body
        }
    }
}

/// 문서가 저장 사이에 들고 있는 것.
#[derive(Debug, Default)]
pub(crate) struct SaveSlot {
    base: Option<Arc<PreserveBase>>,
    /// 받은 문서의 1쪽과 2쪽(SVG의 해시). 하나라도 그리지 못했으면 비었다.
    pub(super) first: Vec<[u8; 32]>,
    drawn: Drawn,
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
    /// 저장 한 벌. 처음이면 R0'로 병합 기준을 만든다.
    pub fn export_for_save(&mut self) -> Result<SaveSnapshot, EngineError> {
        let mut snap = self.export_for_trial()?;
        let was = self.save_slot.first.clone();
        let same = !was.is_empty()
            && was.len() == self.pages.len().min(2)
            && (0..).zip(&was).all(|(page, hash)| self.render_svg(page).is_ok_and(|svg| look_hash(&svg) == *hash));
        snap.first = FirstPage { svg: self.render_svg(0).ok(), same };
        Ok(snap)
    }

    /// R1·지도·글을 담은 저장 한 벌. 첫 쪽은 보지 않는다: 파일로 쓰지 않고 저장해 볼 때([`SaveSnapshot::body`]) 쓴다.
    pub(crate) fn export_for_trial(&mut self) -> Result<SaveSnapshot, EngineError> {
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
        // 검증이 견줄 걷기까지 안내문의 모양을 되살린 채로 뜬다.
        let mut core = GuideLooks::new(&mut self.core, &self.guides);
        let r1 = {
            // hwp는 rhwp 줄 배치 표지도(`TagsHidden`), 꼬리도 내보내는 동안만 뗀다(놓을 때 되붙는다, 실패해도).
            // 안내문을 담은 문단의 줄 배치도 그동안만 빼고(`LinesOut`), hwpx에서는 안내문을 글로 넣어 둔다(`Spelled`).
            let mut lines = LinesOut::new(&mut core);
            // 세로 자리는 쪽마다 다시 시작하게 적는다.
            let mut paged = PerPage::new(&mut lines, |s, sec| page_lines::rewinds(&self.journal, s, sec));
            let mut spelled = Spelled::new(&mut paged, self.format);
            let mut hidden = TagsHidden::new(&mut spelled, self.format == DocFormat::Hwp);
            let doc = TrimGuard::new(&mut hidden, base.o_counts.as_ref());
            match self.format {
                DocFormat::Hwpx => preserve::export_hwpx(&doc),
                _ => doc.export_hwp_native(),
            }
        }
        .map_err(|e| EngineError::edit_failed(format!("저장 내보내기: {e}")))?;
        let mut shapes = format_expect(&core);
        shapes.layout.expect_look(&mut core, self.journal.refolded_sections());
        Ok(SaveSnapshot {
            revision: self.revision,
            base,
            r1,
            journal: core.journal(&self.journal),
            text: text_walk(&core),
            pictures: picture_walk(&core),
            shapes,
            format: self.format,
            first: FirstPage::default(),
            opening: preview::text_of(core.document()),
            drawn: self.save_slot.drawn.clone(),
        })
    }
}

pub(super) fn look_hash(svg: &str) -> [u8; 32] {
    Sha256::digest(svg.as_bytes()).into()
}

/// rhwp 줄 배치 표지 스트림 이름(rhwp `model/line_seg_tags.rs`의 `HWP_STREAM`).
pub(super) const LINE_SEG_TAGS: &str = "/RhwpLineSegTags";

/// 내보내는 동안 모형의 추가 스트림에서 rhwp 줄 배치 표지와, 새 그림과 이름이 같은 주인 없는 그림 스트림을 떼어 두는 보호자. 놓을 때 제자리에 되붙인다(실패·패닉에도).
/// 표지가 없으면(한/글이 쓴 문서) 아무것도 하지 않는다.
///
/// 까닭: rhwp는 원본 구역 바이트(raw)가 남아 있고 이 표지가 그 바이트를 인증하는 구역을 "rhwp가 줄 캐시를 가진
/// 구역"으로 보고(`owns_section_line_cache`), 내보낼 때 그 구역 표 칸 줄 배치를 지금 글자 크기로 다시 재서 raw 대신
/// 모형으로 다시 쓴다(rhwp `export_hwp_native`의 `managed_line_cache_updates`). R0'(`base::capture_r0`)는 raw를 뗀
/// 채로 내보내 이 갱신을 타지 않으므로, 손대지 않은 구역(또는 되돌리기로 raw가 되살아난 구역)에서 R0'와 R1의 칸 줄
/// 배치가 달라지고 병합이 R1 줄 배치를 이식해 받은 바이트와 달라졌다. 표지를 뗀 동안에는 그런 구역이 raw 그대로 나가
/// O와 같고(병합이 건너뜀), 고친 구역(raw 없음)은 원래도 이 갱신을 타지 않으므로 R1이 그대로다.
/// 표지가 없으면 `document_mut`도 부르지 않는다(미뤄 둔 칸 줄 자리를 정리하는 부수 효과가 있어, 한/글이 쓴 문서의
/// 지금 저장 결과를 바이트 하나 바꾸지 않으려고).
///
/// 그림을 지우고 저장한 hwp를 다시 열면 그 그림의 스트림이 추가 스트림에 있고, rhwp는 새 그림에 같은 번호를 준다. 둘 다 있으면 rhwp가 추가 스트림을 나중에
/// 써서 새 그림이 지운 그림으로 저장된다.
struct TagsHidden<'a> {
    core: &'a mut DocumentCore,
    /// (원래 자리, 스트림).
    tags: Vec<(usize, (String, Vec<u8>))>,
}

impl<'a> TagsHidden<'a> {
    fn new(core: &'a mut DocumentCore, hide: bool) -> TagsHidden<'a> {
        let mut tags = Vec::new();
        let doc = core.document();
        let bins = doc.doc_info.bin_data_list.iter().filter(|b| hide && !matches!(b.data_type, BinDataType::Link));
        let bins: Vec<String> = bins.map(|b| format!("/BinData/BIN{:04X}.{}", b.storage_id, b.extension.as_deref().unwrap_or("dat"))).collect();
        let out = |n: &str| n == LINE_SEG_TAGS || n.starts_with("/BinData/") && bins.iter().any(|b| b.eq_ignore_ascii_case(n));
        if hide && doc.extra_streams.iter().any(|(n, _)| out(n)) {
            let streams = &mut core.document_mut().extra_streams;
            let mut i = 0;
            while i < streams.len() {
                if out(&streams[i].0) {
                    tags.push((i + tags.len(), streams.remove(i)));
                } else {
                    i += 1;
                }
            }
        }
        TagsHidden { core, tags }
    }
}

impl Deref for TagsHidden<'_> {
    type Target = DocumentCore;

    fn deref(&self) -> &DocumentCore {
        self.core
    }
}

impl DerefMut for TagsHidden<'_> {
    fn deref_mut(&mut self) -> &mut DocumentCore {
        self.core
    }
}

impl Drop for TagsHidden<'_> {
    fn drop(&mut self) {
        if self.tags.is_empty() {
            return;
        }
        let streams = &mut self.core.document_mut().extra_streams;
        for (at, s) in self.tags.drain(..) {
            streams.insert(at.min(streams.len()), s);
        }
    }
}
