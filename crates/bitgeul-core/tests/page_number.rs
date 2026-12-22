//! 두 번째 바퀴 N2: 쪽 번호(`EditCmd::SetPageNumber`)와 지금 값 묻기(`page_number_state`).
//! `cargo test -p bitgeul-core --all-features --test page_number`
//!
//! hwp·hwpx에서 넣기·바꾸기·없애기를 저장까지 돌려 본다. 저장은 제품과 같은 길이다(내보내기 → 병합 → 단위 검사 → 검증).
#![cfg(feature = "testkit")]

use bitgeul_core::engine::{DocEngine, EngineError, UndoView};
use bitgeul_core::preserve::{merge, verify, verify_units, PreserveOptions};
use bitgeul_core::protocol::{EditCmd, ErrorCode, PageNumberState, TextPos};
use bitgeul_core::testkit::{
    all_locked_hwpx_fixture, edit_fixture, edit_fixture_hwpx, inner_hwp_fixture, inner_hwpx_fixture, lock_paras, EditFixture,
};
use rhwp::model::control::{Control, PageNumberPos};
use rhwp::model::paragraph::Paragraph;
use rhwp::DocumentCore;

const FORMATS: [bool; 2] = [false, true];

fn name(hwpx: bool) -> &'static str {
    if hwpx {
        "hwpx"
    } else {
        "hwp"
    }
}

fn fixture(kind: EditFixture, hwpx: bool) -> Vec<u8> {
    if hwpx {
        edit_fixture_hwpx(kind)
    } else {
        edit_fixture(kind)
    }
}

/// 쪽마다 10문단 "빛글 시험 {쪽}-{줄}".
fn plain(pages: u32, hwpx: bool) -> Vec<u8> {
    fixture(EditFixture::Plain { pages }, hwpx)
}

fn open(bytes: &[u8]) -> DocEngine {
    DocEngine::open(bytes).expect("열기")
}

fn num(section: u32, pos: u8, style: u8, dash: bool) -> EditCmd {
    EditCmd::SetPageNumber { section, pos, style, dash, para: None }
}

/// rhwp 모형을 고쳐 만든 시험 문서.
fn made(o: &[u8], hwpx: bool, f: impl FnOnce(&mut DocumentCore)) -> Vec<u8> {
    let mut d = DocumentCore::from_bytes(o).expect("열기");
    f(&mut d);
    if hwpx { d.export_hwpx_native() } else { d.export_hwp_native() }.expect("내보내기")
}

/// 제품 저장 길(파일 쓰기 빼고). 검증을 통과한 저장본.
fn save(e: &mut DocEngine) -> Vec<u8> {
    let snap = e.export_for_save().expect("내보내기");
    let (out, _) = merge(&snap.base, &snap.r1, &snap.journal, &PreserveOptions::default()).expect("병합");
    verify_units(&snap.base, &out, &snap.r1, &snap.journal).expect("단위 검사");
    verify(&out, &snap.r1, &snap.text, &snap.pictures, &snap.shapes).expect("검증");
    out
}

fn texts(core: &DocumentCore) -> Vec<String> {
    core.document().sections.iter().flat_map(|s| &s.paragraphs).map(|p| p.text.clone()).collect()
}

/// 최상위 문단과 표 칸에 든 쪽 번호 위치: (구역, 최상위 문단, 자리, 모양, 줄표).
fn numbers(core: &DocumentCore) -> Vec<(usize, usize, u8, u8, bool)> {
    fn walk<'a>(p: &'a Paragraph, out: &mut Vec<&'a PageNumberPos>) {
        for c in &p.controls {
            match c {
                Control::PageNumberPos(v) => out.push(v),
                Control::Table(t) => t.cells.iter().flat_map(|c| &c.paragraphs).for_each(|q| walk(q, out)),
                _ => {}
            }
        }
    }
    let mut all = Vec::new();
    for (s, sec) in core.document().sections.iter().enumerate() {
        for (i, p) in sec.paragraphs.iter().enumerate() {
            let mut found = Vec::new();
            walk(p, &mut found);
            all.extend(found.iter().map(|v| (s, i, v.position, v.format, v.dash_char != '\0')));
        }
    }
    all
}

fn svgs(e: &mut DocEngine) -> Vec<String> {
    (0..e.page_count()).map(|p| e.render_svg(p).expect("그리기").to_string()).collect()
}

/// 저장본을 다시 열면 글·쪽 번호·쪽마다의 그림이 화면과 같다. 그 바이트를 준다.
fn saved_like_screen(e: &mut DocEngine, what: &str) -> Vec<u8> {
    let out = save(e);
    let mut re = open(&out);
    assert_eq!(texts(re.core_for_test()), texts(e.core_for_test()), "{what}: 글");
    assert_eq!(numbers(re.core_for_test()), numbers(e.core_for_test()), "{what}: 쪽 번호");
    assert_eq!(svgs(&mut re), svgs(e), "{what}: 그림");
    out
}

fn state(e: &mut DocEngine, page: u32) -> (u32, u8, u8, bool, bool) {
    let PageNumberState { section, pos, style, dash, locked, .. } = e.page_number_state(page).expect("지금 값");
    (section, pos, style, dash, locked)
}

/// 쪽마다 종이 그림에서 이 글이 보이는가. 시험 글에 없는 글로만 묻는다.
fn shows(e: &mut DocEngine, text: &str) -> Vec<bool> {
    let want: Vec<String> = text.chars().filter(|c| !c.is_whitespace()).map(|c| format!(">{c}</text>")).collect();
    svgs(e).iter().map(|s| want.iter().all(|w| s.contains(w.as_str()))).collect()
}

// ---- 넣기·바꾸기·없애기 ----

#[test]
fn put_change_and_remove_survive_saving() {
    for x in FORMATS {
        let mut e = open(&plain(2, x));
        let old = texts(e.core_for_test());
        assert_eq!(state(&mut e, 1), (0, 0, 0, false, false), "{}: 처음에는 없다", name(x));

        let r = e.apply(&[num(0, 5, 9, true)], 0).expect("넣기");
        assert_eq!((r.revision, r.page_count, r.skipped), (1, 2, 0), "{}", name(x));
        assert_eq!(numbers(e.core_for_test()), [(0, 0, 5, 9, true)], "{}: 구역 첫 문단에", name(x));
        assert_eq!(texts(e.core_for_test()), old, "{}: 글은 그대로", name(x));
        assert_eq!(shows(&mut e, "㉮"), [true, false], "{}: 첫 쪽", name(x));
        assert_eq!(shows(&mut e, "㉯"), [false, true], "{}: 둘째 쪽", name(x));
        assert_eq!(state(&mut e, 0), (0, 5, 9, true, false), "{}", name(x));
        saved_like_screen(&mut e, name(x));

        // 자리와 모양을 바꾸면 하나만 남는다(쌓이지 않는다).
        for (pos, style, dash) in [(1, 9, true), (6, 1, false), (2, 8, true), (10, 0, false)] {
            e.apply(&[num(0, pos, style, dash)], 0).expect("바꾸기");
            assert_eq!(numbers(e.core_for_test()), [(0, 0, pos, style, dash)], "{}", name(x));
            saved_like_screen(&mut e, &format!("{} {pos}/{style}", name(x)));
        }

        e.apply(&[num(0, 0, 0, false)], 0).expect("없애기");
        assert!(numbers(e.core_for_test()).is_empty(), "{}: 컨트롤까지 지운다", name(x));
        assert_eq!(state(&mut e, 0).1, 0, "{}", name(x));
        assert_eq!(texts(e.core_for_test()), old, "{}", name(x));
        saved_like_screen(&mut e, name(x));
    }
}

#[test]
fn put_then_removed_is_byte_identical_to_the_original() {
    for x in FORMATS {
        let o = plain(2, x);
        let mut e = open(&o);
        e.apply(&[num(0, 5, 0, true)], 0).expect("넣기");
        assert!(save(&mut e) != o);
        e.apply(&[num(0, 0, 0, false)], 0).expect("없애기");
        assert!(save(&mut e) == o, "{}: 넣었다 없애면 원본 바이트 그대로", name(x));
        // 있던 것을 바꿨다 되돌려 놓아도 원본 그대로다.
        let o = made(&plain(2, x), x, |d| {
            d.set_page_number_position_native(0, 4, 1, true).expect("쪽 번호");
        });
        let mut e = open(&o);
        e.apply(&[num(0, 6, 0, true)], 0).expect("바꾸기");
        assert_eq!(numbers(e.core_for_test()), [(0, 0, 6, 0, true)], "{}", name(x));
        e.apply(&[num(0, 4, 1, true)], 0).expect("되돌려 놓기");
        assert!(save(&mut e) == o, "{}: 바꿨다 제자리면 원본 바이트 그대로", name(x));
    }
}

/// 첫 문단에 글이 이어져 있으면 넣은 뒤에도 그 문단에 글을 쓸 수 있다.
#[test]
fn typing_goes_on_in_the_same_paragraph() {
    for x in FORMATS {
        let mut e = open(&plain(2, x));
        e.apply(&[num(0, 5, 0, false)], 0).expect("넣기");
        let at = TextPos { section: 0, para: 0, offset: 0, cell: vec![] };
        e.apply(&[EditCmd::InsertText { at, text: "앞글".into() }], 0).expect("글");
        assert!(texts(e.core_for_test())[0].starts_with("앞글빛글"), "{}", name(x));
        assert_eq!(numbers(e.core_for_test()).len(), 1);
        saved_like_screen(&mut e, name(x));
        let from = TextPos { section: 0, para: 0, offset: 0, cell: vec![] };
        let to = TextPos { offset: 4, ..from.clone() };
        e.apply(&[EditCmd::DeleteRange { from, to }], 0).expect("지우기");
        assert_eq!(numbers(e.core_for_test()).len(), 1, "{}: 글을 지워도 쪽 번호는 남는다", name(x));
        saved_like_screen(&mut e, name(x));
    }
}

/// 이미 있는 쪽 번호는 놓인 문단에서 고치고, 앞뒤 글자와 사용자 기호는 지킨다(표지 다음 쪽부터 나오던 것은 그대로 그 쪽부터).
#[test]
fn an_existing_one_is_changed_in_place_and_keeps_its_other_values() {
    // 앞뒤 글자·사용자 기호는 hwp에만 저장된다(hwpx는 줄표 글자만).
    let with = |x: bool, para: usize| {
        made(&plain(3, x), x, |d| {
            d.insert_new_number_native(0, para, 0, 1).expect("자리");
            let c = d.document_mut().sections[0].paragraphs[para]
                .controls
                .iter_mut()
                .find(|c| matches!(c, Control::NewNumber(_)))
                .expect("새 번호");
            *c = Control::PageNumberPos(PageNumberPos {
                format: 0,
                position: 5,
                user_symbol: if x { '\0' } else { '◆' },
                prefix_char: if x { '\0' } else { '<' },
                suffix_char: if x { '\0' } else { '>' },
                dash_char: '~',
            });
        })
    };
    let value = |e: &DocEngine| {
        let p = &e.core_for_test().document().sections[0].paragraphs[10];
        let v = p.controls.iter().find_map(|c| if let Control::PageNumberPos(v) = c { Some(v.clone()) } else { None });
        let v = v.expect("쪽 번호");
        (v.position, v.format, v.user_symbol, v.prefix_char, v.suffix_char, v.dash_char)
    };
    for x in FORMATS {
        let o = with(x, 10);
        let mut e = open(&o);
        let (_, _, sym, pre, suf, dash) = value(&e);
        assert_eq!((sym, pre, suf, dash), if x { ('\0', '\0', '\0', '~') } else { ('◆', '<', '>', '~') }, "{}", name(x));
        assert_eq!(numbers(e.core_for_test()), [(0, 10, 5, 0, true)], "{}", name(x));

        e.apply(&[num(0, 6, 1, true)], 0).expect("바꾸기");
        assert_eq!(numbers(e.core_for_test()), [(0, 10, 6, 1, true)], "{}: 놓인 문단 그대로", name(x));
        assert_eq!(value(&e), (6, 1, sym, pre, suf, '~'), "{}: 줄표로 쓰던 글자까지", name(x));
        assert_eq!(shows(&mut e, "②"), [false, true, false], "{}: 둘째 쪽부터", name(x));
        saved_like_screen(&mut e, name(x));
        let out = save(&mut e);
        assert_eq!(value(&open(&out)), (6, 1, sym, pre, suf, '~'), "{}: 저장본에서도", name(x));

        // 줄표만 끄고 켠다. 껐다 켜면 보통 줄표다.
        e.apply(&[num(0, 6, 1, false)], 0).expect("줄표 끄기");
        assert_eq!(value(&e), (6, 1, sym, pre, suf, '\0'), "{}", name(x));
        saved_like_screen(&mut e, name(x));
        e.apply(&[num(0, 6, 1, true)], 0).expect("줄표 켜기");
        assert_eq!(value(&e), (6, 1, sym, pre, suf, '-'), "{}", name(x));
        saved_like_screen(&mut e, name(x));
    }
}

/// 한 구역에 앞은 ⅰ, 뒤는 1로 매긴 문서: 자리만 옮기면 저마다의 모양이 남고, 모양을 고르면 모두 바뀐다.
#[test]
fn moving_keeps_each_ones_own_style() {
    for x in FORMATS {
        let o = made(&plain(3, x), x, |d| {
            d.set_page_number_position_native(0, 5, 3, false).expect("앞");
            d.insert_new_number_native(0, 10, 0, 1).expect("자리");
            for c in &mut d.document_mut().sections[0].paragraphs[10].controls {
                if matches!(c, Control::NewNumber(_)) {
                    *c = Control::PageNumberPos(PageNumberPos { position: 5, dash_char: '-', ..Default::default() });
                }
            }
        });
        let mut e = open(&o);
        assert_eq!(state(&mut e, 0), (0, 5, 0, true, false), "{}: 보이는 값은 구역의 마지막 것", name(x));
        e.apply(&[num(0, 6, 0, true)], 0).expect("옮기기");
        assert_eq!(numbers(e.core_for_test()), [(0, 0, 6, 3, false), (0, 10, 6, 0, true)], "{}", name(x));
        saved_like_screen(&mut e, name(x));
        e.apply(&[num(0, 6, 1, false)], 0).expect("모양");
        assert_eq!(numbers(e.core_for_test()), [(0, 0, 6, 1, false), (0, 10, 6, 1, false)], "{}", name(x));
        saved_like_screen(&mut e, name(x));
    }
}

/// 사용자 기호 모양(129)은 고를 수 없지만, 그 모양인 것의 자리는 옮길 수 있고 기호가 남는다.
#[test]
fn a_user_symbol_can_be_moved() {
    let o = made(&plain(2, false), false, |d| {
        d.set_page_number_position_native(0, 5, 0, false).expect("쪽 번호");
        for c in &mut d.document_mut().sections[0].paragraphs[0].controls {
            if let Control::PageNumberPos(v) = c {
                (v.format, v.user_symbol) = (129, '◆');
            }
        }
    });
    let mut e = open(&o);
    let (_, pos, style, dash, _) = state(&mut e, 0);
    assert_eq!((pos, style, dash), (5, 129, false));
    e.apply(&[num(0, 6, style, dash)], 0).expect("옮기기");
    let out = saved_like_screen(&mut e, "사용자 기호");
    let core = open(&out);
    let v = core.core_for_test().document().sections[0].paragraphs[0].controls.iter().find_map(|c| match c {
        Control::PageNumberPos(v) => Some((v.position, v.format, v.user_symbol)),
        _ => None,
    });
    assert_eq!(v, Some((6, 129, '◆')));
}

// ---- 표 칸, 여러 개, "없음"만 있는 구역 ----

#[test]
fn numbers_in_table_cells_and_doubles_are_changed_and_removed_together() {
    for x in FORMATS {
        // 표 문단(1)의 칸 3과 첫 문단에 하나씩.
        let o = made(&fixture(EditFixture::Table, x), x, |d| {
            d.set_page_number_position_native(0, 5, 0, false).expect("첫 문단");
            let v = PageNumberPos { position: 4, ..Default::default() };
            let Control::Table(t) = &mut d.document_mut().sections[0].paragraphs[1].controls[0] else { panic!("표") };
            let p = &mut t.cells[2].paragraphs[0];
            let base = Paragraph { controls: vec![Control::PageNumberPos(v)], ..Default::default() };
            p.controls.extend(base.controls);
            p.ctrl_data_records.push(None);
            p.char_offsets.iter_mut().for_each(|o| *o += 8);
            p.char_count += 8;
        });
        let mut e = open(&o);
        let first = numbers(e.core_for_test());
        assert_eq!(first, [(0, 0, 5, 0, false), (0, 1, 4, 0, false)], "{}", name(x));
        e.apply(&[num(0, 6, 1, true)], 0).expect("바꾸기");
        assert_eq!(numbers(e.core_for_test()), [(0, 0, 6, 1, true), (0, 1, 6, 1, true)], "{}: 모두", name(x));
        saved_like_screen(&mut e, name(x));
        e.apply(&[num(0, 0, 0, false)], 0).expect("없애기");
        assert!(numbers(e.core_for_test()).is_empty(), "{}", name(x));
        saved_like_screen(&mut e, name(x));
        e.undo(0).expect("되돌리기").expect("있음");
        e.undo(0).expect("되돌리기").expect("있음");
        assert_eq!(numbers(e.core_for_test()), first);
        assert!(save(&mut e) == o, "{}", name(x));
    }
}

#[test]
fn an_empty_one_is_replaced_and_removed() {
    for x in FORMATS {
        // 한컴이 "없음"을 고르면 자리 0인 컨트롤이 남는다.
        let o = made(&plain(2, x), x, |d| {
            d.set_page_number_position_native(0, 0, 0, false).expect("없음");
        });
        let mut e = open(&o);
        assert_eq!(numbers(e.core_for_test()), [(0, 0, 0, 0, false)], "{}", name(x));
        assert_eq!(state(&mut e, 0), (0, 0, 0, false, false), "{}: 없는 것과 같다", name(x));
        // 이미 없으므로 없애기는 할 일이 없다.
        let r = e.apply(&[num(0, 0, 0, false)], 0).expect("없애기");
        assert_eq!(r.revision, 0, "{}", name(x));
        e.apply(&[num(0, 5, 0, false)], 0).expect("넣기");
        assert_eq!(numbers(e.core_for_test()), [(0, 0, 5, 0, false)], "{}: 하나만", name(x));
        saved_like_screen(&mut e, name(x));
    }
}

// ---- 구역이 여럿 ----

#[test]
fn later_sections_inherit_until_they_have_their_own() {
    for x in FORMATS {
        let o = fixture(EditFixture::TwoSections, x);
        let mut e = open(&o);
        // 첫 구역에 넣으면 뒤 구역에도 보인다.
        e.apply(&[num(0, 5, 9, false)], 0).expect("첫 구역");
        assert_eq!(numbers(e.core_for_test()), [(0, 0, 5, 9, false)], "{}", name(x));
        assert_eq!((state(&mut e, 0), state(&mut e, 1)), ((0, 5, 9, false, false), (1, 5, 9, false, false)), "{}", name(x));
        assert_eq!((shows(&mut e, "㉮"), shows(&mut e, "㉯")), (vec![true, false], vec![false, true]), "{}", name(x));
        saved_like_screen(&mut e, name(x));
        // 이미 이어지는 모양이면 할 일이 없다.
        assert_eq!(e.apply(&[num(1, 5, 9, false)], 0).expect("그대로").revision, 1, "{}", name(x));

        // 뒤 구역에서 바꾸면 그 구역에만 든다.
        e.apply(&[num(1, 6, 1, false)], 0).expect("둘째 구역");
        assert_eq!(numbers(e.core_for_test()), [(0, 0, 5, 9, false), (1, 0, 6, 1, false)], "{}", name(x));
        assert_eq!((state(&mut e, 0).1, state(&mut e, 1).1), (5, 6), "{}", name(x));
        saved_like_screen(&mut e, name(x));

        // 뒤 구역에서만 없앤다: "없음"을 놓아 앞 구역 것이 이어지지 않게 한다.
        e.apply(&[num(1, 0, 0, false)], 0).expect("둘째 구역 없애기");
        assert_eq!(numbers(e.core_for_test()), [(0, 0, 5, 9, false), (1, 0, 0, 1, false)], "{}", name(x));
        assert_eq!(state(&mut e, 1), (1, 0, 0, false, false), "{}", name(x));
        assert_eq!(shows(&mut e, "②"), [false, false], "{}", name(x));
        saved_like_screen(&mut e, name(x));
        assert_eq!(e.apply(&[num(1, 0, 0, false)], 0).expect("이미 없음").revision, 3, "{}", name(x));

        // 첫 구역에서 없애면 컨트롤까지 지운다. 뒤 구역의 "없음"은 그대로 둔다.
        e.apply(&[num(0, 0, 0, false)], 0).expect("첫 구역 없애기");
        assert_eq!(numbers(e.core_for_test()), [(1, 0, 0, 1, false)], "{}", name(x));
        saved_like_screen(&mut e, name(x));
        for _ in 0..4 {
            e.undo(0).expect("되돌리기").expect("있음");
        }
        assert!(save(&mut e) == o, "{}: 모두 되돌리면 원본 그대로", name(x));
    }
}

/// 뒤 구역에서 바로 없애도(앞 구역 것이 이어지는 중) 앞 구역은 그대로다.
#[test]
fn removing_in_a_later_section_leaves_the_first_alone() {
    for x in FORMATS {
        let mut e = open(&fixture(EditFixture::TwoSections, x));
        e.apply(&[num(0, 5, 9, false)], 0).expect("첫 구역");
        e.apply(&[num(1, 0, 0, false)], 0).expect("둘째 구역 없애기");
        assert_eq!((shows(&mut e, "㉮"), shows(&mut e, "㉯")), (vec![true, false], vec![false, false]), "{}", name(x));
        saved_like_screen(&mut e, name(x));
    }
}

// ---- 되돌리기와 할 일 없음 ----

#[test]
fn undo_and_redo_of_a_page_number_ask_the_screen_to_stay() {
    for x in FORMATS {
        let mut e = open(&plain(2, x));
        assert!(!e.apply(&[num(0, 5, 0, false)], 0).expect("넣기").keep_caret, "{}", name(x));
        assert!(e.undo(0).expect("되돌리기").expect("있음").keep_caret, "{}", name(x));
        assert!(e.redo(0).expect("다시 하기").expect("있음").keep_caret, "{}", name(x));
        // 글을 고친 것을 되돌릴 때는 그 자리로 간다.
        let at = TextPos { section: 0, para: 0, offset: 0, cell: vec![] };
        e.apply(&[EditCmd::InsertText { at, text: "가".into() }], 10_000).expect("글");
        assert!(!e.undo(0).expect("되돌리기").expect("있음").keep_caret, "{}", name(x));
    }
}

#[test]
fn one_undo_restores_the_original_bytes_and_redo_repeats() {
    for x in FORMATS {
        let o = plain(2, x);
        let mut e = open(&o);
        let before = svgs(&mut e);
        e.apply(&[num(0, 5, 9, true)], 0).expect("넣기");
        assert_eq!(e.last_applied_for_test()[0].undo, UndoView::Snapshot, "{}", name(x));
        let after = svgs(&mut e);
        assert_ne!(before, after);
        e.undo(0).expect("되돌리기").expect("있음");
        assert_eq!(svgs(&mut e), before, "{}: 한 번에", name(x));
        assert!(save(&mut e) == o, "{}: 되돌리면 원본 바이트 그대로", name(x));
        e.redo(0).expect("다시 하기").expect("있음");
        assert_eq!(svgs(&mut e), after, "{}: 다시 하기", name(x));
        saved_like_screen(&mut e, name(x));
        e.undo(0).expect("되돌리기").expect("있음");
        assert!(save(&mut e) == o, "{}", name(x));
    }
}

#[test]
fn nothing_to_do_leaves_no_history() {
    for x in FORMATS {
        let mut e = open(&plain(2, x));
        let r = e.apply(&[num(0, 0, 0, false)], 0).expect("없는 것을 없애기");
        assert_eq!(r.revision, 0, "{}", name(x));
        assert!(e.undo(0).expect("되돌리기").is_none(), "{}: 기록 없음", name(x));
        e.apply(&[num(0, 5, 0, true)], 0).expect("넣기");
        let r = e.apply(&[num(0, 5, 0, true)], 0).expect("같은 것");
        assert_eq!(r.revision, 1, "{}", name(x));
        assert_eq!(e.snapshot_ids_for_test().len(), 1, "{}: 사본은 넣기의 것 하나", name(x));
        e.undo(0).expect("되돌리기").expect("있음");
        assert!(e.undo(0).expect("되돌리기").is_none(), "{}: 한 번뿐", name(x));
    }
}

#[test]
fn a_failure_leaves_nothing() {
    for x in FORMATS {
        let o = plain(2, x);
        let mut e = open(&o);
        e.fail_after_for_test(0);
        let err = e.apply(&[num(0, 5, 0, true)], 0).expect_err("시험 고리");
        assert_eq!(err.code, ErrorCode::EditFailed);
        assert!(numbers(e.core_for_test()).is_empty(), "{}", name(x));
        assert!(e.snapshot_ids_for_test().is_empty(), "{}: 남은 사본 없음", name(x));
        assert!(save(&mut e) == o, "{}", name(x));
    }
}

// ---- 지켜야 하는 문단 ----

/// 첫 문단을 지켜야 하면 첫 쪽의 다른 열린 문단에 놓는다. 번호는 첫 쪽부터 나오고 잠긴 문단은 그대로다.
#[test]
fn a_locked_first_paragraph_sends_it_to_the_next_open_one_on_the_page() {
    for x in FORMATS {
        let o = lock_paras(plain(2, x), x, |i| i < 3);
        let mut e = open(&o);
        assert_eq!(state(&mut e, 0), (0, 0, 0, false, false), "{}: 놓을 곳이 있다", name(x));
        e.apply(&[num(0, 5, 9, true)], 0).expect("넣기");
        assert_eq!(numbers(e.core_for_test()), [(0, 3, 5, 9, true)], "{}", name(x));
        assert_eq!((shows(&mut e, "㉮"), shows(&mut e, "㉯")), (vec![true, false], vec![false, true]), "{}", name(x));
        saved_like_screen(&mut e, name(x));
        // 바꾸기는 그 자리에서.
        e.apply(&[num(0, 4, 1, false)], 0).expect("바꾸기");
        assert_eq!(numbers(e.core_for_test()), [(0, 3, 4, 1, false)], "{}", name(x));
        let changed = saved_like_screen(&mut e, name(x));
        // 다시 하기도 같은 문단에 놓는다.
        e.undo(0).expect("되돌리기").expect("있음");
        e.undo(0).expect("되돌리기").expect("있음");
        assert!(save(&mut e) == o, "{}", name(x));
        e.redo(0).expect("다시 하기").expect("있음");
        assert_eq!(numbers(e.core_for_test()), [(0, 3, 5, 9, true)], "{}", name(x));
        e.redo(0).expect("다시 하기").expect("있음");
        assert!(save(&mut e) == changed, "{}", name(x));
        e.apply(&[num(0, 0, 0, false)], 0).expect("없애기");
        assert!(save(&mut e) == o, "{}: 없애면 원본 그대로", name(x));
    }
}

/// 첫 쪽의 문단을 모두 지켜야 하면 넣지 않는다(둘째 쪽에 놓으면 첫 쪽에 번호가 없다).
#[test]
fn no_open_paragraph_on_the_first_page_is_refused() {
    for x in FORMATS {
        let o = lock_paras(plain(2, x), x, |i| i < 10);
        let mut e = open(&o);
        assert_eq!(state(&mut e, 0), (0, 0, 0, false, true), "{}: 미리 알린다", name(x));
        let err = e.apply(&[num(0, 5, 0, false)], 0).expect_err("놓을 곳 없음");
        assert_eq!(err.code, ErrorCode::NotEditable, "{}", name(x));
        assert!(numbers(e.core_for_test()).is_empty(), "{}", name(x));
        assert!(save(&mut e) == o, "{}", name(x));
        // 없는 것을 없애기는 할 일이 없으므로 거절하지 않는다.
        assert_eq!(e.apply(&[num(0, 0, 0, false)], 0).expect("없애기").revision, 0, "{}", name(x));
    }
}

/// 이미 있는 쪽 번호가 지켜야 하는 문단에 있으면 바꾸지도 없애지도 않는다.
#[test]
fn one_inside_a_locked_paragraph_is_refused() {
    for x in FORMATS {
        let o = made(&plain(2, x), x, |d| {
            d.set_page_number_position_native(0, 5, 0, true).expect("쪽 번호");
        });
        let o = lock_paras(o, x, |i| i == 0);
        let mut e = open(&o);
        assert_eq!(state(&mut e, 1), (0, 5, 0, true, true), "{}", name(x));
        for cmd in [num(0, 6, 0, true), num(0, 0, 0, false)] {
            let err = e.apply(&[cmd], 0).expect_err("잠긴 문단");
            assert_eq!(err.code, ErrorCode::NotEditable, "{}", name(x));
        }
        // 이미 그 모양이면 할 일이 없다.
        assert_eq!(e.apply(&[num(0, 5, 0, true)], 0).expect("그대로").revision, 0, "{}", name(x));
        assert!(save(&mut e) == o, "{}", name(x));
    }
}

/// 안쪽만 고칠 수 있는 표 문단이 있어도 첫 문단에 놓는다. 모두 잠긴 문서는 보기 전용이다.
#[test]
fn partly_locked_and_view_only_documents() {
    for x in FORMATS {
        let mut e = open(&if x { inner_hwpx_fixture() } else { inner_hwp_fixture() });
        e.apply(&[num(0, 5, 9, false)], 0).expect("넣기");
        assert_eq!(numbers(e.core_for_test()), [(0, 0, 5, 9, false)], "{}", name(x));
        saved_like_screen(&mut e, name(x));
    }
    let mut e = open(&all_locked_hwpx_fixture());
    assert_eq!(state(&mut e, 0), (0, 0, 0, false, true));
    let err = e.apply(&[num(0, 5, 0, false)], 0).expect_err("보기 전용");
    assert!(matches!(err.code, ErrorCode::NotEditable), "{:?}", err.code);
}

// ---- 막는 값 ----

#[test]
fn bad_values_and_mixed_batches_are_refused() {
    let mut e = open(&plain(1, false));
    for (cmd, code) in [
        (num(0, 11, 0, false), ErrorCode::BadArgs),
        (num(0, 5, 17, false), ErrorCode::BadArgs),
        (num(3, 5, 0, false), ErrorCode::BadPosition),
    ] {
        assert_eq!(e.apply(std::slice::from_ref(&cmd), 0).expect_err("막음").code, code, "{cmd:?}");
    }
    let at = TextPos { section: 0, para: 0, offset: 0, cell: vec![] };
    let mixed = [EditCmd::InsertText { at, text: "가".into() }, num(0, 5, 0, false)];
    assert_eq!(e.apply(&mixed, 0).expect_err("혼자").code, ErrorCode::BadArgs);
    assert_eq!(e.page_number_state(9).expect_err("없는 쪽").code, ErrorCode::PageOutOfRange);
    assert_eq!(e.revision(), 0);
}

/// 바닥 여백이 시작하는 높이는 본문 아래, 종이 안이다(화면이 여기 아래를 누르면 판을 연다).
#[test]
fn footer_top_is_below_the_body() {
    for x in FORMATS {
        let e = open(&plain(1, x));
        let b = e.pages()[0];
        assert!(b.footer_top > b.height * 0.7 && b.footer_top < b.height, "{}: {b:?}", name(x));
    }
}

/// 쪽 번호는 너비가 없다. 엔진이 건드린 문단의 줄을 다시 짜더라도 받은 줄 배치(그림 곁을 도는 줄 따위)와 글자 모양 자리를 지킨다.
#[test]
fn the_lines_of_the_paragraph_stay_as_they_were() {
    for hwpx in FORMATS {
        let o = made(&plain(1, hwpx), hwpx, |d| {
            let p = &mut d.document_mut().sections[0].paragraphs[0];
            let (first, second) = (p.char_offsets[0], p.char_offsets[4]);
            // 첫 줄은 그림 곁의 좁은 줄, 둘째 줄은 다섯째 글자부터. 같은 글자 모양이 두 번 적힌 자리도 하나 둔다.
            let mut narrow = p.line_segs[0].clone();
            (narrow.column_start, narrow.segment_width) = (32250, 10270);
            let mut rest = p.line_segs[0].clone();
            rest.text_start = second;
            rest.vertical_pos += narrow.line_height + narrow.line_spacing;
            p.line_segs = vec![narrow, rest];
            let mut again = p.char_shapes.last().expect("글자 모양").clone();
            again.start_pos = first + 2;
            p.char_shapes.push(again);
            d.document_mut().sections[0].raw_stream = None;
        });
        let lines = |b: &[u8]| {
            let d = DocumentCore::from_bytes(b).expect("열기");
            let p = &d.document().sections[0].paragraphs[0];
            p.line_segs.iter().map(|l| (l.text_start, l.vertical_pos, l.column_start, l.segment_width)).collect::<Vec<_>>()
        };
        let was = lines(&o);
        assert_eq!((was.len(), was[0].2, was[0].3), (2, 32250, 10270), "{}", name(hwpx));
        let mut e = open(&o);
        e.apply(&[num(0, 5, 0, true)], 0).expect("넣기");
        let now = lines(&save(&mut e));
        assert_eq!(now, [was[0], (was[1].0 + 8, was[1].1, was[1].2, was[1].3)], "{}", name(hwpx));
        e.apply(&[num(0, 0, 0, false)], 0).expect("없애기");
        assert!(save(&mut e) == o, "{}: 없애면 원본 바이트", name(hwpx));
    }
}

/// 표 칸에 엔진이 만든 줄이 든 문단은(줄 배치 없이 저장된 표도 열 때 그렇게 된다) 통째로 다시 적으면 저장본의 쪽 수가 달라질 수
/// 있다. 그런 문단은 넣은 뒤 저장본과 견줘 보고, 다르면 되돌리고 거절한다.
#[test]
fn a_table_with_made_lines_is_compared_before_it_is_allowed() {
    let o = made(&plain(1, false), false, |d| {
        d.create_table_native(0, 1, 0, 2, 2).expect("표");
        let t = d.document().sections[0].paragraphs.iter().position(|p| p.controls.iter().any(|c| matches!(c, Control::Table(_)))).expect("표 문단");
        d.insert_text_in_cell_native(0, t, 0, 0, 0, 0, "칸 글").expect("칸 글");
        let at = d.insert_new_number_native(0, t, 0, 1).expect("자리");
        let at = serde_json::from_str::<serde_json::Value>(&at).expect("답")["controlIdx"].as_u64().expect("번호") as usize;
        d.document_mut().sections[0].paragraphs[t].controls[at] = Control::PageNumberPos(PageNumberPos { position: 5, ..Default::default() });
    });
    let mut e = open(&o);
    e.apply(&[num(0, 4, 0, false)], 0).expect("쪽 수가 같으면 된다");
    save(&mut e);

    // 다르거나 견줄 수 없으면 넣은 것을 되돌린다.
    for (answer, code) in [(Ok(false), ErrorCode::NotEditable), (Err(EngineError::edit_failed("시험")), ErrorCode::EditFailed)] {
        let mut e = open(&o);
        let (rev, was) = (e.revision(), numbers(e.core_for_test()));
        e.force_other_pages_for_test(answer);
        assert_eq!(e.apply(&[num(0, 4, 0, false)], 0).expect_err("거절").code, code);
        assert_eq!(numbers(e.core_for_test()), was, "{code:?}: 번호는 그대로");
        assert_eq!((e.revision(), e.undo(0).expect("되돌리기").is_none()), (rev, true), "{code:?}");
        assert!(e.snapshot_ids_for_test().is_empty(), "{code:?}: 남은 사본 없음");
        assert!(save(&mut e) == o, "{code:?}: 문서는 그대로");
    }
    // 견줌은 이런 문단에서만 한다.
    let mut e = open(&plain(1, false));
    e.force_other_pages_for_test(Ok(false));
    e.apply(&[num(0, 4, 0, false)], 0).expect("보통 문서");
}

// ---- 표본(남의 문서) ----

/// 오류의 종류 이름만. 문서 내용이 든 값은 찍지 않는다.
fn kind(e: &dyn std::fmt::Debug) -> String {
    format!("{e:?}").chars().take_while(|c| c.is_alphanumeric()).collect()
}

/// 표본 하나의 첫 구역에 넣고(있으면 옮기고) → 없애고 → 모두 되돌리며 저장 길을 돌린다. 어디까지 갔는지 이름으로 답한다.
fn corpus_doc(o: &[u8]) -> Result<&'static str, String> {
    let try_save = |e: &mut DocEngine, what: &str| -> Result<Vec<u8>, String> {
        let snap = e.export_for_save().map_err(|x| format!("{what}: 내보내기 {:?}", x.code))?;
        let (out, _) = merge(&snap.base, &snap.r1, &snap.journal, &PreserveOptions::default())
            .map_err(|x| format!("{what}: 병합 {}", kind(&x)))?;
        verify_units(&snap.base, &out, &snap.r1, &snap.journal).map_err(|x| format!("{what}: 단위 검사 {}", kind(&x)))?;
        verify(&out, &snap.r1, &snap.text, &snap.pictures, &snap.shapes).map_err(|x| format!("{what}: 검증 {}", kind(&x)))?;
        let re = DocEngine::open(&out).map_err(|x| format!("{what}: 다시 열기 {:?}", x.code))?;
        if numbers(re.core_for_test()) != numbers(e.core_for_test()) {
            return Err(format!("{what}: 다시 연 쪽 번호가 다름"));
        }
        Ok(out)
    };
    let Ok(mut e) = DocEngine::open(o) else { return Ok("건너뜀: 열기 실패") };
    let had = !numbers(e.core_for_test()).is_empty();
    let was = e.page_number_state(0).map_err(|x| format!("지금 값: {:?}", x.code))?;
    if !e.editability().editable {
        return Ok("건너뜀: 고칠 수 없는 문서");
    }
    let put = match e.apply(&[num(0, if was.pos == 5 { 4 } else { 5 }, 0, true)], 0) {
        Ok(_) => true,
        Err(x) if x.code == ErrorCode::NotEditable => false,
        Err(x) => return Err(format!("넣기: {:?}", x.code)),
    };
    if !put && !was.locked {
        return Ok("막음: 저장본의 쪽 수가 달라짐");
    }
    if put == was.locked {
        return Err("미리 알린 잠김과 다름".into());
    }
    if !put {
        return Ok(if was.pos > 0 { "막음: 있는 번호가 지켜야 하는 문단에" } else { "막음: 첫 쪽에 놓을 문단 없음" });
    }
    try_save(&mut e, "넣기")?;
    e.apply(&[num(0, 0, 0, false)], 0).map_err(|x| format!("없애기: {:?}", x.code))?;
    if numbers(e.core_for_test()).iter().any(|n| n.0 == 0) {
        return Err("없애기: 남음".into());
    }
    let erased = try_save(&mut e, "없애기")?;
    if !had && erased != o {
        return Err("넣었다 없애기: 원본 바이트와 다름".into());
    }
    while e.undo(0).map_err(|x| format!("되돌리기: {:?}", x.code))?.is_some() {}
    if try_save(&mut e, "되돌리기")? != o {
        return Err("되돌리기: 원본 바이트와 다름".into());
    }
    Ok(if was.pos > 0 { "통과: 있는 것 옮기기" } else { "통과: 새로 넣기" })
}

/// `BITGEUL_CORPUS_DIR=<폴더> cargo test --release … --test page_number -- --ignored --nocapture`(`BITGEUL_CORPUS_SHARD=i/n`).
/// 남의 문서이므로 이름과 내용은 찍지 않고 순번(정렬한 경로 순)과 수만 찍는다.
#[test]
#[ignore = "표본 확인: BITGEUL_CORPUS_DIR가 있을 때 --ignored로 돌린다"]
fn corpus_put_change_remove() {
    fn collect(dir: &std::path::Path, ext: &str, out: &mut Vec<std::path::PathBuf>) {
        for p in std::fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.path()) {
            if p.is_dir() {
                collect(&p, ext, out);
            } else if p.extension().is_some_and(|e| e.eq_ignore_ascii_case(ext)) {
                out.push(p);
            }
        }
    }
    let Some(dir) = std::env::var_os("BITGEUL_CORPUS_DIR") else { return };
    let shard = std::env::var("BITGEUL_CORPUS_SHARD").ok().and_then(|v| {
        let (i, n) = v.split_once('/')?;
        Some((i.parse::<usize>().ok()?, n.parse::<usize>().ok()?))
    });
    let mut failed = 0;
    for ext in ["hwp", "hwpx"] {
        let mut files = Vec::new();
        collect(std::path::Path::new(&dir), ext, &mut files);
        files.sort();
        let mut sum = std::collections::BTreeMap::<String, usize>::new();
        for (i, p) in files.iter().enumerate().filter(|(i, _)| shard.is_none_or(|(k, n)| i % n == k)) {
            let Ok(o) = std::fs::read(p) else { continue };
            let (tx, rx) = std::sync::mpsc::channel();
            std::thread::Builder::new()
                .stack_size(64 << 20)
                .spawn(move || tx.send(corpus_doc(&o)))
                .expect("스레드");
            let got = match rx.recv_timeout(std::time::Duration::from_secs(300)) {
                Ok(r) => r,
                Err(std::sync::mpsc::RecvTimeoutError::Timeout) => Err("시간 초과".into()),
                Err(_) => Err("패닉".into()),
            };
            let name = got.map(str::to_string).unwrap_or_else(|e| {
                println!("{ext} #{i} 실패: {e}");
                failed += 1;
                format!("실패: {e}")
            });
            *sum.entry(name).or_default() += 1;
        }
        println!("\n[{ext}] {sum:#?}");
    }
    assert_eq!(failed, 0, "실패한 표본이 있음");
}
