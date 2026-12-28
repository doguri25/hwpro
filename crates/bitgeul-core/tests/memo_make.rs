//! 고른 글에 메모를 단다(`EditCmd::AddMemo`). hwpx만 받는다.
//! `cargo test -p bitgeul-core --all-features --test memo_make`
//!
//! 시험 문서의 줄 배치는 rhwp의 계산과 다르게 바꿔 둔다(한/글이 쓴 문서는 대개 그렇다). 그래야 줄을 다시 접은 것이 드러난다.
#![cfg(feature = "testkit")]

use std::io::{Cursor, Read};

use bitgeul_core::engine::DocEngine;
use bitgeul_core::preserve::hwpx::{section_prefix, top_units};
use bitgeul_core::preserve::open_core;
use bitgeul_core::protocol::{CellStep, DocFormat, EditCmd, ErrorCode, NoMemo, NoNote, PicRef, TextPos};
use bitgeul_core::testkit::{edit_fixture, hwp_fixture, locked_hwpx_fixture, memo_link_fixture, object_fixture, EditFixture, ObjectKind};
use rhwp::document_core::hyperlink::HyperlinkTarget;
use rhwp::model::control::{Control, Field, Ruby};
use rhwp::model::paragraph::{LineSeg, MarkpenMark, Paragraph};
use rhwp::model::shape::{Caption, CaptionDirection};
use rhwp::model::style::Style;
use rhwp::DocumentCore;

const NOW: u64 = 1_800_000_000_123;
/// 한컴이 모든 메모에 적는 `fieldid`.
const FIELD_ID: u32 = 623_209_829;
/// 여러 줄 문단.
const LONG: u32 = 5;
/// 글 끝에 표가 놓인 문단("가나다라").
const HOST: u32 = 1;

fn body(para: u32, offset: u32) -> TextPos {
    TextPos { section: 0, para, offset, cell: vec![] }
}

/// `HOST`의 표 `control`번째의 칸 `cell`.
fn in_cell(control: u32, cell: u32, offset: u32) -> TextPos {
    TextPos { cell: vec![CellStep { control, cell, para: 0 }], ..body(HOST, offset) }
}

fn add(start: TextPos, end: u32, text: &str, author: &str) -> EditCmd {
    let end = TextPos { offset: end, ..start.clone() };
    EditCmd::AddMemo { start, end, text: text.into(), author: author.into(), time: None }
}

/// 받은 문서의 줄 높이.
#[derive(Clone, Copy, PartialEq)]
enum Height {
    /// 키운다. 칸의 줄 높이까지 바꾸면 표 크기가 달라지므로 칸과 표가 달린 문단은 기준선만 옮긴다.
    Skewed,
    /// 표가 달린 문단의 것도 키운다.
    Tall,
    /// rhwp의 셈 그대로.
    Same,
}

/// 줄 배치를 rhwp 계산과 다르게 바꾼다.
fn skew(p: &mut Paragraph, cell: bool, how: Height) {
    let low = cell || (how == Height::Skewed && p.controls.iter().any(|c| matches!(c, Control::Table(_))));
    for l in &mut p.line_segs {
        match how {
            Height::Same => {}
            _ if low => l.baseline_distance += 50,
            _ => {
                l.line_height += 400;
                l.text_height += 400;
            }
        }
        l.tag &= !LineSeg::TAG_IMPLEMENTATION_PROPERTY;
    }
    for c in &mut p.controls {
        if let Control::Table(t) = c {
            t.cells.iter_mut().flat_map(|c| &mut c.paragraphs).for_each(|q| skew(q, true, how));
        }
    }
}

/// 받은 문서: `object_fixture(Table)`의 문단들(1~4에 표)과 여러 줄 문단(5), 그 뒤의 문단들. 표의 첫 칸도 여러 줄이다.
fn received() -> Vec<u8> {
    received_with(Height::Skewed, |_| {})
}

fn received_with(how: Height, more: impl FnOnce(&mut DocumentCore)) -> Vec<u8> {
    let mut core = open_core(&object_fixture(ObjectKind::Table)).expect("열기");
    let long: String = (0..100).map(|i| format!("낱말{i} ")).collect();
    core.insert_text_native(0, LONG as usize, 0, &long).expect("긴 글");
    for text in ["뒤 문단", "끝 문단"] {
        let last = core.document().sections[0].paragraphs.len() - 1;
        let len = core.document().sections[0].paragraphs[last].text.chars().count();
        core.split_paragraph_native(0, last, len, None).expect("나누기");
        core.insert_text_native(0, last + 1, 0, text).expect("글");
    }
    let table = control_of(&core.document().sections[0].paragraphs[HOST as usize], |c| matches!(c, Control::Table(_)));
    core.insert_text_in_cell_by_path(0, HOST as usize, &[(table, 0, 0)], 0, &long.chars().take(200).collect::<String>()).expect("칸 글");
    more(&mut core);
    core.document_mut().sections[0].raw_stream = None;
    core.document_mut().sections[0].paragraphs.iter_mut().for_each(|p| skew(p, false, how));
    core.export_hwpx_native().expect("내보내기")
}

/// 파일의 `para`번 문단 끝에, 글의 끝을 넘는 줄 넷을 더 적는다. rhwp는 이런 줄을 쓰지 않으므로 파일을 고친다.
fn with_spare_lines(o: &[u8], para: usize) -> Vec<u8> {
    let mut z = zip::ZipArchive::new(Cursor::new(o)).expect("zip");
    let mut w = zip::ZipWriter::new(Cursor::new(Vec::new()));
    for i in 0..z.len() {
        let f = z.by_index_raw(i).expect("항목");
        if f.name().expect("이름") != "Contents/section0.xml" {
            w.raw_copy_file(f).expect("옮기기");
            continue;
        }
        drop(f);
        let mut x = section_xml(o);
        let unit = top_units(&x, &section_prefix(&x).expect("머리")).expect("단위")[para].clone();
        let end = unit.start + x[unit.clone()].rfind("</hp:linesegarray>").expect("줄");
        let from = unit.start + x[unit.start..end].rfind("<hp:lineseg ").expect("마지막 줄");
        let last = x[from..end].to_string();
        let field = |k: &str| last.split(&format!("{k}=\"")).nth(1).and_then(|v| v.split('"').next()).and_then(|v| v.parse::<i64>().ok()).expect("값");
        let (y, step) = (field("vertpos"), field("vertsize") + field("spacing"));
        let more: String = (1..=4)
            .map(|k| last.replace(&format!("textpos=\"{}\"", field("textpos")), &format!("textpos=\"{}\"", 5_000 + k)).replace(&format!("vertpos=\"{y}\""), &format!("vertpos=\"{}\"", y + k * step)))
            .collect();
        x.insert_str(end, &more);
        w.start_file("Contents/section0.xml", zip::write::SimpleFileOptions::default()).expect("항목");
        std::io::Write::write_all(&mut w, x.as_bytes()).expect("쓰기");
    }
    w.finish().expect("닫기").into_inner()
}

/// 다른 프로그램이 쓴 hwpx: rhwp가 hwp에서 바꾸었다는 표시를 뺀다. 이런 문서를 열 때 rhwp는 줄이 없는 문단의 줄을 나눈다.
fn unmarked(o: &[u8]) -> Vec<u8> {
    let mut z = zip::ZipArchive::new(Cursor::new(o)).expect("zip");
    let mut w = zip::ZipWriter::new(Cursor::new(Vec::new()));
    for i in 0..z.len() {
        let f = z.by_index_raw(i).expect("항목");
        if !f.name().expect("이름").starts_with("META-INF/rhwp-") {
            w.raw_copy_file(f).expect("옮기기");
        }
    }
    w.finish().expect("닫기").into_inner()
}

fn control_of(p: &Paragraph, f: impl Fn(&Control) -> bool) -> usize {
    p.controls.iter().position(f).expect("컨트롤")
}

fn open(o: &[u8]) -> DocEngine {
    let e = DocEngine::open(o).expect("열기");
    assert!(e.editability().editable, "{:?}", e.editability());
    e
}

/// 제품의 저장 길: 병합, 단위 검사, 다시 열어 견주기.
fn save(e: &mut DocEngine) -> Vec<u8> {
    let snap = e.export_for_save().expect("내보내기");
    let out = snap.merged().expect("병합");
    snap.check(&out).expect("검증");
    out
}

fn section_xml(b: &[u8]) -> String {
    let mut out = String::new();
    zip::ZipArchive::new(Cursor::new(b)).expect("zip").by_name("Contents/section0.xml").expect("구역").read_to_string(&mut out).expect("읽기");
    out
}

fn units(b: &[u8]) -> Vec<String> {
    let x = section_xml(b);
    top_units(&x, "hp").expect("단위").into_iter().map(|r| x[r].to_string()).collect()
}

/// zip 항목들의 이름과 푼 바이트.
fn entries(b: &[u8]) -> Vec<(String, Vec<u8>)> {
    let mut z = zip::ZipArchive::new(Cursor::new(b)).expect("zip");
    (0..z.len())
        .map(|i| {
            let mut e = z.by_index(i).expect("항목");
            let mut data = Vec::new();
            e.read_to_end(&mut data).expect("읽기");
            (e.name().expect("이름").to_string(), data)
        })
        .collect()
}

fn para<'a>(core: &'a DocumentCore, at: &TextPos) -> &'a Paragraph {
    let mut p = &core.document().sections[at.section as usize].paragraphs[at.para as usize];
    for s in &at.cell {
        let Control::Table(t) = &p.controls[s.control as usize] else { panic!("표") };
        p = &t.cells[s.cell as usize].paragraphs[s.para as usize];
    }
    p
}

fn memo_fields(p: &Paragraph) -> Vec<&Field> {
    p.controls.iter().filter_map(|c| if let Control::Field(f) = c { Some(f) } else { None }).filter(|f| f.command.starts_with("MEMO/")).collect()
}

/// 줄마다 (그 줄이 시작하는 글자, 자리와 크기). 시작하는 칸은 메모의 표지만큼 밀리므로 글자 순번으로 본다.
fn lines(p: &Paragraph) -> Vec<(usize, LineSeg)> {
    let first = |l: &LineSeg| {
        let at = p.line_seg_text_start_of(l.text_start);
        p.char_offsets.iter().filter(|o| **o < at).count()
    };
    p.line_segs.iter().map(|l| (first(l), LineSeg { text_start: 0, ..l.clone() })).collect()
}

/// 구역의 모든 문단(칸 안까지)의 줄.
fn all_lines(core: &DocumentCore) -> Vec<Vec<(usize, LineSeg)>> {
    fn go(list: &[Paragraph], out: &mut Vec<Vec<(usize, LineSeg)>>) {
        for p in list {
            out.push(lines(p));
            for c in &p.controls {
                if let Control::Table(t) = c {
                    t.cells.iter().for_each(|c| go(&c.paragraphs, out));
                }
            }
        }
    }
    let mut out = Vec::new();
    go(&core.document().sections[0].paragraphs, &mut out);
    out
}

/// 저장본의 단위에서 메모(시작과 끝 표지)를 빼고, 나뉜 글 조각을 잇고, 밀린 줄 시작을 되돌린 것.
fn without_memo(unit: &str) -> String {
    let mut x = unit.to_string();
    let cut = |x: &mut String, from: &str, to: &str| {
        let a = x.find(from).unwrap_or_else(|| panic!("{from} 없음"));
        let b = a + x[a..].find(to).expect("끝") + to.len();
        x.replace_range(a..b, "");
        a
    };
    let begin = cut(&mut x, "<hp:ctrl><hp:fieldBegin", "</hp:fieldBegin></hp:ctrl>");
    let end = cut(&mut x, "<hp:ctrl><hp:fieldEnd", "</hp:ctrl>");
    assert!(begin <= end);
    // 고친 문단의 `id`는 어느 고침에서나 rhwp의 차례 번호가 된다(내용이 아니다, `preserve/hwpx.rs`).
    without_id(&x.replace("</hp:t><hp:t>", "").replace("<hp:t></hp:t>", ""))
}

/// 문단(칸 안까지)의 `id`를 가린 것.
fn without_id(unit: &str) -> String {
    let mut parts = unit.split("<hp:p id=\"");
    let head = parts.next().unwrap_or("").to_string();
    parts.fold(head, |x, p| x + "<hp:p" + p.split_once('"').expect("문단 id").1)
}

/// 단위의 `textpos`들과, 그것을 가린 나머지.
fn textpos(unit: &str) -> (Vec<u32>, String) {
    let mut parts = unit.split("textpos=\"");
    let mut rest = parts.next().unwrap_or("").to_string();
    let mut at = Vec::new();
    for p in parts {
        let (n, tail) = p.split_once('"').expect("값");
        at.push(n.parse().expect("수"));
        rest.push_str(tail);
    }
    (at, rest)
}

/// ① 저장하고 다시 열면 글·이름·걸린 글이 같다. ② 그 문단은 메모를 빼면 받은 바이트이고, 다른 단위와 다른 항목은 모두 원본이다.
#[test]
fn a_memo_is_saved_and_nothing_else_changes() {
    let o = received();
    let mut e = open(&o);
    let r = e.apply(&[add(body(LONG, 3), 8, "\n근거 확인\n\n둘째 줄\n \n", " 홍/길;동 ")], NOW).expect("달기");
    assert!(r.keep_caret);
    assert_eq!(r.revision, 1);
    let out = save(&mut e);
    for doc in [&mut e, &mut open(&out)] {
        let m = doc.memos().expect("메모");
        assert_eq!(m.total, 1);
        let m = &m.memos[0];
        assert_eq!((m.text.as_str(), m.author.as_str(), m.quote.as_str()), ("근거 확인\n\n둘째 줄", "홍길동", " 낱말1 "));
        assert_eq!((m.start.clone(), m.end.clone()), (Some(body(LONG, 3)), Some(body(LONG, 8))));
    }
    let (was, now) = (units(&o), units(&out));
    assert_eq!(was.len(), now.len());
    for (i, (a, b)) in was.iter().zip(&now).enumerate() {
        assert_eq!(a == b, i != LONG as usize, "단위 {i}");
    }
    let host = &now[LONG as usize];
    let ((a, was), (b, now)) = (textpos(&without_id(&was[LONG as usize])), textpos(&without_memo(host)));
    assert_eq!(was, now);
    assert!(a.len() > 3, "여러 줄이어야 한다: {a:?}");
    assert_eq!(b, a.iter().map(|x| if *x == 0 { 0 } else { x + 16 }).collect::<Vec<_>>());
    for (a, b) in entries(&o).iter().zip(&entries(&out)).filter(|(a, _)| a.0 != "Contents/section0.xml" && !a.0.starts_with("Preview/")) {
        assert_eq!(a.0, b.0);
        assert!(a.1 == b.1, "{} 바뀜", a.0);
    }
    // 한컴 저장본의 값.
    assert!(host.contains(&format!("<hp:stringParam name=\"Command\">MEMO/65535/1/{}/{}/홍길동/\\;;</hp:stringParam>", filetime() as u32, filetime() >> 32)), "{host}");
    assert_eq!(host.matches("fieldid=\"623209829\"").count(), 2, "{host}");
}

fn filetime() -> u64 {
    (NOW + 11_644_473_600_000) * 10_000
}

/// ③ 여러 줄 문단의 어디에 달아도, 칸에 달아도 줄이 그대로다. 저장본을 다시 열어도 그렇다.
#[test]
fn lines_stay_where_they_were() {
    let o = received();
    let table = table_at(&open(&o)) as u32;
    let starts = |at: &TextPos| lines(para(&open_core(&o).expect("열기"), at)).iter().map(|l| l.0 as u32).collect::<Vec<_>>();
    let len = |at: &TextPos| para(&open_core(&o).expect("열기"), at).text.chars().count() as u32;
    let mut cases = Vec::new();
    for at in [body(LONG, 0), in_cell(table, 0, 0)] {
        let (s, len) = (starts(&at), len(&at));
        assert!(s.len() > 2, "여러 줄이어야 한다: {s:?}");
        // 첫 줄, 줄의 처음부터, 줄을 걸쳐, 줄 끝까지, 가운데 줄 안, 문단 끝, 문단 통째.
        for (a, b) in [(0, 2), (1, 3), (s[1], s[1] + 2), (s[1] - 2, s[1] + 2), (s[1] - 2, s[1]), (s[1] + 1, s[2] - 1), (len - 2, len), (0, len)] {
            cases.push((TextPos { offset: a, ..at.clone() }, b));
        }
    }
    let was = all_lines(&open_core(&o).expect("열기"));
    for (at, end) in cases {
        let mut e = open(&o);
        e.apply(&[add(at.clone(), end, "확인", "")], NOW).unwrap_or_else(|x| panic!("{at:?}~{end}: {x:?}"));
        assert_eq!(all_lines(e.core_for_test()), was, "{at:?}~{end}");
        let out = save(&mut e);
        assert_eq!(all_lines(&open_core(&out).expect("다시 열기")), was, "다시 연 {at:?}~{end}");
        for (i, (a, b)) in units(&o).iter().zip(&units(&out)).enumerate() {
            assert_eq!(a == b, i != at.para as usize, "단위 {i} {at:?}~{end}");
        }
    }
}

/// 한 줄 더 나뉜 문단으로 바꾼다. 늘어난 높이를 답한다.
fn one_more_line(p: &mut Paragraph) -> i32 {
    let (n, len, first) = (p.line_segs.len() as u32 + 1, p.text.chars().count() as u32, p.line_segs[0].clone());
    let step = first.line_height + first.line_spacing;
    let line = |i: u32| LineSeg { text_start: len * i / n, vertical_pos: first.vertical_pos + i as i32 * step, ..first.clone() };
    p.line_segs = (0..n).map(line).collect();
    step
}

/// 줄 수부터 rhwp의 셈과 다른 문서(글자 폭이 조금 다른 글꼴로 쓴 한/글 문서). rhwp는 걸린 문단을 다시 접으며 뒤 문단을(칸이면 같은 칸의
/// 뒤 문단을) 옮기는데, 그것까지 모두 그대로여야 한다.
#[test]
fn lines_folded_by_another_program_stay() {
    fn stretch(paras: &mut [Paragraph]) {
        let step = one_more_line(&mut paras[0]);
        paras[1..].iter_mut().flat_map(|p| &mut p.line_segs).for_each(|l| l.vertical_pos += step);
    }
    fn cell(core: &DocumentCore) -> (usize, &[Paragraph]) {
        let p = &core.document().sections[0].paragraphs[HOST as usize];
        let at = control_of(p, |c| matches!(c, Control::Table(_)));
        let Control::Table(t) = &p.controls[at] else { panic!("표") };
        (at, &t.cells[0].paragraphs)
    }
    let o = received_with(Height::Same, |core| {
        let (table, len) = (cell(core).0, cell(core).1[0].text.chars().count());
        core.split_paragraph_in_cell_native(0, HOST as usize, table, 0, 0, len - 5, None).expect("칸 문단 나누기");
        let paras = &mut core.document_mut().sections[0].paragraphs;
        stretch(&mut paras[LONG as usize..]);
        let Control::Table(t) = &mut paras[HOST as usize].controls[table] else { panic!("표") };
        stretch(&mut t.cells[0].paragraphs);
    });
    let received = open_core(&o).expect("열기");
    let was = all_lines(&received);
    let table = cell(&received).0;
    // 바탕이 정말 rhwp의 셈과 다르다: rhwp의 넣기만 부르면 뒤 문단들이 옮겨 간다.
    let mut plain = open_core(&o).expect("열기");
    let last = |paras: &[Paragraph]| paras.last().expect("끝 문단").line_segs[0].vertical_pos;
    plain.insert_memo_at(0, LONG as usize, 3, 8, "", "글").expect("넣기");
    assert_ne!(last(&plain.document().sections[0].paragraphs), last(&received.document().sections[0].paragraphs));
    plain.insert_memo_by_path(0, HOST as usize, &[(table, 0, 0)], 1, 3, "", "글").expect("넣기");
    assert_ne!(last(cell(&plain).1), last(cell(&received).1));

    for at in [body(LONG, 3), in_cell(table as u32, 0, 1)] {
        let mut e = open(&o);
        e.apply(&[add(at.clone(), at.offset + 4, "확인", "")], NOW).unwrap_or_else(|x| panic!("{at:?}: {x:?}"));
        assert_eq!(all_lines(e.core_for_test()), was, "{at:?}");
        let (old, new) = (units(&o), units(&save(&mut e)));
        for (i, (a, b)) in old.iter().zip(&new).enumerate() {
            assert_eq!(a == b, i != at.para as usize, "단위 {i} {at:?}");
        }
        let host = at.para as usize;
        assert_eq!(textpos(&without_id(&old[host])).1, textpos(&without_memo(&new[host])).1, "{at:?}");
    }
}

fn table_at(e: &DocEngine) -> usize {
    control_of(&e.core_for_test().document().sections[0].paragraphs[HOST as usize], |c| matches!(c, Control::Table(_)))
}

/// ④ 되돌리면 받은 바이트다. 다시 하면 시각까지 처음 단 것과 같다.
#[test]
fn undo_gives_the_received_bytes_and_redo_the_same_memo() {
    let o = received();
    for at in [body(LONG, 3), in_cell(table_at(&open(&o)) as u32, 0, 2)] {
        let mut e = open(&o);
        e.apply(&[add(at.clone(), at.offset + 4, "근거", "홍길동")], NOW).expect("달기");
        let first = save(&mut e);
        let r = e.undo(NOW + 1).expect("되돌리기").expect("한 일");
        assert!(r.keep_caret);
        assert_eq!(e.memos().expect("메모").total, 0);
        assert!(save(&mut e) == o, "받은 바이트가 아님: {at:?}");
        assert!(e.redo(NOW + 999_999).expect("다시 하기").expect("한 일").keep_caret);
        assert!(save(&mut e) == first, "처음 단 것과 다름: {at:?}");
        e.undo(NOW + 2).expect("되돌리기");
        assert!(save(&mut e) == o);
    }
}

/// ⑤ 메모가 문단의 표 앞에 끼면 표의 순번이 하나 밀리고, 되돌리고 다시 할 때도 알린다. 메모가 표 뒤에 끼면 알릴 것이 없다.
#[test]
fn a_table_after_the_memo_moves_by_one() {
    let o = received();
    let mut e = open(&o);
    let table = table_at(&e) as u32;
    let r = e.apply(&[add(body(HOST, 1), 3, "확인", "")], NOW).expect("달기");
    let shift = |r: &bitgeul_core::protocol::EditResult| r.shifts.iter().map(|s| (s.at.clone(), s.delta)).collect::<Vec<_>>();
    let at = PicRef { section: 0, para: HOST, cell: vec![], control: table };
    assert_eq!(shift(&r), [(at.clone(), 1)]);
    assert_eq!(table_at(&e) as u32, table + 1);
    assert_eq!(shift(&e.undo(NOW).unwrap().unwrap()), [(at.clone(), -1)]);
    assert_eq!(shift(&e.redo(NOW).unwrap().unwrap()), [(at, 1)]);
    // 밀린 순번으로 칸을 고치고 그 칸에도 단다.
    let cell = |offset| in_cell(table + 1, 0, offset);
    e.apply(&[EditCmd::InsertText { at: cell(0), text: "새 글".into() }], NOW).expect("칸 글");
    e.apply(&[add(cell(0), 2, "칸 메모", "")], NOW).expect("칸에 달기");
    let mut again = open(&save(&mut e));
    let quotes: Vec<_> = again.memos().unwrap().memos.into_iter().map(|m| (m.quote, m.text)).collect();
    assert_eq!(quotes, [("나다".into(), "확인".into()), ("새 ".into(), "칸 메모".to_string())]);
}

/// ⑥ 한 문서에 둘을 달고, 저장해 다시 연 뒤 셋째를 단다. 받은 메모가 있는 문서에도 단다.
#[test]
fn several_memos_in_one_document() {
    let o = received();
    let mut e = open(&o);
    e.apply(&[add(body(LONG, 6), 8, "둘", "")], NOW).expect("달기");
    e.apply(&[add(body(LONG, 0), 3, "하나", "")], NOW).expect("같은 문단에 달기");
    let twice = save(&mut e);
    let mut e = open(&twice);
    e.apply(&[add(body(LONG, 3), 6, "셋", "")], NOW).expect("맞닿은 글에 달기");
    e.apply(&[add(body(LONG + 1, 0), 1, "넷", "")], NOW).expect("다른 문단에 달기");
    let mut e = open(&save(&mut e));
    let texts: Vec<_> = e.memos().unwrap().memos.into_iter().map(|m| m.text).collect();
    assert_eq!(texts, ["하나", "셋", "둘", "넷"]);
    let list = &e.core_for_test().document().sections[0].paragraphs;
    let mut numbers: Vec<_> = list.iter().flat_map(memo_fields).map(|f| f.memo_index).collect();
    numbers.sort_unstable();
    assert_eq!(numbers, [1, 2, 3, 4]);

    let linked = memo_link_fixture(true);
    let mut e = open(&linked);
    let last = e.core_for_test().document().sections[0].paragraphs.len() as u32 - 1;
    e.apply(&[add(body(last, 0), 3, "새 메모", "")], NOW).expect("받은 메모가 있는 문서에 달기");
    let mut again = open(&save(&mut e));
    let texts: Vec<_> = again.memos().unwrap().memos.into_iter().map(|m| (m.author, m.text)).collect();
    assert_eq!(texts, [("홍길동".into(), "첫 메모\n둘째 줄".into()), ("".into(), "칸 메모".into()), ("".to_string(), "새 메모".to_string())]);
    e.undo(NOW).expect("되돌리기");
    assert!(save(&mut e) == linked);
}

/// 받은 파일이 쓴 필드 번호는 그 필드가 지워졌어도 새 메모에 주지 않는다. rhwp는 지금 남은 것의 가장 큰 번호 + 1을 주므로, 번호가 이어진 두
/// 링크 가운데 큰 쪽을 지우면 그 번호를 다시 준다. 저장 병합은 그런 메모를 새 메모로 보지 않는다. 다시 해도 같은 번호다.
#[test]
fn a_new_memo_does_not_take_the_number_of_a_deleted_link() {
    const FIRST: u32 = 900_000_001;
    let o = received_with(Height::Skewed, |core| {
        let end = core.document().sections[0].paragraphs.len() - 1;
        let len = core.document().sections[0].paragraphs[end].text.chars().count();
        core.split_paragraph_native(0, end, len, None).expect("나누기");
        core.insert_text_native(0, end + 1, 0, "맨 끝").expect("글");
        for (id, para) in (FIRST..).zip([end - 1, end]) {
            core.insert_hyperlink_native(&HyperlinkTarget::body(0, para), 0, 2, "https://example.com").expect("링크");
            let p = &mut core.document_mut().sections[0].paragraphs[para];
            let Some(Control::Field(f)) = p.controls.first_mut() else { panic!("링크") };
            (f.field_id, f.instance_id) = (id, Some(FIELD_ID));
            p.field_ranges[0].end_field_id = FIELD_ID;
        }
    });
    let mut e = open(&o);
    let last = e.core_for_test().document().sections[0].paragraphs.len() as u32 - 1;
    let before = para(e.core_for_test(), &body(last - 2, 0)).text.chars().count() as u32;
    e.apply(&[EditCmd::DeleteRange { from: body(last - 2, before), to: body(last, 0) }], NOW).expect("링크 문단 지우기");
    save(&mut e);
    e.apply(&[add(body(LONG, 3), 8, "하나", "")], NOW).expect("달기");
    let first = save(&mut e);
    e.apply(&[add(body(LONG, 10), 12, "둘", "")], NOW).expect("또 달기");
    let both = save(&mut e);
    let ids = |b: &[u8]| memo_fields(para(&open_core(b).expect("열기"), &body(LONG, 0))).iter().map(|f| (f.field_id, f.memo_index)).collect::<Vec<_>>();
    assert_eq!(ids(&both), [(FIRST + 2, 1), (FIRST + 3, 2)]);
    e.undo(NOW).expect("되돌리기");
    e.undo(NOW).expect("되돌리기");
    e.redo(NOW + 1).expect("다시 하기");
    assert!(save(&mut e) == first, "처음 단 것과 다름");
    e.redo(NOW + 1).expect("다시 하기");
    assert!(save(&mut e) == both, "둘째와 다름");
    while e.undo(NOW).expect("되돌리기").is_some() {}
    assert!(save(&mut e) == o);
}

/// rhwp가 메모 번호를 셀 때 보지 않는 자리(표의 캡션)에만 메모가 있는 문서: 새 메모의 번호가 그것과 겹치지 않는다.
#[test]
fn a_new_memo_does_not_take_the_number_of_a_memo_in_a_caption() {
    let o = received_with(Height::Skewed, |core| {
        let at = LONG as usize + 1;
        let plain = core.document().sections[0].paragraphs[at].clone();
        core.insert_memo_at(0, at, 0, 2, "", "받은 메모").expect("메모");
        let noted = std::mem::replace(&mut core.document_mut().sections[0].paragraphs[at], plain);
        let host = &mut core.document_mut().sections[0].paragraphs[HOST as usize];
        let table = control_of(host, |c| matches!(c, Control::Table(_)));
        let Control::Table(t) = &mut host.controls[table] else { panic!("표") };
        t.caption = Some(Caption { direction: CaptionDirection::Bottom, spacing: 1000, max_width: t.common.width, paragraphs: vec![noted], ..Caption::default() });
        t.common.attr |= 1 << 29;
    });
    let numbered = |b: &[u8], n: u32| section_xml(b).matches(&format!("name=\"Number\">{n}<")).count();
    assert_eq!([1, 2].map(|n| numbered(&o, n)), [1, 0]);
    let mut e = open(&o);
    e.apply(&[add(body(LONG, 3), 8, "하나", "")], NOW).expect("달기");
    e.apply(&[add(body(LONG + 1, 0), 2, "둘", "")], NOW).expect("또 달기");
    let out = save(&mut e);
    let core = open_core(&out).expect("다시 열기");
    let numbers: Vec<_> = [LONG, LONG + 1].iter().flat_map(|p| memo_fields(para(&core, &body(*p, 0)))).map(|f| f.memo_index).collect();
    assert_eq!(numbers, [2, 3]);
    assert_eq!([1, 2, 3, 4].map(|n| numbered(&out, n)), [1, 1, 1, 0]);
    while e.undo(NOW).expect("되돌리기").is_some() {}
    assert!(save(&mut e) == o);
}

/// 받은 필드 번호가 `u32`의 끝이면 더 큰 번호가 없다. 메모를 달지 않고 문서는 그대로 둔다.
#[test]
fn without_a_free_number_the_memo_is_not_put() {
    let o = received_with(Height::Skewed, |core| {
        core.insert_hyperlink_native(&HyperlinkTarget::body(0, LONG as usize + 1), 0, 2, "https://example.com").expect("링크");
        let Some(Control::Field(f)) = core.document_mut().sections[0].paragraphs[LONG as usize + 1].controls.first_mut() else { panic!("링크") };
        f.field_id = u32::MAX;
    });
    let mut e = open(&o);
    assert_eq!(e.apply(&[add(body(LONG, 3), 8, "글", "")], NOW).unwrap_err().code, ErrorCode::EditFailed);
    assert_eq!(e.memos().expect("메모").total, 0);
    assert!(save(&mut e) == o);
}

/// ⑦ 제목 모양의 문단에 달아도 메모 글은 '메모' 스타일이다. 그 스타일이 없으면 첫 스타일이다.
#[test]
fn the_memo_text_has_the_memo_style() {
    for named in [Some(("메모", "")), Some(("Annotation", "Memo")), None] {
        let o = received_with(Height::Skewed, |core| {
            let info = &mut core.document_mut().doc_info;
            // 바탕 문서에 이미 있는 '메모' 스타일은 이름을 바꾼다.
            for s in info.styles.iter_mut().filter(|s| s.local_name == "메모" || s.english_name == "Memo") {
                (s.local_name, s.english_name, s.raw_data) = ("딴것".into(), "Other".into(), None);
            }
            let (ps, cs) = (info.para_shapes[0].clone(), info.char_shapes[0].clone());
            info.para_shapes.extend([ps.clone(), ps]);
            info.char_shapes.extend([cs.clone(), cs]);
            let (ps, cs) = (info.para_shapes.len() as u16 - 1, info.char_shapes.len() as u16 - 1);
            info.styles.push(Style { local_name: "제목".into(), para_shape_id: ps, char_shape_id: cs, ..info.styles[0].clone() });
            if let Some((local, english)) = named {
                let (local_name, english_name) = (local.into(), english.into());
                info.styles.push(Style { local_name, english_name, para_shape_id: ps - 1, char_shape_id: cs - 1, ..info.styles[0].clone() });
            }
            let title = info.styles.iter().position(|s| s.local_name == "제목").unwrap() as u8;
            let p = &mut core.document_mut().sections[0].paragraphs[LONG as usize];
            (p.style_id, p.para_shape_id) = (title, ps);
            p.char_shapes.iter_mut().for_each(|c| c.char_shape_id = u32::from(cs));
        });
        let mut e = open(&o);
        e.apply(&[add(body(LONG, 0), 3, "하나\n\n셋", "")], NOW).expect("달기");
        let core = open_core(&save(&mut e)).expect("다시 열기");
        let info = &core.document().doc_info;
        let want = info.styles.iter().position(|s| s.local_name == "메모" || s.english_name == "Memo").unwrap_or(0);
        assert_eq!(info.styles[want].local_name == "메모" || info.styles[want].english_name == "Memo", named.is_some());
        let style = &info.styles[want];
        let host = &core.document().sections[0].paragraphs[LONG as usize];
        assert_ne!((host.style_id as usize, host.para_shape_id), (want, style.para_shape_id));
        let text = &memo_fields(host)[0].memo_paragraphs;
        assert_eq!(text.len(), 3);
        for p in text {
            assert_eq!((p.style_id as usize, p.para_shape_id), (want, style.para_shape_id), "{named:?}");
            assert!(p.char_shapes.iter().all(|c| c.char_shape_id == u32::from(style.char_shape_id)), "{named:?} {:?}", p.char_shapes);
        }
    }
}

/// 스타일이 문서에 없는 모양 번호를 가리켜도(그런 문서가 있다) 메모 글은 있는 모양만 쓴다. 없는 번호가 들면 저장이 통째로 막힌다.
#[test]
fn a_style_with_missing_shapes_does_not_stop_the_save() {
    let o = received_with(Height::Skewed, |core| {
        for s in &mut core.document_mut().doc_info.styles {
            (s.para_shape_id, s.char_shape_id, s.raw_data) = (900, 901, None);
        }
    });
    let mut e = open(&o);
    e.apply(&[add(body(LONG, 0), 3, "하나\n둘", "")], NOW).expect("달기");
    let core = open_core(&save(&mut e)).expect("다시 열기");
    let info = &core.document().doc_info;
    assert_eq!((info.styles[0].para_shape_id, info.styles[0].char_shape_id), (900, 901), "바탕");
    for p in &memo_fields(&core.document().sections[0].paragraphs[LONG as usize])[0].memo_paragraphs {
        assert!(usize::from(p.para_shape_id) < info.para_shapes.len());
        assert!(p.char_shapes.iter().all(|c| (c.char_shape_id as usize) < info.char_shapes.len()));
    }
}

/// 받지 않는 것은 문서·수정 번호·기록을 그대로 두고 까닭을 말한다. `why`는 먼저 물었을 때의 답(`FormatState.no_memo`)이다.
fn refused(e: &mut DocEngine, cmd: &EditCmd, code: ErrorCode, why: Option<NoMemo>) {
    let before = format!("{:?}", e.core_for_test().document().sections);
    let revision = e.revision();
    let got = e.apply(std::slice::from_ref(cmd), NOW).expect_err("거절해야 한다");
    assert_eq!(got.code, code, "{cmd:?}: {}", got.detail);
    assert_eq!(e.revision(), revision);
    assert!(format!("{:?}", e.core_for_test().document().sections) == before, "문서가 바뀜: {cmd:?}");
    let EditCmd::AddMemo { start, end, .. } = cmd else { panic!() };
    if let Some(why) = why {
        assert_eq!(e.format_state(start, end).expect("서식").no_memo, Some(why), "{cmd:?}");
    }
}

/// ⑧ 겹친 글, 두 문단, 잠긴 문단, 덧말이 든 문단, 각주 안, 표 안의 표, 없는 자리, 빈 범위.
#[test]
fn what_cannot_have_a_memo_is_refused() {
    let o = received_with(Height::Skewed, |core| {
        core.insert_footnote_native(0, LONG as usize + 1, 1).expect("각주");
        // 덧말은 rhwp가 끼울 자리를 모르는 컨트롤이다.
        let p = &mut core.document_mut().sections[0].paragraphs[LONG as usize + 2];
        p.controls.push(Control::Ruby(Ruby { ruby_text: "덧말".into(), main_text: "끝".into(), ..Ruby::default() }));
        p.ctrl_data_records.push(None);
        p.char_offsets.iter_mut().for_each(|x| *x += 8);
        p.char_count += 8;
    });
    let e = &mut open(&o);
    assert_eq!(e.format_state(&body(LONG, 1), &body(LONG, 3)).unwrap().no_memo, None);
    let two = EditCmd::AddMemo { start: body(LONG, 1), end: body(LONG + 1, 1), text: "글".into(), author: String::new(), time: None };
    refused(e, &two, ErrorCode::BadArgs, Some(NoMemo::Many));
    refused(e, &add(body(LONG, 3), 3, "글", ""), ErrorCode::BadArgs, None);
    refused(e, &add(body(LONG, 3), 2, "글", ""), ErrorCode::BadArgs, None);
    refused(e, &add(body(LONG, 3), 9_999, "글", ""), ErrorCode::BadPosition, None);
    refused(e, &add(body(99, 0), 1, "글", ""), ErrorCode::BadPosition, None);
    let note = &e.core_for_test().document().sections[0].paragraphs[LONG as usize + 1];
    let note = control_of(note, |c| matches!(c, Control::Footnote(_))) as u32;
    let in_note = TextPos { cell: vec![CellStep { control: note, cell: 0, para: 0 }], ..body(LONG + 1, 2) };
    e.apply(&[EditCmd::InsertText { at: in_note.clone(), text: "각주 글".into() }], NOW).expect("각주 글");
    e.undo(NOW).expect("되돌리기");
    let e = &mut open(&save(&mut {
        let mut e = open(&o);
        e.apply(&[EditCmd::InsertText { at: in_note.clone(), text: "각주 글".into() }], NOW).expect("각주 글");
        e
    }));
    refused(e, &add(in_note, 4, "글", ""), ErrorCode::ZoneUnsupported, Some(NoMemo::Place));
    refused(e, &add(body(LONG + 2, 0), 2, "글", ""), ErrorCode::PartLocked, Some(NoMemo::Locked));

    let locked = &mut open(&locked_hwpx_fixture());
    refused(locked, &add(body(1, 0), 1, "글", ""), ErrorCode::PartLocked, Some(NoMemo::Locked));

    let nested = open_core(&edit_fixture(EditFixture::Table)).expect("열기");
    let nested = &mut open(&nested.export_hwpx_native().expect("내보내기"));
    let inner = TextPos { section: 0, para: 1, offset: 0, cell: vec![CellStep { control: 0, cell: 0, para: 1 }, CellStep { control: 0, cell: 0, para: 0 }] };
    refused(nested, &add(inner, 1, "글", ""), ErrorCode::ZoneUnsupported, Some(NoMemo::Place));

    // 받은 메모와 겹친 글. 맞닿은 글은 겹치지 않는다.
    let linked = &mut open(&memo_link_fixture(true));
    for (a, b) in [(0, 2), (1, 3), (0, 1), (0, 4)] {
        let why = linked.format_state(&body(0, a), &body(0, b)).unwrap().no_memo;
        assert!(matches!(why, Some(NoMemo::Taken | NoMemo::Locked)), "{a}~{b} {why:?}");
    }
    let e = &mut open(&{
        let mut e = open(&received());
        e.apply(&[add(body(LONG, 3), 6, "하나", "")], NOW).expect("달기");
        save(&mut e)
    });
    for (a, b) in [(3, 6), (2, 4), (5, 8), (4, 5), (0, 9)] {
        refused(e, &add(body(LONG, a), b, "글", ""), ErrorCode::NotEditable, Some(NoMemo::Taken));
    }
    for (a, b) in [(0, 3), (6, 7)] {
        assert_eq!(e.format_state(&body(LONG, a), &body(LONG, b)).unwrap().no_memo, None);
    }
    // 고른 글이 없으면 그 자리만 본다.
    assert_eq!(e.format_state(&body(LONG, 6), &body(LONG, 6)).unwrap().no_memo, None);
}

/// 메모는 너비가 없는데도 rhwp가 글자를 옮기는 문서가 있다: 위아래로 흐르는 표가 달리고 줄 높이가 rhwp의 셈과 다른 문단에 컨트롤이 하나
/// 더 끼면 뒤 문단이 밀린다. 그런 자리에는 달지 않고, 문서와 화면과 저장본이 그대로다.
#[test]
fn a_memo_that_would_move_letters_is_taken_back() {
    let o = received_with(Height::Tall, |_| {});
    let mut e = open(&o);
    let svg = |e: &mut DocEngine| (0..e.page_count()).map(|p| e.render_svg(p).expect("그리기")).collect::<Vec<_>>();
    let was = svg(&mut e);
    refused(&mut e, &add(body(HOST, 1), 3, "글", ""), ErrorCode::PartLocked, None);
    assert!(svg(&mut e) == was);
    assert!(e.undo(NOW).expect("되돌리기").is_none());
    assert!(save(&mut e) == o);
    // 같은 문서의 다른 문단에는 단다.
    e.apply(&[add(body(LONG, 1), 3, "글", "")], NOW).expect("달기");
    save(&mut e);
}

/// 형광펜이 든 문단에도 단다: 형광펜의 앞, 뒤, 걸친 자리, 안, 똑같은 자리, 감싼 자리. 표지는 제자리에 남고 메모는 고른 글에 달린 채 다시
/// 열린다(rhwp는 형광펜 뒤의 필드를 밀어 읽는다. 여는 길이 바로잡는다: `preserve/unpen.rs`).
#[test]
fn a_memo_goes_anywhere_around_the_highlight_marks() {
    let marks = |core: &DocumentCore| {
        core.document().sections[0].paragraphs[LONG as usize].markpen_marks.iter().map(|m| (m.char_idx, m.color.clone())).collect::<Vec<_>>()
    };
    let o = received_with(Height::Skewed, |core| {
        let mark = |char_idx, color: Option<&str>| MarkpenMark { char_idx, color: color.map(String::from), utf16_pos: None };
        core.document_mut().sections[0].paragraphs[LONG as usize].markpen_marks = vec![mark(10, Some("#FFFF00")), mark(14, None)];
    });
    let was = marks(&open_core(&o).expect("열기"));
    assert_eq!(was, [(10, Some("#FFFF00".into())), (14, None)]);
    for (a, b) in [(0, 3), (4, 10), (8, 12), (10, 14), (11, 13), (8, 16), (12, 14), (12, 18), (14, 18), (20, 24)] {
        let mut e = open(&o);
        assert_eq!(e.format_state(&body(LONG, a), &body(LONG, b)).unwrap().no_memo, None);
        e.apply(&[add(body(LONG, a), b, "글", "")], NOW).expect("달기");
        let back = open_core(&save(&mut e)).expect("다시 열기");
        assert_eq!(marks(&back), was, "{a}~{b}");
        let r = &back.document().sections[0].paragraphs[LONG as usize].field_ranges;
        assert_eq!(r.iter().map(|r| (r.start_char_idx, r.end_char_idx)).collect::<Vec<_>>(), [(a as usize, b as usize)]);
        // 메모와 형광펜 사이의 글을 지워 맞닿아도 저장된다.
        if b < 10 {
            let expect = para(e.core_for_test(), &body(LONG, 0)).text.chars().skip(b as usize).take(10 - b as usize).collect();
            e.apply(&[EditCmd::ReplaceRange { start: body(LONG, b), end: body(LONG, 10), text: String::new(), expect }], NOW).expect("지우기");
            save(&mut e);
        }
        while e.undo(NOW).expect("되돌리기").is_some() {}
        assert!(save(&mut e) == o, "{a}~{b}");
    }
    // 다른 문단에는 그대로 단다.
    let mut e = open(&o);
    e.apply(&[add(body(LONG + 1, 0), 2, "글", "")], NOW).expect("달기");
    save(&mut e);
}

/// `unit`을 되풀이한 글 `n`자이고 줄이 없는 문단으로 바꾼다.
fn unlined(p: &mut Paragraph, unit: &str, n: u32) {
    p.text = unit.chars().cycle().take(n as usize).collect();
    (p.char_offsets, p.char_count) = ((0..n).collect(), n + 1);
    p.char_shapes.truncate(1);
    p.line_segs.clear();
}

/// 줄이 없는 문단(다른 프로그램이 쓴 문서)은 열 때마다 rhwp가 줄을 나눈다. 저장본에도 줄이 없으므로 다시 열면 메모의 표지까지 넣고
/// 나눈다. 그때 줄이 달라질 자리면 달지 않는다. 화면에서는 줄이 그대로라 단 뒤의 글자 자리만 보아서는 모른다.
#[test]
fn lines_the_file_does_not_hold_stay_when_opened_again() {
    let (mut kept, mut refused) = (0, 0);
    for (unit, cell) in [(".", false), ("a가", false), ("a. ", false), ("가", false), ("ab ", false), (".", true), ("가 ", true)] {
        let n = if cell { 150 } else { 260 };
        let o = unmarked(&received_with(Height::Same, |core| {
            let mut p = &mut core.document_mut().sections[0].paragraphs[if cell { HOST } else { LONG } as usize];
            if cell {
                let Some(Control::Table(t)) = p.controls.iter_mut().find(|c| matches!(c, Control::Table(_))) else { panic!("표") };
                p = &mut t.cells[0].paragraphs[0];
            }
            unlined(p, unit, n);
        }));
        let mut e = open(&o);
        let at = if cell { in_cell(table_at(&e) as u32, 0, 3) } else { body(LONG, 3) };
        let was = all_lines(e.core_for_test());
        assert!(lines(para(e.core_for_test(), &at)).len() > 1);
        // rhwp만으로 달고 저장해 다시 열면 이 문단의 줄이 달라지는가.
        let mut plain = open_core(&o).expect("열기");
        if cell {
            plain.insert_memo_by_path(0, HOST as usize, &[(at.cell[0].control as usize, 0, 0)], 3, 9, "", "글").expect("넣기");
        } else {
            plain.insert_memo_at(0, LONG as usize, 3, 9, "", "글").expect("넣기");
        }
        let again = open_core(&plain.export_hwpx_native().expect("내보내기")).expect("다시 열기");
        let first = |core: &DocumentCore| lines(para(core, &at)).iter().map(|l| l.0).collect::<Vec<_>>();
        let moves = first(&again) != first(e.core_for_test());

        let done = e.apply(&[add(at.clone(), 9, "글", "")], NOW).map(drop).map_err(|x| x.code);
        assert_eq!(done, if moves { Err(ErrorCode::PartLocked) } else { Ok(()) }, "{unit:?} 칸 {cell}");
        assert_eq!((all_lines(e.core_for_test()) == was, e.revision()), (true, u64::from(!moves)), "{unit:?} 칸 {cell}");
        let out = save(&mut e);
        if moves {
            assert!(out == o, "{unit:?} 칸 {cell}");
            refused += 1;
        } else {
            assert_eq!(all_lines(&open_core(&out).expect("다시 열기")), was, "{unit:?} 칸 {cell}");
            kept += 1;
        }
    }
    assert!(kept > 0 && refused > 0, "둘 다 있어야 한다: 받음 {kept}, 거절 {refused}");
}

/// 받은 파일이 글의 끝을 넘는 줄까지 적은 문단이다. rhwp는 그 줄들을 내보내지 않아, 다시 열면 뒤 문단이 그만큼 올라온다. 달지 않는다.
#[test]
fn lines_past_the_end_of_the_text_are_not_lost_to_a_memo() {
    let base = received();
    let o = with_spare_lines(&base, LONG as usize);
    let mut e = open(&o);
    let was = all_lines(e.core_for_test());
    let spare = |core: &DocumentCore| core.document().sections[0].paragraphs[LONG as usize].line_segs.len();
    assert_eq!(spare(e.core_for_test()), spare(open(&base).core_for_test()) + 4, "재료: 남는 줄 넷");
    let done = e.apply(&[add(body(LONG, 3), 9, "글", "")], NOW).map(drop).map_err(|x| x.code);
    assert_eq!((done, e.revision()), (Err(ErrorCode::PartLocked), 0));
    assert_eq!(all_lines(e.core_for_test()), was);
    assert!(save(&mut e) == o);
    // 그 앞뒤 문단에는 단다. 다시 열어도 줄이 그대로다.
    for at in [body(LONG + 1, 0), body(LONG - 1, 0)] {
        let mut e = open(&o);
        if e.apply(&[add(at.clone(), 1, "글", "")], NOW).is_ok() {
            assert_eq!(all_lines(&open_core(&save(&mut e)).expect("다시 열기")), was, "{at:?}");
        } else {
            assert_ne!(at.para, LONG + 1, "뒤 문단에는 단다");
        }
    }
}

/// 방금 고친 문단(줄이 저장본에 적히지 않는다)과 그 문서의 다른 문단에도 단다. 다시 열어도 줄이 그대로다.
#[test]
fn a_paragraph_just_edited_takes_a_memo() {
    for at in [body(LONG, 3), body(LONG + 1, 0), in_cell(table_at(&open(&received())) as u32, 0, 1)] {
        let mut e = open(&received());
        for to in [body(LONG, 40), in_cell(at.cell.first().map_or(table_at(&e) as u32, |s| s.control), 0, 30)] {
            e.apply(&[EditCmd::InsertText { at: to, text: "새로 쓴 글".into() }], 0).expect("글 넣기");
        }
        let was = all_lines(e.core_for_test());
        e.apply(&[add(at.clone(), at.offset + 2, "확인", "")], NOW).unwrap_or_else(|x| panic!("{at:?}: {x:?}"));
        assert_eq!(all_lines(e.core_for_test()), was, "{at:?}");
        let again = open_core(&save(&mut e)).expect("다시 열기");
        assert_eq!(all_lines(&again).iter().map(|p| p.iter().map(|l| l.0).collect()).collect::<Vec<Vec<_>>>(), was.iter().map(|p| p.iter().map(|l| l.0).collect()).collect::<Vec<Vec<_>>>(), "{at:?}");
        assert_eq!(memo_fields(para(&again, &at)).len(), 1);
    }
}

/// 값 검사: 빈 글, 너무 긴 글, 저장본에 적을 수 없는 글자, 긴 이름. 다른 명령과 함께 오지 않는다.
#[test]
fn bad_values_are_refused() {
    let e = &mut open(&received());
    let long = "가".repeat(4_001);
    for text in ["", " \n\t\n", &long, "가\r\n나", "가\u{0}", "가\u{FFFC}", "가\u{FFFF}", "가\u{B}나"] {
        refused(e, &add(body(LONG, 0), 1, text, ""), ErrorCode::BadArgs, None);
    }
    for author in [&*"가".repeat(65), "가\n나", "가\u{FFFE}"] {
        refused(e, &add(body(LONG, 0), 1, "글", author), ErrorCode::BadArgs, None);
    }
    let memo = add(body(LONG, 0), 1, "글", "");
    let two = [memo.clone(), EditCmd::InsertText { at: body(LONG, 0), text: "가".into() }];
    assert_eq!(e.apply(&two, NOW).unwrap_err().code, ErrorCode::BadArgs);
    assert_eq!(e.apply(&[memo.clone(), memo], NOW).unwrap_err().code, ErrorCode::BadArgs);
    assert_eq!(e.revision(), 0);
    e.apply(&[add(body(LONG, 0), 1, &"가".repeat(4_000), &"가".repeat(64))], NOW).expect("상한까지");
    save(e);
}

/// 여러 글자가 저장본에 그대로 남는다: 탭, 이모지, XML의 글자, 앞뒤 빈칸, 이어진 빈칸, 묶음 빈칸, 가운데의 빈 줄, 이어 붙이는 글자.
#[test]
fn the_text_survives_the_file() {
    let text = "  앞 빈칸\t탭 😀👨\u{200D}👩 <b>&amp;\"'\n\n \n  가운데  빈칸\u{A0}묶음\u{2007}고정\u{AD}숨은 ]]> 끝  ";
    let mut e = open(&received());
    e.apply(&[add(body(LONG, 0), 3, text, "Kim & <이>")], NOW).expect("달기");
    let mut again = open(&save(&mut e));
    for doc in [&mut e, &mut again] {
        let m = doc.memos().unwrap().memos.remove(0);
        assert_eq!((m.text.as_str(), m.author.as_str()), (text, "Kim & <이>"));
    }
}

/// hwp는 아직 달지 못한다. 각주 넣기의 답은 그대로다.
#[test]
fn hwp_documents_wait() {
    let e = &mut open(&hwp_fixture(1));
    assert_eq!(e.format(), DocFormat::Hwp);
    let s = e.format_state(&body(0, 0), &body(0, 1)).unwrap();
    assert_eq!((s.no_memo, s.no_note), (Some(NoMemo::Format), None::<NoNote>));
    refused(e, &add(body(0, 0), 1, "글", ""), ErrorCode::NotEditable, Some(NoMemo::Format));
}
