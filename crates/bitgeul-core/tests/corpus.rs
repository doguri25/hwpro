//! 표본 묶음 돌리기(`examples/corpus.rs`)의 핵심 함수 시험.
//! `cargo test -p bitgeul-core --all-features --test corpus`
//!
//! 표본 전체를 돌리는 시험은 `#[ignore]`이고 `BITGEUL_CORPUS_DIR`이 있을 때만 일한다:
//! `BITGEUL_CORPUS_DIR=<폴더> cargo test --release -p bitgeul-core --all-features --test corpus -- --ignored`

#[path = "../examples/corpus.rs"]
mod corpus;

use std::path::{Path, PathBuf};
use std::time::Duration;

use bitgeul_core::testkit::write_fixture_dir;
use corpus::{collect_files, report_csv, run_corpus, CorpusSummary};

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
    assert_eq!(files.len(), 10);

    let s = run_corpus(&files, Duration::from_secs(120));

    assert_eq!(s.total, 10);
    // 4쪽 hwp·hwpx, 120쪽, 한글 이름
    assert_eq!(s.ok, 4, "{:?}", s.codes);
    assert_eq!(s.panics, 0);
    assert_eq!(s.timeouts, 0);
    assert_eq!(s.codes.len(), 5, "{:?}", s.codes);
    assert_eq!(code(&s, "ENCRYPTED"), 1);
    assert_eq!(code(&s, "EMPTY_FILE"), 1);
    assert_eq!(code(&s, "UNSUPPORTED_FORMAT"), 2);
    assert_eq!(code(&s, "DRM_PROTECTED"), 1);
    assert_eq!(code(&s, "CORRUPT"), 1);
    assert_eq!(s.open_ms_sorted.len(), 4);
    assert_eq!(s.workers_left, 0);
    // 성공률 40%라 종료 코드는 실패여야 한다.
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

#[test]
fn zero_timeout_marks_timeout_and_does_not_count_as_code() {
    let dir = fixture_dir("timeout");
    let long = dir.join("long-120.hwpx");
    let s = run_corpus(std::slice::from_ref(&long), Duration::ZERO);
    assert_eq!(s.timeouts, 1);
    assert_eq!(s.ok, 0);
    assert!(s.codes.is_empty(), "TIMEOUT은 ErrorCode가 아니다: {:?}", s.codes);
    assert_eq!(s.rows[0].result, "TIMEOUT");
    assert!(s.rows[0].pages.is_none());
    assert!(!s.passed());
    // 닫은 뒤 작업 스레드는 rhwp가 돌아오면 끝난다.
    assert_eq!(s.workers_left, 0);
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
