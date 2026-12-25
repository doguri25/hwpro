//! 한 요청이 같은 표의 칸 여럿을 고칠 때의 되돌리기: 문단 조각은 최상위 문단마다 한 번만 잡고, 방금 한 일은 늘 되돌릴 수 있다.
//! `cargo test -p bitgeul-core --all-features --test request_undo`
//! 재기: `cargo test -p bitgeul-core --all-features --test request_undo -- --ignored --nocapture fill_timing`
#![cfg(feature = "testkit")]

use std::time::Instant;

use bitgeul_core::engine::{DocEngine, UndoView};
use bitgeul_core::preserve::{merge, verify, verify_units, PreserveOptions};
use bitgeul_core::protocol::{Align, CellStep, CharProps, EditCmd, ErrorCode, ParaProps, TextPos};
use bitgeul_core::testkit::big_table_fixture;
use rhwp::model::control::{Bookmark, Control};
use rhwp::model::table::Table;
use rhwp::DocumentCore;

/// `big_table_fixture`의 표를 품은 문단.
const HOST: u32 = 1;

fn body(para: u32, offset: u32) -> TextPos {
    TextPos { section: 0, para, offset, cell: vec![] }
}

fn cell(i: u32, para: u32, offset: u32) -> TextPos {
    TextPos { section: 0, para: HOST, offset, cell: vec![CellStep { control: 0, cell: i, para }] }
}

fn table_mut(core: &mut DocumentCore) -> &mut Table {
    match core.document_mut().sections[0].paragraphs[HOST as usize].controls.first_mut() {
        Some(Control::Table(t)) => t,
        _ => panic!("표가 아님"),
    }
}

/// 줄마다 10칸인 표. `marked`면 앞 `marked`칸의 글 앞에 책갈피가 있어 그 칸은 문단 조각으로만 되돌릴 수 있다.
fn doc(rows: u16, marked: usize, hwpx: bool) -> Vec<u8> {
    let o = big_table_fixture(false, rows);
    let mut core = DocumentCore::from_bytes(&o).expect("열기");
    core.document_mut().sections[0].raw_stream = None;
    for c in table_mut(&mut core).cells.iter_mut().take(marked) {
        let p = &mut c.paragraphs[0];
        p.char_offsets.iter_mut().for_each(|o| *o += 8);
        p.char_count += 8;
        p.controls.insert(0, Control::Bookmark(Bookmark { name: "자리".into() }));
        p.ctrl_data_records.insert(0, None);
    }
    if hwpx { core.export_hwpx_native() } else { core.export_hwp_native() }.expect("내보내기")
}

/// 화면이 칸 묶음을 붙일 때 보내는 것과 같은 명령: 칸마다 지우고 넣는다.
fn fill(e: &DocEngine, cells: std::ops::Range<u32>, text: impl Fn(u32) -> String) -> Vec<EditCmd> {
    let Some(Control::Table(t)) = e.core_for_test().document().sections[0].paragraphs[HOST as usize].controls.first() else {
        panic!("표가 아님")
    };
    cells
        .flat_map(|i| {
            let ps = &t.cells[i as usize].paragraphs;
            let end = cell(i, ps.len() as u32 - 1, ps[ps.len() - 1].text.chars().count() as u32);
            [EditCmd::DeleteRange { from: cell(i, 0, 0), to: end }, EditCmd::InsertText { at: cell(i, 0, 0), text: text(i) }]
        })
        .collect()
}

/// 제품 저장 길: 내보내기 → 병합 → 단위 검사 → 검증.
fn save(e: &mut DocEngine) -> Vec<u8> {
    let snap = e.export_for_save().expect("내보내기");
    let (out, _) = merge(&snap.base, &snap.r1, &snap.journal, &PreserveOptions::default()).expect("병합");
    verify_units(&snap.base, &out, &snap.r1, &snap.journal).expect("단위 검사");
    verify(&out, &snap.r1, &snap.text, &snap.pictures, &snap.shapes).expect("검증");
    out
}

fn open(o: &[u8], hwpx: bool) -> DocEngine {
    let mut e = DocEngine::open(o).expect("열기");
    if hwpx {
        e.force_editable_for_test();
    }
    e
}

/// 칸 하나의 문단마다 글과 컨트롤 수.
type CellText = Vec<(String, usize)>;

/// 표의 칸들.
fn cells(e: &DocEngine) -> Vec<CellText> {
    let ps = &e.core_for_test().document().sections[0].paragraphs;
    let t = ps.iter().find_map(|p| p.controls.iter().find_map(|c| if let Control::Table(t) = c { Some(t) } else { None })).expect("표");
    t.cells.iter().map(|c| c.paragraphs.iter().map(|p| (p.text.clone(), p.controls.len())).collect()).collect()
}

/// 본문 문단의 글.
fn body_texts(e: &DocEngine) -> Vec<String> {
    e.core_for_test().document().sections[0].paragraphs.iter().map(|p| p.text.clone()).collect()
}

fn views(e: &DocEngine) -> (usize, usize, usize) {
    let of = |f: fn(&UndoView) -> bool| e.last_applied_for_test().iter().filter(|a| f(&a.undo)).count();
    let (frag, held) = (of(|u| matches!(u, UndoView::Fragment { .. })), of(|u| matches!(u, UndoView::Held)));
    (frag, held, e.last_applied_for_test().len() - frag - held)
}

/// 되돌리고 다시 하기를 두 번 돌려 본다. 되돌리면 글과 저장본이 고치기 전 그대로고, 다시 하면 고친 뒤 그대로다.
fn there_and_back(e: &mut DocEngine, before: (&[u8], &[CellText], &[String]), now: u64, why: &str) {
    let after = (cells(e), body_texts(e), save(e), e.journal().clone());
    for round in 0..2u64 {
        e.undo(now + 1000 * round).unwrap().unwrap_or_else(|| panic!("{why}: 되돌릴 것이 있어야 함"));
        assert_eq!(cells(e), before.1, "{why}: 되돌린 칸");
        assert_eq!(body_texts(e), before.2, "{why}: 되돌린 본문");
        assert!(save(e) == before.0, "{why}: 되돌린 저장본");
        e.redo(now + 1000 * round + 500).unwrap().unwrap_or_else(|| panic!("{why}: 다시 할 것이 있어야 함"));
        assert_eq!((cells(e), body_texts(e)), (after.0.clone(), after.1.clone()), "{why}: 다시 한 글");
        assert!(save(e) == after.2, "{why}: 다시 한 저장본");
        assert_eq!(e.journal(), &after.3, "{why}: 다시 한 지도");
    }
    e.undo(now + 5000).unwrap().expect("되돌리기");
    assert!(save(e) == before.0, "{why}: 끝으로 되돌린 저장본");
}

/// 책갈피가 든 칸 50개를 한 번에 갈아 끼워도 되돌리기 한 번에 모두 돌아온다. 조각은 하나만 잡는다.
#[test]
fn filling_many_marked_cells_is_one_undo() {
    for hwpx in [false, true] {
        let o = doc(5, 50, hwpx);
        let mut e = open(&o, hwpx);
        e.apply(&[EditCmd::InsertText { at: body(0, 0), text: "먼저".into() }], 0).unwrap();
        let (first, was, texts) = (save(&mut e), cells(&e), body_texts(&e));
        assert_eq!(was[7][0], ("0-7".into(), 1), "책갈피가 있다");
        let cmds = fill(&e, 0..50, |i| format!("새{i}"));
        e.apply(&cmds, 10_000).expect("채우기");
        assert_eq!(views(&e), (1, 99, 0), "hwpx {hwpx}: 조각 하나와 덮인 명령들");
        assert_eq!(cells(&e)[49][0].0, "새49");
        there_and_back(&mut e, (&first, &was, &texts), 20_000, "채우기");
        // 앞서 한 고침도 남아 있다.
        e.undo(40_000).unwrap().expect("앞 고침 되돌리기");
        assert!(save(&mut e) == o, "hwpx {hwpx}: 받은 바이트");
        assert!(e.undo(50_000).unwrap().is_none());
    }
}

/// 컨트롤이 없는 칸도 많으면 조각 하나로 되돌린다. 적으면 지금처럼 명령마다 되돌린다.
#[test]
fn many_plain_cells_share_one_fragment() {
    for (cells_n, want) in [(50u32, (0, 0, 100)), (120, (1, 239, 0))] {
        let o = doc(12, 0, false);
        let mut e = open(&o, false);
        let (was, texts) = (cells(&e), body_texts(&e));
        let cmds = fill(&e, 0..cells_n, |i| format!("새{i}"));
        e.apply(&cmds, 0).expect("채우기");
        assert_eq!(views(&e), want, "칸 {cells_n}");
        there_and_back(&mut e, (&o, &was, &texts), 10_000, "많은 칸");
        assert_eq!(e.journal().section(0), None, "손대기 전 지도");
    }
}

/// 본문 문단 수가 바뀌는 명령, 칸 문단을 나누고 합치는 명령, 모양 명령이 섞여도 하나로 되돌아온다.
#[test]
fn mixed_requests_undo_and_redo_as_one() {
    for hwpx in [false, true] {
        let o = doc(3, 30, hwpx);
        let del = |i: u32| EditCmd::DeleteRange { from: cell(i, 0, 0), to: cell(i, 0, 2) };
        let ins = |i: u32, t: &str| EditCmd::InsertText { at: cell(i, 0, 0), text: t.into() };
        let bold = |i: u32| EditCmd::FormatChars {
            start: cell(i, 0, 0),
            end: cell(i, 0, 1),
            props: CharProps { bold: Some(true), ..Default::default() },
        };
        let shift = |c: EditCmd, para: u32| {
            let mv = |mut p: TextPos| {
                p.para = para;
                p
            };
            match c {
                EditCmd::DeleteRange { from, to } => EditCmd::DeleteRange { from: mv(from), to: mv(to) },
                EditCmd::InsertText { at, text } => EditCmd::InsertText { at: mv(at), text },
                c => c,
            }
        };
        let split = |at: TextPos| EditCmd::SplitParagraph { at };
        let join = |at: TextPos| EditCmd::JoinWithPrevious { at };
        let cases: Vec<(&str, Vec<EditCmd>)> = vec![
            ("칸 나누고 합치기", vec![del(0), ins(0, "가나다"), split(cell(0, 0, 1)), split(cell(0, 1, 1)), join(cell(0, 1, 0)), del(1)]),
            ("모양이 끼임", vec![del(0), ins(0, "가"), bold(0), del(1), ins(1, "나"), bold(1), bold(2)]),
            ("앞 문단을 나눔", vec![del(0), split(body(0, 2)), shift(del(1), 2), shift(ins(1, "나"), 2), shift(del(2), 2)]),
            ("앞 문단을 나눴다 합침", vec![del(0), split(body(0, 2)), shift(del(1), 2), join(body(1, 0)), del(2), ins(2, "다")]),
            ("뒤 문단을 나눔", vec![split(body(2, 1)), del(0), ins(0, "가"), split(body(3, 1)), del(1), join(body(3, 0)), del(2), split(cell(3, 0, 1))]),
            ("다른 문단 글", vec![del(0), EditCmd::InsertText { at: body(0, 0), text: "앞".into() }, del(1), EditCmd::DeleteRange { from: body(0, 0), to: body(0, 2) }, del(2)]),
        ];
        for (k, (name, cmds)) in cases.into_iter().enumerate() {
            let why = format!("hwpx {hwpx}, {name}");
            let mut e = open(&o, hwpx);
            let (was, texts) = (cells(&e), body_texts(&e));
            e.apply(&cmds, 1000).unwrap_or_else(|x| panic!("{why}: {x:?}"));
            there_and_back(&mut e, (&o, &was, &texts), 10_000 * (k as u64 + 1), &why);
            assert_eq!(e.journal().section(0), None, "{why}: 손대기 전 지도");
        }
    }
}

fn chars(at: TextPos, to: u32, props: CharProps) -> EditCmd {
    EditCmd::FormatChars { end: TextPos { offset: to, ..at.clone() }, start: at, props }
}

fn paras(from: TextPos, to: TextPos, props: ParaProps) -> EditCmd {
    EditCmd::FormatParas { start: from, end: to, props }
}

/// 고른 칸마다 모양을 주면 표의 사본은 되돌리기 하나에 하나다(칸 수와 표 크기의 곱으로 자라지 않는다). 이미 그 값인 칸, 같은 칸을 두 번
/// 고치는 명령, 다른 문단이 섞여도 하나씩 따로 한 것과 같고, 되돌리면 받은 그대로고, 중간에 실패하면 아무것도 바뀌지 않는다.
#[test]
fn looks_on_many_cells_keep_one_copy() {
    let bold = || CharProps { bold: Some(true), ..Default::default() };
    let big = || CharProps { size: Some(1800), ..bold() };
    let pen = || CharProps { shade: Some("#ffff00".into()), strike: Some(true), ..big() };
    let middle = || ParaProps { align: Some(Align::Center), ..Default::default() };
    let airy = || ParaProps { space_before: Some(600), indent: Some(500), ..middle() };
    for hwpx in [false, true] {
        let o = doc(12, 0, hwpx);
        let mut e = open(&o, hwpx);
        // 세 칸에 하나는 이미 큰 글자다.
        let early: Vec<EditCmd> = (0..120).step_by(3).map(|i| chars(cell(i, 0, 0), 2, big())).collect();
        e.apply(&early, 0).expect("앞 모양");
        assert_eq!(e.look_copies_for_test(), (1, 1), "hwpx {hwpx}: 앞 모양");
        let (first, was, texts, journal) = (save(&mut e), cells(&e), body_texts(&e), e.journal().clone());
        let brush = e.copy_format(&cell(3, 0, 0), &cell(3, 0, 1)).expect("뜨기");
        let paste = |at: TextPos| EditCmd::PasteFormat { end: TextPos { offset: 2, ..at.clone() }, start: at, brush: Some(brush.clone()) };
        // 칸 `n`개에 저마다 할 일.
        let each = |n: u32, f: &dyn Fn(TextPos) -> Vec<EditCmd>| (0..n).flat_map(|i| f(cell(i, 0, 0))).collect::<Vec<_>>();
        let around = |n: u32| {
            let mut all = vec![chars(body(0, 0), 2, big())];
            all.extend(each(n, &|at| vec![chars(at, 2, pen())]));
            all.extend([paras(body(0, 0), body(2, 0), middle()), chars(body(2, 0), 1, pen())]);
            all.extend(each(n, &|at| vec![paras(at.clone(), at, airy())]));
            all
        };
        type Make<'a> = Box<dyn Fn(u32) -> Vec<EditCmd> + 'a>;
        let cases: [(&str, Make, (usize, usize)); 5] = [
            ("크기", Box::new(|n| each(n, &|at| vec![chars(at, 2, big())])), (1, 1)),
            ("크기와 꾸밈, 정렬", Box::new(|n| each(n, &|at| vec![chars(at.clone(), 2, pen()), paras(at.clone(), at, middle())])), (1, 1)),
            ("간격 뒤에 다시 정렬", Box::new(|n| each(n, &|at| vec![paras(at.clone(), at.clone(), airy()), chars(at.clone(), 1, big()), paras(at.clone(), at, middle())])), (1, 1)),
            ("서식 붙이기", Box::new(|n| each(n, &|at| vec![paste(at)])), (1, 1)),
            ("본문과 칸", Box::new(around), (1, 3)),
        ];
        for (k, (name, make, want)) in cases.into_iter().enumerate() {
            let why = format!("hwpx {hwpx}, {name}");
            let looks = |e: &DocEngine| format!("{:?}", e.core_for_test().document().sections[0].paragraphs);
            let (mut once, mut apart) = (open(&first, hwpx), open(&first, hwpx));
            once.apply(&make(7), 0).expect(&why);
            make(7).iter().for_each(|c| drop(apart.apply(std::slice::from_ref(c), 0).expect(&why)));
            assert!(looks(&once) == looks(&apart), "{why}: 하나씩 한 것과 같은 모형");
            assert!(save(&mut once) == save(&mut apart), "{why}: 하나씩 한 것과 같은 저장본");

            // 명령이 200개를 넘는 것도 있다.
            let (cmds, now) = (make(110), 10_000 * (k as u64 + 1));
            let mut wrong = cmds.clone();
            wrong.push(chars(cell(0, 5, 0), 1, bold()));
            assert_eq!(e.apply(&wrong, now).unwrap_err().code, ErrorCode::BadPosition, "{why}");
            assert!(save(&mut e) == first, "{why}: 실패하면 그대로");
            assert_eq!(e.journal(), &journal, "{why}: 실패한 뒤 지도");
            e.apply(&cmds, now).unwrap_or_else(|x| panic!("{why}: {x:?}"));
            assert_eq!(e.look_copies_for_test(), want, "{why}: 사본");
            there_and_back(&mut e, (&first, &was, &texts), now + 1, &why);
            e.redo(now + 9_000).unwrap().expect("다시 하기");
            assert_eq!(e.look_copies_for_test(), want, "{why}: 다시 한 뒤의 사본");
            e.undo(now + 9_100).unwrap().expect("되돌리기");
        }
        assert!(save(&mut e) == first, "hwpx {hwpx}: 모두 되돌린 저장본");
        e.undo(100_000).unwrap().expect("앞 모양 되돌리기");
        assert!(save(&mut e) == o, "hwpx {hwpx}: 받은 바이트");
    }
}

/// 나눠 쓰는 조각을 잡은 뒤 중간에 실패하면 문서와 지도, 앞 기록이 그대로다.
#[test]
fn failing_midway_leaves_everything_as_it_was() {
    for (rows, marked) in [(5u16, 50usize), (12, 0)] {
        let o = doc(rows, marked, false);
        let mut e = open(&o, false);
        e.apply(&[EditCmd::InsertText { at: body(0, 0), text: "먼저".into() }], 0).unwrap();
        let (first, was, journal) = (save(&mut e), cells(&e), e.journal().clone());
        let mut cmds = fill(&e, 0..u32::from(rows) * 10, |i| format!("새{i}"));
        cmds.push(EditCmd::InsertText { at: cell(0, 5, 0), text: "없는 문단".into() });
        assert_eq!(e.apply(&cmds, 10_000).unwrap_err().code, ErrorCode::BadPosition);
        assert_eq!(cells(&e), was);
        assert_eq!(e.journal(), &journal);
        assert!(save(&mut e) == first);
        e.undo(20_000).unwrap().expect("앞 기록은 그대로");
        assert!(save(&mut e) == o);
    }
}

fn rss_mb() -> (u64, u64) {
    let s = std::fs::read_to_string("/proc/self/status").unwrap_or_default();
    let of = |k: &str| s.lines().find(|l| l.starts_with(k)).and_then(|l| l.split_whitespace().nth(1)).and_then(|v| v.parse::<u64>().ok()).unwrap_or(0) / 1024;
    (of("VmRSS:"), of("VmHWM:"))
}

#[test]
#[ignore = "재기"]
fn fill_timing() {
    for (rows, marked) in [(50u16, 0usize), (100, 0), (200, 0), (50, 500), (100, 1000)] {
        let o = doc(rows, marked, false);
        let mut e = DocEngine::open(&o).expect("열기");
        // 첫 고침이 드는 준비는 빼고 잰다.
        e.apply(&[EditCmd::InsertText { at: body(0, 0), text: "가".into() }], 0).unwrap();
        let n = u32::from(rows) * 10;
        let cmds = fill(&e, 0..n, |i| format!("새 글 {i}"));
        let before = rss_mb();
        let t = Instant::now();
        e.apply(&cmds, 10_000).expect("채우기");
        let (fill_ms, after) = (t.elapsed().as_millis(), rss_mb());
        let t = Instant::now();
        let undone = e.undo(20_000).expect("되돌리기").is_some();
        let undo_ms = t.elapsed().as_millis();
        let t = Instant::now();
        let redone = e.redo(30_000).expect("다시 하기").is_some();
        println!("칸 {n} (책갈피 {marked}): 채우기 {fill_ms}ms, 되돌리기 {undone} {undo_ms}ms, 다시 하기 {redone} {}ms, 기억 {before:?} -> {after:?} MB", t.elapsed().as_millis());
    }
}
