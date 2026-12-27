//! 문서마다 AI 끄기(`ai_doc`, `ai_off.json`): 끈 문서의 글과 녹음은 어느 길로도 나가지 않고, 저장하고 다시 켜도 꺼져 있다.
//! 제공자는 가짜뿐이다(소켓 없음). 기록 파일의 규칙은 `ai/off.rs`의 시험이 본다.
//! `cargo test -p bitgeul-core --all-features --test ai_off`
#![cfg(feature = "testkit")]

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use bitgeul_core::ai::fake::FakeProvider;
use bitgeul_core::ai::{AiProvider, KeyCheck, Ready, SuggestResp, SummaryReq, SummaryResp};
use bitgeul_core::commands::{dispatch, Core};
use bitgeul_core::config::CoreConfig;
use bitgeul_core::protocol::ErrorCode;
use bitgeul_core::rec::{store, RecLine, Recorder, SineSource, Transcript};
use bitgeul_core::secret::MemoryStore;
use bitgeul_core::testkit::{edit_fixture, edit_fixture_hwpx, make_odt_with_content, odt_content_xml, EditFixture};
use serde_json::{json, Value};

const SETTLE: Duration = Duration::from_secs(30);

struct Env {
    dir: tempfile::TempDir,
    core: Arc<Core>,
    ai: Arc<FakeProvider>,
}

fn core(data: &Path, ai: Arc<dyn AiProvider>) -> Arc<Core> {
    let mut cfg = CoreConfig::new(data.to_owned());
    cfg.secret = Arc::new(MemoryStore::new());
    cfg.ai = Some(ai);
    cfg.temp_roots = Vec::new();
    cfg.recorder = Arc::new(Recorder::new(SineSource::opener(16_000, 1)));
    Arc::new(Core::with_config(cfg))
}

fn env() -> Env {
    let dir = tempfile::tempdir().unwrap();
    let ai = Arc::new(FakeProvider::append_to_selection(" (고침)"));
    Env { core: core(&dir.path().join("data"), ai.clone()), ai, dir }
}

impl Env {
    /// 앱을 껐다 켠다.
    fn restart(&mut self) {
        self.core = core(&self.dir.path().join("data"), self.ai.clone());
    }

    fn call(&self, name: &str, args: Value) -> Result<Value, ErrorCode> {
        dispatch(&self.core, name, args).map_err(|e| e.code)
    }

    fn settled(&self, id: String) -> String {
        self.core.docs.wait_settled(&id, SETTLE).unwrap();
        id
    }

    fn open(&self, path: &Path) -> String {
        self.settled(self.core.docs.open_path(path).doc_id)
    }

    fn file(&self, name: &str) -> PathBuf {
        let path = self.dir.path().join(name);
        let bytes = match path.extension().and_then(|e| e.to_str()) {
            Some("hwp") => edit_fixture(EditFixture::Table),
            Some("odt") => make_odt_with_content(&odt_content_xml("<text:p>첫 문단</text:p><text:p>둘째 문단</text:p>")),
            Some("md") => "첫 문단\n\n둘째 문단\n".into(),
            _ => edit_fixture_hwpx(EditFixture::Table),
        };
        std::fs::write(&path, bytes).unwrap();
        path
    }

    fn new_doc(&self) -> String {
        self.settled(self.call("doc_new", json!({ "format": "hwpx" })).unwrap()["docId"].as_str().unwrap().to_owned())
    }

    fn close(&self, id: &str) {
        self.call("doc_close", json!({ "docId": id })).unwrap();
    }

    fn set(&self, id: &str, off: bool) {
        assert_eq!(self.call("ai_doc", json!({ "docId": id, "off": off })), Ok(json!({ "off": off })));
    }

    fn off(&self, id: &str) -> bool {
        self.call("ai_doc", json!({ "docId": id })).unwrap()["off"].as_bool().unwrap()
    }

    fn write(&self, id: &str, text: &str) {
        let cmds = json!([{ "kind": "InsertText", "at": { "section": 0, "para": 0, "offset": 0, "cell": [] }, "text": text }]);
        self.call("doc_edit", json!({ "docId": id, "cmds": cmds })).unwrap();
    }

    fn prepare(&self, id: &str, typing: bool) -> Result<Value, ErrorCode> {
        self.call("ai_prepare", json!({ "docId": id, "from": { "section": 0, "para": 0, "offset": 0, "cell": [] }, "prompt": "문서 전체를 높임말로", "typing": typing }))
    }

    fn send(&self, id: &str, prep: &Value) -> Result<Value, ErrorCode> {
        self.call("ai_suggest", json!({ "docId": id, "prepId": prep["prepId"] }))
    }

    /// 이 문서로 잠깐 녹음하고 받아 적은 글을 넣는다.
    fn record(&self, id: &str) -> String {
        let rec = self.call("rec_start", json!({ "docId": id })).unwrap()["recId"].as_str().unwrap().to_owned();
        std::thread::sleep(Duration::from_millis(150));
        self.call("rec_stop", json!({})).unwrap();
        let line = |i: u64, text: &str| RecLine { start_ms: i * 5000, end_ms: i * 5000 + 5000, text: text.into() };
        let tr = Transcript { version: 1, lines: vec![line(0, "초안은 금요일까지 하죠."), line(1, "좋습니다.")] };
        let path = store::rec_dir(&self.dir.path().join("data"), &rec).unwrap().join(store::TRANSCRIPT_FILE);
        store::write_private(&path, &serde_json::to_vec(&tr).unwrap()).unwrap();
        rec
    }

    fn summarize(&self, rec: &str, again: bool) -> Result<Value, ErrorCode> {
        self.call("ai_summarize", json!({ "recId": rec, "again": again }))
    }

    /// 짜기, 보내기, 요약이 모두 막혀 있고 아무것도 나가지 않는다.
    fn blocked(&self, id: &str) {
        let sent = (self.ai.calls(), self.ai.summary_calls());
        assert!(self.off(id));
        assert_eq!(self.prepare(id, false), Err(ErrorCode::AiOff));
        assert_eq!(self.prepare(id, true), Err(ErrorCode::AiOff));
        assert_eq!((self.ai.calls(), self.ai.summary_calls()), sent);
    }

    fn open_for_ai(&self, id: &str) {
        assert!(!self.off(id));
        let prep = self.prepare(id, false).unwrap();
        self.send(id, &prep).unwrap();
    }
}

/// 끈 문서만 막힌다. 끄기 전에 짜 둔 것도 나가지 않고, 문서와 파일은 그대로다.
#[test]
fn an_off_document_sends_nothing_and_stays_as_it_was() {
    let e = env();
    let path = e.file("가.hwp");
    let before = std::fs::read(&path).unwrap();
    let (id, other) = (e.open(&path), e.open(&e.file("나.hwpx")));
    e.open_for_ai(&id);
    let prep = e.prepare(&id, false).unwrap();
    e.set(&id, true);
    let sent = e.ai.calls();
    assert_eq!(e.send(&id, &prep), Err(ErrorCode::AiOff));
    assert_eq!(e.ai.calls(), sent);
    e.blocked(&id);
    e.open_for_ai(&other);
    // 끔은 문서의 일이 아니다: 고친 것으로 치지 않고, 되돌릴 것도 없다.
    e.core.docs.save_now(&id).unwrap();
    assert!(std::fs::read(&path).unwrap() == before);
    e.set(&id, false);
    e.open_for_ai(&id);
    assert_eq!(e.call("ai_doc", json!({ "docId": "없음" })), Err(ErrorCode::UnknownDoc));
}

/// 받은 문서는 고쳐 저장하고 앱을 다시 켜도 꺼져 있다.
#[test]
fn a_received_document_stays_off_after_saving_and_restarting() {
    for name in ["가.hwp", "가.hwpx"] {
        let mut e = env();
        let path = e.file(name);
        let id = e.open(&path);
        e.set(&id, true);
        for text in ["하나", "둘"] {
            e.write(&id, text);
            e.core.docs.save_now(&id).unwrap();
            e.blocked(&id);
        }
        e.close(&id);
        e.blocked(&e.open(&path));
        e.restart();
        let id = e.open(&path);
        e.blocked(&id);
        // 다른 곳에 저장해도 같은 문서다.
        let moved = e.dir.path().join(format!("옮김-{name}"));
        e.core.docs.save_as(&id, &moved).unwrap();
        e.blocked(&id);
        e.restart();
        e.blocked(&e.open(&moved));
    }
}

/// 새 문서는 저장할 때마다 번호가 바뀐다. 끔이 따라간다.
#[test]
fn a_new_document_stays_off_through_every_save() {
    let mut e = env();
    let (id, other) = (e.new_doc(), e.new_doc());
    e.set(&id, true);
    e.write(&id, "하나");
    e.blocked(&id);
    let path = e.dir.path().join("새.hwpx");
    e.core.docs.save_as(&id, &path).unwrap();
    e.blocked(&id);
    for text in ["둘", "셋"] {
        e.write(&id, text);
        e.core.docs.save_now(&id).unwrap();
        e.blocked(&id);
    }
    e.write(&other, "다른 글");
    e.open_for_ai(&other);
    e.restart();
    let id = e.open(&path);
    e.blocked(&id);
    // 다시 연 뒤 켜면 켜진 채로 간다.
    e.set(&id, false);
    e.write(&id, "넷");
    e.core.docs.save_now(&id).unwrap();
    e.open_for_ai(&id);
}

/// 끈 문서를 저장한 파일은 어느 것이든 꺼진 채다: 다른 곳에 저장해 남은 앞 파일도, 파일 관리자에서 베껴 둔 것도, 그 뒤 원래 것을 더 고쳐도.
#[test]
fn every_saved_file_of_an_off_document_stays_off() {
    for name in ["가.hwp", "가.hwpx", "가.odt", "가.md", "새 문서.hwpx"] {
        let mut e = env();
        let path = e.dir.path().join(name);
        let at = |tag: &str| e.dir.path().join(format!("{tag}-{name}"));
        let (early, kept, moved, twin) = (at("끈 때"), at("베낌"), at("옮김"), at("쌍둥이"));
        let id = if name.starts_with('새') {
            let id = e.new_doc();
            e.write(&id, "처음");
            e.core.docs.save_as(&id, &path).unwrap();
            id
        } else {
            let id = e.open(&e.file(name));
            e.write(&id, "처음");
            e.core.docs.save_now(&id).unwrap();
            id
        };
        // 끄기만 하고 더 고치지 않은 파일도 그렇다.
        e.set(&id, true);
        std::fs::copy(&path, &early).unwrap();
        e.write(&id, "하나");
        e.core.docs.save_now(&id).unwrap();
        std::fs::copy(&path, &kept).unwrap();
        std::fs::copy(&path, &twin).unwrap();
        e.core.docs.save_as(&id, &moved).unwrap();
        for text in ["둘", "셋"] {
            e.write(&id, text);
            e.core.docs.save_now(&id).unwrap();
        }
        e.close(&id);
        e.restart();
        for file in [&path, &early, &kept, &moved] {
            assert!(e.off(&e.open(file)), "{}", file.display());
        }
        // 베낀 것을 고쳐 저장해도 그렇고, 그것이 원래 파일을 풀지도 않는다.
        let id = e.open(&twin);
        e.write(&id, "넷");
        e.core.docs.save_now(&id).unwrap();
        e.close(&id);
        e.restart();
        e.blocked(&e.open(&twin));
        e.blocked(&e.open(&path));
        // 켜면 그 문서와 지금 파일이 켜진다. 따로 남은 옛 파일은 꺼진 채다.
        let id = e.open(&moved);
        e.set(&id, false);
        e.open_for_ai(&id);
        e.write(&id, "다섯");
        e.core.docs.save_now(&id).unwrap();
        e.close(&id);
        e.restart();
        e.open_for_ai(&e.open(&moved));
        assert!(e.off(&e.open(&kept)));
    }
}

/// 바깥에서 바뀐 파일을 다시 불러오면 녹음도 그 문서를 따라간다: 다시 켜면 앞서 한 녹음도 요약할 수 있다.
#[test]
fn recordings_follow_a_reloaded_document() {
    let e = env();
    let path = e.file("가.hwpx");
    let id = e.open(&path);
    let rec = e.record(&id);
    e.set(&id, true);
    let far = env();
    let theirs = far.file("바깥.hwpx");
    let other = far.open(&theirs);
    far.write(&other, "바깥에서");
    far.core.docs.save_now(&other).unwrap();
    std::fs::copy(&theirs, &path).unwrap();
    e.call("doc_reload", json!({ "docId": id })).unwrap();
    let id = e.settled(id);
    assert_eq!(e.summarize(&rec, false), Err(ErrorCode::AiOff));
    e.set(&id, false);
    e.summarize(&rec, false).unwrap();
    let of = |id: &str| -> Vec<String> {
        let list = e.call("rec_list", json!({ "docId": id })).unwrap();
        list.as_array().unwrap().iter().map(|r| r["recId"].as_str().unwrap().to_owned()).collect()
    };
    assert_eq!(of(&id), [rec]);
}

/// 저장하는 동안에도 틈이 없다: 번호가 바뀌는 사이에 물어도 늘 꺼져 있다.
#[test]
fn there_is_no_gap_while_the_number_changes() {
    let e = env();
    let id = e.new_doc();
    e.set(&id, true);
    let path = e.dir.path().join("새.hwpx");
    e.write(&id, "처음");
    e.core.docs.save_as(&id, &path).unwrap();
    let stop = std::sync::atomic::AtomicBool::new(false);
    std::thread::scope(|s| {
        let asking = s.spawn(|| {
            let mut asked = 0;
            while !stop.load(Ordering::SeqCst) {
                assert!(e.off(&id), "{asked}번째에 풀렸다");
                asked += 1;
            }
            asked
        });
        for i in 0..12 {
            e.write(&id, &format!("{i}"));
            e.core.docs.save_now(&id).unwrap();
        }
        stop.store(true, Ordering::SeqCst);
        assert!(asking.join().unwrap() > 100);
    });
}

/// 사본과, 바깥에서 바뀐 것을 그 자리에서 다시 읽은 문서는 꺼진 채다. 빛글이 모르는 사이에 바뀐 파일은 다른 문서로 보인다.
#[test]
fn copies_and_reloads_stay_off_but_a_file_changed_elsewhere_is_a_new_document() {
    let e = env();
    let path = e.file("가.hwpx");
    let id = e.open(&path);
    e.set(&id, true);
    e.write(&id, "사본에만");
    let copy = e.dir.path().join("사본.hwpx");
    let made = e.core.docs.save_copy(&id, &copy).unwrap();
    let copied = e.settled(e.core.docs.open_copy(made.copy).unwrap().doc_id);
    e.blocked(&copied);
    e.core.docs.save_now(&id).unwrap();
    // 다른 프로그램이 고친 것처럼 다른 내용의 문서를 그 자리에 놓는다(이 앱의 기록이 모르는 바이트).
    let changed = |text: &str| {
        let far = env();
        let path = far.file("바깥.hwpx");
        let id = far.open(&path);
        far.write(&id, text);
        far.core.docs.save_now(&id).unwrap();
        std::fs::read(&path).unwrap()
    };
    std::fs::write(&path, changed("하나")).unwrap();
    e.call("doc_reload", json!({ "docId": id })).unwrap();
    let id = e.settled(id);
    e.blocked(&id);
    e.close(&id);
    e.blocked(&e.open(&path));
    let last = changed("둘");
    let path = e.dir.path().join("모르는 사이.hwpx");
    std::fs::write(&path, last).unwrap();
    assert!(!e.off(&e.open(&path)));
}

/// 기록을 읽지 못하면 모든 문서를 막고, 그 문서에서 켜면 그 문서만 풀린다.
#[test]
fn a_broken_record_blocks_every_document_until_turned_on() {
    let e = env();
    let (id, other) = (e.open(&e.file("가.hwp")), e.new_doc());
    e.write(&other, "글");
    std::fs::write(e.dir.path().join("data").join("ai_off.json"), "{ 깨짐").unwrap();
    e.blocked(&id);
    e.blocked(&other);
    e.set(&id, false);
    e.open_for_ai(&id);
    e.blocked(&other);
}

/// 녹음 요약도 막힌다: 그 문서에서 한 녹음이면 문서가 닫혀 있어도, 저장해 번호가 바뀌어도 그렇다. 만들어 둔 요약은 보내지 않고 그대로 준다.
#[test]
fn recordings_of_an_off_document_are_not_summarized() {
    let e = env();
    let (id, other) = (e.new_doc(), e.open(&e.file("나.hwp")));
    let (rec, old, free) = (e.record(&id), e.record(&id), e.record(&other));
    let made = e.summarize(&old, false).unwrap();
    e.set(&id, true);
    let sent = e.ai.summary_calls();
    assert_eq!(e.summarize(&rec, false), Err(ErrorCode::AiOff));
    e.write(&id, "저장");
    e.core.docs.save_as(&id, &e.dir.path().join("새.hwpx")).unwrap();
    e.close(&id);
    assert_eq!(e.summarize(&rec, false), Err(ErrorCode::AiOff));
    assert_eq!(e.summarize(&old, false).unwrap()["summary"], made["summary"]);
    assert_eq!(e.summarize(&old, true), Err(ErrorCode::AiOff));
    assert_eq!(e.ai.summary_calls(), sent);
    e.summarize(&free, false).unwrap();
    assert_eq!(e.ai.summary_calls(), sent + 1);
}

/// 첫 요청에서 풀어 줄 때까지 멈춰 있는 제공자.
struct Slow {
    started: Mutex<Sender<()>>,
    go: Mutex<Receiver<()>>,
    calls: AtomicUsize,
}

impl AiProvider for Slow {
    fn send(&self, _: &Ready) -> Result<SuggestResp, ErrorCode> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        self.started.lock().unwrap().send(()).unwrap();
        self.go.lock().unwrap().recv_timeout(SETTLE).unwrap();
        Err(ErrorCode::AiRefused)
    }
    fn summarize(&self, _: &SummaryReq) -> Result<SummaryResp, ErrorCode> {
        unreachable!()
    }
    fn check_key(&self) -> Result<KeyCheck, ErrorCode> {
        unreachable!()
    }
}

/// 앞 요청 뒤에 줄 서 있는 동안 끄면 나가지 않는다.
#[test]
fn turning_off_stops_a_request_still_in_line() {
    let dir = tempfile::tempdir().unwrap();
    let ((started, on_start), (go, wait)) = (channel(), channel());
    let slow = Arc::new(Slow { started: Mutex::new(started), go: Mutex::new(wait), calls: AtomicUsize::new(0) });
    let ai = Arc::new(FakeProvider::append_to_selection(""));
    let e = Env { core: core(&dir.path().join("data"), slow.clone()), ai, dir };
    let (id, other) = (e.open(&e.file("가.hwp")), e.open(&e.file("나.hwp")));
    let (first, second) = (e.prepare(&other, false).unwrap(), e.prepare(&id, false).unwrap());
    std::thread::scope(|s| {
        let one = s.spawn(|| e.send(&other, &first));
        on_start.recv_timeout(SETTLE).unwrap();
        let two = s.spawn(|| e.send(&id, &second));
        std::thread::sleep(Duration::from_millis(300));
        e.set(&id, true);
        go.send(()).unwrap();
        go.send(()).unwrap();
        assert_eq!(one.join().unwrap(), Err(ErrorCode::AiRefused));
        assert_eq!(two.join().unwrap(), Err(ErrorCode::AiOff));
    });
    assert_eq!(slow.calls.load(Ordering::SeqCst), 1);
}
