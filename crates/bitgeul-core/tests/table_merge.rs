//! 칸 합치기·나누기(M3e T4).
//! `cargo test -p bitgeul-core --all-features --test table_merge`
//!
//! 시험 문서는 `table_fixture2`다(큰 표 4×4: 세로 합친 칸 (1,0)–(2,0), 가로 합친 칸 (0,2)–(0,3), 칸 (3,3)에 안쪽 2×2 표).
#![cfg(feature = "testkit")]

use bitgeul_core::engine::{DocEngine, UndoView};
use bitgeul_core::protocol::{CellAt, CellRange, CellSel, CellStep, EditCmd, EditResult, ErrorCode, PicRef, TableRef, TextPos};
use bitgeul_core::testkit::{table_fixture2, TABLE2_MAIN_PARA};
use rhwp::model::control::Control;
use rhwp::model::paragraph::Paragraph;
use rhwp::model::table::Table;
use rhwp::DocumentCore;

fn main_t() -> TableRef {
    PicRef { section: 0, para: TABLE2_MAIN_PARA, cell: Vec::new(), control: 0 }
}

/// 안쪽 표(큰 표 칸 13의 칸 문단 1).
fn inner_t() -> TableRef {
    PicRef { section: 0, para: TABLE2_MAIN_PARA, cell: vec![CellStep { control: 0, cell: 13, para: 1 }], control: 0 }
}

fn rng(top: u16, left: u16, bottom: u16, right: u16) -> CellRange {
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
        _ => panic!("표가 아님"),
    }
}

/// 칸 지문: (줄, 칸, 합친 줄, 합친 칸, 너비, 테두리 id, 칸 문단 글). 높이는 다시 열 때 rhwp가 다시 정하므로 뺀다.
type CellSum = (u16, u16, u16, u16, u32, u16, Vec<String>);

fn cells_of(t: &Table) -> Vec<CellSum> {
    t.cells
        .iter()
        .map(|c| {
            let texts = c.paragraphs.iter().map(|p| p.text.clone()).collect();
            (c.row, c.col, c.row_span, c.col_span, c.width, c.border_fill_id, texts)
        })
        .collect()
}

/// 구역 0의 모든 표(칸 안 표 포함): (길, 줄 수, 칸 수, 칸 지문).
fn walk(core: &DocumentCore) -> Vec<(String, u16, u16, Vec<CellSum>)> {
    fn visit(p: &Paragraph, at: String, out: &mut Vec<(String, u16, u16, Vec<CellSum>)>) {
        for (ci, c) in p.controls.iter().enumerate() {
            if let Control::Table(t) = c {
                let here = format!("{at}/{ci}");
                out.push((here.clone(), t.row_count, t.col_count, cells_of(t)));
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

fn export(e: &DocEngine, hwpx: bool) -> Vec<u8> {
    let core = e.core_for_test();
    if hwpx {
        core.export_hwpx_native().expect("hwpx 내보내기")
    } else {
        core.export_hwp_native().expect("hwp 내보내기")
    }
}

fn reopen(e: &DocEngine, hwpx: bool) -> DocumentCore {
    DocumentCore::from_bytes(&export(e, hwpx)).expect("다시 열기")
}

fn apply1(e: &mut DocEngine, cmd: EditCmd) -> EditResult {
    e.apply(&[cmd], 0).expect("표 명령")
}

/// 거절되고 문서가 그대로인가.
fn refused(e: &mut DocEngine, cmd: EditCmd) -> ErrorCode {
    let rev = e.revision();
    let w = walk(e.core_for_test());
    let code = e.apply(std::slice::from_ref(&cmd), 0).expect_err("거절돼야 함").code;
    assert_eq!(e.revision(), rev, "{cmd:?}: 수정 번호 그대로");
    assert_eq!(walk(e.core_for_test()), w, "{cmd:?}: 표 그대로");
    code
}

fn idx_at(t: &Table, r: u16, c: u16) -> usize {
    t.cells
        .iter()
        .position(|x| x.row <= r && r < x.row + x.row_span && x.col <= c && c < x.col + x.col_span)
        .expect("격자 칸")
}

fn start_of(tr: &TableRef, idx: usize) -> TextPos {
    let mut cell = tr.cell.clone();
    cell.push(CellStep { control: tr.control, cell: idx as u32, para: 0 });
    TextPos { section: tr.section, para: tr.para, offset: 0, cell }
}

fn split(table: TableRef, row: u16, col: u16, into: Option<[u16; 2]>) -> EditCmd {
    EditCmd::TableSplit { table, at: CellAt { row, col }, into }
}

fn merge(table: TableRef, range: CellRange) -> EditCmd {
    EditCmd::TableMerge { table, range }
}

/// 합치기 (2,1)–(3,2) 뒤 합친 칸의 칸 문단 글(고정): 네 칸 글이 줄 우선 차례로 문단이 된다.
const MERGED_TEXTS: &[&str] = &["칸21", "칸22", "칸31", "칸32"];

#[test]
fn merge_rect_range() {
    let mut e = DocEngine::open(&table_fixture2(false)).unwrap();
    let range = rng(2, 1, 3, 2);
    let r = apply1(&mut e, merge(main_t(), range));
    let t = table(e.core_for_test(), &main_t());
    assert_eq!((t.row_count, t.col_count, t.cells.len()), (4, 4, 11));
    let c = &t.cells[idx_at(t, 2, 1)];
    assert_eq!((c.row, c.col, c.row_span, c.col_span), (2, 1, 2, 2));
    let texts: Vec<&str> = c.paragraphs.iter().map(|p| p.text.as_str()).collect();
    assert_eq!(texts, MERGED_TEXTS);
    assert_eq!(idx_at(t, 3, 2), idx_at(t, 2, 1));
    assert_eq!(r.cells, Some(CellSel { table: main_t(), range }));
    assert_eq!(walk(&reopen(&e, false)), walk(e.core_for_test()));
}

#[test]
fn merge_result_selects_merged() {
    let mut e = DocEngine::open(&table_fixture2(false)).unwrap();
    let r = apply1(&mut e, merge(main_t(), rng(1, 1, 2, 3)));
    let t = table(e.core_for_test(), &main_t());
    assert_eq!(r.caret.pos, start_of(&main_t(), idx_at(t, 1, 1)));
    assert_eq!(r.cells.map(|s| s.range), Some(rng(1, 1, 2, 3)));
}

#[test]
fn merge_cutting_merged_cell_is_not_rect() {
    let mut e = DocEngine::open(&table_fixture2(false)).unwrap();
    // 세로 합친 칸 (1,0)–(2,0)을 반만 걸친다.
    assert_eq!(refused(&mut e, merge(main_t(), rng(0, 0, 1, 1))), ErrorCode::CellsNotRect);
    // 가로 합친 칸 (0,2)–(0,3)을 반만 걸친다.
    assert_eq!(refused(&mut e, merge(main_t(), rng(0, 1, 1, 2))), ErrorCode::CellsNotRect);
}

#[test]
fn merge_single_cell_is_bad_args() {
    let mut e = DocEngine::open(&table_fixture2(false)).unwrap();
    assert_eq!(refused(&mut e, merge(main_t(), rng(0, 0, 0, 0))), ErrorCode::BadArgs);
    // 이미 합친 칸 하나를 꼭 맞게 고른 것도 한 칸이다.
    assert_eq!(refused(&mut e, merge(main_t(), rng(1, 0, 2, 0))), ErrorCode::BadArgs);
    // 표 밖 범위는 표 자리 검사(BAD_POSITION).
    assert_eq!(refused(&mut e, merge(main_t(), rng(0, 0, 4, 1))), ErrorCode::BadPosition);
}

#[test]
fn unmerge_restores_grid() {
    let mut e = DocEngine::open(&table_fixture2(false)).unwrap();
    // 세로 합친 칸 풀기.
    let r = apply1(&mut e, split(main_t(), 1, 0, None));
    let t = table(e.core_for_test(), &main_t());
    assert_eq!((t.row_count, t.col_count, t.cells.len()), (4, 4, 15));
    let (a, b) = (&t.cells[idx_at(t, 1, 0)], &t.cells[idx_at(t, 2, 0)]);
    assert_eq!((a.row, a.row_span, a.col_span), (1, 1, 1));
    assert_eq!((b.row, b.row_span, b.col_span), (2, 1, 1));
    assert_eq!(a.paragraphs[0].text, "칸10");
    assert!(b.paragraphs.iter().all(|p| p.text.is_empty()), "새 칸은 비었다");
    assert_eq!(r.cells, Some(CellSel { table: main_t(), range: rng(1, 0, 2, 0) }));
    assert_eq!(r.caret.pos, start_of(&main_t(), idx_at(t, 1, 0)));
    // 가로 합친 칸은 그 칸이 덮는 아무 격자 점으로도 가리킬 수 있다.
    let r = apply1(&mut e, split(main_t(), 0, 3, None));
    let t = table(e.core_for_test(), &main_t());
    assert_eq!(t.cells.len(), 16);
    assert!(t.cells.iter().all(|c| c.row_span == 1 && c.col_span == 1));
    assert_eq!(r.cells.map(|s| s.range), Some(rng(0, 2, 0, 3)));
    assert_eq!(walk(&reopen(&e, false)), walk(e.core_for_test()));
    // 합치지 않은 칸 풀기는 BAD_ARGS.
    assert_eq!(refused(&mut e, split(main_t(), 0, 0, None)), ErrorCode::BadArgs);
}

#[test]
fn split_plain_cell_into_2x1() {
    // merge_first = false: 보통 칸 (3,1)을 2줄로 나누면 표에 줄이 하나 늘고, 그 줄의 다른 칸은 두 줄을 덮는다(고정).
    let mut e = DocEngine::open(&table_fixture2(false)).unwrap();
    let w0 = table(e.core_for_test(), &main_t()).cells[idx_at(table(e.core_for_test(), &main_t()), 3, 1)].width;
    let r = apply1(&mut e, split(main_t(), 3, 1, Some([2, 1])));
    let t = table(e.core_for_test(), &main_t());
    assert_eq!((t.row_count, t.col_count), (5, 4));
    let (a, b) = (&t.cells[idx_at(t, 3, 1)], &t.cells[idx_at(t, 4, 1)]);
    assert_ne!(idx_at(t, 3, 1), idx_at(t, 4, 1));
    assert_eq!((a.row, a.row_span, a.width, a.paragraphs[0].text.as_str()), (3, 1, w0, "칸31"));
    assert_eq!((b.row, b.row_span, b.width), (4, 1, w0));
    for c in [0, 2, 3] {
        let x = &t.cells[idx_at(t, 3, c)];
        assert_eq!((x.row, x.row_span), (3, 2), "칸 (3,{c})는 두 줄을 덮는다");
    }
    assert_eq!(r.cells, Some(CellSel { table: main_t(), range: rng(3, 1, 4, 1) }));
    assert_eq!(r.caret.pos, start_of(&main_t(), idx_at(t, 3, 1)));
    assert_eq!(walk(&reopen(&e, false)), walk(e.core_for_test()));
}

#[test]
fn split_merged_cell_into_counts() {
    // 2×2 합친 칸을 [2,2]로 나누면 그 자리에 칸 넷(표 크기 그대로).
    let mut e = DocEngine::open(&table_fixture2(false)).unwrap();
    apply1(&mut e, merge(main_t(), rng(2, 1, 3, 2)));
    let r = apply1(&mut e, split(main_t(), 2, 1, Some([2, 2])));
    let t = table(e.core_for_test(), &main_t());
    assert_eq!((t.row_count, t.col_count, t.cells.len()), (4, 4, 14));
    let four: Vec<usize> = [(2, 1), (2, 2), (3, 1), (3, 2)].iter().map(|&(r, c)| idx_at(t, r, c)).collect();
    let mut uniq = four.clone();
    uniq.sort_unstable();
    uniq.dedup();
    assert_eq!(uniq.len(), 4, "칸 넷");
    assert!(four.iter().all(|&i| t.cells[i].row_span == 1 && t.cells[i].col_span == 1));
    assert_eq!(r.cells.map(|s| s.range), Some(rng(2, 1, 3, 2)));
    // 합친 칸 [3,1]: 칸이 더 넓어지지 않고 줄만 늘어난다(합친 줄 2 → 3).
    let mut e = DocEngine::open(&table_fixture2(false)).unwrap();
    let r = apply1(&mut e, split(main_t(), 1, 0, Some([3, 1])));
    let t = table(e.core_for_test(), &main_t());
    assert_eq!((t.row_count, t.col_count), (5, 4));
    assert_eq!(r.cells.map(|s| s.range), Some(rng(1, 0, 3, 0)));
    assert_eq!(walk(&reopen(&e, false)), walk(e.core_for_test()));
}

#[test]
fn split_too_narrow() {
    let mut e = DocEngine::open(&table_fixture2(false)).unwrap();
    assert_eq!(refused(&mut e, split(main_t(), 0, 0, Some([1, 10]))), ErrorCode::TableTooNarrow);
    // 안쪽 표 칸은 더 좁다.
    assert_eq!(refused(&mut e, split(inner_t(), 0, 0, Some([1, 4]))), ErrorCode::TableTooNarrow);
}

#[test]
fn split_args_checked() {
    let mut e = DocEngine::open(&table_fixture2(false)).unwrap();
    for into in [[0, 1], [1, 0], [1, 1], [11, 1], [1, 11]] {
        assert_eq!(refused(&mut e, split(main_t(), 0, 0, Some(into))), ErrorCode::BadArgs, "{into:?}");
    }
    assert_eq!(refused(&mut e, split(main_t(), 4, 0, Some([2, 1]))), ErrorCode::BadPosition);
}

#[test]
fn nested_merge_split() {
    let mut e = DocEngine::open(&table_fixture2(false)).unwrap();
    let outer0 = cells_of(table(e.core_for_test(), &main_t())).len();
    let r = apply1(&mut e, merge(inner_t(), rng(0, 0, 0, 1)));
    let t = table(e.core_for_test(), &inner_t());
    assert_eq!(t.cells.len(), 3);
    assert_eq!((t.cells[0].col_span, t.cells[0].paragraphs.len()), (2, 2));
    assert_eq!(r.cells, Some(CellSel { table: inner_t(), range: rng(0, 0, 0, 1) }));
    assert_eq!(r.caret.pos, start_of(&inner_t(), 0));
    assert_eq!(cells_of(table(e.core_for_test(), &main_t())).len(), outer0, "바깥 표 칸 수 그대로");
    assert_eq!(walk(&reopen(&e, false)), walk(e.core_for_test()));
    apply1(&mut e, split(inner_t(), 0, 0, None));
    assert_eq!(table(e.core_for_test(), &inner_t()).cells.len(), 4);
    apply1(&mut e, split(inner_t(), 1, 1, Some([2, 1])));
    let t = table(e.core_for_test(), &inner_t());
    assert_eq!((t.row_count, t.col_count, t.cells.len()), (3, 2, 5));
    assert_eq!(walk(&reopen(&e, false)), walk(e.core_for_test()));
}

fn merge_split_cmds() -> Vec<EditCmd> {
    vec![
        merge(main_t(), rng(2, 1, 3, 2)),
        split(main_t(), 1, 0, None),
        split(main_t(), 3, 1, Some([2, 1])),
        split(main_t(), 0, 0, Some([1, 2])),
        merge(inner_t(), rng(0, 0, 1, 1)),
    ]
}

#[test]
fn merge_split_undo_bytes() {
    for hwpx in [false, true] {
        for cmd in merge_split_cmds() {
            let mut e = DocEngine::open(&table_fixture2(hwpx)).unwrap();
            let b0 = export(&e, hwpx);
            let w0 = walk(e.core_for_test());
            apply1(&mut e, cmd.clone());
            // 합치기·나누기는 DocInfo도 문단 수도 바꾸지 않아 조각으로 되돌린다.
            assert_eq!(e.last_applied_for_test()[0].undo, UndoView::Fragment { section: 0 }, "hwpx={hwpx} {cmd:?}");
            e.undo(10).unwrap().expect("되돌림");
            assert_eq!(walk(e.core_for_test()), w0, "hwpx={hwpx} {cmd:?}");
            assert!(export(&e, hwpx) == b0, "되돌린 뒤 바이트가 처음과 같다: hwpx={hwpx} {cmd:?}");
            // 다시 하기는 명령을 다시 실행한다.
            e.redo(20).unwrap().expect("다시 함");
            assert_ne!(walk(e.core_for_test()), w0, "hwpx={hwpx} {cmd:?}");
        }
    }
}

#[test]
fn hwpx_merge_split() {
    for cmd in merge_split_cmds() {
        let mut e = DocEngine::open(&table_fixture2(true)).unwrap();
        apply1(&mut e, cmd.clone());
        assert_eq!(walk(&reopen(&e, true)), walk(e.core_for_test()), "{cmd:?}");
    }
    let mut e = DocEngine::open(&table_fixture2(true)).unwrap();
    assert_eq!(refused(&mut e, merge(main_t(), rng(0, 0, 1, 1))), ErrorCode::CellsNotRect);
    assert_eq!(refused(&mut e, split(main_t(), 0, 0, Some([1, 10]))), ErrorCode::TableTooNarrow);
}

// ---- 저장: 합치기·나누기 뒤 제품 저장 길은 거절하거나, 저장했다면 다시 열었을 때 R1과 같은 표다 ----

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

/// 표 저장(T9): 합치기·나누기 뒤 hwp·hwpx 모두 저장되고 다시 연 표가 R1과 같다. 줄을 통째로 합쳐 숨은 줄이 생긴
/// hwpx 표(칸 안 2×2를 칸 하나로)만 줄 투영으로 같다(`preserve::project_rows`, `tests/table_save.rs`
/// `hidden_row_grid_saved_as_projection`).
#[test]
fn save_after_merge_split_equals_r1() {
    use bitgeul_core::preserve::{project_rows, table_walk};
    let projected = |c: &DocumentCore| table_walk(c).iter().map(project_rows).collect::<Vec<_>>();
    for hwpx in [false, true] {
        for cmd in merge_split_cmds() {
            let mut e = save_engine(hwpx);
            apply1(&mut e, cmd.clone());
            let out = saved(&mut e).unwrap_or_else(|why| panic!("hwpx={hwpx} {cmd:?}: 저장 거절 {why}"));
            let d = DocumentCore::from_bytes(&out).expect("다시 열기");
            let r1 = DocumentCore::from_bytes(&export(&e, hwpx)).expect("R1 다시 열기");
            assert_eq!(projected(&d), projected(&r1), "hwpx={hwpx} {cmd:?}: 저장한 표가 R1과 같다(줄 투영)");
            let hidden = projected(&r1) != table_walk(&r1);
            assert_eq!(hidden, cmd == merge(inner_t(), rng(0, 0, 1, 1)), "{cmd:?}: 숨은 줄은 칸 안 통째 합치기만");
            if !hidden || !hwpx {
                assert_eq!(walk(&d), walk(&r1), "hwpx={hwpx} {cmd:?}: 저장한 표가 R1과 같다");
            }
        }
    }
}
