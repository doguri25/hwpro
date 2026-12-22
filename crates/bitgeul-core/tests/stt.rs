//! 첫 바퀴 E2: 전사와 음성 모델 내려받기(`bitgeul_core::stt`, `rec_status`의 `lines`, `model_*`).
//! `cargo test -p bitgeul-core --all-features --test stt`
//!
//! 마이크·실제 모델·바깥 네트워크를 쓰지 않는다. 소리는 `SineSource`, 전사는 `FakeTranscriber`,
//! 내려받기는 이 시험 안의 가짜 HTTP 서버(`127.0.0.1`의 `TcpListener`)만 쓴다.
#![cfg(feature = "testkit")]

use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use bitgeul_core::clock::ManualClock;
use bitgeul_core::commands::{dispatch, Core};
use bitgeul_core::config::CoreConfig;
use bitgeul_core::net::NetPolicy;
use bitgeul_core::protocol::{DocStatus, ErrorCode};
use bitgeul_core::rec::{Recorder, SineSource};
use bitgeul_core::stt::fake::FakeTranscriber;
use bitgeul_core::stt::model::ModelSpec;
use bitgeul_core::stt::Stt;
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
    // 첫 5초 조각이 쓰기 스레드에서 전사 스레드로 넘어가 줄이 된다 — 녹음은 계속 중이다.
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
        json!({ "present": false, "bytes": body.len(), "received": 0, "downloading": false, "available": true, "error": null })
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
        json!({ "present": false, "bytes": 0, "received": 0, "downloading": false, "available": false, "error": null })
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
