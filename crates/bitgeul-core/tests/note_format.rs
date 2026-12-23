//! 두 번째 바퀴 N6 ③: 각주 안 글자·문단 모양(입히기, 되돌리기, 저장, 물음).
//! `cargo test -p bitgeul-core --all-features --test note_format`
//!
//! 저장은 제품과 같은 길이다(내보내기 → 병합 → 단위 검사 → 검증). 화면은 저장본을 막 연 화면과 그림째 견준다. 바이트는 고친 각주
//! 하나 말고는 받은 파일과 같은지 따로 자른 조각으로 견준다(`outside`). 글 고치기는 `tests/zone_note.rs`, 넣기와 지우기는
//! `tests/note_make.rs`, 머리말·꼬리말의 모양은 `tests/zone_format.rs`에 있다. 표본은 `zone_measure`의 `note_formats`가 잰다.
#![cfg(feature = "testkit")]

use std::io::{Cursor, Read};

use bitgeul_core::blank::blank_bytes;
use bitgeul_core::engine::{DocEngine, EngineError};
use bitgeul_core::preserve::hwpx::{section_paths, section_prefix, top_units};
use bitgeul_core::preserve::records::{cfb_streams, compressed, parse_recs, plain, unit_slices, TAG_CTRL_HEADER};
use bitgeul_core::preserve::{format_walk, note_format_walk, note_walk, text_walk};
use bitgeul_core::protocol::{
    Align, CellStep, CharProps, DocFormat, EditCmd, EditResult, ErrorCode, LineSpacing, ParaProps, TextPos,
};
use bitgeul_core::testkit::{edit_fixture, lock_paras, picture_fixture, zone_fixture, EditFixture, ZoneSpot};
use rhwp::model::control::{AutoNumberType, Control};
use rhwp::model::paragraph::Paragraph;
use rhwp::renderer::render_tree::{RenderNode, RenderNodeType};
use rhwp::DocumentCore;

const FORMATS: [bool; 2] = [false, true];
const TAGS: &str = "/RhwpLineSegTags";
/// `three`에서 각주가 달린 본문 문단.
const HOSTS: [u32; 3] = [2, 4, 6];

// ---- 시험 문서 ----

/// 문단 `para`의 각주 컨트롤 순번.
fn control_of(core: &DocumentCore, section: usize, para: u32) -> u32 {
    let p = &core.document().sections[section].paragraphs[para as usize];
    p.controls.iter().position(|c| matches!(c, Control::Footnote(_))).expect("각주") as u32
}

fn inner(core: &DocumentCore, section: usize, para: u32) -> &Vec<Paragraph> {
    let c = control_of(core, section, para) as usize;
    match &core.document().sections[section].paragraphs[para as usize].controls[c] {
        Control::Footnote(n) => &n.paragraphs,
        _ => unreachable!(),
    }
}

/// 본문 문단 `para`의 글자 `at`에 각주를 달고 문단마다 글을 넣는다.
fn note(core: &mut DocumentCore, section: usize, para: u32, at: usize, texts: &[&str]) {
    let p = para as usize;
    core.insert_footnote_native(section, p, at).expect("각주 넣기");
    let c = control_of(core, section, para) as usize;
    let mut end = inner(core, section, para)[0].text.chars().count();
    for (i, t) in texts.iter().enumerate() {
        if i > 0 {
            core.split_paragraph_in_footnote_native(section, p, c, i - 1, end, None).expect("나누기");
            end = 0;
        }
        core.insert_text_in_footnote_native(section, p, c, i, end, t).expect("글");
        end += t.chars().count();
    }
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

/// 한 쪽에 각주 셋. 가운데 각주는 세 문단("주 첫째", "주 둘째", "주 셋째")이다.
fn three_with(hwpx: bool, f: impl FnOnce(&mut DocumentCore)) -> Vec<u8> {
    let mut core = DocumentCore::from_bytes(&edit_fixture(EditFixture::Plain { pages: 3 })).expect("열기");
    note(&mut core, 0, HOSTS[0], 2, &["앞 각주"]);
    note(&mut core, 0, HOSTS[1], 2, &["주 첫째", "주 둘째", "주 셋째"]);
    note(&mut core, 0, HOSTS[2], 2, &["뒤 각주"]);
    f(&mut core);
    export(core, hwpx)
}

fn three(hwpx: bool) -> Vec<u8> {
    three_with(hwpx, |_| {})
}

// ---- 도우미 ----

fn open(o: &[u8]) -> DocEngine {
    DocEngine::open(o).expect("열기")
}

/// 본문 문단 `host`에 달린 각주 안 자리.
fn at_in(e: &DocEngine, host: u32, para: u32, offset: u32) -> TextPos {
    let control = control_of(e.core_for_test(), 0, host);
    TextPos { section: 0, para: host, offset, cell: vec![CellStep { control, cell: 0, para }] }
}

/// 가운데 각주 안 자리.
fn mid(e: &DocEngine, para: u32, offset: u32) -> TextPos {
    at_in(e, HOSTS[1], para, offset)
}

fn body(para: u32, offset: u32) -> TextPos {
    TextPos { section: 0, para, offset, cell: vec![] }
}

fn insert(at: TextPos, text: &str) -> EditCmd {
    EditCmd::InsertText { at, text: text.into() }
}

fn chars(start: TextPos, end: TextPos, props: CharProps) -> EditCmd {
    EditCmd::FormatChars { start, end, props }
}

fn paras(start: TextPos, end: TextPos, props: ParaProps) -> EditCmd {
    EditCmd::FormatParas { start, end, props }
}

fn bold() -> CharProps {
    CharProps { bold: Some(true), ..CharProps::default() }
}

fn size(size: u32) -> CharProps {
    CharProps { size: Some(size), ..CharProps::default() }
}

fn center() -> ParaProps {
    ParaProps { align: Some(Align::Center), ..ParaProps::default() }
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

/// 본문의 글과 모양, 각주의 글.
fn others(e: &DocEngine) -> (Vec<String>, Vec<String>, Vec<String>) {
    let core = e.core_for_test();
    (text_walk(core), format_walk(core), note_walk(core))
}

/// 각주 문단마다의 모양. `three`면 0은 앞 각주, 1~3은 가운데 각주, 4는 뒤 각주다.
fn shapes(e: &DocEngine) -> Vec<String> {
    note_format_walk(e.core_for_test())
}

fn changed(a: &[String], b: &[String]) -> Vec<usize> {
    assert_eq!(a.len(), b.len());
    (0..a.len()).filter(|&i| a[i] != b[i]).collect()
}

/// 가운데 각주 문단마다의 (문단 모양, 스타일).
fn bases(e: &DocEngine) -> Vec<(u16, u8)> {
    inner(e.core_for_test(), 0, HOSTS[1]).iter().map(|p| (p.para_shape_id, p.style_id)).collect()
}

/// 저장본을 막 연 것이 고친 것과 글·모양·번호·그림이 같다. 저장본을 돌려준다.
fn saved_as_shown(e: &mut DocEngine, what: &str) -> Vec<u8> {
    let out = save(e);
    let re = open(&out);
    assert_eq!((others(&re), shapes(&re)), (others(e), shapes(e)), "{what}: 저장본");
    assert!(screen(&re) == screen(e), "{what}: 막 연 저장본의 화면");
    out
}

// ---- 바이트 ----

/// 이름과 바이트.
type Parts = Vec<(String, Vec<u8>)>;

/// 파일의 조각들: 구역 0의 최상위 문단마다 하나씩, 그 밖의 부분마다 하나씩. 문서 머리(모양 표)는 뺀다. 새 모양은 거기 더해진다.
fn pieces(file: &[u8]) -> (Vec<Vec<u8>>, Parts) {
    if file.starts_with(b"PK") {
        let section = section_paths(file).expect("구역 경로").remove(0);
        let mut z = zip::ZipArchive::new(Cursor::new(file)).expect("zip");
        let (mut units, mut rest) = (Vec::new(), Vec::new());
        for i in 0..z.len() {
            let mut f = z.by_index(i).expect("부분");
            let (name, mut x) = (f.name().expect("이름").into_owned(), Vec::new());
            f.read_to_end(&mut x).expect("읽기");
            if name == section.trim_start_matches('/') {
                let x = String::from_utf8(x).expect("UTF-8");
                let ranges = top_units(&x, &section_prefix(&x).expect("이름 앞머리")).expect("단위");
                rest.push(("구역 앞뒤".into(), [&x[..ranges[0].start], &x[ranges[ranges.len() - 1].end..]].concat().into_bytes()));
                units = ranges.into_iter().map(|r| x.as_bytes()[r].to_vec()).collect();
            } else if !name.ends_with("header.xml") {
                rest.push((name, x));
            }
        }
        return (units, rest);
    }
    let s = cfb_streams(file).expect("CFB");
    let section = plain(&s, "/BodyText/Section0", compressed(&s).expect("압축")).expect("구역");
    let units = unit_slices(&section).expect("단위").into_iter().map(<[u8]>::to_vec).collect();
    let rest = s.into_iter().filter(|(n, _)| n != "/BodyText/Section0" && n != "/DocInfo").collect();
    (units, rest)
}

/// 단위에서 각주를 그 하위 나무째 뺀 바이트.
fn without_note(unit: &[u8]) -> Vec<u8> {
    if unit.first() == Some(&b'<') {
        let x = std::str::from_utf8(unit).expect("UTF-8");
        let (a, b) = (x.find("<hp:footNote").expect("각주"), x.rfind("</hp:footNote>").expect("각주 끝"));
        return [&x[..a], &x[b..]].concat().into_bytes();
    }
    let recs = parse_recs(unit).expect("레코드");
    let i = recs.iter().position(|r| r.tag == TAG_CTRL_HEADER && unit[r.body..r.end].starts_with(b"  nf")).expect("각주");
    let after = recs[i + 1..].iter().find(|r| r.level <= recs[i].level).map_or(unit.len(), |r| r.start);
    [&unit[..recs[i].start], &unit[after..]].concat()
}

/// 저장본 `out`은 가운데 각주와 문서 머리 말고는 받은 `o`와 같다.
fn outside(o: &[u8], out: &[u8], what: &str) {
    let ((a, rest_a), (b, rest_b)) = (pieces(o), pieces(out));
    assert!(rest_a == rest_b, "{what}: 구역 밖의 부분");
    assert_eq!(a.len(), b.len(), "{what}");
    let host = HOSTS[1] as usize;
    let diff: Vec<usize> = (0..a.len()).filter(|&i| a[i] != b[i]).collect();
    assert_eq!(diff, [host], "{what}: 달라진 문단");
    assert!(without_note(&a[host]) == without_note(&b[host]), "{what}: 각주를 품은 문단의 나머지");
}

/// 그 쪽 각주마다 그려진 번호: (글, 왼쪽 x, 글자 크기).
fn numbers(e: &DocEngine, page: u32) -> Vec<(String, f64, f64)> {
    fn walk(n: &RenderNode, inside: bool, out: &mut Vec<(usize, String, f64, f64)>) {
        let inside = inside || matches!(n.node_type, RenderNodeType::FootnoteArea);
        if let (true, RenderNodeType::TextRun(r)) = (inside, &n.node_type) {
            let k = r.section_index.expect("각주 순번");
            if out.iter().all(|x| x.0 != k) {
                let text = r.display_text.clone().unwrap_or_else(|| r.text.clone());
                out.push((k, text.trim_end().into(), n.bbox.x, r.style.font_size));
            }
        }
        n.children.iter().for_each(|c| walk(c, inside, out));
    }
    let mut out = Vec::new();
    walk(&e.core_for_test().build_page_render_tree(page).expect("그림 나무").root, false, &mut out);
    out.into_iter().map(|x| (x.1, x.2, x.3)).collect()
}

/// 각주 첫 문단에 번호 컨트롤이 하나 있고 그 번호가 `n`인가.
fn numbered(core: &DocumentCore, section: usize, host: u32, n: u16) -> bool {
    let auto: Vec<_> = inner(core, section, host)
        .iter()
        .enumerate()
        .flat_map(|(i, p)| p.controls.iter().map(move |c| (i, c)))
        .filter_map(|(i, c)| match c {
            Control::AutoNumber(a) => Some((i, a.number_type == AutoNumberType::Footnote)),
            _ => None,
        })
        .collect();
    let c = control_of(core, section, host) as usize;
    let Control::Footnote(f) = &core.document().sections[section].paragraphs[host as usize].controls[c] else { unreachable!() };
    auto == [(0, true)] && f.number == n
}

// ---- 입히기와 되돌리기 ----

/// 가리킨 글자에만 입혀지고 저장된다. 번호·스타일·다른 각주·본문은 그대로이고, 되돌리면 받은 바이트, 다시 하면 고친 바이트다.
#[test]
fn letters_and_paragraphs_take_shapes() {
    for hwpx in FORMATS {
        let o = three(hwpx);
        let p = |para, offset| mid(&open(&o), para, offset);
        let first = open(&o);
        let (before, other, number, shown) = (shapes(&first), others(&first), numbers(&first, 0), screen(&first));
        assert_eq!(before.len(), 5);
        let many = CharProps { italic: Some(true), underline: Some(true), color: Some("#c00000".into()), spacing: Some(20), ratio: Some(80), ..size(1600) };
        let wide = ParaProps { line_spacing: Some(LineSpacing::Percent(250)), indent: Some(1000), margin_left: Some(2000), ..ParaProps::default() };
        let color = CharProps { color: Some("#0000ff".into()), ..CharProps::default() };
        let slant = CharProps { italic: Some(true), underline: Some(true), ..CharProps::default() };
        let cases: [(&str, Vec<EditCmd>, Vec<usize>, &str); 9] = [
            ("굵게", vec![chars(p(0, 2), p(0, 4), bold())], vec![1], "|true|false|false|"),
            ("기울임과 밑줄", vec![chars(p(1, 1), p(1, 3), slant)], vec![2], "|false|true|true|"),
            ("크기", vec![chars(p(1, 0), p(1, 4), size(2400))], vec![2], "|2400|"),
            ("첫 문단의 크기", vec![chars(p(0, 2), p(0, 6), size(2400))], vec![1], "|2400|"),
            ("색", vec![chars(p(2, 1), p(2, 4), color)], vec![3], "#ff0000"),
            ("여러 문단의 여러 값", vec![chars(p(0, 3), p(2, 2), many)], vec![1, 2, 3], "|1600|false|true|true|#0000c0|20|80"),
            ("가운데", vec![paras(p(1, 2), p(1, 2), center())], vec![2], "/center|"),
            ("줄 간격과 여백", vec![paras(p(0, 2), p(2, 0), wide)], vec![1, 2, 3], "|percent:250|1000|2000|0|"),
            ("가운데 굵게 크게", vec![paras(p(0, 2), p(0, 2), center()), chars(p(0, 2), p(0, 6), bold()), chars(p(0, 2), p(0, 6), size(2000))], vec![1], "|2000|true|"),
        ];
        for (what, cmds, lines, value) in cases {
            let what = format!("{what} hwpx={hwpx}");
            let mut e = open(&o);
            let base = bases(&e);
            let r = e.apply(&cmds, 0).expect(&what);
            assert_eq!(r.skipped, 0, "{what}");
            let after = shapes(&e);
            assert_eq!(changed(&before, &after), lines, "{what}");
            assert!(lines.iter().all(|&i| after[i].contains(value)), "{what}: {after:?}");
            assert_eq!(others(&e), other, "{what}: 글과 본문");
            if cmds.iter().all(|c| matches!(c, EditCmd::FormatChars { .. })) {
                assert_eq!((bases(&e), numbers(&e, 0)), (base, number.clone()), "{what}: 스타일과 그려진 번호");
            }

            let out = saved_as_shown(&mut e, &what);
            outside(&o, &out, &what);
            let re = open(&out);
            for (i, host) in HOSTS.into_iter().enumerate() {
                assert!(numbered(re.core_for_test(), 0, host, i as u16 + 1), "{what}: 저장본의 번호 {host}");
            }
            let now = screen(&e);
            assert!(now != shown, "{what}: 화면이 바뀐다");

            let back = undo(&mut e);
            assert_eq!(back.caret.pos.cell[0].control, p(0, 0).cell[0].control, "{what}: 되돌린 커서");
            assert_eq!((shapes(&e), others(&e)), (before.clone(), other.clone()), "{what}: 되돌리기");
            assert!(screen(&e) == shown, "{what}: 되돌린 화면");
            assert!(save(&mut e) == o, "{what}: 되돌린 저장본");
            redo(&mut e);
            assert_eq!(shapes(&e), after, "{what}: 다시 하기");
            assert!(screen(&e) == now && save(&mut e) == out, "{what}: 다시 한 화면과 저장본");
            undo(&mut e);
            assert!(save(&mut e) == o, "{what}: 두 번째로 되돌린 저장본");
            assert!(e.undo(0).expect("되돌리기").is_none(), "{what}: 기록은 하나");
        }
    }
}

/// 저장본을 다시 열어 또 고치고 저장해도 된다(이미 모양이 여럿인 각주).
#[test]
fn a_saved_note_is_shaped_again() {
    for hwpx in FORMATS {
        let mut e = open(&three(hwpx));
        let cmd = chars(mid(&e, 0, 2), mid(&e, 0, 4), bold());
        e.apply(&[cmd], 0).expect("굵게");
        let o = save(&mut e);
        let mut e = open(&o);
        let cmds = [chars(mid(&e, 0, 3), mid(&e, 0, 6), size(1800)), chars(mid(&e, 0, 2), mid(&e, 0, 3), CharProps { bold: Some(false), ..CharProps::default() })];
        e.apply(&cmds, 0).expect("다시");
        let out = saved_as_shown(&mut e, "다시 고친 저장본");
        outside(&o, &out, "다시 고친 저장본");
        undo(&mut e);
        assert!(save(&mut e) == o, "hwpx={hwpx}");
    }
}

/// 글꼴도 바뀐다. 글꼴을 더할 수 없는 문서면 본문처럼 고치기 전에 거절한다.
#[test]
fn the_font_changes_when_the_document_can_take_it() {
    for hwpx in FORMATS {
        let o = three(hwpx);
        for name in ["맑은 고딕", "없는 글꼴 이름"] {
            let mut e = open(&o);
            let before = shapes(&e);
            let props = CharProps { font: Some(name.into()), ..CharProps::default() };
            let want = open(&o).apply(&[chars(body(1, 0), body(1, 1), props.clone())], 0).map(drop).map_err(|e| e.code);
            let cmd = chars(mid(&e, 0, 2), mid(&e, 0, 4), props);
            assert_eq!(e.apply(&[cmd], 0).map(drop).map_err(|e| e.code), want, "hwpx={hwpx} {name}: 본문과 같은 답");
            if want.is_ok() {
                assert!(shapes(&e)[1].contains(&format!("{name}|")), "{:?}", shapes(&e));
                let out = saved_as_shown(&mut e, name);
                outside(&o, &out, name);
                undo(&mut e);
            }
            assert_eq!(shapes(&e), before);
            assert!(save(&mut e) == o, "hwpx={hwpx} {name}");
        }
    }
}

/// 글자를 키우면 줄이 각주 폭에 맞게 다시 나뉘고 아래 문단이 내려간다. 굵게·색은 줄을 그대로 둔다(본문과 같다).
#[test]
fn lines_are_measured_again_only_when_the_size_changes() {
    for hwpx in FORMATS {
        let o = three_with(hwpx, |core| {
            let c = control_of(core, 0, HOSTS[1]) as usize;
            core.insert_text_in_footnote_native(0, HOSTS[1] as usize, c, 0, 2, &"각주 폭을 넘도록 긴 글을 둔다 ".repeat(6)).expect("긴 글");
        });
        let len = inner(open(&o).core_for_test(), 0, HOSTS[1])[0].text.chars().count() as u32;
        let segs = |e: &DocEngine| format!("{:?}", inner(e.core_for_test(), 0, HOSTS[1])[0].line_segs);
        let below = |e: &mut DocEngine| {
            let p = mid(e, 1, 0);
            e.caret_rect(&p).expect("커서").expect("네모")
        };
        let mut e = open(&o);
        let (lines, y) = (segs(&e), below(&mut e));
        for props in [bold(), CharProps { color: Some("#ff0000".into()), ..CharProps::default() }] {
            let cmd = chars(mid(&e, 0, 2), mid(&e, 0, len), props);
            e.apply(&[cmd], 0).expect("모양");
            assert_eq!(segs(&e), lines, "hwpx={hwpx}");
            assert_eq!(below(&mut e), y, "hwpx={hwpx}");
        }
        saved_as_shown(&mut e, "굵게와 색");
        let cmd = chars(mid(&e, 0, 2), mid(&e, 0, len), size(2000));
        e.apply(&[cmd], 10_000).expect("크게");
        let now = below(&mut e);
        // 각주는 쪽 아래에 붙으므로 뒤 문단이 아니라 각주 넓이가 위로 는다. 첫 줄의 자리로 본다.
        let top = |e: &mut DocEngine| {
            let p = mid(e, 0, 2);
            e.caret_rect(&p).expect("커서").expect("네모")
        };
        let first = top(&mut open(&o));
        assert!(now.y - top(&mut e).y > y.y - first.y + 20.0, "hwpx={hwpx}: {y:?} → {now:?}");
        saved_as_shown(&mut e, "크게");
        for _ in 0..3 {
            undo(&mut e);
        }
        assert_eq!((segs(&e), below(&mut e)), (lines, y), "hwpx={hwpx}: 되돌리기");
        assert!(save(&mut e) == o, "hwpx={hwpx}");
    }
}

/// 지금과 같은 값이거나 빈 범위면 문서도 기록도 그대로다. 크기는 rhwp가 줄을 다시 재므로 줄까지 되살려야 저장본이 받은 것과 같다.
#[test]
fn the_same_value_changes_nothing() {
    for hwpx in FORMATS {
        let o = three(hwpx);
        let mut e = open(&o);
        let (a, b) = (mid(&e, 0, 2), mid(&e, 2, 4));
        let now = e.format_state(&a, &b).expect("묻기");
        let same = CharProps { bold: now.chars.bold, size: now.chars.size, color: now.chars.color.clone(), ..CharProps::default() };
        for cmd in [
            chars(a.clone(), b.clone(), same),
            paras(a.clone(), b.clone(), ParaProps { align: now.paras.align, indent: now.paras.indent, ..ParaProps::default() }),
            chars(a.clone(), a.clone(), bold()),
        ] {
            e.apply(std::slice::from_ref(&cmd), 0).expect("같은 값");
            assert_eq!((e.revision(), e.undo(0).expect("되돌리기").is_none()), (0, true), "hwpx={hwpx} {cmd:?}");
            assert!(save(&mut e) == o, "hwpx={hwpx} {cmd:?}");
        }
    }
}

/// 한 묶음에 글과 모양, 본문과 각주가 섞여도 되돌리기 한 번이다(선택 없이 켠 모양은 화면이 이렇게 보낸다). 뒤가 실패하면 앞도
/// 되돌린다.
#[test]
fn typed_text_and_its_shape_go_back_together() {
    for hwpx in FORMATS {
        let o = three(hwpx);
        let mut e = open(&o);
        let (before, other) = (shapes(&e), others(&e));
        let (p, q) = (mid(&e, 0, 6), mid(&e, 0, 8));
        let mut cmds = vec![
            insert(p.clone(), "굵은"),
            chars(p, q.clone(), CharProps { bold: Some(true), ..size(1500) }),
            chars(body(1, 0), body(1, 2), bold()),
            paras(q.clone(), q.clone(), center()),
        ];
        e.apply(&cmds, 0).expect("묶음");
        assert!(shapes(&e)[1].contains("|1500|true|") && shapes(&e)[1].contains("/center|"), "{:?}", shapes(&e));
        saved_as_shown(&mut e, "묶음");
        undo(&mut e);
        assert_eq!((shapes(&e), others(&e)), (before.clone(), other.clone()), "hwpx={hwpx}");
        assert!(save(&mut e) == o, "hwpx={hwpx}");
        assert!(e.undo(0).expect("되돌리기").is_none(), "hwpx={hwpx}");

        cmds.push(chars(q.clone(), TextPos { offset: 99, ..q }, bold()));
        assert_eq!(code(e.apply(&cmds, 0)), ErrorCode::BadPosition, "hwpx={hwpx}");
        assert_eq!((shapes(&e), others(&e)), (before.clone(), other.clone()), "hwpx={hwpx}: 실패");
        cmds.pop();
        for n in 0..cmds.len() {
            e.fail_after_for_test(n);
            assert_eq!(code(e.apply(&cmds, 0)), ErrorCode::EditFailed, "hwpx={hwpx} {n}");
            assert_eq!((shapes(&e), others(&e)), (before.clone(), other.clone()), "hwpx={hwpx} {n}: 실패");
            assert!(save(&mut e) == o, "hwpx={hwpx} {n}: 실패");
        }
    }
}

// ---- 넣기·지우기와 함께 ----

/// 새로 넣은 각주에 바로 모양을 입히고, 그 각주를 지운다. 되돌리기를 거듭하면 단계마다 그때의 저장본이다.
#[test]
fn a_new_note_takes_shapes_and_goes_away() {
    for hwpx in FORMATS {
        let o = three(hwpx);
        let mut e = open(&o);
        let mut kept = vec![save(&mut e)];
        let step = |e: &mut DocEngine, cmds: &[EditCmd], kept: &mut Vec<Vec<u8>>, what: &str| {
            let r = e.apply(cmds, kept.len() as u64 * 10_000).expect(what);
            kept.push(saved_as_shown(e, &format!("{what} hwpx={hwpx}")));
            r.caret.pos
        };
        // 앞 각주와 가운데 각주 사이: 새 각주는 2, 뒤의 둘은 3과 4가 된다.
        let at = step(&mut e, &[EditCmd::MakeNote { at: body(3, 1), after: None }], &mut kept, "넣기");
        let floor = at.offset;
        let end = step(&mut e, &[insert(at.clone(), "새 각주 글")], &mut kept, "쓰기");
        step(&mut e, &[chars(at.clone(), end.clone(), CharProps { bold: Some(true), color: Some("#0000ff".into()), ..size(1300) })], &mut kept, "모양");
        step(&mut e, &[EditCmd::SplitParagraph { at: TextPos { offset: floor + 2, ..at.clone() } }], &mut kept, "나누기");
        let second = TextPos { offset: 0, cell: vec![CellStep { para: 1, ..at.cell[0] }], ..at.clone() };
        step(&mut e, &[chars(second.clone(), TextPos { offset: 2, ..second }, size(900))], &mut kept, "둘째 문단");
        for (i, host) in [HOSTS[0], 3, HOSTS[1], HOSTS[2]].into_iter().enumerate() {
            assert!(numbered(e.core_for_test(), 0, host, i as u16 + 1), "hwpx={hwpx}: {host}");
        }
        step(&mut e, &[EditCmd::DropNote { at: TextPos { offset: floor, ..at }, control: None }], &mut kept, "지우기");
        for (i, host) in HOSTS.into_iter().enumerate() {
            assert!(numbered(e.core_for_test(), 0, host, i as u16 + 1), "hwpx={hwpx}: {host}");
        }
        let last = kept.len() - 1;
        for i in (0..last).rev() {
            undo(&mut e);
            assert!(save(&mut e) == kept[i], "hwpx={hwpx}: {i}까지 되돌린 저장본");
        }
        for (i, want) in kept.iter().enumerate().skip(1) {
            redo(&mut e);
            assert!(save(&mut e) == *want, "hwpx={hwpx}: {i}까지 다시 한 저장본");
        }
    }
}

/// 받은 각주에 모양을 입힌 뒤 지우고, 되돌리면 모양이 입혀진 각주가 돌아온다.
#[test]
fn a_shaped_note_is_dropped_and_comes_back() {
    for hwpx in FORMATS {
        let o = three(hwpx);
        let mut e = open(&o);
        let cmd = chars(mid(&e, 0, 2), mid(&e, 1, 4), CharProps { bold: Some(true), ..size(1700) });
        e.apply(&[cmd], 0).expect("모양");
        let (shaped, look) = (save(&mut e), shapes(&e));
        let at = mid(&e, 0, 2);
        e.apply(&[EditCmd::DropNote { at, control: None }], 10_000).expect("지우기");
        assert_eq!(shapes(&e).len(), 2, "hwpx={hwpx}");
        saved_as_shown(&mut e, "지운 뒤");
        undo(&mut e);
        assert_eq!(shapes(&e), look, "hwpx={hwpx}");
        assert!(save(&mut e) == shaped, "hwpx={hwpx}");
        undo(&mut e);
        assert!(save(&mut e) == o, "hwpx={hwpx}");
    }
}

#[test]
fn a_new_document_takes_shaped_notes() {
    for format in [DocFormat::Hwp, DocFormat::Hwpx] {
        let what = format!("{format:?}");
        let mut e = open(&blank_bytes(format).expect("새 문서"));
        e.apply(&[insert(body(0, 0), "본문 글")], 0).expect("글");
        let at = e.apply(&[EditCmd::MakeNote { at: body(0, 2), after: None }], 10_000).expect("넣기").caret.pos;
        let end = e.apply(&[insert(at.clone(), "각주 글")], 20_000).expect("쓰기").caret.pos;
        let props = CharProps { bold: Some(true), underline: Some(true), color: Some("#00aa00".into()), ..size(1400) };
        e.apply(&[chars(at.clone(), end.clone(), props)], 30_000).expect("모양");
        assert!(shapes(&e)[0].contains("|1400|true|false|true|"), "{what}: {:?}", shapes(&e));
        let saved = saved_as_shown(&mut e, &what);
        let mut e = open(&saved);
        e.apply(&[chars(at, end, size(1000))], 0).expect("다시");
        saved_as_shown(&mut e, &format!("{what} 다시 연 문서"));
    }
}

// ---- 거절 ----

/// 번호를 건드리는 범위, 문서에 없는 자리, 각주 밖으로 나가는 범위는 거절한다. 문단 모양은 번호를 건드리지 않는다.
#[test]
fn the_number_keeps_its_shape_and_bad_ranges_are_refused() {
    for hwpx in FORMATS {
        let o = three(hwpx);
        let mut e = open(&o);
        let p = |para, offset| mid(&open(&o), para, offset);
        for (a, b) in [
            (p(0, 0), p(0, 4)),
            (p(0, 1), p(1, 2)),
            (p(0, 2), p(0, 7)),
            (p(0, 2), p(3, 0)),
            (p(1, 0), p(0, 2)),
            (p(0, 2), at_in(&open(&o), HOSTS[2], 0, 4)),
            (p(0, 2), body(5, 1)),
            (body(1, 0), p(0, 4)),
        ] {
            let cmd = chars(a, b, bold());
            assert_eq!(code(e.apply(std::slice::from_ref(&cmd), 0)), ErrorCode::BadPosition, "hwpx={hwpx} {cmd:?}");
        }
        assert_eq!(code(e.apply(&[EditCmd::ApplyStyle { start: p(0, 2), end: p(0, 4), style: 0 }], 0)), ErrorCode::ZoneUnsupported, "hwpx={hwpx}");
        assert_eq!(code(e.apply(&[chars(p(0, 2), p(0, 4), size(1))], 0)), ErrorCode::BadArgs, "hwpx={hwpx}");
        assert!(e.revision() == 0 && save(&mut e) == o, "hwpx={hwpx}");
        e.apply(&[paras(p(0, 0), p(0, 0), center())], 0).expect("번호 앞에서 부른 문단 모양");
        assert_eq!(e.format_state(&p(0, 2), &p(0, 2)).expect("묻기").paras.align, Some(Align::Center), "hwpx={hwpx}");
    }
}

/// 표 칸 안 각주와 미주는 거절되고, 잠긴 문단의 각주는 잠겼다고 답한다. 문서는 그대로다.
#[test]
fn places_that_stay_closed() {
    for hwpx in FORMATS {
        let o = zone_fixture(hwpx);
        let mut e = open(&o);
        for spot in [ZoneSpot::NoteInCell, ZoneSpot::Endnote] {
            let a = TextPos { offset: 2, ..spot.find(e.core_for_test()) };
            let b = TextPos { offset: 3, ..a.clone() };
            for cmd in [chars(a.clone(), b.clone(), bold()), paras(a.clone(), b, center())] {
                assert_eq!(code(e.apply(&[cmd], 0)), ErrorCode::ZoneUnsupported, "{spot:?} hwpx={hwpx}");
            }
            assert_eq!(code(e.format_state(&a, &a)), ErrorCode::BadPosition, "{spot:?} hwpx={hwpx}");
        }
        assert!(e.revision() == 0 && save(&mut e) == o, "hwpx={hwpx}");

        let o = lock_paras(three(hwpx), hwpx, |k| k == HOSTS[1] as usize);
        let mut e = open(&o);
        let (a, b) = (mid(&e, 0, 2), mid(&e, 1, 4));
        for cmd in [chars(a.clone(), b.clone(), bold()), paras(a.clone(), b.clone(), center())] {
            assert_eq!(code(e.apply(&[cmd], 0)), ErrorCode::PartLocked, "hwpx={hwpx}");
        }
        assert!(e.format_state(&a, &b).expect("묻기").locked, "hwpx={hwpx}");
        assert!(e.revision() == 0 && save(&mut e) == o, "hwpx={hwpx}");
        let (a, b) = (at_in(&e, HOSTS[0], 0, 2), at_in(&e, HOSTS[0], 0, 4));
        assert!(!e.format_state(&a, &b).expect("묻기").locked, "hwpx={hwpx}");
        e.apply(&[chars(a, b, bold())], 0).expect("열린 문단의 각주");
        saved_as_shown(&mut e, "열린 문단의 각주");
    }
}

/// 표나 그림을 품은 각주 문단은 글처럼 모양도 손대지 않고, 물음은 잠겼다고 답한다. 같은 각주의 다른 문단은 된다.
#[test]
fn a_note_paragraph_with_an_object_stays_closed() {
    let tables = DocumentCore::from_bytes(&edit_fixture(EditFixture::Table)).expect("열기");
    let pictures = DocumentCore::from_bytes(&picture_fixture(false)).expect("열기");
    let holder = |core: &DocumentCore, want: fn(&Control) -> bool| {
        let paras = &core.document().sections[0].paragraphs;
        paras.iter().find(|p| p.controls.iter().any(want)).expect("개체 문단").clone()
    };
    let table = holder(&tables, |c| matches!(c, Control::Table(_)));
    let mut picture = holder(&pictures, |c| matches!(c, Control::Picture(_)));
    for c in &mut picture.controls {
        if let Control::Picture(p) = c {
            p.common.treat_as_char = true;
        }
    }
    for hwpx in FORMATS {
        for (what, object) in [("표", &table), ("그림", &picture)] {
            let what = format!("{what} hwpx={hwpx}");
            let o = three_with(hwpx, |core| {
                let c = control_of(core, 0, HOSTS[1]) as usize;
                core.document_mut().bin_data_content = pictures.document().bin_data_content.clone();
                core.document_mut().doc_info.bin_data_list = pictures.document().doc_info.bin_data_list.clone();
                // 표가 가리키는 테두리가 이 문서에도 있게 한다.
                let (have, borders) = (&mut core.document_mut().doc_info.border_fills, &tables.document().doc_info.border_fills);
                have.extend(borders.iter().skip(have.len()).cloned());
                let host = &mut core.document_mut().sections[0].paragraphs[HOSTS[1] as usize];
                let Control::Footnote(n) = &mut host.controls[c] else { unreachable!() };
                n.paragraphs.push(object.clone());
            });
            let mut e = open(&o);
            let p = |para, offset| mid(&open(&o), para, offset);
            for cmd in [chars(p(2, 0), p(3, 0), bold()), chars(p(0, 2), p(3, 0), size(2000)), paras(p(3, 0), p(3, 0), center())] {
                assert_eq!(code(e.apply(std::slice::from_ref(&cmd), 0)), ErrorCode::ZoneUnsupported, "{what} {cmd:?}");
            }
            assert!(e.format_state(&p(3, 0), &p(3, 0)).expect("묻기").locked, "{what}");
            assert!(e.format_state(&p(2, 0), &p(3, 0)).expect("묻기").locked, "{what}");
            assert!(!e.format_state(&p(0, 2), &p(2, 4)).expect("묻기").locked, "{what}");
            assert!(e.revision() == 0 && save(&mut e) == o, "{what}");
            e.apply(&[chars(p(0, 2), p(2, 4), CharProps { bold: Some(true), ..size(1500) })], 0).expect(&what);
            saved_as_shown(&mut e, &what);
            undo(&mut e);
            assert!(save(&mut e) == o, "{what}");
        }
    }
}

// ---- 물음 ----

/// 각주의 자리와 선택에서 모양을 답한다. 커서는 앞 글자의 모양이고, 이어 친 글이 그 모양이다(번호 바로 뒤에서도).
#[test]
fn the_shape_is_told_in_a_note() {
    for hwpx in FORMATS {
        let mut e = open(&three(hwpx));
        let p = |para, offset| mid(&open(&three(hwpx)), para, offset);
        e.apply(&[chars(p(0, 2), p(0, 4), CharProps { bold: Some(true), ..size(1700) }), paras(p(1, 0), p(1, 0), center())], 0).expect("입히기");
        let s = e.format_state(&p(0, 2), &p(0, 4)).expect("묻기");
        assert_eq!((s.chars.bold, s.chars.size, s.locked, s.page_break), (Some(true), Some(1700), false, false), "hwpx={hwpx}");
        let s = e.format_state(&p(0, 2), &p(2, 4)).expect("묻기");
        assert_eq!((s.chars.bold, s.chars.size, s.paras.align), (None, None, None), "hwpx={hwpx}");
        assert_eq!((s.chars_first.bold, s.chars_first.size), (true, 1700), "hwpx={hwpx}");
        assert_eq!(e.format_state(&p(1, 1), &p(1, 1)).expect("묻기").paras.align, Some(Align::Center), "hwpx={hwpx}");
        for offset in [2, 3, 4, 5] {
            let at = p(0, offset);
            let told = e.format_state(&at, &at).expect("묻기").chars.bold;
            e.apply(&[insert(at.clone(), "가")], 100_000 * u64::from(offset)).expect("치기");
            let typed = e.format_state(&at, &TextPos { offset: offset + 1, ..at.clone() }).expect("묻기").chars.bold;
            assert_eq!(told, typed, "hwpx={hwpx} {offset}");
            undo(&mut e);
        }
        assert_eq!(e.format_state(&p(0, 4), &p(0, 4)).expect("묻기").chars.bold, Some(true), "hwpx={hwpx}");
        assert_eq!(code(e.format_state(&p(0, 2), &p(0, 9))), ErrorCode::BadPosition, "hwpx={hwpx}");
    }
}
