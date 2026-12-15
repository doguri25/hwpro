//! 표본 묶음 돌리기: `cargo run --release -p bitgeul-core --example corpus -- [폴더]`
//! (폴더가 없으면 환경 변수 `BITGEUL_CORPUS_DIR`).
//!
//! `.hwp`/`.hwpx`를 재귀로 모아 문서마다 앱과 같은 길(`DocManager`의 작업 스레드: 큰 스택·`catch_unwind`)로
//! 연다. testkit 없이 돈다. 보고서는 `target/corpus/report.csv`, 요약은 표준 출력.
//! 표본은 믿을 수 없는 바깥 자료다. 요약에는 파일 이름을 찍지 않는다(개수와 종류만).
//! 결과 열(`result`): `OK`, 오류 code(`ENCRYPTED` …), `TIMEOUT`(열기 자리를 받아 여는 데 제한 시간을 넘김),
//! `QUEUED_TIMEOUT`(열기 자리를 못 받고 줄 서다 제한 시간이 끝남: 앞선 시간 초과 문서가 자리를 쥐고 있는 경우.
//! 이 문서가 느린 것이 아니므로 `TIMEOUT`과 따로 센다). `open_ms`에는 줄 선 시간을 넣지 않는다.
//! 종료 코드: panic이 0이고 성공률이 99% 이상이면 0, 아니면 1, 쓰임새 오류는 2.
//!
//! 이 파일은 `tests/corpus.rs`가 모듈로도 불러 쓴다.
#![allow(dead_code)]

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::{Duration, Instant};

use bitgeul_core::protocol::{DocStatus, ErrorCode, OpenStage};
use bitgeul_core::session::DocManager;

/// 문서 하나에 주는 기본 시간(초). `BITGEUL_CORPUS_TIMEOUT_S`로 바꾼다.
pub const DEFAULT_TIMEOUT_S: u64 = 180;
/// 이 성공률 아래면 종료 코드가 1이다.
pub const MIN_SUCCESS_RATE: f64 = 0.99;
/// 보고서 CSV 머리.
pub const CSV_HEADER: &str = "path,bytes,format,result,open_ms,pages,first_svg_ms";
/// 보고서에만 쓰는 시간 초과 표시(`ErrorCode`가 아니다). 열기 자리를 받은 뒤 여는 데 시간이 넘은 문서.
pub const TIMEOUT_MARK: &str = "TIMEOUT";
/// 보고서에만 쓰는 표시: 열기 자리(`OPEN_SLOTS`)를 기다리다 시간이 끝난 문서. 문서 탓이 아니다.
pub const QUEUED_TIMEOUT_MARK: &str = "QUEUED_TIMEOUT";

/// 문서 하나의 결과.
#[derive(Debug, Clone)]
pub struct Row {
    pub path: PathBuf,
    pub bytes: u64,
    pub format: String,
    /// `OK`, 오류 code(`ENCRYPTED` …), `TIMEOUT`, 또는 `QUEUED_TIMEOUT`.
    pub result: String,
    /// 여는 데 걸린 시간. 열기 자리를 기다린 시간은 넣지 않는다.
    pub open_ms: u64,
    pub pages: Option<u32>,
    pub first_svg_ms: Option<u64>,
}

impl Row {
    pub fn is_ok(&self) -> bool {
        self.result == "OK"
    }
}

#[derive(Debug, Clone, Default)]
pub struct CorpusSummary {
    pub rows: Vec<Row>,
    pub total: usize,
    pub ok: usize,
    /// 열기나 그리기에서 `EnginePanic`이 난 문서 수.
    pub panics: usize,
    pub timeouts: usize,
    /// 열기 자리를 기다리다 시간이 끝난 문서 수(`timeouts`와 따로 센다).
    pub queued_timeouts: usize,
    /// 실패한 문서의 오류 code별 수(`TIMEOUT`·`QUEUED_TIMEOUT`은 따로 센다).
    pub codes: BTreeMap<String, usize>,
    /// 열기에 성공한(쪽 수를 얻은) 문서의 열기 시간(ms), 오름차순.
    pub open_ms_sorted: Vec<u64>,
    pub elapsed: Duration,
    /// 끝난 뒤(2초 기다려 본 뒤에도) 남은 작업 스레드 수. 시간 초과한 열기가 돌아오지 않았다는 뜻이다.
    pub workers_left: usize,
}

impl CorpusSummary {
    pub fn success_rate(&self) -> f64 {
        if self.total == 0 {
            0.0
        } else {
            self.ok as f64 / self.total as f64
        }
    }

    pub fn passed(&self) -> bool {
        self.total > 0 && self.panics == 0 && self.success_rate() >= MIN_SUCCESS_RATE
    }

    /// 열기 시간 분위수(가장 가까운 순위). 비었으면 0.
    pub fn open_percentile(&self, p: f64) -> u64 {
        percentile(&self.open_ms_sorted, p)
    }
}

/// 오름차순 `sorted`의 가장 가까운 순위 분위수. `p`는 0~100.
pub fn percentile(sorted: &[u64], p: f64) -> u64 {
    if sorted.is_empty() {
        return 0;
    }
    let rank = ((p / 100.0) * sorted.len() as f64).ceil() as usize;
    sorted[rank.clamp(1, sorted.len()) - 1]
}

/// `"ENCRYPTED"`처럼 화면부로 가는 이름.
pub fn code_name(code: ErrorCode) -> String {
    serde_json::to_value(code)
        .ok()
        .and_then(|v| v.as_str().map(str::to_owned))
        .unwrap_or_else(|| format!("{code:?}"))
}

/// `dir` 아래 `.hwp`/`.hwpx`(대소문자 무시)를 재귀로 모은다. 심볼릭 링크는 따라가지 않는다. 경로순.
pub fn collect_files(dir: &Path) -> std::io::Result<Vec<PathBuf>> {
    let mut out = Vec::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        for entry in std::fs::read_dir(&d)? {
            let entry = entry?;
            let kind = entry.file_type()?;
            let path = entry.path();
            if kind.is_dir() {
                stack.push(path);
            } else if kind.is_file() {
                let ext = path.extension().and_then(|e| e.to_str()).map(str::to_ascii_lowercase);
                if matches!(ext.as_deref(), Some("hwp" | "hwpx")) {
                    out.push(path);
                }
            }
        }
    }
    out.sort();
    Ok(out)
}

/// 파일들을 차례로 연다(문서 하나씩). 열기 → 0쪽 SVG → 닫기.
/// 시간이 `timeout`을 넘으면 `TIMEOUT`으로 적고 `close`한 뒤 다음으로 간다.
pub fn run_corpus(files: &[PathBuf], timeout: Duration) -> CorpusSummary {
    run_corpus_with(&DocManager::new(), files, timeout)
}

/// `run_corpus`와 같되 문서 관리자를 받는다(시험이 열기 고리를 단 관리자를 넘긴다).
pub fn run_corpus_with(manager: &DocManager, files: &[PathBuf], timeout: Duration) -> CorpusSummary {
    let started = Instant::now();
    let mut summary = CorpusSummary { total: files.len(), ..Default::default() };

    for (n, path) in files.iter().enumerate() {
        let row = run_one(manager, path, timeout);
        match row.result.as_str() {
            "OK" => summary.ok += 1,
            TIMEOUT_MARK => summary.timeouts += 1,
            QUEUED_TIMEOUT_MARK => summary.queued_timeouts += 1,
            code => {
                if code == code_name(ErrorCode::EnginePanic) {
                    summary.panics += 1;
                }
                *summary.codes.entry(code.to_string()).or_insert(0) += 1;
            }
        }
        if row.pages.is_some() {
            summary.open_ms_sorted.push(row.open_ms);
        }
        summary.rows.push(row);
        if files.len() > 300 && (n + 1) % 250 == 0 {
            eprintln!("진행 {}/{}", n + 1, files.len());
        }
    }
    summary.open_ms_sorted.sort_unstable();

    // 닫은 문서의 스레드가 끝나길 잠깐 기다린다. 시간 초과한 열기는 rhwp가 돌아올 때까지 남는다.
    let settle = Instant::now();
    while manager.worker_count() > 0 && settle.elapsed() < Duration::from_secs(2) {
        std::thread::sleep(Duration::from_millis(20));
    }
    summary.workers_left = manager.worker_count();
    summary.elapsed = started.elapsed();
    summary
}

fn run_one(manager: &DocManager, path: &Path, timeout: Duration) -> Row {
    let bytes = std::fs::metadata(path).map(|m| m.len()).unwrap_or(0);
    let mut row = Row {
        path: path.to_path_buf(),
        bytes,
        format: String::new(),
        result: String::new(),
        open_ms: 0,
        pages: None,
        first_svg_ms: None,
    };

    let t0 = Instant::now();
    let opened = manager.open_path(path);
    let id = opened.doc_id.clone();

    // 1) 열기 자리를 기다린다(`Queued`). 앞선 시간 초과 문서가 자리를 쥐고 있으면 여기서 오래 걸린다.
    //    이 시간은 이 문서가 여는 데 걸린 시간이 아니므로 `open_ms`에 넣지 않고, 시간이 끝나도
    //    `TIMEOUT`이 아니라 `QUEUED_TIMEOUT`으로 적는다.
    let mut current = opened;
    let mut waited_in_queue = false;
    while matches!(current.status, DocStatus::Opening { stage: OpenStage::Queued, .. }) {
        if t0.elapsed() >= timeout {
            row.result = QUEUED_TIMEOUT_MARK.to_string();
            let _ = manager.close(&id);
            return row;
        }
        waited_in_queue = true;
        std::thread::sleep(Duration::from_millis(2));
        match manager.status(&id) {
            Ok(s) => current = s,
            Err(_) => break,
        }
    }
    // 줄을 서지 않았으면 호출 시각부터, 섰으면 자리를 받은 것을 본 때부터 잰다(2ms 안팎의 오차).
    let open_from = if waited_in_queue { Instant::now() } else { t0 };

    // 2) 여는 데 `timeout`을 준다.
    let settled = manager.wait_settled(&id, timeout).unwrap_or(current);
    row.open_ms = open_from.elapsed().as_millis() as u64;

    match settled.status {
        DocStatus::Opening { .. } => {
            row.result = TIMEOUT_MARK.to_string();
        }
        DocStatus::Failed { error } => {
            row.result = code_name(error.code);
        }
        DocStatus::Ready { page_count, .. } => {
            row.pages = Some(page_count);
            if let Some(f) = settled.format {
                row.format = serde_json::to_value(f)
                    .ok()
                    .and_then(|v| v.as_str().map(str::to_owned))
                    .unwrap_or_default();
            }
            row.result = "OK".to_string();
            if page_count > 0 {
                let t1 = Instant::now();
                match manager.render_svg(&id, 0) {
                    Ok(_) => row.first_svg_ms = Some(t1.elapsed().as_millis() as u64),
                    Err(code) => row.result = code_name(code),
                }
            }
        }
    }
    let _ = manager.close(&id);
    row
}

/// CSV 한 칸. 쉼표·따옴표·줄바꿈이 있으면 따옴표로 감싼다.
pub fn csv_field(s: &str) -> String {
    if s.contains([',', '"', '\n', '\r']) {
        format!("\"{}\"", s.replace('"', "\"\""))
    } else {
        s.to_string()
    }
}

pub fn report_csv(rows: &[Row]) -> String {
    let mut out = String::from(CSV_HEADER);
    out.push('\n');
    for r in rows {
        let opt = |v: Option<u64>| v.map(|x| x.to_string()).unwrap_or_default();
        let _ = writeln!(
            out,
            "{},{},{},{},{},{},{}",
            csv_field(&r.path.to_string_lossy()),
            r.bytes,
            r.format,
            r.result,
            r.open_ms,
            r.pages.map(|p| p.to_string()).unwrap_or_default(),
            opt(r.first_svg_ms),
        );
    }
    out
}

/// 사람이 읽는 요약. 파일 이름은 넣지 않는다.
pub fn format_summary(s: &CorpusSummary) -> String {
    let mut out = String::new();
    let _ = writeln!(
        out,
        "문서 {}개: 성공 {} ({:.2}%), 실패 {}, 시간 초과 {}, 줄 서다 시간 초과 {}, panic {}",
        s.total,
        s.ok,
        s.success_rate() * 100.0,
        s.total - s.ok - s.timeouts - s.queued_timeouts,
        s.timeouts,
        s.queued_timeouts,
        s.panics
    );
    if s.codes.is_empty() {
        let _ = writeln!(out, "code별: 없음");
    } else {
        let list: Vec<String> = s.codes.iter().map(|(k, v)| format!("{k} {v}")).collect();
        let _ = writeln!(out, "code별: {}", list.join(", "));
    }
    let _ = writeln!(
        out,
        "열기 ms(성공한 {}개): 중앙값 {}, 90% {}, 99% {}, 최대 {}",
        s.open_ms_sorted.len(),
        s.open_percentile(50.0),
        s.open_percentile(90.0),
        s.open_percentile(99.0),
        s.open_ms_sorted.last().copied().unwrap_or(0)
    );
    let _ = writeln!(out, "걸린 시간 {:.1}초, 끝난 뒤 남은 작업 스레드 {}", s.elapsed.as_secs_f64(), s.workers_left);
    if let Some(kb) = peak_rss_kb() {
        let _ = writeln!(out, "프로세스 최대 RSS {:.1}MB", kb as f64 / 1024.0);
    }
    out
}

/// 이 프로세스의 최대 RSS(KB). 리눅스는 `/proc/self/status`의 VmHWM, 그 밖은 `getrusage`(맥은 바이트 단위).
pub fn peak_rss_kb() -> Option<u64> {
    #[cfg(target_os = "linux")]
    {
        let status = std::fs::read_to_string("/proc/self/status").ok()?;
        let line = status.lines().find(|l| l.starts_with("VmHWM:"))?;
        line.split_whitespace().nth(1)?.parse().ok()
    }
    #[cfg(all(unix, not(target_os = "linux")))]
    {
        // 맥에서 빌드해 보지 못했다.
        let mut usage: libc::rusage = unsafe { std::mem::zeroed() };
        // SAFETY: usage는 쓸 수 있는 rusage 하나이고 getrusage는 그 안만 채운다.
        if unsafe { libc::getrusage(libc::RUSAGE_SELF, &mut usage) } != 0 {
            return None;
        }
        Some(usage.ru_maxrss as u64 / 1024)
    }
    #[cfg(not(unix))]
    {
        None
    }
}

fn main() -> ExitCode {
    // 앱·개발 서버와 같은 조판이 되게 RHWP_* 환경 변수를 먼저 지운다(스레드를 만들기 전).
    bitgeul_core::env::scrub_rhwp_env();
    let dir = std::env::args_os()
        .nth(1)
        .or_else(|| std::env::var_os("BITGEUL_CORPUS_DIR"))
        .map(PathBuf::from);
    let Some(dir) = dir else {
        eprintln!("사용법: corpus [폴더]  (폴더가 없으면 BITGEUL_CORPUS_DIR)");
        return ExitCode::from(2);
    };
    let timeout_s = match std::env::var("BITGEUL_CORPUS_TIMEOUT_S") {
        Ok(v) => match v.trim().parse::<u64>() {
            Ok(n) => n,
            Err(_) => {
                eprintln!("BITGEUL_CORPUS_TIMEOUT_S는 자연수여야 합니다");
                return ExitCode::from(2);
            }
        },
        Err(_) => DEFAULT_TIMEOUT_S,
    };
    let files = match collect_files(&dir) {
        Ok(f) if !f.is_empty() => f,
        Ok(_) => {
            eprintln!("{} 아래에 hwp/hwpx 파일이 없습니다", dir.display());
            return ExitCode::from(2);
        }
        Err(e) => {
            eprintln!("폴더를 읽지 못했습니다: {e}");
            return ExitCode::from(2);
        }
    };
    println!("hwp/hwpx {}개, 문서당 제한 {}초", files.len(), timeout_s);

    let summary = run_corpus(&files, Duration::from_secs(timeout_s));

    let report = Path::new("target/corpus/report.csv");
    match report.parent().map(std::fs::create_dir_all).transpose().and_then(|_| {
        std::fs::write(report, report_csv(&summary.rows))
    }) {
        Ok(()) => println!("보고서: {}", report.display()),
        Err(e) => eprintln!("보고서를 쓰지 못했습니다: {e}"),
    }
    print!("{}", format_summary(&summary));
    if summary.passed() {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}
