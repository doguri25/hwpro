//! 네트워크로 나가는 유일한 문(첫 바퀴 D2).
//!
//! 빛글은 네트워크로 거의 나가지 않는다. 예외는 "사용자가 시킨 AI 요청"과 "음성 모델 내려받기" 둘뿐이고,
//! 둘 다 이 모듈의 [`send`]만 거친다. 다른 모듈이 HTTP 클라이언트(ureq)를 직접 부르면 `clippy.toml`의
//! `disallowed-methods`·`disallowed-types`가 막는다(이 파일만 아래 `allow`로 푼다).
//! AI 요청 모양은 공식 SDK(`anthropic`, 기본 기능 끔)가 만들지만, 그 SDK에는 자체 전송이 없어 실제 연결은 여기서만 한다.
//!
//! 정한 것:
//! - **허용 목록은 호스트 이름 정확히 일치.** `https://<허용 호스트>/…`만 받는다. 접미 일치(`x.api.anthropic.com`),
//!   IP 주소, 사용자 정보(`user@`), 포트 적기(`:443` 포함), `http://`, 끝 점(`api.anthropic.com.`)은 모두 거절한다.
//!   시험의 가짜 서버만 `testkit` 기능에서 `http://127.0.0.1:<포트>` 하나를 더 받는다.
//!   거절은 **연결 전에** 한다(소켓을 만들지 않는다).
//! - **넘겨받기(redirect)는 따라가지 않는다.** 3xx 응답은 그대로 돌려주고 부르는 쪽이 실패로 본다
//!   (AI 요청에서는 SDK의 넘겨받기도 0회로 끈다). 따라가면 허용 목록 밖으로 나갈 수 있기 때문이다.
//! - **시스템 프록시 환경 변수(`HTTPS_PROXY`·`ALL_PROXY`·`HTTP_PROXY`, `NO_PROXY`)는 따른다.** 회사망처럼 프록시를
//!   거쳐야만 밖으로 나가는 사용자 환경 설정이고, 프록시에게는 허용 목록 안의 주소로만 연결을 부탁하므로
//!   허용 목록의 뜻에 어긋나지 않는다. 시험의 127.0.0.1 주소는 프록시를 거치지 않는다.
//! - **응답 크기 한도**(기본 4MiB)와 **전체 시간 제한**(부르는 쪽이 준다)을 둔다.
//! - TLS 뿌리 인증서는 ureq 기본(webpki-roots: Mozilla 목록을 크레이트에 넣어 둔 것)이다. 운영체제 인증서 저장소는
//!   읽지 않는다 — 회사망이 TLS를 가로채는 환경에서는 연결되지 않는다(두 번째 바퀴에서 볼 일).
//! - 오류([`NetError`])에는 주소·머리·몸 같은 내용을 싣지 않는다(키가 새어 나갈 틈을 없앤다).
#![allow(clippy::disallowed_methods, clippy::disallowed_types)]

use std::time::Duration;

pub use ureq::http;

/// Claude API 호스트.
pub const AI_HOST: &str = "api.anthropic.com";
/// 음성 모델을 받는 호스트. G3: 주소와 SHA-256을 직접 확인하기 전에는 비워 둔다(E2가 채운다).
pub const MODEL_HOST: Option<&str> = None;
/// 응답 몸 크기 기본 한도.
pub const DEFAULT_MAX_BYTES: u64 = 4 * 1024 * 1024;

/// 네트워크 실패. 내용(주소·머리·몸)을 싣지 않는다.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NetError {
    /// 허용 목록 밖 주소. 연결하지 않았다.
    Forbidden,
    /// 연결하지 못했다(이름 풀이·연결 거절·TLS·프록시 실패 등).
    Offline,
    /// 시간 제한을 넘겼다.
    Timeout,
    /// 응답이 크기 한도를 넘었다.
    TooLarge,
    /// 그 밖의 전송 실패(연결 뒤 끊김, 잘못된 응답 등).
    Failed,
}

impl std::fmt::Display for NetError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let s = match self {
            NetError::Forbidden => "허용 목록 밖 주소",
            NetError::Offline => "연결할 수 없음",
            NetError::Timeout => "시간 초과",
            NetError::TooLarge => "응답이 너무 큼",
            NetError::Failed => "전송 실패",
        };
        f.write_str(s)
    }
}

impl std::error::Error for NetError {}

/// 어디로 나갈 수 있는가.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NetPolicy {
    hosts: Vec<&'static str>,
    /// 시험용 가짜 서버 `127.0.0.1:<포트>`(testkit에서만 생긴다).
    test_authority: Option<String>,
}

/// 검사를 통과한 주소가 어디로 가는가.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Route {
    /// 허용 목록의 공개 호스트(https).
    Public,
    /// 시험용 가짜 서버(http, 127.0.0.1).
    Loopback,
}

impl NetPolicy {
    /// 앱의 허용 목록: Claude API와 (정해졌다면) 음성 모델 받는 곳.
    pub fn app() -> Self {
        let mut hosts = vec![AI_HOST];
        if let Some(h) = MODEL_HOST {
            hosts.push(h);
        }
        NetPolicy { hosts, test_authority: None }
    }

    /// 허용 목록의 호스트들.
    pub fn hosts(&self) -> &[&'static str] {
        &self.hosts
    }

    /// 앱 허용 목록에 시험용 가짜 서버 하나를 더한다. `base`는 `http://127.0.0.1:<포트>`(끝 `/`는 있어도 된다)만 받고,
    /// 다른 꼴이면 `None`.
    #[cfg(feature = "testkit")]
    pub fn with_test_base(base: &str) -> Option<Self> {
        let rest = base.strip_prefix("http://127.0.0.1:")?;
        let port = rest.strip_suffix('/').unwrap_or(rest);
        if port.is_empty() || port.len() > 5 || !port.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        let port: u16 = port.parse().ok()?;
        if port == 0 {
            return None;
        }
        let mut p = NetPolicy::app();
        p.test_authority = Some(format!("127.0.0.1:{port}"));
        Some(p)
    }

    /// 주소가 허용 목록 안인지 본다. 연결은 하지 않는다.
    pub fn check(&self, url: &str) -> Result<(), NetError> {
        self.route(url).map(|_| ())
    }

    fn route(&self, url: &str) -> Result<Route, NetError> {
        // 공백·제어 글자·역빗금·비 ASCII는 파서마다 다르게 읽힐 수 있어 통째로 거절한다.
        if url.is_empty() || url.len() > 8192 || !url.bytes().all(|b| b.is_ascii_graphic()) || url.contains('\\')
        {
            return Err(NetError::Forbidden);
        }
        let (route, rest) = if let Some(rest) = url.strip_prefix("https://") {
            (Route::Public, rest)
        } else if let Some(rest) = url.strip_prefix("http://") {
            (Route::Loopback, rest)
        } else {
            return Err(NetError::Forbidden);
        };
        let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
        let authority = &rest[..end];
        let ok = match route {
            // 공개 호스트: 사용자 정보·포트 없이 이름이 정확히 같아야 한다.
            Route::Public => {
                !authority.contains(['@', ':', '%', '[', ']']) && self.hosts.contains(&authority)
            }
            Route::Loopback => self.test_authority.as_deref() == Some(authority),
        };
        if !ok {
            return Err(NetError::Forbidden);
        }
        // 두 번째 확인: HTTP 라이브러리가 읽는 방식(http::Uri)으로도 같은 곳인지 본다(파서 차이를 막는다).
        let uri: http::Uri = url.parse().map_err(|_| NetError::Forbidden)?;
        let same = match route {
            Route::Public => {
                uri.scheme_str() == Some("https")
                    && uri.port().is_none()
                    && uri.host().is_some_and(|h| self.hosts.contains(&h))
            }
            Route::Loopback => {
                uri.scheme_str() == Some("http")
                    && uri.authority().map(|a| a.as_str()) == self.test_authority.as_deref()
            }
        };
        if same {
            Ok(route)
        } else {
            Err(NetError::Forbidden)
        }
    }
}

/// 요청 하나의 한도.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Limits {
    /// 연결부터 응답 몸을 다 읽을 때까지의 전체 시간.
    pub timeout: Duration,
    /// 응답 몸 크기 한도(바이트).
    pub max_bytes: u64,
}

/// 요청 하나를 보낸다. 허용 목록 밖이면 연결 전에 `Forbidden`.
/// 오류 상태(4xx·5xx)와 3xx도 응답으로 돌려준다(넘겨받기를 따라가지 않는다).
pub fn send(
    policy: &NetPolicy,
    req: http::Request<Vec<u8>>,
    limits: Limits,
) -> Result<http::Response<Vec<u8>>, NetError> {
    let url = req.uri().to_string();
    let route = policy.route(&url)?;
    let loopback = route == Route::Loopback;
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .max_redirects(0)
        .max_redirects_will_error(false)
        .save_redirect_history(false)
        .http_status_as_error(false)
        .https_only(!loopback)
        // 시험 서버(127.0.0.1)는 프록시를 거치지 않는다. 공개 호스트는 사용자의 프록시 설정을 따른다(맨 위 주석).
        .proxy(if loopback { None } else { ureq::Proxy::try_from_env() })
        .timeout_global(Some(limits.timeout))
        .build()
        .into();
    let resp = agent.run(req).map_err(map_err)?;
    let (parts, mut body) = resp.into_parts();
    let bytes = body.with_config().limit(limits.max_bytes).read_to_vec().map_err(map_err)?;
    Ok(http::Response::from_parts(parts, bytes))
}

/// JSON 몸을 POST로 보내고 (상태, 몸)을 받는다. 머리는 부르는 쪽이 준다.
pub fn post_json(
    policy: &NetPolicy,
    url: &str,
    headers: &[(&str, &str)],
    body: Vec<u8>,
    limits: Limits,
) -> Result<(u16, Vec<u8>), NetError> {
    policy.check(url)?;
    let mut b = http::Request::builder().method("POST").uri(url).header("content-type", "application/json");
    for (k, v) in headers {
        b = b.header(*k, *v);
    }
    let req = b.body(body).map_err(|_| NetError::Failed)?;
    let resp = send(policy, req, limits)?;
    Ok((resp.status().as_u16(), resp.into_body()))
}

fn map_err(e: ureq::Error) -> NetError {
    use std::io::ErrorKind;
    match e {
        ureq::Error::Timeout(_) => NetError::Timeout,
        ureq::Error::BodyExceedsLimit(_) => NetError::TooLarge,
        ureq::Error::HostNotFound
        | ureq::Error::ConnectionFailed
        | ureq::Error::ConnectProxyFailed(_)
        | ureq::Error::InvalidProxyUrl
        | ureq::Error::Tls(_)
        | ureq::Error::Rustls(_) => NetError::Offline,
        ureq::Error::Io(io) => match io.kind() {
            ErrorKind::TimedOut | ErrorKind::WouldBlock => NetError::Timeout,
            ErrorKind::ConnectionRefused
            | ErrorKind::NotFound
            | ErrorKind::AddrNotAvailable
            | ErrorKind::HostUnreachable
            | ErrorKind::NetworkUnreachable
            | ErrorKind::NetworkDown => NetError::Offline,
            _ => NetError::Failed,
        },
        _ => NetError::Failed,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn app_allows_exact_https_host_only() {
        let p = NetPolicy::app();
        assert_eq!(p.check("https://api.anthropic.com/v1/messages"), Ok(()));
        assert_eq!(p.check("https://api.anthropic.com"), Ok(()));
        for bad in [
            "http://api.anthropic.com/v1/messages",
            "https://api.anthropic.com:443/v1/messages",
            "https://api.anthropic.com:8443/",
            "https://evil.api.anthropic.com/",
            "https://api.anthropic.com.evil.com/",
            "https://api.anthropic.com./",
            "https://user@api.anthropic.com/",
            "https://api.anthropic.com@evil.com/",
            "https://evil.com/?h=api.anthropic.com",
            "https://evil.com#api.anthropic.com",
            "https://API.ANTHROPIC.COM/",
            "https://160.79.104.10/",
            "https://[::1]/",
            "https://api.anthropic.com\\@evil.com/",
            "https://api.anthropic.com /",
            "https://api%2eanthropic.com/",
            "ftp://api.anthropic.com/",
            "http://127.0.0.1:8080/",
            "",
        ] {
            assert_eq!(p.check(bad), Err(NetError::Forbidden), "{bad}");
        }
    }

    #[cfg(feature = "testkit")]
    #[test]
    fn test_base_is_loopback_port_only() {
        let p = NetPolicy::with_test_base("http://127.0.0.1:4321").unwrap();
        assert_eq!(p.check("http://127.0.0.1:4321/v1/messages"), Ok(()));
        assert_eq!(p.check("https://api.anthropic.com/v1/messages"), Ok(()));
        assert_eq!(p.check("http://127.0.0.1:4322/v1/messages"), Err(NetError::Forbidden));
        assert_eq!(p.check("http://localhost:4321/"), Err(NetError::Forbidden));
        assert_eq!(p.check("https://127.0.0.1:4321/"), Err(NetError::Forbidden));
        for bad in
            ["http://10.0.0.1:80", "http://127.0.0.1", "https://127.0.0.1:1", "http://127.0.0.1:0", "http://127.0.0.1:99999"]
        {
            assert!(NetPolicy::with_test_base(bad).is_none(), "{bad}");
        }
    }
}
