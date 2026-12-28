//! 채울 곳(누름틀) 옮겨 다니기: `doc_slot`.
//! `cargo test -p bitgeul-core --all-features --test slot_tour`
#![cfg(feature = "testkit")]

use std::time::Duration;

use bitgeul_core::commands::{dispatch, Core};
use bitgeul_core::engine::DocEngine;
use bitgeul_core::protocol::{CellStep, EditCmd, ErrorCode, SlotAt, TextPos};
use bitgeul_core::testkit::{box_fixture, form_fixture, paragraph_of, put_margin, put_slot, BoxSpot};
use rhwp::model::control::Control;
use rhwp::DocumentCore;
use serde_json::{json, Value};

fn body(para: u32, offset: u32) -> TextPos {
    TextPos { section: 0, para, offset, cell: vec![] }
}

fn cell(para: u32, cell: u32, offset: u32) -> TextPos {
    TextPos { section: 0, para, offset, cell: vec![CellStep { control: 0, cell, para: 0 }] }
}

fn at(p: &TextPos, offset: u32) -> TextPos {
    TextPos { offset, ..p.clone() }
}

/// `doc`을 두 형식으로 내보내 다시 연 것.
fn both(mut doc: DocumentCore) -> [DocEngine; 2] {
    doc.document_mut().sections[0].raw_stream = None;
    [doc.export_hwp_native(), doc.export_hwpx_native()].map(|o| DocEngine::open(&o.expect("내보내기")).expect("열기"))
}

fn forms() -> [DocEngine; 2] {
    [false, true].map(|hwpx| DocEngine::open(&form_fixture(hwpx)).expect("열기"))
}

fn ask(e: &DocEngine, from: Option<&TextPos>, back: bool, empty: bool) -> Option<SlotAt> {
    e.slot_from(from, None, back, empty).expect("채울 곳")
}

/// 채울 곳 `x`에 간 화면이 이어 묻는 것. 값이 있으면 통째로 골라 커서가 값의 끝에 있다.
fn onward(e: &DocEngine, x: &SlotAt, back: bool, empty: bool) -> Option<SlotAt> {
    e.slot_from(Some(&x.end), x.filled.then_some(&x.start), back, empty).expect("채울 곳")
}

/// 처음(`back`이면 끝)부터 더 갈 곳이 없을 때까지 옮겨 다닌 채울 곳들.
fn tour(e: &DocEngine, back: bool) -> Vec<SlotAt> {
    let mut all: Vec<SlotAt> = ask(e, None, back, false).into_iter().collect();
    while let Some(next) = all.last().and_then(|x| onward(e, x, back, false)).filter(|x| x.moved) {
        assert!(all.len() < 50, "끝나지 않는다");
        all.push(next);
    }
    all
}

fn fill(e: &mut DocEngine, p: &TextPos, text: &str) {
    e.apply(&[EditCmd::InsertText { at: p.clone(), text: text.into() }], 0).expect("채우기");
}

#[test]
fn a_form_is_walked_in_the_order_of_the_text() {
    for mut e in forms() {
        let first = ask(&e, None, false, true).expect("첫 빈 곳");
        let want = SlotAt {
            start: cell(1, 1, 0),
            end: cell(1, 1, 0),
            moved: true,
            guide: "이름을 적으세요".into(),
            filled: false,
            index: 1,
            total: 3,
            left: 3,
            ready: 3,
            skips: false,
            after: None,
        };
        assert_eq!(first, want);
        let there: Vec<_> = tour(&e, false).into_iter().map(|x| (x.start, x.guide, x.index)).collect();
        let line = body(3, 4);
        let want = [(cell(1, 1, 0), "이름을 적으세요", 1), (cell(1, 3, 0), "소속을 적으세요", 2), (line.clone(), "기간을 적으세요", 3)];
        let want: Vec<_> = want.into_iter().map(|(p, g, i)| (p, g.to_string(), i)).collect();
        assert_eq!(there, want);
        let mut back: Vec<_> = tour(&e, true).into_iter().map(|x| (x.start, x.guide, x.index)).collect();
        back.reverse();
        assert_eq!(back, want);

        // 값이 든 곳은 값의 범위를 준다. 값의 양 끝과 가운데가 모두 그 안이다.
        fill(&mut e, &cell(1, 3, 0), "총무과");
        for o in 0..=3 {
            let next = ask(&e, Some(&cell(1, 3, o)), false, false).expect("다음");
            assert_eq!((next.start, next.moved, next.left), (line.clone(), true, 2), "{o}");
        }
        let there = ask(&e, Some(&line), true, false).expect("앞");
        assert_eq!((there.start, there.end, there.filled, there.index), (cell(1, 3, 0), cell(1, 3, 3), true, 2));

        // 끝에서는 지금 있는 곳을 준다.
        let last = ask(&e, Some(&line), false, false).expect("마지막");
        assert_eq!((last.start, last.moved, last.index, last.left), (line.clone(), false, 3, 2));
        let first = ask(&e, Some(&cell(1, 1, 0)), true, false).expect("처음");
        assert_eq!((first.start, first.moved, first.index), (cell(1, 1, 0), false, 1));

        // 채울 곳 밖에서는 답하지 않는다.
        for p in [body(0, 0), body(3, 3), body(3, 5), cell(1, 0, 1), cell(1, 5, 0)] {
            for back in [false, true] {
                assert_eq!(ask(&e, Some(&p), back, false), None, "{p:?}");
            }
        }
    }
}

#[test]
fn empty_places_are_found_from_anywhere_and_around_the_end() {
    for mut e in forms() {
        fill(&mut e, &cell(1, 3, 0), "총무과");
        let line = body(3, 4);
        let go = |e: &DocEngine, p: &TextPos, back| ask(e, Some(p), back, true).map(|x| (x.start, x.moved));
        for (from, next, before) in [
            (body(0, 0), cell(1, 1, 0), line.clone()),
            // 표보다 앞인 글 자리.
            (body(1, 0), cell(1, 1, 0), line.clone()),
            (cell(1, 0, 2), cell(1, 1, 0), line.clone()),
            (cell(1, 1, 0), line.clone(), line.clone()),
            (cell(1, 2, 0), line.clone(), cell(1, 1, 0)),
            (cell(1, 3, 1), line.clone(), cell(1, 1, 0)),
            (line.clone(), cell(1, 1, 0), cell(1, 1, 0)),
            (body(4, 2), cell(1, 1, 0), line.clone()),
        ] {
            assert_eq!(go(&e, &from, false), Some((next, true)), "{from:?} 뒤");
            assert_eq!(go(&e, &from, true), Some((before, true)), "{from:?} 앞");
        }
        fill(&mut e, &cell(1, 1, 0), "홍길동");
        // 하나 남은 곳에 이미 있으면 옮기지 않는다.
        assert_eq!(go(&e, &line, false), Some((line.clone(), false)));
        fill(&mut e, &line, "오월");
        assert_eq!(go(&e, &body(0, 0), false), None);
        assert_eq!(ask(&e, None, false, true), None);
        let all = ask(&e, None, false, false).expect("첫 채울 곳");
        assert_eq!((all.start, all.end, all.left, all.total), (cell(1, 1, 0), cell(1, 1, 3), 0, 3));
        // 비우면 다시 빈 곳이다.
        e.apply(&[EditCmd::DeleteRange { from: cell(1, 1, 0), to: cell(1, 1, 3) }], 0).expect("비우기");
        assert_eq!(ask(&e, None, false, true).map(|x| (x.start, x.left)), Some((cell(1, 1, 0), 1)));
    }
}

/// 답은 물은 칸의 표에서 칸의 차례를 어기는 것인지를 말한다: 다음 칸이 남았는데 표 밖으로 나가거나, 처음부터 다시 찾아 되돌아간다.
#[test]
fn an_answer_tells_what_a_tab_would_leave_behind() {
    let line = body(3, 4);
    for mut e in forms() {
        // (자리, 갈 곳, 칸의 차례를 어기는가)
        let see = |e: &DocEngine, rows: &[(TextPos, TextPos, bool)]| {
            for (from, to, skips) in rows {
                let x = ask(e, Some(from), false, true).expect("빈 곳");
                assert_eq!((&x.start, x.skips), (to, *skips), "{from:?}");
            }
        };
        let (name, team) = (cell(1, 1, 0), cell(1, 3, 0));
        see(&e, &[(body(0, 0), name.clone(), false), (cell(1, 0, 0), name.clone(), false), (cell(1, 2, 1), team.clone(), false)]);
        see(&e, &[(cell(1, 4, 0), line.clone(), true), (cell(1, 5, 0), line.clone(), false), (body(4, 0), name.clone(), false)]);
        // 앞의 빈 곳은 같은 표에 있어도 되돌아간 답이다.
        fill(&mut e, &line, "오월");
        see(&e, &[(cell(1, 4, 0), name.clone(), true), (cell(1, 5, 0), name.clone(), true), (body(4, 0), name.clone(), false)]);
        let x = ask(&e, Some(&team), false, false).expect("다음");
        assert_eq!((x.start, x.skips), (line.clone(), true));
    }
    // 글상자는 표가 아니고, 그 안의 표는 표다. 칸 안의 표에서는 그 표의 마지막 칸이다.
    let mut doc = DocumentCore::from_bytes(&box_fixture(false, false)).expect("열기");
    put_slot(&mut doc, &body(6, 0), "끝", "끝");
    let spots = [(BoxSpot::Plain, false), (BoxSpot::TableCell(0), true), (BoxSpot::TableCell(1), false)].map(|(s, skips)| (s.find(&doc), skips));
    for e in both(doc) {
        for (from, skips) in &spots {
            let x = ask(&e, Some(from), false, true).expect("빈 곳");
            assert_eq!((x.start, x.skips), (body(6, 0), *skips), "{from:?}");
        }
    }
}/// 칸이 하나뿐인 표는 상자다: 옮겨 갈 칸이 없어 본문처럼 앞뒤 어디로든 간다. 그 안이나 밖의 여러 칸짜리 표는 표다.
#[test]
fn a_table_of_one_cell_is_a_box() {
    let mut doc = DocumentCore::from_bytes(&form_fixture(false)).expect("열기");
    doc.create_table_native(0, 4, 0, 1, 1).expect("상자");
    let host = (0..).find(|&p| matches!(doc.document().sections[0].paragraphs[p].controls.first(), Some(Control::Table(t)) if t.cells.len() == 1)).expect("상자의 문단");
    doc.insert_text_in_cell_by_path(0, host, &[(0, 0, 0)], 0, "상자의 글").expect("글");
    doc.create_table_in_cell_by_path_native(0, host, &[(0, 0, 0)], 5, 1, 2, None, None, true).expect("안쪽 표");
    // 여러 칸짜리 표의 칸 안에 놓인 상자.
    doc.create_table_in_cell_by_path_native(0, 1, &[(0, 4, 0)], 2, 1, 1, None, None, true).expect("안쪽 상자");
    let step = |control, cell, para| CellStep { control, cell, para };
    let inside = |doc: &DocumentCore, para: usize, cell: u32| {
        let Control::Table(t) = &doc.document().sections[0].paragraphs[para].controls[0] else { unreachable!() };
        let at = t.cells[cell as usize].paragraphs.iter().position(|p| p.controls.iter().any(|c| matches!(c, Control::Table(_)))).expect("안쪽 표");
        (at as u32, t.cells[cell as usize].paragraphs[at].controls.iter().position(|c| matches!(c, Control::Table(_))).expect("표") as u32)
    };
    let nested = |doc: &DocumentCore, para: usize, cell: u32, inner: u32| {
        let (p, c) = inside(doc, para, cell);
        TextPos { section: 0, para: para as u32, offset: 0, cell: vec![step(0, cell, p), step(c, inner, 0)] }
    };
    let rows = [
        (cell(host as u32, 0, 2), false),
        (nested(&doc, host, 0, 0), true),
        (nested(&doc, host, 0, 1), true),
        (nested(&doc, 1, 4, 0), false),
    ];
    let [mut e, _] = both(doc);
    for (from, skips) in &rows {
        // 뒤에 빈 곳이 없으면 표의 첫 빈 곳으로 되돌아간다.
        let to = if from.para as usize == host { cell(1, 1, 0) } else { body(3, 4) };
        let x = ask(&e, Some(from), false, true).expect("빈 곳");
        assert_eq!((x.start, x.skips), (to, *skips), "{from:?}");
        assert!(ask(&e, Some(from), false, false).is_none(), "채울 곳 밖이다");
    }
    for at in [cell(1, 1, 0), cell(1, 3, 0), body(3, 4)] {
        fill(&mut e, &at, "값");
    }
    assert_eq!(ask(&e, Some(&rows[0].0), false, true), None);
}

/// 빈 틀에 맞붙은 이름표를 덮어쓴 커서는 틀 밖에 있다. Tab은 그 틀부터 가고, 간 곳에 친 글은 틀 안에 든다.
#[test]
fn a_slot_beside_an_overwritten_label_is_the_next_stop() {
    let labelled = |hwpx| {
        let mut doc = DocumentCore::from_bytes(&form_fixture(hwpx)).expect("열기");
        doc.insert_text_in_cell_by_path(0, 1, &[(0, 5, 0)], 0, "부서: ").expect("이름표");
        put_slot(&mut doc, &cell(1, 5, 4), "부서를 적으세요", "부서를 적으세요");
        both(doc)
    };
    let text = |e: &DocEngine, p: &TextPos| paragraph_of(e.core_for_test(), p).text.clone();
    let save = |e: &mut DocEngine| {
        let snap = e.export_for_save().expect("내보내기");
        let out = snap.merged().expect("병합");
        snap.check(&out).expect("검증");
        out
    };
    // (이름표의 처음, 이름표의 길이, 앞의 채울 곳, 뒤의 채울 곳, 틀을 채운 글)
    let spots = [
        (cell(1, 5, 0), 4, cell(1, 3, 0), Some(body(3, 4)), "이름은홍길동"),
        (body(3, 0), 4, cell(1, 5, 4), None, "이름은홍길동까지"),
    ];
    for (at0, len, before, after, want) in spots {
        for how in 0..2 {
            for mut e in labelled(false).into_iter().chain(labelled(true)) {
                let was = save(&mut e);
                let cut = EditCmd::DeleteRange { from: at0.clone(), to: at(&at0, len) };
                let put = |o, text: &str| EditCmd::InsertText { at: at(&at0, o), text: text.into() };
                if how == 0 {
                    e.apply(&[cut, put(0, "이름은")], 0).expect("덮어쓰기");
                } else {
                    e.apply(&[cut, put(0, "")], 0).expect("지우기");
                    e.compose(&at0, "이").expect("조합");
                    e.apply(&[put(0, "이름은")], 10).expect("확정");
                }
                let here = at(&at0, 3);
                // 남은 수를 세는 물음은 덮어쓰던 자리를 잊지 않는다.
                ask(&e, None, false, true).expect("남은 빈 곳");
                let go = |e: &mut DocEngine, from: &TextPos, back, empty| e.slot_to(Some(from), None, back, empty).expect("채울 곳").map(|x| (x.start, x.moved));
                assert_eq!(ask(&e, Some(&here), true, false).map(|x| (x.start, x.moved)), Some((before.clone(), true)), "앞");
                assert_eq!(go(&mut e, &here, false, false), Some((here.clone(), true)), "바로 옆의 틀");
                // 거기서 다시 옮겼다가 돌아와도 틀 안이다.
                let next = after.clone().map_or((here.clone(), false), |p| (p, true));
                assert_eq!(go(&mut e, &here, false, false), Some(next), "그다음");
                if let Some(p) = &after {
                    assert_eq!(go(&mut e, p, true, false), Some((here.clone(), true)), "돌아오기");
                }
                e.apply(&[put(3, "홍길동")], 5_000).expect("채우기");
                assert_eq!(text(&e, &at0), want);
                let there = ask(&e, Some(&here), false, false).filter(|x| !x.moved).or_else(|| ask(&e, after.as_ref(), true, false)).expect("채운 곳");
                assert_eq!((there.start, there.end.offset, there.filled), (here.clone(), 6, true));
                let full = save(&mut e);
                let n = (0..9).take_while(|_| e.undo(9_000_000).expect("되돌리기").is_some()).count();
                assert!(save(&mut e) == was, "되돌린 저장본");
                (0..n).for_each(|_| drop(e.redo(9_000_000).expect("다시 하기")));
                assert_eq!(text(&DocEngine::open(&save(&mut e)).expect("열기"), &at0), text(&DocEngine::open(&full).expect("열기"), &at0));
            }
        }
    }
}

/// 이름표를 치자마자 Tab으로 옆 틀에 들어가 값을 쳐도 되돌리기 한 번에 값만 사라진다. 옮기지 않은 물음은 이어 친 글을 나누지 않는다.
#[test]
fn a_value_typed_right_after_its_label_is_undone_alone() {
    for mut e in forms() {
        let text = |e: &DocEngine| e.core_for_test().document().sections[0].paragraphs[3].text.clone();
        let put = |o, text: &str| EditCmd::InsertText { at: body(3, o), text: text.into() };
        e.apply(&[EditCmd::DeleteRange { from: body(3, 0), to: body(3, 4) }, put(0, "")], 0).expect("지우기");
        e.apply(&[put(0, "이름은")], 100).expect("이름표");
        assert!(e.slot_to(Some(&body(3, 3)), None, false, false).expect("채울 곳").is_some_and(|x| x.moved && x.start == body(3, 3)));
        e.apply(&[put(3, "홍")], 600).expect("값");
        // 마지막 채울 곳이라 더 갈 곳이 없다.
        assert!(e.slot_to(Some(&body(3, 4)), None, false, false).expect("채울 곳").is_some_and(|x| !x.moved));
        e.apply(&[put(4, "길동")], 1_100).expect("값");
        assert_eq!(text(&e), "이름은홍길동까지");
        e.undo(2_000).expect("되돌리기");
        assert_eq!(text(&e), "이름은까지");
        e.undo(2_100).expect("되돌리기");
        assert_eq!(text(&e), "까지");
        (0..2).for_each(|_| drop(e.redo(2_200).expect("다시 하기")));
        assert_eq!(text(&e), "이름은홍길동까지");
    }
}

/// 글상자와 겹친 표까지 문서 차례로 돌고, 커서가 갈 수 없는 곳과 화면에 보이지 않는 틀은 지난다.
#[test]
fn boxes_and_tables_inside_are_walked_and_hidden_slots_are_not() {
    let mut doc = DocumentCore::from_bytes(&box_fixture(false, false)).expect("열기");
    let table = |doc: &DocumentCore, para: usize| {
        let p = &doc.document().sections[0].paragraphs[para];
        p.controls.iter().position(|c| matches!(c, Control::Table(_))).expect("표") as u32
    };
    let mut in_cell = cell(5, 1, 0);
    in_cell.cell[0].control = table(&doc, 5);
    let plain = BoxSpot::Plain.find(&doc);
    let mut third = plain.clone();
    third.cell[0].para = 2;
    let spots = [
        (plain.clone(), "글상자"),
        (third, "글상자의 셋째 문단"),
        (BoxSpot::GroupFirst.find(&doc), "묶음 하나"),
        (BoxSpot::GroupSecond.find(&doc), "묶음 둘"),
        (BoxSpot::TableCell(1).find(&doc), "글상자 안의 표"),
        (BoxSpot::Inline.find(&doc), "줄 안"),
        (in_cell, "칸"),
        (body(6, 0), "본문"),
    ];
    for (at, guide) in &spots {
        put_slot(&mut doc, at, guide, guide);
    }
    // 세지 않는 것: 칸 안의 글상자(커서가 가지 않는다), 머리말, 안내문이 없는 빈 틀.
    let deep = BoxSpot::InCell.find(&doc);
    let (p, path) = (deep.para as usize, deep.cell.iter().map(|c| (c.control as usize, c.cell as usize, c.para as usize)).collect::<Vec<_>>());
    doc.insert_click_here_field_at_by_path(0, p, &path, 0, "칸 안의 글상자", "", "", true).expect("누름틀");
    doc.insert_text_in_cell_by_path(0, p, &path, 0, "칸 안의 글상자").expect("글");
    let end = paragraph_len(&doc, 4);
    doc.insert_click_here_field_at(0, 4, end, "", "", "", true).expect("누름틀");
    put_margin(&mut doc, 0, true, 0, "머리말");
    for e in both(doc) {
        let guides: Vec<_> = tour(&e, false).into_iter().map(|x| x.guide).collect();
        assert_eq!(guides, spots.iter().map(|s| s.1).collect::<Vec<_>>());
        let first = ask(&e, None, false, false).expect("처음");
        assert_eq!((first.total, first.left), (spots.len() as u32, spots.len() as u32));
    }
}

fn paragraph_len(doc: &DocumentCore, para: u32) -> usize {
    paragraph_of(doc, &body(para, 0)).text.chars().count()
}

/// 맞붙은 빈 틀 둘은 커서 자리가 같다. 앞의 것이 차면 뒤의 것도 같은 자리에서 시작하므로 지나간다.
#[test]
fn slots_side_by_side_are_one_stop() {
    let mut doc = DocumentCore::from_bytes(&form_fixture(false)).expect("열기");
    let end = paragraph_len(&doc, 4) as u32;
    put_slot(&mut doc, &body(4, end), "성", "성");
    put_slot(&mut doc, &body(4, end + 1), "이름", "이름");
    for mut e in both(doc) {
        let here = body(4, end);
        assert_eq!(tour(&e, false).len(), 4);
        let last = ask(&e, Some(&here), false, false).expect("마지막");
        assert!(!last.moved && last.total == 5 && last.start == here, "{last:?}");
        fill(&mut e, &here, "홍");
        let last = ask(&e, Some(&at(&here, end + 1)), false, false).expect("마지막");
        assert!(!last.moved && last.start == here && last.end == at(&here, end + 1), "{last:?}");
        assert_eq!(ask(&e, Some(&here), true, false).map(|x| x.start), Some(body(3, 4)));
    }
}

/// 물어도 문서와 저장본이 그대로다.
#[test]
fn asking_changes_nothing() {
    for (e, hwpx) in forms().into_iter().zip([false, true]) {
        let mut e = e;
        let revision = e.revision();
        assert_eq!(tour(&e, false).len(), 3);
        assert_eq!(e.revision(), revision);
        let snap = e.export_for_save().expect("내보내기");
        let out = snap.merged().expect("병합");
        snap.check(&out).expect("검증");
        assert!(out == form_fixture(hwpx), "저장본이 받은 파일과 다르다");
    }
}

#[test]
fn the_command_answers_and_refuses() {
    let dir = tempfile::tempdir().expect("임시 폴더");
    std::fs::write(dir.path().join("form.hwpx"), form_fixture(true)).expect("쓰기");
    let core = Core::with_fixture_root(dir.path().to_path_buf());
    let id = dispatch(&core, "doc_open_path", json!({ "path": "form.hwpx" })).expect("열기")["docId"].as_str().expect("번호").to_string();
    core.docs.wait_settled(&id, Duration::from_secs(60)).expect("다 열림");
    let ask = |args: Value| dispatch(&core, "doc_slot", args);
    let v = ask(json!({ "docId": id, "from": null, "dir": 1, "empty": true, "enter": false })).expect("답");
    let want = json!({ "start": cell(1, 1, 0), "end": cell(1, 1, 0), "moved": true, "guide": "이름을 적으세요", "filled": false, "index": 1, "total": 3, "left": 3, "ready": 3, "skips": false });
    assert_eq!(v, want);
    // 고른 글의 시작은 없어도 되고 있어도 된다.
    let v = ask(json!({ "docId": id, "from": cell(1, 1, 0), "start": body(0, 0), "dir": 1, "empty": false, "enter": false })).expect("답");
    assert_eq!((&v["start"], &v["moved"]), (&json!(cell(1, 3, 0)), &json!(true)));
    assert_eq!(ask(json!({ "docId": id, "from": body(0, 0), "dir": -1, "empty": false, "enter": true })).expect("답"), Value::Null);
    for (args, code) in [
        (json!({ "docId": id, "from": null, "dir": 0, "empty": true, "enter": false }), ErrorCode::BadArgs),
        (json!({ "docId": id, "from": null, "dir": 2, "empty": true, "enter": false }), ErrorCode::BadArgs),
        (json!({ "docId": id, "from": body(99, 0), "dir": 1, "empty": true, "enter": false }), ErrorCode::BadPosition),
        (json!({ "docId": id, "from": body(0, 99), "dir": 1, "empty": false, "enter": true }), ErrorCode::BadPosition),
    ] {
        assert_eq!(ask(args.clone()).unwrap_err().code, code, "{args}");
    }
}

/// 이번에 채운 틀에 맞붙은 빈 틀로는 데려가지 않는다: 거기에 친 글은 앞 틀에 든다. 뒤에 다른 채울 곳이 있어도 그렇다.
#[test]
fn an_empty_slot_behind_the_one_just_filled_is_passed_by() {
    let mut doc = DocumentCore::from_bytes(&form_fixture(false)).expect("열기");
    let a = cell(1, 5, 0);
    put_slot(&mut doc, &a, "성", "성");
    put_slot(&mut doc, &at(&a, 1), "이름", "이름");
    let line = body(3, 4);
    for mut e in both(doc) {
        let go = |e: &DocEngine, from: &TextPos, back, empty| ask(e, Some(from), back, empty).map(|x| (x.start, x.guide, x.moved, x.left, x.ready));
        // 둘 다 비었으면 앞의 것이 채울 곳이다.
        assert_eq!(go(&e, &line, true, false), Some((a.clone(), "성".into(), true, 5, 4)));
        fill(&mut e, &a, "홍");
        // 채운 앞 틀의 끝이 빈 뒤 틀의 자리다.
        assert_eq!(go(&e, &line, true, false), Some((a.clone(), "성".into(), true, 4, 3)), "뒤에서 앞으로");
        for o in 0..=1 {
            assert_eq!(go(&e, &at(&a, o), false, false), Some((line.clone(), "기간을 적으세요".into(), true, 4, 3)), "{o}: 앞에서 뒤로");
            assert_eq!(go(&e, &at(&a, o), false, true), Some((line.clone(), "기간을 적으세요".into(), true, 4, 3)), "{o}: 빈 곳만");
        }
        for (p, text) in [(cell(1, 1, 0), "홍길동"), (cell(1, 3, 0), "총무과"), (line.clone(), "오월")] {
            fill(&mut e, &p, text);
        }
        // 남은 것이 그런 틀뿐이면 그것을 주되 옮기지 않는다.
        for from in [None, Some(&line), Some(&a)] {
            let last = ask(&e, from, false, true).expect("남은 빈 곳");
            assert_eq!((last.guide.as_str(), last.moved, last.filled, last.left, last.ready), ("이름", false, false, 1, 0), "{from:?}");
        }
        // 다시 열면 채울 수 있다.
        let out = e.export_for_save().expect("내보내기").merged().expect("저장");
        let again = DocEngine::open(&out).expect("다시 열기");
        assert_eq!(ask(&again, None, false, true).map(|x| (x.start, x.guide, x.moved, x.ready)), Some((at(&a, 1), "이름".into(), true, 1)));
    }
}

/// 값이 든 채 받은 틀 둘이 맞붙어 있으면 둘 다 선다.
#[test]
fn filled_slots_side_by_side_are_two_stops() {
    let mut doc = DocumentCore::from_bytes(&form_fixture(false)).expect("열기");
    let a = cell(1, 5, 0);
    put_slot(&mut doc, &a, "성", "홍");
    put_slot(&mut doc, &at(&a, 1), "이름", "길동");
    for mut e in both(doc) {
        let mut spans: Vec<_> = tour(&e, false).into_iter().map(|x| (x.start, x.end)).collect();
        assert_eq!(spans[2..4], [(a.clone(), at(&a, 1)), (at(&a, 1), at(&a, 3))]);
        spans.reverse();
        assert_eq!(tour(&e, true).into_iter().map(|x| (x.start, x.end)).collect::<Vec<_>>(), spans);
        assert_eq!(ask(&e, Some(&body(3, 4)), true, false).map(|x| x.start), Some(at(&a, 1)));
        // 뒤 틀의 값을 골라 지우고 이어 치려는 커서는 뒤 틀에 있다.
        let here = at(&a, 1);
        e.apply(&[EditCmd::DeleteRange { from: here.clone(), to: at(&a, 3) }, EditCmd::InsertText { at: here.clone(), text: String::new() }], 0).expect("지우기");
        assert_eq!([false, true].map(|back| ask(&e, Some(&here), back, false).map(|x| x.start)), [Some(body(3, 4)), Some(a.clone())]);
    }
}

/// 값이 든 채 받은 틀 바로 뒤에 빈 틀이 맞붙어 있어도 둘 다 선다. 고른 값의 끝은 빈 틀의 자리이기도 하다.
#[test]
fn a_filled_slot_and_the_empty_one_behind_it_are_two_stops() {
    let mut doc = DocumentCore::from_bytes(&form_fixture(false)).expect("열기");
    let a = cell(1, 5, 0);
    put_slot(&mut doc, &a, "성", "홍");
    put_slot(&mut doc, &at(&a, 1), "이름", "이름");
    for e in both(doc) {
        let mut want = vec![cell(1, 1, 0), cell(1, 3, 0), a.clone(), at(&a, 1), body(3, 4)];
        let starts = |back| tour(&e, back).into_iter().map(|x| x.start).collect::<Vec<_>>();
        assert_eq!(starts(false), want);
        want.reverse();
        assert_eq!(starts(true), want);
        // 값을 고른 채 빈 곳만 찾아도 바로 뒤의 틀이 먼저다. 뒤로는 앞의 빈 곳이다.
        let picked = ask(&e, Some(&at(&a, 1)), true, false).expect("앞의 것");
        assert_eq!((picked.start.clone(), picked.filled), (a.clone(), true));
        assert_eq!([false, true].map(|back| onward(&e, &picked, back, true).map(|x| (x.start, x.moved))), [Some((at(&a, 1), true)), Some((cell(1, 3, 0), true))]);
        // 고른 글이 그 값과 똑같지 않으면 커서만 본다.
        for start in [at(&a, 1), cell(1, 1, 0), body(3, 0)] {
            assert_eq!(e.slot_from(Some(&at(&a, 1)), Some(&start), false, false).expect("채울 곳").map(|x| x.start), Some(body(3, 4)), "{start:?}");
        }
    }
}
