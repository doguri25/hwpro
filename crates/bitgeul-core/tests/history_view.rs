//! M3g T5: 미리 보기 스레드와 지난 모습 목록·쪽 그림.
//! `cargo test -p bitgeul-core --all-features --test history_view`
//!
//! 시간은 `ManualClock`으로만 돌린다(`tests/history_save.rs`와 같은 도우미 모양). 파일은 시험마다 만든 임시 폴더에만 쓴다.
#![cfg(feature = "testkit")]

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use bitgeul_core::archive::{archive_id, ArchiveId};
use bitgeul_core::clock::ManualClock;
use bitgeul_core::commands::{dispatch, Core};
use bitgeul_core::config::{CoreConfig, SaveTiming};
use bitgeul_core::history::doc_guard;
use bitgeul_core::history::store::{Appended, HistoryStore, LineKind, VersionLine};
use bitgeul_core::protocol::{
    DocFormat, DocStatus, DocSummary, EditCmd, ErrorCode, HistoryList, HistorySource, HistorySvg, SaveState,
    TextPos,
};
use bitgeul_core::session::{DocManager, OpenHook};
use bitgeul_core::testkit::hwp_fixture;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use tempfile::TempDir;

const LONG: Duration = Duration::from_secs(30);
const QUIET: u64 = 50;
const MAX_INTERVAL: u64 = 200;

/// 열기 고리: 이름이 `prefix`(기본 `history:`)로 시작하고 `hold`가 켜져 있으면 풀릴 때까지 멈춘다. 본 이름을 모은다.
#[derive(Default)]
struct Hold {
    held: Mutex<bool>,
    freed: Condvar,
    seen: Mutex<Vec<String>>,
    prefix: Mutex<Option<String>>,
}

impl Hold {
    fn hook(self: &Arc<Self>) -> OpenHook {
        let me = self.clone();
        Arc::new(move |name: &str| {
            me.seen.lock().unwrap().push(name.to_string());
            let prefix = me.prefix.lock().unwrap().clone().unwrap_or_else(|| "history:".to_string());
            if !name.starts_with(&prefix) {
                return;
            }
            let mut held = me.held.lock().unwrap();
            while *held {
                held = me.freed.wait(held).unwrap();
            }
        })
    }

    fn set(&self, on: bool) {
        *self.held.lock().unwrap() = on;
        self.freed.notify_all();
    }
}

struct Env {
    m: DocManager,
    clock: Arc<ManualClock>,
    dir: TempDir,
    data: TempDir,
    hold: Arc<Hold>,
}

impl Drop for Env {
    fn drop(&mut self) {
        // 붙잡힌 열기가 관리자 정리를 막지 않게.
        self.hold.set(false);
    }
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
    let hold = Arc::new(Hold::default());
    let cfg = config(data.path(), &clock);
    Env { m: DocManager::with_config_and_hook(Arc::new(cfg), hold.hook()), clock, dir, data, hold }
}

fn original() -> &'static [u8] {
    static BYTES: std::sync::OnceLock<Vec<u8>> = std::sync::OnceLock::new();
    BYTES.get_or_init(|| hwp_fixture(4))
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

/// (revision, save)
fn doc_state(m: &DocManager, id: &str) -> (u64, SaveState) {
    match m.status(id).unwrap().status {
        DocStatus::Ready { revision, save, .. } => (revision, save),
        other => panic!("Ready여야 한다: {other:?}"),
    }
}

fn err<T: std::fmt::Debug>(r: Result<T, ErrorCode>) -> ErrorCode {
    r.expect_err("오류여야 한다")
}

/// rhwp는 글자마다 `<text>`를 따로 낸다. 글 내용만 이어 붙인다(공백은 그려지지 않는다).
fn svg_text(svg: &str) -> String {
    svg.split("<text")
        .skip(1)
        .filter_map(|t| t.split_once('>').and_then(|(_, rest)| rest.split('<').next()))
        .collect()
}

fn sources(l: &VersionLine) -> Vec<HistorySource> {
    match &l.kind {
        LineKind::Version { sources, .. } => sources.clone(),
        other => panic!("모습 줄이어야 한다: {other:?}"),
    }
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

    fn insert(&self, id: &str, para: u32, offset: u32, text: &str) {
        self.m
            .edit(id, vec![EditCmd::InsertText { at: pos(para, offset), text: text.into() }])
            .expect("편집");
    }

    /// 문단 0의 처음 `n`글자를 `text`로 바꾼다(찾아 바꾸기와 같은 명령).
    fn replace(&self, id: &str, n: u32, text: &str) {
        let expect = self.m.text(id, pos(0, 0), pos(0, n)).unwrap();
        self.m
            .edit(id, vec![EditCmd::ReplaceRange { start: pos(0, 0), end: pos(0, n), text: text.into(), expect }])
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

    fn history_dir(&self, id: &ArchiveId) -> PathBuf {
        self.data.path().join("history").join(id)
    }

    /// 받은 문서를 열고 `words`마다 문단 0 앞에 넣고 저장한다(모습 1..). 문서 번호를 준다.
    fn saved(&self, words: &[&str]) -> (String, PathBuf) {
        let path = self.copy("a.hwp");
        let id = self.open(&path);
        for w in words {
            self.insert(&id, 0, 0, w);
            assert_eq!(self.quiet_save(&id), SaveState::Saved);
        }
        (id, path)
    }

    /// 저장소에 직접 모습 하나를 덧붙인다(시험 고리: 해시는 맞지만 rhwp가 못 여는 바이트 등).
    fn append_raw(&self, aid: &ArchiveId, bytes: &[u8]) -> u32 {
        let _g = doc_guard(aid);
        match self.store().append(aid, bytes, &sha(bytes), 5_000_000, &[HistorySource::Typed]) {
            Ok(Appended::Added { n }) => n,
            other => panic!("덧붙이기: {other:?}"),
        }
    }
}

// ---------- 목록 ----------

#[test]
fn list_is_newest_first_with_original_last() {
    let t = env();
    let (id, path) = t.saved(&["하나", "둘", "셋"]);
    let aid = id_of(original());
    let list = t.m.history_list(&id).unwrap();
    assert_eq!(list.doc_id, id);
    let versions: Vec<u32> = list.entries.iter().map(|e| e.version).collect();
    assert_eq!(versions, vec![3, 2, 1, 0]);
    let last = list.entries.last().unwrap();
    assert!(last.original && last.sources.is_empty(), "{last:?}");
    assert_eq!(last.size, original().len() as u64);
    assert!(list.entries[..3].iter().all(|e| !e.original));
    assert!(list.entries[0].current, "맨 위가 지금 파일");
    assert!(list.entries[1..].iter().all(|e| !e.current), "current는 하나만");
    assert!(list.entries.iter().all(|e| e.readable));

    // sources·size·at_ms가 줄과 같다.
    let lines: BTreeMap<u32, VersionLine> = t.versions(&aid).into_iter().map(|l| (l.n, l)).collect();
    for e in &list.entries[..3] {
        let l = &lines[&e.version];
        let LineKind::Version { at_ms, .. } = &l.kind else { unreachable!() };
        assert_eq!(e.at_ms, *at_ms);
        assert_eq!(e.size, l.size);
        assert_eq!(e.sources, sources(l));
    }
    assert_eq!(list.entries[0].size, std::fs::metadata(&path).unwrap().len());
    // 0번의 시각은 original 파일의 수정 시각(ms).
    let mtime = std::fs::metadata(t.history_dir(&aid).join("original")).unwrap().modified().unwrap();
    let ms = mtime.duration_since(std::time::UNIX_EPOCH).unwrap().as_millis() as u64;
    assert_eq!(last.at_ms, ms);
}

#[test]
fn list_is_empty_before_first_save_and_for_new_doc() {
    let t = env();
    let path = t.copy("a.hwp");
    let id = t.open(&path);
    assert!(t.m.history_list(&id).unwrap().entries.is_empty(), "처음 저장 전");

    let s = t.m.new_doc(DocFormat::Hwp).unwrap();
    ready(&t.m, &s.doc_id);
    t.insert(&s.doc_id, 0, 0, "새 글");
    assert_eq!(t.quiet_save(&s.doc_id), SaveState::Saved);
    let list = t.m.history_list(&s.doc_id).unwrap();
    assert_eq!(list.doc_id, s.doc_id);
    assert!(list.entries.is_empty(), "새 문서는 빈 목록");
    assert_eq!(err(t.m.history_page_svg(&s.doc_id, 0, 0)), ErrorCode::BadArgs);

    assert_eq!(err(t.m.history_list("d999")), ErrorCode::UnknownDoc);
}

#[test]
fn list_while_opening_is_not_ready() {
    let t = env();
    let path = t.copy("a.hwp");
    *t.hold.prefix.lock().unwrap() = Some("a.hwp".into());
    t.hold.set(true);
    let s = t.m.open_path(&path);
    assert_eq!(err(t.m.history_list(&s.doc_id)), ErrorCode::NotReady);
    assert_eq!(err(t.m.history_page_svg(&s.doc_id, 0, 0)), ErrorCode::NotReady);
    t.hold.set(false);
    ready(&t.m, &s.doc_id);
    assert!(t.m.history_list(&s.doc_id).unwrap().entries.is_empty());
}

#[test]
fn history_list_marks_unreadable() {
    let t = env();
    let (id, _) = t.saved(&["하나", "둘", "셋"]);
    let aid = id_of(original());
    // 묶음마다 그것을 쓰는 모습. 한 모습만 쓰는 묶음 하나를 지운다.
    let mut users: BTreeMap<u32, Vec<u32>> = BTreeMap::new();
    for l in t.versions(&aid) {
        let LineKind::Version { segs, .. } = &l.kind else { unreachable!() };
        for s in segs.iter().filter(|s| s.pack != 0) {
            let u = users.entry(s.pack).or_default();
            if !u.contains(&l.n) {
                u.push(l.n);
            }
        }
    }
    let (pack, victim) = users
        .iter()
        .find(|(_, u)| u.len() == 1)
        .map(|(p, u)| (*p, u[0]))
        .expect("한 모습만 쓰는 묶음이 있어야 한다");
    std::fs::remove_file(t.history_dir(&aid).join("packs").join(format!("{pack}.pack"))).unwrap();

    let list = t.m.history_list(&id).unwrap();
    assert_eq!(list.entries.len(), 4);
    for e in &list.entries {
        assert_eq!(e.readable, e.version != victim, "{e:?}");
    }
    assert_eq!(err(t.m.history_page_svg(&id, victim, 0)), ErrorCode::HistoryUnreadable);
    // 다른 모습은 그대로 그린다.
    let other = list.entries.iter().find(|e| e.version != victim && e.version != 0).unwrap().version;
    assert!(t.m.history_page_svg(&id, other, 0).is_ok());
}

#[test]
fn list_of_250_lines_is_fast() {
    let t = env();
    let (id, _) = t.saved(&["하나"]);
    let aid = id_of(original());
    for i in 0..250u32 {
        let mut b = original().to_vec();
        b.extend_from_slice(format!("꼬리{i}").as_bytes());
        t.append_raw(&aid, &b);
    }
    let started = Instant::now();
    let list = t.m.history_list(&id).unwrap();
    let took = started.elapsed();
    assert_eq!(list.entries.len(), 252, "모습 251 + 받은 원본");
    let limit = if cfg!(debug_assertions) { Duration::from_secs(1) } else { Duration::from_millis(200) };
    assert!(took < limit, "목록 {took:?}");
    let versions: Vec<u32> = list.entries.iter().map(|e| e.version).collect();
    let mut sorted = versions.clone();
    sorted.sort_unstable_by(|a, b| b.cmp(a));
    assert_eq!(versions, sorted, "새것부터");
    // 지금 파일은 모습 1이다(덧붙인 줄은 파일과 다르다).
    let current: Vec<u32> = list.entries.iter().filter(|e| e.current).map(|e| e.version).collect();
    assert_eq!(current, vec![1]);
}

// ---------- 쪽 그림 ----------

#[test]
fn page_svg_of_past_version() {
    let t = env();
    let path = t.copy("a.hwp");
    let id = t.open(&path);
    t.insert(&id, 0, 0, "하나");
    assert_eq!(t.quiet_save(&id), SaveState::Saved);
    t.replace(&id, 2, "둘");
    assert_eq!(t.quiet_save(&id), SaveState::Saved);
    let now_svg = t.m.render_svg(&id, 0).unwrap().to_string();
    let pages = t.m.pages(&id).unwrap().len() as u32;
    assert!(!svg_text(&now_svg).contains("하나"), "지금은 바꾼 뒤");

    let past = t.m.history_page_svg(&id, 1, 0).unwrap();
    assert_eq!((past.doc_id.as_str(), past.version, past.page), (id.as_str(), 1, 0));
    assert!(svg_text(&past.svg).contains("하나"), "모습 1의 첫 쪽에 '하나'");
    assert_eq!(past.page_count, pages, "그 모습의 쪽 수");
    let p2 = t.m.history_page_svg(&id, 2, 0).unwrap();
    assert!(svg_text(&p2.svg).contains('둘'));
    let p0 = t.m.history_page_svg(&id, 0, 0).unwrap();
    assert!(!svg_text(&p0.svg).contains("하나") && !svg_text(&p0.svg).contains('둘'), "받은 원본");
    // 마지막 쪽도 그린다.
    assert!(t.m.history_page_svg(&id, 1, pages - 1).is_ok());

    assert_eq!(t.m.render_svg(&id, 0).unwrap().to_string(), now_svg, "문서의 지금 쪽 그림은 그대로");
    // 열기 고리는 `history:v{n}` 이름으로 불렸다.
    let seen = t.hold.seen.lock().unwrap().clone();
    assert!(seen.iter().any(|n| n == "history:v1"), "{seen:?}");
    assert!(seen.iter().any(|n| n == "history:v0"), "{seen:?}");
}

#[test]
fn page_out_of_range() {
    let t = env();
    let (id, _) = t.saved(&["하나"]);
    assert_eq!(err(t.m.history_page_svg(&id, 1, 99)), ErrorCode::PageOutOfRange);
    // 캐시된 엔진에서도 같다.
    assert_eq!(err(t.m.history_page_svg(&id, 1, 99)), ErrorCode::PageOutOfRange);
    assert!(t.m.history_page_svg(&id, 1, 0).is_ok());
}

#[test]
fn unknown_version_is_bad_args() {
    let t = env();
    let (id, _) = t.saved(&["하나"]);
    assert_eq!(err(t.m.history_page_svg(&id, 99, 0)), ErrorCode::BadArgs);
    assert_eq!(err(t.m.history_page_svg("d999", 1, 0)), ErrorCode::UnknownDoc);
    assert_eq!(t.m.preview_opens_for_test(), 0, "없는 모습은 열지 않는다");
}

#[test]
fn preview_keeps_one_engine() {
    let t = env();
    let (id, _) = t.saved(&["하나", "둘"]);
    t.m.history_page_svg(&id, 1, 0).unwrap();
    t.m.history_page_svg(&id, 2, 0).unwrap();
    t.m.history_page_svg(&id, 1, 0).unwrap();
    assert_eq!(t.m.preview_opens_for_test(), 3);
    t.m.history_page_svg(&id, 1, 0).unwrap();
    t.m.history_page_svg(&id, 1, 1).unwrap();
    assert_eq!(t.m.preview_opens_for_test(), 3, "같은 모습은 다시 열지 않는다");
    assert_eq!(t.m.preview_engine_doc_for_test(), Some(id.clone()));
}

#[test]
fn preview_panic_is_isolated() {
    let t = env();
    let (id, _) = t.saved(&["하나", "둘"]);
    t.m.preview_panic_next_for_test();
    assert_eq!(err(t.m.history_page_svg(&id, 1, 0)), ErrorCode::HistoryUnreadable);
    // 같은 모습은 다시 열지 않는다(못 엶으로 기억).
    let opens = t.m.preview_opens_for_test();
    assert_eq!(err(t.m.history_page_svg(&id, 1, 0)), ErrorCode::HistoryUnreadable);
    assert_eq!(t.m.preview_opens_for_test(), opens);
    // 다음 요청(다른 모습)은 성공하고, 문서 편집은 그대로 된다.
    assert!(t.m.history_page_svg(&id, 2, 0).is_ok());
    t.insert(&id, 0, 0, "셋");
    assert_eq!(t.quiet_save(&id), SaveState::Saved);
    assert_eq!(t.m.history_list(&id).unwrap().entries.len(), 4);
}

#[test]
fn corrupt_past_bytes_are_unreadable() {
    let t = env();
    let (id, _) = t.saved(&["하나"]);
    let aid = id_of(original());
    // 해시는 맞지만 rhwp가 못 여는 바이트: 잘린 hwp.
    let cut = original()[..original().len() / 3].to_vec();
    let n = t.append_raw(&aid, &cut);
    assert_eq!(err(t.m.history_page_svg(&id, n, 0)), ErrorCode::HistoryUnreadable);
    let opens = t.m.preview_opens_for_test();
    assert_eq!(err(t.m.history_page_svg(&id, n, 0)), ErrorCode::HistoryUnreadable);
    assert_eq!(t.m.preview_opens_for_test(), opens, "못 연 모습을 되풀이해 열지 않는다");
    // 목록에는 읽을 수 있음으로 나온다(해시 확인은 읽을 때, 열기 실패는 목록이 모른다).
    assert!(t.m.history_list(&id).unwrap().entries.iter().any(|e| e.version == n));
    assert!(t.m.history_page_svg(&id, 1, 0).is_ok());
}

#[test]
fn close_drops_preview() {
    let t = env();
    let (id, _) = t.saved(&["하나"]);
    t.m.history_page_svg(&id, 1, 0).unwrap();
    assert_eq!(t.m.preview_engine_doc_for_test(), Some(id.clone()));
    t.m.close(&id).unwrap();
    assert_eq!(t.m.preview_engine_doc_for_test(), None);
}

#[test]
fn history_close_drops_only_that_doc() {
    let t = env();
    let (a, _) = t.saved(&["하나"]);
    let pb = t.dir.path().join("b.hwp");
    std::fs::write(&pb, original()).unwrap();
    let b = t.open(&pb);
    t.m.history_page_svg(&a, 1, 0).unwrap();
    t.m.history_close(&b);
    t.m.history_close("d999");
    assert_eq!(t.m.preview_engine_doc_for_test(), Some(a.clone()));
    t.m.history_close(&a);
    assert_eq!(t.m.preview_engine_doc_for_test(), None);
    // 내린 뒤 다시 그리면 다시 연다.
    let opens = t.m.preview_opens_for_test();
    t.m.history_page_svg(&a, 1, 0).unwrap();
    assert_eq!(t.m.preview_opens_for_test(), opens + 1);
}

#[test]
fn slow_open_answers_not_ready() {
    let t = env();
    let (id, _) = t.saved(&["하나"]);
    t.m.set_preview_wait_for_test(Duration::from_millis(200));
    t.hold.set(true);
    assert_eq!(err(t.m.history_page_svg(&id, 1, 0)), ErrorCode::NotReady);
    // 붙잡힌 동안 문서는 그대로 쓴다.
    assert!(t.m.render_svg(&id, 0).is_ok());
    t.hold.set(false);
    t.m.set_preview_wait_for_test(LONG);
    let svg = t.m.history_page_svg(&id, 1, 0).unwrap();
    assert!(svg_text(&svg.svg).contains("하나"));
    assert_eq!(t.m.preview_opens_for_test(), 1, "스레드는 하던 열기를 끝내고 캐시에 둔다");
}

#[test]
fn preview_does_not_touch_doc_session() {
    let t = env();
    let (id, _) = t.saved(&["하나", "둘"]);
    t.insert(&id, 0, 0, "고침");
    let before = doc_state(&t.m, &id);
    assert_eq!(before.1, SaveState::Pending);
    let exports = t.m.exports_requested_for_test();
    let list = t.m.history_list(&id).unwrap();
    for e in &list.entries {
        t.m.history_page_svg(&id, e.version, 0).unwrap();
    }
    t.m.history_close(&id);
    assert_eq!(doc_state(&t.m, &id), before, "수정 번호·저장 상태 그대로");
    assert_eq!(t.m.exports_requested_for_test(), exports, "내보내기 일정 그대로");
    assert_eq!(t.m.history_list(&id).unwrap(), list, "목록 그대로");
}

// ---------- 명령 ----------

#[test]
fn commands_round_trip() {
    let t = env();
    let (id, _) = t.saved(&["하나"]);
    let core = Core { docs: DocManager::with_config(Arc::new(config(t.data.path(), &t.clock))), fixture_root: None };
    let s = core.docs.open_path(&t.dir.path().join("a.hwp"));
    ready(&core.docs, &s.doc_id);
    drop(id);
    let doc = s.doc_id;

    let v = dispatch(&core, "history_list", json!({ "docId": doc })).unwrap();
    let list: HistoryList = serde_json::from_value(v.clone()).unwrap();
    assert_eq!(list.doc_id, doc);
    assert_eq!(list.entries.iter().map(|e| e.version).collect::<Vec<_>>(), vec![1, 0]);
    let first = v["entries"][0].as_object().unwrap();
    let mut keys: Vec<&str> = first.keys().map(String::as_str).collect();
    keys.sort_unstable();
    assert_eq!(keys, vec!["atMs", "current", "original", "readable", "size", "sources", "version"]);
    assert_eq!(v["entries"][0]["sources"], json!(["typed"]));

    let v = dispatch(&core, "history_page_svg", json!({ "docId": doc, "version": 1, "page": 0 })).unwrap();
    let svg: HistorySvg = serde_json::from_value(v.clone()).unwrap();
    assert_eq!((svg.version, svg.page), (1, 0));
    assert!(svg.page_count >= 1 && svg.svg.contains("<svg"));
    assert!(v.get("pageCount").is_some());

    assert_eq!(dispatch(&core, "history_close", json!({ "docId": doc })).unwrap(), Value::Null);
    assert_eq!(dispatch(&core, "history_close", json!({ "docId": "d999" })).unwrap(), Value::Null);

    for (name, args) in [
        ("history_list", json!({})),
        ("history_page_svg", json!({ "docId": doc, "version": 1 })),
        ("history_page_svg", json!({ "docId": doc, "version": -1, "page": 0 })),
        ("history_close", json!({ "doc": doc })),
    ] {
        assert_eq!(dispatch(&core, name, args).unwrap_err().code, ErrorCode::BadArgs, "{name}");
    }
    let e = dispatch(&core, "history_page_svg", json!({ "docId": doc, "version": 7, "page": 0 })).unwrap_err();
    assert_eq!(e.code, ErrorCode::BadArgs);
    let e = dispatch(&core, "history_page_svg", json!({ "docId": doc, "version": 1, "page": 99 })).unwrap_err();
    assert_eq!(e.code, ErrorCode::PageOutOfRange);
    let e = dispatch(&core, "history_list", json!({ "docId": "d999" })).unwrap_err();
    assert_eq!(e.code, ErrorCode::UnknownDoc);
}
