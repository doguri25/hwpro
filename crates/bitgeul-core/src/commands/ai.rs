//! AI 도움과 키 보관(`ai_*`·`secret_*`). D1·D2·D3·E3가 채운다. 비밀 값은 응답·오류에 싣지 않는다.
//! 새 명령은 `dispatch`에 `match name { "이름" => Some(…), _ => None }` 꼴로 더한다
//! (설정·비밀 값 저장소·실행기·캐시 폴더는 `core.config()`, 인자는 `super::parse`, 결과는 `super::json`/`super::json_short`, 오류는 `CmdError::new(ErrorCode::…)`).
//! 자기 이름이 아니면 `None`을 돌려준다 — 그러면 `UNKNOWN_COMMAND`가 된다.
//!
//! 키 보관(D1):
//! - `secret_status { provider, retry? }` → `{ saved, available }`. 값·길이·앞뒤 글자는 주지 않는다.
//!   저장소에 닿지 못하면 오류가 아니라 `{ saved: false, available: false }`.
//! - `secret_set { provider, key }` → `{ saved: true }`. 키는 앞뒤 공백을 지운 뒤 1~512자, 제어 문자(줄바꿈 포함)가 없어야 한다.
//!   거절은 `BAD_ARGS`이고 넣은 글을 되비추지 않는다. 저장소를 못 쓰면 `KEY_STORE_UNAVAILABLE`.
//! - `secret_delete { provider }` → `{ saved: false }`. 저장소를 못 쓰면 `KEY_STORE_UNAVAILABLE`.
//! - `secret_test { provider }` → `{ state: "valid" | "invalid" | "unusable" | "unknown" }`. 저장된 키로 모델 정보 하나를 묻는다(글을 보내지 않고
//!   토큰을 쓰지 않는다). 연결하지 못했거나 서비스 쪽 사정이면 `unknown`이다. 키가 없으면 소켓을 만들기 전에 `AI_NO_KEY`. 키를 지우거나 바꾸지 않는다.
//! - `provider`는 지금 `"anthropic"` 하나. 다른 값은 `BAD_ARGS`.
//!
//! 말로 고치기(D3). 두 걸음이다: 보낼 것을 짜서 화면에 보이고(`ai_prepare`, 통신 없음), 화면이 그 번호를 주면 그대로 보낸다
//! (`ai_suggest`). 글을 주고받지 않으므로 화면에 준 적 없는 문서 글이 나갈 길이 없다.
//! - `ai_prepare { docId, prompt, from?, to?, cells?, bare?, typing? }` → `AiPrepared`(`crate::ai::ready`):
//!   `{ state: "ready", prepId, revision, kind, parts: [{ at, role, chars, text }], selection, request, chars, masked, confirm }` 또는
//!   `{ state: "miss", why, word?, count? }`. `from`은 커서나 고른 글의 한쪽 끝, `to`는 다른 끝이다. 고른 글이 있으면 그 문단과 앞뒤 한
//!   문단이고, 없으면 요청 말로 추린 문단이다(`crate::ai::pick`). `bare`면 고른 글에 앞뒤 문단을 붙이지 않고 고칠 문단만 싣는다(잠긴 문단도
//!   뺀다). `cells { table, range }`는 고른 칸들이고, 있으면 `from`과 `to`를 보지 않고 그 칸들의 글이 있는 문단만 싣는다(잠긴 문단은 뺀다.
//!   칸이 모두 비었으면 `miss`의 `blank`). 글은 모두 가린 뒤의 것이다. 핵심부는 짠 것을 넷까지 메모리에 들고 있는다. `typing`은 글을 치는
//!   동안 저절로 묻는 것: 문서의 조합 중인 글자를 건드리지 않고(`AI_STALE`), 운영체제가 암호를 물어야 키가 있는지 알 수 있으면 묻지 않고
//!   `AI_NO_KEY`다.
//!   거절: 키가 없으면 `AI_NO_KEY`, 고칠 수 없는 문서면 `NOT_EDITABLE`, 고른 글이 모두 잠겼으면 `PART_LOCKED`(섞였으면 잠긴 문단은
//!   앞뒤 흐름으로만), 고른 양이 넘으면 `AI_TOO_LONG`, 머리말이나 각주를 골랐으면 `BAD_POSITION`.
//!   `purpose: "review"`면 맞춤법과 문장 검토다. `prompt`는 덧붙일 말이고 없어도 된다. 고른 글이나 고른 칸이 있으면 그것만(앞뒤 문단 없이),
//!   없으면 본문과 표 칸의 글자가 있는 문단을 처음부터(`from`만 주면 그 문단부터) 20,000자, 400문단까지 싣는다. `kind`는 `review`이고, 더
//!   남았으면 `rest { count, at }`에 남은 문단의 수와 이어서 볼 자리가 있다. 이어 볼 때 그 수를 `left`로 함께 주면, 그사이 앞의 문단이 지워졌어도 보지 않은 문단을
//!   건너뛰지 않는다. `bare`나 `typing`을 함께 주면 `BAD_ARGS`.
//!   `purpose: "brief"`면 받은 공문 정리에 보낼 문서 글 전체다(아래). 없으면 고치기다.
//!   `purpose: "fill"`이면 양식 채우기(아래)이고 `prompt`는 붙여 넣은 자료다.
//! - `ai_suggest { docId, prepId }` → `SuggestResp { id, changes: [{ start, end, find, replace, reason, edits: [{ start, end, text, expect }] }], note, dropped, more }`.
//!   짜 둔 것을 그대로 보낸다. 한 번 보내면 버린다. 짠 뒤 문서가 바뀌었거나 없는 번호면 보내지 않고 `AI_STALE`(화면은 다시 짜서
//!   보인다). 요청은 관리자의 AI 스레드 하나에서 돈다(문서 고치기를 막지 않는다). 제공자는 `CoreConfig::ai`(시험·개발 서버의 가짜),
//!   없으면 `ClaudeProvider::new(secret)`. 키가 없으면 소켓을 만들기 전에 `AI_NO_KEY`. 기다리는 동안 문서가 바뀌면 `AI_STALE`,
//!   `ai_cancel`로 그만두면 `AI_CANCELLED`.
//!   받은 제안은 모두 문서에 넣을 수 있는 것이다. 문서와 맞지 않거나 잠긴 곳을 건드리는 제안은 빼고 `dropped`에 센다. 한 번에 50곳까지 살피고, 넘어서 살피지 않은 수는 `more`다. 모두 빠졌으면
//!   `AI_NOT_FOUND`, AI가 고칠 것이 없다고 답했으면 `changes`가 비고 `note`에 까닭이 있다.
//! - `ai_doc { docId, off? }` → `{ off, why }`. 이 문서의 AI를 끄거나(`true`) 켜고(`false`), 없으면 지금 값만 준다. `why`는 막힌 까닭의
//!   코드이고 막히지 않았으면 `null`이다. 끈 문서에서는 `ai_prepare`와
//!   `ai_suggest`, 그 문서에서 한 녹음의 `ai_summarize`가 보내지 않고 `AI_OFF`다(키가 있는지보다 먼저 본다). 끈 기록이 가득 차거나 깨져서
//!   모든 문서를 막은 때는 `AI_OFF_FULL`, `AI_OFF_UNREAD`다. 문서 파일에는 적지 않는다(`crate::ai::off`). 여는 중이면 `NOT_READY`, 적지
//!   못하면 `WRITE_FAILED`.
//! - `ai_off_clear` → `null`. 끈 기록을 비운다: 앞서 끈 문서도 모두 켜진다. 적지 못하면 `WRITE_FAILED`.
//! - `ai_cancel { target? }` → `null`. 진행 중·줄에 선 요청의 답을 모두 버린다(연결은 끊지 못할 수 있다).
//!   `target`이 없거나 `"suggest"`면 고치기만, `"summary"`면 녹음 요약만, `"brief"`면 공문 정리만, `"fill"`이면 양식 채우기만. 다른 값은 `BAD_ARGS`.
//! - 요청 말(`prompt`)은 앞뒤 공백을 지운 뒤 1~2000자. 없으면 `BAD_ARGS`, 넘으면 `AI_TOO_LONG`. 문서 글·요청 말·키는 로그에 찍지 않는다.
//!
//! 받은 공문 정리(`/공문`의 할 일, 규칙은 `crate::ai::digest`). 고치기와 같은 두 걸음이고 문서를 바꾸지 않는다. 보기만 되는 문서에서도 된다.
//! - `ai_prepare { docId, purpose: "brief" }` → 위와 같은 `AiPrepared`. `kind`는 `brief`이고 `parts`는 본문과 표 칸의 비지 않은 문단 모두(가린
//!   뒤), `request`는 핵심부에 정해 둔 부탁, `outside`는 살피지 않은 글(글상자, 머리말, 각주 따위)의 문단 수다. 글이 없으면 `miss`의 `blank`.
//!   60,000자를 넘으면 자르지 않고 `AI_TOO_LONG`(문단 수는 따지지 않는다). `prompt`나 자리를 함께 주면 `BAD_ARGS`. 문서에서 조합 중이면 `AI_STALE`.
//! - `ai_brief { docId, prepId }` → `DocBrief { docId, revision, from?, title?, gist, asks: [{ what, quote?, who?, due?, where?, ruled, grounded }], others,
//!   more, outside }`. 짜 둔 것을 그대로 보낸다(한 번 보내면 버린다). `what`과 `gist`만 AI가 적은 글이고 나머지는 문서에서 잘라 낸 글과 자리다.
//!   짠 뒤 문서가 바뀌었거나 없는 번호, 고치기로 짠 번호면 보내지 않고 `AI_STALE`. 기다리는 동안 문서를 고쳐도 답을 준다: 자리는 `revision`의 것이다.
//!   앞서 보낸 것이 아직 돌고 있으면 `AI_BUSY`. 끈 문서, 키, 그만두기는 고치기와 같다.
//!
//! 양식 채우기(`/채우기`, 규칙은 `crate::form`과 `crate::ai::fill`):
//! - `form_read { docId, text? }` → `FormSheet { docId, revision, blanks: [{ at, kind, names, pad }], locked, fills: [{ blank, value, sure }], unclear,
//!   spare, over }`. 이름이 있는 빈칸 모두와, 자료에서 이름이 글자까지 맞는 값. 통신이 없고 키가 없어도 된다. AI를 끈 문서에서도 된다. 고칠 수 없는
//!   문서면 `NOT_EDITABLE`, 자료가 20,000자를 넘으면 `AI_TOO_LONG`.
//! - `ai_prepare { docId, purpose: "fill", prompt }` → `AiPrepared`. `kind`는 `fill`, `parts`는 규칙이 채우지 못한 빈칸의 이름(가린 뒤), `request`는
//!   자료(가린 뒤)다. 문서의 다른 글은 싣지 않는다. 남은 빈칸이 없으면 `miss`의 `blank`.
//! - `ai_fill { docId, prepId }` → `FormFilled { docId, revision, fills, note, dropped }`. 짜 둔 것을 그대로 보낸다(한 번 보내면 버린다). `blank`는 같은
//!   `revision`의 `form_read`의 차례다. 자료에 적힌 그대로가 아닌 값은 `sure: false`다. 기다리는 동안 문서를 고쳐도 된다. 도는 것이 있으면
//!   `AI_BUSY`. 그만두기는 `ai_cancel { target: "fill" }`.
//!
//! 녹음 요약(E3, 규칙은 `crate::ai::summary`):
//! - `ai_summarize { recId, again? }` → `SummaryResp { recId, summary, decisions: [{ text, sources: [{ line, startMs }], grounded }],
//!   todos: [{ text, owner?, due?, sources, grounded }] }`. 받아 적은 글만 가려서 보낸다(소리는 보내지 않는다).
//!   같은 전사로 만들어 둔 `summary.json`이 있고 `again`이 아니면 보내지 않고 그것을 준다(키가 없어도 된다).
//!   AI를 끈 문서의 녹음도 그렇다(보내지 않으므로).
//!   만든 뒤 사용자가 글을 고쳤으면(`rec_edit`) 그래도 그것을 주고 `stale: true`를 붙인다.
//! - 거절: 번호 꼴이 틀리면 `BAD_ARGS`(경로를 짜기 전), 그 녹음 폴더에 아직 쓰고 있으면(녹음 중·멈추는 중·멈춘 뒤 받아 적기
//!   마무리 중) `REC_BUSY`, 받아 적은 글이 없으면 `NO_TRANSCRIPT`, 20만 자를 넘으면 `BAD_ARGS`, 앞 요약이 아직 돌고 있으면
//!   `AI_BUSY`, 그만뒀으면 `AI_CANCELLED`, 나머지는 고치기와 같다.
//! - 저장이 안 돼도(그사이 폴더가 지워짐 등) 답은 준다. 지워진 폴더를 다시 만들지 않는다.

use std::sync::Arc;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::Core;
use crate::ai::{summary, AiProvider, ClaudeProvider, KeyCheck, SummaryReq};
use crate::form::FormFilled;
use crate::protocol::{CellSel, CmdError, ErrorCode, TextPos};
use crate::rec::{read_transcript, store};
use crate::secret::{wipe, SecretKey};
use crate::session::AiAsk;

/// 키 길이 상한(글자 수, 앞뒤 공백을 지운 뒤).
pub const SECRET_KEY_MAX_CHARS: usize = 512;
/// 요청 말 길이 상한(글자 수, 앞뒤 공백을 지운 뒤).
pub const PROMPT_MAX_CHARS: usize = 2000;

pub(super) fn dispatch(core: &Core, name: &str, args: Value) -> Option<Result<Value, CmdError>> {
    Some(match name {
        "secret_status" => secret_status(core, args),
        "secret_set" => secret_set(core, args),
        "secret_delete" => secret_delete(core, args),
        "secret_test" => secret_test(core, args),
        "ai_doc" => ai_doc(core, args),
        "ai_off_clear" => core.docs.clear_ai_off().map(|()| Value::Null).map_err(CmdError::new),
        "ai_prepare" => ai_prepare(core, args),
        "ai_suggest" => ai_suggest(core, args),
        "ai_brief" => ai_brief(core, args),
        "form_read" => form_read(core, args),
        "ai_fill" => ai_fill(core, args),
        "ai_summarize" => ai_summarize(core, args),
        "ai_cancel" => ai_cancel(core, args),
        _ => return None,
    })
}

/// `secret_status`의 인자. `retry`: 읽지 못한 답을 버리고 다시 읽는다("다시 확인" 단추).
#[derive(Debug, Deserialize)]
struct StatusArgs {
    provider: String,
    #[serde(default)]
    retry: bool,
}

/// `secret_delete`·`secret_test`의 인자. 값이 없으니 `Debug`를 붙여도 된다.
#[derive(Debug, Deserialize)]
struct ProviderArgs {
    provider: String,
}

/// `secret_set`의 인자. `Debug`는 키를 가린다. 버릴 때 키 자리를 덮는다.
#[derive(Deserialize)]
struct SetArgs {
    provider: String,
    key: String,
}

impl std::fmt::Debug for SetArgs {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SetArgs").field("provider", &self.provider).field("key", &"••••••••").finish()
    }
}

impl Drop for SetArgs {
    fn drop(&mut self) {
        wipe(&mut self.key);
    }
}

#[derive(Serialize)]
struct Status {
    saved: bool,
    available: bool,
}

#[derive(Serialize)]
struct Saved {
    saved: bool,
}

fn provider_key(provider: &str) -> Result<SecretKey, CmdError> {
    match provider {
        "anthropic" => Ok(SecretKey::Anthropic),
        _ => Err(CmdError::new(ErrorCode::BadArgs)),
    }
}

fn secret_status(core: &Core, args: Value) -> Result<Value, CmdError> {
    let a: StatusArgs = super::parse(args)?;
    let k = provider_key(&a.provider)?;
    let store = &core.config().secret;
    // "있는가"만 본다(읽은 값은 곧바로 버려진다: `Secret`이 버릴 때 덮는다). 한 번 읽은 답을 다시 쓴다.
    let status = if !store.available() {
        Status { saved: false, available: false }
    } else {
        if a.retry {
            core.config().key_presence.retry();
        }
        match core.config().key_presence.saved(store.as_ref(), k) {
            Ok(saved) => Status { saved, available: true },
            Err(_) => Status { saved: false, available: false },
        }
    };
    super::json(&status)
}

fn secret_set(core: &Core, args: Value) -> Result<Value, CmdError> {
    // `parse`의 오류는 serde 원문을 버리고 `BAD_ARGS`만 준다(넣은 글이 오류에 실리지 않는다).
    // 인자 `Value` 안의 키 사본은 `parse`가 가져가며 `SetArgs`로 옮겨진다.
    let a: SetArgs = super::parse(args)?;
    let k = provider_key(&a.provider)?;
    let key = a.key.trim();
    if !key_shape_ok(key) {
        return Err(CmdError::new(ErrorCode::BadArgs));
    }
    let store = &core.config().secret;
    if !store.available() {
        return Err(CmdError::new(ErrorCode::KeyStoreUnavailable));
    }
    let done = store.set(k, key);
    core.config().key_presence.forget();
    done.map_err(|_| CmdError::new(ErrorCode::KeyStoreUnavailable))?;
    // 받은 키는 여기서 바로 버린다(`SetArgs`의 `Drop`이 덮는다).
    drop(a);
    super::json(&Saved { saved: true })
}

fn secret_delete(core: &Core, args: Value) -> Result<Value, CmdError> {
    let a: ProviderArgs = super::parse(args)?;
    let k = provider_key(&a.provider)?;
    let store = &core.config().secret;
    if !store.available() {
        return Err(CmdError::new(ErrorCode::KeyStoreUnavailable));
    }
    let done = store.delete(k);
    core.config().key_presence.forget();
    done.map_err(|_| CmdError::new(ErrorCode::KeyStoreUnavailable))?;
    super::json(&Saved { saved: false })
}

#[derive(Serialize)]
struct Tested {
    state: KeyCheck,
}

/// 부른 스레드에서 바로 묻는다: 녹음 요약이 도는 AI 스레드 뒤에 줄 서지 않는다.
fn secret_test(core: &Core, args: Value) -> Result<Value, CmdError> {
    let a: ProviderArgs = super::parse(args)?;
    provider_key(&a.provider)?;
    let state = provider(core).check_key().map_err(CmdError::new)?;
    super::json(&Tested { state })
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct DocArgs {
    doc_id: String,
    #[serde(default)]
    off: Option<bool>,
}

fn ai_doc(core: &Core, args: Value) -> Result<Value, CmdError> {
    let a: DocArgs = super::parse(args)?;
    if let Some(off) = a.off {
        core.docs.set_ai_off(&a.doc_id, off).map_err(CmdError::new)?;
    }
    let stop = core.docs.ai_stop(&a.doc_id).map_err(CmdError::new)?;
    Ok(serde_json::json!({ "off": stop.is_some(), "why": stop }))
}

/// 무엇에 쓸 글을 짜는가.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
enum Purpose {
    #[default]
    Edit,
    Review,
    Fill,
    Brief,
}

/// `ai_prepare`의 인자. 요청 말이 있으므로 `Debug`를 붙이지 않는다.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct PrepareArgs {
    doc_id: String,
    #[serde(default)]
    purpose: Purpose,
    #[serde(default)]
    prompt: String,
    #[serde(default)]
    from: Option<TextPos>,
    #[serde(default)]
    to: Option<TextPos>,
    #[serde(default)]
    cells: Option<CellSel>,
    #[serde(default)]
    bare: bool,
    #[serde(default)]
    typing: bool,
    #[serde(default)]
    left: Option<u32>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct SuggestArgs {
    doc_id: String,
    prep_id: String,
}

/// 쓸 제공자: 설정에 꽂힌 것(시험·개발 서버의 가짜), 없으면 실제 Claude 제공자(키는 요청 때 저장소에서 읽는다).
fn provider(core: &Core) -> Arc<dyn AiProvider> {
    let cfg = core.config();
    cfg.ai.clone().unwrap_or_else(|| Arc::new(ClaudeProvider::new(cfg.secret.clone()).remembering(cfg.key_presence.clone())))
}

fn ai_prepare(core: &Core, args: Value) -> Result<Value, CmdError> {
    let a: PrepareArgs = super::parse(args)?;
    let (brief, review) = (a.purpose == Purpose::Brief, a.purpose == Purpose::Review);
    if a.purpose == Purpose::Fill {
        return ai_prepare_fill(core, &a);
    }
    if a.left.is_some() && !(review && a.from.is_some() && a.to.is_none()) {
        return Err(CmdError::new(ErrorCode::BadArgs));
    }
    let request = a.prompt.trim();
    match request.chars().count() {
        // 공문 정리의 부탁은 핵심부에 정해 둔 글이다. 적은 말이나 자리를 함께 주면 받지 않는다.
        0 if brief && a.from.is_none() && a.to.is_none() && a.cells.is_none() && !a.bare && !a.typing => {}
        _ if brief => return Err(CmdError::new(ErrorCode::BadArgs)),
        // 검토는 덧붙인 말이 없어도 된다. 치는 동안 저절로 묻지 않고, 앞뒤 문단은 늘 뺀다.
        _ if review && (a.bare || a.typing) => return Err(CmdError::new(ErrorCode::BadArgs)),
        0 if !review => return Err(CmdError::new(ErrorCode::BadArgs)),
        n if n > PROMPT_MAX_CHARS => return Err(CmdError::new(ErrorCode::AiTooLong)),
        _ => {}
    }
    if let Some(code) = core.docs.ai_stop(&a.doc_id).map_err(CmdError::new)? {
        return Err(CmdError::new(code));
    }
    // 물어야만 알 수 있으면(`None`) 사람이 시킨 일은 이어 가고 보낼 때 읽는다. 치는 동안에는 없는 것으로 본다.
    match provider(core).has_key() {
        Some(true) => {}
        None if !a.typing => {}
        _ => return Err(CmdError::new(ErrorCode::AiNoKey)),
    }
    if brief {
        return super::json(&core.docs.ai_letter(&a.doc_id).map_err(CmdError::new)?);
    }
    let ask = AiAsk { request: request.to_owned(), from: a.from, to: a.to, cells: a.cells, bare: a.bare, typing: a.typing, review, left: a.left };
    super::json(&core.docs.ai_prepare(&a.doc_id, ask).map_err(CmdError::new)?)
}

/// 양식 채우기: `prompt`가 붙여 넣은 자료다. 자리를 함께 주면 받지 않는다.
fn ai_prepare_fill(core: &Core, a: &PrepareArgs) -> Result<Value, CmdError> {
    if a.prompt.trim().is_empty() || a.from.is_some() || a.to.is_some() || a.cells.is_some() || a.bare || a.typing {
        return Err(CmdError::new(ErrorCode::BadArgs));
    }
    if a.prompt.chars().count() > crate::form::MAX_TEXT {
        return Err(CmdError::new(ErrorCode::AiTooLong));
    }
    if let Some(code) = core.docs.ai_stop(&a.doc_id).map_err(CmdError::new)? {
        return Err(CmdError::new(code));
    }
    if provider(core).has_key() == Some(false) {
        return Err(CmdError::new(ErrorCode::AiNoKey));
    }
    super::json(&core.docs.ai_prepare_fill(&a.doc_id, &a.prompt).map_err(CmdError::new)?)
}

/// `form_read`의 인자. 붙여 넣은 자료가 있으므로 `Debug`를 붙이지 않는다.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct FormArgs {
    doc_id: String,
    #[serde(default)]
    text: String,
}

fn form_read(core: &Core, args: Value) -> Result<Value, CmdError> {
    let a: FormArgs = super::parse(args)?;
    if a.text.chars().count() > crate::form::MAX_TEXT {
        return Err(CmdError::new(ErrorCode::AiTooLong));
    }
    super::json(&core.docs.form_read(&a.doc_id, &a.text).map_err(CmdError::new)?)
}

fn ai_fill(core: &Core, args: Value) -> Result<Value, CmdError> {
    let a: SuggestArgs = super::parse(args)?;
    let (revision, f) = core.docs.ai_fill(&a.doc_id, &a.prep_id, provider(core)).map_err(CmdError::new)?;
    super::json(&FormFilled { doc_id: a.doc_id, revision, fills: f.fills, note: f.note, dropped: f.dropped })
}

fn ai_suggest(core: &Core, args: Value) -> Result<Value, CmdError> {
    let a: SuggestArgs = super::parse(args)?;
    super::json(&core.docs.ai_send(&a.doc_id, &a.prep_id, provider(core)).map_err(CmdError::new)?)
}

fn ai_brief(core: &Core, args: Value) -> Result<Value, CmdError> {
    let a: SuggestArgs = super::parse(args)?;
    super::json(&core.docs.ai_brief(&a.doc_id, &a.prep_id, provider(core)).map_err(CmdError::new)?)
}

#[derive(Debug, Default, Deserialize)]
struct CancelArgs {
    #[serde(default)]
    target: Option<String>,
}

fn ai_cancel(core: &Core, args: Value) -> Result<Value, CmdError> {
    // `{}`·`null` 모두 받는다.
    let a: CancelArgs = if args.is_null() { CancelArgs::default() } else { super::parse(args)? };
    match a.target.as_deref() {
        None | Some("suggest") => core.docs.ai_cancel(),
        Some("summary") => core.docs.summary.cancel(),
        Some("brief") => core.docs.brief.cancel(),
        Some("fill") => core.docs.fill.cancel(),
        Some(_) => return Err(CmdError::new(ErrorCode::BadArgs)),
    }
    Ok(Value::Null)
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct SummarizeArgs {
    rec_id: String,
    #[serde(default)]
    again: bool,
}

fn ai_summarize(core: &Core, args: Value) -> Result<Value, CmdError> {
    let a: SummarizeArgs = super::parse(args)?;
    super::json(&summarize(core, a).map_err(CmdError::new)?)
}

fn summarize(core: &Core, a: SummarizeArgs) -> Result<summary::SummaryResp, ErrorCode> {
    let cfg = core.config();
    // 번호 꼴을 보고 나서야 경로를 짠다(`rec_dir`가 `valid_rec_id`를 거친다).
    let dir = store::rec_dir(&cfg.data_dir, &a.rec_id).ok_or(ErrorCode::BadArgs)?;
    let lane = &core.docs.summary;
    let ticket = lane.ticket();
    // 아직 쓰고 있는 녹음은 전사가 다 오지 않았다. 방금 멈춘 번호라는 것만으로는 막지 않는다.
    if cfg.recorder.is_writing(&a.rec_id) {
        return Err(ErrorCode::RecBusy);
    }
    let lines = read_transcript(&cfg.data_dir, &a.rec_id).ok_or(ErrorCode::NoTranscript)?.lines;
    summary::check_size(&lines)?;
    let req = SummaryReq { rec_id: a.rec_id, lines };
    if !a.again {
        if let Some(saved) = summary::load(&dir, &req) {
            return Ok(saved);
        }
    }
    let doc = || store::read_meta(&dir).and_then(|m| m.archive_id);
    let mut key = doc();
    loop {
        if let Some(code) = core.docs.ai_stop_rec(key.as_deref()) {
            return Err(code);
        }
        // 묻는 사이 새 문서가 저장되어 번호가 바뀌었으면 다시 본다.
        let now = doc();
        if now == key {
            break;
        }
        key = now;
    }
    let (sent, ai) = (req.clone(), provider(core));
    let mut resp = lane.run(ticket, move || ai.summarize(&sent))?;
    let _one = store::text_lock();
    // 요약하는 사이 글을 고쳤을 수 있다.
    let now = read_transcript(&cfg.data_dir, &req.rec_id).map_or_else(|| req.lines.clone(), |t| t.lines);
    // 저장은 덤이다: 못 해도(그사이 폴더가 지워짐 등) 답은 준다.
    let _ = summary::save(&dir, &req, &resp, &now);
    resp.stale = now != req.lines;
    Ok(resp)
}

/// 앞뒤 공백을 지운 키: 1~512자, 제어 문자(줄바꿈·탭 등)가 없다.
fn key_shape_ok(key: &str) -> bool {
    let n = key.chars().count();
    (1..=SECRET_KEY_MAX_CHARS).contains(&n) && !key.chars().any(char::is_control)
}

#[cfg(test)]
mod tests {
    use super::*;

    const FAKE: &str = "test-key-not-real";

    #[test]
    fn key_shape_limits() {
        assert!(key_shape_ok(FAKE));
        assert!(!key_shape_ok(""));
        assert!(!key_shape_ok("test-key\nnot-real"));
        assert!(!key_shape_ok("test-key\tnot-real"));
        assert!(key_shape_ok(&"a".repeat(SECRET_KEY_MAX_CHARS)));
        assert!(!key_shape_ok(&"a".repeat(SECRET_KEY_MAX_CHARS + 1)));
        // 글자 수로 센다(바이트가 아니다).
        assert!(key_shape_ok(&"가".repeat(SECRET_KEY_MAX_CHARS)));
    }

    #[test]
    fn set_args_debug_hides_key() {
        let a: SetArgs =
            serde_json::from_value(serde_json::json!({ "provider": "anthropic", "key": FAKE })).unwrap();
        let shown = format!("{a:?} {a:#?}");
        assert!(!shown.contains(FAKE), "{shown}");
        assert!(shown.contains("anthropic"));
    }
}
