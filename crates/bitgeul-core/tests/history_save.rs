//! M3g T3: 저장 길에 잇기 — 저장에 성공할 때마다 지난 모습 한 줄, 출처, 기록 수, 옮긴 파일 찾기, 새 문서.
//! `cargo test -p bitgeul-core --all-features --test history_save`
//!
//! 시간은 `ManualClock`으로만 돌린다(`tests/save_session.rs`와 같은 도우미 모양). 파일은 시험마다 만든 임시 폴더에만 쓴다.
#![cfg(feature = "testkit")]

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use bitgeul_core::archive::{archive_id, ArchiveId};
use bitgeul_core::clock::ManualClock;
use bitgeul_core::config::{CoreConfig, SaveTiming};
use bitgeul_core::history::doc_guard;
use bitgeul_core::history::store::{HistoryStore, LineKind, VersionLine};
use bitgeul_core::protocol::{
    DocFormat, DocStatus, DocSummary, EditCmd, HistorySource, Placement, SaveReason, SaveState, TextPos,
};
use bitgeul_core::session::DocManager;
use bitgeul_core::testkit::{hwp_fixture, hwpx_fixture, jpeg_bytes};
use sha2::{Digest, Sha256};
use tempfile::TempDir;

const LONG: Duration = Duration::from_secs(30);
const QUIET: u64 = 50;
const MAX_INTERVAL: u64 = 200;

struct Env {
    m: DocManager,
    clock: Arc<ManualClock>,
    dir: TempDir,
    data: TempDir,
}

fn config(data: &Path, clock: &Arc<ManualClock>) -> CoreConfig {
    let mut cfg = CoreConfig::new(data.to_path_buf());
    cfg.clock = clock.clone();
    cfg.save = SaveTiming { quiet_ms: QUIET, max_interval_ms: MAX_INTERVAL };
    cfg.temp_roots = Vec::new();
    cfg
}

fn env() -> Env {
    let dir = tempfile::tempdir().unwrap();
    let data = tempfile::tempdir().unwrap();
    let clock = Arc::new(ManualClock::new(1_000_000));
    let cfg = config(data.path(), &clock);
    Env { m: DocManager::with_config(Arc::new(cfg)), clock, dir, data }
}

fn original() -> &'static [u8] {
    static BYTES: std::sync::OnceLock<Vec<u8>> = std::sync::OnceLock::new();
    BYTES.get_or_init(|| hwp_fixture(4))
}

fn original_hwpx() -> &'static [u8] {
    static BYTES: std::sync::OnceLock<Vec<u8>> = std::sync::OnceLock::new();
    BYTES.get_or_init(|| hwpx_fixture(4))
}

fn sha(bytes: &[u8]) -> [u8; 32] {
    Sha256::digest(bytes).into()
}

fn id_of(bytes: &[u8]) -> ArchiveId {
    archive_id(&sha(bytes))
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

impl Env {
    fn copy_bytes(&self, name: &str, bytes: &[u8]) -> PathBuf {
        let p = self.dir.path().join(name);
        std::fs::write(&p, bytes).unwrap();
        p
    }

    fn copy(&self, name: &str) -> PathBuf {
        self.copy_bytes(name, original())
    }

    fn open(&self, path: &Path) -> String {
        let s = self.m.open_path(path);
        ready(&self.m, &s.doc_id);
        s.doc_id
    }

    fn insert(&self, id: &str, para: u32, offset: u32, text: &str) {
        self.m
            .edit(id, vec![EditCmd::InsertText { at: pos(para, offset), text: text.into() }])
            .expect("편집");
    }

    /// 문단 0의 처음 두 글자를 `text`로 바꾼다(찾아 바꾸기와 같은 명령).
    fn replace(&self, id: &str, text: &str) {
        let expect = self.m.text(id, pos(0, 0), pos(0, 2)).unwrap();
        self.m
            .edit(id, vec![EditCmd::ReplaceRange { start: pos(0, 0), end: pos(0, 2), text: text.into(), expect }])
            .expect("바꾸기");
    }

    fn quiet_save(&self, id: &str) -> SaveState {
        self.clock.advance(QUIET + 10);
        self.m.wait_saved(id, LONG).unwrap()
    }

    fn store(&self) -> HistoryStore {
        HistoryStore::new(self.data.path())
    }

    fn versions(&self, id: &ArchiveId) -> Vec<VersionLine> {
        let _g = doc_guard(id);
        self.store().versions(id)
    }

    fn read(&self, id: &ArchiveId, n: u32) -> Vec<u8> {
        let _g = doc_guard(id);
        self.store().read(id, n).unwrap_or_else(|e| panic!("모습 {n} 읽기: {e:?}"))
    }

    fn history_dir(&self, id: &ArchiveId) -> PathBuf {
        self.data.path().join("history").join(id)
    }

    fn reopen_manager(&self) -> DocManager {
        let clock = Arc::new(ManualClock::new(2_000_000));
        DocManager::with_config(Arc::new(config(self.data.path(), &clock)))
    }
}

fn sources(l: &VersionLine) -> Vec<HistorySource> {
    match &l.kind {
        LineKind::Version { sources, .. } => sources.clone(),
        other => panic!("모습 줄이어야 한다: {other:?}"),
    }
}

fn packs_bytes(dir: &Path) -> u64 {
    match std::fs::read_dir(dir.join("packs")) {
        Ok(rd) => rd.filter_map(|e| e.ok()).filter_map(|e| e.metadata().ok()).map(|m| m.len()).sum(),
        Err(_) => 0,
    }
}

// ---------- 계획서 시험 ----------

#[test]
fn each_save_appends_one_version() {
    let t = env();
    let path = t.copy("a.hwp");
    let id = t.open(&path);
    let aid = id_of(original());
    let mut shas = Vec::new();
    for w in ["하나", "둘", "셋"] {
        t.insert(&id, 0, 0, w);
        assert_eq!(t.quiet_save(&id), SaveState::Saved);
        shas.push(sha(&std::fs::read(&path).unwrap()));
    }
    let r = ready(&t.m, &id);
    assert!(matches!(r.status, DocStatus::Ready { history_count: 4, history_failed: false, .. }), "{r:?}");
    let v = t.versions(&aid);
    assert_eq!(v.iter().map(|l| l.n).collect::<Vec<_>>(), vec![1, 2, 3]);
    assert_eq!(v.iter().map(|l| l.sha256).collect::<Vec<_>>(), shas, "줄의 sha == 그때 파일 sha");
    assert_eq!(v.last().unwrap().sha256, sha(&std::fs::read(&path).unwrap()), "마지막 줄 == 지금 파일");
    // 시각은 설정의 시계다.
    for l in &v {
        let LineKind::Version { at_ms, .. } = &l.kind else { unreachable!() };
        assert!(*at_ms >= 1_000_000, "{at_ms}");
    }
}

#[test]
fn version_bytes_equal_saved_file() {
    for (name, orig) in [("a.hwp", original()), ("a.hwpx", original_hwpx())] {
        let t = env();
        let path = t.copy_bytes(name, orig);
        let id = t.open(&path);
        let aid = id_of(orig);
        let mut files = Vec::new();
        for w in ["하나 ", "둘 ", "셋 "] {
            t.insert(&id, 0, 0, w);
            assert_eq!(t.quiet_save(&id), SaveState::Saved, "{name}");
            files.push(std::fs::read(&path).unwrap());
        }
        assert_eq!(t.read(&aid, 0), orig, "{name}: 0번은 받은 원본");
        for (i, f) in files.iter().enumerate() {
            assert_eq!(&t.read(&aid, i as u32 + 1), f, "{name}: 모습 {} == 그때 저장본", i + 1);
        }
    }
}

#[test]
fn sources_follow_edits() {
    let t = env();
    let path = t.copy("a.hwp");
    let id = t.open(&path);
    let aid = id_of(original());
    use HistorySource::{Replace, Typed};

    t.insert(&id, 0, 0, "가");
    assert_eq!(t.quiet_save(&id), SaveState::Saved);
    assert_eq!(sources(t.versions(&aid).last().unwrap()), vec![Typed]);

    t.replace(&id, "나다");
    assert_eq!(t.quiet_save(&id), SaveState::Saved);
    assert_eq!(sources(t.versions(&aid).last().unwrap()), vec![Replace]);

    t.replace(&id, "라마");
    t.insert(&id, 0, 0, "바");
    assert_eq!(t.quiet_save(&id), SaveState::Saved);
    // 출처는 `HistorySource`의 정렬 차례(선언 차례: typed, replace — T1 계약 `history_list.json`과 같다).
    assert_eq!(sources(t.versions(&aid).last().unwrap()), vec![Typed, Replace]);

    // 되돌리기도 직접 고침이다.
    t.m.undo(&id).unwrap();
    assert_eq!(t.quiet_save(&id), SaveState::Saved);
    assert_eq!(sources(t.versions(&aid).last().unwrap()), vec![Typed]);
}

#[test]
fn failed_save_keeps_sources_for_next() {
    let t = env();
    let path = t.copy("a.hwp");
    let id = t.open(&path);
    let aid = id_of(original());
    t.replace(&id, "나다");
    t.m.force_verify_failure_for_test(&id).unwrap();
    assert_eq!(t.quiet_save(&id), SaveState::Problem { reason: SaveReason::VerifyFailed });
    assert!(t.versions(&aid).is_empty(), "실패한 저장은 남기지 않는다");
    t.m.clear_verify_failure_for_test(&id).unwrap();
    t.insert(&id, 0, 0, "가");
    assert_eq!(t.quiet_save(&id), SaveState::Saved);
    let v = t.versions(&aid);
    assert_eq!(v.len(), 1);
    assert_eq!(sources(&v[0]), vec![HistorySource::Typed, HistorySource::Replace]);
}

#[cfg(unix)]
#[test]
fn history_write_failure_keeps_save() {
    let t = env();
    let path = t.copy("a.hwp");
    let id = t.open(&path);
    let aid = id_of(original());
    // 묶음 폴더 자리를 보통 파일로 막아 둔다(받은 원본 보관은 된다).
    let dir = t.history_dir(&aid);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("packs"), b"x").unwrap();

    t.insert(&id, 0, 0, "고침");
    assert_eq!(t.quiet_save(&id), SaveState::Saved, "기록은 저장을 막지 않는다");
    assert_ne!(std::fs::read(&path).unwrap(), original(), "파일은 바뀌었다");
    assert_eq!(hist(&t.m, &id), (1, true), "받은 원본만, 남기지 못함 표시");
    assert!(t.versions(&aid).is_empty(), "모습 줄 없음");

    std::fs::remove_file(dir.join("packs")).unwrap();
    t.insert(&id, 0, 0, "또");
    assert_eq!(t.quiet_save(&id), SaveState::Saved);
    assert_eq!(hist(&t.m, &id), (2, false), "다음 성공에 표시가 풀린다");
    let v = t.versions(&aid);
    assert_eq!(v.len(), 1);
    assert_eq!(v[0].sha256, sha(&std::fs::read(&path).unwrap()));
}

#[test]
fn archive_failure_still_blocks_save() {
    let t = env();
    let path = t.copy("a.hwp");
    let id = t.open(&path);
    std::fs::write(t.data.path().join("history"), b"x").unwrap();
    t.insert(&id, 0, 0, "고침");
    assert_eq!(t.quiet_save(&id), SaveState::Problem { reason: SaveReason::ArchiveFailed });
    assert_eq!(std::fs::read(&path).unwrap(), original());
    assert_eq!(hist(&t.m, &id), (0, false));
}

#[test]
fn count_survives_reopen() {
    let t = env();
    let path = t.copy("a.hwp");
    let id = t.open(&path);
    for w in ["하나", "둘", "셋"] {
        t.insert(&id, 0, 0, w);
        assert_eq!(t.quiet_save(&id), SaveState::Saved);
    }
    t.m.close(&id).unwrap();
    t.m.join_closed_for_test();
    let m2 = t.reopen_manager();
    let s = m2.open_path(&path);
    ready(&m2, &s.doc_id);
    assert_eq!(hist(&m2, &s.doc_id), (4, false));
}

#[test]
fn moved_last_saved_file_continues_history() {
    let t = env();
    let path = t.copy("a.hwp");
    let id = t.open(&path);
    let aid = id_of(original());
    for w in ["하나", "둘"] {
        t.insert(&id, 0, 0, w);
        assert_eq!(t.quiet_save(&id), SaveState::Saved);
    }
    t.m.close(&id).unwrap();
    t.m.join_closed_for_test();
    let other = tempfile::tempdir().unwrap();
    let moved = other.path().join("옮김.hwp");
    std::fs::rename(&path, &moved).unwrap();

    let id2 = t.open(&moved);
    assert_eq!(hist(&t.m, &id2), (3, false));
    t.insert(&id2, 0, 0, "셋");
    assert_eq!(t.quiet_save(&id2), SaveState::Saved);
    let v = t.versions(&aid);
    assert_eq!(v.iter().map(|l| l.n).collect::<Vec<_>>(), vec![1, 2, 3], "같은 기록에 이어진다");
    assert_eq!(v[2].sha256, sha(&std::fs::read(&moved).unwrap()));
    assert_eq!(hist(&t.m, &id2), (4, false));
}

#[test]
fn moved_original_file_continues_history() {
    let t = env();
    let path = t.copy("a.hwp");
    let id = t.open(&path);
    let aid = id_of(original());
    for w in ["하나", "둘"] {
        t.insert(&id, 0, 0, w);
        assert_eq!(t.quiet_save(&id), SaveState::Saved);
    }
    let other = tempfile::tempdir().unwrap();
    let copy = other.path().join("받은 그대로.hwp");
    std::fs::write(&copy, original()).unwrap();
    let id2 = t.open(&copy);
    assert_eq!(hist(&t.m, &id2), (3, false), "같은 번호, 수 그대로");
    t.insert(&id2, 0, 0, "셋");
    assert_eq!(t.quiet_save(&id2), SaveState::Saved);
    assert_eq!(t.versions(&aid).len(), 3);
}

#[test]
fn intermediate_version_bytes_are_not_looked_up() {
    let t = env();
    let path = t.copy("a.hwp");
    let id = t.open(&path);
    let aid = id_of(original());
    t.insert(&id, 0, 0, "하나");
    assert_eq!(t.quiet_save(&id), SaveState::Saved);
    let v1 = t.read(&aid, 1);
    t.insert(&id, 0, 0, "둘");
    assert_eq!(t.quiet_save(&id), SaveState::Saved);

    let mid = t.copy_bytes("중간.hwp", &v1);
    let id2 = t.open(&mid);
    assert_eq!(hist(&t.m, &id2), (0, false), "가운데 모습은 찾지 않는다");
    t.insert(&id2, 0, 0, "셋");
    assert_eq!(t.quiet_save(&id2), SaveState::Saved);
    let new_id = id_of(&v1);
    assert_ne!(new_id, aid);
    assert_eq!(t.read(&new_id, 0), v1, "새 번호의 받은 원본은 그 바이트");
    assert_eq!(t.versions(&aid).len(), 2, "옛 기록은 그대로");
}

#[test]
fn save_as_appends_to_same_history() {
    let t = env();
    let path = t.copy("a.hwp");
    let id = t.open(&path);
    let aid = id_of(original());
    t.insert(&id, 0, 0, "하나");
    assert_eq!(t.quiet_save(&id), SaveState::Saved);
    t.insert(&id, 0, 0, "둘");
    let other = tempfile::tempdir().unwrap();
    let target = other.path().join("다른.hwp");
    let s = t.m.save_as(&id, &target).unwrap();
    assert!(matches!(s.status, DocStatus::Ready { history_count: 3, history_failed: false, .. }), "{s:?}");
    let v = t.versions(&aid);
    assert_eq!(v.len(), 2);
    assert_eq!(v[1].sha256, sha(&std::fs::read(&target).unwrap()));
    t.insert(&id, 0, 0, "셋");
    assert_eq!(t.quiet_save(&id), SaveState::Saved);
    let v = t.versions(&aid);
    assert_eq!(v.len(), 3);
    assert_eq!(v[2].sha256, sha(&std::fs::read(&target).unwrap()));
}

#[test]
fn two_copies_append_distinct_numbers() {
    let t = env();
    let a = t.copy("a.hwp");
    let b = t.copy("b.hwp");
    let ia = t.open(&a);
    let ib = t.open(&b);
    let aid = id_of(original());
    let mut want = Vec::new();
    for (i, w) in ["가", "나", "다", "라"].iter().enumerate() {
        let (id, path) = if i % 2 == 0 { (&ia, &a) } else { (&ib, &b) };
        t.insert(id, 0, 0, w);
        assert_eq!(t.quiet_save(id), SaveState::Saved);
        want.push(sha(&std::fs::read(path).unwrap()));
    }
    let v = t.versions(&aid);
    assert_eq!(v.iter().map(|l| l.n).collect::<Vec<_>>(), vec![1, 2, 3, 4]);
    assert_eq!(v.iter().map(|l| l.sha256).collect::<Vec<_>>(), want, "각 줄 == 그때 그 복사본 파일");
}

#[test]
fn new_doc_has_no_history_until_reopened() {
    let t = env();
    let s = t.m.new_doc(DocFormat::Hwp).unwrap();
    let id = s.doc_id;
    ready(&t.m, &id);
    t.insert(&id, 0, 0, "새 글");
    assert_eq!(t.quiet_save(&id), SaveState::Saved);
    let dest = t.dir.path().join("이름.hwp");
    let s = t.m.save_as(&id, &dest).unwrap();
    assert!(matches!(s.status, DocStatus::Ready { history_count: 0, history_failed: false, .. }), "{s:?}");
    assert!(!t.data.path().join("history").exists(), "새 문서는 기록 폴더를 만들지 않는다");

    t.m.close(&id).unwrap();
    t.m.join_closed_for_test();
    let opened = std::fs::read(&dest).unwrap();
    let id2 = t.open(&dest);
    assert_eq!(hist(&t.m, &id2), (0, false));
    t.insert(&id2, 0, 0, "고침");
    assert_eq!(t.quiet_save(&id2), SaveState::Saved);
    let aid = id_of(&opened);
    assert_eq!(t.read(&aid, 0), opened, "original == 열 때 바이트");
    assert_eq!(hist(&t.m, &id2), (2, false));
}

#[test]
fn unchanged_save_adds_nothing() {
    let t = env();
    let path = t.copy("a.hwp");
    let id = t.open(&path);
    let aid = id_of(original());
    t.insert(&id, 0, 0, "하나");
    assert_eq!(t.quiet_save(&id), SaveState::Saved);
    let before = std::fs::read(&path).unwrap();
    // 고쳤다가 같은 글로 되돌린다.
    t.insert(&id, 0, 0, "둘");
    t.m.edit(&id, vec![EditCmd::DeleteRange { from: pos(0, 0), to: pos(0, 1) }]).unwrap();
    assert_eq!(t.quiet_save(&id), SaveState::Saved);
    let after = std::fs::read(&path).unwrap();
    assert_eq!(after, before, "같은 글이면 저장본 바이트도 같다(이 시험의 전제)");
    assert_eq!(t.versions(&aid).len(), 1, "줄이 늘지 않는다");
    assert_eq!(hist(&t.m, &id), (2, false));
}

/// 1MB 안팎 hwpx(잡음 그림 하나)에서 한 글자 고침을 20번 저장하면 묶음 전체가 저장본 합의 절반보다 작다.
#[test]
fn packs_are_shared_across_small_edits() {
    let t = env();
    let path = t.copy_bytes("big.hwpx", original_hwpx());
    let id = t.open(&path);
    let aid = id_of(original_hwpx());
    let name = t.m.put_picture_bytes(&id, jpeg_bytes(700, 700, false, true)).unwrap().name;
    let cmd = EditCmd::InsertPicture { at: pos(0, 0), name, width: None, height: None, placement: Placement::Inline };
    t.m.edit(&id, vec![cmd]).unwrap();
    assert_eq!(t.quiet_save(&id), SaveState::Saved);
    let size = std::fs::metadata(&path).unwrap().len();
    assert!(size > 500_000, "1MB 안팎이어야 한다: {size}");

    let mut total = 0u64;
    for i in 0..20 {
        t.insert(&id, 1, 0, if i % 2 == 0 { "가" } else { "나" });
        assert_eq!(t.quiet_save(&id), SaveState::Saved);
        total += std::fs::metadata(&path).unwrap().len();
    }
    assert_eq!(t.versions(&aid).len(), 21);
    let packs = packs_bytes(&t.history_dir(&aid));
    let ratio = packs as f64 / total as f64;
    assert!(ratio < 0.5, "묶음 {packs} / 저장본 합 {total} = {ratio:.3}");
}

// ---------- M3g T4: 솎아 내기 ----------

const DAY_MS: u64 = 86_400_000;

#[test]
fn prune_after_save_uses_config_clock() {
    let t = env();
    let path = t.copy("a.hwp");
    let id = t.open(&path);
    let aid = id_of(original());
    // 시계가 같은 날(UTC)인 동안 세 번 저장한다: 모습 1~3, 기록 수 4(받은 원본 포함).
    for w in ["하나", "둘", "셋"] {
        t.insert(&id, 0, 0, w);
        assert_eq!(t.quiet_save(&id), SaveState::Saved);
    }
    assert_eq!(hist(&t.m, &id), (4, false));
    // 31일 뒤 한 번 더 저장하면 옛 날의 세 줄이 마지막 하나로 줄고(2, 3 가운데 3), 새 줄이 붙는다.
    t.clock.advance(31 * DAY_MS);
    t.insert(&id, 0, 0, "넷");
    assert_eq!(t.quiet_save(&id), SaveState::Saved);
    let v = t.versions(&aid);
    assert_eq!(v.iter().map(|l| l.n).collect::<Vec<_>>(), vec![3, 4]);
    // 지워진 모습의 묶음은 남은 모습이 쓰지 않으면 없다. 남은 모습은 모두 읽힌다.
    assert_eq!(t.read(&aid, 4), std::fs::read(&path).unwrap());
    assert!(!t.read(&aid, 3).is_empty());
    // 받은 원본(0번)은 그대로.
    assert_eq!(t.read(&aid, 0), original());
    // 기록 수는 줄을 다시 읽은 값: 원본 + 모습 둘.
    assert_eq!(hist(&t.m, &id), (3, false));
    // 다음 저장은 번호가 이어진다.
    t.insert(&id, 0, 0, "다섯");
    assert_eq!(t.quiet_save(&id), SaveState::Saved);
    assert_eq!(t.versions(&aid).iter().map(|l| l.n).collect::<Vec<_>>(), vec![3, 4, 5]);
    assert_eq!(hist(&t.m, &id), (4, false));
}

#[test]
fn nothing_to_prune_within_a_day() {
    // 같은 날 안의 몇 줄은 솎아 내지 않는다.
    let t = env();
    let path = t.copy("a.hwp");
    let id = t.open(&path);
    let aid = id_of(original());
    for w in ["하나", "둘"] {
        t.insert(&id, 0, 0, w);
        assert_eq!(t.quiet_save(&id), SaveState::Saved);
    }
    assert_eq!(t.versions(&aid).len(), 2);
    assert_eq!(hist(&t.m, &id), (3, false));
}

#[test]
fn history_panic_keeps_save() {
    // 저장이 성공한 뒤의 남기기(덧붙이기·솎아 내기)가 패닉해도 저장은 `Saved`이고 표시만 선다(T7).
    let t = env();
    let path = t.copy("a.hwp");
    let id = t.open(&path);
    let aid = id_of(original());
    t.insert(&id, 0, 0, "하나");
    assert_eq!(t.quiet_save(&id), SaveState::Saved);
    assert_eq!(hist(&t.m, &id), (2, false));
    let first = std::fs::read(&path).unwrap();

    t.m.panic_next_history_for_test();
    t.insert(&id, 0, 0, "둘");
    assert_eq!(t.quiet_save(&id), SaveState::Saved, "기록 쪽 패닉은 저장을 막지 않는다");
    let second = std::fs::read(&path).unwrap();
    assert_ne!(second, first, "파일은 새 바이트");
    assert_eq!(hist(&t.m, &id), (2, true), "기록 수는 그대로, 남기지 못함 표시");
    assert_eq!(t.versions(&aid).len(), 1);
    // 문서 번호 잠금이 막히지 않았다: 목록을 읽을 수 있다.
    assert_eq!(t.m.history_list(&id).unwrap().entries.len(), 2);

    // 그다음 저장은 정상으로 남기고 수가 맞는다.
    t.insert(&id, 0, 0, "셋");
    assert_eq!(t.quiet_save(&id), SaveState::Saved);
    assert_eq!(hist(&t.m, &id), (3, false));
    let v = t.versions(&aid);
    assert_eq!(v.len(), 2);
    assert_eq!(v[1].sha256, sha(&std::fs::read(&path).unwrap()));
}
