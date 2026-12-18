//! M3g T7: 지난 모습으로 돌아가기(`history_restore`)와 그 위로 옮긴 받은 원본 되돌리기(`revert_original`).
//! `cargo test -p bitgeul-core --all-features --test history_restore`
//!
//! 시간은 `ManualClock`으로만 돌린다(`tests/history_save.rs`와 같은 도우미 모양). 파일은 시험마다 만든 임시 폴더에만 쓴다.
#![cfg(feature = "testkit")]

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use bitgeul_core::archive::{archive_id, ArchiveId};
use bitgeul_core::clock::ManualClock;
use bitgeul_core::commands::{dispatch, Core};
use bitgeul_core::config::{CoreConfig, SaveTiming};
use bitgeul_core::history::doc_guard;
use bitgeul_core::history::store::{HistoryStore, LineKind, VersionLine};
use bitgeul_core::protocol::{
    DocFormat, DocStatus, DocSummary, EditCmd, ErrorCode, HistoryRestored, HistorySource, SaveReason, SaveState,
    TextPos,
};
use bitgeul_core::session::DocManager;
use bitgeul_core::testkit::{all_locked_hwpx_fixture, hwp_fixture};
use serde_json::json;
use sha2::{Digest, Sha256};
use tempfile::TempDir;

const LONG: Duration = Duration::from_secs(30);
const SHORT: Duration = Duration::from_millis(300);
const QUIET: u64 = 50;
const MAX_INTERVAL: u64 = 200;
const FIRST: &str = "빛글 시험 1-1";

struct Env {
    m: DocManager,
    clock: Arc<ManualClock>,
    dir: TempDir,
    data: TempDir,
}

fn config(data: &Path, clock: &Arc<ManualClock>, temp_roots: Vec<PathBuf>) -> CoreConfig {
    let mut cfg = CoreConfig::new(data.to_path_buf());
    cfg.clock = clock.clone();
    cfg.save = SaveTiming { quiet_ms: QUIET, max_interval_ms: MAX_INTERVAL };
    cfg.temp_roots = temp_roots;
    cfg
}

fn env() -> Env {
    env_with(|_| Vec::new())
}

/// `roots`는 시험 폴더를 받아 temp_roots를 돌려준다.
fn env_with(roots: impl FnOnce(&Path) -> Vec<PathBuf>) -> Env {
    let dir = tempfile::tempdir().unwrap();
    let data = tempfile::tempdir().unwrap();
    let clock = Arc::new(ManualClock::new(1_000_000));
    let cfg = config(data.path(), &clock, roots(dir.path()));
    Env { m: DocManager::with_config(Arc::new(cfg)), clock, dir, data }
}

fn original() -> &'static [u8] {
    static BYTES: std::sync::OnceLock<Vec<u8>> = std::sync::OnceLock::new();
    BYTES.get_or_init(|| hwp_fixture(4))
}

fn sha(bytes: &[u8]) -> [u8; 32] {
    Sha256::digest(bytes).into()
}

fn aid() -> ArchiveId {
    archive_id(&sha(original()))
}

fn pos(para: u32, offset: u32) -> TextPos {
    TextPos { section: 0, para, offset, cell: vec![] }
}

fn ready(m: &DocManager, id: &str) -> DocSummary {
    let s = m.wait_settled(id, LONG).unwrap();
    assert!(matches!(s.status, DocStatus::Ready { .. }), "Ready여야 한다: {s:?}");
    s
}

/// (history_count, history_failed)
fn hist(m: &DocManager, id: &str) -> (u32, bool) {
    match m.status(id).unwrap().status {
        DocStatus::Ready { history_count, history_failed, .. } => (history_count, history_failed),
        other => panic!("Ready여야 한다: {other:?}"),
    }
}

fn save_state(m: &DocManager, id: &str) -> SaveState {
    match m.status(id).unwrap().status {
        DocStatus::Ready { save, .. } => save,
        other => panic!("Ready여야 한다: {other:?}"),
    }
}

fn sources(l: &VersionLine) -> Vec<HistorySource> {
    match &l.kind {
        LineKind::Version { sources, .. } => sources.clone(),
        other => panic!("모습 줄이어야 한다: {other:?}"),
    }
}

fn at_ms(l: &VersionLine) -> u64 {
    match &l.kind {
        LineKind::Version { at_ms, .. } => *at_ms,
        other => panic!("모습 줄이어야 한다: {other:?}"),
    }
}

fn tmp_files(dir: &Path) -> Vec<String> {
    std::fs::read_dir(dir)
        .unwrap()
        .filter_map(|e| e.ok())
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|n| n.ends_with(".tmp"))
        .collect()
}

impl Env {
    fn copy(&self, name: &str) -> PathBuf {
        let p = self.dir.path().join(name);
        std::fs::write(&p, original()).unwrap();
        p
    }

    fn open(&self, path: &Path) -> String {
        let s = self.m.open_path(path);
        ready(&self.m, &s.doc_id);
        s.doc_id
    }

    fn insert(&self, id: &str, text: &str) {
        self.m.edit(id, vec![EditCmd::InsertText { at: pos(0, 0), text: text.into() }]).expect("편집");
    }

    fn quiet_save(&self, id: &str) -> SaveState {
        self.clock.advance(QUIET + 10);
        self.m.wait_saved(id, LONG).unwrap()
    }

    /// 고치고 저장한다. 저장한 파일 바이트를 준다.
    fn save_word(&self, id: &str, path: &Path, w: &str) -> Vec<u8> {
        self.insert(id, w);
        assert_eq!(self.quiet_save(id), SaveState::Saved, "{w}");
        std::fs::read(path).unwrap()
    }

    /// 받은 문서를 열고 "하나"·"둘"·"셋"을 차례로 저장한다(모습 1·2·3). (경로, 문서, 세 저장본)
    fn three(&self) -> (PathBuf, String, Vec<Vec<u8>>) {
        let path = self.copy("a.hwp");
        let id = self.open(&path);
        let files: Vec<Vec<u8>> = ["하나", "둘", "셋"].iter().map(|w| self.save_word(&id, &path, w)).collect();
        assert_eq!(hist(&self.m, &id), (4, false));
        (path, id, files)
    }

    fn store(&self) -> HistoryStore {
        HistoryStore::new(self.data.path())
    }

    fn versions(&self) -> Vec<VersionLine> {
        let a = aid();
        let _g = doc_guard(&a);
        self.store().versions(&a)
    }

    fn read(&self, n: u32) -> Vec<u8> {
        let a = aid();
        let _g = doc_guard(&a);
        self.store().read(&a, n).unwrap_or_else(|e| panic!("모습 {n} 읽기: {e:?}"))
    }

    fn history_dir(&self) -> PathBuf {
        self.data.path().join("history").join(aid())
    }

    fn first_word(&self, id: &str, n: u32) -> String {
        self.m.text(id, pos(0, 0), pos(0, n)).unwrap()
    }

    fn restore(&self, id: &str, version: u32) -> HistoryRestored {
        let r = self.m.history_restore(id, version).unwrap_or_else(|e| panic!("돌아가기 {version}: {e:?}"));
        assert_eq!(r.summary.doc_id, id, "같은 문서 번호로 다시 연다");
        ready(&self.m, id);
        r
    }
}

// ---------- 계획서 시험 ----------

#[test]
fn restore_writes_version_bytes_and_reopens_same_doc() {
    let t = env();
    let (path, id, files) = t.three();
    let v1 = t.versions()[0].clone();
    assert_eq!(v1.n, 1);

    let r = t.restore(&id, 1);
    assert_eq!(std::fs::read(&path).unwrap(), files[0], "파일 == 모습 1 바이트");
    assert_eq!(std::fs::read(&path).unwrap(), t.read(1));
    assert_eq!(t.first_word(&id, 2), "하나", "다시 연 문서는 모습 1의 글");
    assert_eq!(r.before, 3, "돌아가기 직전 = 모습 3");
    assert_eq!(r.target_at_ms, at_ms(&v1));

    let v = t.versions();
    assert_eq!(v.iter().map(|l| l.n).collect::<Vec<_>>(), vec![1, 2, 3, 4]);
    let last = v.last().unwrap();
    assert_eq!(sources(last), vec![HistorySource::Restore]);
    assert_eq!(last.sha256, v1.sha256, "새 줄은 모습 1과 같은 바이트");
    assert_eq!(hist(&t.m, &id), (5, false));
    assert_eq!(save_state(&t.m, &id), SaveState::Saved);

    // 목록: 지금(current)은 새 줄(출처 돌아감) 하나다. 같은 바이트인 모습 1은 current가 아니다.
    let list = t.m.history_list(&id).unwrap();
    let cur: Vec<u32> = list.entries.iter().filter(|e| e.current).map(|e| e.version).collect();
    assert_eq!(cur, vec![4], "{list:?}");
    assert_eq!(list.entries[0].sources, vec![HistorySource::Restore]);
    assert!(tmp_files(t.dir.path()).is_empty());

    // 돌아간 뒤에도 고치고 저장할 수 있다(디스크 지문이 새것이다).
    let after = t.save_word(&id, &path, "넷");
    assert_eq!(t.read(5), after);
    assert_eq!(hist(&t.m, &id), (6, false));
}

#[test]
fn restore_saves_pending_edits_first() {
    let t = env();
    let (path, id, files) = t.three();
    t.insert(&id, "넷");
    let r = t.restore(&id, 1);
    let v = t.versions();
    assert_eq!(v.iter().map(|l| l.n).collect::<Vec<_>>(), vec![1, 2, 3, 4, 5]);
    assert_eq!(r.before, 4, "저장 안 된 고침이 먼저 모습 4로 남는다");
    assert_eq!(sources(&v[3]), vec![HistorySource::Typed]);
    let kept = t.read(4);
    assert_ne!(kept, files[2]);
    assert_eq!(sources(&v[4]), vec![HistorySource::Restore]);
    assert_eq!(std::fs::read(&path).unwrap(), files[0]);
    assert_eq!(hist(&t.m, &id), (6, false));

    // 그 모습으로 돌아가면 "넷"이 돌아온다.
    t.restore(&id, r.before);
    assert_eq!(std::fs::read(&path).unwrap(), kept);
    assert_eq!(t.first_word(&id, 1), "넷");
}

#[test]
fn restore_then_restore_before_is_undo() {
    let t = env();
    let (path, id, files) = t.three();
    let r = t.restore(&id, 1);
    let r2 = t.restore(&id, r.before);
    assert_eq!(std::fs::read(&path).unwrap(), files[2], "모습 3으로 돌아왔다");
    assert_eq!(r2.before, 4, "직전은 첫 돌아가기가 남긴 줄");
    assert_eq!(t.first_word(&id, 2), "셋둘");
    assert_eq!(hist(&t.m, &id), (6, false));
}

#[test]
fn restore_clears_memory_undo() {
    let t = env();
    let (_path, id, _files) = t.three();
    t.restore(&id, 1);
    assert!(t.m.undo(&id).unwrap().is_none(), "다시 연 문서에는 되돌릴 것이 없다");
}

#[test]
fn restore_to_original_is_version_zero() {
    let t = env();
    let (path, id, _files) = t.three();
    let r = t.restore(&id, 0);
    assert_eq!(std::fs::read(&path).unwrap(), original());
    assert_eq!(t.first_word(&id, FIRST.chars().count() as u32), FIRST);
    assert_eq!(r.before, 3);
    let orig_mtime = std::fs::metadata(t.history_dir().join("original"))
        .unwrap()
        .modified()
        .unwrap()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_millis() as u64;
    assert_eq!(r.target_at_ms, orig_mtime, "0번의 시각 = 보관한 원본 파일의 시각");
    let v = t.versions();
    let last = v.last().unwrap();
    assert_eq!(last.n, 4);
    assert_eq!(sources(last), vec![HistorySource::Restore]);
    assert_eq!(last.sha256, sha(original()));
    // 일반 돌아가기는 before-revert를 남기지 않는다.
    let br = std::fs::read_dir(t.history_dir())
        .unwrap()
        .filter_map(|e| e.ok())
        .filter(|e| e.file_name().to_string_lossy().starts_with("before-revert-"))
        .count();
    assert_eq!(br, 0);
    // 지금은 새 줄이다(받은 원본 0번과 바이트가 같아도 가장 새 것 하나).
    let list = t.m.history_list(&id).unwrap();
    let cur: Vec<u32> = list.entries.iter().filter(|e| e.current).map(|e| e.version).collect();
    assert_eq!(cur, vec![4]);
}

#[test]
fn revert_original_is_restore_zero_with_revert_source() {
    // tests/save_session.rs `revert_original_restores_bytes`와 같은 길 + 기록 줄(출처 revert).
    let t = env();
    let path = t.copy("a.hwp");
    let id = t.open(&path);
    t.save_word(&id, &path, "하나");
    let last = t.save_word(&id, &path, "둘");

    let s = t.m.revert_original(&id).unwrap();
    assert_eq!(s.doc_id, id);
    assert_eq!(std::fs::read(&path).unwrap(), original(), "파일 = 받은 원본");
    let kept: Vec<PathBuf> = std::fs::read_dir(t.history_dir())
        .unwrap()
        .filter_map(|e| e.ok())
        .map(|e| e.path())
        .filter(|p| p.file_name().unwrap().to_string_lossy().starts_with("before-revert-"))
        .collect();
    assert_eq!(kept.len(), 1, "{kept:?}");
    assert_eq!(std::fs::read(&kept[0]).unwrap(), last, "되돌리기 전 파일을 보관");
    assert!(tmp_files(t.dir.path()).is_empty());

    let s = ready(&t.m, &id);
    assert!(matches!(s.status, DocStatus::Ready { save: SaveState::Saved, original_kept: true, .. }), "{s:?}");
    let v = t.versions();
    assert_eq!(v.iter().map(|l| l.n).collect::<Vec<_>>(), vec![1, 2, 3]);
    assert_eq!(sources(&v[2]), vec![HistorySource::Revert]);
    assert_eq!(v[2].sha256, sha(original()));
    assert_eq!(hist(&t.m, &id), (4, false));
}

#[test]
fn restore_refuses_changed_on_disk() {
    let t = env();
    let (path, id, _files) = t.three();
    // 바깥 프로그램이 파일을 바꿨다.
    let outside = original().to_vec();
    std::fs::write(&path, &outside).unwrap();
    let before_lines = t.versions();
    assert_eq!(t.m.history_restore(&id, 1).unwrap_err(), ErrorCode::RestoreBlocked);
    assert_eq!(std::fs::read(&path).unwrap(), outside, "파일 그대로");
    assert_eq!(t.versions(), before_lines, "기록 그대로");
    // 문서는 그대로 열려 있다(다시 열지 않았다).
    let s = t.m.status(&id).unwrap();
    assert!(matches!(s.status, DocStatus::Ready { .. }), "{s:?}");
    assert_eq!(t.first_word(&id, 1), "셋");
    // 받은 원본으로 되돌리기도 같은 규칙이다.
    assert_eq!(t.m.revert_original(&id).unwrap_err(), ErrorCode::RestoreBlocked);
    assert_eq!(std::fs::read(&path).unwrap(), outside);
}

#[test]
fn restore_refuses_needs_location() {
    let t = env_with(|dir| vec![dir.to_path_buf()]);
    let path = t.copy("a.hwp");
    let id = t.open(&path);
    t.insert(&id, "고침");
    assert_eq!(t.quiet_save(&id), SaveState::NeedsLocation { reason: SaveReason::TempFolder });
    assert_eq!(t.m.history_restore(&id, 0).unwrap_err(), ErrorCode::RestoreBlocked);
    assert_eq!(std::fs::read(&path).unwrap(), original());
    assert_eq!(t.first_word(&id, 2), "고침", "편집 그대로");
}

#[cfg(unix)]
#[test]
fn restore_refuses_read_only() {
    use std::os::unix::fs::PermissionsExt;
    let t = env();
    let (path, id, files) = t.three();
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o444)).unwrap();
    assert_eq!(t.m.history_restore(&id, 1).unwrap_err(), ErrorCode::RestoreBlocked);
    assert_eq!(std::fs::read(&path).unwrap(), files[2]);
    assert_eq!(hist(&t.m, &id), (4, false));
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o644)).unwrap();
}

#[test]
fn restore_unreadable_version() {
    let t = env();
    let (path, id, files) = t.three();
    // 미리 보기 캐시에 모습 2를 올려 둔다(캐시가 있어도 돌아가기는 저장소에서 읽는다).
    t.m.history_page_svg(&id, 2, 0).unwrap();
    std::fs::remove_file(t.history_dir().join("packs").join("2.pack")).unwrap();
    let before_lines = t.versions();
    assert_eq!(t.m.history_restore(&id, 2).unwrap_err(), ErrorCode::HistoryUnreadable);
    assert_eq!(std::fs::read(&path).unwrap(), files[2]);
    assert_eq!(t.versions(), before_lines);
    assert_eq!(hist(&t.m, &id), (4, false));
    assert_eq!(t.first_word(&id, 2), "셋둘");
    // 없는 모습.
    assert_eq!(t.m.history_restore(&id, 9).unwrap_err(), ErrorCode::BadArgs);
}

#[test]
fn restore_write_failure_keeps_file() {
    let t = env();
    let (path, id, files) = t.three();
    t.m.fail_next_version_write_for_test();
    assert_eq!(t.m.history_restore(&id, 1).unwrap_err(), ErrorCode::WriteFailed);
    assert_eq!(std::fs::read(&path).unwrap(), files[2], "파일 그대로");
    assert!(tmp_files(t.dir.path()).is_empty(), "임시 파일이 남지 않는다");
    // 같은 docId로 지금 파일을 다시 열었다. 기록 줄은 쓰기가 성공한 뒤에만 쓴다.
    ready(&t.m, &id);
    assert_eq!(t.first_word(&id, 2), "셋둘");
    assert_eq!(t.versions().len(), 3);
    assert_eq!(hist(&t.m, &id), (4, false));
    // 고칠 수 있다.
    let after = t.save_word(&id, &path, "넷");
    assert_eq!(t.read(4), after);
}

#[test]
fn restore_waits_inflight_autosave() {
    let t = env();
    let (path, id, files) = t.three();
    t.insert(&id, "넷");
    // 작업 스레드를 붙잡고 자동 저장을 청해 둔다(걸쇠 뒤에 줄 선다).
    let latch = t.m.block_worker_for_test(&id).unwrap();
    t.clock.advance(QUIET + 10);
    // (일정 스레드가 먼저 청했을 수도 있다. 어느 쪽이든 내보내기 하나가 걸쇠 뒤에 있다.)
    t.m.save_tick_for_test();
    let r = std::thread::scope(|s| {
        let job = s.spawn(|| t.m.history_restore(&id, 1));
        std::thread::sleep(SHORT);
        assert!(!job.is_finished(), "진행 중인 자동 저장을 기다린다");
        latch.release();
        job.join().unwrap().unwrap()
    });
    ready(&t.m, &id);
    let v = t.versions();
    assert_eq!(v.iter().map(|l| l.n).collect::<Vec<_>>(), vec![1, 2, 3, 4, 5]);
    assert_eq!(r.before, 4, "자동 저장 줄이 먼저");
    assert_eq!(sources(&v[3]), vec![HistorySource::Typed]);
    assert_eq!(sources(&v[4]), vec![HistorySource::Restore]);
    assert_eq!(std::fs::read(&path).unwrap(), files[0]);
    // 돌아간 뒤 옛 편집이 다시 쓰이지 않는다.
    t.clock.advance(MAX_INTERVAL * 3);
    t.m.save_tick_for_test();
    assert_eq!(t.m.wait_saved(&id, LONG).unwrap(), SaveState::Saved);
    assert_eq!(std::fs::read(&path).unwrap(), files[0]);
    assert_eq!(t.first_word(&id, 2), "하나");
    assert_eq!(t.versions().len(), 5);
}

#[test]
fn restore_on_view_only_is_not_editable() {
    let t = env();
    let path = t.dir.path().join("all-locked.hwpx");
    std::fs::write(&path, all_locked_hwpx_fixture()).unwrap();
    let id = t.open(&path);
    // 모든 문단이 잠긴 문서: 첫 고침에서 보기만으로 바뀐다.
    let e = t.m.edit(&id, vec![EditCmd::InsertText { at: pos(0, 0), text: "가".into() }]).unwrap_err();
    assert_eq!(e, ErrorCode::NotEditable);
    assert_eq!(t.m.history_restore(&id, 0).unwrap_err(), ErrorCode::NotEditable);
    assert_eq!(t.m.history_restore(&id, 1).unwrap_err(), ErrorCode::NotEditable);
}

#[test]
fn restore_on_new_doc_is_bad_args() {
    let t = env();
    let s = t.m.new_doc(DocFormat::Hwp).unwrap();
    ready(&t.m, &s.doc_id);
    assert_eq!(t.m.history_restore(&s.doc_id, 0).unwrap_err(), ErrorCode::BadArgs);
    t.insert(&s.doc_id, "가");
    assert_eq!(t.quiet_save(&s.doc_id), SaveState::Saved);
    assert_eq!(t.m.history_restore(&s.doc_id, 0).unwrap_err(), ErrorCode::BadArgs);
    assert_eq!(t.m.history_restore(&s.doc_id, 1).unwrap_err(), ErrorCode::BadArgs);
}

#[test]
fn restored_file_is_found_again_after_reopen() {
    let t = env();
    let (path, id, files) = t.three();
    t.restore(&id, 1);
    assert_eq!(hist(&t.m, &id), (5, false));
    t.m.close(&id).unwrap();
    t.m.join_closed_for_test();
    let clock = Arc::new(ManualClock::new(2_000_000));
    let m2 = DocManager::with_config(Arc::new(config(t.data.path(), &clock, Vec::new())));
    let s = m2.open_path(&path);
    ready(&m2, &s.doc_id);
    assert_eq!(hist(&m2, &s.doc_id), (5, false), "같은 번호로 찾아 기록이 이어진다");
    let list = m2.history_list(&s.doc_id).unwrap();
    assert_eq!(list.entries.iter().find(|e| e.current).map(|e| e.version), Some(4));
    assert_eq!(std::fs::read(&path).unwrap(), files[0]);
}

// ---------- 더한 시험 ----------

/// 돌아가기의 덧붙이기도 저장과 같은 길(덧붙이기 → 솎아 내기 → 수 다시 읽기)을 탄다. 솎아 내기는 가장 최근 줄을
/// 늘 남기고 바로 앞 줄(`before`)은 최근 `KEEP_MAX` 안이라 남는다. 목표 모습 줄은 창 밖이면 솎일 수 있지만
/// 바이트는 돌아가기 전에 읽었고, 같은 바이트가 새 줄(출처 돌아감)로 남는다.
#[test]
fn restore_keeps_before_and_target_bytes_through_prune() {
    let t = env();
    let (path, id, files) = t.three();
    // 기록 줄을 200개 넘게 쌓는다(솎아 내기는 다음 덧붙이기 때 돈다). 맨 위 줄이 지금 파일과 달라지므로
    // 돌아가기가 지금 파일을 먼저 `before`로 남긴다.
    let a = aid();
    {
        let _g = doc_guard(&a);
        let store = t.store();
        for i in 0..205u32 {
            let junk = format!("쌓기 {i}").into_bytes();
            store.append(&a, &junk, &sha(&junk), 1_000_000, &[HistorySource::Typed]).unwrap();
        }
    }
    let r = t.restore(&id, 1);
    assert_eq!(std::fs::read(&path).unwrap(), files[0]);
    let v = t.versions();
    assert!(v.len() <= 200, "솎였다: {}", v.len());
    let before = v.iter().find(|l| l.n == r.before).expect("before 줄은 남는다");
    assert_eq!(sources(before), vec![HistorySource::Typed]);
    assert_eq!(t.read(r.before), files[2], "before == 돌아가기 직전 파일");
    let last = v.last().unwrap();
    assert_eq!(sources(last), vec![HistorySource::Restore]);
    assert_eq!(t.read(last.n), files[0], "목표 바이트는 새 줄로 남는다");
    assert_eq!(hist(&t.m, &id), (v.len() as u32 + 1, false), "기록 수 = 줄 + 받은 원본");
    // 되돌리기 단추(before로 돌아가기)가 된다.
    t.restore(&id, r.before);
    assert_eq!(std::fs::read(&path).unwrap(), files[2]);
}

#[test]
fn restore_history_panic_keeps_restore() {
    let t = env();
    let (path, id, files) = t.three();
    t.m.panic_next_history_for_test();
    let r = t.restore(&id, 1);
    assert_eq!(r.before, 3);
    assert_eq!(std::fs::read(&path).unwrap(), files[0], "파일 쓰기는 성공");
    assert_eq!(hist(&t.m, &id), (4, true), "줄은 못 남겼고 표시만 선다");
    assert_eq!(t.versions().len(), 3);
    // 다음 저장은 정상으로 남는다.
    let after = t.save_word(&id, &path, "넷");
    assert_eq!(hist(&t.m, &id), (5, false));
    assert_eq!(t.read(4), after);
}

#[test]
fn history_restore_command() {
    let t = env();
    let (path, id, files) = t.three();
    drop(t.m);
    // 명령 길: 같은 데이터 폴더로 Core를 만든다.
    let clock = Arc::new(ManualClock::new(3_000_000));
    let core = Core::with_config(config(t.data.path(), &clock, Vec::new()));
    let s = core.docs.open_path(&path);
    ready(&core.docs, &s.doc_id);
    let v = dispatch(&core, "history_restore", json!({ "docId": s.doc_id, "version": 1 })).unwrap();
    assert_eq!(v["summary"]["docId"], s.doc_id.as_str());
    assert_eq!(v["before"], 3);
    assert!(v["targetAtMs"].as_u64().is_some(), "{v}");
    ready(&core.docs, &s.doc_id);
    assert_eq!(std::fs::read(&path).unwrap(), files[0]);
    let _ = id;
    let e = dispatch(&core, "history_restore", json!({ "docId": "d999", "version": 1 })).unwrap_err();
    assert_eq!(e.code, ErrorCode::UnknownDoc);
    let e = dispatch(&core, "history_restore", json!({ "docId": s.doc_id })).unwrap_err();
    assert_eq!(e.code, ErrorCode::BadArgs);
    let e = dispatch(&core, "history_restore", json!({ "docId": s.doc_id, "version": -1 })).unwrap_err();
    assert_eq!(e.code, ErrorCode::BadArgs);
    let e = dispatch(&core, "history_restore", json!({ "docId": s.doc_id, "version": 77 })).unwrap_err();
    assert_eq!(e.code, ErrorCode::BadArgs);
}

// ---------- 저장 뒤·물리기 전의 틈 ----------

const GAP: &str = "끼어듦";

/// 돌아가기·되돌리기의 "저장이 끝난 뒤 옛 작업 스레드를 물리기 전" 자리에서 편집 하나를 넣게 한다.
fn edit_in_gap(t: &Env, id: &str) {
    let id = id.to_string();
    t.m.on_restore_gap_for_test(move |m| {
        m.edit(&id, vec![EditCmd::InsertText { at: pos(0, 0), text: GAP.into() }]).expect("틈의 편집");
    });
}

#[test]
fn restore_refuses_when_edit_lands_after_save() {
    let t = env();
    let (path, id, files) = t.three();
    edit_in_gap(&t, &id);
    assert_eq!(t.m.history_restore(&id, 1).unwrap_err(), ErrorCode::RestoreBlocked);
    assert_eq!(std::fs::read(&path).unwrap(), files[2], "파일 그대로");
    assert!(tmp_files(t.dir.path()).is_empty());
    // 문서는 그대로 열려 있고 틈의 편집이 살아 있다.
    ready(&t.m, &id);
    assert_eq!(t.first_word(&id, GAP.chars().count() as u32), GAP);
    // 돌아가기 직전 모습은 기록 맨 위(모습 3)와 같아 새 줄이 생기지 않았다.
    assert_eq!(t.versions().len(), 3);
    // 저장하면 그 편집이 파일에 들어간다.
    assert_eq!(t.quiet_save(&id), SaveState::Saved);
    let saved = std::fs::read(&path).unwrap();
    assert_ne!(saved, files[2], "틈의 편집이 저장됐다");
    assert_eq!(t.read(4), saved);
    // 다시 돌아가기는 된다. 그 편집은 직전 모습(4)으로 남아 되찾을 수 있다.
    let r = t.restore(&id, 1);
    assert_eq!(r.before, 4);
    assert_eq!(std::fs::read(&path).unwrap(), files[0]);
    t.restore(&id, r.before);
    assert_eq!(std::fs::read(&path).unwrap(), saved);
    assert_eq!(t.first_word(&id, GAP.chars().count() as u32), GAP);
}

#[test]
fn revert_refuses_when_edit_lands_after_save() {
    let t = env();
    let path = t.copy("a.hwp");
    let id = t.open(&path);
    t.save_word(&id, &path, "하나");
    let last = t.save_word(&id, &path, "둘");
    edit_in_gap(&t, &id);
    assert_eq!(t.m.revert_original(&id).unwrap_err(), ErrorCode::RestoreBlocked);
    assert_eq!(std::fs::read(&path).unwrap(), last, "파일 그대로");
    assert!(tmp_files(t.dir.path()).is_empty());
    ready(&t.m, &id);
    assert_eq!(t.first_word(&id, GAP.chars().count() as u32), GAP);
    assert_eq!(t.versions().len(), 2, "기록 줄 그대로");
    // 되돌리기 전 파일 보관(before-revert)은 남을 수 있다. 남았다면 그때의 파일(= 지금 파일)이다.
    let kept: Vec<PathBuf> = std::fs::read_dir(t.history_dir())
        .unwrap()
        .filter_map(|e| e.ok())
        .map(|e| e.path())
        .filter(|p| p.file_name().unwrap().to_string_lossy().starts_with("before-revert-"))
        .collect();
    assert!(kept.len() <= 1, "{kept:?}");
    for p in &kept {
        assert_eq!(std::fs::read(p).unwrap(), last);
    }
    // 저장하면 그 편집이 파일에 들어간다.
    assert_eq!(t.quiet_save(&id), SaveState::Saved);
    let saved = std::fs::read(&path).unwrap();
    assert_ne!(saved, last, "틈의 편집이 저장됐다");
    assert_eq!(t.read(3), saved);
    // 다시 되돌리기는 된다.
    let s = t.m.revert_original(&id).unwrap();
    assert_eq!(s.doc_id, id);
    ready(&t.m, &id);
    assert_eq!(std::fs::read(&path).unwrap(), original());
    let v = t.versions();
    assert_eq!(v.iter().map(|l| l.n).collect::<Vec<_>>(), vec![1, 2, 3, 4]);
    assert_eq!(sources(&v[3]), vec![HistorySource::Revert]);
}
