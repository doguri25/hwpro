//! 가짜 AI 제공자(testkit). 소켓을 만들지 않고 정해 둔 답·거절·오류를 돌려준다.
//! 문맥 고르기·가림은 앞에서 끝났고([`Ready`]) 검증은 진짜 제공자와 같은 [`pipeline`]을 거친다(D3의 화면 e2e와 명령 시험이 쓴다).
//!
//! 개발 서버에서 켜는 법(D3): `BITGEUL_AI_FAKE=1`이면 `FakeProvider::append_to_selection(" (고침)")`을 꽂는다 —
//! 고칠 문단마다 고른 글(고르지 않았으면 문단) 뒤에 " (고침)"을 붙이는 제안을 하나씩 낸다. 녹음 요약(E3)은 따로 꽂지 않아도 [`FakeSummary::Sample`]로,
//! 받은 공문 정리는 [`FakeDigest::Sample`]로 답한다.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;

use super::{digest, fill, pipeline, summary, Aim, AiPart, AiProvider, Digest, Digested, Filled, Filling, KeyCheck, Ready, SuggestResp, SummaryReq, SummaryResp};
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

/// 가짜 제공자가 공문 정리 요청에 돌려줄 것.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FakeDigest {
    /// 모델이 낸 답 글(할 일 JSON) 그대로. 검증을 거친다.
    Json(String),
    /// 이 오류를 돌려준다.
    Error(ErrorCode),
    /// 기본 답([`sample_digest`]): 보낸 글에서 고른 할 일들과 지어낸 것 둘.
    Sample,
}

pub struct FakeProvider {
    answer: Mutex<FakeAnswer>,
    calls: AtomicUsize,
    summary: Mutex<FakeSummary>,
    summary_calls: AtomicUsize,
    digest: Mutex<FakeDigest>,
    digest_calls: AtomicUsize,
    fill_calls: AtomicUsize,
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
            digest: Mutex::new(FakeDigest::Sample),
            digest_calls: AtomicUsize::new(0),
            fill_calls: AtomicUsize::new(0),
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

    /// 다음 공문 정리 답을 바꾼다.
    pub fn set_digest(&self, answer: FakeDigest) {
        *self.digest.lock().unwrap_or_else(|e| e.into_inner()) = answer;
    }

    /// "보냈을" 고치기 요청 수.
    pub fn calls(&self) -> usize {
        self.calls.load(Ordering::SeqCst)
    }

    /// `ask`까지 간 요약 요청 수.
    pub fn summary_calls(&self) -> usize {
        self.summary_calls.load(Ordering::SeqCst)
    }

    /// "보냈을" 공문 정리 요청 수.
    pub fn digest_calls(&self) -> usize {
        self.digest_calls.load(Ordering::SeqCst)
    }

    /// "보냈을" 양식 채우기 요청 수.
    pub fn fill_calls(&self) -> usize {
        self.fill_calls.load(Ordering::SeqCst)
    }

    /// 마지막으로 "보냈을" 사용자 메시지(가린 뒤, 고치기·요약·공문 정리 모두).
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

/// 검토의 답: 보낸 글에서 흔한 잘못 몇 가지만 찾는다. 없으면 고칠 곳이 없다고 답한다.
fn sample_review(ready: &Ready) -> String {
    const WRONG: [(&str, &str, &str); 5] = [
        ("몇일", "며칠", "맞춤법: '며칠'이 맞습니다."),
        ("되요", "돼요", "맞춤법: '되어요'가 줄어 '돼요'입니다."),
        ("할수", "할 수", "띄어쓰기: '수'는 띄어 씁니다."),
        ("않된다", "안 된다", "맞춤법: '안 된다'로 씁니다."),
        ("바램니다", "바랍니다", "맞춤법: '바라다'에서 온 말입니다."),
    ];
    let mut changes = Vec::new();
    for p in ready.context().sent.iter() {
        let Some((a, b)) = p.sel else { continue };
        let own: String = p.text.chars().skip(a as usize).take((b - a) as usize).collect();
        for (find, replace, reason) in WRONG {
            if own.contains(find) && p.text.matches(find).count() == 1 {
                changes.push(serde_json::json!({ "paragraph": p.label, "find": find, "replace": replace, "reason": reason }));
            }
        }
    }
    serde_json::json!({ "changes": changes, "note": "" }).to_string()
}

/// 보낸 글에서 고른 답. 진짜 모델처럼 보낸 글만 보고 고르되, 문서에 없는 기한을 붙인 할 일 하나(`안내`)와 근거가 없는 할 일 하나를 섞는다:
/// 검증이 그 둘을 걸러 내는 것을 화면 시험이 본다. 고를 것이 없으면 할 일도 없다.
fn sample_digest(parts: &[AiPart]) -> String {
    let copy = |k: usize, text: &str| serde_json::json!({ "p": format!("p{}", k + 1), "text": text });
    let after = |name: &str| (parts.iter().enumerate()).find_map(|(k, p)| Some(copy(k, p.text.strip_prefix(name)?.trim())));
    let who = parts.iter().position(|p| p.text == "담당").and_then(|k| Some(copy(k + 1, &parts.get(k + 1)?.text)));
    let mut asks = Vec::new();
    for (k, p) in parts.iter().enumerate() {
        let (what, who, due) = if p.text.contains("제출해") {
            ("붙임 자료 제출하기", who.clone(), time_in(&p.text))
        } else if p.text.contains("신청 기간") {
            ("기간 안에 신청하기", None, time_in(&p.text))
        } else if p.text.contains("명단") {
            ("참가 명단 내기", None, p.text.find("12월").and_then(|a| Some(p.text[a..].split("까지").next()?.to_owned())))
        } else if p.text.contains("안내해") {
            ("학급에 안내하기", None, Some("12. 30.(수)".to_owned()))
        } else {
            continue;
        };
        let place = p.text.contains("공문으로").then(|| copy(k, "공문으로"));
        asks.push(serde_json::json!({ "what": what, "quote": copy(k, &p.text), "who": who, "due": due.map(|d| copy(k, &d)), "where": place }));
    }
    if !asks.is_empty() {
        let due = asks[0]["due"].clone();
        asks.push(serde_json::json!({ "what": "결과 보고서 내기", "quote": copy(0, "결과 보고서를 내 주시기 바랍니다."), "who": null, "due": due, "where": null }));
    }
    let gist = if asks.is_empty() { "할 일이 없는 문서입니다." } else { "자료를 내고 신청을 하라는 문서입니다." };
    serde_json::json!({ "from": after("발신:"), "title": after("제목"), "gist": gist, "asks": asks }).to_string()
}

/// 숫자로 시작해 날짜에 쓰는 글자만 이어진 첫 글(다섯 자 이상).
fn time_in(text: &str) -> Option<String> {
    let runs = text.split(|c: char| !(c.is_ascii_digit() || " .:~()월화수목금토일년".contains(c)));
    runs.map(|r| r.trim_start_matches(|c: char| !c.is_ascii_digit()).trim_end()).find(|r| r.chars().count() >= 5).map(str::to_owned)
}

impl AiProvider for FakeProvider {
    fn send(&self, ready: &Ready) -> Result<SuggestResp, ErrorCode> {
        let answer = self.answer.lock().unwrap_or_else(|e| e.into_inner()).clone();
        let json = match answer {
            FakeAnswer::Json(s) => Ok(s),
            FakeAnswer::Error(code) => Err(code),
            FakeAnswer::AppendToSelection(_) if ready.aim() == Aim::Review => Ok(sample_review(ready)),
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

    /// 자료에서 `이름은 값` 꼴만 찾는다(값은 쉼표, 마침표, 줄 끝까지). 빈칸 하나에는 자료에 없는 말을 붙여(`값 드림`) 화면이 그것을 가리는지 본다.
    fn fill(&self, filling: &Filling) -> Result<Filled, ErrorCode> {
        fill::pipeline(filling, |p| {
            self.fill_calls.fetch_add(1, Ordering::SeqCst);
            self.sent.lock().unwrap_or_else(|e| e.into_inner()).push(p.user.clone());
            if let FakeAnswer::Error(code) = self.answer.lock().unwrap_or_else(|e| e.into_inner()).clone() {
                return Err(code);
            }
            let mut fills = Vec::new();
            for (part, line) in filling.parts().iter().zip(p.user.lines().skip(1)) {
                let id = line.split('"').nth(1).unwrap_or_default();
                let name = part.text.split(" / ").next().unwrap_or_default();
                let hit = ["은 ", "는 "].iter().find_map(|j| filling.material().split_once(&format!("{name}{j}")));
                let Some(value) = hit.and_then(|(_, rest)| rest.split(['.', ',', '\n']).next()) else { continue };
                fills.push(serde_json::json!({ "blank": id, "value": if name == "보낸 사람" { format!("{value} 드림") } else { value.to_owned() } }));
            }
            Ok(serde_json::json!({ "fills": fills, "note": "" }).to_string())
        })
    }

    fn digest(&self, digest: &Digest) -> Result<Digested, ErrorCode> {
        let answer = match self.digest.lock().unwrap_or_else(|e| e.into_inner()).clone() {
            FakeDigest::Json(s) => Ok(s),
            FakeDigest::Error(code) => Err(code),
            FakeDigest::Sample => Ok(sample_digest(&digest.parts())),
        };
        digest::pipeline(digest, |p| {
            self.digest_calls.fetch_add(1, Ordering::SeqCst);
            self.sent.lock().unwrap_or_else(|e| e.into_inner()).push(p.user.clone());
            answer
        })
    }
}
