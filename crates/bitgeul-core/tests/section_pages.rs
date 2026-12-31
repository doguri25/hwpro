//! 앞 구역의 쪽이 늘거나 줄면 뒤 구역의 쪽 번호도 따라간다. rhwp는 고친 구역만 쪽을 다시 나누어 뒤 구역에는 옛 번호가 남는다.
//! `cargo test -p bitgeul-core --all-features --test section_pages`
#![cfg(feature = "testkit")]

use bitgeul_core::engine::DocEngine;
use bitgeul_core::protocol::{EditCmd, EditResult, TextPos};
use bitgeul_core::testkit::{edit_fixture, marked, EditFixture};
use rhwp::DocumentCore;

fn at(section: u32, para: u32, offset: u32) -> TextPos {
    TextPos { section, para, offset, cell: vec![] }
}

fn run(e: &mut DocEngine, cmds: &[EditCmd]) -> EditResult {
    e.apply(cmds, marked::NOW).unwrap_or_else(|x| panic!("{cmds:?}: {x:?}"))
}

/// 저마다 새 쪽에서 시작하는 구역 셋. 구역마다 문단은 둘, 하나, 하나.
fn three(hwpx: bool) -> Vec<u8> {
    let mut doc = DocumentCore::from_bytes(&edit_fixture(EditFixture::TwoSections)).unwrap();
    doc.split_section_native(1, 1, 0).unwrap();
    if hwpx { doc.export_hwpx_native() } else { doc.export_hwp_native() }.unwrap()
}

/// `n`개의 문단을 더하는 명령들. 구역 `section`의 첫 문단 끝에서 나눈다.
fn grow(e: &DocEngine, section: u32, n: u32) -> Vec<EditCmd> {
    let len = e.core_for_test().document().sections[section as usize].paragraphs[0].text.chars().count() as u32;
    (0..n).map(|_| EditCmd::SplitParagraph { at: at(section, 0, len) }).collect()
}

fn numbers(e: &DocEngine) -> Vec<u32> {
    e.pages().iter().map(|p| p.page_number).collect()
}

/// 화면의 쪽 번호가 1부터 이어지고, 저장해 다시 연 것과 같은가.
fn runs_on(e: &mut DocEngine, pages: u32, what: &str) {
    assert_eq!(numbers(e), (1..=pages).collect::<Vec<_>>(), "{what}: 화면");
    let saved = DocEngine::open(&marked::save(e).unwrap()).unwrap();
    assert_eq!(numbers(e), numbers(&saved), "{what}: 저장본");
}

#[test]
fn numbers_run_on_when_an_earlier_section_grows() {
    for hwpx in [false, true] {
        let bytes = three(hwpx);
        let mut e = DocEngine::open(&bytes).unwrap();
        let what = if hwpx { "hwpx" } else { "hwp" };
        runs_on(&mut e, 3, what);
        let cmds = grow(&e, 0, 50);
        run(&mut e, &cmds);
        runs_on(&mut e, 4, &format!("{what} 첫 구역"));
        let cmds = grow(&e, 1, 110);
        run(&mut e, &cmds);
        runs_on(&mut e, 6, &format!("{what} 둘째 구역"));
        e.undo(marked::NOW).unwrap().unwrap();
        runs_on(&mut e, 4, &format!("{what} 되돌리기"));
        e.undo(marked::NOW).unwrap().unwrap();
        runs_on(&mut e, 3, &format!("{what} 모두 되돌리기"));
        assert_eq!(marked::save(&mut e).unwrap(), bytes, "{what}: 되돌리면 받은 그대로");
        e.redo(marked::NOW).unwrap().unwrap();
        e.redo(marked::NOW).unwrap().unwrap();
        runs_on(&mut e, 6, &format!("{what} 다시 하기"));
    }
}

/// 뒤 구역은 손대지 않았으므로 저장본에 받은 바이트 그대로 적힌다.
#[test]
fn a_later_section_keeps_its_bytes() {
    let mut e = DocEngine::open(&three(false)).unwrap();
    let raw = |e: &DocEngine| e.core_for_test().document().sections.iter().map(|s| s.raw_stream.clone()).collect::<Vec<_>>();
    let was = raw(&e);
    let cmds = grow(&e, 0, 50);
    run(&mut e, &cmds);
    let now = raw(&e);
    assert!(was[1].is_some() && was[2].is_some(), "시험 준비");
    assert_eq!(was[1..], now[1..]);
}

/// 뒤 구역의 제목을 적은 차례도 새 번호를 쓴다. 차례가 들어가며 앞 구역의 쪽이 늘 때도 그렇다.
#[test]
fn a_contents_list_uses_the_new_numbers() {
    for hwpx in [false, true] {
        for lines in [30, 50] {
            let mut e = DocEngine::open(&three(hwpx)).unwrap();
            let id = e.catalog().unwrap().styles.iter().find(|s| s.name == "개요 1").unwrap().id;
            for s in 0..3 {
                run(&mut e, &[EditCmd::ApplyStyle { start: at(s, 0, 0), end: at(s, 0, 1), style: id }]);
            }
            let cmds = grow(&e, 0, lines);
            run(&mut e, &cmds);
            run(&mut e, &[EditCmd::MakeToc { at: at(0, 1, 0), depth: None, refresh: false }]);
            let text = |e: &DocEngine| e.core_for_test().document().sections[0].paragraphs.iter().map(|p| p.text.clone()).collect::<Vec<_>>();
            let toc: Vec<u32> = text(&e).iter().filter_map(|t| t.rsplit_once('\t')?.1.parse().ok()).collect();
            let on: Vec<u32> = (0..3).map(|s| e.caret_rect(&at(s, 0, 0)).unwrap().unwrap().page).collect();
            let starts: Vec<u32> = on.iter().map(|p| e.pages()[*p as usize].page_number).collect();
            assert_eq!(toc, starts, "hwpx {hwpx}, {lines}줄");
            let pages = e.pages().len() as u32;
            runs_on(&mut e, pages, &format!("hwpx {hwpx}, {lines}줄"));
        }
    }
}
