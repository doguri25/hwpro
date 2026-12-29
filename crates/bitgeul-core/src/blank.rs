//! 새 문서의 바탕: rhwp 빈 문서를 내보낸 바이트(M3f).
//!
//! 이 바이트는 "받은 원본"처럼 기존 여는 길(`Source::Bytes`)에 태운다(조사 D3-4 길 1).
//! 일꾼 스레드에서 부른다(내보내기에 조판이 들어 시간이 걸린다).

use rhwp::document_core::queries::document_info::DocumentSummary;
use rhwp::DocumentCore;

use crate::protocol::{CmdError, DocFormat, ErrorCode};

/// rhwp 빈 문서를 만들어 그 형식으로 내보낸다.
/// hwp·hwpx 밖은 `BAD_ARGS`, rhwp가 실패하면 `EDIT_FAILED`(규약의 "INTERNAL"은 `ErrorCode`에 없다.
/// 핵심부가 입력 탓이 아닌 rhwp 내보내기 실패에 쓰는 코드와 맞춘다: `engine/save.rs`·`engine/base.rs`).
pub fn blank_bytes(format: DocFormat) -> Result<Vec<u8>, CmdError> {
    if !matches!(format, DocFormat::Hwp | DocFormat::Hwpx) {
        return Err(CmdError::new(ErrorCode::BadArgs));
    }
    let mut core = DocumentCore::new_empty();
    core.create_blank_document_native().map_err(|_| CmdError::new(ErrorCode::EditFailed))?;
    // rhwp의 바탕에는 그것을 만든 사람의 이름과 날짜가 적혀 있다. 사용자의 문서에 남기지 않는다.
    let none = || Some(String::new());
    core.update_document_summary(DocumentSummary {
        author: none(),
        last_saved_by: none(),
        date: none(),
        created_at: none(),
        last_saved_at: none(),
        ..DocumentSummary::default()
    });
    let out = match format {
        DocFormat::Hwp => core.export_hwp_native(),
        _ => core.export_hwpx_native(),
    };
    out.map_err(|_| CmdError::new(ErrorCode::EditFailed))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn reopen(format: DocFormat) -> DocumentCore {
        let b = blank_bytes(format).unwrap();
        DocumentCore::from_bytes(&b).expect("다시 읽기")
    }

    fn assert_one_empty_paragraph(core: &DocumentCore) {
        let secs = &core.document().sections;
        assert_eq!(secs.len(), 1, "구역 수");
        assert_eq!(secs[0].paragraphs.len(), 1, "문단 수");
        assert_eq!(secs[0].paragraphs[0].text, "", "글");
    }

    #[test]
    fn blank_hwpx_reopens_with_one_empty_paragraph() {
        assert_one_empty_paragraph(&reopen(DocFormat::Hwpx));
    }

    #[test]
    fn blank_hwp_reopens_with_one_empty_paragraph() {
        assert_one_empty_paragraph(&reopen(DocFormat::Hwp));
    }

    /// 새 문서의 정보에 다른 사람의 이름이나 날짜가 없다.
    #[test]
    fn blank_carries_nobody() {
        for format in [DocFormat::Hwp, DocFormat::Hwpx] {
            let s = reopen(format).document_summary();
            let all = [s.title, s.subject, s.author, s.date, s.keywords, s.comments, s.last_saved_by, s.created_at, s.last_saved_at];
            assert!(all.iter().all(|x| x.as_deref().unwrap_or("").is_empty()), "{format:?}: {all:?}");
        }
    }

    #[test]
    fn blank_rejects_other_formats() {
        assert_eq!(blank_bytes(DocFormat::Hwp3).unwrap_err().code, ErrorCode::BadArgs);
        assert_eq!(blank_bytes(DocFormat::Hml).unwrap_err().code, ErrorCode::BadArgs);
    }

    /// mm → HU(1mm = 7200/25.4 HU), 정수 HU로 반올림(쪽 값은 정수 HU로 적힌다).
    fn mm(v: f64) -> f64 {
        (v * 7200.0 / 25.4).round()
    }

    // 잰 값(hwp·hwpx 같음, rhwp 0.9.2): 가로 59528·세로 84186·위 5668·아래 4252·왼 8504·오른 8504·
    // 머리/꼬리말 4252 HU. 계획(조사 D4-8)의 mm를 정수 HU로 반올림한 값(59528·84189·5669·4252·8504·8504)과
    // 세로가 3HU(0.01mm), 위 여백이 1HU 어긋난다. 그래서 쪽 크기는 ±4HU, 여백은 ±1HU로 견준다.
    // 한컴 새 문서와 같은지는 한컴 꾸러미로 사람이 확인한다(T10).
    #[test]
    fn blank_page_is_a4_with_hancom_margins() {
        for format in [DocFormat::Hwp, DocFormat::Hwpx] {
            let core = reopen(format);
            let pd = &core.document().sections[0].section_def.page_def;
            let got = [pd.width, pd.height, pd.margin_top, pd.margin_bottom, pd.margin_left, pd.margin_right];
            let want = [mm(210.0), mm(297.0), mm(20.0), mm(15.0), mm(30.0), mm(30.0)];
            // 쪽 크기(가로·세로)는 ±4HU, 여백은 ±1HU.
            let tol = [4.0, 4.0, 1.0, 1.0, 1.0, 1.0];
            for ((g, w), t) in got.iter().zip(want).zip(tol) {
                assert!((f64::from(*g) - w).abs() <= t, "{format:?}: 쪽 값 {got:?} (원하는 값 {want:?})");
            }
        }
    }
}
