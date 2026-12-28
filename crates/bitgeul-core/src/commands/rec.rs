//! 녹음·음성 모델(`rec_*`·`model_*`). E1·E2가 채운다.
//! 새 명령은 `dispatch`에 `match name { "이름" => Some(…), _ => None }` 꼴로 더한다
//! (설정·비밀 값 저장소·실행기·캐시 폴더는 `core.config()`, 인자는 `super::parse`, 결과는 `super::json`/`super::json_short`, 오류는 `CmdError::new(ErrorCode::…)`).
//! 자기 이름이 아니면 `None`을 돌려준다 — 그러면 `UNKNOWN_COMMAND`가 된다.
//!
//! 녹음(E1, 규칙은 `crate::rec`):
//! - `rec_start { docId }` → `{ recId }`. 없는 문서 `UNKNOWN_DOC`, 이미 녹음 중(여는 중·멈추는 중, 모두 제거가
//!   지우는 중 포함) `REC_BUSY`, 장치 없음 `NO_MIC`, 시스템이 마이크를 막음 `MIC_DENIED`(녹음 폴더를 만들지 않는다).
//! - `rec_stop {}` → `RecInfo { recId, docId, ms, hasTranscript }`. 녹음 중이 아니면(여는 중·이미 멈추는 중 포함) `BAD_ARGS`.
//! - `rec_status { since? }` → `{ recording, recId, ms, transcribing, lines: [{ startMs, endMs, text }], rev, tail, silent, stage, transcribedMs }`.
//!   장치를 여는 중이거나 멈추는 중에도 바로 답한다. 멈추는 중에는 `recording: true`, 멈춘 뒤에는 `recording: false`이되 나머지는
//!   방금 녹음의 것을 다음 녹음이 시작될 때까지 준다. 한 번도 녹음하지 않았으면 `recId: null`과 빈 목록.
//!   - `lines`는 `since`번째 줄부터(앞서 받은 줄 수를 넘기면 새 줄만, 없으면 0). `rev`가 앞서 본 값과 다르면 줄 목록이 통째로
//!     바뀐 것이므로 비우고 `since` 0으로 다시 묻는다. `tail`은 확정되지 않은 글(`{ startMs, text }` 또는 `null`).
//!   - `transcribing`은 그 녹음의 전사가 아직 도는가다. 멈춘 뒤에도 참이면 이어서 물어야 늦은 줄과 바로잡은 줄을 받는다.
//!     거짓이 된 답의 `lines`가 마지막이고, 그때는 받아 적은 글도 파일에 있다.
//!   - `stage`: `off`(모델 없음) · `waiting`(모델 받는 중) · `live` · `catchup`(밀린 소리 따라잡기) · `refine`(멈춘 뒤 다시 듣기) ·
//!     `done` · `failed`(전사기가 망가짐, 그때까지의 줄은 남는다). `transcribedMs`는 글로 바꾼 소리의 끝이다(전체는 `ms`).
//!   - `silent`: 녹음 중 3초 넘게 0인 표본만 들어왔다(마이크가 꺼졌거나 막혔다).
//! - `rec_level {}` → `{ level }`(0~1). 최근 100ms의 목소리 크기를 로그로 편 값, 녹음 중이 아니면 0. 원자 값을 읽기만 한다
//!   (화면이 녹음 중에 초당 10번 묻는다).
//! - `rec_audio { recId, fromMs, ms }` → `{ wav, fromMs, ms, totalMs }`(H1). 16kHz 한 채널 16비트 WAV 조각(base64). `ms`는 1~30000으로 자르고,
//!   파일 끝을 넘으면 있는 만큼만, `fromMs`가 끝을 넘으면 빈 조각(`ms: 0`). 번호 꼴이 아니면 `BAD_ARGS`, 녹음 중인 것이면 `REC_BUSY`,
//!   녹음이 없으면 `NOT_FOUND`. 경로는 받지 않고 파일은 조각만 읽는다(`crate::rec::audio`).
//! - `rec_list { docId? }` → `[RecItem { recId, startedAtMs, ms, hasTranscript, hasSummary, firstText, mine }]`, **새것부터**.
//!   `docId`를 주면 그 문서의 것만(`mine: true`), 안 주면 모든 녹음(`mine: false`). 새 문서의 녹음도 이어진다.
//! - `rec_open { recId }` → `{ item: RecItem, lines }`(`item.mine`은 false). 없는 녹음 `NOT_FOUND`, 번호 꼴이 아니면 `BAD_ARGS`, 녹음 중인 것 `REC_BUSY`.
//! - `rec_delete { recId }` → `{}`. 소리·글·요약을 지운다. 없는 녹음 `NOT_FOUND`, 번호 꼴이 아니면 `BAD_ARGS`, 녹음 중이거나 전사 중인 것 `REC_BUSY`.
//! - `rec_edit { recId, edits: [{ line, was, text }], spread }` → `{ recId, lines, word, undo }`(R3b). 받아 적은 줄을 고쳐 저장한다.
//!   `was`는 화면이 보던 글이다: 그사이 달라진 줄은 건너뛰고, 맞는 줄이 하나도 없거나 글이 2000자를 넘으면 `BAD_ARGS`.
//!   `spread`이고 고친 것이 낱말이면 다른 곳의 같은 낱말도 바꾼다(규칙은 `crate::rec::spread`). `word`는 그 낱말과 바뀐 곳의 수
//!   (`{ from, to, count }`, 손수 고친 곳까지, 낱말이 아니면 `null`), `undo`는 함께 바뀐 곳만 되돌리는 `edits`다.
//!   만들어 둔 요약은 그대로 두고 `ai_summarize`의 답에 `stale`로 알린다.
//!   없는 녹음·글이 없는 녹음 `NOT_FOUND`, 번호 꼴이 아니면 `BAD_ARGS`, 녹음 중이거나 전사 중인 것 `REC_BUSY`.
//! - `rec_words {}` → `{ words }`, `rec_words_set { words }` → `{ words }`(다듬은 것). 낱말 목록(R3b, `crate::rec::vocab`). 다음 받아 적기부터
//!   쓴다. 200개나 한 낱말 40자를 넘으면 쓰지 않고 `BAD_ARGS`.
//!
//! 전사(규칙은 `crate::rec::transcribe`·`crate::stt`): 녹음마다 전사 스레드가 뜬다. 음성 모델이 아직 없으면 기다리다가, 놓이면
//! 처음 소리부터 따라잡는다. 멈춘 뒤에는 처음부터 다시 듣고 줄을 바꿔 놓는다(새 녹음을 시작하면 그만둔다).
//! - `rec_transcribe { recId }` → `RecInfo`(`docId`는 빈 글). 저장된 녹음을 처음부터 듣고 글로 만든다. 바로 답하고 진행은
//!   `rec_status`(`recording: false`, `stage: "refine"`)로 준다. 이미 그 녹음을 듣고 있으면 그대로 두고 답한다.
//!   없는 녹음 `BAD_ARGS`, 녹음 중·다른 녹음을 듣는 중 `REC_BUSY`, 모델 없음(받는 중 포함) `MODEL_MISSING`.
//!
//! 음성 모델(E2, 규칙은 `crate::stt::model`):
//! - `model_status {}` → `{ present, bytes, received, kept, downloading, available, error }`(`kept`: 받아 두어 이어 받을 바이트).
//! - `model_download {}` → 같은 모양. 뒤에서 받기 시작하고 바로 돌아온다(이미 받는 중이면 그대로 `downloading: true`,
//!   이미 있으면 받지 않는다). 모델이 정해지지 않았으면 `MODEL_UNAVAILABLE`. 실패는 다음 `model_status`의 `error`로.
//! - `model_cancel {}` → 같은 모양. 받는 중이면 그만두게 한다. 받은 만큼은 남고, 다음 `model_download`가 잇는다.
//! - `model_delete {}` → 같은 모양. 받는 중이면 그만두게 하고, 받다 만 것과 받아 둔 모델 파일을 지운다.
//!
//! 답에 경로가 없다.

use serde::Deserialize;
use serde_json::Value;

use super::Core;
use crate::ai::summary;
use crate::config::CoreConfig;
use crate::protocol::{CmdError, DocArgs, ErrorCode};
use crate::rec::{audio, item, store, vocab, LineEdit, RecItem, VoiceAsk};

pub(super) fn dispatch(core: &Core, name: &str, args: Value) -> Option<Result<Value, CmdError>> {
    Some(match name {
        "rec_start" => rec_start(core, args),
        "rec_stop" => {
            let cfg = core.config();
            cfg.recorder.stop(&cfg.data_dir).map_err(CmdError::new).and_then(|i| super::json(&i))
        }
        "rec_status" => rec_status(core, args),
        "rec_level" => Ok(serde_json::json!({ "level": core.config().recorder.level() })),
        "rec_list" => rec_list(core, args),
        "rec_open" => rec_open(core, args),
        "rec_delete" => rec_delete(core, args),
        "rec_edit" => rec_edit(core, args),
        "rec_words" => Ok(serde_json::json!({ "words": vocab::load(&core.config().data_dir) })),
        "rec_words_set" => rec_words_set(core, args),
        "rec_transcribe" => rec_transcribe(core, args),
        "rec_audio" => rec_audio(core, args),
        "model_status" => {
            let cfg = core.config();
            super::json(&cfg.stt.status(&cfg.data_dir, &cfg.cache_dir))
        }
        "model_download" => {
            let cfg = core.config();
            cfg.stt.download(&cfg.data_dir, &cfg.cache_dir).map_err(CmdError::new).and_then(|s| super::json(&s))
        }
        "model_cancel" => {
            let cfg = core.config();
            super::json(&cfg.stt.cancel(&cfg.data_dir, &cfg.cache_dir))
        }
        "model_delete" => {
            let cfg = core.config();
            cfg.stt.delete(&cfg.data_dir, &cfg.cache_dir).map_err(CmdError::new).and_then(|s| super::json(&s))
        }
        _ => return None,
    })
}

fn rec_start(core: &Core, args: Value) -> Result<Value, CmdError> {
    let a: DocArgs = super::parse(args)?;
    let key = core.docs.rec_key_to_record(&a.doc_id).map_err(CmdError::new)?;
    let cfg = core.config();
    let rec_id = cfg
        .recorder
        .start_transcribed(&cfg.data_dir, &a.doc_id, key.clone(), cfg.clock.now_ms(), voice_ask(cfg))
        .map_err(CmdError::new)?;
    // 마이크를 여는 사이(맥의 첫 권한 창) 새 문서가 저장되어 번호가 바뀌었으면 따라간다.
    if let (Some(old), Ok(Some(now))) = (key, core.docs.rec_key(&a.doc_id)) {
        if old != now {
            store::relink(&cfg.data_dir, &old, &now);
        }
    }
    Ok(serde_json::json!({ "recId": rec_id }))
}

/// 전사기를 얻을 수 있는지 묻는 일(전사 스레드가 모델을 기다리며 되풀이해 부른다).
fn voice_ask(cfg: &CoreConfig) -> VoiceAsk {
    let (stt, data_dir) = (cfg.stt.clone(), cfg.data_dir.clone());
    Box::new(move || stt.voice(&data_dir))
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct RecArgs {
    rec_id: String,
}

fn rec_transcribe(core: &Core, args: Value) -> Result<Value, CmdError> {
    let a: RecArgs = super::parse(args)?;
    let cfg = core.config();
    let info = cfg.recorder.transcribe(&cfg.data_dir, &a.rec_id, voice_ask(cfg)).map_err(CmdError::new)?;
    super::json(&info)
}

#[derive(Debug, Default, Deserialize)]
struct StatusArgs {
    #[serde(default)]
    since: u32,
}

fn rec_status(core: &Core, args: Value) -> Result<Value, CmdError> {
    // `{}`·`null` 모두 받는다.
    let a: StatusArgs = if args.is_null() { StatusArgs::default() } else { super::parse(args)? };
    super::json(&core.config().recorder.status(a.since as usize))
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ListArgs {
    #[serde(default)]
    doc_id: Option<String>,
}

fn rec_list(core: &Core, args: Value) -> Result<Value, CmdError> {
    let a: ListArgs = if args.is_null() { ListArgs::default() } else { super::parse(args)? };
    let data_dir = &core.config().data_dir;
    let metas = match &a.doc_id {
        Some(doc_id) => match core.docs.rec_key(doc_id).map_err(CmdError::new)? {
            Some(key) => store::list(data_dir, &key),
            // 아직 여는 중이라 번호를 모른다.
            None => Vec::new(),
        },
        None => store::all(data_dir),
    };
    let items: Vec<RecItem> = metas.iter().map(|m| item(data_dir, m, a.doc_id.is_some()).0).collect();
    super::json(&items)
}

fn rec_open(core: &Core, args: Value) -> Result<Value, CmdError> {
    let a: RecArgs = super::parse(args)?;
    let cfg = core.config();
    let (_, meta) = store::find(&cfg.data_dir, &a.rec_id).map_err(CmdError::new)?;
    if cfg.recorder.is_capturing(&a.rec_id) {
        return Err(CmdError::new(ErrorCode::RecBusy));
    }
    let (item, lines) = item(&cfg.data_dir, &meta, false);
    Ok(serde_json::json!({ "item": item, "lines": lines }))
}

fn rec_delete(core: &Core, args: Value) -> Result<Value, CmdError> {
    let a: RecArgs = super::parse(args)?;
    let cfg = core.config();
    cfg.recorder.delete(&cfg.data_dir, &a.rec_id).map_err(CmdError::new)?;
    Ok(serde_json::json!({}))
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct EditArgs {
    rec_id: String,
    edits: Vec<LineEdit>,
    #[serde(default)]
    spread: bool,
}

fn rec_edit(core: &Core, args: Value) -> Result<Value, CmdError> {
    let a: EditArgs = super::parse(args)?;
    let cfg = core.config();
    let _one = store::text_lock();
    let (before, done) = cfg.recorder.edit(&cfg.data_dir, &a.rec_id, &a.edits, a.spread).map_err(CmdError::new)?;
    if let Some(dir) = store::rec_dir(&cfg.data_dir, &a.rec_id) {
        summary::follow(&dir, &before, &done.lines);
    }
    super::json(&done)
}

/// 낱말은 사람 이름일 수 있어 `Debug`를 두지 않는다.
#[derive(Deserialize)]
struct WordsArgs {
    words: Vec<String>,
}

fn rec_words_set(core: &Core, args: Value) -> Result<Value, CmdError> {
    let a: WordsArgs = super::parse(args)?;
    let cfg = core.config();
    let words = cfg.recorder.set_words(&cfg.data_dir, &a.words).map_err(CmdError::new)?;
    Ok(serde_json::json!({ "words": words }))
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct AudioArgs {
    rec_id: String,
    from_ms: u64,
    ms: u64,
}

fn rec_audio(core: &Core, args: Value) -> Result<Value, CmdError> {
    let a: AudioArgs = super::parse(args)?;
    let cfg = core.config();
    // 번호 꼴을 보고 나서야 경로를 짠다(`rec_dir`가 `valid_rec_id`를 거친다).
    let dir = store::rec_dir(&cfg.data_dir, &a.rec_id).ok_or_else(|| CmdError::new(ErrorCode::BadArgs))?;
    // 받고 있는 녹음은 소리 머리가 아직 덜 찼다. 멈춘 뒤에는 정밀 전사 중에도 들을 수 있다.
    if cfg.recorder.is_capturing(&a.rec_id) {
        return Err(CmdError::new(ErrorCode::RecBusy));
    }
    let chunk = audio::read_chunk(&dir, a.from_ms, a.ms).map_err(CmdError::new)?;
    super::json(&chunk)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unknown_rec_names_fall_through() {
        let core = Core::new();
        assert!(dispatch(&core, "rec_nope", Value::Null).is_none());
        // 장치 없음이 기본: 없는 문서를 먼저 거른다.
        let e = dispatch(&core, "rec_start", serde_json::json!({ "docId": "nope" })).unwrap().unwrap_err();
        assert_eq!(e.code, ErrorCode::UnknownDoc);
        let e = dispatch(&core, "rec_stop", Value::Null).unwrap().unwrap_err();
        assert_eq!(e.code, ErrorCode::BadArgs);
        let s = dispatch(&core, "rec_status", Value::Null).unwrap().unwrap();
        assert_eq!(s["recording"], false);
        assert_eq!(s["lines"], serde_json::json!([]));
        assert_eq!(dispatch(&core, "rec_level", Value::Null).unwrap().unwrap(), serde_json::json!({ "level": 0.0 }));
    }
}
