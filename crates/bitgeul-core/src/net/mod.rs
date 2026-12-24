//! 네트워크로 나가는 유일한 문(첫 바퀴 D2).
//!
//! 빛글은 네트워크로 거의 나가지 않는다. 예외는 "사용자가 시킨 AI 요청", "음성 모델 내려받기", "새 버전 확인과 받기"
//! 셋뿐이고, 모두 이 모듈의 [`send`]·[`get_to_file`]만 거친다. 다른 모듈이 HTTP 클라이언트(ureq)를 직접 부르면 `clippy.toml`의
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
//!   예외: 음성 모델과 새 버전 받기([`get_to_file`])는 공개 저장소가 내려받는 곳으로 넘겨 보내므로 **직접** 따라가되
//!   최대 3번, 매번 새 주소를 허용 목록으로 다시 본다(라이브러리의 자동 따라가기는 여전히 끈다).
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
/// 음성 모델을 받는 호스트. G3: 주소와 SHA-256을 직접 확인하기 전에는 비워 둔다.
/// E2: 모델 내려받기는 이 상수가 아니라 `stt::model::MODEL`의 `hosts`(넘겨 보내는 호스트까지)로 [`NetPolicy::for_hosts`]를
/// 만들어 쓴다(AI 요청의 허용 목록과 섞지 않는다). 그래서 이 상수는 `None`으로 둔다.
pub const MODEL_HOST: Option<&str> = None;
/// 응답 몸 크기 기본 한도.
pub const DEFAULT_MAX_BYTES: u64 = 4 * 1024 * 1024;

/// 네트워크 실패. 내용(주소·머리·몸)을 싣지 않는다.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NetError {
    /// 허용 목록 밖 주소. 연결하지 않았다.
    Forbidden,
    /// 연결하지 못했다(이름 풀이·연결 거절·TLS·프록시 실패, 연결 한도를 넘김 등).
    Offline,
    /// 시간 제한을 넘겼다.
    Timeout,
    /// 응답이 크기 한도를 넘었다.
    TooLarge,
    /// 그 밖의 전송 실패(연결 뒤 끊김, 잘못된 응답 등).
    Failed,
    /// 이어 받기를 서버가 받아 주지 않았다(200·416, 맞지 않는 `Content-Range`). 아무것도 쓰지 않았다([`get_to_file`]).
    NoResume,
    /// 받은 것을 쓰지 못했다(디스크가 가득 참 따위, [`get_to_file`]).
    Sink,
    /// 넘겨 보내기가 [`MAX_REDIRECTS`]번을 넘었다([`get_to_file`]).
    Redirects,
}

impl std::fmt::Display for NetError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let s = match self {
            NetError::Forbidden => "허용 목록 밖 주소",
            NetError::Offline => "연결할 수 없음",
            NetError::Timeout => "시간 초과",
            NetError::TooLarge => "응답이 너무 큼",
            NetError::Failed => "전송 실패",
            NetError::NoResume => "이어 받을 수 없음",
            NetError::Sink => "받은 것을 쓸 수 없음",
            NetError::Redirects => "넘겨 보내기가 너무 많음",
        };
        f.write_str(s)
    }
}

impl std::error::Error for NetError {}

/// 어디로 나갈 수 있는가.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NetPolicy {
    hosts: Vec<&'static str>,
    /// 넘겨 보내기(redirect)로 간 주소에만 더 받는 호스트 끝(`.hf.co` 꼴, [`get_to_file`]만 쓴다). 처음 주소에는 쓰지 않는다.
    redirect_suffixes: Vec<&'static str>,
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
        NetPolicy { hosts, redirect_suffixes: Vec::new(), test_authority: None }
    }

    /// 정해 준 호스트들만 여는 허용 목록(음성 모델 내려받기: `stt::model::ModelSpec.hosts`, 첫 바퀴 E2).
    /// 빈 목록이면 아무 데도 나가지 않는다.
    pub fn for_hosts(hosts: &[&'static str]) -> Self {
        NetPolicy { hosts: hosts.to_vec(), redirect_suffixes: Vec::new(), test_authority: None }
    }

    /// 넘겨 보내기로 간 주소에 한해 호스트가 `suffix`(예: `.hf.co`)로 끝나도 받는다(음성 모델 내려받기, 조율자 결정).
    /// `suffix`는 `.`으로 시작해야 하고, 앞에 붙는 이름은 소문자·숫자·`-`로 된 낱말들이어야 한다([`host_matches_suffix`]).
    pub fn with_redirect_suffixes(mut self, suffixes: &[&'static str]) -> Self {
        self.redirect_suffixes = suffixes.iter().copied().filter(|s| s.starts_with('.') && s.len() > 1).collect();
        self
    }

    /// 허용 목록의 호스트들.
    pub fn hosts(&self) -> &[&'static str] {
        &self.hosts
    }

    /// 이 허용 목록에 시험용 가짜 서버 하나를 더한다(꼴은 [`NetPolicy::with_test_base`]와 같다).
    #[cfg(feature = "testkit")]
    pub fn plus_test_base(self, base: &str) -> Option<Self> {
        let mut p = NetPolicy::with_test_base(base)?;
        p.hosts = self.hosts;
        p.redirect_suffixes = self.redirect_suffixes;
        Some(p)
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
        self.route_with(url, false)
    }

    /// 넘겨 보내기로 간 주소: 정확한 허용 호스트에 더해 `redirect_suffixes`로 끝나는 https 호스트도 받는다.
    fn route_redirect(&self, url: &str) -> Result<Route, NetError> {
        self.route_with(url, true)
    }

    fn host_ok(&self, host: &str, redirected: bool) -> bool {
        self.hosts.contains(&host)
            || (redirected && self.redirect_suffixes.iter().any(|sfx| host_matches_suffix(host, sfx)))
    }

    fn route_with(&self, url: &str, redirected: bool) -> Result<Route, NetError> {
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
                !authority.contains(['@', ':', '%', '[', ']']) && self.host_ok(authority, redirected)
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
                    && uri.host().is_some_and(|h| self.host_ok(h, redirected))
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

/// `send`가 이름을 푸는 데와, 연결(프록시·TLS 악수까지)하는 데 각각 기다리는 한도. 막힌 망에서 답을 기다리는 긴 한도까지 붙들리지 않게 한다.
const CONNECT_TIMEOUT: Duration = Duration::from_secs(15);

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
        .timeout_resolve(Some(CONNECT_TIMEOUT))
        .timeout_connect(Some(CONNECT_TIMEOUT))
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

/// 큰 파일 받기(`get_to_file`)의 한도.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FetchLimits {
    /// 몸 크기 한도(바이트). 넘으면 끊고 `TooLarge`.
    pub max_bytes: u64,
    /// 연결(이름 풀이·TCP·TLS) 한도.
    pub connect_timeout: Duration,
    /// 읽기 한 번이 기다리는 한도(이만큼 아무것도 오지 않으면 멈춘 것으로 보고 `Timeout`).
    pub stall_timeout: Duration,
}

/// 넘겨 보내기(redirect)를 따라가는 최대 횟수(`get_to_file`만).
pub const MAX_REDIRECTS: u32 = 3;

/// 주소 하나를 GET으로 받아 `dst`에 쓴다(음성 모델 내려받기, 첫 바퀴 E2). 받은 바이트 수를 돌려준다.
///
/// - 허용 목록 밖이면 연결 전에 `Forbidden`.
/// - 넘겨 보내기(301·302·303·307·308)는 **직접** 따라가되 최대 [`MAX_REDIRECTS`]번이고, 매번 새 주소를 허용 목록으로
///   다시 본다(목록 밖이면 그 주소로 연결하기 전에 `Forbidden`). 그보다 많으면 `Redirects`.
/// - `from`이 0이면 처음부터 받는다. 200이 아니면 `Failed`.
/// - `from`이 0보다 크면 이어 받는다(`dst`는 `from`째 바이트부터 쓴다). 넘겨 보낸 주소까지 요청마다 `Range: bytes=from-`를
///   싣고, 이때 `max_bytes`는 파일 전체의 크기다. 206이고 `Content-Range`가 정확히 `bytes from-(전체-1)/전체`일 때만
///   쓴다. 200·416이나 다른 `Content-Range`는 아무것도 쓰지 않고 `NoResume`(부르는 쪽이 처음부터 다시 받는다).
/// - 몸이 `max_bytes`를 넘으면(이미 받은 것까지 더해, 알린 길이든 실제 길이든) 끊고 `TooLarge`.
/// - `progress(받은 바이트, from 포함)`가 `false`를 주면 그만두고 `Failed`(부르는 쪽이 그만두기 깃발로 가른다).
/// - `dst`에 쓰지 못하면 `Sink`. 오류에는 주소를 싣지 않는다.
pub fn get_to_file(
    policy: &NetPolicy,
    url: &str,
    dst: &mut dyn std::io::Write,
    from: u64,
    limits: FetchLimits,
    progress: &mut dyn FnMut(u64) -> bool,
) -> Result<u64, NetError> {
    // 이미 다 받았거나 더 받았으면 이어 받을 것이 없다.
    let left = match limits.max_bytes.checked_sub(from) {
        Some(n) if from == 0 || n > 0 => n,
        _ => return Err(NetError::NoResume),
    };
    let mut cur = url.to_string();
    let mut hops = 0u32;
    loop {
        // 처음 주소는 정확한 허용 호스트만, 넘겨 보낸 주소는 호스트 끝 규칙까지.
        let route = if hops == 0 { policy.route(&cur)? } else { policy.route_redirect(&cur)? };
        let loopback = route == Route::Loopback;
        // 요청마다 새 에이전트·새 머리: 쿠키·인증 머리·사용자 정보를 싣지 않는다(ureq 쿠키 기능은 꺼져 있다).
        let agent: ureq::Agent = ureq::Agent::config_builder()
            .max_redirects(0)
            .max_redirects_will_error(false)
            .save_redirect_history(false)
            .http_status_as_error(false)
            .https_only(!loopback)
            .proxy(if loopback { None } else { ureq::Proxy::try_from_env() })
            .timeout_resolve(Some(limits.connect_timeout))
            .timeout_connect(Some(limits.connect_timeout))
            .timeout_per_read(Some(limits.stall_timeout))
            .timeout_per_write(Some(limits.stall_timeout))
            .build()
            .into();
        let mut req = http::Request::builder().method("GET").uri(cur.as_str());
        if from > 0 {
            req = req.header(http::header::RANGE, format!("bytes={from}-"));
        }
        let req = req.body(()).map_err(|_| NetError::Failed)?;
        let resp = agent.run(req).map_err(map_err)?;
        let status = resp.status().as_u16();
        if matches!(status, 301 | 302 | 303 | 307 | 308) {
            if hops >= MAX_REDIRECTS {
                return Err(NetError::Redirects);
            }
            hops += 1;
            let loc = resp
                .headers()
                .get(http::header::LOCATION)
                .and_then(|v| v.to_str().ok())
                .ok_or(NetError::Failed)?;
            cur = resolve_location(&cur, loc).ok_or(NetError::Forbidden)?;
            continue;
        }
        match status {
            200 if from == 0 => {}
            206 if from > 0 => {
                let range = resp.headers().get(http::header::CONTENT_RANGE).and_then(|v| v.to_str().ok());
                let want = format!("bytes {from}-{}/{}", limits.max_bytes - 1, limits.max_bytes);
                if range != Some(want.as_str()) {
                    return Err(NetError::NoResume);
                }
            }
            200 | 416 if from > 0 => return Err(NetError::NoResume),
            _ => return Err(NetError::Failed),
        }
        let declared = resp
            .headers()
            .get(http::header::CONTENT_LENGTH)
            .and_then(|v| v.to_str().ok())
            .and_then(|s| s.parse::<u64>().ok());
        if declared.is_some_and(|n| n > left) {
            return Err(NetError::TooLarge);
        }
        let (_, mut body) = resp.into_parts();
        let mut reader = body.with_config().limit(left).reader();
        let mut buf = vec![0u8; 64 * 1024];
        let mut total: u64 = from;
        loop {
            let n = match std::io::Read::read(&mut reader, &mut buf) {
                Ok(0) => break,
                Ok(n) => n,
                Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
                Err(e) => return Err(map_err(ureq::Error::from(e))),
            };
            total += n as u64;
            if total > limits.max_bytes {
                return Err(NetError::TooLarge);
            }
            dst.write_all(&buf[..n]).map_err(|_| NetError::Sink)?;
            if !progress(total) {
                return Err(NetError::Failed);
            }
        }
        return Ok(total);
    }
}

/// 호스트가 `suffix`(`.`으로 시작, 예: `.hf.co`)로 끝나고 그 앞이 비지 않은 올바른 이름(소문자·숫자·`-`, 낱말 끝에 `-` 없음)인가.
/// `us.aws.cdn.hf.co` 받음, `hf.co`·`evil-hf.co`·`xhf.co`·`hf.co.evil.com`·`.hf.co` 거절.
pub fn host_matches_suffix(host: &str, suffix: &str) -> bool {
    if !suffix.starts_with('.') || suffix.len() < 2 || host.len() > 253 {
        return false;
    }
    let Some(head) = host.strip_suffix(suffix) else { return false };
    !head.is_empty()
        && head.split('.').all(|l| {
            !l.is_empty()
                && l.len() <= 63
                && !l.starts_with('-')
                && !l.ends_with('-')
                && l.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
        })
}

/// 넘겨 보내기 주소를 지금 주소에 맞춰 푼다. 절대 주소(`https://…`), 스킴 생략(`//호스트/…`), 절대 경로(`/…`)만 받는다.
fn resolve_location(base: &str, loc: &str) -> Option<String> {
    if loc.starts_with("https://") || loc.starts_with("http://") {
        return Some(loc.to_string());
    }
    let (scheme, rest) = base.split_once("://")?;
    if let Some(r) = loc.strip_prefix("//") {
        return Some(format!("{scheme}://{r}"));
    }
    if loc.starts_with('/') {
        let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
        return Some(format!("{scheme}://{}{loc}", &rest[..end]));
    }
    None
}

fn map_err(e: ureq::Error) -> NetError {
    use std::io::ErrorKind;
    use ureq::Timeout::{Connect, Resolve};
    match e {
        // 닿지도 못했다: 답이 늦은 것이 아니라 연결이 없는 것이다.
        ureq::Error::Timeout(Resolve | Connect) => NetError::Offline,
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

    #[test]
    fn redirect_host_suffix_rule() {
        for ok in ["us.aws.cdn.hf.co", "cdn-lfs.hf.co", "a.b-c.hf.co"] {
            assert!(host_matches_suffix(ok, ".hf.co"), "{ok}");
        }
        for bad in ["hf.co", "evil-hf.co", "xhf.co", "hf.co.evil.com", ".hf.co", "a..hf.co", "-a.hf.co", "A.hf.co", "a_b.hf.co", ""] {
            assert!(!host_matches_suffix(bad, ".hf.co"), "{bad}");
        }
        let p = NetPolicy::for_hosts(&["huggingface.co"]).with_redirect_suffixes(&[".hf.co"]);
        // 처음 주소는 정확한 호스트만.
        assert_eq!(p.check("https://huggingface.co/x"), Ok(()));
        assert_eq!(p.check("https://us.aws.cdn.hf.co/x"), Err(NetError::Forbidden));
        // 넘겨 보낸 주소는 끝 규칙까지, 그래도 https·포트 없음·사용자 정보 없음.
        assert_eq!(p.route_redirect("https://us.aws.cdn.hf.co/x?sig=1").map(|_| ()), Ok(()));
        assert_eq!(p.route_redirect("https://huggingface.co/y").map(|_| ()), Ok(()));
        for bad in [
            "http://us.aws.cdn.hf.co/x",
            "https://us.aws.cdn.hf.co:443/x",
            "https://u@us.aws.cdn.hf.co/x",
            "https://hf.co.evil.com/x",
            "https://evil-hf.co/x",
            "https://xhf.co/x",
            "https://api.anthropic.com/v1/messages",
        ] {
            assert_eq!(p.route_redirect(bad).map(|_| ()), Err(NetError::Forbidden), "{bad}");
        }
        // AI 허용 목록에는 끝 규칙이 없다.
        assert_eq!(NetPolicy::app().route_redirect("https://us.aws.cdn.hf.co/x").map(|_| ()), Err(NetError::Forbidden));
    }

    /// 요청 하나를 받아 `reply`를 돌려주는 되돌이 서버. 돌려주는 값은 (허용 목록, 주소, 받은 요청 머리).
    #[cfg(feature = "testkit")]
    fn one_shot(reply: &'static str) -> (NetPolicy, String, std::thread::JoinHandle<String>) {
        use std::io::{Read, Write};
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", l.local_addr().unwrap());
        let policy = NetPolicy::with_test_base(&base).unwrap();
        let t = std::thread::spawn(move || {
            let (mut s, _) = l.accept().unwrap();
            let mut head = Vec::new();
            let mut b = [0u8; 1024];
            while !head.windows(4).any(|w| w == b"\r\n\r\n") {
                let n = s.read(&mut b).unwrap();
                assert!(n > 0);
                head.extend_from_slice(&b[..n]);
            }
            s.write_all(reply.as_bytes()).unwrap();
            String::from_utf8_lossy(&head).to_ascii_lowercase()
        });
        (policy, format!("{base}/x"), t)
    }

    #[cfg(feature = "testkit")]
    fn get(reply: &'static str, from: u64, max_bytes: u64, dst: &mut dyn std::io::Write) -> (Result<u64, NetError>, String) {
        let (policy, url, server) = one_shot(reply);
        let limits = FetchLimits { max_bytes, connect_timeout: Duration::from_secs(5), stall_timeout: Duration::from_secs(5) };
        let got = get_to_file(&policy, &url, dst, from, limits, &mut |_| true);
        (got, server.join().unwrap())
    }

    #[cfg(feature = "testkit")]
    #[test]
    fn resume_takes_only_the_exact_range() {
        const OK: &str = "HTTP/1.1 206 Partial Content\r\nContent-Range: bytes 4-9/10\r\nContent-Length: 6\r\n\r\nefghij";
        let mut out = Vec::new();
        let (got, head) = get(OK, 4, 10, &mut out);
        assert_eq!((got, out.as_slice()), (Ok(10), b"efghij".as_slice()));
        assert!(head.contains("range: bytes=4-\r\n"), "{head}");
        // 처음부터 받을 때는 `Range`를 싣지 않고 206은 실패다.
        let (got, head) = get(OK, 0, 10, &mut Vec::new());
        assert_eq!(got, Err(NetError::Failed));
        assert!(!head.contains("range:"), "{head}");
        for reply in [
            "HTTP/1.1 200 OK\r\nContent-Length: 10\r\n\r\nabcdefghij",
            "HTTP/1.1 416 Range Not Satisfiable\r\nContent-Length: 0\r\n\r\n",
            "HTTP/1.1 206 Partial Content\r\nContent-Length: 6\r\n\r\nefghij",
            "HTTP/1.1 206 Partial Content\r\nContent-Range: bytes 3-9/10\r\nContent-Length: 7\r\n\r\ndefghij",
            "HTTP/1.1 206 Partial Content\r\nContent-Range: bytes 4-9/11\r\nContent-Length: 6\r\n\r\nefghij",
            "HTTP/1.1 206 Partial Content\r\nContent-Range: bytes 4-8/10\r\nContent-Length: 5\r\n\r\nefghi",
        ] {
            let mut out = Vec::new();
            assert_eq!(get(reply, 4, 10, &mut out).0, Err(NetError::NoResume), "{reply}");
            assert!(out.is_empty(), "이어 붙이지 않는다: {reply}");
        }
        // 크기 한도는 이미 받은 것까지 더해서다(알린 길이, 실제 길이 모두).
        for reply in [
            "HTTP/1.1 206 Partial Content\r\nContent-Range: bytes 4-9/10\r\nContent-Length: 7\r\n\r\nefghijk",
            "HTTP/1.1 206 Partial Content\r\nContent-Range: bytes 4-9/10\r\nConnection: close\r\n\r\nefghijk",
        ] {
            assert_eq!(get(reply, 4, 10, &mut Vec::new()).0, Err(NetError::TooLarge), "{reply}");
        }
    }

    #[test]
    fn timing_out_before_the_connection_means_offline() {
        use ureq::Timeout::*;
        for (at, want) in [
            (Resolve, NetError::Offline),
            (Connect, NetError::Offline),
            (Global, NetError::Timeout),
            (PerRead, NetError::Timeout),
            (SendBody, NetError::Timeout),
            (RecvResponse, NetError::Timeout),
            (RecvBody, NetError::Timeout),
        ] {
            assert_eq!(map_err(ureq::Error::Timeout(at)), want, "{at:?}");
        }
    }

    #[cfg(feature = "testkit")]
    #[test]
    fn write_failure_is_not_a_network_failure() {
        struct Full;
        impl std::io::Write for Full {
            fn write(&mut self, _: &[u8]) -> std::io::Result<usize> {
                Err(std::io::ErrorKind::StorageFull.into())
            }
            fn flush(&mut self) -> std::io::Result<()> {
                Ok(())
            }
        }
        const OK: &str = "HTTP/1.1 200 OK\r\nContent-Length: 3\r\n\r\nabc";
        assert_eq!(get(OK, 0, 10, &mut Full).0, Err(NetError::Sink));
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
