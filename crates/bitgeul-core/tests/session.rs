//! DocManager: 문서별 작업 스레드, 열기 제한, 취소, 패닉 격리, 같은 파일 가리기.
//! `cargo test -p bitgeul-core --all-features --test session`
//!
//! 순서는 `sleep`이 아니라 채널(시험용 걸쇠)과 `wait_settled`(조건 변수)로 만든다.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex, OnceLock, RwLock, RwLockReadGuard, RwLockWriteGuard};
use std::thread;
use std::time::{Duration, Instant};

// 캐시 한도는 리눅스에서만 도는 시험(RSS·캐시 통계)만 쓴다. 맥 린트에서 "안 쓰는 import"가 되지 않게 같이 가린다.
#[cfg(target_os = "linux")]
use bitgeul_core::engine::cache::{MAX_SVG_BYTES, MAX_SVG_PAGES};
#[cfg(target_os = "linux")]
use bitgeul_core::engine::RhwpCacheBudget;
use bitgeul_core::protocol::{CmdError, DocFormat, DocStatus, DocSummary, ErrorCode, OpenStage};
use bitgeul_core::session::{DocManager, OPEN_SLOTS};
use bitgeul_core::testkit::{encrypted_hwpx_fixture, hwp_fixture, hwpx_fixture};

const SETTLE: Duration = Duration::from_secs(20);

// ---------- 공용 도구 ----------

/// RSS를 재는 시험은 혼자 돌아야 한다. 나머지는 읽기 잠금을 같이 잡는다.
static EXCLUSIVE: RwLock<()> = RwLock::new(());

fn shared() -> RwLockReadGuard<'static, ()> {
    EXCLUSIVE.read().unwrap_or_else(|e| e.into_inner())
}

#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
fn exclusive() -> RwLockWriteGuard<'static, ()> {
    EXCLUSIVE.write().unwrap_or_else(|e| e.into_inner())
}

/// 시험 파일 폴더(프로세스마다 하나). testkit으로 한 번만 만든다.
fn fixture_dir() -> &'static Path {
    static DIR: OnceLock<PathBuf> = OnceLock::new();
    DIR.get_or_init(|| {
        let dir = std::env::temp_dir().join(format!("bitgeul-session-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("four.hwpx"), hwpx_fixture(4)).unwrap();
        std::fs::write(dir.join("four.hwp"), hwp_fixture(4)).unwrap();
        std::fs::write(dir.join("one.hwpx"), hwpx_fixture(1)).unwrap();
        std::fs::write(dir.join("encrypted.hwpx"), encrypted_hwpx_fixture()).unwrap();
        dir
    })
}

fn fixture(name: &str) -> PathBuf {
    fixture_dir().join(name)
}

fn long_doc() -> &'static [u8] {
    static BYTES: OnceLock<Vec<u8>> = OnceLock::new();
    BYTES.get_or_init(|| hwpx_fixture(120))
}

fn settle(m: &DocManager, id: &str) -> DocSummary {
    let s = m.wait_settled(id, SETTLE).expect("문서가 있어야 한다");
    assert!(
        !matches!(s.status, DocStatus::Opening { .. }),
        "{SETTLE:?} 안에 열기가 끝나야 한다: {s:?}"
    );
    s
}

fn assert_ready(s: &DocSummary, pages: u32) {
    match &s.status {
        DocStatus::Ready { page_count, .. } => assert_eq!(*page_count, pages, "{s:?}"),
        other => panic!("Ready여야 한다: {other:?}"),
    }
}

fn failed_code(s: &DocSummary) -> ErrorCode {
    match &s.status {
        DocStatus::Failed { error } => error.code,
        other => panic!("Failed여야 한다: {other:?}"),
    }
}

/// rhwp는 글자마다 `<text>`를 따로 낸다. 글 내용만 이어 붙인다(공백은 그려지지 않는다).
fn svg_text(svg: &str) -> String {
    svg.split("<text")
        .skip(1)
        .filter_map(|t| t.split_once('>').and_then(|(_, rest)| rest.split('<').next()))
        .collect()
}

/// 걸쇠 하나: 푸는 쪽과 기다리는 쪽(고리는 여러 스레드에서 불리므로 Arc<Mutex<_>>).
type Gate = (Sender<()>, Arc<Mutex<Receiver<()>>>);

/// 이름별 시험용 걸쇠. 열기 고리가 그 이름의 문서에서 멈추고, 시험이 풀어 줄 때까지 기다린다.
#[derive(Default)]
struct Latches {
    gates: Mutex<HashMap<String, Gate>>,
    entered: Mutex<Option<Sender<String>>>,
}

impl Latches {
    fn new() -> (Arc<Self>, Receiver<String>) {
        let (tx, rx) = channel();
        let l = Arc::new(Latches::default());
        *l.entered.lock().unwrap() = Some(tx);
        (l, rx)
    }

    /// 이 이름으로 여는 문서를 멈추게 한다.
    fn hold(&self, name: &str) {
        let (tx, rx) = channel();
        self.gates.lock().unwrap().insert(name.to_string(), (tx, Arc::new(Mutex::new(rx))));
    }

    fn release(&self, name: &str) {
        let gates = self.gates.lock().unwrap();
        gates[name].0.send(()).unwrap();
    }

    fn hook(self: &Arc<Self>) -> Arc<dyn Fn(&str) + Send + Sync> {
        let me = self.clone();
        Arc::new(move |name: &str| {
            if name.starts_with("boom") {
                panic!("시험용 열기 패닉");
            }
            let rx = me.gates.lock().unwrap().get(name).map(|(_, rx)| rx.clone());
            if let Some(rx) = rx {
                if let Some(tx) = me.entered.lock().unwrap().as_ref() {
                    let _ = tx.send(name.to_string());
                }
                let _ = rx.lock().unwrap().recv();
            }
        })
    }
}

fn recv_entered(rx: &Receiver<String>) -> String {
    rx.recv_timeout(SETTLE).expect("열기 고리에 들어와야 한다")
}

/// 조건이 참이 될 때까지 기다린다(시간으로 순서를 정하지 않는다. 마감은 걸림 방지용).
fn wait_for(what: &str, mut cond: impl FnMut() -> bool) {
    let deadline = Instant::now() + SETTLE;
    while !cond() {
        assert!(Instant::now() < deadline, "기다리다 시간이 다 됐다: {what}");
        thread::yield_now();
    }
}

// ---------- 계획서 시험 ----------

#[test]
fn open_path_becomes_ready() {
    let _g = shared();
    let m = DocManager::new();
    let first = m.open_path(&fixture("four.hwpx"));
    assert!(!first.existing);
    assert_eq!(first.name, "four.hwpx");
    assert!(matches!(first.status, DocStatus::Opening { .. }), "{first:?}");

    let s = settle(&m, &first.doc_id);
    assert_ready(&s, 4);
    assert_eq!(s.format, Some(DocFormat::Hwpx));
    let pages = m.pages(&first.doc_id).unwrap();
    assert_eq!(pages.len(), 4);
    assert_eq!(pages[3].index, 3);
    let svg = m.render_svg(&first.doc_id, 0).unwrap();
    assert!(svg.starts_with("<svg"), "{}", &svg[..svg.len().min(40)]);
    assert_eq!(m.status(&first.doc_id).unwrap(), s);
}

#[cfg(unix)]
#[test]
fn same_file_via_symlink_returns_existing() {
    let _g = shared();
    let dir = fixture_dir().join("links");
    std::fs::create_dir_all(&dir).unwrap();
    let link = dir.join(format!("link-{}.hwp", line!()));
    let _ = std::fs::remove_file(&link);
    std::os::unix::fs::symlink(fixture("four.hwp"), &link).unwrap();
    // 다른 표기: 링크, 그리고 `links/../four.hwp`.
    let dotted = dir.join("..").join("four.hwp");

    let m = DocManager::new();
    let a = m.open_path(&fixture("four.hwp"));
    let b = m.open_path(&link);
    let c = m.open_path(&dotted);
    assert!(!a.existing);
    assert!(b.existing && c.existing, "{b:?} {c:?}");
    assert_eq!(a.doc_id, b.doc_id);
    assert_eq!(a.doc_id, c.doc_id);
    assert_eq!(m.list().len(), 1);
    assert_ready(&settle(&m, &a.doc_id), 4);
    // 다 열린 뒤에도 같다.
    let d = m.open_path(&link);
    assert!(d.existing);
    assert_ready(&d, 4);
    assert_eq!(m.list().len(), 1);
}

/// 열 때 쓴 파일이 그 경로에서 아직 그대로인지 보는 시험이 쓰는 작은 폴더.
fn scratch_dir(tag: &str) -> PathBuf {
    let dir = fixture_dir().join(format!("same-{tag}"));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// 지워진 파일의 inode를 다른 경로의 새 파일이 다시 받아도(크기·수정 시각까지 같아도)
/// 옛 문서 탭이 돌아오면 안 된다. 같은 inode가 안 나오는 파일 시스템에서는 건너뛴다.
#[cfg(unix)]
#[test]
fn reused_inode_with_same_size_and_mtime_opens_new_doc() {
    use std::os::unix::fs::MetadataExt;
    let _g = shared();
    let dir = scratch_dir("inode");
    let a = dir.join("a.hwpx");
    let bytes = hwpx_fixture(1);
    std::fs::write(&a, &bytes).unwrap();
    let meta = std::fs::metadata(&a).unwrap();
    let (ino, mtime) = (meta.ino(), meta.modified().unwrap());

    let m = DocManager::new();
    let first = m.open_path(&a);
    assert!(!first.existing);
    assert_ready(&settle(&m, &first.doc_id), 1);

    std::fs::remove_file(&a).unwrap();
    let b = dir.join("b.hwpx");
    // 크기가 같고 내용이 다른 파일. 수정 시각도 맞춰 (장치, inode, 크기, 시각)이 똑같게 만든다.
    let mut other = vec![0u8; bytes.len()];
    other[..4].copy_from_slice(b"BTGL");
    std::fs::write(&b, &other).unwrap();
    std::fs::File::options().write(true).open(&b).unwrap().set_modified(mtime).unwrap();
    if std::fs::metadata(&b).unwrap().ino() != ino {
        eprintln!("건너뜀: 이 파일 시스템은 지운 파일의 inode를 바로 다시 주지 않는다");
        return;
    }
    let second = m.open_path(&b);
    assert!(!second.existing, "옛 문서가 돌아왔다: {second:?}");
    assert_ne!(second.doc_id, first.doc_id);
    assert_eq!(second.name, "b.hwpx");
    assert_eq!(m.list().len(), 2);
}

/// 같은 일을 시각을 맞추지 않은 자연스러운 모양으로: 열고, 지우고, 다른 파일을 두고, 연다.
#[cfg(unix)]
#[test]
fn deleted_then_new_file_opens_new_doc() {
    let _g = shared();
    let dir = scratch_dir("deleted");
    let a = dir.join("a.hwpx");
    std::fs::write(&a, hwpx_fixture(1)).unwrap();
    let m = DocManager::new();
    let first = m.open_path(&a);
    assert_ready(&settle(&m, &first.doc_id), 1);

    std::fs::remove_file(&a).unwrap();
    let b = dir.join("b.hwpx");
    std::fs::write(&b, hwpx_fixture(2)).unwrap();
    let second = m.open_path(&b);
    assert!(!second.existing, "{second:?}");
    assert_ne!(second.doc_id, first.doc_id);
    assert_ready(&settle(&m, &second.doc_id), 2);

    // 같은 경로에 다른 파일을 두고 열어도 새 문서다.
    std::fs::remove_file(&b).unwrap();
    std::fs::write(&b, hwpx_fixture(3)).unwrap();
    let third = m.open_path(&b);
    assert!(!third.existing, "{third:?}");
    assert_ready(&settle(&m, &third.doc_id), 3);
}

/// 연 뒤 같은 경로의 파일 내용이 바뀌면 다시 열 때 새 탭이다. 바뀌지 않았으면 기존 탭이다.
#[test]
fn modified_file_opens_new_doc_unchanged_returns_existing() {
    let _g = shared();
    let dir = scratch_dir("modified");
    let a = dir.join("a.hwpx");
    std::fs::write(&a, hwpx_fixture(1)).unwrap();
    let m = DocManager::new();
    let first = m.open_path(&a);
    assert_ready(&settle(&m, &first.doc_id), 1);
    let again = m.open_path(&a);
    assert!(again.existing);
    assert_eq!(again.doc_id, first.doc_id);

    std::fs::write(&a, hwpx_fixture(2)).unwrap();
    let second = m.open_path(&a);
    assert!(!second.existing, "{second:?}");
    assert_ne!(second.doc_id, first.doc_id);
    assert_ready(&settle(&m, &second.doc_id), 2);
    assert_eq!(m.list().len(), 2);
}

#[test]
fn missing_file_fails_not_found() {
    let _g = shared();
    let m = DocManager::new();
    let s = m.open_path(&fixture_dir().join("없는 파일.hwp"));
    assert_eq!(failed_code(&s), ErrorCode::NotFound);
    assert_eq!(s.name, "없는 파일.hwp");
    // 탭은 화면이 닫을 때까지 남는다.
    assert_eq!(m.list().len(), 1);
    assert_eq!(m.pages(&s.doc_id), Err(ErrorCode::NotFound));
    m.close(&s.doc_id).unwrap();
    assert!(m.list().is_empty());
}

/// 폴더는 읽기 권한 문제가 아니다. "읽기 권한을 확인해 주세요"로 이끌지 않고 열 수 없는 형식으로 답한다.
#[test]
fn opening_a_directory_fails_unsupported_format() {
    let _g = shared();
    let m = DocManager::new();
    let s = m.open_path(fixture_dir());
    assert_eq!(failed_code(&s), ErrorCode::UnsupportedFormat, "{s:?}");
    assert!(!s.existing);
}

#[test]
fn encrypted_fails_with_code() {
    let _g = shared();
    let m = DocManager::new();
    let s = m.open_path(&fixture("encrypted.hwpx"));
    let s = settle(&m, &s.doc_id);
    assert_eq!(failed_code(&s), ErrorCode::Encrypted);
    let DocStatus::Failed { error } = &s.status else { unreachable!() };
    assert_eq!(error, &CmdError::new(ErrorCode::Encrypted));
    assert_eq!(
        error.message,
        "암호가 걸린 문서입니다. 암호를 넣어 여는 기능은 다음 판에 들어갑니다."
    );
    assert_eq!(s.format, None);
}

#[test]
fn cancel_while_opening_frees_slot() {
    let _g = shared();
    let (latches, entered) = Latches::new();
    let m = DocManager::with_open_hook(latches.hook());
    // 열기 자리(OPEN_SLOTS)를 느린 문서로 모두 채운다.
    let slow: Vec<String> = (0..OPEN_SLOTS).map(|i| format!("slow-{i}.hwpx")).collect();
    let mut ids = Vec::new();
    for name in &slow {
        latches.hold(name);
        ids.push(m.open_bytes(name, hwpx_fixture(1)).doc_id);
    }
    for _ in &slow {
        recv_entered(&entered);
    }
    for id in &ids {
        let s = m.status(id).unwrap();
        assert!(
            matches!(s.status, DocStatus::Opening { stage: OpenStage::Layout, .. }),
            "{s:?}"
        );
        // 여는 중에는 쪽 정보도 그림도 없다.
        assert_eq!(m.pages(id), Err(ErrorCode::NotReady));
        assert_eq!(m.render_svg(id, 0), Err(ErrorCode::NotReady));
    }

    // 여는 중에 닫으면 목록에서 바로 사라진다(작업 스레드는 아직 고리 안에 있다).
    for id in &ids {
        m.close(id).unwrap();
        assert_eq!(m.status(id), Err(ErrorCode::UnknownDoc));
        assert_eq!(m.close(id), Err(ErrorCode::UnknownDoc));
    }
    assert!(m.list().is_empty());

    // 고리를 풀면 취소된 스레드가 자리를 돌려준다. 그래야 다음 두 문서가 열린다.
    for name in &slow {
        latches.release(name);
    }
    let a = m.open_bytes("a.hwpx", hwpx_fixture(2));
    let b = m.open_bytes("b.hwp", hwp_fixture(3));
    assert_ready(&settle(&m, &a.doc_id), 2);
    assert_ready(&settle(&m, &b.doc_id), 3);
    let ids_now: Vec<String> = m.list().into_iter().map(|s| s.doc_id).collect();
    assert_eq!(ids_now, vec![a.doc_id.clone(), b.doc_id.clone()]);

    // 취소된 스레드는 끝났다(join).
    m.close(&a.doc_id).unwrap();
    m.close(&b.doc_id).unwrap();
    m.join_closed_for_test();
    assert_eq!(m.worker_count(), 0);
}

#[test]
fn panic_in_job_marks_only_that_doc_failed() {
    let _g = shared();
    let m = DocManager::new();
    let a = m.open_bytes("a.hwpx", hwpx_fixture(2));
    let b = m.open_bytes("b.hwpx", hwpx_fixture(2));
    assert_ready(&settle(&m, &a.doc_id), 2);
    assert_ready(&settle(&m, &b.doc_id), 2);

    assert_eq!(m.panic_for_test(&a.doc_id), Err(ErrorCode::EnginePanic));
    let s = m.status(&a.doc_id).unwrap();
    assert_eq!(failed_code(&s), ErrorCode::EnginePanic);
    assert_eq!(m.render_svg(&a.doc_id, 0), Err(ErrorCode::EnginePanic));
    assert_eq!(m.pages(&a.doc_id), Err(ErrorCode::EnginePanic));

    let svg = m.render_svg(&b.doc_id, 1).unwrap();
    assert!(svg_text(&svg).contains("빛글시험2-1"));
    assert_eq!(m.list().len(), 2);

    // 패닉한 문서의 스레드는 끝났다. 닫으면 거둬진다.
    m.close(&a.doc_id).unwrap();
    m.close(&b.doc_id).unwrap();
    m.join_closed_for_test();
    assert_eq!(m.worker_count(), 0);
}

#[test]
fn render_after_close_is_unknown() {
    let _g = shared();
    let m = DocManager::new();
    let a = m.open_bytes("a.hwpx", hwpx_fixture(1));
    assert_ready(&settle(&m, &a.doc_id), 1);
    m.render_svg(&a.doc_id, 0).unwrap();
    m.close(&a.doc_id).unwrap();
    assert_eq!(m.render_svg(&a.doc_id, 0), Err(ErrorCode::UnknownDoc));
    assert_eq!(m.pages(&a.doc_id), Err(ErrorCode::UnknownDoc));
    assert_eq!(m.status(&a.doc_id), Err(ErrorCode::UnknownDoc));
    assert_eq!(m.render_svg("d999", 0), Err(ErrorCode::UnknownDoc));
}

#[test]
fn many_pages_render_in_order() {
    let _g = shared();
    let m = DocManager::new();
    let a = m.open_bytes("long-120.hwpx", long_doc().to_vec());
    assert_ready(&settle(&m, &a.doc_id), 120);
    for p in 0..120u32 {
        let svg = m.render_svg(&a.doc_id, p).unwrap_or_else(|e| panic!("{p}쪽: {e:?}"));
        assert!(svg.starts_with("<svg"));
    }
    // 앞쪽으로 돌아와도 맞는 쪽이 나온다(캐시 비우기 뒤).
    let text = svg_text(&m.render_svg(&a.doc_id, 2).unwrap());
    assert!(text.contains("빛글시험3-1"), "{}", &text[..text.len().min(60)]);
    assert_eq!(m.render_svg(&a.doc_id, 120), Err(ErrorCode::PageOutOfRange));
}

#[cfg(target_os = "linux")]
#[test]
fn cache_trim_keeps_rss_bounded() {
    let _g = exclusive();
    fn rss_kib() -> i64 {
        let s = std::fs::read_to_string("/proc/self/status").unwrap();
        let line = s.lines().find(|l| l.starts_with("VmRSS:")).unwrap();
        line.split_whitespace().nth(1).unwrap().parse().unwrap()
    }
    let m = DocManager::new();
    let a = m.open_bytes("long-120.hwpx", long_doc().to_vec());
    assert_ready(&settle(&m, &a.doc_id), 120);
    let before = rss_kib();
    for p in 0..120 {
        m.render_svg(&a.doc_id, p).unwrap();
    }
    let after_first = rss_kib();
    // 다듬기가 실제로 일어났음을 엔진 안 상태로 증명한다. RSS만으로는 다듬기를 아예 안 해도
    // 첫 바퀴에 다 쌓인 뒤 둘째 바퀴가 늘지 않아 통과한다.
    let stats = m.cache_stats_for_test(&a.doc_id).unwrap();
    eprintln!("캐시 상태: {stats:?}");
    assert!(stats.trims >= 1, "120쪽을 그리는 동안 캐시 다듬기가 한 번도 없었다: {stats:?}");
    assert!(
        stats.rendered_since_trim <= RhwpCacheBudget::MAX_RENDERED_PAGES,
        "마지막 다듬기 뒤 rhwp 캐시에 쌓인 쪽이 한도를 넘었다: {stats:?}"
    );
    assert!(stats.svg_pages <= MAX_SVG_PAGES, "SVG 캐시 쪽 수가 한도를 넘었다: {stats:?}");
    assert!(stats.svg_bytes <= MAX_SVG_BYTES, "SVG 캐시 바이트가 한도를 넘었다: {stats:?}");
    for p in 0..120 {
        m.render_svg(&a.doc_id, p).unwrap();
    }
    let after_second = rss_kib();
    let second_growth = after_second - after_first;
    eprintln!(
        "RSS KiB: 시작 {before}, 첫 바퀴 뒤 {after_first} (+{}), 둘째 바퀴 뒤 {after_second} ({second_growth:+})",
        after_first - before
    );
    assert!(second_growth < 32 * 1024, "둘째 바퀴 증가가 32MB를 넘었다: {second_growth} KiB");
}

// ---------- 동시성·생명주기 ----------

#[test]
fn gate_limits_concurrent_opens() {
    let _g = shared();
    let (latches, entered) = Latches::new();
    let m = DocManager::with_open_hook(latches.hook());
    let held: Vec<String> = (0..OPEN_SLOTS).map(|i| format!("held-{i}.hwpx")).collect();
    let mut ids = Vec::new();
    for name in &held {
        latches.hold(name);
        ids.push(m.open_bytes(name, hwpx_fixture(1)).doc_id);
    }
    for _ in &held {
        recv_entered(&entered);
    }
    // 자리가 없으니 다음 문서는 줄을 선다.
    let waiting = m.open_bytes("waiting.hwpx", hwpx_fixture(1));
    let s = m.status(&waiting.doc_id).unwrap();
    assert!(matches!(s.status, DocStatus::Opening { stage: OpenStage::Queued, .. }), "{s:?}");
    // 줄 선 동안 다른 명령은 막히지 않는다.
    assert_eq!(m.list().len(), OPEN_SLOTS + 1);

    latches.release(&held[0]);
    assert_ready(&settle(&m, &waiting.doc_id), 1);
    assert_ready(&settle(&m, &ids[0]), 1);
    latches.release(&held[1]);
    assert_ready(&settle(&m, &ids[1]), 1);
    let order: Vec<String> = m.list().into_iter().map(|s| s.doc_id).collect();
    assert_eq!(order, vec![ids[0].clone(), ids[1].clone(), waiting.doc_id.clone()]);
}

#[test]
fn panic_while_opening_marks_failed() {
    let _g = shared();
    let (latches, _entered) = Latches::new();
    let m = DocManager::with_open_hook(latches.hook());
    let bad = m.open_bytes("boom.hwpx", hwpx_fixture(1));
    let good = m.open_bytes("good.hwpx", hwpx_fixture(1));
    assert_eq!(failed_code(&settle(&m, &bad.doc_id)), ErrorCode::EnginePanic);
    assert_ready(&settle(&m, &good.doc_id), 1);
    // 패닉한 열기도 자리를 돌려준다.
    let more: Vec<String> =
        (0..OPEN_SLOTS + 1).map(|i| m.open_bytes(&format!("m{i}.hwpx"), hwpx_fixture(1)).doc_id).collect();
    for id in &more {
        assert_ready(&settle(&m, id), 1);
    }
}

#[test]
fn open_errors_keep_tab_with_code() {
    let _g = shared();
    let m = DocManager::new();
    let cases: [(&str, Vec<u8>, ErrorCode); 4] = [
        ("empty.hwp", Vec::new(), ErrorCode::EmptyFile),
        ("garbage.hwp", b"hello".to_vec(), ErrorCode::UnsupportedFormat),
        ("drm.hwp", [b"SCDSA002".as_slice(), &[0u8; 24]].concat(), ErrorCode::DrmProtected),
        ("truncated.hwp", { let b = hwp_fixture(4); b[..b.len() / 2].to_vec() }, ErrorCode::Corrupt),
    ];
    let mut ids = Vec::new();
    for (name, bytes, _) in &cases {
        ids.push(m.open_bytes(name, bytes.clone()).doc_id);
    }
    for (id, (name, _, want)) in ids.iter().zip(&cases) {
        let s = settle(&m, id);
        assert_eq!(failed_code(&s), *want, "{name}");
        let DocStatus::Failed { error } = &s.status else { unreachable!() };
        assert_eq!(error, &CmdError::new(*want), "화면에는 규약 표 문구만 간다");
        assert_eq!(m.render_svg(id, 0), Err(*want));
    }
    assert_eq!(m.list().len(), 4);
}

#[test]
fn ids_are_sequential_and_list_keeps_open_order() {
    let _g = shared();
    let m = DocManager::new();
    let a = m.open_bytes("가.hwpx", hwpx_fixture(1));
    let b = m.open_path(&fixture_dir().join("없음.hwpx"));
    let c = m.open_bytes("다.hwpx", hwpx_fixture(1));
    assert_eq!((a.doc_id.as_str(), b.doc_id.as_str(), c.doc_id.as_str()), ("d1", "d2", "d3"));
    m.close("d2").unwrap();
    let d = m.open_bytes("라.hwpx", hwpx_fixture(1));
    assert_eq!(d.doc_id, "d4", "닫은 번호를 다시 쓰지 않는다");
    let names: Vec<String> = m.list().into_iter().map(|s| s.name).collect();
    assert_eq!(names, vec!["가.hwpx", "다.hwpx", "라.hwpx"]);
}

#[test]
fn burst_of_requests_on_one_doc_all_answered() {
    let _g = shared();
    let m = Arc::new(DocManager::new());
    let a = m.open_bytes("burst.hwpx", hwpx_fixture(8));
    assert_ready(&settle(&m, &a.doc_id), 8);
    // 작업 스레드를 붙잡아 둔 채로 요청을 몰아넣는다.
    let latch = m.block_worker_for_test(&a.doc_id).unwrap();
    let handles: Vec<_> = (0..8u32)
        .rev()
        .map(|p| {
            let m = m.clone();
            let id = a.doc_id.clone();
            thread::spawn(move || (p, m.render_svg(&id, p)))
        })
        .collect();
    wait_for("요청 8개가 줄에 선다", || m.queued_jobs_for_test(&a.doc_id) == 8);
    // 줄이 길어도 다른 명령은 작업 스레드를 기다리지 않는다.
    assert_eq!(m.pages(&a.doc_id).unwrap().len(), 8);
    assert_ready(&m.status(&a.doc_id).unwrap(), 8);
    latch.release();
    for h in handles {
        let (p, r) = h.join().unwrap();
        let svg = r.unwrap_or_else(|e| panic!("{p}쪽: {e:?}"));
        assert!(svg_text(&svg).contains(&format!("빛글시험{}-1", p + 1)), "{p}쪽 글이 맞아야 한다");
    }
    assert_eq!(m.queued_jobs_for_test(&a.doc_id), 0);
}

#[test]
fn close_while_renders_queued_answers_unknown_and_joins() {
    let _g = shared();
    let m = Arc::new(DocManager::new());
    let a = m.open_bytes("closing.hwpx", hwpx_fixture(4));
    let other = m.open_bytes("other.hwpx", hwpx_fixture(2));
    assert_ready(&settle(&m, &a.doc_id), 4);
    assert_ready(&settle(&m, &other.doc_id), 2);
    let latch = m.block_worker_for_test(&a.doc_id).unwrap();
    let handles: Vec<_> = (0..4u32)
        .map(|p| {
            let m = m.clone();
            let id = a.doc_id.clone();
            thread::spawn(move || m.render_svg(&id, p))
        })
        .collect();
    wait_for("요청 4개가 줄에 선다", || m.queued_jobs_for_test(&a.doc_id) == 4);

    // 작업 스레드가 붙잡혀 있어도 닫기는 바로 돌아온다.
    m.close(&a.doc_id).unwrap();
    assert_eq!(m.list().len(), 1);
    // 다른 문서는 영향이 없다.
    assert!(m.render_svg(&other.doc_id, 1).is_ok());

    latch.release();
    for h in handles {
        // 줄에 서 있던 낡은 요청은 그리지 않고 UNKNOWN_DOC으로 답한다.
        assert_eq!(h.join().unwrap(), Err(ErrorCode::UnknownDoc));
    }
    m.close(&other.doc_id).unwrap();
    m.join_closed_for_test();
    assert_eq!(m.worker_count(), 0);
}

#[test]
fn closing_everything_ends_all_workers() {
    let _g = shared();
    let m = DocManager::new();
    let mut ids = vec![
        m.open_bytes("a.hwpx", hwpx_fixture(1)).doc_id,
        m.open_bytes("b.hwp", hwp_fixture(1)).doc_id,
        m.open_bytes("bad.hwp", b"hello".to_vec()).doc_id,
        m.open_path(&fixture("one.hwpx")).doc_id,
    ];
    for id in &ids {
        settle(&m, id);
    }
    m.render_svg(&ids[0], 0).unwrap();
    assert!(m.worker_count() >= 2, "준비된 문서마다 작업 스레드가 산다");
    for id in ids.drain(..) {
        m.close(&id).unwrap();
    }
    m.join_closed_for_test();
    assert_eq!(m.worker_count(), 0);
}

#[test]
fn many_docs_render_concurrently() {
    let _g = shared();
    let m = Arc::new(DocManager::new());
    let ids: Vec<String> =
        (0..4).map(|i| m.open_bytes(&format!("c{i}.hwpx"), hwpx_fixture(3)).doc_id).collect();
    for id in &ids {
        assert_ready(&settle(&m, id), 3);
    }
    let handles: Vec<_> = ids
        .iter()
        .flat_map(|id| (0..3u32).map(move |p| (id.clone(), p)))
        .map(|(id, p)| {
            let m = m.clone();
            thread::spawn(move || {
                let svg = m.render_svg(&id, p).unwrap();
                assert!(svg_text(&svg).contains(&format!("빛글시험{}-1", p + 1)));
            })
        })
        .collect();
    for h in handles {
        h.join().unwrap();
    }
}

#[test]
fn wait_settled_on_closed_doc_is_unknown() {
    let _g = shared();
    let (latches, entered) = Latches::new();
    let m = Arc::new(DocManager::with_open_hook(latches.hook()));
    latches.hold("w.hwpx");
    let a = m.open_bytes("w.hwpx", hwpx_fixture(1));
    recv_entered(&entered);
    let waiter = {
        let m = m.clone();
        let id = a.doc_id.clone();
        thread::spawn(move || m.wait_settled(&id, SETTLE))
    };
    m.close(&a.doc_id).unwrap();
    assert_eq!(waiter.join().unwrap(), Err(ErrorCode::UnknownDoc));
    latches.release("w.hwpx");
    m.join_closed_for_test();
    assert_eq!(m.worker_count(), 0);
}
