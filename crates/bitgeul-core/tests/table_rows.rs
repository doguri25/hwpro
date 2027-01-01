//! 표 명령 규약(M3e T2): 직렬화 왕복, 혼자 오기, 새 표 크기, 오류 코드 수, 결과의 `cells` 키.
//! 줄·칸 넣기·지우기와 표 명령의 틀(되돌리기·잠금·지도·결과 커서, M3e T3)은 아래 "T3" 절.
//! `cargo test -p bitgeul-core --all-features --test table_rows`
#![cfg(feature = "testkit")]

use bitgeul_core::engine::DocEngine;
use bitgeul_core::protocol::{
    BorderKind, CellAlign, CellPad, CellAt, CellRange, EditCmd, EqualAxis, ErrorCode, PicRef, TextPos, TablePlacement, TableRef,
};
use bitgeul_core::testkit::{edit_fixture, EditFixture};
use serde_json::json;

fn body(para: u32, offset: u32) -> TextPos {
    TextPos { section: 0, para, offset, cell: Vec::new() }
}

fn tref() -> TableRef {
    PicRef { section: 0, para: 1, cell: Vec::new(), control: 0 }
}

fn range() -> CellRange {
    CellRange { top: 0, left: 1, bottom: 1, right: 2 }
}

fn all_table_cmds() -> Vec<EditCmd> {
    vec![
        EditCmd::TableInsertRow { table: tref(), row: 1, below: true },
        EditCmd::TableInsertCol { table: tref(), col: 0, right: false },
        EditCmd::TableDeleteRows { table: tref(), top: 1, bottom: 2 },
        EditCmd::TableDeleteCols { table: tref(), left: 0, right: 0 },
        EditCmd::TableMerge { table: tref(), range: range() },
        EditCmd::TableSplit { table: tref(), at: CellAt { row: 0, col: 1 }, into: None },
        EditCmd::TableSplit { table: tref(), at: CellAt { row: 0, col: 1 }, into: Some([2, 1]) },
        EditCmd::TableMoveLine { table: tref(), line: 2, delta: -750 },
        EditCmd::TableFill { table: tref(), range: range(), color: Some("#fff2cc".into()) },
        EditCmd::TableFill { table: tref(), range: range(), color: None },
        EditCmd::TableBorder { table: tref(), range: range(), kind: BorderKind::All, line: None },
        EditCmd::TableAlign { table: tref(), range: range(), align: CellAlign::Middle },
        EditCmd::TablePad { table: tref(), range: range(), pad: CellPad { left: Some(850), ..CellPad::default() } },
        EditCmd::TableTitle { table: tref(), rows: 1 },
        EditCmd::TableRowHeight { table: tref(), top: 1, bottom: 2, height: 2835 },
        EditCmd::TableEqualize { table: tref(), range: range(), axis: EqualAxis::Width },
        EditCmd::TableCreate { at: body(2, 0), rows: 3, cols: 4 },
        EditCmd::TableDelete { table: tref() },
        EditCmd::TablePaste { table: tref(), range: range(), clip: 3, cells: None },
        EditCmd::TablePasteNew { at: body(2, 0), clip: 3, cells: None },
        EditCmd::TableSet { table: tref(), width: Some(30_000), height: None, dx: -750, dy: 0, placement: Some(TablePlacement::Block) },
        EditCmd::TableMove { table: tref(), para: 4, after: true },
    ]
}

fn err_code(e: &mut DocEngine, cmds: &[EditCmd]) -> ErrorCode {
    e.apply(cmds, 0).expect_err("거절돼야 함").code
}

#[test]
fn table_cmds_roundtrip_json() {
    let cmds = all_table_cmds();
    let v = serde_json::to_value(&cmds).unwrap();
    let back: Vec<EditCmd> = serde_json::from_value(v.clone()).unwrap();
    assert_eq!(back, cmds);
    // 스무 변형이 모두 있다.
    let mut kinds: Vec<&str> = v.as_array().unwrap().iter().map(|c| c["kind"].as_str().unwrap()).collect();
    kinds.sort_unstable();
    kinds.dedup();
    assert_eq!(kinds.len(), 20, "{kinds:?}");
    // 이름·모양은 규약 그대로.
    assert_eq!(v[0], json!({"kind":"TableInsertRow","table":{"section":0,"para":1,"cell":[],"control":0},"row":1,"below":true}));
    assert_eq!(v[5]["into"], json!(null));
    assert_eq!(v[6]["into"], json!([2, 1]));
    // 태그가 "kind"라서 `TableBorder.kind` 필드는 JSON 열쇠를 "border"로 쓴다(겹치면 직렬화가 깨진다).
    assert_eq!(
        v[10],
        json!({"kind":"TableBorder","table":{"section":0,"para":1,"cell":[],"control":0},"range":{"top":0,"left":1,"bottom":1,"right":2},"border":"all"})
    );
    assert_eq!(serde_json::to_value(BorderKind::All).unwrap(), "all");
    assert_eq!(serde_json::to_value(BorderKind::Outside).unwrap(), "outside");
    assert_eq!(serde_json::to_value(BorderKind::None).unwrap(), "none");
    assert_eq!(v[9]["color"], json!(null));
    assert_eq!(v[7], json!({"kind":"TableMoveLine","table":{"section":0,"para":1,"cell":[],"control":0},"line":2,"delta":-750}));
}

#[test]
fn table_cmd_must_be_alone() {
    let mut e = DocEngine::open(&edit_fixture(EditFixture::Table)).unwrap();
    let ins = EditCmd::InsertText { at: body(0, 0), text: "가".into() };
    let del = EditCmd::TableDelete { table: tref() };
    assert_eq!(err_code(&mut e, &[del.clone(), ins.clone()]), ErrorCode::BadArgs);
    assert_eq!(err_code(&mut e, &[ins, del.clone()]), ErrorCode::BadArgs);
    assert_eq!(err_code(&mut e, &[del.clone(), del]), ErrorCode::BadArgs);
}

#[test]
fn range_order_checked() {
    let mut e = DocEngine::open(&edit_fixture(EditFixture::Table)).unwrap();
    let bad = CellRange { top: 2, left: 0, bottom: 1, right: 0 };
    assert_eq!(err_code(&mut e, &[EditCmd::TableMerge { table: tref(), range: bad }]), ErrorCode::BadArgs);
    assert_eq!(err_code(&mut e, &[EditCmd::TableDeleteRows { table: tref(), top: 2, bottom: 1 }]), ErrorCode::BadArgs);
    assert_eq!(err_code(&mut e, &[EditCmd::TableDeleteCols { table: tref(), left: 3, right: 1 }]), ErrorCode::BadArgs);
}

#[test]
fn create_size_checked() {
    let mut e = DocEngine::open(&edit_fixture(EditFixture::Table)).unwrap();
    let create = |rows, cols| EditCmd::TableCreate { at: body(0, 0), rows, cols };
    for (r, c) in [(0, 3), (201, 1), (3, 21), (3, 0)] {
        assert_eq!(err_code(&mut e, &[create(r, c)]), ErrorCode::TableSize, "{r}x{c}");
    }
    // 크기가 맞는 것은 만들어진다(M3e T7. T2 때는 자리에서 BAD_ARGS "아직"이었다).
    for (r, c) in [(1, 1), (200, 20)] {
        let mut e = DocEngine::open(&edit_fixture(EditFixture::Table)).unwrap();
        e.apply(&[create(r, c)], 0).unwrap_or_else(|err| panic!("{r}x{c}: {err:?}"));
    }
}

#[test]
fn error_codes_are_38() {
    // M3g가 뒤에 둘을 더해 40개, 첫 바퀴 P0이 스물하나를 더해 61개, 첫 바퀴 D3이 둘(AI_STALE, AI_CANCELLED)을 더해
    // 63개, 첫 바퀴 E2가 하나(MODEL_UNAVAILABLE)를 더해 64개, 첫 바퀴 E3이 둘(NO_TRANSCRIPT, AI_BUSY)을 더해 66개,
    // 첫 바퀴 S2가 하나(NAME_TAKEN)를 더해 67개, 두 번째 바퀴 N5가 하나(ZONE_UNSUPPORTED)를 더해 68개, 자동 업데이트(U2)가
    // 여섯을 더해 74개, 녹음(Q1)이 하나(MIC_DENIED)를 더해 75개, 마크다운(W2)이
    // 하나(MD_BLOCK_KIND)를 더해 76개, 맥 앱 옮기기가 하나(UPDATE_MOVE_DENIED)를 더해 77개, 글상자가 하나(BOX_TOO_TIGHT)를 더해 78개, 사본 저장이 하나(SAVE_REFUSED)를 더해 79개,
    // AI 사용 한도가 하나(AI_LIMIT)를 더해 80개, AI에 보낼 양이 하나(AI_TOO_LONG)를 더해 81개, 인쇄 시간 제한이 둘(PRINTER_SILENT, PRINT_UNSURE)을 더해 83개, 문서마다 AI 끄기가 셋(AI_OFF, AI_OFF_FULL, AI_OFF_UNREAD)을 더해 86개,
    // 다른 형식으로 저장이 둘(CONVERT_FAILED, CONVERT_STALE)을 더해 88개, 마크다운의 그림이 하나(MD_PICTURE_UNSAVED)를 더해 89개, 차례가 둘(NO_HEADINGS, NO_TOC)을
    // 더해 91개, 파일 창이 하나(NO_FILE_PANEL)를 더해 92개가 됐다.
    // 표 코드 여섯은 그대로 32..38 자리다.
    assert_eq!(ErrorCode::ALL.len(), 92);
    assert_eq!(
        &ErrorCode::ALL[32..38],
        [
            ErrorCode::CellsNotRect,
            ErrorCode::LastRow,
            ErrorCode::LastCol,
            ErrorCode::TableSize,
            ErrorCode::TableTooNarrow,
            ErrorCode::SideEffectLocked,
        ]
    );
    for (code, name) in [
        (ErrorCode::CellsNotRect, "CELLS_NOT_RECT"),
        (ErrorCode::LastRow, "LAST_ROW"),
        (ErrorCode::LastCol, "LAST_COL"),
        (ErrorCode::TableSize, "TABLE_SIZE"),
        (ErrorCode::TableTooNarrow, "TABLE_TOO_NARROW"),
        (ErrorCode::SideEffectLocked, "SIDE_EFFECT_LOCKED"),
    ] {
        assert_eq!(serde_json::to_value(code).unwrap(), name);
    }
}

#[test]
fn edit_result_has_cells_key() {
    let mut e = DocEngine::open(&edit_fixture(EditFixture::Table)).unwrap();
    let r = e.apply(&[EditCmd::InsertText { at: body(0, 0), text: "가".into() }], 0).unwrap();
    assert!(r.cells.is_none());
    let v = serde_json::to_value(&r).unwrap();
    assert!(v.as_object().unwrap().contains_key("cells"));
    assert_eq!(v["cells"], json!(null));
}

#[test]
fn doc_tables_command_shape_and_limits() {
    use bitgeul_core::commands::{dispatch, Core};
    use bitgeul_core::protocol::{DocTables, TABLES_PAGES_MAX};
    use bitgeul_core::testkit::hwp_fixture;
    use std::time::Duration;

    let dir = std::env::temp_dir().join(format!("bitgeul-table-query-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("t.hwp"), hwp_fixture(1)).unwrap();
    let core = Core::with_fixture_root(dir.clone());
    let sum = dispatch(&core, "doc_open_path", json!({ "path": "t.hwp" })).unwrap();
    let id = sum["docId"].as_str().unwrap().to_string();
    core.docs.wait_settled(&id, Duration::from_secs(20)).unwrap();

    let nine: Vec<u32> = (0..=TABLES_PAGES_MAX as u32).collect();
    let e = dispatch(&core, "doc_tables", json!({ "docId": id, "pages": nine })).unwrap_err();
    assert_eq!(e.code, ErrorCode::BadArgs);
    let v = dispatch(&core, "doc_tables", json!({ "docId": id, "pages": [0, 7, 0] })).unwrap();
    let t: DocTables = serde_json::from_value(v).unwrap();
    assert_eq!(t.doc_id, id);
    let pages: Vec<u32> = t.pages.iter().map(|p| p.page).collect();
    assert_eq!(pages, vec![0, 7], "같은 쪽은 한 번만, 없는 쪽은 빈 목록");
    assert!(t.pages.iter().all(|p| p.tables.is_empty()));
    let none = dispatch(&core, "doc_tables", json!({ "docId": "없음", "pages": [0] })).unwrap_err();
    assert_eq!(none.code, ErrorCode::UnknownDoc);
    core.docs.close(&id).unwrap();
    let _ = std::fs::remove_dir_all(&dir);
}

// ==== T3: 줄·칸 넣기·지우기와 표 명령의 틀 ====

use bitgeul_core::engine::history::snapshot_cap;
use bitgeul_core::engine::journal::ListKey;
use bitgeul_core::engine::UndoView;
use bitgeul_core::protocol::{CellStep, EditResult};
use bitgeul_core::testkit::{
    big_table_fixture, locked_table_fixture, table_fixture2, TABLE2_FIRST_CONTROL, TABLE2_MAIN_PARA,
};
use rhwp::model::control::Control;
use rhwp::model::paragraph::Paragraph;
use rhwp::model::table::Table;
use rhwp::DocumentCore;

fn t_at(para: u32, control: u32) -> TableRef {
    PicRef { section: 0, para, cell: Vec::new(), control }
}

/// `table_fixture2`의 큰 표(문단 2).
fn main_t() -> TableRef {
    t_at(TABLE2_MAIN_PARA, 0)
}

/// `table_fixture2`의 안쪽 표(큰 표 칸 13의 칸 문단 1).
fn inner_t() -> TableRef {
    PicRef { section: 0, para: TABLE2_MAIN_PARA, cell: vec![CellStep { control: 0, cell: 13, para: 1 }], control: 0 }
}

/// `table_fixture2`의 끝 표(문단 4).
fn last_t() -> TableRef {
    t_at(4, 0)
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

/// 칸 지문: (줄, 칸, 합친 줄, 합친 칸, 너비, 테두리 id, 칸 문단 글).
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

/// 구역 0의 모든 표(칸 안 표 포함)를 만나는 차례로: (길, 줄 수, 칸 수, 칸 지문).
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

/// 격자 점 (r, c)를 덮는 칸 순번.
fn idx_at(t: &Table, r: u16, c: u16) -> usize {
    t.cells
        .iter()
        .position(|x| x.row <= r && r < x.row + x.row_span && x.col <= c && c < x.col + x.col_span)
        .expect("격자 칸")
}

fn first_text(t: &Table, r: u16, c: u16) -> String {
    t.cells[idx_at(t, r, c)].paragraphs[0].text.clone()
}

/// 칸 (r, c)의 첫 자리.
fn start_of(tr: &TableRef, idx: usize) -> TextPos {
    let mut cell = tr.cell.clone();
    cell.push(CellStep { control: tr.control, cell: idx as u32, para: 0 });
    TextPos { section: tr.section, para: tr.para, offset: 0, cell }
}

/// 칸 넣기 뒤 너비 맞추기(M3e T5)가 일어나지 않게 큰 표를 좁힌다. 칸 1을 8000 HU 좁히고(금 2), 마지막 금을
/// 2000 HU 왼쪽으로 옮긴다. 그러면 칸 1 너비의 새 칸을 넣어도 표가 놓일 자리 안에 든다.
fn make_room(e: &mut DocEngine) {
    apply1(e, EditCmd::TableMoveLine { table: main_t(), line: 2, delta: -8000 });
    apply1(e, EditCmd::TableMoveLine { table: main_t(), line: 4, delta: -2000 });
}

fn row_cmds() -> Vec<EditCmd> {
    vec![
        EditCmd::TableInsertRow { table: main_t(), row: 1, below: true },
        EditCmd::TableDeleteRows { table: main_t(), top: 3, bottom: 3 },
        EditCmd::TableInsertCol { table: main_t(), col: 1, right: true },
        EditCmd::TableDeleteCols { table: main_t(), left: 1, right: 1 },
    ]
}

#[test]
fn insert_row_below_and_reopen() {
    let mut e = DocEngine::open(&table_fixture2(false)).unwrap();
    let r = apply1(&mut e, EditCmd::TableInsertRow { table: main_t(), row: 1, below: true });
    let t = table(e.core_for_test(), &main_t());
    assert_eq!((t.row_count, t.col_count), (5, 4));
    // 새 줄(2)에 왼쪽 위가 있는 칸은 글이 비었다(칸 0은 세로 합친 칸이 덮는다).
    let fresh: Vec<CellSum> = cells_of(t).into_iter().filter(|c| c.0 == 2).collect();
    assert_eq!(fresh.len(), 3);
    assert!(fresh.iter().all(|c| c.6.iter().all(String::is_empty)), "{fresh:?}");
    // 다시 열어도 같은 표.
    assert_eq!(walk(&reopen(&e, false)), walk(e.core_for_test()));
    // 커서: 새 줄의 칸 0을 덮는 칸 첫 자리.
    assert_eq!(r.caret.pos, start_of(&main_t(), idx_at(t, 2, 0)));
    assert!(r.cells.is_none());
}

#[test]
fn insert_col_right_keeps_other_cells() {
    let mut e = DocEngine::open(&table_fixture2(false)).unwrap();
    make_room(&mut e);
    let before = cells_of(table(e.core_for_test(), &main_t()));
    let r = apply1(&mut e, EditCmd::TableInsertCol { table: main_t(), col: 1, right: true });
    let t = table(e.core_for_test(), &main_t());
    assert_eq!((t.row_count, t.col_count), (4, 5));
    // 원래 칸(글로 찾는다)의 너비·테두리 값은 그대로다. 새 칸만 더해졌다.
    let after = cells_of(t);
    for (.., w, bf, texts) in &before {
        let found = after.iter().find(|c| &c.6 == texts).expect("원래 칸");
        assert_eq!((found.4, found.5), (*w, *bf), "{texts:?}");
    }
    assert_eq!(after.len(), before.len() + 4);
    assert!(after.iter().filter(|c| c.1 == 2).all(|c| c.6.iter().all(String::is_empty)), "새 칸 2는 비었다");
    assert_eq!(walk(&reopen(&e, false)), walk(e.core_for_test()));
    assert_eq!(r.caret.pos, start_of(&main_t(), idx_at(t, 0, 2)));
}

#[test]
fn insert_row_inside_vertical_merge() {
    // 세로 합친 칸 (1,0)–(2,0)의 가운데(줄 1 아래)에 넣으면 합친 칸이 늘어난다(한컴 확인 항목).
    let mut e = DocEngine::open(&table_fixture2(false)).unwrap();
    apply1(&mut e, EditCmd::TableInsertRow { table: main_t(), row: 1, below: true });
    let t = table(e.core_for_test(), &main_t());
    let merged = &t.cells[idx_at(t, 1, 0)];
    assert_eq!((merged.row, merged.row_span, merged.paragraphs[0].text.as_str()), (1, 3, "칸10"));
    assert_eq!(idx_at(t, 3, 0), idx_at(t, 1, 0));
}

#[test]
fn delete_anchor_row_of_merge() {
    // 세로 합친 칸 (1,0)–(2,0)의 첫 줄을 지운다. 결과를 고정한다(합친 칸은 남은 줄 하나로 줄고 글은 남는다).
    let mut e = DocEngine::open(&table_fixture2(false)).unwrap();
    apply1(&mut e, EditCmd::TableDeleteRows { table: main_t(), top: 1, bottom: 1 });
    let t = table(e.core_for_test(), &main_t());
    assert_eq!((t.row_count, t.col_count), (3, 4));
    let c = &t.cells[idx_at(t, 1, 0)];
    assert_eq!((c.row, c.row_span), (1, 1));
    let texts: Vec<&str> = c.paragraphs.iter().map(|p| p.text.as_str()).collect();
    assert_eq!(texts, ANCHOR_ROW_DELETED_TEXT, "합친 칸 첫 줄을 지운 뒤 남은 칸의 글(고정)");
    assert_eq!(first_text(t, 1, 1), "칸21");
    assert_eq!(walk(&reopen(&e, false)), walk(e.core_for_test()));
}

/// `delete_anchor_row_of_merge`의 고정 결과: 남은 칸의 칸 문단 글.
const ANCHOR_ROW_DELETED_TEXT: &[&str] = &["칸10"];

#[test]
fn delete_cols_through_horizontal_merge() {
    let mut e = DocEngine::open(&table_fixture2(false)).unwrap();
    apply1(&mut e, EditCmd::TableDeleteCols { table: main_t(), left: 3, right: 3 });
    let t = table(e.core_for_test(), &main_t());
    assert_eq!((t.row_count, t.col_count), (4, 3));
    let c = &t.cells[idx_at(t, 0, 2)];
    assert_eq!((c.col, c.col_span, c.paragraphs[0].text.as_str()), (2, 1, "칸02"));
    assert_eq!(walk(&reopen(&e, false)), walk(e.core_for_test()));
}

#[test]
fn delete_rows_range_bottom_up() {
    let mut e = DocEngine::open(&table_fixture2(false)).unwrap();
    let r = apply1(&mut e, EditCmd::TableDeleteRows { table: main_t(), top: 1, bottom: 2 });
    let t = table(e.core_for_test(), &main_t());
    assert_eq!((t.row_count, t.col_count), (2, 4));
    let row = |r: u16| (0..4).map(|c| first_text(t, r, c)).collect::<Vec<_>>();
    assert_eq!(row(0), ["칸00", "칸01", "칸02", "칸02"]);
    assert_eq!(row(1), ["칸30", "칸31", "칸32", "칸33"]);
    // 다음 줄(옛 줄 3, 지금 줄 1)의 칸 0.
    assert_eq!(r.caret.pos, start_of(&main_t(), idx_at(t, 1, 0)));
    assert_eq!(walk(&reopen(&e, false)), walk(e.core_for_test()));
}

#[test]
fn delete_all_rows_is_last_row() {
    let mut e = DocEngine::open(&table_fixture2(false)).unwrap();
    let rev = e.revision();
    let err = e.apply(&[EditCmd::TableDeleteRows { table: main_t(), top: 0, bottom: 3 }], 0).unwrap_err();
    assert_eq!(err.code, ErrorCode::LastRow);
    assert_eq!(e.revision(), rev);
    assert_eq!(table(e.core_for_test(), &main_t()).row_count, 4);
    assert_eq!(e.undo(0).unwrap(), None, "기록 없음");
}

#[test]
fn delete_all_cols_is_last_col() {
    let mut e = DocEngine::open(&table_fixture2(false)).unwrap();
    let rev = e.revision();
    let err = e.apply(&[EditCmd::TableDeleteCols { table: inner_t(), left: 0, right: 1 }], 0).unwrap_err();
    assert_eq!(err.code, ErrorCode::LastCol);
    assert_eq!(e.revision(), rev);
    assert_eq!(table(e.core_for_test(), &inner_t()).col_count, 2);
}

#[test]
fn caret_after_delete_last_rows() {
    let mut e = DocEngine::open(&table_fixture2(false)).unwrap();
    // 마지막 줄을 지우면 앞 줄 같은 열(칸 0).
    let r = apply1(&mut e, EditCmd::TableDeleteRows { table: last_t(), top: 1, bottom: 1 });
    let t = table(e.core_for_test(), &last_t());
    assert_eq!(r.caret.pos, start_of(&last_t(), idx_at(t, 0, 0)));
    assert_eq!(first_text(t, 0, 0), "끝00");
    // 첫 줄을 지우면 다음 줄(지금 줄 0).
    let mut e = DocEngine::open(&table_fixture2(false)).unwrap();
    let r = apply1(&mut e, EditCmd::TableDeleteRows { table: last_t(), top: 0, bottom: 0 });
    let t = table(e.core_for_test(), &last_t());
    assert_eq!(r.caret.pos, start_of(&last_t(), idx_at(t, 0, 0)));
    assert_eq!(first_text(t, 0, 0), "끝10");
    // 마지막 칸을 지우면 앞 칸(줄 0).
    let mut e = DocEngine::open(&table_fixture2(false)).unwrap();
    let r = apply1(&mut e, EditCmd::TableDeleteCols { table: last_t(), left: 1, right: 1 });
    let t = table(e.core_for_test(), &last_t());
    assert_eq!(r.caret.pos, start_of(&last_t(), idx_at(t, 0, 0)));
}

#[test]
fn nested_row_ops_keep_outer_ids() {
    let mut e = DocEngine::open(&table_fixture2(false)).unwrap();
    let outer = |e: &DocEngine| {
        let t = table(e.core_for_test(), &main_t());
        (t.row_count, t.col_count, t.cells.iter().map(|c| (c.row, c.col, c.row_span, c.col_span, c.width)).collect::<Vec<_>>())
    };
    let before = outer(&e);
    let r = apply1(&mut e, EditCmd::TableInsertRow { table: inner_t(), row: 0, below: true });
    assert_eq!(outer(&e), before, "바깥 표 칸 번호·모양 그대로");
    let inner = table(e.core_for_test(), &inner_t());
    assert_eq!((inner.row_count, inner.col_count), (3, 2));
    assert_eq!(r.caret.pos, start_of(&inner_t(), idx_at(inner, 1, 0)));
    assert_eq!(walk(&reopen(&e, false)), walk(e.core_for_test()));
    // 지우기도 된다.
    apply1(&mut e, EditCmd::TableDeleteRows { table: inner_t(), top: 1, bottom: 1 });
    apply1(&mut e, EditCmd::TableInsertCol { table: inner_t(), col: 1, right: true });
    apply1(&mut e, EditCmd::TableDeleteCols { table: inner_t(), left: 0, right: 0 });
    assert_eq!(outer(&e), before);
    let inner = table(e.core_for_test(), &inner_t());
    assert_eq!((inner.row_count, inner.col_count), (2, 2));
}

#[test]
fn outer_row_insert_shifts_inner_ref() {
    let mut e = DocEngine::open(&table_fixture2(false)).unwrap();
    apply1(&mut e, EditCmd::TableInsertRow { table: main_t(), row: 0, below: false });
    // 바깥 줄을 넣으면 안쪽 표를 품은 칸의 순번이 밀린다. 옛 TableRef는 다른 칸을 가리켜 BAD_POSITION이다.
    let err = e.apply(&[EditCmd::TableInsertRow { table: inner_t(), row: 0, below: true }], 0).unwrap_err();
    assert_eq!(err.code, ErrorCode::BadPosition);
    // 새 순번으로 가리키면 된다.
    let t = table(e.core_for_test(), &main_t());
    let host = idx_at(t, 4, 3) as u32;
    let fresh = PicRef { cell: vec![CellStep { control: 0, cell: host, para: 1 }], ..inner_t() };
    assert_eq!(table(e.core_for_test(), &fresh).row_count, 2);
    apply1(&mut e, EditCmd::TableInsertRow { table: fresh.clone(), row: 0, below: true });
    assert_eq!(table(e.core_for_test(), &fresh).row_count, 3);
}

#[test]
fn bad_ref_is_bad_position() {
    let mut e = DocEngine::open(&table_fixture2(false)).unwrap();
    let rev = e.revision();
    let bad = [
        // 구역 정의 컨트롤(표 아님), 글 문단, 없는 문단, 없는 칸 길.
        EditCmd::TableInsertRow { table: t_at(0, 0), row: 0, below: true },
        EditCmd::TableInsertRow { table: t_at(1, 0), row: 0, below: true },
        EditCmd::TableInsertRow { table: t_at(9, 0), row: 0, below: true },
        EditCmd::TableInsertRow {
            table: PicRef { cell: vec![CellStep { control: 0, cell: 0, para: 1 }], ..main_t() },
            row: 0,
            below: true,
        },
        // 표 밖 좌표.
        EditCmd::TableInsertRow { table: main_t(), row: 4, below: true },
        EditCmd::TableInsertCol { table: main_t(), col: 4, right: false },
        EditCmd::TableDeleteRows { table: main_t(), top: 2, bottom: 4 },
        EditCmd::TableDeleteCols { table: main_t(), left: 0, right: 4 },
        EditCmd::TableMerge { table: main_t(), range: CellRange { top: 0, left: 0, bottom: 4, right: 1 } },
        EditCmd::TableSplit { table: main_t(), at: CellAt { row: 0, col: 4 }, into: None },
    ];
    for cmd in bad {
        assert_eq!(err_code(&mut e, std::slice::from_ref(&cmd)), ErrorCode::BadPosition, "{cmd:?}");
    }
    assert_eq!(e.revision(), rev);
    // 구역 첫 문단 표(컨트롤 2)는 된다.
    apply1(&mut e, EditCmd::TableInsertRow { table: t_at(0, TABLE2_FIRST_CONTROL), row: 0, below: true });
    assert_eq!(table(e.core_for_test(), &t_at(0, TABLE2_FIRST_CONTROL)).row_count, 3);
}

#[test]
fn locked_and_inner_units_reject() {
    for hwpx in [false, true] {
        let mut e = DocEngine::open(&locked_table_fixture(hwpx)).unwrap();
        let ins = |t: TableRef| EditCmd::TableInsertRow { table: t, row: 0, below: true };
        let inner_of_inner = PicRef { section: 0, para: 1, cell: vec![CellStep { control: 0, cell: 0, para: 1 }], control: 0 };
        for t in [t_at(3, 0), t_at(1, 0), inner_of_inner] {
            assert_eq!(err_code(&mut e, &[ins(t.clone())]), ErrorCode::PartLocked, "hwpx={hwpx} {t:?}");
        }
        let rev = e.revision();
        apply1(&mut e, ins(t_at(5, 0)));
        assert!(e.revision() > rev);
        assert_eq!(table(e.core_for_test(), &t_at(5, 0)).row_count, 3, "hwpx={hwpx}");
    }
}

#[test]
fn row_ops_use_fragment_and_undo_bytes() {
    for hwpx in [false, true] {
        for cmd in row_cmds() {
            let mut e = DocEngine::open(&table_fixture2(hwpx)).unwrap();
            let b0 = export(&e, hwpx);
            let w0 = walk(e.core_for_test());
            apply1(&mut e, cmd.clone());
            assert_eq!(e.last_applied_for_test()[0].undo, UndoView::Fragment { section: 0 }, "hwpx={hwpx} {cmd:?}");
            e.undo(10).unwrap().expect("되돌림");
            assert_eq!(walk(e.core_for_test()), w0, "hwpx={hwpx} {cmd:?}");
            assert!(export(&e, hwpx) == b0, "되돌린 뒤 내보낸 바이트가 처음과 같다: hwpx={hwpx} {cmd:?}");
        }
    }
}

#[test]
fn snapshot_path_when_docinfo_changes() {
    for hwpx in [false, true] {
        let mut e = DocEngine::open(&table_fixture2(hwpx)).unwrap();
        let b0 = export(&e, hwpx);
        let w0 = walk(e.core_for_test());
        let bf0 = e.core_for_test().document().doc_info.border_fills.len();
        e.grow_docinfo_on_table_cmds_for_test(1);
        apply1(&mut e, EditCmd::TableInsertRow { table: main_t(), row: 1, below: true });
        assert_eq!(e.core_for_test().document().doc_info.border_fills.len(), bf0 + 1);
        assert_eq!(e.last_applied_for_test()[0].undo, UndoView::Snapshot);
        assert_eq!(e.snapshot_ids_for_test().len(), 1);
        e.undo(10).unwrap().expect("되돌림");
        assert_eq!(e.core_for_test().document().doc_info.border_fills.len(), bf0);
        assert_eq!(walk(e.core_for_test()), w0);
        assert!(export(&e, hwpx) == b0, "사본으로 되돌린 뒤 바이트가 처음과 같다(hwpx={hwpx})");
        // 되돌린 사본은 소비됐다. 다시 하기는 명령을 다시 실행한다(이번에는 고리가 없어 조각).
        let id = e.snapshot_ids_for_test()[0];
        assert!(e.core_mut_for_test().restore_snapshot_native(id).is_err(), "사본을 버렸다");
        e.redo(20).unwrap().expect("다시 함");
        assert_eq!(table(e.core_for_test(), &main_t()).row_count, 5);
    }
}

#[test]
fn snapshot_limit_discards_oldest() {
    let mut e = DocEngine::open(&table_fixture2(false)).unwrap();
    e.set_snapshot_cap_for_test(3);
    e.grow_docinfo_on_table_cmds_for_test(4);
    let mut ids = Vec::new();
    for _ in 0..4 {
        apply1(&mut e, EditCmd::TableInsertRow { table: last_t(), row: 0, below: true });
        ids.push(*e.snapshot_ids_for_test().last().expect("사본"));
    }
    let live = e.snapshot_ids_for_test();
    assert_eq!(live, ids[1..].to_vec(), "가장 오래된 묶음이 빠진다");
    assert!(e.core_mut_for_test().restore_snapshot_native(ids[0]).is_err(), "버린 사본");
    // 남은 셋은 되돌릴 수 있다.
    for _ in 0..3 {
        e.undo(0).unwrap().expect("되돌림");
    }
    assert!(e.undo(0).unwrap().is_none());
    assert_eq!(table(e.core_for_test(), &last_t()).row_count, 3);
}

#[test]
fn snapshot_cap_follows_doc_size() {
    for (copy, cap) in [(0, 32), (8 << 20, 32), (32 << 20, 8), (80 << 20, 3), (128 << 20, 2), (400 << 20, 2)] {
        assert_eq!(snapshot_cap(copy), cap, "{copy}");
    }
}

#[test]
fn redo_reexecutes_table_cmd() {
    for cmd in row_cmds() {
        let mut e = DocEngine::open(&table_fixture2(false)).unwrap();
        let w0 = walk(e.core_for_test());
        apply1(&mut e, cmd.clone());
        let w1 = walk(e.core_for_test());
        e.undo(10).unwrap().expect("되돌림");
        assert_eq!(walk(e.core_for_test()), w0, "{cmd:?}");
        e.redo(20).unwrap().expect("다시 함");
        assert_eq!(walk(e.core_for_test()), w1, "{cmd:?}");
        e.undo(30).unwrap().expect("다시 되돌림");
        assert_eq!(walk(e.core_for_test()), w0, "{cmd:?}");
    }
}

#[test]
fn journal_touch_and_forget() {
    let mut e = DocEngine::open(&table_fixture2(false)).unwrap();
    // 칸 글을 고쳐 그 칸 목록 지도를 만든다.
    let cell = start_of(&main_t(), 0);
    apply1(&mut e, EditCmd::InsertText { at: TextPos { offset: 3, ..cell }, text: "가".into() });
    let key = ListKey { section: 0, para: TABLE2_MAIN_PARA, outer: Vec::new(), control: 0, cell: 0 };
    assert!(e.journal().cell_list(&key).is_some(), "칸 글 고침이 지도를 만든다");
    apply1(&mut e, EditCmd::TableInsertRow { table: main_t(), row: 0, below: false });
    assert!(e.journal().cell_list(&key).is_none(), "표 명령 뒤 그 문단의 칸 목록 지도는 버린다");
    assert_eq!(e.journal().section(0).map(<[_]>::len), Some(5), "구역 지도는 손댄 것(문단 수 그대로)");
    assert_eq!(e.journal().list_map(&key, 1, 1), Some(vec![Some(0)]));
    // 되돌리면 지도도 되살아난다.
    e.undo(5000).unwrap().expect("되돌림");
    assert!(e.journal().cell_list(&key).is_some());
}

#[test]
fn hwpx_same_ops() {
    for cmd in row_cmds() {
        let mut e = DocEngine::open(&table_fixture2(true)).unwrap();
        apply1(&mut e, cmd.clone());
        assert_eq!(walk(&reopen(&e, true)), walk(e.core_for_test()), "{cmd:?}");
    }
    let mut e = DocEngine::open(&table_fixture2(true)).unwrap();
    apply1(&mut e, EditCmd::TableInsertRow { table: inner_t(), row: 1, below: true });
    assert_eq!(table(e.core_for_test(), &inner_t()).row_count, 3);
    assert_eq!(walk(&reopen(&e, true)), walk(e.core_for_test()));
}

/// 줄 세로 자리: 최상위 문단마다 (첫 줄 세로 자리).
fn vpos(core: &DocumentCore) -> Vec<Option<i32>> {
    core.document().sections[0].paragraphs.iter().map(|p| p.line_segs.first().map(|l| l.vertical_pos)).collect()
}

#[test]
fn delete_row_restores_following_vpos() {
    // 줄을 넣고 지우면 뒤 문단의 저장 줄 세로 자리가 넣기 전과 같아야 한다(rhwp 지우기가 되밀지 않는 일이 있는지 본다).
    for hwpx in [false, true] {
        for (ins, del) in [
            (
                EditCmd::TableInsertRow { table: main_t(), row: 1, below: true },
                EditCmd::TableDeleteRows { table: main_t(), top: 2, bottom: 2 },
            ),
            (
                EditCmd::TableInsertRow { table: inner_t(), row: 1, below: true },
                EditCmd::TableDeleteRows { table: inner_t(), top: 2, bottom: 2 },
            ),
            (
                EditCmd::TableInsertCol { table: main_t(), col: 1, right: true },
                EditCmd::TableDeleteCols { table: main_t(), left: 2, right: 2 },
            ),
        ] {
            let mut e = DocEngine::open(&table_fixture2(hwpx)).unwrap();
            if matches!(ins, EditCmd::TableInsertCol { .. }) {
                make_room(&mut e);
            }
            let v0 = vpos(e.core_for_test());
            let w0 = walk(e.core_for_test());
            apply1(&mut e, ins.clone());
            let v1 = vpos(e.core_for_test());
            apply1(&mut e, del.clone());
            assert_eq!(walk(e.core_for_test()), w0, "hwpx={hwpx} {ins:?}");
            assert_eq!(vpos(e.core_for_test()), v0, "hwpx={hwpx} {ins:?} 넣은 뒤 {v1:?}");
        }
    }
}

#[test]
#[ignore = "측정: cargo test --test table_rows -- --ignored big_table_row_timing --nocapture"]
fn big_table_row_timing() {
    use std::time::Instant;
    for hwpx in [false, true] {
        let t0 = Instant::now();
        let mut e = DocEngine::open(&big_table_fixture(hwpx, 300)).unwrap();
        eprintln!("big table hwpx={hwpx}: 열기 {:?}", t0.elapsed());
        // 첫 고침이 만드는 병합 기준(R0')은 표 명령 시간이 아니므로 먼저 만든다.
        let tb = Instant::now();
        e.ensure_base_for_test().expect("기준");
        eprintln!("big table hwpx={hwpx}: 기준 만들기 {:?}", tb.elapsed());
        let t = t_at(1, 0);
        let t1 = Instant::now();
        apply1(&mut e, EditCmd::TableInsertRow { table: t.clone(), row: 150, below: true });
        eprintln!("big table hwpx={hwpx}: 줄 넣기 {:?}", t1.elapsed());
        let t2 = Instant::now();
        apply1(&mut e, EditCmd::TableDeleteRows { table: t.clone(), top: 151, bottom: 151 });
        eprintln!("big table hwpx={hwpx}: 줄 지우기 {:?}", t2.elapsed());
        let t3 = Instant::now();
        e.undo(10).unwrap().expect("되돌림");
        eprintln!("big table hwpx={hwpx}: 되돌리기 {:?}", t3.elapsed());
    }
}

// ---- 저장(T3 검토): 표 명령을 되돌린 뒤 제품 저장 길이 명령 전과 같은 바이트를 낸다 ----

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
fn undo_then_save_matches_untouched_save() {
    for hwpx in [false, true] {
        let want = saved(&mut save_engine(hwpx)).expect("손대지 않은 저장");
        for snapshot in [false, true] {
            let mut e = save_engine(hwpx);
            if snapshot {
                e.grow_docinfo_on_table_cmds_for_test(1);
            }
            apply1(&mut e, EditCmd::TableInsertRow { table: main_t(), row: 1, below: true });
            e.undo(10).unwrap().expect("되돌림");
            let got = saved(&mut e).expect("되돌린 뒤 저장");
            assert!(got == want, "hwpx={hwpx} snapshot={snapshot}: 되돌린 뒤 저장 바이트가 명령 전과 같다");
        }
    }
}

/// 표 저장(T9): 줄·칸 명령 뒤 제품 저장 길은 hwp·hwpx 모두 저장되고, 다시 열었을 때 R1과 같은 표다.
#[test]
fn save_after_row_ops_equals_r1() {
    for hwpx in [false, true] {
        for cmd in row_cmds() {
            let mut e = save_engine(hwpx);
            apply1(&mut e, cmd.clone());
            let out = saved(&mut e).unwrap_or_else(|w| panic!("hwpx={hwpx} {cmd:?}: 저장 거절 {w}"));
            let d = DocumentCore::from_bytes(&out).expect("다시 열기");
            let r1 = DocumentCore::from_bytes(&export(&e, hwpx)).expect("R1 다시 열기");
            assert_eq!(walk(&d), walk(&r1), "hwpx={hwpx} {cmd:?}: 저장한 표가 R1과 같다");
        }
    }
}
