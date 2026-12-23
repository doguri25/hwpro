//! 첫 바퀴 E2: 전사와 음성 모델 내려받기(`bitgeul_core::stt`, `rec_status`의 `lines`, `model_*`).
//! `cargo test -p bitgeul-core --all-features --test stt`
//!
//! 마이크·실제 모델·바깥 네트워크를 쓰지 않는다. 소리는 `SineSource`, 전사는 `FakeTranscriber`,
//! 내려받기는 이 시험 안의 가짜 HTTP 서버(`127.0.0.1`의 `TcpListener`)만 쓴다.
#![cfg(feature = "testkit")]

use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use bitgeul_core::clock::ManualClock;
use bitgeul_core::commands::{dispatch, Core};
use bitgeul_core::config::CoreConfig;
use bitgeul_core::net::NetPolicy;
use bitgeul_core::protocol::{DocStatus, ErrorCode};
use bitgeul_core::rec::{AudioSink, AudioSource, Recorder, SineSource};
use bitgeul_core::stt::fake::FakeTranscriber;
use bitgeul_core::stt::model::{ModelSpec, Resume};
use bitgeul_core::stt::{Hear, Pass, Seg, Stt, Transcriber, TranscriberFactory};
use bitgeul_core::testkit::hwpx_fixture;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use tempfile::TempDir;

const LONG: Duration = Duration::from_secs(60);
const LINES: [&str; 3] = ["첫째 줄입니다.", "둘째 줄입니다.", "셋째 줄입니다."];

struct Env {
    tmp: TempDir,
    data: PathBuf,
    core: Core,
}

fn env_with(stt: Stt) -> Env {
    let tmp = tempfile::tempdir().unwrap();
    let data = tmp.path().join("app").join("data");
    let mut cfg = CoreConfig::new(data.clone());
    cfg.clock = Arc::new(ManualClock::new(1_700_000_000_000));
    cfg.recorder = Arc::new(Recorder::new(SineSource::opener(48_000, 2)));
    cfg.stt = Arc::new(stt);
    Env { core: Core::with_config(cfg), tmp, data }
}

fn fake_env() -> Env {
    env_with(Stt::new().with_factory(FakeTranscriber::factory(LINES)))
}

fn cmd(t: &Env, name: &str, args: Value) -> Result<Value, ErrorCode> {
    dispatch(&t.core, name, args).map_err(|e| e.code)
}

fn open_doc(t: &Env) -> String {
    let path = t.tmp.path().join("docs").join("회의.hwpx");
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(&path, hwpx_fixture(1)).unwrap();
    let id = t.core.docs.open_path(&path).doc_id;
    let s = t.core.docs.wait_settled(&id, LONG).unwrap();
    assert!(matches!(s.status, DocStatus::Ready { .. }), "Ready여야 한다: {s:?}");
    id
}

fn wait_until(what: &str, limit: Duration, mut f: impl FnMut() -> bool) {
    let end = Instant::now() + limit;
    while !f() {
        assert!(Instant::now() < end, "기다리다 끝남: {what}");
        std::thread::sleep(Duration::from_millis(20));
    }
}

#[cfg(unix)]
fn mode(p: &Path) -> u32 {
    use std::os::unix::fs::PermissionsExt;
    std::fs::metadata(p).unwrap().permissions().mode() & 0o777
}

// ---- 전사 ----

#[test]
fn fake_transcriber_lines_flow_during_recording() {
    let t = fake_env();
    let doc = open_doc(&t);
    let rec = cmd(&t, "rec_start", json!({ "docId": doc })).unwrap();
    let rec_id = rec["recId"].as_str().unwrap().to_string();
    // 첫 문장이 끝나고 다음 말이 이어지면 줄로 확정된다 — 녹음은 계속 중이다.
    let mut st = Value::Null;
    wait_until("첫 줄", Duration::from_secs(20), || {
        st = cmd(&t, "rec_status", json!({})).unwrap();
        !st["lines"].as_array().unwrap().is_empty()
    });
    assert_eq!(st["recording"], true);
    assert_eq!(st["recId"], rec_id.as_str());
    let first = &st["lines"][0];
    assert_eq!(first["text"], LINES[0]);
    assert_eq!(first["startMs"], 0);
    assert_eq!(first["endMs"], 5000);
    // `since`: 받은 줄 수를 넘기면 새 줄만.
    let n = st["lines"].as_array().unwrap().len();
    let rest = cmd(&t, "rec_status", json!({ "since": n })).unwrap();
    assert_eq!(rest["lines"], json!([]));
    assert_eq!(cmd(&t, "rec_status", Value::Null).unwrap()["lines"].as_array().unwrap().len(), n);
    let info = cmd(&t, "rec_stop", json!({})).unwrap();
    assert_eq!(info["hasTranscript"], true);
    // 멈춘 뒤 남은 조각까지 전사된 글: 줄은 시간 차례이고 정해 둔 글을 차례로 돈다.
    let tr: Value =
        serde_json::from_slice(&std::fs::read(t.data.join("recordings").join(&rec_id).join("transcript.json")).unwrap())
            .unwrap();
    let lines = tr["lines"].as_array().unwrap();
    assert!(lines.len() >= 2, "첫 조각 + 멈출 때 남은 조각: {tr}");
    for (i, l) in lines.iter().enumerate() {
        assert_eq!(l["text"], LINES[i % LINES.len()]);
        assert_eq!(l["startMs"], (i as u64) * 5000);
    }
}

#[test]
fn transcript_json_written_after_stop() {
    let t = fake_env();
    let doc = open_doc(&t);
    let rec_id = cmd(&t, "rec_start", json!({ "docId": doc })).unwrap()["recId"].as_str().unwrap().to_string();
    let dir = t.data.join("recordings").join(&rec_id);
    std::thread::sleep(Duration::from_millis(700));
    // 5초가 안 되었으니 아직 줄도 전사 파일도 없다.
    assert_eq!(cmd(&t, "rec_status", json!({})).unwrap()["lines"], json!([]));
    assert!(!dir.join("transcript.json").exists());
    let info = cmd(&t, "rec_stop", json!({})).unwrap();
    assert_eq!(info["hasTranscript"], true, "멈출 때 남은 짧은 조각까지 전사하고 쓴다");
    let path = dir.join("transcript.json");
    let tr: Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    assert_eq!(tr["version"], 1);
    let lines = tr["lines"].as_array().unwrap();
    assert_eq!(lines.len(), 1);
    assert_eq!(lines[0]["text"], LINES[0]);
    assert_eq!(lines[0]["startMs"], 0);
    let end = lines[0]["endMs"].as_u64().unwrap();
    assert!(end > 0 && end <= info["ms"].as_u64().unwrap(), "끝 시각은 녹음 길이 안: {end}");
    #[cfg(unix)]
    assert_eq!(mode(&path), 0o600);
    let text = std::fs::read_to_string(&path).unwrap();
    assert!(!text.contains(t.tmp.path().to_str().unwrap()), "경로가 없다");
    // 목록에서도 전사가 있다고 보인다.
    let list = cmd(&t, "rec_list", json!({ "docId": doc })).unwrap();
    assert_eq!(list[0]["hasTranscript"], true);
    // E3이 읽는 길.
    let read = bitgeul_core::rec::read_transcript(&t.data, &rec_id).unwrap();
    assert_eq!(read.lines.len(), 1);
}

#[test]
fn no_model_recording_still_works() {
    // 기본: 받을 모델은 정해져 있지만(`model::MODEL`) 이 데이터 폴더에는 모델 파일이 없다 → 전사기 없음.
    let t = env_with(Stt::new());
    let doc = open_doc(&t);
    let rec_id = cmd(&t, "rec_start", json!({ "docId": doc })).unwrap()["recId"].as_str().unwrap().to_string();
    std::thread::sleep(Duration::from_millis(600));
    let st = cmd(&t, "rec_status", json!({})).unwrap();
    assert_eq!(st["recording"], true);
    assert_eq!(st["lines"], json!([]));
    let info = cmd(&t, "rec_stop", json!({})).unwrap();
    assert_eq!(info["hasTranscript"], false);
    assert!(info["ms"].as_u64().unwrap() >= 400);
    let dir = t.data.join("recordings").join(&rec_id);
    assert!(dir.join("audio.wav").is_file());
    assert!(!dir.join("transcript.json").exists());
    let r = hound::WavReader::open(dir.join("audio.wav")).unwrap();
    assert!(r.len() > 0);
}

// ---- 늦게 오는 모델, 정밀 전사, 저장된 녹음 ----

/// 시험이 소리를 바로 밀어 넣는 마이크(실제 시간을 기다리지 않는다).
#[derive(Clone, Default)]
struct Mic(Arc<Mutex<Option<AudioSink>>>);

impl AudioSource for Mic {
    fn start(&mut self, sink: AudioSink) -> Result<(), ErrorCode> {
        *self.0.lock().unwrap() = Some(sink);
        Ok(())
    }
    fn stop(&mut self) {
        *self.0.lock().unwrap() = None;
    }
}

impl Mic {
    /// 크기 `amp`의 소리(0이면 0만)를 `secs`초어치 넣는다.
    fn push(&self, secs: f32, amp: f32) {
        let pcm: Vec<f32> = (0..(secs * 16_000.0) as usize).map(|i| (i as f32 * 0.17).cos() * amp).collect();
        (self.0.lock().unwrap().as_mut().expect("녹음 중"))(&pcm, 16_000, 1);
    }
}

type HearFn = dyn Fn(&[f32], &Hear) -> Result<Vec<Seg>, ErrorCode> + Send + Sync;

/// 시험이 정한 대로 듣는 전사기와 그 공장. `ready`가 참이 되면 모델이 놓인 것이다.
#[derive(Clone)]
struct Ear {
    ready: Arc<AtomicBool>,
    hear: Arc<HearFn>,
    /// 들은 조각들(쓰임, 자리 ms, 길이 ms).
    heard: Arc<Mutex<Vec<(Pass, u64, u64)>>>,
}

fn ear(ready: bool, hear: impl Fn(&[f32], &Hear) -> Result<Vec<Seg>, ErrorCode> + Send + Sync + 'static) -> Ear {
    Ear { ready: Arc::new(AtomicBool::new(ready)), hear: Arc::new(hear), heard: Arc::default() }
}

impl Transcriber for Ear {
    fn transcribe(&mut self, _: &[f32]) -> Result<Vec<Seg>, ErrorCode> {
        unreachable!("전사 스레드는 `hear`를 부른다")
    }
    fn hear(&mut self, pcm: &[f32], how: &Hear) -> Result<Vec<Seg>, ErrorCode> {
        self.heard.lock().unwrap().push((how.pass, how.at_ms, pcm.len() as u64 / 16));
        (self.hear)(pcm, how)
    }
}

impl TranscriberFactory for Ear {
    fn ready(&self, _: &Path) -> bool {
        self.ready.load(Ordering::SeqCst)
    }
    fn open(&self, _: &Path) -> Result<Box<dyn Transcriber>, ErrorCode> {
        Ok(Box::new(self.clone()))
    }
}

/// 조각 하나에 한 줄.
fn line(text: &str, pcm: &[f32]) -> Result<Vec<Seg>, ErrorCode> {
    Ok(vec![Seg { start_ms: 0, end_ms: pcm.len() as u64 / 16, text: text.into() }])
}

/// 그만두라고 할 때까지(많아야 30초) 붙잡고 있는 인식.
fn until_quit(how: &Hear) -> Result<Vec<Seg>, ErrorCode> {
    let end = Instant::now() + Duration::from_secs(30);
    while !how.quit.load(Ordering::SeqCst) && Instant::now() < end {
        std::thread::sleep(Duration::from_millis(5));
    }
    Err(ErrorCode::EngineGone)
}

fn mic_env(stt: Stt) -> (Env, Mic) {
    let tmp = tempfile::tempdir().unwrap();
    let data = tmp.path().join("app").join("data");
    let mic = Mic::default();
    let mut cfg = CoreConfig::new(data.clone());
    cfg.clock = Arc::new(ManualClock::new(1_700_000_000_000));
    let m = mic.clone();
    let open = Arc::new(move || Ok(Box::new(m.clone()) as Box<dyn AudioSource>));
    cfg.recorder = Arc::new(Recorder::new(open).with_stop_wait(Duration::from_secs(5)));
    cfg.stt = Arc::new(stt);
    (Env { core: Core::with_config(cfg), tmp, data }, mic)
}

fn ear_env(e: &Ear) -> (Env, Mic, String) {
    let (t, mic) = mic_env(Stt::new().with_factory(Arc::new(e.clone())));
    let doc = open_doc(&t);
    (t, mic, doc)
}

fn start(t: &Env, doc: &str) -> String {
    cmd(t, "rec_start", json!({ "docId": doc })).unwrap()["recId"].as_str().unwrap().to_string()
}

fn status(t: &Env) -> Value {
    cmd(t, "rec_status", json!({})).unwrap()
}

fn wait_status(t: &Env, what: &str, f: impl Fn(&Value) -> bool) -> Value {
    let mut st = Value::Null;
    wait_until(what, Duration::from_secs(20), || {
        st = status(t);
        f(&st)
    });
    st
}

fn texts(lines: &Value) -> Vec<&str> {
    lines.as_array().unwrap().iter().map(|l| l["text"].as_str().unwrap()).collect()
}

/// 파일에 남은 글(없으면 `None`).
fn saved(t: &Env, rec_id: &str) -> Option<Vec<String>> {
    bitgeul_core::rec::read_transcript(&t.data, rec_id).map(|tr| tr.lines.into_iter().map(|l| l.text).collect())
}

#[test]
fn model_placed_during_recording_catches_up_from_the_start() {
    let e = ear(false, |pcm, _| line("들은 글", pcm));
    let (t, mic, doc) = ear_env(&e);
    let id = start(&t, &doc);
    let st = status(&t);
    assert_eq!((&st["stage"], &st["transcribing"], &st["transcribedMs"]), (&json!("off"), &json!(false), &json!(0)));
    mic.push(37.0, 0.3);
    std::thread::sleep(Duration::from_millis(1_300));
    assert_eq!(status(&t)["lines"], json!([]), "모델이 없으면 기다린다");
    e.ready.store(true, Ordering::SeqCst);
    let st = wait_status(&t, "따라잡기", |s| s["transcribedMs"].as_u64().unwrap() > 32_000 && s["stage"] == "live");
    assert_eq!((&st["recording"], &st["transcribing"]), (&json!(true), &json!(true)));
    assert_eq!(st["lines"][0]["startMs"], 0, "처음 소리부터");
    assert_eq!(st["rev"], 0);
    let heard = e.heard.lock().unwrap().clone();
    let mut at = 0;
    for (i, (pass, from, ms)) in heard.into_iter().enumerate() {
        assert!(pass == Pass::Live && from <= at && from + ms > at, "빠진 소리가 없다");
        assert!(ms <= 30_000 && (i > 0 || (from == 0 && ms >= 15_000)), "처음 소리부터 긴 조각으로 따라잡는다");
        at = from + ms;
    }
    let info = cmd(&t, "rec_stop", json!({})).unwrap();
    assert_eq!((&info["hasTranscript"], &info["ms"]), (&json!(true), &json!(37_000)));
    let st = wait_status(&t, "끝", |s| s["transcribing"] == false);
    assert_eq!((&st["stage"], &st["transcribedMs"], &st["rev"]), (&json!("done"), &json!(37_000), &json!(1)));
    assert_eq!(texts(&st["lines"]), saved(&t, &id).unwrap());
}

/// 받는 중이면 `waiting`이고, 멈춘 뒤에도 기다렸다가 모델이 놓이면 글이 된다.
#[test]
fn stopped_recording_waits_for_the_model_being_downloaded() {
    let e = ear(false, |pcm, _| line("늦게 들음", pcm));
    let server = serve(|_| Reply::Drip(4_000_000));
    let spec = spec(format!("{}/model", server.base), 4_000_000, sha_hex(b"never"));
    let policy = spec.policy().plus_test_base(&server.base).unwrap();
    let (t, mic) = mic_env(Stt::with_model(Some(spec), policy).with_factory(Arc::new(e.clone())));
    let doc = open_doc(&t);
    let id = start(&t, &doc);
    assert_eq!(status(&t)["stage"], "off");
    cmd(&t, "model_download", json!({})).unwrap();
    wait_status(&t, "받는 중", |s| s["stage"] == "waiting");
    mic.push(3.0, 0.3);
    let begun = Instant::now();
    let info = cmd(&t, "rec_stop", json!({})).unwrap();
    assert!(begun.elapsed() < Duration::from_secs(2), "모델을 기다리느라 멈춤이 늦지 않는다");
    assert_eq!(info["hasTranscript"], false);
    let st = status(&t);
    assert_eq!((&st["recording"], &st["transcribing"], &st["stage"]), (&json!(false), &json!(true), &json!("waiting")));
    e.ready.store(true, Ordering::SeqCst);
    let st = wait_status(&t, "글이 됨", |s| s["transcribing"] == false);
    assert_eq!((&st["stage"], texts(&st["lines"])), (&json!("done"), vec!["늦게 들음"]));
    assert_eq!(saved(&t, &id).unwrap(), ["늦게 들음"]);
    // 받기를 그만두면 더 기다리지 않는다.
    e.ready.store(false, Ordering::SeqCst);
    let id = start(&t, &doc);
    assert_eq!(status(&t)["stage"], "waiting", "첫 답부터 맞는 단계다");
    mic.push(1.0, 0.3);
    cmd(&t, "rec_stop", json!({})).unwrap();
    cmd(&t, "model_delete", json!({})).unwrap();
    let st = wait_status(&t, "그만둠", |s| s["transcribing"] == false);
    assert_eq!((&st["stage"], &st["lines"]), (&json!("off"), &json!([])));
    assert_eq!(saved(&t, &id), None);
}

#[test]
fn refine_replaces_lines_and_bumps_rev() {
    let go = Arc::new(AtomicBool::new(false));
    let g = go.clone();
    let e = ear(true, move |pcm, how| match how.pass {
        Pass::Live => line("거친 글", pcm),
        Pass::Refine => {
            wait_until("시험이 열어 줌", LONG, || g.load(Ordering::SeqCst));
            line("고른 글", pcm)
        }
    });
    let (t, mic, doc) = ear_env(&e);
    let id = start(&t, &doc);
    mic.push(8.0, 0.3);
    let st = wait_status(&t, "확정 전 글", |s| !s["tail"].is_null());
    assert_eq!((&st["tail"], &st["lines"]), (&json!({ "startMs": 0, "text": "거친 글" }), &json!([])));
    let info = cmd(&t, "rec_stop", json!({})).unwrap();
    assert_eq!(info["hasTranscript"], true, "실시간 줄은 정밀 전사를 하기 앞서 파일에 남는다");
    let st = status(&t);
    assert_eq!(
        (&st["recording"], &st["transcribing"], &st["stage"], &st["rev"], &st["transcribedMs"]),
        (&json!(false), &json!(true), &json!("refine"), &json!(0), &json!(0))
    );
    assert_eq!((texts(&st["lines"]), &st["tail"]), (vec!["거친 글"], &Value::Null), "그때까지는 실시간 줄이 보인다");
    assert_eq!(saved(&t, &id).unwrap(), ["거친 글"]);
    // 다시 듣는 동안에도 들을 수 있고, 요약은 끝나기를 기다린다.
    assert_eq!(cmd(&t, "rec_audio", json!({ "recId": id, "fromMs": 0, "ms": 1000 })).unwrap()["ms"], 1000);
    assert_eq!(cmd(&t, "ai_summarize", json!({ "recId": id })).unwrap_err(), ErrorCode::RecBusy);
    go.store(true, Ordering::SeqCst);
    let st = wait_status(&t, "바로잡음", |s| s["transcribing"] == false);
    assert_eq!((&st["stage"], &st["rev"], &st["transcribedMs"]), (&json!("done"), &json!(1), &json!(8_000)));
    assert_eq!(texts(&st["lines"]), ["고른 글"]);
    assert_eq!(saved(&t, &id).unwrap(), ["고른 글"]);
}

/// 받아 적은 글은 정밀 전사까지 끝난 뒤에만 고친다. 고친 글은 방금 녹음의 줄에도 보이고(`rev`), 다시 받아 적으면 사라진다.
#[test]
fn edit_waits_for_the_refine_and_shows_in_status() {
    let go = Arc::new(AtomicBool::new(false));
    let g = go.clone();
    let e = ear(true, move |pcm, how| match how.pass {
        Pass::Live => line("거친 글", pcm),
        Pass::Refine => {
            wait_until("시험이 열어 줌", LONG, || g.load(Ordering::SeqCst));
            line("고른 글", pcm)
        }
    });
    let (t, mic, doc) = ear_env(&e);
    let edit = |id: &str, was: &str, text: &str| {
        cmd(&t, "rec_edit", json!({ "recId": id, "edits": [{ "line": 0, "was": was, "text": text }], "spread": true }))
    };
    let id = start(&t, &doc);
    mic.push(4.0, 0.3);
    wait_status(&t, "글", |s| !s["tail"].is_null());
    assert_eq!(edit(&id, "거친 글", "고친 글").unwrap_err(), ErrorCode::RecBusy, "녹음 중");
    cmd(&t, "rec_stop", json!({})).unwrap();
    assert_eq!(status(&t)["stage"], "refine");
    assert_eq!(edit(&id, "거친 글", "고친 글").unwrap_err(), ErrorCode::RecBusy, "다시 듣는 중");
    go.store(true, Ordering::SeqCst);
    wait_status(&t, "바로잡음", |s| s["transcribing"] == false);
    assert_eq!(texts(&edit(&id, "고른 글", "고친 글").unwrap()["lines"]), ["고친 글"]);
    let st = status(&t);
    assert_eq!((texts(&st["lines"]), &st["rev"]), (vec!["고친 글"], &json!(2)));
    assert_eq!(saved(&t, &id).unwrap(), ["고친 글"]);
    cmd(&t, "rec_transcribe", json!({ "recId": id })).unwrap();
    let st = wait_status(&t, "다시 받아 적음", |s| s["transcribing"] == false);
    assert_eq!((texts(&st["lines"]), saved(&t, &id).unwrap()), (vec!["고른 글"], vec!["고른 글".to_string()]));
}

/// 낱말 목록은 받아 적기를 시작할 때 읽는다: 녹음하는 사이 고친 목록은 다음 것부터 쓴다.
#[test]
fn word_list_reaches_the_next_transcription() {
    /// 정밀 전사였는가와, 그때 받은 낱말 목록.
    type Heard = Vec<(bool, Vec<String>)>;
    let heard = Arc::new(Mutex::new(Heard::new()));
    let h = heard.clone();
    let e = ear(true, move |pcm, how| {
        h.lock().unwrap().push((how.pass == Pass::Refine, how.words.to_vec()));
        line("글", pcm)
    });
    let (t, mic, doc) = ear_env(&e);
    let set = |w: &[&str]| cmd(&t, "rec_words_set", json!({ "words": w })).unwrap();
    set(&["행정실", "김민수"]);
    let id = start(&t, &doc);
    set(&["교무실"]);
    mic.push(3.0, 0.3);
    cmd(&t, "rec_stop", json!({})).unwrap();
    wait_status(&t, "끝", |s| s["transcribing"] == false);
    let first = std::mem::take(&mut *heard.lock().unwrap());
    assert!(first.iter().any(|(refine, _)| *refine) && first.iter().all(|(_, w)| *w == ["행정실", "김민수"]));
    cmd(&t, "rec_transcribe", json!({ "recId": id })).unwrap();
    wait_status(&t, "끝", |s| s["transcribing"] == false);
    assert!(heard.lock().unwrap().iter().all(|(_, w)| *w == ["교무실"]));
}

/// 정밀 전사가 말이 있는 자리를 글 없이 넘기면(긴 조각에서 인식기가 그럴 때가 있다) 그 자리의 실시간 줄을 남긴다.
#[test]
fn refine_never_drops_what_was_already_heard() {
    let e = ear(true, |pcm, how| match how.pass {
        Pass::Live => line(&format!("거친 글 {}", how.at_ms), pcm),
        Pass::Refine => Ok(vec![Seg { start_ms: 0, end_ms: 6_000, text: "고른 글".into() }]),
    });
    let (t, mic, doc) = ear_env(&e);
    let id = start(&t, &doc);
    // 말 네 마디(4초씩, 1.5초 쉼).
    for _ in 0..4 {
        mic.push(4.0, 0.3);
        mic.push(1.5, 0.0);
    }
    let live = wait_status(&t, "실시간 줄", |s| s["lines"].as_array().unwrap().len() == 4);
    cmd(&t, "rec_stop", json!({})).unwrap();
    let st = wait_status(&t, "바로잡음", |s| s["transcribing"] == false);
    let live = texts(&live["lines"]);
    assert!(live.iter().all(|l| l.starts_with("거친 글 ")), "{live:?}");
    assert_eq!(texts(&st["lines"]), ["고른 글", live[1], live[2], live[3]]);
    assert_eq!((&st["stage"], &st["rev"]), (&json!("done"), &json!(1)));
    assert_eq!(saved(&t, &id).unwrap(), ["고른 글", live[1], live[2], live[3]]);
    assert_eq!(e.heard.lock().unwrap().iter().filter(|h| h.0 == Pass::Refine).count(), 1, "줄이 있으면 다시 듣지 않는다");
}

/// 남길 줄도 없으면 짧은 조각으로 다시 듣는다.
#[test]
fn refine_listens_again_in_short_pieces_when_nothing_was_heard() {
    let e = ear(false, |pcm, how| if pcm.len() > 5 * 16_000 { Ok(Vec::new()) } else { line(&format!("짧게 들음 {}부터.", how.at_ms), pcm) });
    let (t, mic, doc) = ear_env(&e);
    let id = start(&t, &doc);
    mic.push(12.0, 0.3);
    cmd(&t, "rec_stop", json!({})).unwrap();
    wait_status(&t, "모델 없이 끝남", |s| s["transcribing"] == false);
    e.ready.store(true, Ordering::SeqCst);
    cmd(&t, "rec_transcribe", json!({ "recId": id })).unwrap();
    let st = wait_status(&t, "글이 됨", |s| s["transcribing"] == false);
    assert_eq!(texts(&st["lines"]), ["짧게 들음 0부터.", "짧게 들음 5000부터.", "짧게 들음 10000부터."]);
    assert_eq!(st["stage"], "done");
}

/// 조용한 자리는 채우지 않는다: 실시간에서 지어낸 줄이 있었어도 정밀 전사의 빈 자리가 맞다.
#[test]
fn refine_leaves_silence_empty() {
    let e = ear(true, |pcm, how| match how.pass {
        Pass::Live => line("지어낸 글", pcm),
        Pass::Refine => Ok(vec![Seg { start_ms: 0, end_ms: 3_000, text: "고른 글".into() }]),
    });
    let (t, mic, doc) = ear_env(&e);
    start(&t, &doc);
    mic.push(3.0, 0.3);
    mic.push(9.0, 0.0);
    cmd(&t, "rec_stop", json!({})).unwrap();
    let st = wait_status(&t, "바로잡음", |s| s["transcribing"] == false);
    assert_eq!(texts(&st["lines"]), ["고른 글"]);
}

/// 말하는 동안 글이 자라고(`tail`), 문장이 끝나 두 번 똑같이 들리면 줄(`lines`)이 된다.
#[test]
fn tail_grows_while_talking() {
    let t = fake_env();
    let doc = open_doc(&t);
    start(&t, &doc);
    let mut tails: Vec<String> = Vec::new();
    wait_until("첫 줄", LONG, || {
        let st = status(&t);
        if let Some(text) = st["tail"]["text"].as_str().filter(|s| tails.last().is_none_or(|l| l != s)) {
            tails.push(text.to_string());
        }
        !st["lines"].as_array().unwrap().is_empty()
    });
    assert!(tails.len() >= 2 && tails[1].starts_with(&tails[0]), "자란다: {tails:?}");
    cmd(&t, "rec_stop", json!({})).unwrap();
    let st = wait_status(&t, "끝", |s| s["transcribing"] == false);
    assert_eq!((&st["tail"], &st["stage"], &st["rev"]), (&Value::Null, &json!("done"), &json!(1)));
}

#[test]
fn failed_or_panicking_refine_keeps_live_lines() {
    for panics in [false, true] {
        let e = ear(true, move |pcm, how| match how.pass {
            Pass::Live => line("거친 글", pcm),
            Pass::Refine if panics => panic!("시험: 정밀 전사 패닉"),
            Pass::Refine => Err(ErrorCode::EngineGone),
        });
        let (t, mic, doc) = ear_env(&e);
        let id = start(&t, &doc);
        mic.push(2.0, 0.3);
        assert_eq!(cmd(&t, "rec_stop", json!({})).unwrap()["hasTranscript"], true);
        let st = wait_status(&t, "실패", |s| s["transcribing"] == false);
        assert_eq!((&st["stage"], &st["rev"], texts(&st["lines"])), (&json!("failed"), &json!(0), vec!["거친 글"]));
        assert_eq!(saved(&t, &id).unwrap(), ["거친 글"]);
        assert!(t.data.join("recordings").join(&id).join("audio.wav").is_file());
    }
}

#[test]
fn new_recording_quits_the_refine_before_it() {
    let e = ear(true, |pcm, how| match how.pass {
        Pass::Live => line("거친 글", pcm),
        Pass::Refine => until_quit(how),
    });
    let (t, mic, doc) = ear_env(&e);
    let first = start(&t, &doc);
    mic.push(2.0, 0.3);
    cmd(&t, "rec_stop", json!({})).unwrap();
    assert_eq!(status(&t)["stage"], "refine");
    let second = start(&t, &doc);
    let st = status(&t);
    assert_eq!((&st["recId"], &st["recording"], &st["lines"], &st["rev"]), (&json!(second), &json!(true), &json!([]), &json!(0)));
    mic.push(6.0, 0.3);
    wait_status(&t, "새 녹음의 글", |s| s["tail"]["text"] == "거친 글");
    assert_eq!(saved(&t, &first).unwrap(), ["거친 글"], "앞 녹음은 실시간 줄로 남는다");
    assert_eq!(cmd(&t, "ai_summarize", json!({ "recId": first })).unwrap_err(), ErrorCode::AiNoKey, "더는 쓰고 있지 않다");
}

/// 멈춘 때 많이 밀려 있으면 남은 조각을 마저 하지 않고 바로 처음부터 다시 듣는다.
#[test]
fn far_behind_goes_straight_to_refine() {
    let go = Arc::new(AtomicBool::new(false));
    let g = go.clone();
    let e = ear(true, move |pcm, _| {
        wait_until("시험이 열어 줌", LONG, || g.load(Ordering::SeqCst));
        line("글", pcm)
    });
    let (t, mic, doc) = ear_env(&e);
    start(&t, &doc);
    mic.push(5.0, 0.3);
    wait_until("첫 조각을 듣는 중", LONG, || e.heard.lock().unwrap().len() == 1);
    mic.push(40.0, 0.3);
    let g = go.clone();
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(300));
        g.store(true, Ordering::SeqCst);
    });
    cmd(&t, "rec_stop", json!({})).unwrap();
    wait_status(&t, "끝", |s| s["transcribing"] == false);
    let heard = e.heard.lock().unwrap().clone();
    assert_eq!(heard[0], (Pass::Live, 0, 5_000));
    assert!(heard[1..].iter().all(|h| h.0 == Pass::Refine), "{heard:?}");
    assert_eq!(heard[1..].iter().map(|h| h.2).sum::<u64>(), 45_000);
}

#[test]
fn stored_recording_becomes_text_later() {
    let e = ear(false, |pcm, how| match how.pass {
        Pass::Live => unreachable!("저장된 녹음은 바로 정밀 전사"),
        Pass::Refine => line("나중 글", pcm),
    });
    let (t, mic, doc) = ear_env(&e);
    let transcribe = |id: &str| cmd(&t, "rec_transcribe", json!({ "recId": id }));
    for bad in ["../x", "nope", "1-0"] {
        assert_eq!(transcribe(bad).unwrap_err(), ErrorCode::BadArgs, "{bad}");
    }
    let id = start(&t, &doc);
    assert_eq!(transcribe(&id).unwrap_err(), ErrorCode::RecBusy, "녹음 중");
    mic.push(4.0, 0.3);
    assert_eq!(cmd(&t, "rec_stop", json!({})).unwrap()["hasTranscript"], false);
    assert_eq!(transcribe(&id).unwrap_err(), ErrorCode::ModelMissing);
    // 녹음 중 앱이 꺼진 것처럼: 메타에 길이가 없고 끝나지 않았다. 길이는 소리 파일에서 안다.
    let dir = t.data.join("recordings").join(&id);
    let mut meta = bitgeul_core::rec::store::read_meta(&dir).unwrap();
    (meta.ms, meta.finished) = (0, false);
    bitgeul_core::rec::store::write_meta(&dir, &meta).unwrap();
    e.ready.store(true, Ordering::SeqCst);
    let info = transcribe(&id).unwrap();
    assert_eq!((&info["recId"], &info["ms"], &info["hasTranscript"]), (&json!(id), &json!(4_000), &json!(false)));
    let st = wait_status(&t, "글이 됨", |s| s["transcribing"] == false);
    assert_eq!(
        (&st["recId"], &st["recording"], &st["stage"], &st["ms"], &st["rev"]),
        (&json!(id), &json!(false), &json!("done"), &json!(4_000), &json!(1))
    );
    assert_eq!((texts(&st["lines"]), saved(&t, &id).unwrap()), (vec!["나중 글"], vec!["나중 글".to_string()]));
}

#[test]
fn one_recording_is_heard_at_a_time() {
    let e = ear(true, |pcm, how| match how.pass {
        Pass::Live => line("거친 글", pcm),
        Pass::Refine => until_quit(how),
    });
    let (t, mic, doc) = ear_env(&e);
    let first = start(&t, &doc);
    mic.push(1.0, 0.3);
    cmd(&t, "rec_stop", json!({})).unwrap();
    let second = start(&t, &doc);
    mic.push(1.0, 0.3);
    cmd(&t, "rec_stop", json!({})).unwrap();
    // 둘째를 다시 듣는 중이다.
    assert_eq!(cmd(&t, "rec_transcribe", json!({ "recId": first })).unwrap_err(), ErrorCode::RecBusy);
    assert_eq!(cmd(&t, "rec_transcribe", json!({ "recId": second })).unwrap()["recId"], second.as_str(), "이미 하고 있는 일");
    let st = status(&t);
    assert_eq!((&st["recId"], &st["stage"], &st["transcribing"]), (&json!(second), &json!("refine"), &json!(true)));
}

#[test]
fn silence_of_pure_zeros_is_told() {
    let e = ear(false, |pcm, _| line("", pcm));
    let (t, mic, doc) = ear_env(&e);
    start(&t, &doc);
    let silent = || status(&t)["silent"] == true;
    mic.push(2.9, 0.0);
    assert!(!silent(), "아직 3초가 안 됐다");
    mic.push(0.2, 0.0);
    assert!(silent());
    // 아주 작은 소리라도 오면 마이크는 살아 있다.
    mic.push(0.1, 0.0005);
    assert!(!silent());
    mic.push(3.1, 0.0);
    assert!(silent());
    cmd(&t, "rec_stop", json!({})).unwrap();
    assert!(!silent(), "멈춘 뒤에는 알리지 않는다");
}

/// 지금 이 시험 프로세스가 쥔 메모리(바이트).
#[cfg(target_os = "linux")]
fn resident() -> u64 {
    let statm = std::fs::read_to_string("/proc/self/statm").unwrap();
    statm.split(' ').nth(1).unwrap().parse::<u64>().unwrap() * 4096
}

/// 두 시간 녹음을 글로 만들어도 소리를 통째로 메모리에 올리지 않는다(통째면 표본만 230MB, f32로는 460MB다).
#[cfg(target_os = "linux")]
#[test]
fn two_hours_do_not_pile_up_in_memory() {
    let peak = Arc::new(AtomicUsize::new(0));
    let p = peak.clone();
    let e = ear(true, move |pcm, _| {
        p.fetch_max(resident() as usize, Ordering::SeqCst);
        line("글", pcm)
    });
    let (t, _, _) = ear_env(&e);
    // 구멍 난 파일로 두 시간짜리 소리를 만든다(디스크를 쓰지 않는다).
    let frames = 2 * 3600 * 16_000u32;
    let (id, dir) = bitgeul_core::rec::store::create_rec_dir(&t.data, 5).unwrap();
    bitgeul_core::rec::store::create_wav(&dir, 16_000).unwrap().finalize().unwrap();
    let mut wav = std::fs::OpenOptions::new().read(true).write(true).open(dir.join("audio.wav")).unwrap();
    use std::io::{Seek, SeekFrom};
    for (at, v) in [(4, 36 + frames * 2), (40, frames * 2)] {
        wav.seek(SeekFrom::Start(at)).unwrap();
        wav.write_all(&v.to_le_bytes()).unwrap();
    }
    wav.set_len(44 + u64::from(frames) * 2).unwrap();
    let meta = json!({ "version": 1, "recId": id, "archiveId": null, "startedAtMs": 5, "ms": 0, "sampleRate": 16000, "finished": false });
    std::fs::write(dir.join("meta.json"), meta.to_string()).unwrap();
    let before = resident() as usize;
    assert_eq!(cmd(&t, "rec_transcribe", json!({ "recId": id })).unwrap()["ms"], 7_200_000);
    let mut st = Value::Null;
    wait_until("두 시간을 다 들음", LONG, || {
        st = status(&t);
        st["transcribing"] == false
    });
    assert_eq!((&st["stage"], &st["transcribedMs"]), (&json!("done"), &json!(7_200_000)));
    let grew = peak.load(Ordering::SeqCst).saturating_sub(before) >> 20;
    assert!(grew < 60, "{grew}MB 늘었다");
    assert!(e.heard.lock().unwrap().iter().all(|h| h.2 <= 30_000));
}

/// 정밀 전사가 돌고 있어도 모두 제거는 막히지 않고, 늦게 끝난 전사가 파일을 되살리지 않는다.
#[test]
fn wipe_stops_the_refine_and_nothing_comes_back() {
    let go = Arc::new(AtomicBool::new(false));
    let g = go.clone();
    // 그만두라는 말을 듣지 않고 버티는 전사기.
    let e = ear(true, move |pcm, how| {
        if how.pass == Pass::Refine {
            wait_until("시험이 열어 줌", LONG, || g.load(Ordering::SeqCst));
        }
        line("글", pcm)
    });
    let (t, mic, doc) = ear_env(&e);
    let id = start(&t, &doc);
    mic.push(2.0, 0.3);
    cmd(&t, "rec_stop", json!({})).unwrap();
    assert_eq!(status(&t)["stage"], "refine");
    assert_eq!(cmd(&t, "wipe_plan", json!({})).unwrap()["blocked"], false);
    let done = cmd(&t, "wipe_run", json!({})).unwrap();
    assert_eq!(done["leftover"], 0, "{done}");
    assert!(!t.data.join("recordings").exists());
    assert_eq!(status(&t)["recId"], Value::Null);
    go.store(true, Ordering::SeqCst);
    wait_until("늦은 전사가 끝남", LONG, || !t.core.config().recorder.is_writing(&id));
    assert!(!t.data.join("recordings").exists());
}

/// 앱을 끌 때: 소리 파일을 닫고, 하던 인식은 기다리지 않고 끊고, 받아 적은 줄은 남긴다.
#[test]
fn shutting_down_keeps_sound_and_lines_without_waiting() {
    let e = ear(true, |pcm, how| if pcm.len() <= 5 * 16_000 { line("첫 줄", pcm) } else { until_quit(how) });
    let (t, mic, doc) = ear_env(&e);
    let id = start(&t, &doc);
    mic.push(5.0, 0.3);
    wait_status(&t, "확정 전 글", |s| s["tail"]["text"] == "첫 줄");
    mic.push(6.0, 0.3);
    wait_until("다시 듣는 중", LONG, || e.heard.lock().unwrap().len() == 2);
    let begun = Instant::now();
    t.core.config().recorder.shut_down(Duration::from_secs(2));
    assert!(begun.elapsed() < Duration::from_secs(1), "{:?}", begun.elapsed());
    assert_eq!(saved(&t, &id).unwrap(), ["첫 줄"], "아직 확정하지 않은 글도 줄로 남는다");
    let dir = t.data.join("recordings").join(&id);
    assert!(bitgeul_core::rec::store::read_meta(&dir).unwrap().finished);
    assert_eq!(hound::WavReader::open(dir.join("audio.wav")).unwrap().duration(), 11 * 16_000);
}

// ---- 가짜 HTTP 서버 ----

#[derive(Clone)]
enum Reply {
    Redirect(String),
    Body(Vec<u8>),
    /// 조금씩 천천히 보낸다(받는 중 그만두기 시험).
    Drip(usize),
}

struct Server {
    base: String,
    hits: Arc<AtomicUsize>,
}

/// 127.0.0.1의 빈 포트에서 듣는다. 요청마다 경로를 보고 답한다. 스레드는 시험 프로세스가 끝날 때까지 산다.
fn serve(route: impl Fn(&str) -> Reply + Send + 'static) -> Server {
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}", l.local_addr().unwrap());
    let hits = Arc::new(AtomicUsize::new(0));
    let h = hits.clone();
    std::thread::spawn(move || {
        for s in l.incoming() {
            let Ok(mut s) = s else { continue };
            h.fetch_add(1, Ordering::SeqCst);
            let mut r = BufReader::new(s.try_clone().unwrap());
            let mut first = String::new();
            if r.read_line(&mut first).is_err() {
                continue;
            }
            loop {
                let mut line = String::new();
                if r.read_line(&mut line).unwrap_or(0) == 0 || line == "\r\n" {
                    break;
                }
            }
            let path = first.split_whitespace().nth(1).unwrap_or("/").to_string();
            match route(&path) {
                Reply::Redirect(loc) => {
                    let _ = write!(s, "HTTP/1.1 302 Found\r\nLocation: {loc}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
                }
                Reply::Body(b) => {
                    let _ = write!(s, "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", b.len());
                    let _ = s.write_all(&b);
                }
                Reply::Drip(total) => {
                    std::thread::spawn(move || {
                        let _ = write!(s, "HTTP/1.1 200 OK\r\nContent-Length: {total}\r\nConnection: close\r\n\r\n");
                        let piece = [7u8; 512];
                        let mut sent = 0;
                        while sent < total {
                            if s.write_all(&piece).is_err() {
                                return;
                            }
                            sent += piece.len();
                            std::thread::sleep(Duration::from_millis(20));
                        }
                    });
                }
            }
        }
    });
    Server { base, hits }
}

fn leak(s: String) -> &'static str {
    Box::leak(s.into_boxed_str())
}

fn sha_hex(b: &[u8]) -> String {
    Sha256::digest(b).iter().map(|x| format!("{x:02x}")).collect()
}

const FILE: &str = "voice-test.bin";

fn spec(url: String, bytes: u64, sha256: String) -> ModelSpec {
    ModelSpec { file: FILE, url: leak(url), bytes, sha256: leak(sha256), hosts: &[], redirect_suffixes: &[".hf.co"] }
}

/// 가짜 서버 하나만 허용 목록에 둔 모델 환경.
fn model_env(spec: ModelSpec, server: &Server) -> Env {
    let policy = spec.policy().plus_test_base(&server.base).unwrap();
    env_with(Stt::with_model(Some(spec), policy))
}

/// 받기를 시작하고 끝날 때까지 기다린 상태.
fn download_and_wait(t: &Env) -> Value {
    let first = cmd(t, "model_download", json!({})).unwrap();
    assert_eq!(first["available"], true);
    let mut st = first;
    wait_until("받기 끝", Duration::from_secs(30), || {
        st = cmd(t, "model_status", json!({})).unwrap();
        st["downloading"] == false
    });
    st
}

fn parts_left(t: &Env) -> usize {
    std::fs::read_dir(t.data.join("cache").join("downloads")).map_or(0, |rd| rd.count())
}

fn model_body() -> Vec<u8> {
    (0..200_000u32).map(|i| (i % 251) as u8).collect()
}

// ---- 내려받기 ----

#[test]
fn download_verifies_hash_and_renames() {
    let body = model_body();
    let b2 = body.clone();
    // 공개 모델 저장소처럼 한 번 넘겨 보낸다(같은 허용 호스트 안).
    let server = serve(move |p| if p == "/model" { Reply::Redirect("/blob/abc".into()) } else { Reply::Body(b2.clone()) });
    let t = model_env(spec(format!("{}/model", server.base), body.len() as u64, sha_hex(&body)), &server);
    let before = cmd(&t, "model_status", json!({})).unwrap();
    assert_eq!(
        before,
        json!({ "present": false, "bytes": body.len(), "received": 0, "kept": 0, "downloading": false, "available": true, "error": null })
    );
    let st = download_and_wait(&t);
    assert_eq!(st["present"], true, "{st}");
    assert_eq!(st["bytes"], body.len());
    assert_eq!(st["error"], Value::Null);
    let path = t.data.join("models").join(FILE);
    assert_eq!(std::fs::read(&path).unwrap(), body);
    #[cfg(unix)]
    assert_eq!(mode(&path), 0o600);
    assert_eq!(parts_left(&t), 0, "단계 파일은 옮겨졌다");
    assert_eq!(server.hits.load(Ordering::SeqCst), 2, "넘겨 보내기 한 번 + 받기 한 번");
    // 이미 있으면 다시 받지 않는다.
    assert_eq!(cmd(&t, "model_download", json!({})).unwrap()["present"], true);
    std::thread::sleep(Duration::from_millis(100));
    assert_eq!(server.hits.load(Ordering::SeqCst), 2);
    // 지우기.
    let del = cmd(&t, "model_delete", json!({})).unwrap();
    assert_eq!(del["present"], false);
    assert!(!path.exists());
}

#[test]
fn bad_hash_removes_partial() {
    let body = model_body();
    let b2 = body.clone();
    let server = serve(move |_| Reply::Body(b2.clone()));
    let t = model_env(spec(format!("{}/model", server.base), body.len() as u64, sha_hex(b"other")), &server);
    let st = download_and_wait(&t);
    assert_eq!(st["error"], "MODEL_HASH_MISMATCH", "{st}");
    assert_eq!(st["present"], false);
    assert!(!t.data.join("models").join(FILE).exists());
    assert_eq!(parts_left(&t), 0, "틀린 단계 파일은 지운다");
    // 크기를 넘기면 끊는다(받은 것도 지운다).
    let big = vec![1u8; 300_000];
    let server = serve(move |_| Reply::Body(big.clone()));
    let t = model_env(spec(format!("{}/model", server.base), 1000, sha_hex(b"x")), &server);
    let st = download_and_wait(&t);
    assert_eq!(st["error"], "MODEL_DOWNLOAD_FAILED", "{st}");
    assert_eq!(parts_left(&t), 0);
    assert!(!t.data.join("models").join(FILE).exists());
}

#[test]
fn download_host_must_be_allowlisted() {
    let server = serve(|_| Reply::Body(b"x".to_vec()));
    // 허용 목록에 가짜 서버가 없다(모델의 hosts도 비었다).
    let s = spec(format!("{}/model", server.base), 1, sha_hex(b"x"));
    let t = env_with(Stt::with_model(Some(s), NetPolicy::for_hosts(&[])));
    let st = download_and_wait(&t);
    assert_eq!(st["error"], "FORBIDDEN", "{st}");
    assert_eq!(server.hits.load(Ordering::SeqCst), 0, "연결하지 않는다");
    assert!(!t.data.join("models").exists());
    // 허용 호스트가 있어도 정확히 그 이름만(https, 포트 없음).
    // 처음 주소에는 `.hf.co` 끝 규칙을 쓰지 않는다.
    for url in [
        "http://huggingface.co/x",
        "https://huggingface.co.evil.example/x",
        "https://huggingface.co:8443/x",
        "https://us.aws.cdn.hf.co/x",
    ] {
        let s = ModelSpec {
            file: FILE,
            url,
            bytes: 1,
            sha256: leak(sha_hex(b"x")),
            hosts: &["huggingface.co"],
            redirect_suffixes: &[".hf.co"],
        };
        let t = env_with(Stt::with_model(Some(s), s.policy()));
        assert_eq!(download_and_wait(&t)["error"], "FORBIDDEN", "{url}");
    }
}

#[test]
fn redirect_to_unlisted_host_forbidden() {
    let other = serve(|_| Reply::Body(b"x".to_vec()));
    let target = format!("{}/stolen", other.base);
    let server = serve(move |_| Reply::Redirect(target.clone()));
    let t = model_env(spec(format!("{}/model", server.base), 1, sha_hex(b"x")), &server);
    let st = download_and_wait(&t);
    assert_eq!(st["error"], "FORBIDDEN", "{st}");
    assert_eq!(server.hits.load(Ordering::SeqCst), 1);
    assert_eq!(other.hits.load(Ordering::SeqCst), 0, "목록 밖 주소로는 연결하지 않는다");
    assert_eq!(parts_left(&t), 0);
    // 넘겨 보내기는 세 번까지만.
    let looped = serve(|p| {
        let n: u32 = p.trim_start_matches("/r").parse().unwrap_or(0);
        Reply::Redirect(format!("/r{}", n + 1))
    });
    let t = model_env(spec(format!("{}/r0", looped.base), 1, sha_hex(b"x")), &looped);
    assert_eq!(download_and_wait(&t)["error"], "MODEL_DOWNLOAD_FAILED");
    assert_eq!(looped.hits.load(Ordering::SeqCst), 4, "처음 + 넘겨 보내기 세 번");
}

#[test]
fn download_redirect_host_rule() {
    // 넘겨 보낸 주소: 같은 허용 호스트(시험은 가짜 서버)는 따라가고, `.hf.co` 끝 규칙에 맞지 않거나 https가 아니면
    // 연결하기 전에 FORBIDDEN. (`https://us.aws.cdn.hf.co` 같은 진짜 통과 주소는 바깥으로 나가므로 단위 시험
    // `net::tests::redirect_host_suffix_rule`이 판정만 본다.)
    for (loc, want) in [
        ("https://evil-hf.co/m", "FORBIDDEN"),
        ("https://xhf.co/m", "FORBIDDEN"),
        ("https://hf.co.evil.com/m", "FORBIDDEN"),
        ("http://us.aws.cdn.hf.co/m", "FORBIDDEN"),
        ("https://us.aws.cdn.hf.co:8443/m", "FORBIDDEN"),
        ("https://user@us.aws.cdn.hf.co/m", "FORBIDDEN"),
        ("ftp://us.aws.cdn.hf.co/m", "FORBIDDEN"),
    ] {
        let server = serve(move |_| Reply::Redirect(loc.to_string()));
        let t = model_env(spec(format!("{}/model", server.base), 1, sha_hex(b"x")), &server);
        assert_eq!(download_and_wait(&t)["error"], want, "{loc}");
        assert_eq!(server.hits.load(Ordering::SeqCst), 1, "{loc}");
        assert_eq!(parts_left(&t), 0);
    }
    let body = b"model".to_vec();
    let b2 = body.clone();
    let server =
        serve(move |p| if p.starts_with("/hop") { Reply::Redirect("/blob?sig=1".into()) } else { Reply::Body(b2.clone()) });
    let t = model_env(spec(format!("{}/hop", server.base), body.len() as u64, sha_hex(&body)), &server);
    assert_eq!(download_and_wait(&t)["present"], true);
}

#[test]
fn model_unavailable_when_spec_none() {
    let t = env_with(Stt::with_model(None, NetPolicy::for_hosts(&[])));
    let st = cmd(&t, "model_status", json!({})).unwrap();
    assert_eq!(
        st,
        json!({ "present": false, "bytes": 0, "received": 0, "kept": 0, "downloading": false, "available": false, "error": null })
    );
    assert_eq!(cmd(&t, "model_download", json!({})), Err(ErrorCode::ModelUnavailable));
    assert_eq!(cmd(&t, "model_delete", json!({})).unwrap()["available"], false);
    assert!(!t.data.join("models").exists());
    assert!(!t.data.join("cache").join("downloads").exists());
}

#[test]
fn wipe_stops_download_in_progress() {
    // 천천히 오는 큰 모델을 받는 중에 모두 제거: 받기를 멈추고 지운다. 모델 폴더에 아무것도 남지 않는다.
    let total = 4_000_000usize;
    let server = serve(move |_| Reply::Drip(total));
    let t = model_env(spec(format!("{}/model", server.base), total as u64, sha_hex(b"never")), &server);
    cmd(&t, "model_download", json!({})).unwrap();
    wait_until("받기 시작", Duration::from_secs(10), || {
        cmd(&t, "model_status", json!({})).unwrap()["received"].as_u64().unwrap() > 0
    });
    assert_eq!(cmd(&t, "wipe_plan", json!({})).unwrap()["blocked"], false, "받는 중이어도 막지 않는다");
    let started = Instant::now();
    let done = cmd(&t, "wipe_run", json!({})).unwrap();
    assert!(started.elapsed() < Duration::from_secs(8), "받기가 곧 멈춘다");
    assert_eq!(done["leftover"], 0, "{done}");
    let st = cmd(&t, "model_status", json!({})).unwrap();
    assert_eq!(st["downloading"], false);
    assert_eq!(st["error"], Value::Null, "그만둔 것은 실패로 알리지 않는다");
    assert!(!t.data.join("models").exists());
    assert!(!t.data.join("cache").exists());
}

// ---- 이어 받기 ----

/// 요청 머리의 `Range` 값까지 넘겨주는 서버. `route`가 응답을 직접 쓰고, 연결마다 스레드 하나다.
fn serve_ranges(route: impl Fn(&str, Option<&str>, &mut std::net::TcpStream) + Send + Sync + 'static) -> RangeServer {
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}", l.local_addr().unwrap());
    let seen: Arc<Mutex<Vec<Option<String>>>> = Arc::default();
    let (log, route) = (seen.clone(), Arc::new(route));
    std::thread::spawn(move || {
        for s in l.incoming() {
            let Ok(mut s) = s else { continue };
            let (log, route) = (log.clone(), route.clone());
            std::thread::spawn(move || {
                let mut r = BufReader::new(s.try_clone().unwrap());
                let (mut first, mut range) = (String::new(), None);
                if r.read_line(&mut first).is_err() {
                    return;
                }
                loop {
                    let mut line = String::new();
                    if r.read_line(&mut line).unwrap_or(0) == 0 || line == "\r\n" {
                        break;
                    }
                    if let Some(v) = line.to_ascii_lowercase().strip_prefix("range:") {
                        range = Some(v.trim().to_string());
                    }
                }
                log.lock().unwrap().push(range.clone());
                let path = first.split_whitespace().nth(1).unwrap_or("/").to_string();
                route(&path, range.as_deref(), &mut s);
            });
        }
    });
    RangeServer { base, seen }
}

struct RangeServer {
    base: String,
    seen: Arc<Mutex<Vec<Option<String>>>>,
}

impl RangeServer {
    fn ranges(&self) -> Vec<Option<String>> {
        self.seen.lock().unwrap().clone()
    }
}

fn range_from(range: Option<&str>) -> usize {
    range.and_then(|r| r.strip_prefix("bytes=")?.strip_suffix('-')?.parse().ok()).unwrap_or(0)
}

/// `Range`를 지키는 답. 몸은 `most`바이트까지만 보내고 끊는다(알린 길이는 끝까지). 보낸 바이트 수.
fn send_range(s: &mut std::net::TcpStream, body: &[u8], range: Option<&str>, most: usize) -> usize {
    let from = range_from(range);
    let head = if from == 0 {
        "HTTP/1.1 200 OK\r\n".to_string()
    } else {
        format!("HTTP/1.1 206 Partial Content\r\nContent-Range: bytes {from}-{}/{}\r\n", body.len() - 1, body.len())
    };
    let part = &body[from..body.len().min(from.saturating_add(most))];
    let _ = write!(s, "{head}Content-Length: {}\r\nConnection: close\r\n\r\n", body.len() - from);
    let _ = s.write_all(part);
    part.len()
}

fn fails(s: &mut std::net::TcpStream) {
    let _ = write!(s, "HTTP/1.1 503 Service Unavailable\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
}

/// 쉬는 시간이 짧고 끝을 덜어 내지 않는 손잡이.
fn quick() -> Resume {
    Resume { pauses: [Duration::from_millis(20); 3], trim: 0, previous_wait: Duration::from_millis(300), ..Resume::default() }
}

fn resume_env(body: &[u8], base: &str, resume: Resume) -> Env {
    let s = spec(format!("{base}/model"), body.len() as u64, sha_hex(body));
    let policy = s.policy().plus_test_base(base).unwrap();
    env_with(Stt::with_model(Some(s), policy).with_resume(resume))
}

/// 앞선 실행이 남긴 단계 파일.
fn leave_part(t: &Env, name: &str, bytes: &[u8]) {
    let dir = t.data.join("cache").join("downloads");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join(name), bytes).unwrap();
}

fn model_status(t: &Env) -> Value {
    cmd(t, "model_status", json!({})).unwrap()
}

fn assert_placed(t: &Env, st: &Value, body: &[u8]) {
    assert_eq!((&st["present"], &st["error"]), (&json!(true), &Value::Null), "{st}");
    assert!(std::fs::read(t.data.join("models").join(FILE)).unwrap() == body, "받은 내용이 다르다");
    assert_eq!(parts_left(t), 0);
}

#[test]
fn cut_connection_resumes_by_itself_without_receiving_twice() {
    let body = model_body();
    let sent = Arc::new(AtomicUsize::new(0));
    let (b, n) = (body.clone(), sent.clone());
    let server = serve_ranges(move |_, range, s| {
        n.fetch_add(send_range(s, &b, range, 40_000), Ordering::SeqCst);
    });
    // 끊길 때마다 더 받았으므로 세 번을 넘겨도 끝까지 간다.
    let t = resume_env(&body, &server.base, quick());
    cmd(&t, "model_download", json!({})).unwrap();
    let mut last = 0;
    wait_until("받기 끝", Duration::from_secs(30), || {
        let st = model_status(&t);
        let now = st["received"].as_u64().unwrap();
        assert!(st["downloading"] == false || now >= last, "진행이 뒤로 갔다: {last} → {now}");
        last = now;
        st["downloading"] == false
    });
    assert_placed(&t, &model_status(&t), &body);
    let want: Vec<Option<String>> = std::iter::once(None)
        .chain([40_000, 80_000, 120_000, 160_000].map(|n| Some(format!("bytes={n}-"))))
        .collect();
    assert_eq!(server.ranges(), want);
    assert_eq!(sent.load(Ordering::SeqCst), body.len(), "두 번 받지 않았다");
}

#[test]
fn server_that_only_gives_200_starts_over() {
    let body = model_body();
    let b = body.clone();
    let first = Arc::new(AtomicUsize::new(0));
    let server = serve_ranges(move |_, _, s| {
        let most = if first.fetch_add(1, Ordering::SeqCst) == 0 { 70_000 } else { usize::MAX };
        send_range(s, &b, None, most);
    });
    let t = resume_env(&body, &server.base, quick());
    assert_placed(&t, &download_and_wait(&t), &body);
    assert_eq!(server.ranges(), [None, Some("bytes=70000-".into()), None]);
}

#[test]
fn wrong_content_range_or_416_starts_over() {
    let body = model_body();
    for head in [
        "206 Partial Content\r\nContent-Range: bytes 0-199999/200000",
        "206 Partial Content\r\nContent-Range: bytes 50000-199999/200001",
        "416 Range Not Satisfiable",
    ] {
        let b = body.clone();
        let server = serve_ranges(move |_, range, s| match range {
            Some(_) => {
                let _ = write!(s, "HTTP/1.1 {head}\r\nContent-Length: 3\r\nConnection: close\r\n\r\nxxx");
            }
            None => {
                send_range(s, &b, None, usize::MAX);
            }
        });
        let t = resume_env(&body, &server.base, quick());
        leave_part(&t, "voice-test.bin.7.part", &body[..50_000]);
        assert_eq!(model_status(&t)["kept"], 50_000);
        assert_placed(&t, &download_and_wait(&t), &body);
        assert_eq!(server.ranges(), [Some("bytes=50000-".into()), None], "{head}");
    }
}

#[test]
fn range_is_sent_to_the_redirected_address_too() {
    let body = model_body();
    let b = body.clone();
    let server = serve_ranges(move |path, range, s| {
        if path == "/model" {
            let _ = write!(s, "HTTP/1.1 302 Found\r\nLocation: /blob\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
        } else {
            send_range(s, &b, range, usize::MAX);
        }
    });
    let t = resume_env(&body, &server.base, quick());
    leave_part(&t, "voice-test.bin.1.part", &body[..50_000]);
    assert_placed(&t, &download_and_wait(&t), &body);
    assert_eq!(server.ranges(), [Some("bytes=50000-".to_string()), Some("bytes=50000-".to_string())]);
}

#[test]
fn damaged_part_is_fetched_again_from_the_start_only_once() {
    let body = model_body();
    let b = body.clone();
    let server = serve_ranges(move |_, range, s| {
        send_range(s, &b, range, usize::MAX);
    });
    let t = resume_env(&body, &server.base, quick());
    leave_part(&t, "voice-test.bin.1.part", &[9u8; 50_000]);
    assert_placed(&t, &download_and_wait(&t), &body);
    assert_eq!(server.ranges(), [Some("bytes=50000-".into()), None]);
    // 서버의 내용이 틀렸으면 처음부터 한 번 더 받고 그만둔다.
    let other = vec![3u8; body.len()];
    let b = other.clone();
    let server = serve_ranges(move |_, range, s| {
        send_range(s, &b, range, usize::MAX);
    });
    let t = resume_env(&body, &server.base, quick());
    leave_part(&t, "voice-test.bin.1.part", &[9u8; 50_000]);
    let st = download_and_wait(&t);
    assert_eq!((&st["error"], &st["kept"]), (&json!("MODEL_HASH_MISMATCH"), &json!(0)), "{st}");
    assert_eq!(server.ranges(), [Some("bytes=50000-".into()), None]);
    assert_eq!(parts_left(&t), 0);
}

#[test]
fn network_failure_keeps_what_was_received() {
    let body = model_body();
    let b = body.clone();
    let up = Arc::new(AtomicBool::new(false));
    let first = Arc::new(AtomicUsize::new(0));
    let ok = up.clone();
    let server = serve_ranges(move |_, range, s| {
        if ok.load(Ordering::SeqCst) {
            send_range(s, &b, range, usize::MAX);
        } else if first.fetch_add(1, Ordering::SeqCst) == 0 {
            send_range(s, &b, range, 70_000);
        } else {
            fails(s);
        }
    });
    let t = resume_env(&body, &server.base, quick());
    let st = download_and_wait(&t);
    assert_eq!((&st["error"], &st["kept"]), (&json!("MODEL_DOWNLOAD_FAILED"), &json!(70_000)), "{st}");
    // 처음 것이 끊긴 뒤 다시 잇기 세 번(더 받지 못했다).
    assert_eq!(server.ranges().len(), 4);
    assert_eq!(parts_left(&t), 1);
    up.store(true, Ordering::SeqCst);
    assert_placed(&t, &download_and_wait(&t), &body);
    assert_eq!(server.ranges()[4], Some("bytes=70000-".to_string()));
}

/// 천천히 보내는 서버(1,000바이트마다 `gap`).
fn slow_server(body: Vec<u8>, gap: Duration) -> RangeServer {
    serve_ranges(move |_, range, s| {
        let from = range_from(range);
        send_range(s, &body, range, 0);
        for piece in body[from..].chunks(1_000) {
            if s.write_all(piece).is_err() {
                return;
            }
            std::thread::sleep(gap);
        }
    })
}

fn wait_received(t: &Env, at_least: u64) {
    wait_until("조금 받음", Duration::from_secs(10), || model_status(t)["received"].as_u64().unwrap() >= at_least);
}

#[test]
fn stop_keeps_the_part_and_the_next_download_continues() {
    let body = model_body();
    let server = slow_server(body.clone(), Duration::from_millis(5));
    let t = resume_env(&body, &server.base, quick());
    cmd(&t, "model_download", json!({})).unwrap();
    wait_received(&t, 10_000);
    assert_eq!(cmd(&t, "model_cancel", json!({})).unwrap()["downloading"], false);
    std::thread::sleep(Duration::from_millis(200));
    let st = model_status(&t);
    assert_eq!(st["error"], Value::Null, "멈춘 것은 실패가 아니다");
    let kept = st["kept"].as_u64().unwrap();
    assert!(kept >= 10_000 && kept < body.len() as u64, "{kept}");
    let again = cmd(&t, "model_download", json!({})).unwrap();
    assert!(again["received"].as_u64().unwrap() >= kept, "0에서 다시 시작하지 않는다: {again}");
    wait_until("받기 끝", Duration::from_secs(30), || model_status(&t)["downloading"] == false);
    assert_placed(&t, &model_status(&t), &body);
    assert_eq!(server.ranges(), [None, Some(format!("bytes={kept}-"))]);
}

#[test]
fn stop_then_start_at_once_never_shares_a_file() {
    let body = model_body();
    // 곧 끝나는 앞 받기: 기다렸다가 그 뒤를 잇는다.
    let server = slow_server(body.clone(), Duration::from_millis(5));
    let t = resume_env(&body, &server.base, quick());
    cmd(&t, "model_download", json!({})).unwrap();
    wait_received(&t, 10_000);
    cmd(&t, "model_cancel", json!({})).unwrap();
    cmd(&t, "model_download", json!({})).unwrap();
    wait_until("받기 끝", Duration::from_secs(30), || model_status(&t)["downloading"] == false);
    assert_placed(&t, &model_status(&t), &body);
    assert!(server.ranges()[1].is_some(), "이어 받았다");
    // 읽기에 걸려 끝나지 않는 앞 받기: 그 파일은 쓰지 않고 새로 받는다. 늦게 온 조각은 새 파일에 섞이지 않는다.
    let b = body.clone();
    let release = Arc::new(AtomicBool::new(false));
    let (go, n) = (release.clone(), Arc::new(AtomicUsize::new(0)));
    let server = serve_ranges(move |_, range, s| {
        if n.fetch_add(1, Ordering::SeqCst) == 0 {
            send_range(s, &b, range, 30_000);
            while !go.load(Ordering::SeqCst) {
                std::thread::sleep(Duration::from_millis(10));
            }
            let _ = s.write_all(&[0xAA; 30_000]);
        } else {
            send_range(s, &b, range, usize::MAX);
        }
    });
    let t = resume_env(&body, &server.base, quick());
    cmd(&t, "model_download", json!({})).unwrap();
    wait_received(&t, 30_000);
    cmd(&t, "model_cancel", json!({})).unwrap();
    cmd(&t, "model_download", json!({})).unwrap();
    wait_until("받기 끝", Duration::from_secs(30), || model_status(&t)["downloading"] == false);
    assert_eq!(server.ranges(), [None, None], "걸린 파일은 잇지 않는다");
    release.store(true, Ordering::SeqCst);
    std::thread::sleep(Duration::from_millis(200));
    assert_placed(&t, &model_status(&t), &body);
}

#[test]
fn delete_and_wipe_remove_the_part_and_stop_the_pause() {
    let body = model_body();
    let b = body.clone();
    let server = serve_ranges(move |_, range, s| match range {
        None => {
            send_range(s, &b, None, 70_000);
        }
        Some(_) => fails(s),
    });
    // 아주 오래 쉬는 중에도 멈추기·모두 제거가 바로 듣는다.
    let long = Resume { pauses: [Duration::from_secs(600); 3], ..quick() };
    let t = resume_env(&body, &server.base, long);
    cmd(&t, "model_download", json!({})).unwrap();
    wait_received(&t, 70_000);
    cmd(&t, "model_cancel", json!({})).unwrap();
    assert_eq!((parts_left(&t), model_status(&t)["kept"].as_u64()), (1, Some(70_000)));
    let del = cmd(&t, "model_delete", json!({})).unwrap();
    assert_eq!((parts_left(&t), &del["kept"]), (0, &json!(0)));
    cmd(&t, "model_download", json!({})).unwrap();
    wait_received(&t, 70_000);
    let started = Instant::now();
    assert_eq!(cmd(&t, "wipe_run", json!({})).unwrap()["leftover"], 0);
    assert!(started.elapsed() < Duration::from_secs(5), "쉬다가도 곧 멈춘다");
    assert!(!t.data.join("cache").exists());
}

#[test]
fn leftover_parts_are_checked_before_use() {
    let body = model_body();
    let b = body.clone();
    let server = serve_ranges(move |_, range, s| {
        send_range(s, &b, range, usize::MAX);
    });
    // 앞서 켠 앱이 남긴 것은 끝을 덜어 내고 잇는다.
    let t = resume_env(&body, &server.base, Resume { trim: 1_000, ..quick() });
    leave_part(&t, "voice-test.bin.1.part", &body[..50_000]);
    leave_part(&t, "voice-test.bin.2.part", &vec![1u8; body.len() + 1]);
    leave_part(&t, "voice-test.bin.3.part", b"");
    leave_part(&t, "old-voice.bin.1.part", b"other model");
    assert_eq!(model_status(&t)["kept"], 49_000);
    assert_placed(&t, &download_and_wait(&t), &body);
    assert_eq!(server.ranges(), [Some("bytes=49000-".into())]);
    // 링크는 따라가지 않는다(가리키는 파일은 그대로).
    #[cfg(unix)]
    {
        let t = resume_env(&body, &server.base, quick());
        let victim = t.data.join("victim");
        std::fs::create_dir_all(&t.data).unwrap();
        std::fs::write(&victim, b"keep me").unwrap();
        leave_part(&t, "other.bin.1.part", b"x");
        std::os::unix::fs::symlink(&victim, t.data.join("cache/downloads/voice-test.bin.1.part")).unwrap();
        assert_eq!(model_status(&t)["kept"], 0);
        assert_placed(&t, &download_and_wait(&t), &body);
        assert_eq!(std::fs::read(&victim).unwrap(), b"keep me");
    }
}

#[test]
fn full_disk_is_not_retried() {
    let body = model_body();
    let b = body.clone();
    let server = serve_ranges(move |_, range, s| {
        send_range(s, &b, range, usize::MAX);
    });
    let t = resume_env(&body, &server.base, Resume { full_after: Some(100_000), ..quick() });
    let st = download_and_wait(&t);
    assert_eq!(st["error"], "WRITE_FAILED", "{st}");
    assert!(st["kept"].as_u64().unwrap() <= 100_000);
    assert_eq!(server.ranges().len(), 1);
}

/// 진짜 주소에서 한 번 받는다(574MB, CI에서 돌지 않음): `BITGEUL_REAL_DOWNLOAD=1 cargo test -p bitgeul-core
/// --all-features --test stt -- --ignored real_model_download --nocapture`. 임시 폴더에 받고 끝나면 지운다.
#[test]
#[ignore = "바깥 네트워크(huggingface.co)로 574MB를 받는다"]
fn real_model_download() {
    if std::env::var_os("BITGEUL_REAL_DOWNLOAD").is_none() {
        return;
    }
    let t = env_with(Stt::new());
    let started = Instant::now();
    let first = cmd(&t, "model_download", json!({})).unwrap();
    assert_eq!(first["available"], true);
    let mut st = first;
    wait_until("진짜 받기 끝", Duration::from_secs(900), || {
        st = cmd(&t, "model_status", json!({})).unwrap();
        st["downloading"] == false
    });
    eprintln!("받기: {:?}, 상태 {st}", started.elapsed());
    assert_eq!(st["error"], Value::Null, "{st}");
    assert_eq!(st["present"], true);
    assert_eq!(st["bytes"], 574_041_195u64);
    assert_eq!(parts_left(&t), 0);
}

/// 받아 둔 모델로 whisper를 읽고 5초 조각 하나(사인파)를 전사하는 데 걸리는 시간을 잰다:
/// `BITGEUL_WHISPER_MODEL=<모델 파일> cargo test -p bitgeul-core --all-features --test stt -- --ignored whisper_chunk_timing --nocapture`.
#[cfg(feature = "stt-whisper")]
#[test]
#[ignore = "음성 모델 파일이 있어야 한다"]
fn whisper_chunk_timing() {
    use bitgeul_core::stt::whisper::WhisperTranscriber;
    use bitgeul_core::stt::Transcriber;
    let model = std::env::var_os("BITGEUL_WHISPER_MODEL").expect("BITGEUL_WHISPER_MODEL");
    let t0 = Instant::now();
    let mut t = WhisperTranscriber::load(Path::new(&model)).unwrap();
    let load = t0.elapsed();
    let pcm: Vec<f32> = (0..80_000).map(|i| (i as f32 * 2.0 * std::f32::consts::PI * 440.0 / 16_000.0).sin() * 0.3).collect();
    let silence = vec![0f32; 80_000];
    for (name, p) in [("사인파", &pcm), ("무음", &silence)] {
        let t1 = Instant::now();
        let segs = t.transcribe(p).unwrap();
        eprintln!("{name} 5초 조각 전사: {:?}, 줄 {} {:?}", t1.elapsed(), segs.len(), segs.iter().map(|s| &s.text).collect::<Vec<_>>());
    }
    eprintln!("모델 읽기: {load:?}");
}

/// 사람이 모델을 받아 두고 돌린다: `BITGEUL_WHISPER_MODEL=<모델 파일> BITGEUL_WHISPER_WAV=<16kHz 한 채널 16비트 WAV>
/// cargo test -p bitgeul-core --all-features --test stt -- --ignored whisper_transcribes_korean_sample`.
/// 소리 표본은 저장소에 넣지 않는다(직접 녹음한 짧은 한국어 말).
#[cfg(feature = "stt-whisper")]
#[test]
#[ignore = "음성 모델 파일과 직접 녹음한 WAV가 있어야 한다"]
fn whisper_transcribes_korean_sample() {
    use bitgeul_core::stt::whisper::WhisperTranscriber;
    use bitgeul_core::stt::Transcriber;
    let model = std::env::var_os("BITGEUL_WHISPER_MODEL").expect("BITGEUL_WHISPER_MODEL");
    let wav = std::env::var_os("BITGEUL_WHISPER_WAV").expect("BITGEUL_WHISPER_WAV");
    let mut r = hound::WavReader::open(wav).unwrap();
    let spec = r.spec();
    assert_eq!((spec.sample_rate, spec.channels, spec.bits_per_sample), (16_000, 1, 16), "16kHz 한 채널 16비트");
    let pcm: Vec<f32> = r.samples::<i16>().map(|s| s.unwrap() as f32 / 32768.0).collect();
    let mut t = WhisperTranscriber::load(Path::new(&model)).unwrap();
    let segs = t.transcribe(&pcm).unwrap();
    let text: String = segs.iter().map(|s| s.text.as_str()).collect();
    assert!(text.chars().any(|c| ('\u{AC00}'..='\u{D7A3}').contains(&c)), "한글이 나와야 한다: {text}");
    for s in &segs {
        assert!(s.start_ms <= s.end_ms);
    }
}

/// 진짜 모델로 녹음에서 멈춤까지: 정밀 전사가 끝난 뒤의 글이 실시간 줄보다 크게 짧아지지 않는다(글을 잃지 않는다).
/// 환경 변수는 위와 같다. `cargo test -p bitgeul-core --all-features --test stt -- --ignored whisper_refine_loses_nothing --nocapture`.
#[cfg(feature = "stt-whisper")]
#[test]
#[ignore = "음성 모델 파일과 직접 녹음한 WAV가 있어야 한다"]
fn whisper_refine_loses_nothing() {
    use bitgeul_core::stt::whisper::WhisperTranscriber;
    struct Real(std::path::PathBuf);
    impl TranscriberFactory for Real {
        fn ready(&self, _: &Path) -> bool {
            true
        }
        fn open(&self, _: &Path) -> Result<Box<dyn Transcriber>, ErrorCode> {
            Ok(Box::new(WhisperTranscriber::load(&self.0)?))
        }
    }
    let model = std::env::var_os("BITGEUL_WHISPER_MODEL").expect("BITGEUL_WHISPER_MODEL");
    let mut r = hound::WavReader::open(std::env::var_os("BITGEUL_WHISPER_WAV").expect("BITGEUL_WHISPER_WAV")).unwrap();
    let pcm: Vec<f32> = r.samples::<i16>().map(|s| s.unwrap() as f32 / 32768.0).collect();
    let (t, mic) = mic_env(Stt::new().with_factory(Arc::new(Real(model.into()))));
    let doc = open_doc(&t);
    let id = start(&t, &doc);
    let slowly = Duration::from_secs(1_800);
    // 말하는 빠르기 대신, 따라온 만큼 다음 5초를 넣는다(느린 기계에서도 실시간 줄이 다 나오게). 느린 기계는 이어지는 말을
    // 30초까지 듣지 않고 기다리므로 그만큼은 앞서간다.
    let push = |part: &[f32]| (mic.0.lock().unwrap().as_mut().unwrap())(part, 16_000, 1);
    let heard_ms = || status(&t)["transcribedMs"].as_u64().unwrap();
    for (i, part) in pcm.chunks(5 * 16_000).enumerate() {
        push(part);
        wait_until("실시간 조각", slowly, || heard_ms() + 30_000 >= (i as u64 + 1) * 5_000);
    }
    // 쉬면 마지막 말까지 듣는다.
    push(&[0.0; 16_000]);
    wait_until("마지막 말", slowly, || heard_ms() >= pcm.len() as u64 / 16);
    cmd(&t, "rec_stop", json!({})).unwrap();
    let live = saved(&t, &id).unwrap();
    wait_until("바로잡음", slowly, || status(&t)["transcribing"] == false);
    let st = status(&t);
    let refined = saved(&t, &id).unwrap();
    eprintln!("실시간\n  {}\n정밀 전사\n  {}", live.join("\n  "), refined.join("\n  "));
    assert_eq!(st["stage"], "done");
    let chars = |v: &[String]| v.iter().map(|s| s.chars().count()).sum::<usize>();
    assert!(chars(&live) > 0 && chars(&refined) * 10 >= chars(&live) * 7, "실시간 {}자 → 정밀 {}자", chars(&live), chars(&refined));
}
