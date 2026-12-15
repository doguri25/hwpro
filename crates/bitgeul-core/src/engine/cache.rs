//! 쪽 그림 캐시 두 가지.
//! - `SvgCache`: 우리가 만든 쪽 SVG 문자열(LRU). 같은 쪽을 다시 그리지 않게.
//! - `RhwpCacheBudget`: rhwp 안쪽 캐시(쪽 트리 등)가 쪽 수에 비례해 커지지 않게,
//!   마지막 비우기 뒤 새로 그린 쪽 수를 세어 한도를 넘으면 비우라고 알린다.

use std::collections::HashSet;
use std::sync::Arc;

/// SvgCache에 두는 최대 쪽 수.
pub const MAX_SVG_PAGES: usize = 16;
/// SvgCache에 두는 SVG 바이트 합의 최대(48MiB).
pub const MAX_SVG_BYTES: usize = 48 * 1024 * 1024;

/// 쪽 SVG의 LRU 캐시. 항목이 많지 않아(16) 벡터를 최근 순으로 둔다(끝이 가장 최근).
#[derive(Debug, Default)]
pub struct SvgCache {
    entries: Vec<(u32, Arc<str>)>,
    bytes: usize,
}

impl SvgCache {
    /// 있으면 가장 최근에 쓴 것으로 옮기고 돌려준다.
    pub fn get(&mut self, page: u32) -> Option<Arc<str>> {
        let pos = self.entries.iter().position(|(p, _)| *p == page)?;
        let entry = self.entries.remove(pos);
        let svg = entry.1.clone();
        self.entries.push(entry);
        Some(svg)
    }

    /// 넣고, 쪽 수나 바이트 한도를 넘으면 가장 오래 안 쓴 것부터 뺀다.
    /// 혼자서 바이트 한도를 넘는 항목은 넣지 않는다(있던 같은 쪽 항목은 뺀다).
    pub fn put(&mut self, page: u32, svg: Arc<str>) {
        self.remove(page);
        if svg.len() > MAX_SVG_BYTES {
            return;
        }
        self.bytes += svg.len();
        self.entries.push((page, svg));
        while self.entries.len() > MAX_SVG_PAGES || self.bytes > MAX_SVG_BYTES {
            let (_, old) = self.entries.remove(0);
            self.bytes -= old.len();
        }
    }

    pub fn clear(&mut self) {
        self.entries.clear();
        self.bytes = 0;
    }

    /// 들고 있는 쪽 수.
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// 지금 들고 있는 SVG 바이트 합.
    pub fn bytes(&self) -> usize {
        self.bytes
    }

    fn remove(&mut self, page: u32) {
        if let Some(pos) = self.entries.iter().position(|(p, _)| *p == page) {
            let (_, old) = self.entries.remove(pos);
            self.bytes -= old.len();
        }
    }
}

/// 마지막 비우기 뒤 rhwp로 새로 그린 쪽 집합.
#[derive(Debug, Default)]
pub struct RhwpCacheBudget {
    rendered: HashSet<u32>,
}

impl RhwpCacheBudget {
    /// 이만큼 서로 다른 쪽을 그린 뒤 하나 더 그리면 비운다.
    pub const MAX_RENDERED_PAGES: usize = 24;

    /// 쪽 하나를 rhwp로 그렸다고 적는다. 서로 다른 쪽 수가 한도를 넘으면 true.
    /// 같은 쪽을 다시 그린 것은 세지 않는다.
    pub fn note_render(&mut self, page: u32) -> bool {
        self.rendered.insert(page);
        self.rendered.len() > Self::MAX_RENDERED_PAGES
    }

    pub fn reset(&mut self) {
        self.rendered.clear();
    }

    /// 마지막 비우기 뒤 새로 그린 서로 다른 쪽 수.
    pub fn rendered_len(&self) -> usize {
        self.rendered.len()
    }
}

/// 시험용: 쪽 캐시 상태. 다듬기가 실제로 일어났는지 시험이 읽는다.
#[cfg(any(test, feature = "testkit"))]
#[doc(hidden)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CacheStats {
    /// `trim_caches`가 불린 횟수.
    pub trims: u32,
    /// SvgCache에 남은 쪽 수.
    pub svg_pages: usize,
    /// SvgCache에 남은 SVG 바이트 합.
    pub svg_bytes: usize,
    /// 마지막 비우기 뒤 rhwp로 새로 그린 서로 다른 쪽 수.
    pub rendered_since_trim: usize,
}
