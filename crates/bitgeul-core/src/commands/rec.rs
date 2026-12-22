//! 녹음·음성 모델(`rec_*`·`model_*`). E1·E2가 채운다.
//! 새 명령은 `dispatch`에 `match name { "이름" => Some(…), _ => None }` 꼴로 더한다
//! (설정·비밀 값 저장소·실행기·캐시 폴더는 `core.config()`, 인자는 `super::parse`, 결과는 `super::json`/`super::json_short`, 오류는 `CmdError::new(ErrorCode::…)`).
//! 자기 이름이 아니면 `None`을 돌려준다 — 그러면 `UNKNOWN_COMMAND`가 된다.
//!
//! 녹음(E1, 규칙은 `crate::rec`):
//! - `rec_start { docId }` → `{ recId }`. 없는 문서 `UNKNOWN_DOC`, 이미 녹음 중(여는 중·멈추는 중, 모두 제거가
//!   지우는 중 포함) `REC_BUSY`, 장치 없음·권한 거절 `NO_MIC`.
//! - `rec_stop {}` → `RecInfo { recId, docId, ms, hasTranscript }`. 녹음 중이 아니면(여는 중·이미 멈추는 중 포함) `BAD_ARGS`.
//! - `rec_status { since? }` → `{ recording, recId, ms, transcribing, lines: [{ startMs, endMs, text }] }`. `lines`는 `since`번째 줄부터
//!   (앞서 받은 줄 수를 넘기면 새 줄만, 없으면 0). 전사기가 없으면 늘 빈 목록. 장치를 여는 중이거나 멈추는 중에도 바로 답한다.
//!   멈추는 중에는 `recording: true`, 멈춘 뒤에는 `recording: false`이되 `recId`·`ms`·`lines`는 방금 녹음의 것을
//!   다음 녹음이 시작될 때까지 준다. 한 번도 녹음하지 않았으면 `recId: null`과 빈 목록.
//!   `transcribing`은 그 녹음의 전사가 아직 도는가다. 멈춘 뒤에도 참이면(`rec_stop`은 20초까지만 기다린다) 이어서 물어야
//!   늦은 줄을 받는다. 거짓이 된 답의 `lines`가 마지막이고, 그때는 받아 적은 글도 파일에 있다.
//! - `rec_level {}` → `{ level }`(0~1). 최근 100ms의 목소리 크기를 로그로 편 값, 녹음 중이 아니면 0. 원자 값을 읽기만 한다
//!   (화면이 녹음 중에 초당 10번 묻는다).
//! - `rec_audio { recId, fromMs, ms }` → `{ wav, fromMs, ms, totalMs }`(H1). 16kHz 한 채널 16비트 WAV 조각(base64). `ms`는 1~30000으로 자르고,
//!   파일 끝을 넘으면 있는 만큼만, `fromMs`가 끝을 넘으면 빈 조각(`ms: 0`). 번호 꼴이 아니면 `BAD_ARGS`, 쓰는 중인 녹음이면 `REC_BUSY`,
//!   녹음이 없으면 `NOT_FOUND`. 경로는 받지 않고 파일은 조각만 읽는다(`crate::rec::audio`).
//! - `rec_list { docId }` → `[RecInfo]`(그 문서 번호에 이어진 녹음, 오래된 것부터). 문서 번호가 없는 새 문서는 빈 목록.
//!
//! 전사(E2, 규칙은 `crate::rec`·`crate::stt`): `rec_start` 때 `CoreConfig::stt`의 공장이 전사기를 만들 수 있으면
//! (기본: 음성 모델 파일이 있고 `stt-whisper`가 켜짐) 전사 스레드를 띄운다. 없으면 녹음만 한다.
//!
//! 음성 모델(E2, 규칙은 `crate::stt::model`):
//! - `model_status {}` → `{ present, bytes, received, downloading, available, error }`.
//! - `model_download {}` → 같은 모양. 뒤에서 받기 시작하고 바로 돌아온다(이미 받는 중이면 그대로 `downloading: true`,
//!   이미 있으면 받지 않는다). 모델이 정해지지 않았으면 `MODEL_UNAVAILABLE`. 실패는 다음 `model_status`의 `error`로.
//! - `model_delete {}` → 같은 모양. 받는 중이면 그만두게 하고, 받아 둔 모델 파일을 지운다.
//!
//! 답에 경로가 없다.

use serde::Deserialize;
use serde_json::Value;

use super::Core;
use crate::protocol::{CmdError, DocArgs, ErrorCode};
use crate::rec::{audio, store, RecInfo};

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
        "rec_audio" => rec_audio(core, args),
        "model_status" => {
            let cfg = core.config();
            super::json(&cfg.stt.status(&cfg.data_dir))
        }
        "model_download" => {
            let cfg = core.config();
            cfg.stt.download(&cfg.data_dir, &cfg.cache_dir).map_err(CmdError::new).and_then(|s| super::json(&s))
        }
        "model_delete" => {
            let cfg = core.config();
            cfg.stt.delete(&cfg.data_dir).map_err(CmdError::new).and_then(|s| super::json(&s))
        }
        _ => return None,
    })
}

fn rec_start(core: &Core, args: Value) -> Result<Value, CmdError> {
    let a: DocArgs = super::parse(args)?;
    let archive = core.docs.archive_id(&a.doc_id).map_err(CmdError::new)?;
    let cfg = core.config();
    let load = cfg.stt.transcriber_load(&cfg.data_dir);
    let rec_id = cfg
        .recorder
        .start_transcribed(&cfg.data_dir, &a.doc_id, archive, cfg.clock.now_ms(), load)
        .map_err(CmdError::new)?;
    Ok(serde_json::json!({ "recId": rec_id }))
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

fn rec_list(core: &Core, args: Value) -> Result<Value, CmdError> {
    let a: DocArgs = super::parse(args)?;
    let Some(archive) = core.docs.archive_id(&a.doc_id).map_err(CmdError::new)? else {
        return super::json(&Vec::<RecInfo>::new());
    };
    let list: Vec<RecInfo> = store::list(&core.config().data_dir, &archive)
        .into_iter()
        .map(|(m, has_transcript)| RecInfo { rec_id: m.rec_id, doc_id: a.doc_id.clone(), ms: m.ms, has_transcript })
        .collect();
    super::json(&list)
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
    // 쓰고 있는 녹음은 소리 머리가 아직 덜 찼다.
    if cfg.recorder.is_writing(&a.rec_id) {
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
