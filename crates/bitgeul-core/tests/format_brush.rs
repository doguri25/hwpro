//! 서식을 그대로 옮기기(`doc_copy_format`, `EditCmd::PasteFormat`).
//! `cargo test -p bitgeul-core --all-features --test format_brush`
//!
//! 저장은 제품과 같은 길이다(내보내기 → 병합 → 단위 검사 → 검증). 모양은 번호가 아니라 뜻(글꼴 이름, 글머리표 글자, 탭 자리, 배경
//! 색까지)으로 견준다. 표본 전수는 `tests/brush_gate.rs`.
#![cfg(feature = "testkit")]

use bitgeul_core::engine::{Brush, DocEngine, EngineError};
use bitgeul_core::preserve::{
    format_walk, merge, note_format_walk, note_walk, text_walk, verify, verify_units, CaptureOptions, PreserveOptions,
};
use bitgeul_core::protocol::{Align, CellStep, CharProps, EditCmd, EditResult, ErrorCode, HeadSet, LeftOut, ParaProps, TextPos};
use bitgeul_core::testkit::{
    box_fixture, cell_note_fixture, format_fixture_with, inner_hwp_fixture, locked_format_fixture, margin_table_fixture, zone_fixture,
};
use rhwp::model::control::Control;
use rhwp::model::document::DocInfo;
use rhwp::model::paragraph::Paragraph;
use rhwp::model::style::{
    Alignment, BorderFill, BorderLine, BorderLineType, Bullet, CenterLine, DiagonalLine, Fill, FillType, Font, HeadType, Numbering, SolidFill,
    TabDef, TabItem,
};
use rhwp::DocumentCore;

const LANGS: usize = 7;

// ---- 시험 문서 ----

fn body(para: u32, offset: u32) -> TextPos {
    TextPos { section: 0, para, offset, cell: vec![] }
}

/// 문단 6의 표 칸 `cell`의 문단 `para`.
fn cell(cell: u32, para: u32, offset: u32) -> TextPos {
    TextPos { section: 0, para: 6, offset, cell: vec![CellStep { control: 0, cell, para }] }
}

/// 언어마다 다른 글꼴·장평·자간·크기·자리, 굵게, 색, 글자 배경의 글자 모양 하나와 둘째 글머리표·가운데·들여쓰기·탭·문단 배경의
/// 문단 모양 하나, 둘째 번호 모양의 문단 모양 하나를 덧붙인다. 돌려주는 것은 (글자 모양, 글머리표 문단 모양, 번호 문단 모양).
fn add_looks(info: &mut DocInfo, names: &str) -> (u32, u16, u16) {
    for (l, faces) in info.font_faces.iter_mut().enumerate() {
        faces.push(Font { name: format!("{names} {l}"), alt_type: 1, ..Font::default() });
    }
    let fill = |color| BorderFill {
        borders: [BorderLine { line_type: BorderLineType::None, ..BorderLine::default() }; 4],
        fill: Fill {
            fill_type: FillType::Solid,
            solid: Some(SolidFill { background_color: color, ..SolidFill::default() }),
            ..Fill::default()
        },
        ..BorderFill::default()
    };
    info.border_fills.push(fill(0x00CC_FFFF));
    info.border_fills.push(fill(0x00FF_CCCC));
    let fills = info.border_fills.len() as u16;
    info.tab_defs.push(TabDef { tabs: vec![TabItem { position: 12_000, tab_type: 1, fill_type: 3 }], ..TabDef::default() });
    info.bullets.push(Bullet { bullet_char: '■', check_bullet_char: '☑', ..Bullet::default() });
    let mut n = Numbering { start_number: 1, level_start_numbers: [1; 10], ..Numbering::default() };
    n.level_formats[0] = "^1)".into();
    n.level_formats[1] = "(^2)".into();
    info.numberings.push(n);

    let mut c = info.char_shapes[0].clone();
    c.raw_data = None;
    for l in 0..LANGS {
        c.font_ids[l] = info.font_faces[l].len() as u16 - 1;
        c.ratios[l] = 80 + 5 * l as u8;
        c.spacings[l] = l as i8 - 6;
        c.relative_sizes[l] = 100 + l as u8;
        c.char_offsets[l] = l as i8;
    }
    c.base_size = 1300;
    c.bold = true;
    c.attr |= 2;
    c.text_color = 0x0000_80C0;
    c.border_fill_id = fills - 1;
    info.char_shapes.push(c);

    let mut p = info.para_shapes[0].clone();
    p.raw_data = None;
    p.alignment = Alignment::Center;
    p.margin_left = 3000;
    p.indent = -1500;
    p.line_spacing = 200;
    p.spacing_after = 700;
    p.tab_def_id = info.tab_defs.len() as u16 - 1;
    p.border_fill_id = fills;
    p.head_type = HeadType::Bullet;
    p.numbering_id = info.bullets.len() as u16;
    info.para_shapes.push(p.clone());
    p.head_type = HeadType::Number;
    p.numbering_id = info.numberings.len() as u16;
    p.para_level = 1;
    info.para_shapes.push(p);
    info.raw_stream = None;
    info.raw_stream_dirty = true;
    let paras = info.para_shapes.len() as u16;
    (info.char_shapes.len() as u32 - 1, paras - 2, paras - 1)
}

/// `o`에 모양을 더하고(`add_looks`) 문단마다 (글자 모양을 쓰는가, 글머리표 1·번호 2)를 준 문서.
fn dressed(o: &[u8], hwpx: bool, names: &str, which: &[(usize, bool, u8)]) -> Vec<u8> {
    let mut core = DocumentCore::from_bytes(o).expect("열기");
    let doc = core.document_mut();
    let (c, bullet, number) = add_looks(&mut doc.doc_info, names);
    for &(p, chars, head) in which {
        let p = &mut doc.sections[0].paragraphs[p];
        if chars {
            p.apply_char_shape_range(0, p.text.chars().count(), c);
        }
        match head {
            1 => p.para_shape_id = bullet,
            2 => p.para_shape_id = number,
            _ => {}
        }
    }
    doc.sections[0].raw_stream = None;
    if hwpx { core.export_hwpx_native() } else { core.export_hwp_native() }.expect("내보내기")
}

/// 문단 1은 꾸민 글자와 둘째 글머리표, 문단 3은 둘째 번호 2수준. 나머지는 그대로.
fn doc(hwpx: bool) -> Vec<u8> {
    dressed(&format_fixture_with(hwpx, true), hwpx, "시험 글꼴", &[(1, true, 1), (3, false, 2)])
}

// ---- 도우미 ----

fn open(o: &[u8]) -> DocEngine {
    DocEngine::open(o).expect("열기")
}

fn paras_at<'a>(core: &'a DocumentCore, at: &TextPos) -> &'a [Paragraph] {
    let mut paras: &[Paragraph] = &core.document().sections[at.section as usize].paragraphs;
    let mut p = at.para;
    for s in &at.cell {
        paras = match &paras[p as usize].controls[s.control as usize] {
            Control::Table(t) => &t.cells[s.cell as usize].paragraphs,
            Control::Header(h) => &h.paragraphs,
            Control::Footer(h) => &h.paragraphs,
            Control::Footnote(n) => &n.paragraphs,
            Control::Shape(s2) => {
                let text = s2.textbox_shape_at(s.cell as usize).and_then(|s| s.drawing()?.text_box.as_ref());
                &text.expect("글상자").paragraphs
            }
            _ => panic!("글이 없는 컨트롤"),
        };
        p = s.para;
    }
    paras
}

fn para<'a>(core: &'a DocumentCore, at: &TextPos) -> &'a Paragraph {
    &paras_at(core, at)[at.cell.last().map_or(at.para, |s| s.para) as usize]
}

fn fill_of(info: &DocInfo, id: u16) -> String {
    let b = usize::from(id).checked_sub(1).and_then(|i| info.border_fills.get(i));
    let lines = |b: &BorderFill| b.borders.iter().any(|l| l.line_type != BorderLineType::None);
    match b {
        Some(b) if lines(b) || b.fill.fill_type != FillType::None => {
            format!("{:?} {:06x?}", b.borders.map(|l| l.line_type), b.fill.solid.map(|s| s.background_color & 0xFF_FFFF))
        }
        _ => "없음".into(),
    }
}

/// 글자 자리 `at.offset`의 글자 모양의 뜻(글이 없으면 이어 칠 글의 모양).
fn chars_of(e: &DocEngine, at: &TextPos) -> String {
    let core = e.core_for_test();
    let info = &core.document().doc_info;
    let p = para(core, at);
    let pos = p.char_offsets.get(at.offset as usize).copied().unwrap_or(0);
    let run = p.char_shapes.iter().rev().find(|r| r.start_pos <= pos).or(p.char_shapes.first());
    let c = &info.char_shapes[run.map_or(0, |r| r.char_shape_id) as usize];
    let fonts: Vec<&str> = (0..LANGS).map(|l| info.font_faces[l][usize::from(c.font_ids[l])].name.as_str()).collect();
    format!(
        "{fonts:?} {:?} {:?} {:?} {:?} {} {} {} {:06x} {}",
        c.ratios, c.spacings, c.relative_sizes, c.char_offsets, c.base_size, c.bold, c.italic, c.text_color, fill_of(info, c.border_fill_id)
    )
}

/// 문단 모양의 뜻.
fn paras_of(e: &DocEngine, at: &TextPos) -> String {
    let core = e.core_for_test();
    let info = &core.document().doc_info;
    let s = &info.para_shapes[usize::from(para(core, at).para_shape_id)];
    let def = usize::from(s.numbering_id).wrapping_sub(1);
    let head = match s.head_type {
        HeadType::None => "없음".to_string(),
        HeadType::Outline => "개요".into(),
        HeadType::Bullet => format!("글머리표 {}", info.bullets[def].bullet_char),
        HeadType::Number => format!("번호 {:?}", &info.numberings[def].level_formats[..2]),
    };
    let tabs: Vec<_> = info.tab_defs.get(usize::from(s.tab_def_id)).into_iter().flat_map(|t| &t.tabs).map(|t| (t.position, t.tab_type, t.fill_type)).collect();
    format!(
        "{:?} {} {} {} {} {:?} {} {} {head} {} {tabs:?} {}",
        s.alignment, s.margin_left, s.margin_right, s.indent, s.line_spacing, s.line_spacing_type, s.spacing_before, s.spacing_after,
        s.para_level, fill_of(info, s.border_fill_id)
    )
}

fn look(e: &DocEngine, at: &TextPos) -> (String, String) {
    (chars_of(e, at), paras_of(e, at))
}

/// 문서의 글과 모양(본문, 칸, 머리말, 각주, 글상자).
fn state(e: &DocEngine) -> [Vec<String>; 5] {
    let core = e.core_for_test();
    [text_walk(core), format_walk(core), note_walk(core), note_format_walk(core), bitgeul_core::preserve::box_walk(core)]
}

/// (글자 모양 수, 문단 모양 수, 글꼴 수).
fn sizes(e: &DocEngine) -> (usize, usize, usize) {
    let info = &e.core_for_test().document().doc_info;
    (info.char_shapes.len(), info.para_shapes.len(), info.font_faces.iter().map(Vec::len).sum())
}

fn save(e: &mut DocEngine) -> Vec<u8> {
    let snap = e.export_for_save().expect("내보내기");
    let (out, _) = merge(&snap.base, &snap.r1, &snap.journal, &PreserveOptions::default()).expect("병합");
    verify_units(&snap.base, &out, &snap.r1, &snap.journal).expect("단위 검사");
    verify(&out, &snap.r1, &snap.text, &snap.pictures, &snap.shapes).expect("검증");
    out
}

fn copy(e: &DocEngine, start: &TextPos, end: &TextPos) -> Brush {
    e.copy_format(start, end).expect("뜨기")
}

fn paste(start: &TextPos, end: &TextPos, brush: &Brush) -> EditCmd {
    EditCmd::PasteFormat { start: start.clone(), end: end.clone(), brush: Some(brush.clone()) }
}

fn apply(e: &mut DocEngine, cmds: &[EditCmd], what: &str) -> EditResult {
    e.apply(cmds, 0).unwrap_or_else(|x| panic!("{what}: {x:?}"))
}

fn code<T: std::fmt::Debug>(r: Result<T, EngineError>) -> ErrorCode {
    r.expect_err("막음").code
}

fn undo(e: &mut DocEngine) {
    e.undo(0).expect("되돌리기").expect("되돌릴 것");
}

fn redo(e: &mut DocEngine) {
    e.redo(0).expect("다시 하기").expect("다시 할 것");
}

/// 저장본을 막 연 것이 화면과 같고, 되돌리면 받은 바이트, 다시 하면 고친 저장본이다.
fn saved_and_undone(e: &mut DocEngine, o: &[u8], what: &str) {
    let now = state(e);
    let out = save(e);
    assert_eq!(state(&open(&out)), now, "{what}: 저장본");
    undo(e);
    assert!(save(e) == o, "{what}: 되돌린 저장본이 받은 파일과 같다");
    redo(e);
    assert_eq!(state(e), now, "{what}: 다시 하기");
    assert!(save(e) == out, "{what}: 다시 한 저장본");
    undo(e);
    assert!(e.undo(0).expect("되돌리기").is_none(), "{what}: 기록은 하나");
}

// ---- 같은 문서 ----

/// 언어마다의 글꼴·장평·자간, 글머리표의 모양, 탭, 배경까지 본보기와 같아진다. 새 모양을 만들지 않고, 스타일은 그대로다.
#[test]
fn every_part_of_the_look_is_moved() {
    for hwpx in [false, true] {
        let o = doc(hwpx);
        let mut e = open(&o);
        let want = look(&e, &body(1, 0));
        assert!(want.0.contains("시험 글꼴 1") && want.1.contains("글머리표 ■"), "{want:?}");
        let (n, style) = (sizes(&e), para(e.core_for_test(), &body(2, 0)).style_id);
        assert_ne!(look(&e, &body(2, 0)), want);
        let b = copy(&e, &body(1, 2), &body(1, 4));
        let r = apply(&mut e, &[paste(&body(2, 0), &body(2, 7), &b)], "본문");
        assert_eq!((r.skipped, r.left_out, r.caret.pos), (0, vec![], body(2, 7)));
        assert_eq!(look(&e, &body(2, 0)), want, "hwpx={hwpx}");
        assert_eq!(look(&e, &body(2, 6)), want, "hwpx={hwpx}");
        assert_eq!(sizes(&e), n, "새 모양이 없다");
        assert_eq!(para(e.core_for_test(), &body(2, 0)).style_id, style, "스타일은 그대로");
        saved_and_undone(&mut e, &o, "본문");
    }
}

/// 번호의 모양과 수준도 옮긴다. 커서만 있으면 문단 모양만 들어간다.
#[test]
fn numbers_and_levels_are_moved() {
    for hwpx in [false, true] {
        let o = doc(hwpx);
        let mut e = open(&o);
        let (want, chars) = (paras_of(&e, &body(3, 0)), chars_of(&e, &body(2, 0)));
        assert!(want.contains("번호 [\"^1)\", \"(^2)\"] 1"), "{want}");
        let b = copy(&e, &body(3, 1), &body(3, 1));
        apply(&mut e, &[paste(&body(2, 3), &body(2, 3), &b)], "커서");
        assert_eq!(look(&e, &body(2, 0)), (chars, want), "hwpx={hwpx}");
        saved_and_undone(&mut e, &o, "번호");
    }
}

/// 범위 일부만 고르면 글자 모양은 고른 글에만, 문단 모양은 걸친 문단 모두에 들어간다.
#[test]
fn letters_change_only_inside_the_range() {
    for hwpx in [false, true] {
        let o = doc(hwpx);
        let mut e = open(&o);
        let (want, before, last) = (look(&e, &body(1, 0)), chars_of(&e, &body(2, 0)), chars_of(&e, &body(4, 3)));
        let b = copy(&e, &body(1, 0), &body(1, 1));
        apply(&mut e, &[paste(&body(2, 3), &body(4, 2), &b)], "여러 문단");
        assert_eq!([chars_of(&e, &body(2, 2)), chars_of(&e, &body(2, 3)), chars_of(&e, &body(3, 0))], [before, want.0.clone(), want.0.clone()]);
        assert_eq!([chars_of(&e, &body(4, 1)), chars_of(&e, &body(4, 3))], [want.0.clone(), last]);
        for p in 2..=4 {
            assert_eq!(paras_of(&e, &body(p, 0)), want.1, "문단 {p}");
        }
        saved_and_undone(&mut e, &o, "여러 문단");
    }
}

/// 본보기로 되돌아가는 방향도 된다: 꾸미지 않은 문단의 서식을 꾸민 문단에.
#[test]
fn a_plain_look_clears_a_dressed_paragraph() {
    for hwpx in [false, true] {
        let o = doc(hwpx);
        let mut e = open(&o);
        let want = look(&e, &body(5, 0));
        let b = copy(&e, &body(5, 0), &body(5, 0));
        apply(&mut e, &[paste(&body(1, 0), &body(1, 7), &b)], "본문");
        assert_eq!(look(&e, &body(1, 3)), want, "hwpx={hwpx}");
        saved_and_undone(&mut e, &o, "본문");
    }
}

/// 이미 그 모양이면 문서도 기록도 그대로다.
#[test]
fn the_same_look_changes_nothing() {
    for hwpx in [false, true] {
        let o = doc(hwpx);
        let mut e = open(&o);
        let b = copy(&e, &body(1, 0), &body(1, 0));
        apply(&mut e, &[paste(&body(1, 0), &body(1, 7), &b)], "같은 모양");
        assert_eq!((e.revision(), e.undo(0).expect("되돌리기").is_none()), (0, true));
        assert!(save(&mut e) == o);
    }
}

/// 여러 칸은 칸마다 하나씩 한 묶음이고 되돌리기 한 번이다. 안쪽 표의 칸에도 들어간다.
#[test]
fn cells_take_the_look_together() {
    for hwpx in [false, true] {
        let o = doc(hwpx);
        let mut e = open(&o);
        let want = look(&e, &body(1, 0));
        let deep = |offset| TextPos {
            offset,
            cell: vec![CellStep { control: 0, cell: 1, para: 1 }, CellStep { control: 0, cell: 0, para: 0 }],
            ..body(6, 0)
        };
        let b = copy(&e, &body(1, 0), &body(1, 0));
        let cmds = [paste(&cell(0, 0, 0), &cell(0, 2, 4), &b), paste(&cell(2, 0, 0), &cell(2, 0, 2), &b), paste(&deep(0), &deep(4), &b)];
        let r = apply(&mut e, &cmds, "칸");
        assert_eq!(r.skipped, 0);
        for at in [cell(0, 0, 0), cell(0, 1, 2), cell(0, 2, 3), cell(2, 0, 0), deep(1)] {
            assert_eq!(look(&e, &at), want, "hwpx={hwpx} {at:?}");
        }
        assert_ne!(look(&e, &cell(3, 0, 0)), want, "고르지 않은 칸");
        saved_and_undone(&mut e, &o, "칸");
        // 칸에서 떠서 본문에.
        let b = copy(&e, &cell(3, 0, 0), &cell(3, 0, 1));
        let plain = look(&e, &cell(3, 0, 0));
        apply(&mut e, &[paste(&body(1, 0), &body(1, 7), &b)], "칸 → 본문");
        assert_eq!(look(&e, &body(1, 0)), plain, "hwpx={hwpx}");
    }
}

/// 머리말(표 칸도), 각주(표 칸의 것도), 글상자에도 들어가고 거기서 뜰 수도 있다.
#[test]
fn the_look_goes_into_margins_notes_and_boxes() {
    let find = |core: &DocumentCore, is: fn(&Control) -> bool, step: u32| -> Option<TextPos> {
        core.document().sections[0].paragraphs.iter().enumerate().find_map(|(p, x)| {
            let c = x.controls.iter().position(is)?;
            Some(TextPos { section: 0, para: p as u32, offset: 0, cell: vec![CellStep { control: c as u32, cell: step, para: 0 }] })
        })
    };
    for hwpx in [false, true] {
        let docs = [
            ("머리말", zone_fixture(hwpx), (|c| matches!(c, Control::Header(_))) as fn(&Control) -> bool),
            ("각주", zone_fixture(hwpx), |c| matches!(c, Control::Footnote(_))),
            ("머리말 표", margin_table_fixture(hwpx), |c| matches!(c, Control::Header(_))),
            ("칸의 각주", cell_note_fixture(hwpx, false), |c| matches!(c, Control::Table(_))),
            ("글상자", box_fixture(hwpx, false), |c| matches!(c, Control::Shape(_))),
        ];
        for (what, o, is) in docs {
            let what = format!("{what} hwpx={hwpx}");
            let o = dressed(&o, hwpx, "시험 글꼴", &[(0, true, 1)]);
            let mut e = open(&o);
            let mut at = find(e.core_for_test(), is, 0).expect(&what);
            // 표를 품은 머리말과 각주를 품은 칸은 한 걸음 더 들어간다.
            let inside = paras_at(e.core_for_test(), &at).iter().enumerate().find_map(|(p, x)| {
                let c = x.controls.iter().position(|c| matches!(c, Control::Table(_) | Control::Footnote(_)))?;
                Some((p as u32, c as u32))
            });
            if let Some((p, c)) = inside {
                at.cell[0].para = p;
                at.cell.push(CellStep { control: c, cell: 0, para: 0 });
            }
            // 각주의 글은 번호와 빈칸 뒤에서 시작한다.
            let leaf = para(e.core_for_test(), &at);
            if let Some(n) = leaf.controls.iter().position(|c| matches!(c, Control::AutoNumber(_))) {
                at.offset = leaf.control_text_positions()[n] as u32 + 2;
            }
            let len = leaf.text.chars().count() as u32;
            let end = TextPos { offset: len, ..at.clone() };
            let (want, own) = (look(&e, &body(0, 0)), look(&e, &at));
            assert!(want.0.contains("시험 글꼴 1"), "{what}: {want:?}");
            let b = copy(&e, &body(0, 0), &body(0, 0));
            apply(&mut e, &[paste(&at, &end, &b)], &what);
            assert_eq!(look(&e, &at), want, "{what}");
            saved_and_undone(&mut e, &o, &what);
            assert_eq!(look(&e, &at), own, "{what}: 되돌리기");
            // 거기서 떠서 본문에.
            let b = copy(&e, &at, &end);
            let last = para(e.core_for_test(), &body(0, 0)).text.chars().count() as u32;
            apply(&mut e, &[paste(&body(0, 0), &body(0, last), &b)], &what);
            assert_eq!(look(&e, &body(0, 0)), own, "{what}: 거기서 뜨기");
        }
    }
}

// ---- 빈 문단 ----

/// 글이 없는 칸과 문단에도 글자 모양이 들어가, 거기 친 글이 본보기의 모양이다. 저장본을 다시 열어 쳐도 그렇다.
#[test]
fn text_typed_into_an_empty_paragraph_has_the_look() {
    for hwpx in [false, true] {
        let o = doc(hwpx);
        // 빈 칸(칸 2의 글을 지운 문서)과 빈 본문 문단(5).
        let o = {
            let mut e = open(&o);
            let cut = |from: TextPos, offset| EditCmd::DeleteRange { to: TextPos { offset, ..from.clone() }, from };
            apply(&mut e, &[cut(cell(2, 0, 0), 2), cut(body(5, 0), 6)], "비우기");
            save(&mut e)
        };
        let mut e = open(&o);
        let want = look(&e, &body(1, 0));
        let b = copy(&e, &body(1, 0), &body(1, 0));
        for at in [cell(2, 0, 0), body(5, 0)] {
            let what = format!("hwpx={hwpx} {at:?}");
            assert_eq!(para(e.core_for_test(), &at).text, "", "{what}");
            apply(&mut e, &[paste(&at, &at, &b)], &what);
            assert_eq!(look(&e, &at), want, "{what}");
            saved_and_undone(&mut e, &o, &what);
            redo(&mut e);
            let saved = save(&mut e);
            for mut e in [open(&saved), std::mem::replace(&mut e, open(&o))] {
                apply(&mut e, &[EditCmd::InsertText { at: at.clone(), text: "가A".into() }], &what);
                assert_eq!([look(&e, &at), look(&e, &TextPos { offset: 1, ..at.clone() })], [want.clone(), want.clone()], "{what}: 친 글");
                let again = open(&save(&mut e));
                assert_eq!(look(&again, &at), want, "{what}: 친 글의 저장본");
            }
        }
        // 글자 명령(굵게 따위)은 여전히 빈 문단을 건드리지 않는다.
        let bold = CharProps { bold: Some(true), ..CharProps::default() };
        apply(&mut e, &[EditCmd::FormatChars { start: body(5, 0), end: body(5, 0), props: bold }], "굵게");
        assert_eq!(e.revision(), 0);
    }
}

// ---- 잠긴 문단 ----

/// 잠긴 문단은 건너뛰고 몇 개인지 답한다. 모두 잠겼을 때만 거절한다.
#[test]
fn locked_paragraphs_are_skipped_and_counted() {
    for hwpx in [false, true] {
        let o = locked_format_fixture(hwpx);
        let mut e = open(&o);
        // 짝수 문단이 열려 있다. 본보기를 남다르게 하려고 문단 4를 먼저 바꾼다.
        let len = |e: &DocEngine, p| para(e.core_for_test(), &body(p, 0)).text.chars().count() as u32;
        let n = len(&e, 4);
        let props = CharProps { bold: Some(true), size: Some(1700), ..CharProps::default() };
        apply(&mut e, &[EditCmd::FormatChars { start: body(4, 0), end: body(4, n), props }], "본보기");
        let b = copy(&e, &body(4, 0), &body(4, 0));
        let (want, shut) = (look(&e, &body(4, 0)), look(&e, &body(1, 0)));
        // 하나는 통째로 잠기고 둘은 열린 묶음.
        let whole = |e: &DocEngine, p| paste(&body(p, 0), &body(p, len(e, p)), &b);
        let cmds = [whole(&e, 0), whole(&e, 1), whole(&e, 2)];
        let r = apply(&mut e, &cmds, "섞인 묶음");
        assert_eq!(r.skipped, 1, "hwpx={hwpx}");
        assert_eq!([look(&e, &body(0, 0)), look(&e, &body(1, 0)), look(&e, &body(2, 0))], [want.clone(), shut.clone(), want.clone()]);
        let out = save(&mut e);
        assert_eq!(state(&open(&out)), state(&e));
        undo(&mut e);
        // 한 명령 안에 섞여도 같다.
        let end = body(3, len(&e, 3));
        let r = apply(&mut e, &[paste(&body(0, 0), &end, &b)], "섞인 범위");
        assert_eq!(r.skipped, 2, "hwpx={hwpx}");
        undo(&mut e);
        let (before, rev) = (state(&e), e.revision());
        let cmds = [whole(&e, 1), whole(&e, 3)];
        assert_eq!(code(e.apply(&cmds, 0)), ErrorCode::PartLocked, "모두 잠김");
        assert_eq!((state(&e), e.revision()), (before, rev));
        assert!(!e.undo(0).expect("되돌리기").is_none(), "본보기를 바꾼 기록이 남는다");
        assert!(save(&mut e) == o, "hwpx={hwpx}");
    }
}

/// 통째로 잠긴 칸이 섞여도 열린 칸에는 들어간다.
#[test]
fn a_locked_cell_does_not_stop_the_others() {
    let o = inner_hwp_fixture();
    let mut e = open(&o);
    e.set_capture_options_for_test(CaptureOptions { inner: true, ..CaptureOptions::OFF });
    let at = |cell, offset| TextPos { section: 0, para: 1, offset, cell: vec![CellStep { control: 0, cell, para: 0 }] };
    assert!(e.pos_locked_for_test(&at(3, 0)).unwrap() && !e.pos_locked_for_test(&at(1, 0)).unwrap());
    let end = |e: &DocEngine, c| at(c, para(e.core_for_test(), &at(c, 0)).text.chars().count() as u32);
    let (from, to) = (at(2, 0), end(&e, 2));
    apply(&mut e, &[EditCmd::FormatChars { start: from, end: to, props: CharProps { size: Some(1700), ..CharProps::default() } }], "본보기");
    let b = copy(&e, &at(2, 0), &at(2, 0));
    let (want, shut) = (look(&e, &at(2, 0)), look(&e, &at(3, 0)));
    let cmds: Vec<EditCmd> = [3, 1, 0].map(|c| paste(&at(c, 0), &end(&e, c), &b)).into();
    let r = apply(&mut e, &cmds, "섞인 칸");
    assert_eq!(r.skipped, 1);
    assert_eq!([look(&e, &at(3, 0)), look(&e, &at(1, 0)), look(&e, &at(0, 0))], [shut, want.clone(), want]);
    assert_eq!(state(&open(&save(&mut e))), state(&e));
    undo(&mut e);
    assert_eq!(code(e.apply(&cmds[..1], 0)), ErrorCode::PartLocked);
    undo(&mut e);
    assert!(save(&mut e) == o);
}

// ---- 번호를 다시 찾기 ----

/// 표 명령을 되돌리면 모양 표가 옛 크기로 준다. 기억한 번호가 그 사이 다른 모양이 되었어도 기억한 모양을 입힌다.
#[test]
fn a_reused_number_is_not_mistaken_for_the_remembered_look() {
    for hwpx in [false, true] {
        let o = doc(hwpx);
        let mut e = open(&o);
        let size = |v| CharProps { size: Some(v), ..CharProps::default() };
        let chars = |p, props| EditCmd::FormatChars { start: body(p, 0), end: body(p, 2), props };
        // 표 명령 하나 뒤에 새 모양을 만들어 뜬 다음, 표 명령까지 되돌린다.
        e.grow_docinfo_on_table_cmds_for_test(1);
        apply(&mut e, &[EditCmd::TableInsertRow { table: table_ref(), row: 1, below: true }], "줄 넣기");
        apply(&mut e, &[chars(2, size(2500))], "새 모양");
        let want = chars_of(&e, &body(2, 0));
        let b = copy(&e, &body(2, 0), &body(2, 0));
        undo(&mut e);
        undo(&mut e);
        apply(&mut e, &[chars(4, size(700))], "다른 모양");
        apply(&mut e, &[paste(&body(5, 0), &body(5, 6), &b)], "입히기");
        assert_eq!(chars_of(&e, &body(5, 0)), want, "hwpx={hwpx}");
        assert_eq!(state(&open(&save(&mut e))), state(&e));
    }
}

fn table_ref() -> bitgeul_core::protocol::TableRef {
    bitgeul_core::protocol::TableRef { section: 0, para: 6, cell: vec![], control: 0 }
}

// ---- 다른 문서로 ----

/// 같은 글꼴과 정의가 있는 문서에는 언어마다 그대로 들어간다. 되돌리고 다시 해도 같다.
#[test]
fn another_document_with_the_same_parts_gets_the_same_look() {
    for (from, to) in [(false, false), (true, true), (false, true), (true, false)] {
        let source = open(&doc(from));
        let want = look(&source, &body(1, 0));
        // 차례가 달라 번호는 다르다.
        let o = dressed(&dressed(&format_fixture_with(to, true), to, "다른 글꼴", &[]), to, "시험 글꼴", &[]);
        let mut e = open(&o);
        let b = copy(&source, &body(1, 0), &body(1, 0)).away();
        let r = apply(&mut e, &[paste(&body(2, 0), &body(2, 7), &b), paste(&cell(2, 0, 0), &cell(2, 0, 2), &b)], "다른 문서");
        assert_eq!(r.left_out, vec![], "{from} → {to}");
        assert_eq!([look(&e, &body(2, 0)), look(&e, &cell(2, 0, 0))], [want.clone(), want], "{from} → {to}");
        saved_and_undone(&mut e, &o, "다른 문서");
    }
}

/// 없는 글꼴·글머리표·탭·배경은 대상의 것을 두고 무엇을 뺐는지 답한다. 크기, 굵게, 장평, 여백 같은 값은 들어간다.
#[test]
fn parts_the_other_document_lacks_are_left_out_and_named() {
    for (from, to) in [(false, false), (true, true), (false, true), (true, false)] {
        let source = open(&doc(from));
        let b = copy(&source, &body(1, 0), &body(1, 0)).away();
        let o = format_fixture_with(to, false);
        let mut e = open(&o);
        let (own, fonts) = (look(&e, &body(2, 0)), sizes(&e).2);
        let r = apply(&mut e, &[paste(&body(2, 0), &body(2, 7), &b)], "없는 것");
        let mut want: Vec<LeftOut> = (0..LANGS).map(|l| LeftOut::Font(format!("시험 글꼴 {l}"))).collect();
        want.extend([LeftOut::Head, LeftOut::Tabs, LeftOut::Border]);
        assert_eq!(r.left_out, want, "{from} → {to}");
        assert_eq!(sizes(&e).2, fonts, "글꼴을 더하지 않는다");
        let now = look(&e, &body(2, 0));
        let names = |s: &str| s.split(']').next().unwrap_or_default().to_string();
        assert_eq!(names(&now.0), names(&own.0), "글꼴은 대상의 것");
        assert!(now.0.contains("[80, 85, 90, 95, 100, 105, 110] [-6, -5, -4, -3, -2, -1, 0]") && now.0.contains(" 1300 true "), "{now:?}");
        assert!(now.1.starts_with("Center 3000 0 -1500 200 ") && now.1.contains(" 없음 "), "{now:?}");
        saved_and_undone(&mut e, &o, "없는 것");
        // 일부만 있으면 있는 것은 맞춘다.
        let mut core = DocumentCore::from_bytes(&o).expect("열기");
        let info = &mut core.document_mut().doc_info;
        info.font_faces[1].push(Font { name: "시험 글꼴 1".into(), alt_type: 1, ..Font::default() });
        info.raw_stream = None;
        info.raw_stream_dirty = true;
        let o = if to { core.export_hwpx_native() } else { core.export_hwp_native() }.expect("내보내기");
        let mut e = open(&o);
        let r = apply(&mut e, &[paste(&body(2, 0), &body(2, 7), &b)], "일부");
        assert!(!r.left_out.contains(&LeftOut::Font("시험 글꼴 1".into())) && r.left_out.contains(&LeftOut::Font("시험 글꼴 0".into())));
        assert!(chars_of(&e, &body(2, 0)).contains("\"시험 글꼴 1\""), "{from} → {to}");
        saved_and_undone(&mut e, &o, "일부");
    }
}

/// 개요 번호는 구역마다 꼴이 달라 다른 문서로 옮기지 않는다. 같은 문서에서는 옮긴다.
#[test]
fn outline_heads_stay_in_their_document() {
    let o = {
        let mut core = DocumentCore::from_bytes(&format_fixture_with(false, true)).expect("열기");
        let doc = core.document_mut();
        let mut s = doc.doc_info.para_shapes[0].clone();
        (s.raw_data, s.head_type, s.para_level) = (None, HeadType::Outline, 2);
        doc.doc_info.para_shapes.push(s);
        doc.doc_info.raw_stream = None;
        doc.doc_info.raw_stream_dirty = true;
        doc.sections[0].paragraphs[1].para_shape_id = doc.doc_info.para_shapes.len() as u16 - 1;
        doc.sections[0].raw_stream = None;
        core.export_hwp_native().expect("내보내기")
    };
    let mut e = open(&o);
    let b = copy(&e, &body(1, 0), &body(1, 0));
    let r = apply(&mut e, &[paste(&body(2, 0), &body(2, 0), &b)], "같은 문서");
    assert!(r.left_out.is_empty() && paras_of(&e, &body(2, 0)).contains("개요 2"));
    undo(&mut e);
    let r = apply(&mut e, &[paste(&body(2, 0), &body(2, 0), &b.away())], "다른 문서");
    assert!(r.left_out == [LeftOut::Head] && paras_of(&e, &body(2, 0)).contains("없음 0"), "{:?}", r.left_out);
}

// ---- 거절 ----

/// 기억한 것이 없으면, 자리가 틀리면, 실행하다 실패하면 문서를 바꾸지 않는다.
#[test]
fn refusals_leave_the_document_alone() {
    let o = doc(false);
    let mut e = open(&o);
    let b = copy(&e, &body(1, 0), &body(1, 0));
    let none = EditCmd::PasteFormat { start: body(2, 0), end: body(2, 1), brush: None };
    assert_eq!(code(e.apply(&[none], 0)), ErrorCode::BadArgs);
    assert_eq!(code(e.apply(&[paste(&body(2, 3), &body(2, 0), &b)], 0)), ErrorCode::BadPosition);
    assert_eq!(code(e.apply(&[paste(&body(2, 0), &body(2, 99), &b)], 0)), ErrorCode::BadPosition);
    assert_eq!(code(e.copy_format(&body(2, 3), &body(2, 0))), ErrorCode::BadPosition);
    assert_eq!(code(e.copy_format(&body(99, 0), &body(99, 0))), ErrorCode::BadPosition);
    assert_eq!(code(e.copy_format(&body(2, 0), &body(2, 99))), ErrorCode::BadPosition);
    let before = state(&e);
    for n in [0, 1] {
        e.fail_after_for_test(n);
        let cmds = [paste(&body(2, 0), &body(4, 2), &b), paste(&cell(0, 0, 0), &cell(0, 0, 2), &b)];
        assert_eq!(code(e.apply(&cmds, 0)), ErrorCode::EditFailed);
        assert_eq!(state(&e), before, "{n}번 뒤 실패");
    }
    assert!(save(&mut e) == o);
}

/// 다른 명령과 한 묶음이어도 된다.
#[test]
fn it_can_share_a_request() {
    let o = doc(false);
    let mut e = open(&o);
    let b = copy(&e, &body(1, 0), &body(1, 0));
    let want = look(&e, &body(1, 0));
    let cmds = [
        EditCmd::InsertText { at: body(2, 0), text: "새 ".into() },
        paste(&body(2, 0), &body(2, 2), &b),
        EditCmd::FormatParas { start: body(5, 0), end: body(5, 0), props: ParaProps { align: Some(Align::Right), head: Some(HeadSet::Off), ..ParaProps::default() } },
    ];
    apply(&mut e, &cmds, "묶음");
    assert_eq!(look(&e, &body(2, 0)), want);
    saved_and_undone(&mut e, &o, "묶음");
}

// ---- 명령(`doc_copy_format` → `doc_edit`) ----

/// 화면이 부르는 길: 한 문서에서 뜬 것을 그 문서에도, 다른 문서에도, 뜬 문서를 닫은 뒤에도 입힌다. 화면은 모양을 보내지 못한다.
#[test]
fn the_screen_copies_and_pastes_across_documents() {
    use bitgeul_core::commands::{dispatch, Core};
    use serde_json::json;
    let dir = std::env::temp_dir().join(format!("bitgeul-format-brush-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("a.hwp"), doc(false)).unwrap();
    std::fs::write(dir.join("b.hwp"), format_fixture_with(false, false)).unwrap();
    std::fs::write(dir.join("c.md"), "글 하나\n\n글 둘\n").unwrap();
    let core = Core::with_fixture_root(dir.clone());
    let open = |f: &str| {
        let sum = dispatch(&core, "doc_open_path", json!({ "path": f })).unwrap();
        let id = sum["docId"].as_str().unwrap().to_string();
        core.docs.wait_settled(&id, std::time::Duration::from_secs(20)).unwrap();
        id
    };
    let (a, b, md) = (open("a.hwp"), open("b.hwp"), open("c.md"));
    let pos = |p: u32, o: u32| json!({ "section": 0, "para": p, "offset": o, "cell": [] });
    let paste = |id: &str| dispatch(&core, "doc_edit", json!({ "docId": id, "cmds": [{ "kind": "PasteFormat", "start": pos(2, 0), "end": pos(2, 2) }] }));
    let copy = |id: &str, p: u32, o: u32| dispatch(&core, "doc_copy_format", json!({ "docId": id, "start": pos(p, o), "end": pos(p, o) }));
    assert_eq!(paste(&a).unwrap_err().code, ErrorCode::BadArgs, "뜬 것이 없다");
    assert_eq!(copy(&a, 1, 999).unwrap_err().code, ErrorCode::BadPosition);
    assert_eq!(paste(&a).unwrap_err().code, ErrorCode::BadArgs, "뜨지 못했으면 그대로 없다");
    assert!(copy(&a, 1, 0).unwrap().is_null());
    assert_eq!(copy(&a, 99, 0).unwrap_err().code, ErrorCode::BadPosition, "실패해도 앞에 뜬 것은 남는다");
    let r = paste(&a).unwrap();
    assert!(r.get("leftOut").is_none(), "{r}");
    let r = paste(&b).unwrap();
    let kinds: Vec<&str> = r["leftOut"].as_array().expect("뺀 것").iter().map(|x| x["kind"].as_str().unwrap()).collect();
    assert_eq!(kinds, ["font", "font", "font", "font", "font", "font", "font", "head", "tabs", "border"]);
    let v = dispatch(&core, "doc_format", json!({ "docId": b, "start": pos(2, 0), "end": pos(2, 2) })).unwrap();
    assert_eq!((v["chars"]["bold"].as_bool(), v["chars"]["size"].as_u64()), (Some(true), Some(1300)));
    // 마크다운은 글자·문단 모양이 없다.
    assert_eq!(copy(&md, 0, 0).unwrap_err().code, ErrorCode::BadArgs);
    assert_eq!(paste(&md).unwrap_err().code, ErrorCode::MdEditUnsupported);
    // 닫은 문서에서 뜬 것도 입힌다.
    dispatch(&core, "doc_undo", json!({ "docId": b })).unwrap();
    dispatch(&core, "doc_close", json!({ "docId": a })).unwrap();
    assert!(paste(&b).unwrap().get("leftOut").is_some());
    let _ = std::fs::remove_dir_all(&dir);
}

// ---- 보이지 않는 차이, rhwp 값 명령에 자리가 없는 값 ----

/// `o`의 모형을 바로 고쳐 다시 내보낸 문서.
fn reworked(o: &[u8], hwpx: bool, f: impl FnOnce(&mut rhwp::model::document::Document)) -> Vec<u8> {
    let mut core = DocumentCore::from_bytes(o).expect("열기");
    let doc = core.document_mut();
    f(doc);
    doc.doc_info.raw_stream = None;
    doc.doc_info.raw_stream_dirty = true;
    doc.sections[0].raw_stream = None;
    if hwpx { core.export_hwpx_native() } else { core.export_hwp_native() }.expect("내보내기")
}

/// 문단 모양 0을 `f`로 고친 것을 덧붙이고 그 번호를 돌려준다.
fn para_shape(info: &mut DocInfo, f: impl FnOnce(&mut rhwp::model::style::ParaShape)) -> u16 {
    let mut p = info.para_shapes[0].clone();
    p.raw_data = None;
    f(&mut p);
    info.para_shapes.push(p);
    info.para_shapes.len() as u16 - 1
}

/// 배경은 있고 무늬는 없는 정의의 무늬색, 긋지 않은 대각선의 굵기·색은 보이지 않는다. 그것만 다른 정의는 같은 정의다.
#[test]
fn what_a_painted_background_does_not_show_is_not_compared() {
    let fill = |pattern_type, pattern_color| Fill {
        fill_type: FillType::Solid,
        solid: Some(SolidFill { background_color: 0x00E0_E0E0, pattern_color, pattern_type }),
        ..Fill::default()
    };
    let bare = [BorderLine { line_type: BorderLineType::None, ..BorderLine::default() }; 4];
    let gray = BorderFill { borders: bare, fill: fill(-1, 0), ..BorderFill::default() };
    let line = |width, color| DiagonalLine { diagonal_type: 1, width, color };
    let slash = |width, color| BorderFill { attr: 0b010 << 2, diagonal: line(width, color), ..gray.clone() };
    let cross = |width| BorderFill { center_line: CenterLine::Cross, attr: 1 << 13, diagonal: line(width, 0), ..gray.clone() };
    let doc = |own: &BorderFill| {
        reworked(&format_fixture_with(true, false), true, |doc| {
            doc.doc_info.border_fills.push(own.clone());
            let id = doc.doc_info.border_fills.len() as u16;
            doc.sections[0].paragraphs[1].para_shape_id = para_shape(&mut doc.doc_info, |p| (p.border_fill_id, p.alignment) = (id, Alignment::Right));
        })
    };
    let paint = |from: &BorderFill, to: &BorderFill| {
        let b = copy(&open(&doc(from)), &body(1, 0), &body(1, 0)).away();
        // 대상 문서의 문단 1은 정렬이 다르다: 문단 모양은 새로 짓고 테두리 정의만 찾는다.
        let o = reworked(&doc(to), true, |doc| doc.doc_info.para_shapes.last_mut().expect("모양").alignment = Alignment::Center);
        let mut e = open(&o);
        let fills = e.core_for_test().document().doc_info.border_fills.len() as u16;
        let r = apply(&mut e, &[paste(&body(2, 0), &body(2, 0), &b)], "붙이기");
        let id = para(e.core_for_test(), &body(2, 0)).para_shape_id;
        let own = e.core_for_test().document().doc_info.para_shapes[usize::from(id)].border_fill_id;
        saved_and_undone(&mut e, &o, "배경");
        if r.left_out.is_empty() { own == fills } else { assert_eq!(r.left_out, [LeftOut::Border]); false }
    };
    for (what, from, to) in [
        ("무늬색", gray.clone(), BorderFill { fill: fill(-1, 0x0099_9999), ..gray.clone() }),
        ("투명한 무늬색", gray.clone(), BorderFill { fill: fill(-1, 0xFF00_0000), ..gray.clone() }),
        ("꺼진 대각선", gray.clone(), BorderFill { diagonal: line(7, 0x0000_00FF), ..gray.clone() }),
    ] {
        assert!(paint(&from, &to) && paint(&to, &from), "{what}");
    }
    for (what, from, to) in [
        ("무늬가 있는 무늬색", BorderFill { fill: fill(1, 0), ..gray.clone() }, BorderFill { fill: fill(1, 0x0099_9999), ..gray.clone() }),
        ("켠 대각선의 색", slash(1, 0), slash(1, 0x0000_00FF)),
        ("켠 대각선과 꺼진 것", slash(1, 0), gray.clone()),
        ("가운데 선의 굵기", cross(1), cross(7)),
    ] {
        assert!(!paint(&from, &to), "{what}");
    }
}

/// 칠하지 않은 배경은 파일마다 다르게 적힌다(hwp는 색 없는 면, hwpx는 채우기 없음, 무늬색은 아무 값). 그 차이로 "뺐다"고 하지 않는다.
#[test]
fn a_background_that_paints_nothing_is_not_reported() {
    let hollow = |line: BorderLineType, width: u8, pattern_color| BorderFill {
        borders: [BorderLine { line_type: line, width, ..BorderLine::default() }; 4],
        fill: Fill {
            fill_type: FillType::Solid,
            solid: Some(SolidFill { background_color: u32::MAX, pattern_color, pattern_type: -1 }),
            ..Fill::default()
        },
        ..BorderFill::default()
    };
    // 문단 1에 테두리 정의 하나를 입힌 문서. `other`는 쓰지 않는 정의.
    let with = |hwpx, own: BorderFill, other: Option<BorderFill>| {
        reworked(&format_fixture_with(hwpx, false), hwpx, |doc| {
            doc.doc_info.border_fills.extend(other);
            doc.doc_info.border_fills.push(own);
            let id = doc.doc_info.border_fills.len() as u16;
            let shape = para_shape(&mut doc.doc_info, |p| (p.border_fill_id, p.alignment) = (id, Alignment::Right));
            doc.sections[0].paragraphs[1].para_shape_id = shape;
        })
    };
    let paint = |o: &[u8], to: &[u8]| {
        let b = copy(&open(o), &body(1, 0), &body(1, 0)).away();
        let mut e = open(to);
        let r = apply(&mut e, &[paste(&body(2, 0), &body(2, 0), &b)], "붙이기");
        let s = para(e.core_for_test(), &body(2, 0)).para_shape_id;
        let shape = e.core_for_test().document().doc_info.para_shapes[usize::from(s)].clone();
        assert_eq!(shape.alignment, Alignment::Right);
        saved_and_undone(&mut e, to, "배경 없음");
        (r.left_out, shape.border_fill_id)
    };
    let none = BorderLineType::None;
    let bare = |hwpx| format_fixture_with(hwpx, false);
    let source = with(false, hollow(none, 3, 0x00C0_C0C0), None);
    let kept = open(&source).core_for_test().document().doc_info.border_fills.last().cloned().expect("정의");
    assert_eq!(kept.fill.fill_type, FillType::Solid, "hwp는 색 없는 면으로 읽는다");
    for hwpx in [false, true] {
        assert_eq!(paint(&source, &bare(hwpx)).0, vec![], "hwpx={hwpx}");
    }
    // 선이 있으면 선이 같은 정의를 찾는다. 무늬색은 보지 않는다.
    let source = with(false, hollow(BorderLineType::Solid, 3, 0x00C0_C0C0), None);
    for hwpx in [false, true] {
        let to = with(hwpx, hollow(none, 0, 0), Some(hollow(BorderLineType::Solid, 3, 0)));
        let (left, id) = paint(&source, &to);
        let found = open(&to).core_for_test().document().doc_info.border_fills.len() as u16 - 1;
        assert_eq!((left, id), (vec![], found), "hwpx={hwpx}");
        // 굵기가 다르면 다른 정의다.
        let to = with(hwpx, hollow(none, 0, 0), Some(hollow(BorderLineType::Solid, 5, 0)));
        assert_eq!(paint(&source, &to).0, vec![LeftOut::Border], "hwpx={hwpx}");
    }
}

/// '한 줄로 입력'과 공백 최소값도 줄을 바꾼다: 본문, 칸, 겹친 표의 칸 모두 그 자리에서 다시 잰다.
#[test]
fn the_way_lines_break_is_applied_at_once() {
    for hwpx in [false, true] {
        for (what, attr1, attr2) in [("한 줄로 입력", 0, 1), ("공백 최소값", 60 << 9, 0)] {
            // 문단 1의 모양과 대상들의 모양은 이것만 다르다.
            let o = reworked(&format_fixture_with(hwpx, false), hwpx, |doc| {
                let id = para_shape(&mut doc.doc_info, |p| (p.attr1, p.attr2) = (p.attr1 & !(0x7f << 9) | attr1, p.attr2 & !3 | attr2));
                doc.sections[0].paragraphs[1].para_shape_id = id;
            });
            for at in targets() {
                let (_, after) = broken_anew(&o, &at, &LONG.repeat(3), &format!("hwpx={hwpx} {what} {at:?}"));
                assert!(attr2 != 1 || after == [0], "hwpx={hwpx} {at:?}");
            }
        }
    }
}

const LONG: &str = "가나다 라마바 사아자 차카타 파하가 나다라 마바사 아자차 카타파 하가나 ";

/// 본문, 칸, 겹친 칸.
fn targets() -> [TextPos; 3] {
    let nested = TextPos { cell: vec![CellStep { control: 0, cell: 1, para: 1 }, CellStep { control: 0, cell: 0, para: 0 }], ..body(6, 0) };
    [body(2, 0), cell(2, 0, 0), nested]
}

fn starts(e: &DocEngine, at: &TextPos) -> Vec<u32> {
    para(e.core_for_test(), at).line_segs.iter().map(|l| l.text_start).collect()
}

/// `at`에 `text`를 넣고 문단 1의 서식을 붙인다. 줄이 달라지고, 글을 쳐서 다시 잰 줄과 같으며, 저장되고, 되돌아간다. (앞, 뒤)의 줄 머리.
fn broken_anew(o: &[u8], at: &TextPos, text: &str, what: &str) -> (Vec<u32>, Vec<u32>) {
    let mut e = open(o);
    let b = copy(&e, &body(1, 0), &body(1, 0));
    let end = TextPos { offset: text.chars().count() as u32, ..at.clone() };
    apply(&mut e, &[EditCmd::InsertText { at: at.clone(), text: text.into() }], "긴 글");
    let before = starts(&e, at);
    assert!(before.len() > 1, "{what}: {before:?}");
    apply(&mut e, &[paste(at, &end, &b)], what);
    let after = starts(&e, at);
    assert_ne!(after, before, "{what}");
    assert_eq!(state(&open(&save(&mut e))), state(&e), "{what}");
    apply(&mut e, &[EditCmd::InsertText { at: at.clone(), text: "가".into() }], what);
    apply(&mut e, &[EditCmd::DeleteRange { from: at.clone(), to: TextPos { offset: 1, ..at.clone() } }], what);
    assert_eq!(starts(&e, at), after, "{what}: 다시 잰 줄");
    for _ in 0..3 {
        undo(&mut e);
    }
    assert_eq!(starts(&e, at), before, "{what}: 되돌린 줄");
    undo(&mut e);
    assert!(save(&mut e) == o, "{what}: 되돌린 저장본");
    (before, after)
}

/// 탭 자리만 다른 모양은 글에 탭이 있을 때만 줄을 다시 잰다. 없으면 받은 줄이 그대로다.
#[test]
fn tab_stops_break_lines_anew_only_where_there_is_a_tab() {
    for hwpx in [false, true] {
        let o = reworked(&format_fixture_with(hwpx, false), hwpx, |doc| {
            doc.doc_info.tab_defs.push(TabDef { tabs: vec![TabItem { position: 14_000, tab_type: 0, fill_type: 0 }], ..TabDef::default() });
            let tabs = doc.doc_info.tab_defs.len() as u16 - 1;
            let id = para_shape(&mut doc.doc_info, |p| p.tab_def_id = tabs);
            let paras = &mut doc.sections[0].paragraphs;
            paras[1].para_shape_id = id;
            // 한컴이 잰 줄이라고 치는, rhwp의 것과 다른 값.
            paras[2].line_segs[0].line_spacing += 7;
        });
        for at in targets() {
            broken_anew(&o, &at, &format!("가\t{}", LONG.repeat(3)), &format!("hwpx={hwpx} 탭 {at:?}"));
        }
        let mut e = open(&o);
        let b = copy(&e, &body(1, 0), &body(1, 0));
        let lines = para(e.core_for_test(), &body(2, 0)).line_segs.clone();
        apply(&mut e, &[paste(&body(2, 0), &body(2, 0), &b)], "탭 없는 글");
        assert_eq!(look(&e, &body(2, 0)).1, look(&e, &body(1, 0)).1);
        assert_eq!(para(e.core_for_test(), &body(2, 0)).line_segs, lines, "hwpx={hwpx}");
        saved_and_undone(&mut e, &o, "탭 없는 글");
    }
}

/// '글꼴에 어울리는 빈칸'만 다른 글자 모양도 빈칸의 너비가 다르다.
#[test]
fn the_width_of_spaces_breaks_lines_anew() {
    for hwpx in [false, true] {
        let o = reworked(&format_fixture_with(hwpx, false), hwpx, |doc| {
            let info = &mut doc.doc_info;
            // 빈칸이 반각이 아닌 영문 글꼴.
            info.font_faces[1].push(Font { name: "바탕".into(), alt_type: 1, ..Font::default() });
            let latin = info.font_faces[1].len() as u16 - 1;
            for c in &mut info.char_shapes {
                c.raw_data = None;
                c.font_ids[1] = latin;
            }
            let mut c = info.char_shapes[0].clone();
            c.use_font_space = true;
            info.char_shapes.push(c);
            let id = info.char_shapes.len() as u32 - 1;
            let p = &mut doc.sections[0].paragraphs[1];
            p.para_shape_id = 0;
            p.apply_char_shape_range(0, p.text.chars().count(), id);
        });
        for at in targets() {
            broken_anew(&o, &at, &"가 나 ".repeat(40), &format!("hwpx={hwpx} 빈칸 {at:?}"));
        }
    }
}

/// 세로 정렬은 줄 나눔을 바꾸지 않는다. 받은 줄은 두고 기준선만 rhwp가 줄을 잴 때와 같게 적는다.
#[test]
fn upright_alignment_moves_only_the_baseline() {
    let lines = |e: &DocEngine, at: &TextPos| para(e.core_for_test(), at).line_segs.clone();
    for hwpx in [false, true] {
        for point in 1..=3u32 {
            let o = reworked(&format_fixture_with(hwpx, false), hwpx, |doc| {
                let id = para_shape(&mut doc.doc_info, |p| p.attr1 = p.attr1 & !(3 << 20) | point << 20);
                doc.sections[0].paragraphs[1].para_shape_id = id;
            });
            for at in targets() {
                let what = format!("hwpx={hwpx} {point} {at:?}");
                let mut e = open(&o);
                let (to, back) = (copy(&e, &body(1, 0), &body(1, 0)), copy(&e, &body(3, 0), &body(3, 0)));
                apply(&mut e, &[EditCmd::InsertText { at: at.clone(), text: LONG.repeat(3) }], "긴 글");
                let before = lines(&e, &at);
                apply(&mut e, &[paste(&at, &at, &to)], &what);
                let after = lines(&e, &at);
                for (a, b) in after.iter().zip(&before) {
                    let want = [b.baseline_distance, 0, b.text_height / 2, b.text_height][point as usize];
                    assert_eq!(*a, rhwp::model::paragraph::LineSeg { baseline_distance: want, ..b.clone() }, "{what}");
                }
                assert_eq!(state(&open(&save(&mut e))), state(&e), "{what}");
                apply(&mut e, &[EditCmd::InsertText { at: at.clone(), text: "가".into() }], &what);
                apply(&mut e, &[EditCmd::DeleteRange { from: at.clone(), to: TextPos { offset: 1, ..at.clone() } }], &what);
                let points = |all: &[rhwp::model::paragraph::LineSeg]| all.iter().map(|l| l.baseline_distance).collect::<Vec<_>>();
                assert_eq!(points(&lines(&e, &at)), points(&after), "{what}: 다시 잰 줄");
                // 글꼴 기준으로 돌아오면 처음 줄이다.
                apply(&mut e, &[paste(&at, &at, &back)], &what);
                assert_eq!(points(&lines(&e, &at)), points(&before), "{what}: 글꼴 기준");
                for _ in 0..5 {
                    undo(&mut e);
                }
                assert!(save(&mut e) == o, "{what}: 되돌린 저장본");
            }
        }
    }
}

/// 공백 최소값, 줄 격자 맞춤, 글꼴에 어울리는 빈칸은 rhwp의 값 명령에 자리가 없다. 이것도 다른 문서로 간다.
#[test]
fn values_without_a_command_reach_the_other_document() {
    const BITS: u32 = 0xff << 8;
    for (from, to) in [(false, false), (true, true), (false, true), (true, false)] {
        for (condense, grid, space) in [(20, false, true), (0, true, false)] {
            let make = |hwpx, condense: u32, grid: bool, space: bool, size: i32| {
                reworked(&format_fixture_with(hwpx, false), hwpx, |doc| {
                    let bits = condense << 9 | u32::from(grid) << 8;
                    for p in &mut doc.doc_info.para_shapes {
                        (p.raw_data, p.attr1) = (None, p.attr1 & !BITS | bits);
                    }
                    for c in &mut doc.doc_info.char_shapes {
                        (c.raw_data, c.use_font_space) = (None, space);
                    }
                    let id = para_shape(&mut doc.doc_info, |p| p.alignment = Alignment::Right);
                    let mut c = doc.doc_info.char_shapes[0].clone();
                    c.base_size = size;
                    doc.doc_info.char_shapes.push(c);
                    let p = &mut doc.sections[0].paragraphs[1];
                    p.para_shape_id = id;
                    p.apply_char_shape_range(0, p.text.chars().count(), doc.doc_info.char_shapes.len() as u32 - 1);
                })
            };
            let source = open(&make(from, condense, grid, space, 1700));
            let b = copy(&source, &body(1, 0), &body(1, 0)).away();
            // 대상의 모든 모양은 반대 값이다.
            let o = make(to, 20 - condense, !grid, !space, 900);
            let mut e = open(&o);
            let r = apply(&mut e, &[paste(&body(2, 0), &body(2, 7), &b)], "붙이기");
            assert_eq!(r.left_out, vec![]);
            let seen = |e: &DocEngine| {
                let core = e.core_for_test();
                let (info, p) = (&core.document().doc_info, para(core, &body(2, 0)));
                let (s, c) = (&info.para_shapes[usize::from(p.para_shape_id)], &info.char_shapes[p.char_shapes[0].char_shape_id as usize]);
                (s.attr1 & BITS, s.alignment, c.use_font_space, c.base_size)
            };
            let want = (condense << 9 | u32::from(grid) << 8, Alignment::Right, space, 1700);
            assert_eq!(seen(&e), want, "{from} → {to}");
            assert_eq!(seen(&open(&save(&mut e))), want, "{from} → {to}: 저장본");
            saved_and_undone(&mut e, &o, "붙이기");
        }
    }
}
