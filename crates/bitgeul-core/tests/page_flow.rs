//! 여러 쪽짜리 받은 문서의 앞쪽을 고치면 뒤 쪽의 글이 따라 당겨지거나 밀리는가(`engine/flow.rs`).
//!
//! 받은 문서에는 쪽마다 처음부터 다시 세는 줄의 자리(되감김)가 적혀 있고, 견줄 문서에는 없다. 견줄 문서는 같은 글을 처음부터 쓰고 같은 고침을 한 것이라,
//! rhwp가 쪽을 스스로 나눈다. `cargo test -p bitgeul-core --all-features --test page_flow`
#![cfg(feature = "testkit")]

use std::collections::BTreeMap;

use bitgeul_core::blank::blank_bytes;
use bitgeul_core::engine::DocEngine;
use bitgeul_core::engine::flow_runs_for_test;
use bitgeul_core::protocol::{CharProps, DocFormat, EditCmd, LineSpacing, ParaProps, PicRef, Placement, TablePlacement, TextPos};
use bitgeul_core::testkit::{cell_note_fixture, e2e_pictures_fixture, endnote_fixture, marked, paged_memo_fixture, paged_table_fixture, png_bytes, zone_fixture};
use rhwp::model::control::Control;
use rhwp::model::shape::{TextWrap, VertRelTo};
use rhwp::DocumentCore;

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

/// 문단마다 처음과 끝의 쪽과 높이. 표가 다음 쪽으로 넘어가 커서를 그릴 데가 없는 문단은 쪽이 `u32::MAX`다.
fn places(e: &mut DocEngine) -> Vec<(u32, i32)> {
    let lens: Vec<usize> = e.core_for_test().document().sections[0].paragraphs.iter().map(|p| p.text.chars().count()).collect();
    let spots: Vec<TextPos> = lens.iter().enumerate().flat_map(|(i, n)| [at(i, 0), at(i, *n)]).collect();
    spots.iter().map(|p| e.caret_rect(p).unwrap()).map(|r| r.map_or((u32::MAX, 0), |r| (r.page, r.y.round() as i32))).collect()
}

/// 본문에 글자처럼 놓이지 않은 표가 있는가.
fn tabled(e: &DocEngine) -> bool {
    let paras = &e.core_for_test().document().sections[0].paragraphs;
    paras.iter().flat_map(|p| &p.controls).any(|c| matches!(c, Control::Table(t) if !t.common.treat_as_char))
}

/// rhwp는 되감긴 줄 바로 앞의 빈 문단을 앞 문단에 겹쳐 그린다(한/글이 쪽 끝의 빈 문단을 적는 방식). 되감김이 없는 문서에서는 겹치지 않으므로, 그런 문단은
/// 쪽만 견주게 `fresh`의 높이를 맞춘다.
fn piled_like(e: &DocEngine, shown: &[(u32, i32)], fresh: &mut [(u32, i32)]) {
    let paras = &e.core_for_test().document().sections[0].paragraphs;
    for i in (1..paras.len() - 1).filter(|i| paras[*i].text.is_empty()) {
        let (above, here, below) = (shown[2 * i - 1], shown[2 * i], shown[2 * i + 2]);
        if here == above && below.0 > here.0 {
            fresh[2 * i..2 * i + 2].iter_mut().for_each(|f| f.1 = here.1);
        }
    }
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
        // 새 표의 높이는 줄의 자리에 들지 않는데, rhwp는 되감긴 쪽에서는 그 자리를 믿어 쪽 끝의 한 줄을 달리 나눌 때가 있다. 스스로 나눈 쪽에서는 끝줄이 각주와
        // 겹칠 때도 있다.
        if !tabled(&e) && fallen(&plain).0.is_empty() {
            let mut fresh = places(&mut plain);
            piled_like(&e, &shown, &mut fresh);
            same(&shown, &fresh, &format!("{what}: 처음부터 쓴 것"));
        }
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
        ("각주", vec![Step::Do(vec![EditCmd::MakeNote { at: at(4, 1), after: None }]), Step::Do(vec![put(9, 0, "새 줄"), split(9, 3)])]),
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

/// 씨앗에서 이어지는 수.
struct Dice(u64);

impl Dice {
    fn roll(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % n.max(1) as u64) as usize
    }
}

/// 시험할 씨앗들. `PAGE_FLOW_SEEDS="처음 끝"`이 있으면 그것이다.
fn seeds(own: impl Iterator<Item = u64>) -> Vec<u64> {
    match std::env::var("PAGE_FLOW_SEEDS") {
        Ok(range) => range.split_once(' ').map(|(from, to)| (from.parse().unwrap()..to.parse().unwrap()).collect()).unwrap(),
        Err(_) => own.collect(),
    }
}

/// 아무 고침 하나.
fn any(d: &mut Dice, e: &DocEngine) -> Step {
    let lens: Vec<usize> = e.core_for_test().document().sections[0].paragraphs.iter().map(|p| p.text.chars().count()).collect();
    let para = d.roll(lens.len());
    let spot = |d: &mut Dice| at(para, d.roll(lens[para] + 1));
    let last = (para + d.roll(6)).min(lens.len() - 1);
    let all = |props: ParaProps| EditCmd::FormatParas { start: at(para, 0), end: at(last, 0), props };
    let cmd = match d.roll(15) {
        0..=2 => EditCmd::InsertText { at: spot(d), text: WORDS.repeat(1 + d.roll(20)) },
        3 | 4 => EditCmd::InsertText { at: spot(d), text: "글".into() },
        5 | 6 => EditCmd::SplitParagraph { at: spot(d) },
        7..=9 => cut((para, 0), ((para + 1 + d.roll(12)).min(lens.len() - 1), 0)),
        10 => EditCmd::FormatChars { start: at(para, 0), end: at(last, lens[last]), props: chars([900, 1000, 1400, 2200][d.roll(4)]) },
        11 => all(ParaProps { line_spacing: Some(LineSpacing::Percent([130, 160, 250][d.roll(3)])), ..Default::default() }),
        12 => all(ParaProps { space_before: Some([0, 600, 1500][d.roll(3)]), space_after: Some([0, 900][d.roll(2)]), ..Default::default() }),
        13 => EditCmd::PageBreak { at: at(para.max(1), 0), on: d.roll(2) == 0 },
        _ => EditCmd::TableCreate { at: spot(d), rows: 1 + d.roll(4) as u16, cols: 2 },
    };
    Step::Do(vec![cmd])
}

/// 아무 고침이나 이어서 해도 처음부터 쓴 문서와 쪽이 같다. `PAGE_FLOW_SEEDS="처음 끝"`으로 씨앗을 고른다.
#[test]
fn pages_follow_any_edits() {
    let mut bad = Vec::new();
    // 372에서는 새 표가 쪽의 맨 위에 오고 되감김이 하나도 남지 않는다.
    for seed in seeds((0..12).chain([372])) {
        let mut d = Dice((seed + 1).wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1);
        let format = FORMATS[(seed % 2) as usize];
        let docs = docs();
        let (name, paras) = &docs[(seed / 2) as usize % docs.len()];
        let first = marked::save(&mut written(format, paras)).unwrap();
        let mut plain = written(format, paras);
        let mut steps = Vec::new();
        let mut now = 0;
        while steps.len() < 16 {
            let step = any(&mut d, &plain);
            now += 90_000;
            if go(&mut plain, &step, marked::NOW + now) {
                steps.push(step);
            }
        }
        let name = format!("씨앗 {seed} {name}");
        let done = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| run(format, &name, &first, written(format, paras), &steps)));
        if let Err(e) = done {
            bad.push(e.downcast_ref::<String>().cloned().unwrap_or(name));
        }
    }
    assert!(bad.is_empty(), "{}가지\n{}", bad.len(), bad.join("\n"));
}

fn exported(format: DocFormat, core: &DocumentCore) -> Vec<u8> {
    match format {
        DocFormat::Hwpx => core.export_hwpx_native(),
        _ => core.export_hwp_native(),
    }
    .unwrap()
}

/// 한 줄짜리 문단 90개를 한/글이 문단 `turns`마다 쪽을 나누어 적은 문서. rhwp가 나누는 것보다 이르다.
fn early(format: DocFormat, turns: &[usize]) -> Vec<u8> {
    lined(format, &vec!["한 줄".into(); 90], |i, top| if turns.contains(&i) { 0 } else { top })
}

/// 한 줄짜리 문단들의 자리를 `lay`가 정한 문서. `lay`는 문단의 번호와 앞 문단에 이은 자리를 받는다.
fn lined(format: DocFormat, paras: &[String], lay: impl Fn(usize, i32) -> i32) -> Vec<u8> {
    let bytes = marked::save(&mut written(format, paras)).unwrap();
    let mut core = DocumentCore::from_bytes(&bytes).unwrap();
    let section = &mut core.document_mut().sections[0];
    section.raw_stream = None;
    let mut top = 0;
    for (i, p) in section.paragraphs.iter_mut().enumerate() {
        top = lay(i, top);
        p.line_segs[0].vertical_pos = top;
        top += p.line_segs[0].line_height + p.line_segs[0].line_spacing;
    }
    exported(format, &core)
}

/// 쪽이 시작하는 문단들.
fn heads(e: &mut DocEngine) -> Vec<usize> {
    let page: Vec<u32> = places(e).iter().step_by(2).map(|p| p.0).collect();
    (1..page.len()).filter(|i| page[*i] != page[i - 1]).collect()
}

/// 쪽에 남은 자리가 받아 낸 고침은 어느 쪽의 시작도, 고친 문단 뒤의 쪽에 적힌 자리도 건드리지 않는다.
#[test]
fn a_page_with_room_keeps_the_received_breaks() {
    for format in FORMATS {
        let first = early(format, &[36, 72]);
        let mut e = DocEngine::open(&first).unwrap();
        assert_eq!(heads(&mut e), [36, 72], "{format:?} 처음");
        let was = tops(&e);
        // 앞쪽에 네 줄까지 더 들어간다. 다섯째부터는 넘친다.
        for (k, starts) in [[37, 73], [38, 74], [39, 75], [40, 76], [41, 77]].into_iter().enumerate() {
            e.apply(&[split(3, 0)], marked::NOW + 90_000 * k as u64).unwrap();
            assert_eq!(heads(&mut e), starts, "{format:?} {k}째 줄");
            assert_eq!(tops(&e)[37 + k..], was[36..], "{format:?} {k}째 줄 뒤의 자리");
            let shown = places(&mut e);
            reopened(&mut e, &shown, &format!("{format:?} {k}째 줄"));
        }
        // 여섯째는 앞쪽에서 한 줄이 밀려난다. 그 줄은 둘째 쪽이 받아 내고, 셋째 쪽은 그대로다.
        e.apply(&[split(3, 0)], marked::NOW + 900_000).unwrap();
        assert_eq!(heads(&mut e), [41, 78], "{format:?} 밀린 줄");
        assert_eq!(tops(&e)[78..], was[72..], "{format:?} 셋째 쪽의 자리");
        let shown = places(&mut e);
        reopened(&mut e, &shown, &format!("{format:?} 밀린 줄"));
        undone(&mut e);
        assert_eq!(tops(&e), was);
        assert!(marked::save(&mut e).unwrap() == first, "{format:?} 되돌린 저장본");
    }
}

/// 한/글은 쪽 끝을 넘은 빈 문단들을 다음 쪽으로 넘기지 않고 한자리에 겹쳐 적는다. 앞이 줄어 그 문단들이 올라오면 앞 문단에 이어지고, 앞이 그대로면
/// 겹친 그대로다.
#[test]
fn empty_paragraphs_piled_at_a_page_end_follow_the_text() {
    let paras: Vec<String> = (0..90).map(|i| if (41..44).contains(&i) { String::new() } else { "한 줄".into() }).collect();
    for format in FORMATS {
        let first = lined(format, &paras, |i, top| if i == 44 { 0 } else if i == 42 || i == 43 { top - 1600 } else { top });
        let mut e = DocEngine::open(&first).unwrap();
        let (start, was) = (places(&mut e), tops(&e));
        assert_eq!((heads(&mut e)[0], &was[41..45]), (44, &[vec![65600], vec![65600], vec![65600], vec![0]][..]), "{format:?} 처음");
        e.apply(&[put(3, 0, "가")], marked::NOW).unwrap();
        assert_eq!(tops(&e), was, "{format:?} 줄이 그대로");
        e.apply(&[cut((3, 0), (6, 0))], marked::NOW + 90_000).unwrap();
        assert_eq!((heads(&mut e)[0], &tops(&e)[37..42]), (41, &[vec![59200], vec![60800], vec![62400], vec![64000], vec![0]][..]), "{format:?} 세 줄 뺌");
        let shown = places(&mut e);
        reopened(&mut e, &shown, &format!("{format:?} 세 줄 뺌"));
        undone(&mut e);
        assert_eq!((places(&mut e), tops(&e)), (start, was), "{format:?} 되돌림");
        assert!(marked::save(&mut e).unwrap() == first, "{format:?} 되돌린 저장본");
    }
}

/// 줄 수가 그대로인 고침에서는 쪽을 더 나누지 않고, 달라져도 몇 번에 그친다.
#[test]
fn typing_within_a_line_does_not_lay_pages_again() {
    for format in FORMATS {
        let mut e = DocEngine::open(&early(format, &[36, 72])).unwrap();
        let runs = |e: &mut DocEngine, k: u64, cmd: EditCmd| {
            let was = flow_runs_for_test();
            e.apply(&[cmd], marked::NOW + 90_000 * k).unwrap();
            flow_runs_for_test() - was
        };
        for k in 0..20 {
            assert_eq!(runs(&mut e, k, put(3, 0, "가")), 0, "{format:?} {k}째 글자");
        }
        assert_eq!(runs(&mut e, 30, split(3, 0)), 0, "{format:?} 남은 자리로 받아 낸 줄");
        (0..5).for_each(|k| assert!(runs(&mut e, 40 + k, split(3, 0)) <= 2, "{format:?} {k}째 줄"));
    }
}

/// 한/글과 rhwp가 줄을 달리 나누는 문단에 글자를 치고 지우거나 되돌리면, 줄이 받은 대로 돌아오고 뒤 쪽도 처음 그대로다.
#[test]
fn a_paragraph_the_editor_wraps_differently_comes_back() {
    for format in FORMATS {
        // rhwp는 두 줄로 나누는 첫 문단들을 세 줄로 나눈 문서.
        let paras: Vec<String> = (0..70).map(|i| if i < 3 { WORDS.repeat(6) } else { "한 줄".into() }).collect();
        let mut core = DocumentCore::from_bytes(&marked::save(&mut written(format, &paras)).unwrap()).unwrap();
        let section = &mut core.document_mut().sections[0];
        section.raw_stream = None;
        let mut top = 0;
        for (i, p) in section.paragraphs.iter_mut().enumerate() {
            if i < 3 {
                let first = p.line_segs[0].clone();
                p.line_segs = [0, 22, 44].map(|text_start| rhwp::model::paragraph::LineSeg { text_start, ..first.clone() }).to_vec();
            }
            for l in &mut p.line_segs {
                top = if i == 32 { 0 } else { top };
                l.vertical_pos = top;
                top += l.line_height + l.line_spacing;
            }
        }
        let first = exported(format, &core);
        let start = {
            let mut e = DocEngine::open(&first).unwrap();
            (places(&mut e), tops(&e))
        };
        assert_eq!((start.1[1].len(), start.0[2 * 32].0), (3, 1), "{format:?} 받은 줄과 쪽");
        let check = |e: &mut DocEngine, what: &str| {
            same(&places(e), &start.0, &format!("{format:?} {what}"));
            assert_eq!(tops(e), start.1, "{format:?} {what}: 줄의 자리");
            assert!(marked::save(e).unwrap() == first, "{format:?} {what}: 저장본");
        };
        for para in [0, 1, 2] {
            let mut e = DocEngine::open(&first).unwrap();
            e.apply(&[put(para, 0, "가")], marked::NOW).unwrap();
            assert_ne!(tops(&e), start.1, "{format:?} {para} 줄을 다시 재지 않음");
            let shown = places(&mut e);
            reopened(&mut e, &shown, &format!("{format:?} {para} 침"));
            undone(&mut e);
            check(&mut e, &format!("{para} 되돌림"));
            e.apply(&[put(para, 0, "가")], marked::NOW + 90_000).unwrap();
            e.apply(&[cut((para, 0), (para, 1))], marked::NOW + 180_000).unwrap();
            check(&mut e, &format!("{para} 치고 지움"));
            e.apply(&[split(para, 5)], marked::NOW + 270_000).unwrap();
            e.apply(&[EditCmd::JoinWithPrevious { at: at(para + 1, 0) }], marked::NOW + 360_000).unwrap();
            check(&mut e, &format!("{para} 엔터와 백스페이스"));
        }
    }
}

/// 이어 친 엔터와 글은 한 묶음이다. 한 번에 되돌리고 한 번에 다시 해도 하나씩 친 것과 같다.
#[test]
fn a_run_of_typing_undoes_and_redoes_as_one() {
    for format in FORMATS {
        for first in [early(format, &[36, 72]), marked::save(&mut written(format, &vec![WORDS.repeat(6); 61])).unwrap()] {
            let mut e = DocEngine::open(&first).unwrap();
            let start = (places(&mut e), tops(&e));
            for k in 0..90u64 {
                let text = if k % 11 == 10 { " ".into() } else { "가".to_string() };
                e.apply(&[put(2, k as usize, &text)], marked::NOW + 50 * k).unwrap();
            }
            let end = (places(&mut e), tops(&e));
            assert_ne!(start.1.len() + start.1[2].len(), end.1.len() + end.1[2].len());
            reopened(&mut e, &end.0, &format!("{format:?} 이어 친 글"));
            let n = undone(&mut e);
            assert!(n < 90, "{n}묶음");
            assert_eq!((places(&mut e), tops(&e)), start, "{format:?} 되돌림");
            assert!(marked::save(&mut e).unwrap() == first, "{format:?} 되돌린 저장본");
            (0..n).for_each(|_| assert!(e.redo(u64::MAX / 2).unwrap().is_some()));
            assert_eq!((places(&mut e), tops(&e)), end, "{format:?} 다시 하기");
        }
    }
}

/// 조합 중인 글이 줄을 넘겨 쪽을 밀면 확정한 글과 같은 자리에 놓이고, 지우면 처음으로 돌아온다.
#[test]
fn a_composed_text_moves_the_pages_like_a_typed_one() {
    for format in FORMATS {
        for first in [early(format, &[41, 80]), marked::save(&mut written(format, &vec![WORDS.repeat(6); 61])).unwrap()] {
            let (mut e, mut typed) = (DocEngine::open(&first).unwrap(), DocEngine::open(&first).unwrap());
            let start = (places(&mut e), tops(&e));
            typed.apply(&[put(2, 0, &WORDS.repeat(4))], marked::NOW).unwrap();
            for text in ["가", &WORDS.repeat(2), &WORDS.repeat(3), &WORDS.repeat(4)] {
                e.compose(&at(2, 0), text).unwrap();
            }
            assert_eq!((places(&mut e), tops(&e)), (places(&mut typed), tops(&typed)), "{format:?} 조합 중");
            assert_ne!(places(&mut e), start.0);
            e.compose(&at(2, 0), "가").unwrap();
            e.compose(&at(2, 0), "").unwrap();
            assert_eq!((places(&mut e), tops(&e)), start, "{format:?} 조합 취소");
            e.compose(&at(2, 0), &WORDS.repeat(4)).unwrap();
            e.clear_composition().unwrap();
            assert_eq!((places(&mut e), tops(&e)), start, "{format:?} 조합 지움");
            assert!(marked::save(&mut e).unwrap() == first, "{format:?} 저장본");
        }
    }
}

/// 견본 앞에 글을 채워 여러 쪽으로 만든 받은 문서.
fn filled(sample: &[u8]) -> Vec<u8> {
    let mut e = DocEngine::open(sample).unwrap();
    for i in 0..70 {
        let text = WORDS.repeat(i % 3 * 3 + 1);
        e.apply(&[put(0, 0, &text), split(0, text.chars().count())], marked::NOW).unwrap();
    }
    marked::save(&mut e).unwrap()
}

/// 표(쪽을 넘는 것도), 그림, 글상자, 각주·미주, 메모가 뒤에 있는 문서의 앞을 고쳐도 저장해 다시 연 것이 화면과 같고, 되돌리기와 다시 하기가 맞는다.
#[test]
fn pages_with_objects_follow_and_come_back() {
    for hwpx in [false, true] {
        let samples = [
            ("쪽 넘는 표", paged_table_fixture(hwpx, 60)),
            ("그림", e2e_pictures_fixture(hwpx)),
            ("글상자와 머리말", zone_fixture(hwpx)),
            ("미주", endnote_fixture(hwpx, false)),
            ("칸 각주", cell_note_fixture(hwpx, true)),
            ("메모", paged_memo_fixture(hwpx)),
        ];
        for (name, sample) in samples {
            let first = filled(&sample);
            let mut e = DocEngine::open(&first).unwrap();
            let (start, was) = (places(&mut e), tops(&e));
            let steps = [
                vec![split(3, 0); 10],
                vec![put(3, 0, &WORDS.repeat(30))],
                vec![EditCmd::FormatChars { start: at(3, 0), end: at(3, 200), props: chars(2000) }],
                vec![cut((3, 0), (14, 0))],
                vec![cut((2, 0), (20, 0))],
                vec![EditCmd::PageBreak { at: at(8, 0), on: true }],
                vec![split(2, 0); 7],
            ];
            for (k, cmds) in steps.iter().enumerate() {
                let what = format!("hwpx={hwpx} {name} {k}번째");
                e.apply(cmds, marked::NOW + 90_000 * (k as u64 + 1)).unwrap_or_else(|x| panic!("{what}: {x:?}"));
                let shown = places(&mut e);
                reopened(&mut e, &shown, &what);
            }
            let end = (places(&mut e), tops(&e));
            let n = undone(&mut e);
            assert_eq!((places(&mut e), tops(&e)), (start, was), "hwpx={hwpx} {name}: 되돌림");
            assert!(marked::save(&mut e).unwrap() == first, "hwpx={hwpx} {name}: 되돌린 저장본");
            (0..n).for_each(|_| assert!(e.redo(u64::MAX / 2).unwrap().is_some()));
            assert_eq!((places(&mut e), tops(&e)), end, "hwpx={hwpx} {name}: 다시 하기");
        }
    }
}

/// 글이 본문의 바닥(각주가 있으면 각주의 위)을 넘은 쪽과, 종이 아래로 떨어져 보이지 않는 글 토막들.
fn fallen(e: &DocEngine) -> (Vec<u32>, Vec<String>) {
    use rhwp::renderer::render_tree::{RenderNode, RenderNodeType as T};
    fn foot(n: &RenderNode) -> f64 {
        let own = if matches!(n.node_type, T::FootnoteArea) && !n.children.is_empty() { n.bbox.y } else { f64::MAX };
        n.children.iter().map(foot).fold(own, f64::min)
    }
    fn walk(n: &RenderNode, floor: f64, (foot, paper): (f64, f64), out: &mut (bool, Vec<String>)) {
        let floor = match n.node_type {
            T::Header | T::Footer | T::MasterPage | T::FootnoteArea => return,
            T::Body { .. } => foot.min(n.bbox.y + n.bbox.height),
            _ => floor,
        };
        if let T::TextRun(r) = &n.node_type {
            if !r.text.trim().is_empty() {
                out.0 |= n.bbox.y + n.bbox.height > floor + 3.0;
                out.1.extend((n.bbox.y + n.bbox.height * 0.7 > paper).then(|| r.text.clone()));
            }
        }
        n.children.iter().for_each(|c| walk(c, floor, (foot, paper), out));
    }
    let core = e.core_for_test();
    let mut out = (Vec::new(), Vec::new());
    for page in 0..core.page_count() {
        let tree = core.build_page_render_tree(page).unwrap();
        let mut seen = (false, Vec::new());
        walk(&tree.root, f64::MAX, (foot(&tree.root), tree.root.bbox.y + tree.root.bbox.height), &mut seen);
        out.0.extend(seen.0.then_some(page));
        out.1.extend(seen.1);
    }
    out
}

/// 글 사이에 자리를 차지하는 표와 글자처럼 놓인 표가 있는 받은 문서. 표의 줄 수와 자리는 `d`가 정한다.
fn with_tables(format: DocFormat, d: &mut Dice) -> Vec<u8> {
    let paras: Vec<String> = (0..50 + d.roll(30)).map(|_| if d.roll(4) == 0 { String::new() } else { WORDS.repeat(1 + d.roll(12)) }).collect();
    let mut e = written(format, &paras);
    for k in 0..2 + d.roll(4) as u64 {
        let now = marked::NOW + 90_000 * (k + 1);
        let para = 3 + d.roll(paras.len() - 6);
        let most = [6, 14, 70][d.roll(3)];
        let offset = d.roll(2) * e.core_for_test().document().sections[0].paragraphs[para].text.chars().count();
        let there = e.apply(&[EditCmd::TableCreate { at: at(para, offset), rows: 1 + d.roll(most) as u16, cols: 2 }], now).unwrap().caret.pos;
        if d.roll(2) == 0 {
            let table = PicRef { section: 0, para: there.para, cell: vec![], control: there.cell[0].control };
            e.apply(&[EditCmd::TableSet { table, width: None, height: None, dx: 0, dy: 0, placement: Some(TablePlacement::Inline) }], now + 1).unwrap();
        }
    }
    marked::save(&mut e).unwrap()
}

/// 본문의 표들.
fn tables(e: &DocEngine) -> Vec<PicRef> {
    let paras = (0u32..).zip(&e.core_for_test().document().sections[0].paragraphs);
    let of = |(para, p): (u32, &rhwp::model::paragraph::Paragraph)| (0u32..).zip(&p.controls).filter(|(_, c)| matches!(c, Control::Table(_))).map(|(control, _)| PicRef { section: 0, para, cell: vec![], control }).collect::<Vec<_>>();
    paras.flat_map(of).collect()
}

/// 한/글처럼 줄마다 쪽의 맨 위에서 내려온 만큼을 적은 문서. 저장본의 줄은 자리를 차지하는 표의 높이를 세지 않지만 한/글은 센다.
fn like_hancom(format: DocFormat, bytes: &[u8]) -> Vec<u8> {
    use rhwp::renderer::render_tree::{RenderNode, RenderNodeType as T};
    fn walk(n: &RenderNode, top: f64, out: &mut BTreeMap<(usize, usize), i32>) {
        let top = match &n.node_type {
            T::Header | T::Footer | T::MasterPage | T::FootnoteArea => return,
            T::Table(t) => {
                out.entry((t.para_index.unwrap_or(usize::MAX), usize::MAX)).or_insert(((n.bbox.y - top) * 75.0).round() as i32);
                return;
            }
            T::Body { .. } => n.bbox.y,
            _ => top,
        };
        if let T::TextLine(l) = &n.node_type {
            if let (Some(p), Some(k)) = (l.para_index, l.line_index) {
                out.entry((p, k as usize)).or_insert(((n.bbox.y - top) * 75.0).round() as i32);
            }
        }
        n.children.iter().for_each(|c| walk(c, top, out));
    }
    let mut core = DocumentCore::from_bytes(bytes).unwrap();
    let mut seen = BTreeMap::new();
    for page in 0..core.page_count() {
        walk(&core.build_page_render_tree(page).unwrap().root, 0.0, &mut seen);
    }
    let section = &mut core.document_mut().sections[0];
    section.raw_stream = None;
    let mut next = 0;
    for (i, p) in section.paragraphs.iter_mut().enumerate() {
        let own = p.controls.iter().find_map(|c| if let Control::Table(t) = c { Some(t) } else { None });
        if let Some((t, y)) = own.zip(seen.get(&(i, usize::MAX)).copied()) {
            let (y, last) = (y - i32::from(t.outer_margin_top), p.line_segs.len() - 1);
            if t.common.treat_as_char {
                let line = if seen.get(&(i, 1)).is_some_and(|below| *below > y) { 0 } else { last };
                seen.insert((i, line), y);
                let (l, tall) = (&mut p.line_segs[line], t.common.height as i32 + i32::from(t.outer_margin_top) + i32::from(t.outer_margin_bottom));
                (l.line_height, l.text_height, l.baseline_distance) = (tall, tall, tall * 17 / 20);
            } else if p.text.is_empty() {
                // 글 없는 문단의 줄은 표의 옆에 숨는다.
                seen.insert((i, 0), y);
            }
        }
        for (k, l) in p.line_segs.iter_mut().enumerate() {
            l.vertical_pos = seen.get(&(i, k)).copied().unwrap_or(next);
            next = l.vertical_pos + l.line_height + l.line_spacing;
        }
    }
    exported(format, &core)
}

/// 다음 쪽의 첫 줄이나 첫 표가 들어가고도 네 줄이 남는데 비워 둔 쪽의 수.
fn wasted(e: &DocEngine) -> usize {
    use rhwp::renderer::render_tree::{RenderNode, RenderNodeType as T};
    /// 본문의 바닥, 줄과 표마다 (위, 아래, 표이면 그 문단과 컨트롤).
    type Seen = (f64, Vec<(f64, f64, Option<(usize, usize)>)>);
    fn walk(n: &RenderNode, foot: f64, out: &mut Seen) {
        let (top, bottom) = (n.bbox.y, n.bbox.y + n.bbox.height);
        match &n.node_type {
            T::Header | T::Footer | T::MasterPage | T::FootnoteArea => return,
            T::Body { .. } => out.0 = bottom.min(foot),
            T::Table(t) => return out.1.push((top, bottom, t.para_index.zip(t.control_index))),
            T::TextLine(_) => out.1.push((top, bottom, None)),
            _ => {}
        }
        n.children.iter().for_each(|c| walk(c, foot, out));
    }
    let core = e.core_for_test();
    let page = |k: u32| {
        let tree = core.build_page_render_tree(k).unwrap();
        let mut seen = (0.0, Vec::new());
        walk(&tree.root, f64::MAX, &mut seen);
        seen
    };
    let pages: Vec<Seen> = (0..core.page_count()).map(page).collect();
    let empty = |w: &&[Seen]| {
        let used = w[0].1.iter().map(|l| l.1).fold(0.0, f64::max);
        let first = w[1].1.iter().min_by(|a, b| a.0.total_cmp(&b.0));
        // rhwp는 되감긴 줄 앞의 빈 문단들을 한자리에 겹쳐 그린다.
        let piled = w[0].1.windows(2).any(|l| (l[0].0 - l[1].0).abs() < 1.0 && l[0].2.is_none() && l[1].2.is_none());
        !piled && first.is_some_and(|f| used + (f.1 - f.0) + 90.0 < w[0].0 && (f.2.is_none() || w[0].1.iter().all(|l| l.2 != f.2)))
    };
    pages.windows(2).filter(empty).count()
}

/// 문단 `para`의 그림을 첫 줄과 둘째 줄 사이에 자리를 차지하게 놓은 문서. 한/글은 둘째 줄을 그림 아래에 적는다.
fn picture_between_lines(format: DocFormat, bytes: &[u8], para: usize) -> Vec<u8> {
    let mut core = DocumentCore::from_bytes(bytes).unwrap();
    let section = &mut core.document_mut().sections[0];
    section.raw_stream = None;
    let p = &mut section.paragraphs[para];
    let Some(Control::Picture(pic)) = p.controls.iter_mut().find(|c| matches!(c, Control::Picture(_))) else { panic!("그림 없음") };
    (pic.common.text_wrap, pic.common.vert_rel_to, pic.common.vertical_offset, pic.common.attr) = (TextWrap::TopAndBottom, VertRelTo::Para, 1600, 0);
    let (tall, first) = (pic.common.height as i32, p.line_segs[0].vertical_pos);
    for (k, l) in p.line_segs.iter_mut().enumerate() {
        (l.column_start, l.segment_width) = (0, 42520);
        l.vertical_pos = first + 1600 * k as i32 + if k > 0 { tall } else { 0 };
    }
    let mut top = p.line_segs.last().map(|l| l.vertical_pos + l.line_height + l.line_spacing).unwrap();
    for p in section.paragraphs[para + 1..].iter_mut().take_while(|p| p.line_segs[0].vertical_pos > 0) {
        for l in &mut p.line_segs {
            l.vertical_pos = top;
            top += l.line_height + l.line_spacing;
        }
    }
    exported(format, &core)
}

/// 쪽 끝의 표가 자라 쪽을 넘어 나뉘면 뒤의 글이 표의 꼬리 아래로 이어진다. 줄 사이에 개체가 놓인 문단이 있어도 종이 아래로 떨어지지 않고, 쪽을 까닭 없이 비우지
/// 않는다.
#[test]
fn a_table_growing_across_a_page_end_carries_the_text_along() {
    for format in FORMATS {
        let mut e = written(format, &vec![WORDS.repeat(6); 40]);
        assert!(go(&mut e, &Step::Pic(17, 9000, 3000, Placement::Wrap), marked::NOW + 90_000));
        e.apply(&[EditCmd::TableCreate { at: at(12, 0), rows: 12, cols: 2 }], marked::NOW + 180_000).unwrap();
        let is_picture = |c: &Control| matches!(c, Control::Picture(_));
        let host = e.core_for_test().document().sections[0].paragraphs.iter().position(|p| p.controls.iter().any(is_picture)).unwrap();
        let first = picture_between_lines(format, &like_hancom(format, &marked::save(&mut e).unwrap()), host);
        let mut e = DocEngine::open(&first).unwrap();
        let (start, was) = (places(&mut e), tops(&e));
        assert_eq!((fallen(&e).1.len(), e.pages().len()), (0, 3), "{format:?} 처음");
        let table = tables(&e).remove(0);
        for k in 0..12 {
            e.apply(&[EditCmd::TableInsertRow { table: table.clone(), row: 11, below: true }], marked::NOW + 90_000 * (k + 3)).unwrap();
            assert_eq!((fallen(&e).1, wasted(&e), e.pages().len()), (vec![], 0, 3), "{format:?} {k}째 줄");
        }
        let shown = places(&mut e);
        assert_eq!(shown[2 * table.para as usize + 2].0, 1, "{format:?}: 표가 쪽을 넘지 않음");
        reopened(&mut e, &shown, &format!("{format:?} 자란 표"));
        undone(&mut e);
        assert_eq!((places(&mut e), tops(&e)), (start, was), "{format:?} 되돌림");
        assert!(marked::save(&mut e).unwrap() == first, "{format:?} 되돌린 저장본");
    }
}

/// 표가 있는 받은 문서에서 지키는 것들. 엔터를 치고 백스페이스로 지우거나 글자를 치고 지우면 저장본이 받은 바이트이고 화면도 처음과 같다. 문단을 지우면 쪽이
/// 늘지 않고, 들어갈 자리가 있는 글이나 표를 다음 쪽으로 넘기지 않는다. 표에 줄을 넣어도 글이 종이 아래로 떨어지지 않는다. 저장해 다시 열거나 되돌려도 맞는다.
/// `PAGE_FLOW_SEEDS`로 씨앗을 고른다.
#[test]
fn pages_with_tables_keep_their_promises() {
    let mut bad = Vec::new();
    for seed in seeds([8, 13, 24, 28].into_iter()) {
        let mut d = Dice((seed + 1).wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1);
        let format = FORMATS[(seed % 2) as usize];
        let first = with_tables(format, &mut d);
        let like = like_hancom(format, &first);
        let shown = |bytes: &[u8]| places(&mut DocEngine::open(bytes).unwrap());
        // rhwp가 한/글처럼 적은 것을 달리 나누는 문서는 견주지 않는다.
        let like = Some(like).filter(|like| shown(like) == shown(&first));
        for (kind, first) in [("저장본", Some(first)), ("한/글처럼", like)] {
            let Some(first) = first else { continue };
            promises(&format!("씨앗 {seed} {format:?} {kind}"), &first, &mut d, &mut bad);
        }
    }
    assert!(bad.is_empty(), "{}가지\n{}", bad.len(), bad.join("\n"));
}

fn promises(name: &str, first: &[u8], d: &mut Dice, bad: &mut Vec<String>) {
    let mut e = DocEngine::open(first).unwrap();
    let (start, was, pages, empty) = (places(&mut e), tops(&e), e.pages().len(), wasted(&e));
    let low = fallen(&e).1.len();
    let count = e.core_for_test().document().sections[0].paragraphs.len();
    let tables = tables(&e);
    let mut spots: Vec<usize> = (0..6).map(|_| 1 + d.roll(count - 3)).filter(|p| tables.iter().all(|t| t.para as usize != *p)).collect();
    spots.push(1);
    let mut tries: Vec<(String, Vec<Vec<EditCmd>>, bool)> = Vec::new();
    for p in spots {
        tries.push((format!("{p}에서 엔터와 백스페이스"), vec![vec![split(p, 0)], vec![EditCmd::JoinWithPrevious { at: at(p + 1, 0) }]], true));
        tries.push((format!("{p}에 글을 치고 지움"), vec![vec![put(p, 0, WORDS)], vec![cut((p, 0), (p, WORDS.chars().count()))]], true));
        tries.push((format!("{p} 지움"), vec![vec![cut((p, 0), (p + 1, 0))]], false));
    }
    for table in tables {
        let what = format!("{}의 표에 줄 여섯", table.para);
        tries.push((what, vec![vec![EditCmd::TableInsertRow { table, row: 0, below: true }]; 6], false));
    }
    for (what, steps, back) in tries {
        let what = format!("{name} {what}");
        if !what.contains(&std::env::var("ONLY").unwrap_or_default()) {
            continue;
        }
        let done = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let mut e = DocEngine::open(first).unwrap();
            for (k, cmds) in steps.iter().enumerate() {
                e.apply(cmds, marked::NOW + 90_000 * k as u64).unwrap_or_else(|x| panic!("{what}: {x:?}"));
                let gone = fallen(&e).1;
                assert!(gone.len() <= low, "{what} {k}: 종이 아래로 떨어진 글 {}", gone.len());
                assert!(wasted(&e) <= empty, "{what} {k}: 까닭 없이 비운 쪽 {empty} → {}, 쪽 {pages} → {}", wasted(&e), e.pages().len());
            }
            let shown = places(&mut e);
            if back {
                same(&shown, &start, &format!("{what}: 처음과"));
                assert_eq!(tops(&e), was, "{what}: 줄의 자리");
                assert!(marked::save(&mut e).unwrap() == first, "{what}: 저장본");
            } else if what.ends_with("지움") {
                assert!(e.pages().len() <= pages, "{what}: 쪽 {pages} → {}", e.pages().len());
            }
            reopened(&mut e, &shown, &what);
            undone(&mut e);
            same(&places(&mut e), &start, &format!("{what}: 되돌림"));
            assert_eq!(tops(&e), was, "{what}: 되돌린 줄의 자리");
            assert!(marked::save(&mut e).unwrap() == first, "{what}: 되돌린 저장본");
        }));
        if let Err(e) = done {
            bad.push(e.downcast_ref::<String>().cloned().unwrap_or(what));
        }
    }
}

/// 각주를 쓰고 지우기, 모두 바꾸기, 메모, 차례도 뒤 쪽을 옮긴다. 하다가 실패한 요청은 아무것도 옮기지 않는다.
#[test]
fn other_ways_to_edit_move_the_pages_too() {
    for format in FORMATS {
        let first = marked::save(&mut written(format, &vec![WORDS.repeat(6); 61])).unwrap();
        let mut e = DocEngine::open(&first).unwrap();
        let start = (places(&mut e), tops(&e));
        let mut now = marked::NOW;
        let mut go = |e: &mut DocEngine, what: &str, cmds: &[EditCmd]| {
            now += 90_000;
            let was = places(e);
            e.apply(cmds, now).unwrap_or_else(|x| panic!("{format:?} {what}: {x:?}"));
            let shown = places(e);
            reopened(e, &shown, &format!("{format:?} {what}"));
            (was, shown)
        };
        // 고치다 만 것: 셋째 명령에서 실패한다.
        e.fail_after_for_test(2);
        assert!(e.apply(&vec![split(3, 0); 4], marked::NOW).is_err());
        assert_eq!((places(&mut e), tops(&e)), start, "{format:?} 실패한 요청");

        let (was, now_at) = go(&mut e, "각주", &[EditCmd::MakeNote { at: at(4, 1), after: None }]);
        assert_ne!(was, now_at, "{format:?} 각주가 줄을 밀지 않음");
        let control = e.core_for_test().document().sections[0].paragraphs[4].controls.iter().position(|c| matches!(c, Control::Footnote(_))).unwrap() as u32;
        go(&mut e, "각주의 글", &[EditCmd::InsertTextAfter { at: at(4, 1), control, text: "가".into() }]);
        let (_, gone) = go(&mut e, "각주 지움", &[EditCmd::DropNote { at: at(4, 1), control: Some(control) }]);
        assert_eq!(gone, was, "{format:?} 각주를 지운 뒤");

        let swaps: Vec<EditCmd> = (0..61)
            .rev()
            // 4번 문단에는 각주 뒤에 넣은 글이 있다.
            .filter(|p| *p != 4)
            .map(|p| EditCmd::ReplaceRange { start: at(p, 0), end: at(p, 4), text: WORDS.repeat(5), expect: "가나다라".into() })
            .collect();
        let pages = e.pages().len();
        go(&mut e, "모두 바꾸기", &swaps);
        assert!(e.pages().len() > pages, "{format:?} 바꾼 글이 쪽을 늘리지 않음");
        let (was, now_at) = go(&mut e, "메모", &[EditCmd::AddMemo { start: at(5, 0), end: at(5, 3), text: "메모".into(), author: "나".into(), time: None }]);
        same(&was, &now_at, &format!("{format:?} 메모는 쪽을 옮기지 않는다"));

        let style = e.catalog().unwrap().styles.iter().find(|s| s.name == "개요 1").unwrap().id;
        go(&mut e, "개요", &[EditCmd::ApplyStyle { start: at(10, 0), end: at(10, 1), style }, EditCmd::ApplyStyle { start: at(50, 0), end: at(50, 1), style }]);
        go(&mut e, "차례", &[EditCmd::MakeToc { at: at(0, 0), depth: None, refresh: false }]);
        let toc: Vec<u32> = e.core_for_test().document().sections[0].paragraphs.iter().filter_map(|p| p.text.rsplit_once('\t')?.1.trim().parse().ok()).collect();
        let on: Vec<u32> = [12, 52].iter().map(|p| e.caret_rect(&at(*p, 0)).unwrap().unwrap().page + 1).collect();
        assert_eq!(toc, on, "{format:?} 차례의 쪽 번호");

        let end = (places(&mut e), tops(&e));
        let n = undone(&mut e);
        assert_eq!((places(&mut e), tops(&e)), start, "{format:?} 되돌림");
        assert!(marked::save(&mut e).unwrap() == first, "{format:?} 되돌린 저장본");
        (0..n).for_each(|_| assert!(e.redo(u64::MAX / 2).unwrap().is_some()));
        assert_eq!((places(&mut e), tops(&e)), end, "{format:?} 다시 하기");
    }
}
