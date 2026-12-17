//! 표 명령 규약(M3e T2): 직렬화 왕복, 혼자 오기, 새 표 크기, 오류 코드 수, 결과의 `cells` 키.
//! 줄·칸 넣기·지우기 본 시험은 T3가 이 파일에 더한다.
//! `cargo test -p bitgeul-core --all-features --test table_rows`
#![cfg(feature = "testkit")]

use bitgeul_core::engine::DocEngine;
use bitgeul_core::protocol::{
    BorderKind, CellAt, CellRange, EditCmd, ErrorCode, PicRef, TextPos, TableRef,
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
        EditCmd::TableBorder { table: tref(), range: range(), kind: BorderKind::All },
        EditCmd::TableCreate { at: body(2, 0), rows: 3, cols: 4 },
        EditCmd::TableDelete { table: tref() },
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
    // 열한 변형이 모두 있다.
    let mut kinds: Vec<&str> = v.as_array().unwrap().iter().map(|c| c["kind"].as_str().unwrap()).collect();
    kinds.sort_unstable();
    kinds.dedup();
    assert_eq!(kinds.len(), 11, "{kinds:?}");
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
    // 크기가 맞는 것은 이 Task에서는 자리에서 BAD_ARGS("아직").
    for (r, c) in [(1, 1), (200, 20)] {
        let err = e.apply(&[create(r, c)], 0).expect_err("아직");
        assert_eq!((err.code, err.detail.as_str()), (ErrorCode::BadArgs, "아직"), "{r}x{c}");
    }
}

#[test]
fn error_codes_are_38() {
    assert_eq!(ErrorCode::ALL.len(), 38);
    assert_eq!(
        &ErrorCode::ALL[32..],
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
