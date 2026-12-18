//! 새 문서 만들기·이름 없는 자리·자동 저장(M3f T2).
//! `cargo test -p bitgeul-core --all-features --test new_doc`
//!
//! 자료 폴더는 시험마다 따로 만든 임시 폴더다. 시간은 `ManualClock`으로만 돌린다(`save_session.rs`와 같은 틀).
#![cfg(feature = "testkit")]

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use bitgeul_core::clock::ManualClock;
use bitgeul_core::commands::{dispatch, Core};
use bitgeul_core::config::{CoreConfig, SaveTiming};
use bitgeul_core::engine::DocEngine;
use bitgeul_core::preserve::text_walk;
use bitgeul_core::protocol::{
    CmdError, DocFormat, DocStatus, DocSummary, EditCmd, ErrorCode, Motion, NewDocInfo, SaveReason, SaveState, TextPos,
};
use serde_json::{json, Value};
use tempfile::TempDir;

const LONG: Duration = Duration::from_secs(30);
const QUIET: u64 = 50;
const MAX_INTERVAL: u64 = 200;

struct Env {
    core: Core,
    clock: Arc<ManualClock>,
    data: TempDir,
}

fn env_roots(roots: impl FnOnce(&Path) -> Vec<PathBuf>) -> Env {
    let data = tempfile::tempdir().unwrap();
    let clock = Arc::new(ManualClock::new(1_765_843_200_000));
    let mut cfg = CoreConfig::new(data.path().to_path_buf());
    cfg.clock = clock.clone();
    cfg.save = SaveTiming { quiet_ms: QUIET, max_interval_ms: MAX_INTERVAL };
    cfg.temp_roots = roots(data.path());
    Env { core: Core::with_config(cfg), clock, data }
}

fn env() -> Env {
    env_roots(|_| Vec::new())
}

fn pos(para: u32, offset: u32) -> TextPos {
    TextPos { section: 0, para, offset, cell: vec![] }
}

struct Ready {
    editable: bool,
    original_kept: bool,
    save: SaveState,
}

trait ReadyExt {
    fn ready(&self) -> Ready;
}

impl ReadyExt for DocSummary {
    fn ready(&self) -> Ready {
        match &self.status {
            DocStatus::Ready { editable, original_kept, save, .. } => {
                Ready { editable: editable.editable, original_kept: *original_kept, save: *save }
            }
            other => panic!("Ready여야 한다: {other:?}"),
        }
    }
}

impl Env {
    fn raw(&self, name: &str, args: Value) -> Result<Value, CmdError> {
        dispatch(&self.core, name, args)
    }

    fn call(&self, name: &str, args: Value) -> DocSummary {
        let v = self.raw(name, args).unwrap_or_else(|e| panic!("{name} 실패: {e:?}"));
        serde_json::from_value(v).unwrap()
    }

    fn call_err(&self, name: &str, args: Value) -> ErrorCode {
        match self.raw(name, args) {
            Ok(v) => panic!("{name}가 실패해야 한다: {v}"),
            Err(e) => e.code,
        }
    }

    fn new_doc(&self) -> DocSummary {
        self.call("doc_new", json!({}))
    }

    fn wait_ready(&self, id: &str) -> Ready {
        let s = self.core.docs.wait_settled(id, LONG).unwrap();
        s.ready()
    }

    fn summary(&self, id: &str) -> DocSummary {
        self.core.docs.status(id).unwrap()
    }

    fn save_state(&self, id: &str) -> SaveState {
        self.summary(id).ready().save
    }

    /// 문서 글 전체(문단은 `\n`으로 잇는다).
    fn text(&self, id: &str) -> String {
        self.wait_ready(id);
        let end = self.core.docs.move_caret(id, pos(0, 0), Motion::DocEnd, None).unwrap().pos;
        self.core.docs.text(id, pos(0, 0), end).unwrap()
    }

    fn edit(&self, id: &str, cmd: EditCmd) {
        self.wait_ready(id);
        self.core.docs.edit(id, vec![cmd]).expect("편집");
    }

    /// 첫 문단 끝에 이어 쓴다.
    fn insert(&self, id: &str, text: &str) {
        let end = self.para_end(id, 0);
        self.edit(id, EditCmd::InsertText { at: end, text: text.into() });
    }

    /// 문단 끝 자리(빈 문서의 문단은 한 줄이다).
    fn para_end(&self, id: &str, para: u32) -> TextPos {
        self.wait_ready(id);
        self.core.docs.move_caret(id, pos(para, 0), Motion::LineEnd, None).unwrap().pos
    }

    fn undo(&self, id: &str) {
        self.core.docs.undo(id).expect("되돌리기");
    }

    /// 조용한 시간을 넘기고 저장이 끝나기를 기다린다.
    fn quiet_save(&self, id: &str) -> SaveState {
        self.clock.advance(QUIET + 10);
        self.core.docs.wait_saved(id, LONG).unwrap()
    }

    fn flush(&self, id: &str) {
        self.call("doc_flush", json!({ "docId": id }));
    }

    fn untitled_dir(&self) -> PathBuf {
        self.data.path().join("untitled")
    }

    /// 이름 없는 폴더의 파일 이름(정렬). 폴더가 없으면 빈 목록.
    fn untitled_files(&self) -> Vec<String> {
        let Ok(rd) = std::fs::read_dir(self.untitled_dir()) else { return Vec::new() };
        let mut v: Vec<String> = rd.flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
        v.sort();
        v
    }

    /// 이름 없는 파일을 다시 열어 문단 글.
    fn reopen_paras(&self, file: &str) -> Vec<String> {
        let bytes = std::fs::read(self.untitled_dir().join(file)).unwrap();
        let e = DocEngine::open(&bytes).expect("저장한 파일이 열려야 한다");
        text_walk(e.core_for_test())
    }

    fn reopen_text(&self, file: &str) -> String {
        self.reopen_paras(file).join("\n")
    }

    /// 보관함(`history/`)에 무엇이든 있는가.
    fn history_dir_exists(&self) -> bool {
        let h = self.data.path().join("history");
        std::fs::read_dir(h).is_ok_and(|mut rd| rd.next().is_some())
    }

    fn close(&self, id: &str) {
        self.raw("doc_close", json!({ "docId": id })).unwrap();
    }
}

#[test]
fn doc_new_opens_blank_hwpx_named_1() {
    let t = env();
    let s = t.call("doc_new", json!({}));
    assert_eq!(s.name, "새 문서 1");
    assert!(matches!(s.status, DocStatus::Opening { .. }), "{s:?}");
    assert_eq!(s.new_doc, Some(NewDocInfo { untitled: true, blank: true }));
    let r = t.wait_ready(&s.doc_id);
    assert!(r.editable && !r.original_kept);
    assert_eq!(t.summary(&s.doc_id).format, Some(DocFormat::Hwpx));
    assert_eq!(t.summary(&s.doc_id).new_doc, Some(NewDocInfo { untitled: true, blank: true }));
    assert_eq!(t.text(&s.doc_id), "");
}

#[test]
fn doc_new_hwp() {
    let t = env();
    let s = t.call("doc_new", json!({ "format": "hwp" }));
    assert_eq!(s.name, "새 문서 1");
    let r = t.wait_ready(&s.doc_id);
    assert!(r.editable && !r.original_kept);
    assert_eq!(t.summary(&s.doc_id).format, Some(DocFormat::Hwp));
    let s = t.call("doc_new", json!({ "format": "hwpx" }));
    t.wait_ready(&s.doc_id);
    assert_eq!(t.summary(&s.doc_id).format, Some(DocFormat::Hwpx));
}

#[test]
fn doc_new_rejects_hwp3() {
    let t = env();
    assert_eq!(t.call_err("doc_new", json!({ "format": "hwp3" })), ErrorCode::BadArgs);
    assert_eq!(t.call_err("doc_new", json!({ "format": "hml" })), ErrorCode::BadArgs);
    assert_eq!(t.call_err("doc_new", json!({ "format": "pdf" })), ErrorCode::BadArgs);
    assert!(t.core.docs.list().is_empty());
}

#[test]
fn untouched_new_doc_writes_no_file() {
    let t = env();
    let s = t.new_doc();
    t.wait_ready(&s.doc_id);
    t.flush(&s.doc_id);
    t.clock.advance(MAX_INTERVAL * 2);
    assert_eq!(t.core.docs.wait_saved(&s.doc_id, LONG).unwrap(), SaveState::Saved);
    assert!(t.untitled_files().is_empty());
    assert!(!t.history_dir_exists()); // 보관 없음
}

#[test]
fn first_edit_autosaves_into_untitled_dir() {
    let t = env();
    let s = t.new_doc();
    t.insert(&s.doc_id, "가나다");
    assert_eq!(t.quiet_save(&s.doc_id), SaveState::Saved);
    let files = t.untitled_files();
    assert_eq!(files.len(), 1, "{files:?}");
    assert_eq!(files[0], "1765843200000-1.hwpx");
    assert_eq!(t.reopen_text(&files[0]), "가나다");
    assert_eq!(t.save_state(&s.doc_id), SaveState::Saved);
    let sum = t.summary(&s.doc_id);
    assert!(!sum.ready().original_kept);
    assert_eq!(sum.new_doc, Some(NewDocInfo { untitled: true, blank: false }));
    assert!(!t.history_dir_exists());

    // 두 번째 저장은 같은 파일에 제자리로(지문 확인 길).
    t.insert(&s.doc_id, "라");
    assert_eq!(t.quiet_save(&s.doc_id), SaveState::Saved);
    assert_eq!(t.untitled_files(), vec!["1765843200000-1.hwpx".to_string()]);
    assert_eq!(t.reopen_text(&files[0]), "가나다라");
    assert!(!t.summary(&s.doc_id).ready().original_kept);
    assert!(!t.history_dir_exists());
}

#[test]
fn autosave_in_temp_data_dir_is_not_temp_folder() {
    // 자료 폴더가 임시 폴더 규칙 아래에 있어도(시험·`default_config`) 이름 없는 자리는 TempFolder가 아니다.
    let t = env_roots(|data| {
        let mut roots = bitgeul_core::fsio::default_temp_roots();
        roots.push(data.to_path_buf());
        roots
    });
    let s = t.new_doc();
    t.insert(&s.doc_id, "임시");
    assert_eq!(t.quiet_save(&s.doc_id), SaveState::Saved);
    assert_eq!(t.untitled_files().len(), 1);
    t.insert(&s.doc_id, "둘");
    assert_eq!(t.quiet_save(&s.doc_id), SaveState::Saved);
    assert_eq!(t.reopen_text(&t.untitled_files()[0]), "임시둘");
}

#[test]
fn split_paragraph_save_reopen_hwpx_and_hwp() {
    for f in ["hwpx", "hwp"] {
        let t = env();
        let s = t.call("doc_new", json!({ "format": f }));
        t.insert(&s.doc_id, "첫 문단");
        let end = t.para_end(&s.doc_id, 0);
        t.edit(&s.doc_id, EditCmd::SplitParagraph { at: end });
        t.edit(&s.doc_id, EditCmd::InsertText { at: pos(1, 0), text: "둘째 문단".into() });
        // 저장 길은 병합·단위 검사·검증을 그대로 지난다(실패면 Problem).
        assert_eq!(t.quiet_save(&s.doc_id), SaveState::Saved, "{f}");
        let files = t.untitled_files();
        assert_eq!(files.len(), 1, "{f}: {files:?}");
        assert!(files[0].ends_with(&format!("-1.{f}")), "{f}: {files:?}");
        assert_eq!(t.reopen_paras(&files[0]), vec!["첫 문단".to_string(), "둘째 문단".to_string()], "{f}");
    }
}

#[test]
fn two_new_docs_keep_own_files() {
    let t = env();
    let a = t.new_doc();
    let b = t.new_doc();
    assert_eq!((a.name.as_str(), b.name.as_str()), ("새 문서 1", "새 문서 2"));
    t.insert(&a.doc_id, "가");
    t.insert(&b.doc_id, "나");
    t.insert(&a.doc_id, "다");
    assert_eq!(t.quiet_save(&a.doc_id), SaveState::Saved);
    assert_eq!(t.quiet_save(&b.doc_id), SaveState::Saved);
    let files = t.untitled_files();
    assert_eq!(files.len(), 2, "{files:?}");
    let one = files.iter().find(|f| f.ends_with("-1.hwpx")).expect("-1 파일");
    let two = files.iter().find(|f| f.ends_with("-2.hwpx")).expect("-2 파일");
    assert_eq!(t.reopen_text(one), "가다");
    assert_eq!(t.reopen_text(two), "나");
}

#[test]
fn next_number_reuses_after_close_but_skips_files() {
    let t = env();
    let a = t.new_doc();
    t.insert(&a.doc_id, "가");
    assert_eq!(t.quiet_save(&a.doc_id), SaveState::Saved);
    let b = t.new_doc();
    assert_eq!(b.name, "새 문서 2");
    t.wait_ready(&b.doc_id);
    // 손대지 않은 2를 닫으면 2가 빈다.
    t.close(&b.doc_id);
    let c = t.new_doc();
    assert_eq!(c.name, "새 문서 2");
    t.wait_ready(&c.doc_id);
    // 1을 닫아도 파일이 남으므로 1은 쓰지 않는다.
    t.close(&a.doc_id);
    t.core.docs.join_closed_for_test();
    assert_eq!(t.untitled_files().len(), 1);
    let d = t.new_doc();
    assert_eq!(d.name, "새 문서 3");
    // 폴더에 다른 사람이 둔 번호 파일도 피한다.
    std::fs::write(t.untitled_dir().join("5-4.hwpx"), b"x").unwrap();
    let e = t.new_doc();
    assert_eq!(e.name, "새 문서 5");
}

#[test]
fn touched_follows_undo_to_blank() {
    let t = env();
    let s = t.new_doc();
    t.insert(&s.doc_id, "가");
    assert!(!t.summary(&s.doc_id).new_doc.unwrap().blank);
    t.undo(&s.doc_id);
    assert!(t.summary(&s.doc_id).new_doc.unwrap().blank);
}

#[test]
fn revert_on_new_doc_is_no_original() {
    let t = env();
    let s = t.new_doc();
    t.wait_ready(&s.doc_id);
    assert_eq!(t.call_err("doc_revert_original", json!({ "docId": s.doc_id })), ErrorCode::NoOriginal);
    t.insert(&s.doc_id, "가");
    assert_eq!(t.quiet_save(&s.doc_id), SaveState::Saved);
    assert_eq!(t.call_err("doc_revert_original", json!({ "docId": s.doc_id })), ErrorCode::NoOriginal);
    // 아무것도 바뀌지 않았다.
    assert_eq!(t.reopen_text(&t.untitled_files()[0]), "가");
    assert!(!t.history_dir_exists());
}

#[test]
fn received_doc_summary_has_no_new_doc() {
    let t = env();
    let s = t.core.docs.open_bytes("a.hwp", bitgeul_core::testkit::hwp_fixture(1));
    assert_eq!(s.new_doc, None);
    t.wait_ready(&s.doc_id);
    assert_eq!(t.summary(&s.doc_id).new_doc, None);
}

#[test]
fn existing_file_at_slot_is_not_overwritten() {
    // 처음 저장할 자리에 그사이 누가 파일을 두었으면 덮어쓰지 않는다(ChangedOnDisk).
    let t = env();
    let s = t.new_doc();
    t.wait_ready(&s.doc_id);
    let slot = t.untitled_dir().join("1765843200000-1.hwpx");
    std::fs::write(&slot, b"someone").unwrap();
    t.insert(&s.doc_id, "가");
    assert_eq!(t.quiet_save(&s.doc_id), SaveState::NeedsLocation { reason: SaveReason::ChangedOnDisk });
    assert_eq!(std::fs::read(&slot).unwrap(), b"someone");
}

#[test]
fn untitled_dir_is_private() {
    let t = env();
    let s = t.new_doc();
    t.wait_ready(&s.doc_id);
    assert!(t.untitled_dir().is_dir());
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(t.untitled_dir()).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o700);
    }
}

#[test]
fn doc_new_fails_when_dir_cannot_be_made() {
    // 자료 폴더 자리에 파일이 있으면 이름 없는 폴더를 못 만든다.
    let parent = tempfile::tempdir().unwrap();
    let data = parent.path().join("data");
    std::fs::write(&data, b"file").unwrap();
    let core = Core::with_config(CoreConfig::new(data));
    let e = dispatch(&core, "doc_new", json!({})).unwrap_err();
    assert_eq!(e.code, ErrorCode::WriteFailed);
    assert!(core.docs.list().is_empty());
}
