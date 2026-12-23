//! 새 문서 만들기·이름 없는 자리·자동 저장(M3f T2), 닫기·버리기·이름 정하기·되살리기·끝내기(M3f T3).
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
use bitgeul_core::odt::{new_doc, FragKind, OdtMap};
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
    /// 이름 정하기(다른 곳에 저장)의 대상 폴더.
    work: TempDir,
}

fn env_roots(roots: impl FnOnce(&Path) -> Vec<PathBuf>) -> Env {
    let data = tempfile::tempdir().unwrap();
    let work = tempfile::tempdir().unwrap();
    let clock = Arc::new(ManualClock::new(1_765_843_200_000));
    let mut cfg = CoreConfig::new(data.path().to_path_buf());
    // 개발 명령(`dev_*`)은 픽스처 폴더가 있어야 열린다. 이 시험은 그 폴더 안 파일은 쓰지 않는다.
    cfg.fixture_root = Some(work.path().to_path_buf());
    cfg.clock = clock.clone();
    cfg.save = SaveTiming { quiet_ms: QUIET, max_interval_ms: MAX_INTERVAL };
    cfg.temp_roots = roots(data.path());
    Env { core: Core::with_config(cfg), clock, data, work }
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

    /// 닫은 문서의 작업 스레드가 모두 끝나기를 기다린다(파일 지우기는 스레드가 끝나기 전에 한다).
    fn wait_closed(&self) {
        self.core.docs.join_closed_for_test();
    }

    fn work_path(&self, name: &str) -> PathBuf {
        self.work.path().join(name)
    }

    fn save_as(&self, id: &str, dest: &Path) -> DocSummary {
        self.core.docs.save_as(id, dest).unwrap_or_else(|e| panic!("이름 정하기 실패: {e:?}"))
    }

    /// 대상 파일을 다시 열어 문단 글.
    fn reopen_path_text(&self, path: &Path) -> String {
        let bytes = std::fs::read(path).unwrap();
        let e = DocEngine::open(&bytes).expect("저장한 파일이 열려야 한다");
        text_walk(e.core_for_test()).join("\n")
    }

    /// 앱을 끄고 다시 켬을 흉내 낸다: 끝내기 저장 → 모두 닫음 → 끝나기를 기다림 → 되살리기.
    fn restart(&self) -> Vec<DocSummary> {
        assert!(self.core.docs.flush_all(LONG));
        for s in self.core.docs.list() {
            self.close(&s.doc_id);
        }
        self.wait_closed();
        self.core.docs.restore_untitled()
    }

    fn discard(&self, id: &str) {
        self.raw("doc_discard", json!({ "docId": id })).unwrap_or_else(|e| panic!("버리기 실패: {e:?}"));
    }

    fn slot(&self, file: &str) -> PathBuf {
        self.untitled_dir().join(file)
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

// ───────────────────────── M3f T3: 닫기·버리기·이름 정하기·되살리기·끝내기 ─────────────────────────

const FIRST_FILE: &str = "1765843200000-1.hwpx";

/// 깨진 바이트(문서로 열리지 않는다).
const BROKEN: &[u8] = b"this is not a hangul document";

#[test]
fn close_untouched_leaves_no_file() {
    let t = env();
    let s = t.new_doc();
    t.wait_ready(&s.doc_id);
    t.close(&s.doc_id);
    t.wait_closed();
    assert!(t.untitled_files().is_empty());
}

#[test]
fn close_after_undo_to_blank_deletes_file() {
    let t = env();
    let s = t.new_doc();
    t.insert(&s.doc_id, "가");
    assert_eq!(t.quiet_save(&s.doc_id), SaveState::Saved);
    assert_eq!(t.untitled_files().len(), 1);
    t.undo(&s.doc_id);
    assert!(t.summary(&s.doc_id).new_doc.unwrap().blank);
    t.close(&s.doc_id);
    t.wait_closed();
    assert!(t.untitled_files().is_empty());
}

#[test]
fn close_edited_keeps_saved_file() {
    let t = env();
    let s = t.new_doc();
    t.insert(&s.doc_id, "가");
    // 조용한 시간 전에 닫아도 닫기가 저장한다.
    t.close(&s.doc_id);
    t.wait_closed();
    let f = t.untitled_files();
    assert_eq!(f.len(), 1, "{f:?}");
    assert_eq!(t.reopen_text(&f[0]), "가");
}

#[test]
fn discard_deletes_file_after_worker_finishes() {
    let t = env();
    let s = t.new_doc();
    t.insert(&s.doc_id, "가");
    assert_eq!(t.quiet_save(&s.doc_id), SaveState::Saved);
    t.insert(&s.doc_id, "나"); // 저장 안 한 고침이 있어도
    t.discard(&s.doc_id);
    t.wait_closed();
    assert!(t.untitled_files().is_empty());
    assert!(t.core.docs.list().is_empty());
    assert_eq!(t.call_err("doc_discard", json!({ "docId": s.doc_id })), ErrorCode::UnknownDoc);
    // 늦은 자동 저장이 파일을 다시 만들지 않는다.
    t.clock.advance(MAX_INTERVAL * 2);
    t.core.docs.save_tick_for_test();
    assert!(t.untitled_files().is_empty());
}

#[test]
fn discard_while_autosave_in_flight_waits_then_deletes() {
    // 작업 스레드를 붙잡아 자동 저장이 줄에 있는 동안 버린다 → 그 저장이 끝난 뒤에 지운다.
    let t = env();
    let s = t.new_doc();
    t.insert(&s.doc_id, "가");
    assert_eq!(t.quiet_save(&s.doc_id), SaveState::Saved);
    assert_eq!(t.untitled_files().len(), 1);
    t.insert(&s.doc_id, "나");
    let latch = t.core.docs.block_worker_for_test(&s.doc_id).unwrap();
    t.clock.advance(QUIET + 10);
    // 일정 스레드가 먼저 청했을 수도 있다. 어느 쪽이든 저장 하나가 걸쇠 뒤 줄에 있다.
    t.core.docs.save_tick_for_test();
    t.discard(&s.doc_id);
    assert_eq!(t.untitled_files().len(), 1, "작업 스레드가 끝나기 전에는 지우지 않는다");
    latch.release();
    t.wait_closed();
    assert!(t.untitled_files().is_empty());
}

#[test]
fn discard_received_doc_is_bad_args() {
    let t = env();
    assert_eq!(t.call_err("doc_discard", json!({ "docId": "d999" })), ErrorCode::UnknownDoc);
    assert_eq!(t.call_err("doc_discard", json!({})), ErrorCode::BadArgs);
    let r = t.core.docs.open_bytes("a.hwp", bitgeul_core::testkit::hwp_fixture(1));
    t.wait_ready(&r.doc_id);
    assert_eq!(t.call_err("doc_discard", json!({ "docId": r.doc_id })), ErrorCode::BadArgs);
    assert!(t.core.docs.status(&r.doc_id).is_ok(), "받은 문서는 그대로 열려 있다");
    // 이름을 정한 새 문서도 버릴 수 없다.
    let s = t.new_doc();
    t.insert(&s.doc_id, "가");
    let dest = t.work_path("이름.hwpx");
    t.save_as(&s.doc_id, &dest);
    assert_eq!(t.call_err("doc_discard", json!({ "docId": s.doc_id })), ErrorCode::BadArgs);
    assert!(t.core.docs.status(&s.doc_id).is_ok());
    assert!(dest.exists());
}

#[test]
fn save_as_moves_untitled_to_normal() {
    let t = env();
    let s = t.new_doc();
    t.insert(&s.doc_id, "가");
    assert_eq!(t.quiet_save(&s.doc_id), SaveState::Saved);
    assert_eq!(t.untitled_files().len(), 1);
    let dest = t.work_path("이름.hwpx");
    t.save_as(&s.doc_id, &dest);
    assert!(t.untitled_files().is_empty());
    let sum = t.summary(&s.doc_id);
    assert_eq!(sum.name, "이름.hwpx");
    assert_eq!(sum.new_doc, Some(NewDocInfo { untitled: false, blank: false }));
    assert!(!sum.ready().original_kept);
    assert!(!t.history_dir_exists());
    t.insert(&s.doc_id, "나");
    assert_eq!(t.quiet_save(&s.doc_id), SaveState::Saved);
    assert_eq!(t.reopen_path_text(&dest), "가나");
    assert!(t.untitled_files().is_empty());
    assert!(!t.history_dir_exists());
    assert_eq!(t.call_err("doc_revert_original", json!({ "docId": s.doc_id })), ErrorCode::NoOriginal);
    // 이름 정한 문서는 보통 문서다: 닫아도 대상 파일은 남는다.
    t.close(&s.doc_id);
    t.wait_closed();
    assert_eq!(t.reopen_path_text(&dest), "가나");
}

#[test]
fn save_as_untouched_new_doc_works() {
    let t = env();
    let s = t.new_doc();
    t.wait_ready(&s.doc_id);
    let dest = t.work_path("빈.hwpx");
    let sum = t.save_as(&s.doc_id, &dest);
    assert_eq!(sum.name, "빈.hwpx");
    assert!(!sum.new_doc.unwrap().untitled);
    assert!(dest.exists());
    assert_eq!(t.reopen_path_text(&dest), "");
    assert!(t.untitled_files().is_empty());
    // 손대지 않았어도 이름을 정했으니 닫아도 대상 파일을 지우지 않는다.
    t.close(&s.doc_id);
    t.wait_closed();
    assert!(dest.exists());
    assert!(t.untitled_files().is_empty());
}

#[test]
fn save_as_failure_keeps_untitled_file() {
    let t = env();
    let s = t.new_doc();
    t.insert(&s.doc_id, "가");
    assert_eq!(t.quiet_save(&s.doc_id), SaveState::Saved);
    let before = t.untitled_files();
    assert_eq!(before, vec![FIRST_FILE.to_string()]);

    let keeps = |t: &Env| {
        assert_eq!(t.untitled_files(), before);
        assert_eq!(t.reopen_text(FIRST_FILE), "가");
        let sum = t.summary(&s.doc_id);
        assert_eq!(sum.name, "새 문서 1");
        assert_eq!(sum.new_doc, Some(NewDocInfo { untitled: true, blank: false }));
        assert_eq!(sum.ready().save, SaveState::Saved);
    };
    // 없는 폴더(저장 길에 들어가기 전에 실패).
    let missing = t.work_path("없는 폴더").join("이름.hwpx");
    assert_eq!(t.core.docs.save_as(&s.doc_id, &missing).unwrap_err(), ErrorCode::WriteFailed);
    keeps(&t);
    // 저장 길 한가운데(검증)에서 실패: 대상 파일은 생기지 않는다.
    let dest = t.work_path("이름.hwpx");
    t.core.docs.force_verify_failure_for_test(&s.doc_id).unwrap();
    assert_eq!(t.core.docs.save_as(&s.doc_id, &dest).unwrap_err(), ErrorCode::WriteFailed);
    assert!(!dest.exists());
    keeps(&t);
    // 다음 고침은 그 이름 없는 파일에 저장된다.
    t.core.docs.clear_verify_failure_for_test(&s.doc_id).unwrap();
    t.insert(&s.doc_id, "나");
    assert_eq!(t.quiet_save(&s.doc_id), SaveState::Saved);
    assert_eq!(t.untitled_files(), before);
    assert_eq!(t.reopen_text(FIRST_FILE), "가나");
}

#[test]
fn save_as_waits_autosave_then_moves() {
    let t = env();
    let s = t.new_doc();
    t.insert(&s.doc_id, "가");
    // 자동 저장을 작업 스레드 줄에 붙잡아 둔다(in_flight).
    let latch = t.core.docs.block_worker_for_test(&s.doc_id).unwrap();
    t.clock.advance(QUIET + 10);
    // 일정 스레드가 먼저 청했을 수도 있다. 어느 쪽이든 저장 하나가 걸쇠 뒤 줄에 있다.
    t.core.docs.save_tick_for_test();
    let dest = t.work_path("이름.hwpx");
    let sum = std::thread::scope(|sc| {
        let h = sc.spawn(|| t.core.docs.save_as(&s.doc_id, &dest));
        std::thread::sleep(Duration::from_millis(50));
        latch.release();
        h.join().unwrap()
    })
    .unwrap();
    assert_eq!(sum.name, "이름.hwpx");
    assert_eq!(t.reopen_path_text(&dest), "가");
    assert!(t.untitled_files().is_empty());
    // 그 뒤 자동 저장은 새 자리로만 간다. 옛 파일은 다시 생기지 않는다.
    t.insert(&s.doc_id, "나");
    assert_eq!(t.quiet_save(&s.doc_id), SaveState::Saved);
    t.clock.advance(MAX_INTERVAL * 2);
    t.core.docs.save_tick_for_test();
    assert_eq!(t.reopen_path_text(&dest), "가나");
    assert!(t.untitled_files().is_empty());
}

#[test]
fn save_as_hint_has_no_dir_for_untitled() {
    let t = env();
    let s = t.new_doc();
    t.wait_ready(&s.doc_id);
    let (name, dir) = t.core.docs.save_as_hint(&s.doc_id).unwrap();
    assert_eq!(name, "새 문서 1.hwpx");
    assert!(dir.is_none());
    // 고쳐 저장한 뒤에도(자리가 이름 없는 폴더) 폴더를 주지 않는다.
    t.insert(&s.doc_id, "가");
    assert_eq!(t.quiet_save(&s.doc_id), SaveState::Saved);
    let (name, dir) = t.core.docs.save_as_hint(&s.doc_id).unwrap();
    assert_eq!(name, "새 문서 1.hwpx");
    assert!(dir.is_none());
    let h = t.call("doc_new", json!({ "format": "hwp" }));
    t.wait_ready(&h.doc_id);
    assert_eq!(t.core.docs.save_as_hint(&h.doc_id).unwrap().0, "새 문서 2.hwp");
    // 이름을 정한 뒤에는 그 폴더.
    let dest = t.work_path("이름.hwpx");
    t.save_as(&s.doc_id, &dest);
    let (name, dir) = t.core.docs.save_as_hint(&s.doc_id).unwrap();
    assert_eq!(name, "이름.hwpx");
    assert_eq!(dir, Some(std::fs::canonicalize(t.work.path()).unwrap()));
}

#[test]
fn at_risk_skips_saved_untitled() {
    let t = env();
    let s = t.new_doc();
    t.insert(&s.doc_id, "가");
    assert!(t.core.docs.flush_all(LONG));
    assert_eq!(t.save_state(&s.doc_id), SaveState::Saved);
    assert!(t.core.docs.at_risk().is_empty(), "고쳐 저장된 이름 없는 문서는 위험하지 않다(다음에 되살아난다)");
    // 저장이 문제면 있다.
    t.core.docs.force_verify_failure_for_test(&s.doc_id).unwrap();
    t.insert(&s.doc_id, "나");
    assert!(t.core.docs.flush_all(LONG));
    assert_eq!(t.save_state(&s.doc_id), SaveState::Problem { reason: SaveReason::VerifyFailed });
    let risky = t.core.docs.at_risk();
    assert_eq!(risky.len(), 1);
    assert_eq!(risky[0].doc_id, s.doc_id);
}

#[test]
fn flush_all_drops_pristine_untitled() {
    let t = env();
    // 고쳤다가 되돌린(파일 있음) 문서.
    let a = t.new_doc();
    t.insert(&a.doc_id, "가");
    assert_eq!(t.quiet_save(&a.doc_id), SaveState::Saved);
    t.undo(&a.doc_id);
    // 고친 문서.
    let b = t.new_doc();
    t.insert(&b.doc_id, "나");
    // 손대지 않은 문서(파일 없음).
    let c = t.new_doc();
    t.wait_ready(&c.doc_id);
    assert!(t.core.docs.flush_all(LONG));
    let files = t.untitled_files();
    assert_eq!(files.len(), 1, "{files:?}");
    assert!(files[0].ends_with("-2.hwpx"), "{files:?}");
    assert_eq!(t.reopen_text(&files[0]), "나");
    assert!(t.core.docs.at_risk().is_empty());
    assert_eq!(t.save_state(&a.doc_id), SaveState::Saved);
    // 끝내기가 취소되어 앱이 계속되면: 다시 고친 것은 이름 없는 자리에 새로 저장된다.
    t.insert(&a.doc_id, "다");
    assert_eq!(t.quiet_save(&a.doc_id), SaveState::Saved);
    assert_eq!(t.untitled_files().len(), 2);
    assert_eq!(t.reopen_text(FIRST_FILE), "다");
}

#[test]
fn restore_opens_files_in_creation_order_with_same_names() {
    let t = env();
    let mut ids = Vec::new();
    for (i, text) in ["하나", "둘", "셋"].iter().enumerate() {
        let s = t.new_doc();
        assert_eq!(s.name, format!("새 문서 {}", i + 1));
        t.insert(&s.doc_id, text);
        ids.push(s.doc_id);
        t.clock.advance(1); // 만든 시각이 다르다
    }
    // 2를 먼저 닫는다(번호 차례와 연 차례가 같지 않아도 만든 시각 차례로 되살린다).
    t.close(&ids[1]);
    let restored = t.restart();
    let names: Vec<&str> = restored.iter().map(|s| s.name.as_str()).collect();
    assert_eq!(names, ["새 문서 1", "새 문서 2", "새 문서 3"]);
    for (s, text) in restored.iter().zip(["하나", "둘", "셋"]) {
        assert_eq!(s.new_doc, Some(NewDocInfo { untitled: true, blank: false }));
        assert!(t.wait_ready(&s.doc_id).editable);
        assert_eq!(t.text(&s.doc_id), text);
        assert_eq!(t.summary(&s.doc_id).new_doc, Some(NewDocInfo { untitled: true, blank: false }));
    }
    assert_eq!(t.core.docs.list().len(), 3);
    // 고치면 같은 파일에 저장된다(새 파일을 만들지 않는다).
    let before = t.untitled_files();
    assert_eq!(before.len(), 3);
    t.insert(&restored[0].doc_id, "더");
    assert_eq!(t.quiet_save(&restored[0].doc_id), SaveState::Saved);
    assert_eq!(t.untitled_files(), before);
    assert_eq!(t.reopen_text(FIRST_FILE), "하나더");
    // 되살린 문서는 언제나 고친 문서다: 손대지 않고 닫아도 파일이 남는다.
    t.close(&restored[1].doc_id);
    t.wait_closed();
    assert_eq!(t.untitled_files(), before);
    assert!(!t.history_dir_exists());
}

#[test]
fn restore_twice_opens_once() {
    let t = env();
    let s = t.new_doc();
    t.insert(&s.doc_id, "가");
    let first = t.restart();
    assert_eq!(first.len(), 1);
    t.wait_ready(&first[0].doc_id);
    assert!(t.core.docs.restore_untitled().is_empty());
    assert_eq!(t.core.docs.list().len(), 1);
}

#[test]
fn restore_broken_file_keeps_it() {
    let t = env();
    let s = t.new_doc();
    t.insert(&s.doc_id, "가");
    t.close(&s.doc_id);
    t.wait_closed();
    let broken = t.slot("1765843200001-2.hwpx");
    std::fs::write(&broken, BROKEN).unwrap();
    let restored = t.core.docs.restore_untitled();
    assert_eq!(restored.len(), 2);
    assert_eq!(restored[0].name, "새 문서 1");
    assert_eq!(restored[1].name, "새 문서 2");
    assert!(t.wait_ready(&restored[0].doc_id).editable);
    let bad = t.core.docs.wait_settled(&restored[1].doc_id, LONG).unwrap();
    assert!(matches!(bad.status, DocStatus::Failed { .. }), "{bad:?}");
    assert_eq!(bad.new_doc, Some(NewDocInfo { untitled: true, blank: false }));
    assert_eq!(std::fs::read(&broken).unwrap(), BROKEN, "깨진 파일은 그대로");
    assert_eq!(t.text(&restored[0].doc_id), "가");
}

#[test]
fn discard_failed_restored_doc_deletes_file() {
    let t = env();
    t.core.docs.new_doc(DocFormat::Hwpx).unwrap(); // 폴더를 만든다
    for s in t.core.docs.list() {
        t.close(&s.doc_id);
    }
    t.wait_closed();
    let broken = t.slot("5-1.hwpx");
    std::fs::write(&broken, BROKEN).unwrap();
    let r = t.core.docs.restore_untitled();
    assert_eq!(r.len(), 1);
    let bad = t.core.docs.wait_settled(&r[0].doc_id, LONG).unwrap();
    assert!(matches!(bad.status, DocStatus::Failed { .. }), "{bad:?}");
    assert_eq!(bad.new_doc, Some(NewDocInfo { untitled: true, blank: false }));
    // 닫기는 파일을 남긴다.
    t.close(&r[0].doc_id);
    t.wait_closed();
    assert!(broken.exists());
    // 다시 되살린 뒤 버리면 지운다.
    let r = t.core.docs.restore_untitled();
    assert_eq!(r.len(), 1);
    t.core.docs.wait_settled(&r[0].doc_id, LONG).unwrap();
    t.discard(&r[0].doc_id);
    t.wait_closed();
    assert!(!broken.exists());
    assert!(t.core.docs.restore_untitled().is_empty());
    assert!(t.core.docs.list().is_empty());
}

#[test]
fn restore_ignores_and_removes_stage_leftovers() {
    let t = env();
    let s = t.new_doc();
    t.insert(&s.doc_id, "가");
    t.close(&s.doc_id);
    t.wait_closed();
    let leftover = t.slot(".1765843200000-1.hwpx.bitgeul-1-1.tmp");
    std::fs::write(&leftover, b"half").unwrap();
    let r = t.core.docs.restore_untitled();
    assert_eq!(r.len(), 1);
    assert!(!leftover.exists());
    assert_eq!(t.text(&r[0].doc_id), "가");
    assert_eq!(t.untitled_files(), vec![FIRST_FILE.to_string()]);
}

#[test]
fn new_number_skips_restored() {
    let t = env();
    for _ in 0..3 {
        let s = t.new_doc();
        t.insert(&s.doc_id, "가");
    }
    // 2는 손대지 않은 것으로 되돌려 닫는다(파일이 지워진다).
    let two = t.core.docs.list().into_iter().find(|s| s.name == "새 문서 2").unwrap();
    t.undo(&two.doc_id);
    let restored = t.restart();
    let names: Vec<&str> = restored.iter().map(|s| s.name.as_str()).collect();
    assert_eq!(names, ["새 문서 1", "새 문서 3"]);
    let n = t.new_doc();
    assert_eq!(n.name, "새 문서 2");
    let m = t.new_doc();
    assert_eq!(m.name, "새 문서 4");
}

#[test]
fn needs_location_untitled_is_fixed_by_save_as_and_file_is_left() {
    // 이름 없는 파일을 밖에서 바꿈 → 자동 저장이 NeedsLocation(ChangedOnDisk) → 이름 정하기 성공 →
    // 바뀐 파일은 그대로 남고(우리 것이 아니다) 문서는 보통 문서가 된다.
    let t = env();
    let s = t.new_doc();
    t.insert(&s.doc_id, "가");
    assert_eq!(t.quiet_save(&s.doc_id), SaveState::Saved);
    let slot = t.slot(FIRST_FILE);
    std::fs::write(&slot, b"someone else").unwrap();
    t.insert(&s.doc_id, "나");
    let want = SaveState::NeedsLocation { reason: SaveReason::ChangedOnDisk };
    assert_eq!(t.quiet_save(&s.doc_id), want);
    // 받은 문서와 같다: 새 번호로 옮기지 않고, 다음 편집 전에는 다시 해 보지 않는다.
    t.clock.advance(MAX_INTERVAL * 2);
    t.core.docs.save_tick_for_test();
    assert_eq!(t.save_state(&s.doc_id), want);
    assert_eq!(t.untitled_files(), vec![FIRST_FILE.to_string()]);
    assert_eq!(t.summary(&s.doc_id).name, "새 문서 1");
    assert_eq!(t.core.docs.at_risk().len(), 1);
    let dest = t.work_path("이름.hwpx");
    let sum = t.save_as(&s.doc_id, &dest);
    assert_eq!(sum.new_doc, Some(NewDocInfo { untitled: false, blank: false }));
    assert_eq!(sum.ready().save, SaveState::Saved);
    assert_eq!(t.reopen_path_text(&dest), "가나");
    assert_eq!(std::fs::read(&slot).unwrap(), b"someone else", "남의 파일은 지우지 않는다");
    assert!(t.core.docs.at_risk().is_empty());
}

#[test]
fn discard_leaves_file_changed_by_someone_else() {
    let t = env();
    let s = t.new_doc();
    t.insert(&s.doc_id, "가");
    assert_eq!(t.quiet_save(&s.doc_id), SaveState::Saved);
    let slot = t.slot(FIRST_FILE);
    std::fs::write(&slot, b"someone else").unwrap();
    t.discard(&s.doc_id);
    t.wait_closed();
    assert_eq!(std::fs::read(&slot).unwrap(), b"someone else");
}

#[test]
fn close_pristine_leaves_file_changed_by_someone_else() {
    let t = env();
    let s = t.new_doc();
    t.insert(&s.doc_id, "가");
    assert_eq!(t.quiet_save(&s.doc_id), SaveState::Saved);
    t.undo(&s.doc_id);
    let slot = t.slot(FIRST_FILE);
    std::fs::write(&slot, b"someone else").unwrap();
    t.close(&s.doc_id);
    t.wait_closed();
    assert_eq!(std::fs::read(&slot).unwrap(), b"someone else");
}

#[cfg(unix)]
#[test]
fn symlink_at_slot_is_not_followed_on_first_save() {
    let t = env();
    let s = t.new_doc();
    t.wait_ready(&s.doc_id);
    let other = t.work_path("남의 파일.hwpx");
    std::fs::write(&other, b"other").unwrap();
    let slot = t.slot(FIRST_FILE);
    std::os::unix::fs::symlink(&other, &slot).unwrap();
    t.insert(&s.doc_id, "가");
    assert_eq!(t.quiet_save(&s.doc_id), SaveState::NeedsLocation { reason: SaveReason::ChangedOnDisk });
    assert_eq!(std::fs::read(&other).unwrap(), b"other");
    assert!(std::fs::symlink_metadata(&slot).unwrap().file_type().is_symlink());
    // 버려도 링크·대상 모두 그대로(한 번도 쓰지 않았다).
    t.discard(&s.doc_id);
    t.wait_closed();
    assert!(std::fs::symlink_metadata(&slot).unwrap().file_type().is_symlink());
    assert_eq!(std::fs::read(&other).unwrap(), b"other");
}

#[cfg(unix)]
#[test]
fn restore_skips_symlinks() {
    let t = env();
    let s = t.new_doc();
    t.insert(&s.doc_id, "가");
    t.close(&s.doc_id);
    t.wait_closed();
    // 진짜 파일을 가리키는 링크를 다른 번호로 둔다: 되살리지도 지우지도 않는다.
    let link = t.slot("9-9.hwpx");
    std::os::unix::fs::symlink(t.slot(FIRST_FILE), &link).unwrap();
    let r = t.core.docs.restore_untitled();
    assert_eq!(r.len(), 1);
    assert_eq!(r[0].name, "새 문서 1");
    assert!(std::fs::symlink_metadata(&link).unwrap().file_type().is_symlink());
}

// ---------- 개발 명령(M3f T4) ----------

fn summaries(v: Value) -> Vec<DocSummary> {
    serde_json::from_value(v).unwrap()
}

#[test]
fn dev_restart_reopens_edited_and_drops_pristine() {
    let t = env();
    let a = t.new_doc();
    t.insert(&a.doc_id, "하나");
    let b = t.new_doc(); // 손대지 않음
    t.wait_ready(&b.doc_id);
    let recv = t.core.docs.open_bytes("a.hwp", bitgeul_core::testkit::hwp_fixture(1));
    t.wait_ready(&recv.doc_id);
    let restored = summaries(t.raw("dev_restart", json!({})).unwrap_or_else(|e| panic!("dev_restart 실패: {e:?}")));
    let names: Vec<&str> = restored.iter().map(|s| s.name.as_str()).collect();
    assert_eq!(names, ["새 문서 1"]);
    assert_eq!(restored[0].new_doc, Some(NewDocInfo { untitled: true, blank: false }));
    let list = t.core.docs.list();
    assert_eq!(list.len(), 1, "{list:?}");
    assert_eq!(list[0].doc_id, restored[0].doc_id);
    assert_eq!(t.text(&restored[0].doc_id), "하나");
    assert_eq!(t.untitled_files().len(), 1);
}

#[test]
fn dev_restart_flushes_pending_edit_first() {
    // 조용한 시간이 지나기 전의 고침도 `dev_restart`가 먼저 저장한다.
    let t = env();
    let a = t.new_doc();
    t.insert(&a.doc_id, "대기");
    let restored = summaries(t.raw("dev_restart", json!({})).unwrap());
    assert_eq!(restored.len(), 1);
    assert_eq!(t.text(&restored[0].doc_id), "대기");
}

#[test]
fn dev_untitled_files_reports_names_only() {
    let t = env();
    assert_eq!(t.raw("dev_untitled_files", json!({})).unwrap(), json!([]));
    let a = t.new_doc();
    t.insert(&a.doc_id, "글");
    t.flush(&a.doc_id);
    let v = t.raw("dev_untitled_files", json!({})).unwrap();
    let list = v.as_array().unwrap();
    assert_eq!(list.len(), 1);
    let name = list[0]["fileName"].as_str().unwrap();
    assert_eq!(name, FIRST_FILE);
    assert!(!name.contains('/') && !name.contains('\\'));
    let file = &list[0]["file"];
    assert!(file["size"].as_u64().unwrap() > 0);
    assert_eq!(file["sha256"].as_str().unwrap().len(), 64);
    assert_eq!(file["paragraphs"][0], "글");
    // 경로가 새지 않는다: 직렬화한 글에 폴더 이름이 없다.
    let dump = v.to_string();
    assert!(!dump.contains(t.data.path().to_str().unwrap()), "{dump}");
}

/// 이름 없는 마크다운은 원문 지도로 열어 문단 글을 답한다(e2e가 저장된 글을 본다).
#[test]
fn dev_untitled_files_reads_markdown() {
    let t = env();
    let id = t.raw("doc_new", json!({"format": "md"})).unwrap()["docId"].as_str().unwrap().to_owned();
    t.core.docs.wait_settled(&id, LONG).unwrap();
    t.core.docs.edit(&id, vec![EditCmd::InsertText { at: pos(0, 0), text: "- 가 *나*".into() }]).unwrap();
    assert_eq!(t.core.docs.save_now(&id).unwrap(), SaveState::Saved);
    let v = t.raw("dev_untitled_files", json!({})).unwrap();
    assert_eq!(v.as_array().unwrap().len(), 1);
    assert_eq!(v[0]["file"]["paragraphs"], json!(["- 가 *나*"]));
    assert_eq!(v[0]["file"]["size"], "\\- 가 \\*나\\*".len());
}

#[test]
fn dev_untitled_reset_closes_and_clears() {
    let t = env();
    let a = t.new_doc();
    t.insert(&a.doc_id, "하나");
    t.flush(&a.doc_id);
    let b = t.new_doc();
    t.insert(&b.doc_id, "둘");
    t.flush(&b.doc_id);
    // 이름을 정한 새 문서와 받은 문서는 남는다.
    let c = t.new_doc();
    t.insert(&c.doc_id, "셋");
    let dest = t.work_path("named.hwpx");
    t.save_as(&c.doc_id, &dest);
    let recv = t.core.docs.open_bytes("a.hwp", bitgeul_core::testkit::hwp_fixture(1));
    t.wait_ready(&recv.doc_id);
    // 폴더 안의 하위 폴더·링크는 건드리지 않는다.
    let dir = t.untitled_dir();
    std::fs::create_dir_all(dir.join("sub")).unwrap();
    std::fs::write(dir.join("sub").join("keep.txt"), b"k").unwrap();
    let outside = t.work_path("outside.txt");
    std::fs::write(&outside, b"o").unwrap();
    #[cfg(unix)]
    std::os::unix::fs::symlink(&outside, dir.join("link.txt")).unwrap();

    assert_eq!(t.raw("dev_untitled_reset", json!({})).unwrap(), Value::Null);
    let ids: Vec<String> = t.core.docs.list().into_iter().map(|s| s.doc_id).collect();
    assert_eq!(ids.len(), 2, "{ids:?}");
    assert!(ids.contains(&c.doc_id) && ids.contains(&recv.doc_id));
    let mut left = t.untitled_files();
    left.sort();
    #[cfg(unix)]
    assert_eq!(left, ["link.txt", "sub"]);
    #[cfg(not(unix))]
    assert_eq!(left, ["sub"]);
    assert_eq!(std::fs::read(dir.join("sub").join("keep.txt")).unwrap(), b"k");
    assert_eq!(std::fs::read(&outside).unwrap(), b"o");
    assert!(dest.is_file());
    // 이름 없는 문서가 없을 때 다시 불러도 괜찮다.
    assert_eq!(t.raw("dev_untitled_reset", json!({})).unwrap(), Value::Null);
}

#[test]
fn dev_untitled_commands_need_fixture_root() {
    let data = tempfile::tempdir().unwrap();
    let core = Core::with_config(CoreConfig::new(data.path().to_path_buf()));
    for name in ["dev_restart", "dev_untitled_files", "dev_untitled_reset"] {
        let e = dispatch(&core, name, json!({})).unwrap_err();
        assert_eq!(e.code, ErrorCode::Forbidden, "{name}");
    }
}

// ---- 새 마크다운 문서(W1) ----

impl Env {
    fn new_md(&self) -> DocSummary {
        self.call("doc_new", json!({ "format": "md" }))
    }

    fn untitled_bytes(&self, file: &str) -> Vec<u8> {
        std::fs::read(self.slot(file)).unwrap()
    }

    fn split(&self, id: &str, para: u32) {
        let at = self.para_end(id, para);
        self.edit(id, EditCmd::SplitParagraph { at });
    }

    fn delete_all(&self, id: &str, last_para: u32) {
        let to = self.para_end(id, last_para);
        self.edit(id, EditCmd::DeleteRange { from: pos(0, 0), to });
    }
}

#[test]
fn doc_new_md_opens_blank() {
    let e = env();
    let s = e.new_md();
    assert_eq!(s.name, "새 문서 1");
    assert_eq!(s.new_doc, Some(NewDocInfo { untitled: true, blank: true }));
    let r = e.wait_ready(&s.doc_id);
    assert!(r.editable && !r.original_kept);
    let s = e.summary(&s.doc_id);
    assert_eq!(s.format, Some(DocFormat::Markdown));
    assert!(matches!(s.status, DocStatus::Ready { page_count: 1, .. }), "{:?}", s.status);
    assert!(e.untitled_files().is_empty());
}

#[test]
fn md_typing_autosaves_exact_bytes_and_keeps_no_original() {
    let e = env();
    let id = e.new_md().doc_id;
    e.insert(&id, "가나다");
    e.split(&id, 0);
    let end = e.para_end(&id, 1);
    e.edit(&id, EditCmd::InsertText { at: end, text: "라마".into() });
    assert_eq!(e.quiet_save(&id), SaveState::Saved);
    let files = e.untitled_files();
    assert_eq!(files.len(), 1);
    assert!(files[0].ends_with("-1.md"), "{files:?}");
    assert_eq!(e.untitled_bytes(&files[0]), "가나다\n\n라마".as_bytes());
    assert!(!e.history_dir_exists(), "새 문서는 받은 원본이 없다");
    // 두 번째 저장(지문이 있는 길)도 같다.
    let end = e.para_end(&id, 1);
    e.edit(&id, EditCmd::InsertText { at: end, text: "바".into() });
    assert_eq!(e.quiet_save(&id), SaveState::Saved);
    assert_eq!(e.untitled_bytes(&files[0]), "가나다\n\n라마바".as_bytes());
    assert!(!e.history_dir_exists());
    assert!(!e.summary(&id).ready().original_kept);
}

#[test]
fn md_new_doc_is_restored_and_saves_again() {
    let e = env();
    let id = e.new_md().doc_id;
    e.insert(&id, "가");
    let back = e.restart();
    assert_eq!(back.len(), 1);
    assert_eq!(back[0].name, "새 문서 1");
    let id = back[0].doc_id.clone();
    e.wait_ready(&id);
    assert_eq!(e.summary(&id).format, Some(DocFormat::Markdown));
    assert_eq!(e.summary(&id).new_doc, Some(NewDocInfo { untitled: true, blank: false }));
    assert_eq!(e.text(&id), "가");
    let files = e.untitled_files();
    e.insert(&id, "나");
    assert_eq!(e.quiet_save(&id), SaveState::Saved);
    assert_eq!(e.untitled_files(), files);
    assert_eq!(e.untitled_bytes(&files[0]), "가나".as_bytes());
    assert!(!e.history_dir_exists());
}

#[test]
fn md_new_doc_save_as_moves_to_chosen_md() {
    let e = env();
    let id = e.new_md().doc_id;
    e.insert(&id, "가");
    assert_eq!(e.quiet_save(&id), SaveState::Saved);
    assert_eq!(e.core.docs.save_as_hint(&id).unwrap(), ("새 문서 1.md".to_string(), None));
    // 확장자 없이 고르면 `.md`가 붙는다.
    let s = e.save_as(&id, &e.work_path("메모"));
    assert_eq!(s.name, "메모.md");
    assert_eq!(s.new_doc, Some(NewDocInfo { untitled: false, blank: false }));
    let dest = e.work_path("메모.md");
    assert_eq!(std::fs::read(&dest).unwrap(), "가".as_bytes());
    assert!(e.untitled_files().is_empty());
    e.insert(&id, "나");
    assert_eq!(e.quiet_save(&id), SaveState::Saved);
    assert_eq!(std::fs::read(&dest).unwrap(), "가나".as_bytes());
    assert!(e.untitled_files().is_empty());
    assert!(!e.history_dir_exists(), "이름을 정한 뒤에도 받은 원본은 없다");
}

#[test]
fn md_close_untouched_leaves_no_file() {
    let e = env();
    let id = e.new_md().doc_id;
    e.wait_ready(&id);
    e.close(&id);
    e.wait_closed();
    assert!(e.untitled_files().is_empty());
    assert!(!e.history_dir_exists());
}

#[test]
fn md_and_hwpx_new_docs_share_numbers() {
    let e = env();
    let a = e.new_doc();
    let b = e.new_md();
    let c = e.new_doc();
    assert_eq!([&a.name, &b.name, &c.name], ["새 문서 1", "새 문서 2", "새 문서 3"]);
    e.insert(&b.doc_id, "가");
    assert_eq!(e.quiet_save(&b.doc_id), SaveState::Saved);
    e.close(&b.doc_id);
    e.wait_closed();
    // 남은 `.md` 파일의 번호도 피한다.
    assert_eq!(e.new_doc().name, "새 문서 4");
    assert_eq!(e.new_md().name, "새 문서 5");
}

#[test]
fn md_emptied_new_doc_saves_without_failure() {
    let e = env();
    let id = e.new_md().doc_id;
    // 저장한 적 없이 비워도, 저장한 뒤 비워도 실패가 아니다.
    e.insert(&id, "가");
    e.delete_all(&id, 0);
    assert_eq!(e.quiet_save(&id), SaveState::Saved);
    e.insert(&id, "나");
    e.split(&id, 0);
    assert_eq!(e.quiet_save(&id), SaveState::Saved);
    e.delete_all(&id, 1);
    assert_eq!(e.quiet_save(&id), SaveState::Saved);
    let files = e.untitled_files();
    assert_eq!(e.untitled_bytes(&files[0]), b"");
    // 되살린 0바이트 문서에 다시 쓸 수 있다.
    let back = e.restart();
    assert_eq!(back.len(), 1);
    let id = back[0].doc_id.clone();
    e.wait_ready(&id);
    assert_eq!(e.summary(&id).format, Some(DocFormat::Markdown));
    e.insert(&id, "다");
    assert_eq!(e.quiet_save(&id), SaveState::Saved);
    assert_eq!(e.untitled_bytes(&files[0]), "다".as_bytes());
    // 되살린 문서(글이 있던 파일)를 모두 비워도 된다.
    let back = e.restart();
    let id = back[0].doc_id.clone();
    e.wait_ready(&id);
    e.delete_all(&id, 0);
    assert_eq!(e.quiet_save(&id), SaveState::Saved);
    assert_eq!(e.untitled_bytes(&files[0]), b"");
    assert!(!e.history_dir_exists());
}

// ---- 새 ODT 문서(O2) ----

/// `.odt` 바이트의 문단 글과 제목 수준(본문이면 `None`).
fn odt_paras(bytes: &[u8]) -> Vec<(String, Option<u8>)> {
    let map = OdtMap::parse(bytes).unwrap();
    map.blocks()
        .into_iter()
        .map(|(f, _)| map.frag(f).unwrap())
        .map(|f| (f.plain_text.clone(), if let FragKind::H { level } = f.kind { Some(level) } else { None }))
        .collect()
}

fn body(texts: &[&str]) -> Vec<(String, Option<u8>)> {
    texts.iter().map(|t| (t.to_string(), None)).collect()
}

impl Env {
    fn new_odt(&self) -> DocSummary {
        self.call("doc_new", json!({ "format": "odt" }))
    }
}

#[test]
fn doc_new_odt_opens_blank() {
    let e = env();
    let s = e.new_odt();
    assert_eq!(s.name, "새 문서 1");
    assert_eq!(s.new_doc, Some(NewDocInfo { untitled: true, blank: true }));
    let r = e.wait_ready(&s.doc_id);
    assert!(r.editable && !r.original_kept);
    let s = e.summary(&s.doc_id);
    assert_eq!(s.format, Some(DocFormat::Odt));
    assert!(matches!(s.status, DocStatus::Ready { page_count: 1, .. }), "{:?}", s.status);
    assert!(e.untitled_files().is_empty());
}

/// 글과 문단을 치면 이름 없는 `.odt`로 저장된다. 받은 원본도 지난 모습도 남기지 않는다. 저장의 기준은 늘 처음의 빈
/// 문서다.
#[test]
fn odt_typing_autosaves_and_keeps_no_original() {
    let e = env();
    let id = e.new_odt().doc_id;
    e.insert(&id, "가나다");
    e.split(&id, 0);
    let end = e.para_end(&id, 1);
    e.edit(&id, EditCmd::InsertText { at: end, text: "라마".into() });
    assert_eq!(e.quiet_save(&id), SaveState::Saved);
    let files = e.untitled_files();
    assert_eq!(files.len(), 1);
    assert!(files[0].ends_with("-1.odt"), "{files:?}");
    assert_eq!(odt_paras(&e.untitled_bytes(&files[0])), body(&["가나다", "라마"]));
    assert!(!e.history_dir_exists(), "새 문서는 받은 원본이 없다");
    // 두 번째 저장(지문이 있는 길)도 같다.
    let end = e.para_end(&id, 1);
    e.edit(&id, EditCmd::InsertText { at: end, text: "바".into() });
    assert_eq!(e.quiet_save(&id), SaveState::Saved);
    assert_eq!(odt_paras(&e.untitled_bytes(&files[0])), body(&["가나다", "라마바"]));
    // 모두 되돌리면 처음의 빈 문서 바이트다.
    while e.core.docs.undo(&id).unwrap().is_some() {}
    assert_eq!(e.quiet_save(&id), SaveState::Saved);
    assert!(e.untitled_bytes(&files[0]) == new_doc().unwrap());
    assert!(!e.history_dir_exists());
    assert!(!e.summary(&id).ready().original_kept);
}

#[test]
fn odt_new_doc_is_restored_and_saves_again() {
    let e = env();
    let id = e.new_odt().doc_id;
    e.insert(&id, "가");
    e.split(&id, 0);
    let back = e.restart();
    assert_eq!(back.len(), 1);
    assert_eq!(back[0].name, "새 문서 1");
    let id = back[0].doc_id.clone();
    e.wait_ready(&id);
    assert_eq!(e.summary(&id).format, Some(DocFormat::Odt));
    assert_eq!(e.summary(&id).new_doc, Some(NewDocInfo { untitled: true, blank: false }));
    assert_eq!(e.text(&id), "가\n");
    let files = e.untitled_files();
    let end = e.para_end(&id, 1);
    e.edit(&id, EditCmd::InsertText { at: end, text: "나".into() });
    e.split(&id, 1);
    assert_eq!(e.quiet_save(&id), SaveState::Saved);
    assert_eq!(e.untitled_files(), files);
    assert_eq!(odt_paras(&e.untitled_bytes(&files[0])), body(&["가", "나", ""]));
    assert!(!e.history_dir_exists());
}

#[test]
fn odt_new_doc_save_as_moves_to_chosen_odt() {
    let e = env();
    let id = e.new_odt().doc_id;
    e.insert(&id, "가");
    assert_eq!(e.quiet_save(&id), SaveState::Saved);
    assert_eq!(e.core.docs.save_as_hint(&id).unwrap(), ("새 문서 1.odt".to_string(), None));
    // 확장자 없이 고르면 `.odt`가 붙는다.
    let s = e.save_as(&id, &e.work_path("메모"));
    assert_eq!(s.name, "메모.odt");
    assert_eq!(s.new_doc, Some(NewDocInfo { untitled: false, blank: false }));
    let dest = e.work_path("메모.odt");
    assert_eq!(odt_paras(&std::fs::read(&dest).unwrap()), body(&["가"]));
    assert!(e.untitled_files().is_empty());
    e.split(&id, 0);
    assert_eq!(e.quiet_save(&id), SaveState::Saved);
    assert_eq!(odt_paras(&std::fs::read(&dest).unwrap()), body(&["가", ""]));
    assert!(e.untitled_files().is_empty());
    assert!(!e.history_dir_exists(), "이름을 정한 뒤에도 받은 원본은 없다");
}

#[test]
fn odt_close_untouched_leaves_no_file() {
    let e = env();
    let id = e.new_odt().doc_id;
    e.wait_ready(&id);
    e.close(&id);
    e.wait_closed();
    assert!(e.untitled_files().is_empty());
    assert!(!e.history_dir_exists());
}

#[test]
fn odt_and_other_new_docs_share_numbers() {
    let e = env();
    let names = [e.new_doc().name, e.new_odt().name, e.new_md().name, e.new_odt().name];
    assert_eq!(names, ["새 문서 1", "새 문서 2", "새 문서 3", "새 문서 4"]);
    let id = e.core.docs.list()[1].doc_id.clone();
    e.insert(&id, "가");
    assert_eq!(e.quiet_save(&id), SaveState::Saved);
    e.close(&id);
    e.wait_closed();
    // 남은 `.odt` 파일의 번호도 피한다.
    assert_eq!(e.new_odt().name, "새 문서 5");
}

#[test]
fn odt_emptied_new_doc_saves_without_failure() {
    let e = env();
    let id = e.new_odt().doc_id;
    e.insert(&id, "가");
    e.delete_all(&id, 0);
    assert_eq!(e.quiet_save(&id), SaveState::Saved);
    e.insert(&id, "나");
    e.split(&id, 0);
    assert_eq!(e.quiet_save(&id), SaveState::Saved);
    e.delete_all(&id, 1);
    assert_eq!(e.quiet_save(&id), SaveState::Saved);
    let files = e.untitled_files();
    assert_eq!(odt_paras(&e.untitled_bytes(&files[0])), body(&[""]));
    // 되살린 문서(글과 문단이 있던 파일)를 모두 비우고 다시 써도 된다.
    e.insert(&id, "다");
    e.split(&id, 0);
    let back = e.restart();
    let id = back[0].doc_id.clone();
    e.wait_ready(&id);
    e.delete_all(&id, 1);
    assert_eq!(e.quiet_save(&id), SaveState::Saved);
    assert_eq!(odt_paras(&e.untitled_bytes(&files[0])), body(&[""]));
    e.insert(&id, "라");
    assert_eq!(e.quiet_save(&id), SaveState::Saved);
    assert_eq!(odt_paras(&e.untitled_bytes(&files[0])), body(&["라"]));
    assert!(!e.history_dir_exists());
}

/// 이름 없는 ODT도 원문 지도로 열어 문단 글을 답한다(e2e가 저장된 글을 본다).
#[test]
fn dev_untitled_files_reads_odt() {
    let e = env();
    let id = e.new_odt().doc_id;
    e.insert(&id, "가 <나>");
    e.split(&id, 0);
    assert_eq!(e.core.docs.save_now(&id).unwrap(), SaveState::Saved);
    let v = e.raw("dev_untitled_files", json!({})).unwrap();
    assert_eq!(v.as_array().unwrap().len(), 1);
    assert_eq!(v[0]["file"]["paragraphs"], json!(["가 <나>", ""]));
}
