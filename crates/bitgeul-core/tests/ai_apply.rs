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
use bitgeul_core::ai::{AiProvider, ParaRef, SuggestReq, SuggestResp, SummaryReq, SummaryResp};
use bitgeul_core::clock::ManualClock;
use bitgeul_core::config::{CoreConfig, SaveTiming};
use bitgeul_core::protocol::{CellStep, CharProps, DocStatus, EditCmd, ErrorCode, TextPos};
use bitgeul_core::session::DocManager;
use bitgeul_core::testkit::{
    edit_fixture, edit_fixture_hwpx, locked_hwp_fixture, locked_hwpx_fixture, make_odt_with_content, odt_content_xml, EditFixture,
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
        self.m.ai_suggest(id, off(from, 0), end, "고쳐 줘".into(), ai.clone())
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

/// 마크다운의 표와 코드, ODT의 목록은 원본 서식을 지키려고 잠겨 있다(한컴 문서의 잠김과 다른 곳에서 안다).
#[test]
fn locked_pieces_of_md_and_odt_are_left_out() {
    let env = env();
    let md = "첫 문단입니다.\n\n| 가 | 나 |\n| --- | --- |\n| 다 | 라 |\n\n```\nlet x = 1;\n```\n\n끝 문단입니다.\n";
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
    let mixed = "앞 글 <text:span text:style-name=\"T1\">굵은 글</text:span> 뒤 글";
    let odt = make_odt_with_content(&odt_content_xml(&(p("첫 문단입니다.") + list + &p(mixed))));
    let id = env.open(&env.put("글.odt", &odt));
    assert_eq!(texts(&id), ["첫 문단입니다.", "목록 글", "앞 글 굵은 글 뒤 글"]);
    let ai = answer(&[
        (&body(0), "문단", "단락"),
        (&body(1), "글", "말"),
        (&body(2), "앞 글", "앞 말"),
        // 서식이 바뀌는 자리를 걸친 고침은 원문에 적을 수 없다.
        (&body(2), "굵은 글 뒤", "굵은글뒤"),
    ]);
    let r = env.suggest(&id, &body(0), &body(2), &ai).unwrap();
    assert_eq!((finds(&r), r.dropped), (vec!["문단", "앞 글"], 2));
    env.accept(&id, &r).unwrap();
    assert_eq!(texts(&id), ["첫 단락입니다.", "목록 글", "앞 말 굵은 글 뒤 글"]);
    env.m.save_now(&id).unwrap();
    env.m.undo(&id).unwrap().unwrap();
    // 따로는 되지만 함께는 원문에 적을 수 없는 둘(서식 하나를 사이에 두었다): 앞의 것만 남는다.
    let ai = answer(&[(&body(2), "앞 글", "앞 말"), (&body(2), "뒤 글", "뒤 말")]);
    let r = env.suggest(&id, &body(2), &body(2), &ai).unwrap();
    assert_eq!((finds(&r), r.dropped), (vec!["앞 글"], 1));
    env.accept(&id, &r).unwrap();
    env.m.undo(&id).unwrap().unwrap();
    let ai = answer(&[(&body(2), "뒤 글", "뒤 말")]);
    let r = env.suggest(&id, &body(2), &body(2), &ai).unwrap();
    assert_eq!((finds(&r), r.dropped), (vec!["뒤 글"], 0));
    env.accept(&id, &r).unwrap();
    assert_eq!(texts(&id)[2], "앞 글 굵은 글 뒤 말");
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
    let r = m.ai_suggest(&id, body(2), off(&body(2), 6), "고쳐 줘".into(), ai);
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
    fn suggest(&self, req: &SuggestReq) -> Result<SuggestResp, ErrorCode> {
        if let Some(f) = self.then.lock().unwrap().take() {
            f();
        }
        self.inner.suggest(req)
    }

    fn summarize(&self, req: &SummaryReq) -> Result<SummaryResp, ErrorCode> {
        self.inner.summarize(req)
    }
}
