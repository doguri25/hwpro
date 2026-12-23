//! 첫 바퀴 E1: 소리 받기와 보관(`rec_*`, `bitgeul_core::rec`).
//! `cargo test -p bitgeul-core --all-features --test rec_store`
//!
//! 마이크는 쓰지 않는다. 소리는 `SineSource`(실제 시간 사인파)로 넣고, 시험 폴더는 임시 폴더만 쓴다.
#![cfg(feature = "testkit")]

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use bitgeul_core::clock::ManualClock;
use bitgeul_core::commands::{dispatch, Core};
use bitgeul_core::config::CoreConfig;
use bitgeul_core::protocol::{DocStatus, ErrorCode};
use bitgeul_core::rec::resample::Resampler;
use bitgeul_core::rec::{store, Recorder, SineSource, CHUNK_SAMPLES, SAMPLE_RATE};
use bitgeul_core::testkit::hwpx_fixture;
use serde_json::{json, Value};
use tempfile::TempDir;

const LONG: Duration = Duration::from_secs(60);

struct Env {
    tmp: TempDir,
    data: PathBuf,
    core: Core,
}

/// 48kHz 두 채널 사인파를 내는 핵심부(바꾸기 길을 함께 지난다).
fn env() -> Env {
    let tmp = tempfile::tempdir().unwrap();
    let data = tmp.path().join("app").join("data");
    let mut cfg = CoreConfig::new(data.clone());
    cfg.clock = Arc::new(ManualClock::new(1_700_000_000_000));
    cfg.recorder = Arc::new(Recorder::new(SineSource::opener(48_000, 2)));
    Env { core: Core::with_config(cfg), tmp, data }
}

fn open_doc(t: &Env) -> (String, PathBuf) {
    let path = t.tmp.path().join("docs").join("회의.hwpx");
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(&path, hwpx_fixture(1)).unwrap();
    let id = t.core.docs.open_path(&path).doc_id;
    let s = t.core.docs.wait_settled(&id, LONG).unwrap();
    assert!(matches!(s.status, DocStatus::Ready { .. }), "Ready여야 한다: {s:?}");
    (id, path)
}

fn cmd(t: &Env, name: &str, args: Value) -> Result<Value, ErrorCode> {
    dispatch(&t.core, name, args).map_err(|e| e.code)
}

/// 녹음을 `ms`만큼 하고 멈춘 답과 녹음 폴더.
fn record(t: &Env, doc: &str, ms: u64) -> (Value, PathBuf) {
    let started = cmd(t, "rec_start", json!({ "docId": doc })).unwrap();
    let rec_id = started["recId"].as_str().unwrap().to_string();
    std::thread::sleep(Duration::from_millis(ms));
    let st = cmd(t, "rec_status", json!({})).unwrap();
    assert_eq!(st["recording"], true);
    assert_eq!(st["recId"], rec_id.as_str());
    assert_eq!(st["lines"], json!([]), "전사는 E2 — 지금은 늘 빈 목록");
    let info = cmd(t, "rec_stop", json!({})).unwrap();
    assert_eq!(info["recId"], rec_id.as_str());
    (info, t.data.join("recordings").join(rec_id))
}

#[cfg(unix)]
fn mode(p: &Path) -> u32 {
    use std::os::unix::fs::PermissionsExt;
    std::fs::metadata(p).unwrap().permissions().mode() & 0o777
}

#[test]
fn sine_source_writes_wav_16k_mono() {
    let t = env();
    let (doc, path) = open_doc(&t);
    let before = std::fs::read(&path).unwrap();
    let (info, dir) = record(&t, &doc, 600);
    assert_eq!(info["docId"], doc.as_str());
    assert_eq!(info["hasTranscript"], false);
    let ms = info["ms"].as_u64().unwrap();
    assert!((400..5_000).contains(&ms), "길이 {ms}ms");
    let mut r = hound::WavReader::open(dir.join("audio.wav")).unwrap();
    let spec = r.spec();
    assert_eq!((spec.sample_rate, spec.channels, spec.bits_per_sample), (16_000, 1, 16));
    assert_eq!(spec.sample_format, hound::SampleFormat::Int);
    let samples: Vec<i16> = r.samples::<i16>().map(|s| s.unwrap()).collect();
    assert_eq!(samples.len() as u64, ms * 16, "길이(ms)는 쓴 표본 수로 셈");
    // 사인파 크기 0.3 → 16비트로 약 9800. 조용하지 않고 넘치지 않는다.
    let peak = samples.iter().map(|s| s.unsigned_abs()).max().unwrap();
    assert!((8_000..=10_500).contains(&peak), "봉우리 {peak}");
    // 문서 파일에는 아무것도 넣지 않는다.
    t.core.docs.flush_all(LONG);
    assert_eq!(std::fs::read(&path).unwrap(), before);
    assert_eq!(cmd(&t, "rec_status", json!({})).unwrap()["recording"], false);
}

#[test]
fn stop_finalizes_header() {
    let t = env();
    let (doc, _) = open_doc(&t);
    let (info, dir) = record(&t, &doc, 300);
    let wav = dir.join("audio.wav");
    let bytes = std::fs::read(&wav).unwrap();
    // RIFF 머리의 두 길이가 실제 파일과 맞는다(hound 머리: 44바이트, 표본 16비트).
    let riff = u32::from_le_bytes(bytes[4..8].try_into().unwrap()) as usize;
    assert_eq!(riff + 8, bytes.len());
    let r = hound::WavReader::open(&wav).unwrap();
    assert_eq!(r.duration() as u64 * 2 + 44, bytes.len() as u64);
    assert_eq!(r.duration() as u64, info["ms"].as_u64().unwrap() * 16);
    let meta: Value = serde_json::from_slice(&std::fs::read(dir.join("meta.json")).unwrap()).unwrap();
    assert_eq!(meta["finished"], true);
    assert_eq!(meta["ms"], info["ms"]);
    assert_eq!(meta["sampleRate"], 16_000);
}

/// 목소리 크기(두 번째 바퀴 V1): 녹음 중에는 사인파 크기 0.3만큼, 앞뒤로는 0.
#[test]
fn level_follows_the_voice_only_while_recording() {
    let t = env();
    let (doc, _) = open_doc(&t);
    let level = || cmd(&t, "rec_level", json!({})).unwrap()["level"].as_f64().unwrap();
    assert_eq!(level(), 0.0, "녹음 전");
    cmd(&t, "rec_start", json!({ "docId": doc })).unwrap();
    // 100ms가 다 차고 바쁜 기계에서 콜백이 늦어도 값이 나올 때까지 기다린다.
    let mut seen = 0.0f64;
    for _ in 0..200 {
        std::thread::sleep(Duration::from_millis(20));
        seen = seen.max(level());
        if seen > 0.9 {
            break;
        }
    }
    assert!((0.90..0.95).contains(&seen), "사인파 0.3 → {seen}");
    cmd(&t, "rec_stop", json!({})).unwrap();
    assert_eq!(level(), 0.0, "멈춘 바로 뒤");
}

#[test]
fn busy_when_recording() {
    let t = env();
    let (doc, _) = open_doc(&t);
    cmd(&t, "rec_start", json!({ "docId": doc })).unwrap();
    assert_eq!(cmd(&t, "rec_start", json!({ "docId": doc })).unwrap_err(), ErrorCode::RecBusy);
    cmd(&t, "rec_stop", json!({})).unwrap();
    assert_eq!(cmd(&t, "rec_stop", json!({})).unwrap_err(), ErrorCode::BadArgs, "녹음 중이 아니다");
    // 멈춘 뒤에는 다시 시작할 수 있고, 같은 ms에 시작해도 번호가 겹치지 않는다(시계가 멈춰 있다).
    let again = cmd(&t, "rec_start", json!({ "docId": doc })).unwrap();
    cmd(&t, "rec_stop", json!({})).unwrap();
    let list = cmd(&t, "rec_list", json!({ "docId": doc })).unwrap();
    let ids: Vec<&str> = list.as_array().unwrap().iter().map(|i| i["recId"].as_str().unwrap()).collect();
    assert_eq!(ids, ["1700000000000-1", "1700000000000-0"], "새것부터");
    assert_eq!(again["recId"], "1700000000000-1");
    // 기본 설정(장치 없음)은 NO_MIC이고 폴더를 남기지 않는다.
    let tmp = tempfile::tempdir().unwrap();
    let plain = Env { core: Core::with_config(CoreConfig::new(tmp.path().join("d"))), data: tmp.path().join("d"), tmp };
    let (doc, _) = open_doc(&plain);
    assert_eq!(cmd(&plain, "rec_start", json!({ "docId": doc })).unwrap_err(), ErrorCode::NoMic);
    assert!(!plain.data.join("recordings").exists() || std::fs::read_dir(plain.data.join("recordings")).unwrap().next().is_none());
    assert_eq!(cmd(&plain, "rec_start", json!({ "docId": "nope" })).unwrap_err(), ErrorCode::UnknownDoc);
}

#[cfg(unix)]
#[test]
fn folder_is_private() {
    let t = env();
    let (doc, _) = open_doc(&t);
    let (_, dir) = record(&t, &doc, 200);
    assert_eq!(mode(&t.data.join("recordings")), 0o700);
    assert_eq!(mode(&dir), 0o700);
    assert_eq!(mode(&dir.join("audio.wav")), 0o600);
    assert_eq!(mode(&dir.join("meta.json")), 0o600);
}

#[test]
fn meta_has_no_path() {
    let t = env();
    let (doc, _) = open_doc(&t);
    let (info, dir) = record(&t, &doc, 200);
    let text = std::fs::read_to_string(dir.join("meta.json")).unwrap();
    assert!(!text.contains('/') && !text.contains('\\'), "경로가 없어야 한다: {text}");
    assert!(!text.contains("회의"), "파일 이름도 없다: {text}");
    let meta: Value = serde_json::from_str(&text).unwrap();
    let aid = meta["archiveId"].as_str().expect("받은 문서는 문서 번호로 잇는다");
    assert_eq!(aid.len(), 32);
    assert_eq!(meta["recId"], info["recId"]);
    // 같은 문서 번호로 다시 찾는다(답에도 경로가 없다).
    let list = cmd(&t, "rec_list", json!({ "docId": doc })).unwrap();
    assert_eq!(
        list,
        json!([{ "recId": info["recId"], "startedAtMs": 1_700_000_000_000u64, "ms": info["ms"], "hasTranscript": false,
                 "hasSummary": false, "firstText": "", "mine": true }])
    );
    let ans = serde_json::to_string(&list).unwrap();
    assert!(!ans.contains('/'));
    assert_eq!(store::list(&t.data, "0".repeat(32).as_str()).len(), 0);
}

fn write_lines(dir: &Path, lines: Value) {
    std::fs::write(dir.join("transcript.json"), json!({ "version": 1, "lines": lines }).to_string()).unwrap();
}

#[test]
fn past_recordings_are_listed_and_opened() {
    let t = env();
    let (doc, _) = open_doc(&t);
    let (info, dir) = record(&t, &doc, 200);
    let long = "가나다라마바사아자차카타파하".repeat(4);
    write_lines(&dir, json!([{ "startMs": 0, "endMs": 10, "text": " " }, { "startMs": 10, "endMs": 20, "text": long }]));
    std::fs::write(dir.join("summary.json"), "{}").unwrap();
    // 다른 문서에서 한 녹음(새 문서).
    let other = cmd(&t, "doc_new", json!({ "format": "hwpx" })).unwrap()["docId"].as_str().unwrap().to_string();
    t.core.docs.wait_settled(&other, LONG).unwrap();
    let (second, second_dir) = record(&t, &other, 200);
    let ids = |args: Value| -> Vec<(String, bool)> {
        let list = cmd(&t, "rec_list", args).unwrap();
        list.as_array().unwrap().iter().map(|i| (i["recId"].as_str().unwrap().into(), i["mine"] == true)).collect()
    };
    let (a, b) = (info["recId"].as_str().unwrap().to_string(), second["recId"].as_str().unwrap().to_string());
    assert_eq!(ids(json!({})), [(b.clone(), false), (a.clone(), false)], "모든 녹음, 새것부터");
    assert_eq!(ids(Value::Null).len(), 2);
    assert_eq!(ids(json!({ "docId": doc })), [(a.clone(), true)]);
    assert_eq!(ids(json!({ "docId": other })), [(b.clone(), true)], "저장한 적 없는 새 문서의 녹음도 이어진다");
    assert_eq!(cmd(&t, "rec_list", json!({ "docId": "nope" })).unwrap_err(), ErrorCode::UnknownDoc);
    // 열기: 줄을 모두 주고, 목록에는 첫 글 40자만.
    let opened = cmd(&t, "rec_open", json!({ "recId": a })).unwrap();
    assert_eq!(opened["lines"].as_array().unwrap().len(), 2);
    let item = &opened["item"];
    assert_eq!((&item["hasTranscript"], &item["hasSummary"], &item["mine"]), (&json!(true), &json!(true), &json!(false)));
    assert_eq!(item["firstText"].as_str().unwrap(), long.chars().take(40).collect::<String>());
    // 녹음 중 앱이 꺼진 녹음: 길이는 소리 파일에서 안다.
    let mut meta = store::read_meta(&second_dir).unwrap();
    (meta.ms, meta.finished) = (0, false);
    store::write_meta(&second_dir, &meta).unwrap();
    let opened = cmd(&t, "rec_open", json!({ "recId": b })).unwrap();
    assert_eq!((&opened["item"]["ms"], &opened["lines"]), (&second["ms"], &json!([])));
    for (bad, code) in [("../x", ErrorCode::BadArgs), ("nope", ErrorCode::BadArgs), ("1-0", ErrorCode::NotFound)] {
        assert_eq!(cmd(&t, "rec_open", json!({ "recId": bad })).unwrap_err(), code, "{bad}");
        assert_eq!(cmd(&t, "rec_delete", json!({ "recId": bad })).unwrap_err(), code, "{bad}");
    }
}

/// 줄 글들(차례대로).
fn texts(lines: &Value) -> Vec<&str> {
    lines.as_array().unwrap().iter().map(|l| l["text"].as_str().unwrap()).collect()
}

fn edit(t: &Env, id: &str, line: u32, was: &str, text: &str) -> Result<Value, ErrorCode> {
    cmd(t, "rec_edit", json!({ "recId": id, "edits": [{ "line": line, "was": was, "text": text }], "spread": true }))
}

#[test]
fn edited_word_changes_everywhere_and_undo_keeps_the_edited_line() {
    let t = env();
    let (doc, _) = open_doc(&t);
    let (info, dir) = record(&t, &doc, 200);
    let id = info["recId"].as_str().unwrap();
    let talk = ["행전실에서 받았습니다.", "행전실은 행전실장이", "그날 행전실, 행전실", "끝"];
    let lines: Vec<Value> = talk.iter().enumerate().map(|(i, x)| json!({ "startMs": i * 10, "endMs": i * 10 + 10, "text": x })).collect();
    write_lines(&dir, json!(lines));
    let done = edit(&t, id, 0, talk[0], "  행정실에서\n받았습니다. ").unwrap();
    let want = ["행정실에서 받았습니다.", "행정실은 행전실장이", "그날 행정실, 행정실", "끝"];
    assert_eq!(texts(&done["lines"]), want);
    assert_eq!(done["word"], json!({ "from": "행전실", "to": "행정실", "count": 4 }));
    assert_eq!((&done["recId"], &done["lines"][1]["startMs"]), (&json!(id), &json!(10)), "시각과 줄 번호는 그대로");
    // 파일에 남아 다시 열어도 그대로다. 쓰다 만 임시 파일은 없다.
    assert_eq!(texts(&cmd(&t, "rec_open", json!({ "recId": id })).unwrap()["lines"]), want);
    assert!(std::fs::read_dir(&dir).unwrap().all(|e| !e.unwrap().file_name().to_string_lossy().ends_with(".tmp")));
    // 되돌리면 손수 고친 한 곳만 남는다.
    let back = cmd(&t, "rec_edit", json!({ "recId": id, "edits": done["undo"] })).unwrap();
    assert_eq!(texts(&back["lines"]), [want[0], talk[1], talk[2], talk[3]]);
    assert_eq!((&back["word"], &back["undo"]), (&Value::Null, &json!([])));
    assert_eq!(texts(&cmd(&t, "rec_open", json!({ "recId": id })).unwrap()["lines"])[1], talk[1]);
    // 되돌리기를 또 눌러도 바뀌지 않는다(그 글이 아니다).
    assert_eq!(cmd(&t, "rec_edit", json!({ "recId": id, "edits": done["undo"] })).unwrap_err(), ErrorCode::BadArgs);
    // 한 줄에 두 번: 하나만 고치면 나머지도 바뀌고, 되돌리면 그 하나만 남는다.
    let done = edit(&t, id, 2, talk[2], "그날 행정실, 행전실").unwrap();
    assert_eq!(texts(&done["lines"])[2], "그날 행정실, 행정실");
    let back = cmd(&t, "rec_edit", json!({ "recId": id, "edits": done["undo"] })).unwrap();
    assert_eq!(texts(&back["lines"])[1..3], [talk[1], "그날 행정실, 행전실"]);
}

#[test]
fn edit_checks_what_the_screen_saw() {
    let t = env();
    let (doc, _) = open_doc(&t);
    let (info, dir) = record(&t, &doc, 200);
    let id = info["recId"].as_str().unwrap();
    assert_eq!(edit(&t, id, 0, "", "글").unwrap_err(), ErrorCode::NotFound, "글이 없는 녹음");
    write_lines(&dir, json!([{ "startMs": 0, "endMs": 10, "text": "하나" }, { "startMs": 10, "endMs": 20, "text": "둘" }]));
    let file = std::fs::read(dir.join("transcript.json")).unwrap();
    for (bad, code) in [("../x", ErrorCode::BadArgs), ("nope", ErrorCode::BadArgs), ("1-0", ErrorCode::NotFound)] {
        assert_eq!(edit(&t, bad, 0, "하나", "글").unwrap_err(), code, "{bad}");
    }
    assert_eq!(edit(&t, id, 0, "다른 글", "글").unwrap_err(), ErrorCode::BadArgs, "그사이 달라졌다");
    assert_eq!(edit(&t, id, 9, "하나", "글").unwrap_err(), ErrorCode::BadArgs, "없는 줄");
    assert_eq!(edit(&t, id, 0, "하나", &"가".repeat(2001)).unwrap_err(), ErrorCode::BadArgs, "너무 긴 줄");
    assert_eq!(std::fs::read(dir.join("transcript.json")).unwrap(), file, "거절하면 쓰지 않는다");
    // 비운 줄은 자리를 지킨다(요약의 근거가 줄 번호를 쓴다).
    let done = edit(&t, id, 0, "하나", " ").unwrap();
    assert_eq!((texts(&done["lines"]), &done["word"]), (vec!["", "둘"], &Value::Null));
    assert_eq!(cmd(&t, "rec_open", json!({ "recId": id })).unwrap()["item"]["firstText"], "둘");
}

#[test]
fn word_list_is_kept_private_and_within_limits() {
    let t = env();
    let words = || cmd(&t, "rec_words", json!({})).unwrap()["words"].clone();
    let set = |w: Value| cmd(&t, "rec_words_set", json!({ "words": w }));
    assert_eq!(words(), json!([]));
    assert_eq!(set(json!([" 행정실 ", "", "김\t민수", "행정실", "  "])).unwrap(), json!({ "words": ["행정실", "김 민수"] }));
    assert_eq!(words(), json!(["행정실", "김 민수"]));
    let file = t.data.join("words.json");
    #[cfg(unix)]
    assert_eq!(mode(&file), 0o600);
    // 한도를 넘으면 자르지 않고 거절하고, 있던 것은 그대로다.
    assert_eq!(set(json!(["가".repeat(41)])).unwrap_err(), ErrorCode::BadArgs);
    let many: Vec<String> = (0..201).map(|n| format!("낱말{n}")).collect();
    assert_eq!(set(json!(many)).unwrap_err(), ErrorCode::BadArgs);
    assert_eq!(words(), json!(["행정실", "김 민수"]));
    set(json!(many[..200])).unwrap();
    assert_eq!(words().as_array().unwrap().len(), 200);
    // 모두 제거가 지우는 동안에는 쓰지 않는다.
    let hold = t.core.config().recorder.hold_start().unwrap();
    assert_eq!(set(json!([])).unwrap_err(), ErrorCode::RecBusy);
    drop(hold);
    // 깨진 파일은 빈 목록이고, 다시 적으면 낫는다.
    std::fs::write(&file, "{").unwrap();
    assert_eq!(words(), json!([]));
    assert_eq!(set(json!(["교무실"])).unwrap(), json!({ "words": ["교무실"] }));
    assert_eq!(words(), json!(["교무실"]));
}

#[test]
fn deleting_takes_only_our_files() {
    let t = env();
    let (doc, _) = open_doc(&t);
    let (info, dir) = record(&t, &doc, 200);
    let id = info["recId"].as_str().unwrap().to_string();
    write_lines(&dir, json!([{ "startMs": 0, "endMs": 10, "text": "글" }]));
    std::fs::write(dir.join(".transcript.json.bitgeul-1-2.tmp"), "쓰다 만 글").unwrap();
    // 녹음 중인 것은 열지도 지우지도 못하고, 그동안 앞 녹음은 지울 수 있다.
    let now = cmd(&t, "rec_start", json!({ "docId": doc })).unwrap()["recId"].clone();
    assert_eq!(cmd(&t, "rec_open", json!({ "recId": now })).unwrap_err(), ErrorCode::RecBusy);
    assert_eq!(cmd(&t, "rec_delete", json!({ "recId": now })).unwrap_err(), ErrorCode::RecBusy);
    assert_eq!(cmd(&t, "rec_delete", json!({ "recId": id })).unwrap(), json!({}));
    assert!(!dir.exists());
    cmd(&t, "rec_stop", json!({})).unwrap();
    assert_eq!(cmd(&t, "rec_status", json!({})).unwrap()["recId"], now);
    // 우리 것이 아닌 파일은 남긴다. 링크는 링크만 지운다.
    let dir = t.data.join("recordings").join(now.as_str().unwrap());
    std::fs::write(dir.join("내 메모.txt"), "메모").unwrap();
    let outside = t.tmp.path().join("밖.json");
    std::fs::write(&outside, "밖").unwrap();
    #[cfg(unix)]
    std::os::unix::fs::symlink(&outside, dir.join("summary.json")).unwrap();
    cmd(&t, "rec_delete", json!({ "recId": now })).unwrap();
    let left: Vec<_> = std::fs::read_dir(&dir).unwrap().map(|e| e.unwrap().file_name()).collect();
    assert_eq!(left, ["내 메모.txt"]);
    assert_eq!(std::fs::read_to_string(&outside).unwrap(), "밖");
    assert_eq!(cmd(&t, "rec_list", json!({})).unwrap(), json!([]));
    assert_eq!(cmd(&t, "rec_status", json!({})).unwrap()["recId"], Value::Null, "지운 녹음을 방금 녹음으로 보이지 않는다");
    // 녹음 폴더 자리에 놓인 링크는 따라가지 않는다.
    #[cfg(unix)]
    {
        let real = t.tmp.path().join("남의 폴더");
        std::fs::create_dir(&real).unwrap();
        let meta = store::RecMeta {
            version: 1, rec_id: "5-0".into(), archive_id: None, started_at_ms: 5, ms: 0, sample_rate: 16_000, finished: true,
        };
        store::write_meta(&real, &meta).unwrap();
        std::os::unix::fs::symlink(&real, t.data.join("recordings").join("5-0")).unwrap();
        assert_eq!(cmd(&t, "rec_list", json!({})).unwrap(), json!([]));
        assert_eq!(cmd(&t, "rec_delete", json!({ "recId": "5-0" })).unwrap_err(), ErrorCode::NotFound);
        assert!(real.join("meta.json").is_file());
    }
}

/// 새 문서에서 한 녹음은 저장할 때마다 새 파일의 번호로 옮겨 적힌다. 그 파일을 다시 열면 그 문서의 녹음이다.
#[test]
fn recording_of_a_new_doc_follows_its_file() {
    use bitgeul_core::protocol::{EditCmd, TextPos};
    let t = env();
    let doc = cmd(&t, "doc_new", json!({ "format": "hwpx" })).unwrap()["docId"].as_str().unwrap().to_string();
    t.core.docs.wait_settled(&doc, LONG).unwrap();
    let type_in = |text: &str| {
        let at = TextPos { section: 0, para: 0, offset: 0, cell: vec![] };
        t.core.docs.edit(&doc, vec![EditCmd::InsertText { at, text: text.into() }]).unwrap();
        assert!(t.core.docs.flush_all(LONG));
    };
    let (before, _) = record(&t, &doc, 150);
    // 녹음하는 동안 저장된다.
    let during = cmd(&t, "rec_start", json!({ "docId": doc })).unwrap()["recId"].clone();
    type_in("첫 글");
    cmd(&t, "rec_stop", json!({})).unwrap();
    let (after, _) = record(&t, &doc, 150);
    type_in("더 쓴 글 ");
    let want = json!([after["recId"], during, before["recId"]]);
    let ids = |core: &Core, doc: &str| -> Value {
        let list = dispatch(core, "rec_list", json!({ "docId": doc })).unwrap();
        list.as_array().unwrap().iter().map(|i| i["recId"].clone()).collect()
    };
    assert_eq!(ids(&t.core, &doc), want);
    // 파일을 다른 이름으로 옮겨 받은 문서처럼 연다.
    let file = std::fs::read_dir(t.data.join("untitled")).unwrap().next().unwrap().unwrap().path();
    let path = t.tmp.path().join("새로 연 문서.hwpx");
    std::fs::copy(file, &path).unwrap();
    let opened = t.core.docs.open_path(&path).doc_id;
    t.core.docs.wait_settled(&opened, LONG).unwrap();
    assert_eq!(ids(&t.core, &opened), want);
}

#[test]
fn resample_48k_stereo_to_16k_mono_length() {
    // 1초 = 48000 프레임 × 2채널을 10ms씩 콜백처럼 넣는다.
    let input: Vec<f32> = (0..48_000 * 2).map(|i| ((i / 2) as f32 * 0.05).sin() * 0.5).collect();
    let mut r = Resampler::new(SAMPLE_RATE);
    let mut out = Vec::new();
    for part in input.chunks(480 * 2) {
        r.push(part, 48_000, 2, &mut out);
    }
    assert!((out.len() as i64 - 16_000).abs() <= 1, "{}", out.len());
}

#[test]
fn tap_receives_chunks_after_stop() {
    // 전사(E2)가 받아 갈 조각: 멈출 때 남은 것이 마지막 조각으로 온다(5초가 안 돼도).
    let tmp = tempfile::tempdir().unwrap();
    let rec = Recorder::new(SineSource::opener(16_000, 1));
    let (tx, rx) = std::sync::mpsc::channel();
    rec.start(tmp.path(), "d1", None, 5, Some(tx)).unwrap();
    std::thread::sleep(Duration::from_millis(300));
    let info = rec.stop(tmp.path()).unwrap();
    let chunks: Vec<_> = rx.try_iter().collect();
    assert_eq!(chunks.len(), 1);
    assert_eq!(chunks[0].start_ms, 0);
    assert!(chunks[0].pcm.len() < CHUNK_SAMPLES);
    assert_eq!(chunks[0].pcm.len() as u64, info.ms * 16);
    // 문서 번호를 모르는 녹음은 메타에 null.
    let meta = store::read_meta(&store::rec_dir(tmp.path(), &info.rec_id).unwrap()).unwrap();
    assert_eq!(meta.archive_id, None);
}
