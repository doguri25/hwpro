//! 본문과 표 칸에 붙은 글상자의 글 고치기(넣기·지우기·바꾸기·나누기·합치기·조합·모양)와 커서, 찾기, 되돌리기, 저장.
//! `cargo test -p bitgeul-core --all-features --test zone_box`
//!
//! 시험 문서는 `testkit::box_fixture`이고 자리는 `BoxSpot`이다. 저장은 제품과 같은 길이다(내보내기 → 병합 → 단위 검사 → 검증).
//! 화면은 고치지 않고 다시 조판한 화면과 견준다(`tests/zone_edit.rs`와 같다). 표본 측정은 `tests/zone_measure.rs`의 `box_edits`.
#![cfg(feature = "testkit")]

use std::io::{Cursor, Read, Write};
use std::sync::Arc;

use bitgeul_core::engine::{DocEngine, EngineError, SaveSnapshot};
use bitgeul_core::preserve::hwpx::{section_paths, section_prefix, top_units};
use bitgeul_core::preserve::records::{
    cfb_streams, compressed, deflate, parse_recs, plain, units, TAG_CTRL_HEADER, TAG_LIST_HEADER, TAG_PARA_HEADER, TAG_PARA_LINE_SEG,
    TAG_SHAPE_COMPONENT,
};
use bitgeul_core::preserve::tree::{hwp_tree, hwpx_tree, Node};
use bitgeul_core::preserve::{
    box_walk, merge, text_walk, verify, verify_units, PreserveError, PreserveOptions, UnitLock, VerifyFailure,
};
use bitgeul_core::protocol::{
    Align, CaretZone, CellStep, CharProps, EditCmd, EditResult, ErrorCode, FindRange, LineSpacing, Motion, ParaProps, Placement, TextPos,
};
use bitgeul_core::testkit::{box_fixture, cell_box_fixture, png_bytes, BoxSpot};
use rhwp::model::control::Control;
use rhwp::model::shape::ShapeObject;

const KINDS: [(bool, bool); 4] = [(false, false), (false, true), (true, false), (true, true)];
const OPEN: [BoxSpot; 6] = [BoxSpot::Plain, BoxSpot::GroupFirst, BoxSpot::GroupSecond, BoxSpot::WithTable, BoxSpot::Inline, BoxSpot::InCell];

// ---- 도우미 ----

fn open(o: &[u8]) -> DocEngine {
    DocEngine::open(o).expect("열기")
}

fn at(e: &DocEngine, spot: BoxSpot, para: u32, offset: u32) -> TextPos {
    let mut p = spot.find(e.core_for_test());
    p.cell.last_mut().expect("칸 길").para = para;
    TextPos { offset, ..p }
}

fn body(para: u32, offset: u32) -> TextPos {
    TextPos { section: 0, para, offset, cell: Vec::new() }
}

fn insert(at: TextPos, text: &str) -> EditCmd {
    EditCmd::InsertText { at, text: text.into() }
}

/// 그 자리의 문단 목록의 글.
fn texts(e: &DocEngine, spot: BoxSpot) -> Vec<String> {
    paras(e, spot).iter().map(|p| p.text.clone()).collect()
}

/// 그 자리의 문단마다 줄 배치(줄의 처음, 세로 자리, 표지).
fn lines(e: &DocEngine, spot: BoxSpot) -> Vec<Vec<(u32, i32, u32)>> {
    paras(e, spot).iter().map(|p| p.line_segs.iter().map(|l| (l.text_start, l.vertical_pos, l.tag)).collect()).collect()
}

fn paras(e: &DocEngine, spot: BoxSpot) -> &[rhwp::model::paragraph::Paragraph] {
    let pos = spot.find(e.core_for_test());
    let mut p = &e.core_for_test().document().sections[0].paragraphs[pos.para as usize];
    let mut paras: &[rhwp::model::paragraph::Paragraph] = &[];
    for s in &pos.cell {
        paras = match &p.controls[s.control as usize] {
            Control::Table(t) => &t.cells[s.cell as usize].paragraphs,
            Control::Shape(x) => {
                &x.textbox_shape_at(s.cell as usize).and_then(|x| x.drawing()).and_then(|d| d.text_box.as_ref()).expect("글상자").paragraphs
            }
            _ => panic!("칸이나 글상자가 아님"),
        };
        p = &paras[s.para as usize];
    }
    paras
}

fn snap(e: &mut DocEngine) -> (SaveSnapshot, Vec<u8>) {
    let s = e.export_for_save().expect("내보내기");
    let (out, _) = merge(&s.base, &s.r1, &s.journal, &PreserveOptions::default()).expect("병합");
    (s, out)
}

fn save(e: &mut DocEngine) -> Vec<u8> {
    let (s, out) = snap(e);
    verify_units(&s.base, &out, &s.r1, &s.journal).expect("단위 검사");
    verify(&out, &s.r1, &s.text, &s.pictures, &s.shapes).expect("검증");
    out
}

/// 쪽마다의 그림. 잘라내기 이름의 번호는 뺀다(`tests/zone_edit.rs`).
fn screen(e: &mut DocEngine) -> Vec<String> {
    let plain = |svg: Arc<str>| {
        let mut parts = svg.split("clip-");
        let first = parts.next().unwrap_or_default().to_string();
        parts.fold(first, |all, x| all + "clip-" + x.trim_start_matches(|c: char| c.is_ascii_digit()))
    };
    (0..e.page_count()).map(|p| plain(e.render_svg(p).expect("그리기"))).collect()
}

/// 고치지 않고 모든 구역을 다시 조판한 화면.
fn laid(e: &mut DocEngine) -> Vec<String> {
    for s in 0..e.core_for_test().document().sections.len() {
        e.core_mut_for_test().document_mut().sections[s].raw_provenance = None;
        e.core_mut_for_test().refresh_section_native(s).expect("다시 조판");
    }
    e.after_change_for_test();
    screen(e)
}

fn undo(e: &mut DocEngine) -> EditResult {
    e.undo(0).expect("되돌리기").expect("되돌릴 것")
}

fn code(r: Result<EditResult, EngineError>) -> ErrorCode {
    r.expect_err("막음").code
}

// ---- 파일 바이트 ----

fn hwp_section(file: &[u8]) -> Vec<u8> {
    let s = cfb_streams(file).expect("CFB");
    let comp = compressed(&s).expect("압축 플래그");
    plain(&s, "/BodyText/Section0", comp).expect("구역 0")
}

fn hwpx_section(file: &[u8]) -> String {
    let p = section_paths(file).expect("구역 경로").remove(0);
    let mut z = zip::ZipArchive::new(Cursor::new(file)).expect("zip");
    let mut x = String::new();
    z.by_name(p.trim_start_matches('/')).expect("구역").read_to_string(&mut x).expect("구역 읽기");
    x
}

/// 최상위 문단 `para`의 단위 바이트.
fn unit(file: &[u8], hwpx: bool, para: usize) -> Vec<u8> {
    if hwpx {
        let x = hwpx_section(file);
        let r = top_units(&x, &section_prefix(&x).expect("접두어")).expect("단위").swap_remove(para);
        return x[r].as_bytes().to_vec();
    }
    let sec = hwp_section(file);
    let u = units(&parse_recs(&sec).expect("레코드"))[para];
    sec[u.start..u.end].to_vec()
}

fn tree(u: &[u8], hwpx: bool) -> Node {
    if hwpx { hwpx_tree(std::str::from_utf8(u).expect("UTF-8")) } else { hwp_tree(u) }.expect("나무")
}

/// 그 문단의 도형에서 글상자의 문단들과 문단 수를 뺀 바이트.
fn shape_bytes(file: &[u8], hwpx: bool, para: usize) -> Vec<Vec<u8>> {
    let u = unit(file, hwpx, para);
    let t = tree(&u, hwpx);
    // 표 칸의 글상자면 표 안에 있다.
    fn drawing(n: &Node) -> Option<&Node> {
        n.children().find_map(|c| if c.is_drawing() { Some(c) } else { drawing(c) })
    }
    let d = drawing(&t).expect("도형 마디");
    let own = |n: &Node| -> Vec<Vec<u8>> { n.own().map(|r| u[r.clone()].to_vec()).collect() };
    let mut out = own(d);
    for l in d.children() {
        let mut head = own(l);
        if hwpx {
            head = vec![head[0].clone(), head[head.len() - 1].clone()];
        } else {
            let body = parse_recs(&head[0]).expect("목록 머리")[0].body;
            head[0][body..body + 2].fill(0);
        }
        out.extend(head);
    }
    out
}

fn with_section(file: &[u8], hwpx: bool, f: impl FnOnce(Vec<u8>) -> Vec<u8>) -> Vec<u8> {
    if !hwpx {
        let comp = compressed(&cfb_streams(file).expect("CFB")).expect("압축 플래그");
        let sec = f(hwp_section(file));
        let data = if comp { deflate(&sec) } else { sec };
        let mut c = cfb::CompoundFile::open(Cursor::new(file.to_vec())).expect("CFB 열기");
        c.create_stream("/BodyText/Section0").expect("구역 0").write_all(&data).expect("쓰기");
        c.flush().expect("flush");
        return c.into_inner().into_inner();
    }
    let p = section_paths(file).expect("구역 경로").remove(0);
    let new = f(hwpx_section(file).into_bytes());
    let mut z = zip::ZipArchive::new(Cursor::new(file)).expect("zip");
    let mut w = zip::ZipWriter::new(Cursor::new(Vec::new()));
    for i in 0..z.len() {
        let name = z.by_index_raw(i).unwrap().name().unwrap().into_owned();
        if name != p.trim_start_matches('/') {
            w.raw_copy_file(z.by_index_raw(i).unwrap()).unwrap();
            continue;
        }
        let opts = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
        w.start_file(name, opts).unwrap();
        w.write_all(&new).unwrap();
    }
    w.finish().unwrap().into_inner()
}

/// 한/글이 쓴 hwp처럼: rhwp의 줄 배치 표지가 없다.
fn untagged(file: &[u8]) -> Vec<u8> {
    let mut c = cfb::CompoundFile::open(Cursor::new(file.to_vec())).expect("CFB 열기");
    c.remove_stream("/RhwpLineSegTags").expect("표지");
    c.flush().expect("flush");
    c.into_inner().into_inner()
}

/// 줄 배치가 하나도 없는 hwp.
fn lineless(file: &[u8]) -> Vec<u8> {
    with_section(file, false, |sec| {
        let mut out = Vec::new();
        for r in parse_recs(&sec).expect("레코드").iter().filter(|r| r.tag != TAG_PARA_LINE_SEG) {
            let at = out.len() + r.body - r.start;
            out.extend(&sec[r.start..r.end]);
            if r.tag == TAG_PARA_HEADER {
                out[at + 16..at + 18].fill(0);
            }
        }
        out
    })
}

/// 줄 배치가 하나도 없는 hwpx.
fn lineless_hwpx(file: &[u8]) -> Vec<u8> {
    with_section(file, true, |x| {
        let mut x = String::from_utf8(x).expect("UTF-8");
        let end = "linesegarray>";
        while let Some(a) = x.find("<hp:linesegarray>") {
            let b = a + 1 + x[a + 1..].find(end).expect("여는 꼬리표") + end.len();
            let c = b + x[b..].find(end).expect("닫는 꼬리표") + end.len();
            x.replace_range(a..c, "");
        }
        assert!(!x.contains("lineseg"), "줄 배치가 남음");
        x.into_bytes()
    })
}

/// 한/글이 쓴 hwpx처럼: rhwp가 hwp에서 만들었다는 표지가 없다. `lines`가 아니면 줄 배치도 모두 뺀다.
fn unmarked(file: &[u8], lines: bool) -> Vec<u8> {
    let file = if lines { file.to_vec() } else { lineless_hwpx(file) };
    let mut z = zip::ZipArchive::new(Cursor::new(file)).expect("zip");
    let mut w = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let mut dropped = 0;
    for i in 0..z.len() {
        let f = z.by_index_raw(i).unwrap();
        match f.name().unwrap().contains("hwp5-origin") {
            true => dropped += 1,
            false => w.raw_copy_file(f).unwrap(),
        }
    }
    assert_eq!(dropped, 1, "표지");
    w.finish().unwrap().into_inner()
}

/// `which`째 글상자 문단들의 줄 배치만 뺀 문서(문서 차례. 문단 0의 글상자는 0·1·2). 줄이 있는 문단과 없는 문단이 섞인다.
fn part_lineless(file: &[u8], hwpx: bool, which: &[usize]) -> Vec<u8> {
    let mut e = open(file);
    let texts: Vec<String> = texts(&e, BoxSpot::Plain);
    drop(save(&mut e));
    with_section(file, hwpx, |sec| {
        if hwpx {
            let mut x = String::from_utf8(sec).expect("UTF-8");
            for &i in which {
                let at = x.find(&texts[i]).expect("글상자 글");
                let a = at + x[at..].find("<hp:linesegarray>").expect("줄 배치");
                let end = "</hp:linesegarray>";
                let b = a + x[a..].find(end).expect("줄 배치 끝") + end.len();
                assert!(!x[at..a].contains("</hp:p>"), "그 문단의 줄");
                x.replace_range(a..b, "");
            }
            return x.into_bytes();
        }
        let recs = parse_recs(&sec).expect("레코드");
        let wide = |t: &str| t.encode_utf16().flat_map(u16::to_le_bytes).collect::<Vec<u8>>();
        let (mut out, mut head, mut ours) = (Vec::new(), 0, false);
        for r in &recs {
            let raw = &sec[r.start..r.end];
            if r.tag == TAG_PARA_HEADER {
                (head, ours) = (out.len() + r.body - r.start, false);
            }
            ours |= which.iter().any(|&i| raw.windows(wide(&texts[i]).len()).any(|w| w == wide(&texts[i])));
            if r.tag == TAG_PARA_LINE_SEG && ours {
                out[head + 16..head + 18].fill(0);
                continue;
            }
            out.extend(raw);
        }
        out
    })
}

// ---- 시험 문서와 잠금 ----

#[test]
fn the_fixture_has_boxes_of_every_kind() {
    for (hwpx, differ) in KINDS {
        let mut e = open(&box_fixture(hwpx, differ));
        assert_eq!(texts(&e, BoxSpot::Plain), ["상자 첫째", "상자 둘째", "상자 셋째"]);
        assert_eq!(texts(&e, BoxSpot::GroupFirst), ["묶음 하나"]);
        assert_eq!(texts(&e, BoxSpot::GroupSecond), ["묶음 둘"]);
        assert_eq!(texts(&e, BoxSpot::WithTable)[0], "표 앞");
        assert_eq!(texts(&e, BoxSpot::TableCell(0)), ["왼칸"]);
        assert_eq!(texts(&e, BoxSpot::TableCell(1)), ["오른칸"]);
        assert_eq!(texts(&e, BoxSpot::Inline), ["줄 안 상자"]);
        assert_eq!(texts(&e, BoxSpot::Vertical), ["세로 글"]);
        assert_eq!(texts(&e, BoxSpot::InCell), ["칸 안 상자"]);
        assert_eq!(e.page_count(), 1);
        let host = &e.core_for_test().document().sections[0].paragraphs[0];
        let s = host.controls.iter().find_map(|c| if let Control::Shape(s) = c { Some(s) } else { None }).expect("도형");
        let caption = s.drawing().and_then(|d| d.caption.as_ref()).expect("캡션");
        assert_eq!(caption.paragraphs[0].text, "상자의 캡션", "hwpx={hwpx} differ={differ}");
        let base = e.ensure_base_for_test().expect("기준");
        for p in 0..5 {
            let lock = base.unit_lock(0, p);
            let inner = p == 0 && differ;
            assert_eq!(matches!(lock, UnitLock::Inner(_)), inner, "hwpx={hwpx} differ={differ} 문단 {p}");
            assert_eq!(matches!(lock, UnitLock::Open), !inner, "hwpx={hwpx} differ={differ} 문단 {p}");
        }
    }
}

// ---- 명령, 저장, 되돌리기 ----

struct Case {
    what: &'static str,
    cmds: Vec<EditCmd>,
    texts: Vec<&'static str>,
    caret: (u32, u32),
}

fn cases(e: &DocEngine) -> Vec<Case> {
    let p = |para, offset| at(e, BoxSpot::Plain, para, offset);
    let del = |a: (u32, u32), b: (u32, u32)| vec![EditCmd::DeleteRange { from: p(a.0, a.1), to: p(b.0, b.1) }];
    let (a, b, c) = ("상자 첫째", "상자 둘째", "상자 셋째");
    let case = |what, cmds, texts: &[&'static str], caret| Case { what, cmds, texts: texts.to_vec(), caret };
    let replace = |text: &str| vec![EditCmd::ReplaceRange { start: p(1, 3), end: p(1, 5), text: text.into(), expect: "둘째".into() }];
    vec![
        case("넣기", vec![insert(p(0, 2), "의 글\t")], &["상자의 글\t 첫째", b, c], (0, 6)),
        case("지우기", del((0, 1), (0, 3)), &["상첫째", b, c], (0, 1)),
        case("여러 문단 지우기", del((0, 2), (2, 2)), &["상자 셋째"], (0, 2)),
        case("모두 지우기", del((0, 0), (2, 5)), &[""], (0, 0)),
        case("바꾸기", replace("두 번째"), &[a, "상자 두 번째", c], (1, 7)),
        case("나누기", vec![EditCmd::SplitParagraph { at: p(1, 2) }], &[a, "상자", " 둘째", c], (2, 0)),
        case("끝에서 나누기", vec![EditCmd::SplitParagraph { at: p(2, 5) }], &[a, b, c, ""], (3, 0)),
        case("합치기", vec![EditCmd::JoinWithPrevious { at: p(2, 0) }], &[a, "상자 둘째상자 셋째"], (1, 5)),
        case(
            "여러 문단 붙여넣기",
            vec![
                insert(p(0, 5), "가"),
                EditCmd::SplitParagraph { at: p(0, 6) },
                insert(p(1, 0), "나"),
                EditCmd::SplitParagraph { at: p(1, 1) },
                insert(p(2, 0), "다"),
            ],
            &["상자 첫째가", "나", "다", b, c],
            (2, 1),
        ),
        case(
            "섞어 고치기",
            vec![
                EditCmd::JoinWithPrevious { at: p(1, 0) },
                EditCmd::SplitParagraph { at: p(0, 2) },
                insert(p(2, 5), "!"),
            ],
            &["상자", " 첫째상자 둘째", "상자 셋째!"],
            (2, 6),
        ),
    ]
}

/// 글이 바뀌고 저장본에 들어가며 도형의 나머지 바이트는 그대로다. 되돌리면 글·화면·저장본이 받은 것과 같고, 다시 하면 되돌리기 전과
/// 같다.
#[test]
fn text_commands_are_saved_and_undone() {
    for (hwpx, differ) in KINDS {
        let o = box_fixture(hwpx, differ);
        let first = laid(&mut open(&o));
        for case in cases(&open(&o)) {
            let what = format!("{} hwpx={hwpx} differ={differ}", case.what);
            let mut e = open(&o);
            let (walk, inside) = (text_walk(e.core_for_test()), box_walk(e.core_for_test()));
            let r = e.apply(&case.cmds, 0).expect(&what);
            assert_eq!(texts(&e, BoxSpot::Plain), case.texts, "{what}");
            assert_eq!(text_walk(e.core_for_test()), walk, "{what}: 본문");
            assert_eq!(r.caret.pos, at(&e, BoxSpot::Plain, case.caret.0, case.caret.1), "{what}");
            assert_eq!(r.caret.zone, Some(CaretZone::TextBox), "{what}");
            assert!(r.caret.rect.is_some(), "{what}: 커서 네모");

            let (out, shown) = (save(&mut e), screen(&mut e));
            assert_ne!(out, o, "{what}");
            assert_eq!(shape_bytes(&out, hwpx, 0), shape_bytes(&o, hwpx, 0), "{what}: 도형의 나머지");
            for p in 1..7 {
                assert_eq!(unit(&out, hwpx, p), unit(&o, hwpx, p), "{what}: 문단 {p}");
            }
            let mut re = open(&out);
            assert_eq!(texts(&re, BoxSpot::Plain), case.texts, "{what}: 저장본");
            assert_eq!(box_walk(re.core_for_test()), box_walk(e.core_for_test()), "{what}: 저장본");
            assert_eq!(laid(&mut re), shown, "{what}: 저장본의 화면");

            let back = undo(&mut e);
            assert_eq!(back.caret.zone, Some(CaretZone::TextBox), "{what}: 되돌린 커서");
            assert_eq!(box_walk(e.core_for_test()), inside, "{what}: 되돌리기");
            assert_eq!(screen(&mut e), first, "{what}: 되돌린 화면");
            assert_eq!(save(&mut e), o, "{what}: 되돌린 저장본");

            e.redo(0).expect("다시 하기").expect("다시 할 것");
            assert_eq!(texts(&e, BoxSpot::Plain), case.texts, "{what}: 다시 하기");
            assert_eq!((save(&mut e), screen(&mut e)), (out, shown), "{what}: 다시 한 저장본과 화면");
        }
    }
}

/// 묶음 안 글상자, 글자처럼 놓인 글상자, 글상자 안 표의 칸도 같은 길이다. 다른 글상자와 표의 틀은 그대로다.
#[test]
fn every_open_kind_is_saved_and_undone() {
    for hwpx in [false, true] {
        let o = box_fixture(hwpx, false);
        let first = laid(&mut open(&o));
        for spot in OPEN.into_iter().chain([BoxSpot::TableCell(0), BoxSpot::TableCell(1)]) {
            let what = format!("{spot:?} hwpx={hwpx}");
            let mut e = open(&o);
            let before = texts(&e, spot);
            let first_text = before[0].clone();
            let n = first_text.chars().count() as u32;
            let cmds = [insert(at(&e, spot, 0, n), "가나"), EditCmd::SplitParagraph { at: at(&e, spot, 0, 1) }, insert(at(&e, spot, 1, 0), "다")];
            let r = e.apply(&cmds, 0).expect(&what);
            assert_eq!(r.caret.zone, Some(CaretZone::TextBox), "{what}");
            let head: String = first_text.chars().take(1).collect();
            let tail: String = first_text.chars().skip(1).collect();
            let mut want = vec![head, format!("다{tail}가나")];
            want.extend(before[1..].iter().cloned());
            assert_eq!(texts(&e, spot), want, "{what}");
            let (out, shown) = (save(&mut e), screen(&mut e));
            let para = spot.find(e.core_for_test()).para as usize;
            assert_eq!(shape_bytes(&out, hwpx, para), shape_bytes(&o, hwpx, para), "{what}: 도형의 나머지");
            let mut re = open(&out);
            assert_eq!(texts(&re, spot), want, "{what}: 저장본");
            for other in OPEN.into_iter().filter(|x| *x != spot && !matches!(x, BoxSpot::WithTable)) {
                assert_eq!(texts(&re, other), texts(&open(&o), other), "{what}: {other:?}");
            }
            assert_eq!(laid(&mut re), shown, "{what}: 저장본의 화면");
            undo(&mut e);
            assert_eq!(screen(&mut e), first, "{what}: 되돌린 화면");
            assert_eq!(save(&mut e), o, "{what}: 되돌린 저장본");
        }
    }
}

/// 고친 화면은 저장본을 막 연 화면과 같다. rhwp가 스스로 잰 줄은 저장본에 없거나(hwpx와, hwpx에서 만들어 그 규칙을 지닌 hwp) 표지 없이
/// 남고(한/글이 쓴 hwp), 글상자와 그 안의 표는 그에 따라 다른 자리에 놓인다(`zone_edit::as_saved`).
#[test]
fn the_screen_after_an_edit_is_the_saved_one() {
    let (hwp, hwpx) = (box_fixture(false, false), box_fixture(true, false));
    let bare = unmarked(&hwpx, false);
    let from_hwpx = rhwp::DocumentCore::from_bytes(&bare).expect("열기").export_hwp_with_adapter_snapshot().expect("hwp로");
    assert!(open(&from_hwpx).core_for_test().document().hwpx_origin_keeps_source_lines(), "hwpx의 줄 규칙을 지닌 hwp");
    let docs = [
        ("rhwp가 쓴 hwp", hwp.clone()),
        ("한/글이 쓴 hwp", untagged(&hwp)),
        ("줄 배치 없는 hwp", lineless(&untagged(&hwp))),
        ("도형이 다르게 쓰이는 hwp", untagged(&box_fixture(false, true))),
        ("hwpx에서 만든 hwp", from_hwpx),
        ("hwp에서 만든 hwpx", hwpx.clone()),
        ("hwpx", unmarked(&hwpx, true)),
        ("줄 배치 없는 hwpx", bare),
    ];
    let bigger = |start: TextPos, end: TextPos| EditCmd::FormatChars {
        start,
        end,
        props: CharProps { size: Some(1800), ..Default::default() },
    };
    let narrow = |at: TextPos| EditCmd::FormatParas {
        start: at.clone(),
        end: at,
        props: ParaProps { margin_left: Some(20000), margin_right: Some(20000), ..Default::default() },
    };
    for (what, o) in docs {
        for spot in [BoxSpot::Plain, BoxSpot::GroupSecond, BoxSpot::WithTable, BoxSpot::InCell] {
            let head = at(&open(&o), spot, 0, 0);
            let all = texts(&open(&o), spot)[0].chars().count() as u32;
            let tail = TextPos { offset: 2, ..head.clone() };
            let acts = [
                ("글자", vec![insert(head.clone(), "가")]),
                ("긴 글", vec![insert(head.clone(), &"글상자를 채우는 글 ".repeat(12))]),
                ("나누기", vec![EditCmd::SplitParagraph { at: tail.clone() }]),
                ("모양", vec![bigger(head.clone(), tail.clone())]),
                // 글이 들 폭이 없으면 rhwp는 줄을 다시 재지 않고 옛 줄에 "글과 맞지 않음"만 적는다.
                ("폭이 없는 문단", vec![narrow(head.clone()), insert(head.clone(), "가")]),
                ("비우기", vec![EditCmd::DeleteRange { from: head.clone(), to: TextPos { offset: all, ..head.clone() } }]),
                ("빈 글상자에 쓰기", vec![insert(head.clone(), "나")]),
            ];
            let mut last = o.clone();
            for (act, cmds) in acts {
                let mut e = open(if act == "빈 글상자에 쓰기" { &last } else { &o });
                e.apply(&cmds, 0).unwrap_or_else(|x| panic!("{what} {spot:?} {act}: {x:?}"));
                last = save(&mut e);
                let mut re = open(&last);
                assert_eq!(lines(&e, spot), lines(&re, spot), "{what} {spot:?} {act}: 줄");
                assert!(screen(&mut e) == screen(&mut re), "{what} {spot:?} {act}: 화면");
            }
        }
    }
}

#[test]
fn shapes_of_letters_and_paragraphs() {
    for (hwpx, differ) in KINDS {
        let o = box_fixture(hwpx, differ);
        for spot in [BoxSpot::Plain, BoxSpot::GroupSecond, BoxSpot::TableCell(1), BoxSpot::InCell] {
            let what = format!("{spot:?} hwpx={hwpx} differ={differ}");
            let mut e = open(&o);
            let inside = box_walk(e.core_for_test());
            let bold = CharProps { bold: Some(true), ..CharProps::default() };
            let center = ParaProps { align: Some(Align::Center), ..ParaProps::default() };
            let cmds = [
                EditCmd::FormatChars { start: at(&e, spot, 0, 0), end: at(&e, spot, 0, 2), props: bold },
                EditCmd::FormatParas { start: at(&e, spot, 0, 0), end: at(&e, spot, 0, 0), props: center },
            ];
            e.apply(&cmds, 0).expect(&what);
            let state = e.format_state(&at(&e, spot, 0, 0), &at(&e, spot, 0, 2)).expect("모양 물음");
            assert_eq!(state.chars.bold, Some(true), "{what}");
            let now = box_walk(e.core_for_test());
            assert_ne!(now, inside, "{what}");
            let (out, shown) = (save(&mut e), screen(&mut e));
            let mut re = open(&out);
            assert_eq!(box_walk(re.core_for_test()), now, "{what}: 저장본");
            assert_eq!(laid(&mut re), shown, "{what}: 저장본의 화면");
            undo(&mut e);
            assert_eq!(box_walk(e.core_for_test()), inside, "{what}: 되돌리기");
            assert_eq!(save(&mut e), o, "{what}: 되돌린 저장본");
        }
    }
}

#[test]
fn closed_places_and_commands_are_refused_before_the_edit() {
    for hwpx in [false, true] {
        let o = box_fixture(hwpx, false);
        let mut e = open(&o);
        let pic = e.put_picture(png_bytes(4, 4)).expect("그림").name;
        let p = BoxSpot::Vertical.find(e.core_for_test());
        assert_eq!(code(e.apply(&[insert(p.clone(), "가")], 0)), ErrorCode::ZoneUnsupported);
        assert_eq!(e.caret_rect(&p).expect_err("커서").code, ErrorCode::BadPosition);
        let p = at(&e, BoxSpot::Plain, 0, 1);
        let none = TextPos { cell: vec![CellStep { cell: 1, ..p.cell[0] }], ..p.clone() };
        assert_eq!(code(e.apply(&[insert(none, "가")], 0)), ErrorCode::BadPosition, "없는 글상자");
        let out = TextPos { offset: 40, ..p.clone() };
        assert_eq!(code(e.apply(&[insert(out, "가")], 0)), ErrorCode::BadPosition, "글 밖");
        for (cmd, want) in [
            (EditCmd::PageBreak { at: p.clone(), on: true }, ErrorCode::NotEditable),
            (EditCmd::MakeNote { at: p.clone(), after: None }, ErrorCode::ZoneUnsupported),
            (EditCmd::MakeEndnote { at: p.clone(), after: None }, ErrorCode::ZoneUnsupported),
            // 글상자 안의 표와 그림은 글자처럼 놓은 것만이다(`box_inside.rs`).
            (EditCmd::InsertBox { at: p.clone(), width: 6_000, height: 6_000, placement: Placement::Inline }, ErrorCode::ZoneUnsupported),
            (EditCmd::InsertPicture { at: p.clone(), name: pic, width: None, height: None, placement: Placement::Wrap }, ErrorCode::ZoneUnsupported),
        ] {
            assert_eq!(code(e.apply(std::slice::from_ref(&cmd), 0)), want, "{cmd:?}");
        }
        // 표가 든 문단까지 걸친 지우기는 표를 함께 지우지 않고 거절한다.
        let (from, to) = (at(&e, BoxSpot::WithTable, 0, 0), at(&e, BoxSpot::WithTable, 2.min(texts(&e, BoxSpot::WithTable).len() as u32 - 1), 0));
        if to.cell[0].para > 1 {
            assert_eq!(code(e.apply(&[EditCmd::DeleteRange { from, to }], 0)), ErrorCode::ZoneUnsupported, "표 지우기");
        }
        assert_eq!(box_walk(e.core_for_test()), box_walk(open(&o).core_for_test()));
        assert_eq!(e.revision(), open(&o).revision());
    }
}

// ---- 커서 ----

/// 글상자의 모든 글자 자리에 네모가 있고, 그 네모를 누르면 같은 자리다.
#[test]
fn a_press_on_the_box_puts_the_caret_in_it() {
    for (hwpx, differ) in KINDS {
        let mut e = open(&box_fixture(hwpx, differ));
        for spot in OPEN.into_iter().chain([BoxSpot::TableCell(0), BoxSpot::TableCell(1)]) {
            for (p, text) in (0u32..).zip(texts(&e, spot)) {
                for o in 0..=text.chars().count() as u32 {
                    let what = format!("{spot:?} {p}:{o} hwpx={hwpx}");
                    let pos = at(&e, spot, p, o);
                    if spot == BoxSpot::WithTable && text.is_empty() {
                        continue;
                    }
                    let r = e.caret_rect(&pos).expect(&what).unwrap_or_else(|| panic!("{what}: 네모"));
                    let hit = e.hit(r.page, r.x + 0.01, r.y + r.height / 2.0).expect(&what).unwrap_or_else(|| panic!("{what}: 누르기"));
                    assert_eq!(hit.pos, pos, "{what}");
                    assert_eq!(hit.zone, Some(CaretZone::TextBox), "{what}");
                }
            }
        }
        // 본문의 글과 표의 칸은 그대로 본문과 칸이다. 세로쓰기 글상자(종이 왼쪽 위에서 44000, 36000)를 누르면 커서가 서지 않는다.
        let shown = e.caret_rect(&body(0, 0)).expect("본문").expect("네모");
        assert_eq!(e.hit(shown.page, shown.x, shown.y + 2.0).expect("누르기").expect("자리").zone, None);
        let px = |v: f32| v / 75.0;
        assert!(e.hit(0, px(47000.0), px(38000.0)).expect("누르기").is_none_or(|c| c.zone.is_none()), "세로쓰기");
    }
}

/// 머리말의 글상자는 본문의 것이 아니다. rhwp는 머리말에 글자처럼 놓인 글상자의 런에 본문과 같은 꼴의 (문단, 컨트롤)을 적으므로,
/// 머리말의 문단 3에 본문 문단 3의 것과 똑같은 글상자를 두고 본다.
#[test]
fn a_box_in_the_header_is_not_the_one_in_the_body() {
    for hwpx in [false, true] {
        let o = box_fixture(hwpx, false);
        let mut doc = rhwp::DocumentCore::from_bytes(&o).expect("열기");
        doc.create_header_footer_native(0, true, 0).expect("머리말");
        let sec = &mut doc.document_mut().sections[0];
        let (boxed, plain) = (sec.paragraphs[3].clone(), sec.paragraphs[6].clone());
        let head = sec.paragraphs[0].controls.iter_mut().find_map(|c| if let Control::Header(h) = c { Some(h) } else { None });
        head.expect("머리말").paragraphs = vec![plain.clone(), plain.clone(), plain, boxed];
        sec.raw_stream = None;
        let o = if hwpx { doc.export_hwpx_native() } else { doc.export_hwp_native() }.expect("내보내기");

        let mut e = open(&o);
        let pos = at(&e, BoxSpot::Inline, 0, 2);
        let r = e.caret_rect(&pos).expect("커서").expect("네모");
        let tree = e.core_for_test().build_page_render_tree(0).expect("그림 나무");
        let mut drawn = Vec::new();
        fn boxes(n: &rhwp::renderer::render_tree::RenderNode, out: &mut Vec<(f64, f64, f64, f64)>) {
            use rhwp::renderer::render_tree::RenderNodeType;
            let text = |n: &rhwp::renderer::render_tree::RenderNode| matches!(&n.node_type, RenderNodeType::TextRun(r) if r.text.contains("줄 안 상자"));
            if text(n) {
                out.push((n.bbox.x, n.bbox.y, n.bbox.width, n.bbox.height));
            }
            n.children.iter().for_each(|c| boxes(c, out));
        }
        boxes(&tree.root, &mut drawn);
        drawn.sort_by(|a, b| a.1.total_cmp(&b.1));
        let [head, body] = drawn[..] else { panic!("hwpx={hwpx}: 글상자 둘 {drawn:?}") };
        assert!((f64::from(r.y) - body.1).abs() < body.3, "hwpx={hwpx}: 본문 글상자의 커서 {r:?}, 본문 {body:?}, 머리말 {head:?}");
        let mut press = |b: (f64, f64, f64, f64)| e.hit(0, (b.0 + b.2 / 2.0) as f32, (b.1 + b.3 / 2.0) as f32).expect("누르기");
        assert_eq!(press(body).expect("본문 글상자").zone, Some(CaretZone::TextBox), "hwpx={hwpx}");
        assert!(press(head).is_none_or(|c| c.zone != Some(CaretZone::TextBox)), "hwpx={hwpx}: 머리말의 글상자");
    }
}

/// 바탕쪽의 도형과 머리말에 떠 있는 도형은 rhwp가 본문 구역 번호와 그 안의 문단 번호로 그린다. 같은 번호에 같은 글의 본문 글상자가
/// 있어도 그 그림을 본문의 것으로 읽지 않는다. 본문 글상자 위에 덮여 그려져도 같다.
#[test]
fn a_box_numbered_alike_in_the_master_page_or_header_is_not_the_one_in_the_body() {
    use rhwp::model::header_footer::MasterPage;
    use rhwp::renderer::render_tree::{BoundingBox, RenderNode, RenderNodeType};
    fn drawn(n: &RenderNode, apart: bool, out: &mut Vec<(bool, BoundingBox)>) {
        let apart = apart || matches!(n.node_type, RenderNodeType::MasterPage | RenderNodeType::Header);
        if matches!(&n.node_type, RenderNodeType::TextRun(r) if r.text.contains("묶음 하나")) {
            out.push((apart, n.bbox));
        }
        n.children.iter().for_each(|c| drawn(c, apart, out));
    }
    let within = |b: &BoundingBox, x: f32, y: f32| {
        (b.x - 2.0..=b.x + b.width + 2.0).contains(&f64::from(x)) && (b.y - 4.0..=b.y + b.height).contains(&f64::from(y))
    };
    for i in 0..8 {
        let (hwpx, master, over) = (i & 1 != 0, i & 2 != 0, i & 4 != 0);
        let what = format!("hwpx={hwpx} 바탕쪽={master} 덮음={over}");
        let mut doc = rhwp::DocumentCore::from_bytes(&box_fixture(hwpx, false)).expect("열기");
        if !master {
            doc.create_header_footer_native(0, true, 0).expect("머리말");
        }
        let sec = &mut doc.document_mut().sections[0];
        let mut twin = sec.paragraphs[1].clone();
        let Some(Control::Shape(s)) = twin.controls.first_mut() else { panic!("묶음") };
        let c = s.common_mut();
        // 본문의 묶음은 (10000, 26000)에 있다. 머리말의 도형은 종이가 아니라 머리말 틀의 왼쪽 위(8504, 5668)에서 잰다.
        (c.horizontal_offset, c.vertical_offset) = match (master, over) {
            (true, false) => (10000, 50000),
            (true, true) => (12500, 26700),
            (false, false) => (10000, 0),
            (false, true) => (12500 - 8504, 26700 - 5668),
        };
        let paras = vec![sec.paragraphs[6].clone(), twin];
        if master {
            let page = MasterPage { paragraphs: paras, text_width: 42000, text_height: 60000, page_front: over, ..Default::default() };
            sec.section_def.master_pages = vec![page.clone()];
            for c in sec.paragraphs.iter_mut().flat_map(|p| &mut p.controls) {
                if let Control::SectionDef(d) = c {
                    d.master_pages = vec![page.clone()];
                }
            }
        } else {
            let head = sec.paragraphs[0].controls.iter_mut().find_map(|c| if let Control::Header(h) = c { Some(h) } else { None });
            head.expect("머리말").paragraphs = paras;
        }
        sec.raw_stream = None;
        let o = if hwpx { doc.export_hwpx_native() } else { doc.export_hwp_native() }.expect("내보내기");

        let mut e = open(&o);
        let mut seen = Vec::new();
        drawn(&e.core_for_test().build_page_render_tree(0).expect("그림 나무").root, false, &mut seen);
        let one = |apart: bool| {
            let [(_, b)] = seen.iter().filter(|s| s.0 == apart).collect::<Vec<_>>()[..] else { panic!("{what}: {seen:?}") };
            *b
        };
        let (body, twin) = (one(false), one(true));
        let far = (twin.x - body.x).abs().max((twin.y - body.y).abs());
        assert_eq!(far > 100.0, !over, "{what}: 본문 {body:?}, 다른 것 {twin:?}");
        let pos = at(&e, BoxSpot::GroupFirst, 0, 2);
        let inside = |r: Option<bitgeul_core::protocol::CaretRect>, act: &str| {
            let r = r.unwrap_or_else(|| panic!("{what} {act}: 네모 없음"));
            assert!(within(&body, r.x, r.y), "{what} {act}: {r:?}, 본문 {body:?}, 다른 것 {twin:?}");
        };
        inside(e.caret_rect(&pos).expect("커서"), "커서");
        for m in [Motion::Right, Motion::Left, Motion::LineEnd, Motion::Down] {
            let to = e.move_caret(&pos, m, None).expect("이동");
            assert_eq!(to.zone, Some(CaretZone::TextBox), "{what} {m:?}");
            inside(to.rect, &format!("{m:?}"));
        }
        let marks = e.select(&at(&e, BoxSpot::GroupFirst, 0, 0), &at(&e, BoxSpot::GroupFirst, 0, 5)).expect("선택").rects;
        assert!(!marks.is_empty() && marks.iter().all(|r| within(&body, r.x, r.y) && within(&body, r.x + r.width, r.y)), "{what} 선택: {marks:?}");
        let mut press = |b: &BoundingBox| e.hit(0, (b.x + b.width / 2.0) as f32, (b.y + b.height / 2.0) as f32).expect("누르기");
        let c = press(&body).expect("본문 글상자");
        assert_eq!((c.zone, &c.pos.cell[..1]), (Some(CaretZone::TextBox), &pos.cell[..1]), "{what}: 본문 글상자 누르기");
        inside(c.rect, "누르기");
        let c = press(&twin);
        if over {
            inside(c.expect("덮인 본문 글상자").rect, "덮은 것 누르기");
        } else {
            assert!(c.as_ref().is_none_or(|c| c.zone != Some(CaretZone::TextBox)), "{what}: 다른 것 누르기 {c:?}");
        }
    }
}

/// 그림마다 그 위에 그려진 글상자의 네모가 실린다. 차례는 그린 SVG의 것과 같다. 상자 위에 그려진 그림에는 실리지 않는다.
#[test]
fn a_picture_tells_the_boxes_drawn_over_it() {
    use rhwp::model::shape::TextWrap::{InFrontOfText as Front, Square};
    use Placement::{Front as F, Wrap as W};
    for hwpx in [false, true] {
        // (그림의 배치, 그림의 어울림, 글상자의 어울림, 그림이 글상자보다 앞 차례인가, 글상자가 위에 보이는가)
        for (placement, pic_wrap, box_wrap, later, above) in [
            (F, Front, Front, false, true),
            (F, Front, Front, true, false),
            (W, Square, Front, true, true),
            (F, Front, Square, false, false),
            (W, Square, Square, false, true),
            (W, Square, Square, true, false),
        ] {
            let what = format!("hwpx={hwpx} 그림 {pic_wrap:?} 상자 {box_wrap:?} 그림이 뒤 차례={later}");
            let mut e = open(&box_fixture(hwpx, false));
            let name = e.put_picture(png_bytes(300, 120)).expect("그림").name;
            let word = insert(at(&e, BoxSpot::Plain, 0, 0), "꽃");
            e.apply(&[word], 0).expect("글 넣기");
            e.apply(&[EditCmd::InsertPicture { at: body(6, 0), name, width: None, height: None, placement }], 1).expect("그림 넣기");
            let control = BoxSpot::Plain.find(e.core_for_test()).cell[0].control as usize;
            let sec = &mut e.core_mut_for_test().document_mut().sections[0];
            let Control::Shape(s) = &mut sec.paragraphs[0].controls[control] else { panic!("글상자") };
            let c = s.common_mut();
            (c.text_wrap, c.z_order) = (box_wrap, 10);
            let mut there = c.clone();
            let pic = sec.paragraphs[6].controls.iter_mut().find_map(|c| if let Control::Picture(p) = c { Some(p) } else { None });
            let c = &mut pic.expect("그림").common;
            (there.width, there.height, there.attr) = (c.width, c.height, c.attr);
            (there.text_wrap, there.z_order) = (pic_wrap, if later { 11 } else { 9 });
            (there.horizontal_offset, there.vertical_offset) = (there.horizontal_offset - 1500, there.vertical_offset - 1500);
            (there.instance_id, there.description) = (c.instance_id, c.description.clone());
            *c = there;
            sec.raw_stream = None;
            let core = e.core_for_test();
            let o = if hwpx { core.export_hwpx_native() } else { core.export_hwp_native() }.expect("내보내기");

            let mut e = open(&o);
            let svg = e.render_svg(0).expect("그리기");
            assert_eq!(svg.find("<image") < svg.find('꽃'), above, "{what}: 그린 차례");
            let mut list = e.pictures(&[0]).expect("쪽 그림").pages.remove(0).pictures;
            list.retain(|i| !i.boxed); // 글상자도 이 목록에 실린다
            let [pic] = &list[..] else { panic!("{what}: 그림 {}개", list.len()) };
            let caret = e.caret_rect(&at(&e, BoxSpot::Plain, 0, 0)).expect("커서").expect("네모");
            if above {
                let [[x, y, w, h]] = pic.over[..] else { panic!("{what}: {:?}", pic.over) };
                assert!(x <= caret.x && caret.x <= x + w && y <= caret.y && caret.y + caret.height <= y + h, "{what}: {pic:?} {caret:?}");
                assert!(w < 300.0 && h < 150.0, "{what}: 글상자의 크기 {:?}", pic.over);
            } else {
                assert!(pic.over.is_empty(), "{what}: {:?}", pic.over);
            }
        }
    }
}

/// 표마다 그 위에 그려진 글상자의 네모가 실린다: 그 안을 누르면 글상자고, 밖이면 표다. 표 뒤에 그려진 상자와 표에서 떨어진 상자는 실리지
/// 않는다.
#[test]
fn a_table_tells_the_boxes_drawn_over_it() {
    use rhwp::model::shape::{HorzRelTo, TextWrap, VertRelTo};
    for (hwpx, wrap, meets) in [
        (false, TextWrap::InFrontOfText, true),
        (true, TextWrap::InFrontOfText, true),
        (false, TextWrap::BehindText, true),
        (true, TextWrap::BehindText, true),
        (false, TextWrap::InFrontOfText, false),
    ] {
        let what = format!("hwpx={hwpx} {wrap:?} 닿음={meets}");
        let table = |e: &mut DocEngine| {
            let mut pages = e.tables(&[0]).expect("쪽 표").pages;
            let i = pages[0].tables.iter().position(|t| t.at.para == 5).expect("본문 표");
            pages.remove(0).tables.remove(i)
        };
        let plain = table(&mut open(&box_fixture(hwpx, false)));
        let (left, top) = (plain.x + 60.0, plain.y - 10.0 + if meets { 0.0 } else { plain.h + 100.0 });
        let o = reshaped(hwpx, |doc, control| {
            let Control::Shape(s) = &mut doc.document_mut().sections[0].paragraphs[0].controls[control] else { unreachable!() };
            let c = s.common_mut();
            (c.vert_rel_to, c.horz_rel_to, c.text_wrap) = (VertRelTo::Paper, HorzRelTo::Paper, wrap);
            (c.horizontal_offset, c.vertical_offset) = ((left * 75.0) as i32 as u32, (top * 75.0) as i32 as u32);
        });
        let mut e = open(&o);
        let t = table(&mut e);
        let moved = t.over.iter().filter(|b| (b[0] - left).abs() < 5.0 && (b[1] - top).abs() < 5.0).count();
        assert_eq!(moved, usize::from(meets && wrap == TextWrap::InFrontOfText), "{what}: {:?}", t.over);
        let mut boxed = 0;
        for i in 1..12 {
            for j in 1..6 {
                let (x, y) = (t.x + t.w * i as f32 / 12.0, t.y + t.h * j as f32 / 6.0);
                let zone = e.hit(0, x, y).expect("누르기").expect("자리").zone;
                if t.over.iter().any(|[l, top, w, h]| *l <= x && x <= l + w && *top <= y && y <= top + h) {
                    boxed += 1;
                    assert_eq!(zone, Some(CaretZone::TextBox), "{what} ({x}, {y})");
                } else if wrap == TextWrap::InFrontOfText {
                    assert_eq!(zone, None, "{what} ({x}, {y})");
                }
            }
        }
        assert!(moved == 0 || (boxed > 0 && boxed < 55), "{what}: {boxed}");
    }
}

/// 문단에 붙은 글상자가 아래 문단의 글을 덮으면 눈에 보이는 것이 받는다: 글 앞이면 글상자, 글 뒤면 본문.
#[test]
fn a_press_goes_to_what_is_drawn_on_top() {
    use rhwp::model::shape::{HorzRelTo, TextWrap, VertRelTo};
    for (hwpx, wrap, zone) in [
        (false, TextWrap::InFrontOfText, Some(CaretZone::TextBox)),
        (true, TextWrap::InFrontOfText, Some(CaretZone::TextBox)),
        (false, TextWrap::BehindText, None),
        (true, TextWrap::BehindText, None),
    ] {
        let o = reshaped(hwpx, |doc, control| {
            let Control::Shape(s) = &mut doc.document_mut().sections[0].paragraphs[0].controls[control] else { unreachable!() };
            let c = s.common_mut();
            (c.vert_rel_to, c.horz_rel_to, c.text_wrap) = (VertRelTo::Para, HorzRelTo::Column, wrap);
            (c.horizontal_offset, c.vertical_offset) = (0, 1000);
        });
        let mut e = open(&o);
        let (under, boxed) = (e.caret_rect(&body(1, 1)).expect("커서"), e.caret_rect(&at(&e, BoxSpot::Plain, 0, 0)).expect("커서"));
        let (under, boxed) = (under.expect("본문 네모"), boxed.expect("글상자 네모"));
        assert!((boxed.y - 6.0..boxed.y + 110.0).contains(&under.y), "hwpx={hwpx} {wrap:?}: 글상자 {boxed:?}가 본문 {under:?}를 덮음");
        let hit = e.hit(0, under.x + 1.0, under.y + under.height / 2.0).expect("누르기").expect("자리");
        assert_eq!(hit.zone, zone, "hwpx={hwpx} {wrap:?}: {hit:?}");
    }
}

#[test]
fn moves_and_selections_stay_in_the_box() {
    for hwpx in [false, true] {
        let mut e = open(&box_fixture(hwpx, false));
        let p = |e: &DocEngine, para, offset| at(e, BoxSpot::Plain, para, offset);
        let go = |e: &mut DocEngine, from: TextPos, m: Motion| e.move_caret(&from, m, None).expect("이동");
        let steps = [
            ((0, 5), Motion::Right, (1, 0)),
            ((1, 0), Motion::Left, (0, 5)),
            ((0, 0), Motion::Left, (0, 0)),
            ((2, 5), Motion::Right, (2, 5)),
            ((1, 2), Motion::Up, (0, 2)),
            ((1, 2), Motion::Down, (2, 2)),
            ((0, 2), Motion::Up, (0, 2)),
            ((2, 2), Motion::Down, (2, 2)),
            ((1, 2), Motion::LineStart, (1, 0)),
            ((1, 2), Motion::LineEnd, (1, 5)),
            ((1, 2), Motion::DocStart, (0, 0)),
            ((1, 2), Motion::DocEnd, (2, 5)),
        ];
        for (from, m, to) in steps {
            let (from, to) = (p(&e, from.0, from.1), p(&e, to.0, to.1));
            let got = go(&mut e, from.clone(), m);
            assert_eq!(got.pos, to, "hwpx={hwpx} {from:?} {m:?}");
            assert_eq!(got.zone, Some(CaretZone::TextBox));
            assert_eq!(got.rect, e.caret_rect(&to).expect("커서"), "{m:?}");
        }
        // 본문의 아래 글쇠는 글상자로 새지 않는다.
        assert_eq!(go(&mut e, body(0, 1), Motion::Down).pos.cell, []);

        let sel = e.select(&p(&e, 0, 1), &p(&e, 2, 2)).expect("선택");
        assert_eq!((sel.zone, sel.rects.len()), (Some(CaretZone::TextBox), 3), "hwpx={hwpx}");
        assert_eq!(e.text(&p(&e, 0, 3), &p(&e, 1, 2)).expect("복사"), "첫째\n상자");
        // 다른 글상자나 본문으로는 이어지지 않는다.
        let other = at(&e, BoxSpot::GroupFirst, 0, 1);
        assert_eq!(e.select(&p(&e, 0, 1), &other).expect_err("다른 글상자").code, ErrorCode::BadPosition);
        assert_eq!(e.select(&p(&e, 0, 1), &body(3, 0)).expect_err("본문").code, ErrorCode::BadPosition);
        // 본문에서 보면 글상자는 그 도형이 달린 자리다(Esc로 나올 자리).
        let mark = e.select(&body(0, 0), &p(&e, 1, 2)).expect("달린 자리").focus;
        assert_eq!(mark, body(0, 5), "hwpx={hwpx}");
    }
}

/// 넘친 글은 그려지지 않으므로 커서 네모도 없다. 글은 그대로 들어 있고 저장된다.
#[test]
fn a_caret_below_the_box_has_no_rect() {
    for hwpx in [false, true] {
        let o = box_fixture(hwpx, false);
        let mut e = open(&o);
        let mut cmds = Vec::new();
        for i in 0..12 {
            cmds.push(EditCmd::SplitParagraph { at: at(&e, BoxSpot::GroupFirst, i, 0) });
        }
        let r = e.apply(&cmds, 0).expect("나누기");
        assert_eq!(r.caret.pos, at(&e, BoxSpot::GroupFirst, 12, 0));
        assert_eq!(r.caret.rect, None, "hwpx={hwpx}: 넘친 줄");
        assert!(e.caret_rect(&at(&e, BoxSpot::GroupFirst, 0, 0)).expect("커서").is_some(), "hwpx={hwpx}: 첫 줄");
        let mut re = open(&save(&mut e));
        assert_eq!(texts(&re, BoxSpot::GroupFirst).len(), 13);
        let shown = screen(&mut e);
        assert_eq!(laid(&mut re), shown, "hwpx={hwpx}");
        undo(&mut e);
        assert_eq!(save(&mut e), o);
    }
}

/// 줄 배치가 없는 문단이 섞인 글상자를 고쳐도 문단이 겹치지 않고, 저장본에 남는 줄의 자리도 그대로다. rhwp는 아래 문단의 자리를 다시 셀
/// 때 줄이 없는 문단을 높이 0으로 센다(`zone_edit::with_lines`). 화면만 보면 rhwp가 겹치지 않게 그려 주므로 줄의 자리를 함께 본다.
#[test]
fn paragraphs_do_not_pile_up_when_some_have_no_lines() {
    // 문단 0의 글상자에 그려진 글 줄의 위아래(위에서부터).
    let rows = |e: &mut DocEngine, what: &str| {
        let n = paras(e, BoxSpot::Plain).len() as u32;
        let rows: Vec<(f32, f32)> =
            (0..n).map(|i| e.caret_rect(&at(e, BoxSpot::Plain, i, 0)).expect(what).unwrap_or_else(|| panic!("{what}: 네모 {i}"))).map(|r| (r.y, r.height)).collect();
        assert!(rows.windows(2).all(|w| w[1].0 >= w[0].0 + w[0].1 * 0.9), "{what}: 겹침 {rows:?}");
    };
    for hwpx in [false, true] {
        for which in [vec![0], vec![1], vec![2], vec![0, 1], vec![1, 2]] {
            let whole = box_fixture(hwpx, false);
            let o = part_lineless(&if hwpx { unmarked(&whole, true) } else { untagged(&whole) }, hwpx, &which);
            rows(&mut open(&o), &format!("hwpx={hwpx} {which:?} 받은 문서"));
            let p = |para, offset| at(&open(&o), BoxSpot::Plain, para, offset);
            let acts = [
                ("첫 문단 글자", insert(p(0, 0), "가")),
                ("가운데 글자", insert(p(1, 1), "가")),
                ("끝 글자", insert(p(2, 5), "가")),
                ("나누기", EditCmd::SplitParagraph { at: p(0, 2) }),
                ("합치기", EditCmd::JoinWithPrevious { at: p(1, 0) }),
                ("지우기", EditCmd::DeleteRange { from: p(0, 2), to: p(1, 2) }),
                ("바꾸기", EditCmd::ReplaceRange { start: p(1, 0), end: p(1, 2), text: "바꾼".into(), expect: "상자".into() }),
                ("크게", EditCmd::FormatChars { start: p(0, 0), end: p(0, 5), props: CharProps { size: Some(1600), ..Default::default() } }),
            ];
            for (act, cmd) in acts {
                let what = format!("hwpx={hwpx} {which:?} {act}");
                let mut e = open(&o);
                let tops = |e: &DocEngine| lines(e, BoxSpot::Plain).iter().map(|l| l.first().map(|l| l.1)).collect::<Vec<_>>();
                let before = tops(&e);
                e.apply(std::slice::from_ref(&cmd), 0).unwrap_or_else(|x| panic!("{what}: {x:?}"));
                rows(&mut e, &what);
                let after = tops(&e);
                if matches!(cmd, EditCmd::InsertText { .. } | EditCmd::ReplaceRange { .. }) {
                    // 줄 수가 그대로인 고침: 남은 줄은 모두 제자리다.
                    for (i, (a, b)) in before.iter().zip(&after).enumerate() {
                        assert!(b.is_none_or(|b| b == [0, 1600, 3200][i]), "{what}: 문단 {i} 줄 {a:?} → {b:?}");
                    }
                }
                let mut re = open(&save(&mut e));
                rows(&mut re, &format!("{what} 저장본"));
                assert!(screen(&mut e) == screen(&mut re), "{what}: 화면");
                undo(&mut e);
                assert_eq!(save(&mut e), o, "{what}: 되돌린 저장본");
            }
        }
        // 고친 문단은 hwpx에서 줄이 비므로(`as_saved`), 잇달아 고치면 처음에는 줄이 다 있던 문서에서도 섞인다.
        let mut e = open(&box_fixture(hwpx, false));
        for para in [0, 1] {
            let cmd = insert(at(&e, BoxSpot::Plain, para, 0), "가");
            e.apply(&[cmd], u64::from(para)).expect("잇달아 고치기");
        }
        assert_eq!(lines(&e, BoxSpot::Plain)[2][0].1, 3200, "hwpx={hwpx}: 잇달아 고친 뒤 끝 문단의 줄");
    }
}

/// 문단 0의 글상자를 `f`로 바꾼 문서. rhwp가 스스로 잰 줄의 표지를 떼어 한/글이 쓴 것처럼 줄을 남긴다.
fn reshaped(hwpx: bool, f: impl FnOnce(&mut rhwp::DocumentCore, usize)) -> Vec<u8> {
    let mut doc = rhwp::DocumentCore::from_bytes(&box_fixture(hwpx, false)).expect("열기");
    let control = BoxSpot::Plain.find(&doc).cell[0].control as usize;
    f(&mut doc, control);
    let sec = &mut doc.document_mut().sections[0];
    sec.raw_stream = None;
    let Control::Shape(s) = &mut sec.paragraphs[0].controls[control] else { unreachable!() };
    for p in &mut s.drawing_mut().and_then(|d| d.text_box.as_mut()).expect("글상자").paragraphs {
        p.line_segs.iter_mut().for_each(|l| l.tag &= !(1 << 31));
    }
    let o = if hwpx { doc.export_hwpx_native() } else { doc.export_hwp_native() }.expect("내보내기");
    if hwpx { unmarked(&o, true) } else { untagged(&o) }
}

fn props(margin_left: Option<i32>, line_spacing: Option<u32>) -> ParaProps {
    ParaProps { margin_left, line_spacing: line_spacing.map(LineSpacing::Percent), ..Default::default() }
}

/// 그 글상자의 문단마다 첫 글자의 위 끝(화면에 없으면 None).
fn tops(e: &mut DocEngine) -> Vec<Option<f32>> {
    (0..paras(e, BoxSpot::Plain).len() as u32).map(|i| e.caret_rect(&at(e, BoxSpot::Plain, i, 0)).expect("커서").map(|r| r.y)).collect()
}

/// 줄 배치 없이 받은 글상자는 고친 뒤에도 줄 배치가 있는 같은 문서와 같은 자리에 놓인다. 고친 화면과 저장본만 견주면 둘이 똑같이
/// 밀리는 것을 놓친다: rhwp는 줄이 하나도 없어야 글상자의 글 높이를 흐름대로 세고, 하나라도 있으면 줄이 있는 마지막 문단까지만 센다.
#[test]
fn a_box_without_lines_is_laid_out_like_one_with_lines() {
    use rhwp::model::table::VerticalAlign;
    for (hwpx, align) in [(false, VerticalAlign::Center), (true, VerticalAlign::Center), (true, VerticalAlign::Bottom), (true, VerticalAlign::Top)] {
        let lined = reshaped(hwpx, |doc, control| {
            let end = doc.document().sections[0].paragraphs[0].controls.len();
            assert!(control < end);
            doc.split_paragraph_in_cell_by_path(0, 0, &[(control, 0, 2)], 5, None).expect("넷째 문단");
            doc.insert_text_in_cell_by_path(0, 0, &[(control, 0, 3)], 0, "상자 넷째").expect("넷째 글");
            // 셋째 문단은 줄 폭이 다르다.
            doc.apply_para_format_in_cell_native(0, 0, control, 0, 2, r#"{"marginLeft":2000}"#).expect("왼쪽 여백");
            let Control::Shape(s) = &mut doc.document_mut().sections[0].paragraphs[0].controls[control] else { unreachable!() };
            let b = s.drawing_mut().and_then(|d| d.text_box.as_mut()).expect("글상자");
            b.vertical_align = align;
            b.list_attr = (b.list_attr & !(3 << 5)) | ((align as u32) << 5);
        });
        let bare = if hwpx { lineless_hwpx(&lined) } else { lineless(&lined) };
        let (mut a, mut b) = (open(&lined), open(&bare));
        assert!(lines(&a, BoxSpot::Plain).iter().all(|l| !l.is_empty()), "hwpx={hwpx}: 줄이 있는 문서");
        assert!(lines(&b, BoxSpot::Plain).iter().all(Vec::is_empty), "hwpx={hwpx}: 줄이 없는 문서");
        let same = |a: &mut DocEngine, b: &mut DocEngine, what: &str| {
            let (x, y) = (tops(a), tops(b));
            let near = |(p, q): (&Option<f32>, &Option<f32>)| matches!((p, q), (Some(p), Some(q)) if (p - q).abs() < 0.7);
            assert!(x.len() == y.len() && x.iter().zip(&y).all(near), "{what}: 줄 있음 {x:?}, 줄 없음 {y:?}");
        };
        same(&mut a, &mut b, &format!("hwpx={hwpx} {align:?} 받은 문서"));
        let p = |para, offset| at(&open(&lined), BoxSpot::Plain, para, offset);
        let split = |para, offset| EditCmd::SplitParagraph { at: p(para, offset) };
        let acts: [(&str, Vec<EditCmd>); 8] = [
            ("글자 하나", vec![insert(p(0, 0), "가")]),
            ("가운데 글자", vec![insert(p(2, 1), "가")]),
            ("나누기", vec![split(1, 5)]),
            ("두 번 나누기", vec![split(0, 5), split(3, 5)]),
            ("합치기", vec![EditCmd::JoinWithPrevious { at: p(2, 0) }]),
            ("지우기", vec![EditCmd::DeleteRange { from: p(0, 2), to: p(2, 2) }]),
            ("크게", vec![EditCmd::FormatChars { start: p(1, 0), end: p(1, 5), props: CharProps { size: Some(1400), ..Default::default() } }]),
            ("여백", vec![EditCmd::FormatParas { start: p(1, 0), end: p(1, 0), props: props(Some(1500), None) }]),
        ];
        for (act, cmds) in acts {
            let what = format!("hwpx={hwpx} {align:?} {act}");
            let (mut a, mut b) = (open(&lined), open(&bare));
            for (i, cmd) in cmds.into_iter().enumerate() {
                a.apply(std::slice::from_ref(&cmd), i as u64).unwrap_or_else(|x| panic!("{what}: {x:?}"));
                b.apply(&[cmd], i as u64).unwrap_or_else(|x| panic!("{what}: {x:?}"));
            }
            same(&mut a, &mut b, &what);
            assert!(lines(&b, BoxSpot::Plain).iter().all(Vec::is_empty), "{what}: 줄 없이 받은 글상자에 줄이 남음");
            let (mut ra, mut rb) = (open(&save(&mut a)), open(&save(&mut b)));
            same(&mut ra, &mut rb, &format!("{what} 저장본"));
            same(&mut a, &mut ra, &format!("{what} 고친 것과 저장본"));
        }
    }
}

/// 줄 간격이 100%보다 좁은 글상자에서 문단의 줄 폭이 달라지면 rhwp는 거기부터를 이어진 다른 글상자의 글로 보고 그리지 않는다.
/// 그렇게 될 고침은 까닭을 말하고 거절한다. 문서는 그대로다.
#[test]
fn an_edit_that_hides_the_rest_of_a_tight_box_is_refused() {
    let tight = |hwpx, percents: [u32; 3], lefts: [u32; 3]| {
        reshaped(hwpx, |doc, control| {
            for (i, (percent, left)) in percents.into_iter().zip(lefts).enumerate() {
                let json = format!(r#"{{"lineSpacing":{percent},"lineSpacingType":"Percent","marginLeft":{left}}}"#);
                doc.apply_para_format_in_cell_native(0, 0, control, 0, i, &json).expect("문단 모양");
            }
        })
    };
    let left = |p: TextPos, v| EditCmd::FormatParas { start: p.clone(), end: p, props: props(Some(v), None) };
    for hwpx in [false, true] {
        let (even, wide) = (tight(hwpx, [60; 3], [0; 3]), tight(hwpx, [160; 3], [0; 3]));
        let p = |para, offset| at(&open(&even), BoxSpot::Plain, para, offset);
        assert_eq!(lines(&open(&even), BoxSpot::Plain).iter().map(|l| l[0].1).collect::<Vec<_>>(), [0, 600, 1200], "hwpx={hwpx}");
        // 폭이 서로 다른 문단. 줄 간격을 줄이거나, 폭이 다른 좁은 문단을 나누거나, 좁은 문단에 넉넉한 문단을 합쳐도 같은 일이 난다.
        let (uneven, last) = (tight(hwpx, [160; 3], [0, 2000, 0]), tight(hwpx, [60, 160, 160], [0, 0, 2000]));
        let mut e = open(&uneven);
        let narrow = |a: TextPos, b: TextPos| EditCmd::FormatParas { start: a, end: b, props: props(None, Some(60)) };
        e.apply(&[narrow(p(1, 0), p(1, 0))], 0).expect("가운데 문단만 좁게");
        let mixed = save(&mut e);
        let cases = [
            ("둘째 문단의 여백", &even, left(p(1, 0), 2000)),
            ("첫 문단의 여백", &even, left(p(0, 0), 2000)),
            ("줄 간격 줄이기", &uneven, narrow(p(0, 0), p(2, 0))),
            ("폭이 다른 좁은 문단 나누기", &mixed, EditCmd::SplitParagraph { at: p(1, 2) }),
            ("좁은 문단에 합치기", &last, EditCmd::JoinWithPrevious { at: p(1, 0) }),
            ("좁은 문단까지 지우기", &last, EditCmd::DeleteRange { from: p(0, 2), to: p(1, 2) }),
        ];
        for (what, o, cmd) in cases {
            let what = format!("hwpx={hwpx} {what}");
            let mut e = open(o);
            assert!(tops(&mut e).iter().all(Option::is_some), "{what}: 받은 문서");
            assert_eq!(code(e.apply(&[cmd], 0)), ErrorCode::BoxTooTight, "{what}");
            assert!(tops(&mut e).iter().all(Option::is_some), "{what}: 거절한 뒤");
            assert_eq!(save(&mut e), *o, "{what}: 거절한 뒤의 저장본");
        }
        // 모두 같은 폭으로 바꾸거나 줄 간격이 넉넉하면 받고, 모두 보인다.
        for (what, o, cmd) in [
            ("모두 같은 여백", &even, EditCmd::FormatParas { start: p(0, 0), end: p(2, 0), props: props(Some(2000), None) }),
            ("넉넉한 줄 간격", &wide, left(p(1, 0), 2000)),
            ("좁은 글상자에 글 넣기", &even, insert(p(1, 1), "가나")),
            ("좁은 글상자 나누기", &even, EditCmd::SplitParagraph { at: p(1, 2) }),
        ] {
            let mut e = open(o);
            e.apply(&[cmd], 0).unwrap_or_else(|x| panic!("hwpx={hwpx} {what}: {x:?}"));
            assert!(tops(&mut e).iter().all(Option::is_some), "hwpx={hwpx} {what}");
        }
    }
}

// ---- 조합, 찾기와 모두 바꾸기 ----

#[test]
fn composing_leaves_no_trace() {
    for hwpx in [false, true] {
        let o = box_fixture(hwpx, false);
        let mut e = open(&o);
        let first = laid(&mut open(&o));
        let p = at(&e, BoxSpot::Plain, 1, 2);
        for t in ["ㅎ", "하", "한"] {
            e.compose(&p, t).expect("조합");
            assert_eq!(texts(&e, BoxSpot::Plain)[1], format!("상자{t} 둘째"));
        }
        e.compose(&p, "").expect("조합 지우기");
        assert_eq!(texts(&e, BoxSpot::Plain)[1], "상자 둘째");
        assert_eq!(screen(&mut e), first, "hwpx={hwpx}");
        assert_eq!(save(&mut e), o);
        e.compose(&p, "한").expect("조합");
        e.apply(&[insert(p.clone(), "한")], 0).expect("넣기");
        assert_eq!(texts(&e, BoxSpot::Plain)[1], "상자한 둘째");
        let mut re = open(&save(&mut e));
        assert_eq!(laid(&mut re), screen(&mut e));
    }
}

#[test]
fn find_sees_the_boxes_and_replaces_all() {
    for (hwpx, differ) in KINDS {
        let o = box_fixture(hwpx, differ);
        let mut e = open(&o);
        // "상자"는 떠 있는 글상자에 셋, 글줄 안과 표 칸 안에 하나씩이다. 세로쓰기 글상자와 글상자의 캡션은 커서가 서지 않아 잠긴 곳이다.
        let r = e.find("상자").expect("찾기");
        let open_ones: Vec<_> = r.matches.iter().filter(|m| !m.locked).collect();
        let want: Vec<TextPos> = (0..3).map(|p| at(&e, BoxSpot::Plain, p, 0)).chain([at(&e, BoxSpot::Inline, 0, 4), at(&e, BoxSpot::InCell, 0, 4)]).collect();
        assert_eq!(open_ones.iter().map(|m| m.start.clone()).collect::<Vec<_>>(), want, "hwpx={hwpx}");
        assert!(open_ones.iter().all(|m| m.page == Some(0)), "hwpx={hwpx} differ={differ}");
        assert_eq!(r.matches.len(), 6, "hwpx={hwpx} differ={differ}");
        for q in ["세로", "캡션"] {
            assert_eq!(e.find(q).expect("찾기").matches.iter().map(|m| m.locked).collect::<Vec<_>>(), [true], "hwpx={hwpx} {q}");
        }
        assert_eq!(e.find("왼칸").expect("찾기").matches[0].start, at(&e, BoxSpot::TableCell(0), 0, 0).clone());
        let ranges: Vec<_> = open_ones.iter().map(|m| FindRange { start: m.start.clone(), end: m.end.clone() }).collect();
        let rects = e.find_rects(&ranges).expect("네모").rects;
        assert!(rects.iter().all(|r| r.len() == 1), "hwpx={hwpx}: {rects:?}");

        let cmds: Vec<EditCmd> = open_ones
            .iter()
            .rev()
            .map(|m| EditCmd::ReplaceRange { start: m.start.clone(), end: m.end.clone(), text: "네모".into(), expect: m.text.clone() })
            .collect();
        e.apply(&cmds, 0).expect("모두 바꾸기");
        assert_eq!(texts(&e, BoxSpot::Plain), ["네모 첫째", "네모 둘째", "네모 셋째"]);
        assert_eq!(texts(&e, BoxSpot::Inline), ["줄 안 네모"]);
        let mut re = open(&save(&mut e));
        assert_eq!(re.find("네모").expect("찾기").total, 5);
        undo(&mut e);
        assert_eq!(save(&mut e), o);
    }
}

// ---- 저장 규칙의 거절 ----

/// 도형이나 이웃 글상자, 목록 머리의 바이트가 하나라도 다르면 단위 검사가 막는다.
#[test]
fn a_changed_shape_is_caught_outside() {
    let outside = Err(VerifyFailure::Outside { section: 0, unit: 0 });
    // hwp: 도형의 머리(CTRL_HEADER 너비), SHAPE_COMPONENT(테두리 따위), 글상자 목록 머리의 여백.
    let mut e = open(&box_fixture(false, true));
    e.apply(&[insert(at(&e, BoxSpot::Plain, 0, 0), "가")], 0).expect("넣기");
    let (s, out) = snap(&mut e);
    assert_eq!(verify_units(&s.base, &out, &s.r1, &s.journal), Ok(()), "시험 준비");
    for (tag, add) in [(TAG_CTRL_HEADER, 16), (TAG_SHAPE_COMPONENT, 60), (TAG_LIST_HEADER, 8)] {
        let bad = with_section(&out, false, |mut sec| {
            let u = units(&parse_recs(&sec).expect("레코드"))[0];
            let in_shape = |sec: &[u8], from: usize| {
                let recs = parse_recs(sec).expect("레코드");
                recs.into_iter().find(|r| r.tag == tag && r.start >= from && r.end <= u.end).expect("레코드")
            };
            let gso = parse_recs(&sec).unwrap().into_iter().find(|r| r.tag == TAG_CTRL_HEADER && sec[r.body..].starts_with(b" osg")).expect("도형");
            let r = in_shape(&sec, gso.start);
            sec[r.body + add] ^= 1;
            sec
        });
        assert_ne!(bad, out);
        assert_eq!(verify_units(&s.base, &bad, &s.r1, &s.journal), outside, "태그 {tag}");
    }
    // hwpx: 도형의 속성(rhwp가 모르는 것도), 목록 머리의 속성.
    let mut e = open(&box_fixture(true, true));
    e.apply(&[insert(at(&e, BoxSpot::Plain, 0, 0), "가")], 0).expect("넣기");
    let (s, out) = snap(&mut e);
    assert_eq!(verify_units(&s.base, &out, &s.r1, &s.journal), Ok(()), "시험 준비");
    for (from, to) in [("keepMe=\"7\"", "keepMe=\"8\""), ("keepMe=\"7\" ", ""), ("<hp:subList ", "<hp:subList  ")] {
        let bad = with_section(&out, true, |x| {
            let x = String::from_utf8(x).expect("UTF-8");
            let at = x.find(from).expect("시험 준비");
            format!("{}{to}{}", &x[..at], &x[at + from.len()..]).into_bytes()
        });
        assert_eq!(verify_units(&s.base, &bad, &s.r1, &s.journal), outside, "{from} → {to}");
    }
}

/// 글을 고치는 동안 도형의 모형이 바뀌었으면(있을 수 없는 일) 병합이 받지 않는다. O = R0'인 단위(열림)에서는 R1을 통째로 받으므로
/// 안쪽만 열린 단위로 본다.
#[test]
fn a_shape_changed_in_the_model_is_refused() {
    for hwpx in [false, true] {
        let mut e = open(&box_fixture(hwpx, true));
        e.apply(&[insert(at(&e, BoxSpot::Plain, 0, 0), "가")], 0).expect("넣기");
        let Control::Shape(s) = &mut e.core_mut_for_test().document_mut().sections[0].paragraphs[0]
            .controls
            .iter_mut()
            .find(|c| matches!(c, Control::Shape(_)))
            .expect("도형")
        else {
            unreachable!()
        };
        let ShapeObject::Rectangle(r) = &mut **s else { panic!("사각형") };
        r.drawing.border_line.width += 11;
        let s = e.export_for_save().expect("내보내기");
        let got = merge(&s.base, &s.r1, &s.journal, &PreserveOptions::default()).map(|_| ());
        assert_eq!(got, Err(PreserveError::InnerConflict { section: 0, why: "자기 부분" }), "hwpx={hwpx}");
    }
}

/// 저장본의 글상자 글이 화면과 다르면 검증이 막는다. 본문 글만 보던 검사로는 지나갔을 것이다.
#[test]
fn a_saved_box_that_lost_its_text_is_caught() {
    for hwpx in [false, true] {
        let mut e = open(&box_fixture(hwpx, false));
        e.apply(&[insert(at(&e, BoxSpot::GroupSecond, 0, 0), "가")], 0).expect("넣기");
        let (s, out) = snap(&mut e);
        verify(&out, &s.r1, &s.text, &s.pictures, &s.shapes).expect("시험 준비");
        let bad = with_section(&out, hwpx, |sec| {
            let utf16 = |t: &str| -> Vec<u8> { t.encode_utf16().flat_map(u16::to_le_bytes).collect() };
            let (from, to) = if hwpx { ("가묶음 둘".as_bytes().to_vec(), "나묶음 둘".as_bytes().to_vec()) } else { (utf16("가묶음 둘"), utf16("나묶음 둘")) };
            let at = sec.windows(from.len()).position(|w| w == from).expect("글");
            [&sec[..at], &to, &sec[at + from.len()..]].concat()
        });
        let got = verify(&bad, &s.r1, &s.text, &s.pictures, &s.shapes).map(|_| ());
        assert!(matches!(got, Err(VerifyFailure::Boxes { .. })), "hwpx={hwpx}: {got:?}");
    }
}

// ---- 표 칸 안의 글상자 ----

/// 도형이 다르게 쓰여 안쪽만 열린 표에서도 칸 안 글상자의 글은 고쳐지고, 그 도형과 이웃 칸은 받은 바이트 그대로다.
#[test]
fn a_box_in_a_cell_is_edited_in_a_half_open_table() {
    for hwpx in [false, true] {
        let o = cell_box_fixture(hwpx);
        let mut e = open(&o);
        let base = e.ensure_base_for_test().expect("기준");
        assert!(matches!(base.unit_lock(0, 5), UnitLock::Inner(_)), "hwpx={hwpx}");
        let spot = BoxSpot::InCell;
        let cmds = [insert(at(&e, spot, 0, 3), "의"), EditCmd::SplitParagraph { at: at(&e, spot, 0, 2) }];
        let r = e.apply(&cmds, 0).expect("고치기");
        assert_eq!(r.caret.zone, Some(CaretZone::TextBox));
        assert_eq!(texts(&e, spot), ["칸 ", "안의 상자"]);
        let (s, out) = snap(&mut e);
        assert_eq!(verify_units(&s.base, &out, &s.r1, &s.journal), Ok(()), "hwpx={hwpx}");
        verify(&out, &s.r1, &s.text, &s.pictures, &s.shapes).expect("검증");
        assert_eq!(shape_bytes(&out, hwpx, 5), shape_bytes(&o, hwpx, 5), "hwpx={hwpx}: 도형의 나머지");
        for p in (0..7).filter(|p| *p != 5) {
            assert_eq!(unit(&out, hwpx, p), unit(&o, hwpx, p), "hwpx={hwpx}: 문단 {p}");
        }
        let mut re = open(&out);
        assert_eq!(texts(&re, spot), ["칸 ", "안의 상자"]);
        assert_eq!(laid(&mut re), screen(&mut e), "hwpx={hwpx}");

        // 도형의 바이트가 하나라도 다르면 단위 검사가 막는다.
        let bad = with_section(&out, hwpx, |mut sec| {
            if hwpx {
                let x = String::from_utf8(sec).expect("UTF-8");
                return x.replace("keepMe=\"7\"", "keepMe=\"8\"").into_bytes();
            }
            let r = parse_recs(&sec).expect("레코드").into_iter().rfind(|r| r.tag == TAG_SHAPE_COMPONENT).expect("도형");
            sec[r.body + 60] ^= 1;
            sec
        });
        assert_ne!(bad, out);
        assert_eq!(verify_units(&s.base, &bad, &s.r1, &s.journal), Err(VerifyFailure::Outside { section: 0, unit: 5 }), "hwpx={hwpx}");

        // 도형의 모형이 바뀌었으면 병합이 받지 않는다.
        let Control::Table(t) = e.core_mut_for_test().document_mut().sections[0].paragraphs[5].controls.first_mut().expect("표") else { panic!("표") };
        let boxed = t.cells[0].paragraphs[0].controls.iter_mut().find_map(|c| if let Control::Shape(s) = c { s.drawing_mut() } else { None });
        boxed.expect("칸 글상자").border_line.width += 11;
        let s = e.export_for_save().expect("내보내기");
        let got = merge(&s.base, &s.r1, &s.journal, &PreserveOptions::default()).map(|_| ());
        assert_eq!(got, Err(PreserveError::InnerConflict { section: 0, why: "자기 부분" }), "hwpx={hwpx}");
    }
}

/// 저장본의 칸 안 글상자 글이나 그 선이 화면과 다르면 검증이 막는다.
#[test]
fn a_saved_box_in_a_cell_that_changed_is_caught() {
    for hwpx in [false, true] {
        let mut e = open(&box_fixture(hwpx, false));
        e.apply(&[insert(at(&e, BoxSpot::InCell, 0, 0), "가")], 0).expect("넣기");
        let (s, out) = snap(&mut e);
        verify(&out, &s.r1, &s.text, &s.pictures, &s.shapes).expect("시험 준비");
        let utf16 = |t: &str| -> Vec<u8> { t.encode_utf16().flat_map(u16::to_le_bytes).collect() };
        let words = |t: &str| if hwpx { t.as_bytes().to_vec() } else { utf16(t) };
        let lost = with_section(&out, hwpx, |sec| {
            let (from, to) = (words("가칸 안"), words("나칸 안"));
            let at = sec.windows(from.len()).position(|w| w == from).expect("글");
            [&sec[..at], &to, &sec[at + from.len()..]].concat()
        });
        let line = with_section(&out, hwpx, |mut sec| {
            if hwpx {
                let mut x = String::from_utf8(sec).expect("UTF-8");
                let at = x.rfind("<hp:lineShape color=\"#000000\"").expect("선") + "<hp:lineShape color=\"".len();
                x.replace_range(at..at + 7, "#ff0000");
                return x.into_bytes();
            }
            // SHAPE_COMPONENT에서 선의 색은 그리기 정보의 처음이다(변환 행렬 둘 뒤).
            let r = parse_recs(&sec).expect("레코드").into_iter().rfind(|r| r.tag == TAG_SHAPE_COMPONENT).expect("도형");
            let line = [0u32.to_le_bytes(), 33u32.to_le_bytes()].concat();
            let at = r.body + sec[r.body..r.end].windows(8).rposition(|w| w == line).expect("선");
            sec[at] = 0xff;
            sec
        });
        for (what, bad) in [("글", lost), ("선", line)] {
            let got = verify(&bad, &s.r1, &s.text, &s.pictures, &s.shapes).map(|_| ());
            assert!(matches!(got, Err(VerifyFailure::Boxes { .. })), "hwpx={hwpx} {what}: {got:?}");
        }
    }
}
