//! 칸 배경·테두리(M3e T6): `TableFill`·`TableBorder`, 테두리 선 고르기(`common_line`), 사본·조각 되돌리기.
//! `cargo test -p bitgeul-core --all-features --test table_paint`
#![cfg(feature = "testkit")]

use bitgeul_core::engine::{DocEngine, UndoView};
use bitgeul_core::protocol::{
    BorderKind, BorderLine, CellRange, CellSel, CellStep, EditCmd, EditResult, ErrorCode, LineStyle, PicRef, TableRef, TextPos,
};
use bitgeul_core::testkit::{big_table_fixture, table_fixture2, TABLE2_MAIN_PARA};
use rhwp::model::control::Control;
use rhwp::model::paragraph::Paragraph;
use rhwp::model::style::{BorderFill, BorderLineType, FillType};
use rhwp::model::table::{Table, TableZone};
use rhwp::DocumentCore;

// ---- 자리 ----

fn main_t() -> TableRef {
    PicRef { section: 0, para: TABLE2_MAIN_PARA, cell: Vec::new(), control: 0 }
}

/// 큰 표 칸 13(3,3)의 칸 문단 1에 든 안쪽 2×2 표.
fn inner_t() -> TableRef {
    PicRef { section: 0, para: TABLE2_MAIN_PARA, cell: vec![CellStep { control: 0, cell: 13, para: 1 }], control: 0 }
}

/// 문서 끝 2×2 표(문단 4).
fn last_t() -> TableRef {
    PicRef { section: 0, para: 4, cell: Vec::new(), control: 0 }
}

fn rg(top: u16, left: u16, bottom: u16, right: u16) -> CellRange {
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

// ---- 칸 칠 지문 ----

/// 변 하나: (선 종류 번호, 굵기 번호, 색 0xBBGGRR).
type Side = (u8, u8, u32);
/// 배경: None = 없음, Some("#rrggbb") = 단색, Some("other") = 그 밖.
type FillV = Option<String>;
/// 칸 칠: (줄, 칸, 합친 줄, 합친 칸, 너비, 배경, [왼, 오, 위, 아래]).
type CellPaint = (u16, u16, u16, u16, u32, FillV, [Side; 4]);

const NO_SIDE: Side = (0, 0, 0);
const DEFAULT_LINE: Side = (1, 1, 0);

fn bf_of(core: &DocumentCore, id: u16) -> Option<&BorderFill> {
    if id == 0 {
        None
    } else {
        core.document().doc_info.border_fills.get(usize::from(id) - 1)
    }
}

fn css(c: u32) -> String {
    format!("#{:02x}{:02x}{:02x}", c & 0xff, (c >> 8) & 0xff, (c >> 16) & 0xff)
}

fn fill_v(bf: Option<&BorderFill>) -> FillV {
    let bf = bf?;
    match bf.fill.fill_type {
        FillType::None => None,
        FillType::Solid => match bf.fill.solid {
            Some(s) if s.background_color >> 24 != 0 => None,
            Some(s) => Some(css(s.background_color)),
            None => None,
        },
        _ => Some("other".into()),
    }
}

fn sides(bf: Option<&BorderFill>) -> [Side; 4] {
    let Some(bf) = bf else { return [NO_SIDE; 4] };
    let one = |i: usize| {
        let b = bf.borders[i];
        let t = b.line_type as u8;
        if t == 0 {
            NO_SIDE
        } else {
            (t, b.width, b.color & 0x00ff_ffff)
        }
    };
    [one(0), one(1), one(2), one(3)]
}

fn paint_of(core: &DocumentCore, t: &Table) -> Vec<CellPaint> {
    t.cells
        .iter()
        .map(|c| {
            let bf = bf_of(core, c.border_fill_id);
            (c.row, c.col, c.row_span, c.col_span, c.width, fill_v(bf), sides(bf))
        })
        .collect()
}

fn cell_paint(core: &DocumentCore, tr: &TableRef, r: u16, c: u16) -> CellPaint {
    let t = table(core, tr);
    paint_of(core, t)[idx_at(t, r, c)].clone()
}

/// 표 하나: (길, 줄 수, 칸 수, 칸 칠, 칸 글).
type TablePaint = (String, u16, u16, Vec<CellPaint>, Vec<Vec<String>>);
type Out = Vec<TablePaint>;

/// 구역 0의 모든 표(칸 안 표 포함)의 칸 칠과 칸 글.
fn walk(core: &DocumentCore) -> Out {
    fn visit(core: &DocumentCore, p: &Paragraph, at: String, out: &mut Out) {
        for (ci, c) in p.controls.iter().enumerate() {
            if let Control::Table(t) = c {
                let here = format!("{at}/{ci}");
                let texts = t.cells.iter().map(|c| c.paragraphs.iter().map(|p| p.text.clone()).collect()).collect();
                out.push((here.clone(), t.row_count, t.col_count, paint_of(core, t), texts));
                for (k, cell) in t.cells.iter().enumerate() {
                    for (cp, q) in cell.paragraphs.iter().enumerate() {
                        visit(core, q, format!("{here}.{k}.{cp}"), out);
                    }
                }
            }
        }
    }
    let mut out = Vec::new();
    for (i, p) in core.document().sections[0].paragraphs.iter().enumerate() {
        visit(core, p, format!("{i}"), &mut out);
    }
    out
}

/// 시험 쪽 셈: 표의 모든 칸 네 변에서 가장 많이 쓰인 선(종류 0 제외, 같으면 먼저 만난 것). 없으면 실선 0.12mm 검정.
fn common(core: &DocumentCore, tr: &TableRef) -> Side {
    let mut seen: Vec<(Side, usize)> = Vec::new();
    for p in paint_of(core, table(core, tr)) {
        for s in p.6 {
            if s.0 == 0 {
                continue;
            }
            match seen.iter_mut().find(|(x, _)| *x == s) {
                Some((_, n)) => *n += 1,
                None => seen.push((s, 1)),
            }
        }
    }
    let mut best: Option<(Side, usize)> = None;
    for (s, n) in seen {
        if best.is_none_or(|(_, m)| n > m) {
            best = Some((s, n));
        }
    }
    best.map_or(DEFAULT_LINE, |(s, _)| s)
}

// ---- 엔진 ----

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

fn apply_at(e: &mut DocEngine, cmd: EditCmd, now: u64) -> EditResult {
    e.apply(&[cmd], now).expect("표 명령")
}

fn apply1(e: &mut DocEngine, cmd: EditCmd) -> EditResult {
    apply_at(e, cmd, 0)
}

fn fill(t: TableRef, range: CellRange, color: Option<&str>) -> EditCmd {
    EditCmd::TableFill { table: t, range, color: color.map(str::to_owned) }
}

fn border(t: TableRef, range: CellRange, kind: BorderKind) -> EditCmd {
    EditCmd::TableBorder { table: t, range, kind, line: None }
}

fn in_range(p: &CellPaint, r: &CellRange) -> bool {
    let (r1, c1) = (p.0 + p.2 - 1, p.1 + p.3 - 1);
    p.0 <= r.bottom && r.top <= r1 && p.1 <= r.right && r.left <= c1
}

// ---- 배경 ----

#[test]
fn fill_range_and_reopen() {
    for hwpx in [false, true] {
        let mut e = DocEngine::open(&table_fixture2(hwpx)).unwrap();
        let w0 = walk(e.core_for_test());
        let p0 = paint_of(e.core_for_test(), table(e.core_for_test(), &main_t()));
        let range = rg(1, 1, 2, 2);
        let r = apply1(&mut e, fill(main_t(), range, Some("#FFF2CC")));
        assert_eq!(r.cells, Some(CellSel { table: main_t(), range }), "hwpx={hwpx}");
        let t = table(e.core_for_test(), &main_t());
        assert_eq!(r.caret.pos, start_of(&main_t(), idx_at(t, 1, 1)), "hwpx={hwpx}: 범위 왼쪽 위 칸 첫 자리");
        for d in [e.core_for_test(), &reopen(&e, hwpx)] {
            let p1 = paint_of(d, table(d, &main_t()));
            assert_eq!(p1.len(), p0.len());
            for (a, b) in p0.iter().zip(&p1) {
                if in_range(a, &range) {
                    assert_eq!(b.5.as_deref(), Some("#fff2cc"), "hwpx={hwpx} {a:?}");
                    let mut want = a.clone();
                    want.5 = b.5.clone();
                    assert_eq!(*b, want, "hwpx={hwpx}: 배경만 바뀐다");
                } else {
                    assert_eq!(a, b, "hwpx={hwpx}: 범위 밖 칸은 그대로");
                }
            }
        }
        // 다른 표와 칸 글은 그대로.
        let w1 = walk(e.core_for_test());
        for (a, b) in w0.iter().zip(&w1) {
            assert_eq!(a.4, b.4, "칸 글");
            if a.0 != "2/0" {
                assert_eq!(a, b, "다른 표 그대로");
            }
        }
        assert_eq!(walk(&reopen(&e, hwpx)), w1, "hwpx={hwpx}: 다시 연 문서가 모형과 같다");
    }
}

#[test]
fn fill_none_clears() {
    let mut e = DocEngine::open(&table_fixture2(false)).unwrap();
    let p0 = paint_of(e.core_for_test(), table(e.core_for_test(), &main_t()));
    apply1(&mut e, fill(main_t(), rg(0, 0, 3, 3), Some("#ddebf7")));
    for p in paint_of(e.core_for_test(), table(e.core_for_test(), &main_t())) {
        assert_eq!(p.5.as_deref(), Some("#ddebf7"));
    }
    let r = apply1(&mut e, fill(main_t(), rg(1, 1, 2, 2), None));
    assert_eq!(r.cells.map(|c| c.range), Some(rg(1, 1, 2, 2)));
    let p2 = paint_of(e.core_for_test(), table(e.core_for_test(), &main_t()));
    for (a, b) in p0.iter().zip(&p2) {
        if in_range(a, &rg(1, 1, 2, 2)) {
            assert_eq!(b.5, None, "{a:?}");
        } else {
            assert_eq!(b.5.as_deref(), Some("#ddebf7"), "{a:?}");
        }
        assert_eq!(a.6, b.6, "테두리 그대로");
    }
    let d = reopen(&e, false);
    assert_eq!(paint_of(&d, table(&d, &main_t())), p2);
}

#[test]
fn fill_same_is_noop() {
    let mut e = DocEngine::open(&table_fixture2(false)).unwrap();
    let w0 = walk(e.core_for_test());
    apply1(&mut e, fill(main_t(), rg(0, 0, 1, 1), Some("#fce4d6")));
    let rev = e.revision();
    let w1 = walk(e.core_for_test());
    let bf = e.core_for_test().document().doc_info.border_fills.len();
    apply_at(&mut e, fill(main_t(), rg(0, 0, 1, 1), Some("#FCE4D6")), 10_000);
    assert_eq!(e.revision(), rev, "같은 색 다시: 수정 번호 그대로");
    assert_eq!(walk(e.core_for_test()), w1);
    assert_eq!(e.core_for_test().document().doc_info.border_fills.len(), bf);
    // 배경 없는 칸에 없애기도 할 일이 없다.
    apply_at(&mut e, fill(main_t(), rg(3, 0, 3, 3), None), 20_000);
    assert_eq!(e.revision(), rev);
    // 기록도 하지 않았다: 되돌리기 한 번이면 처음.
    e.undo(30_000).unwrap().expect("되돌림");
    assert_eq!(walk(e.core_for_test()), w0);
    // 같은 테두리도 할 일이 없다(처음 표는 모든 변이 같은 선).
    let mut e = DocEngine::open(&table_fixture2(false)).unwrap();
    let rev = e.revision();
    apply1(&mut e, border(last_t(), rg(0, 0, 1, 1), BorderKind::All));
    assert_eq!(e.revision(), rev, "이미 같은 테두리");
}

// ---- 테두리 ----

#[test]
fn border_all_outside_none() {
    for hwpx in [false, true] {
        let mut e = DocEngine::open(&table_fixture2(hwpx)).unwrap();
        let range = rg(1, 1, 2, 2);
        let l = common(e.core_for_test(), &main_t());
        // None: 범위 칸 네 변이 모두 없다.
        let r = apply1(&mut e, border(main_t(), range, BorderKind::None));
        assert_eq!(r.cells, Some(CellSel { table: main_t(), range }));
        for (rr, cc) in [(1, 1), (1, 2), (2, 1), (2, 2)] {
            assert_eq!(cell_paint(e.core_for_test(), &main_t(), rr, cc).6, [NO_SIDE; 4], "hwpx={hwpx} ({rr},{cc})");
        }
        assert_eq!(common(e.core_for_test(), &main_t()), l, "남은 선이 아직 가장 많다");
        // Outside: 가장자리 칸의 바깥 변만 L. 안쪽 변은 처음 값(없음) 그대로.
        apply1(&mut e, border(main_t(), range, BorderKind::Outside));
        let s = |rr, cc| cell_paint(e.core_for_test(), &main_t(), rr, cc).6;
        assert_eq!(s(1, 1), [l, NO_SIDE, l, NO_SIDE], "hwpx={hwpx}: 왼 위");
        assert_eq!(s(1, 2), [NO_SIDE, l, l, NO_SIDE], "hwpx={hwpx}: 오른 위");
        assert_eq!(s(2, 1), [l, NO_SIDE, NO_SIDE, l], "hwpx={hwpx}: 왼 아래");
        assert_eq!(s(2, 2), [NO_SIDE, l, NO_SIDE, l], "hwpx={hwpx}: 오른 아래");
        // All: 범위 칸 네 변이 모두 L.
        apply1(&mut e, border(main_t(), range, BorderKind::All));
        for (rr, cc) in [(1, 1), (1, 2), (2, 1), (2, 2)] {
            assert_eq!(cell_paint(e.core_for_test(), &main_t(), rr, cc).6, [l; 4], "hwpx={hwpx} ({rr},{cc})");
        }
        assert_eq!(walk(&reopen(&e, hwpx)), walk(e.core_for_test()), "hwpx={hwpx}: 다시 연 문서가 모형과 같다");
    }
}

#[test]
fn border_on_merged_cell_edges() {
    // 합친 칸을 반만 걸친 범위: 걸친 칸을 통째로 칠한다(Outside는 그 칸의 바깥 변이 범위 가장자리에 걸치면 칠한다).
    let mut e = DocEngine::open(&table_fixture2(false)).unwrap();
    apply1(&mut e, border(main_t(), rg(0, 0, 3, 3), BorderKind::None));
    apply1(&mut e, border(main_t(), rg(1, 0, 1, 1), BorderKind::Outside));
    let l = DEFAULT_LINE;
    // (1,0)–(2,0) 세로 합친 칸: 왼·위는 범위 가장자리, 아래는 범위 아래 가장자리(1)를 넘어 걸치므로 칠한다.
    assert_eq!(cell_paint(e.core_for_test(), &main_t(), 1, 0).6, [l, NO_SIDE, l, l]);
    assert_eq!(cell_paint(e.core_for_test(), &main_t(), 1, 1).6, [NO_SIDE, l, l, l]);
}

#[test]
fn border_neighbors_share_edges() {
    for hwpx in [false, true] {
        let mut e = DocEngine::open(&table_fixture2(hwpx)).unwrap();
        // 모든 칸에 배경을 칠하고 선을 모두 없앤 뒤(이웃 칸 값이 범위 칸과 다르게) 바깥 테두리를 친다.
        apply1(&mut e, fill(main_t(), rg(0, 0, 3, 3), Some("#e2efda")));
        apply1(&mut e, border(main_t(), rg(0, 0, 3, 3), BorderKind::None));
        let range = rg(1, 1, 2, 2);
        let p0 = paint_of(e.core_for_test(), table(e.core_for_test(), &main_t()));
        apply1(&mut e, border(main_t(), range, BorderKind::Outside));
        let p1 = paint_of(e.core_for_test(), table(e.core_for_test(), &main_t()));
        let l = DEFAULT_LINE;
        // 범위 밖 이웃: 범위와 맞닿은 변만 L이 되고, 다른 세 변·너비·배경은 그대로.
        // (칸, 바뀌는 변): (0,1) 아래, (1,0)rs2 오른, (1,3) 왼, (2,3) 왼, (3,1) 위, (3,2) 위.
        // (0,2)cs2의 아래 변은 고르지 않은 (1,3) 위까지 걸치므로 그대로 둔다(보이는 선은 (1,2)의 위가 긋는다).
        let shared: [((u16, u16), usize); 6] =
            [((0, 1), 3), ((1, 0), 1), ((1, 3), 0), ((2, 3), 0), ((3, 1), 2), ((3, 2), 2)];
        let t = table(e.core_for_test(), &main_t());
        for (a, b) in p0.iter().zip(&p1) {
            let mut want = a.clone();
            if in_range(a, &range) {
                let (r1, c1) = (a.0 + a.2 - 1, a.1 + a.3 - 1);
                if a.1 == range.left {
                    want.6[0] = l;
                }
                if c1 == range.right {
                    want.6[1] = l;
                }
                if a.0 == range.top {
                    want.6[2] = l;
                }
                if r1 == range.bottom {
                    want.6[3] = l;
                }
            } else if let Some((_, side)) = shared.iter().find(|((r, c), _)| idx_at(t, *r, *c) == idx_at(t, a.0, a.1)) {
                want.6[*side] = l;
            }
            assert_eq!(*b, want, "hwpx={hwpx}: 칸 ({},{})", a.0, a.1);
        }
    }
}

fn lined(t: TableRef, range: CellRange, kind: BorderKind, line: BorderLine) -> EditCmd {
    EditCmd::TableBorder { table: t, range, kind, line: Some(line) }
}

/// 표 `tr`에서 범위와 맞닿은 이웃 칸의 변을 모은다. 범위 밖까지 걸친 변은 그 선만 긋는 것이 아니므로 뺀다.
fn outer_sides(core: &DocumentCore, tr: &TableRef, r: &CellRange) -> Vec<Side> {
    let mut out = Vec::new();
    for p in paint_of(core, table(core, tr)).iter().filter(|p| !in_range(p, r)) {
        let (end_r, end_c) = (p.0 + p.2, p.1 + p.3);
        let (rows, cols) = (r.top <= p.0 && end_r <= r.bottom + 1, r.left <= p.1 && end_c <= r.right + 1);
        let on = [rows && p.1 == r.right + 1, rows && end_c == r.left, cols && p.0 == r.bottom + 1, cols && end_r == r.top];
        out.extend(on.iter().zip(p.6).filter(|(on, _)| **on).map(|(_, s)| s));
    }
    out
}

/// 종류·굵기·색이 범위의 칸과 맞닿은 이웃 칸, 저장본까지 그대로 간다. 되돌리면 받은 바이트다.
#[test]
fn chosen_line_reaches_the_saved_file() {
    use LineStyle::*;
    let styles = [(Solid, 1), (Dash, 2), (Dot, 3), (DashDot, 4), (DashDotDot, 5), (LongDash, 6), (Double, 8), (Triple, 11)];
    for hwpx in [false, true] {
        let mut e = save_engine(hwpx);
        let b0 = saved(&mut e).unwrap();
        for (k, (t, range)) in [(main_t(), rg(1, 1, 2, 2)), (inner_t(), rg(0, 0, 0, 1))].into_iter().enumerate() {
            for (i, (style, kind)) in styles.into_iter().enumerate() {
                // 굵기 열여섯이 두 표에 걸쳐 한 번씩 나온다.
                let width = (k * styles.len() + i) as u8;
                let color = format!("#{:02x}00{:02x}", 20 * i + 1, 255 - i);
                let line = BorderLine { style: Some(style), width: Some(width), color: Some(color.clone()) };
                let what = format!("hwpx={hwpx} 깊이={} {style:?} {width}", t.cell.len());
                apply_at(&mut e, lined(t.clone(), range, BorderKind::All, line), 1);
                let want: Side = (kind, width, (20 * i + 1) as u32 | ((255 - i) as u32) << 16);
                let core = e.core_for_test();
                for p in paint_of(core, table(core, &t)).iter().filter(|p| in_range(p, &range)) {
                    assert_eq!(p.6, [want; 4], "{what}");
                }
                let outer = outer_sides(core, &t, &range);
                assert!(!outer.is_empty() && outer.iter().all(|s| *s == want), "{what}: 맞닿은 변도 같다 {outer:?}");
                let out = saved(&mut e).unwrap_or_else(|why| panic!("{what}: 저장 거절 {why}"));
                assert_eq!(walk(&DocumentCore::from_bytes(&out).unwrap()), walk(e.core_for_test()), "{what}: 저장본");
            }
        }
        while e.undo(2).unwrap().is_some() {}
        assert!(saved(&mut e).unwrap() == b0, "hwpx={hwpx}: 모두 되돌린 바이트");
    }
}

/// 정하지 않은 값은 그 표에서 가장 많이 쓰인 선의 것이고, '바깥'은 가장자리만 긋는다.
#[test]
fn missing_line_values_come_from_the_table() {
    let mut e = DocEngine::open(&table_fixture2(false)).unwrap();
    let whole = rg(0, 0, 3, 3);
    let line = |style, width, color: Option<&str>| BorderLine { style, width, color: color.map(str::to_owned) };
    apply1(&mut e, lined(main_t(), whole, BorderKind::All, line(Some(LineStyle::Dot), Some(7), None)));
    apply1(&mut e, lined(main_t(), rg(1, 1, 2, 2), BorderKind::Outside, line(None, None, Some("#ff0000"))));
    let s = |r, c| cell_paint(e.core_for_test(), &main_t(), r, c).6;
    let (base, red) = ((3, 7, 0), (3, 7, 0xff));
    assert_eq!((s(1, 1), s(2, 2)), ([red, base, red, base], [base, red, base, red]));
    assert_eq!(s(0, 0), [base; 4]);
    let mut code = |l| e.apply(&[lined(main_t(), whole, BorderKind::All, l)], 0).expect_err("거절").code;
    assert_eq!(code(line(None, Some(16), None)), ErrorCode::BadArgs);
    assert_eq!(code(line(None, None, Some("red"))), ErrorCode::BadArgs);
}

/// 맞닿은 두 변의 값이 다른 문서(한컴이 만든 파일에 있다). 보이는 것은 굵은 쪽이라, 제 변이 이미 맞아도 이웃의 변까지 맞춘다.
#[test]
fn a_line_drawn_only_by_the_neighbor_is_replaced_too() {
    for hwpx in [false, true] {
        let mut core = DocumentCore::from_bytes(&table_fixture2(hwpx)).unwrap();
        let mine = idx_at(table(&core, &last_t()), 0, 0);
        let doc = core.document_mut();
        let Control::Table(t) = &mut doc.sections[0].paragraphs[last_t().para as usize].controls[last_t().control as usize] else { panic!("표") };
        let mut bf = doc.doc_info.border_fills[usize::from(t.cells[mine].border_fill_id) - 1].clone();
        bf.raw_data = None;
        bf.borders[1].line_type = BorderLineType::None;
        doc.doc_info.border_fills.push(bf);
        doc.doc_info.raw_stream_dirty = true;
        t.cells[mine].border_fill_id = doc.doc_info.border_fills.len() as u16;
        doc.sections[0].raw_stream = None;
        let o = if hwpx { core.export_hwpx_native().unwrap() } else { core.export_hwp_native().unwrap() };
        let mut e = DocEngine::open(&o).unwrap();
        let s = |e: &DocEngine| (cell_paint(e.core_for_test(), &last_t(), 0, 0).6[1], cell_paint(e.core_for_test(), &last_t(), 0, 1).6[0]);
        let first = s(&e);
        assert!(first.0 == NO_SIDE && first.1 != NO_SIDE, "hwpx={hwpx}: {first:?}");
        apply1(&mut e, border(last_t(), rg(0, 0, 0, 0), BorderKind::None));
        assert_eq!(s(&e), (NO_SIDE, NO_SIDE), "hwpx={hwpx}: 선 없음이면 이웃이 긋던 선도 사라진다");
        let rev = e.revision();
        apply1(&mut e, border(last_t(), rg(0, 0, 0, 0), BorderKind::None));
        assert_eq!(e.revision(), rev, "hwpx={hwpx}: 두 번째는 할 일이 없다");
        e.undo(1).unwrap().expect("되돌림");
        assert_eq!(s(&e), first, "hwpx={hwpx}: 이웃의 선도 되돌아온다");
    }
}

#[test]
fn common_line_default() {
    // 선이 하나도 없는 표 → 실선 0.12mm(굵기 번호 1) 검정.
    for t in [last_t(), inner_t()] {
        let mut e = DocEngine::open(&table_fixture2(false)).unwrap();
        apply1(&mut e, border(t.clone(), rg(0, 0, 1, 1), BorderKind::None));
        assert_eq!(common(e.core_for_test(), &t), DEFAULT_LINE, "시험 쪽 셈도 기본");
        apply1(&mut e, border(t.clone(), rg(0, 0, 0, 0), BorderKind::All));
        assert_eq!(cell_paint(e.core_for_test(), &t, 0, 0).6, [DEFAULT_LINE; 4], "{t:?}");
    }
}

// ---- 되돌리기 ----

#[test]
fn paint_undo_uses_snapshot_and_bytes() {
    for hwpx in [false, true] {
        let mut e = DocEngine::open(&table_fixture2(hwpx)).unwrap();
        let b0 = export(&e, hwpx);
        let w0 = walk(e.core_for_test());
        let n0 = e.core_for_test().document().doc_info.border_fills.len();
        // 새 배경 정의가 늘어난다 → 사본.
        apply_at(&mut e, fill(main_t(), rg(1, 1, 2, 2), Some("#fff2cc")), 0);
        let n1 = e.core_for_test().document().doc_info.border_fills.len();
        assert!(n1 > n0, "hwpx={hwpx}: 테두리·배경 정의가 늘었다");
        assert_eq!(e.last_applied_for_test()[0].undo, UndoView::Snapshot, "hwpx={hwpx}");
        e.undo(10_000).unwrap().expect("되돌림");
        assert_eq!(e.core_for_test().document().doc_info.border_fills.len(), n0);
        assert_eq!(walk(e.core_for_test()), w0, "hwpx={hwpx}");
        assert!(export(&e, hwpx) == b0, "hwpx={hwpx}: 사본으로 되돌린 뒤 바이트가 처음과 같다");
        // 이미 있는 정의를 다시 쓰면 DocInfo가 그대로 → 조각.
        apply_at(&mut e, fill(main_t(), rg(1, 1, 1, 1), Some("#fff2cc")), 20_000);
        let b1 = export(&e, hwpx);
        let w1 = walk(e.core_for_test());
        let n1 = e.core_for_test().document().doc_info.border_fills.len();
        apply_at(&mut e, fill(main_t(), rg(1, 2, 1, 2), Some("#fff2cc")), 30_000);
        assert_eq!(e.core_for_test().document().doc_info.border_fills.len(), n1, "hwpx={hwpx}: 같은 정의를 다시 쓴다");
        assert_eq!(e.last_applied_for_test()[0].undo, UndoView::Fragment { section: 0 }, "hwpx={hwpx}");
        e.undo(40_000).unwrap().expect("되돌림");
        assert_eq!(walk(e.core_for_test()), w1, "hwpx={hwpx}");
        assert!(export(&e, hwpx) == b1, "hwpx={hwpx}: 조각으로 되돌린 뒤 바이트가 그 앞과 같다");
        // 테두리도 같다.
        let b2 = export(&e, hwpx);
        apply_at(&mut e, border(main_t(), rg(0, 0, 0, 1), BorderKind::None), 50_000);
        e.undo(60_000).unwrap().expect("되돌림");
        assert!(export(&e, hwpx) == b2, "hwpx={hwpx}: 테두리 되돌린 뒤 바이트");
    }
}

#[test]
fn mixed_undo_redo_chain() {
    for hwpx in [false, true] {
        let mut e = DocEngine::open(&table_fixture2(hwpx)).unwrap();
        let b0 = export(&e, hwpx);
        let w0 = walk(e.core_for_test());
        let r = apply_at(&mut e, EditCmd::TableInsertRow { table: main_t(), row: 1, below: true }, 0);
        apply_at(&mut e, EditCmd::InsertText { at: r.caret.pos, text: "새칸".into() }, 10_000);
        let r = apply_at(&mut e, fill(main_t(), rg(2, 1, 2, 2), Some("#d9d9d9")), 20_000);
        assert_eq!(e.last_applied_for_test()[0].undo, UndoView::Snapshot);
        apply_at(&mut e, EditCmd::InsertText { at: r.caret.pos, text: "회색".into() }, 30_000);
        let w4 = walk(e.core_for_test());
        let b4 = export(&e, hwpx);
        let mut now = 40_000;
        let mut step = |e: &mut DocEngine, undo: bool| {
            now += 10_000;
            let r = if undo { e.undo(now) } else { e.redo(now) };
            r.unwrap().expect("한 걸음");
        };
        for _ in 0..4 {
            step(&mut e, true);
        }
        assert_eq!(walk(e.core_for_test()), w0, "hwpx={hwpx}: 처음");
        for _ in 0..4 {
            step(&mut e, false);
        }
        assert_eq!(walk(e.core_for_test()), w4, "hwpx={hwpx}: 다시 한 뒤");
        assert!(export(&e, hwpx) == b4, "hwpx={hwpx}: 다시 한 뒤 바이트");
        for _ in 0..4 {
            step(&mut e, true);
        }
        assert_eq!(walk(e.core_for_test()), w0, "hwpx={hwpx}");
        assert!(export(&e, hwpx) == b0, "hwpx={hwpx}: 처음과 바이트가 같다");
    }
}

// ---- 칸 안 표·hwpx ----

#[test]
fn nested_paint() {
    for hwpx in [false, true] {
        let mut e = DocEngine::open(&table_fixture2(hwpx)).unwrap();
        let outer0 = paint_of(e.core_for_test(), table(e.core_for_test(), &main_t()));
        let inner0 = paint_of(e.core_for_test(), table(e.core_for_test(), &inner_t()));
        let r = apply1(&mut e, fill(inner_t(), rg(0, 0, 1, 1), Some("#e2efda")));
        assert_eq!(r.cells, Some(CellSel { table: inner_t(), range: rg(0, 0, 1, 1) }));
        assert_eq!(r.caret.pos, start_of(&inner_t(), 0));
        apply1(&mut e, border(inner_t(), rg(0, 0, 0, 1), BorderKind::None));
        let inner1 = paint_of(e.core_for_test(), table(e.core_for_test(), &inner_t()));
        for (a, b) in inner0.iter().zip(&inner1) {
            assert_eq!(b.5.as_deref(), Some("#e2efda"), "hwpx={hwpx}");
            assert_eq!(a.4, b.4, "너비 그대로");
            if a.0 == 0 {
                assert_eq!(b.6, [NO_SIDE; 4], "hwpx={hwpx}: 위 줄 선 없음");
            } else {
                // 아래 줄은 위 줄과 맞닿은 위 변만 바뀐다.
                assert_eq!([b.6[0], b.6[1], b.6[3]], [a.6[0], a.6[1], a.6[3]], "hwpx={hwpx}");
                assert_eq!(b.6[2], NO_SIDE, "hwpx={hwpx}: 공유 변");
            }
        }
        assert_eq!(
            paint_of(e.core_for_test(), table(e.core_for_test(), &main_t())),
            outer0,
            "hwpx={hwpx}: 바깥 표 칸은 그대로"
        );
        let d = reopen(&e, hwpx);
        assert_eq!(paint_of(&d, table(&d, &inner_t())), inner1, "hwpx={hwpx}: 다시 열어도 같다");
        // 되돌리면 처음.
        e.undo(10_000).unwrap().expect("되돌림");
        e.undo(20_000).unwrap().expect("되돌림");
        assert_eq!(paint_of(e.core_for_test(), table(e.core_for_test(), &inner_t())), inner0);
    }
}

#[test]
fn hwpx_paint_model() {
    let mut e = DocEngine::open(&table_fixture2(true)).unwrap();
    apply1(&mut e, fill(last_t(), rg(0, 0, 0, 1), Some("#fce4d6")));
    apply1(&mut e, border(last_t(), rg(1, 0, 1, 1), BorderKind::None));
    let p = paint_of(e.core_for_test(), table(e.core_for_test(), &last_t()));
    let l = DEFAULT_LINE;
    for c in &p {
        if c.0 == 0 {
            assert_eq!(c.5.as_deref(), Some("#fce4d6"));
            // 위 줄은 아래 변만 없어졌다(아래 줄과 맞닿음).
            assert_eq!(c.6[3], NO_SIDE);
            assert_eq!(c.6[2], l);
        } else {
            assert_eq!(c.5, None);
            assert_eq!(c.6, [NO_SIDE; 4]);
        }
    }
    let d = reopen(&e, true);
    assert_eq!(paint_of(&d, table(&d, &last_t())), p, "hwpx R1을 다시 열어도 같다");
}

#[test]
#[ignore = "측정: cargo test --test table_paint -- --ignored paint_big_table_timing --nocapture"]
fn paint_big_table_timing() {
    use std::time::Instant;
    for hwpx in [false, true] {
        let mut e = DocEngine::open(&big_table_fixture(hwpx, 300)).unwrap();
        e.ensure_base_for_test().expect("기준");
        let t = PicRef { section: 0, para: 1, cell: Vec::new(), control: 0 };
        let t1 = Instant::now();
        apply1(&mut e, fill(t.clone(), rg(0, 0, 299, 9), Some("#fff2cc")));
        eprintln!("big table hwpx={hwpx}: 전체 배경 {:?}", t1.elapsed());
        let t2 = Instant::now();
        apply_at(&mut e, border(t.clone(), rg(0, 0, 299, 9), BorderKind::None), 10_000);
        eprintln!("big table hwpx={hwpx}: 테두리 없애기 {:?}", t2.elapsed());
        let t3 = Instant::now();
        e.undo(20_000).unwrap().expect("되돌림");
        e.undo(30_000).unwrap().expect("되돌림");
        eprintln!("big table hwpx={hwpx}: 되돌리기 둘 {:?}", t3.elapsed());
    }
}

// ---- 보이는 선 ----

/// 첫 쪽에 그려진 곧은 선: (x1, y1, x2, y2, 색, 굵기).
type Drawn = (f32, f32, f32, f32, String, f32);

fn drawn_lines(core: &DocumentCore) -> Vec<Drawn> {
    let svg = core.render_page_svg_native(0).expect("그리기");
    let attr = |tag: &str, k: &str| tag.split(&format!(" {k}=\"")).nth(1).and_then(|v| v.split('"').next()).unwrap_or_default().to_owned();
    let n = |tag: &str, k: &str| attr(tag, k).parse::<f32>().unwrap_or(f32::NAN);
    svg.split("<line").skip(1)
        .map(|t| t.split('>').next().unwrap_or_default())
        .map(|t| (n(t, "x1"), n(t, "y1"), n(t, "x2"), n(t, "y2"), attr(t, "stroke"), n(t, "stroke-width")))
        .collect()
}

/// 칸 (r, c)의 네 변 가운데에 보이는 선(왼, 오른, 위, 아래). 없으면 None.
fn seen_sides(e: &mut DocEngine, t: &TableRef, r: u16, c: u16) -> [Option<(String, i32)>; 4] {
    let item = e.tables(&[0]).unwrap().pages.remove(0).tables.into_iter().find(|x| x.at == *t).expect("표");
    let b = item.cells.iter().find(|b| (b.row, b.col) == (r, c)).expect("칸");
    let (cx, cy) = (b.x + b.w / 2.0, b.y + b.h / 2.0);
    let lines = drawn_lines(e.core_for_test());
    let on = |x: f32, y: f32| {
        let hit = |l: &&Drawn| (l.0.min(l.2) - 1.5..=l.0.max(l.2) + 1.5).contains(&x) && (l.1.min(l.3) - 1.5..=l.1.max(l.3) + 1.5).contains(&y);
        lines.iter().find(hit).map(|l| (l.4.clone(), (l.5 * 100.0).round() as i32))
    };
    [on(b.x, cy), on(b.x + b.w, cy), on(cx, b.y), on(cx, b.y + b.h)]
}

/// 큰 표의 본문을 고친 문서. `edit`는 끝 2×2 표를 고친다.
fn with_last_table(hwpx: bool, edit: impl Fn(&mut Table, &mut Vec<BorderFill>)) -> Vec<u8> {
    let mut core = DocumentCore::from_bytes(&table_fixture2(hwpx)).unwrap();
    let doc = core.document_mut();
    let Control::Table(t) = &mut doc.sections[0].paragraphs[last_t().para as usize].controls[last_t().control as usize] else { panic!("표") };
    edit(t, &mut doc.doc_info.border_fills);
    doc.doc_info.raw_stream_dirty = true;
    doc.sections[0].raw_stream = None;
    if hwpx { core.export_hwpx_native().unwrap() } else { core.export_hwp_native().unwrap() }
}

fn line(style: LineStyle, width: u8, color: &str) -> BorderLine {
    BorderLine { style: Some(style), width: Some(width), color: Some(color.to_owned()) }
}

/// 고른 칸보다 길게 걸친 합친 이웃이 있어도, 고르지 않은 칸 옆의 선은 그대로 보인다.
#[test]
fn a_merged_neighbor_keeps_the_line_beside_the_other_cells() {
    // (합칠 칸, 고를 칸, 고른 칸의 바뀔 변, 그대로여야 할 칸과 변)
    let cases = [(rg(0, 1, 1, 1), (0, 0), 1, (1, 0)), (rg(1, 0, 1, 1), (0, 0), 3, (0, 1))];
    let color = |c: &str, w: i32| Some((c.to_owned(), w));
    for hwpx in [false, true] {
        for (merged, me, side, other) in cases {
            for drawn_by_neighbor in [false, true] {
                let o = {
                    let mut e = DocEngine::open(&with_last_table(hwpx, |_, _| ())).unwrap();
                    apply1(&mut e, EditCmd::TableMerge { table: last_t(), range: merged });
                    let mut core = DocumentCore::from_bytes(&export(&e, hwpx)).unwrap();
                    if drawn_by_neighbor {
                        // 고르지 않은 칸의 제 변은 '없음'이고 합친 이웃만 긋는다.
                        let i = idx_at(table(&core, &last_t()), other.0, other.1);
                        set_side(&mut core, &last_t(), i, side, |b| b.line_type = BorderLineType::None);
                    }
                    if hwpx { core.export_hwpx_native().unwrap() } else { core.export_hwp_native().unwrap() }
                };
                let mut e = DocEngine::open(&o).unwrap();
                e.ensure_base_for_test().unwrap();
                let was = seen_sides(&mut e, &last_t(), other.0, other.1);
                assert_eq!(was, std::array::from_fn(|_| color("#000000", 48)), "hwpx={hwpx}");
                let one = rg(me.0, me.1, me.0, me.1);
                let red = |w| lined(last_t(), one, BorderKind::Outside, line(LineStyle::Solid, w, "#ff0000"));
                for (cmd, want) in [(red(10), color("#ff0000", 384)), (red(1), color("#ff0000", 48)), (border(last_t(), one, BorderKind::None), None)] {
                    let what = format!("hwpx={hwpx} {merged:?} 이웃만={drawn_by_neighbor} {cmd:?}");
                    let mut e = DocEngine::open(&o).unwrap();
                    e.ensure_base_for_test().unwrap();
                    apply1(&mut e, cmd.clone());
                    let mut back = DocEngine::open(&saved(&mut e).unwrap_or_else(|why| panic!("{what}: 저장 거절 {why}"))).unwrap();
                    for e in [&mut e, &mut back] {
                        assert_eq!(seen_sides(e, &last_t(), me.0, me.1)[side], want, "{what}: 고른 칸");
                        let now = seen_sides(e, &last_t(), other.0, other.1);
                        assert_eq!(now[side], was[side], "{what}: 고르지 않은 칸");
                    }
                    let rev = e.revision();
                    apply1(&mut e, cmd);
                    assert_eq!(e.revision(), rev, "{what}: 두 번째는 할 일이 없다");
                    e.undo(1).unwrap().expect("되돌림");
                    assert!(saved(&mut e).unwrap() == o, "{what}: 되돌리면 받은 바이트");
                }
            }
        }
    }
}

/// 칸 하나의 한 변만 고친 새 테두리 정의를 준다.
fn set_side(core: &mut DocumentCore, tr: &TableRef, cell: usize, side: usize, edit: impl Fn(&mut rhwp::model::style::BorderLine)) {
    let doc = core.document_mut();
    let Control::Table(t) = &mut doc.sections[0].paragraphs[tr.para as usize].controls[tr.control as usize] else { panic!("표") };
    let mut bf = doc.doc_info.border_fills[usize::from(t.cells[cell].border_fill_id) - 1].clone();
    bf.raw_data = None;
    edit(&mut bf.borders[side]);
    doc.doc_info.border_fills.push(bf);
    doc.doc_info.raw_stream_dirty = true;
    t.cells[cell].border_fill_id = doc.doc_info.border_fills.len() as u16;
    doc.sections[0].raw_stream = None;
}

/// 칸 사이에 간격이 있는 표는 칸마다 제 네 변을 긋는다. 고른 칸의 변만 바뀌고 이웃 칸의 변은 값까지 그대로다.
#[test]
fn cells_with_space_between_keep_their_own_lines() {
    for hwpx in [false, true] {
        for merged in [false, true] {
            let o = {
                let mut e = DocEngine::open(&with_last_table(hwpx, |t, _| t.cell_spacing = 600)).unwrap();
                if merged {
                    apply1(&mut e, EditCmd::TableMerge { table: last_t(), range: rg(0, 1, 1, 1) });
                }
                export(&e, hwpx)
            };
            let sides_now = |e: &DocEngine| -> Vec<[Side; 4]> { paint_of(e.core_for_test(), table(e.core_for_test(), &last_t())).into_iter().map(|c| c.6).collect() };
            let one = rg(0, 0, 0, 0);
            let red = lined(last_t(), one, BorderKind::Outside, line(LineStyle::Solid, 10, "#ff0000"));
            for (cmd, want) in [(border(last_t(), one, BorderKind::None), None), (red, Some(("#ff0000".to_owned(), 384)))] {
                let what = format!("hwpx={hwpx} 합침={merged} {cmd:?}");
                let mut e = DocEngine::open(&o).unwrap();
                e.ensure_base_for_test().unwrap();
                assert_eq!(table(e.core_for_test(), &last_t()).cell_spacing, 600, "{what}");
                let (was, below) = (sides_now(&e), seen_sides(&mut e, &last_t(), 1, 0));
                assert!(below.iter().all(Option::is_some), "{what}: 칸마다 네 변이 보인다 {below:?}");
                apply1(&mut e, cmd);
                let mut back = DocEngine::open(&saved(&mut e).unwrap_or_else(|why| panic!("{what}: 저장 거절 {why}"))).unwrap();
                for e in [&mut e, &mut back] {
                    assert_eq!(seen_sides(e, &last_t(), 0, 0), std::array::from_fn(|_| want.clone()), "{what}: 고른 칸");
                    assert_eq!(sides_now(e)[1..], was[1..], "{what}: 다른 칸의 변");
                    assert_eq!(seen_sides(e, &last_t(), 1, 0), below, "{what}: 아래 칸");
                }
                e.undo(1).unwrap().expect("되돌림");
                assert!(saved(&mut e).unwrap() == o, "{what}: 되돌리면 받은 바이트");
            }
        }
    }
}

/// 합친 칸이 엇갈려 어떤 값으로도 고르지 않은 선을 지킬 수 없으면, 아무것도 바꾸지 않고 거절한다.
#[test]
fn a_border_that_would_move_other_lines_is_refused() {
    for hwpx in [false, true] {
        let mut e = DocEngine::open(&with_last_table(hwpx, |_, _| ())).unwrap();
        apply1(&mut e, EditCmd::TableInsertCol { table: last_t(), col: 1, right: true });
        apply1(&mut e, EditCmd::TableMerge { table: last_t(), range: rg(0, 0, 0, 1) });
        apply1(&mut e, EditCmd::TableMerge { table: last_t(), range: rg(1, 1, 1, 2) });
        let mut core = DocumentCore::from_bytes(&export(&e, hwpx)).unwrap();
        let at = |core: &DocumentCore, r, c| idx_at(table(core, &last_t()), r, c);
        let (wide, right) = (at(&core, 0, 0), at(&core, 0, 2));
        set_side(&mut core, &last_t(), wide, 3, |b| b.width = 6);
        set_side(&mut core, &last_t(), right, 3, |b| b.line_type = BorderLineType::None);
        let o = if hwpx { core.export_hwpx_native().unwrap() } else { core.export_hwp_native().unwrap() };
        let mut e = DocEngine::open(&o).unwrap();
        e.ensure_base_for_test().unwrap();
        let rev = e.revision();
        let err = e.apply(&[border(last_t(), rg(1, 0, 1, 0), BorderKind::None)], 0).expect_err("거절");
        assert_eq!((err.code, e.revision()), (ErrorCode::BadArgs, rev), "hwpx={hwpx}");
        assert!(e.undo(1).unwrap().is_none() && saved(&mut e).unwrap() == o, "hwpx={hwpx}: 문서는 그대로다");
        // 맞닿은 칸까지 고르면 된다.
        apply1(&mut e, border(last_t(), rg(0, 0, 1, 2), BorderKind::None));
    }
}

/// 셀 영역(cellzone)의 테두리는 칸의 선을 덮는다. 고른 변은 새 선으로 보이고, 고르지 않은 변은 영역이 긋던 선 그대로다.
#[test]
fn a_zone_border_gives_way_to_the_chosen_line() {
    let blue = || Some(("#0000ff".to_owned(), 144));
    for hwpx in [false, true] {
        let o = with_last_table(hwpx, |t, fills| {
            let side = rhwp::model::style::BorderLine { line_type: BorderLineType::Solid, width: 6, color: 0x00ff_0000 };
            fills.push(BorderFill { borders: [side; 4], ..Default::default() });
            t.zones = vec![TableZone { start_row: 0, start_col: 0, end_row: 1, end_col: 1, border_fill_id: fills.len() as u16 }];
        });
        let mut e = DocEngine::open(&o).unwrap();
        assert_eq!(seen_sides(&mut e, &last_t(), 0, 0)[0], blue(), "hwpx={hwpx}: 영역이 바깥 선을 긋는다");
        let dots = lined(last_t(), rg(0, 0, 1, 1), BorderKind::Outside, line(LineStyle::Dot, 10, "#ff0000"));
        let top = lined(last_t(), rg(0, 0, 0, 0), BorderKind::Outside, line(LineStyle::Solid, 10, "#ff0000"));
        let red = || Some(("#ff0000".to_owned(), 384));
        // (명령, (0,0)의 왼·위, (1,1)의 오른·아래)
        for (cmd, first, last) in [
            (border(last_t(), rg(0, 0, 1, 1), BorderKind::None), None, None),
            (dots, red(), red()),
            (top, red(), blue()),
        ] {
            let what = format!("hwpx={hwpx} {cmd:?}");
            let mut e = DocEngine::open(&o).unwrap();
            e.ensure_base_for_test().unwrap();
            apply1(&mut e, cmd.clone());
            let mut back = DocEngine::open(&saved(&mut e).unwrap_or_else(|why| panic!("{what}: 저장 거절 {why}"))).unwrap();
            for e in [&mut e, &mut back] {
                let (a, b) = (seen_sides(e, &last_t(), 0, 0), seen_sides(e, &last_t(), 1, 1));
                assert_eq!([&a[0], &a[2]], [&first; 2], "{what}: 왼쪽 위 칸");
                assert_eq!([&b[1], &b[3]], [&last; 2], "{what}: 오른쪽 아래 칸");
            }
            let rev = e.revision();
            apply1(&mut e, cmd);
            assert_eq!(e.revision(), rev, "{what}: 두 번째는 할 일이 없다");
            e.undo(1).unwrap().expect("되돌림");
            assert!(saved(&mut e).unwrap() == o, "{what}: 되돌리면 받은 바이트");
        }
    }
}

// ---- 저장(T9): 칠한 뒤 제품 저장 길은 hwp·hwpx 모두 저장되고, 다시 연 표가 R1과 같다 ----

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
fn save_after_paint_equals_r1() {
    let cmds = [
        fill(main_t(), rg(1, 1, 2, 2), Some("#fff2cc")),
        border(main_t(), rg(1, 1, 2, 2), BorderKind::None),
        border(main_t(), rg(0, 0, 3, 3), BorderKind::Outside),
        fill(inner_t(), rg(0, 0, 1, 1), Some("#ddebf7")),
        border(last_t(), rg(0, 0, 0, 0), BorderKind::None),
    ];
    for hwpx in [false, true] {
        for cmd in &cmds {
            let mut e = save_engine(hwpx);
            // Outside만으로는 할 일이 없으니 선을 먼저 없앤다.
            if matches!(cmd, EditCmd::TableBorder { kind: BorderKind::Outside, .. }) {
                apply1(&mut e, border(main_t(), rg(0, 0, 3, 3), BorderKind::None));
            }
            apply_at(&mut e, cmd.clone(), 10_000);
            let out = saved(&mut e).unwrap_or_else(|why| panic!("hwpx={hwpx} {cmd:?}: 저장 거절 {why}"));
            let d = DocumentCore::from_bytes(&out).expect("다시 열기");
            let r1 = DocumentCore::from_bytes(&export(&e, hwpx)).expect("R1 다시 열기");
            assert_eq!(walk(&d), walk(&r1), "hwpx={hwpx} {cmd:?}: 저장한 표가 R1과 같다");
        }
    }
}
