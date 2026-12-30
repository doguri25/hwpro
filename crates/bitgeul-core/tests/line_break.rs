//! 문단 안 줄 나눔(Shift+Enter): `InsertText`의 글이 `"\n"` 하나일 때.
//! `cargo test -p bitgeul-core --all-features --test line_break`
//!
//! 저장은 제품과 같은 길이다. hwp는 PARA_TEXT의 0x000A, hwpx는 `<hp:lineBreak/>`로 적힌다. 표본 전수는 `tests/break_gate.rs`.
#![cfg(feature = "testkit")]

use std::io::{Cursor, Read};
use std::sync::Arc;
use std::time::Duration;

use bitgeul_core::config::CoreConfig;
use bitgeul_core::engine::DocEngine;
use bitgeul_core::preserve::{
    box_walk, format_walk, merge, note_format_walk, note_walk, text_walk, verify, verify_units, PreserveOptions,
};
use bitgeul_core::protocol::{CellStep, EditCmd, ErrorCode, Motion, TextPos};
use bitgeul_core::session::DocManager;
use bitgeul_core::testkit::{box_fixture, cell_note_fixture, format_fixture_with, make_odt_with_content, odt_content_xml, zone_fixture};
use rhwp::model::control::Control;
use rhwp::model::paragraph::Paragraph;
use rhwp::DocumentCore;

fn body(para: u32, offset: u32) -> TextPos {
    TextPos { section: 0, para, offset, cell: vec![] }
}

/// 문단 6의 표 칸.
fn cell(cell: u32, para: u32, offset: u32) -> TextPos {
    TextPos { section: 0, para: 6, offset, cell: vec![CellStep { control: 0, cell, para }] }
}

fn moved(at: &TextPos, offset: u32) -> TextPos {
    TextPos { offset, ..at.clone() }
}

fn brk(at: &TextPos) -> EditCmd {
    EditCmd::InsertText { at: at.clone(), text: "\n".into() }
}

fn open(o: &[u8]) -> DocEngine {
    DocEngine::open(o).expect("열기")
}

fn para<'a>(core: &'a DocumentCore, at: &TextPos) -> &'a Paragraph {
    let mut paras: &[Paragraph] = &core.document().sections[at.section as usize].paragraphs;
    let mut p = at.para;
    for s in &at.cell {
        paras = match &paras[p as usize].controls[s.control as usize] {
            Control::Table(t) => &t.cells[s.cell as usize].paragraphs,
            Control::Header(h) => &h.paragraphs,
            Control::Footer(h) => &h.paragraphs,
            Control::Footnote(n) => &n.paragraphs,
            Control::Shape(b) => {
                let text = b.textbox_shape_at(s.cell as usize).and_then(|s| s.drawing()?.text_box.as_ref());
                &text.expect("글상자").paragraphs
            }
            _ => panic!("글이 없는 컨트롤"),
        };
        p = s.para;
    }
    &paras[p as usize]
}

fn text(e: &DocEngine, at: &TextPos) -> String {
    para(e.core_for_test(), at).text.clone()
}

fn state(e: &DocEngine) -> [Vec<String>; 5] {
    let core = e.core_for_test();
    [text_walk(core), format_walk(core), note_walk(core), note_format_walk(core), box_walk(core)]
}

fn save(e: &mut DocEngine) -> Vec<u8> {
    let snap = e.export_for_save().expect("내보내기");
    let (out, _) = merge(&snap.base, &snap.r1, &snap.journal, &PreserveOptions::default()).expect("병합");
    verify_units(&snap.base, &out, &snap.r1, &snap.journal).expect("단위 검사");
    verify(&out, &snap.r1, &snap.text, &snap.pictures, &snap.shapes).expect("검증");
    out
}

fn apply(e: &mut DocEngine, cmds: &[EditCmd], what: &str) -> TextPos {
    e.apply(cmds, 0).unwrap_or_else(|x| panic!("{what}: {x:?}")).caret.pos
}

fn undo(e: &mut DocEngine) {
    e.undo(0).expect("되돌리기").expect("되돌릴 것");
}

fn redo(e: &mut DocEngine) {
    e.redo(0).expect("다시 하기").expect("다시 할 것");
}

fn section_xml(hwpx: &[u8]) -> String {
    let mut zip = zip::ZipArchive::new(Cursor::new(hwpx)).expect("zip");
    let mut xml = String::new();
    zip.by_name("Contents/section0.xml").expect("구역").read_to_string(&mut xml).expect("글");
    xml
}

/// 첫 `is`의 안쪽 첫 문단. 표를 품은 것은 한 걸음 더 들어간다.
fn inside(core: &DocumentCore, is: fn(&Control) -> bool) -> TextPos {
    let paras = &core.document().sections[0].paragraphs;
    let (p, c) = paras
        .iter()
        .enumerate()
        .find_map(|(p, x)| Some((p, x.controls.iter().position(is)?)))
        .expect("찾는 컨트롤");
    let mut at = TextPos { section: 0, para: p as u32, offset: 0, cell: vec![CellStep { control: c as u32, cell: 0, para: 0 }] };
    if let Control::Table(t) = &paras[p].controls[c] {
        let note = t.cells.iter().enumerate().find_map(|(i, cell)| {
            let is = |x: &Paragraph| x.controls.iter().position(|c| matches!(c, Control::Footnote(_)));
            cell.paragraphs.iter().enumerate().find_map(|(p, x)| Some((i as u32, p as u32, is(x)? as u32)))
        });
        if let Some((i, p, c)) = note {
            (at.cell[0].cell, at.cell[0].para) = (i, p);
            at.cell.push(CellStep { control: c, cell: 0, para: 0 });
        }
    }
    at
}

/// 글을 넣을 수 있는 가장 앞자리: 각주는 번호와 빈칸 뒤, 그 밖은 0.
fn floor(e: &DocEngine, at: &TextPos) -> u32 {
    let p = para(e.core_for_test(), at);
    let n = p.controls.iter().position(|c| matches!(c, Control::AutoNumber(_)));
    n.map_or(0, |n| p.control_text_positions()[n] as u32 + 2)
}

/// 줄 나눔을 넣을 자리들: (이름, 문서, 자리의 문단 머리).
fn places(hwpx: bool) -> Vec<(String, Vec<u8>, TextPos)> {
    let of = |what: &str, o: Vec<u8>, is: fn(&Control) -> bool| {
        let at = inside(open(&o).core_for_test(), is);
        (format!("{what} hwpx={hwpx}"), o, at)
    };
    let plain = format_fixture_with(hwpx, true);
    vec![
        (format!("본문 hwpx={hwpx}"), plain.clone(), body(1, 0)),
        (format!("칸 hwpx={hwpx}"), plain, cell(0, 1, 0)),
        // 한/글이 쓴 문서처럼 rhwp의 줄 배치 표지가 없는 칸.
        (format!("받은 칸 hwpx={hwpx}"), cell_note_fixture(hwpx, false), TextPos { para: 1, ..cell(0, 0, 0) }),
        of("머리말", zone_fixture(hwpx), |c| matches!(c, Control::Header(_))),
        of("각주", cell_note_fixture(hwpx, false), |c| matches!(c, Control::Footnote(_))),
        of("칸의 각주", cell_note_fixture(hwpx, false), |c| matches!(c, Control::Table(_))),
        of("글상자", box_fixture(hwpx, false), |c| matches!(c, Control::Shape(_))),
    ]
}

/// 문단은 그대로 하나이고 글자 하나가 늘며, 저장본을 다시 열어도 같다. 되돌리면 받은 바이트, 다시 하면 고친 저장본이다.
#[test]
fn a_line_break_is_one_character_in_the_same_paragraph() {
    for (what, o, head) in [false, true].into_iter().flat_map(places) {
        let mut e = open(&o);
        let (was, before) = (text(&e, &head), state(&e));
        let n = was.chars().count() as u32;
        let lo = floor(&e, &head);
        assert!(n >= lo + 2, "{what}: {was:?}");
        // 글 가운데, 글 처음, 문단 끝.
        for k in [(lo + n) / 2, lo, n] {
            let what = format!("{what} 자리 {k}/{n}");
            let at = moved(&head, k);
            let caret = apply(&mut e, &[brk(&at)], &what);
            assert_eq!(caret, moved(&head, k + 1), "{what}: 커서");
            let want: String = was.chars().take(k as usize).chain(['\n']).chain(was.chars().skip(k as usize)).collect();
            assert_eq!(text(&e, &head), want, "{what}");
            let now = state(&e);
            assert_eq!(now.each_ref().map(Vec::len), before.each_ref().map(Vec::len), "{what}: 문단 수");
            let out = save(&mut e);
            let again = open(&out);
            assert_eq!((text(&again, &head), state(&again)), (want, now.clone()), "{what}: 저장본");
            undo(&mut e);
            assert_eq!(state(&e), before, "{what}: 되돌리기");
            assert!(save(&mut e) == o, "{what}: 되돌린 저장본이 받은 파일과 같다");
            redo(&mut e);
            assert_eq!(state(&e), now, "{what}: 다시 하기");
            assert!(save(&mut e) == out, "{what}: 다시 한 저장본");
            undo(&mut e);
        }
    }
}

/// hwpx에는 `<hp:lineBreak/>`로 적힌다.
#[test]
fn hwpx_writes_the_line_break_element() {
    let o = format_fixture_with(true, true);
    let mut e = open(&o);
    let count = |b: &[u8]| section_xml(b).matches(":lineBreak/>").count();
    let was = count(&o);
    apply(&mut e, &[brk(&body(1, 2)), brk(&body(1, 3)), brk(&cell(0, 0, 1))], "셋");
    let out = save(&mut e);
    assert_eq!(count(&out), was + 3);
    assert!(!section_xml(&out).contains("\n"), "글 속에 날 줄바꿈이 없다");
}

/// 지우기(Backspace는 바로 앞 글자의 `DeleteRange`)와 이어 치기. 줄 나눔 뒤에 친 글은 다음 줄에 선다.
#[test]
fn it_is_deleted_like_a_character_and_text_follows_it() {
    for (what, o, head) in [false, true].into_iter().flat_map(places) {
        let mut e = open(&o);
        let was = text(&e, &head);
        let n = was.chars().count() as u32;
        apply(&mut e, &[brk(&moved(&head, n))], &what);
        let end = apply(&mut e, &[EditCmd::InsertText { at: moved(&head, n + 1), text: "다음 줄".into() }], &what);
        assert_eq!((text(&e, &head), end), (format!("{was}\n다음 줄"), moved(&head, n + 5)), "{what}");
        let again = open(&save(&mut e));
        assert_eq!(text(&again, &head), format!("{was}\n다음 줄"), "{what}: 저장본");
        apply(&mut e, &[EditCmd::DeleteRange { from: moved(&head, n), to: moved(&head, n + 1) }], &what);
        assert_eq!(text(&e, &head), format!("{was}다음 줄"), "{what}: 지우기");
        assert!(para(e.core_for_test(), &head).line_segs.len() <= 1, "{what}: 지우면 한 줄로 이어진다");
        save(&mut e);
        // 저장본에서 지우면 줄 나눔이 없던 글이다.
        let mut again = again;
        apply(&mut again, &[EditCmd::DeleteRange { from: moved(&head, n), to: moved(&head, n + 5) }], &what);
        assert_eq!(text(&again, &head), was, "{what}: 저장본에서 지우기");
        save(&mut again);
    }
}

/// 커서는 다음 줄 머리에 선다(문단 끝과 연달아 넣은 빈 줄도). 줄 처음·끝, 위아래, 좌우 옮기기가 줄 나눔을 줄의 끝으로 안다.
#[test]
fn the_caret_stands_at_the_head_of_the_next_line() {
    for (what, o, head) in [false, true].into_iter().flat_map(places) {
        let mut e = open(&o);
        let n = text(&e, &head).chars().count() as u32;
        let lo = floor(&e, &head);
        let k = (lo + n) / 2;
        let at = |o: u32| moved(&head, o);
        apply(&mut e, &[brk(&at(k))], &what);
        let mut rect = |o: u32| e.caret_rect(&at(o)).unwrap().unwrap_or_else(|| panic!("{what}: {o}의 사각형"));
        let (first, before, after) = (rect(lo), rect(k), rect(k + 1));
        assert!((before.y - first.y).abs() < 1.0, "{what}: 줄 나눔 앞은 첫 줄 {before:?} {first:?}");
        assert!(after.y > before.y + before.height * 0.5, "{what}: 뒤는 다음 줄 {before:?} {after:?}");
        assert!(after.x < before.x, "{what}: 줄 머리 {before:?} {after:?}");
        let mut go = |from: u32, m: Motion| e.move_caret(&at(from), m, None).unwrap().pos;
        assert_eq!(go(k + 1, Motion::Left), at(k), "{what}");
        assert_eq!(go(k, Motion::Right), at(k + 1), "{what}");
        assert_eq!(go(lo, Motion::LineEnd), at(k), "{what}: 첫 줄 끝");
        assert_eq!(go(k + 1, Motion::LineEnd), at(n + 1), "{what}: 둘째 줄 끝");
        assert_eq!(go(n + 1, Motion::LineStart), at(k + 1), "{what}: 둘째 줄 처음");
        assert_eq!(go(k, Motion::LineStart), at(lo), "{what}: 첫 줄 처음");
        assert_eq!(go(k + 1, Motion::Up), at(lo), "{what}: 위로");
        let down = go(lo, Motion::Down).offset;
        assert!((k + 1..=n + 1).contains(&down), "{what}: 아래로 {down}");
        undo(&mut e);
        // 문단 끝에 둘: 빈 줄과 마지막 빈 줄.
        apply(&mut e, &[brk(&at(n)), brk(&at(n + 1))], &what);
        let ys: Vec<f32> = [n, n + 1, n + 2].map(|o| e.caret_rect(&at(o)).unwrap().unwrap_or_else(|| panic!("{what}: {o}의 사각형")).y).to_vec();
        assert!(ys[1] > ys[0] + 1.0 && ys[2] > ys[1] + 1.0, "{what}: 빈 줄마다 한 줄 아래 {ys:?}");
    }
}

/// 각주 번호 바로 뒤에도 넣는다(`InsertTextAfter`).
#[test]
fn it_goes_right_behind_a_note_number() {
    for hwpx in [false, true] {
        let o = zone_fixture(hwpx);
        let mut e = open(&o);
        let at = inside(e.core_for_test(), |c| matches!(c, Control::Footnote(_)));
        let (p, control) = (at.para, at.cell[0].control);
        let spot = para(e.core_for_test(), &body(p, 0)).control_text_positions()[control as usize] as u32;
        let cmd = EditCmd::InsertTextAfter { at: body(p, spot), control, text: "\n".into() };
        let was = text(&e, &body(p, 0));
        apply(&mut e, &[cmd], "번호 뒤");
        let want: String = was.chars().take(spot as usize).chain(['\n']).chain(was.chars().skip(spot as usize)).collect();
        assert_eq!(text(&e, &body(p, 0)), want, "hwpx={hwpx}");
        let again = open(&save(&mut e));
        assert_eq!(state(&again), state(&e), "hwpx={hwpx}");
        undo(&mut e);
        assert!(save(&mut e) == o, "hwpx={hwpx}");
    }
}

/// 다른 글과 섞인 줄바꿈, `\r`, 바꾸기의 줄바꿈은 받지 않는다. 문서는 그대로다.
#[test]
fn only_a_lone_break_is_accepted() {
    let mut e = open(&format_fixture_with(false, true));
    for text in ["가\n", "\n가", "\n\n", "\r", "\r\n", "\u{2028}\n", "\u{b}"] {
        let r = e.apply(&[EditCmd::InsertText { at: body(1, 1), text: text.into() }], 0);
        assert_eq!(r.expect_err("막음").code, ErrorCode::BadPosition, "{text:?}");
    }
    let expect: String = text(&e, &body(1, 0)).chars().take(1).collect();
    let swap = EditCmd::ReplaceRange { start: body(1, 0), end: body(1, 1), expect, text: "\n".into() };
    assert_eq!(e.apply(&[swap], 0).expect_err("막음").code, ErrorCode::BadPosition);
    assert_eq!(e.revision(), 0);
}

/// 마크다운과 ODT에서도 줄만 나눈다: 문단은 그대로이고, 저장본을 다시 열어도 같으며, 되돌리면 받은 바이트다.
#[test]
fn text_formats_break_lines_too() {
    let (dir, data) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let mut cfg = CoreConfig::new(data.path().to_path_buf());
    cfg.temp_roots = Vec::new();
    let m = DocManager::with_config(Arc::new(cfg));
    let odt = make_odt_with_content(&odt_content_xml("<text:p>글 하나</text:p><text:p>글 둘</text:p>"));
    for (f, bytes) in [("a.md", "글 하나\n\n글 둘\n".as_bytes().to_vec()), ("b.odt", odt)] {
        let path = dir.path().join(f);
        std::fs::write(&path, &bytes).unwrap();
        let open = || m.wait_settled(&m.open_path(&path).doc_id, Duration::from_secs(20)).unwrap().doc_id;
        let whole = |id: &str, end: u32| m.text(id, body(0, 0), body(1, end)).unwrap();
        let id = open();
        assert_eq!(whole(&id, 3), "글 하나\n글 둘", "{f}");
        for (at, want) in [(body(0, 2), "글 \n하나\n글 둘"), (body(1, 1), "글 \n하나\n글\n 둘")] {
            m.edit(&id, vec![brk(&at)]).unwrap_or_else(|e| panic!("{f} {at:?} {e:?}"));
            assert_eq!(whole(&id, 3 + at.para), want, "{f} {at:?}");
        }
        m.save_now(&id).unwrap();
        m.close(&id).unwrap();
        let id = open();
        assert_eq!(whole(&id, 4), "글 \n하나\n글\n 둘", "{f} 다시 연 글");
        m.close(&id).unwrap();

        std::fs::write(&path, &bytes).unwrap();
        let id = open();
        m.edit(&id, vec![brk(&body(0, 2))]).unwrap();
        m.save_now(&id).unwrap();
        assert_ne!(std::fs::read(&path).unwrap(), bytes, "{f} 저장본");
        m.undo(&id).unwrap();
        m.save_now(&id).unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), bytes, "{f} 되돌린 바이트");
        m.close(&id).unwrap();
    }
}
