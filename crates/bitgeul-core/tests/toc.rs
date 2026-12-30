//! 차례 만들기와 새로 고치기(`MakeToc`): 줄마다의 제목과 쪽 번호가 다시 연 문서에서도 맞는지, 되돌리면 받은 파일과 바이트까지 같은지.
//! `cargo test -p bitgeul-core --all-features --test toc`
#![cfg(feature = "testkit")]

use bitgeul_core::engine::DocEngine;
use bitgeul_core::protocol::{CellStep, EditCmd, EditResult, ErrorCode, TextPos};
use bitgeul_core::testkit::{edit_fixture, hwp_fixture, hwpx_fixture, marked, svgs, EditFixture};

fn at(para: u32, offset: u32) -> TextPos {
    TextPos { section: 0, para, offset, cell: vec![] }
}

fn make(para: u32, offset: u32, depth: Option<u8>) -> EditCmd {
    EditCmd::MakeToc { at: at(para, offset), depth, refresh: false }
}

fn refresh(para: u32) -> EditCmd {
    EditCmd::MakeToc { at: at(para, 0), depth: None, refresh: true }
}

fn run(e: &mut DocEngine, cmd: EditCmd) -> EditResult {
    e.apply(std::slice::from_ref(&cmd), marked::NOW).unwrap_or_else(|x| panic!("{cmd:?}: {x:?}"))
}

fn style(e: &mut DocEngine, para: u32, name: &str) {
    let id = e.catalog().unwrap().styles.iter().find(|s| s.name == name).unwrap_or_else(|| panic!("{name} 스타일")).id;
    run(e, EditCmd::ApplyStyle { start: at(para, 0), end: at(para, 1), style: id });
}

fn plain(hwpx: bool, pages: u32) -> Vec<u8> {
    if hwpx { hwpx_fixture(pages) } else { hwp_fixture(pages) }
}

/// 쪽마다 열 문단인 `pages`쪽 문서의 `heads` 문단에 개요 스타일을 입혀 저장한 것.
fn received(hwpx: bool, pages: u32, heads: &[(u32, &str)]) -> Vec<u8> {
    let mut e = DocEngine::open(&plain(hwpx, pages)).unwrap();
    heads.iter().for_each(|(p, name)| style(&mut e, *p, name));
    marked::save(&mut e).unwrap()
}

fn texts(e: &DocEngine) -> Vec<String> {
    e.core_for_test().document().sections[0].paragraphs.iter().map(|p| p.text.clone()).collect()
}

/// 차례의 줄들: (제목 글, 쪽 번호).
fn lines(e: &DocEngine) -> Vec<(String, u32)> {
    texts(e).iter().filter_map(|t| t.rsplit_once('\t')).map(|(t, p)| (t.to_owned(), p.parse().unwrap())).collect()
}

/// 줄마다의 쪽 번호가 그 제목이 놓인 쪽의 것인가.
fn pages_are_right(e: &mut DocEngine, what: &str) {
    let all = texts(e);
    for (title, page) in lines(e) {
        let para = all.iter().position(|t| !t.contains('\t') && title.ends_with(t.trim()) && !t.trim().is_empty()).unwrap_or_else(|| panic!("{what}: {title}"));
        let on = e.caret_rect(&at(para as u32, 0)).unwrap().unwrap().page;
        assert_eq!(e.pages()[on as usize].page_number, page, "{what}: {title}");
    }
}

fn same_after_saving(e: &mut DocEngine, what: &str) -> DocEngine {
    let before = svgs(e);
    let saved = marked::save(e).unwrap_or_else(|x| panic!("{what}: {x}"));
    let mut again = DocEngine::open(&saved).unwrap();
    let after = svgs(&mut again);
    if let Some(p) = (0..before.len().max(after.len())).find(|p| before.get(*p) != after.get(*p)) {
        let _ = std::fs::write("/tmp/toc_before.svg", before.get(p).cloned().unwrap_or_default());
        let _ = std::fs::write("/tmp/toc_after.svg", after.get(p).cloned().unwrap_or_default());
        panic!("{what}: {p}쪽 그림이 다름({}쪽 → {}쪽)", before.len(), after.len());
    }
    again
}

const HEADS: [(u32, &str); 5] = [(1, "개요 1"), (5, "개요 2"), (12, "개요 1"), (13, "개요 3"), (31, "개요 4")];

/// 문서 처음, 문단 가운데와 끝에 넣는다. 수준 3까지만 담고 점선과 쪽 번호가 보인다.
#[test]
fn a_toc_is_made_saved_and_undone() {
    for hwpx in [false, true] {
        let bytes = received(hwpx, 4, &HEADS);
        for (name, para, offset, first) in [("처음", 0, 0, 0), ("가운데", 0, 3, 1), ("끝", 3, 9, 4)] {
            let what = format!("hwpx {hwpx} {name}");
            let mut e = DocEngine::open(&bytes).unwrap();
            let (start, had) = (svgs(&mut e), texts(&e));
            let r = run(&mut e, make(para, offset, None));
            assert_eq!((r.caret.pos, r.skipped), (at(first + 4, 0), 0), "{what}");
            let got = lines(&e);
            assert_eq!(got.len(), 4, "{what}: {got:?}");
            assert!(got.iter().zip(["1-2", "1-6", "2-3", "2-4"]).all(|((t, _), w)| t.ends_with(w)), "{what}: {got:?}");
            pages_are_right(&mut e, &what);
            let screen = svgs(&mut e).concat();
            assert!(screen.matches("<circle").count() > 100 || screen.contains("stroke-linecap=\"round\""), "{what}: 점선이 없음");
            let mut again = same_after_saving(&mut e, &what);
            assert_eq!(lines(&again), got);
            pages_are_right(&mut again, &what);
            // 한 번에 되돌아간다.
            e.undo(marked::NOW).unwrap().unwrap();
            assert_eq!((svgs(&mut e), texts(&e)), (start, had), "{what}: 되돌린 화면");
            assert!(marked::save(&mut e).unwrap() == bytes, "{what}: 되돌린 바이트");
            assert!(e.undo(marked::NOW).unwrap().is_none(), "{what}");
            e.redo(marked::NOW).unwrap().unwrap();
            assert_eq!(lines(&e), got, "{what}: 다시 하기");
            same_after_saving(&mut e, &format!("{what} 다시 하기"));
        }
    }
}

/// 차례가 길어 뒤 쪽이 밀려도 밀린 뒤의 쪽 번호다. 수준을 고를 수 있다.
#[test]
fn page_numbers_count_the_toc_itself() {
    let heads: Vec<(u32, &str)> = (0..60).map(|p| (p, if p % 10 == 0 { "개요 1" } else { "개요 5" })).collect();
    for hwpx in [false, true] {
        let mut e = DocEngine::open(&received(hwpx, 6, &heads)).unwrap();
        let before = e.page_count();
        run(&mut e, make(0, 0, Some(5)));
        assert_eq!(lines(&e).len(), 60);
        assert!(e.page_count() > before, "차례가 쪽을 밀지 않음");
        pages_are_right(&mut e, &format!("hwpx {hwpx}"));
        same_after_saving(&mut e, &format!("hwpx {hwpx}"));
        e.undo(marked::NOW).unwrap().unwrap();
        run(&mut e, make(0, 0, Some(1)));
        assert_eq!(lines(&e).len(), 6);
        pages_are_right(&mut e, &format!("hwpx {hwpx} 수준 1"));
    }
}

/// 새로 고치기: 제목이 그대로면 쪽 번호만, 달라졌으면 줄을 다시 짓는다. 커서는 있던 글자리에 남는다.
#[test]
fn a_toc_is_refreshed() {
    for hwpx in [false, true] {
        let what = format!("hwpx {hwpx}");
        let mut e = DocEngine::open(&received(hwpx, 4, &HEADS)).unwrap();
        run(&mut e, make(0, 0, None));
        // 저장해 다시 연 문서에서도 알아본다.
        let mut e = DocEngine::open(&marked::save(&mut e).unwrap()).unwrap();
        let old = lines(&e);
        let rev = e.revision();
        let r = run(&mut e, refresh(20));
        assert_eq!((e.revision(), r.caret.pos), (rev, at(20, 0)), "{what}: 고칠 것이 없음");
        // 첫 제목 앞에서 쪽을 나누면 모두 한 쪽씩 밀린다. 줄의 모양은 그대로다.
        run(&mut e, EditCmd::PageBreak { at: at(5, 0), on: true });
        run(&mut e, EditCmd::FormatChars { start: at(1, 0), end: at(1, 2), props: bitgeul_core::protocol::CharProps { bold: Some(true), ..Default::default() } });
        let shape = |e: &DocEngine| format!("{:?}", e.core_for_test().document().sections[0].paragraphs[1].char_shapes);
        let had = shape(&e);
        let r = run(&mut e, refresh(20));
        assert_eq!(r.caret.pos, at(20, 0), "{what}");
        assert_eq!(lines(&e), old.iter().map(|(t, p)| (t.clone(), p + 1)).collect::<Vec<_>>(), "{what}");
        assert_eq!(shape(&e), had, "{what}: 줄의 모양");
        pages_are_right(&mut e, &what);
        same_after_saving(&mut e, &what);
        // 제목이 하나 늘었다. 커서가 차례 뒤면 한 줄 밀린다.
        style(&mut e, 14, "개요 2");
        let r = run(&mut e, refresh(20));
        assert_eq!((r.caret.pos, lines(&e).len()), (at(21, 0), 5), "{what}");
        pages_are_right(&mut e, &format!("{what} 는 뒤"));
        same_after_saving(&mut e, &format!("{what} 는 뒤"));
        // 차례 안에서 다시 만들면 새로 넣지 않고 그 차례를 고친다.
        run(&mut e, make(2, 1, Some(1)));
        assert_eq!(lines(&e).len(), 2, "{what}");
        same_after_saving(&mut e, &format!("{what} 수준 1"));
    }
}

#[test]
fn what_cannot_be_done_is_refused_and_leaves_the_document() {
    for hwpx in [false, true] {
        let mut e = DocEngine::open(&plain(hwpx, 2)).unwrap();
        let mut code = |cmd: EditCmd| (e.apply(&[cmd], marked::NOW).unwrap_err().code, e.revision());
        assert_eq!(code(make(0, 0, None)), (ErrorCode::NoHeadings, 0));
        assert_eq!(code(refresh(0)), (ErrorCode::NoToc, 0));
        assert_eq!(code(make(0, 0, Some(8))), (ErrorCode::BadArgs, 0));
        let cell = TextPos { cell: vec![CellStep { control: 0, cell: 0, para: 0 }], ..at(1, 0) };
        let mut t = DocEngine::open(&edit_fixture(EditFixture::Table)).unwrap();
        let cmd = EditCmd::MakeToc { at: cell, depth: None, refresh: false };
        assert_eq!(t.apply(&[cmd], marked::NOW).unwrap_err().code, ErrorCode::NotEditable);
    }
}

/// 개요가 아닌 줄(손으로 꾸민 제목)도 같은 글의 문단이 문서에 있으면 새로 고칠 때 남고, 쪽 번호도 맞는다. 없어진 제목의 줄만 빠진다.
#[test]
fn titles_that_are_not_outlines_stay_in_a_refreshed_toc() {
    for hwpx in [false, true] {
        let mut e = DocEngine::open(&received(hwpx, 3, &[(1, "개요 1"), (4, "개요 1"), (6, "개요 1")])).unwrap();
        run(&mut e, make(0, 0, None));
        let made = lines(&e);
        assert_eq!(made.len(), 3);
        // 가운데 제목을 바탕글로 돌리고, 끝 제목은 다른 글로 바꾼다.
        let find = |e: &DocEngine, t: &str| texts(e).iter().rposition(|x| !x.is_empty() && !x.contains('\t') && t.ends_with(x.as_str())).unwrap() as u32;
        let (mid, last) = (find(&e, &made[1].0), find(&e, &made[2].0));
        style(&mut e, mid, "바탕글");
        let old = texts(&e)[last as usize].clone();
        let bare = texts(&e)[mid as usize].clone();
        run(&mut e, EditCmd::ReplaceRange { start: at(last, 0), end: at(last, old.chars().count() as u32), text: "바뀐 제목".into(), expect: old.clone() });
        run(&mut e, refresh(last));
        let now: Vec<String> = lines(&e).into_iter().map(|l| l.0).collect();
        assert_eq!(now, [made[0].0.clone(), bare, "2. 바뀐 제목".into()], "hwpx {hwpx}");
        // 줄 없이 받은 hwpx 문단의 글을 바꾸면 그 줄이 다시 열 때 1px 안에서 움직인다. 차례와 쪽만 견준다.
        let mut again = if !hwpx { same_after_saving(&mut e, "손으로 꾸민 제목") } else { DocEngine::open(&marked::save(&mut e).unwrap()).unwrap() };
        assert_eq!(lines(&again), lines(&e));
        pages_are_right(&mut again, "손으로 꾸민 제목");
    }
}

/// 표 칸에서 새로 고쳐도 커서는 그 칸에 남는다.
#[test]
fn refreshing_from_a_cell_keeps_the_caret_there() {
    let mut e = DocEngine::open(&edit_fixture(EditFixture::Table)).unwrap();
    style(&mut e, 0, "개요 1");
    run(&mut e, make(0, 0, None));
    let table = texts(&e).len() as u32;
    let table = (0..table).find(|p| !e.core_for_test().document().sections[0].paragraphs[*p as usize].controls.iter().all(|c| !matches!(c, rhwp::model::control::Control::Table(_)))).unwrap();
    // 제목을 하나 늘린다.
    let end = texts(&e).len() as u32 - 1;
    run(&mut e, EditCmd::InsertText { at: at(end, 0), text: "덧붙임".into() });
    style(&mut e, end, "개요 1");
    let cell = |para: u32| TextPos { cell: vec![CellStep { control: 0, cell: 0, para: 0 }], ..at(para, 1) };
    let r = run(&mut e, EditCmd::MakeToc { at: cell(table), depth: None, refresh: true });
    assert_eq!(r.caret.pos, cell(table + 1));
    let bad = TextPos { cell: vec![CellStep { control: 9, cell: 0, para: 0 }], ..at(0, 0) };
    assert_eq!(e.apply(&[EditCmd::MakeToc { at: bad, depth: None, refresh: true }], marked::NOW).unwrap_err().code, ErrorCode::BadPosition);
}
