//! 두 번째 바퀴 N6 ②: 각주 넣기·지우기와 번호 뒤에 이어 쓰기, 뒤 번호만 바꾸는 저장 규칙.
//! `cargo test -p bitgeul-core --all-features --test note_make`
//!
//! 저장은 제품과 같은 길이다(내보내기 → 병합 → 단위 검사 → 검증). 화면은 저장본을 막 연 화면과 그림째 견준다.
//! 각주 안의 글 고치기는 `tests/zone_note.rs`에, 표 칸의 각주는 `tests/cell_note.rs`에 있다. 표본은 `zone_measure`의 `note_makes`가 잰다.
#![cfg(feature = "testkit")]

use std::io::Cursor;

use bitgeul_core::blank::blank_bytes;
use bitgeul_core::engine::{DocEngine, EngineError};
use bitgeul_core::protocol::{CellStep, DocFormat, EditCmd, EditResult, ErrorCode, Motion, NoNote, Placement, TextPos};
use bitgeul_core::testkit::{edit_fixture, lock_paras, png_bytes, zone_fixture, EditFixture, ZoneSpot};
use rhwp::model::control::Control;
use rhwp::model::footnote::{FootnoteNumbering, FootnoteShape};
use rhwp::model::paragraph::Paragraph;
use rhwp::DocumentCore;

const FORMATS: [bool; 2] = [false, true];
const TAGS: &str = "/RhwpLineSegTags";
/// `three`에서 각주가 달린 본문 문단.
const HOSTS: [u32; 3] = [2, 4, 6];

// ---- 시험 문서 ----

fn para(core: &DocumentCore, s: usize, p: u32) -> &Paragraph {
    &core.document().sections[s].paragraphs[p as usize]
}

/// 문단 `p`의 첫 각주의 컨트롤 순번.
fn first(core: &DocumentCore, s: usize, p: u32) -> u32 {
    para(core, s, p).controls.iter().position(|c| matches!(c, Control::Footnote(_))).expect("각주") as u32
}

/// 본문 문단 `p`의 글자 `at`에 글이 `text`인 각주를 단다.
fn note(core: &mut DocumentCore, s: usize, p: u32, at: usize, text: &str) {
    core.insert_footnote_native(s, p as usize, at).expect("각주 넣기");
    let c = first(core, s, p) as usize;
    core.insert_text_in_footnote_native(s, p as usize, c, 0, 2, text).expect("글");
}

/// 내보낸다. 각주의 줄 배치를 rhwp 계산과 다르게 바꾸고 rhwp의 줄 배치 표지를 빼, 한/글이 쓴 문서처럼 만든다.
fn export(mut core: DocumentCore, hwpx: bool) -> Vec<u8> {
    for sec in &mut core.document_mut().sections {
        sec.raw_stream = None;
        for c in sec.paragraphs.iter_mut().flat_map(|p| &mut p.controls) {
            let Control::Footnote(n) = c else { continue };
            for l in n.paragraphs.iter_mut().flat_map(|p| &mut p.line_segs) {
                l.line_height += 100;
                l.text_height += 100;
                l.tag &= !(1u32 << 31);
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

fn plain(pages: u32) -> DocumentCore {
    DocumentCore::from_bytes(&edit_fixture(EditFixture::Plain { pages })).expect("열기")
}

/// 세 문단(`HOSTS`)의 글자 2에 각주가 하나씩 있다.
fn three_with(hwpx: bool, f: impl FnOnce(&mut DocumentCore)) -> Vec<u8> {
    let mut core = plain(3);
    for (p, text) in HOSTS.into_iter().zip(["앞 각주", "가운데 각주", "뒤 각주"]) {
        note(&mut core, 0, p, 2, text);
    }
    f(&mut core);
    export(core, hwpx)
}

/// 구역 `s`의 각주 모양을 바꾼다(구역 정의 컨트롤에 든 사본까지).
fn shape_of(core: &mut DocumentCore, s: usize, f: impl Fn(&mut FootnoteShape)) {
    let set = |x: &mut FootnoteShape| {
        f(x);
        x.attr = x.encode_attr();
    };
    let sec = &mut core.document_mut().sections[s];
    set(&mut sec.section_def.footnote_shape);
    for c in sec.paragraphs.iter_mut().flat_map(|p| &mut p.controls) {
        if let Control::SectionDef(d) = c {
            set(&mut d.footnote_shape);
        }
    }
}

/// 구역 `s`의 본문 각주마다 차례로 번호를 적는다(안의 번호 필드까지).
fn number(core: &mut DocumentCore, s: usize, numbers: impl IntoIterator<Item = u16>) {
    let mut numbers = numbers.into_iter();
    for c in core.document_mut().sections[s].paragraphs.iter_mut().flat_map(|p| &mut p.controls) {
        let Control::Footnote(f) = c else { continue };
        f.number = numbers.next().expect("번호");
        for c in f.paragraphs.iter_mut().flat_map(|p| &mut p.controls) {
            if let Control::AutoNumber(a) = c {
                (a.number, a.assigned_number) = (f.number, f.number);
            }
        }
    }
}

fn three(hwpx: bool) -> Vec<u8> {
    three_with(hwpx, |_| {})
}

// ---- 도우미 ----

fn open(o: &[u8]) -> DocEngine {
    DocEngine::open(o).expect("열기")
}

fn body(para: u32, offset: u32) -> TextPos {
    TextPos { section: 0, para, offset, cell: vec![] }
}

fn in_note(at: &TextPos, control: u32, offset: u32) -> TextPos {
    TextPos { offset, cell: vec![CellStep { control, cell: 0, para: 0 }], ..at.clone() }
}

fn insert(at: TextPos, text: &str) -> EditCmd {
    EditCmd::InsertText { at, text: text.into() }
}

fn after(at: TextPos, control: u32, text: &str) -> EditCmd {
    EditCmd::InsertTextAfter { at, control, text: text.into() }
}

fn make(at: TextPos) -> EditCmd {
    EditCmd::MakeNote { at, after: None }
}

fn drop_note(at: TextPos, control: Option<u32>) -> EditCmd {
    EditCmd::DropNote { at, control }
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

/// 본문 문단의 각주들: (구역, 문단, 글 자리, 번호, 각주의 글).
fn notes(core: &DocumentCore) -> Vec<(usize, usize, usize, u16, String)> {
    let mut out = Vec::new();
    for (s, sec) in core.document().sections.iter().enumerate() {
        for (i, p) in sec.paragraphs.iter().enumerate() {
            for (c, at) in p.controls.iter().zip(p.control_text_positions()) {
                let Control::Footnote(n) = c else { continue };
                out.push((s, i, at, n.number, n.paragraphs.iter().map(|p| p.text.trim_start()).collect::<Vec<_>>().join("/")));
            }
        }
    }
    out
}

/// 각주의 번호와 글.
fn list(e: &DocEngine) -> Vec<(u16, String)> {
    notes(e.core_for_test()).into_iter().map(|n| (n.3, n.4)).collect()
}

fn named(want: &[(u16, &str)]) -> Vec<(u16, String)> {
    want.iter().map(|(n, t)| (*n, t.to_string())).collect()
}

/// 저장하고 다시 연 문서가 고친 문서와 글·각주·그림이 같은가. 저장본을 돌려준다.
fn round_trip(e: &mut DocEngine, what: &str) -> Vec<u8> {
    let saved = save(e);
    let back = open(&saved);
    assert_eq!(notes(back.core_for_test()), notes(e.core_for_test()), "{what}: 저장본의 각주");
    assert_eq!(screen(&back), screen(e), "{what}: 저장본의 그림");
    saved
}

// ---- 넣기 ----

/// 각주의 (번호, 글) 열.
type Numbered = &'static [(u16, &'static str)];

#[test]
fn a_note_goes_in_front_between_and_behind() {
    for hwpx in FORMATS {
        let o = three(hwpx);
        let cases: [(&str, TextPos, Numbered); 5] = [
            ("첫 각주 앞", body(0, 1), &[(1, "새"), (2, "앞 각주"), (3, "가운데 각주"), (4, "뒤 각주")]),
            ("같은 문단의 앞", body(2, 1), &[(1, "새"), (2, "앞 각주"), (3, "가운데 각주"), (4, "뒤 각주")]),
            ("가운데", body(3, 0), &[(1, "앞 각주"), (2, "새"), (3, "가운데 각주"), (4, "뒤 각주")]),
            ("같은 문단의 뒤", body(4, 3), &[(1, "앞 각주"), (2, "가운데 각주"), (3, "새"), (4, "뒤 각주")]),
            ("마지막 각주 뒤", body(8, 2), &[(1, "앞 각주"), (2, "가운데 각주"), (3, "뒤 각주"), (4, "새")]),
        ];
        for (what, at, want) in cases {
            let what = format!("hwpx={hwpx} {what}");
            let mut e = open(&o);
            let (seen, was) = (screen(&e), list(&e));
            let r = run(&mut e, make(at.clone()));
            assert_eq!((r.caret.pos.para, r.caret.pos.offset, r.caret.pos.cell.len()), (at.para, 2, 1), "{what}: 커서는 각주 안");
            assert!(r.caret.rect.is_some(), "{what}: 커서 네모");
            let r = run(&mut e, insert(r.caret.pos, "새"));
            assert_eq!(list(&e), named(want), "{what}");
            round_trip(&mut e, &what);
            assert_eq!(r.caret.pos.offset, 3, "{what}");
            // 글과 넣기는 따로 되돌린다. 두 번이면 처음 바이트다.
            undo(&mut e);
            let r = undo(&mut e);
            assert_eq!((r.caret.pos, r.caret.after), (at, None), "{what}: 되돌린 커서");
            assert_eq!(list(&e), was, "{what}: 되돌린 번호");
            assert_eq!(screen(&e), seen, "{what}: 되돌린 그림");
            assert_eq!(save(&mut e), o, "{what}: 되돌리면 처음 바이트");
            redo(&mut e);
            redo(&mut e);
            assert_eq!(list(&e), named(want), "{what}: 다시 하기");
            round_trip(&mut e, &format!("{what}: 다시 하기"));
        }
    }
}

#[test]
fn a_note_is_dropped_from_the_body_and_from_inside() {
    for hwpx in FORMATS {
        let o = three(hwpx);
        let all = [(1, "앞 각주"), (2, "가운데 각주"), (3, "뒤 각주")];
        for (k, host) in HOSTS.into_iter().enumerate() {
            for inside in [false, true] {
                let what = format!("hwpx={hwpx} {k}째 inside={inside}");
                let mut e = open(&o);
                let control = first(e.core_for_test(), 0, host);
                let at = body(host, 2);
                let cmd = if inside { drop_note(in_note(&at, control, 3), None) } else { drop_note(at.clone(), Some(control)) };
                let r = run(&mut e, cmd);
                assert_eq!((r.caret.pos, r.caret.after, r.caret.zone), (at.clone(), None, None), "{what}: 커서는 번호 자리");
                let mut want = all.to_vec();
                want.remove(k);
                want.iter_mut().zip(1..).for_each(|(w, n)| w.0 = n);
                assert_eq!(list(&e), named(&want), "{what}");
                round_trip(&mut e, &what);
                let r = undo(&mut e);
                assert_eq!(r.caret.after, (!inside).then_some(control), "{what}: 되돌린 커서");
                assert_eq!(list(&e), named(&all), "{what}: 되돌린 번호");
                assert_eq!(save(&mut e), o, "{what}: 되돌리면 처음 바이트");
            }
        }
    }
}

// ---- 번호 뒤에 이어 쓰기 ----

#[test]
fn text_goes_behind_the_number() {
    for hwpx in FORMATS {
        for (what, at) in [("가운데", body(1, 2)), ("끝", body(1, 5)), ("처음", body(1, 0))] {
            let what = format!("hwpx={hwpx} {what}");
            let mut core = plain(1);
            core.delete_text_native(0, 1, 5, para(&core, 0, 1).text.chars().count() - 5).expect("줄이기");
            let o = export(core, hwpx);
            let mut e = open(&o);
            let text = para(e.core_for_test(), 0, 1).text.clone();
            run(&mut e, make(at.clone()));
            let c = first(e.core_for_test(), 0, 1);
            let r = run(&mut e, after(at.clone(), c, "뒤 "));
            assert_eq!((r.caret.pos.offset, r.caret.after), (at.offset + 2, None), "{what}: 커서");
            let r = run(&mut e, insert(r.caret.pos, "글"));
            let (head, tail): (String, String) = (text.chars().take(at.offset as usize).collect(), text.chars().skip(at.offset as usize).collect());
            assert_eq!(para(e.core_for_test(), 0, 1).text, format!("{head}뒤 글{tail}"), "{what}");
            assert_eq!(notes(e.core_for_test())[0].2, at.offset as usize, "{what}: 번호는 글 앞");
            round_trip(&mut e, &what);
            // 이어 친 글은 한 번에 되돌아가고, 커서는 번호 뒤로 온다.
            assert_eq!(r.caret.pos.offset, at.offset + 3);
            let r = undo(&mut e);
            assert_eq!((r.caret.pos, r.caret.after), (at.clone(), Some(c)), "{what}: 되돌린 커서");
            assert_eq!(para(e.core_for_test(), 0, 1).text, text, "{what}: 되돌린 글");
            assert_eq!(notes(e.core_for_test()).len(), 1, "{what}: 각주는 남는다");
            undo(&mut e);
            assert_eq!(save(&mut e), o, "{what}: 되돌리면 처음 바이트");
        }
    }
}

#[test]
fn composing_behind_the_number() {
    for hwpx in FORMATS {
        let o = three(hwpx);
        let mut e = open(&o);
        let at = body(HOSTS[1], 2);
        let c = first(e.core_for_test(), 0, HOSTS[1]);
        let was = para(e.core_for_test(), 0, HOSTS[1]).text.clone();
        for text in ["ㅎ", "하", "한"] {
            let r = e.compose_at(&at, Some(c), text).expect("조합");
            assert_eq!((r.caret.pos.offset, r.caret.after), (3, None), "hwpx={hwpx} {text}");
            assert_eq!(notes(e.core_for_test())[1].2, 2, "hwpx={hwpx} {text}: 번호는 조합 앞");
        }
        let r = e.compose_at(&at, Some(c), "").expect("조합 지움");
        assert_eq!((r.caret.pos.offset, r.caret.after), (2, Some(c)), "hwpx={hwpx}: 조합을 지우면 번호 뒤");
        assert_eq!(para(e.core_for_test(), 0, HOSTS[1]).text, was);
        e.compose_at(&at, Some(c), "한").expect("조합");
        run(&mut e, after(at.clone(), c, "한"));
        let (a, b) = was.split_at(was.char_indices().nth(2).unwrap().0);
        assert_eq!(para(e.core_for_test(), 0, HOSTS[1]).text, format!("{a}한{b}"), "hwpx={hwpx}");
        round_trip(&mut e, &format!("hwpx={hwpx} 조합 뒤 확정"));
        undo(&mut e);
        assert_eq!(save(&mut e), o, "hwpx={hwpx}: 되돌리면 처음 바이트");
    }
}

#[test]
fn the_caret_stands_on_both_sides_of_a_number() {
    for hwpx in FORMATS {
        let mut e = open(&three(hwpx));
        let at = body(HOSTS[1], 2);
        let c = first(e.core_for_test(), 0, HOSTS[1]);
        let front = e.caret_rect(&at).unwrap().expect("앞");
        let m = e.move_from(&at, None, Motion::Right, None).unwrap();
        assert_eq!((&m.pos, m.after), (&at, Some(c)), "오른쪽: 번호 뒤로");
        let back = m.rect.expect("뒤");
        assert!(back.x > front.x + 1.0 && (back.y - front.y).abs() < 1.0 && (back.height - front.height).abs() < 1.0, "{front:?} {back:?}");
        let next = e.move_from(&at, m.after, Motion::Right, None).unwrap();
        assert_eq!((next.pos.offset, next.after), (3, None), "오른쪽: 다음 글자 뒤로");
        assert!(next.rect.unwrap().x > back.x);
        let m = e.move_from(&next.pos, None, Motion::Left, None).unwrap();
        assert_eq!((&m.pos, m.after), (&at, Some(c)), "왼쪽: 번호 뒤로");
        let m = e.move_from(&at, m.after, Motion::Left, None).unwrap();
        assert_eq!((&m.pos, m.after, m.rect), (&at, None, Some(front)), "왼쪽: 번호 앞으로");
        // 누르기: 번호의 오른쪽 반은 번호 뒤다.
        let y = front.y + front.height / 2.0;
        let hit = |e: &mut DocEngine, x: f32| e.hit(front.page, x, y).unwrap().expect("누르기");
        let r = hit(&mut e, back.x - 0.5);
        assert_eq!((&r.pos, r.after, r.rect), (&at, Some(c), Some(back)));
        let r = hit(&mut e, front.x + 0.5);
        assert_eq!((&r.pos, r.after), (&at, None));
        // 위에서 내려와도 x를 따라 앞뒤를 고른다.
        let up = e.move_from(&at, Some(c), Motion::Up, None).unwrap();
        let down = e.move_from(&up.pos, up.after, Motion::Down, up.preferred_x).unwrap();
        assert_eq!((&down.pos, down.after), (&at, Some(c)), "위로 갔다 아래로");
    }
}

#[test]
fn a_number_at_the_end_and_two_in_a_row() {
    for hwpx in FORMATS {
        let what = format!("hwpx={hwpx}");
        let mut e = open(&export(plain(1), hwpx));
        let end = para(e.core_for_test(), 0, 1).text.chars().count() as u32;
        let at = body(1, end);
        let r = run(&mut e, make(at.clone()));
        run(&mut e, insert(r.caret.pos, "하나"));
        let a = first(e.core_for_test(), 0, 1);
        let m = e.move_from(&body(1, end - 1), None, Motion::LineEnd, None).unwrap();
        assert_eq!((&m.pos, m.after), (&at, Some(a)), "{what}: 줄 끝은 번호 뒤");
        // 번호 뒤에 또 넣으면 둘째다. 앞에 넣으면 첫째다.
        let r = run(&mut e, EditCmd::MakeNote { at: at.clone(), after: Some(a) });
        run(&mut e, insert(r.caret.pos, "둘"));
        assert_eq!(list(&e), named(&[(1, "하나"), (2, "둘")]), "{what}");
        let r = run(&mut e, make(at.clone()));
        run(&mut e, insert(r.caret.pos, "영"));
        assert_eq!(list(&e), named(&[(1, "영"), (2, "하나"), (3, "둘")]), "{what}");
        round_trip(&mut e, &what);
        // 사이에 쓴 글은 그 각주 바로 뒤에 선다.
        run(&mut e, after(at.clone(), a + 1, "사이"));
        let at_of = |e: &DocEngine| notes(e.core_for_test()).iter().map(|n| n.2 as u32).collect::<Vec<_>>();
        assert_eq!(at_of(&e), [end, end, end + 2], "{what}: 사이");
        round_trip(&mut e, &format!("{what} 사이"));
        undo(&mut e);
        assert_eq!(at_of(&e), [end, end, end], "{what}: 되돌린 사이");
        // 가운데 것을 지우면 커서는 첫째 뒤에 선다.
        let r = run(&mut e, drop_note(at.clone(), Some(a + 1)));
        assert_eq!((r.caret.pos, r.caret.after), (at, Some(a)), "{what}: 지운 뒤 커서");
        assert_eq!(list(&e), named(&[(1, "영"), (2, "둘")]), "{what}");
        round_trip(&mut e, &format!("{what} 가운데 지우기"));
    }
}

#[test]
fn a_paragraph_with_nothing_but_a_note() {
    for hwpx in FORMATS {
        let what = format!("hwpx={hwpx}");
        let mut e = open(&export(plain(1), hwpx));
        let len = para(e.core_for_test(), 0, 1).text.chars().count() as u32;
        run(&mut e, EditCmd::DeleteRange { from: body(1, 0), to: body(1, len) });
        let at = body(1, 0);
        let r = run(&mut e, make(at.clone()));
        run(&mut e, insert(r.caret.pos, "외로운 각주"));
        round_trip(&mut e, &format!("{what} 빈 문단에 넣기"));
        let c = first(e.core_for_test(), 0, 1);
        let m = e.move_from(&at, None, Motion::Right, None).unwrap();
        assert_eq!((&m.pos, m.after), (&at, Some(c)), "{what}: 번호 뒤로");
        assert!(m.rect.unwrap().x > e.caret_rect(&at).unwrap().unwrap().x, "{what}: 번호 뒤 커서 네모");
        run(&mut e, after(at.clone(), c, "글"));
        assert_eq!((para(e.core_for_test(), 0, 1).text.as_str(), notes(e.core_for_test())[0].2), ("글", 0), "{what}");
        round_trip(&mut e, &format!("{what} 이어 쓰기"));
        undo(&mut e);
        run(&mut e, drop_note(at.clone(), Some(c)));
        assert_eq!(para(e.core_for_test(), 0, 1).text, "", "{what}: 빈 문단이 남는다");
        assert!(!notes(e.core_for_test()).iter().any(|_| true), "{what}");
        round_trip(&mut e, &format!("{what} 지운 뒤 빈 문단"));
    }
}

// ---- 할 수 없는 곳 ----

#[test]
fn places_without_notes_are_told_before_and_refused() {
    let state = |e: &mut DocEngine, at: &TextPos| e.format_state(at, at).expect("모양").no_note;
    for hwpx in FORMATS {
        let o = zone_fixture(hwpx);
        for spot in [ZoneSpot::Header, ZoneSpot::Footer, ZoneSpot::Footnote, ZoneSpot::Endnote, ZoneSpot::TableInHeader] {
            let what = format!("hwpx={hwpx} {spot:?}");
            let mut e = open(&o);
            let at = spot.find(e.core_for_test());
            let c = code(e.apply(&[make(at.clone())], 0));
            assert!(matches!(c, ErrorCode::NotEditable | ErrorCode::ZoneUnsupported), "{what}: {c:?}");
            if spot != ZoneSpot::Footnote {
                assert!(e.apply(&[drop_note(at.clone(), None)], 0).is_err(), "{what}: 지우기");
                if let Ok(s) = e.format_state(&at, &at) {
                    assert_eq!(s.no_note, Some(NoNote::Place), "{what}");
                }
            }
            assert_eq!(save(&mut e), o, "{what}");
        }
        // 잠긴 문단. 그 뒤와 앞의 열린 문단에는 넣고 저장한다.
        let o = lock_paras(three(hwpx), hwpx, |i| i == HOSTS[1] as usize);
        let mut e = open(&o);
        let locked = body(HOSTS[1], 1);
        assert_eq!(state(&mut e, &locked), Some(NoNote::Locked), "hwpx={hwpx}");
        assert_eq!(code(e.apply(&[make(locked)], 0)), ErrorCode::PartLocked, "hwpx={hwpx}");
        assert_eq!(state(&mut e, &body(0, 1)), None, "hwpx={hwpx}");
        // 혼자 와야 한다.
        assert_eq!(code(e.apply(&[make(body(0, 1)), insert(body(0, 1), "가")], 0)), ErrorCode::BadArgs);
        // 각주가 아닌 것을 가리키면 거절한다.
        assert_eq!(code(e.apply(&[drop_note(body(0, 1), Some(0))], 0)), ErrorCode::BadPosition);
        assert_eq!(code(e.apply(&[after(body(0, 1), 0, "가")], 0)), ErrorCode::BadPosition);
        assert!(e.undo(0).unwrap().is_none() && save(&mut e) == o, "hwpx={hwpx}: 그대로");
    }
}

#[test]
fn a_locked_paragraph_behind_takes_its_new_number() {
    for hwpx in FORMATS {
        let o = lock_paras(three(hwpx), hwpx, |i| i == HOSTS[1] as usize || i == HOSTS[2] as usize);
        let mut e = open(&o);
        let r = run(&mut e, make(body(0, 1)));
        run(&mut e, insert(r.caret.pos, "새"));
        assert_eq!(list(&e).iter().map(|n| n.0).collect::<Vec<_>>(), [1, 2, 3, 4], "hwpx={hwpx}");
        round_trip(&mut e, &format!("hwpx={hwpx} 잠긴 문단 앞에 넣기"));
        undo(&mut e);
        undo(&mut e);
        assert_eq!(save(&mut e), o, "hwpx={hwpx}");
    }
}

// ---- 번호 ----

#[test]
fn the_start_number_and_the_numbering_are_kept() {
    for hwpx in FORMATS {
        for (numbering, start, want) in [
            (FootnoteNumbering::RestartSection, 5, [5, 6, 7, 8]),
            (FootnoteNumbering::RestartSection, 1, [1, 2, 3, 4]),
        ] {
            let what = format!("hwpx={hwpx} {numbering:?} {start}");
            let o = three_with(hwpx, |core| {
                shape_of(core, 0, |s| (s.numbering, s.start_number) = (numbering, start));
                number(core, 0, start..);
            });
            let mut e = open(&o);
            let r = run(&mut e, make(body(3, 1)));
            run(&mut e, insert(r.caret.pos, "새"));
            assert_eq!(list(&e).iter().map(|n| n.0).collect::<Vec<_>>(), want, "{what}");
            round_trip(&mut e, &what);
            undo(&mut e);
            undo(&mut e);
            assert_eq!(save(&mut e), o, "{what}");
        }
    }
}

#[test]
fn a_document_that_counts_otherwise_is_left_alone() {
    for hwpx in FORMATS {
        let o = three_with(hwpx, |core| number(core, 0, [1, 2, 9]));
        let mut e = open(&o);
        let (at, seen) = (body(0, 1), list(&e));
        let state = e.format_state(&at, &at).unwrap().no_note;
        assert_eq!(state, Some(NoNote::Numbers), "hwpx={hwpx} {seen:?}");
        assert_eq!(code(e.apply(&[make(at)], 0)), ErrorCode::NotEditable);
        assert_eq!(save(&mut e), o);
    }
}

// ---- 같은 자리의 다른 컨트롤, 새 문서 ----

#[test]
fn a_note_next_to_a_table_and_a_page_number() {
    for hwpx in FORMATS {
        let what = format!("hwpx={hwpx}");
        // 문단 1은 글 없이 표만 품는다. 문단 0에는 구역·단 정의와 쪽 번호가 있다.
        let mut core = DocumentCore::from_bytes(&edit_fixture(EditFixture::Table)).expect("열기");
        core.insert_text_native(0, 1, 0, "표 문단").expect("글");
        let o = export(core, hwpx);
        let mut e = open(&o);
        run(&mut e, EditCmd::SetPageNumber { section: 0, pos: 5, style: 0, dash: false, para: None });
        let table = |e: &DocEngine| {
            let p = para(e.core_for_test(), 0, 1);
            let c = p.controls.iter().position(|c| matches!(c, Control::Table(_))).expect("표");
            p.control_text_positions()[c] as u32
        };
        for (para_no, offset) in [(0, 0), (1, table(&e))] {
            let what = format!("{what} 문단 {para_no}");
            let at = body(para_no, offset);
            let kept = |e: &DocEngine| para(e.core_for_test(), 0, para_no).controls.iter().filter(|c| !matches!(c, Control::Footnote(_))).count();
            let (others, seen) = (kept(&e), screen(&e));
            let r = run(&mut e, make(at.clone()));
            run(&mut e, insert(r.caret.pos, "각주"));
            let c = first(e.core_for_test(), 0, para_no);
            let r = run(&mut e, after(at.clone(), c, "뒤"));
            assert_eq!((r.caret.pos.offset, kept(&e)), (offset + 1, others), "{what}");
            assert_eq!(notes(e.core_for_test())[0].2 as u32, offset, "{what}: 번호는 글 앞");
            round_trip(&mut e, &what);
            for _ in 0..3 {
                undo(&mut e);
            }
            assert_eq!(screen(&e), seen, "{what}: 되돌린 그림");
        }
        undo(&mut e);
        assert_eq!(save(&mut e), o, "{what}");
    }
}

#[test]
fn a_new_document_takes_notes() {
    for format in [DocFormat::Hwp, DocFormat::Hwpx] {
        let what = format!("{format:?}");
        let mut e = open(&blank_bytes(format).expect("새 문서"));
        run(&mut e, insert(body(0, 0), "본문 글"));
        let at = body(0, 4);
        let r = run(&mut e, make(at.clone()));
        run(&mut e, insert(r.caret.pos, "첫 각주"));
        let c = first(e.core_for_test(), 0, 0);
        let r = run(&mut e, after(at, c, "을 이어 쓴다."));
        let r = run(&mut e, make(r.caret.pos));
        run(&mut e, insert(r.caret.pos, "둘째 각주"));
        assert_eq!(para(e.core_for_test(), 0, 0).text, "본문 글을 이어 쓴다.", "{what}");
        assert_eq!(list(&e), named(&[(1, "첫 각주"), (2, "둘째 각주")]), "{what}");
        let saved = round_trip(&mut e, &what);
        // 다시 연 문서에서도 이어서 넣는다.
        let mut e = open(&saved);
        let r = run(&mut e, make(body(0, 0)));
        run(&mut e, insert(r.caret.pos, "맨 앞"));
        assert_eq!(list(&e), named(&[(1, "맨 앞"), (2, "첫 각주"), (3, "둘째 각주")]), "{what}");
        round_trip(&mut e, &format!("{what} 다시 연 문서"));
    }
}

/// 여러 문단을 지우면 그 안의 각주도 사라지고 뒤 번호가 당겨진다(M5 20절, 모든 길은 `note_gone.rs`). 그 뒤에도 넣을 수 있다.
#[test]
fn a_gap_left_by_deleted_paragraphs_is_closed() {
    for hwpx in FORMATS {
        let what = format!("hwpx={hwpx}");
        let o = three(hwpx);
        let mut e = open(&o);
        run(&mut e, EditCmd::DeleteRange { from: body(3, 1), to: body(5, 1) });
        assert_eq!(list(&e), named(&[(1, "앞 각주"), (2, "뒤 각주")]), "{what}");
        round_trip(&mut e, &format!("{what} 문단 지우기"));
        let r = run(&mut e, make(body(0, 1)));
        run(&mut e, insert(r.caret.pos, "새"));
        assert_eq!(list(&e), named(&[(1, "새"), (2, "앞 각주"), (3, "뒤 각주")]), "{what}");
        round_trip(&mut e, &what);
        for _ in 0..3 {
            undo(&mut e);
        }
        assert_eq!(save(&mut e), o, "{what}");
    }
}

/// 번호 바로 뒤에서 하는 다른 일: 지우기, 골라서 바꿔 치기, Enter. 화면(`editor.svelte.ts`)이 이 묶음을 보낸다.
#[test]
fn other_edits_right_behind_a_number() {
    for hwpx in FORMATS {
        let what = format!("hwpx={hwpx}");
        let o = three(hwpx);
        let cut = |from: u32, to: u32| EditCmd::DeleteRange { from: body(4, from), to: body(4, to) };
        let text = |e: &DocEngine, p: u32| para(e.core_for_test(), 0, p).text.clone();
        let mark = |e: &DocEngine| notes(e.core_for_test())[1].clone();
        // 문단 4의 각주는 글자 2에 달렸다. 뒤 글자를 지우면 번호 뒤에, 앞 글자를 지우면 번호 앞에 남는다.
        let mut e = open(&o);
        let c = first(e.core_for_test(), 0, 4);
        assert_eq!(run(&mut e, cut(2, 3)).caret.after, Some(c), "{what}");
        let r = run(&mut e, cut(1, 2));
        assert_eq!((r.caret.pos.offset, r.caret.after), (1, None), "{what}");
        round_trip(&mut e, &format!("{what} 지우기"));

        // 번호 뒤 글자를 골라 친 글.
        let mut e = open(&o);
        let was = text(&e, 4);
        let tail: String = was.chars().skip(3).collect();
        let head: String = was.chars().take(2).collect();
        let r = e.apply(&[cut(2, 3), after(body(4, 2), c, "새")], 0).expect("바꿔 치기");
        assert_eq!((text(&e, 4), mark(&e).2, r.caret.pos.offset), (format!("{head}새{tail}"), 2, 3), "{what}");
        round_trip(&mut e, &format!("{what} 바꿔 치기"));

        // Enter: 번호는 앞 문단 끝에 남는다. 문단 가운데와 끝에서.
        for end in [false, true] {
            let what = format!("{what} Enter 끝={end}");
            let mut e = open(&o);
            let mut steps = 1;
            if end {
                run(&mut e, cut(2, was.chars().count() as u32));
                steps += 1;
            }
            let next = body(5, 0);
            let split = [
                after(body(4, 2), c, " "),
                EditCmd::SplitParagraph { at: body(4, 3) },
                cut(2, 3),
                EditCmd::InsertText { at: next.clone(), text: String::new() },
            ];
            let r = e.apply(&split, 0).expect("나누기");
            assert_eq!((r.caret.pos, r.caret.after), (next.clone(), None), "{what}");
            let rest = if end { String::new() } else { was.chars().skip(2).collect() };
            assert_eq!((text(&e, 4), text(&e, 5)), (head.clone(), rest), "{what}");
            assert_eq!((mark(&e).1, mark(&e).2), (4, 2), "{what}: 번호의 자리");
            round_trip(&mut e, &what);
            // 문단 끝의 번호 뒤에서 Delete: 다음 문단이 이어 붙고 번호는 그 앞에 남는다.
            let r = run(&mut e, EditCmd::DeleteRange { from: body(4, 2), to: next });
            assert_eq!((r.caret.pos, r.caret.after, mark(&e).2), (body(4, 2), Some(c), 2), "{what}: 잇기");
            for _ in 0..=steps {
                undo(&mut e);
            }
            assert_eq!(save(&mut e), o, "{what}");
        }
    }
}

/// 번호로 끝나는 문단에 Backspace로 다음 문단을 이으면 커서는 번호 뒤다. 거기서 친 글도 번호 뒤에 놓인다.
#[test]
fn joining_to_a_paragraph_that_ends_with_a_number_stays_behind_it() {
    for hwpx in FORMATS {
        let what = format!("hwpx={hwpx}");
        let o = three(hwpx);
        let mut e = open(&o);
        let (at, next, c) = (body(4, 2), body(5, 0), first(e.core_for_test(), 0, 4));
        let was: Vec<char> = para(e.core_for_test(), 0, 4).text.chars().collect();
        // 번호 뒤 Enter(화면이 보내는 묶음) → Backspace → 이어 치기.
        let gap = EditCmd::DeleteRange { from: at.clone(), to: body(4, 3) };
        e.apply(&[after(at.clone(), c, " "), EditCmd::SplitParagraph { at: body(4, 3) }, gap, insert(next.clone(), "")], 0).expect("나누기");
        let r = run(&mut e, EditCmd::JoinWithPrevious { at: next.clone() });
        assert_eq!((&r.caret.pos, r.caret.after), (&at, Some(c)), "{what}: 번호 뒤");
        run(&mut e, after(at.clone(), c, "마"));
        let want: String = was[..2].iter().chain(&['마']).chain(&was[2..]).collect();
        assert_eq!((para(e.core_for_test(), 0, 4).text.clone(), notes(e.core_for_test())[1].2), (want, 2), "{what}: 이어 친 글");
        round_trip(&mut e, &what);
        for _ in 0..3 {
            undo(&mut e);
        }
        assert_eq!(save(&mut e), o, "{what}");

        // 이은 문단이 번호로 시작하고 앞 문단은 글로 끝나면 전처럼 그 앞이다.
        run(&mut e, EditCmd::SplitParagraph { at: at.clone() });
        let r = run(&mut e, EditCmd::JoinWithPrevious { at: next });
        assert_eq!((r.caret.pos, r.caret.after), (at, None), "{what}: 번호 앞");
    }
}

/// 되돌리거나 다시 한 뒤에도 커서는 번호의 어느 쪽에 있었는지 지킨다. 번호 앞에서부터 고른 글을 바꾼 것이면 번호 앞이다.
#[test]
fn history_keeps_the_side_of_the_number() {
    for hwpx in FORMATS {
        let o = three(hwpx);
        let c = first(open(&o).core_for_test(), 0, 4);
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

/// 고른 글 위에 서식까지 붙인 것을 되돌려도 고르기 시작한 쪽이다.
#[test]
fn undoing_a_rich_paste_keeps_the_side_of_the_number() {
    for hwpx in FORMATS {
        let o = three(hwpx);
        let mut e = open(&o);
        let (at, c) = (body(4, 2), first(e.core_for_test(), 0, 4));
        let clip = e.copy_rich(&body(5, 0), &body(5, 2)).expect("복사").expect("복사한 것").0.away();
        for side in [None, Some(c)] {
            let paste = EditCmd::PasteRich { at: at.clone(), after: side, clip: 0, rich: Some(clip.clone()) };
            e.apply(&[EditCmd::DeleteRange { from: at.clone(), to: body(4, 3) }, paste], 0).expect("붙이기");
            let r = undo(&mut e);
            assert_eq!((&r.caret.pos, r.caret.after), (&at, side), "hwpx={hwpx}");
        }
    }
}

/// 고른 글만 지울 때 화면은 그 자리에 빈 넣기를 붙인다(`editor.svelte.ts`의 `clear`). 그래도 커서는 번호 뒤에 남고, 이어 조합한 글도
/// 번호 뒤에 놓인다. 번호 뒤에서부터 골랐으면 붙는 것은 빈 `InsertTextAfter`다.
#[test]
fn an_empty_insert_behind_a_cut_keeps_the_side_of_the_number() {
    for hwpx in FORMATS {
        let what = format!("hwpx={hwpx}");
        let o = three(hwpx);
        let clear = |from: u32, to: u32| [EditCmd::DeleteRange { from: body(4, from), to: body(4, to) }, insert(body(4, from), "")];
        let mark = |e: &DocEngine| notes(e.core_for_test())[1].clone();
        let at = body(4, 2);
        // 문단 4의 각주는 글자 2에 달렸다.
        let mut e = open(&o);
        let c = first(e.core_for_test(), 0, 4);
        let was: Vec<char> = para(e.core_for_test(), 0, 4).text.chars().collect();
        for put in [insert(at.clone(), ""), after(at.clone(), c, "")] {
            let what = format!("{what} {put:?}");
            let r = e.apply(&[EditCmd::DeleteRange { from: at.clone(), to: body(4, 3) }, put], 0).expect("지우기");
            assert_eq!((&r.caret.pos, r.caret.after), (&at, Some(c)), "{what}: 번호 뒤");
            for text in ["ㅎ", "하", "한"] {
                e.compose_at(&at, r.caret.after, text).expect("조합");
            }
            let r = e.compose_at(&at, r.caret.after, "").expect("조합 지움");
            assert_eq!(r.caret.after, Some(c), "{what}: 조합을 지워도 번호 뒤");
            run(&mut e, after(at.clone(), c, "한"));
            let want: String = was[..2].iter().chain(&['한']).chain(&was[3..]).collect();
            assert_eq!((para(e.core_for_test(), 0, 4).text.clone(), mark(&e).2), (want, 2), "{what}: 번호는 새 글 앞");
            round_trip(&mut e, &what);
            for _ in 0..2 {
                undo(&mut e);
            }
            assert_eq!(save(&mut e), o, "{what}: 되돌린 저장본");
        }

        // 번호 앞의 글을 지우면 앞에 남는다.
        let r = e.apply(&clear(1, 2), 0).expect("앞 지우기");
        assert_eq!((r.caret.pos.offset, r.caret.after), (1, None), "{what}: 번호 앞");
        undo(&mut e);

        // 다른 자리의 빈 넣기는 잇지 않는다. 다음 문단에 순번이 같은 각주가 있어도 그 번호의 앞이다(번호 뒤 Enter 묶음이 이렇게 끝난다).
        let made = run(&mut e, make(body(5, 0)));
        assert_eq!(made.caret.pos.cell[0].control, c, "{what}: 같은 순번");
        let [cut, _] = clear(2, 3);
        let r = e.apply(&[cut, insert(body(5, 0), "")], 0).expect("다른 자리");
        assert_eq!((r.caret.pos, r.caret.after), (body(5, 0), None), "{what}: 다른 자리");
    }
}

/// 각주 둘인 문단의 앞에 그림을 넣으면 두 각주의 순번이 함께 밀린다. 둘째 각주에 이어 친 글은 둘째 각주에만 들어간다.
#[test]
fn typing_goes_on_in_the_second_note_behind_a_new_picture() {
    for hwpx in FORMATS {
        let what = format!("hwpx={hwpx}");
        let o = three(hwpx);
        let mut e = open(&o);
        // 문단 4의 각주(글자 2) 뒤에 각주를 하나 더 만든다. 커서는 그 각주 안에 있다.
        let r = run(&mut e, make(body(4, 4)));
        let second = r.caret.pos.cell[0].control;
        let r = run(&mut e, insert(r.caret.pos, "둘째"));
        let end = r.caret.pos.offset;

        let name = e.put_picture(png_bytes(64, 48)).expect("올리기").name;
        let picture = EditCmd::InsertPicture { at: body(4, 0), name, width: None, height: None, placement: Placement::Inline };
        let put = run(&mut e, picture).picture.expect("그림");
        assert!(put.control < second, "{what}: 그림이 각주 앞에 선다");
        let r = run(&mut e, insert(in_note(&body(4, 0), second + 1, end), " 이어"));
        assert_eq!((r.caret.pos.cell[0].control, r.caret.pos.offset), (second + 1, end + 3), "{what}");
        let want = [(1, "앞 각주"), (2, "가운데 각주"), (3, "둘째 이어"), (4, "뒤 각주")];
        assert_eq!(list(&e), named(&want), "{what}");
        round_trip(&mut e, &what);

        for _ in 0..4 {
            undo(&mut e);
        }
        assert_eq!(save(&mut e), o, "{what}: 되돌리면 처음 바이트");
        for _ in 0..4 {
            redo(&mut e);
        }
        assert_eq!(list(&e), named(&want), "{what}: 다시 하기");
        round_trip(&mut e, &format!("{what}: 다시 하기"));
    }
}
