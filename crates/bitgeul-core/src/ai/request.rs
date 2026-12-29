//! Claude Messages API 요청(공식 Rust SDK `anthropic`, 기본 기능 끔).
//!
//! - 요청 모양은 SDK가 만든다: `POST /v1/messages`, `anthropic-version: 2026-10-21`(SDK 상수),
//!   키는 SDK 규약대로 `authorization: Bearer …`, `anthropic-beta: server-side-fallback-2026-07-01`,
//!   몸 `{ model: "claude-opus-5-5", max_tokens: 16000, system: [{ text, cache_control }], messages: [user],
//!   output_config: { effort: "low", format: { type: "json_schema", schema } }, fallbacks: "default" }`.
//!   `thinking`은 보내지 않는다(이 모델은 끌 수 없고, 깊이는 effort로만 정한다).
//! - 녹음 요약과 받은 공문 정리는 같은 몸에서 틀(schema)·생각 깊이(`effort: "medium"`)·시간 제한([`SUMMARY_TIMEOUT`])만 다르다([`Shape`]).
//! - 키 확인(`check_key`)은 같은 길로 `GET /v1/models/{MODEL}`만 보낸다(글이 없고 토큰을 쓰지 않는다).
//! - 전송은 [`NetTransport`]가 `crate::net::send`로만 한다(허용 목록·넘겨받기 없음·크기 한도·시간 제한).
//!   SDK의 재시도·넘겨받기는 0으로 끄고, SDK 자체 시간 제한은 두지 않는다(`net`이 전체 시간을 잰다).
//! - SDK는 비동기라 이 파일의 작은 [`block_on`]으로 부른다. 전송이 그 자리에서 끝나므로 런타임이 필요 없다.
//! - **키:** 요청 직전에 `SecretStore`에서 읽고, 요청이 끝나면 키를 담은 `Secret`과 SDK 클라이언트를 바로 버린다.
//!   키가 없으면 소켓을 만들기 전에 `AI_NO_KEY`. 키는 `Debug`·오류·로그 어디에도 싣지 않는다
//!   (SDK의 `Debug`는 키를 가리지만, 우리는 클라이언트를 아예 밖으로 내보내지 않는다).
//! - 실패 대응: 연결 실패 `AI_OFFLINE`, 시간 초과 `AI_TIMEOUT`, 401·403 `AI_KEY_INVALID`, 402(결제)·429(한도) `AI_LIMIT`,
//!   `stop_reason`이 `max_tokens`(잘림)면 `AI_TOO_LONG`, `refusal`이면 `AI_REFUSED`, 응답이 크기 한도를 넘거나 400·3xx·형식이 틀리면 `AI_REFUSED`,
//!   5xx(서비스 쪽 사정)는 `AI_OFFLINE`, 허용 목록 밖 주소는 `FORBIDDEN`. 콘솔에서 스스로 정한 한도에 닿은 것과 여러 작업
//!   공간에 걸친 키도 400으로 온다(공식 문서). 오류 글을 읽지 않으므로 가르지 못하고, 화면 글이 함께 말한다.

use std::future::{Future, IntoFuture};
use std::pin::pin;
use std::sync::{Arc, Mutex};
use std::task::{Context as TaskCx, Poll, Wake, Waker};
use std::time::Duration;

use anthropic::transport::{self, AttemptOptions, Body, HttpClient, TransportError};
use anthropic::types::beta::messages::{
    BetaCacheControlEphemeral, BetaContentBlock, BetaEffortLevel, BetaFallbacksParam, BetaJsonOutputFormat, BetaMessageParam,
    BetaOutputConfig, BetaStopReason, BetaTextBlockParam, MessageCreateParams,
};

use super::{digest, fill, pipeline, summary, validate, Aim, AiProvider, Digest, Digested, Filled, Filling, KeyCheck, Prompt, Ready, SuggestResp, SummaryReq, SummaryResp};
use crate::net::{self, Limits, NetError, NetPolicy};
use crate::protocol::ErrorCode;
use crate::secret::{KeyPresence, SecretKey, SecretStore};

/// 기본 모델(기술문서 "요청 설정").
pub const MODEL: &str = "claude-opus-5-5";
/// 답 길이 한도.
pub const MAX_TOKENS: i64 = 16000;
/// 거절 대비 베타 머리.
pub const FALLBACK_BETA: &str = "server-side-fallback-2026-07-01";
/// 고치기 시간 제한의 바탕. 짧게 고르고 길게 써 달라는 부탁(한 문장을 1,500자로)도 이 안에 온다고 어림했다. 고른 글이 길면 답도 길어
/// [`suggest_timeout`]만큼 늘린다.
pub const SUGGEST_TIMEOUT: Duration = Duration::from_secs(90);
/// 고른 글이 이만큼(글자)마다 1초씩 늘어난다. 답은 고친 문단마다 앞뒤 글과 까닭을 모두 적으므로 고른 글의 두 배를 넘는다. 빠르기는
/// 요약이 답 길이 한도([`MAX_TOKENS`])를 [`SUMMARY_TIMEOUT`]에 받는다고 친 것(초당 53토큰)과 같게 어림했다. 재지 않았다.
const CHARS_PER_SECOND: usize = 20;
/// 녹음 요약과 공문 정리의 시간 제한(긴 글을 한 번에 받는다). 고치기도 이보다 길게 기다리지 않는다.
pub const SUMMARY_TIMEOUT: Duration = Duration::from_secs(300);
/// 키 확인의 시간 제한. 답이 짧고 사용자가 설정에서 기다린다.
pub const KEY_TIMEOUT: Duration = Duration::from_secs(30);
const BASE_URL: &str = "https://api.anthropic.com";

/// Claude 제공자. 키는 들고 있지 않고 요청마다 저장소에서 읽는다.
pub struct ClaudeProvider {
    secret: Arc<dyn SecretStore>,
    net: NetPolicy,
    base_url: String,
    timeout: Duration,
    summary_timeout: Duration,
    key_timeout: Duration,
    max_bytes: u64,
    /// 키를 읽었으면 "있는가"의 답을 고친다(설정 화면이 같은 것을 본다).
    presence: Option<Arc<KeyPresence>>,
}

/// 요청마다 다른 것: 답의 틀, 생각 깊이, 시간 제한. 나머지(모델·대체 규칙·답 길이·네트워크 길)는 모든 요청이 같다.
struct Shape {
    schema: serde_json::Value,
    effort: BetaEffortLevel,
    timeout: Duration,
}

impl std::fmt::Debug for ClaudeProvider {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ClaudeProvider")
            .field("base_url", &self.base_url)
            .field("timeout", &self.timeout)
            .field("summary_timeout", &self.summary_timeout)
            .field("key_timeout", &self.key_timeout)
            .field("max_bytes", &self.max_bytes)
            .field("secret_available", &self.secret.available())
            .finish()
    }
}

impl ClaudeProvider {
    /// 앱 제공자: 허용 목록은 `NetPolicy::app()`, 주소는 `https://api.anthropic.com`.
    pub fn new(secret: Arc<dyn SecretStore>) -> Self {
        ClaudeProvider {
            secret,
            presence: None,
            net: NetPolicy::app(),
            base_url: BASE_URL.to_owned(),
            timeout: SUGGEST_TIMEOUT,
            summary_timeout: SUMMARY_TIMEOUT,
            key_timeout: KEY_TIMEOUT,
            max_bytes: net::DEFAULT_MAX_BYTES,
        }
    }

    /// 시험용: 보낼 주소를 바꾼다. 허용 목록은 그대로라 목록 밖 주소는 `FORBIDDEN`이 된다.
    #[cfg(feature = "testkit")]
    pub fn with_base_url(mut self, base_url: &str) -> Self {
        self.base_url = base_url.trim_end_matches('/').to_owned();
        self
    }

    /// 시험용: 가짜 서버(`http://127.0.0.1:<포트>`)로 보낸다. 다른 꼴이면 `None`.
    #[cfg(feature = "testkit")]
    pub fn with_test_server(self, base_url: &str) -> Option<Self> {
        let net = NetPolicy::with_test_base(base_url)?;
        Some(ClaudeProvider { net, ..self.with_base_url(base_url) })
    }

    /// 시험용: 시간 제한을 바꾼다(고치기의 바탕, 요약, 키 확인 모두).
    #[cfg(feature = "testkit")]
    pub fn with_timeout(mut self, timeout: Duration) -> Self {
        self.timeout = timeout;
        self.summary_timeout = timeout;
        self.key_timeout = timeout;
        self
    }

    /// 시험용: 응답 크기 한도를 바꾼다.
    #[cfg(feature = "testkit")]
    pub fn with_max_bytes(mut self, max_bytes: u64) -> Self {
        self.max_bytes = max_bytes;
        self
    }

    pub fn remembering(mut self, presence: Arc<KeyPresence>) -> Self {
        self.presence = Some(presence);
        self
    }

    /// 요청 하나를 보낼 SDK 클라이언트와, 그 전송이 남길 결과 자리.
    fn client(&self, timeout: Duration) -> Result<(anthropic::Client, Last), ErrorCode> {
        // 1. 주소 검사(연결 전).
        self.net.check(&self.base_url).map_err(|_| ErrorCode::Forbidden)?;
        // 2. 키(연결 전). 없거나 비었으면 보내지 않는다.
        let read = self.secret.get(SecretKey::Anthropic);
        // 읽은 것만 적는다(이 읽기가 실패해도 앞서 읽은 답은 덮지 않는다).
        if let (Some(presence), Ok(key)) = (&self.presence, &read) {
            presence.learn(SecretKey::Anthropic, key.is_some());
        }
        let key = read?.ok_or(ErrorCode::AiNoKey)?;
        if key.expose().trim().is_empty() {
            return Err(ErrorCode::AiNoKey);
        }
        let last = Last::default();
        let transport = NetTransport {
            policy: self.net.clone(),
            limits: Limits { timeout, max_bytes: self.max_bytes },
            last: last.clone(),
        };
        let client = anthropic::Client::builder()
            .base_url(self.base_url.clone())
            .api_key(key.expose().trim())
            .http_client(transport)
            .async_sleep(transport::sleep_fn(|_| std::future::ready(())))
            .timeout(None)
            .max_retries(0)
            .max_redirects(0)
            .build()
            // 고정 값 말고 틀릴 수 있는 것은 키뿐이다.
            .map_err(|_| ErrorCode::AiKeyInvalid)?;
        Ok((client, last))
    }

    fn ask(&self, prompt: &Prompt, shape: Shape) -> Result<String, ErrorCode> {
        let (client, last) = self.client(shape.timeout)?;
        let result = block_on(client.beta().messages().create(params(prompt, shape)).into_future());
        drop(client);
        let outcome = *last.lock().unwrap_or_else(|e| e.into_inner());
        let message = match result {
            Ok(m) => m,
            Err(_) => {
                return Err(match outcome {
                    Some(Err(e)) => net_code(e),
                    Some(Ok(status)) => status_code(status),
                    // 보내기 전에 SDK가 막았다: 머리말에 실을 수 없는 글자(한글 따위)가 든 키.
                    None => ErrorCode::AiKeyInvalid,
                })
            }
        };
        match message.stop_reason {
            Some(BetaStopReason::EndTurn) => {}
            // 답 길이 한도에서 잘렸다. 같은 부탁은 또 잘리므로 양을 줄이라고 알린다.
            Some(BetaStopReason::MaxTokens) => return Err(ErrorCode::AiTooLong),
            // 거절(대체 모델까지 거절)·그 밖의 멈춤은 제안·요약을 만들지 않는다.
            _ => return Err(ErrorCode::AiRefused),
        }
        // 대체 모델이 이어받았으면(`fallback` 블록) 그 앞 글은 거절한 모델의 것이라 버리고 뒤 글만 쓴다.
        let mut text = String::new();
        for block in &message.content {
            match block {
                BetaContentBlock::Text(t) => text.push_str(&t.text),
                b if b.kind() == "fallback" => text.clear(),
                _ => {}
            }
        }
        Ok(text)
    }
}

impl AiProvider for ClaudeProvider {
    fn has_key(&self) -> Option<bool> {
        match &self.presence {
            Some(presence) => presence.peek(self.secret.as_ref(), SecretKey::Anthropic),
            None => None,
        }
    }

    fn send(&self, ready: &Ready) -> Result<SuggestResp, ErrorCode> {
        pipeline(ready, |p, picked| {
            // 시킨 대로 고치는 것과 달리 검토는 틀린 곳을 스스로 찾아야 하므로 더 깊이 본다.
            let (effort, timeout) = match ready.aim() {
                Aim::Edit => (BetaEffortLevel::Low, suggest_timeout(self.timeout, picked)),
                Aim::Review => (BetaEffortLevel::Medium, self.summary_timeout),
            };
            self.ask(p, Shape { schema: validate::schema(), effort, timeout })
        })
    }

    fn summarize(&self, req: &SummaryReq) -> Result<SummaryResp, ErrorCode> {
        summary::pipeline(req, |p| {
            self.ask(p, Shape { schema: summary::schema(), effort: BetaEffortLevel::Medium, timeout: self.summary_timeout })
        })
    }

    /// 녹음 요약과 같은 꼴이고 틀만 다르다.
    fn digest(&self, digest: &Digest) -> Result<Digested, ErrorCode> {
        digest::pipeline(digest, |p| {
            self.ask(p, Shape { schema: digest::schema(), effort: BetaEffortLevel::Medium, timeout: self.summary_timeout })
        })
    }

    fn fill(&self, filling: &Filling) -> Result<Filled, ErrorCode> {
        fill::pipeline(filling, |p| self.ask(p, Shape { schema: fill::schema(), effort: BetaEffortLevel::Low, timeout: self.summary_timeout }))
    }

    /// 이 모델의 정보를 묻는다(`GET /v1/models/{id}`). 답의 상태만 본다.
    fn check_key(&self) -> Result<KeyCheck, ErrorCode> {
        let (client, last) = match self.client(self.key_timeout) {
            Err(ErrorCode::AiKeyInvalid) => return Ok(KeyCheck::Invalid),
            r => r?,
        };
        let _ = block_on(client.models().retrieve(MODEL).into_future());
        drop(client);
        let outcome = *last.lock().unwrap_or_else(|e| e.into_inner());
        Ok(match outcome {
            Some(Ok(200..=299)) => KeyCheck::Valid,
            // 보내기 전에 막힌 것은 머리말에 실을 수 없는 글자가 든 키다(`ask`와 같다).
            Some(Ok(401)) | None => KeyCheck::Invalid,
            // 요청 모양은 늘 같으므로 400도 키나 조직 설정 쪽이다.
            Some(Ok(400 | 403 | 404)) => KeyCheck::Unusable,
            Some(_) => KeyCheck::Unknown,
        })
    }
}

/// 고른 글이 `picked`자일 때의 고치기 시간 제한.
fn suggest_timeout(base: Duration, picked: usize) -> Duration {
    (base + Duration::from_secs((picked / CHARS_PER_SECOND) as u64)).min(SUMMARY_TIMEOUT)
}

/// 요청 몸.
fn params(prompt: &Prompt, shape: Shape) -> MessageCreateParams {
    let system = BetaTextBlockParam::new(prompt.system).cache_control(BetaCacheControlEphemeral::new());
    MessageCreateParams::new(MODEL, [BetaMessageParam::user(prompt.user.clone())], MAX_TOKENS)
        .system(vec![system])
        .output_config(
            BetaOutputConfig::new()
                .effort(shape.effort)
                .format(BetaJsonOutputFormat::new(shape.schema)),
        )
        .add_beta(FALLBACK_BETA)
        .fallbacks(BetaFallbacksParam::Default)
}

fn net_code(e: NetError) -> ErrorCode {
    match e {
        NetError::Forbidden => ErrorCode::Forbidden,
        NetError::Offline | NetError::Failed | NetError::NoResume | NetError::Sink | NetError::Redirects => ErrorCode::AiOffline,
        NetError::Timeout => ErrorCode::AiTimeout,
        NetError::TooLarge => ErrorCode::AiRefused,
    }
}

/// 상태만 본다. 오류 글에는 보낸 글이 섞일 수 있고 말이 바뀔 수 있어 읽지 않는다.
fn status_code(status: u16) -> ErrorCode {
    match status {
        401 | 403 => ErrorCode::AiKeyInvalid,
        402 | 429 => ErrorCode::AiLimit,
        500..=599 => ErrorCode::AiOffline,
        _ => ErrorCode::AiRefused,
    }
}

/// SDK의 전송을 `crate::net`으로 잇는다. 마지막 결과(상태 또는 `NetError`)를 남겨 오류 코드를 고른다.
struct NetTransport {
    policy: NetPolicy,
    limits: Limits,
    last: Last,
}

/// 전송이 남기는 마지막 결과. 보내지 않았으면 비어 있다.
type Last = Arc<Mutex<Option<Result<u16, NetError>>>>;

impl std::fmt::Debug for NetTransport {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("NetTransport").field("limits", &self.limits).finish()
    }
}

impl HttpClient for NetTransport {
    fn send(
        &self,
        request: transport::http::Request<Body>,
        _options: AttemptOptions,
    ) -> impl Future<Output = Result<transport::http::Response<Body>, TransportError>> + Send {
        let policy = self.policy.clone();
        let limits = self.limits;
        let last = self.last.clone();
        async move {
            let (parts, body) = request.into_parts();
            let bytes = body.bytes().await.map_err(TransportError::other)?;
            let req = net::http::Request::from_parts(parts, bytes.to_vec());
            let got = net::send(&policy, req, limits);
            *last.lock().unwrap_or_else(|e| e.into_inner()) = Some(got.as_ref().map(|r| r.status().as_u16()).map_err(|e| *e));
            match got {
                Ok(resp) => Ok(resp.map(Body::from)),
                Err(e) => Err(TransportError::other(e)),
            }
        }
    }
}

/// 런타임 없이 미래 값 하나를 끝까지 돌린다(전송이 그 자리에서 끝나므로 대개 한 번에 끝난다).
fn block_on<F: Future>(fut: F) -> F::Output {
    struct Unpark(std::thread::Thread);
    impl Wake for Unpark {
        fn wake(self: Arc<Self>) {
            self.0.unpark();
        }
    }
    let waker = Waker::from(Arc::new(Unpark(std::thread::current())));
    let mut cx = TaskCx::from_waker(&waker);
    let mut fut = pin!(fut);
    loop {
        match fut.as_mut().poll(&mut cx) {
            Poll::Ready(v) => return v,
            Poll::Pending => std::thread::park(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn suggest_time_limit_follows_the_selection() {
        let secs = |picked| suggest_timeout(SUGGEST_TIMEOUT, picked).as_secs();
        assert_eq!([0, 40, 600, 4000].map(secs), [90, 92, 120, 290]);
        assert_eq!([4200, 60_000].map(secs), [SUMMARY_TIMEOUT.as_secs(); 2]);
    }
}
