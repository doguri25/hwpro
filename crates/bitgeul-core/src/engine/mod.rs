//! rhwp `DocumentCore`를 감싼 문서 엔진. 한 문서, 한 스레드에서 쓴다
//! (`DocumentCore`는 Send이지만 Sync가 아니다). 스레드·취소·패닉 격리는 `session`(T5)이 맡는다.
//!
//! M2 편집(계획서 "편집 모형"): `apply`가 요청 하나를 rhwp 배치 하나(조판 1회)로 실행하고,
//! 문서가 바뀔 때마다 `after_change`가 수정 번호를 올리고 쪽 캐시를 버리고 쪽 정보를 다시 모은다.
//! 파일 나눔: `edit.rs` 본문 명령, `cell.rs` 칸 명령(T3), `caret.rs` 커서·선택(T4),
//! `slot.rs` 누름틀, `seam.rs` 이어 넣을 자리와 여러 줄 넣기, `history.rs` 되돌리기(T5), `look.rs` 글이 아닌 문단 값 지키기, `left_marks.rs` 나눌 때 남는 표시 옮기기, `compose.rs` 조합 칸(T6), `save.rs` 저장 내보내기(T7),
//! `journal.rs` 편집 지도, `base.rs` 원본 기준 R0'.

pub(crate) mod anchor;
pub(crate) mod bare;
pub(crate) mod bare_links;
pub(crate) mod bare_lists;
mod band;
mod base;
mod blanks;
mod boxes;
mod brush;
pub(crate) mod build;
mod build_table;
pub mod cache;
pub mod caret;
pub(crate) mod cell;
pub(crate) mod caption;
mod cell_frames;
/// 공문 표기 검사(두 번째 바퀴 K1).
mod check;
mod clash;
mod compose;
pub(crate) mod crop;
mod cut_slot;
mod control_shift;
mod deco;
pub(crate) mod edit;
mod dues;
mod endnote_lines;
mod ends;
mod erase;
pub mod error;
mod far_ends;
mod flow;
pub mod find;
pub(crate) mod format;
pub mod history;
mod gap;
pub(crate) mod grid;
mod graft;
mod held;
mod hold;
mod host_row;
pub mod journal;
mod left_marks;
mod lift;
mod like_saved;
mod link;
pub(crate) mod lists;
mod look;
pub(crate) mod looks;
pub(crate) mod marks;
pub(crate) mod md_table;
pub(crate) mod md_pic;
mod memo;
mod memo_change;
mod memo_make;
pub(crate) mod note_make;
pub(crate) mod page_break;
pub(crate) mod page_lines;
mod page_fit;
pub(crate) mod page_number;
pub(crate) mod page_setup;
pub mod pages;
/// PDF 만들기(첫 바퀴 B1).
pub mod pdf;
pub(crate) mod para_text;
mod pens;
pub(crate) mod picture;
pub(crate) mod place;
mod quick;
mod renote;
mod rich;
pub mod picture_store;
pub(crate) mod pictures;
pub(crate) mod table;
pub(crate) mod table_query;
mod toc;
pub mod save;
mod seam;
pub(crate) mod seen;
pub(crate) mod slot;
mod spill;
mod slot_mark;
mod slot_tour;
pub mod style;
mod swap;
mod tall;
mod walk;
mod weigh;
pub(crate) mod format_state;
/// 머리말·꼬리말·각주의 글 자리(두 번째 바퀴 N5·N6).
pub(crate) mod zone;
mod zone_edit;
mod zone_make;
mod zone_trial;

use std::borrow::Cow;
use std::collections::VecDeque;
use std::fmt;
use std::sync::Arc;

use rhwp::model::raw_provenance::SectionSeal;
use rhwp::renderer::render_tree::PageRenderTree;
use rhwp::{DocumentCore, HwpError};

pub use brush::Brush;
pub use rich::Rich;
pub use table::clip::Cells;
#[cfg(any(test, feature = "testkit"))]
#[doc(hidden)]
pub use cache::CacheStats;
pub use build::{BuildBlock, ParaKind, ParaLink};
pub use build_table::{BuildCell, BuildTable};
pub(crate) use build_table::{Columns, Wide};
pub(crate) use build::{Extras, ListPlace};
pub(crate) use format::block_target;
pub(crate) use toc::precheck as toc_precheck;
pub use cache::{RhwpCacheBudget, SvgCache};
#[cfg(feature = "testkit")]
#[doc(hidden)]
pub use check::check_document_for_test;
#[cfg(feature = "testkit")]
#[doc(hidden)]
pub use dues::dues_for_test;
#[cfg(feature = "testkit")]
#[doc(hidden)]
pub use edit::{AppliedView, PieceView, UndoView};
pub use error::{classify_open_error, precheck_format, EngineError};
#[cfg(feature = "testkit")]
#[doc(hidden)]
pub use format::set_font_addable_for_test;
#[cfg(feature = "testkit")]
#[doc(hidden)]
pub use flow::flow_runs_for_test;
use host_row::{Before, Watch};
pub use journal::{EditJournal, JournalSnapshot, NoteKind};
#[cfg(feature = "testkit")]
pub(crate) use zone_make::{into_field, open_slot};
pub use pages::parse_page_info;
pub use save::SaveSnapshot;
pub(crate) use slot::Spelled;

use crate::preserve::{self, BaseFormat, CaptureOptions, ModelShape, Need, PreserveBase, PreserveError, PreserveOptions, UnitLock};
use crate::protocol::{
    Caret, CaretRect, CaretSpot, CharProps, DocFormat, EditCmd, EditResult, Editability, ErrorCode, NotEditableReason, PageBox,
    PageNumberState, ParaProps, PicInfo, TextPos,
};
use crate::redraw;
use edit::Applied;
use journal::{Hold, Origin};

/// 배포용 HWP5 문서를 보기로 열지(정할 것 U1). 사용자 답이 오기 전까지 PRD대로 열지 않는다.
pub const ALLOW_DISTRIBUTION_VIEW: bool = false;

/// 쪽 SVG 하나의 상한(32MiB). 넘으면 캐시에 넣지 않고 `RenderFailed`(정할 것 C7, 표본 최대 24.6MB).
pub const MAX_PAGE_SVG_BYTES: usize = 32 * 1024 * 1024;

/// hwpx 문서를 고칠 수 있는가(T10b에서 켬). 끄면 hwpx는 다시 `HWPX_NOT_READY`로 보기만 된다(끄는 스위치).
pub const HWPX_EDITABLE: bool = true;

/// 단위 안 병합(M3a). 끄면 M2와 같다(rhwp가 다르게 쓰는 단위는 통째로 잠김). T11 관문을 통과하면 true.
pub const INNER_UNITS: bool = true;
/// ② 개체를 품은 최상위 문단 글(T9에서 켬. `INNER_UNITS`가 켜졌을 때만 뜻이 있다).
pub const INNER_TOP_TEXT: bool = true;
/// ③ hwp 확장 컨트롤 덧붙은 값. T10 자기 관문을 통과하면 true.
pub const INNER_EXT_PAYLOAD: bool = true;

/// 기준을 만들 때 쓰는 선택지(위 세 상수).
pub fn capture_options() -> CaptureOptions {
    CaptureOptions { inner: INNER_UNITS, top_text: INNER_TOP_TEXT, ext_payload: INNER_EXT_PAYLOAD }
}

/// 다 한 문서를 보고 받을지 정하는 것(`DocEngine::apply_judged`).
pub(crate) type Judge<'a> = dyn Fn(&DocEngine) -> Result<(), EngineError> + 'a;

pub struct DocEngine {
    core: DocumentCore,
    format: DocFormat,
    pages: Vec<PageBox>,
    /// 구역마다 마지막 쪽의 번호(`carry_numbers`).
    section_ends: Vec<u32>,
    svg: SvgCache,
    budget: RhwpCacheBudget,
    svg_cap: usize,
    /// `trim_caches`가 불린 횟수(시험에서 읽는다).
    trims: u32,
    /// 받은 원본 바이트(저장의 보존 병합 O, 보관함). 열린 동안 들고 있는다.
    original: Arc<[u8]>,
    editability: Editability,
    /// 수정 번호. 열 때 0, 문서가 바뀔 때마다 +1(`after_change`).
    revision: u64,
    journal: EditJournal,
    /// 기준을 만들 때 쓰는 선택지(`capture_options()`. 시험이 `set_capture_options_for_test`로 바꾼다).
    capture_opts: CaptureOptions,
    /// 시험용: 기준을 만들 때 쓴 R0' 바이트(`keep_r0_for_test`를 불렀을 때만 남긴다. 제품에서는 늘 버린다).
    #[cfg(feature = "testkit")]
    r0: Option<Vec<u8>>,
    #[cfg(feature = "testkit")]
    keep_r0: bool,
    /// 시험용: 잠김 검사를 건너뛴다(저장 병합의 이중 안전을 시험한다).
    #[cfg(feature = "testkit")]
    skip_locks: bool,
    history: history::UndoStack,
    composition: Option<compose::Composition>,
    save_slot: save::SaveSlot,
    /// 고치기 전의 줄과 표(`page_fit`). 기준을 만들 때 적는다.
    before: page_fit::Before,
    /// 받은 누름틀 문단의 글자 모양 구간(저장할 때 안내문의 모양을 되살린다).
    guides: slot::ReceivedLooks,
    /// 화면에 옮겨 둔 표 높이(`page_fit` 머리 3)와, 그것을 도로 놓고 아직 다시 짜지 않았는가.
    adopted: Vec<page_fit::Adopted>,
    heights_released: bool,
    /// 받은 파일의 구역마다의 봉인과, 고치기 묶음을 시작할 때 원본 바이트가 남아 있던 구역 수(`begin_batch`).
    seals: Option<Vec<Option<SectionSeal>>>,
    raw_sections: usize,
    /// 시험용: 다음 `apply`에서 명령 n개를 실행한 뒤 실패를 흉내 낸다.
    #[cfg(feature = "testkit")]
    fail_after: Option<usize>,
    /// 시험 고리: 다음 "저장본의 쪽 수" 견줌의 답(다름 또는 내보내기 실패, 한 번만).
    #[cfg(feature = "testkit")]
    other_pages: Option<Result<bool, EngineError>>,
    /// 시험용: 마지막 `apply`가 실행한 명령(할 일 없는 명령 제외).
    #[cfg(feature = "testkit")]
    last_applied: Vec<AppliedView>,
    /// 찾기의 쪽 길잡이 표(수정 번호마다 한 번 만든다, `find.rs`).
    page_index: find::PageIndex,
    /// 그림 표(M3c). 올린 그림 바이트를 이름(SHA-256)으로 둔다. 엔진과 함께 버린다.
    pictures: picture_store::PictureStore,
    /// `doc_catalog` 결과 캐시(수정 번호마다 한 번 계산한다, `format_state.rs`).
    catalog: format_state::CatalogCache,
    /// 머리말·꼬리말에 들어온 쪽(`caret/zone.rs`). 본문·칸의 자리를 물으면 비운다.
    zone_page: Option<u32>,
    /// 마지막으로 누른 자리나 옮겨 가 선 접힌 줄의 처음과 그 네모(그때의 판). 접힌 곳은 앞줄의 끝이자 뒷줄의 처음이라 자리만으로는 줄을 모른다.
    seat: Option<(u64, TextPos, CaretRect)>,
    /// 쪽을 그릴 때 베끼는 표가 있는가(`copies_tables`)와 그 답을 찾은 수정 번호.
    copies: Option<(u64, bool)>,
    /// 쪽을 버리지 않고 다시 볼 수 있는 것(`redraw::Kept`). 베끼는 표가 있는 문서에서만 쓴다.
    kept: redraw::Kept,
    /// 마크다운 문서의 원문 블록마다의 목록 자리(W2, `build.rs`). ODT는 비어 있고 한컴 문서는 None이다.
    lists: Option<Vec<ListPlace>>,
    /// 마크다운 문서인가(표의 첫 줄을 머리로 칠한다).
    markdown: bool,
    /// 받은 모양을 입힌 표(ODT)의 원본 칸마다의 모양(`looks.rs`). 최상위 문단의 원본 번호로 찾는다.
    seeds: looks::Seeds,
    /// 받은 문서의 모양을 입혔다(ODT).
    looked: bool,
    /// 취소선과 형광펜을 주기 전의 모양 구간(`deco.rs`).
    undecorated: deco::Seen,
}

impl fmt::Debug for DocEngine {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("DocEngine")
            .field("format", &self.format)
            .field("pages", &self.pages.len())
            .field("svg_cache_bytes", &self.svg.bytes())
            .field("revision", &self.revision)
            .field("editability", &self.editability)
            .finish_non_exhaustive()
    }
}

impl DocEngine {
    /// 바이트를 빌려 연다. 원본을 들고 있어야 하므로 한 번 복사해 `open_owned`를 부른다.
    pub fn open(bytes: &[u8]) -> Result<DocEngine, EngineError> {
        Self::open_owned(Arc::from(bytes))
    }

    /// 형식 판별 → `preserve::open_core`(조판·쪽 나눔까지) → 배포용 판정 → 쪽 정보 전부 수집.
    /// 오래 걸릴 수 있다(큰 문서는 수십 초). 취소 수단은 없다. 원본 바이트(`bytes`)를 들고 있는다.
    pub fn open_owned(bytes: Arc<[u8]>) -> Result<DocEngine, EngineError> {
        let detected = rhwp::parser::detect_format(&bytes);
        let format = error::format_from_detected(detected)
            .map_err(|code| EngineError::new(code, format!("형식 판별: {detected:?}")))?;

        let mut core = preserve::open_core(&bytes)
            .map_err(|e| EngineError::new(classify_open_error(detected, &e), e.to_string()))?;

        let distribution = core.document().header.distribution;
        if distribution && !ALLOW_DISTRIBUTION_VIEW {
            return Err(EngineError::new(ErrorCode::Distribution, "배포용 HWP5 문서"));
        }

        if format == DocFormat::Hwp {
            caption::pin(&mut core);
        }
        let (pages, section_ends) = collect_pages(&core)
            .map_err(|e| EngineError::new(ErrorCode::Corrupt, e.detail))?;
        let section_count = core.document().sections.len();
        let bare = core.document().sections.iter().map(|s| format == DocFormat::Hwpx && s.paragraphs.iter().all(|p| p.line_segs.is_empty()));
        let bare: Vec<bool> = bare.collect();
        let cells = core.document().sections.iter().zip(&bare).map(|(s, bare)| *bare && page_fit::cells_are_bare(&s.paragraphs));
        let cells = cells.collect();
        let journal = EditJournal::new(section_count).of(format).with_bare(bare, cells);
        let snapshot_cap = history::snapshot_cap(weigh::copy_of(core.document()));

        Ok(DocEngine {
            guides: slot::ReceivedLooks::of(&core),
            core,
            format,
            pages,
            section_ends,
            svg: SvgCache::default(),
            budget: RhwpCacheBudget::default(),
            svg_cap: MAX_PAGE_SVG_BYTES,
            trims: 0,
            editability: editability_of(format, distribution, &bytes),
            original: bytes,
            revision: 0,
            journal,
            capture_opts: capture_options(),
            #[cfg(feature = "testkit")]
            r0: None,
            #[cfg(feature = "testkit")]
            keep_r0: false,
            #[cfg(feature = "testkit")]
            skip_locks: false,
            history: history::UndoStack::with_snapshot_cap(snapshot_cap),
            composition: None,
            save_slot: save::SaveSlot::default(),
            before: page_fit::Before::default(),
            adopted: Vec::new(),
            heights_released: false,
            seals: None,
            raw_sections: 0,
            #[cfg(feature = "testkit")]
            fail_after: None,
            #[cfg(feature = "testkit")]
            other_pages: None,
            #[cfg(feature = "testkit")]
            last_applied: Vec::new(),
            page_index: find::PageIndex::default(),
            pictures: picture_store::PictureStore::default(),
            catalog: format_state::CatalogCache::default(),
            zone_page: None,
            seat: None,
            copies: None,
            kept: redraw::Kept::default(),
            lists: None,
            markdown: false,
            seeds: looks::Seeds::default(),
            looked: false,
            undecorated: deco::Seen::default(),
        })
    }

    pub fn format(&self) -> DocFormat {
        self.format
    }

    pub fn page_count(&self) -> u32 {
        self.pages.len() as u32
    }

    pub fn pages(&self) -> &[PageBox] {
        &self.pages
    }

    /// 쪽 SVG. SvgCache에 있으면 그것을, 없으면 rhwp로 그린다.
    /// rhwp로 새로 그린 쪽이 한도(24)를 넘으면 그린 **뒤** 캐시를 비운다(방금 그린 쪽은 다시 넣는다).
    pub fn render_svg(&mut self, page: u32) -> Result<Arc<str>, EngineError> {
        if page >= self.page_count() {
            return Err(EngineError::new(
                ErrorCode::PageOutOfRange,
                format!("{page}쪽 요청, 전체 {}쪽", self.page_count()),
            ));
        }
        if let Some(svg) = self.svg.get(page) {
            return Ok(svg);
        }

        let rendered = self.look(Some(page), |e| e.core.render_page_svg_native(page).map(|svg| slot_mark::settle(&e.core, page, svg)));
        self.kept.mark(page);
        let rendered = rendered.map_err(|e| {
            let code = match e {
                HwpError::PageOutOfRange(_) => ErrorCode::PageOutOfRange,
                _ => ErrorCode::RenderFailed,
            };
            EngineError::new(code, e.to_string())
        })?;
        let over_budget = self.budget.note_render(page);

        if rendered.len() > self.svg_cap {
            if over_budget {
                self.trim_caches();
            }
            return Err(EngineError::new(
                ErrorCode::RenderFailed,
                format!("{page}쪽 SVG {}B가 상한 {}B를 넘음", rendered.len(), self.svg_cap),
            ));
        }

        let svg: Arc<str> = Arc::from(rendered);
        if over_budget {
            self.trim_caches();
        }
        self.svg.put(page, svg.clone());
        Ok(svg)
    }

    /// 쪽 SVG의 크기를 가리지 않는다. 화면에 보내지 않고 견주기만 할 때 쓴다(`crate::convert`).
    pub(crate) fn uncap_svg(&mut self) {
        self.svg_cap = usize::MAX;
    }

    /// 쪽을 새로 그리기 직전에 부른다(`redraw::settle`). 베끼는 표가 있는지는 고친 뒤 한 번만 훑어 찾는다.
    fn settle(&mut self) {
        if self.copies_tables() {
            redraw::forget(&mut self.core);
            self.kept.forgot();
        }
    }

    /// 쪽을 그려 찾는 물음 하나. `page`는 그 물음이 볼 하나뿐인 쪽이다(모르거나 여럿이거나, 나무를 새로 짓는 길이면 None). 그 쪽의 나무가
    /// 남아 있으면 버리지 않고 묻고, 그래도 쪽을 새로 지었으면 그 답은 쓰지 않고 버린 뒤 다시 묻는다.
    fn look<T>(&mut self, page: Option<u32>, ask: impl Fn(&mut DocEngine) -> T) -> T {
        if page.is_some() && self.kept.page() == page {
            let answer = ask(self);
            if self.kept.page() == page {
                return answer;
            }
        }
        self.settle();
        ask(self)
    }

    /// 쪽 `page`의 개체 목록 JSON(`get_page_control_layout_native`). 표 목록과 그림 목록이 함께 쓴다.
    fn page_layout(&mut self, page: u32) -> Option<Arc<str>> {
        if page >= self.core.page_count() {
            return None;
        }
        if let Some(layout) = self.kept.layout(page) {
            return Some(layout);
        }
        let layout: Arc<str> = self.look(Some(page), |e| e.core.get_page_control_layout_native(page).ok())?.into();
        self.kept.mark(page);
        if self.copies_tables() {
            self.kept.put_layout(page, layout.clone());
        }
        Some(layout)
    }

    /// `pages` 가운데 나무가 남은 쪽의 개체 목록을 먼저 읽어 둔다. 다른 쪽을 그리면 그 나무는 사라진다.
    fn read_kept_layout(&mut self, pages: &[u32]) {
        if let Some(page) = self.kept.page().filter(|p| pages.contains(p)) {
            self.page_layout(page);
        }
    }

    /// 쪽 `page`의 그림 나무. 한 쪽 안에서 끄는 동안에는 한 번만 짓는다.
    fn page_tree(&mut self, page: u32) -> Option<Arc<PageRenderTree>> {
        if let Some(tree) = self.kept.tree(page) {
            return Some(tree);
        }
        self.settle();
        let tree = Arc::new(self.core.build_page_render_tree(page).ok()?);
        if self.copies_tables() {
            self.kept.put_tree(page, tree.clone());
        }
        Some(tree)
    }

    /// `redraw::copies_tables`의 답. 수정 번호와 함께 기억하고, 묶음을 시작하면 잊는다(수정 번호는 묶음이 끝난 뒤에 오른다).
    pub(crate) fn copies_tables(&mut self) -> bool {
        let known = self.copies.filter(|(at, _)| *at == self.revision).map(|(_, copies)| copies);
        let copies = known.unwrap_or_else(|| redraw::copies_tables(self.core.document()));
        self.copies = Some((self.revision, copies));
        copies
    }

    /// rhwp 쪽 캐시 비우기 + (리눅스 glibc) `malloc_trim(0)` + SvgCache 비우기.
    pub fn trim_caches(&mut self) {
        // 출력은 바뀌지 않음(시험 trim_keeps_output_identical).
        redraw::forget(&mut self.core);
        self.kept.clear();
        self.svg.clear();
        self.budget.reset();
        self.trims = self.trims.saturating_add(1);
        release_freed_memory();
    }

    /// 시험용: 캐시 상태. 다듬기가 일어났는지, 캐시에 남은 양이 한도 이하인지 읽는다.
    #[cfg(any(test, feature = "testkit"))]
    #[doc(hidden)]
    pub fn cache_stats(&self) -> CacheStats {
        CacheStats {
            trims: self.trims,
            svg_pages: self.svg.len(),
            svg_bytes: self.svg.bytes(),
            rendered_since_trim: self.budget.rendered_len(),
        }
    }

    /// 시험용: 쪽 SVG 상한을 낮춘다. 이미 담아 둔 SVG는 버린다.
    #[cfg(any(test, feature = "testkit"))]
    pub fn set_svg_cap_for_test(&mut self, bytes: usize) {
        self.svg_cap = bytes;
        self.svg.clear();
    }

    // ---- M2 편집 ----

    /// 화면 문서를 hwpx로 내보낸다(마크다운과 odt를 다른 형식으로 저장할 때). 문서는 그대로다.
    pub(crate) fn export_shown(&mut self) -> Result<Vec<u8>, EngineError> {
        preserve::export_hwpx(&Spelled::new(&mut self.core, DocFormat::Hwpx)).map_err(|e| EngineError::new(ErrorCode::ConvertFailed, format!("내보내기: {e}")))
    }

    /// 받은 원본 바이트.
    pub fn original(&self) -> &Arc<[u8]> {
        &self.original
    }

    /// 지금 문서의 모형(읽기만).
    pub(crate) fn core_ref(&self) -> &DocumentCore {
        &self.core
    }

    pub fn editability(&self) -> Editability {
        self.editability
    }

    /// 수정 번호. 열 때 0, 문서가 바뀔 때마다 +1. `page_svg`의 `rev`와 같은 수.
    pub fn revision(&self) -> u64 {
        self.revision
    }

    /// 편집 지도(저장의 보존 병합이 쓴다).
    pub fn journal(&self) -> &EditJournal {
        &self.journal
    }

    /// 그림 바이트를 그림 표에 올린다(M3c). 고칠 수 없는 문서면 `NOT_EDITABLE`, 아니면 내용으로 가려 담는다.
    /// 올린 뒤 그림 표를 고른다(되돌리기 기록이 가리키는 이름 + 가장 최근 8개).
    pub fn put_picture(&mut self, bytes: Vec<u8>) -> Result<PicInfo, EngineError> {
        self.ensure_editable()?;
        let info = self
            .pictures
            .put(bytes)
            .map_err(|code| EngineError::new(code, "그림 올리기"))?;
        self.pictures.retain(self.history.picture_names());
        Ok(info)
    }

    /// 시험용: 그림 표의 이름들(오래된 것부터).
    #[cfg(feature = "testkit")]
    #[doc(hidden)]
    pub fn picture_store_names_for_test(&self) -> Vec<crate::protocol::PicName> {
        self.pictures.names()
    }

    /// 편집 요청 하나를 rhwp 배치 하나로 실행한다(계획서 "편집 모형").
    ///
    /// 순서: 고칠 수 있는지 → 조합 칸 비우기 → 문서를 보지 않는 검사(모든 명령) + 첫 명령 위치 검사 →
    /// (모두 할 일 없는 명령이면 여기서 그대로 답함) → 병합 기준 없으면 만들기(`ensure_base`) → `begin_batch` →
    /// 명령마다 [위치 검사(둘째부터) → 잠김 검사 → 실행] → `end_batch` → 되돌리기 기록 → `after_change` → 결과 커서.
    /// 잠긴 문단을 건드리는 명령은 `PART_LOCKED`(중간이면 앞 명령을 되돌린다). 모양 명령만 여럿이면 잠긴 것은 건너뛰고 `skipped`로
    /// 센다(모두 잠겼을 때만 `PART_LOCKED`).
    /// 뒤 명령의 위치는 앞 명령 결과 위에서 해석되므로 둘째 명령부터는 실행 직전에 검사한다.
    /// 중간에 실패하면 실행한 명령을 거꾸로 되돌리고 `end_batch` 뒤 그 오류(`BAD_POSITION`·`EDIT_FAILED`)로 답한다.
    /// 결과의 `doc_id`는 비어 있다(문서 관리자가 채운다).
    pub fn apply(&mut self, cmds: &[EditCmd], now_ms: u64) -> Result<EditResult, EngineError> {
        self.apply_held(cmds, None, now_ms)
    }

    /// `apply`와 같다. `spot`(화면의 커서)이 있으면 커서를 지키는 묶음이다(`held.rs`): 결과 커서가 고친 자리가 아니라 그 커서가 있던
    /// 글 자리이고(`EditResult.held_caret`), 이 묶음의 되돌리기와 다시 하기도 그렇게 답한다.
    pub fn apply_held(&mut self, cmds: &[EditCmd], spot: Option<&CaretSpot>, now_ms: u64) -> Result<EditResult, EngineError> {
        self.apply_judged(cmds, spot, now_ms, None)
    }

    /// `apply_held`와 같다. `judge`가 있으면 다 한 문서를 보이고, 거절하면 되돌린 뒤 그 까닭을 낸다(원문을 따로 지키는 문서).
    pub(crate) fn apply_judged(
        &mut self,
        cmds: &[EditCmd],
        spot: Option<&CaretSpot>,
        now_ms: u64,
        judge: Option<&Judge>,
    ) -> Result<EditResult, EngineError> {
        self.ensure_editable()?;
        let stamped = memo_make::stamp(cmds, now_ms);
        let cmds = stamped.as_ref().map_or(cmds, std::slice::from_ref);
        let Some(first) = cmds.first() else {
            return Err(EngineError::bad_position());
        };
        // 그림 명령은 혼자 온다(그림 명령 하나 = 되돌리기 한 번). 원문을 따로 지키는 문서에서만 그림이나 새 표를 둘 문단을 만드는 명령이 앞에
        // 온다(`session/md_pics.rs`, `session/odt_blocks.rs`).
        let made_room = |c: &EditCmd| matches!(c, EditCmd::SplitParagraph { .. } | EditCmd::SetBlockKind { .. });
        let roomed = self.journal.sourced()
            && cmds.split_last().is_some_and(|(l, rest)| matches!(l, EditCmd::InsertPicture { .. } | EditCmd::TableCreate { .. }) && rest.iter().all(made_room));
        if cmds.len() > 1 && !roomed && cmds.iter().any(picture::is_picture_cmd) {
            return Err(EngineError::bad_position());
        }
        // 표 명령도 혼자 온다(M3e). 다른 명령과 섞이거나 둘이 오면 `BAD_ARGS`.
        if cmds.len() > 1 && !roomed && cmds.iter().any(table::is_table_cmd) {
            return Err(EngineError::new(ErrorCode::BadArgs, "표 명령은 혼자 와야 함"));
        }
        // 쪽 번호도 혼자 온다(N2): 놓을 문단을 지금 쪽 나눔으로 고르는데, 묶음 안에서는 앞 명령의 쪽 나눔이 아직 없다.
        if cmds.len() > 1 && cmds.iter().any(|c| matches!(c, EditCmd::SetPageNumber { .. })) {
            return Err(EngineError::new(ErrorCode::BadArgs, "쪽 번호 명령은 혼자 와야 함"));
        }
        if cmds.iter().any(|c| matches!(c, EditCmd::MakeToc { .. })) {
            let [EditCmd::MakeToc { at, depth, refresh }] = cmds else {
                return Err(EngineError::new(ErrorCode::BadArgs, "차례 명령은 혼자 와야 함"));
            };
            return self.make_toc(at, *depth, *refresh, now_ms);
        }
        if cmds.len() > 1 && cmds.iter().any(zone_make::is_arrange) {
            return Err(EngineError::new(ErrorCode::BadArgs, "머리말·꼬리말 만들기·지우기·홀짝·감추기는 혼자 와야 함"));
        }
        if cmds.len() > 1 && cmds.iter().any(note_make::is_note_cmd) {
            return Err(EngineError::new(ErrorCode::BadArgs, "각주·미주 넣기·지우기는 혼자 와야 함"));
        }
        if cmds.len() > 1 && cmds.iter().any(|c| matches!(c, EditCmd::AddMemo { .. }) || memo_change::is_change(c)) {
            return Err(EngineError::new(ErrorCode::BadArgs, "메모 명령은 혼자 와야 함"));
        }
        if cmds.len() > 1 && cmds.iter().any(anchor::is_anchor) {
            return Err(EngineError::new(ErrorCode::BadArgs, "링크와 책갈피 명령은 혼자 와야 함"));
        }
        for cmd in cmds {
            edit::precheck(cmd)?;
        }
        if let Some(EditCmd::InsertPicture { name, .. }) = cmds.last() {
            if self.pictures.get(name).is_none() {
                return Err(EngineError::new(ErrorCode::BadArgs, "그림 표에 없는 이름"));
            }
        }
        self.clear_composition()?;
        edit::validate(&self.core, first)?;
        if cmds.iter().all(edit::is_noop) {
            for cmd in &cmds[1..] {
                edit::validate(&self.core, cmd)?;
            }
            let last = edit::start_pos(cmds.last().unwrap_or(first));
            let mut r = self.edit_result(last);
            r.picture = picture::target_of(first).cloned();
            return Ok(r);
        }
        let base = self.ensure_base()?;
        if !cmds.iter().all(seam::keeps) {
            self.journal.forget_seam();
        }
        if zone_make::is_arrange(first) {
            return self.arrange(first, &base, now_ms);
        }
        if note_make::is_note_cmd(first) {
            return self.change_note(first, &base, now_ms);
        }
        let memo = match first {
            EditCmd::AddMemo { start, end, .. } => Some((start, self.before_memo(&base, start, end)?)),
            _ => None,
        };
        let changed = if memo_change::is_change(first) { Some((edit::start_pos(first), self.before_change(&base, first)?)) } else { None };
        let anchor = if anchor::is_anchor(first) { Some((edit::start_pos(first), self.before_anchor(&base, first)?)) } else { None };

        let keep_caret = cmds.iter().all(edit::keeps_caret);
        let mut sections: Vec<u32> = cmds.iter().map(|c| edit::start_pos(c).section).collect();
        sections.sort_unstable();
        sections.dedup();
        let mut before = Before::of(&self.core, &self.journal, &self.adopted, &sections, cmds);
        let caret_before = edit::start_pos(first);
        // 새 표·표 지우기는 잠긴 곳이 있는 문서에서 실행 뒤 병합을 돌려 본다(`side_effect_check`). 막히면 이 사본으로
        // 되돌린다(조각 되돌리기는 다른 문단의 부작용을 되살리지 못한다).
        // 용지를 바꾸면 저장과 같은 병합·검증을 해 보고(`page_fit`), 저장할 수 없으면 같은 길로 되돌린다.
        let sets_page = cmds.iter().any(|c| matches!(c, EditCmd::SetPage { .. }));
        let side_snap = (sets_page
            || (matches!(first, EditCmd::TableCreate { .. } | EditCmd::TablePasteNew { .. } | EditCmd::TableDelete { .. } | EditCmd::TableMove { .. })
                && table::create::needs_check(&base)))
        .then(|| (hold::copy(&mut self.core, &self.journal), self.adopted.clone()));

        if let Err(e) = self.begin_batch() {
            if let Some((copy, _)) = side_snap {
                edit::discard_undo(&mut self.core, &copy);
            }
            return Err(e);
        }
        let mut todo: VecDeque<Cow<'_, EditCmd>> = cmds.iter().map(Cow::Borrowed).collect();
        // 앞서 서식까지 붙인 바로 뒤에 넣는 것이면 그 자리의 모양. 고른 글을 지우고 넣는 것도 그렇다.
        let (cut, look) = match first {
            EditCmd::DeleteRange { from, .. } => (1, self.history.look_over(from).cloned()),
            _ => (0, self.history.next_look(&caret_before).cloned()),
        };
        let typed = cmds.get(cut).filter(|c| cut == 0 || matches!(c, EditCmd::InsertText { .. }));
        if let Some(cmd) = look.as_ref().zip(typed).and_then(|(n, c)| n.follow(&self.core, c)) {
            todo.insert(cut + 1, Cow::Owned(cmd));
        }
        self.journal.left_out.clear();
        self.journal.watch = before.watch(&self.core, cmds);
        self.journal.set_plan(hold::plan(&self.core, todo.iter().map(Cow::as_ref)));
        self.journal.redraw_once(cmds.iter().all(deco::only));
        self.journal.set_quick(quick::fits(&self.journal, cmds));
        let was = control_shift::before(&self.core, cmds.iter());
        let mut done: Vec<Applied> = Vec::with_capacity(cmds.len());
        let mut caret = caret_before.clone();
        let mut skipped = 0u32;
        let mut cells = None;
        let mut beside = None;
        let mut shut: Vec<EngineError> = Vec::new();
        // 여러 칸에 입히는 모양 묶음: 통째로 잠긴 칸 하나가 나머지를 막지 않는다.
        let several = cmds.len() > 1 && cmds.iter().all(format::is_format_cmd);
        let mut ran = 0;
        // 서식까지 붙인 것(명령은 `todo`로 옮긴다).
        let mut paste: Option<rich::Paste> = None;
        let mut lines = seam::Lines::default();
        lines.expect(&todo);
        // 안쪽만 열린 표의 칸을 고쳐 번호를 다시 세는가.
        let mut inner_recount = false;
        while let Some(cmd) = todo.pop_front() {
            let step = if matches!(*cmd, EditCmd::PasteRich { .. }) {
                match self.unfold_rich(&cmd, look.as_ref().filter(|_| ran <= cut)) {
                    Ok(mut p) => {
                        p.cmds.drain(..).rev().for_each(|c| todo.push_front(Cow::Owned(c)));
                        self.journal.set_plan(hold::plan(&self.core, todo.iter().map(Cow::as_ref)));
                        lines.expect(&todo);
                        paste = Some(p);
                        continue;
                    }
                    Err(e) => Err(e),
                }
            } else {
                let cmd = lines.next(&self.core, &mut self.journal, cmd, &mut todo, paste.as_mut());
                let looks = format::run_of_looks(&self.core, std::iter::once(&cmd).chain(&todo).map(Cow::as_ref));
                // 화면은 고른 글만 지울 때 그 자리에 빈 넣기를 붙인다. 번호 뒤에 남은 커서는 그대로 번호 뒤다. 다른 자리의 빈 넣기(번호 뒤 Enter)는
                // 새 자리다.
                let goes_on = matches!(&*cmd, EditCmd::InsertText { at, text } | EditCmd::InsertTextAfter { at, text, .. } if text.is_empty() && *at == caret);
                if !goes_on {
                    beside = note_make::before_cut(&self.core, &cmd);
                }
                ran += looks.max(1);
                std::iter::once(&cmd).chain(todo.iter().take(looks.max(1) - 1)).for_each(|c| self.journal.watch.see(&self.core, c));
                if looks > 0 {
                    let run: Vec<_> = std::iter::once(cmd).chain(todo.drain(..looks - 1)).collect();
                    self.exec_looks(ran - looks, &run, &base)
                } else {
                    match self.exec_one(ran - 1, &cmd, &base) {
                        Err(e) if several && e.code == ErrorCode::PartLocked => {
                            skipped += format::targets(&self.core, &cmd).map_or(0, |t| t.len() as u32);
                            shut.push(e);
                            continue;
                        }
                        done => done,
                    }
                }
            };
            match step {
                Ok(step) => {
                    caret = step.caret;
                    skipped += step.skipped;
                    cells = step.cells;
                    shut.extend(step.shut);
                    inner_recount |= !self.journal.recount.is_empty() && step.applied.iter().any(|a| self.edits_inner_cell(&a.forward, &base));
                    if paste.is_some() {
                        step.applied.into_iter().for_each(|a| format::gather(&mut done, a));
                    } else {
                        done.extend(step.applied);
                    }
                }
                Err(e) => {
                    if let Some((copy, _)) = side_snap {
                        edit::discard_undo(&mut self.core, &copy);
                    }
                    let rolled_back = self.roll_back(&done, &before);
                    if let Err(end) = self.end_batch() {
                        eprintln!("빛글: 실패 되돌리기 뒤 배치 끝내기 실패: {}", end.detail);
                    }
                    if !rolled_back {
                        // 문서가 어떤 상태인지 모른다. 화면이 다시 그리도록 수정 번호를 올린다.
                        self.after_change();
                    }
                    return Err(e);
                }
            }
        }
        if let Err(e) = self.end_batch() {
            // 명령은 모두 들어갔다. 조판만 실패한 것이라 기록은 남기고 로그만 한다.
            eprintln!("빛글: 배치 끝내기 실패: {}", e.detail);
        }
        before.spilt = std::mem::take(&mut self.journal.spilt);
        if !self.journal.recount.is_empty() {
            // 남은 번호를 셀 수 없다. 저장이 막힐 번호를 남기지 않는다.
            if let Some((copy, _)) = side_snap {
                edit::discard_undo(&mut self.core, &copy);
            }
            let ours = self.journal.recount.iter().all(|(s, kind)| renote::ours(&self.core, &self.journal, *kind, *s));
            self.take_back(&done, &before);
            return Err(if ours {
                EngineError::not_editable()
            } else {
                EngineError::new(ErrorCode::SideEffectLocked, "뒤 구역의 번호가 셀 수 없는 구역의 마지막 번호에서 이어짐")
            });
        }
        // 안쪽만 열린 표에서 주가 줄면 그 표의 번호 칸 수가 원본과 달라 병합이 번호만 심지 못한다. 남은 칸에 rhwp가 다르게 쓰는 각주나 미주가
        // 있고 그 번호가 받은 것과 다르면 저장이 막히므로, 주가 줄었거나 그런 표의 번호가 바뀌면 병합을 해 보고 막히면 되돌리고 그렇게 말한다.
        if self.renumbered_short_table(&base) || inner_recount {
            if let Err(e) = self.side_effect_check(&base) {
                if let Some((copy, _)) = side_snap {
                    edit::discard_undo(&mut self.core, &copy);
                }
                self.take_back(&done, &before);
                return Err(e);
            }
        }
        if let Some((copy, adopted)) = side_snap {
            let checked = match (done.is_empty(), sets_page) {
                (true, _) => Ok(()),
                (_, true) => self.fit_to_saved(),
                _ => self.side_effect_check(&base),
            };
            if let Err(e) = checked {
                // 실행 전 사본으로 문서를 되돌리고 지도도 되돌린다(번호를 다시 센 뒤 구역까지). 기록·수정 번호·다시 하기 목록은 그대로다.
                for a in &done {
                    edit::discard_undo(&mut self.core, &a.undo);
                }
                let restored = edit::exec_undo(&mut self.core, &mut self.journal, &copy);
                edit::discard_undo(&mut self.core, &copy);
                self.adopted = adopted;
                before.restore(&mut self.core, &mut self.journal);
                self.kept.clear();
                if let Err(r) = restored {
                    eprintln!("빛글: 부작용 막기 되살리기 실패: {}", r.detail);
                    self.after_change();
                }
                return Err(e);
            }
            edit::discard_undo(&mut self.core, &copy);
        }
        if let Some(Err(e)) = judge.filter(|_| !done.is_empty()).map(|judge| judge(self)) {
            self.take_back_copy(&done, &before);
            return Err(e);
        }
        // 쪽 번호·쪽 수는 만들기와 같은 문을 지난다(`zone_trial`).
        if let Some(at) = cmds.iter().find(|c| matches!(c, EditCmd::InsertZoneField { .. })).map(edit::start_pos) {
            if !done.is_empty() && !self.saves_the_same_look(at.section) {
                if !self.roll_back(&done, &before) {
                    self.after_change();
                }
                return Err(EngineError::part_locked(at.section, at.para));
            }
        }
        // 메모는 너비가 없다. 그런데도 글자가 움직였으면 달지 않는다(`memo_make.rs`).
        if let Some((at, _)) = memo.filter(|(_, was)| self.memo_moves(was)) {
            let locked = self.memo_locked(at);
            self.take_back_copy(&done, &before);
            return Err(locked);
        }
        if let Some((at, _)) = anchor.filter(|(_, care)| !done.is_empty() && self.regrets(care)) {
            let locked = self.memo_locked(&at);
            self.take_back_copy(&done, &before);
            return Err(locked);
        }
        if let Some((at, _)) = changed.filter(|(_, trial)| *trial && self.saved_and_opened(|_, _| ()).is_none()) {
            let locked = self.memo_locked(&at);
            self.take_back_copy(&done, &before);
            return Err(locked);
        }

        #[cfg(feature = "testkit")]
        {
            self.last_applied = done.iter().map(Applied::view).collect();
        }
        if shut.len() == ran {
            // 모두 잠겨 아무것도 하지 않았다.
            before.restore(&mut self.core, &mut self.journal);
            self.kept.clear();
            return Err(shut.swap_remove(0));
        }
        // 다른 문서에서 떠 온 서식 가운데 이 문서에 없는 것.
        let mut left_out = std::mem::take(&mut self.journal.left_out);
        let mut leave = |b: &Brush, chars, paras| {
            for left in b.missing(&self.core, chars, paras) {
                if !left_out.contains(&left) {
                    left_out.push(left);
                }
            }
        };
        for cmd in cmds {
            if let EditCmd::PasteFormat { brush: Some(b), .. } = cmd {
                leave(b, true, true);
            }
        }
        for (b, chars) in paste.iter().flat_map(|p| &p.laid) {
            leave(b, *chars, !*chars);
        }
        if done.is_empty() {
            // 실행해 보니 모두 할 일이 없었다(예: 지금 값과 같은 크기만 준 `SetPicture`, 같은 값을 다시 입힌 모양
            // 명령). 문서·지도가 그대로이므로 기록하지 않고 수정 번호도 올리지 않는다(빈 묶음이 되돌리기 한 번을
            // 헛되게 쓰지 않게).
            before.restore(&mut self.core, &mut self.journal);
            self.kept.clear();
            let mut r = self.edit_result(caret);
            r.picture = picture::target_of(first).cloned();
            r.skipped = skipped;
            r.cells = cells;
            r.keep_caret = keep_caret;
            r.left_out = left_out;
            return Ok(r);
        }
        self.journal.settle_seam();
        let after = self.journal.snapshot(&sections);
        let picture = if roomed { done.last() } else { done.first() }.and_then(|a| match (&a.forward, &a.undo) {
            (EditCmd::InsertPicture { .. } | EditCmd::InsertBox { .. }, edit::Undo::PicRestore { inserted: Some(target), .. }) => Some(target.clone()),
            (EditCmd::SetPicture { target, .. } | EditCmd::ShapePicture { target, .. } | EditCmd::PictureCaption { target, .. } | EditCmd::SetBox { target, .. }, _) => Some(target.clone()),
            _ => None,
        });
        let shifts = was.shifts(&self.core);
        let held = spot.map(|s| held::follow(s, done.iter().map(|a| &a.forward), &shifts, false));
        let group = history::Group { items: done, before, after, caret_before, last_ms: now_ms, held: held.is_some(), next: paste.map(|p| p.next), chosen: note_make::chosen_side(cmds), carry: None, starts: Vec::new() };
        self.history.record(&mut self.core, group);
        self.after_change();
        self.part_endnotes(cmds);
        self.pictures.retain(self.history.picture_names());
        if let Some(spot) = held {
            return Ok(EditResult { skipped, shifts, ..self.held_result(spot) });
        }
        if let (Some(EditCmd::InsertPicture { .. }), Some(r)) = (cmds.last(), &picture) {
            if !self.picture_renders(r) {
                // 그 쪽을 그릴 수 없다: 방금 묶음을 되돌리고 다시 하기 목록에서도 뺀다(계획 "그려 보기").
                match self.history_step(false, None, now_ms) {
                    Ok(_) => self.history.drop_redo_top(&mut self.core),
                    Err(e) => eprintln!("빛글: 그릴 수 없는 그림 넣기 되돌리기 실패: {}", e.detail),
                }
                self.pictures.retain(self.history.picture_names());
                return Err(EngineError::new(ErrorCode::PictureUnrenderable, "넣은 그림의 쪽을 그릴 수 없음"));
            }
        }
        let beside = beside.filter(|k| note_make::notes_at(&self.core, &caret).contains(k));
        let mut r = self.edit_result_at(caret, beside);
        r.picture = picture;
        r.skipped = skipped;
        r.cells = cells;
        r.keep_caret = keep_caret;
        r.left_out = left_out;
        r.joined = lines.told();
        r.ran = lines.ran();
        r.shifts = shifts;
        Ok(r)
    }

    /// 명령이 안쪽만 열린 원본 문단의 칸을 고치는가.
    fn edits_inner_cell(&self, cmd: &EditCmd, base: &PreserveBase) -> bool {
        let at = edit::start_pos(cmd);
        match self.journal.origin(at.section, at.para, &[]) {
            Origin::Orig { para, .. } if !at.cell.is_empty() => matches!(base.unit_lock(at.section, para), UnitLock::Inner(_)),
            _ => false,
        }
    }

    /// 이번 배치에 번호가 바뀐 주가, 칸에서 주를 지워 번호 칸 수가 받은 것과 다른 안쪽만 열린 표에 있는가. 적어 둔 것은 비운다.
    fn renumbered_short_table(&mut self, base: &PreserveBase) -> bool {
        std::mem::take(&mut self.journal.renumbered).into_iter().any(|(s, p)| {
            let Origin::Orig { para, .. } = self.journal.origin(s, p, &[]) else { return false };
            let now = self.core.document().sections.get(s as usize).and_then(|x| x.paragraphs.get(p as usize));
            let (Some(now), Some(was)) = (now, base.notes.get(s as usize)) else { return false };
            let short = |kind| note_make::slots_of(now, kind) != was.of(kind).slots(para);
            matches!(base.unit_lock(s, para), UnitLock::Inner(_)) && [NoteKind::Foot, NoteKind::End].into_iter().any(short)
        })
    }

    /// 요청 안의 명령 하나: 위치 검사(둘째부터) → 잠김 검사 → (시험 고리) → 실행.
    /// 모양 명령은 잠긴 문단을 건너뛰고 실행한다(`exec_format`).
    fn exec_one(&mut self, index: usize, cmd: &EditCmd, base: &PreserveBase) -> Result<Step, EngineError> {
        if index > 0 {
            edit::validate(&self.core, cmd)?;
        }
        if format::is_look(cmd) {
            let ready = hold::before(&mut self.core, &mut self.journal, cmd)?;
            let mut step = match cmd {
                EditCmd::PasteFormat { .. } => self.exec_paste(index, cmd, base),
                _ => self.exec_format(index, cmd, base),
            };
            match &mut step {
                Ok(s) => ready.done(&mut self.core, &mut self.journal, &mut s.applied),
                Err(_) => ready.failed(&mut self.core, &mut self.journal),
            }
            return step;
        }
        format::close(&mut self.core, &mut self.journal)?;
        if matches!(cmd, EditCmd::PageBreak { .. }) {
            return self.exec_page_break(index, cmd, base);
        }
        if matches!(cmd, EditCmd::SetPageNumber { .. }) {
            return self.exec_page_number(index, cmd, base);
        }
        if matches!(cmd, EditCmd::SetPage { .. }) {
            return self.exec_page_setup(index, cmd, base);
        }
        self.check_locks(base, cmd)?;
        self.injected_failure(index)?;
        if anchor::idle(&self.core, cmd) {
            return Ok(Step { applied: Vec::new(), caret: edit::start_pos(cmd), skipped: 0, shut: None, cells: None });
        }
        let pictures = &self.pictures;
        let (a, cells) = renote::keeping(&mut self.core, &mut self.journal, cmd, |core, journal| {
            if table::is_table_cmd(cmd) { table::exec_table(core, journal, cmd) } else { Ok((picture::exec_cmd(core, journal, pictures, cmd)?, None)) }
        })?;
        let caret = a.caret.clone();
        let applied = if edit::is_noop(&a.forward) { Vec::new() } else { vec![a] };
        Ok(Step { applied, caret, skipped: 0, shut: None, cells })
    }

    /// 쪽 나누기 하나(N1). 잠긴 문단의 맨 앞이면, 앞 문단이 열려 있을 때 앞 문단 끝에서 나누고 `skipped` 1로 알린다
    /// (`page_break::before_locked`). 기록에는 실제로 한 명령이 남는다. 할 일이 없으면 기록하지 않는다.
    fn exec_page_break(&mut self, index: usize, cmd: &EditCmd, base: &PreserveBase) -> Result<Step, EngineError> {
        let (run, skipped) = match self.check_locks(base, cmd) {
            Ok(()) => (cmd.clone(), 0),
            Err(e) => match page_break::before_locked(&self.core, cmd) {
                Some(prev) if self.check_locks(base, &prev).is_ok() => (prev, 1),
                _ => return Err(e),
            },
        };
        self.injected_failure(index)?;
        let done = page_break::exec(&mut self.core, &mut self.journal, &run)?;
        // 문단을 나눴으면 커서가 다음 문단으로 갔다. 앞에서 지운 글의 자리를 잊어야 돌아와 친 글이 누름틀 안에 든다(Enter와 같다).
        if done.as_ref().is_some_and(|a| a.caret.para != edit::start_pos(&run).para) {
            self.journal.forget_seam();
        }
        Ok(match done {
            Some(a) => Step { caret: a.caret.clone(), applied: vec![a], skipped, shut: None, cells: None },
            None => Step { caret: edit::start_pos(cmd), applied: Vec::new(), skipped: 0, shut: None, cells: None },
        })
    }

    /// 쪽 번호 하나(N2). 고칠 문단이 하나라도 통째로 열려 있지 않거나 놓을 문단이 없으면 `NOT_EDITABLE`(문서는 그대로).
    /// 기록에는 고른 문단이 든 명령이 남아 다시 하기가 같은 문단에 놓는다. 할 일이 없으면 기록하지 않는다.
    fn exec_page_number(&mut self, index: usize, cmd: &EditCmd, base: &PreserveBase) -> Result<Step, EngineError> {
        let mut run = cmd.clone();
        let applied = match page_number::plan(&self.core, cmd)? {
            None => None,
            Some(plan) => {
                let EditCmd::SetPageNumber { section, para, .. } = &mut run else {
                    return Err(EngineError::bad_position());
                };
                if !self.can_set_page_number(base, *section, &plan, para)? {
                    return Err(EngineError::not_editable());
                }
                let section = *section;
                let risky = self.format != DocFormat::Hwpx
                    && plan.paras.iter().chain(para.as_ref()).any(|p| page_number::has_made_lines(&self.core, section, *p));
                self.injected_failure(index)?;
                let before = Before::from(self.journal.snapshot(&[section]));
                let applied = page_number::exec(&mut self.core, &mut self.journal, &run)?;
                // 다르거나 견줄 수 없으면(내보내기 실패) 넣은 것을 되돌리고 답한다.
                let same = if risky { self.saves_the_same_pages() } else { Ok(true) };
                if !matches!(same, Ok(true)) {
                    if !self.roll_back(applied.as_slice(), &before) {
                        // 문서가 어떤 상태인지 모른다. 화면이 다시 그리도록 수정 번호를 올린다(`apply`와 같다).
                        self.after_change();
                    }
                    return Err(same.err().unwrap_or_else(EngineError::not_editable));
                }
                applied
            }
        };
        Ok(Step { applied: applied.into_iter().collect(), caret: edit::start_pos(cmd), skipped: 0, shut: None, cells: None })
    }

    /// 지금 문서를 저장하면 저장본의 쪽 수가 편집본과 같은가(저장 검증과 같은 견줌, `page_number::has_made_lines`인 문단만 묻는다).
    fn saves_the_same_pages(&mut self) -> Result<bool, EngineError> {
        #[cfg(feature = "testkit")]
        if let Some(r) = self.other_pages.take() {
            return r;
        }
        let snap = self.export_for_trial()?;
        let pages = |b: &[u8]| preserve::open_core(b).ok().map(|d| d.page_count());
        Ok(match preserve::merge(&snap.base, &snap.r1, &snap.journal, &PreserveOptions::default()) {
            Ok((out, _)) => pages(&out).is_some_and(|n| pages(&snap.r1) == Some(n)),
            Err(_) => false,
        })
    }

    /// 쪽 번호의 할 일을 할 수 있는가. 새로 놓아야 하면 놓을 문단을 `para`에 적는다.
    fn can_set_page_number(
        &self,
        base: &PreserveBase,
        section: u32,
        plan: &page_number::Plan,
        para: &mut Option<u32>,
    ) -> Result<bool, EngineError> {
        let open = |p: u32| {
            #[cfg(feature = "testkit")]
            if self.skip_locks {
                return true;
            }
            !self.pos_locked(base, &TextPos { section, para: p, offset: 0, cell: vec![] }, Need::Whole)
        };
        if !plan.paras.iter().all(|p| open(*p)) {
            return Ok(false);
        }
        if plan.puts() {
            *para = page_number::place(&self.core, section, open)?;
            return Ok(para.is_some());
        }
        Ok(true)
    }

    /// `page`쪽의 rhwp 쪽 정보(JSON). 없는 쪽이면 `PAGE_OUT_OF_RANGE`.
    fn page_info(&self, page: u32) -> Result<String, EngineError> {
        if page >= self.page_count() {
            return Err(EngineError::new(ErrorCode::PageOutOfRange, format!("{page}쪽 요청, 전체 {}쪽", self.page_count())));
        }
        self.core
            .get_page_info_native(page)
            .map_err(|e| EngineError::new(ErrorCode::RenderFailed, format!("{page}쪽 정보: {e}")))
    }

    /// `page`쪽이 든 구역의 쪽 번호(`doc_page_number`). 보기 전용 문서도 답한다(`locked`가 참). `doc_id`는 비워 둔다.
    pub fn page_number_state(&mut self, page: u32) -> Result<PageNumberState, EngineError> {
        let section = pages::section_of(&self.page_info(page)?)?;
        let now = page_number::current(&self.core, section)?;
        let locked = !self.page_number_open(section, now.as_ref().map_or(0, |v| v.position));
        let v = now.unwrap_or_default();
        Ok(PageNumberState {
            doc_id: String::new(),
            revision: self.revision,
            section,
            pos: v.position,
            style: v.format,
            dash: v.dash_char != '\0',
            locked,
        })
    }

    /// 이 구역의 쪽 번호를 바꿀 수 있나(지금 자리 `now`와 다른 자리를 골라 본다).
    fn page_number_open(&mut self, section: u32, now: u8) -> bool {
        if !self.editability.editable {
            return false;
        }
        let Ok(base) = self.ensure_base() else { return false };
        let pos = if now == 5 { 4 } else { 5 };
        let probe = EditCmd::SetPageNumber { section, pos, style: 0, dash: false, para: None };
        match page_number::plan(&self.core, &probe) {
            Ok(Some(plan)) => self.can_set_page_number(&base, section, &plan, &mut None).unwrap_or(false),
            _ => false,
        }
    }

    /// 시험 고리: `fail_after_for_test(n)`이면 명령 n개를 실행한 뒤 실패를 흉내 낸다(한 번만).
    fn injected_failure(&mut self, index: usize) -> Result<(), EngineError> {
        #[cfg(feature = "testkit")]
        if let Some(n) = self.fail_after {
            if index >= n {
                self.fail_after = None;
                return Err(EngineError::edit_failed("시험 고리: 실패 흉내"));
            }
        }
        let _ = index;
        Ok(())
    }

    /// 모양 명령이 입힐 문단들(계획 "모양 모형 — 잠금"): 문단마다 `lock_queries`와 같은 질문(`Need::Text`)으로 잠김을 묻는다. 돌려주는
    /// 것은 잠긴 문단을 뺀 이어진 무리들과 잠긴 문단 수다. 입힐 문단이 있는데 모두 잠겼으면 `PART_LOCKED`.
    fn open_targets(&self, cmd: &EditCmd, base: &PreserveBase) -> Result<(Vec<Vec<format::Target>>, u32), EngineError> {
        let mut groups: Vec<Vec<format::Target>> = Vec::new();
        let mut open_run = false;
        let mut skipped = 0u32;
        let mut first_locked: Option<TextPos> = None;
        for t in format::targets(&self.core, cmd)? {
            if self.format_locked(base, cmd, &t.pos) {
                skipped += 1;
                first_locked.get_or_insert(t.pos);
                open_run = false;
                continue;
            }
            match groups.last_mut() {
                Some(g) if open_run => g.push(t),
                _ => groups.push(vec![t]),
            }
            open_run = true;
        }
        if groups.is_empty() {
            if let Some(p) = first_locked {
                let o = self.orig_para(p.section, p.para).ok().flatten().unwrap_or(p.para);
                return Err(EngineError::part_locked(p.section, o));
            }
        }
        Ok((groups, skipped))
    }

    /// 방금 넣은 글에 잇달아 입히는 모양들(서식까지 붙이기와 그 바로 뒤의 글): 하나씩 `exec_one`으로 한 것과 같고, 구역은 한 번만 다시
    /// 맞춘다(`format::exec_looks`).
    fn exec_looks(&mut self, index: usize, cmds: &[Cow<'_, EditCmd>], base: &PreserveBase) -> Result<Step, EngineError> {
        let last = cmds.last().ok_or_else(EngineError::bad_position)?;
        let (mut runs, mut skipped) = (Vec::with_capacity(cmds.len()), 0);
        for cmd in cmds {
            edit::validate(&self.core, cmd)?;
            let (groups, shut) = self.open_targets(cmd, base)?;
            runs.extend(groups.into_iter().map(|g| (cmd.as_ref(), g)));
            skipped += shut;
        }
        let stop = (0..cmds.len()).find(|k| self.injected_failure(index + k).is_err());
        format::close(&mut self.core, &mut self.journal)?;
        let ready = hold::before_run(&mut self.core, &mut self.journal, cmds.iter().map(Cow::as_ref))?;
        match format::exec_looks(&mut self.core, &mut self.journal, &runs, stop) {
            Ok(mut applied) => {
                ready.done(&mut self.core, &mut self.journal, &mut applied);
                Ok(Step { applied, caret: edit::positions(last).pop().unwrap_or_else(|| edit::start_pos(last)), skipped, shut: None, cells: None })
            }
            Err(e) => {
                ready.failed(&mut self.core, &mut self.journal);
                Err(e)
            }
        }
    }

    /// 모양 명령 하나: 열린 무리마다(`open_targets`) `format::exec_targets`를 부른다. 같은 값이라 바뀌지 않은 무리는
    /// 기록하지 않는다(`Executed::Unchanged`). 중간 무리가 실패하면 이 명령이 바꾼 무리를 되돌리고 그 오류로 답한다.
    fn exec_format(&mut self, index: usize, cmd: &EditCmd, base: &PreserveBase) -> Result<Step, EngineError> {
        if matches!(cmd, EditCmd::SetBlockKind { .. }) && !self.has_blocks() {
            return Err(EngineError::new(ErrorCode::BadArgs, "문단 종류는 마크다운에서만 바꾼다"));
        }
        if matches!(cmd, EditCmd::FormatChars { props, .. } if props.code.is_some()) && !self.has_blocks() {
            return Err(EngineError::new(ErrorCode::BadArgs, "코드는 마크다운에서만 바꾼다"));
        }
        if let (false, Some([rest, deco])) = (self.journal.marked(), deco::split(cmd)) {
            let step = self.exec_format(index, &rest, base)?;
            return self.exec_after(index, step, &deco, base);
        }
        let (groups, skipped) = self.open_targets(cmd, base)?;
        self.injected_failure(index)?;
        let mut applied: Vec<Applied> = Vec::with_capacity(groups.len());
        for g in &groups {
            match format::exec_targets(&mut self.core, &mut self.journal, cmd, g, base.font_addable, &mut self.undecorated) {
                Ok((a, format::Executed::Changed)) => applied.push(a),
                Ok((_, format::Executed::Unchanged)) => {}
                Err(e) => {
                    self.undo_looks(&applied);
                    return Err(e);
                }
            }
        }
        Ok(Step { applied, caret: edit::positions(cmd).pop().unwrap_or_else(|| edit::start_pos(cmd)), skipped, shut: None, cells: None })
    }

    /// 서식 옮기기 하나(`EditCmd::PasteFormat`): 기억한 문단 모양과 글자 모양을 두 모양 명령으로 입힌다. 기록에도 그 둘이 남는다.
    /// 입힐 문단이 모두 잠겼으면 실패하지 않고 `Step.shut`으로 알린다: 여러 칸에 입힐 때 통째로 잠긴 칸 하나가 나머지를 막지 않는다.
    fn exec_paste(&mut self, index: usize, cmd: &EditCmd, base: &PreserveBase) -> Result<Step, EngineError> {
        let EditCmd::PasteFormat { start, end, brush } = cmd else { return Err(EngineError::bad_position()) };
        let bad = |why: &str| EngineError::new(ErrorCode::BadArgs, why);
        if self.has_blocks() {
            return Err(bad("서식을 옮길 수 없는 형식"));
        }
        let brush = Some(brush.clone().ok_or_else(|| bad("기억한 서식이 없음"))?);
        let (start, end) = (start.clone(), end.clone());
        let paras = EditCmd::FormatParas {
            start: start.clone(),
            end: end.clone(),
            props: ParaProps { brush: brush.clone(), ..ParaProps::default() },
        };
        let chars = EditCmd::FormatChars { start, end: end.clone(), props: CharProps { brush, ..CharProps::default() } };
        let step = match self.exec_format(index, &paras, base) {
            Err(e) if e.code == ErrorCode::PartLocked => {
                let skipped = format::targets(&self.core, &paras)?.len() as u32;
                return Ok(Step { applied: Vec::new(), caret: end, skipped, shut: Some(e), cells: None });
            }
            done => done?,
        };
        self.exec_after(index, step, &chars, base)
    }

    /// 명령 하나가 두 모양 명령으로 나뉠 때 둘째 것을 `step`에 잇는다(기록 하나). 둘째가 실패하면 첫째도 되돌린다.
    fn exec_after(&mut self, index: usize, mut step: Step, cmd: &EditCmd, base: &PreserveBase) -> Result<Step, EngineError> {
        match self.exec_format(index, cmd, base) {
            Ok(s) => step.applied.extend(s.applied),
            // 글자를 고른 문단은 모두 잠겼다. 잠긴 문단은 첫째에서 이미 셌다.
            Err(e) if e.code == ErrorCode::PartLocked => {}
            Err(e) => {
                self.undo_looks(&step.applied);
                return Err(e);
            }
        }
        Ok(step)
    }

    /// 실패한 모양 명령이 앞서 바꾼 것을 되돌린다. 갈무리를 함께 쓰는 앞 명령까지 되돌아가지만, 실패는 요청 전체를 되돌린다(`apply`).
    fn undo_looks(&mut self, applied: &[Applied]) {
        if let Err(e) = edit::undo_all(&mut self.core, &mut self.journal, applied) {
            eprintln!("빛글: 실패한 모양 명령 되돌리기 실패: {}", e.detail);
        }
    }

    /// 실행한 명령을 거꾸로 되돌리고 지도를 `before`로 되돌린다. 모두 되돌렸으면 true.
    /// 남은 rhwp 조각은 버린다.
    fn roll_back(&mut self, done: &[Applied], before: &Before) -> bool {
        let undone = edit::undo_all(&mut self.core, &mut self.journal, done);
        if let Err(e) = &undone {
            eprintln!("빛글: 실패한 편집 되돌리기 실패: {}", e.detail);
        }
        for a in done {
            edit::discard_undo(&mut self.core, &a.undo);
        }
        before.restore(&mut self.core, &mut self.journal);
        self.kept.clear();
        undone.is_ok()
    }

    /// 배치를 끝낸 뒤에 거절하면서 한 일을 되돌린다. 배치 끝이 화면에 옮겨 둔 표 높이(`settle_pages`)는 지금 문서의 것이므로 되돌리기 전에 도로
    /// 놓고, 되돌린 문서에서 다시 옮긴다.
    fn take_back(&mut self, done: &[Applied], before: &Before) {
        self.release_heights();
        if !self.roll_back(done, before) {
            // 문서가 어떤 상태인지 모른다. 화면이 다시 그리도록 수정 번호를 올린다.
            self.after_change();
        }
        if let Err(e) = self.settle_pages() {
            eprintln!("빛글: 거절한 뒤 표 높이 맞추기 실패: {}", e.detail);
        }
    }

    /// 문서 사본으로 되돌리는 명령(메모)을 배치를 끝낸 뒤에 되돌린다. 되살린 구역의 봉인까지 돌아오게 배치 안에서 한다(표 높이는 배치가 놓고
    /// 다시 옮긴다). 되돌리지 못했으면 화면이 다시 그리게 한다.
    fn take_back_copy(&mut self, done: &[Applied], before: &Before) {
        let began = self.begin_batch();
        let undone = self.roll_back(done, before);
        let ended = self.end_batch();
        if let Err(e) = began.as_ref().and(ended.as_ref()) {
            eprintln!("빛글: 되돌리기 배치 실패: {}", e.detail);
        }
        if !undone || began.is_err() {
            self.after_change();
        }
    }

    /// 되돌리기(`history.rs`로 넘김). 할 것이 없으면 `None`.
    pub fn undo(&mut self, now_ms: u64) -> Result<Option<EditResult>, EngineError> {
        self.undo_held(None, now_ms)
    }

    /// `undo`와 같다. `caret`은 지금 커서이고 커서를 지키는 묶음(`apply_held`)에만 쓴다.
    pub fn undo_held(&mut self, caret: Option<&CaretSpot>, now_ms: u64) -> Result<Option<EditResult>, EngineError> {
        self.history_step(false, caret, now_ms)
    }

    /// 다시 하기(`history.rs`로 넘김). 할 것이 없으면 `None`.
    pub fn redo(&mut self, now_ms: u64) -> Result<Option<EditResult>, EngineError> {
        self.redo_held(None, now_ms)
    }

    /// `redo`와 같다. `caret`은 지금 커서이고 커서를 지키는 묶음(`apply_held`)에만 쓴다.
    pub fn redo_held(&mut self, caret: Option<&CaretSpot>, now_ms: u64) -> Result<Option<EditResult>, EngineError> {
        self.history_step(true, caret, now_ms)
    }

    /// 조합 칸을 비우고, 기록이 있으면 배치 하나 안에서 `UndoStack::undo/redo`를 부른다.
    /// 문서가 바뀌었거나(Some) 바뀌었을지 모르면(Err) `after_change`. `now_ms`는 지금 쓰지 않는다.
    fn history_step(&mut self, redo: bool, caret: Option<&CaretSpot>, _now_ms: u64) -> Result<Option<EditResult>, EngineError> {
        self.ensure_editable()?;
        self.clear_composition()?;
        let (undo_len, redo_len) = self.history.len();
        if (if redo { redo_len } else { undo_len }) == 0 {
            return Ok(None);
        }
        // 쪽 번호와 용지는 본문 글을 바꾸지 않으니 화면은 보던 곳에 있으면 된다.
        let keep_caret = self.history.next_keeps_caret(redo);
        let sets_page = redo && self.history.redo_sets_page();
        let edge = self.history.next_edge(redo).cloned();
        let chosen = self.history.next_chosen();
        // 다시 할 것이 지우기나 잇기뿐이면 커서는 처음 했을 때처럼 거기 이미 달린 번호의 뒤다.
        let beside = redo.then(|| note_make::before_cuts(&self.core, self.history.next_cmds(true))).flatten();
        let was = control_shift::before(&self.core, self.history.next_cmds(redo));
        let inside: Vec<EditCmd> = self.history.next_cmds(true).filter(|c| redo && !edit::start_pos(c).cell.is_empty()).cloned().collect();
        self.begin_batch()?;
        let result = if redo {
            self.history.redo(&mut self.core, &mut self.journal, &self.pictures)
        } else {
            self.history.undo(&mut self.core, &mut self.journal, &self.pictures)
        };
        if let Err(e) = self.end_batch() {
            eprintln!("빛글: 되돌리기 배치 끝내기 실패: {}", e.detail);
        }
        let spilt = std::mem::take(&mut self.journal.spilt);
        if redo {
            self.history.keep_spilt(spilt);
        }
        self.journal.renumbered.clear();
        if sets_page && matches!(result, Ok(Some(_))) {
            self.refit_after_redo();
        }
        self.pictures.retain(self.history.picture_names());
        match result {
            Ok(None) => Ok(None),
            Ok(Some(pos)) => {
                self.after_change();
                self.part_endnotes(&inside);
                let shifts = was.shifts(&self.core);
                if let Some(spot) = caret.and_then(|c| self.history.held_caret(redo, c, &shifts)) {
                    return Ok(Some(EditResult { shifts, ..self.held_result(spot) }));
                }
                if let Some(page) = self.history.made_page().filter(|_| redo) {
                    self.zone_page = Some(page);
                }
                // 번호 앞뒤는 `offset`이 같아 되돌린 명령에서 커서가 선 쪽을 안다.
                let after = edge.and_then(|cmd| {
                    if redo {
                        note_make::after_done(&self.core, &cmd, &pos).or(beside.filter(|k| note_make::notes_at(&self.core, &pos).contains(k)))
                    } else {
                        note_make::after_before(&self.core, &cmd, chosen, &pos)
                    }
                });
                Ok(Some(EditResult { keep_caret, shifts, ..self.edit_result_at(pos, after) }))
            }
            Err(e) => {
                self.after_change();
                Err(e)
            }
        }
    }

    /// 문서가 바뀐 뒤: 수정 번호 +1, SVG 캐시·rhwp 캐시 비우기(`trim_caches`), 쪽 정보 다시 모으기.
    /// 문서를 바꾸는 모든 길(`apply`·`undo`·`redo`·`compose`·`clear_composition`)이 끝에 부른다.
    pub(crate) fn after_change(&mut self) {
        self.revision += 1;
        self.repaint();
    }

    /// `after_change`에서 수정 번호만 올리지 않는다.
    fn repaint(&mut self) {
        let now = self.carry_numbers();
        self.trim_caches();
        match now {
            Ok((pages, ends)) => (self.pages, self.section_ends) = (pages, ends),
            Err(e) => eprintln!("빛글: 편집 뒤 쪽 정보를 다시 모으지 못함(옛 것을 둠): {}", e.detail),
        }
    }

    /// 쪽 정보를 다시 모은다. 쪽 번호는 앞 구역에서 이어지는데 rhwp는 고친 구역만 쪽을 다시 나누므로, 마지막 번호가 달라진 구역이 있으면 그 뒤
    /// 구역도 다시 나눈다. 그래서 뒤 구역의 번호가 그대로면 거기서 멈춘다.
    fn carry_numbers(&mut self) -> Result<(Vec<PageBox>, Vec<u32>), EngineError> {
        let mut now = collect_pages(&self.core)?;
        for s in 1..now.1.len() {
            if self.section_ends.get(s - 1) != now.1.get(s - 1) {
                page_number::again(&mut self.core, s)?;
                now = collect_pages(&self.core)?;
            }
        }
        Ok(now)
    }

    /// 고칠 수 없는 문서면 `NOT_EDITABLE`.
    /// 지금 문서(읽기만).
    pub(crate) fn document(&self) -> &rhwp::model::document::Document {
        self.core.document()
    }

    pub(crate) fn ensure_editable(&self) -> Result<(), EngineError> {
        if self.editability.editable {
            Ok(())
        } else {
            Err(EngineError::not_editable())
        }
    }

    /// 병합 기준이 없으면 지금(문서를 바꾸기 직전) R0'를 만들어 O와 함께 기준(`PreserveBase`)을 만들고
    /// R0' 바이트는 버린다. 한 번만. 기준을 만들 수 없거나 문단이 모두 잠겼으면 이 문서를 보기만
    /// (`NOT_PRESERVABLE`)으로 바꾸고 `NOT_EDITABLE`로 답한다(문서는 그대로다).
    pub(crate) fn ensure_base(&mut self) -> Result<Arc<PreserveBase>, EngineError> {
        let built = match self.save_slot.base() {
            Some(b) => Ok(b),
            None => self.build_base().map(Arc::new),
        };
        #[cfg(feature = "testkit")]
        let usable = |b: &PreserveBase| self.skip_locks || !b.all_locked();
        #[cfg(not(feature = "testkit"))]
        let usable = |b: &PreserveBase| !b.all_locked();
        match built {
            Ok(b) if usable(&b) => {
                self.save_slot.set_base(b.clone());
                Ok(b)
            }
            Ok(_) => Err(self.not_preservable("문단이 모두 잠김")),
            Err(e) => Err(self.not_preservable(&e.detail)),
        }
    }

    /// 이 문서를 보기만으로 바꾸고 `NOT_EDITABLE` 오류를 돌려준다.
    fn not_preservable(&mut self, why: &str) -> EngineError {
        eprintln!("빛글: 원본 보존 기준을 쓸 수 없어 보기만으로 바꿈: {why}");
        self.editability = Editability { editable: false, reason: Some(NotEditableReason::NotPreservable) };
        EngineError::not_editable()
    }

    /// R0'를 만들고(`base::capture_r0`) O와 함께 기준을 만든다. 문서는 바꾸지 않는다(고치기 전의 줄·표와 시험용 R0'만 적어 둔다).
    pub(crate) fn build_base(&mut self) -> Result<PreserveBase, EngineError> {
        let base_format = match self.format {
            DocFormat::Hwp => BaseFormat::Hwp,
            DocFormat::Hwpx => BaseFormat::Hwpx,
            DocFormat::Hwp3 | DocFormat::Hml | DocFormat::Markdown | DocFormat::Odt => return Err(EngineError::not_editable()),
        };
        let looks: Option<Vec<_>> = (0..self.page_count().min(2)).map(|p| self.render_svg(p).ok().map(|svg| save::look_hash(&svg))).collect();
        self.save_slot.first = looks.unwrap_or_default();
        let counts = [NoteKind::Foot, NoteKind::End].map(|kind| (kind, note_make::counts(&self.core, kind)));
        let r0 = base::capture_r0(&mut self.core, self.format)?;
        // 순번 짝을 지을 모형은 단위 안 병합이 켜졌을 때만 센다(꺼졌으면 `Inner`가 생기지 않으니 헛일이다).
        let model = self.capture_opts.inner.then(|| ModelShape::of(&self.core));
        if model.is_some() {
            self.before = page_fit::Before::of(self.core.document());
        }
        let mut built = PreserveBase::capture_with(base_format, self.original.clone(), &r0, model.as_ref(), self.capture_opts)
            .map_err(|e| EngineError::edit_failed(format!("저장 기준 만들기: {e}")));
        if let Ok(b) = &mut built {
            for (kind, counts) in counts {
                b.notes.iter_mut().zip(counts).for_each(|(g, ok)| g.of_mut(kind).ok &= ok);
            }
            let every = (0..b.notes.len() as u32).flat_map(|s| [(s, NoteKind::Foot), (s, NoteKind::End)]);
            self.journal.set_odd_notes(every.filter(|(s, kind)| !b.notes_open(*s, *kind)));
            self.journal.highest = b.highest;
            self.journal.signed = (0..b.notes.len() as u32).filter(|s| b.keeps_made_lines(*s)).collect();
            self.journal.flat = (0..b.notes.len() as u32).filter(|s| b.drops_lines(*s)).collect();
            self.journal.lined = like_saved::lined(self.core.document());
            self.journal.came = if self.format == DocFormat::Hwpx { like_saved::came(self.core.document(), &self.journal.lined).into() } else { Default::default() };
            let starts = page_lines::page_starts(&self.core);
            self.journal.piled = page_lines::piled(&self.core, &starts);
            self.journal.turns = flow::received(&self.core, &starts).into();
            self.journal.kept_heights = self.before.kept_heights(b, self.format == DocFormat::Hwpx, &self.guides);
        }
        #[cfg(feature = "testkit")]
        if self.keep_r0 && self.r0.is_none() {
            self.r0 = Some(r0);
        }
        built
    }

    /// 명령이 묻는 자리(`lock_queries`) 가운데 하나라도 그만큼 열려 있지 않으면 `PART_LOCKED`.
    /// 편집 지도로 원본 번호를 찾는다(새 문단은 막지 않는다). 할 일 없는 명령은 보지 않는다.
    pub(crate) fn check_locks(&self, base: &PreserveBase, cmd: &EditCmd) -> Result<(), EngineError> {
        if edit::is_noop(cmd) {
            return Ok(());
        }
        #[cfg(feature = "testkit")]
        if self.skip_locks {
            return Ok(());
        }
        // 오류에는 원본 최상위 번호를 싣는다(지도 밖 번호면 지금 번호).
        let shut = |pos: &TextPos| {
            let o = self.orig_para(pos.section, pos.para).ok().flatten().unwrap_or(pos.para);
            EngineError::part_locked(pos.section, o)
        };
        for (pos, need) in lock_queries(&self.core, cmd)? {
            if self.pos_locked(base, &pos, need) {
                return Err(shut(&pos));
            }
        }
        match cmd {
            EditCmd::InsertText { at, .. } => {
                let p = para_at(&self.core, at)?;
                // 틀 밖의 글을 덮어쓰는 자리거나 번호의 앞이면 틀에 들지 않는다.
                let beside = self.journal.seam_for(&self.core, at, None).is_some_and(|s| s.home(p).is_none());
                if !beside && slot::shuts_out(p, at.offset, self.format == DocFormat::Hwpx) {
                    return Err(shut(at));
                }
            }
            // 누름틀의 값은 한 문단이다. 가운데에서 나누면(표를 만들 때도 나눈다) 뒤의 글이 틀 밖으로 나간다.
            EditCmd::SplitParagraph { at } | EditCmd::PageBreak { at, on: true } | EditCmd::TableCreate { at, .. } | EditCmd::TablePasteNew { at, .. }
                if slot::reaches(&self.core, at) && slot::splits(para_at(&self.core, at)?, at.offset) =>
            {
                return Err(shut(at));
            }
            _ => {}
        }
        Ok(())
    }

    /// 글자를 바꾸는 명령 하나를 지금 문서에 넣을 수 있는지(자리, 지금 글, 컨트롤, 잠김) 본다. 넣지는 않는다.
    pub(crate) fn check_one(&self, base: &PreserveBase, cmd: &EditCmd) -> Result<(), EngineError> {
        edit::validate(&self.core, cmd)?;
        self.check_locks(base, cmd)
    }

    /// 자리 하나가 지금 `need`만큼 열려 있지 않은가. 편집 지도로 칸 길까지 원본 자리를 찾고(`journal.origin`),
    /// 길 어디서든 새 문단이면 열림, 지도 밖이면 잠김, 원본 자리면 기준의 잠금 지도(`lock_at`)를 따른다.
    /// 최상위 문단이 원본의 통째 열린(Open) 단위면 칸 길을 보지 않고 열림(M2와 같다: 칸 목록 지도가
    /// 어긋나도 열린 단위 안을 막지 않는다). 잠금 알갱이를 바꾸는 작업은 이 함수 속만 바꾼다.
    pub(crate) fn pos_locked(&self, base: &PreserveBase, pos: &TextPos, need: Need) -> bool {
        match self.orig_para(pos.section, pos.para) {
            Err(()) => return true,
            Ok(None) => return false,
            Ok(Some(o)) if base.unit_open(pos.section, o) => return false,
            Ok(Some(_)) => {}
        }
        match self.journal.origin(pos.section, pos.para, &pos.cell) {
            Origin::New => false,
            Origin::Unknown => true,
            Origin::Orig { para, cell } => base.lock_at(pos.section, para, &cell, need),
        }
    }

    /// 모양 명령이 입힐 문단 하나가 잠겼는가. 글자·문단 명령은 그 문단 글 자리(`Need::Text`)를 묻는다.
    fn format_locked(&self, base: &PreserveBase, cmd: &EditCmd, pos: &TextPos) -> bool {
        match cmd {
            EditCmd::ApplyStyle { .. } => self.style_locked(base, pos),
            _ => !self.skips_locks() && self.pos_locked(base, pos, Need::Text),
        }
    }

    /// 이 문단에 스타일을 입힐 수 없는가. 품은 최상위 문단 단위가 통째로 열려야 한다(hwp는 스타일이 바뀐 단위의 줄 배치를 버리는데
    /// Inner 병합은 그대로 두기만 받는다. 계획 "모양 모형 — 잠금"). 새 문단은 열림, 지도 밖은 잠김. 칸 길 2단계 이상이면 rhwp 길이
    /// 없어 잠김과 같이 본다(`style::skips`).
    fn style_locked(&self, base: &PreserveBase, pos: &TextPos) -> bool {
        if style::skips(pos) {
            return true;
        }
        if self.skips_locks() {
            return false;
        }
        match self.orig_para(pos.section, pos.para) {
            Err(()) => true,
            Ok(None) => false,
            Ok(Some(o)) => !base.unit_open(pos.section, o),
        }
    }

    /// 지금 최상위 문단의 원본 번호. 손대지 않은 구역이면 그대로, 새 문단이면 None, 지도 밖이면 Err.
    pub(crate) fn orig_para(&self, section: u32, para: u32) -> Result<Option<u32>, ()> {
        match self.journal.section(section) {
            None => Ok(Some(para)),
            Some(m) => m.get(para as usize).copied().ok_or(()),
        }
    }

    /// 배치를 연다. 화면에 옮겨 둔 표 높이는 먼저 도로 놓는다(`page_fit`).
    ///
    /// 묶음 동안에는 구역의 봉인(`raw_provenance`)을 떼어 둔다. rhwp의 명령은 고친 구역의 원본 바이트만 버리는데, 봉인이 남으면 문서
    /// 전체를 "이 세션에서 고친 문서"로 보고(`session_edited`) 본문의 세로 자리를 다른 규칙으로 놓는다. 다시 연 저장본에는 그런
    /// 표시가 없어 고친 화면과 저장본이 달라진다.
    pub(crate) fn begin_batch(&mut self) -> Result<(), EngineError> {
        self.release_heights();
        self.journal.hold(Hold::None);
        self.journal.set_plan(Hold::None);
        self.journal.watch = Watch::default();
        self.journal.redraw_once(false);
        self.journal.set_quick(false);
        self.journal.put_run(None);
        self.journal.recount.clear();
        self.journal.renumbered.clear();
        let sections = &mut self.core.document_mut().sections;
        self.seals.get_or_insert_with(|| sections.iter().map(|s| s.raw_provenance.clone()).collect());
        sections.iter_mut().for_each(|s| s.raw_provenance = None);
        self.raw_sections = sections.iter().filter(|s| s.raw_stream.is_some()).count();
        self.copies = None;
        self.kept.clear();
        self.kept.shut = true;
        self.core
            .begin_batch_native()
            .map(drop)
            .map_err(|e| EngineError::edit_failed(format!("배치 시작: {e}")))
    }

    /// 배치를 끝낸다. 용지를 바꿔 다시 접은 구역이 있으면 먼저 화면을 저장본과 같은 상태로 맞춘다(`page_fit`). 글자처럼 놓인 표가
    /// 자라거나 줄었으면 그 줄과 뒤 문단도 여기서 맞는다(`host_row::finish`).
    ///
    /// 봉인은 원본 바이트가 남은 구역에만 돌려놓는다: 바이트를 다시 써도 되는지는 봉인이 지킨다. 원본 바이트는 받은 파일의 것뿐이므로
    /// 문서 사본을 되살린 뒤에도 처음 봉인이 맞다.
    pub(crate) fn end_batch(&mut self) -> Result<(), EngineError> {
        let closed = format::close(&mut self.core, &mut self.journal);
        self.journal.hold(Hold::None);
        self.journal.set_plan(Hold::None);
        for s in self.journal.take_redraws() {
            self.core.refresh_section_native(s as usize).map_err(|e| EngineError::edit_failed(format!("배치 끝: 구역 다시 맞추기: {e}")))?;
        }
        self.renumber();
        self.redress();
        renote::recount(&mut self.core, &mut self.journal);
        if caption::recount(&mut self.core) {
            self.kept.clear();
        }
        let seals = self.seals.iter().flatten();
        let sections = self.core.document_mut().sections.iter_mut();
        sections.zip(seals).filter(|(s, _)| s.raw_stream.is_some()).for_each(|(s, seal)| s.raw_provenance.clone_from(seal));
        let settled = self.settle_pages().and(self.drop_own_lines());
        let ended = host_row::finish(&mut self.core, &mut self.journal);
        self.kept = redraw::Kept::default();
        ended?;
        closed.and(settled)
    }

    /// 편집 결과. 커서 사각형은 `caret_rect`(못 구하면 None). `doc_id`는 비워 둔다(문서 관리자가 채운다).
    pub(crate) fn edit_result(&mut self, pos: TextPos) -> EditResult {
        self.edit_result_at(pos, None)
    }

    /// `edit_result`와 같다. `after`가 있으면 커서는 `pos`에 달린 그 각주 번호의 뒤다.
    pub(crate) fn edit_result_at(&mut self, pos: TextPos, after: Option<u32>) -> EditResult {
        let rect = self.caret_beside(&pos, after).unwrap_or(None);
        let zone = zone::caret_zone(&self.core, &pos);
        EditResult {
            doc_id: String::new(),
            revision: self.revision,
            caret: Caret { pos, rect, zone, after, shut: None },
            page_count: self.page_count(),
            picture: None,
            skipped: 0,
            cells: None,
            keep_caret: false,
            left_out: Vec::new(),
            shifts: Vec::new(),
            held_caret: false,
            forgot: self.history.take_forgot(),
            joined: 0,
            ran: Vec::new(),
        }
    }

    /// 커서를 지키는 묶음의 결과. 그 자리가 문서에 없으면(화면이 낡은 커서를 보냈다) 품은 문단의 처음, 그것도 없으면 문서의 처음이다.
    /// 각주 번호 뒤에 선 커서는 지금 그 번호가 있는 자리다: 번호 앞의 낱말을 빈 글로 바꾸었다가 되돌리면 글 자리만으로는 낱말의 앞인지
    /// 뒤인지 모른다.
    fn held_result(&mut self, spot: CaretSpot) -> EditResult {
        let behind = spot.after.and_then(|k| Some((k, note_make::place_of(&self.core, &spot.pos, k)?)));
        let spot = match behind {
            Some((k, offset)) => CaretSpot { pos: TextPos { offset, ..spot.pos }, after: Some(k) },
            None => CaretSpot { after: None, ..spot },
        };
        let host = TextPos { offset: 0, cell: Vec::new(), ..spot.pos.clone() };
        let there = |pos: &TextPos| {
            let leaf = pos.cell.last().map_or(pos.para, |s| s.para);
            let paras = zone::paragraphs(&self.core, pos).unwrap_or_default();
            paras.get(leaf as usize).is_some_and(|p| pos.offset as usize <= p.text.chars().count())
        };
        let (pos, after) = [(spot.pos, spot.after), (host, None)]
            .into_iter()
            .find(|(pos, _)| there(pos))
            .unwrap_or((TextPos { section: 0, para: 0, offset: 0, cell: Vec::new() }, None));
        EditResult { held_caret: true, ..self.edit_result_at(pos, after) }
    }

    /// 시험용: 되돌리기 기록이 들 수 있는 문서 사본 수 상한을 바꾼다(M3e, 지금 기록에도 곧바로 맞춘다).
    #[cfg(feature = "testkit")]
    #[doc(hidden)]
    pub fn set_snapshot_cap_for_test(&mut self, cap: usize) {
        self.history.set_snapshot_cap(&mut self.core, cap);
    }

    /// 시험용: 문서 사본 하나의 메모리 어림.
    #[cfg(feature = "testkit")]
    #[doc(hidden)]
    pub fn copy_weight_for_test(&self) -> usize {
        weigh::copy_of(self.core.document())
    }

    /// 시험용: 이 스레드의 다음 표 명령 `n`개가 실행 중 DocInfo 테두리·배경을 하나 덧붙이게 한다(사본 되돌리기 길).
    #[cfg(feature = "testkit")]
    #[doc(hidden)]
    pub fn grow_docinfo_on_table_cmds_for_test(&mut self, n: u32) {
        table::grow_docinfo_for_test(n);
    }

    /// 시험용: 이 스레드의 다음 부작용 검사(새 표·표 지우기)가 병합 전에 첫 잠긴 단위 문단을 고치게 한다(M3e T7).
    #[cfg(feature = "testkit")]
    #[doc(hidden)]
    pub fn force_side_effect_for_test(&mut self) {
        table::create::force_side_effect_for_test();
    }

    /// 시험용: 이 스레드에서 잠김이 없어도 새 표·표 지우기 뒤 부작용 검사를 하게 한다(측정).
    #[cfg(feature = "testkit")]
    #[doc(hidden)]
    pub fn force_side_effect_check_for_test(&mut self) {
        table::create::force_check_for_test();
    }

    /// 시험용: 이 스레드의 저장이 비운 틀에 안내문을 담은 hwp 문단에도 줄 배치를 남긴다(한컴 확인 꾸러미).
    #[cfg(feature = "testkit")]
    #[doc(hidden)]
    pub fn keep_guide_lines_for_test(&mut self, on: bool) {
        slot::keep_lines_for_test(on);
    }

    /// 시험용: 이 스레드의 (부작용 검사 수, 마지막 검사 시간 µs).
    #[cfg(feature = "testkit")]
    #[doc(hidden)]
    pub fn side_effect_stats_for_test(&self) -> (u32, u64) {
        table::create::checks_for_test()
    }

    /// 시험용: 되돌리기 기록(되돌릴 묶음·다시 할 묶음)이 든 문서 사본 번호들(오래된 것부터).
    #[cfg(feature = "testkit")]
    #[doc(hidden)]
    pub fn snapshot_ids_for_test(&self) -> Vec<u32> {
        self.history.snapshot_ids()
    }

    /// 시험용: rhwp 문서를 직접 읽는다.
    #[cfg(feature = "testkit")]
    #[doc(hidden)]
    pub fn core_for_test(&self) -> &DocumentCore {
        &self.core
    }

    /// 시험용: rhwp 문서를 직접 고친다(시험 문서 꾸미기. 수정 번호·기록·편집 지도는 따라가지 않는다).
    #[cfg(feature = "testkit")]
    #[doc(hidden)]
    pub fn core_mut_for_test(&mut self) -> &mut DocumentCore {
        self.copies = None;
        self.kept.clear();
        &mut self.core
    }

    /// 시험용: 병합 기준을 만든 뒤(`ensure_base`) 자리 하나의 잠김(`pos_locked`).
    #[cfg(feature = "testkit")]
    #[doc(hidden)]
    pub fn pos_locked_for_test(&mut self, pos: &TextPos) -> Result<bool, EngineError> {
        let base = self.ensure_base_for_test()?;
        Ok(self.pos_locked(&base, pos, Need::Text))
    }

    /// 시험용: 병합 기준을 만든 뒤 자리 하나가 `need`만큼 열려 있지 않은가.
    #[cfg(feature = "testkit")]
    #[doc(hidden)]
    pub fn pos_need_locked_for_test(&mut self, pos: &TextPos, need: Need) -> Result<bool, EngineError> {
        let base = self.ensure_base_for_test()?;
        Ok(self.pos_locked(&base, pos, need))
    }

    /// 시험용: 안내문 자리가 빈 누름틀의 수, 그 가운데 자리를 세지 못한 수, 저장할 때 안내문의 모양을 고칠 문단의 수.
    #[cfg(feature = "testkit")]
    #[doc(hidden)]
    pub fn guides_for_test(&self) -> [usize; 3] {
        slot::guides_for_test(&self.core, &self.guides)
    }

    /// 시험용: 기준을 만들 때 쓸 선택지를 정한다(기준을 만들기 전에만 뜻이 있다).
    #[cfg(feature = "testkit")]
    #[doc(hidden)]
    pub fn set_capture_options_for_test(&mut self, opt: CaptureOptions) {
        self.capture_opts = opt;
    }

    /// 시험용: 기준을 만들 때 쓴 R0' 바이트(`keep_r0_for_test`를 먼저 불렀을 때만).
    #[cfg(feature = "testkit")]
    #[doc(hidden)]
    pub fn r0_for_test(&self) -> Option<&[u8]> {
        self.r0.as_deref()
    }

    /// 시험용: 기준을 만들 때 R0' 바이트를 버리지 않고 남긴다(`r0_for_test`).
    #[cfg(feature = "testkit")]
    #[doc(hidden)]
    pub fn keep_r0_for_test(&mut self) {
        self.keep_r0 = true;
    }

    /// 시험용: 잠김 검사(와 문단이 모두 잠겼을 때 보기만으로 바꾸기)를 건너뛴다(저장 병합이 잠긴 단위를
    /// 거절하는지 시험한다).
    #[cfg(feature = "testkit")]
    #[doc(hidden)]
    pub fn force_skip_locks_for_test(&mut self) {
        self.skip_locks = true;
    }

    /// 시험용: 첫 고침 때와 같이 병합 기준을 만든다(`ensure_base`, 실패하면 보기만으로 바뀐다). 관문·측정이 쓴다.
    #[cfg(feature = "testkit")]
    #[doc(hidden)]
    pub fn ensure_base_for_test(&mut self) -> Result<Arc<PreserveBase>, EngineError> {
        self.ensure_editable()?;
        self.ensure_base()
    }

    /// 시험용: 만들어 둔 병합 기준.
    #[cfg(feature = "testkit")]
    #[doc(hidden)]
    pub fn base_for_test(&self) -> Option<Arc<PreserveBase>> {
        self.save_slot.base()
    }

    /// 시험용: 병합 기준을 바꿔 넣는다(틀린 잠금 지도가 병합·단위 검사에서 막히는지 본다). 잠금 검사와 저장이 이 기준을 쓴다.
    #[cfg(feature = "testkit")]
    #[doc(hidden)]
    pub fn replace_base_for_test(&mut self, base: PreserveBase) {
        self.save_slot.set_base(Arc::new(base));
    }

    /// 시험용: 고칠 수 있음으로 바꾼다(`HWPX_EDITABLE`이 false일 때 hwpx 보존 저장 시험·관문이 쓴다).
    #[cfg(feature = "testkit")]
    #[doc(hidden)]
    pub fn force_editable_for_test(&mut self) {
        self.editability = Editability { editable: true, reason: None };
    }

    /// 시험용: 다음 `apply`에서 명령 `n`개를 실행한 뒤 rhwp 실패를 흉내 낸다(한 번만).
    #[cfg(feature = "testkit")]
    #[doc(hidden)]
    pub fn fail_after_for_test(&mut self, n: usize) {
        self.fail_after = Some(n);
    }

    /// 시험용: 쪽 번호를 넣은 뒤 저장본과의 견줌이 이 답을 하게 한다(견줌이 있을 때 한 번만).
    #[cfg(feature = "testkit")]
    #[doc(hidden)]
    pub fn force_other_pages_for_test(&mut self, answer: Result<bool, EngineError>) {
        self.other_pages = Some(answer);
    }

    /// 시험용: 마지막 `apply`가 실행한 명령과 역연산(할 일 없는 명령 제외).
    #[cfg(feature = "testkit")]
    #[doc(hidden)]
    pub fn last_applied_for_test(&self) -> &[AppliedView] {
        &self.last_applied
    }

    /// 시험용: 마지막 되돌릴 묶음이 모양을 되살리려고 지닌 사본의 수와, 그 안에 통째로 든 최상위 문단의 수.
    #[cfg(feature = "testkit")]
    #[doc(hidden)]
    pub fn look_copies_for_test(&self) -> (usize, usize) {
        self.history.look_copies()
    }

    /// 시험용: `after_change`를 그대로 부른다(시간 재기).
    #[cfg(feature = "testkit")]
    #[doc(hidden)]
    pub fn after_change_for_test(&mut self) {
        self.after_change();
    }
}

/// 요청 안 명령 하나를 실행한 결과. `applied`는 기록할 것(할 일 없는 명령·바뀌지 않은 모양 무리는 빠진다),
/// `skipped`는 모양 명령이 건너뛴 잠긴 문단 수.
struct Step {
    applied: Vec<Applied>,
    caret: TextPos,
    skipped: u32,
    /// 서식을 입힐 문단이 모두 잠겼다. 묶음의 명령이 다 그러면 이것으로 거절한다(`DocEngine::exec_paste`).
    shut: Option<EngineError>,
    /// 표 명령이 고른 칸(`EditResult.cells`).
    cells: Option<crate::protocol::CellSel>,
}

/// 명령이 묻는 (지금 자리, 열림). `check_locks`가 하나씩 `pos_locked`로 묻는다(계획 "규약 — 엔진" 표).
///
/// 글만 바꾸는 명령(넣기, 컨트롤 자리를 지우지 않는 한 문단 지우기·바꾸기)은 그 문단의 `Text`, 그 밖
/// (나누기, 합치기, 여러 문단 지우기, 컨트롤 자리를 품은 지우기·바꾸기)은 걸린 문단마다 `Whole`.
/// 컨트롤 순번을 미는 지우기와 컨트롤을 옮기는 나누기·합치기는 편집 지도가 다시 매기지 않으므로 `Whole`로 막는다.
/// 칸 명령의 문단은 같은 목록(칸 길 마지막 단계)의 칸 문단이다. 위치 검사를 마친 명령만 온다.
///
/// 머리말·꼬리말·각주의 글 명령은 문단이 아니라 그 컨트롤 하나를 묻는다: 저장이 컨트롤을 하위 나무째 받아 나누기·합치기도 `Text`로 된다.
/// 글상자의 글 명령은 칸과 같이 문단마다 묻는다: 저장이 도형의 나머지를 원본으로 두고 문단마다 견준다.
fn lock_queries(core: &DocumentCore, cmd: &EditCmd) -> Result<Vec<(TextPos, Need)>, EngineError> {
    let one = |p: &TextPos, need: Need| Ok(vec![(p.clone(), need)]);
    let start = edit::start_pos(cmd);
    let whole = zone_edit::is_in(core, &start) && !zone_edit::is_box(core, &start);
    if whole && !zone_make::is_arrange(cmd) && !note_make::is_note_cmd(cmd) && !anchor::is_anchor(cmd) {
        return one(&start, Need::Text);
    }
    match cmd {
        EditCmd::InsertText { at, .. } | EditCmd::InsertTextAfter { at, .. } => one(at, Need::Text),
        // 각주나 미주를 품은 문단이 통째로 열려야 한다: 컨트롤 순번이 밀린다(N6 ②).
        _ if note_make::is_note_cmd(cmd) => one(&top_para(&start), Need::Whole),
        // 메모를 단 문단도 그렇다.
        EditCmd::AddMemo { .. } | EditCmd::SetMemo { .. } | EditCmd::DropMemo { .. } => one(&top_para(&start), Need::Whole),
        EditCmd::SetLink { .. } | EditCmd::AddBookmark { .. } | EditCmd::DropBookmark { .. } => one(&top_para(&start), Need::Whole),
        EditCmd::SplitParagraph { at } => one(at, Need::Whole),
        EditCmd::ReplaceRange { start, end, .. } => {
            // 안쪽 컨트롤은 이미 `BAD_POSITION`이다. rhwp 지우기는 `[a, b)` 첫 자리의 컨트롤이 차지한
            // 글자도 함께 지울 수 있어(`delete_text_at_removing_owned_controls`) 그 자리도 보수적으로 본다.
            let need = if deletes_other_than_slots(para_at(core, start)?, start.offset, end.offset) {
                Need::Whole
            } else {
                Need::Text
            };
            one(start, need)
        }
        EditCmd::DeleteRange { from, to } => {
            let (a, b) = (leaf(from), leaf(to));
            if a == b {
                let need = if deletes_other_than_slots(para_at(core, from)?, from.offset, to.offset) {
                    Need::Whole
                } else {
                    Need::Text
                };
                return one(from, need);
            }
            Ok((a..=b).map(|p| (with_leaf(from, p), Need::Whole)).collect())
        }
        EditCmd::JoinWithPrevious { at } => {
            let mut v = Vec::with_capacity(2);
            if let Some(prev) = leaf(at).checked_sub(1) {
                v.push((with_leaf(at, prev), Need::Whole));
            }
            v.push((at.clone(), Need::Whole));
            Ok(v)
        }
        // 그림 명령(M3c)은 그 그림이 사는 최상위 문단 하나를 통째로 묻는다(칸 안 그림도 품은 최상위 문단으로).
        // 단위가 통째로 열려 있을 때만 컨트롤이 늘거나 줄어 순번 짝이 어긋나지 않는다.
        EditCmd::InsertPicture { .. } | EditCmd::InsertBox { .. } | EditCmd::SetPicture { .. } | EditCmd::ShapePicture { .. } | EditCmd::PictureCaption { .. } | EditCmd::SetBox { .. } | EditCmd::DeletePicture { .. } => {
            Ok(edit::positions(cmd).into_iter().map(|p| (top_para(&p), Need::Whole)).collect())
        }
        // 모양 명령(M3d)은 입힐 문단마다 그 문단 글 자리를 묻는다(Inner 병합이 문단 머리·글자 모양 구간을 통째로
        // 가져온다, M3a 계획 64-70행). `apply`는 이 질문으로 실패하지 않고 잠긴 문단을 건너뛴다(`exec_format`).
        EditCmd::FormatChars { .. } | EditCmd::FormatParas { .. } | EditCmd::SetBlockKind { .. } => {
            Ok(format::targets(core, cmd)?.into_iter().map(|t| (t.pos, Need::Text)).collect())
        }
        EditCmd::PasteFormat { start, end, .. } => {
            Ok(format::paras_in_range(core, start, end).into_iter().map(|p| (p, Need::Text)).collect())
        }
        // 스타일은 단위 줄 배치를 버려야 하므로 품은 최상위 문단을 통째로 묻는다. `apply`는 잠긴 문단을
        // 건너뛴다(`exec_format`의 `format_locked`: 단위가 통째로 열려야 한다).
        EditCmd::ApplyStyle { .. } => Ok(format::targets(core, cmd)?
            .into_iter()
            .map(|t| (top_para(&t.pos), Need::Whole))
            .collect()),
        // 머리말·꼬리말을 만들고 지우는 것(N5): 놓을 문단까지 정한 뒤에 묻는다(`DocEngine::arrange`).
        _ if zone_make::is_arrange(cmd) => Ok(Vec::new()),
        // 용지(N4): 문단이 아니라 구역의 용지 값을 묻는다(`exec_page_setup`).
        EditCmd::SetPage { .. } => Ok(Vec::new()),
        // 쪽 나누기(N1): 표시만 바꾸면 그 문단 글 자리, 문단을 나누면 통째. 할 일이 없으면 묻지 않는다.
        EditCmd::PageBreak { at, on } => {
            Ok(page_break::lock_need(core, at, *on)?.map(|need| (at.clone(), need)).into_iter().collect())
        }
        // 표를 옮기면 넣을 자리의 문단도 바뀔 때가 있다(그 문단이 지닌 쪽 나눔과 구역 정의).
        EditCmd::TableMove { table, para, after } => {
            let here = TextPos { section: table.section, para: table.para, offset: 0, cell: Vec::new() };
            let there = table::seat::touches(core, table.section, *para, *after).then(|| TextPos { para: *para, ..here.clone() });
            Ok([Some(here), there].into_iter().flatten().map(|p| (p, Need::Whole)).collect())
        }
        // 표 명령(M3e)도 표를 품은(새 표는 넣을) 최상위 문단 하나를 통째로 묻는다(칸 안 표도 품은 최상위 문단으로).
        _ if table::is_table_cmd(cmd) => Ok(edit::positions(cmd).into_iter().map(|p| (top_para(&p), Need::Whole)).collect()),
        _ => Err(EngineError::unsupported()),
    }
}

/// 칸 길을 떼고 최상위 문단의 처음 자리만 남긴다.
fn top_para(p: &TextPos) -> TextPos {
    TextPos { section: p.section, para: p.para, offset: 0, cell: vec![] }
}

/// 가장 안쪽 문단 번호(본문이면 최상위 문단, 칸이면 마지막 칸 단계의 문단).
fn leaf(p: &TextPos) -> u32 {
    p.cell.last().map_or(p.para, |s| s.para)
}

/// 같은 목록의 문단 `para`, 글자 0.
fn with_leaf(p: &TextPos, para: u32) -> TextPos {
    let mut q = TextPos { offset: 0, ..p.clone() };
    match q.cell.last_mut() {
        Some(s) => s.para = para,
        None => q.para = para,
    }
    q
}

/// `pos`가 가리키는 문단(본문이면 최상위 문단, 칸·글상자면 길 끝의 문단). 없으면 `BAD_POSITION`.
fn para_at<'a>(core: &'a DocumentCore, pos: &TextPos) -> Result<&'a rhwp::model::paragraph::Paragraph, EngineError> {
    zone::paragraphs(core, pos)?.get(leaf(pos) as usize).ok_or_else(EngineError::bad_position)
}

/// 한 문단 `[a, b)`를 지우면 누름틀 말고 다른 컨트롤이 지워질 수 있는가. rhwp 지우기 규칙(`a <= at < b`, 범위가 문단 끝까지면
/// 끝 자리 `at == b`도)을 보수적으로 쓴다(edit.rs `plan_protected_delete` 주석). 자리를 모르는 컨트롤은 글 끝에 둔다. 누름틀은 글을
/// 지워도 남는다(지운 뒤에 `slot::keeping`이 한 번 더 본다).
fn deletes_other_than_slots(p: &rhwp::model::paragraph::Paragraph, a: u32, b: u32) -> bool {
    let (a, b) = (a as usize, b as usize);
    let len = p.text.chars().count();
    let cut = |at: usize| a <= at && (at < b || (at == b && b >= len));
    a < b && edit::positions_of(p).into_iter().enumerate().any(|(i, at)| cut(at) && !slot::stays(p, i))
}

/// 쪽 정보 전부와 구역마다 마지막 쪽의 번호. 하나라도 못 읽으면 그 쪽 번호를 담은 오류.
fn collect_pages(core: &DocumentCore) -> Result<(Vec<PageBox>, Vec<u32>), EngineError> {
    let count = core.page_count();
    let mut pages = Vec::with_capacity(count as usize);
    let mut ends = vec![0; core.document().sections.len()];
    for p in 0..count {
        let json = core
            .get_page_info_native(p)
            .map_err(|e| EngineError::new(ErrorCode::Corrupt, format!("{p}쪽 정보: {e}")))?;
        let (mut page, section) = pages::parse_page(&json)?;
        if let Some(end) = ends.get_mut(section) {
            *end = page.page_number;
        }
        // rhwp의 pageIndex가 구역 안 순번일 수도 있어, 문서 전체 순번으로 맞춘다.
        page.index = p;
        pages.push(page);
    }
    Ok((pages, ends))
}

/// 고칠 수 있는지 정한다. 원본 보존 저장이 HWP5 CFB와 HWPX만 되므로 HWP 3.0·HML은 보기만.
/// 고칠 수 있는 형식이면 원본만 보는 열 때 검사(`preserve::precheck`)로, 열리고 고쳐지는데 저장만 안 되는
/// 문서를 미리 보기만으로 연다: 본문이 `/ViewText`에 있는 hwp는 배포용과 같은 이유, 그 밖은 `NotPreservable`.
fn editability_of(format: DocFormat, distribution: bool, original: &[u8]) -> Editability {
    let base = match format {
        _ if distribution => Err(NotEditableReason::Distribution),
        DocFormat::Hwp => Ok(BaseFormat::Hwp),
        DocFormat::Hwpx if HWPX_EDITABLE => Ok(BaseFormat::Hwpx),
        DocFormat::Hwpx => Err(NotEditableReason::HwpxNotReady),
        DocFormat::Hwp3 | DocFormat::Hml | DocFormat::Markdown | DocFormat::Odt => Err(NotEditableReason::OldFormat),
    };
    let reason = match base {
        Err(r) => Some(r),
        Ok(f) => match preserve::precheck(f, original) {
            Ok(()) => None,
            Err(PreserveError::Unsupported) if f == BaseFormat::Hwp => Some(NotEditableReason::Distribution),
            Err(_) => Some(NotEditableReason::NotPreservable),
        },
    };
    Editability { editable: reason.is_none(), reason }
}

/// 비운 메모리를 운영체제에 돌려준다. glibc가 아니면 할 일이 없다(맥은 확인하지 못함).
fn release_freed_memory() {
    #[cfg(all(target_os = "linux", target_env = "gnu"))]
    // SAFETY: malloc_trim은 인자 하나만 받고 할당기 내부 잠금을 스스로 잡는다. 포인터를 넘기지 않는다.
    unsafe {
        libc::malloc_trim(0);
    }
}
