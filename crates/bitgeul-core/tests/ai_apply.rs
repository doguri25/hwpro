//! AI 제안을 받아 문서에 넣기까지: 바뀐 글자만 바뀌는지, 들어갈 수 있는 것만 오는지, 되돌리기와 저장.
//! 제공자는 정해 둔 답을 내는 가짜뿐이다(소켓 없음). `cargo test -p bitgeul-core --all-features --test ai_apply`
//!
//! 시계는 `ManualClock`이라 자동 저장은 돌지 않는다. 저장은 `save_now`(강제)로만 한다.
#![cfg(feature = "testkit")]

use std::path::{Path, PathBuf};
use std::sync::mpsc::channel;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use bitgeul_core::ai::fake::{FakeAnswer, FakeProvider};
use bitgeul_core::ai::{AiPrepared, AiProvider, KeyCheck, ParaRef, Ready, SuggestResp, SummaryReq, SummaryResp};
use bitgeul_core::clock::ManualClock;
use bitgeul_core::config::{CoreConfig, SaveTiming};
use bitgeul_core::protocol::{CellStep, CharProps, DocStatus, EditCmd, ErrorCode, SaveState, TextPos};
use bitgeul_core::session::{AiAsk, DocManager};
use bitgeul_core::testkit::{
    all_locked_hwpx_fixture, edit_fixture, edit_fixture_hwpx, locked_hwp_fixture, locked_hwpx_fixture, make_odt_with_content, odt_content_xml, EditFixture,
};
use serde_json::json;
use tempfile::TempDir;

const LONG: Duration = Duration::from_secs(60);

struct Env {
    m: DocManager,
    dir: TempDir,
    _data: TempDir,
}

fn env() -> Env {
    let dir = tempfile::tempdir().unwrap();
    let data = tempfile::tempdir().unwrap();
    let mut cfg = CoreConfig::new(data.path().to_path_buf());
    cfg.clock = Arc::new(ManualClock::new(1_000_000));
    cfg.save = SaveTiming { quiet_ms: 50, max_interval_ms: 200 };
    cfg.temp_roots = Vec::new();
    Env { m: DocManager::with_config(Arc::new(cfg)), dir, _data: data }
}

/// 제안 하나: (문단, 옛 글, 새 글).
type Change<'a> = (&'a TextPos, &'a str, &'a str);

fn answer(changes: &[Change]) -> Arc<FakeProvider> {
    let list: Vec<_> = changes
        .iter()
        .map(|(at, find, replace)| json!({ "paragraph": ParaRef::of(at).label(), "find": find, "replace": replace, "reason": "" }))
        .collect();
    Arc::new(FakeProvider::new(FakeAnswer::Json(json!({ "changes": list, "note": "고쳤습니다." }).to_string())))
}

/// 고른 글로 짜서 보낸다.
fn ask(m: &DocManager, id: &str, from: TextPos, to: TextPos, ai: Arc<dyn AiProvider>) -> Result<SuggestResp, ErrorCode> {
    let ask = AiAsk { request: "고쳐 줘".into(), from: Some(from), to: Some(to), cells: None, bare: false, typing: false, review: false, left: None };
    match m.ai_prepare(id, ask)? {
        AiPrepared::Ready { prep_id, .. } => m.ai_send(id, &prep_id, ai),
        miss => panic!("고른 글인데 추렸다: {miss:?}"),
    }
}

impl Env {
    fn put(&self, name: &str, bytes: &[u8]) -> PathBuf {
        let p = self.dir.path().join(name);
        std::fs::write(&p, bytes).unwrap();
        p
    }

    fn open(&self, path: &Path) -> String {
        let s = self.m.open_path(path);
        let s = self.m.wait_settled(&s.doc_id, LONG).unwrap();
        assert!(matches!(s.status, DocStatus::Ready { .. }), "Ready여야 한다: {s:?}");
        s.doc_id
    }

    fn table_doc(&self, hwpx: bool) -> (String, PathBuf) {
        let bytes = if hwpx { edit_fixture_hwpx(EditFixture::Table) } else { edit_fixture(EditFixture::Table) };
        let path = self.put(if hwpx { "가.hwpx" } else { "가.hwp" }, &bytes);
        (self.open(&path), path)
    }

    /// `at`이 든 문단의 글.
    fn text(&self, id: &str, at: &TextPos) -> String {
        let (tx, rx) = channel();
        let at = off(at, 0);
        self.m
            .engine_for_test(id, move |e| {
                let paras = e.ai_paras(&at, &at).unwrap().0;
                let own = paras.into_iter().find(|p| p.at == ParaRef::of(&at)).unwrap();
                tx.send(own.text).unwrap();
            })
            .unwrap();
        rx.recv().unwrap()
    }

    /// 문단 글을 `s`로 바꾸고 `bold`(글자 범위들)를 굵게 한다.
    fn write(&self, id: &str, at: &TextPos, s: &str, bold: &[&str]) {
        let len = self.text(id, at).chars().count() as u32;
        let mut cmds = vec![
            EditCmd::DeleteRange { from: off(at, 0), to: off(at, len) },
            EditCmd::InsertText { at: off(at, 0), text: s.into() },
        ];
        for w in bold {
            let (a, b) = span(s, w);
            let props = CharProps { bold: Some(true), ..Default::default() };
            cmds.push(EditCmd::FormatChars { start: off(at, a), end: off(at, b), props });
        }
        self.m.edit(id, cmds).unwrap();
    }

    /// 굵은 글자만 남기고 나머지는 `.`으로.
    fn bolds(&self, id: &str, at: &TextPos) -> String {
        let text = self.text(id, at);
        text.chars()
            .enumerate()
            .map(|(i, c)| {
                let f = self.m.format_state(id, off(at, i as u32), off(at, i as u32 + 1)).unwrap();
                if f.chars.bold == Some(true) { c } else { '.' }
            })
            .collect()
    }

    /// `from`~`to` 문단을 통째로 골라 제안을 받는다.
    fn suggest(&self, id: &str, from: &TextPos, to: &TextPos, ai: &Arc<FakeProvider>) -> Result<SuggestResp, ErrorCode> {
        let end = off(to, self.text(id, to).chars().count() as u32);
        ask(&self.m, id, off(from, 0), end, ai.clone())
    }

    /// 화면이 하는 것처럼 뒤에서부터 한 묶음으로 넣는다.
    fn accept(&self, id: &str, r: &SuggestResp) -> Result<(), ErrorCode> {
        let cmds = r.changes.iter().rev().flat_map(|c| c.edits.iter().rev()).map(|e| EditCmd::ReplaceRange {
            start: e.start.clone(),
            end: e.end.clone(),
            text: e.text.clone(),
            expect: e.expect.clone(),
        });
        self.m.edit(id, cmds.collect()).map(drop)
    }
}

fn body(para: u32) -> TextPos {
    TextPos { section: 0, para, offset: 0, cell: vec![] }
}

fn cell(i: u32) -> TextPos {
    TextPos { section: 0, para: 1, offset: 0, cell: vec![CellStep { control: 0, cell: i, para: 0 }] }
}

fn off(at: &TextPos, offset: u32) -> TextPos {
    TextPos { offset, ..at.clone() }
}

/// `s` 안에서 `w`의 글자 범위.
fn span(s: &str, w: &str) -> (u32, u32) {
    let a = s[..s.find(w).unwrap()].chars().count() as u32;
    (a, a + w.chars().count() as u32)
}

/// `s`에서 `words`만 남기고 나머지는 `.`으로(`Env::bolds`와 견준다).
fn only(s: &str, words: &[&str]) -> String {
    let mut out: Vec<char> = vec!['.'; s.chars().count()];
    for w in words {
        let (a, b) = span(s, w);
        out.splice(a as usize..b as usize, w.chars());
    }
    out.into_iter().collect()
}

/// 통째로 바꾸라는 답이 와도 바뀌지 않은 글자의 모양은 그대로다: 본문과 칸, hwp와 hwpx.
#[test]
fn unchanged_letters_keep_their_look() {
    let env = env();
    let bold = ["기한", "장소"];
    for hwpx in [false, true] {
        let (id, _) = env.table_doc(hwpx);
        for at in [body(2), cell(1)] {
            let old = "기한: 2026. 12. 1.까지 장소: 시청";
            let new = "기한: 2027. 1. 15.(금)까지 장소: 도청 회의실";
            env.write(&id, &at, old, &bold);
            assert_eq!(env.bolds(&id, &at), only(old, &bold), "{hwpx} {at:?}");
            let r = env.suggest(&id, &at, &at, &answer(&[(&at, old, new)])).unwrap();
            env.accept(&id, &r).unwrap();
            assert_eq!((env.text(&id, &at), env.bolds(&id, &at)), (new.to_string(), only(new, &bold)), "{hwpx} {at:?}");
            // 되돌리기 한 번에 글도 모양도 돌아온다. 다시 하기도.
            env.m.undo(&id).unwrap().unwrap();
            assert_eq!((env.text(&id, &at), env.bolds(&id, &at)), (old.to_string(), only(old, &bold)), "{hwpx} {at:?}");
            env.m.redo(&id).unwrap().unwrap();
            assert_eq!((env.text(&id, &at), env.bolds(&id, &at)), (new.to_string(), only(new, &bold)), "{hwpx} {at:?}");
        }
    }
}

/// 고른 글의 취소선과 형광펜도 그대로다. 갈아 끼운 글은 그 자리 글의 꾸밈을 잇고, 꾸미지 않은 글로 번지지 않으며, 지운 글의 것은 함께
/// 사라진다. 되돌리기 한 번에 글과 꾸밈이 돌아온다.
#[test]
fn accepting_keeps_strike_and_shade() {
    const YELLOW: &str = "#ffff00";
    let env = env();
    for hwpx in [false, true] {
        let (id, _) = env.table_doc(hwpx);
        for at in [body(0), cell(3)] {
            let what = format!("hwpx={hwpx} {at:?}");
            env.write(&id, &at, "우리는 내일 지울말 그래서 남산에 간다", &[]);
            let old = env.text(&id, &at);
            let deco = |word: &str, props: CharProps| {
                let (a, b) = span(&old, word);
                env.m.edit(&id, vec![EditCmd::FormatChars { start: off(&at, a), end: off(&at, b), props }]).unwrap();
            };
            deco("내일", CharProps { shade: Some(YELLOW.into()), ..Default::default() });
            deco("지울말 ", CharProps { strike: Some(true), ..Default::default() });
            deco("남산", CharProps { strike: Some(true), shade: Some(YELLOW.into()), ..Default::default() });
            // 글자마다: 형광펜은 `=`, 취소선은 `-`, 둘 다는 `#`.
            let marks = || -> String {
                let n = env.text(&id, &at).chars().count() as u32;
                let one = |i: u32| {
                    let c = env.m.format_state(&id, off(&at, i), off(&at, i + 1)).unwrap().chars;
                    match (c.strike.unwrap(), c.shade.as_deref() == Some(YELLOW)) {
                        (false, false) => '.',
                        (false, true) => '=',
                        (true, false) => '-',
                        (true, true) => '#',
                    }
                };
                (0..n).map(one).collect()
            };
            let was = marks();
            assert_eq!(was, "....==.----....##....", "{what}");
            let new = "우리는 모레 그래서 북한산에 간다";
            let r = env.suggest(&id, &at, &at, &answer(&[(&at, &old, new)])).unwrap();
            env.accept(&id, &r).unwrap();
            assert_eq!((env.text(&id, &at).as_str(), marks().as_str()), (new, "....==.....###...."), "{what}");
            env.m.undo(&id).unwrap();
            assert_eq!((env.text(&id, &at), marks()), (old.clone(), was), "{what}: 되돌리기");
        }
    }
}

fn finds(r: &SuggestResp) -> Vec<&str> {
    r.changes.iter().map(|c| c.find.as_str()).collect()
}

/// 잠긴 문단의 제안만 빠지고 나머지는 그대로 들어간다.
#[test]
fn locked_paragraph_is_left_out() {
    let env = env();
    for (name, bytes) in [("잠김.hwp", locked_hwp_fixture()), ("잠김.hwpx", locked_hwpx_fixture())] {
        let id = env.open(&env.put(name, &bytes));
        let ai = answer(&[(&body(0), "시험", "검사"), (&body(1), "시험", "검사"), (&body(2), "시험", "검사")]);
        let r = env.suggest(&id, &body(0), &body(2), &ai).unwrap();
        assert_eq!((r.changes.len(), r.dropped), (2, 1), "{name}");
        env.accept(&id, &r).unwrap();
        let texts: Vec<_> = (0..3).map(|p| env.text(&id, &body(p))).collect();
        assert_eq!(texts, ["빛글 검사 1-1", "빛글 시험 1-2", "빛글 검사 1-3"], "{name}");
    }
}

/// 바뀌는 글자 안쪽에 각주가 있거나 새 글에 제어 글자가 있으면 그 제안만 빠진다.
#[test]
fn change_over_a_note_or_with_control_letters_is_left_out() {
    let env = env();
    for hwpx in [false, true] {
        let bytes = if hwpx { edit_fixture_hwpx(EditFixture::Footnote) } else { edit_fixture(EditFixture::Footnote) };
        let id = env.open(&env.put(if hwpx { "각주.hwpx" } else { "각주.hwp" }, &bytes));
        assert_eq!(env.text(&id, &body(1)), "각주가 있는 문단");
        let ai = answer(&[
            (&body(0), "앞", "\u{1}"),
            (&body(1), "각주가 ", "주석은"),
            (&body(1), "문단", "단락"),
            (&body(2), "뒤", "다음"),
        ]);
        let r = env.suggest(&id, &body(0), &body(2), &ai).unwrap();
        assert_eq!((finds(&r), r.dropped), (vec!["문단", "뒤"], 2), "{hwpx}");
        env.accept(&id, &r).unwrap();
        assert_eq!((env.text(&id, &body(1)), env.text(&id, &body(2))), ("각주가 있는 단락".into(), "각주 다음".into()));
        // 바뀐 글자만 넣으므로 각주를 품은 긴 구간을 통째로 적은 답도 들어간다(각주는 그대로 있다).
        let whole = answer(&[(&body(1), "각주가 있는 단락", "각주가 있는 큰 문단")]);
        let r = env.suggest(&id, &body(1), &body(1), &whole).unwrap();
        assert_eq!(r.dropped, 0);
        env.accept(&id, &r).unwrap();
        assert_eq!(env.text(&id, &body(1)), "각주가 있는 큰 문단");
        let (tx, rx) = channel();
        env.m.engine_for_test(&id, move |e| tx.send(e.core_for_test().document().sections[0].paragraphs[1].controls.len()).unwrap()).unwrap();
        assert_eq!(rx.recv().unwrap(), 1, "각주");
    }
}

/// 들어갈 것이 하나도 없으면 빈 카드를 띄우지 않고 찾지 못했다고 한다. 문서는 그대로다.
#[test]
fn nothing_left_is_not_found() {
    let env = env();
    let id = env.open(&env.put("각주.hwp", &edit_fixture(EditFixture::Footnote)));
    let ai = answer(&[(&body(1), "각주가 ", "주석은"), (&body(0), "앞", "\u{1}")]);
    assert_eq!(env.suggest(&id, &body(0), &body(1), &ai).unwrap_err(), ErrorCode::AiNotFound);
    assert_eq!(ai.calls(), 1);
}

/// 마크다운의 HTML과 코드, ODT의 풀 수 없는 목록(여기서는 스타일이 없어 기호를 모르는 것)은 원본 서식을 지키려고 잠겨 있다(한컴 문서의 잠김과
/// 다른 곳에서 안다). 풀 수 있는 목록의 글은 본문처럼 고친다.
#[test]
fn locked_pieces_of_md_and_odt_are_left_out() {
    let env = env();
    let md = "첫 문단입니다.\n\n<div>\n다\n라\n</div>\n\n```\nlet x = 1;\n```\n\n끝 문단입니다.\n";
    let id = env.open(&env.put("글.md", md.as_bytes()));
    let texts = |id: &str| {
        let (tx, rx) = channel();
        env.m.engine_for_test(id, move |e| tx.send(e.para_texts().into_iter().map(|t| t.2).collect::<Vec<_>>()).unwrap()).unwrap();
        rx.recv().unwrap()
    };
    let now = texts(&id);
    let find = |w: &str| body(now.iter().position(|t| t.contains(w)).unwrap() as u32);
    let last = body(now.len() as u32 - 1);
    let ai = answer(&[
        (&find("첫 문단"), "문단", "단락"),
        (&find("다"), "없는 글", "글"),
        (&find("라"), "라", "마"),
        (&find("let x"), "x = 1", "y = 2"),
        (&find("끝 문단"), "문단", "단락"),
    ]);
    let r = env.suggest(&id, &body(0), &last, &ai).unwrap();
    assert_eq!((r.changes.len(), r.dropped), (2, 3), "{now:?}");
    env.accept(&id, &r).unwrap();
    env.m.save_now(&id).unwrap();
    let saved = std::fs::read_to_string(env.dir.path().join("글.md")).unwrap();
    assert_eq!(saved, md.replace("첫 문단", "첫 단락").replace("끝 문단", "끝 단락"));

    let p = |t: &str| format!("<text:p text:style-name=\"Standard\">{t}</text:p>");
    let list = "<text:list><text:list-item><text:p>목록 글</text:p></text:list-item></text:list>";
    let level = "<text:list-level-style-number text:level=\"1\" style:num-suffix=\".\" style:num-format=\"1\"/>";
    let style = format!("<office:automatic-styles><text:list-style style:name=\"L1\">{level}</text:list-style></office:automatic-styles>");
    let open = |t: &str| format!("<text:list text:style-name=\"L1\"><text:list-item>{}</text:list-item></text:list>", p(t));
    let mixed = "앞 글 <text:span text:style-name=\"T1\">굵은 글</text:span> 뒤 글";
    let whole = odt_content_xml(&(p("첫 문단입니다.") + list + &p(mixed) + &open("할 일 하나"))).replace("<office:automatic-styles/>", &style);
    let odt = make_odt_with_content(&whole);
    let id = env.open(&env.put("글.odt", &odt));
    assert_eq!(texts(&id), ["첫 문단입니다.", "목록 글", "앞 글 굵은 글 뒤 글", "할 일 하나"]);
    let ai = answer(&[
        (&body(0), "문단", "단락"),
        (&body(1), "글", "말"),
        (&body(2), "앞 글", "앞 말"),
        // 서식이 바뀌는 자리를 걸친 고침도 원문에 적는다. 달라진 글자만 바뀌고 "뒤"는 제 모양 그대로다.
        (&body(2), "굵은 글 뒤", "굵은글뒤"),
        (&body(3), "하나", "둘"),
    ]);
    let r = env.suggest(&id, &body(0), &body(3), &ai).unwrap();
    assert_eq!((finds(&r), r.dropped), (vec!["문단", "앞 글", "굵은 글 뒤", "하나"], 1));
    env.accept(&id, &r).unwrap();
    assert_eq!(texts(&id), ["첫 단락입니다.", "목록 글", "앞 말 굵은글뒤 글", "할 일 둘"]);
    env.m.save_now(&id).unwrap();
    let xml = || {
        let bytes = std::fs::read(env.dir.path().join("글.odt")).unwrap();
        let mut zip = zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();
        let mut s = String::new();
        std::io::Read::read_to_string(&mut zip.by_name("content.xml").unwrap(), &mut s).unwrap();
        s
    };
    let was = whole;
    let want = was.replace("할 일 하나", "할 일 둘").replace("첫 문단", "첫 단락").replace("앞 글 ", "앞 말 ").replace("굵은 글</text:span> 뒤 글", "굵은글</text:span>뒤 글");
    assert_eq!(xml(), want);
    env.m.undo(&id).unwrap().unwrap();
    env.m.save_now(&id).unwrap();
    assert_eq!(xml(), was, "되돌리면 받은 글");
    // 서식 하나를 사이에 둔 둘도 함께 받아들인다.
    let ai = answer(&[(&body(2), "앞 글", "앞 말"), (&body(2), "뒤 글", "뒤 말")]);
    let r = env.suggest(&id, &body(2), &body(2), &ai).unwrap();
    assert_eq!((finds(&r), r.dropped), (vec!["앞 글", "뒤 글"], 0));
    env.accept(&id, &r).unwrap();
    env.m.save_now(&id).unwrap();
    assert_eq!(xml(), was.replace("앞 글 ", "앞 말 ").replace(" 뒤 글", " 뒤 말"));
}

/// 답을 기다리는 동안 한글을 치고 있었으면 제안을 버린다. 치던 글자는 그대로 있다.
#[test]
fn letters_being_composed_are_kept_when_the_answer_comes() {
    let env = env();
    let (id, _) = env.table_doc(false);
    let ai = Arc::new(Typing { inner: answer(&[(&body(2), "뒤", "다음")]), then: Mutex::new(None) });
    let m = Arc::new(env.m);
    let (m2, id2) = (m.clone(), id.clone());
    *ai.then.lock().unwrap() = Some(Box::new(move || {
        m2.compose(&id2, off(&body(0), 1), "하".into()).unwrap();
    }));
    let r = ask(&m, &id, body(2), off(&body(2), 6), ai);
    assert_eq!(r.unwrap_err(), ErrorCode::AiStale);
    let (tx, rx) = channel();
    m.engine_for_test(&id, move |e| tx.send((e.is_composing(), e.para_texts()[0].2.clone())).unwrap()).unwrap();
    assert_eq!(rx.recv().unwrap(), (true, "표하 앞 문단".into()));
}

/// 답을 내기 직전에 `then`을 한 번 하는 제공자.
struct Typing {
    inner: Arc<FakeProvider>,
    then: Mutex<Option<Box<dyn FnOnce() + Send>>>,
}

impl AiProvider for Typing {
    fn send(&self, ready: &Ready) -> Result<SuggestResp, ErrorCode> {
        if let Some(f) = self.then.lock().unwrap().take() {
            f();
        }
        self.inner.send(ready)
    }

    fn summarize(&self, req: &SummaryReq) -> Result<SummaryResp, ErrorCode> {
        self.inner.summarize(req)
    }

    fn check_key(&self) -> Result<KeyCheck, ErrorCode> {
        self.inner.check_key()
    }
}

/// 고른 글에 섞인 잠긴 문단은 보내지 않는다.
#[test]
fn a_locked_paragraph_in_the_selection_is_not_sent() {
    let env = env();
    for (name, bytes) in [("잠김.hwp", locked_hwp_fixture()), ("잠김.hwpx", locked_hwpx_fixture())] {
        let id = env.open(&env.put(name, &bytes));
        let ai = answer(&[(&body(0), "시험", "검사")]);
        env.suggest(&id, &body(0), &body(2), &ai).unwrap();
        let sent = ai.last_user().unwrap();
        for line in [
            "<p id=\"p0.0\" role=\"target\">빛글 시험 1-1</p>",
            "<p id=\"p0.2\" role=\"target\">빛글 시험 1-3</p>",
            "<p id=\"p0.3\" role=\"context\">빛글 시험 1-4</p>",
            "<selection>빛글 시험 1-1\n빛글 시험 1-3</selection>",
        ] {
            assert!(sent.contains(line), "{name}: {line}\n{sent}");
        }
        assert!(!sent.contains("빛글 시험 1-2"), "{name}: {sent}");
    }
}

/// 고른 곳이 모두 잠겼으면 보내지 않는다: 한컴 문서의 잠긴 문단, 마크다운의 표와 코드, ODT의 목록.
#[test]
fn nothing_is_sent_when_the_whole_selection_is_locked() {
    let env = env();
    let md = "첫 문단입니다.\n\n<div>\n가\n</div>\n\n```\nlet x = 1;\n```\n";
    let odt = "<text:p text:style-name=\"Standard\">첫 문단입니다.</text:p><text:list><text:list-item><text:p>목록 글</text:p></text:list-item></text:list>";
    for (name, bytes, from, to) in [
        ("잠김.hwp", locked_hwp_fixture(), 1, 1),
        ("잠김.hwpx", locked_hwpx_fixture(), 1, 1),
        ("글.md", md.as_bytes().to_vec(), 1, 2),
        ("글.odt", make_odt_with_content(&odt_content_xml(odt)), 1, 1),
    ] {
        let id = env.open(&env.put(name, &bytes));
        let ai = answer(&[]);
        assert_eq!(env.suggest(&id, &body(from), &body(to), &ai).unwrap_err(), ErrorCode::PartLocked, "{name}");
        assert_eq!(ai.calls(), 0, "{name}");
        // 앞 문단에서 넘어온 빈 선택(문단 끝에서 시작)은 고칠 글이 아니다.
        let end = off(&body(0), env.text(&id, &body(0)).chars().count() as u32);
        let r = ask(&env.m, &id, end, off(&body(to), 1), ai.clone());
        assert_eq!((r.unwrap_err(), ai.calls()), (ErrorCode::PartLocked, 0), "{name}");
    }
}

/// 원본을 지킬 기준을 만들 수 없는 문서는 보내기 전에 보기만으로 바꾸고, 화면이 그것을 안다.
#[test]
fn nothing_is_sent_from_a_document_that_cannot_be_kept() {
    let env = env();
    let id = env.open(&env.put("모두 잠김.hwpx", &all_locked_hwpx_fixture()));
    let editable = || match env.m.status(&id).unwrap().status {
        DocStatus::Ready { editable, .. } => editable.editable,
        other => panic!("{other:?}"),
    };
    assert!(editable(), "아직 모른다");
    let ai = answer(&[]);
    assert_eq!(env.suggest(&id, &body(0), &body(0), &ai).unwrap_err(), ErrorCode::NotEditable);
    assert_eq!(ai.calls(), 0);
    assert!(!editable());
}

/// 치다 만 한글이 문서에 임시로 들어 있으면 치우고 읽는다. 그 수정 번호로 견주므로 제안은 버려지지 않는다.
#[test]
fn half_typed_letter_is_not_sent() {
    let env = env();
    let (id, _) = env.table_doc(false);
    env.m.compose(&id, off(&body(2), 1), "하".into()).unwrap();
    let ai = answer(&[(&body(2), "뒤 문단", "뒤 단락")]);
    let r = ask(&env.m, &id, body(2), off(&body(2), 6), ai.clone()).unwrap();
    let sent = ai.last_user().unwrap();
    assert!(sent.contains(">표 뒤 문단</p>"), "{sent}");
    env.accept(&id, &r).unwrap();
    assert_eq!(env.text(&id, &body(2)), "표 뒤 단락");
}

/// AI가 고칠 것이 없다고 답했으면 그 까닭을 그대로 준다. 찾지 못한 것과 다르다.
#[test]
fn the_reason_for_an_empty_answer_is_kept() {
    let env = env();
    let (id, _) = env.table_doc(false);
    let empty = |note: &str| Arc::new(FakeProvider::new(FakeAnswer::Json(json!({ "changes": [], "note": note }).to_string())));
    let r = env.suggest(&id, &body(0), &body(0), &empty("이미 바른 문장입니다.")).unwrap();
    assert_eq!((r.changes.len(), r.note.as_str(), r.dropped), (0, "이미 바른 문장입니다.", 0));
    // 냈지만 문서에 없는 글이면 찾지 못한 것이다.
    let wrong = answer(&[(&body(0), "문서에 없는 글", "글")]);
    assert_eq!(env.suggest(&id, &body(0), &body(0), &wrong).unwrap_err(), ErrorCode::AiNotFound);
}

/// 본문 문단의 글 모두.
fn texts(env: &Env, id: &str) -> Vec<String> {
    let (tx, rx) = channel();
    env.m.engine_for_test(id, move |e| tx.send(e.para_texts().into_iter().map(|t| t.2).collect()).unwrap()).unwrap();
    rx.recv().unwrap()
}

/// 글을 치고 여러 곳을 반영했다. Ctrl+Z 한 번이면 반영만 사라지고 친 글은 모양까지 남는다. 저장하고 다시 열면 글도 모양도 그대로이고
/// 고치지 않은 문단은 받은 그대로다. 모두 되돌려 저장하면 받은 파일과 바이트까지 같다.
#[test]
fn accepted_changes_undo_at_once_and_survive_saving() {
    let env = env();
    let bold = ["기한", "장소"];
    let old = "기한: 2026. 12. 1.까지 장소: 시청";
    let new = "기한: 2027. 1. 15.(금)까지 장소: 도청 회의실";
    for hwpx in [false, true] {
        let (id, path) = env.table_doc(hwpx);
        let received = std::fs::read(&path).unwrap();
        let first = texts(&env, &id);
        let (a, b) = (body(0), body(2));
        env.write(&id, &a, old, &bold);
        env.write(&id, &b, old, &bold);
        let look = |id: &str| [&a, &b].map(|at| (env.text(id, at), env.bolds(id, at)));
        let [before, after] = [old, new].map(|s| (s.to_string(), only(s, &bold)));
        let r = env.suggest(&id, &a, &b, &answer(&[(&a, old, new), (&b, old, new)])).unwrap();
        assert_eq!((r.changes.len(), r.dropped), (2, 0), "{hwpx}");
        env.accept(&id, &r).unwrap();
        assert_eq!(look(&id), [after.clone(), after.clone()], "{hwpx}");
        env.m.undo(&id).unwrap().unwrap();
        assert_eq!(look(&id), [before.clone(), before.clone()], "{hwpx}: 친 글은 남는다");
        env.m.redo(&id).unwrap().unwrap();

        assert_eq!(env.m.save_now(&id).unwrap(), SaveState::Saved, "{hwpx}");
        let copy = env.put(if hwpx { "다시.hwpx" } else { "다시.hwp" }, &std::fs::read(&path).unwrap());
        let again = env.open(&copy);
        assert_eq!(look(&again), [after.clone(), after.clone()], "{hwpx}: 다시 연 문서");
        let kept = |t: Vec<String>| t.into_iter().enumerate().filter(|(i, _)| ![0, 2].contains(i)).collect::<Vec<_>>();
        assert_eq!(kept(texts(&env, &again)), kept(first.clone()), "{hwpx}: 고치지 않은 문단");
        for i in 0..4 {
            assert_eq!(env.text(&again, &cell(i)), env.text(&id, &cell(i)), "{hwpx}: 칸 {i}");
        }

        while env.m.undo(&id).unwrap().is_some() {}
        assert_eq!(texts(&env, &id), first, "{hwpx}");
        env.m.save_now(&id).unwrap();
        assert!(std::fs::read(&path).unwrap() == received, "{hwpx}: 모두 되돌리면 받은 파일 그대로");
    }
}
