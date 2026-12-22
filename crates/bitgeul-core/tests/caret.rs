//! 커서·선택·이동·글 꺼내기 시험(T4). `cargo test -p bitgeul-core --all-features --test caret`
//!
//! 시험 문서와 문단·칸 번호는 `testkit::EditFixture` 주석을 따른다.
#![cfg(feature = "testkit")]

use bitgeul_core::engine::DocEngine;
use bitgeul_core::protocol::{CaretRect, CaretZone, CellStep, EditCmd, Motion, TextPos};
use bitgeul_core::testkit::{edit_fixture, EditFixture};
use rhwp::document_core::native_interaction::{NativeInteractionError, NativeTextPosition};

fn open(kind: EditFixture) -> DocEngine {
    DocEngine::open(&edit_fixture(kind)).expect("열기")
}

fn body(section: u32, para: u32, offset: u32) -> TextPos {
    TextPos { section, para, offset, cell: Vec::new() }
}

/// 구역 0 최상위 문단 `para`의 칸 위치. `steps`는 바깥부터 `(control, cell, para)`.
fn cell(para: u32, steps: &[(u32, u32, u32)], offset: u32) -> TextPos {
    TextPos {
        section: 0,
        para,
        offset,
        cell: steps.iter().map(|&(control, cell, para)| CellStep { control, cell, para }).collect(),
    }
}

fn rect(e: &mut DocEngine, p: &TextPos) -> CaretRect {
    e.caret_rect(p).expect("커서 사각형").expect("사각형이 있어야 함")
}

/// 커서 사각형의 세로 가운데, 커서 바로 오른쪽(다음 글자 안쪽)을 누른다.
fn hit_at_caret(e: &mut DocEngine, p: &TextPos) -> TextPos {
    let r = rect(e, p);
    let c = e.hit(r.page, r.x + 0.5, r.y + r.height / 2.0).expect("히트").expect("글 위치");
    c.pos
}

fn mv(e: &mut DocEngine, p: &TextPos, m: Motion) -> TextPos {
    e.move_caret(p, m, None).expect("이동").pos
}

#[test]
fn hit_then_caret_roundtrip() {
    let mut e = open(EditFixture::Plain { pages: 1 });
    let p = body(0, 2, 3);
    assert_eq!(rect(&mut e, &p).page, 0);
    assert_eq!(hit_at_caret(&mut e, &p), p);
    e.hit(0, 1.0e9, 1.0e9).expect("쪽 밖 좌표도 오류가 아님");
    assert!(e.hit(1, 10.0, 10.0).is_err(), "없는 쪽");
}

#[test]
fn hit_in_cell_returns_cell_path() {
    let mut e = open(EditFixture::Table);
    let p = cell(1, &[(0, 1, 0)], 1); // "칸2"의 1
    assert_eq!(hit_at_caret(&mut e, &p), p);
}

#[test]
fn hit_in_nested_cell() {
    let mut e = open(EditFixture::Table);
    let p = cell(1, &[(0, 0, 1), (0, 0, 0)], 1); // "안칸"의 1
    let got = hit_at_caret(&mut e, &p);
    assert_eq!(got.cell.len(), 2);
    assert_eq!(got, p);
}

/// 쪽 가운데 세로줄을 훑어 `probe`가 참인 첫 y.
fn find_y(e: &DocEngine, probe: impl Fn(&rhwp::DocumentCore, f64, f64) -> bool) -> Option<(f32, f32)> {
    let page = e.pages()[0];
    let x = page.width / 2.0;
    let mut y = 0.5f32;
    while y < page.height {
        if probe(e.core_for_test(), f64::from(x), f64::from(y)) {
            return Some((x, y));
        }
        y += 2.0;
    }
    None
}

#[test]
fn hit_in_header_is_none_and_in_footnote_is_the_note() {
    let mut e = open(EditFixture::HeaderFooter);
    let (x, y) = find_y(&e, |c, x, y| {
        c.hit_test_header_footer_native(0, x, y).unwrap().contains("\"hit\":true")
    })
    .expect("머리말 영역");
    assert_eq!(e.hit(0, x, y).unwrap(), None);

    let mut e = open(EditFixture::Footnote);
    let (x, y) = find_y(&e, |c, x, y| c.hit_test_footnote_native(0, x, y).unwrap().contains("\"hit\":true"))
        .expect("각주 영역");
    // N6 ①부터 각주 영역은 그 각주의 글 자리다(번호 뒤에서 시작한다).
    let c = e.hit(0, x, y).unwrap().expect("각주 자리");
    let note = vec![CellStep { control: 0, cell: 0, para: 0 }];
    assert_eq!((c.pos.section, c.pos.para, &c.pos.cell, c.zone), (0, 1, &note, Some(CaretZone::Footnote)));
    assert!((2..=6).contains(&c.pos.offset) && c.rect.is_some(), "{c:?}");
}

#[test]
fn footnote_paragraph_falls_back() {
    let mut e = open(EditFixture::Footnote);
    let native = NativeTextPosition { section: 0, paragraph: 1, scalar_offset: 0, cell_path: Vec::new() };
    assert!(matches!(
        e.core_for_test().native_caret_rect(&native),
        Err(NativeInteractionError::Unsupported(_))
    ));
    assert!(e.caret_rect(&body(0, 1, 0)).unwrap().is_some());
    let s = e.select(&body(0, 1, 0), &body(0, 1, 5)).unwrap();
    assert!(!s.rects.is_empty());
    assert_eq!(s.focus, body(0, 1, 5));
    let down = e.move_caret(&body(0, 1, 0), Motion::Down, None).unwrap();
    assert_eq!(down.pos.para, 2);
    assert!(down.pos.cell.is_empty());
    assert!(down.preferred_x.is_some());
    // 물러선 커서·히트도 스칼라 순번이다(각주 번호는 세지 않는다).
    let len = e.core_for_test().get_paragraph_length_native(0, 1).unwrap() as u32;
    let got: Vec<u32> = (0..len).map(|o| hit_at_caret(&mut e, &body(0, 1, o)).offset).collect();
    assert_eq!(got, (0..len).collect::<Vec<_>>());
}

#[test]
fn left_right_by_grapheme() {
    let mut e = open(EditFixture::Plain { pages: 1 });
    e.apply(&[EditCmd::InsertText { at: body(0, 0, 0), text: "가😀e\u{301}".into() }], 0).unwrap();
    let mut p = body(0, 0, 0);
    let mut got = Vec::new();
    for _ in 0..3 {
        p = mv(&mut e, &p, Motion::Right);
        got.push(p.offset);
    }
    assert_eq!(got, [1, 2, 4]);
    assert_eq!(mv(&mut e, &body(0, 0, 4), Motion::Left), body(0, 0, 2));
    // 문단 경계를 넘는다.
    let len = e.core_for_test().get_paragraph_length_native(0, 0).unwrap() as u32;
    assert_eq!(mv(&mut e, &body(0, 0, len), Motion::Right), body(0, 1, 0));
    assert_eq!(mv(&mut e, &body(0, 1, 0), Motion::Left), body(0, 0, len));
    // 문서 처음에서 Left는 제자리.
    assert_eq!(mv(&mut e, &body(0, 0, 0), Motion::Left), body(0, 0, 0));
    let moved = e.move_caret(&body(0, 0, 0), Motion::Right, Some(5.0)).unwrap();
    assert_eq!(moved.preferred_x, None);
}

/// 좌우는 칸 처음·끝에서 제자리, 위아래는 칸 밖으로 나간다(조율자 결정: 위아래는 표를 넘나든다).
#[test]
fn left_right_stay_in_cell_up_down_leave() {
    let mut e = open(EditFixture::Table);
    let start = cell(1, &[(0, 1, 0)], 0); // "칸2" 처음
    let end = cell(1, &[(0, 1, 0)], 2); // "칸2" 끝
    assert_eq!(mv(&mut e, &start, Motion::Left), start);
    assert_eq!(mv(&mut e, &end, Motion::Right), end);
    // 칸 1(첫 행 오른쪽)에서 Up → 칸 밖, Down → 칸 1이 아닌 곳.
    let up = mv(&mut e, &start, Motion::Up);
    let down = mv(&mut e, &end, Motion::Down);
    eprintln!("칸2 처음 Up → {up:?}\n칸2 끝 Down → {down:?}");
    assert_ne!(up, start);
    assert_ne!(down, end);
    assert!(up.cell.is_empty() || up.cell[0].cell != 1, "{up:?}");
    assert!(down.cell.is_empty() || down.cell[0].cell != 1, "{down:?}");
    // 칸 안에서는 글자 단위로 움직인다.
    assert_eq!(mv(&mut e, &start, Motion::Right), cell(1, &[(0, 1, 0)], 1));
    // 칸 0: 문단 0 "칸1" 끝에서 Right → 문단 1(안쪽 표 문단, 글 없음) 처음.
    assert_eq!(mv(&mut e, &cell(1, &[(0, 0, 0)], 2), Motion::Right), cell(1, &[(0, 0, 1)], 0));
    // 본문 마지막 문단 끝.
    let last = body(0, 2, 6);
    assert_eq!(mv(&mut e, &last, Motion::Right), last);
}

/// Down(Up)을 되풀이해 `goal`에 닿을 때까지의 위치들. 막히면(같은 위치 두 번) 실패.
fn walk(e: &mut DocEngine, from: TextPos, motion: Motion, goal: impl Fn(&TextPos) -> bool) -> Vec<TextPos> {
    let mut seen = vec![from.clone()];
    let mut p = from;
    let mut x = None;
    for _ in 0..12 {
        let m = e.move_caret(&p, motion, x).unwrap();
        assert_ne!(m.pos, p, "막힘: {seen:?}");
        x = m.preferred_x;
        p = m.pos;
        seen.push(p.clone());
        if goal(&p) {
            return seen;
        }
    }
    panic!("12번 안에 닿지 못함: {seen:?}");
}

#[test]
fn vertical_passes_through_table() {
    let mut e = open(EditFixture::Table);
    let down = walk(&mut e, body(0, 0, 0), Motion::Down, |p| p.cell.is_empty() && p.para == 2);
    eprintln!("Down: {down:?}");
    assert!(down.iter().any(|p| !p.cell.is_empty()), "표 칸을 거쳐야 함: {down:?}");
    let up = walk(&mut e, body(0, 2, 0), Motion::Up, |p| p.cell.is_empty() && p.para == 0);
    eprintln!("Up: {up:?}");
    assert!(up.iter().any(|p| !p.cell.is_empty()), "표 칸을 거쳐야 함: {up:?}");
    // 문서 처음·끝에서는 제자리.
    assert_eq!(mv(&mut e, &body(0, 0, 0), Motion::Up), body(0, 0, 0));
    assert_eq!(mv(&mut e, &body(0, 2, 6), Motion::Down), body(0, 2, 6));
}

#[test]
fn arrows_cross_sections() {
    let mut e = open(EditFixture::TwoSections);
    let end0 = body(0, 1, 9); // "첫 구역 끝 문단" 끝
    assert_eq!(e.core_for_test().get_paragraph_length_native(0, 1).unwrap(), 9);
    assert_eq!(mv(&mut e, &end0, Motion::Right), body(1, 0, 0));
    assert_eq!(mv(&mut e, &body(1, 0, 0), Motion::Left), end0);
    let s = e.select(&body(0, 0, 0), &body(1, 1, 2)).unwrap();
    assert_eq!(s.focus, end0);
    assert_eq!(mv(&mut e, &body(1, 0, 3), Motion::DocStart), body(0, 0, 0));
    assert_eq!(mv(&mut e, &body(0, 0, 3), Motion::DocEnd), body(1, 1, 10));
}

#[test]
fn up_down_keep_preferred_x() {
    let mut e = open(EditFixture::LongParagraph);
    let start = body(0, 0, 5);
    let d1 = e.move_caret(&start, Motion::Down, None).unwrap();
    let d2 = e.move_caret(&d1.pos, Motion::Down, d1.preferred_x).unwrap();
    assert!(d1.pos.offset > start.offset && d2.pos.offset > d1.pos.offset, "{d1:?} {d2:?}");
    let u1 = e.move_caret(&d2.pos, Motion::Up, d2.preferred_x).unwrap();
    let u2 = e.move_caret(&u1.pos, Motion::Up, u1.preferred_x).unwrap();
    assert_eq!(u2.pos, start);
    assert!(u2.preferred_x.is_some());
}

#[test]
fn line_start_end() {
    let mut e = open(EditFixture::LongParagraph);
    let len = e.core_for_test().get_paragraph_length_native(0, 0).unwrap() as u32;
    let ys: Vec<f32> = (0..=len).map(|o| rect(&mut e, &body(0, 0, o)).y).collect();
    // rhwp는 줄이 꺾이는 자리(다음 줄 첫 글자 앞)의 커서를 앞 줄 끝에 그린다.
    // 그래서 커서가 둘째 줄에 처음 그려지는 offset이 k면 둘째 줄 첫 글자는 k−1이다.
    let k = (1..=len).find(|&o| ys[o as usize] > ys[0] + 1.0).expect("둘째 줄");
    let m = (k..=len).find(|&o| ys[o as usize] > ys[k as usize] + 1.0).expect("셋째 줄");
    let (line2, line3) = (k - 1, m - 1);
    let mid = (line2 + line3) / 2;
    let start = mv(&mut e, &body(0, 0, mid), Motion::LineStart);
    assert!(start.offset > 0 && start.offset < mid, "{start:?}");
    assert_eq!(start.offset, line2);
    let end = mv(&mut e, &body(0, 0, mid), Motion::LineEnd);
    assert_eq!(end.offset, line3, "줄 끝 = 다음 줄 첫 글자 앞");
    // 칸 안: "칸2" 가운데에서 줄 처음·끝.
    let mut e = open(EditFixture::Table);
    assert_eq!(mv(&mut e, &cell(1, &[(0, 1, 0)], 1), Motion::LineStart), cell(1, &[(0, 1, 0)], 0));
    assert_eq!(mv(&mut e, &cell(1, &[(0, 1, 0)], 1), Motion::LineEnd), cell(1, &[(0, 1, 0)], 2));
}

#[test]
fn selection_clamped_to_container() {
    let mut e = open(EditFixture::Table);
    let table_para = body(0, 1, 0); // 표가 든 문단(글 없음, 길이 0)
    // anchor 본문, focus 안쪽 칸 → 그 표가 든 문단으로 내린다(앞이면 처음, 뒤면 끝).
    let s = e.select(&body(0, 0, 2), &cell(1, &[(0, 1, 0)], 1)).unwrap();
    assert_eq!(s.focus, table_para);
    assert!(!s.rects.is_empty());
    let s = e.select(&body(0, 2, 3), &cell(1, &[(0, 1, 0)], 1)).unwrap();
    assert_eq!(s.focus, body(0, 1, 0)); // (문단 1, 길이) — 길이가 0이다
    let s = e.select(&body(0, 0, 2), &cell(1, &[(0, 0, 1), (0, 0, 0)], 1)).unwrap();
    assert_eq!(s.focus, table_para, "두 단계 안쪽도 같은 문단");
    // anchor 칸 0 문단 0, focus 칸 0 문단 1의 안쪽 표 칸 → 칸 0의 (칸 문단 1, 0).
    let s = e.select(&cell(1, &[(0, 0, 0)], 1), &cell(1, &[(0, 0, 1), (0, 0, 0)], 1)).unwrap();
    assert_eq!(s.focus, cell(1, &[(0, 0, 1)], 0));
    // anchor 칸 0 마지막 문단(빈 문단), focus 안쪽 칸 → (칸 문단 1, 길이 0).
    let s = e.select(&cell(1, &[(0, 0, 2)], 0), &cell(1, &[(0, 0, 1), (0, 0, 0)], 1)).unwrap();
    assert_eq!(s.focus, cell(1, &[(0, 0, 1)], 0));
    // anchor 칸, focus 본문(바깥) 뒤 → 그 칸 끝, 앞 → 그 칸 처음.
    let s = e.select(&cell(1, &[(0, 1, 0)], 1), &body(0, 2, 1)).unwrap();
    assert_eq!(s.focus, cell(1, &[(0, 1, 0)], 2));
    let s = e.select(&cell(1, &[(0, 1, 0)], 1), &body(0, 0, 1)).unwrap();
    assert_eq!(s.focus, cell(1, &[(0, 1, 0)], 0));
    // 옆 칸이면 문서 순서로.
    let s = e.select(&cell(1, &[(0, 1, 0)], 1), &cell(1, &[(0, 2, 0)], 0)).unwrap();
    assert_eq!(s.focus, cell(1, &[(0, 1, 0)], 2));
    // 같은 칸이면 그대로.
    let s = e.select(&cell(1, &[(0, 1, 0)], 0), &cell(1, &[(0, 1, 0)], 2)).unwrap();
    assert_eq!(s.focus, cell(1, &[(0, 1, 0)], 2));
    assert!(!s.rects.is_empty());
    // 빈 선택은 사각형 없음.
    assert!(e.select(&body(0, 0, 2), &body(0, 0, 2)).unwrap().rects.is_empty());
}

/// Shift+Down 흉내: 본문 문단 0에서 Down 결과(표 칸)를 focus로 넣어도 표 문단 앞에서 멈춘다.
#[test]
fn shift_down_into_table_stops_at_table_paragraph() {
    let mut e = open(EditFixture::Table);
    let anchor = body(0, 0, 2);
    let down = mv(&mut e, &anchor, Motion::Down);
    let s = e.select(&anchor, &down).unwrap();
    assert!(s.focus.cell.is_empty());
    assert!((s.focus.para, s.focus.offset) <= (1, 0), "{down:?} → {:?}", s.focus);
}

/// "모두 선택"(anchor 칸, focus = DocEnd)은 그 칸의 끝으로 잘린다.
#[test]
fn select_to_doc_end_from_cell_clamps_to_cell_end() {
    let mut e = open(EditFixture::Table);
    let doc_end = mv(&mut e, &cell(1, &[(0, 1, 0)], 1), Motion::DocEnd);
    assert_eq!(doc_end, body(0, 2, 6));
    let s = e.select(&cell(1, &[(0, 1, 0)], 1), &doc_end).unwrap();
    assert_eq!(s.focus, cell(1, &[(0, 1, 0)], 2));
    // 칸 0은 문단이 셋(마지막은 빈 문단).
    let s = e.select(&cell(1, &[(0, 0, 0)], 0), &doc_end).unwrap();
    assert_eq!(s.focus, cell(1, &[(0, 0, 2)], 0));
    // 안쪽 칸.
    let inner = cell(1, &[(0, 0, 1), (0, 0, 0)], 0);
    let s = e.select(&inner, &doc_end).unwrap();
    assert_eq!(s.focus, cell(1, &[(0, 0, 1), (0, 0, 0)], 2));
    assert_eq!(mv(&mut e, &doc_end, Motion::DocStart), body(0, 0, 0));
}

#[test]
fn text_joins_paragraphs_with_newline() {
    let mut e = open(EditFixture::Plain { pages: 1 });
    // 문단 1 "빛글 시험 1-2", 문단 2 "빛글 시험 1-3".
    assert_eq!(e.text(&body(0, 1, 3), &body(0, 2, 2)).unwrap(), "시험 1-2\n빛글");
    assert_eq!(e.text(&body(0, 2, 2), &body(0, 1, 3)).unwrap(), "시험 1-2\n빛글");
    assert_eq!(e.text(&body(0, 1, 3), &body(0, 1, 3)).unwrap(), "");
    assert!(e.text(&body(0, 1, 99), &body(0, 2, 0)).is_err());

    let mut e = open(EditFixture::Table);
    assert_eq!(e.text(&cell(1, &[(0, 0, 0)], 0), &cell(1, &[(0, 0, 2)], 0)).unwrap(), "칸1\n\n");
    // 칸 밖 focus는 잘린다.
    assert_eq!(e.text(&cell(1, &[(0, 3, 0)], 1), &body(0, 2, 6)).unwrap(), "4");
    // anchor 본문, to 칸 → 표가 든 문단 앞까지.
    assert_eq!(e.text(&body(0, 0, 2), &cell(1, &[(0, 1, 0)], 1)).unwrap(), "앞 문단\n");
}

#[test]
fn bad_positions_are_rejected() {
    let mut e = open(EditFixture::Plain { pages: 1 });
    assert!(e.caret_rect(&body(0, 99, 0)).is_err());
    assert!(e.caret_rect(&body(3, 0, 0)).is_err());
    assert!(e.move_caret(&body(0, 0, 99), Motion::Right, None).is_err());
    assert!(e.select(&body(0, 0, 0), &body(0, 1, 99)).is_err());
    assert!(e.caret_rect(&cell(0, &[(0, 0, 0)], 0)).is_err(), "표가 아닌 컨트롤");
}
