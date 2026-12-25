//! 글자·문단 모양을 뜻으로 견주는 시험 도우미(`format_brush.rs`, `rich_paste.rs`).
#![allow(dead_code)]

use bitgeul_core::engine::{DocEngine, EngineError};
use bitgeul_core::preserve::{format_walk, merge, note_format_walk, note_walk, text_walk, verify, verify_units, PreserveOptions};
use bitgeul_core::protocol::{CellStep, EditCmd, EditResult, ErrorCode, TextPos};
use bitgeul_core::testkit::format_fixture_with;
use rhwp::model::control::Control;
use rhwp::model::document::DocInfo;
use rhwp::model::paragraph::Paragraph;
use rhwp::model::style::{Alignment, BorderFill, BorderLine, BorderLineType, Bullet, Fill, FillType, Font, HeadType, Numbering, SolidFill, TabDef, TabItem};
use rhwp::DocumentCore;

pub const LANGS: usize = 7;

// ---- 시험 문서 ----

pub fn body(para: u32, offset: u32) -> TextPos {
    TextPos { section: 0, para, offset, cell: vec![] }
}

/// 문단 6의 표 칸 `cell`의 문단 `para`.
pub fn cell(cell: u32, para: u32, offset: u32) -> TextPos {
    TextPos { section: 0, para: 6, offset, cell: vec![CellStep { control: 0, cell, para }] }
}

/// 언어마다 다른 글꼴·장평·자간·크기·자리, 굵게, 색, 글자 배경의 글자 모양 하나와 둘째 글머리표·가운데·들여쓰기·탭·문단 배경의
/// 문단 모양 하나, 둘째 번호 모양의 문단 모양 하나를 덧붙인다. 돌려주는 것은 (글자 모양, 글머리표 문단 모양, 번호 문단 모양).
pub fn add_looks(info: &mut DocInfo, names: &str) -> (u32, u16, u16) {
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
pub fn dressed(o: &[u8], hwpx: bool, names: &str, which: &[(usize, bool, u8)]) -> Vec<u8> {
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
pub fn doc(hwpx: bool) -> Vec<u8> {
    dressed(&format_fixture_with(hwpx, true), hwpx, "시험 글꼴", &[(1, true, 1), (3, false, 2)])
}

// ---- 도우미 ----

pub fn open(o: &[u8]) -> DocEngine {
    DocEngine::open(o).expect("열기")
}

pub fn paras_at<'a>(core: &'a DocumentCore, at: &TextPos) -> &'a [Paragraph] {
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

pub fn para<'a>(core: &'a DocumentCore, at: &TextPos) -> &'a Paragraph {
    &paras_at(core, at)[at.cell.last().map_or(at.para, |s| s.para) as usize]
}

pub fn fill_of(info: &DocInfo, id: u16) -> String {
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
pub fn chars_of(e: &DocEngine, at: &TextPos) -> String {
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
pub fn paras_of(e: &DocEngine, at: &TextPos) -> String {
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

pub fn look(e: &DocEngine, at: &TextPos) -> (String, String) {
    (chars_of(e, at), paras_of(e, at))
}

/// 문서의 글과 모양(본문, 칸, 머리말, 각주, 글상자).
pub fn state(e: &DocEngine) -> [Vec<String>; 5] {
    let core = e.core_for_test();
    [text_walk(core), format_walk(core), note_walk(core), note_format_walk(core), bitgeul_core::preserve::box_walk(core)]
}

/// (글자 모양 수, 문단 모양 수, 글꼴 수).
pub fn sizes(e: &DocEngine) -> (usize, usize, usize) {
    let info = &e.core_for_test().document().doc_info;
    (info.char_shapes.len(), info.para_shapes.len(), info.font_faces.iter().map(Vec::len).sum())
}

pub fn save(e: &mut DocEngine) -> Vec<u8> {
    let snap = e.export_for_save().expect("내보내기");
    let (out, _) = merge(&snap.base, &snap.r1, &snap.journal, &PreserveOptions::default()).expect("병합");
    verify_units(&snap.base, &out, &snap.r1, &snap.journal).expect("단위 검사");
    verify(&out, &snap.r1, &snap.text, &snap.pictures, &snap.shapes).expect("검증");
    out
}

pub fn apply(e: &mut DocEngine, cmds: &[EditCmd], what: &str) -> EditResult {
    e.apply(cmds, 0).unwrap_or_else(|x| panic!("{what}: {x:?}"))
}

pub fn code<T: std::fmt::Debug>(r: Result<T, EngineError>) -> ErrorCode {
    r.expect_err("막음").code
}

pub fn undo(e: &mut DocEngine) {
    e.undo(0).expect("되돌리기").expect("되돌릴 것");
}

pub fn redo(e: &mut DocEngine) {
    e.redo(0).expect("다시 하기").expect("다시 할 것");
}

/// 저장본을 막 연 것이 화면과 같고, 되돌리면 받은 바이트, 다시 하면 고친 저장본이다.
pub fn saved_and_undone(e: &mut DocEngine, o: &[u8], what: &str) {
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
