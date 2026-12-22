//! 두 번째 바퀴 H1: 받아 적은 줄을 눌러 듣기(`rec_audio`, `bitgeul_core::rec::audio`).
//! `cargo test -p bitgeul-core --all-features --test rec_audio`
//!
//! 소리 파일은 시험이 임시 폴더에 직접 만든다(마이크·남의 소리 없음). 큰 파일도 임시 폴더에 두고 시험이 끝나면 지워진다.
#![cfg(feature = "testkit")]

use std::io::{Cursor, Seek, SeekFrom, Write};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use base64::engine::general_purpose::STANDARD;
use base64::Engine as _;
use bitgeul_core::clock::ManualClock;
use bitgeul_core::commands::{dispatch, Core};
use bitgeul_core::config::CoreConfig;
use bitgeul_core::protocol::{DocStatus, ErrorCode};
use bitgeul_core::rec::{store, Recorder, SineSource};
use bitgeul_core::testkit::hwpx_fixture;
use serde_json::{json, Value};
use tempfile::TempDir;

struct Env {
    tmp: TempDir,
    data: PathBuf,
    core: Core,
}

fn env_with(recorder: Option<Recorder>) -> Env {
    let tmp = tempfile::tempdir().unwrap();
    let data = tmp.path().join("app").join("data");
    let mut cfg = CoreConfig::new(data.clone());
    cfg.clock = Arc::new(ManualClock::new(1_700_000_000_000));
    if let Some(r) = recorder {
        cfg.recorder = Arc::new(r);
    }
    Env { core: Core::with_config(cfg), tmp, data }
}

fn cmd(t: &Env, args: Value) -> Result<Value, ErrorCode> {
    dispatch(&t.core, "rec_audio", args).map_err(|e| e.code)
}

/// 440Hz 사인파 표본(번호 `i`, 빠르기 `rate`).
fn sine(i: u64, rate: u32) -> i16 {
    ((2.0 * std::f64::consts::PI * 440.0 * i as f64 / rate as f64).sin() * 8000.0).round() as i16
}

/// 녹음 폴더 하나를 만들고 `frames`칸짜리 사인파 WAV를 둔다. 번호를 돌려준다.
fn make_rec(t: &Env, rate: u32, channels: u16, frames: u64) -> String {
    let (id, dir) = store::create_rec_dir(&t.data, 1_700_000_000_000).unwrap();
    let spec = hound::WavSpec { channels, sample_rate: rate, bits_per_sample: 16, sample_format: hound::SampleFormat::Int };
    let mut w = hound::WavWriter::new(std::io::BufWriter::new(std::fs::File::create(dir.join(store::AUDIO_FILE)).unwrap()), spec).unwrap();
    for i in 0..frames {
        for _ in 0..channels {
            // 모든 채널에 같은 값(평균이 그대로 사인파).
            w.write_sample(sine(i, rate)).unwrap();
        }
    }
    w.finalize().unwrap();
    id
}

/// 답의 `wav`를 풀어 (사양, 표본)을 돌려준다.
fn decode(v: &Value) -> (hound::WavSpec, Vec<i16>) {
    let bytes = STANDARD.decode(v["wav"].as_str().unwrap()).unwrap();
    let r = hound::WavReader::new(Cursor::new(bytes)).unwrap();
    let spec = r.spec();
    (spec, r.into_samples::<i16>().map(|s| s.unwrap()).collect())
}

#[test]
fn chunk_matches_original_from_position() {
    let t = env_with(None);
    let id = make_rec(&t, 16_000, 1, 16_000 * 10);
    let v = cmd(&t, json!({ "recId": id, "fromMs": 1500, "ms": 2000 })).unwrap();
    assert_eq!((v["fromMs"].as_u64(), v["ms"].as_u64(), v["totalMs"].as_u64()), (Some(1500), Some(2000), Some(10_000)));
    let (spec, got) = decode(&v);
    assert_eq!((spec.channels, spec.sample_rate, spec.bits_per_sample), (1, 16_000, 16));
    let want: Vec<i16> = (24_000..24_000 + 32_000).map(|i| sine(i, 16_000)).collect();
    assert_eq!(got, want, "fromMs부터의 표본이 원본과 같다");
    // 이어 받으면 이어진다(앞 조각 끝 = 다음 조각 시작).
    let next = decode(&cmd(&t, json!({ "recId": id, "fromMs": 3500, "ms": 1000 })).unwrap()).1;
    let want: Vec<i16> = (56_000..56_000 + 16_000).map(|i| sine(i, 16_000)).collect();
    assert_eq!(next, want);
}

#[test]
fn past_the_end_is_cut_or_empty() {
    let t = env_with(None);
    let id = make_rec(&t, 16_000, 1, 16_000 * 3);
    // 끝을 넘으면 있는 만큼만.
    let v = cmd(&t, json!({ "recId": id, "fromMs": 2500, "ms": 5000 })).unwrap();
    assert_eq!((v["ms"].as_u64(), v["totalMs"].as_u64()), (Some(500), Some(3000)));
    assert_eq!(decode(&v).1.len(), 8_000);
    // 정확히 끝이거나 그 너머면 빈 조각(머리만 있는 WAV).
    for from in [3000u64, 3001, 1_000_000_000_000] {
        let v = cmd(&t, json!({ "recId": id, "fromMs": from, "ms": 1000 })).unwrap();
        assert_eq!((v["fromMs"].as_u64(), v["ms"].as_u64(), v["totalMs"].as_u64()), (Some(from), Some(0), Some(3000)));
        let (spec, s) = decode(&v);
        assert!(s.is_empty() && spec.sample_rate == 16_000);
    }
    // ms는 1~30000으로 자른다.
    assert_eq!(cmd(&t, json!({ "recId": id, "fromMs": 0, "ms": 0 })).unwrap()["ms"], 1);
    let long = make_rec(&t, 16_000, 1, 16_000 * 35);
    assert_eq!(cmd(&t, json!({ "recId": long, "fromMs": 0, "ms": 99_999 })).unwrap()["ms"], 30_000);
    // 모양이 틀린 인자.
    for bad in [json!({ "recId": id, "fromMs": -1, "ms": 10 }), json!({ "recId": id, "fromMs": 0 }), json!({ "recId": id, "ms": 5 })] {
        assert_eq!(cmd(&t, bad).unwrap_err(), ErrorCode::BadArgs);
    }
}

#[test]
fn stereo_44k_file_comes_back_as_16k_mono() {
    let t = env_with(None);
    let id = make_rec(&t, 44_100, 2, 44_100 * 6);
    let v = cmd(&t, json!({ "recId": id, "fromMs": 1000, "ms": 2000 })).unwrap();
    assert_eq!(v["totalMs"], 6000);
    let (spec, got) = decode(&v);
    assert_eq!((spec.channels, spec.sample_rate, spec.bits_per_sample), (1, 16_000, 16));
    assert!((got.len() as i64 - 32_000).abs() <= 2, "{}", got.len());
    assert!((v["ms"].as_i64().unwrap() - 2000).abs() <= 1);
    // 440Hz 사인파가 그대로 440Hz로 들린다: 0을 지나는 횟수가 2초에 약 1760번, 크기는 8000 안쪽.
    let crossings = got.windows(2).filter(|w| (w[0] < 0) != (w[1] < 0)).count();
    assert!((1700..1820).contains(&crossings), "{crossings}");
    let peak = got.iter().map(|s| s.unsigned_abs()).max().unwrap();
    assert!((6000..=8000).contains(&peak), "{peak}");
    // 끝 넘김도 같다.
    let tail = cmd(&t, json!({ "recId": id, "fromMs": 5500, "ms": 5000 })).unwrap();
    assert!((tail["ms"].as_i64().unwrap() - 500).abs() <= 1, "{tail}");
}

#[test]
fn rec_id_goes_through_rec_dir() {
    let t = env_with(None);
    let id = make_rec(&t, 16_000, 1, 16_000);
    // 폴더 밖 파일이 있어도 번호 꼴이 아니면 닿지 못한다.
    std::fs::write(t.data.join("audio.wav"), b"x").unwrap();
    for bad in ["../x", "..", "", "-", "1-2-3", "../recordings/1700000000000-0", "1700000000000-0/..", "1700000000000-0\0"] {
        assert_eq!(cmd(&t, json!({ "recId": bad, "fromMs": 0, "ms": 100 })).unwrap_err(), ErrorCode::BadArgs, "{bad:?}");
    }
    // 꼴은 맞지만 없는 녹음.
    assert_eq!(cmd(&t, json!({ "recId": "5-0", "fromMs": 0, "ms": 100 })).unwrap_err(), ErrorCode::NotFound);
    // 폴더는 있는데 소리 파일이 없다.
    let (empty, _) = store::create_rec_dir(&t.data, 7).unwrap();
    assert_eq!(cmd(&t, json!({ "recId": empty, "fromMs": 0, "ms": 100 })).unwrap_err(), ErrorCode::NotFound);
    assert!(cmd(&t, json!({ "recId": id, "fromMs": 0, "ms": 100 })).is_ok());
    // 소리 파일이 링크면 따라가지 않는다.
    #[cfg(unix)]
    {
        let (linked, dir) = store::create_rec_dir(&t.data, 8).unwrap();
        std::os::unix::fs::symlink(t.data.join("recordings").join(&id).join(store::AUDIO_FILE), dir.join(store::AUDIO_FILE)).unwrap();
        assert_eq!(cmd(&t, json!({ "recId": linked, "fromMs": 0, "ms": 100 })).unwrap_err(), ErrorCode::ReadFailed);
    }
}

#[test]
fn writing_recording_is_busy_until_stopped() {
    let t = env_with(Some(Recorder::new(SineSource::opener(48_000, 2))));
    let path = t.tmp.path().join("docs").join("회의.hwpx");
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(&path, hwpx_fixture(1)).unwrap();
    let doc = t.core.docs.open_path(&path).doc_id;
    let s = t.core.docs.wait_settled(&doc, Duration::from_secs(60)).unwrap();
    assert!(matches!(s.status, DocStatus::Ready { .. }), "{s:?}");

    let started = dispatch(&t.core, "rec_start", json!({ "docId": doc })).unwrap();
    let rec_id = started["recId"].as_str().unwrap().to_string();
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(cmd(&t, json!({ "recId": rec_id, "fromMs": 0, "ms": 100 })).unwrap_err(), ErrorCode::RecBusy);
    dispatch(&t.core, "rec_stop", json!({})).unwrap();
    // 멈춘 뒤 전사까지 끝나(모델 없음 → 바로) 쓰기가 끝나면 읽힌다.
    let mut got = None;
    for _ in 0..100 {
        match cmd(&t, json!({ "recId": rec_id, "fromMs": 0, "ms": 100 })) {
            Ok(v) => {
                got = Some(v);
                break;
            }
            Err(ErrorCode::RecBusy) => std::thread::sleep(Duration::from_millis(50)),
            Err(e) => panic!("{e:?}"),
        }
    }
    let v = got.expect("멈춘 뒤에는 읽혀야 한다");
    assert_eq!(v["ms"], 100);
    assert_eq!(decode(&v).1.len(), 1600);
}

/// 두 시간짜리 16kHz 한 채널 파일(희소 파일)에서 끝 가까운 자리를 0.2초 안에 읽는다.
#[test]
fn two_hour_file_answers_fast() {
    let t = env_with(None);
    let (id, dir) = store::create_rec_dir(&t.data, 99).unwrap();
    let frames: u64 = 2 * 3600 * 16_000;
    let data_len = (frames * 2) as u32;
    let mut f = std::fs::File::create(dir.join(store::AUDIO_FILE)).unwrap();
    // 44바이트 머리를 손으로 쓴다(표본 1억 개를 hound로 쓰지 않으려고). 나머지는 0으로 채워진 희소 파일.
    let mut head = Vec::new();
    head.extend_from_slice(b"RIFF");
    head.extend_from_slice(&(36 + data_len).to_le_bytes());
    head.extend_from_slice(b"WAVEfmt ");
    head.extend_from_slice(&16u32.to_le_bytes());
    head.extend_from_slice(&1u16.to_le_bytes()); // PCM
    head.extend_from_slice(&1u16.to_le_bytes()); // 한 채널
    head.extend_from_slice(&16_000u32.to_le_bytes());
    head.extend_from_slice(&32_000u32.to_le_bytes());
    head.extend_from_slice(&2u16.to_le_bytes());
    head.extend_from_slice(&16u16.to_le_bytes());
    head.extend_from_slice(b"data");
    head.extend_from_slice(&data_len.to_le_bytes());
    f.write_all(&head).unwrap();
    f.set_len(44 + data_len as u64).unwrap();
    // 7000~7020초 자리에 사인파를 둔다.
    let from_frame = 7_000u64 * 16_000;
    f.seek(SeekFrom::Start(44 + from_frame * 2)).unwrap();
    let body: Vec<u8> = (0..20u64 * 16_000).flat_map(|i| sine(i, 16_000).to_le_bytes()).collect();
    f.write_all(&body).unwrap();
    drop(f);

    // 다섯 번 물어 가장 빠른 답으로 본다: 붐비는 기계의 기다림이 아니라 파일을 통째로 읽는지를 가리려는 시험이다.
    let fastest = |from_ms: u64| {
        let ask = || {
            let t0 = Instant::now();
            let v = cmd(&t, json!({ "recId": id, "fromMs": from_ms, "ms": 20_000 })).unwrap();
            (t0.elapsed(), v)
        };
        (0..5).map(|_| ask()).min_by_key(|(took, _)| *took).unwrap()
    };
    let (took, v) = fastest(7_000_000);
    eprintln!("두 시간 파일 20초 조각: {took:?}");
    assert_eq!((v["ms"].as_u64(), v["totalMs"].as_u64()), (Some(20_000), Some(7_200_000)));
    let (_, got) = decode(&v);
    assert_eq!(got.len(), 320_000);
    assert_eq!(got[..64], (0..64).map(|i| sine(i, 16_000)).collect::<Vec<_>>()[..], "자리가 맞다");
    assert!(took < Duration::from_millis(200), "{took:?}");
    // 파일 끝 쪽도 마찬가지.
    let (took, end) = fastest(7_199_000);
    assert_eq!(end["ms"], 1000);
    assert!(took < Duration::from_millis(200), "{took:?}");
}
