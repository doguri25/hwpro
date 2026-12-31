//! 여러 줄로 보이는 문단 안의 커서: 위아래는 보이는 줄을 하나씩 지나고, 접힌 줄의 경계에서도 커서는 가려던 줄에 그려진다.
//! `cargo test -p bitgeul-core --all-features --test caret_lines`
#![cfg(feature = "testkit")]

use std::sync::Arc;
use std::time::Duration;

use bitgeul_core::config::CoreConfig;
use bitgeul_core::engine::DocEngine;
use bitgeul_core::protocol::{CaretRect, CellStep, DocStatus, EditCmd, MarginKind, Motion, Moved, Placement, TextPos};
use bitgeul_core::session::DocManager;
use bitgeul_core::testkit::marked::with_section;
use bitgeul_core::testkit::{
    box_fixture, edit_fixture, edit_fixture_hwpx, make_odt_with_content, margin_table_fixture, odt_content_xml, BoxSpot, EditFixture, ZoneSpot,
};
use rhwp::model::control::Control;
use rhwp::model::paragraph::Paragraph;

/// 네 줄쯤으로 접히는 글.
fn long() -> String {
    "가나다라 마바사 아자차카 ".repeat(12)
}

fn body(para: u32, offset: u32) -> TextPos {
    TextPos { section: 0, para, offset, cell: Vec::new() }
}

fn cell(para: u32, cell: u32, inner: u32, offset: u32) -> TextPos {
    TextPos { section: 0, para, offset, cell: vec![CellStep { control: 0, cell, para: inner }] }
}

/// 앱과 같은 길로 열어 고친 뒤 핵심부에서 본다.
fn with(name: &str, bytes: &[u8], cmds: Vec<EditCmd>, f: impl FnOnce(&mut DocEngine) + Send + 'static) {
    let (dir, data) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let mut cfg = CoreConfig::new(data.path().to_path_buf());
    cfg.temp_roots = Vec::new();
    let m = DocManager::with_config(Arc::new(cfg));
    let path = dir.path().join(name);
    std::fs::write(&path, bytes).unwrap();
    let s = m.open_path(&path);
    let s = m.wait_settled(&s.doc_id, Duration::from_secs(60)).unwrap();
    assert!(matches!(s.status, DocStatus::Ready { .. }), "{name}: {s:?}");
    for c in cmds {
        m.edit(&s.doc_id, vec![c]).unwrap();
    }
    m.engine_for_test(&s.doc_id, f).unwrap();
}

fn typed(at: TextPos, text: &str) -> EditCmd {
    EditCmd::InsertText { at, text: text.into() }
}

/// 문단 1에 줄바꿈이 둘, 문단 2에 접힌 긴 글이 있는 문서를 형식마다 연다.
fn each_format(f: impl Fn(&str, &mut DocEngine) + Clone + Send + 'static) {
    let long = long();
    let broken = "하나 둘 셋\n넷 다섯\n여섯 일곱 여덟";
    let md = format!("앞 문단이다\n\n{}\n\n{long}끝\n\n뒤 문단이다\n", broken.replace('\n', "\\\n"));
    let odt = format!("<text:p>앞 문단이다</text:p><text:p>{}</text:p><text:p>{long}끝</text:p><text:p>뒤 문단이다</text:p>", broken.replace('\n', "<text:line-break/>"));
    let plain = EditFixture::Plain { pages: 1 };
    // 줄 배치를 적지 않은 한글 파일(다른 프로그램이 쓴 것이 그렇다).
    let bare = with_section(&edit_fixture_hwpx(plain), |x| {
        let breaks = broken.replace('\n', "<hp:lineBreak/>");
        let mut texts = ["앞 문단이다", &breaks, &long, "뒤 문단이다"].into_iter();
        let mut parts = x.split("<hp:t>");
        let mut out = parts.next().unwrap().to_owned();
        for part in parts {
            let (old, rest) = part.split_once("</hp:t>").unwrap();
            out += &format!("<hp:t>{}</hp:t>{rest}", texts.next().unwrap_or(old));
        }
        let mut kept = out.split("<hp:linesegarray>");
        let first = kept.next().unwrap().to_owned();
        kept.fold(first, |all, part| all + part.split_once("</hp:linesegarray>").unwrap().1)
    });
    let docs = [
        ("글.md", md.into_bytes(), false),
        ("글.odt", make_odt_with_content(&odt_content_xml(&odt)), false),
        ("글.hwp", edit_fixture(plain), true),
        ("글.hwpx", edit_fixture_hwpx(plain), true),
        ("줄 없음.hwpx", bare, false),
    ];
    for (name, bytes, typing) in docs {
        let cmds = if typing { vec![typed(body(1, 2), "\n"), typed(body(1, 5), "\n"), typed(body(2, 0), &long)] } else { Vec::new() };
        let f = f.clone();
        with(name, &bytes, cmds, move |e| f(name, e));
    }
}

fn paras<'a>(e: &'a DocEngine, at: &TextPos) -> &'a [Paragraph] {
    let mut paras: &[Paragraph] = &e.core_for_test().document().sections[at.section as usize].paragraphs;
    let mut p = at.para;
    for s in &at.cell {
        let Control::Table(t) = &paras[p as usize].controls[s.control as usize] else { panic!("표가 아님") };
        (paras, p) = (&t.cells[s.cell as usize].paragraphs, s.para);
    }
    paras
}

/// 줄의 자리: 쪽과 위 끝.
type Row = (u32, i32);

fn row(r: &CaretRect) -> Row {
    (r.page, r.y.round() as i32)
}

fn rect(e: &mut DocEngine, p: &TextPos) -> CaretRect {
    e.caret_rect(p).unwrap().unwrap_or_else(|| panic!("커서가 없음 {p:?}"))
}

/// 본문 문단 `from..to`의 보이는 줄들(차례대로).
fn rows(e: &mut DocEngine, from: u32, to: u32) -> Vec<Row> {
    let mut out: Vec<Row> = Vec::new();
    for p in from..to {
        let len = paras(e, &body(p, 0))[p as usize].text.chars().count() as u32;
        for o in 0..=len {
            let r = row(&rect(e, &body(p, o)));
            if out.last() != Some(&r) {
                out.push(r);
            }
        }
    }
    assert!(out.is_sorted(), "{out:?}");
    out
}

/// 누를 때마다 화면처럼 자리와 가로 자리를 이어 준다.
fn press(e: &mut DocEngine, at: &mut (TextPos, Option<f32>), m: Motion) -> CaretRect {
    let Moved { pos, rect, preferred_x, .. } = e.move_caret(&at.0, m, at.1).unwrap();
    *at = (pos, preferred_x);
    rect.unwrap_or_else(|| panic!("커서가 없음 {at:?}"))
}

#[test]
fn up_and_down_take_every_line_in_turn() {
    each_format(|name, e| {
        let rows = rows(e, 0, 4);
        assert!(rows.len() >= 9, "{name}: {rows:?}");
        for start in [0, 3] {
            let mut at = (body(0, start), None);
            let x = rect(e, &at.0).x;
            let mut seen = vec![row(&rect(e, &at.0))];
            for _ in 1..rows.len() {
                let r = press(e, &mut at, Motion::Down);
                assert!((r.x - x).abs() < 20.0, "{name}: 가로 자리 {x} → {r:?} {at:?}");
                seen.push(row(&r));
            }
            assert_eq!(seen, rows, "{name} 아래로 {start}");
            for want in rows.iter().rev().skip(1) {
                let r = press(e, &mut at, Motion::Up);
                assert_eq!(row(&r), *want, "{name} 위로 {start} {at:?}");
                assert!((r.x - x).abs() < 20.0, "{name}: 가로 자리 {x} → {r:?} {at:?}");
            }
        }
    });
}

#[test]
fn home_and_end_stay_on_the_line_and_leave_from_it() {
    each_format(|name, e| {
        for para in [1, 2] {
            let rows = rows(e, para, para + 1);
            let left = rect(e, &body(para, 0)).x;
            let next = |r: &Row, by: isize| rows.iter().position(|x| x == r).and_then(|i| rows.get(i.checked_add_signed(by)?)).copied();
            let len = paras(e, &body(para, 0))[para as usize].text.chars().count() as u32;
            // 줄마다 그 줄 안의 한 글자에서 시작한다.
            for want in &rows {
                let inside = (0..len).filter(|o| row(&rect(e, &body(para, *o))) == *want).nth(1).unwrap();
                for (first, second) in [(Motion::LineStart, Motion::LineEnd), (Motion::LineEnd, Motion::LineStart)] {
                    let mut at = (body(para, inside), None);
                    for m in [first, second, first] {
                        let r = press(e, &mut at, m);
                        assert_eq!(row(&r), *want, "{name} {para} {m:?} {at:?}");
                        assert_eq!(m == Motion::LineStart, (r.x - left).abs() < 1.0, "{name} {para} {m:?} {r:?}");
                    }
                    for (m, by) in [(Motion::Up, -1), (Motion::Down, 1)] {
                        let Some(to) = next(want, by) else { continue };
                        // 앞의 답이 정한 줄에서 떠난다.
                        let mut at = (body(para, inside), None);
                        press(e, &mut at, first);
                        let r = press(e, &mut at, m);
                        assert_eq!(row(&r), to, "{name} {para} {first:?} 뒤 {m:?} {at:?}");
                        assert!(first == Motion::LineEnd || (r.x - left).abs() < 1.0, "{name} {para} 처음에서 {m:?} {r:?}");
                    }
                }
            }
        }
    });
}

/// 접힌 줄의 맨 앞을 누른 뒤에도 누른 줄에서 떠난다.
#[test]
fn a_click_on_a_folded_line_leaves_from_that_line() {
    each_format(|name, e| {
        let rows = rows(e, 2, 3);
        let first = rect(e, &body(2, 0));
        let c = e.hit(rows[1].0, first.x + 1.0, rows[1].1 as f32 + first.height / 2.0).unwrap().unwrap();
        assert_eq!(c.rect.as_ref().map(row), Some(rows[1]), "{name} {c:?}");
        for (m, want) in [(Motion::Down, rows[2]), (Motion::Up, rows[0])] {
            e.hit(rows[1].0, first.x + 1.0, rows[1].1 as f32 + first.height / 2.0).unwrap();
            assert_eq!(row(&press(e, &mut (c.pos.clone(), None), m)), want, "{name} {m:?}");
        }
        // 다시 물어도 누른 줄이고, 다른 데를 다녀오면 앞줄 끝이다.
        e.hit(rows[1].0, first.x + 1.0, rows[1].1 as f32 + first.height / 2.0).unwrap();
        assert_eq!(row(&rect(e, &c.pos)), rows[1], "{name}");
        e.hit(rows[0].0, first.x + 1.0, rows[0].1 as f32 + first.height / 2.0).unwrap();
        assert_eq!(row(&rect(e, &c.pos)), rows[0], "{name}");
    });
}

/// 첫 줄에서 위, 끝 줄에서 아래는 제자리이고, 쪽을 넘는 문단의 줄도 빠뜨리지 않는다.
#[test]
fn a_long_paragraph_across_pages_is_walked_line_by_line() {
    let src = format!("# 제목\n\n{}\n\n> 인용한 글\\\n> 둘째 줄\n\n- 항목\\\n  둘째 줄\n- 항목 둘\n\n끝 문단\n", "가나다라 마바사 아자차카 ".repeat(260));
    with("긴 글.md", src.as_bytes(), Vec::new(), |e| {
        let count = paras(e, &body(0, 0)).len() as u32;
        let rows = rows(e, 0, count);
        assert!(rows.last().unwrap().0 > 0 && rows.len() > 50, "{rows:?}");
        let mut at = (body(0, 0), None);
        assert_eq!(row(&press(e, &mut at, Motion::Up)), rows[0]);
        for want in &rows[1..] {
            assert_eq!(row(&press(e, &mut at, Motion::Down)), *want, "아래로 {at:?}");
        }
        assert_eq!(row(&press(e, &mut at, Motion::Down)), *rows.last().unwrap());
        for want in rows.iter().rev().skip(1) {
            assert_eq!(row(&press(e, &mut at, Motion::Up)), *want, "위로 {at:?}");
        }
    });
}

/// 표 칸 안의 줄도 하나씩 지나고, 옆 칸이 훨씬 높아도 아래 행으로 나간다.
#[test]
fn lines_inside_a_cell_are_walked_too() {
    let tall = ["줄"; 12].join("<br>");
    let md = format!("앞 문단\n\n| 이름 | 내용 |\n|---|---|\n| 하나<br>둘<br>셋 | 가<br>나 |\n| 짧음 | {tall} |\n| 끝 | 끝줄 |\n\n뒤 문단\n");
    let row_of = |cells: &str| format!("<table:table-row>{cells}</table:table-row>");
    let cell_of = |lines: &str| format!("<table:table-cell office:value-type=\"string\"><text:p>{}</text:p></table:table-cell>", lines.replace("<br>", "<text:line-break/>"));
    let table = [["이름", "내용"], ["하나<br>둘<br>셋", "가<br>나"], ["짧음", &tall], ["끝", "끝줄"]].map(|r| row_of(&r.map(cell_of).concat())).concat();
    let odt = format!("<text:p>앞 문단</text:p><table:table><table:table-column table:number-columns-repeated=\"2\"/>{table}</table:table><text:p>뒤 문단</text:p>");
    for (name, bytes) in [("표.md", md.into_bytes()), ("표.odt", make_odt_with_content(&odt_content_xml(&odt)))] {
        with(name, &bytes, Vec::new(), move |e| {
            let host = paras(e, &body(0, 0)).iter().position(|p| p.controls.iter().any(|c| matches!(c, Control::Table(_)))).unwrap() as u32;
            let mut at = (cell(host, 2, 0, 0), None);
            // 칸 2의 세 줄, 칸 4의 한 줄, 칸 6, 그리고 표 아래 문단.
            let want = [(2, 3), (2, 5), (4, 0), (6, 0)];
            for (c, o) in want {
                press(e, &mut at, Motion::Down);
                assert_eq!(at.0, cell(host, c, 0, o), "{name} 아래로");
            }
            press(e, &mut at, Motion::Down);
            assert!(at.0.cell.is_empty() && at.0.para > host, "{name} 표 밖으로 {at:?}");
            for (c, o) in want.iter().rev().chain([&(2, 0), &(0, 0)]) {
                press(e, &mut at, Motion::Up);
                assert_eq!(at.0, cell(host, *c, 0, *o), "{name} 위로");
            }
            // 높은 칸의 줄도 하나씩이다.
            let mut at = (cell(host, 5, 0, 0), None);
            for i in 1..12 {
                press(e, &mut at, Motion::Down);
                assert_eq!(at.0, cell(host, 5, 0, i * 2), "{name} 높은 칸");
            }
        });
    }
}

/// 한글 문서의 칸에서 접힌 줄도 하나씩 지나고, 커서는 찾아간 줄에 그려진다.
#[test]
fn folded_lines_in_a_cell_are_walked_too() {
    for (name, bytes) in [("칸.hwp", edit_fixture(EditFixture::Table)), ("칸.hwpx", edit_fixture_hwpx(EditFixture::Table))] {
        with(name, &bytes, vec![typed(cell(1, 2, 0, 0), &"가나다라 마바사 ".repeat(12))], move |e| {
            let len = paras(e, &cell(1, 2, 0, 0))[0].text.chars().count() as u32;
            let mut rows: Vec<Row> = (0..=len).map(|o| row(&rect(e, &cell(1, 2, 0, o)))).collect();
            rows.dedup();
            assert!(rows.len() >= 3, "{name} {rows:?}");
            let mut at = (cell(1, 2, 0, 0), None);
            for want in &rows[1..] {
                assert_eq!(row(&press(e, &mut at, Motion::Down)), *want, "{name} 아래로 {at:?}");
            }
            for want in rows.iter().rev().skip(1) {
                assert_eq!(row(&press(e, &mut at, Motion::Up)), *want, "{name} 위로 {at:?}");
            }
        });
    }
}

/// 문서의 첫 줄에서 위는 맨 앞, 끝 줄에서 아래는 맨 끝이다. 접힌 곳에 서 있어도 다른 줄로 가지 않는다.
#[test]
fn the_first_and_last_lines_lead_to_the_ends() {
    let one = EditFixture::HeaderFooter;
    let text = "가".repeat(100);
    for (name, bytes, at) in [("하나.md", format!("{text}\n").into_bytes(), None), ("하나.hwp", edit_fixture(one), Some(0)), ("하나.hwpx", edit_fixture_hwpx(one), Some(0))] {
        with(name, &bytes, at.map(|o| typed(body(0, o), &text)).into_iter().collect(), move |e| {
            let len = paras(e, &body(0, 0))[0].text.chars().count() as u32;
            let rows = rows(e, 0, 1);
            let mut at = (body(0, 3), None);
            let end = press(e, &mut at, Motion::LineEnd);
            assert_eq!(row(&end), rows[0], "{name}");
            assert_eq!((row(&press(e, &mut at, Motion::Up)), at.0.offset), (rows[0], 0), "{name} 첫 줄에서 위로");
            let mut at = (body(0, len), None);
            press(e, &mut at, Motion::LineStart);
            for _ in 0..2 {
                assert_eq!((row(&press(e, &mut at, Motion::Down)), at.0.offset), (*rows.last().unwrap(), len), "{name} 끝 줄에서 아래로");
            }
        });
    }
}

// ---- 본문 밖의 글 ----

/// 글상자, 각주, 미주, 머리말·꼬리말이나 그 안의 표 칸에 넣은 접힌 글. `at`은 넣은 글의 첫 자리(각주와 미주는 번호 바로 뒤)이고
/// `len`은 넣은 글자 수다.
struct Apart {
    name: String,
    e: DocEngine,
    at: TextPos,
    len: u32,
    /// 머리말·꼬리말은 누르는 길이 다르다(`zone_info`).
    margin: Option<MarginKind>,
}

/// 보이는 줄: 자리, 첫 글자의 순번, 첫 글자를 누를 가로 자리와 높이.
struct Line {
    row: Row,
    start: u32,
    x: f32,
    y: f32,
}

impl Apart {
    fn new(name: &str, bytes: &[u8], place: impl FnOnce(&mut DocEngine) -> TextPos, count: usize) -> Self {
        let mut e = DocEngine::open(bytes).expect("열기");
        let at = place(&mut e);
        let text = "가나다라마바사아자차카타파하".repeat(count);
        e.apply(&[typed(at.clone(), &text)], 0).unwrap_or_else(|x| panic!("{name}: {x:?}"));
        Apart { name: name.into(), e, at, len: text.chars().count() as u32, margin: None }
    }

    fn within(self, which: MarginKind) -> Self {
        Apart { margin: Some(which), ..self }
    }

    fn pos(&self, offset: u32) -> TextPos {
        TextPos { offset, ..self.at.clone() }
    }

    fn click(&mut self, page: u32, x: f32, y: f32) -> (TextPos, CaretRect) {
        let c = match self.margin {
            Some(which) => self.e.zone_info(page, which, Some((x, y))).unwrap().caret,
            None => self.e.hit(page, x, y).unwrap(),
        };
        c.and_then(|c| Some((c.pos, c.rect?))).unwrap_or_else(|| panic!("{}: 누른 자리가 없음 {page} {x} {y}", self.name))
    }

    /// 줄의 첫 글자를 왼쪽에서 누른다.
    fn click_start(&mut self, line: &Line) -> (TextPos, CaretRect) {
        let (pos, r) = self.click(line.row.0, line.x, line.y);
        assert_eq!((&pos, row(&r)), (&self.pos(line.start), line.row), "{} 누르기", self.name);
        (pos, r)
    }

    /// 접힌 곳은 앞줄 끝이라, 줄이 바뀐 자리는 그 줄 첫 글자의 뒤다.
    fn lines(&mut self) -> Vec<Line> {
        let mut out: Vec<Line> = Vec::new();
        for o in self.at.offset..=self.at.offset + self.len {
            let at = self.pos(o);
            let r = rect(&mut self.e, &at);
            if out.last().is_none_or(|l| l.row != row(&r)) {
                let start = if out.is_empty() { o } else { o - 1 };
                out.push(Line { row: row(&r), start, x: if out.is_empty() { r.x } else { r.x - 9.0 }, y: r.y + r.height / 2.0 });
            }
        }
        assert!(out.len() >= 3, "{}: {} 줄", self.name, out.len());
        out
    }
}

/// 형식마다, 접힌 글을 넣은 본문 밖의 자리들.
fn aparts() -> Vec<Apart> {
    let mut out = Vec::new();
    for hwpx in [false, true] {
        let table = if hwpx { edit_fixture_hwpx(EditFixture::Table) } else { edit_fixture(EditFixture::Table) };
        let made = |cmd: EditCmd| move |e: &mut DocEngine| e.apply(&[cmd], 0).expect("만들기").caret.pos;
        let boxed = |at: TextPos| made(EditCmd::InsertBox { at, width: 20_000, height: 24_000, placement: Placement::Inline });
        let mut add = |name: &str, bytes: &[u8], place: &dyn Fn(&mut DocEngine) -> TextPos, count, margin: Option<MarginKind>| {
            let a = Apart::new(&format!("{name} hwpx={hwpx}"), bytes, place, count);
            out.push(match margin {
                Some(which) => a.within(which),
                None => a,
            });
        };
        add("글상자", &table, &|e| boxed(body(0, 1))(e), 6, None);
        add("칸 안의 글상자", &table, &|e| boxed(ZoneSpot::Cell.find(e.core_for_test()))(e), 6, None);
        // hwpx에서는 줄 배치를 비운 이런 칸의 글을 rhwp가 접지 않고 한 줄로 그린다.
        if !hwpx {
            add("글상자 안의 표 칸", &box_fixture(false, false), &|e| BoxSpot::TableCell(0).find(e.core_for_test()), 3, None);
        }
        add("각주", &table, &|e| made(EditCmd::MakeNote { at: body(0, 1), after: None })(e), 12, None);
        add("칸의 각주", &table, &|e| made(EditCmd::MakeNote { at: ZoneSpot::Cell.find(e.core_for_test()), after: None })(e), 12, None);
        add("미주", &table, &|e| made(EditCmd::MakeEndnote { at: body(0, 1), after: None })(e), 12, None);
        for which in [MarginKind::Header, MarginKind::Footer] {
            let make = |e: &mut DocEngine| made(EditCmd::MakeZone { page: 0, which, spot: None })(e);
            add(&format!("{which:?}"), &table, &make, 12, Some(which));
        }
        add("머리말의 표 칸", &margin_table_fixture(hwpx), &|e| {
            e.zone_info(0, MarginKind::Header, None).expect("머리말");
            ZoneSpot::TableInHeader.find(e.core_for_test())
        }, 4, Some(MarginKind::Header));
    }
    out
}

/// 본문 밖에서도 접힌 줄의 맨 앞을 누르면 누른 줄에서 떠나고, 줄 처음으로 가면 그 줄에 그려진다.
#[test]
fn folded_lines_outside_the_body_are_left_from_where_they_are_drawn() {
    for mut a in aparts() {
        let lines = a.lines();
        let name = a.name.clone();
        for (i, line) in lines.iter().enumerate() {
            let (pos, left) = a.click_start(line);
            let up = lines[i.saturating_sub(1)].row;
            let down = lines.get(i + 1).unwrap_or(line).row;
            assert_eq!(rect(&mut a.e, &pos), left, "{name} {i}: 다시 물어도 누른 줄이다");
            for (m, want) in [(Motion::LineStart, line.row), (Motion::LineEnd, line.row), (Motion::Up, up), (Motion::Down, down)] {
                // 누른 뒤, 그리고 줄 안에서 줄 처음으로 간 뒤.
                a.click_start(line);
                let mut at = (pos.clone(), None);
                let r = press(&mut a.e, &mut at, m);
                assert_eq!(row(&r), want, "{name} {i}: 누르고 {m:?} {at:?}");
                assert_eq!(rect(&mut a.e, &at.0), r, "{name} {i}: 누르고 {m:?} 뒤에 묻기");
                // 첫 줄은 번호나 들여쓰기만큼 밀려 있고, 끝 줄은 짧을 수 있다.
                assert!(if m == Motion::LineEnd { r.x > left.x + 5.0 } else { (r.x - left.x).abs() < 40.0 }, "{name} {i}: {m:?} {left:?} {r:?}");
                let mut at = (a.pos(line.start + 2), None);
                let home = press(&mut a.e, &mut at, Motion::LineStart);
                assert_eq!((&at.0, home), (&pos, left), "{name} {i}: 줄 처음으로");
                assert_eq!(row(&press(&mut a.e, &mut at, m)), want, "{name} {i}: 줄 처음에서 {m:?} {at:?}");
            }
            // 줄 끝에서는 그 줄에서 떠난다.
            for (m, want) in [(Motion::LineStart, line.row), (Motion::LineEnd, line.row), (Motion::Up, up), (Motion::Down, down)] {
                let mut at = (a.pos(line.start + 2), None);
                press(&mut a.e, &mut at, Motion::LineEnd);
                assert_eq!(row(&press(&mut a.e, &mut at, m)), want, "{name} {i}: 줄 끝에서 {m:?} {at:?}");
            }
        }
    }
}

/// 본문 밖에서도 위아래는 줄을 하나씩 지나고 가로 자리를 지킨다. 줄의 맨 앞에서 떠나면 줄마다 맨 앞에 선다.
#[test]
fn up_and_down_take_every_line_outside_the_body() {
    for mut a in aparts() {
        let lines = a.lines();
        let name = a.name.clone();
        let from = lines.last().unwrap();
        for by in [0, 3.min(a.at.offset + a.len - from.start)] {
            a.click_start(from);
            let mut at = (a.pos(from.start + by), None);
            for (i, line) in lines.iter().enumerate().rev().skip(1).chain(lines.iter().enumerate().skip(1)) {
                let m = if at.0.offset > line.start { Motion::Up } else { Motion::Down };
                let r = press(&mut a.e, &mut at, m);
                assert_eq!(row(&r), line.row, "{name} {by}: {m:?} {i} {at:?}");
                assert!(i == 0 || at.0.offset == line.start + by, "{name} {by}: {m:?} {i} {at:?} {}", line.start);
            }
        }
    }
}

/// 화면은 커서를 두고도 그 글의 처음과 끝, 곁의 낱말을 묻는다(각주 띠, 메모). 그래도 커서는 그려진 줄에서 떠난다.
#[test]
fn asking_about_other_places_keeps_the_line() {
    let ask = |e: &mut DocEngine, pos: &TextPos| {
        for m in [Motion::DocStart, Motion::DocEnd, Motion::WordLeft, Motion::WordRight] {
            e.move_caret(pos, m, None).unwrap();
        }
    };
    for mut a in aparts() {
        let lines = a.lines();
        let (pos, left) = a.click_start(&lines[1]);
        ask(&mut a.e, &pos);
        assert_eq!(rect(&mut a.e, &pos), left, "{}", a.name);
        assert_eq!(row(&press(&mut a.e, &mut (pos, None), Motion::Down)), lines[2].row, "{}", a.name);
    }
    each_format(move |name, e| {
        let rows = rows(e, 2, 3);
        let first = rect(e, &body(2, 0));
        let c = e.hit(rows[1].0, first.x + 1.0, rows[1].1 as f32 + first.height / 2.0).unwrap().unwrap();
        ask(e, &c.pos);
        assert_eq!(row(&rect(e, &c.pos)), rows[1], "{name}");
        assert_eq!(row(&press(e, &mut (c.pos, None), Motion::Down)), rows[2], "{name}");
    });
}

/// 쪽(단)을 넘는 각주와 미주의 줄도 하나씩 지난다. 쪽이 바뀌는 곳의 뒷줄은 다음 쪽의 첫 줄이다.
#[test]
fn a_note_over_the_page_is_walked_line_by_line() {
    let make: [(&str, fn(TextPos) -> EditCmd); 2] =
        [("각주", |at| EditCmd::MakeNote { at, after: None }), ("미주", |at| EditCmd::MakeEndnote { at, after: None })];
    for (name, cmd) in make {
        let mut a = Apart::new(name, &edit_fixture(EditFixture::Plain { pages: 1 }), |e| e.apply(&[cmd(body(0, 1))], 0).expect("만들기").caret.pos, 220);
        let mut at = (a.at.clone(), None);
        press(&mut a.e, &mut at, Motion::Down);
        let home = press(&mut a.e, &mut at, Motion::LineStart);
        let mut seen = vec![(row(&home), at.0.offset)];
        loop {
            let r = press(&mut a.e, &mut at, Motion::Down);
            if at.0.offset == seen.last().unwrap().1 {
                break;
            }
            assert!((r.x - home.x).abs() < 1.0, "{name}: {r:?}");
            seen.push((row(&r), at.0.offset));
        }
        let by = seen[1].1 - seen[0].1;
        assert!(seen.windows(2).all(|w| w[0].0 < w[1].0 && w[1].1 - w[0].1 == by), "{name}: {seen:?}");
        let turn = seen.iter().position(|(r, _)| r.0 > seen[0].0 .0).unwrap_or_else(|| panic!("{name}: 쪽을 넘지 않음 {seen:?}"));
        for want in seen.iter().rev().skip(1) {
            assert_eq!((row(&press(&mut a.e, &mut at, Motion::Up)), at.0.offset), *want, "{name} 위로");
        }
        for (m, want) in [(Motion::LineStart, turn), (Motion::Up, turn - 1), (Motion::Down, turn + 1)] {
            let (page, y) = seen[turn].0;
            let (pos, r) = a.click(page, home.x + 1.0, y as f32 + home.height / 2.0);
            assert_eq!((row(&r), pos.offset), seen[turn], "{name} 누르기");
            assert_eq!(row(&press(&mut a.e, &mut (pos, None), m)), seen[want].0, "{name} {m:?}");
        }
    }
}

/// 머리말은 쪽마다 그려진다. 다른 쪽의 머리말을 물으면 그 쪽의 네모이고, 돌아오면 누른 줄이다.
#[test]
fn the_line_in_a_header_belongs_to_its_page() {
    let make = EditCmd::MakeZone { page: 0, which: MarginKind::Header, spot: None };
    let mut a = Apart::new("머리말", &edit_fixture(EditFixture::Plain { pages: 3 }), |e| e.apply(&[make], 0).expect("만들기").caret.pos, 12).within(MarginKind::Header);
    let lines = a.lines();
    let (pos, r) = a.click(1, lines[1].x, lines[1].y);
    assert_eq!((pos.offset, row(&r)), (lines[1].start, (1, lines[1].row.1)));
    let mut on = |page: u32| {
        a.e.zone_info(page, MarginKind::Header, None).unwrap();
        row(&rect(&mut a.e, &pos))
    };
    assert_eq!(on(2), (2, lines[0].row.1));
    assert_eq!(on(1), (1, lines[1].row.1));
    assert_eq!(row(&press(&mut a.e, &mut (pos, None), Motion::Down)), (1, lines[2].row.1));
}

/// 글상자보다 길어 보이지 않는 줄에도 하나씩 들어간다. 거기서는 커서가 없다.
#[test]
fn hidden_lines_of_a_box_are_walked_too() {
    let mut a = Apart::new("글상자", &box_fixture(false, false), |e| BoxSpot::GroupFirst.find(e.core_for_test()), 14);
    let mut at = (a.at.clone(), None);
    let mut seen = vec![(0, true)];
    let mut go = |at: &mut (TextPos, Option<f32>), m| {
        let m = a.e.move_caret(&at.0, m, at.1).unwrap();
        assert_eq!(m.rect, a.e.caret_rect(&m.pos).unwrap(), "{:?}", m.pos);
        *at = (m.pos, m.preferred_x);
        (at.0.offset, m.rect.is_some())
    };
    while at.0.offset + 20 < a.len {
        seen.push(go(&mut at, Motion::Down));
        assert!(seen.len() < 40, "{seen:?}");
    }
    let by = seen[1].0;
    assert!(by > 5 && seen.windows(2).all(|w| w[1].0 - w[0].0 == by && w[0].1 >= w[1].1), "{seen:?}");
    assert!(seen[1].1 && !seen.last().unwrap().1, "{seen:?}");
    for want in seen.iter().rev().skip(1) {
        assert_eq!(go(&mut at, Motion::Up), *want, "위로");
    }
}
