//! 표 연산 뒤 원본 보존 저장(M3e T9): hwpx `cross_refs`의 연결 목록 참조, hwpx 머리 `borderFill` 덧붙이기와 구멍 채우기,
//! hwp DocInfo BORDER_FILL 덧붙기, 숨은 줄 격자.
//! `cargo test -p bitgeul-core --all-features --test table_save`
#![cfg(feature = "testkit")]

use bitgeul_core::engine::DocEngine;
use bitgeul_core::preserve::records::{cfb_streams, compressed, parse_recs, plain};
use bitgeul_core::preserve::{merge, project_rows, table_walk, verify, verify_units, PreserveOptions, TableMap};
use bitgeul_core::protocol::{BorderKind, CellAlign, CellPad, CellAt, CellRange, CellStep, EditCmd, EqualAxis, PicRef, TableRef, TextPos};
use bitgeul_core::testkit::{hwp_fixture, hwpx_fixture, table_fixture2, TABLE2_FIRST_CONTROL, TABLE2_MAIN_PARA};
use rhwp::DocumentCore;
use std::io::{Cursor, Read};

// ---- 자리 ----

fn t_at(para: u32, control: u32) -> TableRef {
    PicRef { section: 0, para, cell: Vec::new(), control }
}

fn main_t() -> TableRef {
    t_at(TABLE2_MAIN_PARA, 0)
}

/// 큰 표 칸 13의 칸 문단 1의 안쪽 2×2 표.
fn inner_t() -> TableRef {
    PicRef { section: 0, para: TABLE2_MAIN_PARA, cell: vec![CellStep { control: 0, cell: 13, para: 1 }], control: 0 }
}

fn body(para: u32, offset: u32) -> TextPos {
    TextPos { section: 0, para, offset, cell: Vec::new() }
}

/// 큰 표 칸 0(0,0) 칸 문단 0의 글 자리.
fn main_cell0(offset: u32) -> TextPos {
    TextPos { section: 0, para: TABLE2_MAIN_PARA, offset, cell: vec![CellStep { control: 0, cell: 0, para: 0 }] }
}

fn last_t() -> TableRef {
    t_at(4, 0)
}

fn rg(top: u16, left: u16, bottom: u16, right: u16) -> CellRange {
    CellRange { top, left, bottom, right }
}

fn fill(t: TableRef, range: CellRange, color: Option<&str>) -> EditCmd {
    EditCmd::TableFill { table: t, range, color: color.map(str::to_owned) }
}

fn border(t: TableRef, range: CellRange, kind: BorderKind) -> EditCmd {
    EditCmd::TableBorder { table: t, range, kind, line: None }
}

fn split(t: TableRef, row: u16, col: u16, into: Option<[u16; 2]>) -> EditCmd {
    EditCmd::TableSplit { table: t, at: CellAt { row, col }, into }
}

// ---- 엔진 ----

fn engine(hwpx: bool) -> DocEngine {
    let mut e = DocEngine::open(&table_fixture2(hwpx)).unwrap();
    if !e.editability().editable {
        e.force_editable_for_test();
    }
    e.ensure_base_for_test().expect("기준");
    e
}

fn r1_bytes(e: &DocEngine, hwpx: bool) -> Vec<u8> {
    let core = e.core_for_test();
    if hwpx {
        core.export_hwpx_native().expect("hwpx 내보내기")
    } else {
        core.export_hwp_native().expect("hwp 내보내기")
    }
}

/// 제품 저장 길(병합 → 단위 검사 → 검증).
fn saved(e: &mut DocEngine) -> Result<Vec<u8>, String> {
    let snap = e.export_for_save().map_err(|x| format!("내보내기 {:?}", x.code))?;
    let (out, _) = merge(&snap.base, &snap.r1, &snap.journal, &PreserveOptions::default()).map_err(|x| format!("병합 {x:?}"))?;
    verify_units(&snap.base, &out, &snap.r1, &snap.journal).map_err(|x| format!("단위 검사 {x:?}"))?;
    verify(&out, &snap.r1, &snap.text, &snap.pictures, &snap.shapes).map_err(|x| format!("검증 {x:?}"))?;
    Ok(out)
}

fn apply(e: &mut DocEngine, cmd: &EditCmd) {
    e.apply(std::slice::from_ref(cmd), 10_000).expect("표 명령");
}

/// 표 지도를 줄 투영으로(`project_rows`, 숨은 줄 격자).
fn projected(core: &DocumentCore) -> Vec<TableMap> {
    table_walk(core).iter().map(project_rows).collect()
}

/// 저장되고, 다시 연 표 지도가 R1과 같다. 숨은 줄이 없으면 투영 없이도 같다.
fn assert_saves(e: &mut DocEngine, hwpx: bool, what: &str) -> Vec<u8> {
    let out = saved(e).unwrap_or_else(|why| panic!("hwpx={hwpx} {what}: 저장 거절 {why}"));
    let d = DocumentCore::from_bytes(&out).expect("다시 열기");
    let r1 = DocumentCore::from_bytes(&r1_bytes(e, hwpx)).expect("R1 다시 열기");
    assert_eq!(projected(&d), projected(&r1), "hwpx={hwpx} {what}: 저장한 표가 R1과 같다(줄 투영)");
    if projected(&r1) == table_walk(&r1) {
        assert_eq!(table_walk(&d), table_walk(&r1), "hwpx={hwpx} {what}: 숨은 줄 없는 표는 그대로 같다");
    }
    out
}

// ---- 꾸러미 읽기 ----

const HEADER: &str = "Contents/header.xml";
const TAG_ID_MAPPINGS: u16 = 17;
const TAG_BORDER_FILL: u16 = 20;
/// ID_MAPPINGS 몸의 u32 자리: 테두리·배경 수.
const IDM_BORDER: usize = 8;

fn entries(b: &[u8]) -> Vec<(String, Vec<u8>)> {
    let mut z = zip::ZipArchive::new(Cursor::new(b)).expect("zip");
    (0..z.len())
        .map(|i| {
            let mut f = z.by_index(i).unwrap();
            let mut d = Vec::new();
            f.read_to_end(&mut d).unwrap();
            (f.name().unwrap().into_owned(), d)
        })
        .collect()
}

fn entry(b: &[u8], name: &str) -> String {
    let d = entries(b).into_iter().find(|e| e.0 == name).unwrap_or_else(|| panic!("{name} 없음")).1;
    String::from_utf8(d).expect("UTF-8")
}

/// 머리 글에서 `borderFill` 요소 수와 `borderFills`의 `itemCnt`.
fn border_fills(h: &str) -> (usize, usize) {
    let n = h.matches(":borderFill ").count();
    let at = h.find(":borderFills ").expect("borderFills");
    let cnt = h[at..].split("itemCnt=\"").nth(1).and_then(|r| r.split('"').next()).and_then(|v| v.parse().ok());
    (n, cnt.expect("itemCnt"))
}

/// O 머리 글이 저장본 머리 글에서 끼운 조각(`borderFill` 요소들)과 수 속성만 빼면 같은가. 끼운 조각을 돌려준다.
fn inserted_only(o: &str, out: &str) -> String {
    let pre = o.bytes().zip(out.bytes()).take_while(|(a, b)| a == b).count();
    let suf = o.bytes().rev().zip(out.bytes().rev()).take_while(|(a, b)| a == b).count().min(o.len() - pre);
    // 수 속성은 끼운 자리보다 앞에 있으므로 따로 견준다: 앞쪽 다른 곳은 itemCnt 값 하나뿐이어야 한다.
    let (oc, xc) = (o.find(":borderFills ").unwrap(), out.find(":borderFills ").unwrap());
    assert_eq!(oc, xc, "borderFills 앞은 그대로");
    let fix = |h: &str| {
        let (_, cnt) = border_fills(h);
        h.replacen(&format!("itemCnt=\"{cnt}\""), "itemCnt=\"#\"", 1)
    };
    let (o2, x2) = (fix(o), fix(out));
    let pre2 = o2.bytes().zip(x2.bytes()).take_while(|(a, b)| a == b).count();
    let suf2 = o2.bytes().rev().zip(x2.bytes().rev()).take_while(|(a, b)| a == b).count().min(o2.len() - pre2);
    assert_eq!(pre2 + suf2, o2.len(), "수 속성 밖에서 O 머리 글이 모두 남는다");
    let _ = (pre, suf);
    x2[pre2..x2.len() - suf2].to_string()
}

/// DocInfo 레코드: (태그, 레코드 바이트 전체).
fn docinfo_recs(b: &[u8]) -> Vec<(u16, Vec<u8>)> {
    let s = cfb_streams(b).unwrap();
    let di = plain(&s, "/DocInfo", compressed(&s).unwrap()).expect("DocInfo");
    parse_recs(&di).unwrap().iter().map(|r| (r.tag, di[r.start..r.end].to_vec())).collect()
}

fn idm(recs: &[(u16, Vec<u8>)], at: usize) -> u32 {
    let r = recs.iter().find(|r| r.0 == TAG_ID_MAPPINGS).expect("ID_MAPPINGS");
    let p = 4 + at * 4;
    u32::from_le_bytes(r.1[p..p + 4].try_into().unwrap())
}

// ---- hwpx 연결 목록 참조 ----

/// 줄·칸 넣기는 새 칸 `subList`에 `linkListIDRef="0"`·`linkListNextIDRef="0"`을 쓴다. 그것을 교차 참조로 세지 않아
/// 저장되고 R1과 같다. 나누기(합침 풀기·여럿으로)도 같다.
#[test]
fn hwpx_row_col_insert_saves() {
    let cmds = [
        EditCmd::TableInsertRow { table: main_t(), row: 1, below: true },
        EditCmd::TableInsertCol { table: main_t(), col: 1, right: true },
        EditCmd::TableInsertRow { table: inner_t(), row: 0, below: false },
        EditCmd::TableInsertCol { table: last_t(), col: 1, right: true },
        split(main_t(), 1, 0, None),
        split(main_t(), 3, 1, Some([2, 1])),
        split(main_t(), 0, 0, Some([1, 2])),
    ];
    for cmd in &cmds {
        let mut e = engine(true);
        apply(&mut e, cmd);
        let r1 = entries(&r1_bytes(&e, true));
        assert!(
            r1.iter().any(|(n, d)| n.starts_with("Contents/section") && String::from_utf8_lossy(d).contains("linkListIDRef=\"0\"")),
            "{cmd:?}: R1에 빈 연결 목록 참조가 있다(시험 전제)"
        );
        assert_saves(&mut e, true, &format!("{cmd:?}"));
    }
}

// ---- hwpx borderFill 덧붙이기 ----

#[test]
fn hwpx_fill_appends_borderfill() {
    let o = table_fixture2(true);
    let mut e = engine(true);
    apply(&mut e, &fill(main_t(), rg(1, 1, 2, 2), Some("#fff2cc")));
    let out = assert_saves(&mut e, true, "배경");
    let (oh, xh) = (entry(&o, HEADER), entry(&out, HEADER));
    let (on, oc) = border_fills(&oh);
    let (xn, xc) = border_fills(&xh);
    assert_eq!((xn, xc), (on + 1, oc + 1), "borderFill 하나 덧붙고 itemCnt +1");
    let piece = inserted_only(&oh, &xh);
    assert_eq!(piece.matches(":borderFill ").count(), 1, "끼운 조각은 borderFill 하나: {piece}");
    assert!(piece.to_ascii_uppercase().contains("FFF2CC"), "끼운 borderFill이 배경 색을 담는다: {piece}");
    // 머리 밖 항목은 손대지 않은 구역 말고 O 그대로다.
    for (n, d) in entries(&o) {
        if n != HEADER && !n.starts_with("Contents/section") {
            assert_eq!(entries(&out).into_iter().find(|x| x.0 == n).map(|x| x.1), Some(d), "{n}");
        }
    }
}

/// 다른 색 두 번: 첫 덧붙은 borderFill은 쓰이지 않는 구멍이 된다. 쓰이는 가장 큰 번호까지 모두 넣는다.
#[test]
fn hwpx_fill_twice_fills_hole() {
    let o = table_fixture2(true);
    let mut e = engine(true);
    apply(&mut e, &fill(main_t(), rg(1, 1, 2, 2), Some("#fff2cc")));
    apply(&mut e, &fill(main_t(), rg(1, 1, 2, 2), Some("#ddebf7")));
    let r1h = entry(&r1_bytes(&e, true), HEADER);
    let (on, oc) = border_fills(&entry(&o, HEADER));
    assert_eq!(border_fills(&r1h).0, on + 2, "R1에 두 개가 덧붙었다(시험 전제)");
    let out = assert_saves(&mut e, true, "배경 두 번");
    let xh = entry(&out, HEADER);
    assert_eq!(border_fills(&xh), (on + 2, oc + 2), "구멍(첫 색)까지 둘 다 들어간다");
    let piece = inserted_only(&entry(&o, HEADER), &xh);
    let up = piece.to_ascii_uppercase();
    assert!(up.contains("FFF2CC") && up.contains("DDEBF7"), "{piece}");
}

/// 테두리를 바꾼 뒤 되돌린 것이 아니라, 마지막 것만 안 쓰이는 덧붙은 borderFill은 넣지 않는다(M3d 규칙 4의 뒤 꼬리).
/// 배경을 바꾼 뒤 같은 칸을 원래 모양(배경 없음)으로 돌리면 새 정의는 쓰이지 않는다 → 머리는 O 그대로.
#[test]
fn hwpx_unused_tail_borderfill_dropped() {
    let o = table_fixture2(true);
    let mut e = engine(true);
    apply(&mut e, &fill(main_t(), rg(1, 1, 1, 1), Some("#fff2cc")));
    apply(&mut e, &fill(main_t(), rg(1, 1, 1, 1), None));
    let out = assert_saves(&mut e, true, "배경 넣고 없앰");
    let (oh, xh) = (entry(&o, HEADER), entry(&out, HEADER));
    let used_max = {
        let r1 = r1_bytes(&e, true);
        let mut m = 0u32;
        for (n, d) in entries(&r1) {
            if n.starts_with("Contents/section") {
                for v in String::from_utf8_lossy(&d).split("borderFillIDRef=\"").skip(1) {
                    m = m.max(v.split('"').next().unwrap().parse().unwrap_or(0));
                }
            }
        }
        m
    };
    let (on, _) = border_fills(&oh);
    let (xn, _) = border_fills(&xh);
    // 넣은 수 = 쓰이는 가장 큰 번호까지(번호는 1부터).
    assert_eq!(xn, on.max(used_max as usize), "쓰이는 가장 큰 번호 {used_max}까지만 넣는다");
}

// ---- hwp BORDER_FILL 덧붙기 ----

#[test]
fn hwp_fill_docinfo_append_only() {
    let o = table_fixture2(false);
    let mut e = engine(false);
    apply(&mut e, &fill(main_t(), rg(1, 1, 2, 2), Some("#fff2cc")));
    apply(&mut e, &border(last_t(), rg(0, 0, 0, 0), BorderKind::None));
    let out = assert_saves(&mut e, false, "배경·테두리");
    let (ro, rx) = (docinfo_recs(&o), docinfo_recs(&out));
    let bo: Vec<_> = ro.iter().filter(|r| r.0 == TAG_BORDER_FILL).collect();
    let bx: Vec<_> = rx.iter().filter(|r| r.0 == TAG_BORDER_FILL).collect();
    assert!(bx.len() > bo.len(), "BORDER_FILL이 덧붙었다");
    assert_eq!(&bx[..bo.len()], &bo[..], "O BORDER_FILL 레코드가 앞부분 그대로");
    assert_eq!(idm(&rx, IDM_BORDER) as usize, bx.len(), "ID_MAPPINGS 테두리 수");
    // 다른 레코드는 O 그대로(ID_MAPPINGS 빼고), 차례도 같다.
    let strip = |v: &[(u16, Vec<u8>)]| -> Vec<(u16, Vec<u8>)> {
        v.iter().filter(|r| r.0 != TAG_BORDER_FILL && r.0 != TAG_ID_MAPPINGS).cloned().collect()
    };
    assert_eq!(strip(&rx), strip(&ro), "BORDER_FILL·ID_MAPPINGS 밖은 O 그대로");
    // BORDER_FILL 무리는 끝에만 덧붙었다(무리가 한 덩어리로 이어진다).
    let first = rx.iter().position(|r| r.0 == TAG_BORDER_FILL).unwrap();
    assert!(rx[first..first + bx.len()].iter().all(|r| r.0 == TAG_BORDER_FILL), "무리 끝에 이어 붙음");
}

/// 표 지우기: rhwp를 바로 불러 끝 표를 지운다(T7 전). 문단은 글 넣기로 고친 단위로 적는다.
#[test]
fn hwp_hwpx_table_delete_saves() {
    for hwpx in [false, true] {
        let mut e = engine(hwpx);
        let at = TextPos { section: 0, para: 3, offset: 0, cell: Vec::new() };
        e.apply(&[EditCmd::InsertText { at: at.clone(), text: "가".into() }], 0).unwrap();
        // 문단 3 "가표 뒤 문단"을 고친 단위로 둔 채, 끝 표(문단 4)는 문단 4 글 넣기로 고친 단위로 만든 뒤 지운다.
        let at4 = TextPos { section: 0, para: 4, offset: 0, cell: Vec::new() };
        e.apply(&[EditCmd::InsertText { at: at4, text: "나".into() }], 0).unwrap();
        let c = e.core_mut_for_test();
        let p4 = &c.document().sections[0].paragraphs[4];
        let ci = p4.controls.iter().position(|x| matches!(x, rhwp::model::control::Control::Table(_))).expect("끝 표");
        c.delete_table_control_native(0, 4, ci).expect("표 지우기");
        let out = assert_saves(&mut e, hwpx, "표 지우기");
        assert_eq!(table_walk(&DocumentCore::from_bytes(&out).unwrap()).len(), table_walk(&DocumentCore::from_bytes(&table_fixture2(hwpx)).unwrap()).len() - 1);
    }
}

// ---- 되돌린 뒤 저장 ----

fn all_ops() -> Vec<(EditCmd, Option<EditCmd>)> {
    vec![
        (EditCmd::TableInsertRow { table: main_t(), row: 1, below: true }, None),
        (EditCmd::TableInsertCol { table: main_t(), col: 1, right: true }, None),
        (EditCmd::TableDeleteRows { table: main_t(), top: 3, bottom: 3 }, None),
        (EditCmd::TableDeleteCols { table: main_t(), left: 1, right: 1 }, None),
        (EditCmd::TableMerge { table: main_t(), range: rg(2, 1, 3, 2) }, None),
        (split(main_t(), 1, 0, None), None),
        (split(main_t(), 3, 1, Some([2, 1])), None),
        (EditCmd::TableMoveLine { table: main_t(), line: 1, delta: 300 }, None),
        (fill(main_t(), rg(1, 1, 2, 2), Some("#fff2cc")), None),
        (border(main_t(), rg(1, 1, 2, 2), BorderKind::None), None),
        (border(main_t(), rg(0, 0, 3, 3), BorderKind::Outside), Some(border(main_t(), rg(0, 0, 3, 3), BorderKind::None))),
        (EditCmd::TableAlign { table: main_t(), range: rg(0, 0, 3, 3), align: CellAlign::Bottom }, None),
        (EditCmd::TablePad { table: main_t(), range: rg(0, 0, 3, 3), pad: CellPad { left: Some(850), ..CellPad::default() } }, None),
        (EditCmd::TableTitle { table: main_t(), rows: 1 }, None),
        (EditCmd::TableRowHeight { table: main_t(), top: 1, bottom: 1, height: 3000 }, None),
        (EditCmd::TableEqualize { table: main_t(), range: rg(2, 0, 3, 0), axis: EqualAxis::Height }, None),
        (
            EditCmd::TableEqualize { table: main_t(), range: rg(0, 0, 0, 3), axis: EqualAxis::Width },
            Some(EditCmd::TableMoveLine { table: main_t(), line: 1, delta: 300 }),
        ),
        (EditCmd::TableMerge { table: inner_t(), range: rg(0, 0, 1, 1) }, None),
        // 새 표·표 지우기(T7): 본문과 칸 안.
        (EditCmd::TableCreate { at: body(1, 2), rows: 2, cols: 2 }, None),
        (EditCmd::TableCreate { at: main_cell0(0), rows: 2, cols: 3 }, None),
        (EditCmd::TableDelete { table: last_t() }, None),
        (EditCmd::TableDelete { table: inner_t() }, None),
    ]
}

/// 연산마다(hwp·hwpx): 연산 → 되돌리기 → 저장 바이트가 손대지 않은 저장(= O 바이트)과 같다. 새 표·표 지우기(T7) 포함.
#[test]
fn each_op_undo_save_equals_original() {
    for hwpx in [false, true] {
        let o = table_fixture2(hwpx);
        let untouched = saved(&mut engine(hwpx)).expect("손대지 않은 저장");
        assert!(untouched == o, "hwpx={hwpx}: 손대지 않은 저장은 O 바이트");
        for (cmd, pre) in all_ops() {
            let mut e = engine(hwpx);
            let n = if let Some(p) = &pre {
                apply(&mut e, p);
                2
            } else {
                1
            };
            apply(&mut e, &cmd);
            for k in 0..n {
                e.undo(20 + k).unwrap().expect("되돌림");
            }
            let got = saved(&mut e).unwrap_or_else(|w| panic!("hwpx={hwpx} {cmd:?}: 되돌린 뒤 저장 거절 {w}"));
            assert!(got == o, "hwpx={hwpx} {cmd:?}: 되돌린 뒤 저장 바이트가 O와 같다");
        }
    }
}

// ---- 숨은 줄 격자 ----

/// 칸 안 2×2 표를 통째로 합치면 R1 표는 줄 2개(둘째 줄은 칸이 시작하지 않는 숨은 줄)다. rhwp hwpx 쓰개는 숨은 줄을
/// `META-INF/rhwp-table-row-grids.json`에 따로 적는다. 보존 저장은 O에 없는 그 항목을 넣지 않는다. 그래서 저장본을 다시
/// 열면 줄 1개 표(한컴이 읽는 투영)이고, 검증은 투영으로 견줘 받는다. hwp는 숨은 줄을 그대로 쓴다.
#[test]
fn hidden_row_grid_saved_as_projection() {
    const GRID: &str = "META-INF/rhwp-table-row-grids.json";
    for hwpx in [false, true] {
        let mut e = engine(hwpx);
        apply(&mut e, &EditCmd::TableMerge { table: inner_t(), range: rg(0, 0, 1, 1) });
        let r1 = DocumentCore::from_bytes(&r1_bytes(&e, hwpx)).unwrap();
        let inner = |c: &DocumentCore| table_walk(c).into_iter().find(|t| t.path.contains('>')).expect("안쪽 표");
        assert_eq!((inner(&r1).rows, inner(&r1).cells.len()), (2, 1), "R1은 숨은 줄이 있는 2줄 표(시험 전제)");
        let out = assert_saves(&mut e, hwpx, "안쪽 표 통째 합치기");
        let d = DocumentCore::from_bytes(&out).unwrap();
        let got = inner(&d);
        if hwpx {
            assert!(entries(&r1_bytes(&e, true)).iter().any(|x| x.0 == GRID), "R1에는 곁 항목이 있다(시험 전제)");
            assert!(!entries(&out).iter().any(|x| x.0 == GRID), "저장본에는 O에 없던 곁 항목을 넣지 않는다");
            assert_eq!((got.rows, got.cells[0].row_span), (1, 1), "다시 연 표는 투영(줄 1개)");
        } else {
            assert_eq!(got, inner(&r1), "hwp는 숨은 줄 그대로");
        }
        assert_eq!(project_rows(&got), project_rows(&inner(&r1)));
    }
}

/// 투영은 칸이 시작하는 줄을 지우지 않는다: 보이는 줄이 빠진 저장본은 여전히 다르다.
#[test]
fn projection_keeps_visible_rows() {
    let d = DocumentCore::from_bytes(&table_fixture2(false)).unwrap();
    let w = table_walk(&d);
    for t in &w {
        assert_eq!(&project_rows(t), t, "{}: 숨은 줄 없는 표는 투영해도 같다", t.path);
    }
    let mut cut = w[1].clone();
    cut.cells.retain(|c| c.row != 3);
    cut.rows -= 1;
    assert_ne!(project_rows(&cut), project_rows(&w[1]), "보이는 줄이 빠지면 다르다");
}

/// hwp: 표 단위는 R1에서 가져오지만, 손대지 않은 칸의 저장된 높이(파일 값)는 rhwp가 모형에 그대로 들고 있어 저장본에도
/// 그대로 남는다(O 칸 높이를 일부러 내용과 맞지 않는 50으로 고친 문서). 다른 칸에 배경을 칠한 뒤 저장한다.
#[test]
fn hwp_untouched_cell_stored_height_kept() {
    use bitgeul_core::preserve::records::{deflate, unit_slices};
    use std::io::Write;
    let o0 = table_fixture2(false);
    let s = cfb_streams(&o0).unwrap();
    let comp = compressed(&s).unwrap();
    let mut sec = plain(&s, "/BodyText/Section0", comp).unwrap();
    // 큰 표(문단 2) 첫 칸 머리의 높이(몸 18..22)를 282로.
    let starts: Vec<usize> = {
        let us = unit_slices(&sec).unwrap();
        let mut at = 0;
        us.iter().map(|u| { let a = at; at += u.len(); a }).collect()
    };
    let u2 = starts[2];
    let recs = parse_recs(&sec[u2..]).unwrap();
    let r = recs.iter().find(|x| x.tag == 72 && x.level == 2).unwrap();
    let h0 = u32::from_le_bytes(sec[u2 + r.body + 20..u2 + r.body + 24].try_into().unwrap());
    sec[u2 + r.body + 20..u2 + r.body + 24].copy_from_slice(&50u32.to_le_bytes());
    let data = if comp { deflate(&sec) } else { sec.clone() };
    let mut c = cfb::CompoundFile::open(Cursor::new(o0.clone())).unwrap();
    c.create_stream("/BodyText/Section0").unwrap().write_all(&data).unwrap();
    c.flush().unwrap();
    let o = c.into_inner().into_inner();
    let mut e = DocEngine::open(&o).unwrap();
    if !e.editability().editable { e.force_editable_for_test(); }
    e.ensure_base_for_test().unwrap();
    let model_h = {
        let p = &e.core_for_test().document().sections[0].paragraphs[2];
        match &p.controls[0] { rhwp::model::control::Control::Table(t) => t.cells[0].height, _ => 0 }
    };
    apply(&mut e, &fill(main_t(), rg(1, 1, 1, 1), Some("#fff2cc")));
    let out = saved(&mut e);
    let got = out.as_ref().map(|out| {
        let s = cfb_streams(out).unwrap();
        let sx = plain(&s, "/BodyText/Section0", compressed(&s).unwrap()).unwrap();
        let us = unit_slices(&sx).unwrap();
        let rr = parse_recs(us[2]).unwrap();
        let r = rr.iter().find(|x| x.tag == 72 && x.level == 2).unwrap();
        u32::from_le_bytes(us[2][r.body + 20..r.body + 24].try_into().unwrap())
    });
    assert_ne!(h0, 50, "시험 전제: 원래 높이는 50이 아니다");
    assert_eq!(model_h, 50, "rhwp가 연 모형도 파일 값");
    assert_eq!(got.expect("저장"), 50, "손대지 않은 칸의 저장된 높이가 그대로");
}

// ---- 새 표(T7 전: rhwp를 바로 부른다) ----

/// 문단 `para` 끝을 두 번 나눠(편집 지도가 아는 빈 문단 둘) 앞 빈 문단에 rhwp로 2×2 새 표를 만든다. rhwp가 표 아래에
/// 빈 문단을 하나 더 두면 그것을 다음 빈 문단에 합쳐 문단 수를 편집 지도와 맞춘다. 새 표의 문단 번호를 돌려준다.
fn new_table_raw(e: &mut DocEngine, para: u32) -> u32 {
    let end = {
        let p = &e.core_for_test().document().sections[0].paragraphs[para as usize];
        p.text.chars().count() as u32
    };
    for k in 0..2 {
        let at = TextPos { section: 0, para: para + k, offset: if k == 0 { end } else { 0 }, cell: Vec::new() };
        e.apply(&[EditCmd::SplitParagraph { at }], 0).expect("나누기");
    }
    let c = e.core_mut_for_test();
    let n0 = c.document().sections[0].paragraphs.len();
    c.create_table_native(0, (para + 1) as usize, 0, 2, 2).expect("새 표");
    let n1 = c.document().sections[0].paragraphs.len();
    for _ in n0..n1 {
        c.merge_paragraph_native(0, (para + 3) as usize).expect("빈 문단 합치기");
    }
    assert_eq!(c.document().sections[0].paragraphs.len(), n0, "문단 수를 편집 지도와 맞춤");
    para + 1
}

/// 올-실선 테두리가 없는 문서(표 없는 hwpx)에 새 표: rhwp가 borderFill을 덧붙이고 새 칸 `subList`에 빈 연결 목록
/// 참조를 쓴다. 저장되고 R1과 같다(조사 D2-2의 27건 꼴).
#[test]
fn hwpx_new_table_without_solid_border() {
    let o = hwpx_fixture(1);
    let mut e = DocEngine::open(&o).unwrap();
    e.ensure_base_for_test().expect("기준");
    let at = new_table_raw(&mut e, 0);
    let r1 = r1_bytes(&e, true);
    let (on, _) = border_fills(&entry(&o, HEADER));
    assert!(border_fills(&entry(&r1, HEADER)).0 > on, "R1에 borderFill이 덧붙었다(시험 전제)");
    let out = assert_saves(&mut e, true, "새 표");
    let d = DocumentCore::from_bytes(&out).unwrap();
    assert_eq!(table_walk(&d).len(), 1, "새 표 하나");
    assert!(table_walk(&d)[0].path.starts_with(&format!("0:{at}.")));
    assert!(border_fills(&entry(&out, HEADER)).0 > on, "쓰이는 borderFill이 들어감");
}

#[test]
fn hwp_new_table_and_delete_save() {
    // 새 표.
    let mut e = DocEngine::open(&hwp_fixture(1)).unwrap();
    e.ensure_base_for_test().expect("기준");
    new_table_raw(&mut e, 0);
    let out = assert_saves(&mut e, false, "새 표");
    assert_eq!(table_walk(&DocumentCore::from_bytes(&out).unwrap()).len(), 1);
    // 표 지우기(본문 표, 칸 안 표).
    let mut e = engine(false);
    let at = TextPos { section: 0, para: 4, offset: 0, cell: Vec::new() };
    e.apply(&[EditCmd::InsertText { at, text: "나".into() }], 0).unwrap();
    let c = e.core_mut_for_test();
    let ci = c.document().sections[0].paragraphs[4]
        .controls
        .iter()
        .position(|x| matches!(x, rhwp::model::control::Control::Table(_)))
        .expect("끝 표");
    c.delete_table_control_native(0, 4, ci).expect("표 지우기");
    let out = assert_saves(&mut e, false, "표 지우기");
    assert_eq!(table_walk(&DocumentCore::from_bytes(&out).unwrap()).len(), 3);
}

// ---- 새 표·표 지우기 명령 뒤 저장(T7 + T9) ----

/// 엔진 명령으로 새 표(본문 글 가운데·빈 문단·문서 끝, 칸 안)를 넣고 저장: hwp·hwpx 모두 저장되고 다시 연 표가 R1과 같다.
#[test]
fn engine_create_then_save_equals_r1() {
    for hwpx in [false, true] {
        let n0 = table_walk(&DocumentCore::from_bytes(&table_fixture2(hwpx)).unwrap()).len();
        let cmds = [
            EditCmd::TableCreate { at: body(1, 2), rows: 2, cols: 2 },
            EditCmd::TableCreate { at: body(1, 0), rows: 3, cols: 4 },
            EditCmd::TableCreate { at: main_cell0(0), rows: 2, cols: 3 },
        ];
        for cmd in &cmds {
            let mut e = engine(hwpx);
            apply(&mut e, cmd);
            let out = assert_saves(&mut e, hwpx, &format!("{cmd:?}"));
            let d = DocumentCore::from_bytes(&out).unwrap();
            assert_eq!(table_walk(&d).len(), n0 + 1, "hwpx={hwpx} {cmd:?}: 새 표 하나");
            assert_eq!(d.page_count(), DocumentCore::from_bytes(&r1_bytes(&e, hwpx)).unwrap().page_count());
        }
        // 문서 끝(표만 든 마지막 문단 끝)과, 새 표 둘(두 번째는 첫 새 표의 칸 안).
        let mut e = engine(hwpx);
        let len = e.core_for_test().get_paragraph_length_native(0, 4).unwrap() as u32;
        apply(&mut e, &EditCmd::TableCreate { at: body(4, len), rows: 2, cols: 2 });
        let r = e.apply(&[EditCmd::TableCreate { at: body(1, 0), rows: 2, cols: 2 }], 0).expect("새 표");
        apply(&mut e, &EditCmd::TableCreate { at: r.caret.pos.clone(), rows: 1, cols: 2 });
        let out = assert_saves(&mut e, hwpx, "끝·겹친 새 표");
        assert_eq!(table_walk(&DocumentCore::from_bytes(&out).unwrap()).len(), n0 + 3, "hwpx={hwpx}");
    }
}

/// 엔진 명령으로 표를 지우고 저장(본문 표, 칸 안 표, 구역 첫 문단 표): 저장되고 R1과 같다.
#[test]
fn engine_delete_then_save_equals_r1() {
    for hwpx in [false, true] {
        let n0 = table_walk(&DocumentCore::from_bytes(&table_fixture2(hwpx)).unwrap()).len();
        // 지우는 표와 그 안의 표 수(큰 표는 안쪽 표를 품는다).
        let cmds = [
            (EditCmd::TableDelete { table: last_t() }, 1),
            (EditCmd::TableDelete { table: inner_t() }, 1),
            (EditCmd::TableDelete { table: main_t() }, 2),
            (EditCmd::TableDelete { table: t_at(0, TABLE2_FIRST_CONTROL) }, 1),
        ];
        for (cmd, gone) in &cmds {
            let mut e = engine(hwpx);
            apply(&mut e, cmd);
            let out = assert_saves(&mut e, hwpx, &format!("{cmd:?}"));
            let d = DocumentCore::from_bytes(&out).unwrap();
            assert_eq!(table_walk(&d).len(), n0 - gone, "hwpx={hwpx} {cmd:?}");
            assert_eq!(d.page_count(), DocumentCore::from_bytes(&r1_bytes(&e, hwpx)).unwrap().page_count());
        }
        // 새 표를 넣고 다른 표를 지운 뒤 저장.
        let mut e = engine(hwpx);
        apply(&mut e, &EditCmd::TableCreate { at: body(1, 2), rows: 2, cols: 2 });
        apply(&mut e, &EditCmd::TableDelete { table: t_at(4 + 3, 0) });
        let out = assert_saves(&mut e, hwpx, "새 표 + 지우기");
        assert_eq!(table_walk(&DocumentCore::from_bytes(&out).unwrap()).len(), n0, "hwpx={hwpx}");
    }
}

/// 칸 안 2×2를 통째로 합친 표를 저장해 다시 열면(hwpx는 줄 투영으로 받는다) 합친 칸·안쪽 표·바깥 표의 높이와
/// 쪽 수, 문단 줄 자리가 R1을 다시 연 것과 같다(숨은 줄이 빠져도 보이는 배치가 같다).
#[test]
fn hidden_row_merge_layout_same_as_r1() {
    let inner_path = r#"[{"controlIndex":0,"cellIndex":13,"cellParaIndex":1},{"controlIndex":0}]"#;
    let main_cell13 = |c: &DocumentCore| -> (u32, u32, u32) {
        let p = &c.document().sections[0].paragraphs[TABLE2_MAIN_PARA as usize];
        let rhwp::model::control::Control::Table(t) = &p.controls[0] else { panic!("큰 표") };
        let host = t.cells.iter().find(|x| (x.row, x.col) == (3, 3)).unwrap();
        let rhwp::model::control::Control::Table(it) = &host.paragraphs[1].controls[0] else { panic!("안쪽 표") };
        (host.height, it.cells[0].height, it.common.height)
    };
    let segs = |c: &DocumentCore| -> Vec<Vec<(i32, i32)>> {
        c.document().sections[0].paragraphs.iter().map(|p| p.line_segs.iter().map(|s| (s.vertical_pos, s.line_height)).collect()).collect()
    };
    for hwpx in [false, true] {
        let mut e = engine(hwpx);
        apply(&mut e, &EditCmd::TableMerge { table: inner_t(), range: rg(0, 0, 1, 1) });
        let out = saved(&mut e).unwrap_or_else(|w| panic!("hwpx={hwpx}: 저장 거절 {w}"));
        let d = DocumentCore::from_bytes(&out).unwrap();
        let r1 = DocumentCore::from_bytes(&r1_bytes(&e, hwpx)).unwrap();
        eprintln!("hwpx={hwpx} 높이(바깥 칸, 합친 칸, 안쪽 표) 저장본 {:?} R1 {:?}", main_cell13(&d), main_cell13(&r1));
        assert_eq!(main_cell13(&d), main_cell13(&r1), "hwpx={hwpx}: 합친 칸·표 높이");
        assert_eq!(d.page_count(), r1.page_count(), "hwpx={hwpx}: 쪽 수");
        assert_eq!(segs(&d), segs(&r1), "hwpx={hwpx}: 문단 줄 자리");
        // 그린 칸 자리(쪽·x·y·w·h). 줄 번호·줄 걸침은 hwpx에서 투영이라 다르다(R1 rowSpan 2, 저장본 1).
        let bb = |c: &DocumentCore| -> Vec<Vec<String>> {
            let v: serde_json::Value =
                serde_json::from_str(&c.get_table_cell_bboxes_by_path_native(0, TABLE2_MAIN_PARA as usize, inner_path).unwrap()).unwrap();
            let keys = ["cellIdx", "col", "colSpan", "pageIndex", "x", "y", "w", "h"];
            v.as_array().unwrap().iter().map(|x| keys.iter().map(|k| x[*k].to_string()).collect()).collect()
        };
        assert!(!bb(&r1).is_empty());
        assert_eq!(bb(&d), bb(&r1), "hwpx={hwpx}: 안쪽 표 칸 자리(그린 것)");
        let mb = |c: &DocumentCore| c.get_table_cell_bboxes_at_page_native(0, TABLE2_MAIN_PARA as usize, 0, 0).unwrap();
        assert_eq!(mb(&d), mb(&r1), "hwpx={hwpx}: 큰 표 칸 자리(그린 것)");
    }
}
