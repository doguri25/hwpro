//! 브라우저에서 화면을 시험하기 위한 개발용 서버(개발 전용). 127.0.0.1에서만 듣는다.
//! POST /cmd/<이름>  (본문: JSON 인자)  ->  200 + JSON 결과, 또는 400 + {"error": CmdError}
//!
//! - `Host` 머리가 `127.0.0.1:<포트>`나 `localhost:<포트>`가 아니면 403(DNS 되묶기 방어).
//! - `Origin`이 있으면 localhost·127.0.0.1만 받는다. 다른 출처는 CORS 머리 없이 403(요청도 실행하지 않는다).
//! - `doc_open_path`는 `BITGEUL_FIXTURE_DIR`(없으면 `target/fixtures`에 시험 문서를 만들어 쓴다) 안의 파일만 연다.
//! - 연결마다 스레드를 쓰고(`http.rs`), 핵심부 상태(`Core`)는 `Arc`로 나눈다. 연결끼리의 요청은 나란히 처리된다.
//! - 디버그 빌드 전용 시험 훅: `BITGEUL_TEST_OPEN_DELAY_MS=<ms>`가 있으면 이름이 `slow-`로 시작하는 문서만
//!   열기 직전에 그만큼 기다린다(브라우저 길 시험의 "느린 문서 열기·취소"용). 릴리스 빌드에는 들어가지 않는다.
//! - 저장(T9): 보관함 데이터 폴더는 `BITGEUL_DATA_DIR`(없으면 `<임시 폴더>/bitgeul-dev-data-<pid>`).
//!   이 자료 폴더 안 `untitled/`의 이름 없는 문서는 서버가 뜰 때 한 번 되살린다(M3f). 환경 변수가 없으면 프로세스마다 새
//!   임시 폴더라 실행끼리 섞이지 않는다(e2e는 `BITGEUL_DATA_DIR`을 픽스처 폴더 아래로 정해 준다).
//!   임시 폴더 규칙은 `[<픽스처>/mail-tmp]`만(브라우저 길 시험이 "메일 첨부"를 흉내 낸다).
//!   디버그 빌드에서 `BITGEUL_SAVE_QUIET_MS=<ms>`가 있으면 자동 저장의 조용한 시간을 그 값으로(e2e는 200).
//!   `dev_*` 명령은 픽스처 폴더의 `work/`·`mail-tmp/` 아래만 쓴다.

mod http;

use std::net::TcpListener;
use std::path::PathBuf;
use std::sync::Arc;

use bitgeul_core::commands::{dispatch, Core};
use bitgeul_core::config::CoreConfig;
use bitgeul_core::protocol::{CmdError, ErrorCode};
use serde_json::Value;

/// 요청 본문 상한(32MiB). 명령 인자는 작지만 그림 올리기(`pic_put`)는 base64로 20MB 그림(약 27MB)을 싣는다.
const MAX_BODY: u64 = 32 * 1024 * 1024;

/// 포트가 비지 않은 숫자(u16)인지.
fn port_ok(port: &str) -> bool {
    !port.is_empty() && port.bytes().all(|b| b.is_ascii_digit()) && port.parse::<u16>().is_ok()
}

fn loopback_name(name: &str) -> bool {
    name == "localhost" || name == "127.0.0.1"
}

/// `Host` 머리가 `127.0.0.1:<포트>`나 `localhost:<포트>`인지(포트는 아무 값).
pub fn host_allowed(host: &str) -> bool {
    match host.split_once(':') {
        Some((name, port)) => loopback_name(name) && port_ok(port),
        None => false,
    }
}

/// 위에 더해 포트가 실제로 듣는 포트와 같은지.
pub fn host_allowed_on(host: &str, port: u16) -> bool {
    host_allowed(host) && host.rsplit_once(':').is_some_and(|(_, p)| p.parse::<u16>().ok() == Some(port))
}

/// `Origin`이 localhost·127.0.0.1(포트는 선택)인지. 경로·사용자 정보가 붙으면 거절한다.
pub fn origin_allowed(origin: &str) -> bool {
    let Some(rest) = origin.strip_prefix("http://").or_else(|| origin.strip_prefix("https://")) else {
        return false;
    };
    match rest.split_once(':') {
        Some((name, port)) => loopback_name(name) && port_ok(port),
        None => loopback_name(rest),
    }
}

/// 요청에서 라우팅에 필요한 것만 뽑은 모양(시험하기 쉽게 HTTP 받기 고리와 떼어 둔다).
pub struct Req<'a> {
    pub method: &'a str,
    pub url: &'a str,
    pub host: Option<&'a str>,
    pub origin: Option<&'a str>,
    pub body: &'a str,
}

pub struct Reply {
    pub status: u16,
    pub body: String,
    /// CORS를 허용한 출처. 허용하지 않았으면 `None`(머리를 하나도 붙이지 않는다).
    pub allow_origin: Option<String>,
}

fn error_body(code: ErrorCode) -> String {
    serde_json::json!({ "error": CmdError::new(code) }).to_string()
}

fn plain(status: u16, body: String) -> Reply {
    Reply { status, body, allow_origin: None }
}

pub fn route(core: &Core, port: u16, req: &Req) -> Reply {
    if !req.host.is_some_and(|h| host_allowed_on(h, port)) {
        return plain(403, error_body(ErrorCode::Forbidden));
    }
    if let Some(origin) = req.origin {
        if !origin_allowed(origin) {
            return plain(403, error_body(ErrorCode::Forbidden));
        }
    }
    let allow_origin = req.origin.map(str::to_string);
    let (status, body) = if req.method == "OPTIONS" {
        (204, String::new())
    } else if req.method == "POST" && req.url.starts_with("/cmd/") {
        let name = &req.url["/cmd/".len()..];
        let args: Result<Value, _> =
            if req.body.trim().is_empty() { Ok(Value::Null) } else { serde_json::from_str(req.body) };
        match args.map_err(|_| CmdError::new(ErrorCode::BadArgs)).and_then(|a| dispatch(core, name, a)) {
            Ok(v) => (200, v.to_string()),
            Err(e) => (400, serde_json::json!({ "error": e }).to_string()),
        }
    } else {
        (404, serde_json::json!({ "error": "not found" }).to_string())
    };
    Reply { status, body, allow_origin }
}

fn handle(core: &Core, port: u16, req: &http::Request) -> http::Response {
    // 본문이 상한을 넘거나 UTF-8이 아니면 깨진 본문으로 넘긴다(인자 오류로 이어진다).
    let raw = if req.body_too_large { "\u{0}" } else { std::str::from_utf8(&req.body).unwrap_or("\u{0}") };
    let reply = route(
        core,
        port,
        &Req { method: &req.method, url: &req.target, host: req.header("Host"), origin: req.header("Origin"), body: raw },
    );
    let mut resp = http::Response::new(reply.status, reply.body)
        .with_header("Content-Type", "application/json; charset=utf-8");
    if let Some(o) = reply.allow_origin {
        resp = resp
            .with_header("Access-Control-Allow-Origin", &o)
            .with_header("Access-Control-Allow-Methods", "POST, OPTIONS")
            .with_header("Access-Control-Allow-Headers", "Content-Type")
            .with_header("Vary", "Origin");
    }
    resp
}

/// 시험 문서 폴더. 환경 변수가 있으면 그것, 없으면 작업 공간의 `target/fixtures`에 만들어 쓴다.
/// 어느 쪽이든 브라우저 길 시험만 쓰는 문서(`testkit::write_e2e_fixtures`)는 띄울 때마다 새로 쓴다.
fn fixture_dir() -> PathBuf {
    let dir = match std::env::var_os("BITGEUL_FIXTURE_DIR") {
        Some(dir) => PathBuf::from(dir),
        None => {
            let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/fixtures");
            bitgeul_core::testkit::write_fixture_dir(&dir).expect("시험 문서 폴더를 만들 수 없습니다");
            dir
        }
    };
    bitgeul_core::testkit::write_e2e_fixtures(&dir).expect("시험 문서를 쓸 수 없습니다");
    dir
}

/// 열기 지연 훅이 늦추는 문서 이름의 앞부분.
#[cfg(debug_assertions)]
const SLOW_PREFIX: &str = "slow-";

/// 문서 이름에 걸 지연. `slow-`로 시작하는 이름만 늦춘다.
#[cfg(debug_assertions)]
fn open_delay_for(name: &str, ms: u64) -> Option<std::time::Duration> {
    (ms > 0 && name.starts_with(SLOW_PREFIX)).then(|| std::time::Duration::from_millis(ms))
}

/// `BITGEUL_TEST_OPEN_DELAY_MS`가 양의 정수일 때만 지연 훅을 만든다(디버그 빌드 전용).
#[cfg(debug_assertions)]
fn open_delay_hook() -> Option<bitgeul_core::session::OpenHook> {
    let ms: u64 = std::env::var("BITGEUL_TEST_OPEN_DELAY_MS").ok()?.parse().ok().filter(|&m| m > 0)?;
    let hook: bitgeul_core::session::OpenHook = Arc::new(move |name: &str| {
        if let Some(d) = open_delay_for(name, ms) {
            std::thread::sleep(d);
        }
    });
    Some(hook)
}

/// 보관함 데이터 폴더: `BITGEUL_DATA_DIR`, 없으면 프로세스마다 새 임시 폴더.
fn data_dir() -> PathBuf {
    match std::env::var_os("BITGEUL_DATA_DIR") {
        Some(d) if !d.is_empty() => PathBuf::from(d),
        _ => std::env::temp_dir().join(format!("bitgeul-dev-data-{}", std::process::id())),
    }
}

/// `BITGEUL_SAVE_QUIET_MS`가 양의 정수면 그 값(디버그 빌드 전용).
#[cfg(debug_assertions)]
fn quiet_ms_from_env() -> Option<u64> {
    std::env::var("BITGEUL_SAVE_QUIET_MS").ok()?.parse().ok().filter(|&m| m > 0)
}

/// 개발 서버 설정: 픽스처 폴더, 데이터 폴더, 임시 폴더 규칙 `[<픽스처>/mail-tmp]`, (디버그) 조용한 시간,
/// `BITGEUL_AI_FAKE=1`이면 가짜 AI 제공자, `BITGEUL_STT_FAKE=1`이면 가짜 전사기, `BITGEUL_UPDATE_FAKE=1`이면 가짜 업데이트.
fn make_config(dir: PathBuf) -> CoreConfig {
    let mut cfg = CoreConfig::new(data_dir());
    for sub in ["work", "mail-tmp"] {
        let _ = std::fs::create_dir_all(dir.join(sub));
    }
    cfg.temp_roots = vec![dir.join("mail-tmp")];
    cfg.fixture_root = Some(dir);
    // 화면 시험(e2e)용 가짜 AI 제공자: 고른 글 뒤에 " (고침)"을 붙이는 제안 하나(소켓을 만들지 않는다).
    if std::env::var_os("BITGEUL_AI_FAKE").is_some_and(|v| v == "1") {
        cfg.ai = Some(Arc::new(bitgeul_core::ai::fake::FakeProvider::append_to_selection(" (고침)")));
    }
    cfg.recorder = Arc::new(bitgeul_core::rec::Recorder::new(bitgeul_core::rec::SineSource::opener(48_000, 1)));
    // 화면 시험(e2e)용 가짜 전사기: 5초 조각마다 정해 둔 글 한 줄(모델 파일을 보지 않는다).
    if std::env::var_os("BITGEUL_STT_FAKE").is_some_and(|v| v == "1") {
        use bitgeul_core::stt::fake::{FakeTranscriber, SAMPLE_LINES};
        cfg.stt = Arc::new(bitgeul_core::stt::Stt::new().with_factory(FakeTranscriber::factory(SAMPLE_LINES.iter().copied())));
    }
    // 화면 시험(e2e)용 가짜 업데이트: 확인하면 곧바로 9.9.9가 준비되고 깔기가 성공한다(나가지도 깔지도 않는다).
    if std::env::var_os("BITGEUL_UPDATE_FAKE").is_some_and(|v| v == "1") {
        cfg.update = Some(bitgeul_core::update::UpdateConfig::fake());
    }
    #[cfg(debug_assertions)]
    if let Some(ms) = quiet_ms_from_env() {
        cfg.save.quiet_ms = ms;
    }
    cfg
}

/// 핵심부 상태. 디버그 빌드에서는 시험 훅이 켜져 있으면 문서 관리자에 단다.
/// 만든 뒤 자료 폴더(위 `data_dir`)의 이름 없는 문서를 한 번 되살린다(앱 시작과 같은 차례, M3f).
fn make_core(dir: PathBuf) -> Core {
    make_core_from(make_config(dir))
}

fn make_core_from(cfg: CoreConfig) -> Core {
    let core = build_core(cfg);
    core.docs.restore_untitled();
    core
}

fn build_core(cfg: CoreConfig) -> Core {
    #[cfg(debug_assertions)]
    if let Some(hook) = open_delay_hook() {
        let fixture_root = cfg.fixture_root.clone();
        let docs = bitgeul_core::session::DocManager::with_config_and_hook(Arc::new(cfg), hook);
        return Core { docs, fixture_root };
    }
    Core::with_config(cfg)
}

fn main() {
    // 스레드를 만들기 전에(조판이 사용자 환경에 따라 바뀌지 않게).
    bitgeul_core::env::scrub_rhwp_env();
    let port: u16 =
        std::env::var("BITGEUL_DEV_PORT").ok().and_then(|p| p.parse().ok()).unwrap_or(8787);
    let addr = format!("127.0.0.1:{port}");
    let listener = TcpListener::bind(&addr).expect("포트를 열 수 없습니다");
    let dir = fixture_dir();
    let core = Arc::new(make_core(dir.clone()));
    println!("bitgeul-devserver: http://{addr} (문서 폴더: {})", dir.display());
    http::serve(listener, http::Limits::new(MAX_BODY), move |req| handle(&core, port, req));
}

#[cfg(test)]
mod tests {
    use super::*;
    use bitgeul_core::commands::Core;
    use std::path::PathBuf;

    #[test]
    fn host_allowed_only_loopback_names_with_port() {
        assert!(host_allowed("127.0.0.1:8787"));
        assert!(host_allowed("localhost:8787"));
        assert!(!host_allowed("evil.com"));
        assert!(!host_allowed("127.0.0.1.evil.com:8787"));
        assert!(!host_allowed("localhost.evil.com:8787"));
        assert!(!host_allowed("evil.com:8787"));
        assert!(!host_allowed("127.0.0.1"));
        assert!(!host_allowed("127.0.0.1:"));
        assert!(!host_allowed("127.0.0.1:87a7"));
        assert!(!host_allowed("127.0.0.1:99999"));
        assert!(!host_allowed("[::1]:8787"));
        assert!(!host_allowed(""));
        assert!(!host_allowed("127.0.0.1:8787@evil.com"));
        assert!(!host_allowed("user@127.0.0.1:8787"));
    }

    #[test]
    fn host_must_match_bound_port() {
        assert!(host_allowed_on("127.0.0.1:8787", 8787));
        assert!(host_allowed_on("localhost:8787", 8787));
        assert!(!host_allowed_on("127.0.0.1:9999", 8787));
    }

    #[test]
    fn cors_only_localhost() {
        assert!(origin_allowed("http://localhost:5173"));
        assert!(origin_allowed("http://127.0.0.1:4173"));
        assert!(origin_allowed("http://localhost"));
        assert!(!origin_allowed("https://example.com"));
        assert!(!origin_allowed("http://localhost.evil.com"));
        assert!(!origin_allowed("http://localhost:80@evil.com"));
        assert!(!origin_allowed("http://localhost:5173/x"));
        assert!(!origin_allowed("null"));
        assert!(!origin_allowed(""));
    }

    #[cfg(debug_assertions)]
    #[test]
    fn open_delay_only_for_slow_names_and_positive_ms() {
        use std::time::Duration;
        assert_eq!(open_delay_for("slow-four-pages.hwpx", 250), Some(Duration::from_millis(250)));
        assert_eq!(open_delay_for("four-pages.hwpx", 250), None);
        assert_eq!(open_delay_for("my-slow-doc.hwp", 250), None);
        assert_eq!(open_delay_for("slow-x.hwp", 0), None);
    }

    #[cfg(debug_assertions)]
    #[test]
    fn open_delay_hook_sleeps_only_slow_names() {
        use std::time::{Duration, Instant};
        // 환경 변수는 프로세스 전체가 공유하므로 이 시험 하나에서만 만진다.
        std::env::remove_var("BITGEUL_TEST_OPEN_DELAY_MS");
        assert!(open_delay_hook().is_none(), "환경 변수가 없으면 훅이 없다");
        std::env::set_var("BITGEUL_TEST_OPEN_DELAY_MS", "0");
        assert!(open_delay_hook().is_none(), "0이면 훅이 없다");
        std::env::set_var("BITGEUL_TEST_OPEN_DELAY_MS", "abc");
        assert!(open_delay_hook().is_none(), "숫자가 아니면 훅이 없다");
        std::env::set_var("BITGEUL_TEST_OPEN_DELAY_MS", "1000");
        let hook = open_delay_hook().expect("훅");
        std::env::remove_var("BITGEUL_TEST_OPEN_DELAY_MS");
        let t = Instant::now();
        hook("four-pages.hwpx");
        assert!(t.elapsed() < Duration::from_millis(800), "slow- 아닌 이름은 기다리지 않는다");
        let t = Instant::now();
        hook("slow-four-pages.hwpx");
        assert!(t.elapsed() >= Duration::from_millis(1000), "slow- 이름은 기다린다");
    }

    fn core() -> Core {
        Core::with_fixture_root(PathBuf::from("/nonexistent-bitgeul-root"))
    }

    #[test]
    fn config_uses_mail_tmp_as_only_temp_root() {
        let dir = std::env::temp_dir().join(format!("bitgeul-devcfg-{}", std::process::id()));
        let cfg = make_config(dir.clone());
        assert_eq!(cfg.temp_roots, vec![dir.join("mail-tmp")]);
        assert_eq!(cfg.fixture_root.as_deref(), Some(dir.as_path()));
        assert!(dir.join("work").is_dir() && dir.join("mail-tmp").is_dir());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn start_restores_untitled_docs_from_data_dir() {
        use bitgeul_core::protocol::{EditCmd, TextPos};
        let base = std::env::temp_dir().join(format!("bitgeul-devboot-{}", std::process::id()));
        let (fix, data) = (base.join("fix"), base.join("data"));
        let cfg = || {
            let mut c = make_config(fix.clone());
            c.data_dir = data.clone();
            c
        };
        let first = Core::with_config(cfg());
        let s = first.docs.new_doc(bitgeul_core::protocol::DocFormat::Hwpx).unwrap();
        first.docs.wait_settled(&s.doc_id, std::time::Duration::from_secs(30)).unwrap();
        let at = TextPos { section: 0, para: 0, offset: 0, cell: vec![] };
        first.docs.edit(&s.doc_id, vec![EditCmd::InsertText { at, text: "남음".into() }]).unwrap();
        assert!(first.docs.flush_all(std::time::Duration::from_secs(30)));
        drop(first);
        // 다시 시작: 같은 자료 폴더면 되살아 있고, 다른 자료 폴더면 비어 있다.
        let second = make_core_from(cfg());
        let list = second.docs.list();
        assert_eq!(list.len(), 1, "{list:?}");
        assert_eq!(list[0].name, "새 문서 1");
        let mut other = cfg();
        other.data_dir = base.join("other-data");
        assert!(make_core_from(other).docs.list().is_empty());
        let _ = std::fs::remove_dir_all(&base);
    }

    fn req<'a>(host: Option<&'a str>, origin: Option<&'a str>, method: &'a str, url: &'a str, body: &'a str) -> Req<'a> {
        Req { method, url, host, origin, body }
    }

    #[test]
    fn route_rejects_bad_host() {
        let c = core();
        for host in [None, Some("evil.com"), Some("127.0.0.1.evil.com:8787"), Some("127.0.0.1:1")] {
            let r = route(&c, 8787, &req(host, None, "POST", "/cmd/app_info", "null"));
            assert_eq!(r.status, 403, "{host:?}");
            assert!(r.allow_origin.is_none());
        }
    }

    #[test]
    fn route_rejects_foreign_origin_without_cors_headers() {
        let c = core();
        let r = route(
            &c,
            8787,
            &req(Some("127.0.0.1:8787"), Some("https://evil.com"), "POST", "/cmd/app_info", "null"),
        );
        assert_eq!(r.status, 403);
        assert!(r.allow_origin.is_none());
        // 사전 요청도 마찬가지.
        let r = route(
            &c,
            8787,
            &req(Some("127.0.0.1:8787"), Some("https://evil.com"), "OPTIONS", "/cmd/app_info", ""),
        );
        assert_eq!(r.status, 403);
        assert!(r.allow_origin.is_none());
    }

    #[test]
    fn route_allows_local_origin() {
        let c = core();
        let r = route(
            &c,
            8787,
            &req(Some("127.0.0.1:8787"), Some("http://127.0.0.1:5173"), "POST", "/cmd/app_info", "null"),
        );
        assert_eq!(r.status, 200);
        assert_eq!(r.allow_origin.as_deref(), Some("http://127.0.0.1:5173"));
        assert_eq!(serde_json::from_str::<serde_json::Value>(&r.body).unwrap()["name"], "빛글");
        let r = route(
            &c,
            8787,
            &req(Some("localhost:8787"), Some("http://localhost:5173"), "OPTIONS", "/cmd/page_svg", ""),
        );
        assert_eq!(r.status, 204);
        assert_eq!(r.allow_origin.as_deref(), Some("http://localhost:5173"));
    }

    #[test]
    fn route_error_shape_and_statuses() {
        let c = core();
        let host = Some("127.0.0.1:8787");
        let r = route(&c, 8787, &req(host, None, "POST", "/cmd/nope", "null"));
        assert_eq!(r.status, 400);
        let v: serde_json::Value = serde_json::from_str(&r.body).unwrap();
        assert_eq!(v["error"]["code"], "UNKNOWN_COMMAND");
        assert!(r.allow_origin.is_none());
        // 깨진 JSON 본문 → BAD_ARGS.
        let r = route(&c, 8787, &req(host, None, "POST", "/cmd/doc_status", "{not json"));
        assert_eq!(r.status, 400);
        assert_eq!(
            serde_json::from_str::<serde_json::Value>(&r.body).unwrap()["error"]["code"],
            "BAD_ARGS"
        );
        // 빈 본문은 인자 없음.
        let r = route(&c, 8787, &req(host, None, "POST", "/cmd/doc_list", ""));
        assert_eq!(r.status, 200);
        assert_eq!(r.body, "[]");
        // 폴더 밖 → FORBIDDEN.
        let r = route(&c, 8787, &req(host, None, "POST", "/cmd/doc_open_path", r#"{"path":"../../etc/passwd"}"#));
        assert_eq!(r.status, 400);
        assert_eq!(
            serde_json::from_str::<serde_json::Value>(&r.body).unwrap()["error"]["code"],
            "FORBIDDEN"
        );
        // 다른 길·방법.
        assert_eq!(route(&c, 8787, &req(host, None, "GET", "/cmd/app_info", "")).status, 404);
        assert_eq!(route(&c, 8787, &req(host, None, "POST", "/other", "")).status, 404);
    }

    #[test]
    fn body_limit_fits_largest_picture_base64() {
        // 20MB 그림의 base64는 약 26.7MB. JSON 껍데기까지 실어도 상한 안이어야 한다.
        let b64 = (bitgeul_core::protocol::PICTURE_MAX_BYTES as u64).div_ceil(3) * 4;
        assert!(MAX_BODY > b64 + 1024);
        let c = core();
        let r = route(
            &c,
            8787,
            &req(Some("127.0.0.1:8787"), None, "POST", "/cmd/pic_put", r#"{"docId":"d9","dataB64":""}"#),
        );
        assert_eq!(r.status, 400);
        assert_eq!(serde_json::from_str::<serde_json::Value>(&r.body).unwrap()["error"]["code"], "UNKNOWN_DOC");
    }
}
