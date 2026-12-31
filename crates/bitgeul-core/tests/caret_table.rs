//! 표를 지나는 위아래 화살표: 같은 칸의 줄, 같은 열의 아래(위) 칸, 표 밖의 차례다. 옆 칸이 더 높아도, 칸의 글이 가운데나 아래에 놓여도,
//! 칸을 합쳤어도, 파일의 형식이 달라도 같다.
//! `cargo test -p bitgeul-core --all-features --test caret_table`
#![cfg(feature = "testkit")]

use std::sync::Arc;
use std::time::Duration;

use bitgeul_core::config::CoreConfig;
use bitgeul_core::engine::DocEngine;
use bitgeul_core::protocol::{CaretRect, CellAlign, CellRange, CellStep, DocStatus, EditCmd, Motion, TableRef, TextPos};
use bitgeul_core::session::DocManager;
use bitgeul_core::testkit::{edit_fixture, edit_fixture_hwpx, make_odt_with_content, odt_content_xml, paged_table_fixture, table_fixture2, EditFixture};
use rhwp::model::control::Control;
use rhwp::model::table::Table;

/// 앱과 같은 길로 열어 핵심부에서 본다.
fn with(name: &str, bytes: &[u8], f: impl FnOnce(&mut DocEngine) + Send + 'static) {
    let (dir, data) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let mut cfg = CoreConfig::new(data.path().to_path_buf());
    cfg.temp_roots = Vec::new();
    let m = DocManager::with_config(Arc::new(cfg));
    let path = dir.path().join(name);
    std::fs::write(&path, bytes).unwrap();
    let s = m.open_path(&path);
    let s = m.wait_settled(&s.doc_id, Duration::from_secs(60)).unwrap();
    assert!(matches!(s.status, DocStatus::Ready { .. }), "{name}: {s:?}");
    m.engine_for_test(&s.doc_id, f).unwrap();
}

fn body(para: u32, offset: u32) -> TextPos {
    TextPos { section: 0, para, offset, cell: Vec::new() }
}

/// 본문 문단 `host`에 놓인 첫 표의 칸.
fn cell(host: u32, cell: u32) -> TextPos {
    TextPos { cell: vec![CellStep { control: 0, cell, para: 0 }], ..body(host, 0) }
}

/// 시험 표의 칸: 왼쪽 위 (행, 열), 걸친 (행, 열) 수, 줄 수.
type Slot = ((u16, u16), (u16, u16), usize);

/// 옆 칸이 더 높은 행이 처음과 가운데와 끝에 있는 표.
const PLAIN: [Slot; 6] = [((0, 0), (1, 1), 3), ((0, 1), (1, 1), 1), ((1, 0), (1, 1), 1), ((1, 1), (1, 1), 4), ((2, 0), (1, 1), 1), ((2, 1), (1, 1), 5)];

/// 옆으로 합친 칸과 아래로 합친 칸이 있는 표.
const MERGED: [Slot; 9] = [
    ((0, 0), (1, 1), 1),
    ((0, 1), (1, 1), 3),
    ((0, 2), (1, 1), 2),
    ((1, 0), (1, 2), 2),
    ((1, 2), (1, 1), 4),
    ((2, 0), (1, 1), 2),
    ((2, 1), (2, 1), 5),
    ((2, 2), (1, 1), 1),
    ((3, 0), (1, 1), 3),
];
/// 위 표의 마지막 칸.
const LAST: Slot = ((3, 2), (1, 1), 1);

fn text_of(slot: &Slot) -> Vec<String> {
    (0..slot.2).map(|i| format!("줄{}{}{i}", slot.0 .0, slot.0 .1)).collect()
}

fn size(slots: &[Slot]) -> (u16, u16) {
    let end = |f: fn(&Slot) -> u16| slots.iter().map(f).max().unwrap();
    (end(|s| s.0 .0 + s.1 .0), end(|s| s.0 .1 + s.1 .1))
}

fn slot_at(slots: &[Slot], row: u16, col: u16) -> &Slot {
    let on = |s: &&Slot| (s.0 .0..s.0 .0 + s.1 .0).contains(&row) && (s.0 .1..s.0 .1 + s.1 .1).contains(&col);
    slots.iter().find(on).unwrap()
}

fn as_md(slots: &[Slot]) -> Vec<u8> {
    let (rows, cols) = size(slots);
    let mut out = String::from("앞 문단\n\n");
    for r in 0..rows {
        let line: Vec<String> = (0..cols).map(|c| text_of(slot_at(slots, r, c)).join("<br>")).collect();
        out += &format!("| {} |\n{}", line.join(" | "), if r == 0 { "|---|---|\n" } else { "" });
    }
    (out + "\n뒤 문단\n").into_bytes()
}

fn odt_table(slots: &[Slot], style: &str) -> String {
    let (rows, cols) = size(slots);
    let mut out = format!("<table:table><table:table-column table:number-columns-repeated=\"{cols}\"/>");
    for r in 0..rows {
        out += "<table:table-row>";
        for c in 0..cols {
            let s = slot_at(slots, r, c);
            if s.0 != (r, c) {
                out += "<table:covered-table-cell/>";
                continue;
            }
            let lines = text_of(s).join("<text:line-break/>");
            let (down, right) = s.1;
            out += &format!("<table:table-cell table:style-name=\"{style}\" table:number-rows-spanned=\"{down}\" table:number-columns-spanned=\"{right}\" office:value-type=\"string\"><text:p>{lines}</text:p></table:table-cell>");
        }
        out += "</table:table-row>";
    }
    out + "</table:table>"
}

fn as_odt(slots: &[Slot], align: CellAlign) -> Vec<u8> {
    let align = match align {
        CellAlign::Top => "top",
        CellAlign::Middle => "middle",
        CellAlign::Bottom => "bottom",
    };
    let style = format!("<office:automatic-styles><style:style style:name=\"C\" style:family=\"table-cell\"><style:table-cell-properties style:vertical-align=\"{align}\"/></style:style></office:automatic-styles>");
    let xml = odt_content_xml(&format!("<text:p>앞 문단</text:p>{}<text:p>뒤 문단</text:p>", odt_table(slots, "C")));
    make_odt_with_content(&xml.replace("<office:automatic-styles/>", &style))
}

/// 한글 문서의 문단 1 자리에 표를 넣고 칸을 채운다.
fn fill(e: &mut DocEngine, slots: &[Slot], align: CellAlign) {
    let (rows, cols) = size(slots);
    let mut run = |c: EditCmd| e.apply(std::slice::from_ref(&c), 0).unwrap_or_else(|x| panic!("{c:?} {x:?}")).caret.pos;
    let host = run(EditCmd::TableCreate { at: body(1, 0), rows, cols }).para;
    let table = TableRef { section: 0, para: host, cell: Vec::new(), control: 0 };
    for s in slots.iter().filter(|s| s.1 != (1, 1)) {
        run(EditCmd::TableMerge { table: table.clone(), range: CellRange { top: s.0 .0, left: s.0 .1, bottom: s.0 .0 + s.1 .0 - 1, right: s.0 .1 + s.1 .1 - 1 } });
    }
    run(EditCmd::TableAlign { table, range: CellRange { top: 0, left: 0, bottom: rows - 1, right: cols - 1 }, align });
    for (i, s) in (0u32..).zip(slots) {
        // 줄바꿈은 혼자 넣는다.
        let mut at = cell(host, i);
        for (n, line) in text_of(s).into_iter().enumerate() {
            for text in [if n > 0 { "\n" } else { "" }, &line].into_iter().filter(|t| !t.is_empty()) {
                at = run(EditCmd::InsertText { at, text: text.into() });
            }
        }
    }
}

/// 본문 문단마다 표가 있으면 그 문단 번호.
fn hosts(e: &DocEngine) -> Vec<u32> {
    let paras = &e.core_for_test().document().sections[0].paragraphs;
    (0u32..).zip(paras).filter(|(_, p)| p.controls.iter().any(|c| matches!(c, Control::Table(_)))).map(|(i, _)| i).collect()
}

fn table<'a>(e: &'a DocEngine, at: &TextPos, depth: usize) -> &'a Table {
    let mut para = &e.core_for_test().document().sections[at.section as usize].paragraphs[at.para as usize];
    for (i, s) in at.cell.iter().enumerate() {
        let Control::Table(t) = &para.controls[s.control as usize] else { panic!("표가 아님") };
        if i == depth {
            return t;
        }
        para = &t.cells[s.cell as usize].paragraphs[s.para as usize];
    }
    panic!("표 밖 {at:?}")
}

/// 화면처럼 자리와 가로 자리를 이어 주며 더 가지 않을 때까지 누른다.
fn walk(name: &str, e: &mut DocEngine, start: TextPos, x: Option<f32>, m: Motion) -> Vec<(TextPos, CaretRect)> {
    let rect = e.caret_rect(&start).unwrap().unwrap_or_else(|| panic!("{name}: 커서가 없음 {start:?}"));
    let (mut x, mut out) = (x, vec![(start, rect)]);
    loop {
        let (at, from) = out.last().unwrap().clone();
        let to = e.move_caret(&at, m, x).unwrap();
        let rect = to.rect.unwrap_or_else(|| panic!("{name}: 커서가 없음 {:?}", to.pos));
        if to.pos == at || (m == Motion::Down && to.pos.cell == at.cell && to.pos.offset > at.offset && (rect.page, rect.y) == (from.page, from.y)) {
            return out;
        }
        if m == Motion::Up && at.cell.is_empty() && at.para == 0 && to.pos == body(0, 0) {
            return out;
        }
        let (a, b) = ((from.page, from.y), (rect.page, rect.y));
        // 글 없이 표만 든 문단에 선 커서는 그 표의 왼쪽 위에 그려진다. 아래로 가면 바로 그 표의 첫 줄이다.
        let enters = at.cell.is_empty() && !to.pos.cell.is_empty() && to.pos.para == at.para && b == a;
        assert!(if m == Motion::Down { b > a || enters } else { b < a }, "{name} {m:?}: {at:?} {a:?} → {:?} {b:?}", to.pos);
        assert!(out.len() < 2000, "{name}: 끝나지 않는다");
        x = to.preferred_x;
        out.push((to.pos, rect));
    }
}

/// 표를 지나는 동안 (칸, 줄 수)의 차례.
fn cells(path: &[(TextPos, CaretRect)]) -> Vec<(u32, usize)> {
    let mut out: Vec<(u32, usize)> = Vec::new();
    for s in path.iter().filter_map(|(p, _)| p.cell.first()) {
        match out.last_mut().filter(|l| l.0 == s.cell) {
            Some(l) => l.1 += 1,
            None => out.push((s.cell, 1)),
        }
    }
    out
}

/// 표 위와 아래 문단의 줄 처음에서 떠나면 첫 열을 지난다. 그 가로 자리는 칸 밖이다. 다른 열은 그 칸의 가로 자리로 떠난다.
fn goes_down_each_column(name: &str, slots: &'static [Slot], e: &mut DocEngine) {
    let host = hosts(e)[0];
    let (rows, cols) = size(slots);
    let last = e.core_for_test().document().sections[0].paragraphs.len() as u32 - 1;
    for from in std::iter::once(None).chain((0..cols).map(Some)) {
        let col = from.unwrap_or(0);
        let own = slots.iter().position(|s| s.0 .1 == col && s.1 .1 == 1).unwrap() as u32;
        let x = from.map(|_| e.caret_rect(&cell(host, own)).unwrap().unwrap().x + 1.0);
        let mut want: Vec<(u32, usize)> = (0..rows)
            .map(|r| slot_at(slots, r, col))
            .map(|s| (slots.iter().position(|o| o.0 == s.0).unwrap() as u32, s.2))
            .collect();
        want.dedup();
        let down = walk(name, e, body(host - 1, 0), x, Motion::Down);
        assert_eq!(cells(&down), want, "{name} {from:?}열 아래로");
        assert!(down.last().unwrap().0.para > host, "{name} {from:?}열: 표 밖으로 {down:?}");
        let up = walk(name, e, body(last, 0), x, Motion::Up);
        want.reverse();
        assert_eq!(cells(&up), want, "{name} {from:?}열 위로");
        assert!(up.last().unwrap().0.para < host, "{name} {from:?}열: 표 밖으로 {up:?}");
        for (at, _) in down.iter().chain(&up) {
            assert!(at.para != host || !at.cell.is_empty(), "{name}: 표를 품은 문단에 섬 {at:?}");
        }
    }
}

#[test]
fn arrows_keep_the_column_whatever_the_next_cell_looks_like() {
    let plain = EditFixture::Plain { pages: 1 };
    let merged: &'static [Slot] = Box::leak([&MERGED[..], &[LAST]].concat().into_boxed_slice());
    with("표.md", &as_md(&PLAIN), |e| goes_down_each_column("md", &PLAIN, e));
    for align in [CellAlign::Top, CellAlign::Middle, CellAlign::Bottom] {
        for slots in [&PLAIN[..], merged] {
            let name = format!("{align:?} {}칸", slots.len());
            for (file, bytes) in [("표.odt", as_odt(slots, align)), ("표.hwp", edit_fixture(plain)), ("표.hwpx", edit_fixture_hwpx(plain))] {
                let name = format!("{file} {name}");
                with(file, &bytes, move |e| {
                    if !file.ends_with("odt") {
                        fill(e, slots, align);
                    }
                    goes_down_each_column(&name, slots, e);
                });
            }
        }
    }
}

/// 길마다: 표에 있는 동안 모든 걸음의 칸이 한 열을 함께 덮고, 지난 칸들이 모든 행을 덮는다.
fn keeps_columns(name: &str, e: &DocEngine, path: &[(TextPos, CaretRect)]) {
    let deepest = path.iter().map(|(p, _)| p.cell.len()).max().unwrap();
    for depth in 0..deepest {
        let tables = path.iter().map(|(p, _)| p).filter(|p| p.cell.len() > depth);
        let mut groups: Vec<Vec<&TextPos>> = Vec::new();
        let key = |p: &TextPos| (p.section, p.para, p.cell[..depth].to_vec(), p.cell[depth].control);
        for p in tables {
            match groups.last_mut().filter(|g| key(g[0]) == key(p)) {
                Some(g) => g.push(p),
                None => groups.push(vec![p]),
            }
        }
        for g in groups {
            let t = table(e, g[0], depth);
            let on: Vec<_> = g.iter().map(|p| &t.cells[p.cell[depth].cell as usize]).collect();
            let left = on.iter().map(|c| c.col).max().unwrap();
            let right = on.iter().map(|c| c.col + c.col_span).min().unwrap();
            assert!(left < right, "{name}: 열이 바뀜 {g:?}");
            for row in 0..t.row_count {
                assert!(on.iter().any(|c| (c.row..c.row + c.row_span).contains(&row)), "{name}: {row}행을 건너뜀 {g:?}");
            }
        }
    }
}

/// 처음부터 아래로 끝까지, 끝부터 위로 처음까지. 떠나는 문단의 표(문서의 맨 앞이나 맨 끝에 놓인 표)에는 들지 않는다.
fn walks_through(name: &str, e: &mut DocEngine, tables: usize, inner: bool) {
    for m in [Motion::Down, Motion::Up] {
        let start = e.move_caret(&body(0, 0), if m == Motion::Down { Motion::DocStart } else { Motion::DocEnd }, None).unwrap().pos;
        let start = e.move_caret(&start, Motion::LineStart, None).unwrap().pos;
        for x in [None, Some(200.0), Some(400.0), Some(640.0)] {
            let path = walk(name, e, start.clone(), x, m);
            keeps_columns(name, e, &path);
            let mut seen: Vec<u32> = path.iter().filter(|(p, _)| !p.cell.is_empty()).map(|(p, _)| p.para).collect();
            seen.dedup();
            // 표로 끝나는 문서의 맨 끝에서는 그 표가 커서 아래에 있다.
            let below = usize::from(m == Motion::Up && hosts(e).contains(&start.para));
            assert_eq!(seen.len(), tables - below, "{name} {m:?} {x:?}: 지난 표 {seen:?}");
            if inner && x == Some(640.0) {
                assert!(path.iter().any(|(p, _)| p.cell.len() == 2), "{name} {m:?}: 안쪽 표를 건너뜀 {path:?}");
            }
        }
    }
}

/// 처음이 표인 문단, 합친 칸, 칸 안의 표, 끝이 표인 문단이 있는 문서.
#[test]
fn a_walk_from_end_to_end_neither_turns_back_nor_goes_round() {
    for (name, hwpx) in [("표들.hwp", false), ("표들.hwpx", true)] {
        with(name, &table_fixture2(hwpx), move |e| walks_through(name, e, 3, true));
    }
    for (name, bytes) in [("안쪽 표.hwp", edit_fixture(EditFixture::Table)), ("안쪽 표.hwpx", edit_fixture_hwpx(EditFixture::Table))] {
        with(name, &bytes, move |e| walks_through(name, e, 1, false));
    }
}

/// 쪽을 넘는 표도 행을 하나씩 지난다.
#[test]
fn a_table_across_pages_is_walked_row_by_row() {
    for (name, hwpx) in [("긴 표.hwp", false), ("긴 표.hwpx", true)] {
        with(name, &paged_table_fixture(hwpx, 90), move |e| {
            assert!(e.page_count() > 1);
            walks_through(name, e, 1, false);
        });
    }
    let rows: String = (0..90).map(|i| format!("| 왼{i} | 오른{i}<br>둘째 |\n")).collect();
    let md = format!("앞 문단\n\n| 가 | 나 |\n|---|---|\n{rows}\n뒤 문단\n");
    with("긴 표.md", md.as_bytes(), |e| {
        assert!(e.page_count() > 1);
        walks_through("긴 표.md", e, 1, false);
    });
}

/// 표가 바로 이어지면 옆이 아니라 다음 표로 간다.
#[test]
fn a_table_right_after_a_table_is_entered() {
    let md = "앞 문단\n\n| 가 | 나 |\n|---|---|\n| 다 | 라<br>마<br>바 |\n\n| 사 | 아 |\n|---|---|\n| 자 | 차 |\n";
    with("이은 표.md", md.as_bytes(), |e| {
        let host = hosts(e);
        let mut at = cell(host[0], 2);
        for want in [cell(host[1], 0), cell(host[1], 2)] {
            at = e.move_caret(&at, Motion::Down, None).unwrap().pos;
            assert_eq!(at, want);
        }
        for want in [cell(host[1], 0), cell(host[0], 2), cell(host[0], 0)] {
            at = e.move_caret(&at, Motion::Up, None).unwrap().pos;
            assert_eq!(at, want);
        }
    });
}
