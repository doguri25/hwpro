//! 성능 재기: `cargo run --release -p bitgeul-core --example perf -- <파일>...`
//! 한 프로세스에서 파일을 차례로 열어 JSON 한 줄씩 낸다(앱과 같은 큰 스택 작업 스레드에서, `DocEngine` 직접).
//!
//! 열 이름(`*_kb`는 KB, `*_ms`는 ms):
//! - `open_ms`, `first_svg_ms`(0쪽), `all_svg_ms`(전 쪽 합계), `svg_total_bytes`
//! - `rss_baseline_kb`(열기 전), `open_rss_delta_kb`(열기 뒤), `all_pages_rss_delta_kb`(전 쪽 그린 뒤),
//!   `trim_rss_delta_kb`(`trim_caches` 뒤). 모두 열기 전 RSS와의 차이.
//! - `hwm_kb`: 그 시점까지 프로세스 최대 RSS.
//!
//! 리눅스는 `/proc/self/status`의 VmRSS·VmHWM. 맥은 `getrusage`의 ru_maxrss만 있어 RSS 차이는 null이다
//! (맥은 빌드해 보지 못했다).
//! 첫 파일에는 처음 한 번만 드는 정적 표 초기화(약 13MB)가 섞인다.

use std::path::PathBuf;
use std::process::ExitCode;
use std::time::Instant;

use bitgeul_core::engine::DocEngine;
use bitgeul_core::session::WORKER_STACK_BYTES;
use serde_json::{json, Value};

/// (현재 RSS KB, 최대 RSS KB). 알 수 없으면 `None`.
fn rss_kb() -> (Option<u64>, Option<u64>) {
    #[cfg(target_os = "linux")]
    {
        let Ok(status) = std::fs::read_to_string("/proc/self/status") else {
            return (None, None);
        };
        let field = |name: &str| {
            status
                .lines()
                .find(|l| l.starts_with(name))
                .and_then(|l| l.split_whitespace().nth(1))
                .and_then(|v| v.parse::<u64>().ok())
        };
        (field("VmRSS:"), field("VmHWM:"))
    }
    #[cfg(all(unix, not(target_os = "linux")))]
    {
        let mut usage: libc::rusage = unsafe { std::mem::zeroed() };
        // SAFETY: usage는 쓸 수 있는 rusage 하나이고 getrusage는 그 안만 채운다.
        if unsafe { libc::getrusage(libc::RUSAGE_SELF, &mut usage) } != 0 {
            return (None, None);
        }
        // 맥의 ru_maxrss는 바이트 단위다.
        (None, Some(usage.ru_maxrss as u64 / 1024))
    }
    #[cfg(not(unix))]
    {
        (None, None)
    }
}

fn delta(now: Option<u64>, base: Option<u64>) -> Value {
    match (now, base) {
        (Some(n), Some(b)) => json!(n as i64 - b as i64),
        _ => Value::Null,
    }
}

fn measure(path: &PathBuf) -> Value {
    let label = path.display().to_string();
    let bytes = match std::fs::read(path) {
        Ok(b) => b,
        Err(e) => return json!({ "file": label, "error": format!("읽기 실패: {e}") }),
    };
    let (base, _) = rss_kb();

    let t0 = Instant::now();
    let mut engine = match DocEngine::open(&bytes) {
        Ok(e) => e,
        Err(e) => {
            return json!({ "file": label, "bytes": bytes.len(), "error": format!("{:?}", e.code) })
        }
    };
    let open_ms = t0.elapsed().as_secs_f64() * 1000.0;
    let (after_open, _) = rss_kb();
    drop(bytes);

    let pages = engine.page_count();
    let mut first_svg_ms = None;
    let mut svg_total = 0usize;
    let mut render_errors = 0u32;
    let t_all = Instant::now();
    for p in 0..pages {
        let t = Instant::now();
        match engine.render_svg(p) {
            Ok(svg) => svg_total += svg.len(),
            Err(_) => render_errors += 1,
        }
        if p == 0 {
            first_svg_ms = Some(t.elapsed().as_secs_f64() * 1000.0);
        }
    }
    let all_svg_ms = t_all.elapsed().as_secs_f64() * 1000.0;
    let (after_all, _) = rss_kb();

    engine.trim_caches();
    let (after_trim, hwm) = rss_kb();

    json!({
        "file": label,
        "format": serde_json::to_value(engine.format()).unwrap_or(Value::Null),
        "pages": pages,
        "open_ms": round1(open_ms),
        "first_svg_ms": first_svg_ms.map(round1),
        "all_svg_ms": round1(all_svg_ms),
        "svg_total_bytes": svg_total,
        "render_errors": render_errors,
        "rss_baseline_kb": base,
        "open_rss_delta_kb": delta(after_open, base),
        "all_pages_rss_delta_kb": delta(after_all, base),
        "trim_rss_delta_kb": delta(after_trim, base),
        "hwm_kb": hwm,
    })
}

fn round1(v: f64) -> f64 {
    (v * 10.0).round() / 10.0
}

fn main() -> ExitCode {
    // 앱·개발 서버와 같은 조판이 되게 RHWP_* 환경 변수를 먼저 지운다(스레드를 만들기 전).
    bitgeul_core::env::scrub_rhwp_env();
    let files: Vec<PathBuf> = std::env::args_os().skip(1).map(PathBuf::from).collect();
    if files.is_empty() {
        eprintln!("사용법: perf <파일>...");
        return ExitCode::from(2);
    }
    // 앱과 같은 큰 스택 스레드에서 잰다(깊은 재귀 문서).
    let worker = std::thread::Builder::new()
        .name("perf".into())
        .stack_size(WORKER_STACK_BYTES)
        .spawn(move || {
            let mut failed = false;
            for f in &files {
                let v = measure(f);
                failed |= v.get("error").is_some();
                println!("{v}");
            }
            failed
        });
    match worker.map(|h| h.join()) {
        Ok(Ok(false)) => ExitCode::SUCCESS,
        Ok(Ok(true)) => ExitCode::FAILURE,
        _ => {
            eprintln!("재기 스레드가 패닉했습니다");
            ExitCode::FAILURE
        }
    }
}
