//! 첫 바퀴 B1: PDF 만들기 핵심부(`pdf_export`, `DocManager::export_pdf`, `pages_range::parse`).
//! `cargo test -p bitgeul-core --all-features --test pdf_export`
//!
//! 시간은 `ManualClock`으로만 돌린다(자동 저장이 저절로 돌지 않는다). 파일은 시험마다 만든 임시 폴더에만 쓴다.
//! 글꼴: 이 기계에 한글 글꼴이 없으면 rhwp가 글자를 윤곽선으로 넣는다(`PathsFallback`). 그때는 `/ToUnicode`(글자가
//! 선택되는 PDF)를 단언하지 않고, 그 쪽 번호가 `textAsPaths`에 정직하게 들어 있는지를 단언한다.
#![cfg(feature = "testkit")]

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use bitgeul_core::clock::ManualClock;
use bitgeul_core::commands::{dispatch, Core};
use bitgeul_core::config::CoreConfig;
use bitgeul_core::engine::pdf::{check_pdf, fail_pdf_once};
use bitgeul_core::pages_range::parse;
use bitgeul_core::protocol::{DocFormat, DocStatus, EditCmd, ErrorCode, TextPos};
use bitgeul_core::testkit::{hwpx_fixture, put_slot};
use serde_json::{json, Value};
use tempfile::TempDir;

const LONG: Duration = Duration::from_secs(60);

struct Env {
    core: Core,
    dir: TempDir,
    _data: TempDir,
}

fn env() -> Env {
    let dir = tempfile::tempdir().unwrap();
    let data = tempfile::tempdir().unwrap();
    let mut cfg = CoreConfig::new(data.path().to_path_buf());
    cfg.clock = Arc::new(ManualClock::new(1_000_000));
    // 시험 폴더는 임시 폴더 안이지만 임시 폴더로 보지 않는다(문서 옆에 써야 한다).
    cfg.temp_roots = Vec::new();
    Env { core: Core::with_config(cfg), dir, _data: data }
}

fn four_pages() -> &'static [u8] {
    static BYTES: std::sync::OnceLock<Vec<u8>> = std::sync::OnceLock::new();
    BYTES.get_or_init(|| hwpx_fixture(4))
}

/// `four-pages.hwpx`를 `name`으로 써서 열고 준비될 때까지 기다린다.
fn open(t: &Env, name: &str) -> (String, PathBuf) {
    let path = t.dir.path().join(name);
    std::fs::write(&path, four_pages()).unwrap();
    let id = t.core.docs.open_path(&path).doc_id;
    let s = t.core.docs.wait_settled(&id, LONG).unwrap();
    assert!(matches!(s.status, DocStatus::Ready { .. }), "Ready여야 한다: {s:?}");
    (id, path)
}

fn export(t: &Env, id: &str, range: Option<&str>) -> Result<Value, ErrorCode> {
    let mut args = json!({ "docId": id });
    if let Some(r) = range {
        args["range"] = json!(r);
    }
    dispatch(&t.core, "pdf_export", args).map_err(|e| e.code)
}

/// 폴더의 파일 이름들(정렬).
fn names(dir: &Path) -> Vec<String> {
    let mut v: Vec<String> =
        std::fs::read_dir(dir).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect();
    v.sort();
    v
}

fn contains(hay: &[u8], needle: &[u8]) -> bool {
    !needle.is_empty() && hay.windows(needle.len()).any(|w| w == needle)
}

fn text_as_paths(v: &Value) -> Vec<u64> {
    v["textAsPaths"].as_array().unwrap().iter().map(|n| n.as_u64().unwrap()).collect()
}

/// 글자가 글자로 들어갔으면 `/ToUnicode`(글자를 고르고 찾을 수 있는 PDF)가 있어야 하고,
/// 윤곽선으로 들어갔으면 그 쪽이 모두 `textAsPaths`에 있어야 한다(고른 쪽 안에서).
fn assert_text_honest(bytes: &[u8], v: &Value, picked: &[u64]) {
    let paths = text_as_paths(v);
    for p in &paths {
        assert!(picked.contains(p), "textAsPaths {paths:?}는 고른 쪽 {picked:?} 안이어야 한다");
    }
    if paths.is_empty() {
        assert!(contains(bytes, b"/ToUnicode"), "글자가 글자로 들어갔다면 /ToUnicode가 있어야 한다");
    } else {
        eprintln!("[pdf_export] 이 기계에서는 글자가 윤곽선으로 들어갔다: {paths:?}");
    }
}

#[test]
fn range_parses_forms_and_rejects_out_of_range() {
    // 비면 전체(0부터).
    assert_eq!(parse("", 4), Ok(vec![0, 1, 2, 3]));
    assert_eq!(parse("   ", 4), Ok(vec![0, 1, 2, 3]));
    // 한 쪽, 닫힌 범위, 열린 끝, 열린 처음, 섞기·겹침·차례.
    assert_eq!(parse("2", 4), Ok(vec![1]));
    assert_eq!(parse("1-3", 4), Ok(vec![0, 1, 2]));
    assert_eq!(parse("3-", 4), Ok(vec![2, 3]));
    assert_eq!(parse("-2", 4), Ok(vec![0, 1]));
    assert_eq!(parse(" 4 , 1 - 2 ,2", 4), Ok(vec![0, 1, 3]));
    assert_eq!(parse("1-3,5,8-", 9), Ok(vec![0, 1, 2, 4, 7, 8]));
    assert_eq!(parse("4-4", 4), Ok(vec![3]));
    // 벗어남·잘못된 꼴.
    for bad in ["0", "5", "1-5", "3-1", "1,,2", "a", "1-2-3", "-", "1.5", "+1", "99999999999", "2,", ","] {
        assert_eq!(parse(bad, 4), Err(ErrorCode::PageRange), "{bad:?}");
    }
    // 쪽이 없는 문서.
    assert_eq!(parse("", 0), Err(ErrorCode::PageRange));
}

#[test]
fn export_four_pages_has_four_pages_and_text() {
    let t = env();
    let (id, _) = open(&t, "보고서.hwpx");
    let started = Instant::now();
    let v = export(&t, &id, None).unwrap();
    let took = started.elapsed();
    assert_eq!(v["name"], "보고서.pdf");
    assert_eq!(v["pages"], 4);
    assert_eq!(v["needsPlace"], false);
    let bytes = std::fs::read(t.dir.path().join("보고서.pdf")).unwrap();
    eprintln!("[pdf_export] 4쪽 PDF: {} 바이트, {} ms", bytes.len(), took.as_millis());
    assert!(bytes.starts_with(b"%PDF-"));
    assert!(check_pdf(&bytes, 4));
    assert_text_honest(&bytes, &v, &[1, 2, 3, 4]);
    // 임시 파일이 남지 않는다.
    assert_eq!(names(t.dir.path()), vec!["보고서.hwpx", "보고서.pdf"]);
}

#[test]
fn export_subset_of_pages() {
    let t = env();
    let (id, _) = open(&t, "부분.hwpx");
    let v = export(&t, &id, Some("2-3")).unwrap();
    assert_eq!(v["name"], "부분.pdf");
    assert_eq!(v["pages"], 2);
    let bytes = std::fs::read(t.dir.path().join("부분.pdf")).unwrap();
    assert!(check_pdf(&bytes, 2));
    assert!(!check_pdf(&bytes, 4));
    assert_text_honest(&bytes, &v, &[2, 3]);
    // 한 쪽만.
    let v = export(&t, &id, Some("4")).unwrap();
    assert_eq!(v["name"], "부분 (2).pdf");
    assert_eq!(v["pages"], 1);
    assert!(check_pdf(&std::fs::read(t.dir.path().join("부분 (2).pdf")).unwrap(), 1));
    // 범위 밖이면 PAGE_RANGE이고 파일을 만들지 않는다.
    let before = names(t.dir.path());
    assert_eq!(export(&t, &id, Some("5")), Err(ErrorCode::PageRange));
    assert_eq!(export(&t, &id, Some("3-1")), Err(ErrorCode::PageRange));
    assert_eq!(names(t.dir.path()), before);
    // 인자가 틀리면 BAD_ARGS, 없는 문서는 UNKNOWN_DOC.
    assert_eq!(dispatch(&t.core, "pdf_export", json!({ "docId": id, "range": 3 })).unwrap_err().code, ErrorCode::BadArgs);
    assert_eq!(export(&t, "없는문서", None), Err(ErrorCode::UnknownDoc));
}

#[test]
fn export_never_overwrites_existing_pdf() {
    let t = env();
    let (id, _) = open(&t, "보고서.hwpx");
    let old = t.dir.path().join("보고서.pdf");
    std::fs::write(&old, b"old pdf").unwrap();
    let v = export(&t, &id, None).unwrap();
    assert_eq!(v["name"], "보고서 (2).pdf");
    assert_eq!(std::fs::read(&old).unwrap(), b"old pdf");
    // 끊어진 링크도 있는 이름으로 본다(따라가서 쓰지 않는다).
    #[cfg(unix)]
    std::os::unix::fs::symlink(t.dir.path().join("없는 곳"), t.dir.path().join("보고서 (3).pdf")).unwrap();
    let v = export(&t, &id, None).unwrap();
    #[cfg(unix)]
    assert_eq!(v["name"], "보고서 (4).pdf");
    assert!(check_pdf(&std::fs::read(t.dir.path().join(v["name"].as_str().unwrap())).unwrap(), 4));
    assert_eq!(std::fs::read(&old).unwrap(), b"old pdf");
}

#[test]
fn export_failure_leaves_no_file() {
    let t = env();
    let (id, _) = open(&t, "실패.hwpx");
    let before = names(t.dir.path());
    // 다음 PDF 하나가 끝 표시 없이 나온다 → 임시 파일에 쓴 뒤 다시 읽어 확인할 때 걸린다.
    t.core.docs.engine_for_test(&id, |_| fail_pdf_once()).unwrap();
    assert_eq!(export(&t, &id, None), Err(ErrorCode::PdfFailed));
    // PDF도 임시 파일도 없다.
    assert_eq!(names(t.dir.path()), before);
    // 문서는 그대로 쓸 수 있고 다음 내보내기는 된다.
    let v = export(&t, &id, None).unwrap();
    assert_eq!(v["name"], "실패.pdf");
}

#[test]
fn pdf_has_no_user_or_host_or_tmp_path() {
    let t = env();
    let (id, path) = open(&t, "개인정보.hwpx");
    let v = export(&t, &id, None).unwrap();
    let bytes = std::fs::read(t.dir.path().join(v["name"].as_str().unwrap())).unwrap();
    let mut needles: Vec<String> = Vec::new();
    for key in ["USER", "LOGNAME", "HOME"] {
        if let Ok(v) = std::env::var(key) {
            if v.len() >= 3 && v != "/" {
                needles.push(v);
            }
        }
    }
    let mut host = [0u8; 256];
    // SAFETY: 크기를 맞춘 버퍼 하나를 넘긴다.
    if unsafe { libc::gethostname(host.as_mut_ptr().cast(), host.len()) } == 0 {
        let end = host.iter().position(|&b| b == 0).unwrap_or(host.len());
        let h = String::from_utf8_lossy(&host[..end]).into_owned();
        if h.len() >= 3 {
            needles.push(h);
        }
    }
    let tmp = std::env::temp_dir();
    needles.push(format!("{}/", tmp.to_string_lossy().trim_end_matches('/')));
    needles.push(t.dir.path().to_string_lossy().into_owned());
    needles.push(path.to_string_lossy().into_owned());
    for n in &needles {
        assert!(!contains(&bytes, n.as_bytes()), "PDF에 {n:?}가 들어 있다");
    }
}

/// 빈 누름틀의 안내문은 찍지 않고 채운 값은 찍는다. 글꼴이 없는 기계에서는 글자가 윤곽선이라 글을 찾을 수 없으므로, 안내문만 다른 두
/// 문서의 PDF가 같고 값만 다른 두 문서의 PDF가 다른 것으로 본다. 한글 글꼴이 없으면 한글은 모두 같은 네모로 그려지므로 글은 로마자로 쓴다.
#[test]
fn pdf_has_the_values_of_slots_but_not_their_guides() {
    let t = env();
    let at = TextPos { section: 0, para: 1, offset: 0, cell: vec![] };
    for hwpx in [false, true] {
        let pdf = |guide: &str, value: &str| {
            let mut doc = rhwp::document_core::DocumentCore::from_bytes(four_pages()).unwrap();
            put_slot(&mut doc, &at, guide, if value.is_empty() { guide } else { value });
            let (ext, bytes) = if hwpx { ("hwpx", doc.export_hwpx_native()) } else { ("hwp", doc.export_hwp_native()) };
            let path = t.dir.path().join(format!("{guide}{value}.{ext}"));
            std::fs::write(&path, bytes.unwrap()).unwrap();
            let id = t.core.docs.open_path(&path).doc_id;
            t.core.docs.wait_settled(&id, LONG).unwrap();
            let v = export(&t, &id, Some("1")).unwrap();
            std::fs::read(t.dir.path().join(v["name"].as_str().unwrap())).unwrap()
        };
        let empty = pdf("Type name", "");
        assert!(empty == pdf("Type department", ""), "hwpx={hwpx}: 안내문이 PDF에 들어갔다");
        let filled = pdf("Type name", "Hong");
        assert!(filled != empty && filled != pdf("Type name", "Kim"), "hwpx={hwpx}: 값이 PDF에 없다");
        assert!(filled == pdf("Type department", "Hong"), "hwpx={hwpx}: 채운 틀의 안내문이 PDF에 들어갔다");
    }
}

#[test]
fn export_does_not_touch_doc_state() {
    let t = env();
    let (id, path) = open(&t, "그대로.hwpx");
    let at = TextPos { section: 0, para: 0, offset: 0, cell: vec![] };
    t.core.docs.edit(&id, vec![EditCmd::InsertText { at, text: "저장 안 한 글".into() }]).unwrap();
    let before = t.core.docs.status(&id).unwrap();
    assert!(matches!(&before.status, DocStatus::Ready { revision, .. } if *revision > 0), "{before:?}");
    let file_before = std::fs::read(&path).unwrap();
    let v = export(&t, &id, None).unwrap();
    assert_eq!(v["pages"], 4);
    // 수정 번호·저장 상태·지난 모습 수·이름이 그대로다.
    assert_eq!(t.core.docs.status(&id).unwrap(), before);
    // 문서 파일 바이트가 그대로다(내보내기가 저장하지 않는다).
    assert_eq!(std::fs::read(&path).unwrap(), file_before);
    assert_eq!(std::fs::read(&path).unwrap(), four_pages());
    // 되돌리기 기록도 그대로: 한 번 되돌리면 넣은 글이 빠진다.
    let undone = t.core.docs.undo(&id).unwrap();
    assert!(undone.is_some(), "되돌릴 것이 남아 있어야 한다");
    assert_eq!(t.core.docs.undo(&id).unwrap(), None);
}

#[test]
fn untitled_doc_needs_place() {
    let t = env();
    // 이름 없는 새 문서.
    let s = t.core.docs.new_doc(DocFormat::Hwpx).unwrap();
    t.core.docs.wait_settled(&s.doc_id, LONG).unwrap();
    let v = export(&t, &s.doc_id, None).unwrap();
    assert_eq!(v, json!({ "name": null, "pages": 0, "textAsPaths": [], "needsPlace": true }));
    // 바이트로 연 문서(저장 자리가 없다).
    let s = t.core.docs.open_bytes("받은.hwpx", four_pages().to_vec());
    t.core.docs.wait_settled(&s.doc_id, LONG).unwrap();
    assert_eq!(export(&t, &s.doc_id, None).unwrap()["needsPlace"], true);
    // 어디에도 PDF가 생기지 않았다.
    assert!(names(t.dir.path()).is_empty());
    let mut stack = vec![t._data.path().to_path_buf()];
    while let Some(d) = stack.pop() {
        for e in std::fs::read_dir(&d).unwrap() {
            let p = e.unwrap().path();
            if p.is_dir() {
                stack.push(p);
            } else {
                assert_ne!(p.extension().and_then(|e| e.to_str()), Some("pdf"), "PDF가 생겼다");
            }
        }
    }
    // 다른 자리 쓰기(`export_pdf_to`, 앱의 저장 대화 상자)는 이름 없는 문서도 쓴다.
    let target = t.dir.path().join("고른 자리.pdf");
    let w = t.core.docs.export_pdf_to(&s.doc_id, &target, Some("1")).unwrap();
    assert_eq!((w.name.as_str(), w.pages), ("고른 자리.pdf", 1));
    assert!(check_pdf(&std::fs::read(&target).unwrap(), 1));
    // 확장자가 없으면 붙이고 겹치면 (2).
    let w = t.core.docs.export_pdf_to(&s.doc_id, &t.dir.path().join("고른 자리"), None).unwrap();
    assert_eq!(w.name, "고른 자리 (2).pdf");
    // 없는 폴더는 WRITE_FAILED.
    assert_eq!(
        t.core.docs.export_pdf_to(&s.doc_id, &t.dir.path().join("없음/a.pdf"), None).unwrap_err(),
        ErrorCode::WriteFailed
    );
}

/// PDF에 든 글꼴 이름(`/BaseFont`)들. 압축해 묶은 개체도 풀어 본다.
fn base_fonts(pdf: &[u8]) -> Vec<String> {
    use std::io::Read as _;
    let find = |hay: &[u8], needle: &[u8], from: usize| hay[from..].windows(needle.len()).position(|w| w == needle).map(|i| i + from);
    let mut texts = vec![pdf.to_vec()];
    let mut at = 0;
    while let Some(i) = find(pdf, b"stream\n", at) {
        at = i + 7;
        let mut out = Vec::new();
        if flate2::read::ZlibDecoder::new(&pdf[at..]).read_to_end(&mut out).is_ok() {
            texts.push(out);
        }
    }
    let mut names = Vec::new();
    for t in &texts {
        let mut at = 0;
        while let Some(i) = find(t, b"/BaseFont", at) {
            at = i + 9;
            let rest = String::from_utf8_lossy(&t[at..(at + 80).min(t.len())]).into_owned();
            names.extend(rest.split('/').nth(1).and_then(|n| n.split([' ', '\n', '\r', '>']).next()).map(str::to_string));
        }
    }
    names.sort();
    names.dedup();
    names
}

/// 화면에서 고른 글꼴이 PDF에도 그 모양으로 들어간다: 이 컴퓨터에 깔려 있지 않아도 앱에 실린 글꼴로 만든다.
/// 만드는 동안 푼 글꼴 폴더는 남지 않는다.
#[test]
fn bundled_fonts_are_embedded_in_the_pdf() {
    let mut t = env();
    let repo = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut cfg = t.core.config().clone();
    cfg.doc_fonts = Some(Arc::new(bitgeul_core::docfonts::FontDirs::in_repo(&repo)));
    let cache = cfg.cache_dir.clone();
    t.core = Core::with_config(cfg);

    // 내장된 글꼴의 이름은 `/BaseFont /ABCDEF+이름` 꼴이다. 묶인 개체는 풀어서 본다.
    let embedded = |font: &str, file: &str| {
        let (id, _) = open(&t, &format!("{font}.hwpx"));
        let at = |offset| TextPos { section: 0, para: 1, offset, cell: vec![] };
        let props = bitgeul_core::protocol::CharProps { font: Some(font.into()), ..Default::default() };
        t.core.docs.edit(&id, vec![EditCmd::FormatChars { start: at(0), end: at(2), props }]).unwrap();
        let v = export(&t, &id, Some("1")).unwrap();
        assert_eq!(text_as_paths(&v), Vec::<u64>::new(), "{font}: 글자가 윤곽선으로 들어갔다");
        let bytes = std::fs::read(t.dir.path().join(v["name"].as_str().unwrap())).unwrap();
        let names = base_fonts(&bytes);
        assert!(names.iter().any(|n| n.contains(file)), "{font}이 PDF에 없다: {names:?}");
    };
    embedded("나눔명조", "NanumMyeongjo");
    embedded("궁서", "Gungsuh");
    embedded("고운바탕", "GowunBatang");
    embedded("돋움", "Dotum");
    embedded("굴림", "Gulim");
    let left: Vec<String> = std::fs::read_dir(&cache)
        .map(|d| d.flatten().map(|e| e.file_name().to_string_lossy().into_owned()).filter(|n| n.starts_with("pdf-fonts-")).collect())
        .unwrap_or_default();
    assert_eq!(left, Vec::<String>::new());
}
