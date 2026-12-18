//! 가짜 AI 제공자(testkit). 소켓을 만들지 않고 정해 둔 답·거절·오류를 돌려준다.
//! 문맥 고르기·가림·검증은 진짜 제공자와 같은 [`pipeline`]을 거친다(D3의 화면 e2e와 명령 시험이 쓴다).
//!
//! 개발 서버에서 켜는 법(D3): `BITGEUL_AI_FAKE=1`이면 `FakeProvider::append_to_selection(" (고침)")`을 꽂는다 —
//! 고른 글 뒤에 " (고침)"을 붙이는 제안 하나를 낸다.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;

use super::{context, pipeline, AiProvider, SuggestReq, SuggestResp};
use crate::protocol::ErrorCode;

/// 가짜 제공자가 돌려줄 것.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FakeAnswer {
    /// 모델이 낸 답 글(제안 JSON) 그대로. 검증을 거친다.
    Json(String),
    /// 이 오류를 돌려준다(`AI_REFUSED`·`AI_OFFLINE` 따위). 문맥이 틀렸으면 그 오류가 먼저다.
    Error(ErrorCode),
    /// 첫 고른 문단의 고른 글 뒤에 이 글을 붙이는 제안 하나.
    AppendToSelection(String),
}

#[derive(Debug)]
pub struct FakeProvider {
    answer: Mutex<FakeAnswer>,
    calls: AtomicUsize,
    last_user: Mutex<Option<String>>,
}

impl FakeProvider {
    pub fn new(answer: FakeAnswer) -> Self {
        FakeProvider { answer: Mutex::new(answer), calls: AtomicUsize::new(0), last_user: Mutex::new(None) }
    }

    /// 고른 글 뒤에 `suffix`를 붙이는 제공자(개발 서버·e2e).
    pub fn append_to_selection(suffix: &str) -> Self {
        Self::new(FakeAnswer::AppendToSelection(suffix.to_owned()))
    }

    /// 다음 답을 바꾼다.
    pub fn set(&self, answer: FakeAnswer) {
        *self.answer.lock().unwrap_or_else(|e| e.into_inner()) = answer;
    }

    /// `ask`까지 간(문맥이 올바랐던) 요청 수.
    pub fn calls(&self) -> usize {
        self.calls.load(Ordering::SeqCst)
    }

    /// 마지막으로 "보냈을" 사용자 메시지(가린 뒤).
    pub fn last_user(&self) -> Option<String> {
        self.last_user.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }
}

impl AiProvider for FakeProvider {
    fn suggest(&self, req: &SuggestReq) -> Result<SuggestResp, ErrorCode> {
        let answer = self.answer.lock().unwrap_or_else(|e| e.into_inner()).clone();
        let json = match answer {
            FakeAnswer::Json(s) => Ok(s),
            FakeAnswer::Error(code) => Err(code),
            FakeAnswer::AppendToSelection(suffix) => {
                let ctx = context::build(&req.paras, &req.from, &req.to)?;
                let first = ctx.sent.iter().find(|s| s.target).ok_or(ErrorCode::AiNotFound)?;
                let (a, b) = first.sel.unwrap_or((0, 0));
                let find: String = first.text.chars().skip(a as usize).take((b - a) as usize).collect();
                Ok(serde_json::json!({
                    "changes": [{ "paragraph": first.label, "find": find, "replace": format!("{find}{suffix}"), "reason": "가짜 제안" }],
                    "note": "가짜 제공자의 제안입니다."
                })
                .to_string())
            }
        };
        pipeline(req, |p| {
            self.calls.fetch_add(1, Ordering::SeqCst);
            *self.last_user.lock().unwrap_or_else(|e| e.into_inner()) = Some(p.user.clone());
            json
        })
    }
}
