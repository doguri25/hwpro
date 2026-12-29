//! 표 칸을 모양째 복사하고 붙이기(`doc_copy_cells`, `EditCmd::TablePaste`, `EditCmd::TablePasteNew`).
//! 붙일 때마다 제품의 저장 길로 저장해 다시 열어 견주고, 되돌린 저장본이 받은 바이트인지, 다시 한 저장본이 앞의 것과 같은지 본다.
//! `cargo test -p bitgeul-core --all-features --test table_clip`
#![cfg(feature = "testkit")]

use bitgeul_core::engine::{Cells, DocEngine};
use bitgeul_core::preserve::records::cfb_streams;
use bitgeul_core::protocol::{
    BorderKind, BorderLine, CellAlign, CellPad, CellRange, CellStep, CharProps, EditCmd, EditResult, ErrorCode, PicRef, Placement, TableRef, TextPos,
};
use bitgeul_core::testkit::marked::{build, save, Place, NOW};
use bitgeul_core::testkit::{
    cell_note_fixture, edit_fixture, locked_picture_fixture, picture_fixture, png_bytes, put_slot, table_fixture2, EditFixture, PICTURE_FIXTURE_TABLE_PARA, TABLE2_FIRST_CONTROL,
    TABLE2_MAIN_PARA,
};
use rhwp::model::control::{Control, FieldType};
use rhwp::model::paragraph::Paragraph;
use rhwp::model::shape::ShapeObject;
use rhwp::model::table::{Cell, Table};
use rhwp::DocumentCore;

// ---- 도우미 ----

fn t_at(para: u32, control: u32) -> TableRef {
    PicRef { section: 0, para, cell: Vec::new(), control }
}

/// `table_fixture2`의 큰 4×4 표, 첫 문단의 2×2 표, 끝 문단의 2×2 표.
fn main_t() -> TableRef {
    t_at(TABLE2_MAIN_PARA, 0)
}

fn first_t() -> TableRef {
    t_at(0, TABLE2_FIRST_CONTROL)
}

fn last_t() -> TableRef {
    t_at(4, 0)
}

fn r(top: u16, left: u16, bottom: u16, right: u16) -> CellRange {
    CellRange { top, left, bottom, right }
}

fn table<'a>(core: &'a DocumentCore, r: &TableRef) -> &'a Table {
    let mut p: &Paragraph = &core.document().sections[r.section as usize].paragraphs[r.para as usize];
    for s in &r.cell {
        let Some(Control::Table(t)) = p.controls.get(s.control as usize) else { panic!("칸 길이 표가 아님") };
        p = &t.cells[s.cell as usize].paragraphs[s.para as usize];
    }
    match p.controls.get(r.control as usize) {
        Some(Control::Table(t)) => t,
        other => panic!("표가 아님: {other:?}"),
    }
}

fn idx(t: &Table, row: u16, col: u16) -> usize {
    t.cells.iter().position(|c| c.row <= row && row < c.row + c.row_span && c.col <= col && col < c.col + c.col_span).expect("칸")
}

fn cell<'a>(core: &'a DocumentCore, t: &TableRef, row: u16, col: u16) -> &'a Cell {
    let t = table(core, t);
    &t.cells[idx(t, row, col)]
}

/// 칸 (row, col)의 `para`번 문단의 처음.
fn in_cell(core: &DocumentCore, t: &TableRef, row: u16, col: u16, para: u32, offset: u32) -> TextPos {
    let mut cell = t.cell.clone();
    cell.push(CellStep { control: t.control, cell: idx(table(core, t), row, col) as u32, para });
    TextPos { section: t.section, para: t.para, offset, cell }
}

/// 문단들을 번호 없이 뜻으로 적은 것: 글, 글자 모양, 문단 모양, 안쪽 표와 그림.
fn paras(core: &DocumentCore, list: &[Paragraph], out: &mut Vec<String>) {
    let info = &core.document().doc_info;
    for p in list {
        let shapes: Vec<String> = p
            .char_shapes
            .iter()
            .map(|x| {
                let c = &info.char_shapes[x.char_shape_id as usize];
                let face = info.font_faces.first().and_then(|f| f.get(c.font_ids[0] as usize)).map_or("", |f| f.name.as_str());
                format!("{}:{}{}{}/{:06x}/{face}", x.start_pos, c.base_size, if c.bold { "B" } else { "" }, if c.italic { "I" } else { "" }, c.text_color)
            })
            .collect();
        let s = &info.para_shapes[p.para_shape_id as usize];
        let style = info.styles.get(p.style_id as usize).map_or("", |s| s.local_name.as_str());
        out.push(format!("{:?} [{}] {:?}/{}/{}", p.text, shapes.join(","), s.alignment, s.line_spacing, style));
        for c in &p.controls {
            match c {
                Control::Table(t) => {
                    out.push(format!("표 {}x{}", t.row_count, t.col_count));
                    t.cells.iter().for_each(|c| out.extend(look(core, t, c)));
                }
                Control::Picture(p) => out.push(picture(core, p)),
                Control::Shape(s) => match s.as_ref() {
                    ShapeObject::Picture(p) => out.push(picture(core, p)),
                    s => out.push(format!("도형 {}", s.common().width)),
                },
                Control::Field(f) => out.push(format!("필드 {:?} {}", f.field_type, f.command)),
                c => out.push(format!("{:?}", std::mem::discriminant(c))),
            }
        }
    }
}

fn picture(core: &DocumentCore, p: &rhwp::model::image::Picture) -> String {
    let id = usize::from(p.image_attr.bin_data_id);
    let bytes = core.document().bin_data_content[id - 1].data.load_shared();
    format!("그림 {}바이트 {}x{} 글자처럼={}", bytes.len(), p.common.width, p.common.height, p.common.treat_as_char)
}

/// 칸 하나: 배경·네 변·여백·세로 자리와 문단들.
fn look(core: &DocumentCore, t: &Table, c: &Cell) -> Vec<String> {
    let mut out = vec![format!("칸 {}", shell(core, t, c))];
    paras(core, &c.paragraphs, &mut out);
    out
}

fn shell(core: &DocumentCore, t: &Table, c: &Cell) -> String {
    let b = &core.document().doc_info.border_fills[usize::from(c.border_fill_id) - 1];
    let pad = if c.apply_inner_margin { &c.padding } else { &t.padding };
    let fill = b.fill.solid.as_ref().map(|s| s.background_color);
    format!(
        "배경 {fill:?} 선 {:?} 여백 {},{},{},{} {:?}",
        b.borders.iter().map(|l| (l.line_type, l.width, l.color)).collect::<Vec<_>>(),
        pad.left, pad.right, pad.top, pad.bottom, c.vertical_align
    )
}

fn body_of(core: &DocumentCore, t: &TableRef, row: u16, col: u16) -> Vec<String> {
    let mut out = Vec::new();
    paras(core, &cell(core, t, row, col).paragraphs, &mut out);
    out
}

fn look_at(core: &DocumentCore, t: &TableRef, row: u16, col: u16) -> Vec<String> {
    look(core, table(core, t), cell(core, t, row, col))
}

/// 표 전체를 자리까지 적은 것.
fn whole(core: &DocumentCore, t: &TableRef) -> Vec<String> {
    let t = table(core, t);
    let at = |c: &Cell| format!("({},{}) {}x{} 너비 {}", c.row, c.col, c.row_span, c.col_span, c.width);
    t.cells.iter().flat_map(|c| std::iter::once(at(c)).chain(look(core, t, c))).collect()
}

fn go(e: &mut DocEngine, cmd: EditCmd) -> EditResult {
    e.apply(&[cmd], NOW).unwrap_or_else(|x| panic!("명령: {x:?}"))
}

fn copy(e: &DocEngine, t: &TableRef, range: CellRange) -> Cells {
    e.copy_cells(t, &range).expect("복사").expect("뜬 칸").0
}

fn paste(t: TableRef, range: CellRange, cells: &Cells) -> EditCmd {
    EditCmd::TablePaste { table: t, range, clip: 1, cells: Some(cells.clone()) }
}

/// 두 저장본이 같은가. hwp에 폴더(`BinData`)가 새로 생기면 만든 시각이 적히므로, 바이트가 다르면 스트림끼리 견준다.
fn same(a: &[u8], b: &[u8], what: &str) {
    let list = |b: &[u8]| cfb_streams(b).unwrap_or_default();
    if a == b || (!list(a).is_empty() && list(a) == list(b)) {
        return;
    }
    for ((n, x), (m, y)) in list(a).iter().zip(&list(b)) {
        if (n, x) != (m, y) {
            let at = x.iter().zip(y).position(|(p, q)| p != q);
            panic!("{what}이 다름: {n}({}) {m}({}) 자리 {at:?} {:?} {:?}", x.len(), y.len(), at.map(|i| &x[i..(i + 16).min(x.len())]), at.map(|i| &y[i..(i + 16).min(y.len())]));
        }
    }
    panic!("{what}이 다름: {} {}", a.len(), b.len());
}

/// `cmd`를 하고, 저장본을 다시 연 표 `t`가 화면의 것과 같은지, 되돌린 저장본이 앞의 저장본인지, 다시 한 저장본이 그대로인지 본다.
fn round(e: &mut DocEngine, cmd: EditCmd, t: Option<&TableRef>) -> (EditResult, DocumentCore) {
    let was = save(e).expect("앞의 저장");
    let done = go(e, cmd);
    let t = t.cloned().or_else(|| done.cells.as_ref().map(|c| c.table.clone())).expect("표");
    let out = save(e).unwrap_or_else(|x| panic!("저장: {x}"));
    let now = DocumentCore::from_bytes(&out).expect("다시 열기");
    assert_eq!(whole(&now, &t), whole(e.core_for_test(), &t), "저장본의 표");
    let pages = |c: &DocumentCore| (0..c.page_count()).map(|p| c.render_page_svg_native(p).unwrap()).collect::<Vec<_>>();
    let shown = pages(e.core_for_test());
    e.undo(NOW).unwrap().expect("되돌리기");
    same(&save(e).expect("되돌린 저장"), &was, "되돌린 저장본");
    e.redo(NOW).unwrap().expect("다시 하기");
    same(&save(e).expect("다시 한 저장"), &out, "다시 한 저장본");
    assert_eq!(pages(e.core_for_test()), shown, "다시 한 화면");
    (done, now)
}

/// 큰 표의 (1,1)~(2,2)를 눈에 띄게 꾸민다: 배경, 테두리, 굵은 큰 글자, 아래 맞춤, 여백.
fn dress(e: &mut DocEngine) {
    let t = main_t();
    go(e, EditCmd::TableFill { table: t.clone(), range: r(1, 1, 1, 1), color: Some("#ffee00".into()) });
    go(e, EditCmd::TableFill { table: t.clone(), range: r(2, 2, 2, 2), color: Some("#00ccff".into()) });
    let (a, b) = (in_cell(e.core_for_test(), &t, 1, 1, 0, 0), in_cell(e.core_for_test(), &t, 1, 1, 0, 2));
    go(e, EditCmd::FormatChars { start: a, end: b, props: CharProps { bold: Some(true), size: Some(1800), ..Default::default() } });
    go(e, EditCmd::TableAlign { table: t.clone(), range: r(1, 2, 1, 2), align: CellAlign::Bottom });
    go(e, EditCmd::TablePad { table: t, range: r(2, 1, 2, 1), pad: CellPad { left: Some(900), ..Default::default() } });
}

fn docs() -> [(bool, Vec<u8>); 2] {
    [false, true].map(|x| (x, table_fixture2(x)))
}

// ---- 같은 문서에서 ----

#[test]
fn cells_keep_their_looks_in_the_same_document() {
    for (hwpx, bytes) in docs() {
        let mut e = DocEngine::open(&bytes).unwrap();
        dress(&mut e);
        let cells = copy(&e, &main_t(), r(1, 1, 2, 2));
        assert_eq!(cells.size(), (2, 2));
        let was: Vec<_> = [(1, 1), (1, 2), (2, 1), (2, 2)].map(|(a, b)| look_at(e.core_for_test(), &main_t(), a, b)).into();
        let (done, _) = round(&mut e, paste(last_t(), r(0, 0, 1, 1), &cells), Some(&last_t()));
        assert_eq!(done.cells.map(|c| c.range), Some(r(0, 0, 1, 1)));
        assert!(done.left_out.is_empty());
        let now: Vec<_> = [(0, 0), (0, 1), (1, 0), (1, 1)].map(|(a, b)| look_at(e.core_for_test(), &last_t(), a, b)).into();
        assert_eq!(now, was, "hwpx {hwpx}");
        assert!(now[0][1].contains("B"), "굵은 글자: {:?}", now[0]);
    }
}

#[test]
fn an_inner_table_goes_along() {
    for (hwpx, bytes) in docs() {
        let mut e = DocEngine::open(&bytes).unwrap();
        let cells = copy(&e, &main_t(), r(3, 3, 3, 3));
        assert_eq!(cells.size(), (1, 1));
        let was = look_at(e.core_for_test(), &main_t(), 3, 3);
        assert!(was.iter().any(|l| l == "표 2x2"));
        round(&mut e, paste(last_t(), r(1, 0, 1, 0), &cells), Some(&last_t()));
        assert_eq!(look_at(e.core_for_test(), &last_t(), 1, 0), was, "hwpx {hwpx}");
        // 붙은 안쪽 표도 이어서 고친다.
        let at = {
            let mut p = in_cell(e.core_for_test(), &last_t(), 1, 0, 1, 0);
            p.cell.push(CellStep { control: 0, cell: 0, para: 0 });
            p
        };
        go(&mut e, EditCmd::InsertText { at, text: "새".into() });
        save(&mut e).expect("이어서 고친 저장");
    }
}

/// 한 칸은 고른 칸마다, 묶음은 고른 것이 몇 배면 되풀이해서, 아니면 왼쪽 위부터 한 번. 표 밖으로 나가는 것은 버린다.
#[test]
fn one_cell_fills_and_a_block_repeats() {
    let mut e = DocEngine::open(&table_fixture2(true)).unwrap();
    dress(&mut e);
    let one = copy(&e, &main_t(), r(1, 1, 1, 1));
    let look = look_at(e.core_for_test(), &main_t(), 1, 1);
    let (done, _) = round(&mut e, paste(last_t(), r(0, 0, 1, 1), &one), Some(&last_t()));
    assert_eq!(done.cells.unwrap().range, r(0, 0, 1, 1));
    for (a, b) in [(0, 0), (0, 1), (1, 0), (1, 1)] {
        assert_eq!(look_at(e.core_for_test(), &last_t(), a, b), look, "({a},{b})");
    }
    let row = copy(&e, &main_t(), r(3, 0, 3, 1));
    let (done, _) = round(&mut e, paste(first_t(), r(0, 0, 1, 1), &row), Some(&first_t()));
    assert_eq!(done.cells.unwrap().range, r(0, 0, 1, 1));
    let texts: Vec<String> = table(e.core_for_test(), &first_t()).cells.iter().map(|c| c.paragraphs[0].text.clone()).collect();
    assert_eq!(texts, ["칸30", "칸31", "칸30", "칸31"]);
    // 넘치는 것.
    let block = copy(&e, &main_t(), r(1, 1, 3, 3));
    let (done, _) = round(&mut e, paste(last_t(), r(1, 1, 1, 1), &block), Some(&last_t()));
    assert_eq!(done.cells.unwrap().range, r(1, 1, 1, 1));
    assert_eq!(look_at(e.core_for_test(), &last_t(), 1, 1), look);
}

/// 합친 칸은 뜰 때 통째로 넓히고, 있는 표에 붙일 때 표의 합친 모양은 그대로다.
#[test]
fn merged_cells() {
    for (_, bytes) in docs() {
        let mut e = DocEngine::open(&bytes).unwrap();
        let cells = copy(&e, &main_t(), r(2, 0, 2, 1));
        assert_eq!(cells.size(), (2, 2), "세로로 합친 칸까지");
        let head = copy(&e, &main_t(), r(0, 2, 0, 3));
        assert_eq!(head.size(), (1, 1), "합친 칸 하나는 한 칸");
        round(&mut e, paste(last_t(), r(0, 0, 1, 1), &cells), Some(&last_t()));
        let t = table(e.core_for_test(), &last_t());
        assert_eq!(t.cells.len(), 4);
        assert!(t.cells.iter().all(|c| (c.row_span, c.col_span) == (1, 1)));
        round(&mut e, paste(main_t(), r(1, 0, 1, 0), &head), Some(&main_t()));
        assert_eq!(cell(e.core_for_test(), &main_t(), 1, 0).row_span, 2);
        assert_eq!(cell(e.core_for_test(), &main_t(), 1, 0).paragraphs[0].text, "칸02");
        // 뜬 쪽에서 합친 칸에 가린 자리는 비운다: 옛 글이 붙인 값 아래 남지 않는다. 모양은 그 칸의 것이다.
        let was = cell(e.core_for_test(), &first_t(), 1, 0);
        assert!(!was.paragraphs[0].text.is_empty());
        let shape = was.paragraphs[0].char_shapes.first().map(|c| c.char_shape_id);
        round(&mut e, paste(first_t(), r(0, 0, 1, 1), &cells), Some(&first_t()));
        let now = cell(e.core_for_test(), &first_t(), 1, 0);
        assert_eq!((now.paragraphs.len(), now.paragraphs[0].text.as_str()), (1, ""));
        assert_eq!(now.paragraphs[0].char_shapes.first().map(|c| c.char_shape_id), shape);
    }
}

/// 뜬 자리에 도로 붙이면 되돌릴 것도 생기지 않는다.
#[test]
fn pasting_in_place_changes_nothing() {
    for (_, bytes) in docs() {
        let mut e = DocEngine::open(&bytes).unwrap();
        dress(&mut e);
        for range in [r(1, 1, 2, 2), r(3, 2, 3, 3), r(1, 0, 2, 1), r(0, 2, 0, 3)] {
            let cells = copy(&e, &main_t(), range);
            let was = save(&mut e).unwrap();
            let rev = e.revision();
            let done = go(&mut e, paste(main_t(), range, &cells));
            assert_eq!((e.revision(), done.cells.map(|c| c.range)), (rev, Some(range)));
            same(&save(&mut e).unwrap(), &was, "도로 붙인 저장본");
        }
        // 모양만 달라도 바뀐 것이다.
        let cells = copy(&e, &main_t(), r(1, 1, 1, 1));
        go(&mut e, EditCmd::TableFill { table: main_t(), range: r(1, 1, 1, 1), color: None });
        let rev = e.revision();
        go(&mut e, paste(main_t(), r(1, 1, 1, 1), &cells));
        assert!(e.revision() > rev);
    }
}

/// 두른 선은 이웃 칸의 맞닿은 변까지 맞춘다. 맞닿은 두 변은 굵은 쪽이 보이므로, 그러지 않으면 뜬 것과 다르게 보인다.
#[test]
fn the_neighbours_meet_the_pasted_lines() {
    for (hwpx, bytes) in docs() {
        let mut e = DocEngine::open(&bytes).unwrap();
        let line = BorderLine { width: Some(11), color: Some("#ff0000".into()), ..Default::default() };
        go(&mut e, EditCmd::TableBorder { table: last_t(), range: r(0, 0, 0, 0), kind: BorderKind::All, line: Some(line) });
        let cells = copy(&e, &last_t(), r(0, 0, 0, 0));
        round(&mut e, paste(main_t(), r(2, 2, 2, 2), &cells), Some(&main_t()));
        let core = e.core_for_test();
        let side = |row, col, i: usize| {
            let b = cell(core, &main_t(), row, col).border_fill_id;
            let l = core.document().doc_info.border_fills[usize::from(b) - 1].borders[i];
            (l.width, l.color)
        };
        // 변의 차례는 왼쪽, 오른쪽, 위, 아래다.
        let red = side(2, 2, 0);
        assert_eq!(red.1, 0x0000ff, "hwpx {hwpx}");
        assert_eq!([side(2, 1, 1), side(2, 3, 0), side(1, 2, 3), side(3, 2, 2)], [red; 4], "hwpx {hwpx}");
        assert_ne!(side(2, 1, 0), red);
    }
}

// ---- 그림과 떨어뜨리는 것 ----

#[test]
fn a_picture_goes_along() {
    for hwpx in [false, true] {
        let t = t_at(PICTURE_FIXTURE_TABLE_PARA, 0);
        let mut e = DocEngine::open(&picture_fixture(hwpx)).unwrap();
        let cells = copy(&e, &t, r(0, 1, 0, 1));
        let was = body_of(e.core_for_test(), &t, 0, 1);
        assert!(was.iter().any(|l| l.starts_with("그림")), "{was:?}");
        let bins = e.core_for_test().document().bin_data_content.len();
        round(&mut e, paste(t.clone(), r(1, 0, 1, 0), &cells), Some(&t));
        assert_eq!(body_of(e.core_for_test(), &t, 1, 0), was, "hwpx {hwpx}");
        assert_eq!(e.core_for_test().document().bin_data_content.len(), bins, "같은 그림은 함께 쓴다");
        // 다른 문서로.
        let mut other = DocEngine::open(&table_fixture2(!hwpx)).unwrap();
        round(&mut other, paste(last_t(), r(0, 1, 0, 1), &cells.away()), Some(&last_t()));
        let there = body_of(other.core_for_test(), &last_t(), 0, 1);
        let pic = |l: &[String]| l.iter().find(|l| l.starts_with("그림")).cloned();
        assert_eq!(pic(&there), pic(&was), "hwpx {hwpx} → {}", !hwpx);
        assert_eq!(other.core_for_test().document().bin_data_content.len(), 1);
    }
}

#[test]
fn notes_are_left_behind_and_counted() {
    for hwpx in [false, true] {
        let mut e = DocEngine::open(&cell_note_fixture(hwpx, false)).unwrap();
        let at = e
            .core_for_test()
            .document()
            .sections[0]
            .paragraphs
            .iter()
            .enumerate()
            .find_map(|(i, p)| p.controls.iter().position(|c| matches!(c, Control::Table(_))).map(|c| t_at(i as u32, c as u32)))
            .unwrap();
        let t = table(e.core_for_test(), &at);
        let all = r(0, 0, t.row_count - 1, t.col_count - 1);
        let direct = t.cells.iter().flat_map(|c| &c.paragraphs).flat_map(|p| &p.controls);
        let notes: usize = direct
            .map(|c| match c {
                Control::Footnote(_) => 1,
                Control::Table(t) => t.cells.iter().flat_map(|c| &c.paragraphs).flat_map(|p| &p.controls).filter(|c| matches!(c, Control::Footnote(_))).count(),
                _ => 0,
            })
            .sum();
        assert!(notes > 0);
        let (cells, dropped) = e.copy_cells(&at, &all).unwrap().unwrap();
        assert_eq!(dropped.notes as usize, notes);
        let end = e.core_for_test().document().sections[0].paragraphs.len() as u32 - 1;
        let cmd = EditCmd::TablePasteNew { at: TextPos { section: 0, para: end, offset: 0, cell: vec![] }, clip: 1, cells: Some(cells) };
        let (done, _) = round(&mut e, cmd, None);
        let new = table(e.core_for_test(), &done.cells.unwrap().table);
        assert!(new.cells.iter().flat_map(|c| &c.paragraphs).flat_map(|p| &p.controls).all(|c| !matches!(c, Control::Footnote(_))));
    }
}

/// 누름틀은 값까지 그대로 간다.
#[test]
fn a_form_field_goes_along() {
    for hwpx in [false, true] {
        let mut doc = DocumentCore::from_bytes(&table_fixture2(hwpx)).unwrap();
        let at = in_cell(&doc, &main_t(), 1, 1, 0, 3);
        put_slot(&mut doc, &at, "이름", "홍길동");
        let bytes = if hwpx { doc.export_hwpx_native() } else { doc.export_hwp_native() }.unwrap();
        let mut e = DocEngine::open(&bytes).unwrap();
        let cells = copy(&e, &main_t(), r(1, 1, 1, 1));
        let was = body_of(e.core_for_test(), &main_t(), 1, 1);
        round(&mut e, paste(last_t(), r(0, 0, 0, 0), &cells), Some(&last_t()));
        assert_eq!(body_of(e.core_for_test(), &last_t(), 0, 0), was, "hwpx {hwpx}");
    }
}

/// 책갈피의 이름은 문서에 하나뿐이다. 자리에 단 것도, 글을 감싼 것도, 두 문단에 걸친 것도 복사에 따라가지 않고 글과 링크는 따라간다.
#[test]
fn bookmarks_are_left_behind() {
    for hwpx in [false, true] {
        let bytes = build(Place::Cell, hwpx, &["가⚑나{K다라}마{L바사}", "아{K자", "차}카", "끝"]);
        let mut e = DocEngine::open(&bytes).unwrap();
        let spot = Place::Cell.at(0, 0);
        let t = TableRef { section: spot.section, para: spot.para, cell: vec![], control: spot.cell[0].control };
        let c = &table(e.core_for_test(), &t).cells[spot.cell[0].cell as usize];
        let (cells, dropped) = e.copy_cells(&t, &r(c.row, c.col, c.row, c.col)).unwrap().unwrap();
        assert_eq!(dropped, Default::default(), "뺀 것을 알리지 않는다");
        let end = e.core_for_test().document().sections[0].paragraphs.len() as u32 - 1;
        let (done, _) = round(&mut e, EditCmd::TablePasteNew { at: TextPos { section: 0, para: end, offset: 0, cell: vec![] }, clip: 1, cells: Some(cells) }, None);
        let new = &table(e.core_for_test(), &done.cells.unwrap().table).cells[0].paragraphs;
        assert_eq!(new.iter().map(|p| p.text.as_str()).collect::<Vec<_>>(), ["가나다라마바사", "아자", "차카", "끝"], "hwpx {hwpx}");
        let kinds: Vec<_> = new.iter().flat_map(|p| &p.controls).map(|c| if let Control::Field(f) = c { Some(f.field_type) } else { None }).collect();
        assert_eq!(kinds, [Some(FieldType::Hyperlink)], "hwpx {hwpx}");
        assert!(new.iter().all(|p| p.orphan_field_ends.is_empty()));
    }
}

/// 되돌려 모양 표가 줄고 같은 번호에 다른 모양이 놓였으면 붙이기가 할 일 없는 것으로 보이지 않는다.
#[test]
fn a_reused_number_is_not_the_same_look() {
    for (hwpx, bytes) in docs() {
        let mut e = DocEngine::open(&bytes).unwrap();
        let fill = |color: &str| EditCmd::TableFill { table: main_t(), range: r(1, 1, 1, 1), color: Some(color.into()) };
        go(&mut e, fill("#fff2cc"));
        let cells = copy(&e, &main_t(), r(1, 1, 1, 1));
        let was = look_at(e.core_for_test(), &main_t(), 1, 1);
        e.undo(NOW).unwrap().expect("되돌리기");
        go(&mut e, fill("#0000ff"));
        go(&mut e, paste(main_t(), r(1, 1, 1, 1), &cells));
        assert_eq!(look_at(e.core_for_test(), &main_t(), 1, 1), was, "hwpx {hwpx}");
    }
}

/// hwp에서 칸을 덮거나 줄, 칸을 지워 하나뿐인 그림이 사라지면 뒤 그림의 번호가 당겨진다. 뒤 그림이 잠긴 문단에 있으면 저장이 막히기 전에 거절한다.
#[test]
fn a_cell_with_the_only_copy_of_a_picture_before_a_locked_one() {
    let mut e = DocEngine::open(&locked_picture_fixture(false)).unwrap();
    let body = |para| TextPos { section: 0, para, offset: 0, cell: vec![] };
    let last = e.core_for_test().document().sections[0].paragraphs.len() as u32 - 1;
    let caret = go(&mut e, EditCmd::TableCreate { at: body(last), rows: 2, cols: 2 }).caret.pos;
    let made = t_at(caret.para, caret.cell[0].control);
    let blank = copy(&e, &made, r(1, 1, 1, 1));
    let name = e.put_picture(png_bytes(20, 20)).unwrap().name;
    let at = TextPos { cell: vec![CellStep { control: made.control, cell: 0, para: 0 }], ..body(made.para) };
    go(&mut e, EditCmd::InsertPicture { at, name, width: Some(3000), height: Some(3000), placement: Placement::Inline });
    // 칸의 그림이 묶음 1을 쓰게 하고 본문의 것은 지운다.
    let core = e.core_mut_for_test();
    let Control::Table(t) = &mut core.document_mut().sections[0].paragraphs[made.para as usize].controls[made.control as usize] else { panic!("표") };
    let pic = t.cells[0].paragraphs[0].controls.iter_mut().find_map(|c| if let Control::Picture(p) = c { Some(p) } else { None }).expect("칸의 그림");
    pic.image_attr.bin_data_id = 1;
    go(&mut e, EditCmd::DeletePicture { target: PicRef { section: 0, para: 1, cell: vec![], control: 0 } });
    for cmd in [
        paste(made.clone(), r(0, 0, 0, 0), &blank),
        EditCmd::TableDeleteRows { table: made.clone(), top: 0, bottom: 0 },
        EditCmd::TableDeleteCols { table: made.clone(), left: 0, right: 0 },
    ] {
        assert_eq!(e.apply(std::slice::from_ref(&cmd), NOW).unwrap_err().code, ErrorCode::PartLocked, "{cmd:?}");
    }
    // 그림이 없는 칸은 덮고 지운다.
    go(&mut e, paste(made.clone(), r(0, 1, 0, 1), &blank));
    go(&mut e, EditCmd::TableDeleteRows { table: made, top: 1, bottom: 1 });
}

// ---- 다른 문서로 ----

#[test]
fn cells_keep_their_looks_in_another_document() {
    for (from, to) in [(false, false), (false, true), (true, false), (true, true)] {
        let mut a = DocEngine::open(&table_fixture2(from)).unwrap();
        dress(&mut a);
        let cells = copy(&a, &main_t(), r(1, 1, 2, 2)).away();
        let mut b = DocEngine::open(&edit_fixture(EditFixture::Table)).unwrap();
        if to {
            b = DocEngine::open(&bitgeul_core::testkit::edit_fixture_hwpx(EditFixture::Table)).unwrap();
        }
        let t = t_at(1, 0);
        round(&mut b, paste(t.clone(), r(0, 0, 1, 1), &cells), Some(&t));
        for (i, j) in [(0, 0), (0, 1), (1, 0), (1, 1)] {
            let (was, now) = (look_at(a.core_for_test(), &main_t(), i + 1, j + 1), look_at(b.core_for_test(), &t, i, j));
            assert_eq!(now, was, "{from} → {to} ({i},{j})");
        }
    }
}

// ---- 새 표로 ----

#[test]
fn a_new_table_from_cells() {
    for (hwpx, bytes) in docs() {
        let mut e = DocEngine::open(&bytes).unwrap();
        dress(&mut e);
        let was = whole(e.core_for_test(), &main_t());
        let all = copy(&e, &main_t(), r(0, 0, 3, 3));
        let at = TextPos { section: 0, para: 3, offset: 3, cell: vec![] };
        let (done, now) = round(&mut e, EditCmd::TablePasteNew { at, clip: 1, cells: Some(all.clone()) }, None);
        let sel = done.cells.unwrap();
        assert_eq!(sel.range, r(0, 0, 3, 3));
        assert_eq!(whole(&now, &sel.table), was, "hwpx {hwpx}");
        // 칸 안에: 놓일 자리에 맞춰 같은 비율로 줄인다.
        let mut e = DocEngine::open(&bytes).unwrap();
        let two = copy(&e, &main_t(), r(1, 1, 2, 2));
        let at = in_cell(e.core_for_test(), &main_t(), 3, 1, 0, 0);
        let (done, _) = round(&mut e, EditCmd::TablePasteNew { at, clip: 1, cells: Some(two) }, None);
        let new = table(e.core_for_test(), &done.cells.unwrap().table);
        assert_eq!((new.row_count, new.col_count), (2, 2));
        let wide: u32 = new.cells.iter().filter(|c| c.row == 0).map(|c| c.width).sum();
        assert!(wide < cell(e.core_for_test(), &main_t(), 3, 1).width, "칸보다 좁다");
    }
}

// ---- 거절 ----

#[test]
fn refusals() {
    let mut e = DocEngine::open(&table_fixture2(true)).unwrap();
    assert_eq!(e.copy_cells(&main_t(), &r(0, 0, 9, 0)).unwrap_err().code, ErrorCode::BadPosition);
    assert_eq!(e.copy_cells(&t_at(1, 0), &r(0, 0, 0, 0)).unwrap_err().code, ErrorCode::BadPosition);
    let none = EditCmd::TablePaste { table: main_t(), range: r(0, 0, 0, 0), clip: 3, cells: None };
    assert_eq!(e.apply(&[none], NOW).unwrap_err().code, ErrorCode::BadArgs, "그사이 다른 것을 복사했다");
    // 놓일 자리보다 훨씬 넓은 표를 좁은 칸에.
    let all = copy(&e, &main_t(), r(0, 0, 3, 3));
    let at = {
        let mut p = in_cell(e.core_for_test(), &main_t(), 3, 3, 1, 0);
        p.cell.push(CellStep { control: 0, cell: 0, para: 0 });
        p
    };
    let was = save(&mut e).unwrap();
    assert_eq!(e.apply(&[EditCmd::TablePasteNew { at, clip: 1, cells: Some(all) }], NOW).unwrap_err().code, ErrorCode::TableTooNarrow);
    assert_eq!(save(&mut e).unwrap(), was);
}
