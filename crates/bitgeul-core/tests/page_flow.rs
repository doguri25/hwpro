//! 여러 쪽짜리 받은 문서의 앞쪽을 고치면 뒤 쪽의 글이 따라 당겨지거나 밀리는가(`engine/flow.rs`).
//!
//! 받은 문서에는 쪽마다 처음부터 다시 세는 줄의 자리(되감김)가 적혀 있고, 견줄 문서에는 없다. 견줄 문서는 같은 글을 처음부터 쓰고 같은 고침을 한 것이라,
//! rhwp가 쪽을 스스로 나눈다. `cargo test -p bitgeul-core --all-features --test page_flow`
#![cfg(feature = "testkit")]

use bitgeul_core::blank::blank_bytes;
use bitgeul_core::engine::DocEngine;
use bitgeul_core::protocol::{CharProps, DocFormat, EditCmd, LineSpacing, ParaProps, Placement, TextPos};
use bitgeul_core::testkit::{marked, png_bytes};

const WORDS: &str = "가나다라마바사아자차 ";
const FORMATS: [DocFormat; 2] = [DocFormat::Hwp, DocFormat::Hwpx];

fn at(para: usize, offset: usize) -> TextPos {
    TextPos { section: 0, para: para as u32, offset: offset as u32, cell: vec![] }
}

fn put(para: usize, offset: usize, text: &str) -> EditCmd {
    EditCmd::InsertText { at: at(para, offset), text: text.into() }
}

fn split(para: usize, offset: usize) -> EditCmd {
    EditCmd::SplitParagraph { at: at(para, offset) }
}

fn cut(from: (usize, usize), to: (usize, usize)) -> EditCmd {
    EditCmd::DeleteRange { from: at(from.0, from.1), to: at(to.0, to.1) }
}

/// 문단들을 한 사람이 치듯 차례로 쓴다.
fn written(format: DocFormat, paras: &[String]) -> DocEngine {
    let mut e = DocEngine::open(&blank_bytes(format).unwrap()).unwrap();
    for (i, text) in paras.iter().enumerate() {
        let mut cmds = vec![put(i, 0, text)];
        if i + 1 < paras.len() {
            cmds.push(split(i, text.chars().count()));
        }
        e.apply(&cmds, marked::NOW).unwrap();
    }
    e
}

fn docs() -> Vec<(&'static str, Vec<String>)> {
    vec![
        ("두 줄씩 61", vec![WORDS.repeat(6); 61]),
        ("두 줄씩 43", vec![WORDS.repeat(6); 43]),
        ("한 줄씩 90", vec!["한 줄".into(); 90]),
        ("여섯 줄씩 45", vec![WORDS.repeat(20); 45]),
        ("길고 짧고 빈 것", (0..80).map(|i| WORDS.repeat(i * 7 % 9)).collect()),
    ]
}

/// 문단마다 처음과 끝의 쪽과 높이.
fn places(e: &mut DocEngine) -> Vec<(u32, i32)> {
    let lens: Vec<usize> = e.core_for_test().document().sections[0].paragraphs.iter().map(|p| p.text.chars().count()).collect();
    let spots: Vec<TextPos> = lens.iter().enumerate().flat_map(|(i, n)| [at(i, 0), at(i, *n)]).collect();
    spots.iter().map(|p| e.caret_rect(p).unwrap().unwrap()).map(|r| (r.page, r.y.round() as i32)).collect()
}

/// 문단마다 줄의 세로 자리.
fn tops(e: &DocEngine) -> Vec<Vec<i32>> {
    e.core_for_test().document().sections[0].paragraphs.iter().map(|p| p.line_segs.iter().map(|l| l.vertical_pos).collect()).collect()
}

fn same(a: &[(u32, i32)], b: &[(u32, i32)], what: &str) {
    let off: Vec<_> = a.iter().zip(b).enumerate().filter(|(_, (a, b))| a != b).map(|(i, (a, b))| (i / 2, *a, *b)).collect();
    assert!(a.len() == b.len() && off.is_empty(), "{what}: 문단 {}곳의 자리가 다름, 처음 {:?}", off.len(), &off[..off.len().min(4)]);
}

/// 고침 하나.
#[derive(Clone, Debug)]
enum Step {
    Do(Vec<EditCmd>),
    Pic(usize, u32, u32, Placement),
}

fn go(e: &mut DocEngine, step: &Step, now: u64) -> bool {
    match step {
        Step::Do(cmds) => e.apply(cmds, now),
        Step::Pic(para, w, h, placement) => {
            let name = e.put_picture(png_bytes(40, 40)).unwrap().name;
            e.apply(&[EditCmd::InsertPicture { at: at(*para, 0), name, width: Some(*w), height: Some(*h), placement: *placement }], now)
        }
    }
    .is_ok()
}

fn undone(e: &mut DocEngine) -> usize {
    let mut n = 0;
    while e.undo(u64::MAX / 2).unwrap().is_some() {
        n += 1;
    }
    n
}

/// 받은 문서와 견줄 문서에 `steps`를 하나씩 하고, 할 때마다 쪽과 높이가 같은지, 저장해 다시 연 것도 같은지 본다. 끝에는 모두 되돌렸다가 다시 한다.
fn run(format: DocFormat, name: &str, first: &[u8], mut plain: DocEngine, steps: &[Step]) {
    let mut e = DocEngine::open(first).unwrap();
    let start = places(&mut e);
    same(&start, &places(&mut plain), &format!("{format:?} {name}: 처음"));
    let mut now = marked::NOW;
    for (k, step) in steps.iter().enumerate() {
        now += 90_000;
        let what = format!("{format:?} {name} {k}번째 {step:?}");
        let (a, b) = (go(&mut e, step, now), go(&mut plain, step, now));
        assert_eq!(a, b, "{what}: 한쪽만 됨");
        let shown = places(&mut e);
        same(&shown, &places(&mut plain), &format!("{what}: 처음부터 쓴 것"));
        reopened(&mut e, &shown, &what);
    }
    let (end, lines) = (places(&mut e), tops(&e));
    let n = undone(&mut e);
    same(&places(&mut e), &start, &format!("{format:?} {name}: 되돌림"));
    assert!(marked::save(&mut e).unwrap() == first, "{format:?} {name}: 되돌린 저장본");
    for _ in 0..n {
        e.redo(u64::MAX / 2).unwrap().unwrap();
    }
    same(&places(&mut e), &end, &format!("{format:?} {name}: 다시 하기"));
    assert_eq!(tops(&e), lines, "{format:?} {name}: 다시 한 줄");
}

/// 저장해 다시 연 것이 화면과 같다. 저장은 화면의 줄을 바꾸지 않는다.
fn reopened(e: &mut DocEngine, shown: &[(u32, i32)], what: &str) {
    let before = tops(e);
    let mut saved = DocEngine::open(&marked::save(e).unwrap_or_else(|x| panic!("{what}: 저장 {x}"))).unwrap();
    assert_eq!(tops(e), before, "{what}: 저장한 뒤 화면의 줄");
    assert_eq!(e.pages().len(), saved.pages().len(), "{what}: 쪽 수");
    same(shown, &places(&mut saved), &format!("{what}: 다시 연 것"));
}

fn chars(size: u32) -> CharProps {
    CharProps { size: Some(size), ..Default::default() }
}

/// 한 번씩 하는 고침들.
fn edits() -> Vec<(&'static str, Vec<Step>)> {
    let one = |c: EditCmd| vec![Step::Do(vec![c])];
    let many = |c: Vec<EditCmd>| vec![Step::Do(c)];
    let paras = |a: usize, b: usize, props: ParaProps| one(EditCmd::FormatParas { start: at(a, 0), end: at(b, 0), props });
    vec![
        ("한 줄 더", many(vec![put(3, 0, "새 줄"), split(3, 3)])),
        ("세 줄 더", many(vec![put(3, 0, &WORDS.repeat(13)), split(3, 130)])),
        ("한 문단 뺌", one(cut((3, 0), (4, 0)))),
        ("여덟 문단 뺌", one(cut((3, 0), (11, 0)))),
        ("가운데 여덟 문단 뺌", one(cut((24, 0), (32, 0)))),
        ("글자 하나", one(put(3, 0, "가"))),
        ("엔터 여럿", (0..5).map(|_| Step::Do(vec![split(2, 0)])).collect()),
        ("더했다 뺌", vec![Step::Do(vec![split(2, 0)]), Step::Do(vec![split(2, 0)]), Step::Do(vec![cut((2, 0), (3, 0))]), Step::Do(vec![cut((2, 0), (3, 0))])]),
        ("큰 글자", one(EditCmd::FormatChars { start: at(5, 0), end: at(9, 1), props: chars(2000) })),
        ("줄 간격", paras(5, 9, ParaProps { line_spacing: Some(LineSpacing::Percent(300)), ..Default::default() })),
        ("문단 간격", paras(5, 9, ParaProps { space_after: Some(1200), ..Default::default() })),
        ("쪽 나눔", vec![Step::Do(vec![EditCmd::PageBreak { at: at(6, 0), on: true }]), Step::Do(vec![EditCmd::PageBreak { at: at(6, 0), on: false }])]),
        ("쪽 나눔 뒤 줄 더", vec![Step::Do(vec![EditCmd::PageBreak { at: at(38, 0), on: true }]), Step::Do(vec![split(2, 0)]), Step::Do(vec![cut((3, 0), (9, 0))])]),
        ("표", vec![Step::Do(vec![EditCmd::TableCreate { at: at(4, 0), rows: 3, cols: 2 }])]),
        ("글자처럼 그림", vec![Step::Pic(4, 9000, 9000, Placement::Inline)]),
    ]
}

/// 고침마다 같은 글을 처음부터 쓴 문서와 쪽이 같고, 저장하고 되돌려도 맞는다.
#[test]
fn pages_follow_an_edit() {
    let only = std::env::var("ONLY").unwrap_or_default();
    let mut bad = Vec::new();
    for format in FORMATS {
        for (name, paras) in docs() {
            let first = marked::save(&mut written(format, &paras)).unwrap();
            for (what, steps) in edits() {
                let name = format!("{name} / {what}");
                if !format!("{format:?} {name}").contains(&only) {
                    continue;
                }
                let plain = written(format, &paras);
                let done = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| run(format, &name, &first, plain, &steps)));
                if let Err(e) = done {
                    bad.push(e.downcast_ref::<String>().cloned().unwrap_or(name));
                }
            }
        }
    }
    assert!(bad.is_empty(), "{}가지\n{}", bad.len(), bad.join("\n"));
}
