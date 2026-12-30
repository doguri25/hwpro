//! 양식 채우기: 빈칸 찾기와 규칙(`form_read`), 나머지를 AI로 찾기(`ai_prepare`의 `fill`, `ai_fill`), 채운 문서의 저장.
//! 이름을 정하고 맞추는 규칙은 `form.rs`의 시험이, 답의 검증은 `ai/fill.rs`의 시험이 본다. 제공자는 가짜뿐이다(소켓 없음).
//! `cargo test -p bitgeul-core --all-features --test form_fill`
#![cfg(feature = "testkit")]

use std::sync::Arc;
use std::time::Duration;

use bitgeul_core::ai::fake::{FakeAnswer, FakeProvider};
use bitgeul_core::commands::{dispatch, Core};
use bitgeul_core::config::CoreConfig;
use bitgeul_core::engine::DocEngine;
use bitgeul_core::form::{fill, read, BlankKind, FormFill, FormSheet};
use bitgeul_core::protocol::{EditCmd, ErrorCode, TextPos};
use bitgeul_core::secret::MemoryStore;
use bitgeul_core::testkit::{apply_form_fixture, edit_fixture, form_fixture, locked_form_fixture, marked, odt_table_sample, EditFixture};
use rhwp::DocumentCore;
use serde_json::{json, Value};

struct Env {
    _dir: tempfile::TempDir,
    core: Core,
    ai: Arc<FakeProvider>,
}

fn env() -> Env {
    let ai = Arc::new(FakeProvider::append_to_selection(""));
    let dir = tempfile::tempdir().unwrap();
    let mut cfg = CoreConfig::new(dir.path().join("data"));
    cfg.secret = Arc::new(MemoryStore::new());
    cfg.ai = Some(ai.clone());
    cfg.temp_roots = Vec::new();
    Env { core: Core::with_config(cfg), ai, _dir: dir }
}

impl Env {
    fn open(&self, name: &str, bytes: &[u8]) -> String {
        let s = self.core.docs.open_bytes(name, bytes.to_vec());
        self.core.docs.wait_settled(&s.doc_id, Duration::from_secs(30)).unwrap();
        s.doc_id
    }

    fn call(&self, name: &str, args: Value) -> Result<Value, ErrorCode> {
        dispatch(&self.core, name, args).map_err(|e| e.code)
    }

    fn read(&self, id: &str, text: &str) -> FormSheet {
        serde_json::from_value(self.call("form_read", json!({ "docId": id, "text": text })).unwrap()).unwrap()
    }

    fn prepare(&self, id: &str, text: &str) -> Result<Value, ErrorCode> {
        self.call("ai_prepare", json!({ "docId": id, "purpose": "fill", "prompt": text }))
    }

    fn send(&self, id: &str, prep: &Value) -> Result<Value, ErrorCode> {
        self.call("ai_fill", json!({ "docId": id, "prepId": prep["prepId"] }))
    }
}

/// `apply_form_fixture`의 빈칸 이름들.
const NAMES: [&str; 10] = ["성명", "연락처", "직위", "신청 사유", "이름/1", "학년/1", "이름/2", "학년/2", "신청일", "보낸 사람"];

fn names(s: &FormSheet) -> Vec<String> {
    s.blanks.iter().map(|b| b.names.join("/")).collect()
}

fn values(s: &FormSheet) -> Vec<(String, String)> {
    s.fills.iter().map(|f| (s.blanks[f.blank as usize].names.join("/"), f.value.clone())).collect()
}

fn pairs(v: &[(&str, &str)]) -> Vec<(String, String)> {
    v.iter().map(|(a, b)| ((*a).to_owned(), (*b).to_owned())).collect()
}

#[test]
fn blanks_come_with_their_names_and_exact_values() {
    let t = env();
    let id = t.open("신청서.hwp", &apply_form_fixture(false));
    let s = t.read(&id, "");
    assert_eq!(names(&s), NAMES);
    assert_eq!((s.fills.len(), s.unclear.len(), s.spare.len(), s.locked), (0, 0, 0, 0));
    let s = t.read(&id, "직급: 교사\n신청 사유: 새로 배우고 싶어서\n이름: 홍길동\n취미: 독서");
    assert_eq!(values(&s), pairs(&[("성명", "홍길동"), ("직위", "교사"), ("신청 사유", "새로 배우고 싶어서")]));
    assert_eq!((s.unclear.len(), s.spare), (0, vec!["취미".to_owned()]));
    // 표에서 복사한 것은 목록에 위에서부터 든다. 줄이 모자란 것은 센다.
    let s = t.read(&id, "이름\t학년\n가온\t3\n나린\t5\n라온\t6");
    assert_eq!(values(&s), pairs(&[("이름/1", "가온"), ("학년/1", "3"), ("이름/2", "나린"), ("학년/2", "5")]));
    assert_eq!(s.over, 2);
    assert_eq!(t.call("form_read", json!({ "docId": id, "text": "가".repeat(20_001) })), Err(ErrorCode::AiTooLong));
    assert_eq!(t.ai.fill_calls(), 0, "읽는 것만으로는 아무것도 나가지 않는다");
}

/// 채울 곳에 값을 뒤에서부터 넣는다(화면이 하는 그대로, 한 번에).
fn put(e: &mut DocEngine, blanks: &[bitgeul_core::form::FormBlank], fills: &[FormFill]) {
    let one = |f: &FormFill| {
        let b = &blanks[f.blank as usize];
        EditCmd::InsertText { at: b.at.clone(), text: format!("{}{}", if b.pad { " " } else { "" }, f.value) }
    };
    let cmds: Vec<_> = fills.iter().rev().map(one).collect();
    e.apply(&cmds, marked::NOW).unwrap();
}

#[test]
fn a_received_form_is_filled_saved_and_undone() {
    for hwpx in [false, true] {
        let bytes = form_fixture(hwpx);
        let mut e = DocEngine::open(&bytes).unwrap();
        let blanks = e.blanks();
        let got: Vec<_> = blanks.iter().map(|b| (b.kind, b.names.join("/"))).collect();
        let want = [(BlankKind::Slot, "이름"), (BlankKind::Slot, "소속"), (BlankKind::Cell, "비고"), (BlankKind::Slot, "기간")];
        assert_eq!(got, want.map(|(k, n)| (k, n.to_owned())), "hwpx {hwpx}");
        let m = fill(&blanks, &read("성명: 홍길동\n소속: 새봄초\n비고: 없음\n기간: 3일"));
        assert_eq!(m.fills.len(), 4);
        put(&mut e, &blanks, &m.fills);
        assert_eq!(e.blanks().len(), 0, "채운 곳은 더 빈칸이 아니다");
        let out = marked::save(&mut e).unwrap();
        let again = DocEngine::open(&out).unwrap();
        assert_eq!(again.blanks().len(), 0);
        let text = |at: &TextPos| {
            let at = TextPos { offset: 0, ..at.clone() };
            again.ai_paras(&at, &at).unwrap().0.into_iter().find(|p| p.at.pos(0) == at).unwrap().text
        };
        assert_eq!(blanks.iter().map(|b| text(&b.at)).collect::<Vec<_>>(), ["홍길동", "새봄초", "없음", "기간은 3일까지"], "hwpx {hwpx}");
        e.undo(marked::NOW).unwrap();
        assert_eq!(e.blanks(), blanks, "한 번에 되돌린다");
        assert_eq!(marked::save(&mut e).unwrap(), bytes, "되돌리면 받은 파일 그대로");
    }
}

/// "성명: 〔누름틀〕"은 빈칸 하나다. 쌍점 뒤와 누름틀을 따로 세면 이름이 둘이라 채우지 못하고, 둘 다 채우면 값이 두 번 들어간다.
#[test]
fn a_slot_after_a_colon_is_one_blank() {
    for (hwpx, label) in [(false, "성명: "), (false, "성명:"), (true, "성명: "), (true, "성명:")] {
        let mut e = DocEngine::open(&edit_fixture(EditFixture::Plain { pages: 1 })).unwrap();
        let n = e.core_for_test().document().sections[0].paragraphs[0].text.chars().count() as u32;
        let at = |offset| TextPos { section: 0, para: 0, offset, cell: vec![] };
        e.apply(&[EditCmd::DeleteRange { from: at(0), to: at(n) }], marked::NOW).unwrap();
        e.apply(&[EditCmd::InsertText { at: at(0), text: label.into() }], marked::NOW).unwrap();
        e.core_mut_for_test().insert_click_here_field_at(0, 0, label.chars().count(), "이름을 적으세요", "", "이름", true).unwrap();
        let core = e.core_for_test();
        let bytes = if hwpx { core.export_hwpx_native() } else { core.export_hwp_native() }.unwrap();
        let mut e = DocEngine::open(&bytes).unwrap();
        let blanks = e.blanks();
        assert_eq!(blanks.iter().map(|b| (b.kind, b.names.join("/"))).collect::<Vec<_>>(), [(BlankKind::Slot, "성명".to_owned())], "hwpx {hwpx} {label:?}");
        let m = fill(&blanks, &read("성명: 홍길동"));
        put(&mut e, &blanks, &m.fills);
        assert_eq!(e.core_for_test().document().sections[0].paragraphs[0].text, format!("{label}홍길동"));
        assert_eq!(e.blanks(), []);
    }
}

/// 워드에서 붙인 줄 바꿈(U+000B) 같은 것이 값에 섞여도 넣을 수 있다.
#[test]
fn control_characters_in_the_material_become_spaces() {
    let mut e = DocEngine::open(&apply_form_fixture(false)).unwrap();
    let blanks = e.blanks();
    let m = fill(&blanks, &read("연락처: 서울\u{b}강남\u{fffc}\r\n신청 사유\t새로\u{1f}배움"));
    assert_eq!(m.fills.iter().map(|f| f.value.as_str()).collect::<Vec<_>>(), ["서울 강남", "새로 배움"]);
    put(&mut e, &blanks, &m.fills);
    assert_eq!(e.blanks().len(), blanks.len() - 2);
}

#[test]
fn locked_blanks_are_counted_not_offered() {
    let t = env();
    let id = t.open("신청서.hwpx", &locked_form_fixture());
    let s = t.read(&id, "성명: 홍길동\n연락처: 041-123-4567");
    assert_eq!((names(&s), s.locked), (vec!["연락처".to_owned()], 1));
    assert_eq!((s.fills.len(), s.spare), (1, vec!["성명".to_owned()]));
}

/// 마크다운과 odt에서도 읽히고, 쌍점으로 끝난 글의 뒤와 표의 빈칸을 채운다.
#[test]
fn other_formats_are_read_too() {
    let t = env();
    let id = t.open("글.md", "신청일:\n\n| 성명 |  |\n|---|---|\n".as_bytes());
    let s = t.read(&id, "신청일: 3월 2일\n성명: 홍길동");
    let both = vec!["신청일".to_owned(), "성명".to_owned()];
    assert_eq!((names(&s), values(&s)), (both, pairs(&[("신청일", "3월 2일"), ("성명", "홍길동")])));
    let id = t.open("글.odt", &odt_table_sample());
    assert_eq!(t.read(&id, "").locked, 0);
}

#[test]
fn only_the_rest_goes_to_the_ai() {
    let t = env();
    let id = t.open("신청서.hwp", &apply_form_fixture(false));
    let text = "신청일: 3월 2일\n연락처는 010-1234-5678, 직위는 교사.\n보낸 사람은 홍길동";
    let prep = t.prepare(&id, text).unwrap();
    assert_eq!((prep["state"].as_str(), prep["kind"].as_str()), (Some("ready"), Some("fill")));
    let sent: Vec<_> = prep["parts"].as_array().unwrap().iter().map(|p| p["text"].as_str().unwrap()).collect();
    let want: Vec<_> = NAMES.iter().filter(|n| **n != "신청일").map(|n| n.replace('/', " / ")).collect();
    assert_eq!(sent, want, "규칙이 채운 '신청일'은 묻지 않는다");
    assert_eq!(prep["request"], "신청일: 3월 2일\n연락처는 〔전화1〕, 직위는 교사.\n보낸 사람은 홍길동");
    assert_eq!(t.ai.fill_calls(), 0);
    let got = t.send(&id, &prep).unwrap();
    let out = t.ai.last_user().unwrap();
    assert!(out.contains("<blank id=\"b2\">연락처</blank>") && out.contains(prep["request"].as_str().unwrap()), "{out}");
    assert!(!out.contains("새봄초") && !out.contains("연수 신청서") && !out.contains("5678"), "문서의 다른 글과 가린 것은 나가지 않는다");
    let fills: Vec<FormFill> = serde_json::from_value(got["fills"].clone()).unwrap();
    let want = [(1, "010-1234-5678", true), (2, "교사", true), (9, "홍길동 드림", false)];
    assert_eq!(fills.iter().map(|f| (f.blank, f.value.as_str(), f.sure)).collect::<Vec<_>>(), want);
    assert_eq!(t.send(&id, &prep), Err(ErrorCode::AiStale), "한 번 보낸 것은 다시 보내지 않는다");
}

/// 빈칸의 이름이 종이에서 잘 보이지 않는 글이면 보내는 카드에 그렇다고 적힌다. 이름은 다른 칸에 있으므로 그 칸을 본다.
#[test]
fn names_hard_to_see_on_paper_are_marked() {
    let white = r##"{"textColor":"#ffffff"}"##;
    let marked = |t: &Env, id: &str| -> Vec<String> {
        let prep = t.prepare(id, "아무 말").unwrap();
        let parts = prep["parts"].as_array().unwrap().clone();
        parts.iter().filter(|p| p["faint"] == true).map(|p| p["text"].as_str().unwrap().to_owned()).collect()
    };
    for hwpx in [false, true] {
        let t = env();
        assert_eq!(marked(&t, &t.open("신청서.hwp", &apply_form_fixture(hwpx))), [""; 0], "hwpx {hwpx}");
        let bytes = apply_form_fixture(hwpx);
        let blanks = DocEngine::open(&bytes).unwrap().blanks();
        let para = |name: &str| blanks.iter().find(|b| b.names[0] == name).unwrap().at.para as usize;
        let mut d = DocumentCore::from_bytes(&bytes).unwrap();
        // 제목은 나가지 않는다. 성명, 목록의 머리글 `학년`, 쌍점으로 끝난 `신청일:`.
        d.apply_char_format_native(0, 0, 0, 6, white).unwrap();
        d.apply_char_format_in_cell_by_path(0, para("성명"), &[(0, 0, 0)], 0, 2, white).unwrap();
        d.apply_char_format_in_cell_by_path(0, para("학년"), &[(0, 2, 0)], 0, 2, white).unwrap();
        d.apply_char_format_native(0, para("신청일"), 0, 4, white).unwrap();
        let bytes = if hwpx { d.export_hwpx_native() } else { d.export_hwp_native() }.unwrap();
        assert_eq!(marked(&t, &t.open("신청서.hwp", &bytes)), ["성명", "학년 / 1", "학년 / 2", "신청일"], "hwpx {hwpx}");

        // 누름틀의 이름은 바로 앞의 글이다.
        let bytes = form_fixture(hwpx);
        let blanks = DocEngine::open(&bytes).unwrap().blanks();
        let at = blanks.iter().find(|b| b.names == ["기간"]).unwrap().at.clone();
        assert_eq!(at.cell, []);
        let mut d = DocumentCore::from_bytes(&bytes).unwrap();
        d.apply_char_format_native(0, at.para as usize, 0, 2, white).unwrap();
        let bytes = if hwpx { d.export_hwpx_native() } else { d.export_hwp_native() }.unwrap();
        assert_eq!(marked(&t, &t.open("양식.hwp", &bytes)), ["기간"], "hwpx {hwpx}");
    }
}

#[test]
fn nothing_is_sent_when_it_should_not_be() {
    let t = env();
    let id = t.open("신청서.hwp", &apply_form_fixture(false));
    assert_eq!(t.prepare(&id, "  "), Err(ErrorCode::BadArgs));
    assert_eq!(t.prepare(&id, &"가".repeat(20_001)), Err(ErrorCode::AiTooLong));
    let all = "성명: 가\n연락처: 나\n직위: 다\n신청 사유: 라\n보낸 사람: 마\n신청일: 바\n\n이름\t학년\n사\t1\n아\t2";
    assert_eq!(t.prepare(&id, all).unwrap()["state"], "miss", "남은 빈칸이 없다");
    // 짠 뒤에 글을 고쳤으면 보내지 않는다.
    let prep = t.prepare(&id, "직위는 교사").unwrap();
    let at = json!({ "section": 0, "para": 0, "offset": 0, "cell": [] });
    t.call("doc_edit", json!({ "docId": id, "cmds": [{ "kind": "InsertText", "at": at, "text": "새 " }] })).unwrap();
    assert_eq!(t.send(&id, &prep), Err(ErrorCode::AiStale));
    // 고치기로 짠 것을 양식 채우기로 보낼 수 없고, 거꾸로도 그렇다.
    let prep = t.prepare(&id, "직위는 교사").unwrap();
    assert_eq!(t.call("ai_suggest", json!({ "docId": id, "prepId": prep["prepId"] })), Err(ErrorCode::AiStale));
    // 이 문서의 AI를 끄면 짜지도 않는다. 규칙으로 채우는 것은 된다.
    t.call("ai_doc", json!({ "docId": id, "off": true })).unwrap();
    assert!(t.prepare(&id, "직위는 교사").is_err());
    assert_eq!(values(&t.read(&id, "직위: 교사")), pairs(&[("직위", "교사")]));
    assert_eq!(t.ai.fill_calls(), 0);
}

#[test]
fn a_failed_answer_changes_nothing() {
    let t = env();
    let id = t.open("신청서.hwp", &apply_form_fixture(false));
    t.ai.set(FakeAnswer::Error(ErrorCode::AiOffline));
    let prep = t.prepare(&id, "직위는 교사").unwrap();
    assert_eq!(t.send(&id, &prep), Err(ErrorCode::AiOffline));
    assert_eq!(t.read(&id, "").blanks.len(), 10);
}
