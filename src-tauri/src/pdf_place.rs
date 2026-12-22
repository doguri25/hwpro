//! PDF "다른 곳에…" 저장 대화 상자(첫 바퀴 B4). 화면은 경로를 다루지 않는다: 대화 상자도 고른 경로도 Rust 안에서만 쓰고,
//! 화면에는 `pdf_export`와 같은 모양의 결과(이름·쪽 수·그림으로 들어간 쪽)만 간다.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use bitgeul_core::commands::{Core, PdfExported};
use bitgeul_core::protocol::{CmdError, ErrorCode};
use tauri::{AppHandle, State};
use tauri_plugin_dialog::DialogExt;

/// 대화 상자가 처음 채울 이름: 문서 이름의 확장자(`.hwp`·`.hwpx`)를 `.pdf`로 바꾼다. 확장자가 없으면 `.pdf`를 붙인다.
pub fn pdf_file_name(doc_name: &str) -> String {
    let stem = match doc_name.rsplit_once('.') {
        Some((stem, ext)) if !stem.is_empty() && !ext.is_empty() && ext.len() <= 5 && ext.chars().all(|c| c.is_ascii_alphanumeric()) => stem,
        _ => doc_name,
    };
    format!("{stem}.pdf")
}

/// `.pdf`를 적지 않은 이름이면 붙은 이름. 저장 대화 상자는 적은 이름만 보고 덮어쓸지 묻는다.
fn added_name(target: &Path) -> Option<PathBuf> {
    if target.extension().is_some_and(|e| e.eq_ignore_ascii_case("pdf")) {
        return None;
    }
    let mut name = target.file_name()?.to_os_string();
    name.push(".pdf");
    Some(target.with_file_name(name))
}

/// 고른 자리 `target`에 쓰고 `pdf_export`와 같은 응답으로 바꾼다(대화 상자 없이도 시험할 수 있게 떼어 둠).
/// `.pdf`를 붙인 이름에 이미 무엇이 있으면 쓰지 않고 `NAME_TAKEN`. 붙이는 일은 핵심부가 하며, 그사이 생긴 파일도 덮지 않는다.
pub fn export_to(core: &Core, doc_id: &str, target: &Path, range: Option<&str>) -> Result<PdfExported, CmdError> {
    if added_name(target).is_some_and(|p| std::fs::symlink_metadata(p).is_ok()) {
        return Err(CmdError::new(ErrorCode::NameTaken));
    }
    core.docs.export_pdf_to(doc_id, target, range).map(PdfExported::from).map_err(CmdError::new)
}

/// `pdf_save_dialog { docId, range? }`: 저장 대화 상자(필터 PDF)로 고른 자리에 PDF를 쓴다.
/// 취소하면 `null`(아무 일도 없다). 쓰기 오류는 `pdf_export`와 같은 코드(`PAGE_RANGE`·`PDF_FAILED`·`WRITE_FAILED`…)와 `NAME_TAKEN`.
#[tauri::command]
pub async fn pdf_save_dialog(
    app: AppHandle,
    core: State<'_, Arc<Core>>,
    doc_id: String,
    range: Option<String>,
) -> Result<Option<PdfExported>, CmdError> {
    let core = core.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        let (name, dir) = core.docs.save_as_hint(&doc_id).map_err(CmdError::new)?;
        let mut dialog = app.dialog().file().add_filter("PDF", &["pdf"]).set_file_name(pdf_file_name(&name));
        if let Some(dir) = dir {
            dialog = dialog.set_directory(dir);
        }
        let Some(picked) = dialog.blocking_save_file() else {
            return Ok(None);
        };
        let path = picked.into_path().map_err(|_| CmdError::new(ErrorCode::WriteFailed))?;
        export_to(&core, &doc_id, &path, range.as_deref().filter(|r| !r.trim().is_empty())).map(Some)
    })
    .await
    .unwrap_or_else(|_| Err(CmdError::new(ErrorCode::EngineGone)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use bitgeul_core::commands::dispatch;
    use bitgeul_core::testkit::write_fixture_dir;
    use serde_json::json;

    #[test]
    fn file_name_swaps_extension_for_pdf() {
        assert_eq!(pdf_file_name("보고서.hwp"), "보고서.pdf");
        assert_eq!(pdf_file_name("새 문서 1.hwpx"), "새 문서 1.pdf");
        assert_eq!(pdf_file_name("a.b.hwp"), "a.b.pdf");
        assert_eq!(pdf_file_name("이름"), "이름.pdf");
        assert_eq!(pdf_file_name(".hwp"), ".hwp.pdf");
    }

    #[test]
    fn export_to_writes_chosen_path_and_matches_command_shape() {
        let dir = std::env::temp_dir().join(format!("bitgeul-pdfplace-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let files = write_fixture_dir(&dir.join("fix")).unwrap();
        let four = files.iter().find(|p| p.ends_with("four-pages.hwpx")).unwrap().clone();
        let core = Core::new();
        let opened = core.docs.open_path(&four);
        core.docs.wait_settled(&opened.doc_id, std::time::Duration::from_secs(60)).unwrap();
        let out = dir.join("고른곳.pdf");
        std::fs::create_dir_all(&dir).unwrap();
        let got = export_to(&core, &opened.doc_id, &out, Some("1-2")).unwrap();
        assert_eq!(got.name.as_deref(), Some("고른곳.pdf"));
        assert_eq!(got.pages, 2);
        assert!(!got.needs_place);
        assert!(std::fs::read(&out).unwrap().starts_with(b"%PDF-"));
        // 화면이 보는 JSON은 `pdf_export` 응답과 같은 키를 쓴다.
        let beside = dispatch(&core, "pdf_export", json!({ "docId": opened.doc_id, "range": "1" })).unwrap();
        let mine = serde_json::to_value(&got).unwrap();
        let mut a: Vec<_> = beside.as_object().unwrap().keys().cloned().collect();
        let mut b: Vec<_> = mine.as_object().unwrap().keys().cloned().collect();
        a.sort();
        b.sort();
        assert_eq!(a, b);
        // 확장자 없이 적으면 붙인다. 붙인 이름은 대화 상자가 덮어쓸지 묻지 않았으니 이미 있으면 쓰지 않는다.
        let before = std::fs::read(&out).unwrap();
        let taken = export_to(&core, &opened.doc_id, &dir.join("고른곳"), Some("1")).unwrap_err();
        assert_eq!(taken.code, ErrorCode::NameTaken);
        assert_eq!(std::fs::read(&out).unwrap(), before, "있던 파일은 그대로");
        std::fs::create_dir(dir.join("폴더.pdf")).unwrap();
        let taken = export_to(&core, &opened.doc_id, &dir.join("폴더"), Some("1")).unwrap_err();
        assert_eq!(taken.code, ErrorCode::NameTaken);
        let names = || {
            let mut v: Vec<_> = std::fs::read_dir(&dir).unwrap().map(|e| e.unwrap().file_name()).collect();
            v.sort();
            v
        };
        assert_eq!(names(), ["fix", "고른곳.pdf", "폴더.pdf"], "다른 이름으로도 쓰지 않는다");
        let added = export_to(&core, &opened.doc_id, &dir.join("보고서 1.2"), Some("1")).unwrap();
        assert_eq!(added.name.as_deref(), Some("보고서 1.2.pdf"));
        assert!(std::fs::read(dir.join("보고서 1.2.pdf")).unwrap().starts_with(b"%PDF-"));
        // 확장자까지 적은 이름은 대화 상자가 물었으니 덮는다(대문자도 확장자다).
        assert_eq!(export_to(&core, &opened.doc_id, &out, Some("1")).unwrap().pages, 1);
        assert_ne!(std::fs::read(&out).unwrap(), before);
        assert_eq!(export_to(&core, &opened.doc_id, &dir.join("큰.PDF"), Some("1")).unwrap().name.as_deref(), Some("큰.PDF"));
        // 쪽 범위가 틀리면 PAGE_RANGE, 파일은 그대로.
        let bad = export_to(&core, &opened.doc_id, &dir.join("나쁨.pdf"), Some("9")).unwrap_err();
        assert_eq!(bad.code, ErrorCode::PageRange);
        assert!(!dir.join("나쁨.pdf").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
