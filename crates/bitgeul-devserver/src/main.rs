//! 브라우저에서 화면을 시험하기 위한 개발용 서버(개발 전용). 127.0.0.1에서만 듣는다.
//! POST /cmd/<이름>  (본문: JSON 인자)  ->  200 + JSON 결과, 또는 400 + {"error": CmdError}
//!
//! - `Host` 머리가 `127.0.0.1:<포트>`나 `localhost:<포트>`가 아니면 403(DNS 되묶기 방어).
//! - `Origin`이 있으면 localhost·127.0.0.1만 받는다. 다른 출처는 CORS 머리 없이 403(요청도 실행하지 않는다).
//! - `doc_open_path`는 `BITGEUL_FIXTURE_DIR`(없으면 `target/fixtures`에 시험 문서를 만들어 쓴다) 안의 파일만 연다.
//! - 요청마다 스레드를 쓰고, 핵심부 상태(`Core`)는 `Arc`로 나눈다.

use std::io::Read;
use std::path::PathBuf;
use std::sync::Arc;

use bitgeul_core::commands::{dispatch, Core};
use bitgeul_core::protocol::{CmdError, ErrorCode};
use serde_json::Value;
use tiny_http::{Header, Request, Response, Server};

/// 요청 본문 상한. 명령 인자는 작다.
const MAX_BODY: u64 = 1024 * 1024;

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

/// 요청에서 라우팅에 필요한 것만 뽑은 모양(시험하기 쉽게 tiny_http와 떼어 둔다).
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

fn header(name: &str, value: &str) -> Header {
    Header::from_bytes(name.as_bytes(), value.as_bytes()).unwrap()
}

fn handle(core: &Core, port: u16, mut req: Request) {
    let find = |req: &Request, name: &'static str| {
        req.headers().iter().find(|h| h.field.equiv(name)).map(|h| h.value.as_str().to_string())
    };
    let host = find(&req, "Host");
    let origin = find(&req, "Origin");
    let method = req.method().as_str().to_string();
    let url = req.url().to_string();
    let mut raw = String::new();
    // 본문은 상한까지만 읽는다. UTF-8이 아니면 읽기가 실패해 빈 본문이 된다(인자 오류로 이어진다).
    if req.as_reader().take(MAX_BODY).read_to_string(&mut raw).is_err() {
        raw = "\u{0}".into();
    }
    let reply = route(
        core,
        port,
        &Req { method: &method, url: &url, host: host.as_deref(), origin: origin.as_deref(), body: &raw },
    );
    let mut resp = Response::from_string(reply.body)
        .with_status_code(reply.status)
        .with_header(header("Content-Type", "application/json; charset=utf-8"));
    if let Some(o) = reply.allow_origin {
        resp = resp
            .with_header(header("Access-Control-Allow-Origin", &o))
            .with_header(header("Access-Control-Allow-Methods", "POST, OPTIONS"))
            .with_header(header("Access-Control-Allow-Headers", "Content-Type"))
            .with_header(header("Vary", "Origin"));
    }
    let _ = req.respond(resp);
}

/// 시험 문서 폴더. 환경 변수가 있으면 그것, 없으면 작업 공간의 `target/fixtures`에 만들어 쓴다.
fn fixture_dir() -> PathBuf {
    if let Some(dir) = std::env::var_os("BITGEUL_FIXTURE_DIR") {
        return PathBuf::from(dir);
    }
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/fixtures");
    bitgeul_core::testkit::write_fixture_dir(&dir).expect("시험 문서 폴더를 만들 수 없습니다");
    dir
}

fn main() {
    // 스레드를 만들기 전에(조판이 사용자 환경에 따라 바뀌지 않게).
    bitgeul_core::env::scrub_rhwp_env();
    let port: u16 =
        std::env::var("BITGEUL_DEV_PORT").ok().and_then(|p| p.parse().ok()).unwrap_or(8787);
    let addr = format!("127.0.0.1:{port}");
    let server = Server::http(&addr).expect("포트를 열 수 없습니다");
    let dir = fixture_dir();
    let core = Arc::new(Core::with_fixture_root(dir.clone()));
    println!("bitgeul-devserver: http://{addr} (문서 폴더: {})", dir.display());
    for req in server.incoming_requests() {
        let core = core.clone();
        std::thread::spawn(move || handle(&core, port, req));
    }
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

    fn core() -> Core {
        Core::with_fixture_root(PathBuf::from("/nonexistent-bitgeul-root"))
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
}
