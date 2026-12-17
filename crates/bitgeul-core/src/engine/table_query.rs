//! `doc_tables`: 쪽 위 표와 칸 네모(M3e). T2는 빈 목록만 돌려주고 T8이 채운다.

use super::error::EngineError;
use super::DocEngine;
use crate::protocol::{DocTables, PageTables};

impl DocEngine {
    /// `pages`(0~8개)의 쪽 표 목록. 쪽마다 표가 없으면 빈 목록, 같은 쪽을 거듭 주면 한 번만 싣는다. 결과의 `doc_id`는 비워 둔다.
    pub fn tables(&mut self, pages: &[u32]) -> Result<DocTables, EngineError> {
        let mut seen: Vec<u32> = Vec::new();
        let mut result = Vec::new();
        for &page in pages {
            if seen.contains(&page) {
                continue;
            }
            seen.push(page);
            result.push(PageTables { page, tables: Vec::new() });
        }
        Ok(DocTables { doc_id: String::new(), revision: self.revision, pages: result })
    }
}
