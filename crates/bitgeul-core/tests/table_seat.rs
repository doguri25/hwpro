//! 표의 자리와 크기: 크기와 배치 바꾸기(`TableSet`), 문단 사이로 옮기기(`TableMove`).
//! 고칠 때마다 제품의 저장 길로 저장해 다시 연 것과 화면이 같은지, 되돌린 저장본이 앞의 저장본인지 본다.
//! `cargo test -p bitgeul-core --all-features --test table_seat`
#![cfg(feature = "testkit")]

use bitgeul_core::blank::blank_bytes;
use bitgeul_core::engine::DocEngine;
use bitgeul_core::preserve::records::cfb_streams;
use bitgeul_core::protocol::{CellStep, DocFormat, EditCmd, EditResult, ErrorCode, PicRef, TablePlacement, TableRef, TextPos};
use bitgeul_core::testkit::marked::{save, NOW};
use bitgeul_core::testkit::{paged_table_fixture, table_fixture2, TABLE2_FIRST_CONTROL, TABLE2_MAIN_PARA};
use rhwp::model::control::Control;
use rhwp::model::paragraph::Paragraph;
use rhwp::model::table::Table;
use rhwp::DocumentCore;

// ---- 도우미 ----

fn t_at(para: u32, control: u32) -> TableRef {
    PicRef { section: 0, para, cell: Vec::new(), control }
}

fn main_t() -> TableRef {
    t_at(TABLE2_MAIN_PARA, 0)
}

fn inner_t() -> TableRef {
    PicRef { section: 0, para: TABLE2_MAIN_PARA, cell: vec![CellStep { control: 0, cell: 13, para: 1 }], control: 0 }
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

/// 문단마다 글과 든 표의 첫 칸 글.
fn outline(core: &DocumentCore) -> Vec<String> {
    let one = |p: &Paragraph| {
        let tables = p.controls.iter().filter_map(|c| match c {
            Control::Table(t) => Some(format!("[{}]", t.cells[0].paragraphs[0].text)),
            _ => None,
        });
        format!("{}{}", p.text, tables.collect::<String>())
    };
    core.document().sections[0].paragraphs.iter().map(one).collect()
}

/// 쪽마다 그려진 모습. 숫자는 0.01px까지만 보고(더하는 차례에 따라 끝자리가 달라진다), 그리는 차례로 붙는 이름의 번호(`cell-clip-6`)는 보지 않는다.
fn pages(c: &DocumentCore) -> Vec<String> {
    let plain = |x: String| {
        let x: String = x.split("clip-").map(|s| s.trim_start_matches(|c: char| c.is_ascii_digit())).collect();
        let mut out = String::with_capacity(x.len());
        for part in x.split(|c: char| !(c.is_ascii_digit() || c == '.')) {
            out.push(' ');
            match part.parse::<f64>() {
                Ok(n) => out += &format!("{n:.2}"),
                _ => out += part,
            }
        }
        out + &x.chars().filter(|c| !c.is_ascii_digit() && *c != '.').collect::<String>()
    };
    (0..c.page_count()).map(|p| plain(c.render_page_svg_native(p).unwrap())).collect()
}

/// 그려진 표마다 (쪽, 문단, x, y, w, h).
fn boxes(c: &DocumentCore) -> Vec<(u32, u64, [i64; 4])> {
    let mut out = Vec::new();
    for page in 0..c.page_count() {
        let v: serde_json::Value = serde_json::from_str(&c.get_page_control_layout_native(page).unwrap()).unwrap();
        for x in v["controls"].as_array().unwrap().iter().filter(|x| x["type"] == "table" && x.get("cellPath").is_none()) {
            let n = |k: &str| (x[k].as_f64().unwrap() * 75.0).round() as i64;
            out.push((page, x["paraIdx"].as_u64().unwrap_or(99), [n("x"), n("y"), n("w"), n("h")]));
        }
    }
    out
}

fn box_of(e: &DocEngine, t: &TableRef) -> [i64; 4] {
    boxes(e.core_for_test()).into_iter().find(|b| b.1 == u64::from(t.para)).expect("그려진 표").2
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

/// `cmd`를 하고 저장·다시 열기·되돌리기·다시 하기를 본다.
fn round(e: &mut DocEngine, cmd: EditCmd, tag: &str) -> EditResult {
    let was = save(e).unwrap_or_else(|x| panic!("{tag} 앞의 저장: {x}"));
    let before = pages(e.core_for_test());
    let done = e.apply(&[cmd], NOW).unwrap_or_else(|x| panic!("{tag}: {x:?}"));
    let out = save(e).unwrap_or_else(|x| panic!("{tag} 저장: {x}"));
    let now = DocumentCore::from_bytes(&out).expect("다시 열기");
    assert_eq!(outline(&now), outline(e.core_for_test()), "{tag}: 저장본의 문단");
    assert_eq!(boxes(&now), boxes(e.core_for_test()), "{tag}: 저장본의 표 자리");
    let shown = pages(e.core_for_test());
    assert_eq!(pages(&now), shown, "{tag}: 저장본의 화면");
    e.undo(NOW).unwrap().expect("되돌리기");
    same(&save(e).expect("되돌린 저장"), &was, &format!("{tag} 되돌린 저장본"));
    assert_eq!(pages(e.core_for_test()), before, "{tag}: 되돌린 화면");
    e.redo(NOW).unwrap().expect("다시 하기");
    same(&save(e).expect("다시 한 저장"), &out, &format!("{tag} 다시 한 저장본"));
    assert_eq!(pages(e.core_for_test()), shown, "{tag}: 다시 한 화면");
    done
}

fn size(width: Option<i64>, height: Option<i64>) -> EditCmd {
    EditCmd::TableSet { table: main_t(), width: width.map(|w| w as u32), height: height.map(|h| h as u32), dx: 0, dy: 0, placement: None }
}

fn seat(placement: Option<TablePlacement>, dx: i32, dy: i32) -> EditCmd {
    EditCmd::TableSet { table: main_t(), width: None, height: None, dx, dy, placement }
}

// ---- 옮기기 ----

#[test]
fn a_table_moves_between_paragraphs() {
    for hwpx in [false, true] {
        let bytes = table_fixture2(hwpx);
        let start = outline(DocEngine::open(&bytes).unwrap().core_for_test());
        assert_eq!(start, ["[첫00]", "표 앞 문단", "[칸00]", "표 뒤 문단", "[끝00]"]);
        for (from, control, para, after, want) in [
            (2, 0, 1, false, vec!["[첫00]", "[칸00]", "표 앞 문단", "표 뒤 문단", "[끝00]"]),
            (2, 0, 3, true, vec!["[첫00]", "표 앞 문단", "표 뒤 문단", "[칸00]", "[끝00]"]),
            (2, 0, 4, true, vec!["[첫00]", "표 앞 문단", "표 뒤 문단", "[끝00]", "[칸00]"]),
            (4, 0, 1, false, vec!["[첫00]", "[끝00]", "표 앞 문단", "[칸00]", "표 뒤 문단"]),
            (4, 0, 1, true, vec!["[첫00]", "표 앞 문단", "[끝00]", "[칸00]", "표 뒤 문단"]),
            // 첫 문단은 구역 정의를 지녀 남고, 표만 새 문단으로 간다.
            (0, TABLE2_FIRST_CONTROL, 3, true, vec!["", "표 앞 문단", "[칸00]", "표 뒤 문단", "[첫00]", "[끝00]"]),
            // 맨 앞으로: 구역 정의를 지닌 첫 문단이 표를 받는다.
            (2, 0, 0, false, vec!["[칸00]", "[첫00]", "표 앞 문단", "표 뒤 문단", "[끝00]"]),
        ] {
            let tag = format!("hwpx {hwpx} {from}→{para} {after}");
            let mut e = DocEngine::open(&bytes).unwrap();
            let done = round(&mut e, EditCmd::TableMove { table: t_at(from, control), para, after }, &tag);
            assert_eq!(outline(e.core_for_test()), want, "{tag}");
            let sel = done.cells.expect("고른 칸");
            let first = &table(e.core_for_test(), &sel.table).cells[0].paragraphs[0].text;
            assert_eq!(format!("[{first}]"), start[from as usize], "{tag}: 옮긴 표를 고른다");
            // 이어서 옮긴 표의 글과 그 뒤 문단을 고친다.
            let mut at = TextPos { section: 0, para: sel.table.para, offset: 0, cell: vec![CellStep { control: sel.table.control, cell: 0, para: 0 }] };
            e.apply(&[EditCmd::InsertText { at: at.clone(), text: "새".into() }], NOW).unwrap();
            at = TextPos { section: 0, para: 1, offset: 0, cell: vec![] };
            e.apply(&[EditCmd::InsertText { at, text: "글".into() }], NOW).unwrap();
            save(&mut e).unwrap_or_else(|x| panic!("{tag} 이어서 고친 저장: {x}"));
        }
    }
}

#[test]
fn moves_that_do_nothing_or_are_refused() {
    let mut e = DocEngine::open(&table_fixture2(true)).unwrap();
    let was = save(&mut e).unwrap();
    for (para, after) in [(2, false), (2, true), (1, true), (3, false)] {
        e.apply(&[EditCmd::TableMove { table: main_t(), para, after }], NOW).unwrap();
        assert_eq!(outline(e.core_for_test())[2], "[칸00]");
    }
    assert_eq!(save(&mut e).unwrap(), was);
    let code = |e: &mut DocEngine, cmd| e.apply(&[cmd], NOW).unwrap_err().code;
    assert_eq!(code(&mut e, EditCmd::TableMove { table: main_t(), para: 9, after: false }), ErrorCode::BadPosition);
    assert_eq!(code(&mut e, EditCmd::TableMove { table: inner_t(), para: 0, after: false }), ErrorCode::BadArgs);
    assert_eq!(code(&mut e, EditCmd::TableMove { table: t_at(1, 0), para: 0, after: false }), ErrorCode::BadPosition);
}

/// 글 네 줄 사이에 3×2 표를 앱에서 만든 문서. 만든 표에는 바깥 여백이 있다.
fn made_here(format: DocFormat) -> (DocEngine, TableRef) {
    let mut e = DocEngine::open(&blank_bytes(format).unwrap()).unwrap();
    let body = |para, offset| TextPos { section: 0, para, offset, cell: vec![] };
    for (i, text) in (0..).zip(["하나", "두울", "셋이", "넷이"]) {
        if i > 0 {
            e.apply(&[EditCmd::SplitParagraph { at: body(i - 1, 2) }], NOW).unwrap();
        }
        e.apply(&[EditCmd::InsertText { at: body(i, 0), text: text.into() }], NOW).unwrap();
    }
    let pos = e.apply(&[EditCmd::TableCreate { at: body(2, 0), rows: 3, cols: 2 }], NOW).unwrap().caret.pos;
    (e, t_at(pos.para, pos.cell[0].control))
}

/// 표의 문단에 줄을 한/글처럼 적은 문서: 그 줄은 표와 바깥 여백 아래에 있고 뒤 문단이 그 아래로 이어진다.
fn lined_below(format: DocFormat) -> (DocEngine, TableRef) {
    let (mut e, t) = made_here(format);
    let mut core = DocumentCore::from_bytes(&save(&mut e).unwrap()).unwrap();
    let made = table(&core, &t);
    let high = made.common.height as i32 + i32::from(made.outer_margin_top) + i32::from(made.outer_margin_bottom);
    let sec = &mut core.document_mut().sections[0];
    sec.raw_stream = None;
    let line = sec.paragraphs[0].line_segs[0].clone();
    for (i, p) in (0..).zip(&mut sec.paragraphs) {
        let y = i * (line.line_height + line.line_spacing) + if i >= t.para as i32 { high } else { 0 };
        p.line_segs = vec![rhwp::model::paragraph::LineSeg { vertical_pos: y, ..line.clone() }];
    }
    let bytes = if format == DocFormat::Hwp { core.export_hwp_native() } else { core.export_hwpx_native() }.unwrap();
    let e = DocEngine::open(&bytes).unwrap();
    assert_eq!(e.core_for_test().document().sections[0].paragraphs[t.para as usize].line_segs.len(), 1, "{format:?}: 줄이 적힌 표");
    (e, t)
}

/// 바깥 여백이 있는 표를 옮긴다. 옮긴 표와 그 뒤의 글은 다시 열어도 같은 자리에 있다.
#[test]
fn a_table_with_margins_moves() {
    for (make, what) in [(made_here as fn(DocFormat) -> (DocEngine, TableRef), "만든"), (lined_below, "받은")] {
        for format in [DocFormat::Hwp, DocFormat::Hwpx] {
            let n = outline(make(format).0.core_for_test()).len() as u32;
            for (para, after) in (0..n).flat_map(|p| [(p, false), (p, true)]) {
                let (mut e, t) = make(format);
                // 제자리면 할 일이 없다.
                if [t.para, t.para + 1].contains(&(para + u32::from(after))) {
                    continue;
                }
                let tag = format!("{what} {format:?} {}→{para} {after}", t.para);
                let done = round(&mut e, EditCmd::TableMove { table: t, para, after }, &tag);
                let t = done.cells.expect("고른 칸").table;
                round(&mut e, EditCmd::TableSet { table: t.clone(), width: Some(21_000), height: Some(9_000), dx: 0, dy: 0, placement: None }, &format!("{tag} 크기"));
                // 둘러싸기는 뺀다: 한 줄을 다 쓰는 표를 둘러싸기로 놓은 것은 rhwp가 다시 열 때 빈 줄 하나쯤 다르게 놓는다.
                for to in [TablePlacement::Inline, TablePlacement::Block] {
                    round(&mut e, EditCmd::TableSet { table: t.clone(), width: None, height: None, dx: 0, dy: 0, placement: Some(to) }, &format!("{tag} {to:?}"));
                }
                let end = outline(e.core_for_test()).len() as u32 - 1;
                let to = if t.para == end { 0 } else { end };
                round(&mut e, EditCmd::TableMove { table: t, para: to, after: true }, &format!("{tag} 다시 옮기기"));
            }
        }
    }
}

/// 여러 쪽짜리 표도 통째로 간다.
#[test]
fn a_long_table_moves_whole() {
    for hwpx in [false, true] {
        let mut e = DocEngine::open(&paged_table_fixture(hwpx, 90)).unwrap();
        let n = outline(e.core_for_test()).len();
        round(&mut e, EditCmd::TableMove { table: t_at(1, 0), para: n as u32 - 1, after: true }, &format!("hwpx {hwpx}"));
        assert_eq!(outline(e.core_for_test())[n - 1], "[0-0]");
    }
}

// ---- 크기 ----

#[test]
fn a_table_takes_the_asked_size() {
    for hwpx in [false, true] {
        let mut e = DocEngine::open(&table_fixture2(hwpx)).unwrap();
        let [_, _, w, h] = box_of(&e, &main_t());
        let widths = |e: &DocEngine| table(e.core_for_test(), &main_t()).cells.iter().map(|c| i64::from(c.width)).collect::<Vec<_>>();
        let was = widths(&e);
        round(&mut e, size(Some(w / 2), None), &format!("hwpx {hwpx} 너비"));
        let now = widths(&e);
        assert!(was.iter().zip(&now).all(|(a, b)| (a / 2 - b).abs() <= 2), "{was:?} {now:?}");
        assert!((box_of(&e, &main_t())[2] - w / 2).abs() <= 80);
        let high = h * 2;
        round(&mut e, size(None, Some(high)), &format!("hwpx {hwpx} 높이"));
        assert!((box_of(&e, &main_t())[3] - high).abs() <= 150, "{} {high}", box_of(&e, &main_t())[3]);
        // 글보다 낮게는 되지 않는다.
        round(&mut e, size(None, Some(500)), &format!("hwpx {hwpx} 낮게"));
        assert!(box_of(&e, &main_t())[3] > 3000);
        // 안쪽 표.
        let small: u32 = table(e.core_for_test(), &inner_t()).cells.iter().filter(|c| c.row == 0).map(|c| c.width).sum();
        round(&mut e, EditCmd::TableSet { table: inner_t(), width: Some(small * 3 / 4), height: None, dx: 0, dy: 0, placement: None }, "안쪽 표");
    }
}

#[test]
fn sizes_out_of_reach_are_refused() {
    let mut e = DocEngine::open(&table_fixture2(true)).unwrap();
    let was = save(&mut e).unwrap();
    for (cmd, want) in [(size(Some(2000), None), ErrorCode::TableTooNarrow), (size(Some(100), None), ErrorCode::BadArgs), (size(None, Some(900_000)), ErrorCode::BadArgs)] {
        assert_eq!(e.apply(&[cmd], NOW).unwrap_err().code, want);
    }
    let [_, _, w, h] = box_of(&e, &main_t());
    e.apply(&[size(Some(w), Some(h))], NOW).unwrap();
    assert_eq!(save(&mut e).unwrap(), was, "같은 크기면 아무것도 바꾸지 않는다");
}

// ---- 배치와 밀기 ----

#[test]
fn a_table_changes_its_seat() {
    use TablePlacement::{Block, Inline, Wrap};
    for hwpx in [false, true] {
        let mut e = DocEngine::open(&table_fixture2(hwpx)).unwrap();
        let first = box_of(&e, &main_t());
        for (to, dx, dy) in [(Some(Inline), 0, 0), (Some(Block), 0, 0), (None, 3000, 0), (None, 0, 1500), (Some(Wrap), 0, 0), (None, 2000, 2000), (Some(Inline), 0, 0), (Some(Block), 0, 0)] {
            let tag = format!("hwpx {hwpx} {to:?} {dx} {dy}");
            let was = box_of(&e, &main_t());
            round(&mut e, seat(to, dx, dy), &tag);
            let now = box_of(&e, &main_t());
            assert_eq!((now[2], now[3]), (first[2], first[3]), "{tag}: 크기는 그대로");
            if to.is_none() {
                assert!((now[0] - was[0] - i64::from(dx)).abs() <= 80 && (now[1] - was[1] - i64::from(dy)).abs() <= 80, "{tag}: {was:?} → {now:?}");
            }
        }
    }
}
