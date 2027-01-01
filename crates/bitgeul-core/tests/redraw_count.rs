#![cfg(feature = "testkit")]
//! 베껴 그리는 표가 있는 문서에서 쪽을 몇 번 짓는가(`redraw::Kept`). 답이 맞는지는 `page_redraw`가 본다.
//!
//! 이런 문서는 쪽을 새로 지을 때마다 rhwp의 셈을 버려야 하고, 버리면 그려 둔 쪽도 사라진다. 아무 데서나 버리면 글자 하나에 같은 쪽을 여러 번
//! 짓는다. 시간은 기계에 달려 있어 rhwp가 세는 짓기 수로 지킨다. 프로세스 전체의 수를 보고 버릴지를 정하므로 시험은 이 파일에 하나만 둔다.

use std::time::Instant;

use bitgeul_core::engine::DocEngine;
use bitgeul_core::protocol::{CellStep, EditCmd, Motion, TextPos};
use bitgeul_core::testkit::{big_table_fixture, hwp_fixture};
use rhwp::diagnostics::perf_counters::page_tree_builds;
use rhwp::model::control::Control;
use rhwp::model::table::TablePageBreak;
use rhwp::DocumentCore;

/// 문단 `para`에 표가 든 글상자를 붙인다. 표는 문서 끝에 만든 것을 옮긴다.
fn put_box(d: &mut DocumentCore, para: usize) {
    let chars = |d: &DocumentCore, para: usize| d.document().sections[0].paragraphs[para].text.chars().count();
    let end = chars(d, para);
    d.create_shape_control_native(0, para, end, 20000, 9000, 30000, 12000, false, "InFrontOfText", "textbox", false, false, &[]).expect("글상자");
    let last = d.document().sections[0].paragraphs.len() - 1;
    let end = chars(d, last);
    d.split_paragraph_native(0, last, end, None).expect("빈 문단");
    d.create_table_native(0, last + 1, 0, 1, 2).expect("표");
    d.insert_text_in_cell_native(0, last + 1, 0, 0, 0, 0, "칸 글").expect("칸 글");
    let paras = &mut d.document_mut().sections[0].paragraphs;
    let table = paras.drain(last + 1..).next().expect("표 문단");
    let shape = paras[para].controls.iter_mut().find_map(|c| if let Control::Shape(s) = c { Some(s) } else { None }).expect("도형");
    shape.drawing_mut().and_then(|d| d.text_box.as_mut()).expect("글상자").paragraphs.push(table);
}

fn at(para: u32, cell: Vec<CellStep>) -> TextPos {
    TextPos { section: 0, para, offset: 1, cell }
}

/// 다섯 쪽 문서의 셋째 쪽. 넷째 쪽에 표가 든 글상자가 있다.
fn boxed() -> (Vec<u8>, TextPos) {
    let mut d = DocumentCore::from_bytes(&hwp_fixture(5)).expect("열기");
    put_box(&mut d, 30);
    (d.export_hwp_native().expect("저장"), at(23, vec![]))
}

/// 다섯 쪽 문서의 셋째 쪽. 거기에 미주와 표가 있다.
fn noted() -> (Vec<u8>, TextPos) {
    let mut d = DocumentCore::from_bytes(&hwp_fixture(5)).expect("열기");
    d.split_paragraph_native(0, 25, 0, None).expect("빈 문단");
    d.create_table_native(0, 25, 0, 3, 3).expect("표");
    d.insert_endnote_native(0, 20, 2).expect("미주");
    (d.export_hwp_native().expect("저장"), at(23, vec![]))
}

/// 두 쪽에 걸친 60줄 표의 가운데 칸. 표 앞 문단에 표가 든 글상자가 있다.
fn big() -> (Vec<u8>, TextPos) {
    let mut d = DocumentCore::from_bytes(&big_table_fixture(false, 60)).expect("열기");
    put_box(&mut d, 0);
    let Control::Table(t) = &mut d.document_mut().sections[0].paragraphs[1].controls[0] else { unreachable!() };
    t.page_break = TablePageBreak::CellBreak;
    (d.export_hwp_native().expect("저장"), at(1, vec![CellStep { control: 0, cell: 302, para: 0 }]))
}

/// 한 일마다의 가장 많은 짓기 수.
#[derive(Clone, Copy)]
struct Most {
    /// 글자 하나: 고침과 커서, 그 쪽의 그림, 그 쪽과 앞뒤 쪽의 표·그림 목록.
    typing: u64,
    /// 그 뒤의 첫 화살표. 앞뒤 쪽의 목록을 읽느라 커서 쪽의 나무를 버렸다.
    first_arrow: u64,
    /// 오른쪽, 왼쪽, 줄 끝.
    arrow: u64,
    vertical: u64,
    /// 끌기의 첫 걸음(누르기와 선택).
    first_drag: u64,
    drag: u64,
}

fn check(name: &str, (o, at): (Vec<u8>, TextPos), most: &Most) {
    let mut e = DocEngine::open(&o).expect("열기");
    let page = e.caret_rect(&at).expect("커서").expect("네모").page;
    let near: Vec<u32> = (page.saturating_sub(1)..=page + 1).filter(|p| *p < e.page_count()).collect();
    // 첫 고침은 저장 기준을 만들며 첫 쪽을 그린다(문서마다 한 번. 화면이 이미 그렸으면 그것을 쓴다).
    e.ensure_base_for_test().expect("저장 기준");
    let mut over = Vec::new();
    let mut count = |what: String, most: u64, e: &mut DocEngine, f: &mut dyn FnMut(&mut DocEngine)| {
        let (from, start) = (page_tree_builds(), Instant::now());
        f(e);
        let built = page_tree_builds() - from;
        println!("{name} {what}: {built}번 {:.1}ms", start.elapsed().as_secs_f64() * 1000.0);
        if built > most {
            over.push(format!("{name} {what}: {built} > {most}"));
        }
    };
    for k in 0..2 {
        count(format!("글자 {k}"), most.typing, &mut e, &mut |e| {
            let r = e.apply(&[EditCmd::InsertText { at: at.clone(), text: "가".into() }], k).expect("치기");
            assert_eq!(r.caret.rect.expect("네모").page, page);
            e.render_svg(page).expect("그림");
            e.tables(&near).expect("표 목록");
            e.pictures(&near).expect("그림 목록");
        });
    }
    let mut arrow = |motion: Motion, most: u64, e: &mut DocEngine| {
        count(format!("{motion:?}"), most, e, &mut |e| {
            e.move_from(&at, None, motion, None).expect("이동").rect.expect("네모");
        });
    };
    arrow(Motion::Right, most.first_arrow, &mut e);
    for motion in [Motion::Right, Motion::Left, Motion::LineEnd] {
        arrow(motion, most.arrow, &mut e);
    }
    for motion in [Motion::Down, Motion::Up] {
        arrow(motion, most.vertical, &mut e);
    }
    let r = e.caret_rect(&at).expect("커서").expect("네모");
    for k in 1..4u8 {
        let most = if k == 1 { most.first_drag } else { most.drag };
        count(format!("끌기 {k}"), most, &mut e, &mut |e| {
            let to = e.hit(page, r.x + 6.0 * f32::from(k), r.y + r.height / 2.0).expect("누르기").expect("자리");
            e.select(&at, &to.pos).expect("선택");
        });
    }
    assert!(over.is_empty(), "{over:?}");
}

/// 셈을 버리지 않던 때는 글자 3·3·4, 화살표 0, 위아래 1·1·0, 끌기 1·0·3번이었고, 아무 데서나 버리면 글자 8, 화살표 1~2, 위아래 2~3, 끌기
/// 1~4번이다.
#[test]
fn a_page_is_built_no_more_than_it_must() {
    let body = Most { typing: 3, first_arrow: 1, arrow: 0, vertical: 2, first_drag: 2, drag: 0 };
    // 뒤 쪽의 글상자에 든 표도 목록에 실으므로, 그 위에 덮인 것을 알려고 그 쪽을 한 번 더 짓는다.
    check("글상자", boxed(), &Most { typing: 4, ..body });
    check("미주", noted(), &body);
    // 칸의 선택은 rhwp가 표가 걸친 쪽을 늘 새로 짓는다.
    check("큰 표", big(), &Most { typing: 4, vertical: 0, first_drag: 4, drag: 3, ..body });
}
