//! rhwp `DocumentCore`를 감싼 문서 엔진. 한 문서, 한 스레드에서 쓴다
//! (`DocumentCore`는 Send이지만 Sync가 아니다). 스레드·취소·패닉 격리는 `session`(T5)이 맡는다.

pub mod cache;
pub mod error;
pub mod pages;

use std::fmt;
use std::sync::Arc;

use rhwp::{DocumentCore, HwpError};

#[cfg(any(test, feature = "testkit"))]
#[doc(hidden)]
pub use cache::CacheStats;
pub use cache::{RhwpCacheBudget, SvgCache};
pub use error::{classify_open_error, precheck_format, EngineError};
pub use pages::parse_page_info;

use crate::protocol::{DocFormat, ErrorCode, PageBox};

/// 배포용 HWP5 문서를 보기로 열지(정할 것 U1). 사용자 답이 오기 전까지 PRD대로 열지 않는다.
pub const ALLOW_DISTRIBUTION_VIEW: bool = false;

/// 쪽 SVG 하나의 상한(32MiB). 넘으면 캐시에 넣지 않고 `RenderFailed`(정할 것 C7, 표본 최대 24.6MB).
pub const MAX_PAGE_SVG_BYTES: usize = 32 * 1024 * 1024;

pub struct DocEngine {
    core: DocumentCore,
    format: DocFormat,
    pages: Vec<PageBox>,
    svg: SvgCache,
    budget: RhwpCacheBudget,
    svg_cap: usize,
    /// `trim_caches`가 불린 횟수(시험에서 읽는다).
    trims: u32,
}

impl fmt::Debug for DocEngine {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("DocEngine")
            .field("format", &self.format)
            .field("pages", &self.pages.len())
            .field("svg_cache_bytes", &self.svg.bytes())
            .finish_non_exhaustive()
    }
}

impl DocEngine {
    /// 형식 판별 → `from_bytes`(조판·쪽 나눔까지) → 배포용 판정 → 쪽 정보 전부 수집.
    /// 오래 걸릴 수 있다(큰 문서는 수십 초). 취소 수단은 없다.
    pub fn open(bytes: &[u8]) -> Result<DocEngine, EngineError> {
        let detected = rhwp::parser::detect_format(bytes);
        let format = error::format_from_detected(detected)
            .map_err(|code| EngineError::new(code, format!("형식 판별: {detected:?}")))?;

        let core = DocumentCore::from_bytes(bytes)
            .map_err(|e| EngineError::new(classify_open_error(detected, &e), e.to_string()))?;

        if core.document().header.distribution && !ALLOW_DISTRIBUTION_VIEW {
            return Err(EngineError::new(ErrorCode::Distribution, "배포용 HWP5 문서"));
        }

        let count = core.page_count();
        let mut pages = Vec::with_capacity(count as usize);
        for p in 0..count {
            let json = core.get_page_info_native(p).map_err(|e| {
                EngineError::new(ErrorCode::Corrupt, format!("{p}쪽 정보: {e}"))
            })?;
            let mut page = parse_page_info(&json)?;
            // rhwp의 pageIndex가 구역 안 순번일 수도 있어, 문서 전체 순번으로 맞춘다.
            page.index = p;
            pages.push(page);
        }

        Ok(DocEngine {
            core,
            format,
            pages,
            svg: SvgCache::default(),
            budget: RhwpCacheBudget::default(),
            svg_cap: MAX_PAGE_SVG_BYTES,
            trims: 0,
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

        let rendered = self.core.render_page_svg_native(page).map_err(|e| {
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

    /// rhwp 쪽 캐시 비우기 + (리눅스 glibc) `malloc_trim(0)` + SvgCache 비우기.
    pub fn trim_caches(&mut self) {
        // rhwp 0.9.2에 공개 캐시 비우기가 없어 전체 무효화를 부르는 공개 setter를 두 번 부른다.
        // 기본값이 false라 true로 바꿀 때 무효화가 일어나고, 곧바로 false로 되돌린다.
        // 출력은 바뀌지 않음(시험 trim_keeps_output_identical).
        self.core.set_print_bmp_full_color(true);
        self.core.set_print_bmp_full_color(false);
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
}

/// 비운 메모리를 운영체제에 돌려준다. glibc가 아니면 할 일이 없다(맥은 확인하지 못함).
fn release_freed_memory() {
    #[cfg(all(target_os = "linux", target_env = "gnu"))]
    // SAFETY: malloc_trim은 인자 하나만 받고 할당기 내부 잠금을 스스로 잡는다. 포인터를 넘기지 않는다.
    unsafe {
        libc::malloc_trim(0);
    }
}
