//! 본문의 위아래 화살표로 문서를 끝에서 끝까지 걷는다. 처음에서 아래만, 끝에서 위만 눌러도 반대쪽 끝에 닿고, 멈추거나 돌거나 보이는 줄과
//! 표를 건너뛰지 않으며, 기억한 가로 자리는 그대로다. 넓히는(Shift) 위아래는 닻이 있는 목록의 양 끝에 닿고 거기 놓인 표를 통째로 지난다.
//! 시험 견본 모두와 까다로운 글에서 본다.
//! `cargo test -p bitgeul-core --all-features --test caret_walk`
#![cfg(feature = "testkit")]

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use bitgeul_core::config::CoreConfig;
use bitgeul_core::engine::DocEngine;
use bitgeul_core::protocol::{Align, CaretRect, CellStep, DocStatus, EditCmd, Motion, Moved, ParaProps, TextPos};
use bitgeul_core::session::DocManager;
use bitgeul_core::testkit::*;
use rhwp::model::control::Control;
use rhwp::model::paragraph::{LineSeg, Paragraph};
use rhwp::model::shape::TextWrap;
use rhwp::model::table::TablePageBreak;
use rhwp::DocumentCore;

/// 앱과 같은 길로 열어 핵심부에서 본다. 열리지 않는 견본(암호, 깨진 파일)이면 false.
fn with(path: &Path, f: impl FnOnce(&mut DocEngine) + Send + 'static) -> bool {
    let data = tempfile::tempdir().unwrap();
    let mut cfg = CoreConfig::new(data.path().to_path_buf());
    cfg.temp_roots = Vec::new();
    let m = DocManager::with_config(Arc::new(cfg));
    let s = m.open_path(path);
    let s = m.wait_settled(&s.doc_id, Duration::from_secs(60)).unwrap();
    let ready = matches!(s.status, DocStatus::Ready { .. });
    if ready {
        m.engine_for_test(&s.doc_id, f).unwrap_or_else(|e| panic!("{path:?}: {e:?}"));
    }
    ready
}

fn with_bytes(name: &str, bytes: &[u8], f: impl FnOnce(&mut DocEngine) + Send + 'static) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join(name);
    std::fs::write(&path, bytes).unwrap();
    assert!(with(&path, f), "{name}: 열리지 않음");
}

fn body(para: u32, offset: u32) -> TextPos {
    TextPos { section: 0, para, offset, cell: Vec::new() }
}

/// 문단 1에 놓인 표의 칸 2.
fn cell(offset: u32) -> TextPos {
    TextPos { cell: vec![CellStep { control: 0, cell: 2, para: 0 }], ..body(1, offset) }
}

/// 한 줄에 있는가. 크기가 다른 글이 섞인 줄에서는 커서마다 위 끝이 다르다.
fn level(a: &CaretRect, b: &CaretRect) -> bool {
    a.page == b.page && (a.y + a.height).min(b.y + b.height) - a.y.max(b.y) > a.height.min(b.height) / 2.0
}

type Trail = Vec<(TextPos, Option<CaretRect>)>;

/// 화면처럼 자리와 가로 자리를 이어 주며 더 가지 않을 때까지 누른다.
fn walk(name: &str, e: &mut DocEngine, start: TextPos, x: Option<f32>, m: Motion) -> Trail {
    walk_by(name, e, start, x, m, |e, at, x| e.move_caret(at, m, x).unwrap())
}

/// `start`에서 Shift를 누른 채 걷는다. 고른 끝이 다음 커서다.
fn widen(name: &str, e: &mut DocEngine, start: TextPos, x: Option<f32>, m: Motion) -> Trail {
    let anchor = start.clone();
    walk_by(name, e, start, x, m, |e, at, x| {
        let to = e.extend_from(at, None, m, x).unwrap();
        assert_eq!(e.select(&anchor, &to.pos).unwrap().focus, to.pos, "{name} {m:?}: 고른 끝이 {at:?}에서 간 곳과 다르다");
        to
    })
}

fn walk_by(name: &str, e: &mut DocEngine, start: TextPos, x: Option<f32>, m: Motion, step: impl Fn(&mut DocEngine, &TextPos, Option<f32>) -> Moved) -> Trail {
    let rect = e.caret_rect(&start).unwrap();
    let (mut x, mut out, mut seen) = (x, vec![(start, rect)], HashSet::new());
    loop {
        let (at, from) = out.last().unwrap().clone();
        let spot = |p: &TextPos, r: Option<CaretRect>| (format!("{p:?}"), r.map(|r| (r.page, r.y.round() as i32)));
        assert!(seen.insert(spot(&at, from)), "{name} {m:?} {x:?}: 돈다 {at:?} {from:?}");
        let to = step(e, &at, x);
        if spot(&to.pos, to.rect) == spot(&at, from) {
            return out;
        }
        let keeps = x.zip(to.preferred_x).is_none_or(|(a, b)| (a - b).abs() < 0.1);
        assert!(keeps, "{name} {m:?}: 가로 자리가 {x:?}에서 {:?}로 바뀜 {at:?} → {:?}", to.preferred_x, to.pos);
        x = to.preferred_x;
        out.push((to.pos, to.rect));
    }
}

/// 본문에 보이는 것 하나: 문단과, 그 글의 줄(그 줄의 첫 커서) 또는 거기 놓인 표(컨트롤 순번).
#[derive(Debug)]
struct Shown {
    para: (u32, u32),
    what: Result<CaretRect, u32>,
}

fn shown(e: &mut DocEngine) -> Vec<Shown> {
    let sections = &e.core_for_test().document().sections;
    let paras: Vec<((u32, u32), u32, Vec<u32>)> = (0u32..)
        .zip(sections)
        .flat_map(|(s, sec)| (0u32..).zip(&sec.paragraphs).map(move |(p, para)| ((s, p), para)))
        .map(|(at, p)| {
            let tables = (0u32..).zip(&p.controls).filter(|(_, c)| matches!(c, Control::Table(_))).map(|(i, _)| i).collect();
            (at, p.text.chars().count() as u32, tables)
        })
        .collect();
    let mut out = Vec::new();
    for (para, len, tables) in paras {
        let at = |offset, cell| TextPos { section: para.0, para: para.1, offset, cell };
        // 글 없이 표만 든 문단에는 줄이 없다.
        if len > 0 || tables.is_empty() {
            let mut last: Option<CaretRect> = None;
            for o in (0..=len).step_by(if len > 400 { 7 } else { 1 }) {
                let Some(r) = e.caret_rect(&at(o, Vec::new())).unwrap() else { continue };
                if last.is_none_or(|l| !level(&l, &r)) {
                    out.push(Shown { para, what: Ok(r) });
                }
                last = Some(r);
            }
        }
        for control in tables {
            if e.caret_rect(&at(0, vec![CellStep { control, cell: 0, para: 0 }])).unwrap().is_some() {
                out.push(Shown { para, what: Err(control) });
            }
        }
    }
    out
}

fn passes(path: &Trail, s: &Shown) -> bool {
    path.iter().filter(|(p, _)| (p.section, p.para) == s.para).any(|(p, r)| match &s.what {
        Ok(line) => p.cell.is_empty() && r.is_some_and(|r| level(&r, line)),
        Err(control) => p.cell.first().is_some_and(|c| c.control == *control),
    })
}

fn reaches_both_ends(name: &str, e: &mut DocEngine) {
    let all = shown(e);
    for (from, m) in [(Motion::DocStart, Motion::Down), (Motion::DocEnd, Motion::Up)] {
        let start = e.move_caret(&body(0, 0), from, None).unwrap().pos;
        // 표로 끝나는 문서의 맨 끝에서는 커서가 그 표의 왼쪽 위에 그려진다. 표는 그 아래라 위로는 지나지 않는다.
        let below = |s: &&Shown| m == Motion::Down || s.what.is_ok() || s.para != (start.section, start.para);
        for x in [None, Some(300.0), Some(640.0)] {
            let path = walk(name, e, start.clone(), x, m);
            let missed: Vec<&Shown> = all.iter().filter(below).filter(|s| !passes(&path, s)).collect();
            assert!(missed.is_empty(), "{name} {m:?} {x:?}: 지나지 않음 {:?}, 끝 {:?}", &missed[..missed.len().min(3)], path.last());
        }
    }
    widens_to_both_ends(name, e, &all);
}

/// 글 목록(본문은 구역마다, 표는 표마다 첫 칸과 끝 칸)의 처음과 끝.
fn lists(e: &DocEngine) -> Vec<(TextPos, TextPos)> {
    let ends = |at: TextPos, paras: &[Paragraph]| {
        let mut end = TextPos { offset: paras.last().unwrap().text.chars().count() as u32, ..at.clone() };
        let last = paras.len() as u32 - 1;
        *end.cell.last_mut().map_or(&mut end.para, |c| &mut c.para) = last;
        (at, end)
    };
    let mut out = Vec::new();
    for (section, sec) in (0u32..).zip(&e.core_for_test().document().sections) {
        out.push(ends(TextPos { section, ..body(0, 0) }, &sec.paragraphs));
        for (para, p) in (0u32..).zip(&sec.paragraphs) {
            for (control, c) in (0u32..).zip(&p.controls) {
                let Control::Table(t) = c else { continue };
                for cell in [0, t.cells.len() - 1] {
                    let step = CellStep { control, cell: cell as u32, para: 0 };
                    out.push(ends(TextPos { section, cell: vec![step], ..body(para, 0) }, &t.cells[cell].paragraphs));
                }
            }
        }
    }
    out
}

fn widens_to_both_ends(name: &str, e: &mut DocEngine, all: &[Shown]) {
    for (first, last) in lists(e) {
        for (start, end, m) in [(&first, &last, Motion::Down), (&last, &first, Motion::Up)] {
            let path = widen(name, e, start.clone(), None, m);
            assert_eq!(&path.last().unwrap().0, end, "{name} {m:?}: {start:?}에서 넓힌 끝");
            let lines = all.iter().filter(|s| first.cell.is_empty() && s.para.0 == first.section && s.what.is_ok());
            let missed: Vec<&Shown> = lines.filter(|s| !passes(&path, s)).collect();
            assert!(missed.is_empty(), "{name} {m:?}: 넓히며 지나지 않음 {:?}", &missed[..missed.len().min(3)]);
        }
    }
}

/// 120자 문단에 적힌 줄을 `f`로 바꾼 문서. 받은 문서에는 적힌 줄과 그려지는 줄이 다른 것이 있다.
fn relined(hwpx: bool, f: fn(&mut Vec<LineSeg>)) -> Vec<u8> {
    wide_fixture(hwpx, 1, |d| {
        d.insert_text_native(0, 6, 0, &"가나다라 마바사아 자차카타 파하. ".repeat(6)).unwrap();
        clear_synth_lines(d);
        let lines = &mut d.document_mut().sections[0].paragraphs[6].line_segs;
        assert_eq!(lines.len(), 3, "세 줄");
        f(lines);
    })
}

/// 글과 떠 있는 표가 문단 1에 함께 있는 문서. `beside`면 글이 표의 오른쪽으로 흐르고, 아니면 표가 두 줄 사이에 그려진다.
fn floating_table(hwpx: bool, beside: bool) -> Vec<u8> {
    let mut d = DocumentCore::from_bytes(&edit_fixture(EditFixture::Table)).unwrap();
    d.insert_text_native(0, 1, 0, &"가나다라 마바사아 자차카타 파하. ".repeat(4)).unwrap();
    clear_synth_lines(&mut d);
    let sec = &mut d.document_mut().sections[0];
    sec.raw_stream = None;
    let p = &mut sec.paragraphs[1];
    let Control::Table(t) = &mut p.controls[0] else { panic!("표") };
    if beside {
        t.common.text_wrap = TextWrap::Square;
        t.common.width /= 2;
        t.cells.iter_mut().for_each(|c| c.width /= 2);
        let wide = t.common.width as i32 + 600;
        p.line_segs.iter_mut().for_each(|l| (l.column_start, l.segment_width) = (wide, l.segment_width - wide));
    } else {
        // 줄 정보가 없으면 rhwp는 표가 달린 줄(여기서는 끝 줄)을 표 아래로 내린다.
        t.common.allow_overlap = false;
        p.line_segs.clear();
    }
    if hwpx { d.export_hwpx_native() } else { d.export_hwp_native() }.unwrap()
}

/// `dir`에 견본을 모두 적는다.
fn samples(dir: &Path) -> Vec<PathBuf> {
    let mut out = write_fixture_dir(dir).unwrap();
    out.extend(write_e2e_fixtures(dir).unwrap());
    let mut put = |name: String, bytes: Vec<u8>| {
        let path = dir.join(name);
        std::fs::write(&path, bytes).unwrap();
        out.push(path);
    };
    for hwpx in [false, true] {
        let ext = if hwpx { "hwpx" } else { "hwp" };
        let edit = |kind| if hwpx { edit_fixture_hwpx(kind) } else { edit_fixture(kind) };
        let more = [
            ("캡션", caption_table_fixture(hwpx)),
            ("번호", numbered_fixture(hwpx)),
            ("그림", picture_fixture(hwpx)),
            ("칸 속 개체", inner_object_fixture(hwpx)),
            ("긴 표", long_table_fixture(hwpx)),
            ("쪽 넘는 표", paged_table_fixture(hwpx, 60)),
            ("본문 밖", zone_fixture(hwpx)),
            ("쪽 넘는 메모", paged_memo_fixture(hwpx)),
            ("안쪽 칸 각주", cell_note_fixture(hwpx, true)),
            ("안쪽 칸 미주", cell_endnote_fixture(hwpx, true)),
            ("칸 글상자", cell_box_fixture(hwpx)),
            ("글자처럼 놓인 표", inline_table(&edit(EditFixture::Table), hwpx)),
            ("두 구역", edit(EditFixture::TwoSections)),
            ("긴 문단", edit(EditFixture::LongParagraph)),
            ("첫 문단이 표", table_fixture2(hwpx)),
            ("글과 표가 한 문단", {
                let mut d = DocumentCore::from_bytes(&edit(EditFixture::Table)).unwrap();
                d.insert_text_native(0, 1, 0, "표와 한 문단에 있는 글").unwrap();
                if hwpx { d.export_hwpx_native() } else { d.export_hwp_native() }.unwrap()
            }),
            ("적힌 줄이 하나", relined(hwpx, |lines| lines.truncate(1))),
            ("적힌 줄이 어긋남", relined(hwpx, |lines| {
                lines.remove(1);
                lines[1].text_start += 10;
            })),
            ("적힌 줄의 시작이 뒤로 밀림", relined(hwpx, |lines| lines[1..].iter_mut().for_each(|l| l.text_start += 7))),
            ("두 단", wide_fixture(hwpx, 2, |d| {
                d.set_column_def_native(0, 2, 0, true, 1134).unwrap();
                (0..20).for_each(|p| d.insert_text_native(0, p, 0, &"가나다라 마바사아 자차카타 파하. ".repeat(11)).map(|_| ()).unwrap());
            })),
            ("빈 문단 두 줄", wide_fixture(hwpx, 1, |d| {
                // 빈 문단에 줄 정보가 둘이면 rhwp는 둘째 줄에서 떠나지 못한다.
                let p = &mut d.document_mut().sections[0].paragraphs[5];
                (p.text, p.char_offsets, p.char_count) = (String::new(), Vec::new(), 1);
                p.line_segs.truncate(1);
                p.line_segs.push(LineSeg { text_start: 1, ..p.line_segs[0].clone() });
            })),
        ];
        more.into_iter().for_each(|(name, bytes)| put(format!("{name}.{ext}"), bytes));
        SlotKind::ALL.into_iter().for_each(|k| put(format!("빈 틀 {k:?}.{ext}"), slot_fixture(hwpx, k)));
    }
    put("개체.hwp".into(), object_fixture(ObjectKind::Picture));
    put("칸 개체.hwp".into(), cell_object_fixture());
    put("칸 속 미주.hwp".into(), inner_endnote_fixture(1));
    put("머리말 그림.hwp".into(), margin_picture_fixture());
    put("머리말 글상자.hwp".into(), margin_box_fixture());
    // 옛 문서의 기호는 다른 글자로 그려져 글자 네모를 읽지 못한다.
    put("옛 기호.hwp".into(), wide_fixture(false, 1, |d| {
        d.insert_text_native(0, 3, 0, "기호 \u{a806}\u{a807} 다음 줄\n둘째 줄\n셋째 줄").unwrap();
        let doc = d.document_mut();
        doc.header.version.build = 1;
        doc.header.version.revision = 5;
        doc.header.raw_data = None;
        doc.sections[0].paragraphs[3].line_segs.clear();
    }));

    for (kind, wanted) in [("md_samples", "md"), ("odt_samples", "odt")] {
        for f in std::fs::read_dir(Path::new("tests").join(kind)).unwrap().map(|f| f.unwrap().path()) {
            if f.extension().is_some_and(|x| x == wanted) {
                put(f.file_name().unwrap().to_string_lossy().into_owned(), std::fs::read(&f).unwrap());
            }
        }
    }
    let long = "가나다라 마바사아 자차카타 파하. ".repeat(300);
    let table = "| 가 | 나 |\n|---|---|\n| 다 | 라 |\n";
    put("쪽 넘는 문단.md".into(), format!("앞\n\n{long}\n\n뒤\n").into_bytes());
    put("표뿐.md".into(), table.into());
    put("표로 시작하고 끝남.md".into(), format!("{table}\n가운데\n\n{table}").into_bytes());
    put("여백.odt".into(), with_margins(&["앞", &long, "뒤"]));
    std::fs::write(dir.join("점.png"), png_bytes(200, 300)).unwrap();
    let pic = "![그림](점.png)";
    put("그림.md".into(), format!("{pic}\n\n앞\n\n{pic}\n\n가운데\n\n{pic}\n{pic}\n\n뒤 {pic} 이어서\n\n---\n\n끝\n\n{pic}\n").into_bytes());
    out
}

/// 쪽 여백을 정한 ODT. 쪽의 맨 아래(여백)를 눌러도 글이 나오지 않는다.
fn with_margins(paras: &[&str]) -> Vec<u8> {
    let text: String = paras.iter().map(|p| format!("<text:p>{p}</text:p>")).collect();
    make_odt_with_styles(
        &text,
        "<office:styles/><office:automatic-styles><style:page-layout style:name=\"쪽\"><style:page-layout-properties \
         xmlns:fo=\"urn:oasis:names:tc:opendocument:xmlns:xsl-fo-compatible:1.0\" fo:page-width=\"21cm\" fo:page-height=\"29.7cm\" \
         fo:margin-top=\"2cm\" fo:margin-bottom=\"2cm\" fo:margin-left=\"2cm\" fo:margin-right=\"2cm\"/></style:page-layout>\
         </office:automatic-styles><office:master-styles><style:master-page style:name=\"Standard\" style:page-layout-name=\"쪽\"/>\
         </office:master-styles>",
    )
}

/// 확장자가 `exts`인 견본마다 걷는다. 걸은 문서 수.
fn walk_samples(exts: &[&str]) -> usize {
    let dir = tempfile::tempdir().unwrap();
    let files = samples(dir.path());
    let ours = files.iter().filter(|f| f.extension().is_some_and(|x| exts.iter().any(|e| x == *e)));
    ours.filter(|f| {
        let name = f.file_name().unwrap().to_string_lossy().into_owned();
        with(f, move |e| reaches_both_ends(&name, e))
    })
    .count()
}

#[test]
fn every_hwp_sample_is_walked_from_end_to_end() {
    assert!(walk_samples(&["hwp"]) >= 50);
}

#[test]
fn every_hwpx_sample_is_walked_from_end_to_end() {
    assert!(walk_samples(&["hwpx"]) >= 45);
}

#[test]
fn every_markdown_and_odt_sample_is_walked_from_end_to_end() {
    assert!(walk_samples(&["md", "odt"]) >= 25);
}

/// 칸의 끝 줄이 짧아도 오른쪽에서 아래로 그 줄에 들고, 위로 되짚는다. 줄의 맨 앞으로 가면 맨 앞에 선다.
#[test]
fn a_short_last_line_in_a_cell_is_reached_from_the_right() {
    for (name, bytes) in [("칸.hwp", edit_fixture(EditFixture::Table)), ("칸.hwpx", edit_fixture_hwpx(EditFixture::Table))] {
        with_bytes(name, &bytes, move |e| {
            let put = |e: &mut DocEngine, cmd| e.apply(&[cmd], 0).map(|_| ()).unwrap();
            put(e, EditCmd::InsertText { at: cell(0), text: "가".repeat(200) });
            let at = |e: &mut DocEngine, o| e.caret_rect(&cell(o)).unwrap().unwrap();
            // 접힌 곳의 커서는 앞줄 끝이다.
            let ends: Vec<u32> = (1..200).filter(|&o| { let (a, b) = (at(e, o), at(e, o + 1)); !level(&a, &b) }).collect();
            assert!(ends.len() >= 2, "{name} {ends:?}");
            // 셋째 줄에 한 글자만 남긴다.
            let len = ends[1] + 1;
            put(e, EditCmd::DeleteRange { from: cell(len), to: cell(e.core_for_test().document().sections[0].paragraphs[1].controls.iter().find_map(|c| match c {
                Control::Table(t) => Some(t.cells[2].paragraphs[0].text.chars().count() as u32),
                _ => None,
            }).unwrap()) });
            let right = at(e, ends[0] - 1).x;
            let down = walk(name, e, cell(ends[0] - 1), Some(right), Motion::Down);
            let offsets: Vec<u32> = down.iter().take_while(|(p, _)| p.cell == cell(0).cell).map(|(p, _)| p.offset).collect();
            assert_eq!(offsets, [ends[0] - 1, ends[1] - 1, len], "{name} 아래로");
            assert!(down.last().unwrap().0.cell.is_empty(), "{name} 표 밖으로");
            let up = walk(name, e, cell(len), Some(right), Motion::Up);
            let offsets: Vec<u32> = up.iter().take_while(|(p, _)| p.cell == cell(0).cell).map(|(p, _)| p.offset).collect();
            assert_eq!(offsets, [len, ends[1] - 1, ends[0] - 1], "{name} 위로");
            let left = at(e, 0).x;
            let down = walk(name, e, cell(0), Some(left), Motion::Down);
            assert_eq!(down[1..3].iter().map(|(p, _)| p.offset).collect::<Vec<_>>(), ends[..2], "{name} 왼쪽 끝");
        });
    }
}

/// 줄마다 길이가 다른 칸의 글을 여러 가로 자리로 오르내려도 줄을 하나씩 지난다. 줄 끝에 서면 접힌 곳이고, 그 줄에 그려진다.
#[test]
fn uneven_lines_in_a_cell_are_walked_one_by_one() {
    for (name, bytes) in [("칸.hwp", edit_fixture(EditFixture::Table)), ("칸.hwpx", edit_fixture_hwpx(EditFixture::Table))] {
        with_bytes(name, &bytes, move |e| {
            let text = "가나 다라마바사아자 차카타 파하가나다라마바사 아 자차카타파하 ".repeat(6) + "끝";
            let len = text.chars().count() as u32;
            e.apply(&[EditCmd::InsertText { at: cell(0), text }], 0).unwrap();
            let mut tops: Vec<f32> = Vec::new();
            for o in 0..=len {
                let y = e.caret_rect(&cell(o)).unwrap().unwrap().y;
                if tops.last().is_none_or(|t| y > t + 1.0) {
                    tops.push(y);
                }
            }
            assert!(tops.len() >= 5, "{name} {tops:?}");
            let left = e.caret_rect(&cell(0)).unwrap().unwrap().x;
            for x in (0..60).map(|i| left + 6.0 * i as f32) {
                for (start, m) in [(cell(0), Motion::Down), (cell(len), Motion::Up)] {
                    let path = walk(name, e, start, Some(x), m);
                    let mut seen: Vec<f32> = path.iter().filter(|(p, _)| p.cell == cell(0).cell).map(|(_, r)| r.unwrap().y).collect();
                    if m == Motion::Up {
                        seen.reverse();
                    }
                    let same = seen.len() == tops.len() && seen.iter().zip(&tops).all(|(a, b)| (a - b).abs() < 2.0);
                    assert!(same, "{name} {m:?} {x}: {seen:?} 줄 {tops:?}");
                }
            }
        });
    }
}

/// 쪽을 넘는 칸의 글도 줄마다 지나고, 커서는 지나는 줄에 그려진다.
#[test]
fn a_cell_over_the_page_is_walked_line_by_line() {
    for (name, hwpx) in [("칸.hwp", false), ("칸.hwpx", true)] {
        let mut core = DocumentCore::from_bytes(&edit_fixture(EditFixture::Table)).unwrap();
        let sec = &mut core.document_mut().sections[0];
        sec.raw_stream = None;
        let Control::Table(t) = &mut sec.paragraphs[1].controls[0] else { panic!("표") };
        t.page_break = TablePageBreak::CellBreak;
        let bytes = if hwpx { core.export_hwpx_native() } else { core.export_hwp_native() }.unwrap();
        with_bytes(name, &bytes, move |e| {
            e.apply(&[EditCmd::InsertText { at: cell(0), text: "가나다라 마바사 ".repeat(500) }], 0).unwrap();
            for (start, m) in [(cell(0), Motion::Down), (cell(4500), Motion::Up)] {
                let path = walk(name, e, start, None, m);
                let inside: Vec<_> = path.iter().filter(|(p, _)| p.cell == cell(0).cell).map(|(p, r)| (r.unwrap(), p.offset)).collect();
                assert!(inside.len() > 60, "{name} {m:?}: {}", inside.len());
                let pages: HashSet<u32> = inside.iter().map(|(r, _)| r.page).collect();
                assert!(pages.len() > 1, "{name} {m:?}: {pages:?}");
                for w in inside.windows(2) {
                    let (a, b) = ((w[0].0.page, w[0].0.y, w[0].1), (w[1].0.page, w[1].0.y, w[1].1));
                    let (a, b) = if m == Motion::Down { (a, b) } else { (b, a) };
                    assert!((a.0, a.1) < (b.0, b.1) && a.2 < b.2 && b.2 - a.2 < 90, "{name} {m:?}: {a:?} → {b:?}");
                }
                assert!(path.last().unwrap().0.cell != cell(0).cell, "{name} {m:?}: 칸 밖으로");
            }
        });
    }
}

/// 줄바꿈으로 나눈 칸의 짧은 줄은 가운데나 오른쪽으로 맞춰도 하나씩 지난다.
#[test]
fn short_lines_in_a_cell_are_walked_whatever_the_alignment() {
    for (name, bytes) in [("칸.hwp", edit_fixture(EditFixture::Table)), ("칸.hwpx", edit_fixture_hwpx(EditFixture::Table))] {
        for align in [Align::Left, Align::Center, Align::Right] {
            with_bytes(name, &bytes, move |e| {
                let text = "첫 줄은 조금 깁니다\n짧음\n셋째 줄이 가장 긴 줄입니다\n넷째";
                let len = text.chars().count() as u32;
                let props = ParaProps { align: Some(align), ..ParaProps::default() };
                let old = paragraph_of(e.core_for_test(), &cell(0)).text.chars().count() as u32;
                e.apply(&[EditCmd::DeleteRange { from: cell(0), to: cell(old) }], 0).unwrap();
                for part in text.split_inclusive('\n').rev().flat_map(|l| [(l.ends_with('\n')).then_some("\n"), Some(l.trim_end_matches('\n'))]).flatten() {
                    e.apply(&[EditCmd::InsertText { at: cell(0), text: part.into() }], 0).unwrap();
                }
                e.apply(&[EditCmd::FormatParas { start: cell(0), end: cell(0), props }], 0).unwrap();
                let line = |o: u32| text.chars().take(o as usize).filter(|c| *c == '\n').count();
                for o in 0..=len {
                    for (m, to) in [(Motion::Down, line(o) + 1), (Motion::Up, line(o).wrapping_sub(1))] {
                        let at = e.move_caret(&cell(o), m, None).unwrap().pos;
                        let inside = at.cell == cell(0).cell;
                        assert_eq!(inside, to < 4, "{name} {align:?} {m:?} {o} → {at:?}");
                        assert!(!inside || line(at.offset) == to, "{name} {align:?} {m:?} {o} → {}", at.offset);
                    }
                }
            });
        }
    }
}

/// 한 문단의 두 줄 사이에 그려진 표로 들어가고, 넓히는 이동은 그 표를 지나 다음 줄로 간다.
#[test]
fn a_table_between_two_lines_of_a_paragraph_is_entered() {
    for (name, hwpx) in [("사이.hwp", false), ("사이.hwpx", true)] {
        with_bytes(name, &floating_table(hwpx, false), move |e| {
            // 고치면 줄 정보가 생긴다.
            e.apply(&[EditCmd::InsertText { at: body(1, 76), text: "끝".into() }], 0).unwrap();
            let y = |e: &mut DocEngine, at: &TextPos| e.caret_rect(at).unwrap().unwrap().y;
            let (first, table, last) = (y(e, &body(1, 0)), y(e, &TextPos { cell: vec![CellStep { control: 0, cell: 0, para: 0 }], ..body(1, 0) }), y(e, &body(1, 77)));
            assert!(first < table && table < last, "{name}: {first} {table} {last}");
            assert!(!paragraph_of(e.core_for_test(), &body(1, 0)).line_segs.is_empty(), "{name}: 줄 정보");
            reaches_both_ends(name, e);
        });
    }
}

/// 표 옆으로 글이 흐르면 가로 자리가 가까운 쪽으로 간다.
#[test]
fn text_beside_a_table_is_walked_on_its_own_side() {
    for (name, hwpx) in [("옆.hwp", false), ("옆.hwpx", true)] {
        with_bytes(name, &floating_table(hwpx, true), move |e| {
            let lines: Vec<Shown> = shown(e).into_iter().filter(|s| s.para == (0, 1)).collect();
            assert!(lines.len() >= 4, "{name}: {lines:?}");
            for (from, m) in [(body(0, 0), Motion::Down), (body(2, 0), Motion::Up)] {
                for (x, table) in [(200.0, true), (500.0, false)] {
                    let path = walk(name, e, from.clone(), Some(x), m);
                    for s in lines.iter().filter(|s| s.what.is_err() == table) {
                        assert!(passes(&path, s), "{name} {m:?} {x}: 지나지 않음 {s:?}, {path:?}");
                    }
                }
                widens_to_both_ends(name, e, &lines);
            }
        });
    }
}
