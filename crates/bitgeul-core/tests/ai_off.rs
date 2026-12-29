//! 문서마다 AI 끄기(`ai_doc`, `ai_off.bin`): 끈 문서의 글과 녹음은 어느 길로도 나가지 않고, 저장하고 다시 켜도 꺼져 있다.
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
use sha2::{Digest, Sha256};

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
        let why = off.then_some("AI_OFF");
        assert_eq!(self.call("ai_doc", json!({ "docId": id, "off": off })), Ok(json!({ "off": off, "why": why })));
    }

    fn off(&self, id: &str) -> bool {
        self.call("ai_doc", json!({ "docId": id })).unwrap()["off"].as_bool().unwrap()
    }

    fn write(&self, id: &str, text: &str) {
        let cmds = json!([{ "kind": "InsertText", "at": { "section": 0, "para": 0, "offset": 0, "cell": [] }, "text": text }]);
        self.call("doc_edit", json!({ "docId": id, "cmds": cmds })).unwrap();
    }

    fn save(&self, id: &str, text: &str) {
        self.write(id, text);
        self.core.docs.save_now(id).unwrap();
    }

    /// 끔을 적지 못했다고 화면에 알렸는가.
    fn lost(&self, id: &str) -> bool {
        self.call("doc_status", json!({ "docId": id })).unwrap()["status"]["aiOffLost"].as_bool().unwrap()
    }

    /// 끈 기록을 읽지도 쓰지도 못하게 하거나(그 자리에 폴더를 둔다) 되돌린다.
    fn shut(&self, shut: bool) {
        let (book, aside) = (self.dir.path().join("data/ai_off.bin"), self.dir.path().join("aside"));
        if shut {
            std::fs::rename(&book, &aside).unwrap();
            std::fs::create_dir(&book).unwrap();
        } else {
            std::fs::remove_dir(&book).unwrap();
            std::fs::rename(&aside, &book).unwrap();
        }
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

/// 켜기는 지금 연 파일만 켠다. 같은 받은 파일에서 나온 다른 벌(꺼 둔 받은 원본, 따로 저장한 것, 베낀 것)은 꺼진 채다.
#[test]
fn turning_on_frees_only_the_file_that_is_open() {
    for name in ["원본.hwp", "원본.hwpx", "원본.odt", "원본.md"] {
        let mut e = env();
        let path = e.file(name);
        let shared = e.dir.path().join(format!("공개용-{name}"));
        // 받은 그대로 끄고 다른 이름으로 저장해, 고쳐서 켠다.
        let id = e.open(&path);
        e.set(&id, true);
        e.core.docs.save_as(&id, &shared).unwrap();
        e.write(&id, "공개");
        e.core.docs.save_now(&id).unwrap();
        e.set(&id, false);
        e.open_for_ai(&id);
        e.blocked(&e.open(&path));
        e.restart();
        e.blocked(&e.open(&path));
        e.open_for_ai(&e.open(&shared));

        // 사본으로 저장해 고치고 켜도, 열어 둔 원본 탭과 다시 연 원본은 꺼진 채다.
        let mut e = env();
        let path = e.file(name);
        let id = e.open(&path);
        e.set(&id, true);
        let made = e.core.docs.save_copy(&id, &e.dir.path().join(format!("사본-{name}"))).unwrap();
        let copy = e.settled(e.core.docs.open_copy(made.copy).unwrap().doc_id);
        e.write(&copy, "공개");
        e.core.docs.save_now(&copy).unwrap();
        e.set(&copy, false);
        e.open_for_ai(&copy);
        e.blocked(&id);
        e.restart();
        e.blocked(&e.open(&path));

        // 다른 형식으로 바꾼 파일도 꺼진 채다.
        let mut e = env();
        let id = e.open(&e.file(name));
        e.set(&id, true);
        if let Ok(r) = e.core.docs.convert(&id, None) {
            let made = e.core.docs.save_converted(&id, r.ticket, &e.dir.path().join(&r.name)).unwrap();
            let copy = e.settled(e.core.docs.open_copy(made.copy).unwrap().doc_id);
            e.blocked(&copy);
            e.restart();
            e.blocked(&e.open(&e.dir.path().join(&r.name)));
        } else {
            assert!(!name.contains(".hwp"), "{name}");
        }

        // 파일 관리자에서 베낀 두 벌: 가에서 끄고 고쳐 저장했다. 나에서 켜도 가는 꺼진 채다.
        let mut e = env();
        let (one, two) = (e.file(name), e.file(&format!("나-{name}")));
        let id = e.open(&one);
        e.set(&id, true);
        e.write(&id, "하나");
        e.core.docs.save_now(&id).unwrap();
        e.close(&id);
        let id = e.open(&two);
        e.set(&id, false);
        e.open_for_ai(&id);
        e.blocked(&e.open(&one));
        e.restart();
        e.blocked(&e.open(&one));
        e.open_for_ai(&e.open(&two));
    }
}

/// 고쳐 저장한 뒤 껐다 켜면 앞서 한 녹음도 다시 요약할 수 있다. 받은 그대로일 때 끄고 고친 뒤 켜도 그렇다.
#[test]
fn recordings_come_back_when_the_document_is_turned_on() {
    let e = env();
    for early in [true, false] {
        let id = e.open(&e.file(&format!("{early}.hwpx")));
        let rec = e.record(&id);
        if early {
            e.set(&id, true);
        }
        e.write(&id, &format!("고침 {early}"));
        e.core.docs.save_now(&id).unwrap();
        e.set(&id, true);
        assert_eq!(e.summarize(&rec, false), Err(ErrorCode::AiOff));
        // 꺼진 문서에서 새로 한 녹음도 막힌다.
        let late = e.record(&id);
        assert_eq!(e.summarize(&late, false), Err(ErrorCode::AiOff));
        e.set(&id, false);
        e.summarize(&rec, false).unwrap();
        e.summarize(&late, false).unwrap();
        e.close(&id);
    }
    // 베껴 둔 끈 파일을 열어 한 녹음도 막힌다: 그 파일은 다른 번호를 받는다.
    let path = e.file("다.hwpx");
    let id = e.open(&path);
    e.set(&id, true);
    e.write(&id, "하나");
    e.core.docs.save_now(&id).unwrap();
    let old = e.dir.path().join("베낌.hwpx");
    std::fs::copy(&path, &old).unwrap();
    e.write(&id, "둘");
    e.core.docs.save_now(&id).unwrap();
    let old = e.open(&old);
    e.blocked(&old);
    assert_eq!(e.summarize(&e.record(&old), false), Err(ErrorCode::AiOff));
}

/// 끄지 않은 문서는 저장하다가 끈 문서의 옛 모습과 똑같은 파일이 되어도 켜진 채다. 켠 문서를 되돌려도 그렇다. 다만 켜기는 그때의 파일만
/// 켜므로, 끈 동안 저장한 것과 같은 파일은 닫았다 다시 열면 꺼져 있다.
#[test]
fn a_document_that_is_on_stays_on_whatever_it_is_saved_as() {
    for ext in ["md", "odt", "hwpx"] {
        let e = env();
        let new = || e.settled(e.call("doc_new", json!({ "format": ext })).unwrap()["docId"].as_str().unwrap().to_owned());
        let id = new();
        e.set(&id, true);
        e.write(&id, "상담 기록");
        let path = e.dir.path().join(format!("가.{ext}"));
        e.core.docs.save_as(&id, &path).unwrap();
        let first = std::fs::read(&path).unwrap();
        e.write(&id, "이어서 ");
        e.core.docs.save_now(&id).unwrap();
        let other = new();
        e.write(&other, "상담 기록");
        e.core.docs.save_as(&other, &e.dir.path().join(format!("나.{ext}"))).unwrap();
        e.open_for_ai(&other);
        e.write(&other, "더 ");
        e.core.docs.save_now(&other).unwrap();
        e.open_for_ai(&other);
        // 켠 뒤 되돌려 꺼져 있던 때의 모습으로 저장한다.
        e.set(&id, false);
        e.call("doc_undo", json!({ "docId": id })).unwrap();
        e.core.docs.save_now(&id).unwrap();
        e.open_for_ai(&id);
        let same = std::fs::read(&path).unwrap() == first;
        assert!(same || ext != "md");
        e.close(&id);
        let id = e.open(&path);
        assert_eq!(e.off(&id), same, "{ext}");
        e.set(&id, false);
        e.close(&id);
        e.open_for_ai(&e.open(&path));
    }
}

/// 끈 기록을 적지 못하면 저장은 하되 그렇다고 알린다. 적을 수 있게 되면 그사이의 것까지 적는다.
#[test]
fn a_mark_that_cannot_be_written_is_told() {
    for name in ["가.hwpx", "가.md", "가.odt"] {
        let mut e = env();
        let (path, other) = (e.file(name), e.file("켠.md"));
        let (id, on) = (e.open(&path), e.open(&other));
        e.set(&id, true);
        e.save(&id, "하나");
        assert!(!e.lost(&id), "{name}");
        e.shut(true);
        e.save(&id, "둘");
        e.save(&on, "둘");
        assert_eq!((e.lost(&id), e.lost(&on)), (true, false), "{name}");
        e.blocked(&id);
        let kept = e.dir.path().join(format!("그때-{name}"));
        std::fs::copy(&path, &kept).unwrap();
        e.shut(false);
        e.save(&id, "셋");
        assert!(!e.lost(&id), "{name}");
        e.restart();
        e.blocked(&e.open(&path));
        e.blocked(&e.open(&kept));
        e.open_for_ai(&e.open(&other));
    }
}

/// 알림을 보고 자리를 만든 뒤 다시 끄면 그때 못 적은 번호를 적는다. 아직 적을 수 없으면 껐다고 하지 않는다.
#[test]
fn turning_off_again_writes_what_was_left() {
    for name in ["가.hwpx", "가.md", "가.odt"] {
        let mut e = env();
        let (path, other) = (e.file(name), e.file("켠.md"));
        // 받은 글이 같으면 녹음 번호도 같다.
        std::fs::write(&other, "켠 문서\n").unwrap();
        let (id, on) = (e.open(&path), e.open(&other));
        e.set(&id, true);
        e.shut(true);
        e.save(&id, "하나");
        assert!(e.lost(&id), "{name}");
        assert_eq!(e.call("ai_doc", json!({ "docId": id, "off": true })), Err(ErrorCode::WriteFailed), "{name}");
        assert!(e.lost(&id), "{name}");
        // 이미 켜져 있는 다른 문서는 상관없다.
        e.set(&on, false);
        e.shut(false);
        e.set(&id, true);
        assert!(!e.lost(&id), "{name}");
        e.restart();
        e.blocked(&e.open(&path));
        e.open_for_ai(&e.open(&other));
    }
}

/// 여는 것만으로는 적을 것이 없다: 다른 문서의 것을 못 적었거나 기록을 읽지 못해도, 이 문서의 끔을 못 적었다고 하지 않는다.
#[test]
fn opening_a_document_loses_nothing() {
    let mut e = env();
    let (path, other, plain) = (e.file("가.md"), e.file("라.hwpx"), e.file("켠.md"));
    let (id, two) = (e.open(&path), e.open(&other));
    e.set(&id, true);
    e.set(&two, true);
    e.close(&two);
    e.shut(true);
    e.save(&id, "하나");
    let two = e.open(&other);
    assert_eq!((e.lost(&id), e.lost(&two)), (true, false));
    e.blocked(&two);
    // 읽지도 못하면 모두 막는다. 고쳐 저장한 파일의 번호는 그때 못 적은 것이다.
    e.restart();
    for path in [&other, &plain] {
        let id = e.open(path);
        assert_eq!((e.off(&id), e.lost(&id)), (true, false), "{path:?}");
        e.save(&id, "둘");
        assert!(e.lost(&id), "{path:?}");
    }
}

/// 파일을 쓰기 앞에 번호부터 적는다: 쓴 바로 뒤에 꺼져도 그 파일은 꺼진 채다.
#[test]
fn the_number_is_written_before_the_file() {
    for name in ["가.md", "가.odt", "가.hwpx"] {
        let e = env();
        let path = e.file(name);
        let id = e.open(&path);
        e.set(&id, true);
        let first = std::fs::read(&path).unwrap();
        let stop = std::sync::atomic::AtomicBool::new(false);
        let seen = std::thread::scope(|s| {
            let looking = s.spawn(|| {
                let (mut last, mut seen) = (first, 0);
                while !stop.load(Ordering::SeqCst) {
                    let now = std::fs::read(&path).unwrap();
                    if now != last {
                        let book = std::fs::read(e.dir.path().join("data/ai_off.bin")).unwrap();
                        let sha = Sha256::digest(&now);
                        assert!(book.as_chunks::<17>().0.iter().any(|row| row[0] == b'F' && row[1..] == sha[..16]), "{name}: 파일이 번호보다 먼저 바뀌었다");
                        (last, seen) = (now, seen + 1);
                    }
                }
                seen
            });
            for i in 0..12 {
                e.write(&id, &format!("{i}"));
                e.core.docs.save_now(&id).unwrap();
            }
            stop.store(true, Ordering::SeqCst);
            looking.join().unwrap()
        });
        assert!(seen > 3, "{name}: {seen}번 봄");
    }
}

/// 모두 제거한 뒤에도 앱이 남아 있으면 끈 기록은 처음부터 다시 쓴다: 그때 끈 문서만 꺼져 있다.
#[test]
fn a_record_begun_again_after_removing_everything() {
    let mut e = env();
    let (path, other) = (e.file("가.md"), e.file("나.hwpx"));
    let id = e.open(&path);
    e.set(&id, true);
    e.call("wipe_run", json!({})).unwrap();
    assert!(!e.dir.path().join("data/ai_off.bin").exists());
    let id = e.open(&path);
    e.open_for_ai(&id);
    e.set(&id, true);
    e.restart();
    e.blocked(&e.open(&path));
    e.open_for_ai(&e.open(&other));
}

/// 지난 모습으로 돌아가 새로 쓴 파일도 꺼진 채다. 그때 베껴 둔 것도 그렇다.
#[test]
fn a_version_written_back_stays_off() {
    for name in ["가.hwp", "가.hwpx"] {
        let mut e = env();
        let path = e.file(name);
        let id = e.open(&path);
        for text in ["하나", "둘"] {
            e.write(&id, text);
            e.core.docs.save_now(&id).unwrap();
        }
        e.set(&id, true);
        let kept = e.dir.path().join(format!("옛판-{name}"));
        e.call("history_restore", json!({ "docId": id, "version": 1 })).unwrap();
        e.settled(id.clone());
        e.blocked(&id);
        std::fs::copy(&path, &kept).unwrap();
        e.call("history_restore", json!({ "docId": id, "version": 2 })).unwrap();
        e.settled(id.clone());
        e.blocked(&id);
        e.restart();
        e.blocked(&e.open(&kept));
        e.blocked(&e.open(&path));
    }
}

/// 번호를 함께 쓰는 다른 벌이 열려 있으면, 다시 불러와도 그 벌의 녹음을 옮기지 않는다: 끈 벌의 녹음이 켠 벌에서 나가지 않는다.
#[test]
fn a_reload_does_not_take_the_recordings_of_a_twin() {
    let e = env();
    let (one, two) = (e.file("1반.hwpx"), e.file("2반.hwpx"));
    let (first, second) = (e.open(&one), e.open(&two));
    let rec = e.record(&first);
    e.set(&first, true);
    let far = env();
    let theirs = far.file("바깥.hwpx");
    let other = far.open(&theirs);
    far.write(&other, "바깥에서");
    far.core.docs.save_now(&other).unwrap();
    std::fs::copy(&theirs, &two).unwrap();
    e.call("doc_reload", json!({ "docId": second })).unwrap();
    let second = e.settled(second);
    e.set(&second, false);
    e.open_for_ai(&second);
    e.blocked(&first);
    assert_eq!(e.summarize(&rec, false), Err(ErrorCode::AiOff));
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

/// 기록을 읽지 못하면 모든 문서를 막고 까닭을 말한다. 켜면 그 문서만 풀리고, 고쳐 저장해도 풀린 채다. 기록을 비우면 모두 풀린다.
#[test]
fn a_broken_record_blocks_every_document_until_turned_on_or_cleared() {
    let mut e = env();
    let (path, free, kept) = (e.file("가.hwp"), e.file("나.hwpx"), e.file("다.hwpx"));
    let id = e.open(&kept);
    e.set(&id, true);
    std::fs::write(e.dir.path().join("data").join("ai_off.bin"), "깨진 기록").unwrap();
    for _ in 0..2 {
        e.restart();
        let (id, other) = (e.open(&path), e.new_doc());
        e.write(&other, "글");
        for id in [&id, &other] {
            assert_eq!(e.call("ai_doc", json!({ "docId": id })), Ok(json!({ "off": true, "why": "AI_OFF_UNREAD" })));
            assert_eq!(e.prepare(id, false), Err(ErrorCode::AiOffUnread));
            assert_eq!(e.prepare(id, true), Err(ErrorCode::AiOffUnread));
        }
        assert_eq!(e.summarize(&e.record(&id), false), Err(ErrorCode::AiOffUnread));
    }
    let id = e.open(&path);
    e.set(&id, false);
    e.open_for_ai(&id);
    e.summarize(&e.record(&id), false).unwrap();
    e.write(&id, "고침");
    e.core.docs.save_now(&id).unwrap();
    e.open_for_ai(&id);
    e.restart();
    e.open_for_ai(&e.open(&path));
    e.open(&kept);
    let id = e.open(&free);
    assert_eq!(e.prepare(&id, false), Err(ErrorCode::AiOffUnread));
    e.set(&id, false);
    e.set(&id, true);
    assert_eq!(e.prepare(&id, false), Err(ErrorCode::AiOff));
    e.call("ai_off_clear", Value::Null).unwrap();
    for _ in 0..2 {
        for file in [&path, &free, &kept] {
            e.open_for_ai(&e.open(file));
        }
        e.restart();
    }
    // 비운 뒤에 끈 것은 다시 적힌다.
    let id = e.open(&free);
    e.set(&id, true);
    e.restart();
    e.blocked(&e.open(&free));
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
