//! 공문 표기 검사(두 번째 바퀴 K1)에 문서의 글을 건네고, 찾은 곳에 문서 자리·잠김·쪽을 붙인다.
//! 규칙은 모두 `crate::check`에 있다. 본문과 표 칸만 걷는다(문단 글 → 그 문단의
//! 표 칸 문단, `walk.rs`). 찾기(`find.rs`)와 달리 머리말·각주·글상자의 글은 보지 않는다.

#[cfg(feature = "testkit")]
use rhwp::model::document::Document;

use super::edit::{control_inside, range_text};
use super::walk::Walk;
use super::{DocEngine, EngineError};
use crate::check;
use crate::preserve::Need;
use crate::protocol::{CheckFinding, CheckResult, TextPos, CHECK_MAX_FINDINGS};

impl DocEngine {
    /// 지금 문서를 살핀다. 찾기와 같은 차례로 조합 칸을 비우고, 고칠 수 있으면 병합 기준을 만든다(잠김을 알려고).
    /// 결과의 `doc_id`는 비워 둔다.
    pub fn check(&mut self) -> Result<CheckResult, EngineError> {
        self.clear_composition()?;
        let base = if self.editability.editable { self.ensure_base().ok() } else { None };
        self.ensure_page_index();

        let w = Walk::new(self.core.document());
        let found = check::run(&w.paras);
        let total = u32::try_from(found.len()).unwrap_or(u32::MAX);
        let findings = found
            .into_iter()
            .take(CHECK_MAX_FINDINGS)
            .map(|f| {
                let (p, at) = (w.src[f.para], &w.at[f.para]);
                let (a, b) = (f.range.start, f.range.end);
                let start = TextPos { offset: a, ..at.clone() };
                let locked = match &base {
                    None => true,
                    Some(base) => {
                        control_inside(p, a, b) || (!self.skips_locks() && self.pos_locked(base, &start, Need::Text))
                    }
                };
                let (page, last_page) = self.page_index.hint((at.section, at.para));
                CheckFinding {
                    id: f.id,
                    rule: f.rule,
                    end: TextPos { offset: b, ..at.clone() },
                    start,
                    text: range_text(p, a, b),
                    message: f.message,
                    fix: f.fix,
                    sure: f.sure,
                    page,
                    last_page,
                    locked,
                }
            })
            .collect();
        Ok(CheckResult { doc_id: String::new(), revision: self.revision, total, findings })
    }
}

/// 재기용: 조판 없이 읽은 문서 하나를 규칙으로 살핀다. (문단 글들, 찾은 곳, 규칙에 걸린 시간)
#[cfg(feature = "testkit")]
#[doc(hidden)]
pub fn check_document_for_test(doc: &Document) -> (Vec<String>, Vec<check::Finding>, std::time::Duration) {
    let w = Walk::new(doc);
    let t = std::time::Instant::now();
    let found = check::run(&w.paras);
    let took = t.elapsed();
    (w.paras.iter().map(|p| p.text.to_string()).collect(), found, took)
}
