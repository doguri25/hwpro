//! 칸 너비(M3e T5): 세로 금 옮기기(`TableMoveLine`), 칸 넣기 뒤 놓일 자리에 맞추기, 놓일 자리 너비(`place_width`).
//! 칸 높이는 rhwp가 열 때 내용에 맞춰 다시 정하므로 견주지 않는다. 너비만 견준다.
//! `cargo test -p bitgeul-core --all-features --test table_width`
#![cfg(feature = "testkit")]

use bitgeul_core::engine::DocEngine;
use bitgeul_core::protocol::{CellStep, EditCmd, EditResult, ErrorCode, PicRef, Placement, TableRef, TextPos};
use bitgeul_core::testkit::{picture_fixture, png_bytes, table_fixture2, PICTURE_FIXTURE_TABLE_PARA, TABLE2_MAIN_PARA};
use rhwp::model::control::Control;
use rhwp::model::paragraph::Paragraph;
use rhwp::model::table::Table;
use rhwp::DocumentCore;

// ---- 도우미 ----

fn t_at(para: u32) -> TableRef {
    PicRef { section: 0, para, cell: Vec::new(), control: 0 }
}

/// `table_fixture2`의 큰 4×4 표: (1,0)–(2,0) 세로 합침, (0,2)–(0,3) 가로 합침.
fn main_t() -> TableRef {
    t_at(TABLE2_MAIN_PARA)
}

/// 큰 표 칸 13 (3,3)의 칸 문단 1에 든 안쪽 2×2 표.
fn inner_t() -> TableRef {
    PicRef { section: 0, para: TABLE2_MAIN_PARA, cell: vec![CellStep { control: 0, cell: 13, para: 1 }], control: 0 }
}

/// 문서 마지막 문단의 2×2 표.
fn last_t() -> TableRef {
    t_at(4)
}

fn table<'a>(core: &'a DocumentCore, r: &TableRef) -> &'a Table {
    let mut p: &Paragraph = &core.document().sections[r.section as usize].paragraphs[r.para as usize];
    for s in &r.cell {
        let Some(Control::Table(t)) = p.controls.get(s.control as usize) else { panic!("칸 길이 표가 아님") };
        p = &t.cells[s.cell as usize].paragraphs[s.para as usize];
    }
    match p.controls.get(r.control as usize) {
        Some(Control::Table(t)) => t,
        _ => panic!("표가 아님"),
    }
}

/// 칸마다 (줄, 칸, 합친 줄, 합친 칸, 너비, 첫 문단 글).
type CellW = (u16, u16, u16, u16, u32, String);

fn widths(t: &Table) -> Vec<CellW> {
    t.cells
        .iter()
        .map(|c| (c.row, c.col, c.row_span, c.col_span, c.width, c.paragraphs.first().map(|p| p.text.clone()).unwrap_or_default()))
        .collect()
}

/// 구역 0의 모든 표(칸 안 표 포함)를 만나는 차례로: (길, 줄 수, 칸 수, 칸 너비).
fn walk(core: &DocumentCore) -> Vec<(String, u16, u16, Vec<CellW>)> {
    fn visit(p: &Paragraph, at: String, out: &mut Vec<(String, u16, u16, Vec<CellW>)>) {
        for (ci, c) in p.controls.iter().enumerate() {
            if let Control::Table(t) = c {
                let here = format!("{at}/{ci}");
                out.push((here.clone(), t.row_count, t.col_count, widths(t)));
                for (k, cell) in t.cells.iter().enumerate() {
                    for (cp, q) in cell.paragraphs.iter().enumerate() {
                        visit(q, format!("{here}.{k}.{cp}"), out);
                    }
                }
            }
        }
    }
    let mut out = Vec::new();
    for (i, p) in core.document().sections[0].paragraphs.iter().enumerate() {
        visit(p, format!("{i}"), &mut out);
    }
    out
}

/// 격자 점 (r, c)를 덮는 칸의 너비.
fn w_at(t: &Table, r: u16, c: u16) -> u32 {
    t.cells
        .iter()
        .find(|x| x.row <= r && r < x.row + x.row_span && x.col <= c && c < x.col + x.col_span)
        .expect("격자 칸")
        .width
}

/// 줄마다 칸 너비 합.
fn row_sums(t: &Table) -> Vec<u32> {
    (0..t.row_count)
        .map(|r| t.cells.iter().filter(|c| c.row <= r && r < c.row + c.row_span).map(|c| c.width).sum())
        .collect()
}

fn export(core: &DocumentCore, hwpx: bool) -> Vec<u8> {
    if hwpx {
        core.export_hwpx_native().expect("hwpx 내보내기")
    } else {
        core.export_hwp_native().expect("hwp 내보내기")
    }
}

fn reopen(e: &DocEngine, hwpx: bool) -> DocumentCore {
    DocumentCore::from_bytes(&export(e.core_for_test(), hwpx)).expect("다시 열기")
}

fn apply1(e: &mut DocEngine, cmd: EditCmd) -> EditResult {
    e.apply(&[cmd], 0).expect("표 명령")
}

fn err_code(e: &mut DocEngine, cmd: EditCmd) -> ErrorCode {
    e.apply(&[cmd], 0).expect_err("거절돼야 함").code
}

fn mv(table: TableRef, line: u16, delta: i32) -> EditCmd {
    EditCmd::TableMoveLine { table, line, delta }
}

/// 쪽 0의 가장 좁은 단 너비(HU).
fn column_hu(core: &DocumentCore) -> u32 {
    let v: serde_json::Value = serde_json::from_str(&core.get_page_info_native(0).unwrap()).unwrap();
    let w = v["columns"].as_array().unwrap().iter().map(|c| c["width"].as_f64().unwrap()).fold(f64::INFINITY, f64::min);
    (w * 75.0).round() as u32
}

/// 칸의 최소 너비(실제 안 여백 + 1000).
fn min_w(t: &Table, idx: usize) -> u32 {
    let c = &t.cells[idx];
    let pad = if c.apply_inner_margin { &c.padding } else { &t.padding };
    (pad.left.max(0) + pad.right.max(0)) as u32 + bitgeul_core::protocol::CELL_MIN_TEXT_HU
}

/// 칸의 글 너비(칸 너비 − 안 여백).
fn inner_w(t: &Table, idx: usize) -> u32 {
    let c = &t.cells[idx];
    let pad = if c.apply_inner_margin { &c.padding } else { &t.padding };
    (i64::from(c.width) - i64::from(pad.left) - i64::from(pad.right)) as u32
}

// ---- 금 옮기기 ----

#[test]
fn move_inner_line_keeps_table_width() {
    let mut e = DocEngine::open(&table_fixture2(false)).unwrap();
    let t0 = table(e.core_for_test(), &main_t()).clone();
    let r = apply1(&mut e, mv(main_t(), 2, 500));
    let t = table(e.core_for_test(), &main_t());
    assert_eq!((t.row_count, t.col_count), (4, 4), "격자를 다시 나누지 않았다");
    for (a, b) in t0.cells.iter().zip(&t.cells) {
        let want = if a.col + a.col_span == 2 {
            a.width + 500
        } else if a.col == 2 {
            a.width - 500
        } else {
            a.width
        };
        assert_eq!(b.width, want, "칸 ({}, {})", a.row, a.col);
    }
    assert_eq!(row_sums(t), row_sums(&t0), "표 너비 그대로");
    assert_eq!(t.common.width, t0.common.width);
    // 결과 커서는 (0, 0) 칸 첫 자리, 칸 선택은 없다.
    assert_eq!(r.caret.pos, TextPos { section: 0, para: TABLE2_MAIN_PARA, offset: 0, cell: vec![CellStep { control: 0, cell: 0, para: 0 }] });
    assert!(r.cells.is_none());
    assert_eq!(walk(&reopen(&e, false)), walk(e.core_for_test()), "다시 열어도 같은 너비");
}

#[test]
fn move_line_skips_crossing_merged_cell() {
    let mut e = DocEngine::open(&table_fixture2(false)).unwrap();
    let t0 = table(e.core_for_test(), &main_t()).clone();
    apply1(&mut e, mv(main_t(), 3, -400));
    let t = table(e.core_for_test(), &main_t());
    assert_eq!((t.row_count, t.col_count), (4, 4));
    assert_eq!(w_at(t, 0, 2), w_at(&t0, 0, 2), "금 3을 가로지르는 (0,2)–(0,3) 합친 칸은 그대로");
    for r in 1..4 {
        assert_eq!(w_at(t, r, 2), w_at(&t0, r, 2) - 400);
        assert_eq!(w_at(t, r, 3), w_at(&t0, r, 3) + 400);
        assert_eq!(w_at(t, r, 1), w_at(&t0, r, 1));
    }
    assert_eq!(row_sums(t), row_sums(&t0));
}

#[test]
fn move_right_edge_changes_table_width() {
    let mut e = DocEngine::open(&table_fixture2(false)).unwrap();
    let t0 = table(e.core_for_test(), &main_t()).clone();
    apply1(&mut e, mv(main_t(), 4, 300));
    let t = table(e.core_for_test(), &main_t());
    for (a, b) in t0.cells.iter().zip(&t.cells) {
        let want = if a.col + a.col_span == 4 { a.width + 300 } else { a.width };
        assert_eq!(b.width, want, "칸 ({}, {})", a.row, a.col);
    }
    assert!(row_sums(t).iter().zip(row_sums(&t0)).all(|(a, b)| *a == b + 300));
    assert_eq!(t.common.width, t0.common.width + 300, "표 너비가 delta만큼");
}

#[test]
fn move_line_min_width() {
    let mut e = DocEngine::open(&table_fixture2(false)).unwrap();
    let w0 = walk(e.core_for_test());
    let rev = e.revision();
    let t0 = table(e.core_for_test(), &main_t());
    // 금 2를 왼쪽으로: 칸 (r,1)이 줄어든다. 최소보다 1 HU 좁게.
    let idx = t0.cells.iter().position(|c| c.row == 1 && c.col == 1).unwrap();
    let over = (t0.cells[idx].width - min_w(t0, idx) + 1) as i32;
    assert_eq!(err_code(&mut e, mv(main_t(), 2, -over)), ErrorCode::TableTooNarrow);
    assert_eq!(walk(e.core_for_test()), w0, "아무것도 바뀌지 않았다");
    assert_eq!(e.revision(), rev);
    // 딱 최소까지는 된다.
    apply1(&mut e, mv(main_t(), 2, -(over - 1)));
    let t = table(e.core_for_test(), &main_t());
    assert_eq!(t.cells[idx].width, min_w(t, idx));
    // 오른쪽 끝 금을 왼쪽으로 끌어 마지막 칸이 좁아지는 것도 막는다.
    let last = t.cells.iter().position(|c| c.row == 1 && c.col == 3).unwrap();
    let over = (t.cells[last].width - min_w(t, last) + 1) as i32;
    assert_eq!(err_code(&mut e, mv(main_t(), 4, -over)), ErrorCode::TableTooNarrow);
}

#[test]
fn move_line_range_checked() {
    let mut e = DocEngine::open(&table_fixture2(false)).unwrap();
    assert_eq!(err_code(&mut e, mv(main_t(), 0, 100)), ErrorCode::BadPosition, "금 0(왼쪽 끝)은 못 옮긴다");
    assert_eq!(err_code(&mut e, mv(main_t(), 5, 100)), ErrorCode::BadPosition, "cols보다 큰 금");
    assert_eq!(err_code(&mut e, mv(main_t(), 0, 0)), ErrorCode::BadPosition, "delta 0이어도 자리 검사가 먼저");
    assert_eq!(err_code(&mut e, mv(t_at(1), 1, 100)), ErrorCode::BadPosition, "표가 아닌 문단");
}

#[test]
fn move_line_zero_is_noop() {
    let mut e = DocEngine::open(&table_fixture2(false)).unwrap();
    let w0 = walk(e.core_for_test());
    let rev = e.revision();
    apply1(&mut e, mv(main_t(), 2, 0));
    assert_eq!(e.revision(), rev, "revision 그대로");
    assert_eq!(walk(e.core_for_test()), w0);
    assert!(e.undo(10).unwrap().is_none(), "기록 없음");
}

#[test]
fn move_line_one_undo() {
    for hwpx in [false, true] {
        let mut e = DocEngine::open(&table_fixture2(hwpx)).unwrap();
        let b0 = export(e.core_for_test(), hwpx);
        let w0 = walk(e.core_for_test());
        apply1(&mut e, mv(main_t(), 2, 500));
        assert_ne!(walk(e.core_for_test()), w0);
        e.undo(10).unwrap().expect("되돌림");
        assert_eq!(walk(e.core_for_test()), w0, "hwpx={hwpx}: 모든 칸 너비가 처음과 같다");
        assert!(export(e.core_for_test(), hwpx) == b0, "hwpx={hwpx}: 되돌린 뒤 바이트가 처음과 같다");
        assert!(e.undo(20).unwrap().is_none(), "되돌리기 한 번");
        // 다시 하기는 같은 너비를 낸다.
        e.redo(30).unwrap().expect("다시 함");
        assert_eq!(w_at(table(e.core_for_test(), &main_t()), 1, 1), w_at(table(&DocumentCore::from_bytes(&b0).unwrap(), &main_t()), 1, 1) + 500);
    }
}

// ---- 칸 넣기 뒤 맞추기 ----

/// rhwp로 바로 칸을 넣은 표(맞추기 전).
fn raw_insert_col(bytes: &[u8], para: usize, col: u16, right: bool) -> Table {
    let mut raw = DocumentCore::from_bytes(bytes).unwrap();
    raw.insert_table_column_native(0, para, 0, col, right).expect("rhwp 칸 넣기");
    table(&raw, &t_at(para as u32)).clone()
}

#[test]
fn insert_col_fits_place_width() {
    for hwpx in [false, true] {
        let bytes = table_fixture2(hwpx);
        let mut e = DocEngine::open(&bytes).unwrap();
        let b0 = export(e.core_for_test(), hwpx);
        let w0 = walk(e.core_for_test());
        let place = column_hu(e.core_for_test());
        let pre = raw_insert_col(&bytes, 4, 0, true);
        let pre_total = *row_sums(&pre).iter().max().unwrap();
        assert!(pre_total > place, "hwpx={hwpx}: 맞추기 전 표가 놓일 자리보다 넓다({pre_total} > {place})");
        apply1(&mut e, EditCmd::TableInsertCol { table: last_t(), col: 0, right: true });
        let t = table(e.core_for_test(), &last_t());
        assert_eq!(t.col_count, 3);
        let sums = row_sums(t);
        assert!(sums.iter().all(|s| *s <= place && *s + 3 >= place), "hwpx={hwpx}: 표 너비 {sums:?} ≈ 놓일 자리 {place}");
        // 칸 너비 비율이 넣기 직후와 같다(±2HU).
        for (a, b) in pre.cells.iter().zip(&t.cells) {
            let want = f64::from(a.width) * f64::from(place) / f64::from(pre_total);
            assert!((f64::from(b.width) - want).abs() <= 2.0, "hwpx={hwpx} 칸 ({}, {}): {} vs {want}", a.row, a.col, b.width);
        }
        assert_eq!(walk(&reopen(&e, hwpx)), walk(e.core_for_test()), "hwpx={hwpx}: 다시 열어도 같은 너비");
        // 되돌리기 한 번에 처음으로.
        e.undo(10).unwrap().expect("되돌림");
        assert_eq!(walk(e.core_for_test()), w0);
        assert!(export(e.core_for_test(), hwpx) == b0, "hwpx={hwpx}: 되돌린 뒤 바이트가 처음과 같다");
        assert!(e.undo(20).unwrap().is_none(), "되돌리기 한 번");
    }
}

#[test]
fn insert_col_too_narrow_rejected() {
    // 끝 표의 칸 0을 최소 + 10으로, 칸 1을 놓일 자리를 꽉 채우게 만든다. 칸을 넣으면 줄여 맞출 때 칸 0이 최소보다 좁아진다.
    let mut raw = DocumentCore::from_bytes(&table_fixture2(false)).unwrap();
    let place = column_hu(&raw);
    let t = table(&raw, &last_t()).clone();
    let m0 = min_w(&t, 0);
    let (a, b) = (t.cells[0].width, t.cells[1].width);
    let (d0, d1) = (m0 as i32 + 10 - a as i32, (place - m0 - 10) as i32 - b as i32);
    let json = format!(
        r#"[{{"cellIdx":0,"widthDelta":{d0}}},{{"cellIdx":1,"widthDelta":{d1}}},{{"cellIdx":2,"widthDelta":{d0}}},{{"cellIdx":3,"widthDelta":{d1}}}]"#
    );
    raw.resize_table_cells_by_cell_path_native(0, 4, &[(0, 0, 0)], &json).expect("너비 맞추기");
    assert_eq!(row_sums(table(&raw, &last_t())), vec![place, place]);
    let mut e = DocEngine::open(&raw.export_hwp_native().unwrap()).unwrap();
    let w0 = walk(e.core_for_test());
    let rev = e.revision();
    assert_eq!(
        err_code(&mut e, EditCmd::TableInsertCol { table: last_t(), col: 1, right: true }),
        ErrorCode::TableTooNarrow
    );
    assert_eq!(walk(e.core_for_test()), w0, "아무것도 바뀌지 않았다(칸 수도)");
    assert_eq!(e.revision(), rev);
    assert!(e.undo(10).unwrap().is_none(), "기록 없음");
}

#[test]
fn nested_move_line_and_fit() {
    let mut e = DocEngine::open(&table_fixture2(false)).unwrap();
    let outer0: Vec<u32> = table(e.core_for_test(), &main_t()).cells.iter().map(|c| c.width).collect();
    let host = |e: &DocEngine| inner_w(table(e.core_for_test(), &main_t()), 13);
    let place = host(&e);
    // 안쪽 표 금 옮기기: 안쪽 칸만 바뀐다.
    let i0 = table(e.core_for_test(), &inner_t()).clone();
    apply1(&mut e, mv(inner_t(), 1, 200));
    let i1 = table(e.core_for_test(), &inner_t());
    assert_eq!((w_at(i1, 0, 0), w_at(i1, 0, 1)), (w_at(&i0, 0, 0) + 200, w_at(&i0, 0, 1) - 200));
    assert_eq!(row_sums(i1), row_sums(&i0));
    let outer: Vec<u32> = table(e.core_for_test(), &main_t()).cells.iter().map(|c| c.width).collect();
    assert_eq!(outer, outer0, "바깥 표 칸 너비 그대로");
    // 안쪽 표 칸 넣기: 놓일 자리 = 바깥 칸 너비 − 안 여백.
    apply1(&mut e, EditCmd::TableInsertCol { table: inner_t(), col: 1, right: true });
    let i2 = table(e.core_for_test(), &inner_t());
    assert_eq!(i2.col_count, 3);
    let sums = row_sums(i2);
    assert!(sums.iter().all(|s| *s <= place && *s + 3 >= place), "안쪽 표 너비 {sums:?} ≈ 바깥 칸 글 너비 {place}");
    let outer: Vec<u32> = table(e.core_for_test(), &main_t()).cells.iter().map(|c| c.width).collect();
    assert_eq!(outer, outer0, "바깥 표 칸 너비 그대로");
    assert_eq!(walk(&reopen(&e, false)), walk(e.core_for_test()));
}

#[test]
fn hwpx_move_line() {
    let mut e = DocEngine::open(&table_fixture2(true)).unwrap();
    let t0 = table(e.core_for_test(), &main_t()).clone();
    apply1(&mut e, mv(main_t(), 3, 250));
    let t = table(e.core_for_test(), &main_t());
    for r in 1..4 {
        assert_eq!(w_at(t, r, 2), w_at(&t0, r, 2) + 250);
        assert_eq!(w_at(t, r, 3), w_at(&t0, r, 3) - 250);
    }
    assert_eq!(w_at(t, 0, 2), w_at(&t0, 0, 2));
    assert_eq!(walk(&reopen(&e, true)), walk(e.core_for_test()), "hwpx로 다시 열어도 같은 너비");
}

// ---- 그림 기본 크기(M3c, 놓일 자리 너비를 `place_width`로 옮긴 뒤에도 같다) ----

#[test]
fn picture_default_width_unchanged() {
    const T: u32 = PICTURE_FIXTURE_TABLE_PARA;
    let ins = |at: TextPos, name: &str| EditCmd::InsertPicture { at, name: name.to_string(), width: None, height: None, placement: Placement::Inline };
    let pic_w = |e: &DocEngine, r: &PicRef| -> (u32, u32) {
        let mut p = &e.core_for_test().document().sections[0].paragraphs[r.para as usize];
        for s in &r.cell {
            let Control::Table(t) = &p.controls[s.control as usize] else { panic!("표 아님") };
            p = &t.cells[s.cell as usize].paragraphs[s.para as usize];
        }
        let Control::Picture(pic) = &p.controls[r.control as usize] else { panic!("그림 아님") };
        (pic.common.width, pic.common.height)
    };
    let mut e = DocEngine::open(&picture_fixture(false)).unwrap();
    let wide = e.put_picture(png_bytes(4000, 100)).unwrap().name;
    let small = e.put_picture(png_bytes(40, 30)).unwrap().name;
    let col = column_hu(e.core_for_test());
    let body = TextPos { section: 0, para: 5, offset: 0, cell: Vec::new() };
    let r = e.apply(&[ins(body, &wide)], 0).unwrap();
    let (w, h) = pic_w(&e, r.picture.as_ref().unwrap());
    assert_eq!(w, col, "본문 단 너비로 줄인다");
    assert_eq!(h, ((100u64 * 75 * u64::from(col) + 150_000) / 300_000) as u32, "비율");
    let cell_inner = {
        let Control::Table(t) = &e.core_for_test().document().sections[0].paragraphs[T as usize].controls[0] else { panic!() };
        inner_w(t, 0)
    };
    let at = TextPos { section: 0, para: T, offset: 2, cell: vec![CellStep { control: 0, cell: 0, para: 0 }] };
    let r = e.apply(&[ins(at.clone(), &wide)], 2000).unwrap();
    assert_eq!(pic_w(&e, r.picture.as_ref().unwrap()).0, cell_inner, "칸 너비 − 안 여백");
    let r = e.apply(&[ins(at, &small)], 4000).unwrap();
    assert_eq!(pic_w(&e, r.picture.as_ref().unwrap()), (40 * 75, 30 * 75), "작은 그림은 키우지 않는다");
}

// ---- 저장(T9 전): 금 옮기기·칸 넣기 뒤 제품 저장 길은 거절하거나, 저장했다면 다시 연 표가 R1과 같다(너비 포함) ----

fn save_engine(hwpx: bool) -> DocEngine {
    let mut e = DocEngine::open(&table_fixture2(hwpx)).unwrap();
    if !e.editability().editable {
        e.force_editable_for_test();
    }
    e.ensure_base_for_test().expect("기준");
    e
}

fn saved(e: &mut DocEngine) -> Result<Vec<u8>, String> {
    use bitgeul_core::preserve::{merge, verify, verify_units, PreserveOptions};
    let snap = e.export_for_save().map_err(|x| format!("내보내기 {:?}", x.code))?;
    let (out, _) = merge(&snap.base, &snap.r1, &snap.journal, &PreserveOptions::default()).map_err(|x| format!("병합 {x:?}"))?;
    verify_units(&snap.base, &out, &snap.r1, &snap.journal).map_err(|x| format!("단위 검사 {x:?}"))?;
    verify(&out, &snap.r1, &snap.text, &snap.pictures, &snap.shapes).map_err(|x| format!("검증 {x:?}"))?;
    Ok(out)
}

#[test]
fn save_after_width_ops_is_r1_or_refused() {
    let cmds = [
        mv(main_t(), 2, 500),
        mv(main_t(), 4, -300),
        mv(inner_t(), 1, 200),
        EditCmd::TableInsertCol { table: last_t(), col: 0, right: true },
    ];
    for hwpx in [false, true] {
        for cmd in &cmds {
            let mut e = save_engine(hwpx);
            apply1(&mut e, cmd.clone());
            match saved(&mut e) {
                Ok(out) => {
                    let d = DocumentCore::from_bytes(&out).expect("다시 열기");
                    let r1 = DocumentCore::from_bytes(&export(e.core_for_test(), hwpx)).expect("R1 다시 열기");
                    assert_eq!(walk(&d), walk(&r1), "hwpx={hwpx} {cmd:?}: 저장한 표가 R1과 같다(너비 포함)");
                    eprintln!("저장됨: hwpx={hwpx} {cmd:?}");
                }
                Err(why) => eprintln!("거절: hwpx={hwpx} {cmd:?}: {why}"),
            }
        }
    }
}
