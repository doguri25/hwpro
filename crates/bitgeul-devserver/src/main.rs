//! 브라우저에서 화면을 시험하기 위한 개발용 서버. 127.0.0.1에서만 듣는다.
//! POST /cmd/<이름>  (본문: JSON 인자)  ->  JSON 결과 또는 {"error": "..."}

use tiny_http::{Header, Method, Request, Response, Server};

fn origin_allowed(origin: &str) -> bool {
    let rest = origin
        .strip_prefix("http://")
        .or_else(|| origin.strip_prefix("https://"));
    match rest {
        Some(host) => {
            let h = host.split(':').next().unwrap_or("");
            h == "localhost" || h == "127.0.0.1"
        }
        None => false,
    }
}

fn header(name: &str, value: &str) -> Header {
    Header::from_bytes(name.as_bytes(), value.as_bytes()).unwrap()
}

fn handle(mut req: Request) {
    let origin = req
        .headers()
        .iter()
        .find(|h| h.field.equiv("Origin"))
        .map(|h| h.value.as_str().to_string());
    let cors_ok = origin.as_deref().map(origin_allowed).unwrap_or(false);

    let (status, body) = if *req.method() == Method::Options {
        (204, String::new())
    } else if *req.method() == Method::Post && req.url().starts_with("/cmd/") {
        let name = req.url()["/cmd/".len()..].to_string();
        let mut raw = String::new();
        let _ = req.as_reader().read_to_string(&mut raw);
        let args = if raw.trim().is_empty() {
            serde_json::Value::Null
        } else {
            serde_json::from_str(&raw).unwrap_or(serde_json::Value::Null)
        };
        match bitgeul_core::commands::dispatch(&name, args) {
            Ok(v) => (200, v.to_string()),
            Err(e) => (400, serde_json::json!({ "error": e }).to_string()),
        }
    } else {
        (404, serde_json::json!({ "error": "not found" }).to_string())
    };

    let mut resp = Response::from_string(body)
        .with_status_code(status)
        .with_header(header("Content-Type", "application/json; charset=utf-8"));
    if cors_ok {
        let o = origin.unwrap();
        resp = resp
            .with_header(header("Access-Control-Allow-Origin", &o))
            .with_header(header("Access-Control-Allow-Methods", "POST, OPTIONS"))
            .with_header(header("Access-Control-Allow-Headers", "Content-Type"))
            .with_header(header("Vary", "Origin"));
    }
    let _ = req.respond(resp);
}

fn main() {
    let port = std::env::var("BITGEUL_DEV_PORT").unwrap_or_else(|_| "8787".into());
    let addr = format!("127.0.0.1:{port}");
    let server = Server::http(&addr).expect("포트를 열 수 없습니다");
    println!("bitgeul-devserver: http://{addr}");
    for req in server.incoming_requests() {
        handle(req);
    }
}

#[cfg(test)]
mod tests {
    use super::origin_allowed;

    #[test]
    fn cors_only_localhost() {
        assert!(origin_allowed("http://localhost:5173"));
        assert!(origin_allowed("http://127.0.0.1:4173"));
        assert!(!origin_allowed("https://example.com"));
        assert!(!origin_allowed("http://localhost.evil.com"));
    }
}
