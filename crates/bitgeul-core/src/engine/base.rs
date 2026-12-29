//! 원본 기준 R0'(docs/dev/M2-조사.md 2.1). 처음 문서를 바꾸기 직전에 한 번 만든다.
//!
//! - hwp: DocInfo와 구역들의 raw 스트림을 잠깐 떼고 `export_hwp_native` → 되돌린다. 편집한 구역은
//!   rhwp가 통째 재직렬화하므로(raw_stream = None) 비교 기준도 재직렬화본이어야 한다. raw를 떼면 rhwp의 칸 줄 캐시
//!   갱신(rhwp가 쓴 구역만)도 타지 않는다. R1도 그 갱신을 타지 않게 내보낸다(`save::TagsHidden`).
//! - hwpx: `preserve::export_hwpx`. 저장과 같이 안내문을 글로 넣어 둔 채로 뜬다(`slot::Spelled`).

use rhwp::DocumentCore;

use super::error::EngineError;
use super::slot::Spelled;
use crate::preserve::export_hwpx;
use crate::protocol::DocFormat;

pub(crate) fn capture_r0(core: &mut DocumentCore, format: DocFormat) -> Result<Vec<u8>, EngineError> {
    match format {
        DocFormat::Hwp => {
            let doc = core.document_mut();
            let doc_info_raw = doc.doc_info.raw_stream.take();
            let section_raw: Vec<_> = doc.sections.iter_mut().map(|s| s.raw_stream.take()).collect();
            let result = core.export_hwp_native();
            // 실패해도 raw 스트림은 반드시 되돌린다(고치지 않은 구역의 원본 재사용이 걸려 있다).
            let doc = core.document_mut();
            doc.doc_info.raw_stream = doc_info_raw;
            for (s, raw) in doc.sections.iter_mut().zip(section_raw) {
                s.raw_stream = raw;
            }
            result.map_err(|e| EngineError::edit_failed(format!("R0' 만들기(hwp): {e}")))
        }
        DocFormat::Hwpx => export_hwpx(&Spelled::new(core, format))
            .map_err(|e| EngineError::edit_failed(format!("R0' 만들기(hwpx): {e}"))),
        DocFormat::Hwp3 | DocFormat::Hml | DocFormat::Markdown | DocFormat::Odt => Err(EngineError::not_editable()),
    }
}
