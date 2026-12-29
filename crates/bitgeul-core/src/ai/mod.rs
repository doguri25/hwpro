//! AI 도움(첫 바퀴 D2): 고칠 글을 "이렇게 고쳐 달라"고 보내고 **제안**만 받아 검증한다.
//!
//! 흐름(기술문서 "AI 계층"): 고른 문단과 앞뒤 한 문단, 고르지 않았으면 요청 말로 추린 문단([`pick`])에 번호표를 붙인다
//! ([`context`]) → 개인정보를 자리표로 가린다([`mask`]) → 여기까지를 한 벌로 묶어 화면에 보인다([`ready`]) → 그 한 벌을 그대로
//! Claude Messages API로 보낸다([`request`], 네트워크는 `crate::net`만) → 답의 자리표를 되돌리고 번호표·`find`를 검증한다
//! ([`validate`]) → 바뀐 글자만 뽑는다([`edits`]) → [`SuggestResp`].
//! 이 모듈은 **문서를 고치지 않는다.** 제안을 받아 `ReplaceRange` 묶음으로 바꿔 반영하는 일은 다음 과제(D3)다.
//!
//! 제공자는 [`AiProvider`] 트레잇 하나로 다룬다: 실제 [`ClaudeProvider`], 시험·개발 서버용 `fake::FakeProvider`(testkit).
//! 두 제공자 모두 같은 [`pipeline`]을 거치므로 가림·검증·위치 계산은 가짜 제공자에서도 똑같이 돈다.
//!
//! 녹음 요약(첫 바퀴 E3)은 [`summary`]에 있다. 같은 차례(가림 → 묻기 → 검증 → 가림 풀기)를 [`summary::pipeline`]이 돈다.
//! 받은 공문 정리(`/공문`)는 [`digest`]에 있다. 문서 전체를 한 벌로 묶어 화면에 보인 뒤 그대로 보내고, 답에서는 문서에서 찾은 글만 남긴다.

pub mod context;
pub mod digest;
pub mod edits;
pub mod fill;
#[cfg(any(test, feature = "testkit", debug_assertions))]
pub mod fake;
pub mod lane;
pub mod mask;
pub mod off;
pub mod pick;
pub mod ready;
pub mod request;
pub mod summary;
pub mod validate;

use std::sync::atomic::{AtomicU64, Ordering};

use serde::{Deserialize, Serialize};

use crate::protocol::{ErrorCode, TextPos};

pub use context::ParaRef;
pub use digest::{Digest, Digested, DocBrief};
pub use fill::{Filled, Filling};
pub use ready::{Aim, AiPart, AiPrepared, AiRest, PartRole, Ready};
pub use request::ClaudeProvider;
pub use summary::{SummaryReq, SummaryResp};

/// 문단 하나의 글. `text`는 `TextPos::offset`과 같은 단위의 글이어야 한다:
/// **컨트롤을 뺀 문단 글**(유니코드 스칼라 순번이 곧 offset). `session::ai_prep`이 만든다.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ParaText {
    pub at: ParaRef,
    pub text: String,
    /// 원본 서식을 지키려고 잠겨 고칠 수 없는 문단. 골랐어도 고칠 문단이 아니라 앞뒤 흐름으로만 보낸다.
    pub locked: bool,
}

/// 글 내용은 `Debug`에 싣지 않는다(개수·길이만).
impl std::fmt::Debug for ParaText {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ParaText")
            .field("at", &self.at)
            .field("chars", &self.text.chars().count())
            .field("locked", &self.locked)
            .finish()
    }
}

/// 제안 요청. `paras`는 문서 차례대로, 고른 범위의 문단과 (있다면) 그 앞뒤 문단을 담는다
/// (더 많이 줘도 된다 — 고른 문단과 앞뒤 한 문단만 보낸다). `from`·`to`는 고른 범위(`from` ≤ `to`).
#[derive(Clone, PartialEq, Eq)]
pub struct SuggestReq {
    pub paras: Vec<ParaText>,
    pub from: TextPos,
    pub to: TextPos,
    /// 사용자가 입력 막대에 적은 말("더 공손하게").
    pub prompt: String,
}

/// 글 내용은 `Debug`에 싣지 않는다(개수·길이만).
impl std::fmt::Debug for SuggestReq {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SuggestReq")
            .field("paras", &self.paras.len())
            .field("from", &self.from)
            .field("to", &self.to)
            .field("prompt_chars", &self.prompt.chars().count())
            .finish()
    }
}

/// 검증을 통과한 변경 하나. `start`·`end`는 한 문단 안 `[start, end)`이고 그 범위의 지금 글이 `find`다.
/// `find`·`replace`는 사람에게 보일 글이고, 문서에는 `edits`를 넣는다.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SuggestChange {
    pub start: TextPos,
    pub end: TextPos,
    pub find: String,
    pub replace: String,
    pub reason: String,
    /// 정말 바뀌는 글자만([`edits`]). 문서 차례이고 겹치지 않는다. 하나도 빼지 않고 함께 넣는다.
    pub edits: Vec<SuggestEdit>,
}

/// `EditCmd::ReplaceRange` 하나와 같은 값: 한 문단 안 비지 않은 범위 `[start, end)`의 지금 글 `expect`를 `text`로 바꾼다.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SuggestEdit {
    pub start: TextPos,
    pub end: TextPos,
    pub text: String,
    pub expect: String,
}

/// 글 내용은 `Debug`에 싣지 않는다(개수·길이만).
impl std::fmt::Debug for SuggestEdit {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SuggestEdit")
            .field("start", &self.start)
            .field("end", &self.end)
            .field("text_chars", &self.text.chars().count())
            .field("expect_chars", &self.expect.chars().count())
            .finish()
    }
}

/// 글 내용은 `Debug`에 싣지 않는다(개수·길이만).
impl std::fmt::Debug for SuggestChange {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SuggestChange")
            .field("start", &self.start)
            .field("end", &self.end)
            .field("find_chars", &self.find.chars().count())
            .field("replace_chars", &self.replace.chars().count())
            .field("reason_chars", &self.reason.chars().count())
            .field("edits", &self.edits.len())
            .finish()
    }
}

/// 제안. 같은 문단의 변경끼리 겹치지 않는다(문서 차례대로 정렬).
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SuggestResp {
    pub id: String,
    pub changes: Vec<SuggestChange>,
    pub note: String,
    /// 문서와 맞지 않아 버린 제안의 수(검증에서 버린 것과 문서가 받지 못하는 것).
    pub dropped: u32,
    /// 한 번에 보일 수 있는 수([`validate::MAX_CHANGES`])를 넘어 살펴보지 않은 제안의 수. 다시 부탁하면 받을 수 있다.
    pub more: u32,
}

/// 글 내용은 `Debug`에 싣지 않는다(개수·길이만).
impl std::fmt::Debug for SuggestResp {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SuggestResp")
            .field("id", &self.id)
            .field("changes", &self.changes.len())
            .field("note_chars", &self.note.chars().count())
            .field("dropped", &self.dropped)
            .field("more", &self.more)
            .finish()
    }
}

/// AI 제공자. 실패는 `ErrorCode`뿐이다(키·문서 글·응답 원문을 싣지 않는다).
pub trait AiProvider: Send + Sync {
    /// 짜 둔 한 벌을 그대로 보내고 제안을 받는다. 네트워크가 필요한 제공자는 키가 없으면 소켓을 만들기 전에 `AI_NO_KEY`.
    fn send(&self, ready: &Ready) -> Result<SuggestResp, ErrorCode>;

    /// 고른 글로 한 벌을 짜서 보낸다.
    fn suggest(&self, req: &SuggestReq) -> Result<SuggestResp, ErrorCode> {
        self.send(&Ready::selected(req, false, Aim::Edit)?)
    }

    /// 보낼 키가 있는가. 운영체제가 사람에게 물어야만 알 수 있으면 `None`(묻지 않는다).
    fn has_key(&self) -> Option<bool> {
        Some(true)
    }

    /// 받아 적은 글을 요약한다(소리는 보내지 않는다). 키가 없으면 소켓을 만들기 전에 `AI_NO_KEY`.
    fn summarize(&self, req: &SummaryReq) -> Result<SummaryResp, ErrorCode>;

    /// 짜 둔 공문 한 벌을 그대로 보내고 할 일과 근거를 받는다. 키가 없으면 소켓을 만들기 전에 `AI_NO_KEY`. 구현하지 않은 제공자는 거절한다.
    fn digest(&self, _: &Digest) -> Result<Digested, ErrorCode> {
        Err(ErrorCode::AiRefused)
    }

    /// 짜 둔 양식 채우기 한 벌을 그대로 보내고 빈칸의 값을 받는다. 키가 없으면 소켓을 만들기 전에 `AI_NO_KEY`. 구현하지 않은 제공자는 거절한다.
    fn fill(&self, _: &Filling) -> Result<Filled, ErrorCode> {
        Err(ErrorCode::AiRefused)
    }

    /// 저장된 키가 맞는지 묻는다. 글을 보내지 않고 토큰을 쓰지 않는다. 키가 없으면 소켓을 만들기 전에 `AI_NO_KEY`.
    fn check_key(&self) -> Result<KeyCheck, ErrorCode>;
}

/// 저장된 키를 물어본 답.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub enum KeyCheck {
    /// 맞는 키(잔액과 한도는 모른다).
    Valid,
    /// 틀린 키.
    Invalid,
    /// 답은 받았지만 지금 이 키로는 빛글의 AI를 쓸 수 없다: 여러 작업 공간에 걸친 키나 스스로 정한 한도(400), 권한이나 허용 IP(403),
    /// 모델(404). 까닭은 가르지 않는다.
    Unusable,
    /// 확인하지 못함(연결 실패, 요청 한도, 서비스 쪽 사정).
    Unknown,
}

/// 보낼 지시문 두 갈래. `user`의 문서 글은 이미 가려져 있다.
#[derive(Clone, PartialEq, Eq)]
pub struct Prompt {
    pub system: &'static str,
    pub user: String,
}

/// 글 내용은 `Debug`에 싣지 않는다(개수·길이만).
impl std::fmt::Debug for Prompt {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Prompt")
            .field("user_chars", &self.user.chars().count())
            .finish()
    }
}

/// 모든 제공자가 거치는 길: 짜 둔 지시문을 `ask`에 준다(모델의 답 글을 돌려준다) → 검증. 둘째 인자는 고칠 수 있는 글의 글자 수다.
pub fn pipeline(ready: &Ready, ask: impl FnOnce(&Prompt, usize) -> Result<String, ErrorCode>) -> Result<SuggestResp, ErrorCode> {
    let answer = ask(ready.prompt(), ready.size())?;
    let validate::Checked { changes, note, dropped, more } = validate::check(&answer, ready.context(), ready.mapping())?;
    Ok(SuggestResp { id: next_id(), changes, note, dropped, more })
}

fn next_id() -> String {
    static N: AtomicU64 = AtomicU64::new(1);
    format!("ai-{}", N.fetch_add(1, Ordering::Relaxed))
}
