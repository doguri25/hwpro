//! 받은 문서의 기한(`/공문`, 읽기만). 규칙은 `crate::brief`에 있고 여기서는 문단을 건네고 문서 자리를 붙인다.
//! 병합 기준을 만들지 않으며(`ensure_base`) 보기만 되는 문서에서도 된다.

#[cfg(feature = "testkit")]
use rhwp::model::document::Document;

use super::walk::Walk;
use super::{DocEngine, EngineError};
use crate::brief;
use crate::protocol::{DocDue, DocDues, TextPos};

/// 한 번에 주는 기한 수. 넘으면 `total`이 더 크다.
const DUES_MAX: usize = 200;

/// 걷기(`Walk`)의 문단에서 찾는다. 결과의 `para`는 걷기의 순번이다.
fn found(w: &Walk<'_>) -> Vec<brief::Due> {
    let paras: Vec<_> = w.paras.iter().zip(&w.spots).map(|(p, &cell)| brief::Para { text: p.text, cell }).collect();
    brief::find(&paras)
}

impl DocEngine {
    /// 지금 문서의 기한을 문서 차례로. 문서를 바꾸지 않는다. 결과의 `doc_id`는 비워 둔다.
    pub fn dues(&mut self) -> Result<DocDues, EngineError> {
        let w = Walk::new(self.core.document());
        let found = found(&w);
        let total = u32::try_from(found.len()).unwrap_or(u32::MAX);
        let dues = found
            .into_iter()
            .take(DUES_MAX)
            .map(|d| {
                let at = &w.at[d.para];
                let (start, end) = (TextPos { offset: d.range.start, ..at.clone() }, TextPos { offset: d.range.end, ..at.clone() });
                DocDue { start, end, text: d.text, label: d.label, span: d.span }
            })
            .collect();
        let outside = super::find::unwalked_paras(self.core.document());
        Ok(DocDues { doc_id: String::new(), revision: self.revision, total, dues, outside })
    }
}

/// 재기용: 조판 없이 읽은 문서 하나에서 찾는다. (찾은 것마다 (문단 글, 기한), 걷기와 찾기에 걸린 시간)
#[cfg(feature = "testkit")]
#[doc(hidden)]
pub fn dues_for_test(doc: &Document) -> (Vec<(String, brief::Due)>, std::time::Duration) {
    let t = std::time::Instant::now();
    let w = Walk::new(doc);
    let found = found(&w);
    let _ = super::find::unwalked_paras(doc);
    let took = t.elapsed();
    (found.into_iter().map(|d| (w.paras[d.para].text.to_string(), d)).collect(), took)
}
