//! 첫 바퀴 D3: 말로 고치기 명령(`ai_suggest`·`ai_cancel`)과 관리자의 AI 스레드. 보낼 것을 짜는 길은 `ai_prepare`가 본다.
//! 제공자는 `CoreConfig::ai`에 꽂은 가짜만 쓴다(소켓 없음). 키는 넣지 않거나 가짜 값만 쓴다.
//! `cargo test -p bitgeul-core --all-features --test ai_cmds`

use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use bitgeul_core::ai::fake::FakeProvider;
use bitgeul_core::ai::{AiProvider, KeyCheck, Ready, SuggestResp, SummaryReq, SummaryResp};
use bitgeul_core::commands::{dispatch, Core};
use bitgeul_core::config::CoreConfig;
use bitgeul_core::protocol::{CellStep, CmdError, ErrorCode, TextPos};
use bitgeul_core::secret::MemoryStore;
use bitgeul_core::testkit::{edit_fixture, EditFixture};
use serde_json::{json, Value};

const SETTLE: Duration = Duration::from_secs(20);

struct Env {
    _tmp: tempfile::TempDir,
    core: Arc<Core>,
    id: String,
}

/// 표 문서(`EditFixture::Table`)를 연 코어. 문단 0 "표 앞 문단", 문단 1 표, 문단 2 "표 뒤 문단".
fn env(ai: Option<Arc<dyn AiProvider>>) -> Env {
    let tmp = tempfile::tempdir().unwrap();
    let mut cfg = CoreConfig::new(tmp.path().to_path_buf());
    cfg.secret = Arc::new(MemoryStore::new());
    cfg.ai = ai;
    let core = Core::with_config(cfg);
    let s = core.docs.open_bytes("ai.hwp", edit_fixture(EditFixture::Table));
    core.docs.wait_settled(&s.doc_id, SETTLE).unwrap();
    Env { _tmp: tmp, core: Arc::new(core), id: s.doc_id }
}

fn body(para: u32, offset: u32) -> TextPos {
    TextPos { section: 0, para, offset, cell: Vec::new() }
}

fn prepare(core: &Core, id: &str, from: &TextPos, to: &TextPos) -> Result<Value, CmdError> {
    dispatch(core, "ai_prepare", json!({ "docId": id, "from": from, "to": to, "prompt": "더 공손하게" }))
}

fn send(core: &Core, id: &str, prep: &Value) -> Result<Value, CmdError> {
    dispatch(core, "ai_suggest", json!({ "docId": id, "prepId": prep["prepId"] }))
}

/// 화면이 하는 것처럼 짜서 보낸다.
fn suggest(core: &Core, id: &str, from: &TextPos, to: &TextPos) -> Result<Value, CmdError> {
    send(core, id, &prepare(core, id, from, to)?)
}

fn revision(core: &Core, id: &str) -> u64 {
    let v = dispatch(core, "doc_status", json!({ "docId": id })).unwrap();
    v["status"]["revision"].as_u64().unwrap()
}

/// 부를 때마다 들어왔다고 알리고, 풀어 줄 때까지 붙잡은 뒤 안쪽 제공자에게 넘긴다.
struct Gate {
    inner: FakeProvider,
    entered: Mutex<Sender<()>>,
    release: Mutex<Receiver<()>>,
}

impl AiProvider for Gate {
    fn send(&self, ready: &Ready) -> Result<SuggestResp, ErrorCode> {
        let _ = self.entered.lock().unwrap().send(());
        let _ = self.release.lock().unwrap().recv_timeout(SETTLE);
        self.inner.send(ready)
    }

    fn summarize(&self, req: &SummaryReq) -> Result<SummaryResp, ErrorCode> {
        self.inner.summarize(req)
    }

    fn check_key(&self) -> Result<KeyCheck, ErrorCode> {
        self.inner.check_key()
    }
}

fn gate() -> (Arc<Gate>, Receiver<()>, Sender<()>) {
    let (entered_tx, entered_rx) = channel();
    let (release_tx, release_rx) = channel();
    let g = Arc::new(Gate {
        inner: FakeProvider::append_to_selection(" (고침)"),
        entered: Mutex::new(entered_tx),
        release: Mutex::new(release_rx),
    });
    (g, entered_rx, release_tx)
}

#[test]
fn ai_suggest_with_fake_returns_ranges() {
    let e = env(Some(Arc::new(FakeProvider::append_to_selection(" (고침)"))));
    // 거꾸로 고른 범위도 문서 차례로 맞춘다: "앞 문단"(문단 0, 2..6).
    let v = suggest(&e.core, &e.id, &body(0, 6), &body(0, 2)).unwrap();
    let ch = &v["changes"][0];
    assert_eq!(ch["find"], "앞 문단");
    assert_eq!(ch["replace"], "앞 문단 (고침)");
    assert_eq!(ch["start"], json!(body(0, 2)));
    assert_eq!(ch["end"], json!(body(0, 6)));
    assert_eq!(v["changes"].as_array().unwrap().len(), 1);
    assert!(v["id"].as_str().unwrap().starts_with("ai-"));

    // 받은 범위를 그대로 `ReplaceRange`(expect = find)로 보내면 한 번에 바뀌고, 되돌리기 한 번에 돌아온다.
    let before = dispatch(&e.core, "doc_text", json!({ "docId": e.id, "from": body(0, 0), "to": body(0, 5) })).unwrap();
    let cmds = json!([{ "kind": "ReplaceRange", "start": ch["start"], "end": ch["end"], "text": ch["replace"], "expect": ch["find"] }]);
    dispatch(&e.core, "doc_edit", json!({ "docId": e.id, "cmds": cmds })).unwrap();
    let after = dispatch(&e.core, "doc_text", json!({ "docId": e.id, "from": body(0, 0), "to": body(0, 11) })).unwrap();
    assert_eq!(after, "표 앞 문단 (고침)");
    dispatch(&e.core, "doc_undo", json!({ "docId": e.id })).unwrap();
    let back = dispatch(&e.core, "doc_text", json!({ "docId": e.id, "from": body(0, 0), "to": body(0, 5) })).unwrap();
    assert_eq!(back, before);

    // 칸 안 선택: 칸 1 "칸2"의 앞 글자 하나. 번호표가 칸 길을 갖고 범위도 그 칸 문단이다.
    let cell = |offset| TextPos { section: 0, para: 1, offset, cell: vec![CellStep { control: 0, cell: 1, para: 0 }] };
    let v = suggest(&e.core, &e.id, &cell(0), &cell(1)).unwrap();
    assert_eq!(v["changes"][0]["find"], "칸");
    assert_eq!(v["changes"][0]["start"], json!(cell(0)));
    assert_eq!(v["changes"][0]["end"], json!(cell(1)));

    // 빈 요청 말은 보내지 않는다.
    let ask = |prompt: &str| {
        let r = dispatch(&e.core, "ai_prepare", json!({ "docId": e.id, "from": body(0, 0), "to": body(0, 1), "prompt": prompt }));
        r.map(drop).map_err(|e| e.code)
    };
    assert_eq!(ask("  "), Err(ErrorCode::BadArgs));
    // 요청 말이 너무 길어도 보내지 않는다.
    assert_eq!(ask(&"가".repeat(2000)), Ok(()));
    assert_eq!(ask(&"가".repeat(2001)), Err(ErrorCode::AiTooLong));
}

#[test]
fn ai_suggest_no_key_is_ai_no_key() {
    // 제공자 자리가 비었고(앱과 같음) 키가 없다: 실제 제공자는 소켓을 만들기 전에 거절한다.
    let e = env(None);
    let err = suggest(&e.core, &e.id, &body(0, 0), &body(0, 2)).unwrap_err();
    assert_eq!(err.code, ErrorCode::AiNoKey);
    // 문서는 그대로다.
    assert_eq!(revision(&e.core, &e.id), 0);
}

#[test]
fn ai_suggest_stale_when_doc_edited_meanwhile() {
    let (g, entered, release) = gate();
    let e = env(Some(g));
    let (core, id) = (e.core.clone(), e.id.clone());
    let t = std::thread::spawn(move || suggest(&core, &id, &body(2, 0), &body(2, 2)));
    entered.recv_timeout(SETTLE).expect("제공자에 닿음");
    // 기다리는 동안 다른 문단을 고친다.
    let cmds = json!([{ "kind": "InsertText", "at": body(0, 0), "text": "가" }]);
    dispatch(&e.core, "doc_edit", json!({ "docId": e.id, "cmds": cmds })).unwrap();
    release.send(()).unwrap();
    let err = t.join().unwrap().unwrap_err();
    assert_eq!(err.code, ErrorCode::AiStale);
    assert_eq!(err.message, "문서가 바뀌어 제안을 버렸습니다.");
}

#[test]
fn doc_edit_not_blocked_while_ai_pending() {
    let (g, entered, release) = gate();
    let e = env(Some(g));
    let (core, id) = (e.core.clone(), e.id.clone());
    let t = std::thread::spawn(move || suggest(&core, &id, &body(0, 0), &body(0, 1)));
    entered.recv_timeout(SETTLE).expect("제공자에 닿음");
    // AI가 붙잡혀 있는 동안 고치기·글 읽기·그리기가 끝난다(작업 스레드가 막히지 않았다).
    let cmds = json!([{ "kind": "InsertText", "at": body(2, 0), "text": "새 " }]);
    dispatch(&e.core, "doc_edit", json!({ "docId": e.id, "cmds": cmds })).unwrap();
    let txt = dispatch(&e.core, "doc_text", json!({ "docId": e.id, "from": body(2, 0), "to": body(2, 2) })).unwrap();
    assert_eq!(txt, "새 ");
    dispatch(&e.core, "page_svg", json!({ "docId": e.id, "page": 0 })).unwrap();
    // 그만두면 답이 와도 버린다.
    dispatch(&e.core, "ai_cancel", json!({})).unwrap();
    release.send(()).unwrap();
    assert_eq!(t.join().unwrap().unwrap_err().code, ErrorCode::AiCancelled);
    // 그만둔 뒤 새 요청은 다시 된다(AI 스레드가 살아 있다).
    let (core, id) = (e.core.clone(), e.id.clone());
    let t = std::thread::spawn(move || suggest(&core, &id, &body(0, 0), &body(0, 1)));
    entered.recv_timeout(SETTLE).expect("두 번째 요청");
    release.send(()).unwrap();
    let v = t.join().unwrap().unwrap();
    assert_eq!(v["changes"][0]["find"], "표");
}

/// 그만둔 요청은 끊지 못해 답이 올 때까지 남는다. 고쳐 적은 새 요청은 그것을 기다리지 않는다.
#[test]
fn new_request_does_not_wait_for_a_cancelled_one() {
    let (g, entered, release) = gate();
    let e = env(Some(g));
    let ask = || {
        let (core, id) = (e.core.clone(), e.id.clone());
        std::thread::spawn(move || suggest(&core, &id, &body(0, 0), &body(0, 1)))
    };
    let cancel = || dispatch(&e.core, "ai_cancel", json!({})).unwrap();
    let mut waiting = Vec::new();
    // 그만두기를 되풀이해도 한꺼번에 나가 있는 요청은 넷까지다.
    for k in 1..=4 {
        waiting.push(ask());
        entered.recv_timeout(SETTLE).unwrap_or_else(|_| panic!("{k}번째 요청이 앞 요청을 기다린다"));
        cancel();
    }
    let last = ask();
    assert!(entered.recv_timeout(Duration::from_millis(300)).is_err(), "다섯째는 앞의 것이 끝나야 나간다");
    for _ in 0..5 {
        release.send(()).unwrap();
    }
    entered.recv_timeout(SETTLE).expect("다섯째 요청");
    for t in waiting {
        assert_eq!(t.join().unwrap().unwrap_err().code, ErrorCode::AiCancelled);
    }
    assert_eq!(last.join().unwrap().unwrap()["changes"][0]["find"], "표");
    // 다 끝난 뒤에는 다시 곧바로 나간다.
    let t = ask();
    entered.recv_timeout(SETTLE).unwrap();
    cancel();
    let again = ask();
    entered.recv_timeout(SETTLE).expect("앞의 넷이 끝난 뒤의 새 요청");
    for _ in 0..2 {
        release.send(()).unwrap();
    }
    assert!(t.join().unwrap().is_err() && again.join().unwrap().is_ok());
}

/// 너무 많이 고른 것은 앞 요청의 답을 기다리지 않고 바로 알린다.
#[test]
fn too_much_text_is_told_at_once() {
    let (g, entered, release) = gate();
    let e = env(Some(g));
    let long = e.core.docs.open_bytes("긴 글.md", "글\n\n".repeat(210).into_bytes());
    e.core.docs.wait_settled(&long.doc_id, SETTLE).unwrap();
    let (core, id) = (e.core.clone(), e.id.clone());
    let t = std::thread::spawn(move || suggest(&core, &id, &body(0, 0), &body(0, 1)));
    entered.recv_timeout(SETTLE).unwrap();
    let (core, id) = (e.core.clone(), long.doc_id);
    let (tx, rx) = channel();
    std::thread::spawn(move || tx.send(suggest(&core, &id, &body(0, 0), &body(209, 1)).map(drop).map_err(|e| e.code)));
    let got = rx.recv_timeout(Duration::from_secs(5));
    release.send(()).unwrap();
    t.join().unwrap().unwrap();
    assert_eq!(got, Ok(Err(ErrorCode::AiTooLong)));
}

/// 문서가 바뀌었는지 묻는 일이 작업 줄에서 기다리는 동안 그만두면 제공자까지 가지 않는다(번호표를 그 앞에서 뗀다).
#[test]
fn cancel_before_sending_is_honoured() {
    let ai = Arc::new(FakeProvider::append_to_selection(" (고침)"));
    let e = env(Some(ai.clone()));
    let prep = prepare(&e.core, &e.id, &body(0, 0), &body(0, 1)).unwrap();
    let latch = e.core.docs.block_worker_for_test(&e.id).unwrap();
    let queued = e.core.docs.queued_jobs_for_test(&e.id);
    let (core, id) = (e.core.clone(), e.id.clone());
    let t = std::thread::spawn(move || send(&core, &id, &prep));
    // 물음이 작업 줄에 섰다(그 앞에서 번호표를 뗐다).
    let end = std::time::Instant::now() + SETTLE;
    while e.core.docs.queued_jobs_for_test(&e.id) <= queued {
        assert!(std::time::Instant::now() < end, "물음이 줄에 서지 않음");
        std::thread::sleep(Duration::from_millis(5));
    }
    dispatch(&e.core, "ai_cancel", json!({})).unwrap();
    latch.release();
    assert_eq!(t.join().unwrap().unwrap_err().code, ErrorCode::AiCancelled);
    assert_eq!(ai.calls(), 0, "그만둔 요청은 보내지 않는다");
    // 다음 요청은 된다.
    suggest(&e.core, &e.id, &body(0, 0), &body(0, 1)).unwrap();
    assert_eq!(ai.calls(), 1);
}
