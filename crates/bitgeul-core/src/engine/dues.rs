//! 받은 문서의 기한(`/공문`, 읽기만). 규칙은 `crate::brief`에 있고 여기서는 문단을 건네고 문서 자리를 붙인다.
//! 병합 기준을 만들지 않으며(`ensure_base`) 보기만 되는 문서에서도 된다.

#[cfg(feature = "testkit")]
use rhwp::model::document::Document;

use super::walk::Walk;
use super::{DocEngine, EngineError};
use crate::ai::digest::Source;
use crate::ai::ParaRef;
use crate::brief;
use crate::protocol::{DocDue, DocDues, TextPos};

/// 한 번에 주는 기한 수. 넘으면 `total`이 더 크다.
const DUES_MAX: usize = 200;

/// 걷기(`Walk`)의 문단에서 찾는다. 결과의 `para`는 걷기의 순번이다.
fn found(w: &Walk<'_>) -> Vec<brief::Due> {
    let paras: Vec<_> = w.paras.iter().zip(&w.spots).map(|(p, &cell)| brief::Para { text: p.text, cell }).collect();
    brief::find(&paras)
}

/// 상한까지. 넘치면 살펴볼 날짜부터 덜어 낸다. 차례는 그대로다.
fn capped(mut found: Vec<brief::Due>) -> Vec<brief::Due> {
    let sure = found.iter().filter(|d| d.sure).count();
    let (mut yes, mut maybe) = (DUES_MAX, DUES_MAX.saturating_sub(sure));
    found.retain(|d| {
        let left = if d.sure { &mut yes } else { &mut maybe };
        let keep = *left > 0;
        *left = left.saturating_sub(1);
        keep
    });
    found
}

impl DocEngine {
    /// 지금 문서의 기한을 문서 차례로. 문서를 바꾸지 않는다. 결과의 `doc_id`는 비워 둔다.
    pub fn dues(&mut self) -> Result<DocDues, EngineError> {
        self.dues_on(&Walk::new(self.core.document()))
    }

    /// 본문과 표 칸의 문단 모두(문서 차례)와 거기서 찾은 기한([`Self::dues`]와 같은 것). 문서를 바꾸지 않는다.
    pub(crate) fn letter(&self) -> Result<(Vec<Source>, DocDues), EngineError> {
        let w = Walk::new(self.core.document());
        let source = |((p, at), &cell): ((&crate::check::Para<'_>, &TextPos), _)| Source { at: ParaRef::of(at), text: p.text.to_string(), cell };
        let paras = w.paras.iter().zip(&w.at).zip(&w.spots).map(source).collect();
        Ok((paras, self.dues_on(&w)?))
    }

    fn dues_on(&self, w: &Walk<'_>) -> Result<DocDues, EngineError> {
        let found = found(w);
        let total = u32::try_from(found.len()).unwrap_or(u32::MAX);
        let sure_total = u32::try_from(found.iter().filter(|d| d.sure).count()).unwrap_or(u32::MAX);
        let dues = capped(found)
            .into_iter()
            .map(|d| {
                let at = &w.at[d.para];
                let (start, end) = (TextPos { offset: d.range.start, ..at.clone() }, TextPos { offset: d.range.end, ..at.clone() });
                DocDue { start, end, text: d.text, label: d.label, span: d.span, sure: d.sure }
            })
            .collect();
        let outside = super::find::unwalked_paras(self.core.document());
        Ok(DocDues { doc_id: String::new(), revision: self.revision, total, sure_total, dues, outside })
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_cap_drops_dates_to_look_at_before_deadlines() {
        let due = |para: usize, sure| brief::Due { para, range: 0..1, text: String::new(), label: String::new(), span: false, sure };
        let found: Vec<_> = (0..300).map(|i| due(i, i % 2 == 0)).collect();
        let kept = capped(found);
        assert_eq!(kept.len(), DUES_MAX);
        assert_eq!(kept.iter().filter(|d| d.sure).count(), 150);
        assert!(kept.windows(2).all(|w| w[0].para < w[1].para));
        assert_eq!(kept.last().map(|d| d.para), Some(298));
    }
}
