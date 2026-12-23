//! 낱말 단위 커서 이동(`Motion::WordLeft`·`WordRight`)과 그것으로 구한 범위 지우기.
//! `cargo test -p bitgeul-core --all-features --test caret_word`
//!
//! 갈래는 셋이다: 빈칸, 글자(한글·한자·영문·숫자), 그 밖의 부호. 글 사이에 놓인 개체와 필드는 낱말로 넘지 않는다.
#![cfg(feature = "testkit")]

use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use bitgeul_core::clock::ManualClock;
use bitgeul_core::config::{CoreConfig, SaveTiming};
use bitgeul_core::engine::DocEngine;
use bitgeul_core::protocol::{CellStep, DocStatus, EditCmd, MarginKind, Motion, Placement, SaveState, TextPos};
use bitgeul_core::session::DocManager;
use bitgeul_core::testkit::{edit_fixture, edit_fixture_hwpx, make_odt, png_bytes, EditFixture};
use rhwp::model::control::Control;
use rhwp::DocumentCore;

use Motion::{WordLeft, WordRight};

const FORMATS: [bool; 2] = [false, true];

fn bytes(kind: EditFixture, hwpx: bool) -> Vec<u8> {
    if hwpx {
        edit_fixture_hwpx(kind)
    } else {
        edit_fixture(kind)
    }
}

fn open(kind: EditFixture, hwpx: bool) -> DocEngine {
    DocEngine::open(&bytes(kind, hwpx)).expect("열기")
}

fn body(para: u32, offset: u32) -> TextPos {
    TextPos { section: 0, para, offset, cell: vec![] }
}

/// 문단 `para`에 놓인 표의 칸 `cell`, 칸 문단 `inner`.
fn cell(para: u32, cell: u32, inner: u32, offset: u32) -> TextPos {
    TextPos { section: 0, para, offset, cell: vec![CellStep { control: 0, cell, para: inner }] }
}

/// 문단 글이 `texts`인 문서.
fn doc(texts: &[&str]) -> DocEngine {
    let mut e = open(EditFixture::LongParagraph, false);
    let mut cmds = vec![EditCmd::DeleteRange { from: body(0, 0), to: body(1, 5) }];
    for (i, text) in texts.iter().enumerate() {
        let p = i as u32;
        if i > 0 {
            let at = body(p - 1, texts[i - 1].chars().count() as u32);
            cmds.push(EditCmd::SplitParagraph { at });
        }
        if !text.is_empty() {
            cmds.push(EditCmd::InsertText { at: body(p, 0), text: text.to_string() });
        }
    }
    e.apply(&cmds, 0).expect("글 넣기");
    e
}

fn go(e: &mut DocEngine, p: &TextPos, m: Motion) -> TextPos {
    e.move_from(p, None, m, None).expect("이동").pos
}

/// `from`에서 `m`을 되풀이해 선 글 자리들. 더 움직이지 않거나 문단이 바뀌면 그친다.
fn stops(e: &mut DocEngine, from: &TextPos, m: Motion) -> Vec<u32> {
    let mut out = Vec::new();
    let mut at = from.clone();
    loop {
        let to = go(e, &at, m);
        let same_paragraph = TextPos { offset: at.offset, ..to.clone() } == at;
        if to == at || !same_paragraph {
            return out;
        }
        out.push(to.offset);
        at = to;
    }
}

fn delete(e: &mut DocEngine, from: &TextPos, to: &TextPos) {
    e.apply(&[EditCmd::DeleteRange { from: from.clone(), to: to.clone() }], 0).expect("지우기");
}

// ---- 갈래 ----

#[test]
fn words_blanks_and_signs_are_three_kinds() {
    let mut e = doc(&["가나다 abc12, (漢字)  끝!"]);
    assert_eq!(stops(&mut e, &body(0, 0), WordRight), [4, 9, 11, 12, 14, 17, 18, 19]);
    assert_eq!(stops(&mut e, &body(0, 19), WordLeft), [18, 17, 14, 12, 11, 9, 4, 0]);
    // 낱말 가운데와 빈칸 가운데에서.
    for (from, m, to) in [(1, WordRight, 4), (2, WordLeft, 0), (3, WordRight, 4), (4, WordLeft, 0), (15, WordRight, 17), (16, WordLeft, 14)] {
        assert_eq!(go(&mut e, &body(0, from), m).offset, to, "{from} {m:?}");
    }
}

#[test]
fn letters_made_of_many_marks_are_not_split() {
    // 식구 그림(5자) + 살빛이 든 손(2자), 첫가끝 한글(3자), 붙임표가 든 e(2자).
    let mut e = doc(&["a👨\u{200D}👩\u{200D}👧👍🏽b \u{1100}\u{1161}\u{11A8} e\u{0301}x"]);
    assert_eq!(stops(&mut e, &body(0, 0), WordRight), [1, 8, 10, 14, 17]);
    assert_eq!(stops(&mut e, &body(0, 17), WordLeft), [14, 10, 8, 1, 0]);
    // 글자 가운데에서 시작해도 경계에 선다.
    assert_eq!((go(&mut e, &body(0, 3), WordRight).offset, go(&mut e, &body(0, 4), WordLeft).offset), (8, 1));
}

// ---- 문단과 그릇의 끝 ----

#[test]
fn paragraph_ends_lead_to_the_neighbours() {
    let mut e = doc(&["앞 글", "", " 뒤"]);
    let path = [body(0, 2), body(0, 3), body(1, 0), body(2, 0), body(2, 1), body(2, 2), body(2, 2)];
    let mut at = body(0, 0);
    for to in &path {
        at = go(&mut e, &at, WordRight);
        assert_eq!(&at, to, "오른쪽");
    }
    for to in &[body(2, 1), body(2, 0), body(1, 0), body(0, 3), body(0, 2), body(0, 0), body(0, 0)] {
        at = go(&mut e, &at, WordLeft);
        assert_eq!(&at, to, "왼쪽");
    }
}

#[test]
fn cells_stop_and_sections_go_on() {
    for hwpx in FORMATS {
        let mut e = open(EditFixture::Table, hwpx);
        for (from, m, to) in [
            (cell(1, 1, 0, 0), WordRight, cell(1, 1, 0, 2)),
            (cell(1, 1, 0, 2), WordRight, cell(1, 1, 0, 2)),
            (cell(1, 1, 0, 2), WordLeft, cell(1, 1, 0, 0)),
            (cell(1, 1, 0, 0), WordLeft, cell(1, 1, 0, 0)),
            (cell(1, 0, 0, 2), WordRight, cell(1, 0, 1, 0)),
            (cell(1, 0, 1, 0), WordLeft, cell(1, 0, 0, 2)),
        ] {
            assert_eq!(go(&mut e, &from, m), to, "hwpx={hwpx} {from:?} {m:?}");
        }
        let mut e = open(EditFixture::TwoSections, hwpx);
        let (end, next) = (body(1, 9), TextPos { section: 1, ..body(0, 0) });
        assert_eq!(go(&mut e, &end, WordRight), next, "hwpx={hwpx}");
        assert_eq!(go(&mut e, &next, WordLeft), end, "hwpx={hwpx}");
        assert!(e.move_from(&body(1, 10), None, WordRight, None).is_err(), "없는 자리");
    }
}

// ---- 글 사이에 놓인 것 ----

/// "각주가 있는 문단"의 글자 3에 각주가 있다.
#[test]
fn a_note_number_is_a_step_of_its_own() {
    for hwpx in FORMATS {
        let mut e = open(EditFixture::Footnote, hwpx);
        let mut walk = |m: Motion, from: u32| {
            let (mut pos, mut after, mut out) = (body(1, from), None, Vec::new());
            for _ in 0..5 {
                let r = e.move_from(&pos, after, m, None).expect("이동");
                (pos, after) = (r.pos, r.after);
                out.push((pos.para, pos.offset, after.is_some()));
            }
            out
        };
        // 번호 앞에서 멈추고, 번호를 지나고, 그다음 낱말로 간다.
        let right = walk(WordRight, 0);
        assert_eq!(right, [(1, 3, false), (1, 3, true), (1, 4, false), (1, 7, false), (1, 9, false)], "hwpx={hwpx}");
        // 뒤에서 오면 번호 뒤에 먼저 닿는다.
        let left = walk(WordLeft, 9);
        assert_eq!(left, [(1, 7, false), (1, 4, false), (1, 3, true), (1, 3, false), (1, 0, false)], "hwpx={hwpx}");
    }
}

#[test]
fn pictures_between_letters_stop_the_word() {
    for hwpx in FORMATS {
        for (at, placement) in [
            (body(1, 0), Placement::Inline),
            (body(1, 0), Placement::Wrap),
            (cell(1, 1, 0, 0), Placement::Inline),
            (cell(1, 1, 0, 0), Placement::Wrap),
        ] {
            let what = format!("hwpx={hwpx} {at:?} {placement:?}");
            let kind = if at.cell.is_empty() { EditFixture::LongParagraph } else { EditFixture::Table };
            let mut e = open(kind, hwpx);
            e.apply(&[EditCmd::InsertText { at: at.clone(), text: "가나다라 ".into() }], 0).expect(&what);
            let name = e.put_picture(png_bytes(30, 20)).expect("그림").name;
            let p = |offset| TextPos { offset, ..at.clone() };
            e.apply(&[EditCmd::InsertPicture { at: p(2), name, width: None, height: None, placement }], 0).expect(&what);
            assert_eq!(stops(&mut e, &p(0), WordRight)[..2], [2, 5], "{what}");
            assert_eq!(stops(&mut e, &p(4), WordLeft), [2, 0], "{what}");
            // 그 범위를 지워도 그림은 남는다.
            let pictures = |e: &DocEngine| {
                let paras = &e.core_for_test().document().sections[0].paragraphs[1].controls;
                let inner = paras.iter().flat_map(|c| match c {
                    Control::Table(t) => t.cells.iter().flat_map(|c| &c.paragraphs).flat_map(|p| &p.controls).collect(),
                    c => vec![c],
                });
                inner.filter(|c| matches!(c, Control::Picture(_))).count()
            };
            delete(&mut e, &p(0), &p(2));
            assert_eq!((pictures(&e), e.text(&p(0), &p(2)).expect("글")), (1, "다라".into()), "{what}");
            e.undo(0).expect("되돌리기").expect("한 번");
            delete(&mut e, &p(2), &p(4));
            assert_eq!((pictures(&e), e.text(&p(0), &p(3)).expect("글")), (1, "가나 ".into()), "{what}");
        }
    }
}

// ---- 머리말과 각주 안 ----

/// 쪽 번호 필드(`#`)와 총 쪽수 필드(`$`)는 자리표가 빈칸이어도 빈칸으로 건너뛰지 않는다.
#[test]
fn page_numbers_in_a_header_are_not_blanks() {
    for hwpx in FORMATS {
        let mut d = DocumentCore::from_bytes(&bytes(EditFixture::Plain { pages: 1 }, hwpx)).expect("열기");
        d.create_header_footer_native(0, true, 0).expect("머리말");
        for (at, c) in "쪽 #/$ 끝".chars().enumerate() {
            match c {
                '#' => d.insert_field_in_hf_native(0, true, 0, 0, at, 1),
                '$' => d.insert_field_in_hf_native(0, true, 0, 0, at, 2),
                c => d.insert_text_in_header_footer_native(0, true, 0, 0, at, &c.to_string()),
            }
            .expect("머리말 글");
        }
        let o = if hwpx { d.export_hwpx_native() } else { d.export_hwp_native() }.expect("내보내기");
        let mut e = DocEngine::open(&o).expect("다시 열기");
        let start = e.zone_info(0, MarginKind::Header, None).expect("물음").caret.expect("자리").pos;
        assert_eq!(stops(&mut e, &start, WordRight), [2, 3, 4, 6, 7], "hwpx={hwpx}");
        let end = TextPos { offset: 7, ..start.clone() };
        assert_eq!(stops(&mut e, &end, WordLeft), [6, 5, 4, 3, 2, 0], "hwpx={hwpx}");
        assert_eq!(go(&mut e, &end, WordRight), end, "hwpx={hwpx}: 머리말 끝");
        assert_eq!(go(&mut e, &start, WordLeft), start, "hwpx={hwpx}: 머리말 처음");
    }
}

/// 각주 글 "  각주 글": 번호와 그 뒤 빈칸(글자 2까지) 앞으로는 가지 않는다.
#[test]
fn a_note_keeps_its_number() {
    for hwpx in FORMATS {
        let mut e = open(EditFixture::Footnote, hwpx);
        let p = |offset| cell(1, 0, 0, offset);
        assert_eq!(stops(&mut e, &p(2), WordRight), [5, 6], "hwpx={hwpx}");
        assert_eq!(stops(&mut e, &p(6), WordLeft), [5, 2], "hwpx={hwpx}");
        delete(&mut e, &p(2), &p(5));
        assert_eq!(e.text(&p(2), &p(3)).expect("글"), "글", "hwpx={hwpx}");
    }
}

// ---- 지우기, 되돌리기, 저장 ----

/// 네 형식에서 낱말 하나를 지우고, 되돌리기 한 번에 돌아오고, 저장본을 다시 열어도 지워져 있다.
#[test]
fn a_deleted_word_comes_back_with_one_undo_in_every_format() {
    let text = "빛글 시험 1-2";
    let plain = |hwpx| bytes(EditFixture::Plain { pages: 1 }, hwpx);
    let files = [
        ("글.hwp", plain(false)),
        ("글.hwpx", plain(true)),
        ("글.odt", make_odt(&["첫 문단", text, "끝 문단"])),
        ("글.md", format!("첫 문단\n\n{text}\n\n끝 문단\n").into_bytes()),
    ];
    let (dir, data) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let mut cfg = CoreConfig::new(data.path().to_path_buf());
    cfg.clock = Arc::new(ManualClock::new(1_000_000));
    cfg.save = SaveTiming { quiet_ms: 50, max_interval_ms: 200 };
    cfg.temp_roots = Vec::new();
    let m = DocManager::with_config(Arc::new(cfg));
    let open = |path: &Path| {
        let s = m.wait_settled(&m.open_path(path).doc_id, Duration::from_secs(60)).unwrap();
        assert!(matches!(s.status, DocStatus::Ready { .. }), "{s:?}");
        s.doc_id
    };
    for (name, original) in files {
        let path = dir.path().join(name);
        std::fs::write(&path, &original).unwrap();
        let id = open(&path);
        let len = |id: &str| m.move_caret(id, body(1, 0), Motion::LineEnd, None).unwrap().pos.offset;
        let shown = |id: &str| m.text(id, body(1, 0), body(1, len(id))).unwrap();
        assert_eq!(shown(&id), text, "{name}");

        let to = m.move_caret(&id, body(1, 3), WordRight, None).unwrap().pos;
        assert_eq!(to, body(1, 6), "{name}");
        let r = m.edit(&id, vec![EditCmd::DeleteRange { from: body(1, 3), to }]).unwrap();
        assert_eq!((r.caret.pos, shown(&id).as_str()), (body(1, 3), "빛글 1-2"), "{name}");
        let from = m.move_caret(&id, body(1, 3), WordLeft, None).unwrap().pos;
        assert_eq!(from, body(1, 0), "{name}");
        m.edit(&id, vec![EditCmd::DeleteRange { from, to: body(1, 3) }]).unwrap();
        assert_eq!(shown(&id), "1-2", "{name}");

        assert!(m.undo(&id).unwrap().is_some(), "{name}");
        assert_eq!(shown(&id), "빛글 1-2", "{name}: 한 번에 낱말 하나");
        assert!(m.undo(&id).unwrap().is_some(), "{name}");
        assert_eq!(shown(&id), text, "{name}: 한 번에 낱말 하나");
        assert!(m.undo(&id).unwrap().is_none(), "{name}");
        m.save_now(&id).unwrap();
        assert!(std::fs::read(&path).unwrap() == original, "{name}: 되돌리면 받은 파일 그대로");

        assert!(m.redo(&id).unwrap().is_some(), "{name}");
        assert_eq!(m.save_now(&id).unwrap(), SaveState::Saved, "{name}");
        m.close(&id).unwrap();
        let id = open(&path);
        assert_eq!(shown(&id), "빛글 1-2", "{name}: 저장본");
        m.close(&id).unwrap();
    }
}
