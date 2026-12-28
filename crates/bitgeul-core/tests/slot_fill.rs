//! 받은 양식의 누름틀 채우기: 친 글은 틀 안에 들고, 비우거나 되돌리면 받은 파일로 돌아온다.
//! `cargo test -p bitgeul-core --all-features --test slot_fill`
//!
//! 자리(본문, 칸, 겹친 칸, 글상자) × 꼴(혼자, 앞글, 뒤글, 앞뒤글, 맞붙은 둘) × 형식에서 본다. 형식의 "표지 다른 hwp"는 끝 표지의 예비
//! 값이 rhwp가 쓰는 것과 달라 문단이 글만 열리는 것이다(한/글이 쓴 양식이 거의 그렇다). 표본 측정은 `tests/slot_gate.rs`.
#![cfg(feature = "testkit")]

use std::collections::HashMap;
use std::io::Read;
use std::sync::{LazyLock, Mutex, OnceLock};

use bitgeul_core::engine::{DocEngine, Rich};
use bitgeul_core::preserve::records::{cfb_streams, compressed, parse_recs, plain, TAG_PARA_HEADER, TAG_PARA_LINE_SEG, TAG_PARA_TEXT};
use bitgeul_core::protocol::{Align, CellStep, CharProps, EditCmd, ErrorCode, ParaProps, TextPos};
use bitgeul_core::testkit::{box_fixture, check_once, edit_fixture, inline_table, inner_table, mark_field_ends, short_tables, BoxSpot, EditFixture};
use rhwp::document_core::queries::BookmarkPlace;
use rhwp::model::control::{Control, Field, FieldType};
use rhwp::model::paragraph::{CharShapeRef, Paragraph};
use rhwp::DocumentCore;

#[derive(Debug, Clone, Copy, PartialEq)]
enum At {
    Body,
    Cell,
    Nested,
    Box,
    /// 묶음 안의 둘째 글상자.
    Grouped,
    /// 글상자 안 표의 칸.
    BoxCell,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Kind {
    Hwp,
    /// 끝 표지의 예비 값이 0이 아닌 hwp.
    Marked,
    Hwpx,
}

/// 앞글, 틀마다의 안내문, 뒤글.
type Form = (&'static str, &'static [&'static str], &'static str);

const PLACES: [At; 6] = [At::Body, At::Cell, At::Nested, At::Box, At::Grouped, At::BoxCell];
const KINDS: [Kind; 3] = [Kind::Hwp, Kind::Marked, Kind::Hwpx];
const FORMS: [Form; 5] =
    [("", &["이름"], ""), ("성명: ", &["이름"], ""), ("", &["이름"], " 귀하"), ("성명: ", &["이름"], " 귀하"), ("", &["이름", "직책"], "")];

fn in_box(at: At) -> bool {
    matches!(at, At::Box | At::Grouped | At::BoxCell)
}

fn pos(core: &DocumentCore, at: At, offset: usize) -> TextPos {
    let step = |control, cell, para| CellStep { control, cell, para };
    let (para, cell) = match at {
        At::Body => (2, vec![]),
        At::Cell => (1, vec![step(0, 1, 0)]),
        At::Nested => (1, vec![step(0, 0, 1), step(0, 0, 0)]),
        At::Box => return BoxSpot::Plain.find(core),
        At::Grouped => return BoxSpot::GroupSecond.find(core),
        At::BoxCell => return BoxSpot::TableCell(1).find(core),
    };
    TextPos { section: 0, para, offset: offset as u32, cell }
}

fn path(p: &TextPos) -> Vec<(usize, usize, usize)> {
    p.cell.iter().map(|c| (c.control as usize, c.cell as usize, c.para as usize)).collect()
}

fn para<'a>(core: &'a DocumentCore, at: &TextPos) -> &'a Paragraph {
    let mut p = &core.document().sections[0].paragraphs[at.para as usize];
    for s in &at.cell {
        let inner = match &p.controls[s.control as usize] {
            Control::Table(t) => &t.cells[s.cell as usize].paragraphs,
            Control::Shape(x) => {
                let d = x.textbox_shape_at(s.cell as usize).and_then(|x| x.drawing()).expect("글상자");
                &d.text_box.as_ref().expect("글상자").paragraphs
            }
            _ => panic!("칸이나 글상자가 아님"),
        };
        p = &inner[s.para as usize];
    }
    p
}

fn para_mut<'a>(core: &'a mut DocumentCore, at: &TextPos) -> &'a mut Paragraph {
    let mut p = &mut core.document_mut().sections[0].paragraphs[at.para as usize];
    for s in &at.cell {
        let inner = match &mut p.controls[s.control as usize] {
            Control::Table(t) => &mut t.cells[s.cell as usize].paragraphs,
            Control::Shape(x) => {
                let d = x.textbox_shape_at_mut(s.cell as usize).and_then(|x| x.drawing_mut()).expect("글상자");
                &mut d.text_box.as_mut().expect("글상자").paragraphs
            }
            _ => panic!("칸이나 글상자가 아님"),
        };
        p = &mut inner[s.para as usize];
    }
    p
}

fn field(p: &Paragraph, control: usize) -> &Field {
    match &p.controls[control] {
        Control::Field(f) if f.field_type == FieldType::ClickHere => f,
        _ => panic!("누름틀이 아님"),
    }
}

/// 문단의 글과 틀마다의 글.
fn seen(core: &DocumentCore, at: &TextPos) -> (String, Vec<String>) {
    let p = para(core, at);
    let mut ranges: Vec<_> = p.field_ranges.iter().filter(|r| matches!(p.controls[r.control_idx], Control::Field(_))).collect();
    ranges.sort_by_key(|r| r.control_idx);
    let text = |r: &&rhwp::model::paragraph::FieldRange| {
        p.text.chars().skip(r.start_char_idx).take(r.end_char_idx - r.start_char_idx).collect()
    };
    (p.text.clone(), ranges.iter().map(text).collect())
}

/// 틀마다 안내문과 그 글자 모양 번호.
fn guides(core: &DocumentCore, at: &TextPos) -> Vec<(String, u32)> {
    let p = para(core, at);
    let click = |c: &usize| matches!(&p.controls[*c], Control::Field(f) if f.field_type == FieldType::ClickHere);
    let guide = |c: usize| field(p, c).guide_residue.as_ref().map(|g| (g.text.clone(), g.char_shape_id)).unwrap_or_default();
    (0..p.controls.len()).filter(click).map(guide).collect()
}

/// 줄 배치를 rhwp 계산과 다르게 바꾼다(`undo_bytes.rs`와 같은 "한/글이 쓴 줄 배치" 흉내).
fn skew(p: &mut Paragraph, body: bool) {
    for l in &mut p.line_segs {
        if body {
            l.line_height += 400;
            l.text_height += 400;
        } else {
            l.baseline_distance += 50;
        }
        l.tag &= !(1u32 << 31);
    }
    for c in &mut p.controls {
        if let Control::Table(t) = c {
            t.cells.iter_mut().flat_map(|c| &mut c.paragraphs).for_each(|p| skew(p, false));
        }
    }
}

fn export(core: &mut DocumentCore, kind: Kind) -> Vec<u8> {
    for s in &mut core.document_mut().sections {
        s.raw_stream = None;
        s.paragraphs.iter_mut().for_each(|p| skew(p, true));
    }
    // rhwp 줄 배치 표지가 없으면 다시 열 때 한/글이 쓴 문서처럼 다룬다.
    core.document_mut().extra_streams.retain(|(n, _)| n != "/RhwpLineSegTags");
    match kind {
        Kind::Hwp => core.export_hwp_native().expect("내보내기"),
        Kind::Marked => mark_field_ends(core.export_hwp_native().expect("내보내기")),
        Kind::Hwpx => core.export_hwpx_native().expect("내보내기"),
    }
}

/// 넣기(rhwp를 곧바로 부른다).
fn put(core: &mut DocumentCore, at: &TextPos, text: &str) {
    let (p, o) = (at.para as usize, at.offset as usize);
    match at.cell.is_empty() {
        true => core.insert_text_native(0, p, o, text).map(drop),
        false => core.insert_text_in_cell_by_path(0, p, &path(at), o, text).map(drop),
    }
    .expect("넣기");
}

/// 안내문이 빨강·기울임인 누름틀을 든 문서와 그 문단의 처음. 한/글이 쓴 양식처럼 안내문의 모양은 끝 표지 앞에서 끝난다. 그래서 열면
/// 안내문의 구간과 그 뒤 구간이 한 자리에 겹친다.
fn doc(at: At, kind: Kind, form: Form) -> (Vec<u8>, TextPos) {
    let (before, slots, after) = form;
    static BASE: [OnceLock<Vec<u8>>; 2] = [OnceLock::new(), OnceLock::new()];
    let base = if in_box(at) { BASE[0].get_or_init(|| box_fixture(false, false)) } else { BASE[1].get_or_init(|| edit_fixture(EditFixture::Table)) };
    let mut e = DocEngine::open(base).expect("열기");
    let core = e.core_mut_for_test();
    let start = pos(core, at, 0);
    let (p, old) = (start.para as usize, para(core, &start).text.chars().count());
    match at {
        At::Body => core.delete_text_native(0, p, 0, old).map(drop),
        _ => core.delete_text_in_cell_by_path(0, p, &path(&start), 0, old).map(drop),
    }
    .expect("비우기");
    if !(before.is_empty() && after.is_empty()) {
        put(core, &start, &format!("{before}{after}"));
    }
    let mut o = before.chars().count();
    let mut ends = Vec::new();
    let plain = para(core, &start).char_shapes[0].char_shape_id;
    for (i, guide) in slots.iter().enumerate() {
        let name = format!("틀{i}");
        match at {
            At::Body => core.insert_click_here_field_at(0, p, o, guide, "", &name, true),
            _ => core.insert_click_here_field_at_by_path(0, p, &path(&start), o, guide, "", &name, true),
        }
        .expect("누름틀");
        put(core, &TextPos { offset: o as u32, ..start.clone() }, guide);
        let end = o + guide.chars().count();
        let red = r##"{"textColor":"#ff0000","italic":true}"##;
        match at {
            At::Body => core.apply_char_format_native(0, p, o, end, red).map(drop),
            _ => core.apply_char_format_in_cell_by_path(0, p, &path(&start), o, end, red).map(drop),
        }
        .expect("안내문 모양");
        ends.push(o..end);
        o = end;
    }
    let p = para_mut(core, &start);
    let run = |start_pos, char_shape_id| CharShapeRef { start_pos, char_shape_id };
    let red = p.char_shape_id_at(ends[0].start).expect("안내문 모양");
    let around = |r: &std::ops::Range<usize>| [run(p.char_offsets[r.start], red), run(p.char_offsets[r.end - 1] + 1, plain)];
    // 앞글의 모양이 틀의 시작 표지 앞에서 끝나는 문서도 섞는다.
    let head = if before.is_empty() || kind == Kind::Marked { vec![run(0, plain)] } else { vec![run(0, red), run(before.chars().count() as u32, plain)] };
    p.char_shapes = head.into_iter().chain(ends.iter().flat_map(around)).collect();
    let o = export(core, kind);
    let again = open(&o);
    let core = again.core_for_test();
    assert_eq!(seen(core, &start), (format!("{before}{after}"), vec![String::new(); slots.len()]), "{at:?} {kind:?} {form:?}: 빈 틀로 열린다");
    let got = guides(core, &start);
    assert_eq!(got.iter().map(|g| g.0.as_str()).collect::<Vec<_>>(), slots, "{at:?} {kind:?} {form:?}: 안내문");
    for (_, id) in got {
        let shape = &core.document().doc_info.char_shapes[id as usize];
        assert!(shape.italic && shape.text_color == 0xff, "{at:?} {kind:?} {form:?}: 안내문은 빨강·기울임");
    }
    let runs = &para(core, &start).char_shapes;
    let doubled = runs.windows(2).filter(|w| w[0].start_pos == w[1].start_pos).count();
    assert_eq!(doubled, slots.len(), "{at:?} {kind:?} {form:?}: 안내문 구간과 그 뒤 구간이 겹친다 {runs:?}");
    (o, start)
}

fn open(o: &[u8]) -> DocEngine {
    DocEngine::open(o).expect("열기")
}

/// 제품과 같은 길의 저장.
fn save(e: &mut DocEngine) -> Vec<u8> {
    let snap = e.export_for_save().expect("내보내기");
    let out = snap.merged().unwrap_or_else(|r| panic!("병합: {r}"));
    check_once(&snap, &out).unwrap_or_else(|r| panic!("검증: {r}"));
    out
}

fn undo_all(e: &mut DocEngine) -> usize {
    (0..50).take_while(|_| e.undo(9_000_000).expect("되돌리기").is_some()).count()
}

fn insert(at: &TextPos, offset: usize, text: &str) -> EditCmd {
    EditCmd::InsertText { at: TextPos { offset: offset as u32, ..at.clone() }, text: text.into() }
}

fn delete(at: &TextPos, a: usize, b: usize) -> EditCmd {
    let to = |o: usize| TextPos { offset: o as u32, ..at.clone() };
    EditCmd::DeleteRange { from: to(a), to: to(b) }
}

/// 이름, 바이트, 틀이 든 문단의 처음, 꼴.
type Doc = (String, Vec<u8>, TextPos, Form);

/// 자리 × 형식 × 꼴의 문서들(시험들이 함께 쓴다).
fn docs() -> &'static [Doc] {
    static DOCS: OnceLock<Vec<Doc>> = OnceLock::new();
    DOCS.get_or_init(|| {
        let make = |at: At| {
            let mut all = Vec::new();
            for kind in KINDS {
                for form in FORMS {
                    // 겹친 칸과 글상자는 칸과 같은 길이다. 끝 표지에 예비 값이 든 문서와, 꼴 몇 가지는 본문과 칸에서만 본다.
                    let deep = at == At::Nested || in_box(at);
                    if deep && (kind == Kind::Marked || form.0.is_empty() != form.2.is_empty()) {
                        continue;
                    }
                    let (o, start) = doc(at, kind, form);
                    all.push((format!("{at:?} {kind:?} {form:?}"), o, start, form));
                }
            }
            all
        };
        // 다 될 때까지 다른 시험은 기다린다: 나누어 만든다.
        std::thread::scope(|s| PLACES.map(|at| s.spawn(move || make(at))).into_iter().flat_map(|t| t.join().expect("문서 만들기")).collect())
    })
}

/// 자리 × 꼴 × 형식마다 새 엔진으로 `f`를 한다. 떨어진 것을 모두 모아 말한다.
fn each(f: impl Fn(&[u8], &TextPos, Form)) {
    share(0, 1, f);
}

/// 경우가 여럿인 시험은 문서를 `of`몫으로 나누어 `i`번째 경우가 제 몫만 본다. `BITGEUL_SLOT_ALL`이 있으면 모두 본다.
fn share(i: usize, of: usize, f: impl Fn(&[u8], &TextPos, Form)) {
    let all = std::env::var_os("BITGEUL_SLOT_ALL").is_some();
    let mut bad = Vec::new();
    for (_, (what, o, start, form)) in docs().iter().enumerate().filter(|(k, _)| all || k % of == i) {
        if let Err(e) = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| f(o, start, *form))) {
            let why = e.downcast_ref::<String>().cloned().or_else(|| e.downcast_ref::<&str>().map(|s| s.to_string()));
            bad.push(format!("{what}\n    {}", why.unwrap_or_default().replace('\n', "\n    ")));
        }
    }
    assert!(bad.is_empty(), "{}벌 가운데 {}벌:\n{}", docs().len(), bad.len(), bad.join("\n"));
}

/// 첫 틀의 처음과, 첫 틀에 `text`가 든 문단의 모습.
fn first(form: Form) -> (usize, impl Fn(&str) -> (String, Vec<String>)) {
    let (before, slots, after) = form;
    let want = move |text: &str| {
        let mut values = vec![String::new(); slots.len()];
        values[0] = text.to_string();
        (format!("{before}{text}{after}"), values)
    };
    (before.chars().count(), want)
}

/// 글과 틀마다의 글, 안내문, 글자마다의 모양.
type Look = ((String, Vec<String>), Vec<(String, u32)>, Vec<Option<u32>>);

/// 다시 연 문서에서 그 문단의 모습. 글자를 덮지 않는 구간은 자리를 따지지 않지만 문단 안에는 있어야 한다.
fn look(o: &[u8], at: &TextPos) -> Look {
    let e = open(o);
    let p = para(e.core_for_test(), at);
    assert!(p.char_shapes.iter().all(|c| c.start_pos < p.char_count), "문단을 넘은 구간 {:?}", p.char_shapes);
    let shapes = (0..p.text.chars().count()).map(|i| p.char_shape_id_at(i)).collect();
    (seen(e.core_for_test(), at), guides(e.core_for_test(), at), shapes)
}

/// 고친 저장본을 다시 열어도 `want`이고, 모두 되돌린 저장본은 받은 파일이며, 다시 한 저장본은 처음 고친 저장본과 같은 모습이다.
/// 되돌린 횟수를 준다.
fn there_and_back(e: &mut DocEngine, o: &[u8], at: &TextPos, want: &(String, Vec<String>)) -> usize {
    assert_eq!(&seen(e.core_for_test(), at), want, "화면");
    let saved = save(e);
    let there = look(&saved, at);
    assert_eq!(&there.0, want, "저장본");
    let n = undo_all(e);
    assert!(n > 0, "되돌릴 것");
    assert!(save(e) == o, "되돌린 저장본 = 받은 파일");
    for _ in 0..n {
        e.redo(9_000_000).expect("다시 하기").expect("다시 할 것");
    }
    assert_eq!(&seen(e.core_for_test(), at), want, "다시 한 화면");
    let again = save(e);
    if again != saved {
        assert_eq!(look(&again, at), there, "다시 한 저장본의 모습");
    }
    undo_all(e);
    assert!(save(e) == o, "다시 되돌린 저장본 = 받은 파일");
    n
}

// ---- 치기 ----

#[test]
fn typing_on_stays_inside() {
    each(|o, at, form| {
        let (s, want) = first(form);
        let mut e = open(o);
        for (i, t) in ["홍", "길", "동"].into_iter().enumerate() {
            e.apply(&[insert(at, s + i, t)], i as u64 * 10).expect("치기");
        }
        assert_eq!(there_and_back(&mut e, o, at, &want("홍길동")), 1, "이어 친 글은 한 번에 되돌아간다");
    });
}

#[test]
fn typing_at_the_front_of_a_value_stays_inside() {
    each(|o, at, form| {
        let (s, want) = first(form);
        let mut e = open(o);
        e.apply(&[insert(at, s, "길동")], 0).expect("치기");
        e.apply(&[insert(at, s, "홍")], 5_000).expect("앞에 치기");
        there_and_back(&mut e, o, at, &want("홍길동"));
    });
}

#[test]
fn composing_stays_inside_and_cancels_cleanly() {
    each(|o, at, form| {
        let (s, want) = first(form);
        let p = |i: usize| TextPos { offset: (s + i) as u32, ..at.clone() };
        let mut e = open(o);
        for (i, steps) in [["ㅎ", "호", "홍"], ["ㄱ", "기", "길"]].into_iter().enumerate() {
            for t in steps {
                e.compose(&p(i), t).expect("조합");
                let so_far = format!("{}{t}", if i == 0 { "" } else { "홍" });
                assert_eq!(seen(e.core_for_test(), at), want(&so_far), "조합 중");
            }
            e.apply(&[insert(at, s + i, steps[2])], i as u64 * 10).expect("확정");
        }
        there_and_back(&mut e, o, at, &want("홍길"));

        let mut e = open(o);
        for t in ["ㅎ", "호", ""] {
            e.compose(&p(0), t).expect("조합");
        }
        assert_eq!(seen(e.core_for_test(), at), want(""), "취소");
        assert!(save(&mut e) == o, "조합을 취소한 저장본 = 받은 파일");
    });
}

// ---- 덮어쓰기와 지우기 ----

#[test]
fn overwriting_stays_inside() {
    // (지울 곳, 갈아 넣을 글, 남는 값).
    for (a, b, t, value) in [(0, 3, "이몽룡", "이몽룡"), (0, 1, "김", "김길동"), (2, 3, "순", "홍길순"), (1, 2, "바", "홍바동")] {
        each(|o, at, form| {
            let (s, want) = first(form);
            let mut e = open(o);
            e.apply(&[insert(at, s, "홍길동")], 0).expect("치기");
            e.apply(&[delete(at, s + a, s + b), insert(at, s + a, t)], 5_000).expect("덮어쓰기");
            there_and_back(&mut e, o, at, &want(value));
        });
    }
}

/// 비운 저장본은 글, 틀, 글자 모양 구간, 안내문이 받은 문서와 같다. 줄 배치만은 고친 문단이라 새로 잰 값이다.
#[test]
fn erasing_brings_the_guide_back() {
    each(|o, at, form| {
        let (s, want) = first(form);
        let look = |b: &[u8]| {
            let e = open(b);
            let runs: Vec<_> = para(e.core_for_test(), at).char_shapes.iter().map(|c| (c.start_pos, c.char_shape_id)).collect();
            (seen(e.core_for_test(), at), runs, guides(e.core_for_test(), at))
        };
        let was = look(o);
        // 한 글자씩.
        let mut e = open(o);
        e.apply(&[insert(at, s, "홍길")], 0).expect("치기");
        e.apply(&[delete(at, s + 1, s + 2)], 5_000).expect("둘째 글자");
        e.apply(&[delete(at, s, s + 1)], 10_000).expect("첫 글자");
        assert_eq!(seen(e.core_for_test(), at), want(""), "비운 화면");
        assert_eq!(look(&save(&mut e)), was, "비운 저장본");
        assert_eq!(undo_all(&mut e), 3);
        assert!(save(&mut e) == o, "되돌린 저장본 = 받은 파일");
        // 통째로.
        let mut e = open(o);
        e.apply(&[insert(at, s, "홍길동")], 0).expect("치기");
        e.apply(&[delete(at, s, s + 3)], 5_000).expect("통째로");
        assert_eq!(look(&save(&mut e)), was, "통째로 비운 저장본");
        // 앞뒤 글까지 문단을 통째로 골라.
        let mut e = open(o);
        e.apply(&[insert(at, s, "홍길동")], 0).expect("치기");
        e.apply(&[delete(at, 0, s + 3 + form.2.chars().count())], 5_000).expect("문단의 글 모두");
        let slots = vec![String::new(); form.1.len()];
        there_and_back(&mut e, o, at, &(String::new(), slots));
    });
}

/// 긴 글을 한 번에 붙여넣어도, 채웠다 되돌린 뒤 새 표를 넣어도 된다.
#[test]
fn a_long_paste_stays_inside_and_tables_can_follow() {
    each(|o, at, form| {
        let (s, want) = first(form);
        let long = "붙여 넣은 글 ".repeat(40);
        let mut e = open(o);
        e.apply(&[insert(at, s, &long)], 0).expect("붙여넣기");
        there_and_back(&mut e, o, at, &want(&long));
        // 받은 문서에 표를 넣을 수 있는 자리면 되돌린 뒤에도 넣을 수 있다.
        let end = TextPos { offset: (s + form.2.chars().count()) as u32, ..at.clone() };
        let table = EditCmd::TableCreate { at: end, rows: 1, cols: 1 };
        if open(o).apply(std::slice::from_ref(&table), 0).is_ok() {
            e.apply(&[table], 9_500_000).expect("새 표");
            save(&mut e);
        }
    });
}

/// 앞글까지 골라 지워도 틀은 남는다.
#[test]
fn erasing_across_the_front_keeps_the_slot() {
    each(|o, at, form| {
        let (s, _) = first(form);
        if s == 0 {
            return;
        }
        let mut e = open(o);
        e.apply(&[insert(at, s, "홍길동")], 0).expect("치기");
        e.apply(&[delete(at, s - 1, s + 1)], 5_000).expect("걸쳐 지우기");
        there_and_back(&mut e, o, at, &(format!("성명:길동{}", form.2), vec!["길동".into()]));
        let mut e = open(o);
        e.apply(&[delete(at, 0, s)], 0).expect("앞글 모두");
        there_and_back(&mut e, o, at, &(form.2.to_string(), vec![String::new()]));
    });
}

// ---- 틀 곁의 글 ----

fn at(p: &TextPos, offset: usize) -> TextPos {
    TextPos { offset: offset as u32, ..p.clone() }
}

fn replace(p: &TextPos, a: usize, b: usize, text: &str, expect: &str) -> EditCmd {
    EditCmd::ReplaceRange { start: at(p, a), end: at(p, b), text: text.into(), expect: expect.into() }
}

fn split(p: &TextPos, offset: usize) -> EditCmd {
    EditCmd::SplitParagraph { at: at(p, offset) }
}

/// 첫 틀에 "교장 홍길동"이 들어 저장된 문서. 이것을 받은 파일로 삼는다. 여러 시험이 같은 문서를 채우므로 한 번 만든 것을 둔다.
fn filled(o: &[u8], p: &TextPos, form: Form) -> Vec<u8> {
    type Made = HashMap<(Vec<u8>, String), Vec<u8>>;
    static MADE: LazyLock<Mutex<Made>> = LazyLock::new(Mutex::default);
    let made = || MADE.lock().unwrap_or_else(|e| e.into_inner());
    let key = (o.to_vec(), format!("{p:?}"));
    if let Some(saved) = made().get(&key) {
        return saved.clone();
    }
    let mut e = open(o);
    e.apply(&[insert(p, first(form).0, VALUE)], 0).expect("채우기");
    let saved = save(&mut e);
    made().insert(key, saved.clone());
    saved
}

const VALUE: &str = "교장 홍길동";

/// 찾아 바꾸기·표기 고치기·AI 고침: 값의 끝, 처음, 가운데, 통째. 채운 틀이든 받을 때부터 값이 든 틀이든 새 글은 틀 안에 있다.
#[test]
fn replacing_in_a_value_stays_inside() {
    let cases = [(3, 6, "김철수", "교장 김철수"), (0, 2, "교감", "교감 홍길동"), (1, 4, "육부 ", "교육부 길동"), (0, 6, "이몽룡", "이몽룡"), (0, 6, "", "")];
    for (i, (a, b, t, value)) in cases.into_iter().enumerate() {
        let old: String = VALUE.chars().skip(a).take(b - a).collect();
        share(i, 5, |o, p, form| {
            let (s, want) = first(form);
            let cmd = replace(p, s + a, s + b, t, &old);
            let mut e = open(o);
            e.apply(&[insert(p, s, VALUE)], 0).expect("치기");
            e.apply(std::slice::from_ref(&cmd), 5_000).expect("바꾸기");
            there_and_back(&mut e, o, p, &want(value));
            let o = filled(o, p, form);
            let mut e = open(&o);
            e.apply(&[cmd], 0).expect("받은 값 바꾸기");
            there_and_back(&mut e, &o, p, &want(value));
        });
    }
}

/// 틀에 맞붙은 이름표와 뒷글을 바꾸면 새 글은 틀 밖에 있다. 틀이 비었든 찼든.
#[test]
fn replacing_beside_a_slot_stays_outside() {
    each(|o, p, form| {
        let (s, _) = first(form);
        for (o, value) in [(o.to_vec(), ""), (filled(o, p, form), VALUE)] {
            let end = s + value.chars().count();
            if s > 0 {
                let mut e = open(&o);
                e.apply(&[replace(p, 0, s, "이름은 ", form.0)], 0).expect("이름표 바꾸기");
                there_and_back(&mut e, &o, p, &(format!("이름은 {value}{}", form.2), vec![value.into()]));
            }
            if !form.2.is_empty() {
                let mut e = open(&o);
                e.apply(&[replace(p, end, end + 3, "님", form.2)], 0).expect("뒷글 바꾸기");
                there_and_back(&mut e, &o, p, &(format!("{}{value}님", form.0), vec![value.into()]));
            }
        }
    });
}

/// 고른 글 위에 새 글을 넣는 세 길: 한 번에, 한 글자씩, 조합으로(고른 글이 먼저 지워진다).
fn overwrite(e: &mut DocEngine, p: &TextPos, a: usize, b: usize, text: &str, how: usize) {
    let letters: Vec<String> = text.chars().map(String::from).collect();
    if how == 0 {
        e.apply(&[delete(p, a, b), insert(p, a, text)], 0).expect("덮어쓰기");
        return;
    }
    for (i, t) in letters.iter().enumerate() {
        let now = 1_500 * i as u64;
        match (how, i) {
            (1, 0) => drop(e.apply(&[delete(p, a, b), insert(p, a, t)], now).expect("덮어쓰기")),
            (1, _) => drop(e.apply(&[insert(p, a + i, t)], now).expect("이어 치기")),
            _ => {
                if i == 0 {
                    // 화면은 고른 글을 지우며 그 자리에 이어 넣겠다고 알린다.
                    e.apply(&[delete(p, a, b), insert(p, a, "")], now).expect("고른 글 지우기");
                }
                for t in ["ㅇ", t] {
                    e.compose(&at(p, a + i), t).expect("조합");
                }
                e.apply(&[insert(p, a + i, t)], now + 10).expect("확정");
            }
        }
    }
}

/// 틀에 맞붙은 바깥 글을 골라 덮어쓰면 새 글은 틀 밖에 있다. 뒤이어 틀에 치면 틀에 든다.
#[test]
fn overwriting_beside_a_slot_stays_outside() {
    for how in 0..3 {
        each(|o, p, form| {
            let (s, _) = first(form);
            for (o, value) in [(o.to_vec(), ""), (filled(o, p, form), VALUE)] {
                let end = s + value.chars().count();
                if s > 0 {
                    let mut e = open(&o);
                    overwrite(&mut e, p, 0, s, "이름은", how);
                    there_and_back(&mut e, &o, p, &(format!("이름은{value}{}", form.2), vec![value.into()]));
                    // 다시 한 뒤에 이어 쳐도, 한 글자 물리고 쳐도 이름표에 붙는다.
                    let mut e = open(&o);
                    overwrite(&mut e, p, 0, s, "이름은", how);
                    e.apply(&[delete(p, 2, 3)], 9_000).expect("물리기");
                    e.apply(&[insert(p, 2, "표")], 12_000).expect("다시 치기");
                    there_and_back(&mut e, &o, p, &(format!("이름표{value}{}", form.2), vec![value.into()]));
                }
                if !form.2.is_empty() {
                    let mut e = open(&o);
                    overwrite(&mut e, p, end, end + 3, "께서", how);
                    there_and_back(&mut e, &o, p, &(format!("{}{value}께서", form.0), vec![value.into()]));
                    // 뒷글의 앞부분만.
                    let mut e = open(&o);
                    overwrite(&mut e, p, end, end + 1, "님", how);
                    there_and_back(&mut e, &o, p, &(format!("{}{value}님귀하", form.0), vec![value.into()]));
                }
                // 틀의 값을 통째로, 그리고 값의 처음과 끝을.
                if !value.is_empty() {
                    for (a, b, t, now) in [(0, 6, "이몽룡", "이몽룡"), (0, 2, "교감", "교감 홍길동"), (3, 6, "성춘향", "교장 성춘향")] {
                        let mut e = open(&o);
                        overwrite(&mut e, p, s + a, s + b, t, how);
                        there_and_back(&mut e, &o, p, &first(form).1(now));
                    }
                }
            }
        });
    }
}

/// 덮어쓴 뒤 Tab이나 `/채울곳`으로 그 틀에 들면 이어 친 글은 틀에 든다. 가지 않고 이어 친 글은 틀 밖에 있다.
#[test]
fn a_slot_entered_after_overwriting_beside_it_takes_the_text() {
    for how in 0..3 {
        share(how, 3, |o, p, form| {
            let (s, _) = first(form);
            let ask = |e: &DocEngine, o: usize, back, empty| e.slot_from(Some(&at(p, o)), None, back, empty).expect("채울 곳").map(|x| (x.start.offset as usize, x.moved));
            if s > 0 {
                for empty in [false, true] {
                    let mut e = open(o);
                    overwrite(&mut e, p, 0, s, "이름은", how);
                    assert_eq!(e.slot_to(Some(&at(p, 3)), None, false, empty).expect("채울 곳").map(|x| (x.start, x.moved)), Some((at(p, 3), true)), "가기");
                    assert_eq!(ask(&e, 3, false, empty), Some((3, false)), "이제 틀 안이다");
                    e.apply(&[insert(p, 3, "홍")], 9_000).expect("치기");
                    there_and_back(&mut e, o, p, &(format!("이름은홍{}", form.2), vec!["홍".into()]));
                }
                // 묻기만 하면 이어 치던 자리가 그대로다.
                let mut e = open(o);
                overwrite(&mut e, p, 0, s, "이름은", how);
                assert_eq!(ask(&e, 3, false, false), Some((3, true)), "묻기");
                e.slot_from(None, None, false, true).expect("남은 수");
                e.apply(&[insert(p, 3, "표")], 9_000).expect("이어 치기");
                there_and_back(&mut e, o, p, &(format!("이름은표{}", form.2), vec![String::new()]));
            }
            // 틀 뒤의 글을 골라 지운 자리에서는 그 틀이 앞에 있다. 뒤에 더 없으면 지금처럼 그대로 둔다.
            if !form.2.is_empty() {
                let mut e = open(o);
                e.apply(&[delete(p, s, s + 3), insert(p, s, "")], 0).expect("골라 지우기");
                assert_eq!(e.slot_to(Some(&at(p, s)), None, false, false).expect("채울 곳").map(|x| x.moved), Some(false), "뒤");
                e.apply(&[insert(p, s, "님")], 2_000).expect("이어 치기");
                assert_eq!(seen(e.core_for_test(), p), (format!("{}님", form.0), vec![String::new()]), "그대로 틀 밖");
                let mut e = open(o);
                e.apply(&[delete(p, s, s + 3), insert(p, s, "")], 0).expect("골라 지우기");
                assert_eq!(e.slot_to(Some(&at(p, s)), None, true, false).expect("채울 곳").map(|x| (x.start, x.moved)), Some((at(p, s), true)), "앞");
                e.apply(&[insert(p, s, "홍")], 2_000).expect("치기");
                there_and_back(&mut e, o, p, &(format!("{}홍", form.0), vec!["홍".into()]));
            }
        });
    }
}

/// 각주 번호와 틀이 한 자리에 모여도 덮어쓴 글은 지운 글이 있던 자리에 든다: 번호와 틀 사이, 틀과 번호의 뒤, 번호 뒤의 틀 안. 고른 글을
/// 지운 커서는 번호 뒤라고 답한다(그래서 이어 누른 Backspace는 번호를 지운다). 본문에서는 rhwp가 이런 자리의 글을 지우지 못해 막힌다.
#[test]
fn text_between_a_note_number_and_a_slot_is_overwritten_in_place() {
    /// (꼴, 값이 들었는가, 각주의 자리, 고른 글, 뒤의 문단, 틀의 글)
    type Case = (Form, bool, usize, (usize, usize), &'static str, &'static str);
    let cases: [Case; 4] = [
        (("성명: ", &["이름"], " 귀하"), false, 2, (2, 4), "성명김하 귀하", ""),
        (("성명: ", &["이름"], " 귀하"), true, 2, (2, 4), "성명김하교장 홍길동 귀하", VALUE),
        (("", &["이름"], " 귀하"), true, 6, (6, 8), "교장 홍길동김하하", VALUE),
        (("성명: ", &["이름"], ""), true, 4, (4, 10), "성명: 김하", "김하"),
    ];
    for kind in [Kind::Hwp, Kind::Hwpx] {
        for (form, full, note, (a, b), text, value) in cases {
            let (o, p) = doc(At::Cell, kind, form);
            let mut e = open(&if full { filled(&o, &p, form) } else { o });
            let core = e.core_mut_for_test();
            core.insert_footnote_by_path_native(0, p.para as usize, &path(&p), note).expect("각주");
            let o = export(core, kind);
            for how in 0..3 {
                let what = format!("{kind:?} {form:?} {full} 길 {how}");
                let mut e = open(&o);
                let k = para(e.core_for_test(), &p).controls.iter().position(|c| matches!(c, Control::Footnote(_))).expect("각주") as u32;
                let behind = |offset: usize, after: Option<u32>, text: &str| match after {
                    Some(control) => EditCmd::InsertTextAfter { at: at(&p, offset), control, text: text.into() },
                    None => insert(&p, offset, text),
                };
                match how {
                    0 => drop(e.apply(&[delete(&p, a, b), behind(a, Some(k), "김하")], 0).expect(&what)),
                    1 => {
                        let r = e.apply(&[delete(&p, a, b), behind(a, Some(k), "김")], 0).expect(&what);
                        e.apply(&[behind(a + 1, r.caret.after, "하")], 10).expect(&what);
                    }
                    _ => {
                        let r = e.apply(&[delete(&p, a, b), insert(&p, a, "")], 0).expect(&what);
                        assert_eq!(r.caret.after, Some(k), "{what}: 번호 뒤");
                        for t in ["ㄱ", "김"] {
                            e.compose_at(&at(&p, a), r.caret.after, t).unwrap_or_else(|r| panic!("{what}: 조합 {r:?}"));
                        }
                        let r = e.apply(&[behind(a, r.caret.after, "김")], 10).expect(&what);
                        e.apply(&[behind(a + 1, r.caret.after, "하")], 20).expect(&what);
                    }
                }
                let at_note = para(e.core_for_test(), &p).control_text_positions()[k as usize];
                assert_eq!(at_note, note, "{what}: 번호의 자리");
                there_and_back(&mut e, &o, &p, &(text.into(), vec![value.into()]));
            }
        }
    }
}

/// 이름표의 끝을 Backspace로 지우고 치면, 덮어쓰던 자리가 아니므로 커서가 있는 틀에 든다. 틀을 누르고 쳐도 그렇다.
#[test]
fn a_plain_backspace_does_not_shut_the_slot() {
    each(|o, p, form| {
        let (s, _) = first(form);
        if s == 0 {
            return;
        }
        let want = (format!("성명:홍{}", form.2), vec!["홍".to_string()]);
        let mut e = open(o);
        e.apply(&[delete(p, s - 1, s)], 0).expect("Backspace");
        e.apply(&[insert(p, s - 1, "홍")], 2_000).expect("치기");
        there_and_back(&mut e, o, p, &want);
        let mut e = open(o);
        e.apply(&[delete(p, s - 1, s), insert(p, s - 1, "")], 0).expect("골라 지우기");
        let _ = e.hit(0, 1.0, 1.0).expect("누르기");
        e.apply(&[insert(p, s - 1, "홍")], 2_000).expect("치기");
        there_and_back(&mut e, o, p, &want);
    });
}

// ---- 여러 줄 ----

/// 붙인 여러 줄은 줄마다 넣기와 나누기로 온다(`ui/src/lib/edit/textCmds.ts`).
fn lines(p: &TextPos, offset: usize, text: &str) -> Vec<EditCmd> {
    let mut at = at(p, offset);
    let mut cmds = Vec::new();
    for (i, line) in text.split('\n').enumerate() {
        if i > 0 {
            cmds.push(EditCmd::SplitParagraph { at: at.clone() });
            at.offset = 0;
            match at.cell.last_mut() {
                Some(step) => step.para += 1,
                None => at.para += 1,
            }
        }
        if !line.is_empty() {
            cmds.push(EditCmd::InsertText { at: at.clone(), text: line.into() });
            at.offset += line.chars().count() as u32;
        }
    }
    cmds
}

/// `p`를 품은 본문 문단의 처음.
fn at_host(p: &TextPos) -> TextPos {
    TextPos { offset: 0, cell: vec![], ..p.clone() }
}

/// `p`가 든 목록(본문, 칸)의 문단 수.
fn siblings(core: &DocumentCore, p: &TextPos) -> u32 {
    let Some((step, up)) = p.cell.split_last() else { return core.document().sections[0].paragraphs.len() as u32 };
    let host = TextPos { cell: up.to_vec(), ..p.clone() };
    match &para(core, &host).controls[step.control as usize] {
        Control::Table(t) => t.cells[step.cell as usize].paragraphs.len() as u32,
        _ => 1,
    }
}

/// `p`에서 `n`번째 다음 문단의 처음.
fn after(p: &TextPos, n: u32) -> TextPos {
    let mut p = p.clone();
    match p.cell.last_mut() {
        Some(step) => step.para += n,
        None => p.para += n,
    }
    p
}

/// 틀의 값은 한 문단이다: 가운데의 Enter와 쪽 나누기는 막고 문서는 그대로다. 양 끝에서는 나눌 수 있으면 나누고 값은 틀에 남는다.
#[test]
fn a_value_is_not_split() {
    each(|o, p, form| {
        let (s, want) = first(form);
        let o = filled(o, p, form);
        let breaks = [split(p, s + 3), EditCmd::PageBreak { at: at(p, s + 3), on: true }];
        for cmd in breaks.iter().filter(|c| p.cell.is_empty() || matches!(c, EditCmd::SplitParagraph { .. })) {
            let mut e = open(&o);
            assert_eq!(e.apply(std::slice::from_ref(cmd), 0).expect_err("막힘").code, ErrorCode::PartLocked);
            // 고른 글을 지우고 누른 Enter도 통째로 되돌아간다.
            assert!(e.apply(&[delete(p, s + 1, s + 3), split(p, s + 1)], 0).is_err());
            assert_eq!(seen(e.core_for_test(), p), want(VALUE));
            assert!(save(&mut e) == o, "막힌 뒤의 저장본 = 받은 파일");
        }
        for offset in [s, s + 6] {
            let mut e = open(&o);
            if e.apply(&[split(p, offset)], 0).is_err() {
                continue;
            }
            let both: Vec<String> = [p.clone(), after(p, 1)].iter().flat_map(|p| seen(e.core_for_test(), p).1).filter(|t| !t.is_empty()).collect();
            assert_eq!(both, [VALUE], "{offset}에서 나눈 뒤");
            save(&mut e);
            undo_all(&mut e);
            assert!(save(&mut e) == o, "{offset}: 되돌린 저장본 = 받은 파일");
        }
    });
}

/// 값의 가운데에서 줄만 바꾸는 것(Shift+Enter)은 된다: 틀 안에 한 문단으로 남고 저장한 파일에도 그렇다. 막힌 Enter의 화면 글이 이것을 권한다.
#[test]
fn a_value_takes_a_line_break() {
    each(|o, p, form| {
        let (s, want) = first(form);
        let o = filled(o, p, form);
        let mut e = open(&o);
        e.apply(&[insert(p, s + 3, "\n")], 0).expect("줄 바꾸기");
        let broken = format!("{}\n{}", VALUE.chars().take(3).collect::<String>(), VALUE.chars().skip(3).collect::<String>());
        assert_eq!(seen(e.core_for_test(), p), want(&broken));
        let saved = save(&mut e);
        assert_eq!(seen(open(&saved).core_for_test(), p), want(&broken), "다시 연 저장본");
        undo_all(&mut e);
        assert!(save(&mut e) == o, "되돌린 저장본 = 받은 파일");
    });
}

/// 값의 가운데에 표를 만드는 것도 그 문단을 나누는 일이다: 막고 문서는 그대로다. 양 끝에서는 만들 수 있으면 만들고 값은 틀에 통째로 남는다.
#[test]
fn a_table_is_not_made_inside_a_value() {
    let table = |p: &TextPos, offset: usize| EditCmd::TableCreate { at: at(p, offset), rows: 2, cols: 2 };
    let made = std::cell::Cell::new(0);
    each(|o, p, form| {
        let (s, want) = first(form);
        let o = filled(o, p, form);
        // 글상자 안에는 아직 표를 만들지 않는다.
        let boxed = !p.cell.is_empty() && matches!(para(open(&o).core_for_test(), &at_host(p)).controls[p.cell[0].control as usize], Control::Shape(_));
        let shut = if boxed { ErrorCode::ZoneUnsupported } else { ErrorCode::PartLocked };
        for offset in 1..6 {
            let mut e = open(&o);
            assert_eq!(e.apply(&[table(p, s + offset)], 0).expect_err("막힘").code, shut, "{offset}");
            assert_eq!(seen(e.core_for_test(), p), want(VALUE));
            assert!(save(&mut e) == o, "막힌 뒤의 저장본 = 받은 파일");
        }
        for offset in [s, s + 6] {
            let mut e = open(&o);
            if e.apply(&[table(p, offset)], 0).is_err() {
                assert!(save(&mut e) == o, "{offset}: 막힌 뒤의 저장본 = 받은 파일");
                continue;
            }
            made.set(made.get() + 1);
            // 표 앞뒤로 문단이 셋까지 생긴다. 이 문서들의 뒤 문단에는 틀이 없다.
            let last = siblings(e.core_for_test(), p) - siblings(open(&o).core_for_test(), p);
            let values: Vec<String> = (0..=last).flat_map(|n| seen(e.core_for_test(), &after(p, n)).1).filter(|t| !t.is_empty()).collect();
            assert_eq!(values, [VALUE], "{offset}에 표를 만든 뒤");
            save(&mut e);
            undo_all(&mut e);
            assert!(save(&mut e) == o, "{offset}: 되돌린 저장본 = 받은 파일");
        }
    });
    assert!(made.get() > 0, "양 끝에서 만들 수 있는 곳이 있다");
}

/// 빈 틀로 끝나는 문단의 끝에 표를 만들면 틀은 이름표 곁에 남는다: 표는 그 아래에 서고, 표 아래에 쓴 글은 틀에 들지 않는다(Enter와 같다).
#[test]
fn a_table_made_at_an_empty_slot_leaves_the_slot_behind() {
    let made = std::cell::Cell::new(0);
    each(|o, p, form| {
        let (s, want) = first(form);
        if !form.2.is_empty() {
            return;
        }
        let mut e = open(o);
        if e.apply(&[EditCmd::TableCreate { at: at(p, s), rows: 2, cols: 2 }], 0).is_err() {
            assert!(save(&mut e) == o, "막힌 뒤의 저장본 = 받은 파일");
            return;
        }
        made.set(made.get() + 1);
        let old = guides(open(o).core_for_test(), p);
        let check = |e: &DocEngine, why: &str| {
            let core = e.core_for_test();
            assert_eq!((seen(core, p), guides(core, p)), (want(""), old.clone()), "{why}: 있던 문단");
            let table = para(core, &after(p, 1));
            assert!(matches!(table.controls[..], [Control::Table(_)]) && table.text.is_empty(), "{why}: 다음 문단이 표다");
        };
        check(&e, "화면");
        there_and_back(&mut e, o, p, &want(""));
        e.redo(9_000_000).expect("다시 하기").expect("다시 할 것");
        check(&e, "다시 한 화면");
        let below = after(p, 2);
        e.apply(&[insert(&below, 0, "표 아래")], 9_100_000).expect("표 아래에 쓰기");
        assert_eq!(seen(e.core_for_test(), &below), ("표 아래".to_string(), vec![]));
        check(&open(&save(&mut e)), "저장본");
        there_and_back(&mut e, o, p, &want(""));
    });
    assert!(made.get() > 0, "만들 수 있는 문서가 있다");
}

/// 틀에 붙인 여러 줄은 빈칸으로 이어 틀 안에 든다. 글은 하나도 잃지 않고, 잠긴 문단에서도 된다(문단을 나누지 않는다).
#[test]
fn many_lines_pasted_into_a_slot_are_joined() {
    let pasted = [("홍길동\n이몽룡", "홍길동 이몽룡", 1), ("홍길동\n", "홍길동", 0), ("홍\n\n길 \n동", "홍 길 동", 3)];
    for (i, (text, joined, told)) in pasted.into_iter().enumerate() {
        share(i, 3, |o, p, form| {
            let (s, want) = first(form);
            let mut e = open(o);
            let cmds = lines(p, s, text);
            let r = e.apply(&cmds, 0).expect("빈 틀에 붙이기");
            assert_eq!(r.caret.pos, at(p, s + joined.chars().count()), "커서는 붙인 글의 끝");
            assert_eq!(r.joined, told, "이은 줄 수");
            // 답에 실린 명령대로 글자를 세면 문단은 늘지 않고 붙인 글만큼만 는다.
            assert_eq!(r.ran.len(), cmds.len(), "정말 한 명령: {:?}", r.ran);
            let end = r.ran.iter().fold(s, |o, c| {
                let EditCmd::InsertText { at: put, text } = c else { panic!("나누지 않았다: {c:?}") };
                assert_eq!(*put, at(p, o), "이어서 넣는다");
                o + text.chars().count()
            });
            assert_eq!(end, s + joined.chars().count());
            there_and_back(&mut e, o, p, &want(joined));
            let o = filled(o, p, form);
            for (offset, value) in [(3, format!("교장 {joined}홍길동")), (6, format!("교장 홍길동{joined}"))] {
                // 찬 틀의 끝에 빈 틀이 맞붙어 있으면 빈 틀에 든다.
                if offset == 6 && form.1.len() > 1 {
                    continue;
                }
                let mut e = open(&o);
                e.apply(&lines(p, s + offset, text), 0).expect("값에 붙이기");
                there_and_back(&mut e, &o, p, &want(&value));
            }
            // 값을 골라 덮어 붙인다.
            let mut e = open(&o);
            let cmds: Vec<EditCmd> = std::iter::once(delete(p, s, s + 6)).chain(lines(p, s, text)).collect();
            let r = e.apply(&cmds, 0).expect("값을 덮어 붙이기");
            assert_eq!((r.ran.len(), &r.ran[..2]), (cmds.len(), &cmds[..2]), "앞의 것은 받은 그대로다");
            there_and_back(&mut e, &o, p, &want(joined));
        });
    }
    // 줄바꿈으로 시작하는 글을 값 가운데에.
    each(|o, p, form| {
        let (s, want) = first(form);
        let o = filled(o, p, form);
        let mut e = open(&o);
        e.apply(&lines(p, s + 2, "\n선생님"), 0).expect("값에 붙이기");
        there_and_back(&mut e, &o, p, &want("교장 선생님 홍길동"));
    });
}

/// 다른 문서에서 서식까지 복사한 두 가지: 가운데 맞춤인 굵은 세 문단과, 그 가운데 낱말 하나.
fn rich() -> [Rich; 2] {
    let mut e = open(&edit_fixture(EditFixture::Table));
    let start = TextPos { section: 0, para: 0, offset: 0, cell: vec![] };
    let mut cmds = lines(&start, 0, "홍길동\n가운데\n이몽룡\n");
    let end = TextPos { para: 2, offset: 3, ..start.clone() };
    let looks = (CharProps { bold: Some(true), ..CharProps::default() }, ParaProps { align: Some(Align::Center), ..ParaProps::default() });
    cmds.push(EditCmd::FormatChars { start: start.clone(), end: end.clone(), props: looks.0 });
    cmds.push(EditCmd::FormatParas { start: start.clone(), end: end.clone(), props: looks.1 });
    e.apply(&cmds, 0).expect("복사할 글");
    let word = (TextPos { para: 1, ..start.clone() }, TextPos { para: 1, offset: 2, ..start.clone() });
    [(start, end), word].map(|(from, to)| e.copy_rich(&from, &to).expect("복사").expect("복사한 것").0.away())
}

/// 서식까지 붙인 여러 줄도 이어져 틀 안에 든다. 글자 모양은 붙인 글에만 가고, 이은 줄은 제 문단이 아니므로 문단 모양은 버린다. 이어 치는 글은 붙이는
/// 자리의 모양이고, 문서에 없다고 알릴 것도 없다.
#[test]
fn rich_text_pasted_into_a_slot_is_joined_and_keeps_its_letters() {
    let [paras, word] = rich();
    let shape = |e: &DocEngine, p: &TextPos, i: usize| {
        let core = e.core_for_test();
        let id = para(core, p).char_shape_id_at(i).expect("모양");
        let s = &core.document().doc_info.char_shapes[id as usize];
        (s.bold, s.italic, s.text_color, s.base_size)
    };
    for (i, (clip, text, told)) in [(&paras, "홍길동 가운데 이몽룡", 2), (&word, "가운", 0)].into_iter().enumerate() {
        let n = text.chars().count();
        share(i, 2, |o, p, form| {
            let (s, want) = first(form);
            let full = filled(o, p, form);
            // (받은 파일, 붙일 자리, 지울 끝, 바라는 값).
            let mut todo = vec![(o, s, s, text.to_string())];
            todo.push((&full, s + 3, s + 3, format!("교장 {text}홍길동")));
            todo.push((&full, s + 1, s + 3, format!("교{text}홍길동")));
            todo.push((&full, s, s + 6, text.to_string()));
            if form.1.len() == 1 {
                todo.push((&full, s + 6, s + 6, format!("교장 홍길동{text}")));
            }
            for (o, from, to, value) in todo {
                let mut e = open(o);
                let clear: Vec<EditCmd> = (from < to).then(|| delete(p, from, to)).into_iter().collect();
                // 붙이지 않고 거기에 친 글의 모양.
                e.apply(&[clear.clone(), vec![insert(p, from, "글")]].concat(), 0).expect("치기");
                let place = shape(&e, p, from);
                undo_all(&mut e);

                let ps = para(e.core_for_test(), p).para_shape_id;
                let count = siblings(e.core_for_test(), p);
                let put = EditCmd::PasteRich { at: at(p, from), after: None, clip: 0, rich: Some(clip.clone()) };
                let r = e.apply(&[clear, vec![put]].concat(), 0).expect("붙이기");
                assert_eq!((&r.caret.pos, r.joined, r.left_out.len()), (&at(p, from + n), told, 0), "커서, 이은 줄, 뺀 것");
                assert_eq!((para(e.core_for_test(), p).para_shape_id, siblings(e.core_for_test(), p)), (ps, count), "문단은 그대로다");
                assert!(seen(e.core_for_test(), p) == want(&value), "{:?} != {:?}", seen(e.core_for_test(), p), want(&value));
                assert!((0..n).all(|i| shape(&e, p, from + i).0 || text.chars().nth(i) == Some(' ')), "붙인 글은 굵다");
                let old: Vec<bool> = (0..from).chain(from + n..s + value.chars().count()).map(|i| shape(&e, p, i).0).collect();
                assert!(!old.contains(&true), "있던 글은 그대로다 {old:?}");
                there_and_back(&mut e, o, p, &want(&value));

                // 이어 친 글도 틀 안에 붙이는 자리의 모양으로 든다.
                e.redo(9_000_000).expect("다시 하기").expect("다시 할 것");
                e.apply(&[insert(p, from + n, "글")], 9_100_000).expect("이어 치기");
                assert_eq!(shape(&e, p, from + n), place, "이어 친 글의 모양");
                let k = from - s + n;
                let typed: String = value.chars().take(k).chain(['글']).chain(value.chars().skip(k)).collect();
                there_and_back(&mut e, o, p, &want(&typed));
            }
        });
    }
}

/// 끝 표지에 예비 값이 든 문단은 나눌 수 없다: 막히고 문서는 그대로다. 나눌 수 있으면 되돌려 놓고 `false`다.
fn refused(e: &mut DocEngine, cmd: &EditCmd) -> bool {
    match e.apply(std::slice::from_ref(cmd), 0) {
        Ok(_) => {
            undo_all(e);
            false
        }
        Err(err) => {
            assert_eq!(err.code, ErrorCode::PartLocked);
            assert_eq!(undo_all(e), 0);
            true
        }
    }
}

/// 빈 틀로 끝나는 문단의 끝에서 줄을 바꾸면 틀은 제 문단에 남고, 다음 줄에 쓴 글(요약 넣기)은 틀에 들지 않는다.
#[test]
fn a_new_line_after_a_slot_leaves_the_slot_behind() {
    each(|o, p, form| {
        if !form.2.is_empty() {
            return;
        }
        let (s, want) = first(form);
        let next = after(p, 1);
        let mut e = open(o);
        if refused(&mut e, &split(p, s)) {
            return;
        }
        e.apply(&[split(p, s), insert(&next, 0, "요약"), split(&next, 2), insert(&after(p, 2), 0, "둘째")], 0).expect("줄 바꾸고 넣기");
        assert_eq!(seen(e.core_for_test(), &next), ("요약".into(), vec![]), "다음 줄");
        // 화면은 커서의 자리가 틀인지 보고 넣을 자리를 고른다(`insertLines.ts`).
        let mut slot = |at: &TextPos| e.caret_at(at, None).expect("커서").expect("네모").slot;
        assert_eq!((slot(&at(p, s)), slot(&next)), (true, false));
        assert_eq!(seen(e.core_for_test(), &after(p, 2)), ("둘째".into(), vec![]), "그다음 줄");
        assert_eq!(guides(open(&save(&mut e)).core_for_test(), p), guides(open(o).core_for_test(), p), "안내문");
        there_and_back(&mut e, o, p, &want(""));
        // 줄만 바꾸고, 앞의 틀을 채우고, 줄을 다시 붙인다.
        let mut e = open(o);
        e.apply(&[split(p, s)], 0).expect("줄 바꾸기");
        assert_eq!(seen(e.core_for_test(), &next), (String::new(), vec![]), "빈 줄");
        e.apply(&[insert(p, s, "홍")], 5_000).expect("앞 줄의 틀 채우기");
        e.apply(&[EditCmd::JoinWithPrevious { at: next.clone() }], 10_000).expect("줄 붙이기");
        there_and_back(&mut e, o, p, &want("홍"));
        // 문단의 처음에서 하는 쪽 나누기는 문단을 나누지 않는다.
        if p.cell.is_empty() && s > 0 {
            let mut e = open(o);
            e.apply(&[EditCmd::PageBreak { at: at(p, s), on: true }], 0).expect("쪽 나누기");
            e.apply(&[insert(&next, 0, "요약")], 5_000).expect("새 쪽에 넣기");
            assert_eq!(seen(e.core_for_test(), &next), ("요약".into(), vec![]), "새 쪽");
            there_and_back(&mut e, o, p, &want(""));
        }
    });
}

/// 틀로 시작하는 문단의 앞에 제 문단으로 넣는 글(`insertLines.ts`)은 먼저 나누고 앞 문단에 쓴다. 틀은 글과 함께 뒤에 남는다.
#[test]
fn a_new_line_before_a_slot_leaves_the_slot_behind() {
    each(|o, p, form| {
        if !form.0.is_empty() || form.2.is_empty() {
            return;
        }
        let mut e = open(o);
        if refused(&mut e, &split(p, 0)) {
            return;
        }
        e.apply(&[split(p, 0), insert(p, 0, "요약"), split(p, 2), insert(&after(p, 1), 0, "둘째")], 0).expect("나누고 넣기");
        assert_eq!(seen(e.core_for_test(), p), ("요약".into(), vec![]));
        assert_eq!(seen(e.core_for_test(), &after(p, 1)), ("둘째".into(), vec![]));
        assert_eq!(seen(e.core_for_test(), &after(p, 2)), seen(open(o).core_for_test(), p), "있던 문단");
        assert_eq!(guides(open(&save(&mut e)).core_for_test(), &after(p, 2)), guides(open(o).core_for_test(), p), "안내문");
        there_and_back(&mut e, o, p, &("요약".into(), vec![]));
    });
}

/// 값이 든 틀로 시작하는 문단의 맨 앞에 넣은 줄은 틀보다 앞의 문단이 된다. 값은 틀에 그대로 있다.
#[test]
fn lines_put_before_a_filled_slot_stay_before_it() {
    let opened = std::cell::Cell::new(0);
    each(|o, p, form| {
        let (s, want) = first(form);
        if s > 0 {
            return;
        }
        let o = filled(o, p, form);
        for text in ["회의 줄\n", "하나\n둘\n"] {
            let mut e = open(&o);
            match e.apply(&lines(p, 0, text), 0) {
                // 글만 열린 문단은 나눌 수 없다.
                Err(why) => {
                    assert_eq!(why.code, ErrorCode::PartLocked);
                    assert!(save(&mut e) == o, "막힌 뒤의 저장본 = 받은 파일");
                    continue;
                }
                Ok(_) => opened.set(opened.get() + 1),
            }
            let n = text.matches('\n').count();
            let check = |e: &DocEngine, why: &str| {
                for (i, line) in text.lines().enumerate() {
                    let (got, slots) = seen(e.core_for_test(), &after(p, i as u32));
                    assert_eq!((got.as_str(), slots.concat()), (line, String::new()), "{why}: {i}번째 줄");
                }
                assert_eq!(seen(e.core_for_test(), &after(p, n as u32)), want(VALUE), "{why}: 있던 문단");
            };
            check(&e, "화면");
            let saved = save(&mut e);
            check(&open(&saved), "저장본");
            assert_eq!(undo_all(&mut e), 1);
            assert!(save(&mut e) == o, "되돌린 저장본 = 받은 파일");
            e.redo(1_000_000).expect("다시 하기").expect("다시 할 것");
            check(&e, "다시 한 화면");
            undo_all(&mut e);
            assert!(save(&mut e) == o, "다시 되돌린 저장본 = 받은 파일");
        }
    });
    assert!(opened.get() > 0, "나눌 수 있는 문서가 하나는 있다");
}

// ---- 값의 모양과 되돌리기 기록 ----

/// 빈 틀에 친 글은 앞글이 아니라 틀의 모양이다.
#[test]
fn a_value_takes_the_look_of_its_slot() {
    each(|o, p, form| {
        let (s, want) = first(form);
        let red = |core: &DocumentCore, i: usize| {
            let id = para(core, p).char_shape_id_at(i).expect("모양");
            core.document().doc_info.char_shapes[id as usize].text_color == 0xff
        };
        let head: Vec<bool> = (0..s).map(|i| red(open(o).core_for_test(), i)).collect();
        for how in 0..2 {
            let mut e = open(o);
            for (i, t) in ["홍", "길"].into_iter().enumerate() {
                if how == 1 {
                    e.compose(&at(p, s + i), t).expect("조합");
                    assert!(!red(e.core_for_test(), s + i), "조합 중");
                }
                e.apply(&[insert(p, s + i, t)], i as u64 * 10).expect("치기");
            }
            let check = |core: &DocumentCore, why: &str| {
                assert_eq!((s..s + 2).map(|i| red(core, i)).collect::<Vec<_>>(), [false; 2], "{why}: 값의 모양");
                assert_eq!((0..s).map(|i| red(core, i)).collect::<Vec<_>>(), head, "{why}: 앞글의 모양");
            };
            check(e.core_for_test(), "화면");
            check(open(&save(&mut e)).core_for_test(), "저장본");
            there_and_back(&mut e, o, p, &want("홍길"));
        }
    });
}

/// 여느 모양인 글 `text` 하나만 든 문단과, 그 문단의 `offset`에 안내문 `guide`인 틀을 두고 글 `value`를 넣는 도구.
struct Bare {
    e: DocEngine,
    at: At,
    start: TextPos,
    plain: u32,
}

impl Bare {
    fn new(at: At, text: &str) -> Bare {
        let mut e = open(&edit_fixture(EditFixture::Table));
        let core = e.core_mut_for_test();
        let start = pos(core, at, 0);
        let (p, old) = (start.para as usize, para(core, &start).text.chars().count());
        match at {
            At::Body => core.delete_text_native(0, p, 0, old).map(drop),
            _ => core.delete_text_in_cell_by_path(0, p, &path(&start), 0, old).map(drop),
        }
        .expect("비우기");
        if !text.is_empty() {
            put(core, &start, text);
        }
        let plain = para(core, &start).char_shapes[0].char_shape_id;
        Bare { e, at, start, plain }
    }

    /// 틀을 넣고, 값에 `looks`를 차례로 입히며 얻은 모양 번호들을 준다.
    fn slot<const N: usize>(&mut self, offset: usize, guide: &str, value: &str, looks: [&str; N]) -> [u32; N] {
        let (core, start, p) = (self.e.core_mut_for_test(), &self.start, self.start.para as usize);
        match self.at {
            At::Body => core.insert_click_here_field_at(0, p, offset, guide, "", guide, true),
            _ => core.insert_click_here_field_at_by_path(0, p, &path(start), offset, guide, "", guide, true),
        }
        .expect("누름틀");
        put(core, &TextPos { offset: offset as u32, ..start.clone() }, value);
        let end = offset + value.chars().count();
        looks.map(|look| {
            match self.at {
                At::Body => core.apply_char_format_native(0, p, offset, end, look).map(drop),
                _ => core.apply_char_format_in_cell_by_path(0, p, &path(start), offset, end, look).map(drop),
            }
            .expect("모양");
            para(core, start).char_shape_id_at(offset).expect("모양")
        })
    }

    fn para(&mut self) -> &mut Paragraph {
        para_mut(self.e.core_mut_for_test(), &self.start)
    }

    fn export(mut self, kind: Kind) -> (Vec<u8>, TextPos) {
        (export(self.e.core_mut_for_test(), kind), self.start)
    }
}

fn run(start_pos: u32, char_shape_id: u32) -> CharShapeRef {
    CharShapeRef { start_pos, char_shape_id }
}

const GUIDE_LOOK: &str = r##"{"bold":false,"textColor":"#ff0000","italic":true}"##;

/// `앞글[이름][값]`: 첫 틀은 비었고 둘째 틀에는 값이 있다. 표지마다 글자 모양이 다르다: 첫 틀의 끝 표지는 굵게, 둘째 틀의 시작 표지는 여느 모양,
/// 값은 밑줄. 답은 파일, 문단의 처음, 굵게와 밑줄의 모양 번호.
fn beside_a_filled_slot(at: At, kind: Kind, before: &str) -> (Vec<u8>, TextPos, (u32, u32)) {
    let mut d = Bare::new(at, before);
    let s = before.chars().count();
    // 굵게는 표지에만 쓴다.
    let [_, red] = d.slot(s, "이름", "이름", [r#"{"bold":true}"#, GUIDE_LOOK]);
    let [bold, lined] = d.slot(s + 2, "직책", "값", [r#"{"bold":true}"#, r#"{"bold":false,"underline":true}"#]);
    let (plain, p) = (d.plain, d.para());
    let (guide, value) = (p.char_offsets[s], p.char_offsets[s + 2]);
    p.char_shapes = vec![run(0, plain), run(guide, red), run(guide + 2, bold), run(guide + 10, plain), run(value, lined)];
    assert_eq!(value, guide + 18, "표지 둘이 값 앞에 있다");
    let (o, start) = d.export(kind);
    let again = open(&o);
    assert_eq!(seen(again.core_for_test(), &start), (format!("{before}값"), vec![String::new(), "값".into()]), "만든 문서");
    let p = para(again.core_for_test(), &start);
    let ids: Vec<u32> = p.char_shapes.iter().map(|r| r.char_shape_id).collect();
    let [.., bold, _, lined] = ids[..] else { panic!("구간 {ids:?}") };
    (o, start, (bold, lined))
}

/// 맞붙은 두 틀의 표지에 저마다 글자 모양이 있어도, 첫 틀에 친 글은 한 모양이고 뒤 표지의 모양은 표지를 따라간다. 여덟 글자를 넘으면 친 글이 뒤
/// 표지의 옛 자리에 닿는다.
#[test]
fn the_looks_of_the_marks_behind_move_with_the_text() {
    let mut bad = Vec::new();
    for (place, kind) in [At::Body, At::Cell].into_iter().flat_map(|place| KINDS.map(|kind| (place, kind))) {
        for before in ["", "성명: "] {
            let (o, p, (bold, lined)) = beside_a_filled_slot(place, kind, before);
            let s = before.chars().count();
            for typed in [&["가", "나"][..], &["가나다라마바사아자차카타"], &["가", "나다라마바사아자차카타"]] {
                let run = || {
                    let mut e = open(&o);
                    let mut n = 0;
                    let in_order = |e: &DocEngine, why: &str| {
                        let runs = &para(e.core_for_test(), &p).char_shapes;
                        assert!(runs.is_sorted_by_key(|r| r.start_pos), "{why}: 구간의 차례 {runs:?}");
                    };
                    for (i, t) in typed.iter().enumerate() {
                        e.compose(&at(&p, s + n), t).expect("조합");
                        in_order(&e, "조합 중");
                        e.apply(&[insert(&p, s + n, t)], i as u64 * 10).expect("치기");
                        in_order(&e, "친 뒤");
                        n += t.chars().count();
                    }
                    let q = para(e.core_for_test(), &p);
                    let ids: Vec<_> = (s..=s + n).map(|i| q.char_shape_id_at(i)).collect();
                    let want: Vec<_> = (0..n).map(|_| Some(bold)).chain([Some(lined)]).collect();
                    assert_eq!(ids, want, "친 글과 값의 모양");
                    there_and_back(&mut e, &o, &p, &(format!("{before}{}값", typed.concat()), vec![typed.concat(), "값".into()]));
                };
                if let Err(e) = std::panic::catch_unwind(run) {
                    let why = e.downcast_ref::<String>().cloned().or_else(|| e.downcast_ref::<&str>().map(|s| s.to_string()));
                    bad.push(format!("{place:?} {kind:?} {before:?} {typed:?}: {}", why.unwrap_or_default()));
                }
            }
        }
    }
    assert!(bad.is_empty(), "36벌 가운데 {}벌:\n{}", bad.len(), bad.join("\n"));
}

/// `앞글[값]뒤글`, `more`면 그 뒤에 빈 틀이 하나 더 있다. 값만 굵고 표지와 뒤글은 여느 모양이다. 뒤의 빈 틀에는 안내문의 구간과 그 뒤 구간이 겹쳐
/// 있다. 답은 파일, 문단의 처음, 굵게와 여느 모양의 번호.
fn a_bold_value(at: At, kind: Kind, before: &str, after: &str, more: bool) -> (Vec<u8>, TextPos, (u32, u32)) {
    let mut d = Bare::new(at, &format!("{before}{after}"));
    let (s, len) = (before.chars().count(), before.chars().count() + after.chars().count());
    let guide = more.then(|| d.slot(len, "직책", "직책", [GUIDE_LOOK]));
    let [bold] = d.slot(s, "이름", "값", [r#"{"bold":true}"#]);
    let (plain, p) = (d.plain, d.para());
    let value = p.char_offsets[s];
    p.char_shapes = vec![run(0, plain), run(value, bold), run(value + 1, plain)];
    if let Some([red]) = guide {
        let u = p.char_offsets[len + 1];
        p.char_shapes.extend([run(u, red), run(u + 2, plain)]);
    }
    let (o, start) = d.export(kind);
    let again = open(&o);
    let values = std::iter::once("값".to_string()).chain(more.then(String::new)).collect();
    assert_eq!(seen(again.core_for_test(), &start), (format!("{before}값{after}"), values), "만든 문서");
    let p = para(again.core_for_test(), &start);
    let ids = (p.char_shape_id_at(s).expect("값"), p.char_shapes.last().expect("뒤글").char_shape_id);
    assert_ne!(ids.0, ids.1, "값과 뒤글의 모양");
    assert_eq!(p.char_shapes.windows(2).filter(|w| w[0].start_pos == w[1].start_pos).count(), more as usize, "겹친 구간 {:?}", p.char_shapes);
    (o, start, ids)
}

/// 떨어진 것을 모두 모아 말한다.
#[derive(Default)]
struct Tally(usize, Vec<String>);

impl Tally {
    fn check(&mut self, what: String, f: impl FnOnce()) {
        self.0 += 1;
        if let Err(e) = std::panic::catch_unwind(std::panic::AssertUnwindSafe(f)) {
            let why = e.downcast_ref::<String>().cloned().or_else(|| e.downcast_ref::<&str>().map(|s| s.to_string()));
            self.1.push(format!("{what}: {}", why.unwrap_or_default()));
        }
    }

    fn end(self) {
        assert!(self.1.is_empty(), "{}벌 가운데 {}벌:\n{}", self.0, self.1.len(), self.1.join("\n"));
    }
}

/// 값 끝에 이어 친 글은 값의 모양이다. 뒤에 글이 이어지고 끝 표지부터 모양이 달라도 그렇고, 뒤글의 모양은 그대로다.
#[test]
fn typing_at_the_end_of_a_value_keeps_the_look_of_the_value() {
    let mut all = Tally::default();
    for (place, kind) in [At::Body, At::Cell].into_iter().flat_map(|place| KINDS.map(|kind| (place, kind))) {
        for (before, after, more) in [("", " 귀하", false), ("성명: ", " 귀하", true), ("성명: ", "", false)] {
            let (o, p, (bold, plain)) = a_bold_value(place, kind, before, after, more);
            let (s, behind) = (before.chars().count(), after.chars().count());
            for (typed, compose) in [(&["가", "나", "다"][..], false), (&["가", "나"], true), (&["가나다라마바사아자차카타"], true), (&["가\t나", "\t"], false)] {
                all.check(format!("{place:?} {kind:?} {before:?} {after:?} {typed:?} 조합 {compose}"), || {
                    let mut e = open(&o);
                    let check = |core: &DocumentCore, n: usize, why: &str| {
                        let q = para(core, &p);
                        let ids: Vec<_> = (s..q.text.chars().count()).map(|i| q.char_shape_id_at(i)).collect();
                        let want: Vec<_> = std::iter::repeat_n(Some(bold), 1 + n).chain(std::iter::repeat_n(Some(plain), behind)).collect();
                        assert_eq!(ids, want, "{why}: 값과 뒤글의 모양 {:?}", q.char_shapes);
                    };
                    let mut n = 0;
                    for (i, t) in typed.iter().enumerate() {
                        if compose {
                            e.compose(&at(&p, s + 1 + n), "ㅎ").expect("조합");
                            e.compose(&at(&p, s + 1 + n), t).expect("조합");
                            check(e.core_for_test(), n + t.chars().count(), "조합 중");
                        }
                        e.apply(&[insert(&p, s + 1 + n, t)], i as u64 * 10).expect("치기");
                        n += t.chars().count();
                        check(e.core_for_test(), n, "친 뒤");
                    }
                    check(open(&save(&mut e)).core_for_test(), n, "저장본");
                    let values = std::iter::once(format!("값{}", typed.concat())).chain(more.then(String::new)).collect();
                    there_and_back(&mut e, &o, &p, &(format!("{before}값{}{after}", typed.concat()), values));
                });
            }
        }
    }
    all.end();
}

/// 값이 링크나 날짜 코드로 끝나는 틀 `앞글[값 [코드 글]]뒤글`. 코드의 글만 파랑·밑줄이고, 여느 모양이 `late`면 틀의 끝 표지부터, 아니면 코드의 끝
/// 표지부터 다시 시작한다. 답은 파일, 문단의 처음, (코드 글과 여느 모양의 번호).
fn ending_in_a_code(at: At, kind: Kind, code: FieldType, (before, value, after): (&str, &str, &str), late: bool) -> (Vec<u8>, TextPos, (u32, u32)) {
    let mut d = Bare::new(at, &format!("{before}{after}"));
    let (s, n) = (before.chars().count(), value.chars().count());
    let [blue] = d.slot(s, "연락처", value, [r##"{"underline":true,"textColor":"#0000ff"}"##]);
    let (plain, p) = (d.plain, d.para());
    // 코드는 값의 마지막 두 글자를 품는다.
    let (from, to) = (s + n - 2, s + n);
    let slot = p.field_ranges[0].control_idx;
    let (id, command) = match code {
        FieldType::Hyperlink => (*b"%hlk", "http\\://example.com;1;0;0;"),
        _ => (*b"%dte", "%Y-%m-%d"),
    };
    let inner = Field { field_type: code, ctrl_id: u32::from_be_bytes(id), field_id: 77, command: command.into(), ..Default::default() };
    p.ctrl_data_records.resize(p.controls.len(), None);
    p.controls.insert(slot + 1, Control::Field(inner));
    p.ctrl_data_records.insert(slot + 1, None);
    let mut range = p.field_ranges[0].clone();
    (range.start_char_idx, range.end_char_idx, range.control_idx) = (from, to, slot + 1);
    p.field_ranges.iter_mut().filter(|r| r.control_idx > slot).for_each(|r| r.control_idx += 1);
    // 안쪽 필드가 먼저 끝난다. 읽을 때처럼 바깥 틀이 안의 표지 하나를 센다.
    p.field_ranges[0].inner_slot_count = 1;
    p.field_ranges.insert(0, range);
    for (i, o) in p.char_offsets.iter_mut().enumerate() {
        *o += if i >= to { 16 } else if i >= from { 8 } else { 0 };
    }
    p.char_count += 16;
    let u = p.char_offsets[from];
    p.char_shapes = vec![run(0, plain), run(u, blue), run(u + if late { 10 } else { 2 }, plain)];
    let (o, start) = d.export(kind);
    let again = open(&o);
    assert_eq!(seen(again.core_for_test(), &start), (format!("{before}{value}{after}"), vec![value.into(), tail(value, 2)]), "만든 문서");
    assert_eq!(codes(again.core_for_test(), &start), [(code, from, to)], "코드의 범위");
    let p = para(again.core_for_test(), &start);
    let ids = (p.char_shape_id_at(from).expect("코드 글"), p.char_shapes[0].char_shape_id);
    assert_eq!(runs(again.core_for_test(), &start), [(0, ids.1), (u, ids.0), (u + if late { 10 } else { 2 }, ids.1)], "받은 구간");
    (o, start, ids)
}

/// 글의 마지막 `n`글자.
fn tail(text: &str, n: usize) -> String {
    text.chars().skip(text.chars().count() - n).collect()
}

/// 누름틀이 아닌 필드의 종류와 범위.
fn codes(core: &DocumentCore, p: &TextPos) -> Vec<(FieldType, usize, usize)> {
    let p = para(core, p);
    let other = |r: &rhwp::model::paragraph::FieldRange| match &p.controls[r.control_idx] {
        Control::Field(f) if f.field_type != FieldType::ClickHere => Some((f.field_type, r.start_char_idx, r.end_char_idx)),
        _ => None,
    };
    p.field_ranges.iter().filter_map(other).collect()
}

/// 값이 링크나 날짜 코드로 끝나면 값 끝에 친 글은 그 코드 밖, 틀 안이다. 그래서 코드 글의 모양을 잇지 않는다. 되돌리거나 조합하다 비우면 저장본은
/// 받은 파일이다.
#[test]
fn typing_behind_a_code_that_ends_a_value_does_not_take_its_look() {
    let mut all = Tally::default();
    for (place, kind) in [At::Body, At::Cell].into_iter().flat_map(|place| KINDS.map(|kind| (place, kind))) {
        for (code, form, late) in [
            (FieldType::Hyperlink, ("", "주소", ""), false),
            (FieldType::Hyperlink, ("연락처: ", "메일 주소", ""), false),
            (FieldType::Hyperlink, ("연락처: ", "주소", " 로"), false),
            (FieldType::Hyperlink, ("", "주소", ""), true),
            (FieldType::Date, ("", "3월 1일", ""), false),
            (FieldType::Date, ("날짜: ", "1일", " 까지"), false),
        ] {
            let name = format!("{place:?} {kind:?} {code:?} {form:?} {late}");
            let made = std::panic::catch_unwind(|| ending_in_a_code(place, kind, code, form, late));
            all.check(format!("{name} 만들기"), || {
                let _ = made.as_ref().map_err(|e| e.downcast_ref::<String>().cloned().unwrap_or_default()).unwrap();
            });
            let Ok((o, p, (blue, plain))) = made else { continue };
            let (before, value, after) = form;
            let end = before.chars().count() + value.chars().count();
            for (typed, compose) in [(&["가", "나"][..], false), (&[" (내선 12)"], false), (&["가", "나"], true)] {
                all.check(format!("{name} {typed:?} 조합 {compose}"), || {
                    let mut e = open(&o);
                    let check = |core: &DocumentCore, n: usize, why: &str| {
                        let q = para(core, &p);
                        assert_eq!(codes(core, &p), [(code, end - 2, end)], "{why}: 코드의 범위");
                        if !late {
                            let ids: Vec<_> = (end - 2..q.text.chars().count()).map(|i| q.char_shape_id_at(i)).collect();
                            let want: Vec<_> = [Some(blue); 2].into_iter().chain(std::iter::repeat_n(Some(plain), n + after.chars().count())).collect();
                            assert_eq!(ids, want, "{why}: 코드 글, 친 글, 뒤글의 모양 {:?}", q.char_shapes);
                        }
                    };
                    let mut n = 0;
                    for (i, t) in typed.iter().enumerate() {
                        if compose {
                            e.compose(&at(&p, end + n), "ㅎ").expect("조합");
                            e.compose(&at(&p, end + n), t).expect("조합");
                            check(e.core_for_test(), n + t.chars().count(), "조합 중");
                        }
                        e.apply(&[insert(&p, end + n, t)], i as u64 * 10).expect("치기");
                        n += t.chars().count();
                        check(e.core_for_test(), n, "친 뒤");
                    }
                    check(open(&save(&mut e)).core_for_test(), n, "저장본");
                    there_and_back(&mut e, &o, &p, &(format!("{before}{value}{}{after}", typed.concat()), vec![format!("{value}{}", typed.concat()), tail(value, 2)]));
                });
            }
            all.check(format!("{name} 조합하다 비움"), || {
                let mut e = open(&o);
                let was = runs(e.core_for_test(), &p);
                for t in ["ㅎ", "하", ""] {
                    e.compose(&at(&p, end), t).expect("조합");
                }
                assert_eq!(runs(e.core_for_test(), &p), was, "비운 뒤의 구간");
                assert!(save(&mut e) == o, "비운 저장본 = 받은 파일");
            });
        }
    }
    all.end();
}

fn runs(core: &DocumentCore, p: &TextPos) -> Vec<(u32, u32)> {
    para(core, p).char_shapes.iter().map(|r| (r.start_pos, r.char_shape_id)).collect()
}

/// 문단 끝의 틀을 몇 번을 비우고 채우고 되돌려도, 뒤 표지의 구간은 글이 는 만큼만 옮겨 간다.
#[test]
fn the_runs_behind_a_slot_at_the_end_do_not_drift() {
    let mut all = Tally::default();
    for (place, kind) in [At::Body, At::Cell].into_iter().flat_map(|place| KINDS.map(|kind| (place, kind))) {
        // 채워 받은 틀. 값의 모양은 시작 표지부터이고 끝 표지부터 다르다.
        for before in ["", "성명: "] {
            all.check(format!("{place:?} {kind:?} {before:?} 채워 받음"), || {
                let mut d = Bare::new(place, before);
                let s = before.chars().count();
                let [bold] = d.slot(s, "이름", "홍길동", [r#"{"bold":true}"#]);
                let (plain, q) = (d.plain, d.para());
                q.char_shapes = vec![run(0, bold), run(q.char_offsets[s] + 3, plain)];
                let (o, p) = d.export(kind);
                let mut e = open(&o);
                let was = runs(e.core_for_test(), &p);
                let mut seen_runs = Vec::new();
                for i in 0..4 {
                    e.apply(&[delete(&p, s, s + 3)], i * 20_000).expect("비우기");
                    // 다른 곳을 고치고 오면 지운 자리를 기억하지 않는다.
                    e.apply(&[insert(&TextPos { section: 0, para: 0, offset: 0, cell: vec![] }, 0, "가")], i * 20_000 + 5_000).expect("다른 고침");
                    e.compose(&at(&p, s), "ㄱ").expect("조합");
                    e.compose(&at(&p, s), "김").expect("조합");
                    e.apply(&[insert(&p, s, "김철수")], i * 20_000 + 10_000).expect("채우기");
                    seen_runs.push(runs(e.core_for_test(), &p));
                }
                assert!(seen_runs.iter().all(|r| *r == seen_runs[0]), "채울 때마다 {seen_runs:?}");
                let end = para(e.core_for_test(), &p).char_offsets[s] + 3;
                assert!(seen_runs[0].iter().all(|r| r.0 <= end), "끝 표지는 {end}에 있다 {seen_runs:?}");
                there_and_back(&mut e, &o, &p, &(format!("{before}김철수"), vec!["김철수".into()]));
                undo_all(&mut e);
                assert_eq!(runs(e.core_for_test(), &p), was, "되돌린 뒤");
            });
        }
        // 맞붙은 빈 틀 둘. 두 틀의 끝 표지만 굵다.
        all.check(format!("{place:?} {kind:?} 빈 틀 둘"), || {
            let mut d = Bare::new(place, "");
            let [bold, red] = d.slot(0, "이름", "이름", [r#"{"bold":true}"#, GUIDE_LOOK]);
            d.slot(2, "직책", "직책", [GUIDE_LOOK]);
            let (plain, q) = (d.plain, d.para());
            let (a, b) = (q.char_offsets[0], q.char_offsets[2]);
            q.char_shapes = vec![run(0, plain), run(a, red), run(a + 2, bold), run(a + 10, plain), run(b, red), run(b + 2, bold)];
            let (o, p) = d.export(kind);
            let mut e = open(&o);
            let was = runs(e.core_for_test(), &p);
            let [(0, plain), (8, red), (8, bold), (16, _), (24, _), (24, _)] = was[..] else { panic!("받은 구간 {was:?}") };
            assert!(red != bold && bold != plain, "받은 구간 {was:?}");
            e.apply(&[insert(&p, 0, "김철수")], 0).expect("채우기");
            assert_eq!(runs(e.core_for_test(), &p), [(0, plain), (8, bold), (19, plain), (27, bold)], "뒤 표지의 구간");
            there_and_back(&mut e, &o, &p, &("김철수".into(), vec!["김철수".into(), String::new()]));
            undo_all(&mut e);
            assert_eq!(runs(e.core_for_test(), &p), was, "되돌린 뒤");
        });
        // 비어 있는 채로 받은 틀(혼자, 앞글, 맞붙은 둘).
        for form in FORMS.into_iter().filter(|f| f.2.is_empty()) {
            all.check(format!("{place:?} {kind:?} {form:?} 비어 받음"), || {
                let (o, p) = doc(place, kind, form);
                let (s, want) = first(form);
                let mut e = open(&o);
                let was = runs(e.core_for_test(), &p);
                e.apply(&[insert(&p, s, "김철수")], 0).expect("채우기");
                let filled = runs(e.core_for_test(), &p);
                assert!(filled.iter().all(|r| r.0 < para(e.core_for_test(), &p).char_count), "문단 안 {filled:?}");
                for _ in 0..3 {
                    e.undo(9_000_000).expect("되돌리기").expect("되돌릴 것");
                    assert_eq!(runs(e.core_for_test(), &p), was, "되돌린 뒤");
                    e.redo(9_000_000).expect("다시 하기").expect("다시 할 것");
                    assert_eq!(runs(e.core_for_test(), &p), filled, "다시 한 뒤");
                }
                there_and_back(&mut e, &o, &p, &want("김철수"));
            });
        }
    }
    all.end();
}

/// 낱말째 지운 것(Ctrl+Backspace, Ctrl+Delete)은 곧바로 이어도 저마다 되돌아간다.
#[test]
fn erased_words_come_back_one_by_one() {
    each(|o, p, form| {
        let (s, want) = first(form);
        let mut e = open(o);
        e.apply(&[insert(p, s, "가 나다 라마 바")], 0).expect("치기");
        // 가운데에서 앞 낱말, 뒤 낱말.
        for (i, cmd) in [delete(p, s + 2, s + 5), delete(p, s + 2, s + 5)].into_iter().enumerate() {
            e.apply(&[cmd], 10_000 + 100 * i as u64).expect("낱말 지우기");
        }
        for left in ["가 바", "가 라마 바", "가 나다 라마 바"] {
            assert_eq!(seen(e.core_for_test(), p), want(left));
            e.undo(20_000).expect("되돌리기").expect("되돌릴 것");
        }
        assert!(save(&mut e) == o, "되돌린 저장본 = 받은 파일");
    });
}

/// 누르고 있는 Backspace는 한 번에 되돌아가고, 그 앞의 기록을 밀어내지 않는다.
#[test]
fn holding_backspace_keeps_the_history() {
    each(|o, p, form| {
        let (s, want) = first(form);
        let long = "가나다라".repeat(10);
        let mut e = open(o);
        // 앞에 한 다른 고침.
        let other = TextPos { section: 0, para: 0, offset: 0, cell: vec![] };
        e.apply(&[insert(&other, 0, "가")], 0).expect("다른 고침");
        e.apply(&[insert(p, s, &long)], 10_000).expect("치기");
        for i in (0..40).rev() {
            e.apply(&[delete(p, s + i, s + i + 1)], 20_000 + 30 * (40 - i as u64)).expect("Backspace");
        }
        assert_eq!(seen(e.core_for_test(), p), want(""));
        let saved = save(&mut e);
        for _ in 0..2 {
            e.undo(30_000).expect("되돌리기").expect("지우기 전체");
            assert_eq!(seen(e.core_for_test(), p), want(&long));
            assert_eq!(undo_all(&mut e), 2);
            assert!(save(&mut e) == o, "되돌린 저장본 = 받은 파일");
            for _ in 0..3 {
                e.redo(40_000).expect("다시 하기").expect("다시 할 것");
            }
            assert_eq!(look(&save(&mut e), p), look(&saved, p), "다시 한 저장본");
        }
    });
}

/// 값에 그은 취소선과 형광펜은 값의 글에만 저장되고, 값을 비우면 안내문은 받은 모양이다. 이어 지운 것과 모양은 저마다 한 번에 되돌아간다.
#[test]
fn a_value_takes_a_strike_and_a_highlight() {
    each(|o, p, form| {
        let (s, want) = first(form);
        let was = guides(open(o).core_for_test(), p);
        let mut e = open(o);
        e.apply(&[insert(p, s, "홍길동전")], 0).expect("치기");
        let props = [CharProps { strike: Some(true), ..CharProps::default() }, CharProps { shade: Some("#ffff00".into()), ..CharProps::default() }];
        let paint = |props| EditCmd::FormatChars { start: at(p, s), end: at(p, s + 4), props };
        e.apply(&props.map(paint), 10_000).expect("모양");
        let decked = |core: &DocumentCore| -> Vec<bool> {
            let p = para(core, p);
            let of = |i| &core.document().doc_info.char_shapes[p.char_shape_id_at(i).expect("모양") as usize];
            (0..p.text.chars().count()).map(|i| of(i).strikethrough && of(i).shade_color == 0xffff).collect()
        };
        let only: Vec<bool> = (0..want("홍길동전").0.chars().count()).map(|i| (s..s + 4).contains(&i)).collect();
        assert_eq!(decked(e.core_for_test()), only, "화면");
        assert_eq!(decked(open(&save(&mut e)).core_for_test()), only, "저장본");
        there_and_back(&mut e, o, p, &want("홍길동전"));
        for _ in 0..2 {
            e.redo(9_000_000).expect("다시 하기").expect("다시 할 것");
        }
        for i in (0..4).rev() {
            e.apply(&[delete(p, s + i, s + i + 1)], 20_000 + 30 * (4 - i as u64)).expect("Backspace");
        }
        let saved = save(&mut e);
        assert_eq!(seen(open(&saved).core_for_test(), p), want(""), "비운 저장본");
        assert_eq!(guides(open(&saved).core_for_test(), p), was, "비운 틀의 안내문");
        e.undo(30_000).expect("되돌리기").expect("지우기 전체");
        assert_eq!((seen(e.core_for_test(), p), decked(e.core_for_test())), (want("홍길동전"), only.clone()), "지우기를 되돌린 화면");
        there_and_back(&mut e, o, p, &want("홍길동전"));
    });
}

// ---- 안내문의 모양 ----

/// 틀 밖의 글만 고쳐도 안내문은 받은 글자 모양으로 저장된다.
#[test]
fn editing_beside_a_slot_keeps_the_look_of_the_guide() {
    each(|o, at, form| {
        let (s, _) = first(form);
        let len = s + form.2.chars().count();
        let was = guides(open(o).core_for_test(), at);
        // 앞글의 처음과, 뒤글의 끝.
        for spot in [(s > 0).then_some(0), (len > s).then_some(len)].into_iter().flatten() {
            let mut e = open(o);
            e.apply(&[insert(at, spot, "가")], 0).expect("치기");
            let saved = save(&mut e);
            assert_eq!(guides(open(&saved).core_for_test(), at), was, "{spot}에 친 저장본의 안내문");
            assert_eq!(seen(open(&saved).core_for_test(), at).1, vec![String::new()], "틀은 비어 있다");
            undo_all(&mut e);
            assert!(save(&mut e) == o, "되돌린 저장본 = 받은 파일");
        }
        // 다른 틀을 채워도.
        if form.1.len() == 2 {
            let mut e = open(o);
            e.apply(&[insert(at, s, "홍")], 0).expect("치기");
            let saved = save(&mut e);
            assert_eq!(guides(open(&saved).core_for_test(), at)[1], was[1], "둘째 틀의 안내문");
        }
    });
}

/// 받은 파일 `o`에서 첫 틀의 필드를 `f`로 바꾼 파일들. hwp는 끝 표지의 예비 값이 0이 아닌 것도.
fn refielded(o: &[u8], p: &TextPos, f: impl Fn(&mut Field)) -> Vec<Vec<u8>> {
    let kinds: &[Kind] = if o.starts_with(b"PK") { &[Kind::Hwpx] } else { &[Kind::Hwp, Kind::Marked] };
    let with = |kind: &Kind| {
        let mut e = open(o);
        let first = para_mut(e.core_mut_for_test(), p).controls.iter_mut().find_map(|c| match c {
            Control::Field(f) if f.field_type == FieldType::ClickHere => Some(f),
            _ => None,
        });
        f(first.expect("누름틀"));
        export(e.core_mut_for_test(), *kind)
    };
    kinds.iter().map(with).collect()
}

/// 문단의 누름틀들.
fn fields(p: &Paragraph) -> impl Iterator<Item = &Field> {
    p.controls.iter().filter_map(|c| match c {
        Control::Field(f) if f.field_type == FieldType::ClickHere => Some(f),
        _ => None,
    })
}

/// 첫 틀의 (안내문, "고쳤음" 비트).
fn first_slot(o: &[u8], p: &TextPos) -> (String, bool) {
    let e = open(o);
    let p = para(e.core_for_test(), p);
    let control = p.controls.iter().position(|c| matches!(c, Control::Field(f) if f.field_type == FieldType::ClickHere)).expect("누름틀");
    let f = field(p, control);
    (f.guide_residue.as_ref().map(|g| g.text.clone()).unwrap_or_default(), f.is_dirty())
}

/// 값에 든 탭은 글이다: 탭이 든 값도 비우면 안내문이 돌아온 채로 저장되고, 탭이나 그 앞뒤만 지우거나 탭을 더 넣어도 저장된다.
#[test]
fn a_value_with_a_tab_is_emptied_and_saved() {
    each(|o, p, form| {
        let (s, want) = first(form);
        let mut e = open(o);
        e.apply(&[insert(p, s, "가\t나")], 0).expect("채우기");
        let given = save(&mut e);
        for (cmd, value) in [(delete(p, s, s + 3), ""), (delete(p, s + 1, s + 2), "가나"), (delete(p, s, s + 1), "\t나"), (insert(p, s + 1, "\t다"), "가\t다\t나")] {
            let mut e = open(&given);
            e.apply(&[cmd], 0).expect("고치기");
            if value.is_empty() {
                assert_eq!(first_slot(&save(&mut e), p), (form.1[0].to_string(), false), "저장본의 안내문");
            }
            there_and_back(&mut e, &given, p, &want(value));
        }
    });
}

/// 받을 때 값이 들어 있던 틀을 비우면 저장본은 한/글의 미기입 꼴이다: 안내문이 글로 있고 "고쳤음" 비트가 0이다. 받은 비트가 0이든 1이든.
#[test]
fn an_emptied_value_leaves_the_guide_in_the_file() {
    each(|o, p, form| {
        let (s, want) = first(form);
        let given = filled(o, p, form);
        let low = refielded(&given, p, |f| f.properties &= !(1 << 15));
        let high = refielded(&given, p, |f| f.properties |= 1 << 15);
        for (o, bit) in low.into_iter().map(|o| (o, false)).chain(high.into_iter().map(|o| (o, true))) {
            assert_eq!(first_slot(&o, p), (String::new(), bit), "받은 파일");
            let mut e = open(&o);
            e.apply(&[delete(p, s, s + 6)], 0).expect("비우기");
            let model = format!("{:?}", para(e.core_for_test(), p).controls);
            let saved = save(&mut e);
            assert_eq!(first_slot(&saved, p), (form.1[0].to_string(), false), "저장본");
            assert_eq!(format!("{:?}", para(e.core_for_test(), p).controls), model, "저장은 모형을 바꾸지 않는다");
            there_and_back(&mut e, &o, p, &want(""));
            if bit {
                // 비웠다가 다시 치고 또 비워도 같다.
                let mut e = open(&o);
                for (i, cmd) in [delete(p, s, s + 6), insert(p, s, "김"), delete(p, s, s + 1)].into_iter().enumerate() {
                    e.apply(&[cmd], i as u64 * 5_000).expect("비우고 치기");
                }
                assert_eq!(first_slot(&save(&mut e), p), (form.1[0].to_string(), false), "두 번 비운 저장본");
                there_and_back(&mut e, &o, p, &want(""));
            } else {
                // 비운 저장본을 새로 받은 양식으로 삼아 채운다.
                let mut e = open(&saved);
                e.apply(&[insert(p, s, "홍")], 0).expect("다시 채우기");
                there_and_back(&mut e, &saved, p, &want("홍"));
                // 일부만 지우면 비트도 안내문도 그대로다.
                let mut e = open(&o);
                e.apply(&[delete(p, s, s + 3)], 0).expect("조금 지우기");
                assert_eq!(first_slot(&save(&mut e), p), (String::new(), false), "값이 남은 저장본");
            }
        }
    });
}

/// hwpx의 문단마다(닫히는 차례) (글, 줄 배치의 줄 수, 그 요소들).
fn hwpx_lines(o: &[u8]) -> Vec<(String, usize, Vec<u8>)> {
    let mut xml = String::new();
    let mut z = zip::ZipArchive::new(std::io::Cursor::new(o)).expect("zip");
    z.by_name("Contents/section0.xml").expect("구역").read_to_string(&mut xml).expect("구역 읽기");
    let (mut open, mut out) = (Vec::new(), Vec::new());
    for tag in xml.split('<') {
        let (name, rest) = tag.split_at(tag.find([' ', '>']).unwrap_or(tag.len()));
        match name {
            "hp:p" => open.push((String::new(), 0, Vec::new())),
            "/hp:p" => out.push(open.pop().expect("문단")),
            "hp:t" => open.last_mut().expect("문단").0.push_str(&rest[1..]),
            "hp:lineseg" => {
                let p = open.last_mut().expect("문단");
                p.1 += 1;
                p.2.extend(rest.bytes());
            }
            _ => {}
        }
    }
    out
}

/// hwp의 문단마다(문서 차례) (글, 문단 머리에 적힌 줄 수, 줄 배치 레코드).
fn hwp_lines(o: &[u8]) -> Vec<(String, usize, Vec<u8>)> {
    let streams = cfb_streams(o).expect("CFB");
    let sec = plain(&streams, "/BodyText/Section0", compressed(&streams).expect("압축")).expect("구역");
    let mut out: Vec<(String, usize, Vec<u8>)> = Vec::new();
    for r in parse_recs(&sec).expect("레코드") {
        let body = &sec[r.body..r.end];
        match (r.tag, out.last_mut()) {
            (TAG_PARA_HEADER, _) => out.push((String::new(), u16::from_le_bytes([body[16], body[17]]).into(), Vec::new())),
            (TAG_PARA_TEXT, Some(p)) => p.0 = String::from_utf16_lossy(&body.as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes(*c)).collect::<Vec<_>>()),
            (TAG_PARA_LINE_SEG, Some(p)) => p.2.extend(body),
            _ => {}
        }
    }
    out
}

/// 비운 틀에 안내문을 담은 문단은 줄 배치 없이 저장한다. 화면의 줄은 안내문이 없는 글로 잰 것이라 저장본의 글과 맞지 않는다. 다른
/// 문단의 줄은 그대로다.
#[test]
fn a_paragraph_with_the_guide_put_back_is_saved_without_lines() {
    let long = "이 칸에는 신청하는 까닭과 바라는 점을 자세히 적습니다. ";
    let guide: &'static str = Box::leak(long.repeat(8).into_boxed_str());
    let form: Form = ("까닭: ", Box::leak(Box::new([guide])), " 끝");
    for place in PLACES {
        for kind in KINDS {
            let lines_in = if kind == Kind::Hwpx { hwpx_lines } else { hwp_lines };
            let what = format!("{place:?} {kind:?}");
            let (o, p) = doc(place, kind, form);
            let given = filled(&o, &p, form);
            let (s, want) = first(form);
            let mut e = open(&given);
            e.apply(&[delete(&p, s, s + VALUE.chars().count())], 0).expect("비우기");
            let model = format!("{:?}", para(e.core_for_test(), &p));
            let saved = save(&mut e);
            assert_eq!(first_slot(&saved, &p), (guide.to_string(), false), "{what}: 안내문이 글로 있다");
            assert_eq!(format!("{:?}", para(e.core_for_test(), &p)), model, "{what}: 저장은 모형을 바꾸지 않는다");
            let (was, now) = (lines_in(&given), lines_in(&saved));
            assert_eq!(was.len(), now.len(), "{what}: 문단 수");
            let mut ours = 0;
            for (a, b) in was.iter().zip(&now) {
                assert_eq!(b.1 == 0, b.2.is_empty(), "{what}: 줄 수와 줄 배치");
                if b.0.contains(long) {
                    ours += 1;
                    // hwpx의 글상자 문단은 받을 때부터 줄이 없다(rhwp가 만든 시험 문서).
                    assert!(a.1 > 0 || (kind == Kind::Hwpx && in_box(place)), "{what}: 받은 문단에는 줄이 있다");
                    assert_eq!(b.1, 0, "{what}: 안내문을 담은 문단의 줄");
                } else {
                    assert_eq!(a, b, "{what}: 다른 문단");
                }
            }
            assert_eq!(ours, 1, "{what}: 안내문을 담은 문단");
            there_and_back(&mut e, &given, &p, &want(""));
        }
    }
}

/// 문서의 표마다 표 높이와 칸 높이들(안쪽 표까지).
fn heights(o: &[u8]) -> Vec<u32> {
    heights_in(&open(o))
}

fn heights_in(e: &DocEngine) -> Vec<u32> {
    fn walk(p: &Paragraph, out: &mut Vec<u32>) {
        for c in &p.controls {
            match c {
                Control::Table(t) => {
                    out.push(t.common.height);
                    for c in &t.cells {
                        out.push(c.height);
                        c.paragraphs.iter().for_each(|p| walk(p, out));
                    }
                }
                Control::Shape(s) => {
                    let text = s.drawing().and_then(|d| d.text_box.as_ref());
                    text.iter().flat_map(|t| &t.paragraphs).for_each(|p| walk(p, out));
                }
                _ => {}
            }
        }
    }
    let mut out = Vec::new();
    e.core_for_test().document().sections[0].paragraphs.iter().for_each(|p| walk(p, &mut out));
    out
}

/// `doc`의 첫 틀에 `value`가 든 받은 파일. 표 높이는 rhwp가 재는 것보다 작게 적혀 있고, 표를 품은 문단은 단위 안에서 병합한다.
fn in_short_table(place: At, kind: Kind, value: &str) -> (Vec<u8>, TextPos, usize) {
    let form = ("성명: ", &["이름"][..], " 귀하");
    let (o, p) = doc(place, kind, form);
    let s = first(form).0;
    let mut e = open(&o);
    e.apply(&[insert(&p, s, value)], 0).expect("채우기");
    let unit = if place == At::BoxCell { p.para as usize } else { 1 };
    (short_tables(save(&mut e), unit, 700, kind == Kind::Hwpx), p, s)
}

/// 틀을 비워도 줄 수가 그대로인 표의 높이는 받은 것이다. 비운 문단은 줄 배치 없이 나가지만(위 시험) 그것은 줄 수가 바뀐 것이 아니다.
/// 여러 줄이던 값을 비워 줄 수가 정말 바뀌면 rhwp가 잰 높이를 쓴다.
#[test]
fn emptying_a_slot_keeps_the_height_of_its_table() {
    let long = "가나다라마바사 ".repeat(40);
    let (mut all, mut bad) = (0, Vec::new());
    // 글상자 안의 표는 rhwp가 높이를 다시 재지 않는다.
    for place in [At::Body, At::Cell, At::Nested] {
        for kind in KINDS {
            for (value, same) in [(VALUE, true), (long.as_str(), false)] {
                let what = format!("{place:?} {kind:?} {}자", value.chars().count());
                let (o, p, s) = in_short_table(place, kind, value);
                let was = heights(&o);
                assert!(was.contains(&700), "{what}: 받은 표 높이");
                let mut e = open(&o);
                let now = |e: &DocEngine| para(e.core_for_test(), &p).line_segs.len();
                let lines = now(&e);
                e.apply(&[delete(&p, s, s + value.chars().count())], 0).expect("비우기");
                assert_eq!(now(&e) == lines, same, "{what}: 줄 수");
                let snap = e.export_for_save().expect("내보내기");
                let saved = save(&mut e);
                if place != At::Body {
                    assert_ne!(heights(&snap.r1), was, "{what}: 시험 준비: rhwp가 표 높이를 다시 잰다");
                }
                all += 1;
                if (heights(&saved) == was) != (same || place == At::Body) {
                    bad.push(format!("{what}: {was:?} → {:?}", heights(&saved)));
                }
                undo_all(&mut e);
                assert!(save(&mut e) == o, "{what}: 되돌린 저장본 = 받은 파일");
            }
        }
    }
    assert!(bad.is_empty(), "{all}벌 가운데 {}벌의 표 높이:\n{}", bad.len(), bad.join("\n"));
}

/// 글자처럼 놓인 표의 칸에서 틀을 비우고 옆 글자를 키워도, 줄 수가 그대로면 저장은 적힌 높이를 지킨다. 화면의 표도 그대로다. 줄이 늘면
/// 둘 다 자란다.
#[test]
fn an_emptied_slot_leaves_an_inline_table_as_it_is_saved() {
    let mut bad = Vec::new();
    for (kind, x) in [(Kind::Hwp, false), (Kind::Hwpx, true)] {
        let form = ("성명: ", &["이름"][..], " 귀하");
        let (o, p) = doc(At::Cell, kind, form);
        let s = first(form).0;
        let mut e = open(&o);
        e.apply(&[insert(&p, s, VALUE)], 0).expect("채우기");
        // 넉넉히 적힌 표: 키운 글자가 줄을 조금 넘겨도 rhwp가 적힌 높이에 눌러 담는다.
        let core = e.core_mut_for_test();
        let Control::Table(t) = &mut core.document_mut().sections[0].paragraphs[1].controls[0] else { panic!("표") };
        t.cells.iter_mut().for_each(|c| c.height = 6206);
        t.common.height = 6206 * u32::from(t.row_count);
        let high = t.common.height.to_le_bytes();
        if let Some(raw) = t.raw_ctrl_data.get_mut(16..20) {
            raw.copy_from_slice(&high);
        }
        let given = if x { core.export_hwpx_native() } else { core.export_hwp_native() }.expect("내보내기");
        let o = inner_table(inline_table(&given, x), x);
        let empty = delete(&p, s, s + VALUE.chars().count());
        let big = |n: u32| EditCmd::FormatChars { start: p.clone(), end: TextPos { offset: n, ..p.clone() }, props: CharProps { size: Some(6500), ..CharProps::default() } };
        for (name, cmds) in [("비우고 키우기", vec![empty.clone(), big(1)]), ("키우고 비우기", vec![big(1), empty.clone()]), ("키우기만", vec![big(1)])] {
            let what = format!("{kind:?} {name}");
            let mut e = open(&o);
            let was = heights_in(&e)[0];
            for (i, c) in cmds.into_iter().enumerate() {
                e.apply(&[c], i as u64 * 10_000).unwrap_or_else(|r| panic!("{what}: {r:?}"));
            }
            assert_eq!(para(e.core_for_test(), &p).line_segs.len(), 1, "{what}: 줄 수");
            let (now, saved) = (heights_in(&e)[0], heights(&save(&mut e))[0]);
            if (now, saved) != (was, was) {
                bad.push(format!("{what}: 표 {was} 화면 {now} 저장본 {saved}"));
            }
            e.apply(&[insert(&p, 0, &"긴 글 ".repeat(40))], 30_000).expect("줄 늘리기");
            let (now, saved) = (heights_in(&e)[0], heights(&save(&mut e))[0]);
            if now != saved || now <= was + 1000 {
                bad.push(format!("{what} 줄 늘리기: 표 {was} 화면 {now} 저장본 {saved}"));
            }
            undo_all(&mut e);
            assert!(save(&mut e) == o, "{what}: 되돌린 저장본 = 받은 파일");
        }
    }
    assert!(bad.is_empty(), "{}건\n{}", bad.len(), bad.join("\n"));
}

/// 용지를 바꾼 문서에서 칸의 틀을 비워도, 비운 뒤에 용지를 바꿔도 저장된다.
#[test]
fn a_slot_can_be_emptied_in_a_document_with_new_paper() {
    let long = "가나다라마바사 ".repeat(40);
    for place in [At::Body, At::Cell, At::Nested, At::BoxCell] {
        for (kind, value) in KINDS.into_iter().flat_map(|k| [(k, VALUE), (k, &long)]) {
            let (o, p, s) = in_short_table(place, kind, value);
            for (tall, before) in [(true, 0), (false, 0), (false, 200)] {
                for paper_first in [true, false] {
                    let what = format!("{place:?} {kind:?} {}자 용지 먼저 {paper_first} 긴 쪽 {tall} 앞글 {before}자", value.chars().count());
                    let mut e = open(&o);
                    let page = e.page_setup(0).expect("용지");
                    let mut margins = page.margins;
                    margins.left -= 1417;
                    let around = margins.top + margins.bottom + margins.header + margins.footer;
                    let height = if tall { page.height } else { around + 20_000 };
                    e.apply(&[insert(&at_host(&TextPos { para: 0, ..p.clone() }), 0, &"가".repeat(before))], 0).expect("앞글");
                    let paper = EditCmd::SetPage { section: 0, width: page.width, height, landscape: page.landscape, margins };
                    let mut cmds = [paper, delete(&p, s, s + value.chars().count())];
                    if !paper_first {
                        cmds.reverse();
                    }
                    for (i, c) in cmds.into_iter().enumerate() {
                        e.apply(&[c], (i + 1) as u64 * 5_000).unwrap_or_else(|r| panic!("{what}: {i}번째 {r:?}"));
                    }
                    let snap = e.export_for_save().expect("내보내기");
                    let out = snap.merged().unwrap_or_else(|r| panic!("{what}: 병합 {r}"));
                    snap.check(&out).unwrap_or_else(|r| panic!("{what}: 검증 {r}"));
                    undo_all(&mut e);
                    assert!(save(&mut e) == o, "{what}: 되돌린 저장본 = 받은 파일");
                }
            }
        }
    }
}

/// 받을 때부터 안내문 글 없이 비어 있던 틀은 둘레를 고쳐도, 채웠다 비워도 받은 꼴 그대로다.
#[test]
fn a_slot_received_bare_stays_bare() {
    for (i, bit) in [0, 1 << 15].into_iter().enumerate() {
        share(i, 2, |o, p, form| {
            let (s, want) = first(form);
            for o in refielded(o, p, |f| (f.guide_residue, f.properties) = (None, f.properties | bit)) {
                let bare = (String::new(), bit != 0);
                assert_eq!(first_slot(&o, p), bare, "받은 파일");
                let mut e = open(&o);
                e.apply(&[insert(p, s, "홍")], 0).expect("채우기");
                e.apply(&[delete(p, s, s + 1)], 5_000).expect("비우기");
                assert_eq!(first_slot(&save(&mut e), p), bare, "비운 저장본");
                there_and_back(&mut e, &o, p, &want(""));
                if s > 0 {
                    let mut e = open(&o);
                    e.apply(&[insert(p, 0, "가")], 0).expect("앞글 고치기");
                    assert_eq!(first_slot(&save(&mut e), p), bare, "앞글만 고친 저장본");
                }
            }
        });
    }
}

/// 누름틀만 있는 문단(글자가 없다)의 글자 모양을 바꾸면 바꾼 모양으로 저장된다. 안내문은 받은 모양 그대로다.
#[test]
fn formatting_a_paragraph_of_empty_slots_is_kept() {
    each(|o, at, form| {
        if !(form.0.is_empty() && form.2.is_empty()) {
            return;
        }
        let tail = |b: &[u8]| {
            let e = open(b);
            let runs = &para(e.core_for_test(), at).char_shapes;
            let bold = |i: usize| e.core_for_test().document().doc_info.char_shapes[runs[i].char_shape_id as usize].bold;
            (bold(0), bold(runs.len() - 1))
        };
        let was = guides(open(o).core_for_test(), at);
        assert_eq!(tail(o), (false, false));
        // 굵은 글에서 뜬 서식을 붙인다.
        let brush = {
            let mut e = open(o);
            let end = TextPos { offset: 1, ..at.clone() };
            let props = CharProps { bold: Some(true), ..CharProps::default() };
            e.apply(&[insert(at, 0, "가"), EditCmd::FormatChars { start: at.clone(), end: end.clone(), props }], 0).expect("굵게");
            e.copy_format(at, &end).expect("뜨기")
        };
        let mut e = open(o);
        e.apply(&[EditCmd::PasteFormat { start: at.clone(), end: at.clone(), brush: Some(brush) }], 0).expect("서식 붙이기");
        let saved = save(&mut e);
        assert_eq!(tail(&saved), (true, true), "굵게 한 저장본");
        assert_eq!(guides(open(&saved).core_for_test(), at), was, "안내문");
        undo_all(&mut e);
        assert!(save(&mut e) == o, "되돌린 저장본 = 받은 파일");
    });
}

/// 안내문이 없는 빈 틀이 맞붙어 있어도 이어 친 글은 처음 틀에 모인다.
#[test]
fn typing_into_bare_slots_side_by_side_stays_in_the_first() {
    for kind in [Kind::Hwp, Kind::Hwpx] {
        let mut e = open(&edit_fixture(EditFixture::Table));
        let core = e.core_mut_for_test();
        let at = pos(core, At::Body, 0);
        let (p, old) = (at.para as usize, para(core, &at).text.chars().count());
        core.delete_text_native(0, p, 0, old).expect("비우기");
        for name in ["하나", "둘", "셋"] {
            core.insert_click_here_field_at(0, p, 0, "", "", name, true).expect("누름틀");
        }
        let o = export(core, kind);
        let mut e = open(&o);
        assert_eq!(seen(e.core_for_test(), &at), (String::new(), vec![String::new(); 3]));
        assert!(guides(e.core_for_test(), &at).iter().all(|g| g.0.is_empty()), "안내문 없음");
        for (i, t) in ["홍", "길", "동"].into_iter().enumerate() {
            e.compose(&TextPos { offset: i as u32, ..at.clone() }, t).expect("조합");
            e.apply(&[insert(&at, i, t)], i as u64 * 10).expect("치기");
        }
        there_and_back(&mut e, &o, &at, &("홍길동".into(), vec!["홍길동".into(), String::new(), String::new()]));
    }
}

/// 내보내기는 살아 있는 모형을 바꾸지 않는다.
#[test]
fn saving_leaves_the_model_alone() {
    each(|o, at, form| {
        let (s, _) = first(form);
        let mut e = open(o);
        e.apply(&[insert(at, s, "홍")], 0).expect("치기");
        e.undo(5_000).expect("되돌리기").expect("되돌릴 것");
        let look = |e: &DocEngine| format!("{:?}", para(e.core_for_test(), at));
        let before = look(&e);
        save(&mut e);
        assert_eq!(look(&e), before);
    });
}

// ---- 표만 든 틀 ----

/// 누름틀이 표나 그림만 품으면 그 자리에 친 글이 끝 표지를 개체 앞으로 옮긴다. 저장할 수 없는 것은 칠 때 막는다.
#[test]
fn a_slot_that_only_holds_an_object_is_shut_when_it_cannot_be_saved() {
    for (kind, after, shut) in [(Kind::Hwpx, "", true), (Kind::Hwpx, "뒤", true), (Kind::Hwp, "뒤", true), (Kind::Hwp, "", false)] {
        let mut e = open(&edit_fixture(EditFixture::Table));
        let core = e.core_mut_for_test();
        // 문단 1의 표를 누름틀이 품게 하고, 그 뒤에 글을 둔다.
        core.insert_click_here_field_at(0, 1, 0, "안내", "", "틀", true).expect("누름틀");
        let p = &mut core.document_mut().sections[0].paragraphs[1];
        let table = p.controls.iter().position(|c| matches!(c, Control::Table(_))).expect("표");
        let slot = p.controls.iter().position(|c| matches!(c, Control::Field(_))).expect("틀");
        if slot > table {
            p.controls.swap(slot, table);
            p.field_ranges[0].control_idx = table;
        }
        p.field_ranges[0].inner_slot_count = 1;
        if !after.is_empty() {
            let end = TextPos { section: 0, para: 1, offset: 0, cell: vec![] };
            let core = e.core_mut_for_test();
            put(core, &end, after);
            let p = &mut core.document_mut().sections[0].paragraphs[1];
            let r = &mut p.field_ranges[0];
            (r.start_char_idx, r.end_char_idx, r.inner_slot_count) = (0, 0, 1);
            // 시작 표지, 표, 끝 표지가 모두 글 앞에 온다.
            p.char_offsets = vec![24];
        }
        let o = export(e.core_mut_for_test(), kind);
        let mut e = open(&o);
        let at = TextPos { section: 0, para: 1, offset: 0, cell: vec![] };
        let r = &para(e.core_for_test(), &at).field_ranges[0];
        assert_eq!((r.start_char_idx, r.end_char_idx, r.inner_slot_count), (0, 0, 1), "{kind:?} {after:?}: 표만 든 틀");
        let typed = e.apply(&[insert(&at, 0, "가")], 0);
        let composed = open(&o).compose(&at, "가").map(drop);
        if shut {
            assert_eq!(typed.expect_err("막힘").code, ErrorCode::PartLocked, "{kind:?} {after:?}");
            assert_eq!(composed.expect_err("막힘").code, ErrorCode::PartLocked, "{kind:?} {after:?}: 조합");
            assert!(save(&mut e) == o, "{kind:?} {after:?}: 막힌 뒤의 저장본 = 받은 파일");
        } else {
            typed.expect("치기");
            composed.expect("조합");
            save(&mut e);
            undo_all(&mut e);
            assert!(save(&mut e) == o, "{kind:?} {after:?}: 되돌린 저장본 = 받은 파일");
        }
    }
}

// ---- 저장 검증 ----

/// 채운 틀은 "고쳤음" 비트가 선 채로 저장된다. 그래서 안내문과 글자까지 같은 값도 다시 열면 값이다. 저장은 모형을 바꾸지 않고, 채우지 않은
/// 틀의 비트는 그대로다.
#[test]
fn a_filled_slot_is_marked_even_when_it_is_spelled_like_the_guide() {
    each(|o, p, form| {
        let (s, want) = first(form);
        let guide = form.1[0];
        assert_eq!(first_slot(o, p), (guide.to_string(), false), "받은 파일");
        for value in [guide, "홍길동", "홍\t길동"] {
            let mut e = open(o);
            e.apply(&[insert(p, s, value)], 0).expect("채우기");
            let model = format!("{:?}", para(e.core_for_test(), p).controls);
            let saved = save(&mut e);
            assert_eq!(format!("{:?}", para(e.core_for_test(), p).controls), model, "저장은 모형을 바꾸지 않는다");
            assert_eq!(first_slot(&saved, p), (String::new(), true), "{value:?}: 저장본");
            let again = open(&saved);
            let others = fields(para(again.core_for_test(), p)).skip(1).any(Field::is_dirty);
            assert!(!others, "{value:?}: 채우지 않은 틀");
            there_and_back(&mut e, o, p, &want(value));
        }
    });
}

/// 받을 때 글이 들었는데 비트가 0인 틀이 있던 문서에는 비트를 세우지 않는다: 손대지 않은 틀까지 바뀐다. 그런 문서에서 안내문과 똑같은 값은
/// 저장을 거절한다(다시 열면 안내문으로 읽혀 글이 사라진다).
#[test]
fn a_document_with_an_unmarked_value_is_left_unmarked() {
    let two = FORMS.into_iter().find(|f| f.1.len() > 1).expect("틀이 둘인 꼴");
    for kind in KINDS {
        for at in [At::Body, At::Cell] {
            let (o, p) = doc(at, kind, two);
            let (_, want) = first(two);
            for o in refielded(&filled(&o, &p, two), &p, |f| f.properties &= !(1 << 15)) {
                // 둘째 틀은 첫 틀의 값과 사이의 글 뒤에 있다.
                let place = |e: &DocEngine| {
                    let q = para(e.core_for_test(), &p);
                    q.field_ranges.iter().filter(|r| matches!(q.controls[r.control_idx], Control::Field(_))).nth(1).expect("둘째 틀").start_char_idx
                };
                let mut e = open(&o);
                let second = place(&e);
                e.apply(&[insert(&p, second, "부장")], 0).expect("둘째 틀 채우기");
                let saved = save(&mut e);
                let again = open(&saved);
                assert!(!fields(para(again.core_for_test(), &p)).any(Field::is_dirty), "{kind:?} {at:?}: 비트");
                assert_eq!(seen(again.core_for_test(), &p).1[..2], [VALUE.to_string(), "부장".into()], "{kind:?} {at:?}: 값");
                undo_all(&mut e);
                assert!(save(&mut e) == o, "{kind:?} {at:?}: 되돌린 저장본 = 받은 파일");

                let mut e = open(&o);
                e.apply(&[insert(&p, second, two.1[1])], 0).expect("안내문과 같은 값");
                let snap = e.export_for_save().expect("내보내기");
                let refused = snap.merged().and_then(|out| snap.check(&out).map(drop));
                assert!(refused.is_err(), "{kind:?} {at:?}: 안내문과 같은 값");
                undo_all(&mut e);
                assert!(save(&mut e) == o, "{kind:?} {at:?}: 되돌린 저장본 = 받은 파일");
                assert_eq!(seen(e.core_for_test(), &p), want(VALUE));
            }
        }
    }
}

/// 글은 같고 틀의 끝만 다른 저장본은 검증이 거절한다.
#[test]
fn the_check_sees_a_value_that_left_its_slot() {
    each(|o, at, form| {
        let (s, want) = first(form);
        let mut e = open(o);
        e.apply(&[insert(at, s, "홍"), insert(at, s + 1, "길")], 0).expect("치기");
        assert_eq!(seen(e.core_for_test(), at), want("홍길"));
        let snap = e.export_for_save().expect("내보내기");
        // 같은 글인데 둘째 글자가 틀 밖에 든 문서.
        let mut other = open(o);
        let core = other.core_mut_for_test();
        let place = BookmarkPlace { section: 0, para: at.para as usize, cell_path: path(at), header_footer: None };
        let slot = para(core, at).controls.iter().position(|c| matches!(c, Control::Field(_))).expect("틀");
        core.set_active_field_at(&place, slot).expect("첫 틀");
        put(core, &TextPos { offset: s as u32, ..at.clone() }, "홍");
        core.clear_active_field();
        put(core, &TextPos { offset: (s + 1) as u32, ..at.clone() }, "길");
        assert_ne!(seen(core, at).1, want("홍길").1, "틀 밖");
        let bytes = if o.starts_with(b"PK") { core.export_hwpx_native() } else { core.export_hwp_native() }.expect("내보내기");
        snap.check(&bytes).expect_err("틀 밖으로 나간 글을 알아본다");
    });
}
