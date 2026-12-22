//! 표본 묶음 돌리기(`examples/corpus.rs`)의 핵심 함수 시험.
//! `cargo test -p bitgeul-core --all-features --test corpus`
//!
//! 표본 전체를 돌리는 시험은 `#[ignore]`이고 `BITGEUL_CORPUS_DIR`이 있을 때만 일한다:
//! `BITGEUL_CORPUS_DIR=<폴더> cargo test --release -p bitgeul-core --all-features --test corpus -- --ignored`

#[path = "../examples/corpus.rs"]
mod corpus;

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

use bitgeul_core::testkit::write_fixture_dir;
use bitgeul_core::session::DocManager;
use corpus::{collect_files, report_csv, run_corpus, run_corpus_with, CorpusSummary};

fn fixture_dir(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("bitgeul-corpus-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    write_fixture_dir(&dir).unwrap();
    dir
}

fn code(summary: &CorpusSummary, name: &str) -> usize {
    summary.codes.get(name).copied().unwrap_or(0)
}

#[test]
fn fixture_dir_gives_expected_counts() {
    let dir = fixture_dir("counts");
    let files = collect_files(&dir).unwrap();
    assert_eq!(files.len(), 16);

    let s = run_corpus(&files, Duration::from_secs(120));

    assert_eq!(s.total, 16);
    // 4쪽 hwp·hwpx, 120쪽, 한글 이름, 편집 시험 문서 6개(edit-*)
    assert_eq!(s.ok, 10, "{:?}", s.codes);
    assert_eq!(s.panics, 0);
    assert_eq!(s.timeouts, 0);
    assert_eq!(s.codes.len(), 5, "{:?}", s.codes);
    assert_eq!(code(&s, "ENCRYPTED"), 1);
    assert_eq!(code(&s, "EMPTY_FILE"), 1);
    assert_eq!(code(&s, "UNSUPPORTED_FORMAT"), 2);
    assert_eq!(code(&s, "DRM_PROTECTED"), 1);
    assert_eq!(code(&s, "CORRUPT"), 1);
    assert_eq!(s.open_ms_sorted.len(), 10);
    assert_eq!(s.workers_left, 0);
    // 성공률 63%라 종료 코드는 실패여야 한다.
    assert!(!s.passed());

    // 쪽 수와 형식이 보고서 행에 들어간다.
    let long = s.rows.iter().find(|r| r.pages == Some(120)).expect("120쪽 문서");
    assert_eq!(long.format, "hwpx");
    assert!(long.first_svg_ms.is_some());
    let four_hwp: Vec<_> = s.rows.iter().filter(|r| r.pages == Some(4)).collect();
    assert_eq!(four_hwp.len(), 2);
    assert!(four_hwp.iter().any(|r| r.format == "hwp") && four_hwp.iter().any(|r| r.format == "hwpx"));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn only_good_files_pass_and_csv_has_fixed_columns() {
    let dir = fixture_dir("pass");
    let good: Vec<PathBuf> = collect_files(&dir)
        .unwrap()
        .into_iter()
        .filter(|p| {
            let n = p.file_name().unwrap().to_string_lossy().into_owned();
            n.starts_with("four-pages") || n == "long-120.hwpx"
        })
        .collect();
    assert_eq!(good.len(), 3);
    let s = run_corpus(&good, Duration::from_secs(120));
    assert_eq!((s.ok, s.panics), (3, 0));
    assert!(s.passed());

    let csv = report_csv(&s.rows);
    let mut lines = csv.lines();
    assert_eq!(lines.next(), Some("path,bytes,format,result,open_ms,pages,first_svg_ms"));
    assert_eq!(lines.count(), 3);
    assert!(csv.contains(",OK,"));
    let _ = std::fs::remove_dir_all(&dir);
}

/// 열기 고리: 이름이 `slow`로 시작하는 문서는 `release`가 설 때까지 열기 자리를 쥔다.
fn slow_manager() -> (DocManager, Arc<AtomicBool>) {
    let release = Arc::new(AtomicBool::new(false));
    let flag = release.clone();
    let manager = DocManager::with_open_hook(Arc::new(move |name: &str| {
        if name.starts_with("slow") {
            while !flag.load(Ordering::SeqCst) {
                std::thread::sleep(Duration::from_millis(5));
            }
        }
    }));
    (manager, release)
}

fn copy_as(from: &Path, dir: &Path, name: &str) -> PathBuf {
    let to = dir.join(name);
    std::fs::copy(from, &to).unwrap();
    to
}

#[test]
fn slow_open_marks_timeout_and_does_not_count_as_code() {
    let dir = fixture_dir("timeout");
    let slow = copy_as(&dir.join("four-pages.hwpx"), &dir, "slow-a.hwpx");
    let (manager, release) = slow_manager();
    let s = run_corpus_with(&manager, std::slice::from_ref(&slow), Duration::from_millis(300));
    assert_eq!((s.timeouts, s.queued_timeouts), (1, 0));
    assert_eq!(s.ok, 0);
    assert!(s.codes.is_empty(), "TIMEOUT은 ErrorCode가 아니다: {:?}", s.codes);
    assert_eq!(s.rows[0].result, "TIMEOUT");
    assert!(s.rows[0].pages.is_none());
    assert!(!s.passed());
    // 고리를 풀면 닫은 문서의 작업 스레드는 rhwp가 돌아온 뒤 끝난다.
    release.store(true, Ordering::SeqCst);
    manager.join_closed_for_test();
    assert_eq!(manager.worker_count(), 0);
    let _ = std::fs::remove_dir_all(&dir);
}

/// 앞선 시간 초과가 열기 자리를 쥐고 있어 줄 서다 끝난 멀쩡한 문서는 `TIMEOUT`이 아니라
/// `QUEUED_TIMEOUT`이다. 줄 선 시간은 여는 데 걸린 시간에 넣지 않는다.
#[test]
fn queued_behind_stuck_opens_is_queued_timeout_not_timeout() {
    let dir = fixture_dir("queued");
    let good = dir.join("four-pages.hwpx");
    // 자리는 OPEN_SLOTS(2)개. 느린 문서 둘이 자리를 다 쥐고, 뒤의 멀쩡한 두 문서는 줄 선다.
    let files = vec![
        copy_as(&good, &dir, "slow-a.hwpx"),
        copy_as(&good, &dir, "slow-b.hwpx"),
        copy_as(&good, &dir, "good-1.hwpx"),
        copy_as(&good, &dir, "good-2.hwpx"),
    ];
    let (manager, release) = slow_manager();
    let s = run_corpus_with(&manager, &files, Duration::from_millis(300));
    let results: Vec<&str> = s.rows.iter().map(|r| r.result.as_str()).collect();
    assert_eq!(results, ["TIMEOUT", "TIMEOUT", "QUEUED_TIMEOUT", "QUEUED_TIMEOUT"]);
    assert_eq!((s.timeouts, s.queued_timeouts, s.ok), (2, 2, 0));
    assert!(s.codes.is_empty(), "{:?}", s.codes);
    // 줄 서다 끝난 문서는 열기가 시작되지 않았으므로 여는 시간이 없다.
    assert!(s.rows[2..].iter().all(|r| r.open_ms == 0 && r.pages.is_none()), "{:?}", s.rows);
    // 요약에 따로 나온다.
    assert!(corpus::format_summary(&s).contains("줄 서다 시간 초과 2"));
    // CSV 열은 그대로다.
    assert!(report_csv(&s.rows).contains(",QUEUED_TIMEOUT,"));

    release.store(true, Ordering::SeqCst);
    manager.join_closed_for_test();
    assert_eq!(manager.worker_count(), 0);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn collect_files_is_recursive_case_insensitive_and_sorted() {
    let dir = std::env::temp_dir().join(format!("bitgeul-corpus-walk-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("sub/deeper")).unwrap();
    for name in ["b.hwp", "a.HWPX", "note.txt", "sub/c.hwpx", "sub/deeper/d.HWP", "sub/e.hwp.bak"] {
        std::fs::write(dir.join(name), b"x").unwrap();
    }
    let found: Vec<String> = collect_files(&dir)
        .unwrap()
        .iter()
        .map(|p| p.strip_prefix(&dir).unwrap().to_string_lossy().replace('\\', "/"))
        .collect();
    assert_eq!(found, ["a.HWPX", "b.hwp", "sub/c.hwpx", "sub/deeper/d.HWP"]);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn percentile_and_csv_field_edges() {
    assert_eq!(corpus::percentile(&[], 50.0), 0);
    let v: Vec<u64> = (1..=100).collect();
    assert_eq!(corpus::percentile(&v, 50.0), 50);
    assert_eq!(corpus::percentile(&v, 90.0), 90);
    assert_eq!(corpus::percentile(&v, 99.0), 99);
    assert_eq!(corpus::percentile(&v, 100.0), 100);
    assert_eq!(corpus::percentile(&[7], 99.0), 7);
    assert_eq!(corpus::csv_field("a,b"), "\"a,b\"");
    assert_eq!(corpus::csv_field("a\"b"), "\"a\"\"b\"");
    assert_eq!(corpus::csv_field("plain"), "plain");
}

/// 표본 전체. `BITGEUL_CORPUS_DIR`이 없으면 바로 통과한다.
#[test]
#[ignore]
fn whole_corpus_has_no_panic() {
    let Some(dir) = std::env::var_os("BITGEUL_CORPUS_DIR") else {
        return;
    };
    let files = collect_files(Path::new(&dir)).unwrap();
    let secs = std::env::var("BITGEUL_CORPUS_TIMEOUT_S").ok().and_then(|v| v.parse().ok()).unwrap_or(corpus::DEFAULT_TIMEOUT_S);
    let s = run_corpus(&files, Duration::from_secs(secs));
    print!("{}", corpus::format_summary(&s));
    assert_eq!(s.panics, 0, "{:?}", s.codes);
}
