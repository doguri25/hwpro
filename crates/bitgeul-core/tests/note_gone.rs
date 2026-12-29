//! 각주·미주가 든 문단이나 표를 지우면 남은 번호를 바로 다시 센다(docs/dev/M5-글자리-넓히기.md 20절).
//! `cargo test -p bitgeul-core --all-features --test note_gone`
//!
//! 저장은 제품과 같은 길이다(내보내기 → 병합 → 단위 검사 → 검증). 번호를 넣고 지우는 명령은 `note_make.rs`와 `endnote_make.rs`에, 저장본의
//! 번호 칸은 `note_num.rs`에 있다. 표본은 `endnote_gate`의 `note_cuts`가 잰다.
#![cfg(feature = "testkit")]

use std::io::Cursor;

use bitgeul_core::engine::{DocEngine, NoteKind, UndoView};
use bitgeul_core::preserve::text_walk;
use bitgeul_core::protocol::{CellAt, CellRange, CellStep, EditCmd, EditResult, ErrorCode, PageSetup, TableRef, TextPos};
use bitgeul_core::testkit::{cell_endnote_fixture, cell_note_fixture, edit_fixture, inline_table, lock_paras, odd_cell_note_fixture, EditFixture};
use rhwp::model::control::{AutoNumberType, Control, NewNumber};
use rhwp::model::footnote::{FootnoteNumbering, FootnoteShape};
use rhwp::model::paragraph::Paragraph;
use rhwp::model::shape::Caption;
use rhwp::DocumentCore;

/// (hwpx, 종류).
const EVERY: [(bool, NoteKind); 4] = [(false, NoteKind::Foot), (false, NoteKind::End), (true, NoteKind::Foot), (true, NoteKind::End)];
const TAGS: &str = "/RhwpLineSegTags";
/// `three`에서 주가 달린 본문 문단.
const HOSTS: [u32; 3] = [2, 4, 6];

// ---- 시험 문서 ----

/// 주의 번호와, 안의 번호 필드까지 든 문단들.
fn note_of(c: &mut Control, kind: NoteKind) -> Option<(&mut u16, &mut Vec<Paragraph>)> {
    match (c, kind) {
        (Control::Footnote(n), NoteKind::Foot) => Some((&mut n.number, &mut n.paragraphs)),
        (Control::Endnote(n), NoteKind::End) => Some((&mut n.number, &mut n.paragraphs)),
        _ => None,
    }
}

/// 구역 `s`의 본문 문단 `p`의 글자 2에 글이 `text`인 주를 단다.
fn note(core: &mut DocumentCore, kind: NoteKind, s: usize, p: usize, text: &str) {
    match kind {
        NoteKind::Foot => core.insert_footnote_native(s, p, 2),
        NoteKind::End => core.insert_endnote_native(s, p, 2),
    }
    .expect("넣기");
    let c = core.document().sections[s].paragraphs[p].controls.iter().position(|c| matches!(c, Control::Footnote(_) | Control::Endnote(_)));
    core.insert_text_in_footnote_native(s, p, c.expect("주"), 0, 2, text).expect("글");
}

/// 내보낸다. rhwp의 줄 배치 표지를 빼 한/글이 쓴 문서처럼 만든다.
fn export(mut core: DocumentCore, hwpx: bool) -> Vec<u8> {
    core.document_mut().sections.iter_mut().for_each(|s| s.raw_stream = None);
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

/// 구역 `s`의 번호 방식을 바꾸고(구역 정의 컨트롤에 든 사본까지) 본문의 주마다 차례로 번호를 적는다.
fn numbered(core: &mut DocumentCore, kind: NoteKind, s: usize, how: FootnoteNumbering, numbers: &[u16]) {
    let set = |x: &mut FootnoteShape| {
        x.numbering = how;
        x.attr = x.encode_attr();
    };
    let mut numbers = numbers.iter().copied();
    let sec = &mut core.document_mut().sections[s];
    set(if kind == NoteKind::Foot { &mut sec.section_def.footnote_shape } else { &mut sec.section_def.endnote_shape });
    for c in sec.paragraphs.iter_mut().flat_map(|p| &mut p.controls) {
        if let Control::SectionDef(d) = c {
            set(if kind == NoteKind::Foot { &mut d.footnote_shape } else { &mut d.endnote_shape });
        } else if let Some((number, paras)) = note_of(c, kind) {
            *number = numbers.next().expect("번호");
            for c in paras.iter_mut().flat_map(|p| &mut p.controls) {
                if let Control::AutoNumber(a) = c {
                    (a.number, a.assigned_number) = (*number, *number);
                }
            }
        }
    }
}

/// 첫 구역의 주(표 칸과 글상자 속까지, 문서 차례)마다 번호를 적는다.
fn written(core: &mut DocumentCore, kind: NoteKind, numbers: &[u16]) {
    fn walk(paras: &mut [Paragraph], kind: NoteKind, next: &mut dyn FnMut() -> u16) {
        for c in paras.iter_mut().flat_map(|p| &mut p.controls) {
            if let Some((number, paras)) = note_of(c, kind) {
                *number = next();
                for c in paras.iter_mut().flat_map(|p| &mut p.controls) {
                    if let Control::AutoNumber(a) = c {
                        (a.number, a.assigned_number) = (*number, *number);
                    }
                }
                continue;
            }
            match c {
                Control::Table(t) => t.cells.iter_mut().for_each(|c| walk(&mut c.paragraphs, kind, next)),
                Control::Shape(s) => walk(&mut s.drawing_mut().and_then(|d| d.text_box.as_mut()).expect("글상자").paragraphs, kind, next),
                _ => {}
            }
        }
    }
    let mut left = numbers.iter().copied();
    walk(&mut core.document_mut().sections[0].paragraphs, kind, &mut || left.next().expect("번호"));
    assert_eq!(left.next(), None, "번호의 수");
}

/// 문단의 첫 주를 그 종류의 새 번호 7로 바꾼다.
fn start_again(p: &mut Paragraph, kind: NoteKind) {
    let number_type = if kind == NoteKind::Foot { AutoNumberType::Footnote } else { AutoNumberType::Endnote };
    let c = p.controls.iter().position(|c| matches!(c, Control::Footnote(_) | Control::Endnote(_))).expect("주");
    p.controls[c] = Control::NewNumber(NewNumber { number_type, number: 7 });
    p.control_mask = (p.control_mask & !(1 << 0x11)) | 1 << 0x15;
}

fn three_with(hwpx: bool, kind: NoteKind, f: impl FnOnce(&mut DocumentCore)) -> Vec<u8> {
    let mut core = DocumentCore::from_bytes(&edit_fixture(EditFixture::Plain { pages: 1 })).expect("열기");
    for (p, text) in HOSTS.into_iter().zip(["앞", "가운데", "뒤"]) {
        note(&mut core, kind, 0, p as usize, text);
    }
    f(&mut core);
    export(core, hwpx)
}

/// 한 쪽짜리 본문의 세 문단(`HOSTS`)에 주가 하나씩 있다.
fn three(hwpx: bool, kind: NoteKind) -> Vec<u8> {
    three_with(hwpx, kind, |_| {})
}

// ---- 도우미 ----

/// 하는 일의 이름, 명령들, 한 뒤의 번호와 글.
type Case = (&'static str, Vec<EditCmd>, Vec<(u16, &'static str)>);

fn open(o: &[u8]) -> DocEngine {
    DocEngine::open(o).expect("열기")
}

fn at(section: u32, para: u32, offset: u32) -> TextPos {
    TextPos { section, para, offset, cell: vec![] }
}

fn body(para: u32, offset: u32) -> TextPos {
    at(0, para, offset)
}

/// 표(문단 1)의 칸 `cell`의 문단 `para`.
fn cell(cell: u32, para: u32, offset: u32) -> TextPos {
    TextPos { cell: vec![CellStep { control: 0, cell, para }], ..body(1, offset) }
}

fn insert(at: TextPos, text: &str) -> EditCmd {
    EditCmd::InsertText { at, text: text.into() }
}

fn cut(from: TextPos, to: TextPos) -> EditCmd {
    EditCmd::DeleteRange { from, to }
}

/// `three`의 가운데 주가 든 문단을 앞뒤 문단에 걸쳐 지운다.
fn middle() -> EditCmd {
    cut(body(3, 1), body(5, 1))
}

fn make(kind: NoteKind, at: TextPos) -> EditCmd {
    match kind {
        NoteKind::Foot => EditCmd::MakeNote { at, after: None },
        NoteKind::End => EditCmd::MakeEndnote { at, after: None },
    }
}

/// 문단 `p`의 첫 주를 본문에서 지운다.
fn drop_note(e: &DocEngine, kind: NoteKind, p: u32) -> EditCmd {
    let para = &e.core_for_test().document().sections[0].paragraphs[p as usize];
    let k = para.controls.iter().position(|c| matches!(c, Control::Footnote(_) | Control::Endnote(_))).expect("주");
    let (at, control) = (body(p, para.control_text_positions()[k] as u32), Some(k as u32));
    match kind {
        NoteKind::Foot => EditCmd::DropNote { at, control },
        NoteKind::End => EditCmd::DropEndnote { at, control },
    }
}

fn run(e: &mut DocEngine, cmds: &[EditCmd]) -> EditResult {
    e.apply(cmds, 0).expect("편집")
}

/// 요청 하나씩 한다. 되돌리기도 하나씩이다.
fn run_all(e: &mut DocEngine, cmds: &[EditCmd]) {
    cmds.iter().for_each(|c| drop(run(e, std::slice::from_ref(c))));
}

/// 문서의 모든 주(칸과 글상자 속까지, 문서 차례)의 번호와 글.
fn list(core: &DocumentCore) -> Vec<(u16, String)> {
    listed(core, |_| false)
}

/// `inner`인 구역에서는 안의 번호도 같은지 본다. rhwp가 hwp를 열며 그 값을 제 셈으로 덮으므로(구역·쪽마다 세는 것을 모른다) 우리가 센
/// 구역에서만 볼 수 있다.
fn listed(core: &DocumentCore, inner: impl Fn(usize) -> bool) -> Vec<(u16, String)> {
    fn walk(paras: &[Paragraph], inner: bool, out: &mut Vec<(u16, String)>) {
        for c in paras.iter().flat_map(|p| &p.controls) {
            let (number, paras) = match c {
                Control::Table(t) => {
                    t.cells.iter().for_each(|c| walk(&c.paragraphs, inner, out));
                    continue;
                }
                Control::Shape(s) => {
                    s.drawing().and_then(|d| d.text_box.as_ref()).into_iter().for_each(|t| walk(&t.paragraphs, inner, out));
                    continue;
                }
                Control::Footnote(n) => (n.number, &n.paragraphs),
                Control::Endnote(n) => (n.number, &n.paragraphs),
                _ => continue,
            };
            if inner {
                for c in paras.iter().flat_map(|p| &p.controls) {
                    if let Control::AutoNumber(a) = c {
                        assert_eq!(a.number, number, "안의 번호");
                    }
                }
            }
            out.push((number, paras.iter().map(|p| p.text.trim()).collect::<Vec<_>>().join("/")));
        }
    }
    let mut out = Vec::new();
    core.document().sections.iter().enumerate().for_each(|(i, s)| walk(&s.paragraphs, inner(i), &mut out));
    out
}

fn named(want: &[(u16, &str)]) -> Vec<(u16, String)> {
    want.iter().map(|(n, t)| (*n, t.to_string())).collect()
}

fn numbers(e: &DocEngine) -> Vec<u16> {
    list(e.core_for_test()).into_iter().map(|n| n.0).collect()
}

fn save(e: &mut DocEngine, what: &str) -> Vec<u8> {
    let snap = e.export_for_save().expect("내보내기");
    let bytes = snap.merged().unwrap_or_else(|r| panic!("{what}: 저장이 막힘: {r}"));
    snap.check(&bytes).unwrap_or_else(|r| panic!("{what}: 저장본이 다름: {r}"));
    bytes
}

/// 쪽마다 그린 그림. 미주와 표가 함께 든 문서는 rhwp가 앞 쪽의 셈을 물려받아 칸 글을 밀 수 있어(`src/redraw.rs`) 버리고 그린다.
fn screen(e: &mut DocEngine) -> Vec<String> {
    let pages = e.core_for_test().page_count();
    let page = |p| {
        e.trim_caches();
        let svg = e.core_for_test().render_page_svg_native(p).expect("그리기");
        svg.split('"').map(|t| t.parse::<f64>().map_or(t.to_string(), |n| format!("{n:.6}"))).collect::<Vec<_>>().join("\"")
    };
    (0..pages).map(page).collect()
}

/// 저장하고 다시 연 문서가 고친 문서와 글·번호·그림이 같다. 저장본을 돌려준다.
fn round_trip(e: &mut DocEngine, what: &str) -> Vec<u8> {
    let saved = save(e, what);
    let mut back = open(&saved);
    assert_eq!(list(back.core_for_test()), list(e.core_for_test()), "{what}: 저장본의 번호");
    assert_eq!(text_walk(back.core_for_test()), text_walk(e.core_for_test()), "{what}: 저장본의 글");
    // 칸을 합치면 줄 높이가 저장본을 막 연 것과 다를 수 있다. 번호와 상관없이 전부터 그렇다.
    assert!(what.contains("칸 합치기") || screen(&mut back) == screen(e), "{what}: 저장본의 그림");
    saved
}

/// 되돌릴 것을 모두 되돌리면 받은 바이트다.
fn all_back(e: &mut DocEngine, o: &[u8], what: &str) {
    while e.undo(0).expect("되돌리기").is_some() {}
    assert!(save(e, what) == o, "{what}: 되돌리면 받은 바이트");
}

/// 지우는 요청 하나를 하고 되돌리고 다시 한다. 번호는 `want`이고, 어느 때나 저장된다.
fn cuts(e: &mut DocEngine, cmds: &[EditCmd], want: &[(u16, &str)], what: &str) {
    let (was, seen, saved) = (list(e.core_for_test()), screen(e), save(e, what));
    run(e, cmds);
    let ours = |s: usize| [NoteKind::Foot, NoteKind::End].iter().any(|k| e.journal().renoted(s as _, *k));
    assert_eq!(listed(e.core_for_test(), ours), named(want), "{what}");
    round_trip(e, what);
    e.undo(0).expect("되돌리기").expect("되돌릴 것");
    assert_eq!(list(e.core_for_test()), was, "{what}: 되돌린 번호");
    assert!(screen(e) == seen, "{what}: 되돌린 그림");
    assert!(save(e, what) == saved, "{what}: 되돌린 저장본");
    e.redo(0).expect("다시 하기").expect("다시 할 것");
    assert_eq!(list(e.core_for_test()), named(want), "{what}: 다시 하기");
    round_trip(e, &format!("{what}: 다시 하기"));
}

// ---- 본문 문단 ----

/// 넣거나 지운 뒤에 가운데 주가 든 문단을 걸쳐 지워도, 그것만 지워도 번호가 이어지고 저장된다.
#[test]
fn numbers_close_up_behind_a_deleted_paragraph() {
    for (hwpx, kind) in EVERY {
        for first in ["없이", "넣고", "지우고"] {
            let what = format!("hwpx={hwpx} {kind:?} {first}");
            let o = three(hwpx, kind);
            let mut e = open(&o);
            let want: &[(u16, &str)] = match first {
                "넣고" => {
                    let r = run(&mut e, &[make(kind, body(0, 1))]);
                    run(&mut e, &[insert(r.caret.pos, "새")]);
                    &[(1, "새"), (2, "앞"), (3, "뒤")]
                }
                "지우고" => {
                    let cmd = drop_note(&e, kind, HOSTS[0]);
                    run(&mut e, &[cmd]);
                    &[(1, "뒤")]
                }
                _ => &[(1, "앞"), (2, "뒤")],
            };
            cuts(&mut e, &[middle()], want, &what);
            // 이어서 넣고 지운다.
            run(&mut e, &[make(kind, body(0, 0))]);
            let n = want.len() as u16 + 1;
            assert_eq!(numbers(&e), (1..=n).collect::<Vec<_>>(), "{what}: 이어서 넣기");
            save(&mut e, &what);
            all_back(&mut e, &o, &what);
        }
    }
}

/// 지우기만 하고 저장해 다시 연 문서에서도 넣고 지울 수 있다.
#[test]
fn a_document_saved_after_a_cut_still_takes_notes() {
    for (hwpx, kind) in EVERY {
        let what = format!("hwpx={hwpx} {kind:?}");
        let mut e = open(&three(hwpx, kind));
        run(&mut e, &[middle()]);
        let o = save(&mut e, &what);
        let mut e = open(&o);
        let state = e.format_state(&body(0, 1), &body(0, 1)).expect("묻기");
        assert_eq!((state.no_note, state.no_endnote), (None, None), "{what}");
        run(&mut e, &[make(kind, body(0, 1))]);
        assert_eq!(numbers(&e), [1, 2, 3], "{what}: 넣기");
        round_trip(&mut e, &what);
        let cmd = drop_note(&e, kind, HOSTS[0]);
        run(&mut e, &[cmd]);
        assert_eq!(numbers(&e), [1, 2], "{what}: 지우기");
        round_trip(&mut e, &what);
        all_back(&mut e, &o, &what);
    }
}

/// 새 번호로 시작하는 컨트롤만 든 문단을 지우면 뒤 번호가 앞에서 이어진다. 주를 먼저 하나 지웠든 아니든 저장된다.
#[test]
fn numbers_run_on_behind_a_deleted_new_number() {
    for (hwpx, kind) in EVERY {
        for first in [false, true] {
            let what = format!("hwpx={hwpx} {kind:?} 지우고={first}");
            let o = three_with(hwpx, kind, |core| {
                note(core, kind, 0, 5, "");
                start_again(&mut core.document_mut().sections[0].paragraphs[5], kind);
                written(core, kind, &[1, 2, 7]);
            });
            let mut e = open(&o);
            let (at, want): (_, &[(u16, &str)]) = if first {
                cuts(&mut e, &[cut(body(1, 1), body(3, 1))], &[(1, "가운데"), (7, "뒤")], &what);
                (2, &[(1, "가운데"), (2, "뒤")])
            } else {
                (4, &[(1, "앞"), (2, "가운데"), (3, "뒤")])
            };
            cuts(&mut e, &[cut(body(at, 1), body(at + 2, 1))], want, &format!("{what} 새 번호"));
            let saved = save(&mut e, &what);
            let mut back = open(&saved);
            let state = back.format_state(&body(0, 1), &body(0, 1)).expect("묻기");
            assert_eq!((state.no_note, state.no_endnote), (None, None), "{what}: 다시 연 문서");
            all_back(&mut e, &o, &what);
        }
    }
}

/// 새 번호가 표 칸에 있어도, 그 표가 통째로 사라져도 같다.
#[test]
fn numbers_run_on_behind_a_new_number_in_a_cell() {
    for hwpx in [false, true] {
        let mut core = DocumentCore::from_bytes(&cell_note_fixture(hwpx, false)).expect("열기");
        let Control::Table(t) = &mut core.document_mut().sections[0].paragraphs[1].controls[0] else { panic!("표") };
        start_again(&mut t.cells[1].paragraphs[0], NoteKind::Foot);
        written(&mut core, NoteKind::Foot, &[1, 2, 7, 8]);
        let o = export(core, hwpx);
        let long = "주 첫째/주 둘째/주 셋째";
        let cases: [Case; 2] = [
            ("칸의 문단", around(1), vec![(1, "앞 각주"), (2, "안 각주"), (3, long), (4, "뒤 각주")]),
            ("표", vec![EditCmd::TableDelete { table: table() }], vec![(1, "앞 각주"), (2, "뒤 각주")]),
        ];
        for (name, cmds, want) in cases {
            let what = format!("hwpx={hwpx} {name}");
            let mut e = open(&o);
            cuts(&mut e, &cmds, &want, &what);
            all_back(&mut e, &o, &what);
        }
    }
}

/// 손댈 수 없는 뒤 문단의 번호도 당겨진다.
#[test]
fn a_locked_paragraph_behind_is_pulled() {
    for (hwpx, kind) in EVERY {
        let what = format!("hwpx={hwpx} {kind:?}");
        let o = lock_paras(three(hwpx, kind), hwpx, |i| i == HOSTS[2] as usize);
        let mut e = open(&o);
        assert_eq!(e.apply(&[insert(body(HOSTS[2], 0), "가")], 0).expect_err("잠김").code, ErrorCode::PartLocked, "{what}");
        cuts(&mut e, &[middle()], &[(1, "앞"), (2, "뒤")], &what);
        all_back(&mut e, &o, &what);
    }
}

/// 받은 때부터 번호가 다른 문서는 지우기만 하고 번호에는 손대지 않는다.
#[test]
fn a_document_that_counts_otherwise_is_left_alone() {
    for (hwpx, kind) in EVERY {
        let what = format!("hwpx={hwpx} {kind:?}");
        let o = three_with(hwpx, kind, |core| numbered(core, kind, 0, FootnoteNumbering::Continue, &[1, 2, 9]));
        let mut e = open(&o);
        cuts(&mut e, &[middle()], &[(1, "앞"), (9, "뒤")], &what);
        assert!(e.snapshot_ids_for_test().is_empty(), "{what}: 사본을 뜨지 않는다");
        all_back(&mut e, &o, &what);
    }
}

/// 이어 세는 뒤 구역의 번호도 당겨진다. 구역마다 새로 세면 그대로다.
#[test]
fn numbers_of_the_next_section_are_pulled() {
    for (hwpx, kind) in EVERY {
        for (how, second, then) in [(FootnoteNumbering::Continue, [3, 4], [2, 3]), (FootnoteNumbering::RestartSection, [1, 2], [1, 2])] {
            let what = format!("hwpx={hwpx} {kind:?} {how:?}");
            let mut core = DocumentCore::from_bytes(&edit_fixture(EditFixture::TwoSections)).expect("열기");
            core.split_paragraph_native(0, 0, 3, None).expect("문단 하나 더");
            for (s, p, text) in [(0, 0, "하나"), (0, 1, "둘"), (1, 0, "셋"), (1, 1, "넷")] {
                note(&mut core, kind, s, p, text);
            }
            numbered(&mut core, kind, 1, how, &second);
            let o = export(core, hwpx);
            let mut e = open(&o);
            cuts(&mut e, &[cut(body(0, 3), body(2, 1))], &[(1, "하나"), (then[0], "셋"), (then[1], "넷")], &what);
            all_back(&mut e, &o, &what);
            // 앞 구역이 그대로여도 뒤 구역을 고칠 수 있다.
            run(&mut e, &[insert(at(1, 0, 0), "가")]);
            save(&mut e, &what);
            all_back(&mut e, &o, &what);
        }
    }
}

/// 앞 구역의 번호를 우리가 세지 못해도(캡션에 주가 있거나 받은 번호가 다르다) 뒤 구역의 주는 넣고 지울 수 있다. 그 뒤에는 저장이 뒤 구역의
/// 번호가 앞 구역의 마지막 번호에 이어지기를 요구하므로, 마지막 번호를 바꾸는 지우기를 거절한다. 나머지는 전처럼 지우고 저장된다.
#[test]
fn a_cut_that_moves_the_last_number_before_a_recounted_section_is_refused() {
    for (hwpx, kind) in EVERY {
        for caption in [true, false] {
            for how in [FootnoteNumbering::Continue, FootnoteNumbering::RestartSection] {
                // 번호가 rhwp의 셈과 다른 hwp의 주는 잠긴다.
                let restarts = how == FootnoteNumbering::RestartSection;
                if !hwpx && !caption {
                    continue;
                }
                let what = format!("hwpx={hwpx} {kind:?} 캡션={caption} {how:?}");
                let (o, p) = uncounted_before(hwpx, kind, caption, how);
                let last = [cut(body(p + 1, 1), body(p + 3, 1))];
                let earlier = [cut(body(p - 1, 0), body(p + 1, 1))];
                let mut e = open(&o);
                run(&mut e, &last);
                save(&mut e, &format!("{what}: 뒤 구역을 고치지 않음"));
                all_back(&mut e, &o, &what);

                let cuts = (hwpx || !restarts).then(|| cut(at(1, 0, 1), at(1, 2, 1)));
                let makes = (kind == NoteKind::Foot).then(|| make(kind, at(1, 0, 0)));
                for way in cuts.into_iter().chain(makes) {
                    let mut e = open(&o);
                    run(&mut e, &[way]);
                    assert!(e.journal().renoted(1, kind), "{what}: 뒤 구역을 다시 셈");
                    let (was, seen, saved) = (list(e.core_for_test()), screen(&mut e), save(&mut e, &what));
                    if restarts {
                        run(&mut e, &last);
                        save(&mut e, &format!("{what}: 구역마다 새로 셈"));
                    } else {
                        let refused = e.apply(&last, 0).expect_err(&what);
                        assert_eq!(refused.code, ErrorCode::SideEffectLocked, "{what}");
                        assert_eq!(list(e.core_for_test()), was, "{what}: 번호");
                        assert!(screen(&mut e) == seen, "{what}: 그림");
                        assert!(save(&mut e, &what) == saved, "{what}: 저장본");
                        run(&mut e, &earlier);
                        save(&mut e, &format!("{what}: 마지막이 아닌 것"));
                    }
                    all_back(&mut e, &o, &what);
                }

                // 앞 구역의 본문에서 먼저 지우면 뒤 구역은 남은 마지막 번호에서 이어 센다. 캡션의 것만 남아도 그렇다.
                if kind == NoteKind::Foot && !restarts {
                    let mut e = open(&o);
                    run(&mut e, &[cut(body(p - 1, 0), body(p + 3, 1))]);
                    run(&mut e, &[make(kind, at(1, 0, 0))]);
                    save(&mut e, &format!("{what}: 앞 구역을 먼저 지움"));
                    all_back(&mut e, &o, &what);
                }
            }
        }
    }
}

/// 구역 둘. 첫 구역은 우리가 번호를 세지 못한다: `caption`이면 표 캡션에 주 1이 있고 본문에 2, 3이 있으며, 아니면 받은 번호가 1, 5다. 둘째
/// 구역의 주 둘은 `how`대로 이어지거나 1부터다. 첫 구역의 본문 주는 돌려준 문단과 그 둘 뒤에, 둘째 구역의 주는 문단 1과 2에 있다.
fn uncounted_before(hwpx: bool, kind: NoteKind, caption: bool, how: FootnoteNumbering) -> (Vec<u8>, u32) {
    let mut core = DocumentCore::from_bytes(&edit_fixture(EditFixture::TwoSections)).expect("열기");
    let split = |core: &mut DocumentCore, s, p, at| drop(core.split_paragraph_native(s, p, at, None).expect("나누기"));
    split(&mut core, 0, 0, 3);
    split(&mut core, 1, 0, 3);
    let mut p = 1;
    if caption {
        split(&mut core, 0, 1, 0);
        core.create_table_native(0, 1, 0, 1, 1).expect("표 만들기");
        p = 3;
        // 주를 단 문단을 떼어 캡션으로 쓴다.
        split(&mut core, 0, p, 3);
        note(&mut core, kind, 0, p, "캡션");
        let host = core.document_mut().sections[0].paragraphs.remove(p);
        let table = core.document_mut().sections[0].paragraphs[1].controls.iter_mut().find_map(|c| match c {
            Control::Table(t) => Some(t),
            _ => None,
        });
        table.expect("표").caption = Some(Caption { paragraphs: vec![host], ..Default::default() });
    }
    split(&mut core, 0, p + 1, 3);
    split(&mut core, 0, p + 2, 3);
    for (s, p, text) in [(0, p, "하나"), (0, p + 2, "둘"), (1, 1, "셋"), (1, 2, "넷")] {
        note(&mut core, kind, s, p, text);
    }
    let (first, last) = if caption { ([2, 3], 3) } else { ([1, 5], 5) };
    numbered(&mut core, kind, 0, FootnoteNumbering::Continue, &first);
    numbered(&mut core, kind, 1, how, &if how == FootnoteNumbering::Continue { [last + 1, last + 2] } else { [1, 2] });
    (export(core, hwpx), p as u32)
}

/// 쪽마다 새로 세는 각주: 지운 쪽의 번호만 이어진다.
#[test]
fn numbers_of_one_page_close_up() {
    for hwpx in [false, true] {
        for first in [false, true] {
            let what = format!("hwpx={hwpx} 넣고={first}");
            let mut core = DocumentCore::from_bytes(&edit_fixture(EditFixture::Plain { pages: 2 })).expect("열기");
            for (p, text) in [(2, "하나"), (4, "둘"), (6, "셋"), (12, "넷"), (14, "다섯")] {
                note(&mut core, NoteKind::Foot, 0, p, text);
            }
            numbered(&mut core, NoteKind::Foot, 0, FootnoteNumbering::RestartPage, &[1, 2, 3, 1, 2]);
            let o = export(core, hwpx);
            let mut e = open(&o);
            let mut want = vec![(1, "하나"), (2, "셋"), (1, "넷"), (2, "다섯")];
            if first {
                run(&mut e, &[make(NoteKind::Foot, body(0, 1))]);
                want = vec![(1, ""), (2, "하나"), (3, "셋"), (1, "넷"), (2, "다섯")];
            }
            cuts(&mut e, &[middle()], &want, &what);
            all_back(&mut e, &o, &what);
        }
    }
}

// ---- 표와 글상자 ----

fn table() -> TableRef {
    TableRef { section: 0, para: 1, cell: vec![], control: 0 }
}

/// 칸 `c`의 문단을 앞뒤로 나누어 각주가 든 문단을 가운데에 두고 걸쳐 지운다.
fn around(c: u32) -> Vec<EditCmd> {
    around_at(|para, offset| cell(c, para, offset))
}

/// 칸 0 안쪽 표의 첫 칸(각주 2)에서 `around`와 같이.
fn around_inner() -> Vec<EditCmd> {
    around_at(|para, offset| {
        let mut at = cell(0, 1, offset);
        at.cell.push(CellStep { control: 0, cell: 0, para });
        at
    })
}

fn around_at(at: impl Fn(u32, u32) -> TextPos) -> Vec<EditCmd> {
    vec![EditCmd::SplitParagraph { at: at(0, 0) }, EditCmd::SplitParagraph { at: at(1, 2) }, cut(at(0, 0), at(2, 0))]
}

/// 칸의 문단, 줄, 칸, 표를 지우거나 칸을 합쳐도 번호가 이어진다. 각주는 앞 1, 안쪽 표 2, 둘째 칸 3, 넷째 칸 4, 뒤 5다.
#[test]
fn numbers_close_up_around_a_table() {
    let long = "주 첫째/주 둘째/주 셋째";
    let row = |top, bottom| EditCmd::TableDeleteRows { table: table(), top, bottom };
    let left = CellRange { top: 0, left: 0, bottom: 1, right: 0 };
    let cases: [Case; 7] = [
        ("앞 칸의 문단", around(1), vec![(1, "앞 각주"), (2, "안 각주"), (3, long), (4, "뒤 각주")]),
        ("뒤 칸의 문단", around(3), vec![(1, "앞 각주"), (2, "안 각주"), (3, "둘째 칸 각주"), (4, "뒤 각주")]),
        ("첫 줄", vec![row(0, 0)], vec![(1, "앞 각주"), (2, long), (3, "뒤 각주")]),
        ("둘째 칸", vec![EditCmd::TableDeleteCols { table: table(), left: 1, right: 1 }], vec![(1, "앞 각주"), (2, "안 각주"), (3, "뒤 각주")]),
        ("표", vec![EditCmd::TableDelete { table: table() }], vec![(1, "앞 각주"), (2, "뒤 각주")]),
        ("표를 걸친 본문", vec![cut(body(0, 2), body(2, 1))], vec![(1, "앞 각주"), (2, "뒤 각주")]),
        // 셋째 칸에 새로 단 각주 4가 첫 칸으로 옮겨 가 둘째 칸의 3보다 앞에 온다.
        ("칸 합치기", vec![EditCmd::TableMerge { table: table(), range: left }], vec![(1, "앞 각주"), (2, "안 각주"), (3, ""), (4, "둘째 칸 각주"), (5, long), (6, "뒤 각주")]),
    ];
    for hwpx in [false, true] {
        // 본문에 뜬 표, 글자처럼 놓인 표, 안쪽만 열린 표(칸의 글만 고칠 수 있다).
        let tables = [("뜬", cell_note_fixture(hwpx, false)), ("글자처럼", inline_table(&cell_note_fixture(hwpx, false), hwpx)), ("안쪽만", cell_note_fixture(hwpx, true))];
        for (kind, o) in &tables {
            for first in [false, true] {
                for (name, cmds, want) in cases.iter().take(if *kind == "안쪽만" { 2 } else { 7 }) {
                    let what = format!("hwpx={hwpx} {kind} 넣고={first} {name}");
                    let mut e = open(o);
                    let mut want = want.clone();
                    if *name == "칸 합치기" {
                        run(&mut e, &[make(NoteKind::Foot, cell(2, 0, 1))]);
                    }
                    if first {
                        run(&mut e, &[make(NoteKind::Foot, body(0, 0))]);
                        want.iter_mut().for_each(|w| w.0 += 1);
                        want.insert(0, (1, ""));
                    }
                    cuts(&mut e, cmds, &want, &what);
                    all_back(&mut e, o, &what);
                }
            }
        }
    }
}

/// 각주가 든 표를 뒤 문단 아래로 옮기거나 앞으로 올리면 번호가 놓인 차례를 따른다. 번호를 다시 매긴 적이 있어도 저장된다.
#[test]
fn numbers_follow_a_moved_table() {
    let long = "주 첫째/주 둘째/주 셋째";
    let to = |para, after| vec![EditCmd::TableMove { table: table(), para, after }];
    let cases: [Case; 2] = [
        ("아래로", to(2, true), vec![(1, "앞 각주"), (2, "뒤 각주"), (3, "안 각주"), (4, "둘째 칸 각주"), (5, long)]),
        ("위로", to(0, false), vec![(1, "안 각주"), (2, "둘째 칸 각주"), (3, long), (4, "앞 각주"), (5, "뒤 각주")]),
    ];
    for hwpx in [false, true] {
        let received = cell_note_fixture(hwpx, false);
        for (kind, o) in [("뜬", received.clone()), ("글자처럼", inline_table(&received, hwpx))] {
            for first in [false, true] {
                for (name, cmds, want) in &cases {
                    let what = format!("hwpx={hwpx} {kind} 넣고={first} {name}");
                    let mut e = open(&o);
                    let mut want = want.clone();
                    if first {
                        // 뒤 문단에 새로 단 각주가 번호를 다시 매기게 한다.
                        run(&mut e, &[make(NoteKind::Foot, body(2, 0))]);
                        let back = want.iter().position(|w| w.1 == "뒤 각주").expect("뒤 각주");
                        want.insert(back, (back as u16 + 1, ""));
                        want[back + 1..].iter_mut().for_each(|w| w.0 += 1);
                    }
                    cuts(&mut e, cmds, &want, &what);
                    all_back(&mut e, &o, &what);
                }
            }
        }
    }
}

/// 안쪽만 열린 표에서 앞 칸의 주를 지우면 같은 표의 뒤 번호가 당겨진다. 그 번호를 저장이 받을 수 없으면(rhwp가 다르게 쓰는 각주, 칸의
/// 미주) 저장이 막히기 전에 그 지우기를 거절한다. 뒤에 그런 것이 없으면 지운다.
#[test]
fn a_cut_whose_numbers_cannot_be_saved_is_refused() {
    let long = "주 첫째/주 둘째/주 셋째";
    let last = [(1, "앞 각주"), (2, "안 각주"), (3, "둘째 칸 각주"), (4, "뒤 각주")];
    for hwpx in [false, true] {
        for (name, o, front) in [
            ("다르게 쓰는 각주", odd_cell_note_fixture(hwpx, false), around_inner()),
            ("칸의 미주", cell_endnote_fixture(hwpx, true), around(1)),
        ] {
            let what = format!("hwpx={hwpx} {name}");
            let mut e = open(&o);
            // 칸에 달린 미주의 문단은 한 번 고치고 나면 되돌려도 rhwp가 0.7px 다르게 놓는다(글자 하나도 그렇다). 그 뒤의 그림과 견준다.
            run(&mut e, &[insert(cell(1, 0, 0), "가")]);
            e.undo(0).expect("되돌리기").expect("되돌릴 것");
            let seen = screen(&mut e);
            let refused = e.apply(&front, 0).expect_err(&what);
            assert_eq!(refused.code, ErrorCode::SideEffectLocked, "{what}");
            assert_eq!(numbers(&e), [1, 2, 3, 4, 5], "{what}: 번호");
            assert!(screen(&mut e) == seen, "{what}: 그림");
            assert!(save(&mut e, &what) == o, "{what}: 받은 바이트");
            assert!(e.snapshot_ids_for_test().is_empty(), "{what}: 사본");
            assert!(e.undo(0).expect("되돌리기").is_none(), "{what}: 기록");
            // 그 표의 마지막 주를 지우는 것은 표의 다른 번호를 바꾸지 않는다.
            run(&mut e, &around(3));
            assert_eq!(list(e.core_for_test()), named(&last), "{what}: 뒤 칸");
            save(&mut e, &format!("{what} 뒤 칸"));
            all_back(&mut e, &o, &what);
        }
        // 뒤의 각주가 달린 문단만 rhwp가 다르게 쓰는 것이면 번호를 심을 수 있다.
        let what = format!("hwpx={hwpx} 다르게 쓰는 칸");
        let o = odd_cell_note_fixture(hwpx, true);
        let mut e = open(&o);
        cuts(&mut e, &around(1), &[(1, "앞 각주"), (2, "안 각주"), (3, long), (4, "뒤 각주")], &what);
        all_back(&mut e, &o, &what);
    }
}

/// 저장될 표 높이를 화면에 옮겨 둔 문서(용지 폭을 바꾸고 칸의 줄을 늘렸다, `page_fit.rs`)에서 거절해도 표 높이와 그림이 그대로이고 바로
/// 저장된다.
#[test]
fn a_refused_cut_keeps_the_table_heights() {
    for hwpx in [false, true] {
        let what = format!("hwpx={hwpx}");
        let o = odd_cell_note_fixture(hwpx, false);
        let mut e = open(&o);
        let PageSetup { section, width, height, landscape, mut margins, .. } = e.page_setup(0).expect("용지");
        margins.left += 5668;
        margins.right += 5668;
        run(&mut e, &[EditCmd::SetPage { section, width, height, landscape, margins }]);
        let short = heights(e.core_for_test());
        run(&mut e, &[insert(cell(0, 0, 0), &"칸의 줄을 늘린다 ".repeat(24))]);
        let (seen, high, saved) = (screen(&mut e), heights(e.core_for_test()), save(&mut e, &what));
        assert_ne!(high, short, "{what}: 표가 커진다");
        let refused = e.apply(&around_inner(), 0).expect_err(&what);
        assert_eq!(refused.code, ErrorCode::SideEffectLocked, "{what}");
        assert_eq!(heights(e.core_for_test()), high, "{what}: 표 높이");
        assert!(screen(&mut e) == seen, "{what}: 그림");
        assert!(save(&mut e, &what) == saved, "{what}: 저장본");
        // 이어서 고치고 되돌려도 같다.
        run(&mut e, &[insert(cell(2, 0, 0), "가")]);
        e.undo(0).expect("되돌리기").expect("되돌릴 것");
        assert_eq!(heights(e.core_for_test()), high, "{what}: 이어 고친 뒤 표 높이");
        assert!(save(&mut e, &what) == saved, "{what}: 이어 고친 뒤 저장본");
        all_back(&mut e, &o, &what);
    }
}

/// 문단 1의 표와 그 칸들, 안쪽 표까지의 높이(문서 차례).
fn heights(core: &DocumentCore) -> Vec<u32> {
    fn walk(p: &Paragraph, out: &mut Vec<u32>) {
        for c in &p.controls {
            let Control::Table(t) = c else { continue };
            out.push(t.common.height);
            for c in &t.cells {
                out.push(c.height);
                c.paragraphs.iter().for_each(|p| walk(p, out));
            }
        }
    }
    let mut out = Vec::new();
    walk(&core.document().sections[0].paragraphs[1], &mut out);
    out
}

/// 안쪽만 열린 표에서 뒤 칸의 주를 지우면 그 표의 번호 칸 수가 받은 것과 달라, 표 앞에 주를 넣거나 지워 남은 번호가 바뀌면 저장이 받을 수 없다.
/// 그 넣기와 지우기를 거절한다. 칸을 고치지 않았으면 전처럼 하고, 저장을 해 보지도 않는다.
#[test]
fn a_change_before_an_edited_table_is_refused_when_its_numbers_cannot_be_saved() {
    // 앞의 주가 든 문단을 앞뒤로 나누어 둔다. 표는 문단 3이 된다.
    let split = [EditCmd::SplitParagraph { at: body(0, 0) }, EditCmd::SplitParagraph { at: body(1, 2) }];
    for hwpx in [false, true] {
        for (name, kind, o) in [
            ("다르게 쓰는 각주", NoteKind::Foot, odd_cell_note_fixture(hwpx, false)),
            ("칸의 미주", NoteKind::End, cell_endnote_fixture(hwpx, true)),
        ] {
            let drop = drop_note(&open(&o), kind, 0);
            for (how, first, cmd) in [("넣기", &[][..], make(kind, body(0, 0))), ("지우기", &[], drop), ("걸쳐 지우기", &split, cut(body(0, 0), body(2, 0)))] {
                let what = format!("hwpx={hwpx} {name} {how}");
                let mut e = open(&o);
                run_all(&mut e, first);
                let checks = e.side_effect_stats_for_test().0;
                run(&mut e, std::slice::from_ref(&cmd));
                assert_eq!(e.side_effect_stats_for_test().0, checks, "{what}: 저장해 보지 않음");
                round_trip(&mut e, &what);
                all_back(&mut e, &o, &what);

                let mut e = open(&o);
                run(&mut e, &around(3));
                run_all(&mut e, first);
                let (was, seen, saved) = (list(e.core_for_test()), screen(&mut e), save(&mut e, &what));
                let refused = e.apply(&[cmd], 0).expect_err(&what);
                assert_eq!(refused.code, ErrorCode::SideEffectLocked, "{what}");
                assert_eq!(list(e.core_for_test()), was, "{what}: 번호");
                assert!(screen(&mut e) == seen, "{what}: 그림");
                assert!(save(&mut e, &what) == saved, "{what}: 저장본");
                all_back(&mut e, &o, &what);
            }
        }
        // 고친 칸의 번호를 저장이 받을 수 있으면 넣는다.
        let what = format!("hwpx={hwpx} 받을 수 있는 각주");
        let o = cell_note_fixture(hwpx, true);
        let mut e = open(&o);
        run(&mut e, &around(3));
        run(&mut e, &[make(NoteKind::Foot, body(0, 0))]);
        assert_eq!(numbers(&e), [1, 2, 3, 4, 5], "{what}");
        round_trip(&mut e, &what);
        all_back(&mut e, &o, &what);
    }
}

/// 줄과 칸을 넣거나 칸을 나누거나 서식까지 붙여도 각주가 늘지 않는다. 번호도 그대로다.
#[test]
fn copies_carry_no_note() {
    let at = |row, col| CellAt { row, col };
    for hwpx in [false, true] {
        let o = cell_note_fixture(hwpx, false);
        let mut e = open(&o);
        let (rich, ..) = e.copy_rich(&body(0, 0), &body(0, 3)).expect("복사").expect("복사할 것");
        let cases = [
            ("줄 넣기", EditCmd::TableInsertRow { table: table(), row: 0, below: true }),
            ("칸 넣기", EditCmd::TableInsertCol { table: table(), col: 1, right: false }),
            ("칸 나누기", EditCmd::TableSplit { table: table(), at: at(0, 1), into: Some([2, 2]) }),
            ("붙이기", EditCmd::PasteRich { at: body(2, 1), after: None, clip: 0, rich: Some(rich) }),
        ];
        for (name, cmd) in cases {
            let what = format!("hwpx={hwpx} {name}");
            let mut e = open(&o);
            let was = list(e.core_for_test());
            run(&mut e, &[cmd]);
            assert_eq!(list(e.core_for_test()), was, "{what}");
            assert!(!e.journal().renoted(0, NoteKind::Foot), "{what}");
            save(&mut e, &what);
            all_back(&mut e, &o, &what);
        }
    }
}

/// 글상자에 달린 각주는 그 글상자가 든 문단과 함께 사라진다.
#[test]
fn numbers_close_up_behind_a_deleted_text_box() {
    for hwpx in [false, true] {
        let what = format!("hwpx={hwpx}");
        let o = three_with(hwpx, NoteKind::Foot, |core| {
            core.create_shape_control_native(0, 4, 0, 12_000, 4000, 0, 6000, false, "InFrontOfText", "textbox", false, false, &[]).expect("글상자");
            let p = &mut core.document_mut().sections[0].paragraphs[4];
            let mut boxed = p.controls.iter().find(|c| matches!(c, Control::Footnote(_))).expect("각주").clone();
            let (_, paras) = note_of(&mut boxed, NoteKind::Foot).expect("각주");
            let end = paras[0].text.chars().count();
            paras[0].insert_text_at(end, " 상자");
            let s = p.controls.iter_mut().find_map(|c| if let Control::Shape(s) = c { Some(s) } else { None }).expect("글상자");
            let text = &mut s.drawing_mut().and_then(|d| d.text_box.as_mut()).expect("글상자 글").paragraphs[0];
            text.insert_text_at(0, "상자");
            text.controls.insert(0, boxed);
            text.ctrl_data_records.insert(0, None);
            text.char_count += 8;
            text.control_mask |= 1 << 0x11;
            text.char_offsets = vec![0, 9];
            written(core, NoteKind::Foot, &[1, 2, 3, 4]);
        });
        let mut e = open(&o);
        assert_eq!(numbers(&e), [1, 2, 3, 4], "{what}");
        cuts(&mut e, &[middle()], &[(1, "앞"), (2, "뒤")], &what);
        all_back(&mut e, &o, &what);
    }
}

// ---- 여러 명령이 든 요청 ----

/// 고른 글 위에 치고 조합하고 붙이는 것, 여러 문단을 한 번에 바꾸는 것(AI). 번호는 끝에 한 번 세고, 되돌리기는 요청 하나에 하나다.
#[test]
fn requests_with_several_commands_count_once() {
    for (hwpx, kind) in EVERY {
        let o = three(hwpx, kind);
        let mut e = open(&o);
        let (rich, ..) = e.copy_rich(&body(0, 0), &body(1, 2)).expect("복사").expect("복사할 것");
        let paste = EditCmd::PasteRich { at: body(3, 1), after: None, clip: 0, rich: Some(rich) };
        let swap = |p: u32| {
            let text: String = e.core_for_test().document().sections[0].paragraphs[p as usize].text.chars().take(2).collect();
            EditCmd::ReplaceRange { start: body(p, 0), end: body(p, 2), text: "바꾼".into(), expect: text }
        };
        // 아래에서 위로 고친다: 뒤 문단을 바꾸고, 뒤 주가 든 문단을 지우고, 앞 주가 든 문단을 지우고, 맨 앞을 바꾼다.
        let many = vec![swap(8), cut(body(5, 1), body(7, 1)), insert(body(5, 1), "새 글"), cut(body(1, 1), body(3, 1)), swap(0)];
        let two = vec![(1, "앞"), (2, "뒤")];
        let cases: [Case; 4] = [
            ("치기", vec![middle(), insert(body(3, 1), "친 글")], two.clone()),
            ("고른 글만 지우기", vec![middle(), insert(body(3, 1), "")], two.clone()),
            ("붙이기", vec![middle(), paste], two),
            ("여러 곳", many, vec![(1, "가운데")]),
        ];
        for (name, cmds, want) in cases {
            let what = format!("hwpx={hwpx} {kind:?} {name}");
            let mut e = open(&o);
            cuts(&mut e, &cmds, &want, &what);
            assert_eq!(e.snapshot_ids_for_test().len(), 1, "{what}: 사본은 하나");
            if name == "치기" {
                // 이어 친 글은 따로 되돌린다.
                e.apply(&[insert(body(3, 4), "더")], 10).expect("이어 치기");
                e.undo(0).expect("되돌리기").expect("되돌릴 것");
                assert_eq!(list(e.core_for_test()), named(&want), "{what}: 이어 친 글만 되돌림");
            }
            if name == "고른 글만 지우기" {
                for text in ["ㅎ", "하", "한"] {
                    e.compose(&body(3, 1), text).expect("조합");
                }
                e.compose(&body(3, 1), "").expect("조합 지움");
                run(&mut e, &[insert(body(3, 1), "한")]);
                assert_eq!(list(e.core_for_test()), named(&want), "{what}: 조합한 뒤");
                round_trip(&mut e, &what);
            }
            all_back(&mut e, &o, &what);
        }
    }
}

/// 요청이 가운데에서 실패하면 문서와 번호가 하기 전 그대로다.
#[test]
fn a_failed_request_leaves_the_numbers() {
    for (hwpx, kind) in EVERY {
        let what = format!("hwpx={hwpx} {kind:?}");
        let o = three(hwpx, kind);
        let mut e = open(&o);
        e.fail_after_for_test(1);
        assert!(e.apply(&[middle(), insert(body(3, 1), "친 글")], 0).is_err(), "{what}");
        assert_eq!(numbers(&e), [1, 2, 3], "{what}");
        assert!(save(&mut e, &what) == o, "{what}");
        assert!(e.snapshot_ids_for_test().is_empty(), "{what}");
    }
}

/// 주가 없어지지 않는 고침은 전과 같다: 사본을 뜨지 않고 번호를 다시 매긴 것으로 적지도 않는다.
#[test]
fn edits_that_keep_every_note_stay_light() {
    for (hwpx, kind) in EVERY {
        let o = three(hwpx, kind);
        let cases: [(&str, Vec<EditCmd>); 7] = [
            ("주 없는 문단", vec![cut(body(7, 1), body(9, 1))]),
            ("주가 달린 문단까지", vec![cut(body(3, 1), body(4, 1))]),
            ("번호를 걸친 글", vec![cut(body(4, 1), body(4, 3))]),
            ("번호 앞 글자", vec![cut(body(4, 1), body(4, 2))]),
            ("잇기", vec![EditCmd::JoinWithPrevious { at: body(4, 0) }]),
            ("나누기", vec![EditCmd::SplitParagraph { at: body(4, 2) }]),
            ("치기", vec![insert(body(4, 2), "글")]),
        ];
        for (name, cmds) in cases {
            let what = format!("hwpx={hwpx} {kind:?} {name}");
            let mut e = open(&o);
            run(&mut e, &cmds);
            assert_eq!(numbers(&e), [1, 2, 3], "{what}");
            assert!(e.last_applied_for_test().iter().all(|a| a.undo != UndoView::Snapshot), "{what}");
            assert!(!e.journal().renoted(0, kind), "{what}");
            save(&mut e, &what);
            all_back(&mut e, &o, &what);
        }
    }
}
