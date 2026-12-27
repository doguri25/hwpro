//! 가짜 AI 제공자(testkit). 소켓을 만들지 않고 정해 둔 답·거절·오류를 돌려준다.
//! 문맥 고르기·가림은 앞에서 끝났고([`Ready`]) 검증은 진짜 제공자와 같은 [`pipeline`]을 거친다(D3의 화면 e2e와 명령 시험이 쓴다).
//!
//! 개발 서버에서 켜는 법(D3): `BITGEUL_AI_FAKE=1`이면 `FakeProvider::append_to_selection(" (고침)")`을 꽂는다 —
//! 고칠 문단마다 고른 글(고르지 않았으면 문단) 뒤에 " (고침)"을 붙이는 제안을 하나씩 낸다. 녹음 요약(E3)은 따로 꽂지 않아도 [`FakeSummary::Sample`]로 답한다.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;

use super::{pipeline, summary, AiProvider, KeyCheck, Ready, SuggestResp, SummaryReq, SummaryResp};
use crate::protocol::ErrorCode;

/// 가짜 제공자가 돌려줄 것.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FakeAnswer {
    /// 모델이 낸 답 글(제안 JSON) 그대로. 검증을 거친다.
    Json(String),
    /// 이 오류를 돌려준다(`AI_REFUSED`·`AI_OFFLINE` 따위).
    Error(ErrorCode),
    /// 고칠 글이 있는 문단마다 그 뒤에 이 글을 붙이는 제안 하나씩.
    AppendToSelection(String),
}

/// 가짜 제공자가 요약 요청에 돌려줄 것.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FakeSummary {
    /// 모델이 낸 답 글(요약 JSON) 그대로. 검증을 거친다.
    Json(String),
    /// 이 오류를 돌려준다. 받아 적은 글이 비었으면 그 오류가 먼저다.
    Error(ErrorCode),
    /// 기본 답: 요약 한 문장, 결정 하나(`s1`), 할 일 하나(`s2`, 담당·기한), 근거 없는 할 일 하나.
    Sample,
}

pub struct FakeProvider {
    answer: Mutex<FakeAnswer>,
    calls: AtomicUsize,
    summary: Mutex<FakeSummary>,
    summary_calls: AtomicUsize,
    sent: Mutex<Vec<String>>,
    system: Mutex<&'static str>,
}

/// 받은 지시문(문서·전사 글)은 `Debug`에 싣지 않는다.
impl std::fmt::Debug for FakeProvider {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FakeProvider").field("calls", &self.calls()).finish_non_exhaustive()
    }
}

impl FakeProvider {
    pub fn new(answer: FakeAnswer) -> Self {
        FakeProvider {
            answer: Mutex::new(answer),
            calls: AtomicUsize::new(0),
            summary: Mutex::new(FakeSummary::Sample),
            summary_calls: AtomicUsize::new(0),
            sent: Mutex::new(Vec::new()),
            system: Mutex::new(""),
        }
    }

    /// 고른 글 뒤에 `suffix`를 붙이는 제공자(개발 서버·e2e).
    pub fn append_to_selection(suffix: &str) -> Self {
        Self::new(FakeAnswer::AppendToSelection(suffix.to_owned()))
    }

    /// 다음 답을 바꾼다.
    pub fn set(&self, answer: FakeAnswer) {
        *self.answer.lock().unwrap_or_else(|e| e.into_inner()) = answer;
    }

    /// 다음 요약 답을 바꾼다.
    pub fn set_summary(&self, answer: FakeSummary) {
        *self.summary.lock().unwrap_or_else(|e| e.into_inner()) = answer;
    }

    /// "보냈을" 고치기 요청 수.
    pub fn calls(&self) -> usize {
        self.calls.load(Ordering::SeqCst)
    }

    /// `ask`까지 간 요약 요청 수.
    pub fn summary_calls(&self) -> usize {
        self.summary_calls.load(Ordering::SeqCst)
    }

    /// 마지막으로 "보냈을" 사용자 메시지(가린 뒤, 고치기·요약 모두).
    pub fn last_user(&self) -> Option<String> {
        self.sent.lock().unwrap_or_else(|e| e.into_inner()).last().cloned()
    }

    /// 마지막 고치기 요청의 시스템 지시문.
    pub fn last_system(&self) -> &'static str {
        *self.system.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// 여태 "보냈을" 사용자 메시지 가운데 `has`가 든 것.
    pub fn sent_with(&self, has: &str) -> Vec<String> {
        self.sent.lock().unwrap_or_else(|e| e.into_inner()).iter().filter(|u| u.contains(has)).cloned().collect()
    }
}

impl AiProvider for FakeProvider {
    fn send(&self, ready: &Ready) -> Result<SuggestResp, ErrorCode> {
        let answer = self.answer.lock().unwrap_or_else(|e| e.into_inner()).clone();
        let json = match answer {
            FakeAnswer::Json(s) => Ok(s),
            FakeAnswer::Error(code) => Err(code),
            FakeAnswer::AppendToSelection(suffix) => {
                let changes: Vec<_> = (ready.context().sent.iter())
                    .filter_map(|p| {
                        let (a, b) = p.sel.filter(|(a, b)| p.target && a < b)?;
                        let find: String = p.text.chars().skip(a as usize).take((b - a) as usize).collect();
                        let replace = format!("{find}{suffix}");
                        Some(serde_json::json!({ "paragraph": p.label, "find": find, "replace": replace, "reason": "가짜 제안" }))
                    })
                    .collect();
                if changes.is_empty() {
                    return Err(ErrorCode::AiNotFound);
                }
                Ok(serde_json::json!({
                    "changes": changes,
                    "note": "가짜 제공자의 제안입니다."
                })
                .to_string())
            }
        };
        pipeline(ready, |p, _| {
            self.calls.fetch_add(1, Ordering::SeqCst);
            *self.system.lock().unwrap_or_else(|e| e.into_inner()) = p.system;
            self.sent.lock().unwrap_or_else(|e| e.into_inner()).push(p.user.clone());
            json
        })
    }

    /// 가짜 제공자에게는 모든 키가 맞다(소켓을 만들지 않는다).
    fn check_key(&self) -> Result<KeyCheck, ErrorCode> {
        Ok(KeyCheck::Valid)
    }

    fn summarize(&self, req: &SummaryReq) -> Result<SummaryResp, ErrorCode> {
        let answer = match self.summary.lock().unwrap_or_else(|e| e.into_inner()).clone() {
            FakeSummary::Json(s) => Ok(s),
            FakeSummary::Error(code) => Err(code),
            FakeSummary::Sample => Ok(serde_json::json!({
                "summary": "다음 주 발표를 어떻게 준비할지 이야기했습니다.",
                "decisions": [{ "text": "발표 자료는 한 사람이 모아서 정리한다", "sources": ["s1"] }],
                "todos": [
                    { "text": "발표 자료 초안 만들기", "owner": "총무", "due": "금요일", "sources": ["s2"] },
                    { "text": "회의실 다시 알아보기", "sources": [] }
                ]
            })
            .to_string()),
        };
        summary::pipeline(req, |p| {
            self.summary_calls.fetch_add(1, Ordering::SeqCst);
            self.sent.lock().unwrap_or_else(|e| e.into_inner()).push(p.user.clone());
            answer
        })
    }
}
