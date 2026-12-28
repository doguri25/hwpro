//! 표 칸 안의 각주(`docs/dev/M5-글자리-넓히기.md` 15절): 글과 모양, 커서, 번호 뒤에 이어 쓰기, 칸에 넣고 지우기.
//! `cargo test -p bitgeul-core --all-features --test cell_note`
//!
//! 시험 문서는 `cell_note_fixture`다. 저장은 제품과 같은 길(내보내기 → 병합 → 단위 검사 → 검증)이고, 화면은 저장본을 막 연 화면과 그림째
//! 견준다. 고치지 않은 곳은 저장본의 바이트로 따로 본다. 본문 각주는 `zone_note`·`note_format`·`note_make`에 있다.
#![cfg(feature = "testkit")]

use std::io::{Cursor, Read, Write};

use bitgeul_core::engine::{DocEngine, EngineError};
use bitgeul_core::preserve::hwpx::{section_paths, section_prefix, top_units};
use bitgeul_core::preserve::records::{
    cfb_streams, compressed, deflate, parse_recs, plain, unit_slices, Rec, TAG_CTRL_HEADER, TAG_PARA_HEADER,
};
use bitgeul_core::preserve::{
    merge, note_format_walk, note_walk, text_walk, verify_units, PreserveError, PreserveOptions, VerifyFailure,
};
use bitgeul_core::protocol::{
    Align, CaretZone, CellStep, CharProps, EditCmd, EditResult, ErrorCode, Motion, NoNote, ParaProps, TextPos,
};
use bitgeul_core::testkit::{cell_note_fixture, inline_table, odd_cell_note_fixture};
use rhwp::model::control::Control;
use rhwp::model::paragraph::Paragraph;
use rhwp::renderer::render_tree::{RenderNode, RenderNodeType};
use rhwp::DocumentCore;

/// 형식과, 표 문단이 안쪽만 열렸는가.
const DOCS: [(bool, bool); 4] = [(false, false), (true, false), (false, true), (true, true)];
/// 문서의 각주들(번호, 글).
const ALL: [(u16, &str); 5] = [(1, "앞 각주"), (2, "안 각주"), (3, "둘째 칸 각주"), (4, "주 첫째/주 둘째/주 셋째"), (5, "뒤 각주")];

// ---- 도우미 ----

fn open(o: &[u8]) -> DocEngine {
    DocEngine::open(o).expect("열기")
}

fn step(control: u32, cell: u32, para: u32) -> CellStep {
    CellStep { control, cell, para }
}

fn body(para: u32, offset: u32) -> TextPos {
    TextPos { section: 0, para, offset, cell: vec![] }
}

/// 표의 칸 `cell` 첫 문단의 글자 `offset`.
fn cell(cell: u32, offset: u32) -> TextPos {
    TextPos { cell: vec![step(0, cell, 0)], ..body(1, offset) }
}

/// 칸 `c`에 달린 각주(그 문단의 첫 컨트롤)의 문단 `para`.
fn note(c: u32, para: u32, offset: u32) -> TextPos {
    TextPos { cell: vec![step(0, c, 0), step(0, 0, para)], ..body(1, offset) }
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

fn undo(e: &mut DocEngine) -> EditResult {
    e.undo(0).expect("되돌리기").expect("되돌릴 것")
}

fn redo(e: &mut DocEngine) -> EditResult {
    e.redo(0).expect("다시 하기").expect("다시 할 것")
}

fn code<T>(r: Result<T, EngineError>) -> ErrorCode {
    r.map(drop).expect_err("막음").code
}

fn save(e: &mut DocEngine) -> Vec<u8> {
    let snap = e.export_for_save().expect("내보내기");
    let bytes = snap.merged().expect("병합");
    snap.check(&bytes).expect("검증");
    bytes
}

/// 쪽마다의 그림. 자리의 수는 소수 여섯째까지만 본다(더한 차례에 따라 끝자리가 다르다).
fn screen(e: &DocEngine) -> Vec<String> {
    let core = e.core_for_test();
    let page = |p| {
        let svg = core.render_page_svg_native(p).expect("그리기");
        svg.split('"').map(|t| t.parse::<f64>().map_or(t.to_string(), |n| format!("{n:.6}"))).collect::<Vec<_>>().join("\"")
    };
    (0..core.page_count()).map(page).collect()
}

fn walks(e: &DocEngine) -> (Vec<String>, Vec<String>, Vec<String>) {
    let core = e.core_for_test();
    (text_walk(core), note_walk(core), note_format_walk(core))
}

/// 저장본을 막 연 것이 고친 것과 글·모양·번호·그림이 같다. 저장본을 돌려준다.
fn saved_as_shown(e: &mut DocEngine, what: &str) -> Vec<u8> {
    let out = save(e);
    let re = open(&out);
    assert_eq!(walks(&re), walks(e), "{what}: 저장본의 글과 모양");
    assert_eq!(list(&re), list(e), "{what}: 저장본의 번호");
    assert!(screen(&re) == screen(e), "{what}: 막 연 저장본의 화면");
    out
}

/// 문서의 모든 각주(칸 속까지, 문서 차례)의 번호와 글.
fn list(e: &DocEngine) -> Vec<(u16, String)> {
    fn walk(paras: &[Paragraph], out: &mut Vec<(u16, String)>) {
        for c in paras.iter().flat_map(|p| &p.controls) {
            match c {
                Control::Table(t) => t.cells.iter().for_each(|c| walk(&c.paragraphs, out)),
                Control::Footnote(n) => {
                    let auto = n.paragraphs.iter().flat_map(|p| &p.controls).find_map(|c| match c {
                        Control::AutoNumber(a) => Some(a.number),
                        _ => None,
                    });
                    assert_eq!(auto, Some(n.number), "번호 필드");
                    out.push((n.number, n.paragraphs.iter().map(|p| p.text.trim_start()).collect::<Vec<_>>().join("/")));
                }
                _ => {}
            }
        }
    }
    let mut out = Vec::new();
    walk(&e.core_for_test().document().sections[0].paragraphs, &mut out);
    out
}

fn named(want: &[(u16, &str)]) -> Vec<(u16, String)> {
    want.iter().map(|(n, t)| (*n, t.to_string())).collect()
}

fn cell_para(core: &DocumentCore, cell: usize) -> &Paragraph {
    let Control::Table(t) = &core.document().sections[0].paragraphs[1].controls[0] else { panic!("표") };
    &t.cells[cell].paragraphs[0]
}

/// 칸 `c`의 첫 각주의 문단 글.
fn texts(e: &DocEngine, c: usize) -> Vec<String> {
    let note = cell_para(e.core_for_test(), c).controls.iter().find_map(|c| match c {
        Control::Footnote(n) => Some(n.paragraphs.iter().map(|p| p.text.clone()).collect()),
        _ => None,
    });
    note.expect("각주")
}

// ---- 바이트 ----

/// 구역 0(hwp는 풀린 레코드, hwpx는 XML).
fn section(file: &[u8]) -> Vec<u8> {
    if file.starts_with(b"PK") {
        let path = section_paths(file).expect("구역 경로").remove(0);
        let mut z = zip::ZipArchive::new(Cursor::new(file)).expect("zip");
        let mut x = Vec::new();
        z.by_name(path.trim_start_matches('/')).expect("구역").read_to_end(&mut x).expect("읽기");
        return x;
    }
    let s = cfb_streams(file).expect("CFB");
    plain(&s, "/BodyText/Section0", compressed(&s).expect("압축")).expect("구역")
}

/// 구역의 최상위 문단마다의 바이트.
fn units(file: &[u8]) -> Vec<Vec<u8>> {
    let sec = section(file);
    if file.starts_with(b"PK") {
        let x = std::str::from_utf8(&sec).expect("UTF-8");
        let ranges = top_units(x, &section_prefix(x).expect("이름 앞머리")).expect("단위");
        return ranges.into_iter().map(|r| sec[r].to_vec()).collect();
    }
    unit_slices(&sec).expect("단위").into_iter().map(<[u8]>::to_vec).collect()
}

/// 구역의 글 `from`(하나뿐)을 길이가 같은 `to`로 바꾼 파일.
fn swap_text(file: &[u8], from: &str, to: &str) -> Vec<u8> {
    let hwpx = file.starts_with(b"PK");
    let raw = |s: &str| if hwpx { s.as_bytes().to_vec() } else { s.encode_utf16().flat_map(u16::to_le_bytes).collect() };
    let (mut sec, from, to) = (section(file), raw(from), raw(to));
    let at: Vec<usize> = (0..sec.len() - from.len()).filter(|&i| sec[i..].starts_with(&from)).collect();
    assert_eq!((at.len(), from.len()), (1, to.len()));
    sec[at[0]..at[0] + to.len()].copy_from_slice(&to);
    with_section(file, sec)
}

/// 구역 0을 `sec`(`section`이 준 꼴)으로 바꾼 파일.
fn with_section(file: &[u8], sec: Vec<u8>) -> Vec<u8> {
    if !file.starts_with(b"PK") {
        let data = if compressed(&cfb_streams(file).expect("CFB")).expect("압축") { deflate(&sec) } else { sec };
        let mut c = cfb::CompoundFile::open(Cursor::new(file.to_vec())).expect("CFB");
        c.create_stream("/BodyText/Section0").expect("구역").write_all(&data).expect("쓰기");
        c.flush().expect("CFB 쓰기");
        return c.into_inner().into_inner();
    }
    let path = section_paths(file).expect("구역 경로").remove(0);
    let mut z = zip::ZipArchive::new(Cursor::new(file)).expect("zip");
    let mut w = zip::ZipWriter::new(Cursor::new(Vec::new()));
    for i in 0..z.len() {
        let name = z.by_index_raw(i).expect("항목").name().expect("이름").into_owned();
        if name == path.trim_start_matches('/') {
            w.start_file(name, zip::write::SimpleFileOptions::default()).expect("구역");
            w.write_all(&sec).expect("쓰기");
        } else {
            w.raw_copy_file(z.by_index_raw(i).expect("항목")).expect("옮기기");
        }
    }
    w.finish().expect("zip 쓰기").into_inner()
}

/// 표 칸 문단에 줄 배치가 적히지 않은 hwpx(다른 프로그램이 쓴 파일이 그렇다).
fn without_cell_lines(file: &[u8]) -> Vec<u8> {
    let sec = String::from_utf8(section(file)).expect("UTF-8");
    let (from, to) = (sec.find("<hp:tbl").expect("표"), sec.rfind("</hp:tbl>").expect("표 끝"));
    let mut out = sec[..from].to_owned();
    for (i, part) in sec[from..to].split("<hp:linesegarray>").enumerate() {
        out += if i == 0 { part } else { part.split_once("</hp:linesegarray>").expect("줄 배치").1 };
    }
    out += &sec[to..];
    with_section(file, out.into_bytes())
}

/// 단위에서 `k`째 각주를 하위 나무째 뺀 바이트.
fn without_note(unit: &[u8], k: usize) -> Vec<u8> {
    if unit.first() == Some(&b'<') {
        let x = std::str::from_utf8(unit).expect("UTF-8");
        let a = x.match_indices("<hp:footNote").nth(k).expect("각주").0;
        let b = a + x[a..].find("</hp:footNote>").expect("각주 끝");
        return [&x[..a], &x[b..]].concat().into_bytes();
    }
    let recs = parse_recs(unit).expect("레코드");
    let is = |r: &Rec| r.tag == TAG_CTRL_HEADER && unit[r.body..r.end].starts_with(b"  nf");
    let i = recs.iter().enumerate().filter(|(_, r)| is(r)).nth(k).expect("각주").0;
    let after = recs[i + 1..].iter().find(|r| r.level <= recs[i].level).map_or(unit.len(), |r| r.start);
    [&unit[..recs[i].start], &unit[after..]].concat()
}

/// 저장본은 표 문단의 `k`째 각주 말고는 받은 것과 바이트까지 같다. 표 문단이 통째로 열린 문서는 그 단위를 rhwp가 쓴 대로 받으므로 다른
/// 문단만 본다.
fn outside(o: &[u8], out: &[u8], k: usize, inner: bool, what: &str) {
    let (a, b) = (units(o), units(out));
    let diff: Vec<usize> = (0..a.len().max(b.len())).filter(|&i| a.get(i) != b.get(i)).collect();
    assert_eq!(diff, [1], "{what}: 달라진 최상위 문단");
    if inner {
        assert!(without_note(&a[1], k) == without_note(&b[1], k), "{what}: 표 문단의 나머지");
    }
}

// ---- 글 ----

struct Case {
    what: &'static str,
    cmds: Vec<EditCmd>,
    texts: Vec<String>,
    caret: (u32, u32),
}

/// 칸 3의 각주("  주 첫째", "주 둘째", "주 셋째")에 하는 일들.
fn cases() -> Vec<Case> {
    let p = |para, offset| note(3, para, offset);
    let del = |a: (u32, u32), b: (u32, u32)| vec![EditCmd::DeleteRange { from: p(a.0, a.1), to: p(b.0, b.1) }];
    let case = |what, cmds, texts: &[&str], caret| Case { what, cmds, texts: texts.iter().map(|t| t.to_string()).collect(), caret };
    let long = "각주가 길어지면 줄이 늘어난다 ".repeat(8);
    vec![
        case("번호 바로 뒤에 넣기", vec![insert(p(0, 2), "맨 ")], &["  맨 주 첫째", "주 둘째", "주 셋째"], (0, 4)),
        case("가운데 넣기", vec![insert(p(0, 3), "석\t")], &["  주석\t 첫째", "주 둘째", "주 셋째"], (0, 5)),
        case("여러 줄 넣기", vec![insert(p(2, 4), &long)], &["  주 첫째", "주 둘째", &format!("주 셋째{long}")], (2, 4 + long.chars().count() as u32)),
        case("지우기", del((0, 2), (0, 4)), &["  첫째", "주 둘째", "주 셋째"], (0, 2)),
        case("여러 문단 지우기", del((0, 3), (2, 1)), &["  주 셋째"], (0, 3)),
        case("모두 지우기", del((0, 2), (2, 4)), &["  "], (0, 2)),
        case(
            "바꾸기",
            vec![EditCmd::ReplaceRange { start: p(1, 2), end: p(1, 4), text: "두 번째".into(), expect: "둘째".into() }],
            &["  주 첫째", "주 두 번째", "주 셋째"],
            (1, 6),
        ),
        case("나누기", vec![EditCmd::SplitParagraph { at: p(0, 3) }], &["  주", " 첫째", "주 둘째", "주 셋째"], (1, 0)),
        case("끝에서 나누기", vec![EditCmd::SplitParagraph { at: p(2, 4) }], &["  주 첫째", "주 둘째", "주 셋째", ""], (3, 0)),
        case("합치기", vec![EditCmd::JoinWithPrevious { at: p(1, 0) }], &["  주 첫째주 둘째", "주 셋째"], (0, 6)),
        case(
            "여러 문단 붙여넣기",
            vec![insert(p(0, 6), "가"), EditCmd::SplitParagraph { at: p(0, 7) }, insert(p(1, 0), "나")],
            &["  주 첫째가", "나", "주 둘째", "주 셋째"],
            (1, 1),
        ),
    ]
}

/// 글이 바뀌고 저장본에 들어간다. 칸의 글과 다른 각주는 그대로이고, 표 문단의 나머지는 바이트까지 같다. 되돌리면 받은 파일이다.
#[test]
fn text_commands_are_saved_and_undone() {
    for (hwpx, inner) in DOCS {
        let o = cell_note_fixture(hwpx, inner);
        assert_eq!(list(&open(&o)), named(&ALL), "hwpx={hwpx}");
        for case in cases() {
            let what = format!("{} hwpx={hwpx} inner={inner}", case.what);
            let mut e = open(&o);
            let (walk, seen) = (walks(&e), screen(&e));
            let r = e.apply(&case.cmds, 0).expect(&what);
            assert_eq!(texts(&e, 3), case.texts, "{what}");
            assert_eq!(texts(&e, 1), ["  둘째 칸 각주"], "{what}: 다른 칸의 각주");
            assert_eq!(walks(&e).0, walk.0, "{what}: 각주 밖의 글");
            assert_eq!((&r.caret.pos, r.caret.zone), (&note(3, case.caret.0, case.caret.1), Some(CaretZone::Footnote)), "{what}");
            assert!(r.caret.rect.is_some(), "{what}: 커서 네모");
            let out = saved_as_shown(&mut e, &what);
            outside(&o, &out, 2, inner, &what);
            let now = screen(&e);

            let back = undo(&mut e);
            assert_eq!((back.caret.pos.cell[0], back.caret.zone), (step(0, 3, 0), Some(CaretZone::Footnote)), "{what}: 되돌린 커서");
            assert_eq!(walks(&e), walk, "{what}: 되돌리기");
            assert!(screen(&e) == seen, "{what}: 되돌린 화면");
            assert!(save(&mut e) == o, "{what}: 되돌린 저장본");
            redo(&mut e);
            assert!(screen(&e) == now && save(&mut e) == out, "{what}: 다시 한 화면과 저장본");
            undo(&mut e);
            assert!(save(&mut e) == o, "{what}: 두 번째로 되돌린 저장본");
        }
    }
}

/// 두 칸의 각주와 본문 각주, 칸의 글을 이어 고친다. 한 묶음에 섞여도 되고, 모두 되돌리면 받은 파일이다.
#[test]
fn notes_and_cells_are_edited_together() {
    for (hwpx, inner) in DOCS {
        let what = format!("hwpx={hwpx} inner={inner}");
        let o = cell_note_fixture(hwpx, inner);
        let mut e = open(&o);
        let control = |e: &DocEngine, p: usize| {
            let c = &e.core_for_test().document().sections[0].paragraphs[p].controls;
            c.iter().position(|c| matches!(c, Control::Footnote(_))).expect("각주") as u32
        };
        let last = TextPos { cell: vec![step(control(&e, 2), 0, 0)], ..body(2, 2) };
        e.apply(&[insert(note(1, 0, 2), "하나 "), insert(cell(1, 2), "칸 글"), insert(note(3, 1, 0), "둘 "), insert(last, "셋 ")], 0).expect(&what);
        run(&mut e, insert(cell(3, 0), "앞"));
        // 앞에 글이 들어가도 각주의 자리는 그대로 가리킨다.
        run(&mut e, insert(note(3, 0, 2), "넷 "));
        let want = [(1, "앞 각주"), (2, "안 각주"), (3, "하나 둘째 칸 각주"), (4, "넷 주 첫째/둘 주 둘째/주 셋째"), (5, "셋 뒤 각주")];
        assert_eq!(list(&e), named(&want), "{what}");
        assert_eq!((cell_para(e.core_for_test(), 1).text.as_str(), cell_para(e.core_for_test(), 3).text.as_str()), ("칸2칸 글", "앞칸4"), "{what}");
        saved_as_shown(&mut e, &what);
        for _ in 0..3 {
            undo(&mut e);
        }
        assert!(e.undo(0).expect("되돌리기").is_none() && save(&mut e) == o, "{what}: 되돌린 저장본");
    }
}

/// 번호는 건드리지 못하고, 조합은 자취를 남기지 않는다.
#[test]
fn the_number_stays_and_composing_leaves_no_trace() {
    for (hwpx, inner) in DOCS {
        let what = format!("hwpx={hwpx} inner={inner}");
        let o = cell_note_fixture(hwpx, inner);
        let mut e = open(&o);
        for cmd in [
            insert(note(3, 0, 1), "가"),
            EditCmd::SplitParagraph { at: note(3, 0, 0) },
            EditCmd::DeleteRange { from: note(3, 0, 1), to: note(3, 1, 2) },
        ] {
            assert_eq!(code(e.apply(std::slice::from_ref(&cmd), 0)), ErrorCode::BadPosition, "{what} {cmd:?}");
        }
        for text in ["ㅎ", "하", "한"] {
            let r = e.compose(&note(3, 0, 3), text).expect("조합");
            assert_eq!((r.caret.pos, r.caret.zone), (note(3, 0, 4), Some(CaretZone::Footnote)), "{what} {text}");
        }
        e.compose(&note(3, 0, 3), "").expect("조합 지움");
        assert!(save(&mut e) == o, "{what}: 조합을 지우면 그대로");
        e.compose(&note(3, 0, 3), "한").expect("조합");
        run(&mut e, insert(note(3, 0, 3), "한"));
        assert_eq!(texts(&e, 3)[0], "  주한 첫째", "{what}");
        saved_as_shown(&mut e, &what);
        undo(&mut e);
        assert!(save(&mut e) == o, "{what}");
    }
}

// ---- 모양 ----

#[test]
fn shapes_are_saved_and_undone() {
    let bold = || CharProps { bold: Some(true), ..CharProps::default() };
    let size = || CharProps { size: Some(2400), ..CharProps::default() };
    let center = || ParaProps { align: Some(Align::Center), ..ParaProps::default() };
    let chars = |a: (u32, u32), b: (u32, u32), props| EditCmd::FormatChars { start: note(3, a.0, a.1), end: note(3, b.0, b.1), props };
    let paras = |a, b, props| EditCmd::FormatParas { start: note(3, a, 2), end: note(3, b, 2), props };
    // 각주 문단의 순번: 0 앞, 1 안, 2 둘째 칸, 3~5 칸 3, 6 뒤.
    let cases = [
        ("굵게", vec![chars((0, 2), (0, 4), bold())], vec![3]),
        ("여러 문단 크게", vec![chars((0, 3), (2, 2), size())], vec![3, 4, 5]),
        ("가운데", vec![paras(1, 1, center())], vec![4]),
        ("여러 문단 가운데 굵게", vec![paras(0, 2, center()), chars((1, 0), (1, 4), bold())], vec![3, 4, 5]),
    ];
    for (hwpx, inner) in DOCS {
        let o = cell_note_fixture(hwpx, inner);
        for (what, cmds, lines) in cases.clone() {
            let what = format!("{what} hwpx={hwpx} inner={inner}");
            let mut e = open(&o);
            let (walk, seen) = (walks(&e), screen(&e));
            assert_eq!(e.apply(&cmds, 0).expect(&what).skipped, 0, "{what}");
            let now = walks(&e);
            assert_eq!((&now.0, &now.1), (&walk.0, &walk.1), "{what}: 글");
            assert_eq!((0..now.2.len()).filter(|&i| now.2[i] != walk.2[i]).collect::<Vec<_>>(), lines, "{what}");
            let out = saved_as_shown(&mut e, &what);
            outside(&o, &out, 2, inner, &what);
            assert!(screen(&e) != seen, "{what}: 화면이 바뀐다");
            undo(&mut e);
            assert!(screen(&e) == seen && walks(&e) == walk, "{what}: 되돌리기");
            assert!(save(&mut e) == o, "{what}: 되돌린 저장본");
            redo(&mut e);
            assert!(save(&mut e) == out, "{what}: 다시 한 저장본");
        }
        let mut e = open(&o);
        e.apply(&[chars((1, 0), (1, 4), bold())], 0).expect("굵게");
        let s = e.format_state(&note(3, 1, 1), &note(3, 1, 3)).expect("모양 묻기");
        assert_eq!((s.chars.bold, s.locked), (Some(true), false), "hwpx={hwpx} inner={inner}");
    }
}

// ---- 커서 ----

#[test]
fn a_press_enters_the_note_and_leaves_to_the_cell() {
    for (hwpx, inner) in DOCS {
        let mut e = open(&cell_note_fixture(hwpx, inner));
        for (c, para, len) in [(1, 0, 9), (3, 0, 6), (3, 1, 4), (3, 2, 4)] {
            let mut last = 0.0;
            for offset in if para == 0 { 2 } else { 0 }..=len {
                let p = note(c, para, offset);
                let r = e.caret_rect(&p).expect("커서").expect("네모");
                let what = format!("hwpx={hwpx} inner={inner} {c} {para} {offset}: {r:?}");
                assert!(r.page == 0 && r.height > 3.0 && r.x > last, "{what}");
                last = r.x;
                let hit = e.hit(0, r.x, r.y + r.height / 2.0).expect("누르기").expect("각주 자리");
                assert_eq!((hit.pos, hit.zone), (p, Some(CaretZone::Footnote)), "{what}");
            }
        }
        let what = format!("hwpx={hwpx} inner={inner}");
        let go = |e: &mut DocEngine, from: TextPos, m| e.move_caret(&from, m, None).expect("이동").pos;
        assert_eq!(go(&mut e, note(3, 0, 6), Motion::Right), note(3, 1, 0), "{what}");
        assert_eq!(go(&mut e, note(3, 0, 2), Motion::Left), note(3, 0, 2), "{what}");
        assert_eq!(go(&mut e, note(3, 0, 2), Motion::DocEnd), note(3, 2, 4), "{what}");
        assert_eq!(go(&mut e, note(3, 2, 4), Motion::Right), note(3, 2, 4), "{what}");
        let s = e.select(&note(3, 2, 4), &note(3, 0, 0)).expect("선택");
        assert_eq!((s.focus, s.rects.len()), (note(3, 0, 2), 3), "{what}");
        assert_eq!(code(e.select(&note(3, 0, 2), &note(1, 0, 2))), ErrorCode::BadPosition, "{what}: 다른 각주까지");
        // 칸에서 그 각주까지 고르면 번호가 달린 자리에서 멈춘다.
        assert_eq!(e.select(&cell(3, 2), &note(3, 1, 1)).expect("칸 선택").focus, cell(3, 1), "{what}");
        // 안쪽 표의 칸에 달린 각주를 누르면 그 각주로 들어가지 않는다.
        let (above, below) = (e.caret_rect(&note(1, 0, 2)).unwrap().unwrap(), e.caret_rect(&note(3, 0, 2)).unwrap().unwrap());
        let y = above.y - (below.y - above.y) + above.height / 2.0;
        if let Some(c) = e.hit(0, above.x + 4.0, y).expect("누르기") {
            assert!(c.pos.cell.len() != 3, "{what}: {:?}", c.pos);
        }
    }
}

/// 칸 안 번호의 앞뒤에 커서가 따로 선다.
#[test]
fn the_caret_stands_on_both_sides_of_a_number() {
    for (hwpx, inner) in DOCS {
        let what = format!("hwpx={hwpx} inner={inner}");
        let mut e = open(&cell_note_fixture(hwpx, inner));
        let at = cell(3, 1);
        let front = e.caret_rect(&at).unwrap().expect("앞");
        let m = e.move_from(&at, None, Motion::Right, None).unwrap();
        assert_eq!((&m.pos, m.after), (&at, Some(0)), "{what}: 번호 뒤로");
        let back = m.rect.expect("뒤");
        assert!(back.x > front.x + 1.0 && (back.y - front.y).abs() < 1.0, "{what}: {front:?} {back:?}");
        let next = e.move_from(&at, m.after, Motion::Right, None).unwrap();
        assert_eq!((next.pos.clone(), next.after), (cell(3, 2), None), "{what}: 다음 글자 뒤로");
        let m = e.move_from(&next.pos, None, Motion::Left, None).unwrap();
        assert_eq!((&m.pos, m.after), (&at, Some(0)), "{what}: 왼쪽: 번호 뒤로");
        let m = e.move_from(&at, m.after, Motion::Left, None).unwrap();
        assert_eq!((&m.pos, m.after, m.rect), (&at, None, Some(front)), "{what}: 왼쪽: 번호 앞으로");
        let y = front.y + front.height / 2.0;
        let r = e.hit(front.page, back.x - 0.5, y).unwrap().expect("누르기");
        assert_eq!((&r.pos, r.after, r.rect), (&at, Some(0), Some(back)), "{what}: 번호의 오른쪽");
        let r = e.hit(front.page, front.x + 0.5, y).unwrap().expect("누르기");
        assert_eq!((&r.pos, r.after), (&at, None), "{what}: 번호의 왼쪽");
        // `Esc`가 돌아갈 곳(`doc_caret_beside`).
        assert_eq!(e.caret_beside(&at, Some(0)).unwrap(), Some(back), "{what}");
    }
}

/// 번호 뒤에 이어 쓴 칸 글은 번호 뒤에 선다.
#[test]
fn text_goes_behind_the_number() {
    for (hwpx, inner) in DOCS {
        for (c, tail) in [(1, "2"), (3, "4")] {
            let what = format!("hwpx={hwpx} inner={inner} 칸 {c}");
            let o = cell_note_fixture(hwpx, inner);
            let mut e = open(&o);
            let at = cell(c, 1);
            let r = run(&mut e, after(at.clone(), 0, "뒤 "));
            assert_eq!((r.caret.pos.clone(), r.caret.after), (cell(c, 3), None), "{what}");
            run(&mut e, insert(r.caret.pos, "글"));
            let p = cell_para(e.core_for_test(), c as usize);
            assert_eq!((p.text.clone(), p.control_text_positions()), (format!("칸뒤 글{tail}"), vec![1]), "{what}: 번호는 글 앞");
            assert_eq!(list(&e), named(&ALL), "{what}");
            saved_as_shown(&mut e, &what);
            let r = undo(&mut e);
            assert_eq!((r.caret.pos, r.caret.after), (at.clone(), Some(0)), "{what}: 되돌린 커서");
            assert!(save(&mut e) == o, "{what}: 되돌린 저장본");
            for text in ["ㅎ", "하", "한"] {
                let r = e.compose_at(&at, Some(0), text).expect("조합");
                assert_eq!((r.caret.pos, r.caret.after), (cell(c, 2), None), "{what} {text}");
            }
            let r = e.compose_at(&at, Some(0), "").expect("조합 지움");
            assert_eq!((r.caret.pos, r.caret.after), (at, Some(0)), "{what}: 조합을 지우면 번호 뒤");
            assert!(save(&mut e) == o, "{what}: 조합을 지운 저장본");
        }
    }
}

/// 칸에서도 번호로 끝나는 문단에 다음 문단을 이으면 커서는 번호 뒤다.
#[test]
fn joining_in_a_cell_stays_behind_the_number() {
    for (hwpx, inner) in DOCS {
        let what = format!("hwpx={hwpx} inner={inner}");
        let o = cell_note_fixture(hwpx, inner);
        let mut e = open(&o);
        let p = cell_para(e.core_for_test(), 1);
        let c = p.controls.iter().position(|c| matches!(c, Control::Footnote(_))).expect("각주");
        let (at, c, was) = (cell(1, p.control_text_positions()[c] as u32), c as u32, p.text.clone());
        let next = |offset| TextPos { cell: vec![step(0, 1, 1)], ..body(1, offset) };
        let gap = EditCmd::DeleteRange { from: at.clone(), to: cell(1, at.offset + 1) };
        e.apply(&[after(at.clone(), c, " "), EditCmd::SplitParagraph { at: cell(1, at.offset + 1) }, gap, insert(next(0), "")], 0).expect("나누기");
        let r = run(&mut e, EditCmd::JoinWithPrevious { at: next(0) });
        assert_eq!((&r.caret.pos, r.caret.after, &cell_para(e.core_for_test(), 1).text), (&at, Some(c), &was), "{what}");
        run(&mut e, after(at.clone(), c, "마"));
        let want: String = was.chars().take(at.offset as usize).chain(['마']).chain(was.chars().skip(at.offset as usize)).collect();
        assert_eq!(cell_para(e.core_for_test(), 1).text, want, "{what}");
        saved_as_shown(&mut e, &what);
        for _ in 0..3 {
            undo(&mut e);
        }
        assert_eq!(save(&mut e), o, "{what}");
    }
}

/// 칸에서도 되돌리거나 다시 한 뒤의 커서는 번호의 어느 쪽에 있었는지 지킨다.
#[test]
fn history_in_a_cell_keeps_the_side_of_the_number() {
    for (hwpx, inner) in DOCS {
        let o = cell_note_fixture(hwpx, inner);
        let (at, next) = (cell(1, 1), TextPos { cell: vec![step(0, 1, 1)], ..body(1, 0) });
        let cut = || EditCmd::DeleteRange { from: cell(1, 1), to: cell(1, 2) };
        let split = [after(at.clone(), 0, " "), EditCmd::SplitParagraph { at: cell(1, 2) }, cut(), insert(next.clone(), "")];
        let behind = (at.clone(), Some(0));
        // (이름, 앞서 하는 요청, 요청, 되돌린 뒤 커서, 다시 한 뒤 커서)
        type Case<'a> = (&'a str, &'a [EditCmd], Vec<EditCmd>, (TextPos, Option<u32>), (TextPos, Option<u32>));
        let cases: [Case; 7] = [
            ("잇기", &split, vec![EditCmd::JoinWithPrevious { at: next.clone() }], (next.clone(), None), behind.clone()),
            ("번호 뒤 Delete", &[], vec![cut()], behind.clone(), behind.clone()),
            ("번호 뒤부터 골라 지우기", &[], vec![cut(), after(at.clone(), 0, "")], behind.clone(), behind.clone()),
            ("번호 앞부터 골라 지우기", &[], vec![cut(), insert(at.clone(), "")], (at.clone(), None), behind.clone()),
            ("번호 뒤부터 바꿔 치기", &[], vec![cut(), after(at.clone(), 0, "새")], behind.clone(), (cell(1, 2), None)),
            ("번호 앞부터 바꿔 치기", &[], vec![cut(), insert(at.clone(), "새")], (at.clone(), None), (cell(1, 2), None)),
            ("번호 앞부터 바꿔 나누기", &[], vec![cut(), EditCmd::SplitParagraph { at: at.clone() }], (at.clone(), None), (next.clone(), None)),
        ];
        for (name, first, cmds, undone, redone) in cases {
            let what = format!("hwpx={hwpx} inner={inner} {name}");
            let mut e = open(&o);
            if !first.is_empty() {
                e.apply(first, 0).expect("앞서");
            }
            e.apply(&cmds, 9000).expect("편집");
            for _ in 0..2 {
                let r = undo(&mut e);
                assert_eq!((r.caret.pos, r.caret.after), undone, "{what}: 되돌리기");
                let r = redo(&mut e);
                assert_eq!((r.caret.pos, r.caret.after), redone, "{what}: 다시 하기");
            }
        }
    }
}

/// 번호 둘이 붙은 자리에서도 고르기 시작한 쪽(둘의 앞, 사이, 뒤)으로 돌아온다. 본문에서는 그런 자리에서 시작하는 지우기를 rhwp가 하지 못한다.
#[test]
fn history_in_a_cell_keeps_the_side_of_two_numbers() {
    for (hwpx, inner) in DOCS.into_iter().filter(|d| !d.1) {
        let mut e = open(&cell_note_fixture(hwpx, inner));
        let at = cell(1, 1);
        run(&mut e, EditCmd::MakeNote { at: at.clone(), after: Some(0) });
        let o = save(&mut e);
        let cut = EditCmd::DeleteRange { from: at.clone(), to: cell(1, 2) };
        for side in [None, Some(0), Some(1)] {
            for text in ["", "새"] {
                let what = format!("hwpx={hwpx} {side:?} {text:?}");
                let put = side.map_or_else(|| insert(at.clone(), text), |k| after(at.clone(), k, text));
                let mut e = open(&o);
                e.apply(&[cut.clone(), put], 0).expect("편집");
                for _ in 0..2 {
                    let r = undo(&mut e);
                    assert_eq!((&r.caret.pos, r.caret.after), (&at, side), "{what}: 되돌리기");
                    redo(&mut e);
                }
            }
        }
    }
}

/// 번호 뒤의 칸 글을 골라 지우면(빈 넣기가 따라온다) 이어 조합한 글도 번호 뒤에 선다.
#[test]
fn text_put_over_cell_text_stays_behind_the_number() {
    for (hwpx, inner) in DOCS {
        let what = format!("hwpx={hwpx} inner={inner}");
        let o = cell_note_fixture(hwpx, inner);
        let mut e = open(&o);
        let at = cell(3, 1);
        let r = e.apply(&[EditCmd::DeleteRange { from: at.clone(), to: cell(3, 2) }, insert(at.clone(), "")], 0).expect("지우기");
        assert_eq!((&r.caret.pos, r.caret.after), (&at, Some(0)), "{what}: 번호 뒤");
        for text in ["ㅎ", "하", "한", ""] {
            e.compose_at(&at, r.caret.after, text).expect("조합");
        }
        run(&mut e, after(at.clone(), 0, "한"));
        let p = cell_para(e.core_for_test(), 3);
        assert_eq!((p.text.as_str(), p.control_text_positions()), ("칸한", vec![1]), "{what}: 번호는 새 글 앞");
        saved_as_shown(&mut e, &what);
        for _ in 0..2 {
            undo(&mut e);
        }
        assert!(save(&mut e) == o, "{what}: 되돌린 저장본");
    }
}

// ---- 넣기와 지우기 ----

/// 칸에 넣으면 뒤 번호가 밀리고, 되돌리면 처음 바이트다.
#[test]
fn a_note_goes_into_a_cell() {
    for hwpx in [false, true] {
        let o = cell_note_fixture(hwpx, false);
        // (칸, 글자, 새 번호, 새 각주의 컨트롤 순번)
        for (c, offset, n, control) in [(0, 2, 2, 0), (1, 0, 3, 0), (1, 1, 3, 0), (1, 2, 4, 1), (2, 1, 4, 0), (3, 2, 5, 1)] {
            let what = format!("hwpx={hwpx} 칸 {c} 글자 {offset}");
            let mut e = open(&o);
            let seen = screen(&e);
            let at = cell(c, offset);
            assert_eq!(e.format_state(&at, &at).expect("묻기").no_note, None, "{what}");
            let r = run(&mut e, make(at.clone()));
            let inside = TextPos { offset: 2, cell: vec![step(0, c, 0), step(control, 0, 0)], ..at.clone() };
            assert_eq!((&r.caret.pos, r.caret.zone), (&inside, Some(CaretZone::Footnote)), "{what}: 커서는 각주 안");
            assert!(r.caret.rect.is_some(), "{what}: 커서 네모");
            run(&mut e, insert(r.caret.pos, "새"));
            let mut want = named(&ALL);
            want.insert(n as usize - 1, (n, "새".into()));
            want.iter_mut().zip(1..).for_each(|(w, n)| w.0 = n);
            assert_eq!(list(&e), want, "{what}");
            saved_as_shown(&mut e, &what);
            undo(&mut e);
            let r = undo(&mut e);
            assert_eq!((r.caret.pos, r.caret.after), (at, None), "{what}: 되돌린 커서");
            assert!(screen(&e) == seen, "{what}: 되돌린 화면");
            assert!(save(&mut e) == o, "{what}: 되돌리면 처음 바이트");
            redo(&mut e);
            redo(&mut e);
            assert_eq!(list(&e), want, "{what}: 다시 하기");
            saved_as_shown(&mut e, &format!("{what}: 다시 하기"));
        }
    }
}

#[test]
fn a_note_is_dropped_from_a_cell() {
    for hwpx in [false, true] {
        let o = cell_note_fixture(hwpx, false);
        for (c, k) in [(1, 2), (3, 3)] {
            for inside in [false, true] {
                let what = format!("hwpx={hwpx} 칸 {c} inside={inside}");
                let mut e = open(&o);
                let at = cell(c, 1);
                let cmd = if inside { drop_note(note(c, 0, 3), None) } else { drop_note(at.clone(), Some(0)) };
                let r = run(&mut e, cmd);
                assert_eq!((r.caret.pos, r.caret.after, r.caret.zone), (at.clone(), None, None), "{what}: 커서는 번호 자리");
                let mut want = named(&ALL);
                want.remove(k);
                want.iter_mut().zip(1..).for_each(|(w, n)| w.0 = n);
                assert_eq!(list(&e), want, "{what}");
                saved_as_shown(&mut e, &what);
                let r = undo(&mut e);
                assert_eq!(r.caret.after, (!inside).then_some(0), "{what}: 되돌린 커서");
                assert_eq!(list(&e), named(&ALL), "{what}: 되돌린 번호");
                assert!(save(&mut e) == o, "{what}: 되돌리면 처음 바이트");
            }
        }
    }
}

/// 넣은 뒤 칸의 글과 줄을 고치고, 표의 줄을 더해도 저장된다. 앞 본문에 넣은 각주도 칸의 번호를 민다.
#[test]
fn a_new_note_lives_with_other_edits() {
    for hwpx in [false, true] {
        let what = format!("hwpx={hwpx}");
        let o = cell_note_fixture(hwpx, false);
        let mut e = open(&o);
        let r = run(&mut e, make(cell(2, 2)));
        run(&mut e, insert(r.caret.pos, "새"));
        run(&mut e, insert(cell(2, 0), "앞 글 "));
        run(&mut e, EditCmd::SplitParagraph { at: cell(2, 2) });
        let r = run(&mut e, make(body(0, 0)));
        run(&mut e, insert(r.caret.pos, "맨 앞"));
        let want = [(1, "맨 앞"), (2, "앞 각주"), (3, "안 각주"), (4, "둘째 칸 각주"), (5, "새"), (6, "주 첫째/주 둘째/주 셋째"), (7, "뒤 각주")];
        assert_eq!(list(&e), named(&want), "{what}");
        saved_as_shown(&mut e, &what);
        while e.undo(0).expect("되돌리기").is_some() {}
        assert!(save(&mut e) == o, "{what}: 되돌리면 처음 바이트");
    }
}

/// 번호 때문에 칸의 줄이 늘거나 줄면 표 높이도 따라간다: 고친 화면과 저장본을 막 연 화면이 같다.
#[test]
fn the_table_grows_with_a_number() {
    for hwpx in [false, true] {
        let what = format!("hwpx={hwpx}");
        let lines = |e: &DocEngine| cell_para(e.core_for_test(), 2).line_segs.len();
        // 표의 높이와 표가 놓인 줄의 높이.
        let high = |e: &DocEngine| {
            let p = &e.core_for_test().document().sections[0].paragraphs[1];
            let Control::Table(t) = &p.controls[0] else { panic!("표") };
            (t.common.height, p.line_segs[0].line_height)
        };
        let base = inline_table(&cell_note_fixture(hwpx, false), hwpx);
        // 칸 2의 글을 한 줄에 꽉 채운 문서.
        let with = |fill: &str| {
            let mut e = open(&base);
            run(&mut e, insert(cell(2, 2), fill));
            e
        };
        let mut fill = String::new();
        for c in ["가", "."] {
            while lines(&with(&format!("{fill}{c}"))) == 1 {
                fill.push_str(c);
            }
        }
        let mut e = with(&fill);
        assert_eq!(lines(&e), 1, "{what}");
        let full = save(&mut e);
        let was = high(&open(&full));

        let mut e = open(&full);
        run(&mut e, make(cell(2, 1)));
        assert_eq!(lines(&e), 2, "{what}: 번호가 들어 두 줄");
        let two = saved_as_shown(&mut e, &format!("{what} 넣기"));
        assert_eq!(high(&e), high(&open(&two)), "{what}: 표와 그 줄의 높이");
        let mut typed = open(&full);
        run(&mut typed, insert(cell(2, 1), "가나"));
        assert_eq!((lines(&typed), high(&typed)), (2, high(&e)), "{what}: 글로 두 줄이 된 표와 같은 높이");
        undo(&mut e);
        assert!(save(&mut e) == full, "{what}: 되돌리기");
        redo(&mut e);
        assert!(save(&mut e) == two, "{what}: 다시 하기");

        let mut e = open(&two);
        run(&mut e, drop_note(cell(2, 1), Some(0)));
        assert_eq!(lines(&e), 1, "{what}: 번호가 빠져 한 줄");
        let one = saved_as_shown(&mut e, &format!("{what} 지우기"));
        assert_eq!((high(&e), high(&open(&one))), (was, was), "{what}: 처음 높이");
        undo(&mut e);
        assert!(save(&mut e) == two, "{what}: 지우기 되돌리기");
    }
}

/// 글자처럼 놓인 표의 칸에서 글을 넣는 것과 글자 모양을 한 묶음이나 한 되돌리기로 하면(다음 글 모양으로 치기) 표와 그 줄의 높이가 모양 없이
/// 친 것과 같고, 되돌리면 받은 바이트다. 꾸밈(취소선·형광펜)은 줄을 다시 재지 않으므로 높이를 맞추는 일이 빠지기 쉽다.
#[test]
fn the_table_grows_with_painted_text() {
    let deco = || CharProps { shade: Some("#ffff00".into()), strike: Some(true), ..Default::default() };
    for hwpx in [false, true] {
        // 표의 높이, 표가 놓인 줄, 뒤 문단들의 자리.
        let high = |e: &DocEngine| {
            let ps = &e.core_for_test().document().sections[0].paragraphs;
            let Control::Table(t) = &ps[1].controls[0] else { panic!("표") };
            (t.common.height, ps[1].line_segs[0].line_height, ps[2..].iter().map(|p| p.line_segs.first().map(|l| l.vertical_pos)).collect::<Vec<_>>())
        };
        let lines = |e: &DocEngine| cell_para(e.core_for_test(), 2).line_segs.len();
        let base = inline_table(&cell_note_fixture(hwpx, false), hwpx);
        let mut fill = 1;
        let mut e = open(&base);
        run(&mut e, insert(cell(2, 2), "가"));
        while lines(&e) == 1 {
            run(&mut e, insert(cell(2, 2), "가"));
            fill += 1;
        }
        let mut e = open(&base);
        run(&mut e, insert(cell(2, 2), &"가".repeat(fill - 1)));
        let full = save(&mut e);
        let mut typed = open(&full);
        run(&mut typed, insert(cell(2, 1), "나다"));
        let grown = high(&typed);
        assert!(lines(&typed) == 2 && grown.0 > high(&open(&full)).0, "hwpx={hwpx}: 글로 자란 표");

        let paint = |from: u32, to: u32, props: CharProps| EditCmd::FormatChars { start: cell(2, from), end: cell(2, to), props };
        let bold = CharProps { bold: Some(true), ..deco() };
        let other = EditCmd::FormatChars { start: cell(1, 0), end: cell(1, 1), props: deco() };
        let whole = EditCmd::FormatChars { start: body(0, 0), end: body(2, 1), props: deco() };
        // 요청들. 모두 되돌리기 하나로 묶인다.
        let two = |props: CharProps| vec![vec![insert(cell(2, 1), "나다"), paint(1, 3, props)]];
        let cases: [(&str, Vec<Vec<EditCmd>>); 6] = [
            ("넣고 꾸밈", two(deco())),
            ("넣고 굵게와 꾸밈", two(bold)),
            ("꾸밈 뒤에 넣기", vec![vec![paint(0, 1, deco()), insert(cell(2, 1), "나다")]]),
            ("다른 칸 꾸밈 뒤에 넣기", vec![vec![other, insert(cell(2, 1), "나다")]]),
            ("넣고 본문 여러 문단 꾸밈, 그 뒤 넣기", vec![vec![insert(cell(2, 1), "나"), whole, insert(cell(2, 2), "다")]]),
            ("꾸밈으로 치기 시작해 이어 치기", vec![vec![insert(cell(2, 1), "."), paint(1, 2, deco())], vec![insert(cell(2, 2), "나다")]]),
        ];
        for (name, batches) in cases {
            let what = format!("hwpx={hwpx} {name}");
            let mut e = open(&full);
            for cmds in &batches {
                e.apply(cmds, 0).expect(&what);
            }
            assert_eq!((lines(&e), high(&e)), (2, grown.clone()), "{what}");
            let after = save(&mut e);
            let again = high(&open(&after));
            assert_eq!((again.0, again.1), (grown.0, grown.1), "{what}: 저장본");
            undo(&mut e);
            assert_eq!(high(&e), high(&open(&full)), "{what}: 되돌리면 처음 높이");
            assert!(save(&mut e) == full, "{what}: 되돌리면 받은 바이트");
            redo(&mut e);
            assert_eq!(high(&e), grown, "{what}: 다시 하기");
            assert!(save(&mut e) == after, "{what}: 다시 하기 바이트");
        }

        // 글자 크기로 자란 표: 고른 칸이 하나든 여럿이든 따로 바꾼 것과 같고, 되돌리면 뒤 문단까지 제자리다.
        let big = |c: u32| EditCmd::FormatChars { start: cell(c, 0), end: cell(c, 1), props: CharProps { size: Some(2400), ..deco() } };
        for cells in [&[2][..], &[1, 2, 3]] {
            let what = format!("hwpx={hwpx} 크기 {cells:?}");
            let mut apart = open(&full);
            cells.iter().for_each(|c| drop(run(&mut apart, big(*c))));
            let mut e = open(&full);
            e.apply(&cells.iter().map(|c| big(*c)).collect::<Vec<_>>(), 0).expect(&what);
            assert!(high(&e).0 > high(&open(&full)).0, "{what}: 자란다");
            assert_eq!(high(&e), high(&apart), "{what}: 따로 바꾼 것과 같다");
            let after = save(&mut e);
            undo(&mut e);
            assert_eq!(high(&e), high(&open(&full)), "{what}: 되돌리면 처음 높이");
            assert!(save(&mut e) == full, "{what}: 되돌리면 받은 바이트");
            redo(&mut e);
            assert!(save(&mut e) == after, "{what}: 다시 하기 바이트");
        }
    }
}

/// 글자처럼 놓인 표의 칸 여럿에 모양을 주는 요청은 배치 중간에 쪽을 많아야 한 번 나눈다. 줄이 그대로면(정렬) 나누지 않는다. 표 높이와 뒤
/// 문단은 하나씩 한 것과 같고, 되돌리면 제자리다.
#[test]
fn many_painted_cells_settle_once() {
    let chars = |c: u32, props: CharProps| EditCmd::FormatChars { start: cell(c, 0), end: cell(c, 1), props };
    let paras = |c: u32, props: ParaProps| EditCmd::FormatParas { start: cell(c, 0), end: cell(c, 0), props };
    let deco = || CharProps { shade: Some("#ffff00".into()), strike: Some(true), ..Default::default() };
    let size = |s: u32| CharProps { size: Some(s), ..Default::default() };
    let middle = || ParaProps { align: Some(Align::Center), ..Default::default() };
    let airy = || ParaProps { space_before: Some(3000), ..Default::default() };
    let state = |e: &DocEngine| {
        let ps = &e.core_for_test().document().sections[0].paragraphs;
        let Control::Table(t) = &ps[1].controls[0] else { panic!("표") };
        (t.common.height, format!("{ps:?}"))
    };
    for hwpx in [false, true] {
        let full = inline_table(&cell_note_fixture(hwpx, false), hwpx);
        let mut tall = open(&full);
        run(&mut tall, chars(0, size(2400)));
        let tall = tall.copy_format(&cell(0, 0), &cell(0, 1)).expect("뜨기");
        let paste = |c: u32| EditCmd::PasteFormat { start: cell(c, 0), end: cell(c, 1), brush: Some(tall.clone()) };
        let all = |f: &dyn Fn(u32) -> Vec<EditCmd>| (0..4).flat_map(f).collect::<Vec<_>>();
        // 이름, 명령들, 표가 자라는가.
        let cases: [(&str, Vec<EditCmd>, bool); 9] = [
            ("정렬", all(&|c| vec![paras(c, middle())]), false),
            ("꾸밈", all(&|c| vec![chars(c, deco())]), false),
            ("굵게", all(&|c| vec![chars(c, CharProps { bold: Some(true), ..deco() })]), false),
            ("크기", all(&|c| vec![chars(c, size(2400))]), true),
            ("문단 앞 간격", all(&|c| vec![paras(c, airy())]), true),
            ("크기와 꾸밈", all(&|c| vec![chars(c, CharProps { size: Some(2400), ..deco() })]), true),
            ("서식 붙이기", all(&|c| vec![paste(c)]), true),
            ("한 칸만 자람", vec![chars(1, deco()), chars(2, size(2400)), paras(3, middle())], true),
            ("키웠다 줄임", vec![chars(2, size(2400)), chars(1, size(1000)), chars(2, size(1000)), paras(2, middle())], false),
        ];
        for (name, cmds, grows) in cases {
            let what = format!("hwpx={hwpx} {name}");
            let mut apart = open(&full);
            cmds.iter().for_each(|c| drop(run(&mut apart, c.clone())));
            let mut e = open(&full);
            let was = state(&e);
            e.apply(&cmds, 0).expect(&what);
            let (one, each) = (state(&e), state(&apart));
            assert_eq!((one.0, one.0 > was.0), (each.0, grows), "{what}: 표 높이");
            // 자랐다 도로 준 표를 하나씩 고치면 뒤 문단에 옮긴 적이 있다는 표시만 남는다.
            let placed = |s: &str| s.replace("stored_flow_shifted: true", "stored_flow_shifted: false");
            assert!(placed(&one.1) == placed(&each.1), "{what}: 하나씩 한 것과 같은 모형");
            let after = save(&mut e);
            assert_eq!(state(&open(&after)).0, one.0, "{what}: 저장본의 표 높이");
            undo(&mut e);
            assert!(state(&e) == was, "{what}: 되돌리면 받은 모형");
            assert!(save(&mut e) == full, "{what}: 되돌리면 받은 바이트");
            redo(&mut e);
            assert!(state(&e) == one && save(&mut e) == after, "{what}: 다시 하기");
        }
    }
}

/// 글자처럼 놓인 표의, 이미 한 번 고친 칸 문단에 문단 뒤 간격만 다른 서식을 붙인다. 달라지는 것은 그 문단의 줄이 아니라 같은 칸 뒤 문단의
/// 자리고, 줄 배치 없이 온 칸이면 그것도 없다. 그래도 표 높이와 표 뒤 문단은 간격을 값으로 준 것과 같고, 되돌리기와 다시 하기를 되풀이해도
/// 밀린 것이 쌓이지 않는다.
#[test]
fn pasted_space_below_moves_the_table() {
    let inner = |para: u32, offset: u32| TextPos { cell: vec![step(0, 0, 1), step(0, 0, para)], ..body(1, offset) };
    let low = |para: u32, offset: u32| TextPos { cell: vec![step(0, 2, para)], ..body(1, offset) };
    type At<'a> = &'a dyn Fn(u32, u32) -> TextPos;
    // 표 높이, 표가 놓인 줄, 표 뒤 문단의 자리.
    let placed = |e: &DocEngine| {
        let ps = &e.core_for_test().document().sections[0].paragraphs;
        let Control::Table(t) = &ps[1].controls[0] else { panic!("표") };
        let lines = |p: &Paragraph| p.line_segs.iter().map(|l| (l.vertical_pos, l.line_height)).collect::<Vec<_>>();
        (t.common.height, ps[1..].iter().map(lines).collect::<Vec<_>>())
    };
    let model = |e: &DocEngine| format!("{:?}", e.core_for_test().document().sections[0].paragraphs);
    let chars = |at: At, props: CharProps| EditCmd::FormatChars { start: at(0, 0), end: at(0, 1), props };
    // 넉넉히 준다: 고친 표시가 없는 hwp에서 rhwp는 적힌 높이의 1.5배까지 는 표를 적힌 높이에 눌러 담는다.
    let below = |at: At| EditCmd::FormatParas { start: at(0, 0), end: at(0, 0), props: ParaProps { space_after: Some(20000), ..Default::default() } };
    let looks = [
        ("글자 모양은 같음", CharProps::default()),
        ("색", CharProps { color: Some("#c00000".into()), ..Default::default() }),
        ("굵게와 형광펜", CharProps { bold: Some(true), shade: Some("#ffff00".into()), ..Default::default() }),
    ];
    for (hwpx, bare) in [(false, false), (true, false), (true, true)] {
        let mut e = open(&inline_table(&cell_note_fixture(hwpx, false), hwpx));
        for at in [&low as At, &inner] {
            run(&mut e, EditCmd::SplitParagraph { at: at(0, 1) });
            run(&mut e, insert(at(1, 0), "가운데"));
            run(&mut e, EditCmd::SplitParagraph { at: at(1, 2) });
        }
        let base = if bare { without_cell_lines(&save(&mut e)) } else { save(&mut e) };
        for (place, at) in [("칸", &low as At), ("안쪽 표의 칸", &inner)] {
            for (name, props) in &looks {
                let what = format!("hwpx={hwpx} bare={bare} {place}, {name}");
                let ready = || {
                    let mut e = open(&base);
                    run(&mut e, chars(at, CharProps { size: Some(1200), ..Default::default() }));
                    e
                };
                let some = *props != CharProps::default();
                let mut direct = ready();
                run(&mut direct, below(at));
                if some {
                    run(&mut direct, chars(at, props.clone()));
                }
                let brush = direct.copy_format(&at(0, 0), &at(0, 1)).expect("뜨기");
                let mut e = ready();
                let (was, stood) = (model(&e), placed(&e));
                run(&mut e, EditCmd::PasteFormat { start: at(0, 0), end: at(0, 1), brush: Some(brush) });
                assert!(placed(&direct).0 > stood.0, "{what}: 자란다");
                assert_eq!(placed(&e), placed(&direct), "{what}: 값으로 준 것과 같다");
                let (now, after) = (model(&e), save(&mut e));
                assert_eq!(placed(&open(&after)), placed(&e), "{what}: 저장본");
                for k in 1..=2 {
                    undo(&mut e);
                    assert_eq!(placed(&e), stood, "{what}: 되돌리기 {k}");
                    assert!(model(&e) == was, "{what}: 되돌린 모형 {k}");
                    redo(&mut e);
                    assert_eq!(placed(&e), placed(&direct), "{what}: 다시 하기 {k}");
                    assert!(model(&e) == now && save(&mut e) == after, "{what}: 다시 한 모형 {k}");
                }
            }
        }
    }
}

// ---- 할 수 없는 곳 ----

/// 안쪽 표의 칸, 다단 구역, 잠긴 표 문단, 안쪽만 열린 표의 넣기·지우기. 문서는 그대로다.
#[test]
fn places_that_stay_closed() {
    for (hwpx, inner) in DOCS {
        let what = format!("hwpx={hwpx} inner={inner}");
        let o = cell_note_fixture(hwpx, inner);
        let mut e = open(&o);
        let nested = |offset, more: &[CellStep]| TextPos { cell: [&[step(0, 0, 1), step(0, 0, 0)], more].concat(), ..body(1, offset) };
        let deep = nested(2, &[step(0, 0, 0)]);
        assert_eq!(code(e.apply(&[insert(deep.clone(), "가")], 0)), ErrorCode::ZoneUnsupported, "{what}");
        assert_eq!(code(e.compose(&deep, "ㄱ")), ErrorCode::ZoneUnsupported, "{what}");
        assert_eq!(code(e.apply(&[make(nested(1, &[]))], 0)), ErrorCode::ZoneUnsupported, "{what}");
        assert!(e.apply(&[after(nested(1, &[]), 0, "가")], 0).is_err(), "{what}");
        assert_eq!(e.format_state(&nested(1, &[]), &nested(1, &[])).expect("묻기").no_note, Some(NoNote::Place), "{what}");
        if inner {
            // 번호를 바꾸려면 표 문단이 통째로 열려야 한다.
            for (cmd, at) in [(make(cell(2, 1)), cell(2, 1)), (drop_note(note(3, 0, 2), None), note(3, 0, 2))] {
                assert_eq!(code(e.apply(&[cmd], 0)), ErrorCode::PartLocked, "{what}");
                assert_eq!(e.format_state(&at, &at).expect("묻기").no_note, Some(NoNote::Locked), "{what}");
            }
        }
        assert!(e.revision() == 0 && save(&mut e) == o, "{what}: 그대로");
    }
}

/// 다단 구역에서는 칸의 각주를 받지 않는다. 본문 각주는 그대로 된다.
#[test]
fn a_section_with_columns_keeps_its_cell_notes_shut() {
    for hwpx in [false, true] {
        let mut core = DocumentCore::from_bytes(&cell_note_fixture(hwpx, false)).expect("열기");
        core.set_column_def_native(0, 2, 0, true, 1000).expect("두 단");
        core.document_mut().sections[0].raw_stream = None;
        let o = if hwpx { core.export_hwpx_native() } else { core.export_hwp_native() }.expect("내보내기");
        let mut e = open(&o);
        assert_eq!(code(e.apply(&[insert(note(3, 0, 2), "가")], 0)), ErrorCode::ZoneUnsupported, "hwpx={hwpx}");
        assert_eq!(code(e.apply(&[make(cell(3, 1))], 0)), ErrorCode::ZoneUnsupported, "hwpx={hwpx}");
        assert_eq!(e.format_state(&cell(3, 1), &cell(3, 1)).expect("묻기").no_note, Some(NoNote::Place), "hwpx={hwpx}");
        run(&mut e, insert(cell(3, 1), "가"));
        undo(&mut e);
        assert!(save(&mut e) == o, "hwpx={hwpx}");
    }
}

/// 원본과 다르게 쓰이는 각주는 고치기 전에 막고, 그 칸의 글과 다른 칸의 각주는 열려 있다. 칸의 글을 고쳐도 그 각주는 받은 바이트 그대로다.
#[test]
fn a_note_rhwp_writes_differently_is_locked() {
    for hwpx in [false, true] {
        let o = odd_cell_note_fixture(hwpx, false);
        let mut e = open(&o);
        let at = note(1, 0, 2);
        let props = CharProps { bold: Some(true), ..CharProps::default() };
        for cmd in [
            insert(at.clone(), "가"),
            EditCmd::SplitParagraph { at: at.clone() },
            EditCmd::DeleteRange { from: at.clone(), to: note(1, 0, 3) },
            EditCmd::FormatChars { start: at.clone(), end: note(1, 0, 3), props },
            drop_note(at.clone(), None),
        ] {
            let what = format!("hwpx={hwpx} {cmd:?}");
            assert_eq!(code(e.apply(&[cmd], 0)), ErrorCode::PartLocked, "{what}");
        }
        assert!(e.format_state(&at, &at).expect("모양").locked, "hwpx={hwpx}");
        assert!(!e.format_state(&note(3, 0, 2), &note(3, 0, 2)).expect("모양").locked, "hwpx={hwpx}");
        run(&mut e, insert(note(3, 0, 2), "연 "));
        run(&mut e, insert(cell(1, 2), "글"));
        let out = saved_as_shown(&mut e, &format!("hwpx={hwpx}"));
        assert_eq!(odd_part(&out), odd_part(&o), "hwpx={hwpx}");
        undo(&mut e);
        undo(&mut e);
        assert!(save(&mut e) == o, "hwpx={hwpx}");
    }
}

/// 칸의 글이 잠겨도 그 칸의 각주는 고친다. 각주의 문단을 나눠도 표 문단의 나머지는 받은 바이트 그대로다.
#[test]
fn a_note_opens_in_a_locked_cell_paragraph() {
    for hwpx in [false, true] {
        let what = format!("hwpx={hwpx}");
        let o = odd_cell_note_fixture(hwpx, true);
        let mut e = open(&o);
        assert_eq!(code(e.apply(&[insert(cell(3, 1), "가")], 0)), ErrorCode::PartLocked, "{what}");
        assert_eq!(code(e.apply(&[after(cell(3, 1), 0, "가")], 0)), ErrorCode::PartLocked, "{what}");
        for cmds in [vec![insert(note(3, 0, 2), "연 ")], vec![EditCmd::SplitParagraph { at: note(3, 0, 3) }, insert(note(3, 1, 0), "새")]] {
            e.apply(&cmds, 0).expect(&what);
            let out = saved_as_shown(&mut e, &what);
            outside(&o, &out, 2, true, &what);
            undo(&mut e);
            assert!(save(&mut e) == o, "{what}");
        }
    }
}

/// 다르게 손질한 각주 문단의 바이트(hwp는 문단 머리부터 글까지의 레코드, hwpx는 글 조각).
fn odd_part(file: &[u8]) -> Vec<u8> {
    let sec = section(file);
    if file.starts_with(b"PK") {
        let x = std::str::from_utf8(&sec).expect("UTF-8");
        let at = x.find("charStyleIDRef=\"0\">").expect("손질한 글 조각");
        let end = at + x[at..].find('/').expect("닫는 표");
        return sec[at..end].to_vec();
    }
    let recs = parse_recs(&sec).expect("레코드");
    let i = recs.iter().position(|r| r.tag == TAG_PARA_HEADER && r.end - r.body == 22 && r.level > 3).expect("줄인 문단 머리");
    sec[recs[i].start..recs[i + 1].end].to_vec()
}

/// 잠금을 지나 고친 각주는 병합이 거절하고, 병합본의 각주를 손으로 어긋나게 하면 독립 검사가 잡는다.
#[test]
fn merging_a_wrong_note_is_refused() {
    fn text(e: &mut DocEngine, cell: usize, note: &str) {
        let sec = &mut e.core_mut_for_test().document_mut().sections[0];
        sec.raw_stream = None;
        let Control::Table(t) = &mut sec.paragraphs[1].controls[0] else { panic!("표") };
        let Control::Footnote(f) = &mut t.cells[cell].paragraphs[0].controls[0] else { panic!("각주") };
        f.paragraphs[0].text = f.paragraphs[0].text.replace("칸", note).replace("첫", note);
    }
    let merged = |e: &mut DocEngine| {
        let mut snap = e.export_for_save().expect("내보내기");
        snap.journal.touch(0, 3);
        let out = merge(&snap.base, &snap.r1, &snap.journal, &PreserveOptions::default()).map(|(b, _)| b);
        (snap, out)
    };
    for hwpx in [false, true] {
        let mut e = open(&odd_cell_note_fixture(hwpx, false));
        e.ensure_base_for_test().expect("기준");
        text(&mut e, 1, "간");
        let (_, out) = merged(&mut e);
        assert!(matches!(out, Err(PreserveError::InnerConflict { section: 0, .. })), "hwpx={hwpx}: {:?}", out.map(drop));

        let mut e = open(&cell_note_fixture(hwpx, true));
        e.ensure_base_for_test().expect("기준");
        text(&mut e, 3, "새");
        let (snap, out) = merged(&mut e);
        let out = out.expect("병합");
        assert_eq!(verify_units(&snap.base, &out, &snap.r1, &snap.journal), Ok(()), "hwpx={hwpx}");
        for (from, to) in [("주 새째", "주 색째"), ("둘째 칸 각주", "둘째 칸 갹주")] {
            let bad = swap_text(&out, from, to);
            assert_eq!(
                verify_units(&snap.base, &bad, &snap.r1, &snap.journal),
                Err(VerifyFailure::Outside { section: 0, unit: 1 }),
                "hwpx={hwpx} {from}"
            );
        }
    }
}

/// 칸 3의 각주(문단 셋) 가운데 `lined`인 문단에만 줄 배치를 남긴 문서.
fn mixed_lines(hwpx: bool, lined: [bool; 3]) -> Vec<u8> {
    let mut core = DocumentCore::from_bytes(&cell_note_fixture(hwpx, false)).expect("열기");
    let sec = &mut core.document_mut().sections[0];
    sec.raw_stream = None;
    let Control::Table(t) = &mut sec.paragraphs[1].controls[0] else { panic!("표") };
    let Control::Footnote(n) = &mut t.cells[3].paragraphs[0].controls[0] else { panic!("각주") };
    assert_eq!(n.paragraphs.len(), 3);
    for (p, on) in n.paragraphs.iter_mut().zip(lined) {
        assert!(!p.line_segs.is_empty(), "시험 준비");
        p.line_segs.iter_mut().for_each(|l| l.tag &= !(1 << 31));
        if !on {
            p.line_segs.clear();
        }
    }
    if hwpx { core.export_hwpx_native() } else { core.export_hwp_native() }.expect("내보내기")
}

/// 줄 배치가 없는 문단이 섞인 각주를 고쳐도 아래 문단이 위로 겹치지 않고, 손대지 않은 문단의 줄 배치는 받은 값이다(머리말 표의 칸은
/// `zone_cell`이 본다).
#[test]
fn note_paragraphs_without_lines_stay_in_place() {
    let lines = |e: &DocEngine| -> Vec<Vec<(i32, i32)>> {
        let c = &cell_para(e.core_for_test(), 3).controls[0];
        let Control::Footnote(n) = c else { panic!("각주") };
        n.paragraphs.iter().map(|p| p.line_segs.iter().map(|l| (l.vertical_pos, l.line_height)).collect()).collect()
    };
    let stacked = |e: &mut DocEngine, what: &str| {
        let ends: Vec<u32> = texts(e, 3).iter().map(|t| t.chars().count() as u32).collect();
        let t: Vec<_> = (0..).zip(ends).map(|(p, end)| e.caret_rect(&note(3, p, end)).expect(what).expect(what)).map(|r| (r.y, r.height)).collect();
        assert!(t.windows(2).all(|w| w[1].0 >= w[0].0 + w[0].1 - 0.5), "{what}: 겹치지 않는다 {t:?}");
    };
    let cases = [
        ([true, false, true], vec![insert(note(3, 0, 4), "가")], vec![1, 2]),
        ([false, false, true], vec![insert(note(3, 1, 2), "가")], vec![0, 2]),
        ([false, false, false], vec![EditCmd::SplitParagraph { at: note(3, 2, 2) }, insert(note(3, 1, 2), "가")], vec![0]),
    ];
    for hwpx in [false, true] {
        for (lined, cmds, kept) in &cases {
            let what = format!("hwpx={hwpx} {lined:?}");
            let o = mixed_lines(hwpx, *lined);
            let mut e = open(&o);
            let was = lines(&e);
            stacked(&mut e, &what);
            for cmd in cmds {
                run(&mut e, cmd.clone());
                stacked(&mut e, &what);
            }
            for &p in kept {
                assert_eq!(lines(&e)[p], was[p], "{what}: 손대지 않은 문단 {p}");
            }
            saved_as_shown(&mut e, &what);
            while e.undo(0).expect("되돌리기").is_some() {}
            assert!(save(&mut e) == o, "{what}: 되돌리기");
        }
    }
}

/// 쪽 0에 그려진 글 `text`의 가운데.
fn drawn(e: &DocEngine, text: &str) -> Option<(f32, f32)> {
    fn walk(n: &RenderNode, text: &str) -> Option<(f32, f32)> {
        let b = &n.bbox;
        let own = matches!(&n.node_type, RenderNodeType::TextRun(r) if r.text.contains(text));
        own.then_some(((b.x + b.width / 2.0) as f32, (b.y + b.height / 2.0) as f32)).or_else(|| n.children.iter().find_map(|c| walk(c, text)))
    }
    walk(&e.core_for_test().build_page_render_tree(0).expect("그림 나무").root, text)
}

/// 각주 안의 표와 글상자에 달린 각주는 고칠 수 있는 자리가 아니다. 눌러도 순번이 같은 다른 표의 칸이나 다른 각주로 가지 않는다.
#[test]
fn tables_in_notes_and_notes_in_boxes_are_not_mistaken() {
    for hwpx in [false, true] {
        let mut core = DocumentCore::from_bytes(&cell_note_fixture(hwpx, false)).expect("열기");
        core.create_shape_control_native(0, 2, 0, 12_000, 4000, 0, 6000, false, "InFrontOfText", "textbox", false, false, &[]).expect("글상자");
        let sec = &mut core.document_mut().sections[0];
        sec.raw_stream = None;
        // 표 하나를 떼어 글을 바꾼다: 각주 4(칸 3)와 각주 5(본문)의 끝 문단으로 넣는다.
        let host = sec.paragraphs[1].clone();
        let with = |text: &str| {
            let mut p = host.clone();
            let Control::Table(t) = &mut p.controls[0] else { panic!("표") };
            for (k, c) in t.cells.iter_mut().enumerate() {
                c.paragraphs = vec![Paragraph::default()];
                c.paragraphs[0].insert_text_at(0, &format!("{text}{k}"));
            }
            p
        };
        let note_in = |p: &mut Paragraph| -> usize { p.controls.iter().position(|c| matches!(c, Control::Footnote(_))).expect("각주") };
        let Control::Table(t) = &mut sec.paragraphs[1].controls[0] else { panic!("표") };
        let p = &mut t.cells[3].paragraphs[0];
        let k = note_in(p);
        let Control::Footnote(n) = &mut p.controls[k] else { panic!("각주") };
        n.paragraphs.push(with("칸표"));
        let p = &mut sec.paragraphs[2];
        let k = note_in(p);
        let mut boxed = p.controls[k].clone();
        let Control::Footnote(n) = &mut p.controls[k] else { panic!("각주") };
        n.paragraphs.push(with("본표"));
        // 글상자의 글에도 각주를 단다.
        let Control::Footnote(n) = &mut boxed else { panic!("각주") };
        n.number = 6;
        let end = n.paragraphs[0].text.chars().count();
        n.paragraphs[0].insert_text_at(end, "상자각주");
        let s = p.controls.iter_mut().find_map(|c| if let Control::Shape(s) = c { Some(s) } else { None }).expect("글상자");
        let text = &mut s.drawing_mut().and_then(|d| d.text_box.as_mut()).expect("글상자 글").paragraphs[0];
        text.insert_text_at(0, "상자");
        text.controls.insert(0, boxed);
        text.ctrl_data_records.insert(0, None);
        text.char_count += 8;
        text.control_mask |= 1 << 0x11;
        text.char_offsets = vec![0, 9];
        let o = if hwpx { core.export_hwpx_native() } else { core.export_hwp_native() }.expect("내보내기");
        let mut e = open(&o);
        let mut press = |text: &str| {
            let (x, y) = drawn(&e, text).expect(text);
            e.hit(0, x, y).expect("누르기").map(|c| (c.zone, c.pos.para, c.pos.cell))
        };
        // 각주 안의 표를 누르면 그 각주의 글이다(표의 문단에는 글이 없어 그 앞 문단이다).
        let what = format!("hwpx={hwpx}");
        assert_eq!(press("칸표"), Some((Some(CaretZone::Footnote), 1, note(3, 2, 0).cell)), "{what}: 칸 각주 안의 표");
        assert_eq!(press("본표"), Some((Some(CaretZone::Footnote), 2, vec![step(1, 0, 0)])), "{what}: 본문 각주 안의 표");
        assert_eq!(press("상자각주"), None, "{what}: 글상자에 달린 각주");
    }
}
