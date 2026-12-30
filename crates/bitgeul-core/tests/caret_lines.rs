//! 여러 줄로 보이는 문단 안의 커서: 위아래는 보이는 줄을 하나씩 지나고, 접힌 줄의 경계에서도 커서는 가려던 줄에 그려진다.
//! `cargo test -p bitgeul-core --all-features --test caret_lines`
#![cfg(feature = "testkit")]

use std::sync::Arc;
use std::time::Duration;

use bitgeul_core::config::CoreConfig;
use bitgeul_core::engine::DocEngine;
use bitgeul_core::protocol::{CaretRect, CellStep, DocStatus, EditCmd, Motion, Moved, TextPos};
use bitgeul_core::session::DocManager;
use bitgeul_core::testkit::marked::with_section;
use bitgeul_core::testkit::{edit_fixture, edit_fixture_hwpx, make_odt_with_content, odt_content_xml, EditFixture};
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
