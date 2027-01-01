//! 용지의 여백을 바꾼 뒤 이어서 고친 문서: 저장이 되고, 다시 연 저장본이 화면과 같은가.
//! `cargo test -p bitgeul-core --all-features --test page_then_edit`
//!
//! 본문 폭이 바뀐 구역은 rhwp가 줄을 모두 다시 재고, hwpx에는 그 줄이 적히지 않아 다시 열 때 또 잰다. 그 뒤에 무엇을 고치든 화면의 줄은 다시
//! 열어 잰 줄과 같아야 한다(`engine/page_fit.rs`).
#![cfg(feature = "testkit")]

use bitgeul_core::blank::blank_bytes;
use bitgeul_core::engine::DocEngine;
use bitgeul_core::preserve::look_walk;
use bitgeul_core::protocol::{CellRange, CellStep, DocFormat, EditCmd, PicRef, Placement, TablePlacement, TextPos};
use bitgeul_core::testkit::png_bytes;
use rhwp::model::control::Control;
use std::io::Cursor;

/// 10mm.
const CM: i32 = 2834;

fn open(bytes: &[u8]) -> DocEngine {
    DocEngine::open(bytes).expect("열기")
}

fn body(para: u32, offset: u32) -> TextPos {
    TextPos { section: 0, para, offset, cell: vec![] }
}

/// 본문 문단 1의 표에서 칸 `cell`의 문단 `para`.
fn cell(cell: u32, para: u32, offset: u32) -> TextPos {
    TextPos { cell: vec![CellStep { control: 0, cell, para }], ..body(1, offset) }
}

/// 새 문서에 문단 셋을 쓰고, 둘째를 글자처럼 놓인 2×2 표로 둔 문서.
fn tabled(format: DocFormat) -> Vec<u8> {
    let mut e = open(&blank_bytes(format).expect("빈 문서"));
    let put = |at: TextPos, text: &str| EditCmd::InsertText { at, text: text.into() };
    e.apply(&[put(body(0, 0), "표 앞 문단"), EditCmd::SplitParagraph { at: body(0, 6) }], 0).expect("글");
    e.apply(&[EditCmd::TableCreate { at: body(1, 0), rows: 2, cols: 2 }], 10_000).expect("표");
    e.apply(&[EditCmd::TableSet { table: table(), width: None, height: None, dx: 0, dy: 0, placement: Some(TablePlacement::Inline) }], 20_000).expect("글자처럼");
    for (i, word) in ["하나", "둘째", "셋째", "넷째"].into_iter().enumerate() {
        e.apply(&[put(cell(i as u32, 0, 0), word)], 30_000 + 10_000 * i as u64).expect("칸 글");
    }
    let last = e.core_for_test().document().sections[0].paragraphs.len() as u32 - 1;
    e.apply(&[put(body(last, 0), "표 뒤 문단")], 90_000).expect("뒤 글");
    saved(&mut e, "만든 문서")
}

/// rhwp가 hwp에서 옮긴 것이라는 표지를 뗀 hwpx. 한/글이 쓴 hwpx처럼, 줄이 없는 문단을 열 때 새로 잰다.
fn received(hwpx: &[u8]) -> Vec<u8> {
    let mut from = zip::ZipArchive::new(Cursor::new(hwpx)).expect("zip");
    let mut to = zip::ZipWriter::new(Cursor::new(Vec::new()));
    for i in 0..from.len() {
        let f = from.by_index_raw(i).expect("항목");
        if !f.name().expect("이름").starts_with("META-INF/rhwp-") {
            to.raw_copy_file(f).expect("항목 옮기기");
        }
    }
    to.finish().expect("zip 끝").into_inner()
}

/// 첫 구역의 오른쪽 여백을 `by`만큼 늘리거나 줄인다.
fn margin(e: &mut DocEngine, by: i32) -> EditCmd {
    let p = e.page_setup(0).expect("용지");
    let mut margins = p.margins;
    margins.right = (i64::from(margins.right) + i64::from(by)) as _;
    EditCmd::SetPage { section: p.section, width: p.width, height: p.height, landscape: p.landscape, margins }
}

/// 제품의 저장 길(파일 쓰기 빼고)로 저장한 것이 화면과 같다.
fn saved(e: &mut DocEngine, what: &str) -> Vec<u8> {
    let snap = e.export_for_save().expect("내보내기");
    let out = snap.merged().unwrap_or_else(|x| panic!("{what}: 병합 {x:?}"));
    snap.check(&out).unwrap_or_else(|x| panic!("{what}: 저장 거절 {x:?}"));
    let all: Vec<u32> = (0..e.core_for_test().document().sections.len() as u32).collect();
    let mut again = open(&out);
    assert_eq!(e.page_count(), again.page_count(), "{what}: 쪽 수");
    assert_eq!(lines(e), lines(&again), "{what}: 다시 연 저장본의 줄");
    assert_eq!(look_walk(e.core_mut_for_test(), &all), look_walk(again.core_mut_for_test(), &all), "{what}: 다시 연 저장본");
    out
}

/// 첫 구역 문단마다 줄의 자리와 높이.
fn lines(e: &DocEngine) -> Vec<Vec<(i32, i32)>> {
    e.core_for_test().document().sections[0].paragraphs.iter().map(|p| p.line_segs.iter().map(|l| (l.vertical_pos, l.line_height)).collect()).collect()
}

/// 여백을 바꾸고 `steps`를 차례로 한다. 걸음마다 저장본이 화면과 같고, 되돌리고 다시 해도 그 화면이다.
fn walk(o: &[u8], by: i32, steps: &[Vec<EditCmd>], what: &str) {
    let mut e = open(o);
    let picture = e.put_picture(png_bytes(44, 30)).expect("그림").name;
    let m = margin(&mut e, by);
    e.apply(&[m], 0).unwrap_or_else(|x| panic!("{what}: 용지 {x:?}"));
    saved(&mut e, what);
    let mut seen = vec![lines(&e)];
    for (i, cmds) in steps.iter().enumerate() {
        let mut cmds = cmds.clone();
        for c in &mut cmds {
            if let EditCmd::InsertPicture { name, .. } = c {
                name.clone_from(&picture);
            }
        }
        e.apply(&cmds, 10_000 * (i as u64 + 1)).unwrap_or_else(|x| panic!("{what} {i}: {x:?}"));
        saved(&mut e, &format!("{what} {i}"));
        seen.push(lines(&e));
    }
    for i in (0..steps.len()).rev() {
        e.undo(1_000_000).expect("되돌리기").expect("되돌릴 것");
        let what = format!("{what}: {i}까지 되돌림");
        saved(&mut e, &what);
        assert_eq!(lines(&e), seen[i], "{what}: 줄");
    }
    for (i, want) in seen.iter().enumerate().skip(1) {
        e.redo(2_000_000).expect("다시 하기").expect("다시 할 것");
        let what = format!("{what}: {i}까지 다시 함");
        saved(&mut e, &what);
        assert_eq!(lines(&e), *want, "{what}: 줄");
    }
    for _ in 0..=steps.len() {
        e.undo(3_000_000).expect("되돌리기").expect("되돌릴 것");
    }
    let snap = e.export_for_save().expect("내보내기");
    assert!(snap.merged().expect("병합") == o, "{what}: 모두 되돌리면 받은 바이트");
}

/// 본문 문단 1의 표에 적힌 높이.
fn high(e: &DocEngine) -> u32 {
    let Control::Table(t) = &e.core_for_test().document().sections[0].paragraphs[1].controls[0] else { panic!("표") };
    t.common.height
}

/// 글자처럼 놓인 표의 칸이 자라거나 표의 줄이 줄면 표가 놓인 줄과 아래 글도 그만큼 옮겨진다. rhwp는 스스로 잰 줄을 건너뛰어, 여백을 바꾼 hwpx에서는
/// 표만 자라고 아래 글이 옛 자리에 남았다(저장은 거절되었다).
#[test]
fn a_table_in_the_line_still_pushes_the_text_below() {
    let enter = |c: u32| EditCmd::SplitParagraph { at: cell(c, 0, 2) };
    let text = |c: u32| EditCmd::InsertText { at: cell(c, 0, 0), text: "칸에 더 넣는 글 ".repeat(9) };
    let picture = |w, h, placement| EditCmd::InsertPicture { at: cell(3, 0, 0), name: String::new(), width: Some(w), height: Some(h), placement };
    let row = |below| EditCmd::TableInsertRow { table: table(), row: 1, below };
    let gone = EditCmd::TableDeleteRows { table: table(), top: 1, bottom: 1 };
    let made = tabled(DocFormat::Hwpx);
    for (kind, o) in [("받은 hwpx", received(&made)), ("새 hwpx", made), ("hwp", tabled(DocFormat::Hwp))] {
        for by in [CM, -CM] {
            let go = |steps: &[Vec<EditCmd>], what: &str| walk(&o, by, steps, &format!("{kind} {by} {what}"));
            go(&[vec![enter(2)], vec![enter(2)], vec![enter(1), enter(1)]], "칸 엔터");
            go(&[vec![text(3)], vec![EditCmd::InsertText { at: body(2, 1), text: "아래 글".into() }], vec![enter(3)]], "칸 글");
            go(&[vec![picture(5000, 4000, Placement::Inline)], vec![enter(2)]], "칸 그림");
            go(&[vec![picture(5000, 12000, Placement::Wrap)]], "칸의 둘러싸기 그림");
            go(&[vec![row(true)], vec![enter(3)], vec![gone.clone()], vec![gone.clone()]], "줄 넣고 지우기");
        }
    }
}

fn table() -> PicRef {
    PicRef { section: 0, para: 1, cell: vec![], control: 0 }
}

/// 지금 문서를 한/글이 쓴 것처럼 칸의 줄까지 적은 hwpx로 낸다. `high`는 표에 적을 높이.
fn stored(e: &mut DocEngine, high: Option<u32>) -> Vec<u8> {
    // 글을 넣은 칸에는 줄이 생긴다.
    for c in 0..4 {
        e.apply(&[EditCmd::InsertText { at: cell(c, 0, 0), text: "칸".into() }], 50_000 + 10_000 * u64::from(c)).expect("칸 글");
    }
    let core = e.core_mut_for_test();
    let Control::Table(t) = &mut core.document_mut().sections[0].paragraphs[1].controls[0] else { panic!("표") };
    assert!(t.cells.iter().take(4).flat_map(|c| &c.paragraphs).all(|p| !p.line_segs.is_empty()));
    t.common.height = high.unwrap_or(t.common.height);
    t.cells.iter_mut().flat_map(|c| &mut c.paragraphs).flat_map(|p| &mut p.line_segs).for_each(|l| l.tag &= 0x7FFF_FFFF);
    received(&core.export_hwpx_native().expect("내보내기"))
}

/// 첫 구역 문단 1의 표가 그려진 높이(HWPUNIT).
fn drawn(e: &DocEngine) -> u32 {
    let boxes = e.core_for_test().get_table_cell_bboxes_at_page_native(0, 1, 0, 0).expect("칸 상자");
    let boxes: Vec<serde_json::Value> = serde_json::from_str(&boxes).expect("칸 상자");
    let of = |b: &serde_json::Value, k: &str| b[k].as_f64().expect("수");
    let (top, end) = boxes.iter().fold((f64::MAX, 0.0_f64), |(top, end), b| (top.min(of(b, "y")), end.max(of(b, "y") + of(b, "h"))));
    ((end - top) * 75.0).round() as u32
}

/// 조합하는 동안에도 같다: 자란 표의 칸에서 조합을 이어 가다 버리면 처음 줄이고, 확정하면 한 번에 친 것과 같다.
#[test]
fn composing_in_a_grown_cell_moves_the_text_below() {
    let o = received(&tabled(DocFormat::Hwpx));
    let long = "한글 조합을 길게 이어 가면 줄이 늘어난다 ".repeat(4);
    let mut e = open(&o);
    let m = margin(&mut e, CM);
    e.apply(&[m], 0).expect("용지");
    for (round, now) in [(0, 10_000), (1, 20_000)] {
        let before = lines(&e);
        for cut in [1, 30, 60, 90, 40, 90] {
            e.compose(&cell(2, 0, 1), &long.chars().take(cut).collect::<String>()).expect("조합");
        }
        let composed = lines(&e);
        assert!(composed[2] > before[2], "{round}: 아래 글이 내려간다");
        assert!(e.clear_composition().expect("조합 지우기"));
        assert_eq!(lines(&e), before, "{round}: 조합을 버리면 처음 줄");
        e.apply(&[EditCmd::InsertText { at: cell(2, 0, 1), text: long.chars().take(90).collect() }], now).expect("확정");
        assert_eq!(lines(&e), composed, "{round}: 확정한 글");
        saved(&mut e, &format!("{round}"));
    }
}

/// 자란 표를 도로 줄이면 아래 글도 도로 올라온다. 사이에 되돌리기가 끼어도 같다.
#[test]
fn a_table_grown_and_emptied_again_comes_back() {
    let o = received(&tabled(DocFormat::Hwpx));
    let mut e = open(&o);
    let m = margin(&mut e, CM);
    e.apply(&[m], 0).expect("용지");
    let first = (lines(&e), high(&e));
    for k in 0..3 {
        e.apply(&[EditCmd::SplitParagraph { at: cell(2, k, 0) }], 10_000 * u64::from(k + 1)).expect("엔터");
    }
    saved(&mut e, "세 번");
    assert!(high(&e) > first.1);
    e.undo(0).expect("되돌리기").expect("엔터");
    saved(&mut e, "하나 되돌림");
    for k in [2, 1] {
        e.apply(&[EditCmd::JoinWithPrevious { at: cell(2, k, 0) }], 100_000 * u64::from(k)).expect("합치기");
        saved(&mut e, &format!("{k} 합침"));
    }
    assert_eq!((lines(&e), high(&e)), first, "처음 줄");
}

/// 다른 줄에 빈 자리가 있는 표의 칸이 자라도 표가 그만큼 자라고 아래 글이 내려간다. rhwp는 글이 적힌 높이를 조금 넘는 표는 다른 줄의 빈 자리를 빼앗아
/// 적힌 높이에 눌러 그리는데(합친 칸이 자랄 때, 받을 때부터 눌려 있던 표), 다시 열 때 표가 놓인 줄은 누르지 않은 높이로 잰다.
#[test]
fn a_table_with_room_in_another_row_grows_too() {
    let mut e = open(&tabled(DocFormat::Hwpx));
    let row = |row, height| EditCmd::TableRowHeight { table: table(), top: row, bottom: row, height };
    let enter = |c: u32| vec![EditCmd::SplitParagraph { at: cell(c, 0, 0) }];
    // 줄 수는 그대로다.
    let typed = vec![EditCmd::InsertText { at: cell(0, 1, 0), text: "가".into() }];
    e.apply(&[row(0, 2000)], 0).expect("줄 높이");
    e.apply(&[row(1, 12_000)], 10_000).expect("줄 높이");
    let roomy = saved(&mut e, "만든 문서");
    e.apply(&[EditCmd::TableInsertRow { table: table(), row: 0, below: true }], 20_000).expect("줄 넣기");
    e.apply(&[EditCmd::TableMerge { table: table(), range: CellRange { top: 0, left: 0, bottom: 1, right: 0 } }], 30_000).expect("합치기");
    let merged = stored(&mut e, None);
    let mut e = open(&roomy);
    e.apply(&[enter(0), enter(0), enter(0)].concat(), 0).expect("엔터");
    let pressed = stored(&mut e, Some(14_000));
    for (kind, o, fits) in [("받은 hwpx", received(&roomy), true), ("새 hwpx", roomy, false), ("합친 칸", merged, true), ("눌린 hwpx", pressed, true)] {
        for by in [CM, -CM] {
            walk(&o, by, &[enter(0), enter(0), enter(2), typed.clone(), enter(0)], &format!("{kind} {by}"));
        }
        let mut e = open(&o);
        let was = (high(&e), drawn(&e));
        assert!(was.0.abs_diff(was.1) < 100, "{kind}: {was:?}");
        let m = margin(&mut e, CM);
        e.apply(&[m], 0).expect("용지");
        assert_eq!((high(&e), drawn(&e)), was, "{kind}: 여백만 바꾼 표");
        for k in 1..4 {
            e.apply(&enter(0), 10_000 * k).expect("엔터");
            let now = drawn(&e);
            let line = lines(&e)[1].first().map_or(now, |l| l.1 as u32);
            assert!(!fits || line.abs_diff(now) < 700, "{kind} {k}: 표 {now}, 줄 {line}");
        }
        assert!(!fits || drawn(&e) > was.1 + 1500, "{kind}: 표 {was:?} -> {}", drawn(&e));
    }
}
