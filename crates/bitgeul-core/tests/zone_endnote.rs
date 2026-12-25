//! 본문 문단에 바로 달린 미주의 글 고치기(넣기·지우기·바꾸기·나누기·합치기·조합)와 커서·누르기·선택·이동, 찾은 곳 바꾸기.
//! `cargo test -p bitgeul-core --all-features --test zone_endnote`
//!
//! 저장은 제품과 같은 길이다(내보내기 → 병합 → 단위 검사 → 검증). 화면은 저장본을 막 연 화면과 그림째 견준다.
//! 열지 않은 명령의 거절은 `tests/zone.rs`에 있다. 표본은 `endnote_gate`가 잰다. 설계는 docs/dev/M5-글자리-넓히기.md 18절.
#![cfg(feature = "testkit")]

use std::collections::BTreeMap;
use std::io::Cursor;
use std::sync::OnceLock;

use bitgeul_core::engine::{DocEngine, EngineError};
use bitgeul_core::preserve::{note_walk, text_walk};
use bitgeul_core::protocol::{
    Caret, CaretRect, CaretZone, CellStep, EditCmd, EditResult, EndnoteShut, ErrorCode, FindRange, FindZone, Motion, TextPos,
};
use bitgeul_core::testkit::{edit_fixture, lock_paras, picture_fixture, EditFixture};
use rhwp::model::control::Control;
use rhwp::model::footnote::Endnote;
use rhwp::model::page::{ColumnDef, PageDef};
use rhwp::model::shape::{HorzRelTo, TextWrap, VertAlign, VertRelTo};
use rhwp::model::paragraph::{ColumnBreakType, Paragraph};
use rhwp::model::table::Table;
use rhwp::renderer::render_tree::{RenderNode, RenderNodeType};
use rhwp::DocumentCore;

const FORMATS: [bool; 2] = [false, true];
const COLUMNS: [u16; 2] = [1, 2];
const TAGS: &str = "/RhwpLineSegTags";
/// `three`에서 미주가 달린 본문 문단.
const HOSTS: [u32; 3] = [2, 4, 6];

// ---- 시험 문서 ----

fn control_of(core: &DocumentCore, para: u32) -> u32 {
    let p = &core.document().sections[0].paragraphs[para as usize];
    p.controls.iter().position(|c| matches!(c, Control::Endnote(_))).expect("미주") as u32
}

fn note_of(core: &DocumentCore, para: u32) -> &Endnote {
    match &core.document().sections[0].paragraphs[para as usize].controls[control_of(core, para) as usize] {
        Control::Endnote(n) => n,
        _ => unreachable!(),
    }
}

fn notes_mut(core: &mut DocumentCore) -> impl Iterator<Item = &mut Endnote> {
    let controls = core.document_mut().sections.iter_mut().flat_map(|s| &mut s.paragraphs).flat_map(|p| &mut p.controls);
    controls.filter_map(|c| if let Control::Endnote(n) = c { Some(&mut **n) } else { None })
}

/// 본문 문단 `para`의 글자 `at`에 미주를 달고 문단마다 글을 넣는다.
fn note(core: &mut DocumentCore, para: u32, at: usize, texts: &[&str]) {
    let p = para as usize;
    core.insert_endnote_native(0, p, at).expect("미주 넣기");
    let c = control_of(core, para) as usize;
    let mut end = note_of(core, para).paragraphs[0].text.chars().count();
    for (i, t) in texts.iter().enumerate() {
        if i > 0 {
            core.split_paragraph_in_footnote_native(0, p, c, i - 1, end, None).expect("나누기");
            end = 0;
        }
        core.insert_text_in_footnote_native(0, p, c, i, end, t).expect("글");
        end += t.chars().count();
    }
}

/// 내보낸다. 미주의 줄을 rhwp 계산보다 높게 차례로 쌓고 rhwp의 줄 배치 표지를 빼, 한/글이 쓴 문서처럼 만든다.
fn export(mut core: DocumentCore, hwpx: bool) -> Vec<u8> {
    for n in notes_mut(&mut core) {
        let mut at = 0;
        for l in n.paragraphs.iter_mut().flat_map(|p| &mut p.line_segs) {
            l.line_height += 100;
            l.text_height += 100;
            l.vertical_pos = at;
            l.tag &= !(1u32 << 31);
            at += l.line_height + l.line_spacing;
        }
    }
    let doc = core.document_mut();
    doc.sections.iter_mut().for_each(|s| s.raw_stream = None);
    doc.extra_streams.retain(|(n, _)| n != TAGS);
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

/// 한 쪽짜리 본문에 미주 셋. 가운데 미주는 세 문단("주 첫째", "주 둘째", "주 셋째")이다.
fn three_with(hwpx: bool, columns: u16, f: impl FnOnce(&mut DocumentCore)) -> Vec<u8> {
    three_on(1, hwpx, columns, f)
}

/// 본문이 `pages`쪽인 `three_with`. 쪽이 늘면 시험이 느려진다.
fn three_on(pages: u32, hwpx: bool, columns: u16, f: impl FnOnce(&mut DocumentCore)) -> Vec<u8> {
    let mut core = DocumentCore::from_bytes(&edit_fixture(EditFixture::Plain { pages })).expect("열기");
    if columns > 1 {
        core.set_column_def_native(0, columns, 0, true, 1134).expect("단 나누기");
    }
    note(&mut core, HOSTS[0], 2, &["앞 미주"]);
    note(&mut core, HOSTS[1], 2, &["주 첫째", "주 둘째", "주 셋째"]);
    note(&mut core, HOSTS[2], 2, &["뒤 미주"]);
    f(&mut core);
    export(core, hwpx)
}

/// 본문 문단 `para`부터 같은 쪽 안에서 단을 `change`한 대로 바꾼다(한/글의 다단 나누기).
fn turn(core: &mut DocumentCore, para: usize, change: impl FnOnce(&mut ColumnDef)) {
    let paras = &mut core.document_mut().sections[0].paragraphs;
    let first = paras[0].controls.iter().find_map(|c| if let Control::ColumnDef(d) = c { Some(d.clone()) } else { None });
    let mut def = first.expect("단 정의");
    def.raw_attr = 0;
    change(&mut def);
    let p = &mut paras[para];
    p.controls.insert(0, Control::ColumnDef(def));
    p.ctrl_data_records.insert(0, None);
    p.char_offsets.iter_mut().for_each(|o| *o += 8);
    p.char_count += 8;
    p.control_mask |= 1 << 2;
    p.column_type = ColumnBreakType::MultiColumn;
}

fn even(count: u16) -> impl Fn(&mut ColumnDef) {
    move |d| (d.column_count, d.same_width, d.spacing) = (count, true, 1134)
}

/// 고치지 않은 `three_with`. 만드는 데 여느 명령의 몇 배가 걸려 한 번만 만든다.
fn three(hwpx: bool, columns: u16) -> Vec<u8> {
    static MADE: [OnceLock<Vec<u8>>; 4] = [const { OnceLock::new() }; 4];
    MADE[usize::from(hwpx) * 2 + usize::from(columns > 1)].get_or_init(|| three_with(hwpx, columns, |_| {})).clone()
}

fn every() -> impl Iterator<Item = (bool, u16)> {
    FORMATS.into_iter().flat_map(|h| COLUMNS.map(|c| (h, c)))
}

/// 오래 걸리는 시험은 둘만 본다.
const FEW: [(bool, u16); 2] = [(false, 2), (true, 1)];

// ---- 도우미 ----

fn open(o: &[u8]) -> DocEngine {
    DocEngine::open(o).expect("열기")
}

/// 본문 문단 `host`에 달린 미주 안 자리.
fn at_in(e: &DocEngine, host: u32, para: u32, offset: u32) -> TextPos {
    let control = control_of(e.core_for_test(), host);
    TextPos { section: 0, para: host, offset, cell: vec![CellStep { control, cell: 0, para }] }
}

/// 가운데 미주 안 자리.
fn mid(e: &DocEngine, para: u32, offset: u32) -> TextPos {
    at_in(e, HOSTS[1], para, offset)
}

/// `mid`를 엔진 없이 만든다.
fn spots(e: &DocEngine) -> impl Fn(u32, u32) -> TextPos {
    let control = control_of(e.core_for_test(), HOSTS[1]);
    move |para, offset| TextPos { section: 0, para: HOSTS[1], offset, cell: vec![CellStep { control, cell: 0, para }] }
}

fn body(para: u32, offset: u32) -> TextPos {
    TextPos { section: 0, para, offset, cell: vec![] }
}

fn insert(at: TextPos, text: &str) -> EditCmd {
    EditCmd::InsertText { at, text: text.into() }
}

fn texts(e: &DocEngine, host: u32) -> Vec<String> {
    note_of(e.core_for_test(), host).paragraphs.iter().map(|p| p.text.clone()).collect()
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

/// 미주 밖의 글과 미주의 글.
fn walks(e: &DocEngine) -> (Vec<String>, Vec<String>) {
    (text_walk(e.core_for_test()), note_walk(e.core_for_test()))
}

fn code<T>(r: Result<T, EngineError>) -> ErrorCode {
    r.map(drop).expect_err("막음").code
}

/// 그려진 줄 하나: 쪽, 네모, 글.
#[derive(Debug, Clone, PartialEq)]
struct Drawn {
    page: u32,
    x: f64,
    y: f64,
    right: f64,
    bottom: f64,
    text: String,
}

/// 그림 나무의 문단 번호마다 그려진 줄(미주는 본문 문단 다음 번호들이다).
fn lines(e: &DocEngine) -> BTreeMap<usize, Vec<Drawn>> {
    fn walk(n: &RenderNode, page: u32, out: &mut BTreeMap<usize, Vec<Drawn>>) {
        if let RenderNodeType::TextLine(l) = &n.node_type {
            let mut text = String::new();
            for c in &n.children {
                if let RenderNodeType::TextRun(r) = &c.node_type {
                    text.push_str(&r.text);
                }
            }
            let right = n.children.iter().map(|c| c.bbox.x + c.bbox.width).fold(n.bbox.x, f64::max);
            let line = Drawn { page, x: n.bbox.x, y: n.bbox.y, right, bottom: n.bbox.y + n.bbox.height, text };
            // 표 칸의 줄에는 번호가 없다.
            out.entry(l.para_index.unwrap_or(usize::MAX)).or_default().push(line);
            return;
        }
        n.children.iter().for_each(|c| walk(c, page, out));
    }
    let mut out = BTreeMap::new();
    for p in 0..e.page_count() {
        walk(&e.core_for_test().build_page_render_tree(p).expect("그림 나무").root, p, &mut out);
    }
    out
}

/// 본문 문단 수. 그린 번호로는 가운데 미주의 첫 문단이 이 다음 다음이다.
fn count(e: &DocEngine) -> usize {
    e.core_for_test().document().sections[0].paragraphs.len()
}

/// 미주의 문단이 그려진 차례로 겹치지 않고 이어진다. 같은 단의 이웃 줄은 앞 줄의 아래에서 시작한다.
fn in_order(e: &DocEngine, what: &str) {
    let from = count(e);
    let all: Vec<Drawn> = lines(e).into_iter().filter(|(k, _)| *k >= from).flat_map(|(_, v)| v).collect();
    for w in all.windows(2) {
        if w[0].page == w[1].page && (w[0].x - w[1].x).abs() < 60.0 && w[1].y > w[0].y - 200.0 {
            assert!(w[1].y >= w[0].bottom - 1.0, "{what}: 겹침 {:?} {:?}", w[0], w[1]);
        }
    }
}

// ---- 명령과 되돌리기 ----

struct Case {
    what: &'static str,
    cmds: Vec<EditCmd>,
    texts: Vec<String>,
    caret: (u32, u32),
}

/// 가운데 미주("  주 첫째", "주 둘째", "주 셋째")에 하는 일들.
fn cases(e: &DocEngine) -> Vec<Case> {
    let p = |para, offset| mid(e, para, offset);
    let del = |a: (u32, u32), b: (u32, u32)| vec![EditCmd::DeleteRange { from: p(a.0, a.1), to: p(b.0, b.1) }];
    let replace = |text: &str| vec![EditCmd::ReplaceRange { start: p(1, 2), end: p(1, 4), text: text.into(), expect: "둘째".into() }];
    let case = |what, cmds, texts: &[&str], caret| Case { what, cmds, texts: texts.iter().map(|t| t.to_string()).collect(), caret };
    let long = "미주가 길어지면 줄이 늘어난다 ".repeat(8);
    let n = long.chars().count() as u32;
    vec![
        case("번호 바로 뒤에 넣기", vec![insert(p(0, 2), "맨 ")], &["  맨 주 첫째", "주 둘째", "주 셋째"], (0, 4)),
        case("첫 문단에 여러 줄 넣기", vec![insert(p(0, 2), &long)], &[&format!("  {long}주 첫째"), "주 둘째", "주 셋째"], (0, 2 + n)),
        case("가운데 문단에 여러 줄 넣기", vec![insert(p(1, 4), &long)], &["  주 첫째", &format!("주 둘째{long}"), "주 셋째"], (1, 4 + n)),
        case("끝에 여러 줄 넣기", vec![insert(p(2, 4), &long)], &["  주 첫째", "주 둘째", &format!("주 셋째{long}")], (2, 4 + n)),
        case("지우기", del((0, 2), (0, 4)), &["  첫째", "주 둘째", "주 셋째"], (0, 2)),
        case("여러 문단 지우기", del((0, 3), (2, 1)), &["  주 셋째"], (0, 3)),
        case("모두 지우기", del((0, 2), (2, 4)), &["  "], (0, 2)),
        case("경계 지우기", del((0, 6), (1, 0)), &["  주 첫째주 둘째", "주 셋째"], (0, 6)),
        case("바꾸기", replace("두 번째"), &["  주 첫째", "주 두 번째", "주 셋째"], (1, 6)),
        case("빈 글로 바꾸기", replace(""), &["  주 첫째", "주 ", "주 셋째"], (1, 2)),
        case("나누기", vec![EditCmd::SplitParagraph { at: p(0, 3) }], &["  주", " 첫째", "주 둘째", "주 셋째"], (1, 0)),
        case("번호 바로 뒤에서 나누기", vec![EditCmd::SplitParagraph { at: p(0, 2) }], &["  ", "주 첫째", "주 둘째", "주 셋째"], (1, 0)),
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

/// 글이 바뀌고 저장본에 들어간다. 본문과 앞 미주는 움직이지 않고 미주끼리 겹치지 않는다. 고친 화면은 저장본을 막 연 화면과 같고,
/// 되돌리면 받은 파일이다.
#[test]
fn text_commands_are_saved_and_undone() {
    for (hwpx, columns) in FEW {
        let o = three(hwpx, columns);
        for (i, case) in cases(&open(&o)).into_iter().enumerate() {
            let what = format!("{} hwpx={hwpx} {columns}단", case.what);
            let mut e = open(&o);
            let (walk, was, body) = (walks(&e), lines(&e), count(&e));
            let r = e.apply(&case.cmds, 0).expect(&what);
            assert_eq!(texts(&e, HOSTS[1]), case.texts, "{what}");
            assert_eq!((texts(&e, HOSTS[0]), texts(&e, HOSTS[2])), (vec!["  앞 미주".to_string()], vec!["  뒤 미주".to_string()]), "{what}");
            assert_eq!(walks(&e).0, walk.0, "{what}: 본문");
            assert_eq!((&r.caret.pos, r.caret.zone), (&mid(&e, case.caret.0, case.caret.1), Some(CaretZone::Endnote)), "{what}");
            let now = lines(&e);
            assert!((0..=body).all(|k| was.get(&k) == now.get(&k)), "{what}: 본문과 앞 미주는 제자리");
            assert_eq!(now[&(body + 1)][0].text.split(')').next(), Some("2"), "{what}: 번호");
            in_order(&e, &what);

            let (out, shown) = (save(&mut e), screen(&e));
            let re = open(&out);
            assert_eq!(walks(&re), walks(&e), "{what}: 저장본");
            for (i, host) in HOSTS.into_iter().enumerate() {
                assert_eq!(note_of(re.core_for_test(), host).number, i as u16 + 1, "{what}: 저장본의 번호 {host}");
            }
            assert!(screen(&re) == shown, "{what}: 저장본의 화면");

            let back = undo(&mut e);
            assert_eq!(back.caret.pos.cell[0].control, mid(&e, 0, 0).cell[0].control, "{what}: 되돌린 커서");
            assert_eq!(back.caret.zone, Some(CaretZone::Endnote), "{what}: 되돌린 커서");
            assert_eq!(walks(&e), walk, "{what}: 되돌리기");
            assert!(lines(&e) == was, "{what}: 되돌린 화면");
            assert!(save(&mut e) == o, "{what}: 되돌린 저장본");

            e.redo(0).expect("다시 하기").expect("다시 할 것");
            assert_eq!(texts(&e, HOSTS[1]), case.texts, "{what}: 다시 하기");
            // 저장본까지 다시 견주는 것은 넣기, 지우기, 나누기 하나씩으로 넉넉하다.
            if i % 5 != 0 {
                continue;
            }
            assert!((save(&mut e), screen(&e)) == (out, shown), "{what}: 다시 한 저장본과 화면");
            undo(&mut e);
            assert!(save(&mut e) == o, "{what}: 두 번째로 되돌린 저장본");
        }
    }
}

/// 줄은 미주가 놓인 단의 폭으로 접힌다. 고친 문단이 늘어난 만큼 뒤 문단이 내려가고, 도로 지우면 제자리로 온다.
#[test]
fn lines_fit_the_column_and_push_what_follows() {
    let long = "단의 폭에 맞추어 접히는 미주의 글이다 ".repeat(6);
    for (hwpx, columns) in every() {
        let o = three(hwpx, columns);
        let what = format!("hwpx={hwpx} {columns}단");
        let paras = if FEW.contains(&(hwpx, columns)) { 0..3 } else { 1..2 };
        for para in paras {
            let mut e = open(&o);
            let (was, k) = (lines(&e), count(&e) + 1 + para as usize);
            let at = mid(&e, para, 2);
            let end = TextPos { offset: 2 + long.chars().count() as u32, ..at.clone() };
            e.apply(&[insert(at.clone(), &long)], 0).expect("긴 글");
            let now = lines(&e);
            assert!(now[&k].len() > 1, "{what} {para}: {:?}", now[&k]);
            // 본문은 약 640px다. 두 단이면 줄은 그 절반보다 좁다.
            let left = now[&k].iter().map(|l| l.x).fold(f64::MAX, f64::min);
            assert!(now[&k].iter().all(|l| l.page > was[&k][0].page || l.right - left < 700.0 / f64::from(columns)), "{what} {para}: {:?}", now[&k]);
            in_order(&e, &format!("{what} {para}"));
            // 저장본의 줄도 단 안에 있다.
            let kept = note_of(open(&save(&mut e)).core_for_test(), HOSTS[1]).paragraphs.clone();
            let widths: Vec<i32> = kept[para as usize].line_segs.iter().map(|l| l.column_start + l.segment_width).collect();
            assert!(widths.iter().all(|w| *w <= 48_000 / i32::from(columns)), "{what} {para}: {widths:?}");
            e.apply(&[EditCmd::DeleteRange { from: at, to: end }], 10_000).expect("도로 지우기");
            let back = lines(&e);
            for (k, v) in &was {
                let near = v.iter().zip(&back[k]).all(|(a, b)| a.text == b.text && (a.y - b.y).abs() < 2.0 && a.page == b.page);
                assert!(near, "{what} {para}: {k} {v:?} {:?}", back[k]);
            }
        }
    }
}

/// 문단 번호마다 첫 줄이 그려진 단의 폭(px).
fn column_widths(e: &DocEngine) -> BTreeMap<usize, f64> {
    fn walk(n: &RenderNode, width: f64, out: &mut BTreeMap<usize, f64>) {
        let width = if matches!(n.node_type, RenderNodeType::Column(_)) { n.bbox.width } else { width };
        if let RenderNodeType::TextLine(l) = &n.node_type {
            out.entry(l.para_index.unwrap_or(usize::MAX)).or_insert(width);
        }
        n.children.iter().for_each(|c| walk(c, width, out));
    }
    let mut out = BTreeMap::new();
    for p in 0..e.page_count() {
        walk(&e.core_for_test().build_page_render_tree(p).expect("그림 나무").root, 0.0, &mut out);
    }
    out
}

/// 쪽 가운데에서 단이 바뀌거나 용지를 가로로 놓아도 미주가 그려지는 단의 폭으로 접는다: 저장된 줄의 폭이 단 너비이고, 뒤 문단은 고친 문단의
/// 마지막 줄 바로 아래에 있고, 저장본도 그대로 그려진다.
#[test]
fn lines_are_folded_to_the_column_the_endnote_is_drawn_in() {
    type Made = fn(bool) -> Vec<u8>;
    // hwp는 첫 문단의 구역 정의에서, hwpx는 구역에서 용지를 적는다.
    fn page(core: &mut DocumentCore, change: fn(&mut PageDef)) {
        let section = &mut core.document_mut().sections[0];
        change(&mut section.section_def.page_def);
        let def = section.paragraphs[0].controls.iter_mut().find_map(|c| if let Control::SectionDef(d) = c { Some(d) } else { None });
        change(&mut def.expect("구역 정의").page_def);
    }
    fn sideways(core: &mut DocumentCore) {
        page(core, |d| (d.landscape, d.attr) = (true, d.attr | 1));
    }
    // 여백은 좌우 30mm씩이고 단 사이는 4mm다.
    let cases: [(&str, f64, Made); 6] = [
        ("1단 뒤 2단", 275.9, |hwpx| three_with(hwpx, 1, |c| turn(c, 3, even(2)))),
        ("2단 뒤 1단", 566.9, |hwpx| three_with(hwpx, 2, |c| turn(c, 3, even(1)))),
        ("너비가 다른 단 뒤 2단", 275.9, |hwpx| {
            three_with(hwpx, 1, |c| {
                turn(c, 1, |d| (d.column_count, d.same_width, d.widths, d.gaps) = (2, false, vec![12_000, 27_000], vec![1134, 0]));
                turn(c, 4, even(2));
            })
        }),
        ("가로 용지 1단", 895.7, |hwpx| three_with(hwpx, 1, sideways)),
        ("가로 용지 2단", 440.3, |hwpx| three_with(hwpx, 2, sideways)),
        ("제본 여백", 486.9, |hwpx| three_with(hwpx, 1, |c| page(c, |d| d.margin_gutter = 6000))),
    ];
    let long = "단의 폭에 맞추어 접히는 미주의 글이다 ".repeat(8);
    let check = |o: &[u8], about: f64, para: u32| -> Result<(), String> {
        let not = |ok: bool, why: String| if ok { Ok(()) } else { Err(why) };
        let mut e = open(o);
        let (was, k) = (lines(&e), count(&e) + 1 + para as usize);
        let width = column_widths(&e)[&k];
        not((width - about).abs() < 0.5, format!("그린 단 {width}"))?;
        e.apply(&[insert(mid(&e, para, 2), &long)], 0).map_err(|x| format!("{x:?}"))?;
        let now = lines(&e);
        // 뒤 문단은 고친 문단의 마지막 줄 바로 아래에 있다.
        let gap = |v: &BTreeMap<usize, Vec<Drawn>>| v[&(k + 1)][0].y - v[&k].last().expect("줄").y;
        not((gap(&now) - gap(&was)).abs() < 2.0, format!("뒤 문단과의 사이 {} {}", gap(&was), gap(&now)))?;
        // 줄은 단을 넘지 않고, 다음 낱말이 들어갈 자리가 없을 만큼 찼다.
        let left = now[&k].iter().map(|l| l.x).fold(f64::MAX, f64::min);
        let (last, full) = now[&k].split_last().expect("줄");
        not(!full.is_empty() && last.right - left < width + 1.0, format!("단 {width} {last:?}"))?;
        for l in full {
            not((width - 100.0..width + 8.0).contains(&(l.right - left)), format!("단 {width} 줄 {} {l:?}", l.right - left))?;
        }
        let kept = &note_of(e.core_for_test(), HOSTS[1]).paragraphs[para as usize].line_segs;
        not(!kept.is_empty(), "줄이 없음".into())?;
        for l in kept {
            let right = f64::from(l.column_start + l.segment_width) / 75.0;
            not((right - width).abs() < 0.1, format!("단 {width} 저장된 줄 {right}"))?;
        }
        in_order(&e, "차례");
        let shown = screen(&e);
        not(screen(&open(&save(&mut e))) == shown, "저장본의 화면".into())
    };
    let mut bad = Vec::new();
    for (i, (name, about, made)) in cases.iter().enumerate() {
        // 문단마다 보는 것은 하나로 넉넉하다.
        let paras = if i == 0 { 0..3 } else { 1..2 };
        for hwpx in FORMATS {
            let o = made(hwpx);
            bad.extend(paras.clone().filter_map(|para| Some(format!("{name} hwpx={hwpx} {para}: {}", check(&o, *about, para).err()?))));
        }
    }
    assert!(bad.is_empty(), "{bad:#?}");
}

/// 구분선이 없는 문서의 첫 미주를 나누면 rhwp가 둘째 문단을 첫 문단 위로 되당긴다. 첫 문단의 줄을 비워 차례대로 놓고, 이어 쳐도 비운 채로
/// 둔다. 저장본도 그대로 그려지고 되돌리면 받은 파일이다.
#[test]
fn the_second_paragraph_does_not_climb_over_the_first() {
    let o = three_with(true, 2, |core| {
        let shape = &mut core.document_mut().sections[0].section_def.endnote_shape;
        (shape.separator_line_type, shape.separator_margin_top, shape.note_spacing, shape.raw_unknown) = (0, 864, 576, 0);
    });
    let mut e = open(&o);
    let at = |e: &DocEngine, offset| at_in(e, HOSTS[0], 0, offset);
    let good = |e: &mut DocEngine, what: &str| {
        assert!(note_of(e.core_for_test(), HOSTS[0]).paragraphs[0].line_segs.is_empty(), "{what}: 줄");
        in_order(e, what);
        let shown = screen(e);
        assert!(screen(&open(&save(e))) == shown, "{what}: 저장본");
    };
    let p = at(&e, 3);
    e.apply(&[EditCmd::SplitParagraph { at: p }], 0).expect("나누기");
    good(&mut e, "나누기");
    let p = at(&e, 3);
    e.apply(&[insert(p, "가나")], 10_000).expect("이어 치기");
    good(&mut e, "이어 치기");
    undo(&mut e);
    undo(&mut e);
    assert!(save(&mut e) == o);
    e.redo(0).expect("다시 하기").expect("다시 할 것");
    good(&mut e, "다시 하기");
    undo(&mut e);
    assert!(save(&mut e) == o);
}

/// 번호와 그 자리표는 넣기·지우기·바꾸기·나누기가 건드리지 못한다. 첫 문단의 합치기는 할 일이 없다.
#[test]
fn the_number_cannot_be_touched() {
    for hwpx in FORMATS {
        let o = three(hwpx, 1);
        let mut e = open(&o);
        let p = spots(&e);
        for cmd in [
            insert(p(0, 0), "가"),
            insert(p(0, 1), "가"),
            EditCmd::SplitParagraph { at: p(0, 1) },
            EditCmd::DeleteRange { from: p(0, 1), to: p(0, 2) },
            EditCmd::DeleteRange { from: p(0, 0), to: p(2, 4) },
            EditCmd::ReplaceRange { start: p(0, 0), end: p(0, 3), text: "나".into(), expect: "  주".into() },
        ] {
            assert_eq!(code(e.apply(std::slice::from_ref(&cmd), 0)), ErrorCode::BadPosition, "hwpx={hwpx} {cmd:?}");
        }
        assert_eq!(code(e.compose(&p(0, 1), "ㄱ")), ErrorCode::BadPosition, "hwpx={hwpx}: 조합");
        for cmd in [EditCmd::JoinWithPrevious { at: p(0, 0) }, insert(p(1, 2), "")] {
            e.apply(std::slice::from_ref(&cmd), 0).expect("할 일 없음");
        }
        assert_eq!((e.revision(), e.undo(0).expect("되돌리기").is_none()), (0, true), "hwpx={hwpx}");
        assert!(save(&mut e) == o, "hwpx={hwpx}");
    }
}

/// 번호 모양이 다른 미주도 번호 바로 뒤에서 치고, 번호는 그대로 그려진다. 번호 필드가 없는 미주는 rhwp가 붙인 번호 뒤에서 시작한다.
#[test]
fn a_decorated_or_missing_number() {
    use rhwp::model::control::Control::AutoNumber;
    for hwpx in FORMATS {
        let decorated = three_with(hwpx, 1, |core| {
            for c in notes_mut(core).flat_map(|n| &mut n.paragraphs[0].controls) {
                if let AutoNumber(a) = c {
                    (a.prefix_char, a.suffix_char) = ('[', ']');
                }
            }
        });
        let bare = three_with(hwpx, 1, |core| {
            let c = control_of(core, HOSTS[1]) as usize;
            core.delete_text_in_footnote_native(0, HOSTS[1] as usize, c, 0, 0, 2).expect("번호 지우기");
        });
        for (what, o, first, number) in [("꾸민 번호", decorated, 2, "[2]"), ("필드 없음", bare, 0, "2)")] {
            let mut e = open(&o);
            let k = count(&e) + 1;
            let before = lines(&e)[&k][0].text.clone();
            assert!(before.starts_with(number), "{what} hwpx={hwpx}: {before}");
            let at = mid(&e, 0, first);
            assert_eq!(e.move_caret(&at, Motion::Left, None).expect("왼쪽").pos, at, "{what} hwpx={hwpx}");
            let r = rect(&mut e, &at);
            let hit = e.hit(r.page, r.x + 0.5, r.y + r.height / 2.0).expect("누르기").expect("자리");
            assert_eq!(hit.pos, at, "{what} hwpx={hwpx}");
            e.apply(&[insert(at, "가")], 0).expect("넣기");
            assert_eq!(lines(&e)[&k][0].text, before.replacen('주', "가주", 1), "{what} hwpx={hwpx}");
            let shown = screen(&e);
            assert!(screen(&open(&save(&mut e))) == shown, "{what} hwpx={hwpx}");
            undo(&mut e);
            assert!(save(&mut e) == o, "{what} hwpx={hwpx}");
        }
    }
}

/// 이어 친 여섯 자는 되돌리기 한 번에 사라지고 그 앞의 기록은 남는다. 본문과 섞인 묶음도 한 번에 돌아온다.
#[test]
fn typing_and_mixed_commands_go_back_together() {
    for hwpx in FORMATS {
        let o = three(hwpx, 2);
        let mut e = open(&o);
        e.apply(&[insert(body(1, 0), "앞")], 0).expect("본문 넣기");
        let before = walks(&e);
        for i in 0..6 {
            let p = mid(&e, 0, 6 + i);
            e.apply(&[insert(p, "가")], 5_000 + u64::from(i) * 20).expect("이어 치기");
        }
        assert_eq!(texts(&e, HOSTS[1])[0], format!("  주 첫째{}", "가".repeat(6)));
        in_order(&e, &format!("hwpx={hwpx}"));
        let shown = screen(&e);
        assert!(screen(&open(&save(&mut e))) == shown, "hwpx={hwpx}: 이어 친 화면");
        assert_eq!((undo(&mut e).caret.pos, walks(&e)), (mid(&e, 0, 6), before), "hwpx={hwpx}");
        undo(&mut e);
        assert!(save(&mut e) == o, "hwpx={hwpx}");

        let mut cmds = vec![insert(mid(&e, 0, 2), "하나"), insert(body(1, 0), "둘"), insert(at_in(&e, HOSTS[2], 0, 2), "셋"), insert(mid(&e, 1, 0), "넷")];
        let walk = walks(&e);
        e.apply(&cmds, 0).expect("섞은 명령");
        assert_eq!((texts(&e, HOSTS[1])[0].as_str(), texts(&e, HOSTS[2])[0].as_str()), ("  하나주 첫째", "  셋뒤 미주"));
        undo(&mut e);
        assert!(walks(&e) == walk && save(&mut e) == o, "hwpx={hwpx}");
        cmds.push(insert(mid(&e, 0, 99), "다섯"));
        assert_eq!(code(e.apply(&cmds, 0)), ErrorCode::BadPosition, "hwpx={hwpx}");
        cmds.pop();
        for n in 0..cmds.len() {
            e.fail_after_for_test(n);
            assert_eq!(code(e.apply(&cmds, 0)), ErrorCode::EditFailed, "hwpx={hwpx} {n}");
            assert!(walks(&e) == walk && save(&mut e) == o, "hwpx={hwpx} {n}: 실패");
        }
    }
}

/// 조합 중인 글은 기록에 남지 않고, 비우면 받은 파일이다. 다 친 글은 바로 친 글과 같은 화면이다.
#[test]
fn composing_in_an_endnote() {
    for (hwpx, columns) in every() {
        let o = three(hwpx, columns);
        let mut e = open(&o);
        let what = format!("hwpx={hwpx} {columns}단");
        let (p, walk) = (mid(&e, 0, 6), walks(&e));
        for (t, len) in [("ㅎ", 1), ("하", 1), ("한", 1)] {
            let r = e.compose(&p, t).expect("조합");
            assert_eq!((r.caret.pos, r.caret.zone), (mid(&e, 0, 6 + len), Some(CaretZone::Endnote)), "{what} {t}");
        }
        let mut typed = open(&o);
        typed.apply(&[insert(p.clone(), "한")], 0).expect("넣기");
        assert!(screen(&e) == screen(&typed), "{what}: 조합 화면");
        e.compose(&p, "").expect("취소");
        assert!(!e.is_composing() && walks(&e) == walk, "{what}");
        assert!(e.undo(0).expect("되돌리기").is_none(), "{what}: 기록 없음");
        assert!(save(&mut e) == o, "{what}: 취소한 저장본");
    }
}

// ---- 고칠 수 없는 미주 ----

/// 누른 곳의 답: (자리, 종류, 까닭).
fn press(e: &mut DocEngine, l: &Drawn) -> (TextPos, Option<CaretZone>, Option<EndnoteShut>) {
    let c = e.hit(l.page, ((l.x + l.right) / 2.0) as f32, ((l.y + l.bottom) / 2.0) as f32).expect("누르기").expect("자리");
    (c.pos, c.zone, c.shut)
}

/// 구역이 여럿이거나 단 너비가 서로 다르면 미주에 들어가지 않는다. 누르면 까닭과 본문의 번호 자리를 준다.
#[test]
fn documents_whose_endnotes_stay_closed() {
    for hwpx in FORMATS {
        let mut two = DocumentCore::from_bytes(&edit_fixture(EditFixture::TwoSections)).expect("열기");
        note(&mut two, 1, 2, &["첫 구역 미주"]);
        let uneven = three_with(hwpx, 2, |core| {
            for c in core.document_mut().sections[0].paragraphs.iter_mut().flat_map(|p| &mut p.controls) {
                if let Control::ColumnDef(d) = c {
                    d.same_width = false;
                    d.widths = vec![12_000, 27_000];
                    d.gaps = vec![1134, 0];
                }
            }
        });
        for (what, o, host) in [("두 구역", export(two, hwpx), 1), ("다른 단 너비", uneven, HOSTS[1])] {
            let mut e = open(&o);
            let what = format!("{what} hwpx={hwpx}");
            let at = at_in(&e, host, 0, 2);
            assert_eq!(code(e.apply(&[insert(at.clone(), "가")], 0)), ErrorCode::ZoneUnsupported, "{what}");
            assert_eq!(code(e.compose(&at, "ㄱ")), ErrorCode::ZoneUnsupported, "{what}");
            // 본문에서 조합하던 글은 그 자리에 남는다.
            e.compose(&body(0, 0), "ㄱ").expect("본문 조합");
            assert_eq!(code(e.compose(&at, "가")), ErrorCode::ZoneUnsupported, "{what}");
            assert!(e.is_composing() && e.clear_composition().expect("비우기"), "{what}");
            assert!(e.caret_rect(&at).is_err(), "{what}");
            let line = lines(&e).into_values().flatten().find(|l| l.text.contains("첫 구역 미주") || l.text.contains("주 첫째")).expect("미주 줄");
            assert_eq!(press(&mut e, &line), (body(host, 2), None, Some(EndnoteShut::Layout)), "{what}");
            assert!(save(&mut e) == o, "{what}");
        }
    }
}

/// 표 칸에 달린 미주는 누르면 까닭과 본문 문단의 자리를 준다.
#[test]
fn an_endnote_in_a_cell_stays_closed() {
    for hwpx in FORMATS {
        let mut core = DocumentCore::from_bytes(&edit_fixture(EditFixture::Table)).expect("열기");
        note(&mut core, 2, 1, &["칸의 미주"]);
        let paras = &mut core.document_mut().sections[0].paragraphs;
        let noted = paras[2].clone();
        // 칸의 미주가 앞이라 본문의 것은 2번이다.
        for c in &mut paras[2].controls {
            let Control::Endnote(n) = c else { continue };
            n.number = 2;
            n.paragraphs[0].controls.iter_mut().for_each(|c| if let Control::AutoNumber(a) = c { a.number = 2 });
        }
        let Some(Control::Table(t)) = paras[1].controls.iter_mut().find(|c| matches!(c, Control::Table(_))) else { panic!("표") };
        t.cells[3].paragraphs.push(noted);
        let o = export(core, hwpx);
        let mut e = open(&o);
        let drawn: Vec<Drawn> = lines(&e).into_values().flatten().filter(|l| l.text.contains("칸의 미주")).collect();
        assert_eq!(drawn.len(), 2, "hwpx={hwpx}");
        let mut got: Vec<_> = drawn.iter().map(|l| press(&mut e, l)).collect();
        got.sort_by_key(|g| g.2.is_none());
        let (at, zone, shut) = &got[0];
        assert_eq!((at.para, at.cell.len(), at.cell[0].cell, *zone, *shut), (1, 1, 3, None, Some(EndnoteShut::Place)), "hwpx={hwpx}");
        // 본문 문단에 달린 것은 들어간다.
        assert_eq!((got[1].1, got[1].2), (Some(CaretZone::Endnote), None), "hwpx={hwpx}");
        let deep = TextPos { cell: [at.cell.clone(), vec![CellStep { control: 0, cell: 0, para: 0 }]].concat(), offset: 2, ..at.clone() };
        assert_eq!(code(e.apply(&[insert(deep, "가")], 0)), ErrorCode::ZoneUnsupported, "hwpx={hwpx}");
        assert!(save(&mut e) == o, "hwpx={hwpx}");
    }
}

/// 미주 위에 떠 있는 표의 칸을 누르면 미주가 아니라 칸이다. 글 뒤로 놓은 표는 미주의 줄이 없는 곳에서만 칸이다. 표 밖의 줄은 미주다.
#[test]
fn a_floating_table_over_endnotes_is_pressed() {
    let long = "미주의 글이 한 줄을 넘도록 길게 적는다 ".repeat(4);
    let made = |hwpx: bool, f: &dyn Fn(&mut Table)| {
        let mut core = DocumentCore::from_bytes(&edit_fixture(EditFixture::Table)).expect("열기");
        note(&mut core, 2, 1, &[&long, "둘째", &long, "넷째"]);
        let controls = &mut core.document_mut().sections[0].paragraphs[1].controls;
        f(controls.iter_mut().find_map(|c| if let Control::Table(t) = c { Some(&mut **t) } else { None }).expect("표"));
        export(core, hwpx)
    };
    for hwpx in FORMATS {
        let drawn = lines(&open(&made(hwpx, &|_| {})));
        let top = drawn[&3][0].clone();
        for (wrap, rel) in [
            (TextWrap::InFrontOfText, VertRelTo::Paper),
            (TextWrap::BehindText, VertRelTo::Paper),
            // 쪽 아래에 맞추어 본문 밖에 걸친다.
            (TextWrap::TopAndBottom, VertRelTo::Page),
        ] {
            let what = format!("hwpx={hwpx} {wrap:?}");
            let o = made(hwpx, &|t| {
                let c = &mut t.common;
                (c.treat_as_char, c.text_wrap, c.vert_rel_to, c.horz_rel_to) = (false, wrap, rel, HorzRelTo::Paper);
                c.horizontal_offset = ((top.x + 100.0) * 75.0) as u32;
                if rel == VertRelTo::Page {
                    (c.vert_align, c.vertical_offset) = (VertAlign::Bottom, 0);
                } else {
                    c.vertical_offset = ((top.y - 4.0) * 75.0) as u32;
                }
                t.attr = 0;
            });
            let mut e = open(&o);
            let table = e.tables(&[0]).expect("쪽 표").pages.remove(0).tables.into_iter().find(|t| t.at.para == 1).expect("표");
            // 미주의 줄(그린 번호는 본문 문단 다음이고, 표 칸의 줄에는 번호가 없거나 작다).
            let notes = count(&e)..usize::MAX;
            let rows: Vec<Drawn> = lines(&e).into_iter().filter(|(k, _)| notes.contains(k)).flat_map(|(_, v)| v).collect();
            let mut at = |page: u32, x: f64, y: f64| e.hit(page, x as f32, y as f32).expect("누르기").expect("자리");
            let cell = |hit: &Caret| hit.pos.cell.first().filter(|_| hit.zone.is_none() && hit.shut.is_none()).map(|s| (hit.pos.para, s.cell as usize));
            // 표와 겹친 미주의 줄 위.
            let (left, right) = (f64::from(table.x), f64::from(table.x + table.w));
            let over: Vec<&Drawn> = rows.iter().filter(|l| l.page == 0 && l.right > left && l.x < right && l.y > f64::from(table.y) && l.bottom < f64::from(table.y + table.h)).collect();
            assert_eq!(!over.is_empty(), rel == VertRelTo::Paper, "{what}: {over:?}");
            for l in over {
                let hit = at(0, (left + l.right.min(right)) / 2.0, (l.y + l.bottom) / 2.0);
                if wrap == TextWrap::BehindText {
                    assert_eq!(hit.zone, Some(CaretZone::Endnote), "{what} {l:?}");
                } else {
                    assert_eq!(cell(&hit).map(|c| c.0), Some(1), "{what} {l:?}");
                }
            }
            // 줄과 줄 사이의 칸. 줄은 글이 끝난 뒤에도 단의 끝까지다.
            let clear: Vec<_> = table.cells.iter().enumerate().map(|(i, c)| (i, f64::from(c.x + c.w * 0.6), f64::from(c.y + c.h / 2.0))).collect();
            let clear: Vec<_> = clear.into_iter().filter(|(_, _, y)| !rows.iter().any(|l| l.page == 0 && (l.y..=l.bottom).contains(y))).collect();
            assert!(!clear.is_empty(), "{what}");
            for (i, x, y) in clear {
                assert_eq!(cell(&at(0, x, y)), Some((1, i)), "{what} 칸 {i}");
            }
            let out = &rows[0];
            let hit = at(out.page, out.x + 40.0, (out.y + out.bottom) / 2.0);
            assert_eq!(hit.zone, Some(CaretZone::Endnote), "{what} 표 밖 {out:?}");
        }
    }
}

/// 잠긴 문단의 미주는 들어가지만 까닭이 붙고 고침은 `PART_LOCKED`다. 열린 문단의 미주는 고친다.
#[test]
fn a_locked_host_locks_its_endnote() {
    for hwpx in FORMATS {
        let o = lock_paras(three(hwpx, 1), hwpx, |k| k == HOSTS[1] as usize);
        let mut e = open(&o);
        let (p, open_note) = (mid(&e, 1, 2), at_in(&e, HOSTS[0], 0, 2));
        assert_eq!(code(e.apply(&[insert(p.clone(), "가")], 0)), ErrorCode::PartLocked, "hwpx={hwpx}");
        assert_eq!(code(e.compose(&p, "ㄱ")), ErrorCode::PartLocked, "hwpx={hwpx}");
        let k = count(&e);
        let (closed, free) = (lines(&e)[&(k + 2)][0].clone(), lines(&e)[&k][0].clone());
        let got = press(&mut e, &closed);
        assert_eq!((got.0.cell.last().map(|c| c.para), got.1, got.2), (Some(1), Some(CaretZone::Endnote), Some(EndnoteShut::Locked)), "hwpx={hwpx}");
        assert_eq!(press(&mut e, &free).2, None, "hwpx={hwpx}");
        assert!(save(&mut e) == o, "hwpx={hwpx}");
        e.apply(&[insert(open_note, "가")], 0).expect("열린 문단의 미주");
        assert_eq!(texts(&e, HOSTS[0])[0], "  가앞 미주", "hwpx={hwpx}");
        save(&mut e);
    }
}

/// 표나 그림을 품은 미주 문단은 손대지 않는다. 같은 미주의 다른 문단은 고치고, 그때 개체는 그대로 그려진다.
#[test]
fn an_endnote_paragraph_with_an_object_stays_closed() {
    let holder = |core: &DocumentCore, want: fn(&Control) -> bool| -> Paragraph {
        let paras = &core.document().sections[0].paragraphs;
        paras.iter().find(|p| p.controls.iter().any(want)).expect("개체 문단").clone()
    };
    // 그린 그림의 수와 선의 수.
    let drawn = |e: &DocEngine| -> (usize, usize) {
        let all = screen(e).concat();
        let n = |tag: &str| all.matches(tag).count();
        (n("<image"), n("<line") + n("<rect") + n("<path"))
    };
    let tables = DocumentCore::from_bytes(&edit_fixture(EditFixture::Table)).expect("열기");
    let pictures = DocumentCore::from_bytes(&picture_fixture(false)).expect("열기");
    let table = holder(&tables, |c| matches!(c, Control::Table(_)));
    let mut picture = holder(&pictures, |c| matches!(c, Control::Picture(_)));
    for c in &mut picture.controls {
        if let Control::Picture(p) = c {
            p.common.treat_as_char = true;
        }
    }
    for hwpx in FORMATS {
        let what = format!("hwpx={hwpx}");
        // 셋째 문단 뒤에 표 문단, 글 문단, 그림 문단.
        let o = three_with(hwpx, 1, |core| {
            core.document_mut().bin_data_content = pictures.document().bin_data_content.clone();
            core.document_mut().doc_info.bin_data_list = pictures.document().doc_info.bin_data_list.clone();
            let n = notes_mut(core).nth(1).expect("가운데 미주");
            let text = n.paragraphs[2].clone();
            n.paragraphs.extend([table.clone(), text, picture.clone()]);
        });
        let mut e = open(&o);
        let (marks, bare) = (drawn(&e), drawn(&open(&three(hwpx, 1))));
        assert!(marks.0 > bare.0 && marks.1 > bare.1, "{what}: 그림과 표가 보인다 {marks:?} {bare:?}");
        for para in [3, 5] {
            for cmd in [
                insert(mid(&e, para, 0), "가"),
                EditCmd::SplitParagraph { at: mid(&e, para, 0) },
                EditCmd::JoinWithPrevious { at: mid(&e, para, 0) },
                EditCmd::DeleteRange { from: mid(&e, para - 1, 1), to: mid(&e, para, 0) },
            ] {
                assert_eq!(code(e.apply(std::slice::from_ref(&cmd), 0)), ErrorCode::ZoneUnsupported, "{what} {cmd:?}");
            }
            assert_eq!(code(e.compose(&mid(&e, para, 0), "ㄱ")), ErrorCode::ZoneUnsupported, "{what} {para}");
        }
        assert!(e.revision() == 0 && save(&mut e) == o, "{what}: 문서는 그대로");
        for cmd in [insert(mid(&e, 0, 2), "가"), insert(mid(&e, 4, 1), "나"), EditCmd::DeleteRange { from: mid(&e, 0, 3), to: mid(&e, 1, 1) }] {
            let mut e = open(&o);
            e.apply(std::slice::from_ref(&cmd), 0).unwrap_or_else(|x| panic!("{what} {cmd:?}: {x:?}"));
            assert_eq!(drawn(&e), marks, "{what} {cmd:?}: 개체는 그대로 보인다");
            let now = screen(&e);
            assert!(screen(&open(&save(&mut e))) == now, "{what} {cmd:?}: 저장본의 화면");
            undo(&mut e);
            assert!(save(&mut e) == o, "{what} {cmd:?}: 되돌린 저장본");
        }
    }
}

// ---- 커서 ----

fn rect(e: &mut DocEngine, p: &TextPos) -> CaretRect {
    e.caret_rect(p).expect("커서").expect("네모")
}

/// 미주의 모든 글자 자리에 네모가 있고, 그 네모를 누르면 그 자리다.
#[test]
fn every_place_has_a_caret_and_a_press_finds_it() {
    for (hwpx, columns) in every() {
        // 미주가 뒤쪽에 있어도 본문 쪽을 누르면 본문이다.
        let mut e = open(&three_on(2, hwpx, columns, |_| {}));
        for host in HOSTS {
            let lens: Vec<u32> = texts(&e, host).iter().map(|t| t.chars().count() as u32).collect();
            for (para, len) in lens.into_iter().enumerate() {
                let mut last = 0.0;
                for offset in if para == 0 { 2 } else { 0 }..=len {
                    let p = at_in(&e, host, para as u32, offset);
                    let r = rect(&mut e, &p);
                    let what = format!("hwpx={hwpx} {columns}단 {host} {para} {offset}: {r:?}");
                    assert!(r.height > 3.0 && r.x > last, "{what}");
                    last = r.x;
                    let c = e.hit(r.page, r.x, r.y + r.height / 2.0).expect("누르기").expect("미주 자리");
                    assert_eq!((c.pos, c.zone, c.shut), (p, Some(CaretZone::Endnote), None), "{what}");
                    let c = c.rect.expect("네모");
                    assert!((c.x - r.x).abs() < 0.5 && (c.y - r.y).abs() < 0.5, "{what} {c:?}");
                }
            }
        }
        // 번호를 누르면 번호 뒤, 줄 오른쪽 빈 곳을 누르면 줄 끝이다.
        let (a, b) = (mid(&e, 0, 2), mid(&e, 0, 6));
        let r = rect(&mut e, &a);
        assert_eq!(e.hit(r.page, r.x - 8.0, r.y + 2.0).unwrap().expect("번호").pos, a, "hwpx={hwpx}");
        assert_eq!(e.hit(r.page, r.x + 180.0, r.y + 2.0).unwrap().expect("빈 곳").pos, b, "hwpx={hwpx}");
        // 본문의 미주 번호를 누르면 본문 커서다.
        let at = rect(&mut e, &body(HOSTS[1], 2));
        let c = e.hit(0, at.x + 1.0, at.y + at.height / 2.0).unwrap().expect("본문");
        assert_eq!((c.pos.para, c.pos.cell.len(), c.zone), (HOSTS[1], 0, None), "hwpx={hwpx}");
    }
}

#[test]
fn moving_and_selecting_stay_in_the_endnote() {
    for hwpx in FORMATS {
        let o = three(hwpx, 1);
        let mut e = open(&o);
        let p = spots(&e);
        let (start, end) = (p(0, 2), p(2, 4));
        let go = |e: &mut DocEngine, from: &TextPos, m| {
            let r = e.move_caret(from, m, None).expect("이동");
            assert!(r.zone == Some(CaretZone::Endnote) && r.rect.is_some(), "hwpx={hwpx} {from:?} {m:?}");
            r.pos
        };
        for (from, motion, to) in [
            (&start, Motion::Left, &start),
            (&start, Motion::Up, &start),
            (&p(0, 5), Motion::LineStart, &start),
            (&p(0, 3), Motion::LineEnd, &p(0, 6)),
            (&p(0, 6), Motion::Right, &p(1, 0)),
            (&p(1, 0), Motion::Left, &p(0, 6)),
            (&p(1, 0), Motion::LineEnd, &p(1, 4)),
            (&p(1, 2), Motion::DocStart, &start),
            (&start, Motion::DocEnd, &end),
            (&end, Motion::Right, &end),
            (&end, Motion::Down, &end),
            (&p(0, 0), Motion::Left, &start),
            (&p(0, 0), Motion::Right, &p(0, 3)),
        ] {
            assert_eq!(&go(&mut e, from, motion), to, "hwpx={hwpx} {from:?} {motion:?}");
        }
        let down = go(&mut e, &start, Motion::Down);
        assert_eq!(down.cell[0].para, 1, "hwpx={hwpx}");
        assert_eq!(go(&mut e, &down, Motion::Up).cell[0].para, 0, "hwpx={hwpx}");

        let s = e.select(&end, &p(0, 0)).expect("선택");
        assert_eq!((&s.anchor, &s.focus, s.zone, s.rects.len()), (&end, &start, Some(CaretZone::Endnote), 3), "hwpx={hwpx}");
        assert_eq!(e.text(&p(0, 0), &end).expect("글"), "주 첫째\n주 둘째\n주 셋째", "hwpx={hwpx}");
        let other = at_in(&e, HOSTS[0], 0, 2);
        for far in [&other, &body(1, 1)] {
            assert_eq!(code(e.select(&start, far)), ErrorCode::BadPosition, "hwpx={hwpx}");
        }
        // 본문에서 미주까지 고르면 그 번호가 달린 자리에서 멈춘다(앞에서 골라도 뒤에서 골라도).
        for from in [body(1, 0), body(HOSTS[1] + 3, 1)] {
            assert_eq!(e.select(&from, &end).expect("본문 선택").focus, body(HOSTS[1], 2), "hwpx={hwpx}");
        }
        // 모두 고르고 지워도 번호는 남고, 이어서 칠 수 있다.
        e.apply(&[EditCmd::DeleteRange { from: s.focus, to: s.anchor }], 0).expect("모두 지우기");
        assert_eq!(texts(&e, HOSTS[1]), ["  "], "hwpx={hwpx}");
        let empty = rect(&mut e, &start);
        assert_eq!(e.hit(empty.page, empty.x + 40.0, empty.y + 2.0).unwrap().expect("빈 미주").pos, start, "hwpx={hwpx}");
        let r = e.apply(&[insert(start.clone(), "새 글")], 10_000).expect("이어 치기");
        assert!(r.caret.rect.expect("네모").x > empty.x + 5.0, "hwpx={hwpx}");
        assert_eq!(code(e.ai_paras(&start, &start)), ErrorCode::BadPosition, "hwpx={hwpx}");
    }
}

/// 빈 문단에도 커서가 서고, 거기서 이어 칠 수 있다.
#[test]
fn an_empty_paragraph_keeps_its_place() {
    for (hwpx, columns) in every() {
        let mut e = open(&three(hwpx, columns));
        let what = format!("hwpx={hwpx} {columns}단");
        let at = mid(&e, 1, 4);
        let r = e.apply(&[EditCmd::SplitParagraph { at }], 0).expect("나누기");
        let (above, below) = (mid(&e, 1, 0), mid(&e, 3, 0));
        let (above, empty, below) = (rect(&mut e, &above), r.caret.rect.expect("빈 문단의 네모"), rect(&mut e, &below));
        assert!(above.y < empty.y && empty.y < below.y, "{what}: {above:?} {empty:?} {below:?}");
        let hit = e.hit(empty.page, empty.x + 30.0, empty.y + empty.height / 2.0).unwrap().expect("빈 문단");
        assert_eq!(hit.pos, mid(&e, 2, 0), "{what}");
        for (m, to) in [(Motion::Up, 1), (Motion::Down, 3)] {
            assert_eq!(e.move_caret(&r.caret.pos, m, None).expect("이동").pos.cell[0].para, to, "{what} {m:?}");
        }
        e.apply(&[insert(r.caret.pos, "새 글")], 0).expect("이어 치기");
        assert_eq!(texts(&e, HOSTS[1]), ["  주 첫째", "주 둘째", "새 글", "주 셋째"], "{what}");
        in_order(&e, &what);
        let shown = screen(&e);
        assert!(screen(&open(&save(&mut e))) == shown, "{what}");
    }
}

/// 본문의 위아래 이동은 미주로 새지 않는다.
#[test]
fn body_moves_do_not_fall_into_an_endnote() {
    for (hwpx, columns) in every() {
        let mut e = open(&three(hwpx, columns));
        let end = body(count(&e) as u32 - 1, 0);
        let mut at = end.clone();
        for m in [Motion::Down, Motion::Down, Motion::LineEnd, Motion::Down, Motion::Right, Motion::DocEnd, Motion::Up] {
            let r = e.move_caret(&at, m, None).expect("이동");
            assert_eq!((r.zone, r.pos.cell.len()), (None, 0), "hwpx={hwpx} {columns}단 {m:?}: {:?}", r.pos);
            at = r.pos;
        }
        assert!(at.para + 2 >= end.para, "hwpx={hwpx}: {at:?}");
    }
}

/// 미주가 길어져 쪽을 넘으면 커서와 선택이 이어진 쪽에 선다. 화면은 저장본과 같다.
#[test]
fn a_long_endnote_goes_over_the_page() {
    for (hwpx, columns) in FEW {
        let o = three(hwpx, columns);
        let mut e = open(&o);
        let what = format!("hwpx={hwpx} {columns}단");
        // 한 단이면 다음 쪽, 두 단이면 옆 단으로 넘어간다.
        let long = "쪽을 넘도록 긴 미주의 글을 넣는다 ".repeat(if columns == 1 { 120 } else { 60 });
        let head = mid(&e, 0, 2);
        let r = e.apply(&[insert(mid(&e, 1, 4), long.trim_end())], 0).expect("긴 글");
        let place = |r: &CaretRect| (r.page, columns > 1 && r.x > 400.0);
        let c = r.caret.rect.expect("네모");
        let (first, last) = (rect(&mut e, &head), place(&c));
        assert!(last > place(&first), "{what}: {first:?} {c:?}");
        in_order(&e, &what);
        let hit = e.hit(c.page, c.x, c.y + c.height / 2.0).unwrap().expect("이어진 곳");
        assert_eq!(hit.pos, r.caret.pos, "{what}");
        let s = e.select(&head, &r.caret.pos).expect("선택");
        let places: std::collections::BTreeSet<_> = s.rects.iter().map(|r| (r.page, columns > 1 && r.x > 400.0)).collect();
        assert_eq!((places.first(), places.last()), (Some(&place(&first)), Some(&last)), "{what}");
        // 위로 가면 앞 쪽(단)으로 넘어가고, 거기서 아래로 가면 돌아온다.
        let (mut at, mut now, mut steps) = (r.caret.pos.clone(), c, 0);
        while place(&now) == last {
            let m = e.move_caret(&at, Motion::Up, Some(c.x)).expect("위");
            assert_ne!(m.pos, at, "{what}: {now:?}");
            (at, now, steps) = (m.pos, m.rect.expect("네모"), steps + 1);
            assert!(steps < 100, "{what}: 끝나지 않음");
        }
        let down = e.move_caret(&at, Motion::Down, Some(c.x)).expect("아래");
        assert_eq!((place(&down.rect.expect("네모")), down.zone), (last, Some(CaretZone::Endnote)), "{what}");
        let shown = screen(&e);
        assert!(screen(&open(&save(&mut e))) == shown, "{what}");
        undo(&mut e);
        assert!(save(&mut e) == o, "{what}");
    }
}

// ---- 찾기 ----

/// 미주에서 찾은 것은 열려 있고, 그 쪽과 네모가 미주가 그려진 곳이다. 모두 바꾸면 본문과 함께 한 번에 바뀌고 되돌아온다.
#[test]
fn found_text_is_replaced_in_an_endnote() {
    for (hwpx, columns) in every() {
        let o = three(hwpx, columns);
        let mut e = open(&o);
        let what = format!("hwpx={hwpx} {columns}단");
        let r = e.find("둘째").expect("찾기");
        assert_eq!((r.matches.len(), r.matches[0].zone, r.matches[0].locked), (1, Some(FindZone::Endnote), false), "{what}");
        let (m, caret) = (r.matches[0].clone(), mid(&e, 1, 2));
        assert_eq!(m.start, caret, "{what}");
        let c = rect(&mut e, &caret);
        assert_eq!(m.page, Some(c.page), "{what}");
        let rects = e.find_rects(&[FindRange { start: m.start.clone(), end: m.end.clone() }]).expect("네모").rects;
        assert!(rects[0].len() == 1 && rects[0][0].page == c.page && (rects[0][0].x - c.x).abs() < 0.5, "{what}: {rects:?} {c:?}");
        let cmd = EditCmd::ReplaceRange { start: m.start, end: m.end, text: "두 번째".into(), expect: "둘째".into() };
        e.apply(&[cmd], 0).expect("바꾸기");
        assert_eq!(texts(&e, HOSTS[1])[1], "주 두 번째", "{what}");
        undo(&mut e);
        assert!(save(&mut e) == o, "{what}");
    }
}
