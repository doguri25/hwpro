//! 미주 넣기·지우기와 번호 뒤에 이어 쓰기, 뒤 미주의 번호만 바꾸는 저장 규칙(docs/dev/M5-글자리-넓히기.md 19절).
//! `cargo test -p bitgeul-core --all-features --test endnote_make`
//!
//! 저장은 제품과 같은 길이다(내보내기 → 병합 → 단위 검사 → 검증). 화면은 저장본을 막 연 화면과 그림째 견준다. 각주는 `tests/note_make.rs`와
//! `tests/note_num.rs`에, 미주 안의 글 고치기는 `tests/zone_endnote.rs`에 있다. 표본은 `endnote_gate`의 `endnote_makes`가 잰다.
#![cfg(feature = "testkit")]

use std::io::{Cursor, Read, Write};
use std::ops::Range;
use std::sync::OnceLock;

use bitgeul_core::blank::blank_bytes;
use bitgeul_core::engine::{DocEngine, EngineError, SaveSnapshot};
use bitgeul_core::preserve::hwpx::{section_paths, section_prefix, top_units};
use bitgeul_core::preserve::records::{cfb_streams, compressed, deflate, parse_recs, plain, unit_slices, TAG_CTRL_HEADER, TAG_PARA_TEXT};
use bitgeul_core::preserve::{merge, verify_units, MergeReport, PreserveOptions, VerifyFailure};
use bitgeul_core::protocol::{CaretZone, CellStep, DocFormat, EditCmd, EditResult, ErrorCode, Motion, NoEndnote, NoNote, TextPos};
use bitgeul_core::testkit::{edit_fixture, inner_endnote_fixture, lock_paras, object_fixture, put_endnote, put_note, zone_fixture, EditFixture, ObjectKind, ZoneSpot};
use rhwp::model::control::{AutoNumberType, Control, NewNumber};
use rhwp::model::footnote::{FootnoteNumbering, FootnoteShape};
use rhwp::model::paragraph::Paragraph;
use rhwp::renderer::render_tree::{RenderNode, RenderNodeType};
use rhwp::DocumentCore;

const FORMATS: [bool; 2] = [false, true];
/// (hwpx, 단 수).
const EVERY: [(bool, u16); 4] = [(false, 1), (false, 2), (true, 1), (true, 2)];
const TAGS: &str = "/RhwpLineSegTags";
/// `three`에서 미주가 달린 본문 문단.
const HOSTS: [u32; 3] = [2, 4, 6];

// ---- 시험 문서 ----

fn core(kind: EditFixture) -> DocumentCore {
    DocumentCore::from_bytes(&edit_fixture(kind)).expect("열기")
}

fn para(core: &DocumentCore, p: u32) -> &Paragraph {
    &core.document().sections[0].paragraphs[p as usize]
}

/// 문단 `p`의 첫 미주의 컨트롤 순번.
fn first(e: &DocEngine, p: u32) -> u32 {
    para(e.core_for_test(), p).controls.iter().position(|c| matches!(c, Control::Endnote(_))).expect("미주") as u32
}

/// 내보낸다. 미주의 줄을 rhwp 계산보다 높게 차례로 쌓고 rhwp의 줄 배치 표지를 빼, 한/글이 쓴 문서처럼 만든다.
fn export(mut core: DocumentCore, hwpx: bool) -> Vec<u8> {
    for sec in &mut core.document_mut().sections {
        sec.raw_stream = None;
        sec.paragraphs.iter_mut().flat_map(|p| &mut p.line_segs).for_each(|l| l.tag &= !(1u32 << 31));
        for c in sec.paragraphs.iter_mut().flat_map(|p| &mut p.controls) {
            let Control::Endnote(n) = c else { continue };
            let mut at = 0;
            for l in n.paragraphs.iter_mut().flat_map(|p| &mut p.line_segs) {
                l.line_height += 100;
                l.text_height += 100;
                l.vertical_pos = at;
                l.tag &= !(1u32 << 31);
                at += l.line_height + l.line_spacing;
            }
        }
    }
    core.document_mut().extra_streams.retain(|(n, _)| n != TAGS);
    if hwpx {
        return core.export_hwpx_native().expect("hwpx 내보내기");
    }
    let mut c = cfb::CompoundFile::open(Cursor::new(core.export_hwp_native().expect("hwp 내보내기"))).expect("CFB");
    if c.is_stream(TAGS) {
        c.remove_stream(TAGS).expect("표지 빼기");
    }
    c.flush().expect("CFB 쓰기");
    c.into_inner().into_inner()
}

/// 한 쪽짜리 본문의 세 문단(`HOSTS`)의 글자 2에 미주가 하나씩 있다. 문단 3과 5에는 각주가 있다.
fn three_with(hwpx: bool, columns: u16, f: impl FnOnce(&mut DocumentCore)) -> Vec<u8> {
    let mut core = core(EditFixture::Plain { pages: 1 });
    if columns > 1 {
        core.set_column_def_native(0, columns, 0, true, 1134).expect("단 나누기");
        // 단을 나누면 본문의 줄이 빠진다. 줄이 없던 문단은 글만 고쳐도 저장본의 그림이 0.7px 다르므로(전부터 있던 일) 줄을 다시 재 둔다.
        for p in 0..core.document().sections[0].paragraphs.len() {
            core.insert_text_native(0, p, 0, "가").expect("글");
            core.delete_text_native(0, p, 0, 1).expect("지우기");
        }
    }
    for (p, texts) in HOSTS.into_iter().zip([&["앞 미주"][..], &["가운데 미주", "둘째 문단"], &["뒤 미주"]]) {
        put_endnote(&mut core, p as usize, 2, texts);
    }
    put_note(&mut core, 3, "각주 하나");
    put_note(&mut core, 5, "각주 둘");
    f(&mut core);
    export(core, hwpx)
}

fn three(hwpx: bool, columns: u16) -> Vec<u8> {
    static MADE: [OnceLock<Vec<u8>>; 4] = [const { OnceLock::new() }; 4];
    MADE[usize::from(hwpx) * 2 + usize::from(columns > 1)].get_or_init(|| three_with(hwpx, columns, |_| {})).clone()
}

/// 구역 0의 미주 모양을 바꾸고(구역 정의 컨트롤에 든 사본까지) 미주마다 차례로 번호를 적는다(안의 번호 필드까지).
fn numbered(core: &mut DocumentCore, how: impl Fn(&mut FootnoteShape), numbers: impl IntoIterator<Item = u16>) {
    let set = |x: &mut FootnoteShape| {
        how(x);
        x.attr = x.encode_attr();
    };
    let mut numbers = numbers.into_iter();
    let sec = &mut core.document_mut().sections[0];
    set(&mut sec.section_def.endnote_shape);
    for c in sec.paragraphs.iter_mut().flat_map(|p| &mut p.controls) {
        match c {
            Control::SectionDef(d) => set(&mut d.endnote_shape),
            Control::Endnote(n) => {
                n.number = numbers.next().expect("번호");
                for c in n.paragraphs.iter_mut().flat_map(|p| &mut p.controls) {
                    if let Control::AutoNumber(a) = c {
                        (a.number, a.assigned_number) = (n.number, n.number);
                    }
                }
            }
            _ => {}
        }
    }
}

// ---- 도우미 ----

fn open(o: &[u8]) -> DocEngine {
    DocEngine::open(o).expect("열기")
}

fn body(para: u32, offset: u32) -> TextPos {
    TextPos { section: 0, para, offset, cell: vec![] }
}

fn inside(at: &TextPos, control: u32, offset: u32) -> TextPos {
    TextPos { offset, cell: vec![CellStep { control, cell: 0, para: 0 }], ..at.clone() }
}

fn insert(at: TextPos, text: &str) -> EditCmd {
    EditCmd::InsertText { at, text: text.into() }
}

fn after(at: TextPos, control: u32, text: &str) -> EditCmd {
    EditCmd::InsertTextAfter { at, control, text: text.into() }
}

fn make(at: TextPos) -> EditCmd {
    EditCmd::MakeEndnote { at, after: None }
}

fn drop_end(at: TextPos, control: Option<u32>) -> EditCmd {
    EditCmd::DropEndnote { at, control }
}

fn run(e: &mut DocEngine, cmd: EditCmd) -> EditResult {
    e.apply(&[cmd], 0).expect("편집")
}

fn save(e: &mut DocEngine) -> Vec<u8> {
    let snap = e.export_for_save().expect("내보내기");
    let bytes = snap.merged().expect("병합");
    snap.check(&bytes).expect("검증");
    bytes
}

fn screen(e: &DocEngine) -> Vec<String> {
    let core = e.core_for_test();
    (0..core.page_count()).map(|p| core.render_page_svg_native(p).expect("그리기")).collect()
}

fn undo(e: &mut DocEngine) -> EditResult {
    e.undo(0).expect("되돌리기").expect("되돌릴 것")
}

fn redo(e: &mut DocEngine) -> EditResult {
    e.redo(0).expect("다시 하기").expect("다시 할 것")
}

fn code<T>(r: Result<T, EngineError>) -> ErrorCode {
    r.map(drop).expect_err("막음").code
}

/// 본문 문단에 달린 것 하나: (미주인가, 문단, 글 자리, 번호, 안 번호 필드의 값들, 글).
type Note = (bool, usize, usize, u16, Vec<u16>, String);

fn notes(e: &DocEngine) -> Vec<Note> {
    let mut out = Vec::new();
    for (i, p) in e.core_for_test().document().sections.iter().flat_map(|s| &s.paragraphs).enumerate() {
        for (c, at) in p.controls.iter().zip(p.control_text_positions()) {
            let (end, number, paras) = match c {
                Control::Footnote(n) => (false, n.number, &n.paragraphs),
                Control::Endnote(n) => (true, n.number, &n.paragraphs),
                _ => continue,
            };
            let autos = paras.iter().flat_map(|p| &p.controls).filter_map(|c| if let Control::AutoNumber(a) = c { Some(a.number) } else { None });
            out.push((end, i, at, number, autos.collect(), paras.iter().map(|p| p.text.trim_start()).collect::<Vec<_>>().join("/")));
        }
    }
    out
}

/// 미주의 번호와 글. 안의 번호도 같은지 본다.
fn list(e: &DocEngine) -> Vec<(u16, String)> {
    let ends = notes(e).into_iter().filter(|n| n.0);
    ends.inspect(|n| assert!(n.4.iter().all(|a| *a == n.3), "안의 번호 {n:?}")).map(|n| (n.3, n.5)).collect()
}

fn feet(e: &DocEngine) -> Vec<Note> {
    notes(e).into_iter().filter(|n| !n.0).collect()
}

fn named(want: &[(u16, &str)]) -> Vec<(u16, String)> {
    want.iter().map(|(n, t)| (*n, t.to_string())).collect()
}

fn numbers(e: &DocEngine) -> Vec<u16> {
    list(e).into_iter().map(|n| n.0).collect()
}

/// 저장하고 다시 연 문서가 고친 문서와 글·각주·미주·그림이 같은가. 저장본을 돌려준다.
fn round_trip(e: &mut DocEngine, what: &str) -> Vec<u8> {
    let saved = save(e);
    let back = open(&saved);
    // 안의 번호 필드는 견주지 않는다: rhwp가 hwp를 열며 제 셈으로 덮어쓴다(그림에는 쓰지 않는다). 파일의 값은 `file_numbers`가 본다.
    let bare = |e: &DocEngine| notes(e).into_iter().map(|n| (n.0, n.1, n.2, n.3, n.5)).collect::<Vec<_>>();
    assert_eq!(bare(&back), bare(e), "{what}: 저장본의 각주와 미주");
    file_numbers(&saved);
    let (now, then) = (screen(e), screen(&back));
    assert!(now == then, "{what}: 저장본의 그림({}쪽, {}쪽)", now.len(), then.len());
    saved
}

/// 되돌릴 것을 모두 되돌리면 받은 바이트다.
fn all_back(e: &mut DocEngine, o: &[u8], what: &str) {
    while e.undo(0).expect("되돌리기").is_some() {}
    assert!(save(e) == o, "{what}: 되돌리면 받은 바이트");
}

/// 미주의 줄마다 (단의 왼쪽, 위, 오른쪽 끝, 글). 그린 차례다. 각주의 글에는 "각주"가 들어 있다.
fn drawn(e: &DocEngine) -> Vec<(f64, f64, f64, String)> {
    fn walk(n: &RenderNode, from: usize, out: &mut Vec<(f64, f64, f64, String)>) {
        if let RenderNodeType::TextLine(l) = &n.node_type {
            if l.para_index.is_some_and(|p| p >= from) {
                let runs = n.children.iter().filter_map(|c| if let RenderNodeType::TextRun(r) = &c.node_type { Some(r.text.as_str()) } else { None });
                let right = n.children.iter().map(|c| c.bbox.x + c.bbox.width).fold(n.bbox.x, f64::max);
                let text: String = runs.collect();
                if !text.contains("각주") {
                    out.push((n.bbox.x, n.bbox.y, right, text));
                }
            }
            return;
        }
        n.children.iter().for_each(|c| walk(c, from, out));
    }
    let core = e.core_for_test();
    let mut out = Vec::new();
    for p in 0..core.page_count() {
        walk(&core.build_page_render_tree(p).expect("그림 나무").root, core.document().sections[0].paragraphs.len(), &mut out);
    }
    out
}

// ---- 넣기와 지우기 ----

/// 미주의 (번호, 글) 열.
type Numbered = &'static [(u16, &'static str)];

#[test]
fn an_endnote_goes_in_front_between_and_behind() {
    for (hwpx, columns) in EVERY {
        let o = three(hwpx, columns);
        let cases: [(&str, TextPos, Numbered); 3] = [
            ("같은 문단의 앞", body(2, 1), &[(1, "새"), (2, "앞 미주"), (3, "가운데 미주/둘째 문단"), (4, "뒤 미주")]),
            ("가운데", body(3, 0), &[(1, "앞 미주"), (2, "새"), (3, "가운데 미주/둘째 문단"), (4, "뒤 미주")]),
            ("마지막 미주 뒤", body(8, 2), &[(1, "앞 미주"), (2, "가운데 미주/둘째 문단"), (3, "뒤 미주"), (4, "새")]),
        ];
        for (what, at, want) in cases {
            let what = format!("hwpx={hwpx} {columns}단 {what}");
            let mut e = open(&o);
            let (seen, was, foot) = (screen(&e), list(&e), feet(&e));
            assert_eq!(foot.iter().map(|n| n.3).collect::<Vec<_>>(), [1, 2], "{what}");
            let r = run(&mut e, make(at.clone()));
            assert_eq!((r.caret.pos.para, r.caret.pos.offset, r.caret.pos.cell.len()), (at.para, 2, 1), "{what}: 커서는 미주 안");
            assert_eq!(r.caret.zone, Some(CaretZone::Endnote), "{what}");
            assert!(r.caret.rect.is_some(), "{what}: 커서 네모");
            round_trip(&mut e, &format!("{what}: 빈 미주"));
            let r = run(&mut e, insert(r.caret.pos, "새"));
            assert_eq!(list(&e), named(want), "{what}");
            assert_eq!(feet(&e), foot, "{what}: 각주는 그대로");
            round_trip(&mut e, &what);
            assert_eq!(r.caret.pos.offset, 3, "{what}");
            // 글과 넣기는 따로 되돌린다. 두 번이면 처음 바이트다.
            undo(&mut e);
            let r = undo(&mut e);
            assert_eq!((r.caret.pos, r.caret.after, r.caret.zone), (at, None, None), "{what}: 되돌린 커서");
            assert_eq!(list(&e), was, "{what}: 되돌린 번호");
            assert_eq!(screen(&e), seen, "{what}: 되돌린 그림");
            assert!(save(&mut e) == o, "{what}: 되돌리면 처음 바이트");
            redo(&mut e);
            redo(&mut e);
            assert_eq!(list(&e), named(want), "{what}: 다시 하기");
            round_trip(&mut e, &format!("{what}: 다시 하기"));
        }
    }
}

#[test]
fn an_endnote_is_dropped_from_the_body_and_from_inside() {
    for (hwpx, columns) in [(false, 2), (true, 1)] {
        let o = three(hwpx, columns);
        let all = [(1, "앞 미주"), (2, "가운데 미주/둘째 문단"), (3, "뒤 미주")];
        for (k, host) in HOSTS.into_iter().enumerate() {
            for within in [false, true] {
                let what = format!("hwpx={hwpx} {k}째 inside={within}");
                let mut e = open(&o);
                let (control, at, foot) = (first(&e, host), body(host, 2), feet(&e));
                let cmd = if within { drop_end(inside(&at, control, 3), None) } else { drop_end(at.clone(), Some(control)) };
                let r = run(&mut e, cmd);
                assert_eq!((r.caret.pos, r.caret.after, r.caret.zone), (at.clone(), None, None), "{what}: 커서는 번호 자리");
                let mut want = all.to_vec();
                want.remove(k);
                want.iter_mut().zip(1..).for_each(|(w, n)| w.0 = n);
                assert_eq!((list(&e), feet(&e)), (named(&want), foot), "{what}");
                round_trip(&mut e, &what);
                let r = undo(&mut e);
                assert_eq!(r.caret.after, (!within).then_some(control), "{what}: 되돌린 커서");
                assert_eq!(list(&e), named(&all), "{what}: 되돌린 번호");
                assert!(save(&mut e) == o, "{what}: 되돌리면 처음 바이트");
            }
        }
        // 모두 지우면 미주의 구분선도 사라지고, 빈 문서처럼 다시 넣을 수 있다.
        let mut e = open(&o);
        for host in HOSTS {
            let control = first(&e, host);
            run(&mut e, drop_end(body(host, 2), Some(control)));
        }
        assert!(list(&e).is_empty() && drawn(&e).is_empty(), "hwpx={hwpx}");
        round_trip(&mut e, &format!("hwpx={hwpx} 모두 지움"));
        let r = run(&mut e, make(body(1, 1)));
        run(&mut e, insert(r.caret.pos, "다시"));
        assert_eq!(list(&e), named(&[(1, "다시")]), "hwpx={hwpx}");
        round_trip(&mut e, &format!("hwpx={hwpx} 지운 뒤 넣음"));
        all_back(&mut e, &o, &format!("hwpx={hwpx}"));
    }
}

/// 새 미주의 줄은 미주가 놓이는 단의 폭으로 접히고, 미주들은 번호 차례로 겹치지 않게 놓인다.
#[test]
fn a_new_endnote_is_folded_to_its_column() {
    let long = "새로 넣은 미주가 길어지면 줄이 늘어난다 ".repeat(5);
    for (hwpx, columns) in EVERY {
        let what = format!("hwpx={hwpx} {columns}단");
        let mut e = open(&three(hwpx, columns));
        let r = run(&mut e, make(body(3, 0)));
        run(&mut e, insert(r.caret.pos, &long));
        let lines = drawn(&e);
        let page = e.core_for_test().document().sections[0].section_def.page_def.clone();
        let text = f64::from(page.width - page.margin_left - page.margin_right) / 75.0;
        let width = (text - if columns > 1 { 1134.0 / 75.0 } else { 0.0 }) / f64::from(columns);
        // 줄 끝의 빈칸은 폭을 넘어도 된다.
        const SPACE: f64 = 8.0;
        let own: Vec<_> = lines.iter().filter(|l| l.3.contains("새로") || l.3.contains("줄이")).collect();
        assert!(own.len() >= 2 && own.iter().all(|l| l.2 <= lines[0].0 + width + SPACE), "{what}: {width} {own:?}");
        assert!(own.iter().any(|l| l.2 - l.0 > width * 0.7), "{what}: 단을 채운다 {width} {own:?}");
        let order: Vec<_> = ["앞 미주", "새로", "가운데", "둘째 문단", "뒤 미주"].map(|t| lines.iter().position(|l| l.3.contains(t)).expect(t)).into();
        assert!(order.is_sorted(), "{what}: {lines:?}");
        for w in lines.windows(2).filter(|w| (w[0].0 - w[1].0).abs() < 60.0) {
            assert!(w[1].1 > w[0].1 + 5.0, "{what}: 겹침 {w:?}");
        }
        round_trip(&mut e, &what);
    }
}

// ---- 번호의 앞뒤 ----

#[test]
fn text_goes_behind_the_number() {
    for hwpx in FORMATS {
        let o = three(hwpx, 1);
        let mut e = open(&o);
        let (at, c) = (body(HOSTS[1], 2), first(&e, HOSTS[1]));
        let was = para(e.core_for_test(), HOSTS[1]).text.clone();
        for text in ["ㅎ", "하", "한"] {
            let r = e.compose_at(&at, Some(c), text).expect("조합");
            assert_eq!((r.caret.pos.offset, r.caret.after), (3, None), "hwpx={hwpx} {text}");
            assert_eq!(notes(&e).iter().find(|n| n.0 && n.1 == HOSTS[1] as usize).unwrap().2, 2, "hwpx={hwpx} {text}: 번호는 조합 앞");
        }
        let r = e.compose_at(&at, Some(c), "").expect("조합 지움");
        assert_eq!((r.caret.pos.offset, r.caret.after), (2, Some(c)), "hwpx={hwpx}: 조합을 지우면 번호 뒤");
        run(&mut e, after(at.clone(), c, "한"));
        let (a, b) = was.split_at(was.char_indices().nth(2).unwrap().0);
        assert_eq!(para(e.core_for_test(), HOSTS[1]).text, format!("{a}한{b}"), "hwpx={hwpx}");
        round_trip(&mut e, &format!("hwpx={hwpx} 이어 쓰기"));
        let r = undo(&mut e);
        assert_eq!((r.caret.pos, r.caret.after), (at, Some(c)), "hwpx={hwpx}: 되돌린 커서");
        assert!(save(&mut e) == o, "hwpx={hwpx}: 되돌리면 처음 바이트");
    }
}

#[test]
fn joining_to_a_paragraph_that_ends_with_a_number_stays_behind_it() {
    for hwpx in FORMATS {
        let what = format!("hwpx={hwpx}");
        let o = three(hwpx, 1);
        let mut e = open(&o);
        let (at, c) = (body(4, 2), first(&e, 4));
        let was = para(e.core_for_test(), 4).text.clone();
        let split = [after(at.clone(), c, " "), EditCmd::SplitParagraph { at: body(4, 3) }, EditCmd::DeleteRange { from: at.clone(), to: body(4, 3) }, insert(body(5, 0), "")];
        e.apply(&split, 0).expect("나누기");
        let r = run(&mut e, EditCmd::JoinWithPrevious { at: body(5, 0) });
        assert_eq!((r.caret.pos, r.caret.after), (at.clone(), Some(c)), "{what}: 번호 뒤");
        run(&mut e, after(at, c, "마"));
        let want: String = was.chars().take(2).chain(['마']).chain(was.chars().skip(2)).collect();
        assert_eq!((para(e.core_for_test(), 4).text.clone(), first(&e, 4)), (want, c), "{what}: 이어 친 글");
        assert_eq!(notes(&e).iter().find(|n| n.0 && n.1 == 4).unwrap().2, 2, "{what}: 번호의 자리");
        round_trip(&mut e, &what);
        all_back(&mut e, &o, &what);
    }
}

/// 되돌리거나 다시 한 뒤에도 커서는 번호의 어느 쪽에 있었는지 지킨다. 번호 앞에서부터 고른 글을 바꾼 것이면 번호 앞이다.
#[test]
fn history_keeps_the_side_of_the_number() {
    for hwpx in FORMATS {
        let o = three(hwpx, 1);
        let c = first(&open(&o), 4);
        let (at, next) = (body(4, 2), body(5, 0));
        let cut = |from, to| EditCmd::DeleteRange { from: body(4, from), to: body(4, to) };
        let split = [after(at.clone(), c, " "), EditCmd::SplitParagraph { at: body(4, 3) }, cut(2, 3), insert(next.clone(), "")];
        let join = EditCmd::JoinWithPrevious { at: next.clone() };
        let behind = (at.clone(), Some(c));
        // (이름, 앞서 하는 요청, 요청들(한 묶음이 된다), 되돌린 뒤 커서, 다시 한 뒤 커서)
        type Case<'a> = (&'a str, &'a [EditCmd], Vec<Vec<EditCmd>>, (TextPos, Option<u32>), (TextPos, Option<u32>));
        let page = EditCmd::PageBreak { at: at.clone(), on: true };
        let cases: [Case; 10] = [
            ("잇기", &split, vec![vec![join]], (next.clone(), None), behind.clone()),
            ("번호 뒤 Delete", &[], vec![vec![cut(2, 3)]], behind.clone(), behind.clone()),
            ("이어 지우기", &[], vec![vec![cut(3, 4)], vec![cut(2, 3)]], (body(4, 3), None), behind.clone()),
            ("번호 뒤부터 골라 지우기", &[], vec![vec![cut(2, 3), after(at.clone(), c, "")]], behind.clone(), behind.clone()),
            ("번호 앞부터 골라 지우기", &[], vec![vec![cut(2, 3), insert(at.clone(), "")]], (at.clone(), None), behind.clone()),
            ("번호 뒤부터 골라 쪽 나누기", &[], vec![vec![cut(2, 3), after(at.clone(), c, ""), page.clone()]], behind.clone(), (next.clone(), None)),
            ("번호 앞부터 골라 쪽 나누기", &[], vec![vec![cut(2, 3), insert(at.clone(), ""), page]], (at.clone(), None), (next.clone(), None)),
            ("번호 뒤부터 바꿔 치기", &[], vec![vec![cut(2, 3), after(at.clone(), c, "새")]], behind.clone(), (body(4, 3), None)),
            ("번호 앞부터 바꿔 치기", &[], vec![vec![cut(2, 3), insert(at.clone(), "새")]], (at.clone(), None), (body(4, 3), None)),
            ("번호 앞부터 바꿔 나누기", &[], vec![vec![cut(2, 3), EditCmd::SplitParagraph { at: at.clone() }]], (at.clone(), None), (next.clone(), None)),
        ];
        for (name, first, requests, undone, redone) in cases {
            let what = format!("hwpx={hwpx} {name}");
            let mut e = open(&o);
            if !first.is_empty() {
                e.apply(first, 0).expect("앞서");
            }
            requests.iter().for_each(|r| drop(e.apply(r, 9000).expect("편집")));
            for _ in 0..2 {
                let r = undo(&mut e);
                assert_eq!((r.caret.pos, r.caret.after), undone, "{what}: 되돌리기");
                let r = e.redo(0).expect("다시 하기").expect("다시 할 것");
                assert_eq!((r.caret.pos, r.caret.after), redone, "{what}: 다시 하기");
            }
        }
    }
}

#[test]
fn the_caret_stands_on_both_sides_of_an_endnote_number() {
    for hwpx in FORMATS {
        let mut e = open(&three(hwpx, 1));
        let at = body(HOSTS[1], 2);
        let c = first(&e, HOSTS[1]);
        let front = e.caret_rect(&at).unwrap().expect("앞");
        let m = e.move_from(&at, None, Motion::Right, None).unwrap();
        assert_eq!((&m.pos, m.after), (&at, Some(c)), "오른쪽: 번호 뒤로");
        let back = m.rect.expect("뒤");
        let beside = |e: &mut DocEngine, after| e.caret_at(&at, after).unwrap().map(|c| (c.rect, c.endnote));
        assert_eq!(beside(&mut e, None), Some((front, false)), "앞");
        assert_eq!(beside(&mut e, Some(c)), Some((back, true)), "미주의 번호");
        assert!(back.x > front.x + 1.0 && (back.y - front.y).abs() < 1.0 && (back.height - front.height).abs() < 1.0, "{front:?} {back:?}");
        let next = e.move_from(&at, m.after, Motion::Right, None).unwrap();
        assert_eq!((next.pos.offset, next.after), (3, None), "오른쪽: 다음 글자 뒤로");
        let m = e.move_from(&next.pos, None, Motion::Left, None).unwrap();
        assert_eq!((&m.pos, m.after), (&at, Some(c)), "왼쪽: 번호 뒤로");
        let m = e.move_from(&at, m.after, Motion::Left, None).unwrap();
        assert_eq!((&m.pos, m.after, m.rect), (&at, None, Some(front)), "왼쪽: 번호 앞으로");
        let y = front.y + front.height / 2.0;
        let r = e.hit(front.page, back.x - 0.5, y).unwrap().expect("누르기");
        assert_eq!((&r.pos, r.after, r.rect), (&at, Some(c), Some(back)), "번호의 오른쪽 반");
        let r = e.hit(front.page, front.x + 0.5, y).unwrap().expect("누르기");
        assert_eq!((&r.pos, r.after), (&at, None), "번호의 왼쪽 반");
    }
}

/// 같은 자리에 각주와 미주가 나란히 있다. 저마다 따로 세고, 사이에 쓰고, 하나만 지운다.
#[test]
fn a_footnote_and_an_endnote_side_by_side() {
    for hwpx in FORMATS {
        let what = format!("hwpx={hwpx}");
        let o = three(hwpx, 1);
        let mut e = open(&o);
        // 문단 5의 글자 1에는 각주 2가 있다. 그 번호 뒤에 미주를 넣는다.
        let at = body(5, 1);
        let foot = para(e.core_for_test(), 5).controls.iter().position(|c| matches!(c, Control::Footnote(_))).unwrap() as u32;
        let r = run(&mut e, EditCmd::MakeEndnote { at: at.clone(), after: Some(foot) });
        run(&mut e, insert(r.caret.pos, "곁 미주"));
        assert_eq!((numbers(&e), first(&e, 5)), (vec![1, 2, 3, 4], foot + 1), "{what}");
        assert_eq!([foot, foot + 1].map(|k| e.caret_at(&at, Some(k)).unwrap().unwrap().endnote), [false, true], "{what}: 번호의 종류");
        round_trip(&mut e, &what);
        // 미주 뒤에 각주를, 그 앞에 미주를 더 넣는다.
        let r = run(&mut e, EditCmd::MakeNote { at: at.clone(), after: Some(foot + 1) });
        run(&mut e, insert(r.caret.pos, "셋째 각주"));
        assert_eq!(feet(&e).iter().map(|n| n.3).collect::<Vec<_>>(), [1, 2, 3], "{what}");
        assert_eq!(numbers(&e), [1, 2, 3, 4], "{what}: 미주는 그대로");
        round_trip(&mut e, &format!("{what} 각주까지"));
        run(&mut e, after(at.clone(), foot + 1, "사이"));
        assert_eq!(notes(&e).iter().filter(|n| n.1 == 5).map(|n| n.2).collect::<Vec<_>>(), [1, 1, 3], "{what}: 사이");
        undo(&mut e);
        // 종류가 다른 명령은 그 번호를 지우지 않는다.
        assert_eq!(code(e.apply(&[drop_end(at.clone(), Some(foot))], 0)), ErrorCode::BadPosition, "{what}");
        assert_eq!(code(e.apply(&[EditCmd::DropNote { at: at.clone(), control: Some(foot + 1) }], 0)), ErrorCode::BadPosition, "{what}");
        // 미주만 지우면 커서는 앞에 남은 각주의 뒤에 선다.
        let r = run(&mut e, drop_end(at.clone(), Some(foot + 1)));
        assert_eq!((r.caret.pos, r.caret.after), (at, Some(foot)), "{what}: 지운 뒤 커서");
        assert_eq!((numbers(&e), feet(&e).len()), (vec![1, 2, 3], 3), "{what}");
        round_trip(&mut e, &format!("{what} 미주 지움"));
        all_back(&mut e, &o, &what);
    }
}

// ---- 할 수 없는 곳 ----

#[test]
fn places_without_endnotes_are_told_before_and_refused() {
    let state = |e: &mut DocEngine, at: &TextPos| e.format_state(at, at).expect("모양").no_endnote;
    for hwpx in FORMATS {
        let o = zone_fixture(hwpx);
        for spot in [ZoneSpot::Header, ZoneSpot::Footer, ZoneSpot::Footnote, ZoneSpot::Endnote, ZoneSpot::TableInHeader] {
            let what = format!("hwpx={hwpx} {spot:?}");
            let mut e = open(&o);
            let at = spot.find(e.core_for_test());
            let c = code(e.apply(&[make(at.clone())], 0));
            assert!(matches!(c, ErrorCode::NotEditable | ErrorCode::ZoneUnsupported), "{what}: {c:?}");
            if spot != ZoneSpot::Endnote {
                assert!(e.apply(&[drop_end(at.clone(), None)], 0).is_err(), "{what}: 지우기");
                if let Ok(s) = e.format_state(&at, &at) {
                    assert_eq!(s.no_endnote, Some(NoEndnote::Place), "{what}");
                }
            }
            assert!(save(&mut e) == o, "{what}");
        }
        // 본문 표의 칸에는 각주만 넣는다.
        let mut e = open(&o);
        let table = para(e.core_for_test(), 1).controls.iter().position(|c| matches!(c, Control::Table(_))).expect("표") as u32;
        let cell = TextPos { cell: vec![CellStep { control: table, cell: 0, para: 0 }], ..body(1, 0) };
        assert_eq!(state(&mut e, &cell), Some(NoEndnote::Place), "hwpx={hwpx}");
        assert_eq!(code(e.apply(&[make(cell)], 0)), ErrorCode::ZoneUnsupported, "hwpx={hwpx}");

        // 잠긴 문단과, 그 문단에 달린 미주.
        let o = lock_paras(three(hwpx, 1), hwpx, |i| i == HOSTS[1] as usize);
        let mut e = open(&o);
        let (locked, c) = (body(HOSTS[1], 1), first(&e, HOSTS[1]));
        assert_eq!(state(&mut e, &locked), Some(NoEndnote::Locked), "hwpx={hwpx}");
        assert_eq!(code(e.apply(&[make(locked)], 0)), ErrorCode::PartLocked, "hwpx={hwpx}");
        assert_eq!(code(e.apply(&[drop_end(body(HOSTS[1], 2), Some(c))], 0)), ErrorCode::PartLocked, "hwpx={hwpx}");
        assert_eq!(state(&mut e, &body(0, 1)), None, "hwpx={hwpx}");
        // 미주 안에서는 그 미주를 지울 수 없는 까닭이다.
        let c = first(&e, HOSTS[0]);
        assert_eq!(state(&mut e, &inside(&body(HOSTS[0], 2), c, 2)), None, "hwpx={hwpx}: 지울 수 있다");
        assert_eq!(state(&mut e, &inside(&body(HOSTS[1], 2), c, 2)), Some(NoEndnote::Locked), "hwpx={hwpx}");
        // 혼자 와야 한다. 미주가 아닌 것을 가리키면 거절한다.
        assert_eq!(code(e.apply(&[make(body(0, 1)), insert(body(0, 1), "가")], 0)), ErrorCode::BadArgs);
        assert_eq!(code(e.apply(&[drop_end(body(0, 1), Some(0))], 0)), ErrorCode::BadPosition);
        assert_eq!(code(e.apply(&[make(body(0, 999))], 0)), ErrorCode::BadPosition);
        assert!(e.undo(0).unwrap().is_none() && save(&mut e) == o, "hwpx={hwpx}: 그대로");
    }
}

/// hwp에서 그림이 든 미주를 지우면 그 묶음도 사라져 뒤 그림의 번호가 당겨진다. 뒤 그림이 잠긴 문단에 있으면 지우기 전에 까닭을 말한다.
#[test]
fn an_endnote_whose_picture_moves_locked_ones_is_told_before() {
    let made = |locked: bool| {
        let mut core = DocumentCore::from_bytes(&object_fixture(ObjectKind::Picture)).expect("열기");
        put_endnote(&mut core, 5, 1, &["그림 미주"]);
        let paras = &mut core.document_mut().sections[0].paragraphs;
        // 묶음 1을 쓰는 그림을 문단 1에서 미주로 옮긴다. 뒤의 그림들은 묶음 2부터다.
        let with_picture = paras[1].clone();
        paras[1] = Paragraph::new_empty_like(&paras[5]);
        paras[1].insert_text_at(0, "그림 없음");
        let note = paras[5].controls.iter_mut().find_map(|c| if let Control::Endnote(n) = c { Some(n) } else { None });
        note.expect("미주").paragraphs.push(with_picture);
        let o = export(core, false);
        if locked { lock_paras(o, false, |i| i == 3) } else { o }
    };
    for (locked, why) in [(true, Some(NoEndnote::Locked)), (false, None)] {
        let o = made(locked);
        let mut e = open(&o);
        let c = first(&e, 5);
        let (body, note) = (body(5, 1), inside(&body(5, 1), c, 2));
        // 화면은 번호 뒤에서 지울 때 미주의 처음(번호 앞)으로 묻는다.
        for at in [&note, &TextPos { offset: 0, ..note.clone() }] {
            assert_eq!(e.format_state(at, at).expect("모양").no_endnote, why, "잠김={locked}: 이 미주를 지울 수 있는가");
        }
        assert_eq!(e.format_state(&body, &body).expect("모양").no_endnote, None, "잠김={locked}: 넣기는 된다");
        let done = e.apply(&[drop_end(note, None)], 0);
        assert_eq!(done.as_ref().err().map(|e| e.code), why.map(|_| ErrorCode::PartLocked), "잠김={locked}");
        if done.is_ok() {
            assert_eq!(list(&e), []);
            round_trip(&mut e, "그림이 든 미주 지우기");
            undo(&mut e);
        }
        assert!(save(&mut e) == o, "잠김={locked}: 받은 바이트");
    }
}

/// 미주의 글을 고칠 수 없는 문서(구역이 여럿이거나 단 너비가 다름)에는 넣지도 지우지도 않는다. 각주는 넣는다.
#[test]
fn documents_whose_endnotes_stay_closed() {
    for hwpx in FORMATS {
        let mut two = core(EditFixture::TwoSections);
        put_endnote(&mut two, 1, 2, &["첫 구역 미주"]);
        let uneven = three_with(hwpx, 2, |core| {
            for c in core.document_mut().sections[0].paragraphs.iter_mut().flat_map(|p| &mut p.controls) {
                if let Control::ColumnDef(d) = c {
                    (d.same_width, d.widths, d.gaps) = (false, vec![12_000, 27_000], vec![1134, 0]);
                }
            }
        });
        for (what, o, host) in [("두 구역", export(two, hwpx), 1), ("다른 단 너비", uneven, HOSTS[1])] {
            let what = format!("{what} hwpx={hwpx}");
            let mut e = open(&o);
            let c = first(&e, host);
            for at in [body(0, 1), inside(&body(host, 2), c, 2)] {
                match e.format_state(&at, &at) {
                    Ok(s) => assert_eq!(s.no_endnote, Some(if at.cell.is_empty() { NoEndnote::Layout } else { NoEndnote::Place }), "{what}"),
                    Err(e) => assert!(!at.cell.is_empty(), "{what}: {e:?}"),
                }
            }
            assert_eq!(code(e.apply(&[make(body(0, 1))], 0)), ErrorCode::ZoneUnsupported, "{what}");
            assert!(e.apply(&[drop_end(body(host, 2), Some(c))], 0).is_err(), "{what}");
            assert!(save(&mut e) == o, "{what}");
            let s = e.format_state(&body(0, 1), &body(0, 1)).unwrap();
            assert_eq!(s.no_note, None::<NoNote>, "{what}: 각주는 넣는다");
        }
    }
}

type Shape = Box<dyn Fn(&mut DocumentCore)>;

/// 원본의 번호가 우리가 세는 것과 다르면 넣지도 지우지도 않는다. 각주의 번호는 상관없다.
#[test]
fn a_document_that_counts_otherwise_is_left_alone() {
    for hwpx in FORMATS {
        let odd: [(&str, Shape); 3] = [
            ("건너뛴 번호", Box::new(|c| numbered(c, |_| {}, [1, 2, 9]))),
            ("시작 번호와 다름", Box::new(|c| numbered(c, |s| (s.numbering, s.start_number) = (FootnoteNumbering::RestartSection, 4), 1..))),
            ("쪽마다", Box::new(|c| numbered(c, |s| s.numbering = FootnoteNumbering::RestartPage, 1..))),
        ];
        for (what, f) in odd {
            let what = format!("hwpx={hwpx} {what}");
            let o = three_with(hwpx, 1, f);
            let mut e = open(&o);
            let (at, c) = (body(0, 1), first(&e, HOSTS[0]));
            let s = e.format_state(&at, &at).unwrap();
            assert_eq!((s.no_endnote, s.no_note), (Some(NoEndnote::Numbers), None), "{what} {:?}", list(&e));
            assert_eq!(code(e.apply(&[make(at.clone())], 0)), ErrorCode::NotEditable, "{what}");
            assert_eq!(code(e.apply(&[drop_end(body(HOSTS[0], 2), Some(c))], 0)), ErrorCode::NotEditable, "{what}");
            assert!(save(&mut e) == o, "{what}");
            // 각주를 넣어도 미주의 번호는 건드리지 않는다.
            run(&mut e, EditCmd::MakeNote { at, after: None });
            assert_eq!(slots(&section(&save(&mut e))).iter().filter(|s| s.0.is_end()).map(|s| s.2).collect::<Vec<_>>(),
                slots(&section(&o)).iter().filter(|s| s.0.is_end()).map(|s| s.2).collect::<Vec<_>>(), "{what}");
        }
    }
}

// ---- 번호와 새 문서 ----

#[test]
fn the_start_number_and_the_numbering_are_kept() {
    for hwpx in FORMATS {
        // 문서의 시작 번호에서 이어 세기와, 구역의 시작 번호에서 새로 세기.
        for (numbering, start) in [(FootnoteNumbering::Continue, 3), (FootnoteNumbering::RestartSection, 5), (FootnoteNumbering::RestartSection, 1)] {
            let what = format!("hwpx={hwpx} {numbering:?} {start}");
            let o = three_with(hwpx, 1, |core| {
                numbered(core, |s| (s.numbering, s.start_number) = (numbering, start), start..);
                if numbering == FootnoteNumbering::Continue {
                    let doc = core.document_mut();
                    doc.doc_properties.endnote_start_num = start;
                    doc.doc_properties.raw_data = None;
                    doc.doc_info.raw_stream = None;
                }
            });
            let mut e = open(&o);
            let r = run(&mut e, make(body(3, 0)));
            run(&mut e, insert(r.caret.pos, "새"));
            assert_eq!(numbers(&e), (start..start + 4).collect::<Vec<_>>(), "{what}");
            round_trip(&mut e, &what);
            all_back(&mut e, &o, &what);
        }
    }
}

#[test]
fn a_new_document_takes_endnotes() {
    for format in [DocFormat::Hwp, DocFormat::Hwpx] {
        let what = format!("{format:?}");
        let o = blank_bytes(format).expect("새 문서");
        let mut e = open(&o);
        run(&mut e, insert(body(0, 0), "본문 글"));
        let at = body(0, 4);
        let r = run(&mut e, make(at.clone()));
        run(&mut e, insert(r.caret.pos, "첫 미주"));
        let c = first(&e, 0);
        let r = run(&mut e, after(at, c, "을 이어 쓴다."));
        let r = run(&mut e, make(r.caret.pos));
        run(&mut e, insert(r.caret.pos, "둘째 미주"));
        assert_eq!(para(e.core_for_test(), 0).text, "본문 글을 이어 쓴다.", "{what}");
        assert_eq!(list(&e), named(&[(1, "첫 미주"), (2, "둘째 미주")]), "{what}");
        let saved = round_trip(&mut e, &what);
        // 다시 연 문서에서도 이어서 넣고, 각주와 섞는다.
        let mut e = open(&saved);
        let r = run(&mut e, make(body(0, 0)));
        run(&mut e, insert(r.caret.pos, "맨 앞"));
        run(&mut e, EditCmd::MakeNote { at: body(0, 2), after: None });
        assert_eq!(list(&e), named(&[(1, "맨 앞"), (2, "첫 미주"), (3, "둘째 미주")]), "{what}");
        assert_eq!(feet(&e).len(), 1, "{what}");
        round_trip(&mut e, &format!("{what} 다시 연 문서"));
        all_back(&mut e, &saved, &what);
    }
}

/// 여러 문단을 지우면 그 안의 미주도 사라지고 뒤 번호가 당겨진다(M5 20절, 모든 길은 `note_gone.rs`). 그 뒤에도 넣을 수 있다.
#[test]
fn a_gap_left_by_deleted_paragraphs_is_closed() {
    for hwpx in FORMATS {
        let what = format!("hwpx={hwpx}");
        let o = three(hwpx, 1);
        let mut e = open(&o);
        run(&mut e, EditCmd::DeleteRange { from: body(3, 1), to: body(5, 1) });
        assert_eq!(list(&e), named(&[(1, "앞 미주"), (2, "뒤 미주")]), "{what}");
        round_trip(&mut e, &format!("{what} 문단 지우기"));
        let r = run(&mut e, make(body(0, 1)));
        run(&mut e, insert(r.caret.pos, "새"));
        assert_eq!(list(&e), named(&[(1, "새"), (2, "앞 미주"), (3, "뒤 미주")]), "{what}");
        round_trip(&mut e, &what);
        all_back(&mut e, &o, &what);
    }
}

// ---- 저장본의 바이트 ----

/// 구역 0의 본문: hwp는 풀린 레코드, hwpx는 XML.
fn section(file: &[u8]) -> Vec<u8> {
    if file.starts_with(b"PK") {
        let p = section_paths(file).expect("구역 경로").remove(0);
        let mut z = zip::ZipArchive::new(Cursor::new(file)).expect("zip");
        let mut x = Vec::new();
        z.by_name(p.trim_start_matches('/')).expect("구역").read_to_end(&mut x).expect("읽기");
        return x;
    }
    let s = cfb_streams(file).expect("CFB");
    let comp = compressed(&s).expect("압축");
    plain(&s, "/BodyText/Section0", comp).expect("구역")
}

/// 구역 0을 `body`로 바꾼 파일.
fn with_section(file: &[u8], body: &[u8]) -> Vec<u8> {
    if !file.starts_with(b"PK") {
        let comp = compressed(&cfb_streams(file).expect("CFB")).expect("압축");
        let data = if comp { deflate(body) } else { body.to_vec() };
        let mut c = cfb::CompoundFile::open(Cursor::new(file.to_vec())).expect("CFB");
        c.create_stream("/BodyText/Section0").expect("구역").write_all(&data).expect("쓰기");
        c.flush().expect("쓰기");
        return c.into_inner().into_inner();
    }
    let p = section_paths(file).expect("구역 경로").remove(0);
    let mut z = zip::ZipArchive::new(Cursor::new(file)).expect("zip");
    let mut w = zip::ZipWriter::new(Cursor::new(Vec::new()));
    for i in 0..z.len() {
        let name = z.by_index_raw(i).unwrap().name().unwrap().into_owned();
        if name == p.trim_start_matches('/') {
            w.start_file(name, zip::write::SimpleFileOptions::default()).unwrap();
            w.write_all(body).unwrap();
        } else {
            w.raw_copy_file(z.by_index_raw(i).unwrap()).unwrap();
        }
    }
    w.finish().unwrap().into_inner()
}

/// 번호 칸의 종류: 각주와 미주의 번호, 그 글 안의 번호 필드.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Slot {
    Foot,
    FootField,
    End,
    EndField,
}

impl Slot {
    fn is_end(self) -> bool {
        matches!(self, Slot::End | Slot::EndField)
    }
}

/// 구역(이나 단위) 바이트의 번호 칸들: (종류, 값의 자리, 값).
fn slots(b: &[u8]) -> Vec<(Slot, Range<usize>, u32)> {
    let mut out = Vec::new();
    if b.first() != Some(&b'<') {
        for r in parse_recs(b).expect("레코드").iter().filter(|r| r.tag == TAG_CTRL_HEADER) {
            let x = &b[r.body..r.end];
            let kind = match (&x[..4], x.get(4).map(|k| k & 15)) {
                (b"  nf", _) => Slot::Foot,
                (b"  ne", _) => Slot::End,
                (b"onta", Some(1)) => Slot::FootField,
                (b"onta", Some(2)) => Slot::EndField,
                _ => continue,
            };
            let at = r.body + if x.starts_with(b"onta") { 8 } else { 4 };
            out.push((kind, at..at + 2, u32::from(b[at]) | u32::from(b[at + 1]) << 8));
        }
        return out;
    }
    let x = std::str::from_utf8(b).expect("UTF-8");
    for (i, _) in x.match_indices("<hp:") {
        let tag = &x[i..i + x[i..].find('>').expect("태그 끝")];
        let (kind, key) = match tag {
            t if t.starts_with("<hp:footNote ") => (Slot::Foot, " number=\""),
            t if t.starts_with("<hp:endNote ") => (Slot::End, " number=\""),
            t if t.starts_with("<hp:autoNum ") && t.contains("\"FOOTNOTE\"") => (Slot::FootField, " num=\""),
            t if t.starts_with("<hp:autoNum ") && t.contains("\"ENDNOTE\"") => (Slot::EndField, " num=\""),
            _ => continue,
        };
        let at = i + tag.find(key).expect("번호") + key.len();
        let end = at + x[at..].find('"').expect("값 끝");
        out.push((kind, at..end, x[at..end].parse().expect("수")));
    }
    out
}

fn write_slot(b: &[u8], kind: Slot, k: usize, v: u16) -> Vec<u8> {
    let at = slots(b).into_iter().filter(|s| s.0 == kind).nth(k).expect("칸").1;
    let value = if b.first() == Some(&b'<') { v.to_string().into_bytes() } else { v.to_le_bytes().to_vec() };
    [&b[..at.start], &value, &b[at.end..]].concat()
}

/// 저장본의 미주 번호들(안의 번호가 같은지도 본다).
fn file_numbers(file: &[u8]) -> Vec<u32> {
    let s = slots(&section(file));
    let of = |kind| s.iter().filter(|x| x.0 == kind).map(|x| x.2).collect::<Vec<_>>();
    assert_eq!(of(Slot::End), of(Slot::EndField), "안의 번호");
    of(Slot::End)
}

/// 최상위 문단마다의 바이트.
fn paragraphs(sec: &[u8]) -> Vec<Vec<u8>> {
    if sec.first() != Some(&b'<') {
        return unit_slices(sec).expect("단위").into_iter().map(<[u8]>::to_vec).collect();
    }
    let x = std::str::from_utf8(sec).expect("UTF-8");
    let pfx = section_prefix(x).expect("접두어");
    top_units(x, &pfx).expect("단위").into_iter().map(|r| x[r].as_bytes().to_vec()).collect()
}

/// 미주의 번호 칸을 모두 0으로 적은 것. 각주의 번호는 그대로다.
fn blank(b: &[u8]) -> Vec<u8> {
    slots(b).into_iter().rev().filter(|s| s.0.is_end()).fold(b.to_vec(), |b, (_, at, _)| {
        let zero: &[u8] = if b.first() == Some(&b'<') { b"0" } else { &[0, 0] };
        [&b[..at.start], zero, &b[at.end..]].concat()
    })
}

fn merged(e: &mut DocEngine) -> (SaveSnapshot, Vec<u8>, MergeReport) {
    let snap = e.export_for_save().expect("내보내기");
    let (out, report) = merge(&snap.base, &snap.r1, &snap.journal, &PreserveOptions::default()).expect("병합");
    (snap, out, report)
}

fn check(snap: &SaveSnapshot, out: &[u8]) -> Result<(), VerifyFailure> {
    verify_units(&snap.base, out, &snap.r1, &snap.journal)
}

/// 고치고 저장한다. 검사를 모두 지나고, 다시 연 화면이 같고, 되돌리면 받은 바이트인 저장본.
fn saved(o: &[u8], cmd: EditCmd, what: &str) -> (Vec<u8>, MergeReport) {
    let mut e = open(o);
    run(&mut e, cmd);
    let (_, out, report) = merged(&mut e);
    assert!(round_trip(&mut e, what) == out, "{what}");
    all_back(&mut e, o, what);
    (out, report)
}

/// 넣은 문단 `at`과 `moved`의 번호 말고는 바이트까지 그대로다.
fn only_numbers_moved(o: &[u8], out: &[u8], at: usize, moved: &[usize], what: &str) {
    let (was, now) = (paragraphs(&section(o)), paragraphs(&section(out)));
    assert_eq!(was.len(), now.len(), "{what}");
    for (i, (a, b)) in was.iter().zip(&now).enumerate().filter(|(i, _)| *i != at) {
        assert!(blank(a) == blank(b), "{what} 문단 {i}: 번호 말고는 그대로");
        assert_eq!(a == b, !moved.contains(&i), "{what} 문단 {i}");
    }
}

#[test]
fn only_the_numbers_of_later_paragraphs_change() {
    for hwpx in FORMATS {
        // 뒤 문단들은 통째로 잠겨 있어도 된다.
        for (locked, o) in [(false, three(hwpx, 1)), (true, lock_paras(three(hwpx, 1), hwpx, |i| i == 4 || i == 6))] {
            let what = format!("hwpx={hwpx} 잠김={locked}");
            let (out, report) = saved(&o, make(body(1, 1)), &what);
            assert_eq!(file_numbers(&out), [1, 2, 3, 4], "{what}");
            only_numbers_moved(&o, &out, 1, &[2, 4, 6], &what);
            assert_eq!((report.renumbered, report.rewritten), (3, 1), "{what}");
        }
        let o = three(hwpx, 1);
        let control = first(&open(&o), HOSTS[0]);
        let (out, report) = saved(&o, drop_end(body(HOSTS[0], 2), Some(control)), &format!("hwpx={hwpx} 지우기"));
        assert_eq!(file_numbers(&out), [1, 2], "hwpx={hwpx}");
        only_numbers_moved(&o, &out, 2, &[4, 6], &format!("hwpx={hwpx} 지우기"));
        assert_eq!((report.renumbered, report.rewritten), (2, 1), "hwpx={hwpx}");
    }
}

/// 안쪽만 열린 본문 문단의 미주도 앞에 넣으면 번호만 바뀐다. 그 미주의 글까지 고쳐도 된다. 그 문단에는 넣지 못한다.
#[test]
fn endnotes_of_half_open_paragraphs_take_their_new_numbers() {
    let o = inner_endnote_fixture(1);
    let (out, _) = saved(&o, make(body(0, 1)), "안쪽");
    assert_eq!(file_numbers(&out), [1, 2, 3, 4, 5, 6]);
    only_numbers_moved(&o, &out, 0, &[2, 4, 6, 8], "안쪽");
    let mut e = open(&o);
    let s = e.format_state(&body(4, 1), &body(4, 1)).unwrap();
    assert_eq!(s.no_endnote, Some(NoEndnote::Locked));
    let (at, c) = (body(4, 1), first(&e, 4));
    run(&mut e, insert(inside(&at, c, 2), "고친 "));
    run(&mut e, make(body(0, 1)));
    assert_eq!(numbers(&e), [1, 2, 3, 4, 5, 6]);
    round_trip(&mut e, "안쪽 글과 번호");
    all_back(&mut e, &o, "안쪽");
}

#[test]
fn nine_becomes_ten_without_moving_lines() {
    for hwpx in FORMATS {
        let what = format!("hwpx={hwpx}");
        let mut d = core(EditFixture::Plain { pages: 2 });
        for p in 2..12 {
            put_endnote(&mut d, p, 2, &["미주 글"]);
        }
        let o = export(d, hwpx);
        let (out, report) = saved(&o, make(body(1, 1)), &what);
        assert_eq!((file_numbers(&out), report.renumbered), ((1..=11).collect::<Vec<_>>(), 10), "{what}");
        only_numbers_moved(&o, &out, 1, &(2..12).collect::<Vec<_>>(), &what);
    }
}

#[test]
fn a_new_number_control_starts_the_count_again() {
    for hwpx in FORMATS {
        let o = three_with(hwpx, 1, |d| {
            // 가운데 미주 앞(문단 3의 각주 자리)에 미주의 새 번호 7과 각주의 새 번호를 둔다.
            for (p, kind) in [(3, AutoNumberType::Endnote), (5, AutoNumberType::Footnote)] {
                let p = &mut d.document_mut().sections[0].paragraphs[p];
                let c = p.controls.iter().position(|c| matches!(c, Control::Footnote(_))).unwrap();
                p.controls[c] = Control::NewNumber(NewNumber { number_type: kind, number: 7 });
                p.control_mask = (p.control_mask & !(1 << 0x11)) | 1 << 0x15;
            }
            numbered(d, |_| {}, [1, 7, 8]);
        });
        let (out, _) = saved(&o, make(body(0, 1)), &format!("hwpx={hwpx} 새 번호 앞"));
        assert_eq!(file_numbers(&out), [1, 2, 7, 8], "hwpx={hwpx}: 새 번호 앞");
        let (out, _) = saved(&o, make(body(4, 1)), &format!("hwpx={hwpx} 새 번호 뒤"));
        assert_eq!(file_numbers(&out), [1, 7, 8, 9], "hwpx={hwpx}: 새 번호 뒤");
    }
}

/// 망가뜨린 저장본은 모두 단위 검사가 거절한다.
#[test]
fn a_spoiled_file_is_refused() {
    let outside = |r| matches!(r, Err(VerifyFailure::Outside { section: 0, .. }));
    for hwpx in FORMATS {
        let what = format!("hwpx={hwpx}");
        let o = three(hwpx, 1);
        let mut e = open(&o);
        run(&mut e, make(body(1, 1)));
        let (snap, out, _) = merged(&mut e);
        assert_eq!(check(&snap, &out), Ok(()), "{what}: 망가뜨리지 않은 것");
        let sec = section(&out);
        assert_eq!(check(&snap, &with_section(&out, &sec)), Ok(()), "{what}: 다시 싼 것");
        let spoiled = |b: Vec<u8>| check(&snap, &with_section(&out, &b));

        // 다른 바이트: 손대지 않은 미주의 글자 하나와, 손대지 않은 본문의 글자 하나.
        if hwpx {
            let text = String::from_utf8(sec.clone()).unwrap();
            assert!(outside(spoiled(text.replacen("뒤 미주", "뒤 마주", 1).into_bytes())), "{what}: 미주의 글");
            let at = text.rfind("시험").expect("글");
            assert!(outside(spoiled([&text[..at], "사", &text[at + "시".len()..]].concat().into_bytes())), "{what}: 본문의 글");
        } else {
            let texts: Vec<_> = parse_recs(&sec).unwrap().into_iter().filter(|r| r.tag == TAG_PARA_TEXT && r.end - r.body > 24).collect();
            for r in texts.iter().skip(3) {
                let mut other = sec.clone();
                other[r.end - 4] ^= 1;
                assert!(outside(spoiled(other)), "{what}: 다른 바이트 {}", r.level);
            }
        }
        // 번호 하나만 틀리게.
        for k in 0..4 {
            assert!(outside(spoiled(write_slot(&sec, Slot::End, k, 9))), "{what}: {k}째 미주의 번호");
            assert!(outside(spoiled(write_slot(&sec, Slot::EndField, k, 9))), "{what}: {k}째 안의 번호");
        }
        // 번호를 원본대로 둔 것(심지 않은 것).
        let both = |b: &[u8], k: usize, v: u16| write_slot(&write_slot(b, Slot::End, k, v), Slot::EndField, k, v);
        let stale = (1..4).fold(sec.clone(), |b, k| both(&b, k, k as u16));
        assert!(outside(spoiled(stale)), "{what}: 심지 않음");
        // 미주를 넣었는데 각주의 번호가 달라진 것.
        for k in 0..2 {
            assert!(outside(spoiled(write_slot(&sec, Slot::Foot, k, 3))), "{what}: 각주 {k}");
            assert!(outside(spoiled(write_slot(&sec, Slot::FootField, k, 3))), "{what}: 각주 안 {k}");
        }

        // 미주를 넣지 않았는데(각주만 넣거나 글만 고쳤는데) 번호가 달라진 것.
        for cmd in [insert(body(1, 1), "가"), EditCmd::MakeNote { at: body(1, 1), after: None }] {
            let mut e = open(&o);
            run(&mut e, cmd.clone());
            let (snap, out, _) = merged(&mut e);
            assert_eq!(check(&snap, &out), Ok(()), "{what}");
            let moved = (0..3).fold(section(&out), |b, k| both(&b, k, k as u16 + 2));
            assert!(outside(check(&snap, &with_section(&out, &moved))), "{what}: 넣지 않음 {cmd:?}");
        }
        // 넣었다가 되돌린 것도 넣지 않은 것이다.
        undo(&mut e);
        let (snap, back, _) = merged(&mut e);
        assert!(back == o, "{what}: 되돌림");
        assert!(check(&snap, &out).is_err(), "{what}: 되돌린 뒤 넣은 저장본");
    }
}
