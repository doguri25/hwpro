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
    assert_eq!(ids, ["1700000000000-0", "1700000000000-1"]);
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
    assert_eq!(list, json!([info]));
    let ans = serde_json::to_string(&list).unwrap();
    assert!(!ans.contains('/'));
    assert_eq!(store::list(&t.data, "0".repeat(32).as_str()).len(), 0);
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
