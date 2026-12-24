//! 바꾸기 명령 `ReplaceRange` 시험(M3b T2). `cargo test -p bitgeul-core --all-features --test replace`
//!
//! 글자 모양은 rhwp `replace_text_inheriting_char_shapes` 규칙(새 글자 i = 지운 글자 i의 모양, 넘치면
//! 마지막 지운 글자의 모양)을 따라야 하고, 되돌리기는 조각 없이 한 번에 돌아와야 한다.
#![cfg(feature = "testkit")]

use bitgeul_core::engine::{DocEngine, UndoView};
use bitgeul_core::protocol::{CellStep, EditCmd, ErrorCode, TextPos};
use bitgeul_core::testkit::{
    cell_note_fixture, cell_object_fixture, edit_fixture, locked_hwp_fixture, object_fixture, EditFixture, ObjectKind,
};
use rhwp::model::control::Control;
use rhwp::model::paragraph::Paragraph;

fn plain(pages: u32) -> DocEngine {
    DocEngine::open(&edit_fixture(EditFixture::Plain { pages })).expect("열기")
}

fn body(para: u32, offset: u32) -> TextPos {
    TextPos { section: 0, para, offset, cell: Vec::new() }
}

/// `EditFixture::Table`·`cell_object_fixture`의 칸 `cell` 문단 `para`, 글자 `offset`.
fn cp(cell: u32, para: u32, offset: u32) -> TextPos {
    TextPos { section: 0, para: 1, offset, cell: vec![CellStep { control: 0, cell, para }] }
}

fn replace(start: TextPos, end: TextPos, text: &str, expect: &str) -> EditCmd {
    EditCmd::ReplaceRange { start, end, text: text.to_string(), expect: expect.to_string() }
}

fn text(e: &DocEngine, para: usize) -> String {
    e.core_for_test().document().sections[0].paragraphs[para].text.clone()
}

fn all_texts(e: &DocEngine) -> Vec<String> {
    e.core_for_test().document().sections[0].paragraphs.iter().map(|p| p.text.clone()).collect()
}

fn runs(e: &DocEngine, para: usize, a: usize, b: usize) -> String {
    e.core_for_test().get_char_shape_runs_native(0, para, a, b).expect("글자 모양 구간")
}

fn bold(e: &mut DocEngine, para: usize, a: usize, b: usize) {
    e.core_mut_for_test()
        .apply_char_format_native(0, para, a, b, r#"{"bold":true}"#)
        .expect("굵게");
}

/// 본문 문단 글을 `s`로 바꾼다(지우고 넣기, 한 요청).
fn set_text(e: &mut DocEngine, para: u32, s: &str) {
    let len = text(e, para as usize).chars().count() as u32;
    e.apply(
        &[
            EditCmd::DeleteRange { from: body(para, 0), to: body(para, len) },
            EditCmd::InsertText { at: body(para, 0), text: s.to_string() },
        ],
        0,
    )
    .expect("글 바꾸기");
}

/// 글자마다의 모양 id를 처음 나온 차례 번호로 바꾼 열(모양 id 값이 아닌 모양 바뀜 무늬를 비교한다).
fn pattern(p: &Paragraph, from: usize, to: usize) -> Vec<usize> {
    let mut seen: Vec<u32> = Vec::new();
    (from..to)
        .map(|i| {
            let id = p.char_shape_id_at(i).expect("글자 모양");
            match seen.iter().position(|s| *s == id) {
                Some(k) => k,
                None => {
                    seen.push(id);
                    seen.len() - 1
                }
            }
        })
        .collect()
}

fn cell_para(e: &DocEngine, cell: usize, para: usize) -> &Paragraph {
    let Control::Table(t) = &e.core_for_test().document().sections[0].paragraphs[1].controls[0] else {
        panic!("표 아님")
    };
    &t.cells[cell].paragraphs[para]
}

#[test]
fn replace_in_body_changes_text_and_caret() {
    let mut e = plain(1);
    assert_eq!(text(&e, 0), "빛글 시험 1-1");
    let r = e.apply(&[replace(body(0, 3), body(0, 5), "검사", "시험")], 0).unwrap();
    assert_eq!(text(&e, 0), "빛글 검사 1-1");
    assert_eq!(r.caret.pos, body(0, 5));
    assert_eq!(e.revision(), 1);
    // 길이가 다른 말: 커서는 새 글 끝.
    let r = e.apply(&[replace(body(1, 3), body(1, 5), "긴 낱말", "시험")], 10).unwrap();
    assert_eq!(text(&e, 1), "빛글 긴 낱말 1-2");
    assert_eq!(r.caret.pos, body(1, 7));
}

#[test]
fn replace_matches_rhwp_rule_in_body() {
    let mut ours = plain(1);
    let mut theirs = plain(1);
    for e in [&mut ours, &mut theirs] {
        set_text(e, 1, "가나다라마바");
        bold(e, 1, 0, 3);
    }
    ours.apply(&[replace(body(1, 2), body(1, 4), "XYZ", "다라")], 0).unwrap();
    theirs.core_mut_for_test().replace_text_native(0, 1, 2, 2, "XYZ").expect("rhwp 바꾸기");
    assert_eq!(text(&ours, 1), "가나XYZ마바");
    assert_eq!(text(&theirs, 1), "가나XYZ마바");
    assert_eq!(runs(&ours, 1, 0, 7), runs(&theirs, 1, 0, 7));
    // 규칙: X = 다(굵게), Y·Z = 라(보통, 넘치는 꼬리는 마지막 지운 글자).
    let p = &ours.core_for_test().document().sections[0].paragraphs[1];
    assert_eq!(pattern(p, 0, 7), vec![0, 0, 0, 1, 1, 1, 1]);
}

#[test]
fn replace_in_cell_follows_same_rule() {
    let mut e = DocEngine::open(&edit_fixture(EditFixture::Table)).expect("열기");
    // 칸 0 문단 0 "칸1" → "칸1가나다라마바", 칸 안 2..5("가나다") 굵게.
    e.apply(&[EditCmd::InsertText { at: cp(0, 0, 2), text: "가나다라마바".into() }], 0).unwrap();
    e.core_mut_for_test()
        .apply_char_format_in_cell_by_path(0, 1, &[(0, 0, 0)], 2, 5, r#"{"bold":true}"#)
        .expect("칸 굵게");
    // 본문 문단 2에도 같은 글·같은 굵게.
    set_text(&mut e, 2, "가나다라마바");
    bold(&mut e, 2, 0, 3);

    e.apply(&[replace(cp(0, 0, 4), cp(0, 0, 6), "XYZ", "다라")], 2000).unwrap();
    e.apply(&[replace(body(2, 2), body(2, 4), "XYZ", "다라")], 4000).unwrap();
    assert_eq!(cell_para(&e, 0, 0).text, "칸1가나XYZ마바");
    assert_eq!(text(&e, 2), "가나XYZ마바");
    let cell_ids = pattern(cell_para(&e, 0, 0), 2, 9);
    let body_ids = pattern(&e.core_for_test().document().sections[0].paragraphs[2], 0, 7);
    assert_eq!(cell_ids, body_ids);
    assert_eq!(cell_ids, vec![0, 0, 0, 1, 1, 1, 1]);
    assert!(matches!(e.last_applied_for_test()[0].undo, UndoView::Unreplace { .. }));

    // 칸 되돌리기·다시 하기.
    e.undo(10_000).unwrap().unwrap(); // 본문
    e.undo(10_100).unwrap().unwrap(); // 칸
    assert_eq!(cell_para(&e, 0, 0).text, "칸1가나다라마바");
    assert_eq!(pattern(cell_para(&e, 0, 0), 2, 8), vec![0, 0, 0, 1, 1, 1]);
    e.redo(10_200).unwrap().unwrap();
    assert_eq!(cell_para(&e, 0, 0).text, "칸1가나XYZ마바");
    assert_eq!(pattern(cell_para(&e, 0, 0), 2, 9), vec![0, 0, 0, 1, 1, 1, 1]);
}

#[test]
fn undo_restores_text_and_char_shapes() {
    let mut e = plain(1);
    set_text(&mut e, 1, "가나다라마바");
    bold(&mut e, 1, 1, 3);
    let before = runs(&e, 1, 0, 6);
    e.apply(&[replace(body(1, 2), body(1, 4), "XYZW", "다라")], 5000).unwrap();
    assert_eq!(text(&e, 1), "가나XYZW마바");
    let r = e.undo(10_000).unwrap().unwrap();
    assert_eq!((text(&e, 1), runs(&e, 1, 0, 6)), ("가나다라마바".to_string(), before));
    assert_eq!(r.caret.pos, body(1, 2));
    e.redo(20_000).unwrap().unwrap();
    assert_eq!(text(&e, 1), "가나XYZW마바");
}

/// 많이 바꾼 묶음은 문서 사본 하나로, 적게 바꾼 묶음은 바꾼 곳마다 도로 바꾸어 되돌린다.
#[test]
fn replace_all_is_one_undo_step() {
    let mut e = plain(30);
    let n = all_texts(&e).len() as u32;
    assert_eq!(n, 300);
    assert!(all_texts(&e).iter().all(|t| t.chars().skip(3).take(2).collect::<String>() == "시험"));
    for (count, whole) in [(n, true), (100, false)] {
        let cmds: Vec<EditCmd> = (0..count).rev().map(|p| replace(body(p, 3), body(p, 5), "검사", "시험")).collect();
        e.apply(&cmds, 0).unwrap();
        let changed = |e: &DocEngine| all_texts(e).iter().filter(|t| !t.contains("시험") && t.contains("검사")).count();
        assert_eq!(changed(&e), count as usize);
        let applied = e.last_applied_for_test();
        let undos: Vec<&UndoView> = applied.iter().map(|a| &a.undo).collect();
        assert_eq!(undos.len(), count as usize);
        if whole {
            assert!(matches!(undos[0], UndoView::Snapshot) && undos[1..].iter().all(|u| matches!(u, UndoView::Held)));
        } else {
            assert!(undos.iter().all(|u| matches!(u, UndoView::Unreplace { .. })));
        }
        e.undo(10).unwrap().unwrap();
        assert_eq!(changed(&e), 0);
        assert!(e.undo(20).unwrap().is_none(), "되돌리기 한 번에 모두");
    }
}

#[test]
fn replace_refuses_when_text_differs() {
    let mut e = plain(1);
    let bytes = e.core_for_test().export_hwp_native().unwrap();
    let err = e.apply(&[replace(body(0, 3), body(0, 5), "검사", "시엄")], 0).unwrap_err();
    assert_eq!(err.code, ErrorCode::BadPosition);
    assert_eq!((e.revision(), e.core_for_test().export_hwp_native().unwrap()), (0, bytes));

    // 묶음 가운데 어긋난 명령: 앞 명령도 되돌려 통째로 그대로.
    let texts = all_texts(&e);
    let runs0 = runs(&e, 0, 0, 9);
    let err = e
        .apply(
            &[
                replace(body(2, 3), body(2, 5), "검사", "시험"),
                replace(body(1, 3), body(1, 5), "검사", "시엄"),
                replace(body(0, 3), body(0, 5), "검사", "시험"),
            ],
            0,
        )
        .unwrap_err();
    assert_eq!(err.code, ErrorCode::BadPosition);
    assert_eq!(all_texts(&e), texts);
    assert_eq!(runs(&e, 0, 0, 9), runs0);
    assert_eq!(e.revision(), 0);
    assert!(e.undo(10).unwrap().is_none(), "기록도 없다");
}

#[test]
fn replace_rejects_bad_shapes() {
    let mut e = plain(1);
    let texts = all_texts(&e);
    let bad = [
        // 문단을 넘음
        replace(body(0, 3), body(1, 2), "가", "시험 1-1빛글"),
        // 빈 범위, 거꾸로
        replace(body(0, 3), body(0, 3), "가", ""),
        replace(body(0, 5), body(0, 3), "가", "시험"),
        // 칸·본문 섞임
        replace(body(0, 3), cp(0, 0, 1), "가", "시험"),
        // 줄바꿈·제어 글자
        replace(body(0, 3), body(0, 5), "검\n사", "시험"),
        replace(body(0, 3), body(0, 5), "검\r사", "시험"),
        // 문단 끝을 넘음, 없는 문단
        replace(body(0, 3), body(0, 99), "가", "시험 1-1"),
        replace(body(99, 0), body(99, 1), "가", "빛"),
    ];
    for cmd in bad {
        let err = e.apply(std::slice::from_ref(&cmd), 0).unwrap_err();
        assert_eq!(err.code, ErrorCode::BadPosition, "{cmd:?}");
    }
    assert_eq!(all_texts(&e), texts);
    assert_eq!(e.revision(), 0);
    // 탭은 받는다.
    e.apply(&[replace(body(0, 3), body(0, 5), "검\t사", "시험")], 0).unwrap();
    assert_eq!(text(&e, 0), "빛글 검\t사 1-1");
}

#[test]
fn replace_refuses_range_over_control() {
    let mut e = DocEngine::open(&object_fixture(ObjectKind::Table)).expect("열기");
    // 문단 3 "자차카타", 표가 글 가운데(2).
    assert_eq!(text(&e, 3), "자차카타");
    let err = e.apply(&[replace(body(3, 1), body(3, 3), "가", "차카")], 0).unwrap_err();
    assert_eq!(err.code, ErrorCode::BadPosition);
    assert_eq!(text(&e, 3), "자차카타");
    // 경계에 닿기만 하면 된다. 표는 남는다.
    e.apply(&[replace(body(3, 0), body(3, 2), "가나다", "자차")], 0).unwrap();
    e.apply(&[replace(body(3, 3), body(3, 5), "라", "카타")], 2000).unwrap();
    assert_eq!(text(&e, 3), "가나다라");
    let p = &e.core_for_test().document().sections[0].paragraphs[3];
    assert_eq!(p.controls.iter().filter(|c| matches!(c, Control::Table(_))).count(), 1);
    e.undo(5000).unwrap().unwrap();
    e.undo(6000).unwrap().unwrap();
    assert_eq!(text(&e, 3), "자차카타");

    // 칸: 칸 2 "칸3", 그림이 글 가운데(1).
    let mut e = DocEngine::open(&cell_object_fixture()).expect("열기");
    assert_eq!(cell_para(&e, 2, 0).text, "칸3");
    let err = e.apply(&[replace(cp(2, 0, 0), cp(2, 0, 2), "가", "칸3")], 0).unwrap_err();
    assert_eq!(err.code, ErrorCode::BadPosition);
    e.apply(&[replace(cp(2, 0, 1), cp(2, 0, 2), "삼", "3")], 0).unwrap();
    assert_eq!(cell_para(&e, 2, 0).text, "칸삼");
    assert_eq!(cell_para(&e, 2, 0).controls.len(), 1);
    // 칸에서도 지금 글이 다르면 거절.
    let err = e.apply(&[replace(cp(1, 0, 0), cp(1, 0, 2), "가", "칸9")], 0).unwrap_err();
    assert_eq!(err.code, ErrorCode::BadPosition);
}

#[test]
fn replace_with_empty_text_deletes() {
    let mut e = plain(1);
    let r = e.apply(&[replace(body(0, 3), body(0, 5), "", "시험")], 0).unwrap();
    assert_eq!(text(&e, 0), "빛글  1-1");
    assert_eq!(r.caret.pos, body(0, 3));
    e.undo(10).unwrap().unwrap();
    assert_eq!(text(&e, 0), "빛글 시험 1-1");

    let mut e = DocEngine::open(&edit_fixture(EditFixture::Table)).expect("열기");
    e.apply(&[replace(cp(1, 0, 0), cp(1, 0, 1), "", "칸")], 0).unwrap();
    assert_eq!(cell_para(&e, 1, 0).text, "2");
    e.undo(10).unwrap().unwrap();
    assert_eq!(cell_para(&e, 1, 0).text, "칸2");
}

#[test]
fn locked_paragraph_is_refused_and_pos_locked_agrees() {
    let mut e = DocEngine::open(&locked_hwp_fixture()).unwrap();
    assert!(e.pos_locked_for_test(&body(1, 0)).unwrap());
    assert!(!e.pos_locked_for_test(&body(0, 0)).unwrap());
    let err = e
        .apply(
            &[
                replace(body(0, 3), body(0, 5), "검사", "시험"),
                replace(body(1, 3), body(1, 5), "검사", "시험"),
            ],
            0,
        )
        .unwrap_err();
    assert_eq!(err.code, ErrorCode::PartLocked);
    assert_eq!(text(&e, 0), "빛글 시험 1-1", "통째로 거절");
}

#[test]
fn pos_locked_follows_journal() {
    let mut e = DocEngine::open(&locked_hwp_fixture()).unwrap();
    e.apply(&[EditCmd::SplitParagraph { at: body(0, 2) }], 0).unwrap();
    assert_eq!(text(&e, 2), "빛글 시험 1-2");
    assert!(e.pos_locked_for_test(&body(2, 0)).unwrap(), "잠긴 원본 문단 1은 지금 문단 2");
    assert!(!e.pos_locked_for_test(&body(1, 0)).unwrap(), "새 문단");
    assert!(!e.pos_locked_for_test(&body(0, 0)).unwrap());
    let err = e.apply(&[replace(body(2, 3), body(2, 5), "검사", "시험")], 10).unwrap_err();
    assert_eq!(err.code, ErrorCode::PartLocked);
    // 지도 밖 번호는 잠김.
    assert!(e.pos_locked_for_test(&body(9999, 0)).unwrap());
}

/// `at`이 가리키는 본문이나 칸의 문단.
fn para_of<'a>(e: &'a DocEngine, at: &TextPos) -> &'a Paragraph {
    match at.cell.first() {
        Some(s) => cell_para(e, s.cell as usize, s.para as usize),
        None => &e.core_for_test().document().sections[0].paragraphs[at.para as usize],
    }
}

/// 글과 그 문단의 컨트롤·필드가 놓인 글자.
fn laid(e: &DocEngine, at: &TextPos) -> (String, Vec<usize>, Vec<(usize, usize)>) {
    let p = para_of(e, at);
    (p.text.clone(), p.control_text_positions(), p.field_ranges.iter().map(|f| (f.start_char_idx, f.end_char_idx)).collect())
}

fn save(e: &mut DocEngine) -> Vec<u8> {
    let snap = e.export_for_save().expect("내보내기");
    let bytes = snap.merged().expect("병합");
    snap.check(&bytes).expect("검증");
    bytes
}

/// `at` 문단의 `[a, b)`를 `new`로 바꾸면 a에 붙은 것은 새 글 앞에, b에 붙은 것은 새 글 뒤에 남는다. 되돌리면 받은 파일이다.
fn stays_in_place(o: &[u8], at: &TextPos, (a, b): (u32, u32), new: &str) {
    let what = format!("{at:?} {a}..{b} {new:?}");
    let mut e = DocEngine::open(o).expect("열기");
    let before = laid(&e, at);
    let pick = |from: u32, to: u32| before.0.chars().skip(from as usize).take((to - from) as usize).collect::<String>();
    let len = before.0.chars().count() as u32;
    let shift = |i: usize| if i >= b as usize { i + new.chars().count() - (b - a) as usize } else { i };
    let want = (
        format!("{}{new}{}", pick(0, a), pick(b, len)),
        before.1.iter().map(|i| shift(*i)).collect::<Vec<_>>(),
        before.2.iter().map(|f| (shift(f.0), shift(f.1))).collect::<Vec<_>>(),
    );
    let pos = |offset| TextPos { offset, ..at.clone() };
    e.apply(&[replace(pos(a), pos(b), new, &pick(a, b))], 0).unwrap_or_else(|x| panic!("{what}: {x:?}"));
    assert_eq!(laid(&e, at), want, "{what}");
    let saved = save(&mut e);
    assert_eq!(laid(&DocEngine::open(&saved).expect("다시 열기"), at), want, "{what}: 저장본");
    e.undo(10).unwrap().unwrap();
    assert_eq!(laid(&e, at), before, "{what}: 되돌리기");
    assert!(save(&mut e) == o, "{what}: 되돌린 저장본");
    e.redo(20).unwrap().unwrap();
    assert_eq!(laid(&e, at), want, "{what}: 다시 하기");
    assert!(save(&mut e) == saved, "{what}: 다시 한 저장본");
}

#[test]
fn a_note_number_stays_on_its_side_of_the_new_text() {
    for hwpx in [false, true] {
        let o = cell_note_fixture(hwpx, true);
        for at in [body(0, 0), body(2, 0), cp(1, 0, 0), cp(3, 0, 0)] {
            let (text, spots, _) = laid(&DocEngine::open(&o).unwrap(), &at);
            let len = text.chars().count() as u32;
            assert!(spots.contains(&1), "hwpx={hwpx} {at:?}: {spots:?}");
            for new in ["새로운 말", ""] {
                stays_in_place(&o, &at, (0, 1), new);
                stays_in_place(&o, &at, (1, 2), new);
                stays_in_place(&o, &at, (1, len), new);
            }
        }
    }
}

#[test]
fn things_on_both_sides_keep_their_sides() {
    for hwpx in [false, true] {
        let mut core = rhwp::DocumentCore::from_bytes(&edit_fixture(EditFixture::Plain { pages: 1 })).expect("열기");
        // 문단 2: 각주가 글자 1과 2에, 문단 3: 각주(1) 뒤에 누름틀이 글자 2에서 시작, 문단 4: 누름틀만 글자 2에서 시작.
        for (para, at) in [(2, 2), (2, 1), (3, 1)] {
            core.insert_footnote_native(0, para, at).expect("각주");
        }
        for para in [3, 4] {
            core.insert_click_here_field_at(0, para, 2, "안내", "", "이름", true).expect("누름틀");
        }
        core.document_mut().sections[0].raw_stream = None;
        let o = if hwpx { core.export_hwpx_native() } else { core.export_hwp_native() }.expect("내보내기");
        for para in [2, 3, 4] {
            for new in ["새", "새로운 말", ""] {
                stays_in_place(&o, &body(para, 0), (1, 2), new);
            }
        }
    }
}

/// 글자를 차지한 자동 번호는 바꿀 글이 아니다. 번호가 든 범위는 찾기에서도 잠긴 곳이다.
#[test]
fn a_number_that_owns_its_letter_is_not_replaced() {
    use rhwp::model::control::{AutoNumber, AutoNumberType};

    for hwpx in [false, true] {
        let mut core = rhwp::DocumentCore::from_bytes(&edit_fixture(EditFixture::Plain { pages: 1 })).expect("열기");
        core.insert_footnote_native(0, 2, 2).expect("각주");
        let p = &mut core.document_mut().sections[0].paragraphs[2];
        // 글자 2의 빈칸을 번호의 자리표로 만든다: 각주가 차지하던 8칸이 번호의 것이 되고 빈칸은 그 안의 한 칸이다.
        assert_eq!(p.text.chars().nth(2), Some(' '));
        p.controls = vec![Control::AutoNumber(AutoNumber { number_type: AutoNumberType::Table, number: 1, assigned_number: 1, ..Default::default() })];
        for o in &mut p.char_offsets[2..3] {
            *o -= 8;
        }
        for o in &mut p.char_offsets[3..] {
            *o -= 1;
        }
        p.char_count -= 1;
        core.document_mut().sections[0].raw_stream = None;
        let o = if hwpx { core.export_hwpx_native() } else { core.export_hwp_native() }.expect("내보내기");
        let mut e = DocEngine::open(&o).expect("열기");
        assert_eq!((text(&e, 2).chars().nth(2), laid(&e, &body(2, 0)).1), (Some(' '), vec![2]), "hwpx={hwpx}");
        let found = e.find(" 시험").expect("찾기").matches;
        let hit = found.iter().find(|m| m.start == body(2, 2)).expect("찾은 곳");
        assert!(hit.locked, "hwpx={hwpx}");
        let err = e.apply(&[replace(body(2, 2), body(2, 5), "가", " 시험")], 0).unwrap_err();
        assert_eq!(err.code, ErrorCode::BadPosition, "hwpx={hwpx}");
        assert!(save(&mut e) == o);
    }
}
