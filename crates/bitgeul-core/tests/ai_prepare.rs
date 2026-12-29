//! 보낼 것 짜기(`ai_prepare`)와 짜 둔 것 보내기(`ai_suggest`): 화면에 준 글과 나간 글이 글자까지 같은지, 무엇이 나가지 않는지.
//! 제공자는 가짜뿐이다(소켓 없음). 추리는 규칙은 `ai/pick/tests.rs`가 본다.
//! `cargo test -p bitgeul-core --all-features --test ai_prepare`
#![cfg(feature = "testkit")]

use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::channel;
use std::sync::Arc;
use std::time::Duration;

use bitgeul_core::ai::fake::{FakeAnswer, FakeProvider};
use bitgeul_core::ai::AiProvider;
use bitgeul_core::commands::{dispatch, Core};
use bitgeul_core::config::CoreConfig;
use bitgeul_core::protocol::{CellStep, ErrorCode, TextPos};
use bitgeul_core::secret::{MemoryStore, Secret, SecretKey, SecretStore};
use bitgeul_core::testkit::{edit_fixture, edit_fixture_hwpx, faint_fixture, inner_hwp_fixture, inner_hwpx_fixture, locked_hwp_fixture, locked_hwpx_fixture, make_odt_with_content, many_fixture, odt_content_xml, zone_fixture, EditFixture};
use serde_json::{json, Value};

const SETTLE: Duration = Duration::from_secs(30);

struct Env {
    dir: tempfile::TempDir,
    core: Arc<Core>,
    ai: Arc<FakeProvider>,
}

fn env() -> Env {
    with(Arc::new(FakeProvider::append_to_selection(" (고침)")))
}

fn with(ai: Arc<FakeProvider>) -> Env {
    let dir = tempfile::tempdir().unwrap();
    let mut cfg = CoreConfig::new(dir.path().join("data"));
    cfg.secret = Arc::new(MemoryStore::new());
    cfg.ai = Some(ai.clone());
    cfg.temp_roots = Vec::new();
    Env { core: Arc::new(Core::with_config(cfg)), ai, dir }
}

impl Env {
    fn open(&self, name: &str, bytes: &[u8]) -> String {
        let s = self.core.docs.open_bytes(name, bytes.to_vec());
        self.core.docs.wait_settled(&s.doc_id, SETTLE).unwrap();
        s.doc_id
    }

    fn md(&self, text: &str) -> String {
        self.open("글.md", text.as_bytes())
    }

    fn call(&self, name: &str, args: Value) -> Result<Value, ErrorCode> {
        dispatch(&self.core, name, args).map_err(|e| e.code)
    }

    /// 고르지 않고 묻는다. 커서는 첫 문단.
    fn ask(&self, id: &str, request: &str) -> Value {
        self.call("ai_prepare", json!({ "docId": id, "from": body(0, 0), "prompt": request })).unwrap()
    }

    fn send(&self, id: &str, prep: &Value) -> Result<Value, ErrorCode> {
        self.call("ai_suggest", json!({ "docId": id, "prepId": prep["prepId"] }))
    }

    fn text(&self, id: &str, at: &TextPos) -> String {
        let (tx, rx) = channel();
        let at = at.clone();
        self.core
            .docs
            .engine_for_test(id, move |e| {
                let own = e.ai_paras(&at, &at).unwrap().0.into_iter().find(|p| p.at.pos(0) == TextPos { offset: 0, ..at.clone() });
                tx.send(own.unwrap().text).unwrap();
            })
            .unwrap();
        rx.recv().unwrap()
    }
}

fn body(para: u32, offset: u32) -> TextPos {
    TextPos { section: 0, para, offset, cell: Vec::new() }
}

fn cell(k: u32) -> TextPos {
    TextPos { section: 0, para: 1, offset: 0, cell: vec![CellStep { control: 0, cell: k, para: 0 }] }
}

fn texts(prep: &Value) -> Vec<(String, String)> {
    let one = |p: &Value| (p["role"].as_str().unwrap().to_owned(), p["text"].as_str().unwrap().to_owned());
    prep["parts"].as_array().unwrap().iter().map(one).collect()
}

/// 화면이 받은 것만으로 다시 짠 사용자 메시지. 나간 글과 같아야 한다.
fn shown(prep: &Value) -> String {
    let esc = |v: &Value| v.as_str().unwrap().replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;");
    let mut out = String::from("<document>\n");
    for p in prep["parts"].as_array().unwrap() {
        let at = &p["at"];
        let mut id = format!("p{}.{}", at["section"], at["para"]);
        for c in at["cell"].as_array().unwrap() {
            id += &format!(".c{}-{}-{}", c["control"], c["cell"], c["para"]);
        }
        let role = if p["role"] == "target" { "target" } else { "context" };
        out += &format!("<p id=\"{id}\" role=\"{role}\">{}</p>\n", esc(&p["text"]));
    }
    out += "</document>\n";
    if prep["selection"] != "" {
        out += &format!("<selection>{}</selection>\n", esc(&prep["selection"]));
    }
    out + &format!("<request>{}</request>", esc(&prep["request"]))
}

const LETTER: &str = "가정통신문\n\n학부모님께\n\n제출 기한은 12월 20일입니다.\n\n문의는 010-1234-5678이나 a@b.kr로 <평일>에 해 주세요.\n\n감사합니다.\n";

/// 화면에 준 글과 나간 글이 글자까지 같다: 고른 글, 추린 글, 표 칸, 가린 개인정보, 꺾쇠.
#[test]
fn what_is_shown_is_what_is_sent() {
    let e = env();
    let id = e.md(LETTER);
    let table = e.open("표.hwpx", &edit_fixture_hwpx(EditFixture::Table));
    let cases = [
        (&id, json!({ "from": body(3, 4), "to": body(3, 17), "prompt": "010-9999-8888로 & <고쳐>" })),
        (&id, json!({ "from": body(2, 5), "to": body(1, 0), "prompt": "더 공손하게" })),
        (&id, json!({ "from": body(0, 0), "prompt": "문의를 010-1234-5678에서 010-2222-3333으로 바꿔 줘" })),
        (&id, json!({ "from": body(0, 0), "prompt": "문서 전체를 높임말로 바꿔 줘" })),
        (&id, json!({ "from": body(4, 0), "prompt": "더 공손하게 고쳐 줘" })),
        (&table, json!({ "from": body(0, 0), "prompt": "칸1을 바꿔 줘" })),
        (&table, json!({ "from": cell(1), "to": TextPos { offset: 2, ..cell(1) }, "prompt": "바꿔 줘" })),
    ];
    for (id, mut args) in cases {
        args["docId"] = json!(id);
        let prep = e.call("ai_prepare", args.clone()).unwrap();
        assert_eq!(prep["state"], "ready", "{args}");
        let calls = e.ai.calls();
        e.send(id, &prep).unwrap();
        assert_eq!(e.ai.calls(), calls + 1);
        assert_eq!(e.ai.last_user().unwrap(), shown(&prep), "{args}");
        let chars: usize = texts(&prep).iter().map(|(_, t)| t.chars().count()).sum();
        assert_eq!(prep["chars"], chars, "{args}");
    }
}

/// 개인정보는 가려서 보이고 그대로 가려서 보낸다. 가린 곳을 센다.
#[test]
fn private_values_are_masked_before_they_are_shown() {
    let e = env();
    let id = e.md(LETTER);
    let prep = e.ask(&id, "문의를 010-1234-5678에서 010-2222-3333으로 바꿔 줘");
    assert_eq!(texts(&prep), [("target".into(), "문의는 〔전화1〕이나 〔메일1〕로 <평일>에 해 주세요.".into())]);
    assert_eq!(prep["request"], "문의를 〔전화1〕에서 〔전화2〕으로 바꿔 줘");
    assert_eq!(prep["masked"], 4);
    e.send(&id, &prep).unwrap();
    let sent = e.ai.last_user().unwrap();
    assert!(!sent.contains("1234") && !sent.contains("2222") && !sent.contains("a@b"), "{sent}");
}

/// 가린 값의 일부만 골라도 원래 숫자가 나가지 않는다: 고른 글에도 문단에서 가린 자리표를 통째로 싣는다. 고른 것이 가린 값의 일부뿐이면 보내지
/// 않고 까닭을 준다.
#[test]
fn a_part_of_a_masked_value_never_goes_out() {
    let e = env();
    let id = e.md("주민번호는 900101-1234568입니다.\n\n전화는 010-1234-5678이고 급하면 01098765432입니다.\n");
    let sel = |para: u32, from: u32, to: u32| {
        let args = json!({ "docId": id, "from": body(para, from), "to": body(para, to), "prompt": "고쳐 줘" });
        e.call("ai_prepare", args).unwrap()
    };
    let only = json!({ "state": "miss", "why": "masked" });
    // 뒷자리만, 가운데부터 끝까지, 붙여 쓴 번호의 둘째 글자부터.
    for (para, from, to) in [(0, 13, 20), (1, 8, 17), (1, 24, 34), (1, 25, 35), (1, 23, 33)] {
        assert_eq!(sel(para, from, to), only, "{para} {from}..{to}");
    }
    // 가린 값을 걸치거나 품은 것은 자리표를 통째로 싣는다.
    for (para, from, to, want) in [
        (0, 13, 23, "〔주민1〕입니다"),
        (0, 0, 9, "주민번호는 〔주민1〕"),
        (0, 6, 20, "〔주민1〕"),
        (1, 8, 26, "〔전화1〕이고 급하면 〔전화2〕"),
        (1, 0, 4, "전화는 "),
    ] {
        let prep = sel(para, from, to);
        assert_eq!(prep["selection"], want, "{para} {from}..{to}");
        e.send(&id, &prep).unwrap();
        let sent = e.ai.last_user().unwrap();
        for raw in ["9001", "1234", "5678", "0109", "8765", "5432"] {
            assert!(!sent.contains(raw), "{raw}: {sent}");
        }
    }
    // 여러 문단에 걸쳐도 그렇다.
    let args = json!({ "docId": id, "from": body(0, 13), "to": body(1, 9), "prompt": "고쳐 줘" });
    let prep = e.call("ai_prepare", args).unwrap();
    assert_eq!(prep["selection"], "〔주민1〕입니다.\n전화는 〔전화1〕");
}

/// 바탕과 거의 같은 색이거나 읽을 수 없이 작은 글(상대 크기로 줄인 것도)이 든 문단은 표시를 단다. 고른 글도, 함께 나가는 앞뒤 문단과 이름표도 그렇다.
#[test]
fn text_that_cannot_be_read_on_paper_is_flagged() {
    for hwpx in [false, true] {
        let e = env();
        let id = e.open(if hwpx { "글.hwpx" } else { "글.hwp" }, &faint_fixture(hwpx));
        let faint = |prep: &Value| -> Vec<(String, bool)> {
            let one = |p: &Value| (p["text"].as_str().unwrap().trim_end().to_owned(), p["faint"].as_bool().unwrap());
            prep["parts"].as_array().unwrap().iter().map(one).collect()
        };
        let all = e.ask(&id, "문서 전체를 다듬어 줘");
        let want = [
            ("모임 안내", false),
            ("일시: 12월 3일 오후 3시", false),
            ("장소: 도서관 흰 메모", true),
            ("준비물: 연필 작은 메모", true),
            ("회비: 없음", false),
            ("제목 띠", false),
            ("노란 띠 메모", true),
            ("자리: 2층 작은 쪽지", true),
            ("순서: 노래와 놀이", false),
            ("담당", false),
            ("홍길동", true),
            ("기간", false),
            ("이틀", false),
        ];
        let want: Vec<(String, bool)> = want.iter().map(|(t, f)| ((*t).to_owned(), *f)).collect();
        assert_eq!(faint(&all), want, "{hwpx}");
        assert_eq!(faint(&e.ask(&id, "장소를 강당으로 바꿔 줘")), [want[2].clone()], "{hwpx}");
        let sel = json!({ "docId": id, "from": body(1, 0), "to": body(1, 2), "prompt": "고쳐 줘" });
        assert_eq!(faint(&e.call("ai_prepare", sel).unwrap()), want[..3], "{hwpx}: 앞뒤 문단도 본다");
    }
}

/// `bare`면 앱이 덧붙인 문단은 하나도 싣지 않는다: 앞뒤 문단과, 고른 범위의 끝이 닿았을 뿐 고른 글자가 없는 문단. 고른 글과 요청은 그대로다.
#[test]
fn a_bare_selection_takes_only_the_picked_paragraphs() {
    let e = env();
    let id = e.md(LETTER);
    let ask = |from: TextPos, to: TextPos, bare: bool| {
        let args = json!({ "docId": id, "from": from, "to": to, "prompt": "더 공손하게", "bare": bare });
        e.call("ai_prepare", args).unwrap()
    };
    let (title, dear, due, call) = ("가정통신문", "학부모님께", "제출 기한은 12월 20일입니다.", "문의는 〔전화1〕이나 〔메일1〕로 <평일>에 해 주세요.");
    let rows = |list: &[(&str, &str)]| -> Vec<(String, String)> { list.iter().map(|(r, t)| ((*r).into(), (*t).into())).collect() };
    for (from, to, want, selection) in [
        (body(2, 0), body(2, 2), rows(&[("around", dear), ("target", due), ("around", call)]), "제출"),
        // Shift+↓: 끝이 다음 문단의 첫머리에 닿는다. 그 문단은 고른 것이 아니다.
        (body(1, 0), body(2, 0), rows(&[("around", title), ("target", dear), ("around", due)]), dear),
        // 앞 문단의 끝에서 골랐다. 거꾸로 골라도 같다.
        (body(2, 2), body(0, 5), rows(&[("around", title), ("target", dear), ("target", due), ("around", call)]), "학부모님께\n제출"),
    ] {
        let full = ask(from.clone(), to.clone(), false);
        assert_eq!((texts(&full), full["selection"].as_str()), (want.clone(), Some(selection)));
        let bare = ask(from, to, true);
        let targets: Vec<_> = want.into_iter().filter(|(role, _)| role == "target").collect();
        assert_eq!((texts(&bare), bare["selection"].as_str(), bare["kind"].as_str()), (targets, Some(selection), Some("selection")));
        assert_eq!(bare["request"], full["request"]);
        e.send(&id, &bare).unwrap();
        assert_eq!(e.ai.last_user().unwrap(), shown(&bare));
    }
    // 글자를 하나도 고르지 않았으면(문단 사이만 골랐다) 어디를 고칠지 모른다. 이웃 문단을 고칠 곳으로 보내지 않는다.
    for bare in [false, true] {
        assert_eq!(ask(body(1, 5), body(2, 0), bare), json!({ "state": "miss", "why": "noTarget" }));
    }
}

/// 고른 글에 섞인 잠긴 문단은 싣지 않고 몇인지 말한다. 고르지 않은 앞뒤 문단은 잠겼어도 앞뒤 글이다.
#[test]
fn a_selection_leaves_out_locked_paragraphs_and_says_so() {
    for (name, bytes) in [("글.hwp", locked_hwp_fixture()), ("글.hwpx", locked_hwpx_fixture())] {
        let e = env();
        let id = e.open(name, &bytes);
        let ask = |to: TextPos, bare: bool| {
            let prep = e.call("ai_prepare", json!({ "docId": id, "from": body(0, 0), "to": to, "prompt": "고쳐 줘", "bare": bare })).unwrap();
            let said = texts(&prep).into_iter().map(|(role, t)| format!("{role} {t}")).collect::<Vec<_>>();
            (said, prep["locked"].as_u64().unwrap())
        };
        let [one, two, three, four] = [1, 2, 3, 4].map(|n| move |role: &str| format!("{role} 빛글 시험 1-{n}"));
        assert_eq!(ask(body(2, 9), false), (vec![one("target"), three("target"), four("around")], 1), "{name}");
        assert_eq!(ask(body(2, 9), true), (vec![one("target"), three("target")], 1), "{name}");
        assert_eq!(ask(body(0, 9), false), (vec![one("target"), two("around")], 0), "{name}");
    }
}

/// 고르지 않은 요청은 가리킨 문단만 나간다. 앞뒤 문단은 딸려 가지 않고, 표의 이름표는 고칠 수 없는 글로만 간다.
#[test]
fn only_the_pointed_paragraphs_go_out() {
    let e = env();
    let id = e.md(LETTER);
    let prep = e.ask(&id, "제출 기한을 12월 23일로 바꿔 줘");
    assert_eq!((prep["kind"].as_str(), prep["confirm"].as_bool()), (Some("word"), Some(false)));
    assert_eq!(texts(&prep), [("target".into(), "제출 기한은 12월 20일입니다.".into())]);
    assert_eq!(prep["parts"][0]["at"], json!({ "section": 0, "para": 2, "cell": [] }));
    assert_eq!(prep["parts"][0]["chars"], 18);
    let v = e.send(&id, &prep).unwrap();
    // 문단 전체가 고칠 글이다.
    assert_eq!(v["changes"][0]["find"], "제출 기한은 12월 20일입니다.");
    let sent = e.ai.last_user().unwrap();
    for other in ["가정통신문", "학부모님께", "문의는", "감사합니다", "<selection>"] {
        assert!(!sent.contains(other), "{other}: {sent}");
    }
    // 이름표와 값: 칸 0 "칸1"의 오른쪽 칸 1과 아래 칸 2(첫 줄은 옆이 값인지 아래가 값인지 모른다).
    let id = e.open("표.hwp", &edit_fixture(EditFixture::Table));
    let prep = e.ask(&id, "칸1을 '학교'로 바꿔 줘");
    assert_eq!(texts(&prep).into_iter().map(|t| t.0).collect::<Vec<_>>(), ["label", "target", "target"]);
    let labels: Vec<&Value> = prep["parts"].as_array().unwrap().iter().map(|p| &p["labels"]).collect();
    assert_eq!(labels, [&json!([]), &json!([0]), &json!([0])]);
    let v = e.send(&id, &prep).unwrap();
    assert!(v["changes"].as_array().unwrap().iter().all(|c| c["start"] != json!(cell(0))), "이름표는 고치지 않는다");
}

/// 글을 주고받지 않는다: 번호 없이는 보낼 수 없고, 없는 번호나 남의 번호로는 아무것도 나가지 않는다.
#[test]
fn nothing_goes_out_without_a_prepared_number() {
    let e = env();
    let (id, other) = (e.md(LETTER), e.md("다른 문서입니다.\n"));
    let sel = json!({ "docId": id, "from": body(0, 0), "to": body(0, 2), "prompt": "고쳐 줘" });
    assert_eq!(e.call("ai_suggest", sel.clone()), Err(ErrorCode::BadArgs));
    assert_eq!(e.send(&id, &json!({ "prepId": "prep-999" })), Err(ErrorCode::AiStale));
    let prep = e.call("ai_prepare", sel).unwrap();
    assert_eq!(e.send(&other, &prep), Err(ErrorCode::AiStale));
    assert_eq!(e.ai.calls(), 0);
    // 한 번 보낸 것은 다시 보내지 않는다.
    e.send(&id, &prep).unwrap();
    assert_eq!(e.send(&id, &prep), Err(ErrorCode::AiStale));
    assert_eq!(e.ai.calls(), 1);
    // 오래된 것은 버린다(넷까지 든다).
    let old: Vec<Value> = (0..5).map(|_| e.ask(&id, "학부모님께를 고쳐 줘")).collect();
    assert_eq!(e.send(&id, &old[0]), Err(ErrorCode::AiStale));
    e.send(&id, &old[1]).unwrap();
    // 닫은 문서의 것도 버린다.
    e.call("doc_close", json!({ "docId": id })).unwrap();
    assert_eq!(e.send(&id, &old[4]), Err(ErrorCode::UnknownDoc));
    assert_eq!(e.ai.calls(), 2);
}

/// 보인 뒤 문서가 바뀌었으면 옛 글을 보내지 않는다. 조합 중인 글자가 들어 있어도 그렇다.
#[test]
fn a_changed_document_is_not_sent() {
    let e = env();
    let id = e.md(LETTER);
    let prep = e.ask(&id, "제출 기한을 12월 23일로 바꿔 줘");
    let cmds = json!([{ "kind": "InsertText", "at": body(4, 0), "text": "가" }]);
    e.call("doc_edit", json!({ "docId": id, "cmds": cmds })).unwrap();
    assert_eq!(e.send(&id, &prep), Err(ErrorCode::AiStale));
    let prep = e.ask(&id, "제출 기한을 12월 23일로 바꿔 줘");
    e.core.docs.compose(&id, body(0, 0), "하".into()).unwrap();
    assert_eq!(e.send(&id, &prep), Err(ErrorCode::AiStale));
    assert_eq!(e.ai.calls(), 0);
}

/// 치는 동안 저절로 묻는 것은 문서에 조합 중인 글자를 치우지 않는다.
#[test]
fn typing_never_touches_a_letter_being_composed() {
    let e = env();
    let id = e.md(LETTER);
    e.core.docs.compose(&id, body(0, 0), "하".into()).unwrap();
    let args = json!({ "docId": id, "from": body(0, 0), "prompt": "제출 기한을 12월 23일로 바꿔 줘", "typing": true });
    assert_eq!(e.call("ai_prepare", args.clone()), Err(ErrorCode::AiStale));
    let (tx, rx) = channel();
    e.core.docs.engine_for_test(&id, move |e| tx.send((e.is_composing(), e.para_texts()[0].2.clone())).unwrap()).unwrap();
    assert_eq!(rx.recv().unwrap(), (true, "하가정통신문".into()));
    e.core.docs.compose(&id, body(0, 0), String::new()).unwrap();
    assert_eq!(e.call("ai_prepare", args).unwrap()["state"], "ready");
}

/// 표에서는 말한 줄의 칸만 나간다. 누구의 것인지 모르면 묻고, 값이 들 칸이 비었으면 그렇게 말한다.
#[test]
fn another_persons_row_never_goes_out() {
    for hwpx in [false, true] {
        let e = env();
        let id = e.open(if hwpx { "글.hwpx" } else { "글.hwp" }, &many_fixture(hwpx));
        let prep = e.ask(&id, "바다 맡은 일을 청소로 바꿔 줘");
        let part = |role: &str, text: &str| (role.to_owned(), text.to_owned());
        assert_eq!(texts(&prep), [part("label", "맡은 일"), part("label", "바다"), part("target", "정리")], "{hwpx}");
        e.send(&id, &prep).unwrap();
        let sent = e.ai.last_user().unwrap();
        assert!(["하늘", "안내", "나무", "기록", "3학년"].iter().all(|w| !sent.contains(w)), "{sent}");
        for request in ["맡은 일을 청소로 바꿔 줘", "구름 맡은 일을 청소로 바꿔 줘"] {
            assert_eq!(e.ask(&id, request), json!({ "state": "miss", "why": "many", "word": "맡은 일", "count": 3 }), "{request}");
        }
        let at = |offset| TextPos { section: 0, para: 21, offset, cell: vec![CellStep { control: 0, cell: 8, para: 0 }] };
        let cmds = json!([{ "kind": "DeleteRange", "from": at(0), "to": at(2) }]);
        e.call("doc_edit", json!({ "docId": id, "cmds": cmds })).unwrap();
        let blank = json!({ "state": "miss", "why": "blank", "word": "바다 맡은 일" });
        assert_eq!(e.ask(&id, "바다 맡은 일을 청소로 바꿔 줘"), blank);
        assert_eq!(e.ai.calls(), 1);
    }
}

/// 칸들을 골랐으면 그 칸들의 글만 나간다: 추리지 않고, 앞뒤 문단도 이름표도 다른 줄도 딸려 가지 않는다. 고른 글과 같이 다룬다.
#[test]
fn picked_cells_send_only_those_cells() {
    for hwpx in [false, true] {
        let e = env();
        let id = e.open(if hwpx { "글.hwpx" } else { "글.hwp" }, &many_fixture(hwpx));
        let table = json!({ "section": 0, "para": 21, "cell": [], "control": 0 });
        let ask = |table: &Value, [top, left, bottom, right]: [u32; 4], prompt: &str| {
            let range = json!({ "top": top, "left": left, "bottom": bottom, "right": right });
            e.call("ai_prepare", json!({ "docId": id, "from": body(3, 0), "cells": { "table": table, "range": range }, "prompt": prompt }))
        };
        for prompt in ["더 공손하게 고쳐 줘", "활동을 모두 고쳐 줘", "이 문단을 고쳐 줘"] {
            let prep = ask(&table, [1, 1, 2, 2], prompt).unwrap();
            let want: Vec<_> = ["3학년", "안내", "4학년", "정리"].iter().map(|t| ("target".to_owned(), (*t).to_owned())).collect();
            assert_eq!(texts(&prep), want, "{hwpx} {prompt}");
            assert_eq!((prep["kind"].as_str(), prep["confirm"].as_bool()), (Some("cells"), Some(false)));
            assert_eq!(prep["selection"], "3학년\n안내\n4학년\n정리");
            let answer = e.send(&id, &prep).unwrap();
            assert_eq!(answer["changes"].as_array().unwrap().len(), 4);
            assert_eq!(e.ai.last_user().unwrap(), shown(&prep));
        }
        // 빈 칸은 싣지 않고, 모두 비었으면 그렇게 말한다.
        let at = |offset| TextPos { section: 0, para: 21, offset, cell: vec![CellStep { control: 0, cell: 8, para: 0 }] };
        e.call("doc_edit", json!({ "docId": id, "cmds": [{ "kind": "DeleteRange", "from": at(0), "to": at(2) }] })).unwrap();
        assert_eq!(texts(&ask(&table, [2, 1, 2, 2], "고쳐 줘").unwrap()), [("target".into(), "4학년".into())]);
        assert_eq!(ask(&table, [2, 2, 2, 2], "고쳐 줘").unwrap(), json!({ "state": "miss", "why": "blank" }));
        // 없는 칸과 표, 뒤집힌 범위.
        let nowhere = json!({ "section": 0, "para": 20, "cell": [], "control": 0 });
        assert_eq!(ask(&table, [0, 0, 4, 0], "고쳐 줘"), Err(ErrorCode::BadPosition));
        assert_eq!(ask(&nowhere, [0, 0, 0, 0], "고쳐 줘"), Err(ErrorCode::BadPosition));
        assert_eq!(ask(&table, [1, 0, 0, 0], "고쳐 줘"), Err(ErrorCode::BadArgs));
        assert_eq!(e.ai.calls(), 3);
    }
}

/// 고른 칸에 든 표의 글도 고른 것이다. 잠겨서 빠진 문단은 몇인지 말한다.
#[test]
fn picked_cells_take_the_tables_inside_and_count_locked_paragraphs() {
    for (name, bytes) in [("글.hwp", inner_hwp_fixture()), ("글.hwpx", inner_hwpx_fixture())] {
        let e = env();
        let id = e.open(name, &bytes);
        let ask = |[top, left, bottom, right]: [u32; 4]| {
            let table = json!({ "section": 0, "para": 1, "cell": [], "control": 0 });
            let range = json!({ "top": top, "left": left, "bottom": bottom, "right": right });
            e.call("ai_prepare", json!({ "docId": id, "cells": { "table": table, "range": range }, "prompt": "더 짧게" }))
        };
        let words = |prep: &Value| texts(prep).into_iter().map(|(_, t)| t).collect::<Vec<_>>();
        let prep = ask([0, 0, 1, 1]).unwrap();
        assert_eq!((words(&prep), &prep["locked"]), (["칸1", "안칸", "칸2", "칸3"].map(str::to_owned).to_vec(), &json!(1)), "{name}");
        assert_eq!(e.send(&id, &prep).unwrap()["changes"].as_array().unwrap().len(), 4);
        assert_eq!(e.ai.last_user().unwrap(), shown(&prep));
        assert_eq!(ask([1, 1, 1, 1]), Err(ErrorCode::PartLocked));
        // 고르지 않은 요청도 같다.
        let prep = e.ask(&id, "칸을 모두 고쳐 줘");
        assert_eq!((words(&prep).contains(&"안칸".to_owned()), &prep["locked"]), (true, &json!(1)), "{name}");
        // 제 글이 없고 표만 든 칸은 빈 칸이 아니다.
        let at = |offset| TextPos { offset, ..cell(0) };
        e.call("doc_edit", json!({ "docId": id, "cmds": [{ "kind": "DeleteRange", "from": at(0), "to": at(2) }] })).unwrap();
        let prep = ask([0, 0, 0, 0]).unwrap();
        assert_eq!((words(&prep), &prep["locked"]), (vec!["안칸".to_owned()], &json!(0)), "{name}");
    }
}

/// 가리키는 말이 없어 커서 문단을 보낼 때는, 다른 곳을 말한 것이면 고치지 말라고 따로 이른다.
#[test]
fn the_caret_paragraph_has_its_own_rules() {
    use bitgeul_core::ai::context::{SYSTEM, SYSTEM_CARET, SYSTEM_PICKED};
    let e = env();
    let id = e.md(LETTER);
    let system = |args: Value| {
        let prep = e.call("ai_prepare", args).unwrap();
        e.send(&id, &prep).unwrap();
        e.ai.last_system()
    };
    let ask = |prompt: &str| system(json!({ "docId": id, "from": body(1, 0), "prompt": prompt }));
    assert_eq!(ask("더 공손하게 고쳐 줘"), SYSTEM_CARET);
    assert_eq!(ask("제출 기한을 12월 23일로 바꿔 줘"), SYSTEM_PICKED);
    assert_eq!(system(json!({ "docId": id, "from": body(1, 0), "to": body(1, 3), "prompt": "고쳐 줘" })), SYSTEM);
}

/// 추리지 못하면 번호가 없고 까닭만 온다. 아무것도 나가지 않는다.
#[test]
fn misses_say_why_and_send_nothing() {
    let e = env();
    let many: String = (0..70).map(|k| format!("기한 {k}\n\n")).collect();
    let cases = [
        (e.md(LETTER), "수업 장소를 도서관으로 바꿔 줘", json!({ "why": "none", "word": "수업 장소" })),
        (e.md(LETTER), "위 문단을 고쳐 줘", json!({ "why": "noTarget" })),
        (e.md(&many[..many.find("기한 40").unwrap()]), "기한을 바꿔 줘", json!({ "why": "many", "word": "기한", "count": 40 })),
        // 모두라고 해도 보낼 수 없는 양이면 '모두'를 넣으라고 하지 않는다.
        (e.md(&many), "기한을 바꿔 줘", json!({ "why": "tooMany", "count": 70 })),
        (e.md(&many), "기한을 모두 바꿔 줘", json!({ "why": "tooMany", "count": 70 })),
        (e.open("구역.hwp", &zone_fixture(false)), "머리말 글을 바꿔 줘", json!({ "why": "zoneOnly", "word": "머리말" })),
        (e.open("구역.hwpx", &zone_fixture(true)), "'각주 글'을 '주'로 바꿔 줘", json!({ "why": "zoneOnly", "word": "각주 글" })),
        (e.open("잠김.hwp", &locked_hwp_fixture()), "'시험 1-2'를 바꿔 줘", json!({ "why": "locked", "word": "시험 1-2" })),
        (e.open("잠김.hwpx", &locked_hwpx_fixture()), "'시험 1-2'를 바꿔 줘", json!({ "why": "locked", "word": "시험 1-2" })),
        (e.md("첫 문단\n\n| 가격 | 이천 원 |\n| --- | --- |\n| 수량 | 둘 |\n"), "이천 원을 바꿔 줘", json!({ "why": "locked", "word": "이천 원" })),
    ];
    for (id, request, mut want) in cases {
        want["state"] = "miss".into();
        assert_eq!(e.ask(&id, request), want, "{request}");
    }
    // ODT의 목록은 잠겨 있다.
    let odt = "<text:p text:style-name=\"Standard\">첫 문단입니다.</text:p><text:list><text:list-item><text:p>목록 글</text:p></text:list-item></text:list>";
    let id = e.open("글.odt", &make_odt_with_content(&odt_content_xml(odt)));
    assert_eq!(e.ask(&id, "'목록 글'을 바꿔 줘")["why"], "locked");
    assert_eq!(texts(&e.ask(&id, "'첫 문단'을 바꿔 줘")), [("target".into(), "첫 문단입니다.".into())]);
    // 머리말에 커서가 있으면 그 문단은 대상이 아니다.
    assert_eq!(e.ai.calls(), 0);
}

/// 많으면 물어야 하고, 모두라고 해도 60문단까지다.
#[test]
fn a_lot_of_text_asks_first() {
    let e = env();
    let id = e.md(&(0..40).map(|k| format!("기한 {k}\n\n")).collect::<String>());
    let prep = e.ask(&id, "기한을 모두 바꿔 줘");
    assert_eq!((prep["confirm"].as_bool(), texts(&prep).len()), (Some(true), 40));
    // 고른 글은 지금처럼 묻지 않는다.
    let sel = e.call("ai_prepare", json!({ "docId": id, "from": body(0, 0), "to": body(39, 1), "prompt": "고쳐 줘" })).unwrap();
    assert_eq!((sel["confirm"].as_bool(), sel["kind"].as_str()), (Some(false), Some("selection")));
}

/// 말로 고친 것을 넣고 한 번 되돌리면 그것만 돌아온다. 되돌려 저장하면 받은 파일과 바이트까지 같다.
#[test]
fn a_picked_change_undoes_at_once_and_leaves_the_file_as_received() {
    for hwpx in [false, true] {
        let ai = json!({ "changes": [{ "paragraph": "p0.2", "find": "뒤 문단", "replace": "뒤 단락", "reason": "" }], "note": "" });
        let e = with(Arc::new(FakeProvider::new(FakeAnswer::Json(ai.to_string()))));
        let bytes = if hwpx { edit_fixture_hwpx(EditFixture::Table) } else { edit_fixture(EditFixture::Table) };
        let path: PathBuf = e.dir.path().join(if hwpx { "가.hwpx" } else { "가.hwp" });
        std::fs::write(&path, &bytes).unwrap();
        let id = e.core.docs.open_path(&path).doc_id;
        e.core.docs.wait_settled(&id, SETTLE).unwrap();
        let prep = e.ask(&id, "'뒤 문단'을 '뒤 단락'으로 바꿔 줘");
        assert_eq!(prep["state"], "ready", "{hwpx}: {prep}");
        assert_eq!(texts(&prep), [("target".into(), "표 뒤 문단".into())]);
        let v = e.send(&id, &prep).unwrap();
        let cmds: Vec<Value> = v["changes"][0]["edits"]
            .as_array()
            .unwrap()
            .iter()
            .map(|x| json!({ "kind": "ReplaceRange", "start": x["start"], "end": x["end"], "text": x["text"], "expect": x["expect"] }))
            .collect();
        e.call("doc_edit", json!({ "docId": id, "cmds": cmds })).unwrap();
        assert_eq!(e.text(&id, &body(2, 0)), "표 뒤 단락", "{hwpx}");
        e.core.docs.save_now(&id).unwrap();
        assert_ne!(std::fs::read(&path).unwrap(), bytes);
        e.call("doc_undo", json!({ "docId": id })).unwrap();
        assert_eq!(e.text(&id, &body(2, 0)), "표 뒤 문단", "{hwpx}");
        e.core.docs.save_now(&id).unwrap();
        assert!(std::fs::read(&path).unwrap() == bytes, "{hwpx}: 받은 파일과 다르다");
    }
}

/// 물어야만 열리는 저장소. 조용히 읽으라고 하면 읽지 못하고, 그냥 읽으면 사람에게 묻는다(`asked`).
#[derive(Default)]
struct Asking {
    quiet: std::sync::atomic::AtomicBool,
    asked: AtomicUsize,
}

impl SecretStore for Asking {
    fn get(&self, _: SecretKey) -> Result<Option<Secret>, ErrorCode> {
        if self.quiet.load(Ordering::SeqCst) {
            return Err(ErrorCode::KeyStoreUnavailable);
        }
        self.asked.fetch_add(1, Ordering::SeqCst);
        Ok(None)
    }
    fn set(&self, _: SecretKey, _: &str) -> Result<(), ErrorCode> {
        Ok(())
    }
    fn delete(&self, _: SecretKey) -> Result<(), ErrorCode> {
        Ok(())
    }
    fn available(&self) -> bool {
        true
    }
    fn quietly(&self, f: &mut dyn FnMut()) -> bool {
        self.quiet.store(true, Ordering::SeqCst);
        f();
        self.quiet.store(false, Ordering::SeqCst);
        true
    }
}

/// 키가 없으면 문서를 읽기 전에 알린다. 글을 치는 동안에는 암호 창을 띄우지 않는다.
#[test]
fn without_a_key_nothing_is_prepared_and_typing_never_asks_for_a_password() {
    let tmp = tempfile::tempdir().unwrap();
    let open = |cfg: CoreConfig| {
        let core = Core::with_config(cfg);
        let id = core.docs.open_bytes("글.md", LETTER.as_bytes().to_vec()).doc_id;
        core.docs.wait_settled(&id, SETTLE).unwrap();
        (core, id)
    };
    let ask = |core: &Core, id: &str, typing: bool| {
        let args = json!({ "docId": id, "from": body(0, 0), "prompt": "제출 기한을 바꿔 줘", "typing": typing });
        dispatch(core, "ai_prepare", args).map_err(|e| e.code)
    };
    let mut cfg = CoreConfig::new(tmp.path().join("a"));
    cfg.secret = Arc::new(MemoryStore::new());
    let (core, id) = open(cfg);
    assert_eq!((ask(&core, &id, true), ask(&core, &id, false)), (Err(ErrorCode::AiNoKey), Err(ErrorCode::AiNoKey)));

    let store = Arc::new(Asking::default());
    let mut cfg = CoreConfig::new(tmp.path().join("b"));
    cfg.secret = store.clone();
    let (core, id) = open(cfg);
    assert_eq!(ask(&core, &id, true), Err(ErrorCode::AiNoKey));
    assert_eq!(ask(&core, &id, true), Err(ErrorCode::AiNoKey));
    let prep = ask(&core, &id, false).expect("사람이 시킨 것은 짜 두고 보낼 때 읽는다");
    assert_eq!(store.asked.load(Ordering::SeqCst), 0);
    let sent = dispatch(&core, "ai_suggest", json!({ "docId": id, "prepId": prep["prepId"] })).map_err(|e| e.code);
    assert_eq!((sent, store.asked.load(Ordering::SeqCst)), (Err(ErrorCode::AiNoKey), 1));
}

#[test]
fn the_fake_has_a_key() {
    let ai: Arc<dyn AiProvider> = Arc::new(FakeProvider::append_to_selection(""));
    assert_eq!(ai.has_key(), Some(true));
}

const ROUGH: &str = "안내문\n\n몇일 뒤에 다시 오면 되요.\n\n2026. 12. 1.\n\n문의는 010-1234-5678로 해 주시기 바램니다.\n\n감사합니다.\n";

/// 검토는 고르지 않으면 글자가 있는 문단을 모두 싣고(가린 뒤), 화면에 보인 그대로 보낸다. 제안은 하나씩 넣을 수 있는 작은 고침이다.
#[test]
fn a_review_reads_the_whole_document_once() {
    let e = env();
    let id = e.md(ROUGH);
    let prep = e.call("ai_prepare", json!({ "docId": id, "purpose": "review" })).unwrap();
    assert_eq!((prep["state"].as_str(), prep["kind"].as_str()), (Some("ready"), Some("review")));
    let said: Vec<_> = texts(&prep).into_iter().map(|(role, t)| format!("{role} {t}")).collect();
    assert_eq!(
        said,
        ["target 안내문", "target 몇일 뒤에 다시 오면 되요.", "target 문의는 〔전화1〕로 해 주시기 바램니다.", "target 감사합니다."],
        "글자가 없는 문단은 싣지 않는다"
    );
    assert_eq!(prep["selection"], "");
    assert_eq!(prep["request"], "맞춤법, 띄어쓰기, 어색한 문장을 찾아 고쳐 주세요.");
    assert_eq!(prep.get("rest"), None);
    let got = e.send(&id, &prep).unwrap();
    assert_eq!(e.ai.last_user().unwrap(), shown(&prep));
    assert!(e.ai.last_system().contains("맞춤법 검토자"));
    let pairs: Vec<_> = got["changes"].as_array().unwrap().iter().map(|c| (c["find"].as_str().unwrap(), c["replace"].as_str().unwrap())).collect();
    assert_eq!(pairs, [("몇일", "며칠"), ("되요", "돼요"), ("바램니다", "바랍니다")]);
    assert!(got["changes"][0]["reason"].as_str().unwrap().starts_with("맞춤법:"));

    // 덧붙인 말은 부탁 뒤에 이어 보이고 이어 나간다. 고칠 곳이 없으면 제안이 없다.
    let clean = e.md("안내문\n\n감사합니다.\n");
    let prep = e.call("ai_prepare", json!({ "docId": clean, "purpose": "review", "prompt": " 존댓말은 두세요. " })).unwrap();
    assert_eq!(prep["request"], "맞춤법, 띄어쓰기, 어색한 문장을 찾아 고쳐 주세요. 존댓말은 두세요.");
    assert_eq!(e.send(&clean, &prep).unwrap()["changes"], json!([]));
}

/// 고른 글과 고른 칸이 있으면 그것만 본다. 앞뒤 문단은 붙이지 않는다.
#[test]
fn a_review_of_a_selection_takes_only_the_selection() {
    let e = env();
    let id = e.md(ROUGH);
    let ask = json!({ "docId": id, "purpose": "review", "from": body(1, 0), "to": body(1, 5) });
    let prep = e.call("ai_prepare", ask).unwrap();
    assert_eq!(prep["kind"], "review");
    assert_eq!(texts(&prep), [("target".into(), "몇일 뒤에 다시 오면 되요.".into())]);
    assert_eq!(prep["selection"], "몇일 뒤에");
    let got = e.send(&id, &prep).unwrap();
    assert_eq!(got["changes"].as_array().unwrap().len(), 1, "고른 글 밖의 '되요'는 고치지 않는다");
    assert_eq!(e.ai.last_user().unwrap(), shown(&prep));

    let table = e.open("표.hwpx", &many_fixture(true));
    let cells = json!({ "table": { "section": 0, "para": 21, "cell": [], "control": 0 }, "range": { "top": 1, "left": 1, "bottom": 1, "right": 2 } });
    let prep = e.call("ai_prepare", json!({ "docId": table, "purpose": "review", "cells": cells })).unwrap();
    assert_eq!((prep["kind"].as_str(), prep["parts"].as_array().unwrap().len()), (Some("review"), 2));
}

/// 긴 문서는 말없이 자르지 않는다: 남은 문단의 수와 이어서 볼 자리를 주고, 거기서부터 보면 빠지거나 겹치는 문단이 없다.
#[test]
fn a_long_review_goes_on_from_where_it_stopped() {
    let e = env();
    let line = "가".repeat(90);
    let id = e.md(&(0..500).map(|k| format!("{k}째 {line}\n\n")).collect::<String>());
    let (mut from, mut seen, mut turns) = (None, Vec::new(), 0);
    loop {
        let mut ask = json!({ "docId": id, "purpose": "review" });
        if let Some(at) = from.take() {
            ask["from"] = at;
        }
        let prep = e.call("ai_prepare", ask).unwrap();
        assert!(prep["chars"].as_u64().unwrap() <= 20_000);
        seen.extend(texts(&prep).into_iter().map(|(_, t)| t.split('째').next().unwrap().parse::<u32>().unwrap()));
        turns += 1;
        let Some(rest) = prep.get("rest") else { break };
        assert_eq!(rest["count"].as_u64().unwrap() as usize, 500 - seen.len());
        from = Some(rest["at"].clone());
    }
    assert_eq!(seen, (0..500).collect::<Vec<_>>());
    assert!(turns > 1, "{turns}");
}

/// 이어 보기 전에 문서를 고쳤어도 보지 않은 문단을 건너뛰지 않는다: 남아 있던 수(`left`)와 견주어 더 앞에서 시작한다.
#[test]
fn going_on_after_an_edit_skips_nothing() {
    let e = env();
    let line = "가".repeat(90);
    let id = e.md(&(0..300).map(|k| format!("{k}째 {line}\n\n")).collect::<String>());
    let prep = e.call("ai_prepare", json!({ "docId": id, "purpose": "review" })).unwrap();
    let rest = prep["rest"].clone();
    let next = 300 - rest["count"].as_u64().unwrap() as u32;
    let first = |ask: Value| {
        let p = e.call("ai_prepare", ask).unwrap();
        texts(&p)[0].1.split('째').next().unwrap().parse::<u32>().unwrap()
    };
    let on = |left: bool| {
        let mut ask = json!({ "docId": id, "purpose": "review", "from": rest["at"] });
        if left {
            ask["left"] = rest["count"].clone();
        }
        ask
    };
    assert_eq!((first(on(true)), first(on(false))), (next, next));
    // 앞의 두 문단을 지우면 적어 둔 자리는 두 문단 뒤를 가리킨다.
    let cut = json!({ "kind": "DeleteRange", "from": body(0, 0), "to": body(2, 0) });
    e.call("doc_edit", json!({ "docId": id, "cmds": [cut] })).unwrap();
    assert_eq!((first(on(true)), first(on(false))), (next, next + 2));
    // 뒤를 지웠으면 적어 둔 자리가 맞거나, 이미 본 것을 조금 다시 본다. 적어 둔 문단이 없어졌어도 거절하지 않는다.
    let cut = json!({ "kind": "DeleteRange", "from": body(20, 0), "to": body(290, 0) });
    e.call("doc_edit", json!({ "docId": id, "cmds": [cut] })).unwrap();
    assert!(e.call("ai_prepare", on(false)).is_err());
    assert_eq!(first(on(true)), 2);
    for wrong in [json!({ "left": 3 }), json!({ "left": 3, "from": body(0, 0), "to": body(1, 1) }), json!({ "left": 3, "from": body(0, 0), "purpose": "edit", "prompt": "고쳐 줘" })] {
        let mut ask = json!({ "docId": id, "purpose": "review" });
        ask.as_object_mut().unwrap().extend(wrong.as_object().unwrap().clone());
        assert_eq!(e.call("ai_prepare", ask).unwrap_err(), ErrorCode::BadArgs);
    }
}

/// 잠긴 문단은 싣지 않고 센다. 볼 글이 없으면 까닭을 말하고, 치는 동안에는 저절로 묻지 않는다.
#[test]
fn a_review_skips_locked_paragraphs_and_says_why_there_is_nothing() {
    for (name, bytes) in [("글.hwp", locked_hwp_fixture()), ("글.hwpx", locked_hwpx_fixture())] {
        let e = env();
        let id = e.open(name, &bytes);
        let prep = e.call("ai_prepare", json!({ "docId": id, "purpose": "review" })).unwrap();
        assert!(prep["locked"].as_u64().unwrap() >= 1, "{name}");
        assert!(!shown(&prep).contains("빛글 시험 1-2"), "{name}");
    }
    let e = env();
    let id = e.md("2026. 12. 1.\n");
    assert_eq!(e.call("ai_prepare", json!({ "docId": id, "purpose": "review" })).unwrap(), json!({ "state": "miss", "why": "blank" }));
    for bad in [json!({ "typing": true }), json!({ "bare": true })] {
        let mut ask = bad;
        ask["docId"] = json!(id);
        ask["purpose"] = json!("review");
        assert_eq!(e.call("ai_prepare", ask), Err(ErrorCode::BadArgs));
    }
    assert_eq!(e.ai.calls(), 0);
}
