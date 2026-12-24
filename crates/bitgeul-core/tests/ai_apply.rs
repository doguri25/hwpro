//! AI 제안을 받아 문서에 넣기까지: 바뀐 글자만 바뀌는지, 들어갈 수 있는 것만 오는지, 되돌리기와 저장.
//! 제공자는 정해 둔 답을 내는 가짜뿐이다(소켓 없음). `cargo test -p bitgeul-core --all-features --test ai_apply`
//!
//! 시계는 `ManualClock`이라 자동 저장은 돌지 않는다. 저장은 `save_now`(강제)로만 한다.
#![cfg(feature = "testkit")]

use std::path::{Path, PathBuf};
use std::sync::mpsc::channel;
use std::sync::Arc;
use std::time::Duration;

use bitgeul_core::ai::fake::{FakeAnswer, FakeProvider};
use bitgeul_core::ai::{ParaRef, SuggestResp};
use bitgeul_core::clock::ManualClock;
use bitgeul_core::config::{CoreConfig, SaveTiming};
use bitgeul_core::protocol::{CellStep, CharProps, DocStatus, EditCmd, ErrorCode, TextPos};
use bitgeul_core::session::DocManager;
use bitgeul_core::testkit::{edit_fixture, edit_fixture_hwpx, EditFixture};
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
