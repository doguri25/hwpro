//! 머리말·꼬리말 안 표의 칸 글과 모양(`docs/dev/M5-글자리-넓히기.md` 14절).
//! `cargo test -p bitgeul-core --all-features --test zone_cell`
//!
//! 자리는 두 걸음이다: `[머리말 컨트롤, 표 컨트롤]`. 저장은 제품과 같은 길(내보내기 → 병합 → 단위 검사 → 검증)이고, 고치지 않은 칸은
//! 저장본에서도 받은 바이트 그대로인지 레코드(hwp)와 XML(hwpx)로 따로 본다.
#![cfg(feature = "testkit")]

use std::sync::Arc;

use bitgeul_core::engine::DocEngine;
use bitgeul_core::preserve::records::{cfb_streams, compressed, parse_recs, plain, TAG_LIST_HEADER};
use bitgeul_core::preserve::{merge, note_format_walk, note_walk, text_walk, verify, verify_units, PreserveOptions};
use bitgeul_core::protocol::{
    Align, CaretZone, CellStep, CharProps, EditCmd, EditResult, ErrorCode, MarginKind, Motion, ParaProps, PicRef, TextPos, ZoneField,
};
use bitgeul_core::testkit::{inner_first_para, lock_paras, margin_picture_fixture, margin_table_fixture};
use rhwp::model::control::Control;
use rhwp::model::paragraph::Paragraph;
use rhwp::model::table::Table;
use rhwp::DocumentCore;

const TAGS: &str = "/RhwpLineSegTags";

// ---- 시험 문서 ----

fn each_para(paras: &mut [Paragraph], f: &mut dyn FnMut(&mut Paragraph)) {
    for p in paras {
        f(p);
        for c in &mut p.controls {
            if let Control::Table(t) = c {
                t.cells.iter_mut().for_each(|cell| each_para(&mut cell.paragraphs, f));
            }
        }
    }
}

/// `margin_table_fixture`를 한/글이 쓴 문서처럼 만든 것: 머리말·꼬리말(칸까지)의 줄 높이가 rhwp의 계산과 다르고 rhwp의 표지가 없다.
fn fixture(hwpx: bool) -> Vec<u8> {
    let mut core = DocumentCore::from_bytes(&margin_table_fixture(hwpx)).expect("열기");
    for sec in &mut core.document_mut().sections {
        sec.raw_stream = None;
        for c in sec.paragraphs.iter_mut().flat_map(|p| &mut p.controls) {
            let paras = match c {
                Control::Header(h) => &mut h.paragraphs,
                Control::Footer(f) => &mut f.paragraphs,
                _ => continue,
            };
            each_para(paras, &mut |p| {
                for l in &mut p.line_segs {
                    l.line_spacing += 40;
                    l.tag &= !(1u32 << 31);
                }
            });
        }
    }
    core.document_mut().extra_streams.retain(|(n, _)| n != TAGS);
    if hwpx {
        return core.export_hwpx_native().expect("hwpx 내보내기");
    }
    let mut c = cfb::CompoundFile::open(std::io::Cursor::new(core.export_hwp_native().expect("hwp 내보내기"))).expect("CFB");
    if c.is_stream(TAGS) {
        c.remove_stream(TAGS).expect("표지 빼기");
    }
    c.flush().expect("CFB 쓰기");
    c.into_inner().into_inner()
}

// ---- 도우미 ----

fn open(o: &[u8]) -> DocEngine {
    DocEngine::open(o).expect("열기")
}

fn inner(c: &Control, header: bool) -> Option<&[Paragraph]> {
    match (c, header) {
        (Control::Header(h), true) => Some(&h.paragraphs),
        (Control::Footer(f), false) => Some(&f.paragraphs),
        _ => None,
    }
}

/// 머리말(꼬리말) 컨트롤과 그 안의 표 문단, 표 컨트롤의 순번.
fn table_at(core: &DocumentCore, header: bool) -> (u32, u32, u32) {
    let paras = &core.document().sections[0].paragraphs[0];
    let (c, inside) = paras.controls.iter().enumerate().find_map(|(c, x)| inner(x, header).map(|p| (c, p))).expect("머리말·꼬리말");
    let found = inside.iter().enumerate().find_map(|(p, x)| x.controls.iter().position(|c| matches!(c, Control::Table(_))).map(|t| (p, t)));
    let (p, t) = found.expect("안의 표");
    (c as u32, p as u32, t as u32)
}

fn table(core: &DocumentCore, header: bool) -> &Table {
    let (c, p, t) = table_at(core, header);
    let paras = inner(&core.document().sections[0].paragraphs[0].controls[c as usize], header).expect("머리말·꼬리말");
    let Control::Table(t) = &paras[p as usize].controls[t as usize] else { panic!("표") };
    t
}

/// 머리말(꼬리말) 안 표의 칸 `cell`, 칸 문단 `para`, 글자 `offset`.
fn at(e: &DocEngine, header: bool, cell: u32, para: u32, offset: u32) -> TextPos {
    let (c, p, t) = table_at(e.core_for_test(), header);
    let cell = vec![CellStep { control: c, cell: 0, para: p }, CellStep { control: t, cell, para }];
    TextPos { section: 0, para: 0, offset, cell }
}

fn insert(at: TextPos, text: &str) -> EditCmd {
    EditCmd::InsertText { at, text: text.into() }
}

/// 칸마다의 문단 글.
fn cells(e: &DocEngine, header: bool) -> Vec<Vec<String>> {
    table(e.core_for_test(), header).cells.iter().map(|c| c.paragraphs.iter().map(|p| p.text.clone()).collect()).collect()
}

fn save(e: &mut DocEngine) -> Vec<u8> {
    let snap = e.export_for_save().expect("내보내기");
    let (out, _) = merge(&snap.base, &snap.r1, &snap.journal, &PreserveOptions::default()).expect("병합");
    verify_units(&snap.base, &out, &snap.r1, &snap.journal).expect("단위 검사");
    verify(&out, &snap.r1, &snap.text, &snap.pictures, &snap.shapes).expect("검증");
    out
}

/// 쪽마다의 그림(잘라내기 이름의 번호는 뺀다: `tests/zone_edit.rs`).
fn screen(e: &mut DocEngine) -> Vec<String> {
    let plain = |svg: Arc<str>| {
        let mut parts = svg.split("body-clip-");
        let first = parts.next().unwrap_or_default().to_string();
        parts.fold(first, |all, x| all + "body-clip-" + x.trim_start_matches(|c: char| c.is_ascii_digit()))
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

fn walks(e: &DocEngine) -> (Vec<String>, Vec<String>) {
    (text_walk(e.core_for_test()), note_walk(e.core_for_test()))
}

fn code(r: Result<EditResult, bitgeul_core::engine::EngineError>) -> ErrorCode {
    r.expect_err("막음").code
}

/// 저장본에서 머리말과 꼬리말 안 표 칸마다의 바이트(칸 머리와 칸 문단 전부, 줄 배치까지). 머리말 여섯 칸, 꼬리말 여섯 칸.
fn cell_bytes(file: &[u8], hwpx: bool) -> Vec<Vec<u8>> {
    if hwpx {
        let mut zip = zip::ZipArchive::new(std::io::Cursor::new(file)).expect("zip");
        let mut xml = String::new();
        std::io::Read::read_to_string(&mut zip.by_name("Contents/section0.xml").expect("구역"), &mut xml).expect("읽기");
        let mut out = Vec::new();
        for tag in ["hp:header", "hp:footer"] {
            let (from, to) = (xml.find(&format!("<{tag} ")).expect(tag), xml.find(&format!("</{tag}>")).expect(tag));
            let part = &xml[from..to];
            out.extend(part.split("<hp:tc ").skip(1).map(|x| x.as_bytes()[..x.find("</hp:tc>").expect("칸 끝")].to_vec()));
        }
        return out;
    }
    let s = cfb_streams(file).expect("CFB");
    let b = plain(&s, "/BodyText/Section0", compressed(&s).expect("압축")).expect("구역");
    let recs = parse_recs(&b).expect("레코드");
    let mut out: Vec<Vec<u8>> = Vec::new();
    // 머리말 컨트롤은 level 1, 그 문단 2, 표 컨트롤 3, 칸 목록 머리 4.
    let mut on = false;
    for r in &recs {
        let v = &b[r.body..r.end];
        match r.level {
            0 => on = false,
            1 => on = v.starts_with(b"daeh") || v.starts_with(b"toof"),
            _ => {}
        }
        if on && r.level == 4 && r.tag == TAG_LIST_HEADER {
            out.push(Vec::new());
        }
        if on && r.level >= 4 && r.tag != rhwp_table_tag() {
            out.last_mut().expect("칸").extend_from_slice(&b[r.start..r.end]);
        }
    }
    out
}

/// 표 속성 레코드(`HWPTAG_TABLE`). 칸 앞에 하나 있다.
fn rhwp_table_tag() -> u16 {
    0x10 + 61
}

/// 고친 칸 `at`(머리말 0~5, 꼬리말 6~11) 말고는 저장본의 칸이 받은 것과 바이트까지 같다.
fn others_untouched(o: &[u8], x: &[u8], hwpx: bool, touched: usize, what: &str) {
    let (a, b) = (cell_bytes(o, hwpx), cell_bytes(x, hwpx));
    assert_eq!((a.len(), b.len()), (12, 12), "{what}: 칸 수");
    for (i, (p, q)) in a.iter().zip(&b).enumerate() {
        if (p == q) == (i == touched) {
            let show = |v: &[u8]| if hwpx { String::from_utf8_lossy(v).into_owned() } else { format!("{v:?}") };
            panic!("{what}: 칸 {i}\n받은 것 {}\n저장본 {}", show(p), show(q));
        }
    }
}

// ---- 글 ----

struct Case {
    what: &'static str,
    cmds: Vec<EditCmd>,
    /// 칸 3의 문단들.
    texts: Vec<&'static str>,
    caret: (u32, u32),
}

/// 머리말 표의 칸 3("머10", "둘째 줄")에 하는 일들.
fn cases(e: &DocEngine) -> Vec<Case> {
    let p = |para, offset| at(e, true, 3, para, offset);
    let del = |a: (u32, u32), b: (u32, u32)| vec![EditCmd::DeleteRange { from: p(a.0, a.1), to: p(b.0, b.1) }];
    let case = |what, cmds, texts: &[&'static str], caret| Case { what, cmds, texts: texts.to_vec(), caret };
    vec![
        case("넣기", vec![insert(p(0, 1), "리말\t")], &["머리말\t10", "둘째 줄"], (0, 4)),
        case("지우기", del((1, 0), (1, 3)), &["머10", "줄"], (1, 0)),
        case("여러 문단 지우기", del((0, 1), (1, 3)), &["머줄"], (0, 1)),
        case("모두 지우기", del((0, 0), (1, 4)), &[""], (0, 0)),
        case(
            "바꾸기",
            vec![EditCmd::ReplaceRange { start: p(1, 0), end: p(1, 2), text: "두 번째".into(), expect: "둘째".into() }],
            &["머10", "두 번째 줄"],
            (1, 4),
        ),
        case("나누기", vec![EditCmd::SplitParagraph { at: p(0, 1) }], &["머", "10", "둘째 줄"], (1, 0)),
        case("합치기", vec![EditCmd::JoinWithPrevious { at: p(1, 0) }], &["머10둘째 줄"], (0, 3)),
        case(
            "여러 줄이 되게 넣기",
            vec![insert(p(0, 0), "가나다라마바사아자차카타파하 가나다라마바사아자차카타파하 ")],
            &["가나다라마바사아자차카타파하 가나다라마바사아자차카타파하 머10", "둘째 줄"],
            (0, 30),
        ),
    ]
}

/// 글이 바뀌고 저장본에 들어간다. 다른 칸은 바이트 그대로고, 막 연 저장본의 화면이 고친 화면과 같다. 되돌리면 받은 파일이다. 실제
/// 문서처럼 구역 첫 문단이 안쪽만 열린 문서다. 통째로 열린 문단은 rhwp가 쓴 것을 단위째 받으므로 문단 `id`가 달라질 수 있다.
#[test]
fn text_commands_are_saved_and_undone() {
    for hwpx in [false, true] {
        let o = inner_first_para(fixture(hwpx), hwpx);
        let first = laid(&mut open(&o));
        let foot = cells(&open(&o), false);
        for case in cases(&open(&o)) {
            let what = format!("{} hwpx={hwpx}", case.what);
            let mut e = open(&o);
            let walk = walks(&e);
            let r = e.apply(&case.cmds, 0).expect(&what);
            let mut want = cells(&open(&o), true);
            want[3] = case.texts.iter().map(|t| t.to_string()).collect();
            assert_eq!((cells(&e, true), cells(&e, false)), (want.clone(), foot.clone()), "{what}");
            assert_eq!(walks(&e).0, walk.0, "{what}: 본문");
            assert_eq!((r.caret.pos, r.caret.zone), (at(&e, true, 3, case.caret.0, case.caret.1), Some(CaretZone::Header)), "{what}");

            let (out, shown) = (save(&mut e), screen(&mut e));
            others_untouched(&o, &out, hwpx, 3, &what);
            let mut re = open(&out);
            assert_eq!(cells(&re, true), want, "{what}: 저장본");
            assert_eq!(walks(&re), walks(&e), "{what}: 저장본");
            assert_eq!(laid(&mut re), shown, "{what}: 저장본의 화면");

            let back = undo(&mut e);
            assert_eq!(back.caret.zone, Some(CaretZone::Header), "{what}: 되돌린 커서");
            assert_eq!(walks(&e), walk, "{what}: 되돌리기");
            assert_eq!(screen(&mut e), first, "{what}: 되돌린 화면");
            assert_eq!(save(&mut e), o, "{what}: 되돌린 저장본");

            e.redo(0).expect("다시 하기").expect("다시 할 것");
            assert_eq!((save(&mut e), screen(&mut e)), (out, shown), "{what}: 다시 한 저장본과 화면");
            undo(&mut e);
            assert_eq!(save(&mut e), o, "{what}: 두 번째로 되돌린 저장본");
        }
    }
}

/// 저장본의 머리말 안 그림들(hwpx).
fn pictures(file: &[u8]) -> Vec<String> {
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(file)).expect("zip");
    let mut xml = String::new();
    std::io::Read::read_to_string(&mut zip.by_name("Contents/section0.xml").expect("구역"), &mut xml).expect("읽기");
    let head = &xml[..xml.find("</hp:header>").expect("머리말")];
    head.split("<hp:pic ").skip(1).map(|x| x[..x.find("</hp:pic>").expect("그림 끝")].to_string()).collect()
}

/// 그림이 든 머리말(rhwp가 `pic`의 자식 차례를 바꿔 쓴다): 머리말 글과 칸 글을 고쳐도 그림은 받은 바이트 그대로다. 그림이 든 문단을
/// 나누거나 그 앞에 글을 넣어도 같고, 그림을 지우는 것은 고치기 전에 막힌다.
#[test]
fn pictures_in_a_header_stay_the_original() {
    let o = inner_first_para(margin_picture_fixture(), true);
    let r0 = DocumentCore::from_bytes(&o).expect("열기").export_hwpx_native().expect("내보내기");
    let was = pictures(&o);
    assert_eq!(was.len(), 2);
    assert!(was.iter().zip(&pictures(&r0)).all(|(a, b)| a != b), "rhwp가 쓴 차례와 다른 그림");
    let e = open(&o);
    let cell = |c, offset| at(&e, true, c, 0, offset);
    let own = |para, offset| TextPos { offset, cell: vec![CellStep { para, ..cell(0, 0).cell[0] }], ..cell(0, 0) };
    for (what, cmds) in [
        ("다른 칸 글", vec![insert(cell(3, 1), "가나")]),
        ("그림이 든 칸의 글", vec![insert(cell(2, 1), "가나")]),
        ("그림이 든 칸의 글 모두 지우기", vec![EditCmd::DeleteRange { from: cell(2, 0), to: cell(2, 3) }]),
        ("그림이 든 칸 나누기", vec![EditCmd::SplitParagraph { at: cell(2, 1) }]),
        ("그림이 든 문단 앞에서 나누고 글 넣기", vec![EditCmd::SplitParagraph { at: cell(2, 0) }, insert(cell(2, 0), "가")]),
        ("머리말 글", vec![insert(own(0, 1), "가나")]),
        ("머리말 문단 나누기", vec![EditCmd::SplitParagraph { at: own(0, 2) }]),
    ] {
        let mut e = open(&o);
        let first = laid(&mut open(&o));
        e.apply(&cmds, 0).expect(what);
        let (out, shown) = (save(&mut e), screen(&mut e));
        assert_ne!(out, o, "{what}");
        assert_eq!(pictures(&out), was, "{what}");
        let mut re = open(&out);
        assert_eq!((cells(&re, true), walks(&re)), (cells(&e, true), walks(&e)), "{what}: 저장본");
        assert_eq!(laid(&mut re), shown, "{what}: 저장본의 화면");
        undo(&mut e);
        assert_eq!((screen(&mut e), save(&mut e)), (first, o.clone()), "{what}: 되돌리기");
    }
    // 그림의 뒤까지 지우는 범위는 막는다.
    let mut e2 = open(&o);
    assert_eq!(code(e2.apply(&[EditCmd::DeleteRange { from: own(0, 1), to: own(1, 0) }], 0)), ErrorCode::ZoneUnsupported);
    assert_eq!(save(&mut e2), o);
}

// ---- 커서 ----

/// 모든 칸의 모든 글자 자리에 커서가 서고, 그 네모를 누르면 그 자리로 돌아온다. 이동과 선택은 칸을 넘지 않는다.
#[test]
fn carets_stand_in_every_cell() {
    for hwpx in [false, true] {
        for (header, which) in [(true, MarginKind::Header), (false, MarginKind::Footer)] {
            let mut e = open(&fixture(hwpx));
            let what = format!("hwpx={hwpx} {which:?}");
            // 줄이 넘어가는 칸과 빈 칸도 본다.
            let long = "가나다라마바사아자차카타파하 가나다라마바사아자차카타파하 ";
            let (from, to) = (at(&e, header, 2, 0, 0), at(&e, header, 2, 0, 3));
            e.apply(&[insert(at(&e, header, 0, 0, 0), long), EditCmd::DeleteRange { from, to }], 0).expect(&what);
            let all = cells(&e, header);
            for (cell, paras) in all.iter().enumerate() {
                let p = |para: usize, offset: u32| at(&e, header, cell as u32, para as u32, offset);
                let ends = (p(0, 0), p(paras.len() - 1, paras.last().unwrap().chars().count() as u32));
                let spots: Vec<TextPos> =
                    paras.iter().enumerate().flat_map(|(i, t)| (0..=t.chars().count() as u32).map(move |o| (i, o))).map(|(i, o)| p(i, o)).collect();
                for (k, pos) in spots.iter().enumerate() {
                    let what = format!("{what} {pos:?}");
                    let r = e.caret_rect(pos).expect(&what).expect(&what);
                    let z = e.zone_info(0, which, Some((r.x, r.y + r.height / 2.0))).expect(&what);
                    assert!(!z.locked, "{what}");
                    let c = z.caret.expect(&what);
                    assert_eq!(c.zone, Some(if header { CaretZone::Header } else { CaretZone::Footer }), "{what}");
                    // 필드는 글자 하나로 여러 글자를 보이므로 네모의 자리로 견준다.
                    let near = c.rect.expect(&what);
                    assert_eq!((c.pos.cell.len(), &c.pos.cell[1].cell), (2, &pos.cell[1].cell), "{what}");
                    assert!((near.x - r.x).abs() < 0.5, "{what}: {near:?} {r:?}");
                    let mut go = |m| e.move_caret(pos, m, None).expect(&what).pos;
                    let next = spots.get(k + 1).unwrap_or(pos);
                    let prev = k.checked_sub(1).map_or(pos, |k| &spots[k]);
                    assert_eq!((&go(Motion::Right), &go(Motion::Left)), (next, prev), "{what}");
                    // 이동마다 쪽 그림을 다시 지어 느리므로 나머지는 칸의 처음과 끝에서만 본다.
                    if k == 0 || k + 1 == spots.len() {
                        assert_eq!((go(Motion::DocStart), go(Motion::DocEnd)), ends, "{what}");
                        for m in [Motion::Up, Motion::Down, Motion::LineStart, Motion::LineEnd, Motion::WordLeft, Motion::WordRight] {
                            assert_eq!(go(m).cell[1].cell, cell as u32, "{what} {m:?}");
                        }
                    }
                }
                let s = e.select(&ends.0, &ends.1).expect(&what);
                assert_eq!((s.rects.is_empty(), s.zone.is_some()), (ends.0 == ends.1, true), "{what} 칸 {cell}");
            }
            // 여러 줄인 칸에서 아래로 가면 같은 칸의 다음 줄이다.
            let top = at(&e, header, 0, 0, 1);
            let down = e.move_caret(&top, Motion::Down, None).expect(&what);
            assert!(down.pos.offset > 1 && down.pos.cell == top.cell, "{what}: {down:?}");
            // 다른 칸이나 머리말 글까지 고르면 처음 칸의 끝(앞쪽이면 처음)에서 멈춘다. 머리말 글에서 칸까지 고르면 표가 놓인 자리까지다.
            // 본문으로는 이어지지 않는다.
            let p = |cell: u32, para: usize, offset: usize| at(&e, header, cell, para as u32, offset as u32);
            let end = p(0, all[0].len() - 1, all[0].last().unwrap().chars().count());
            let own = TextPos { offset: 0, cell: vec![top.cell[0]], ..top.clone() };
            let body = TextPos { offset: 0, cell: vec![], ..top.clone() };
            let cases = [
                (top.clone(), p(1, 0, 0), Ok(end)),
                (p(1, 0, 1), top.clone(), Ok(p(1, 0, 0))),
                (top.clone(), body, Err(ErrorCode::BadPosition)),
                (top.clone(), p(99, 0, 0), Err(ErrorCode::BadPosition)),
            ];
            for (a, f, want) in cases {
                assert_eq!(e.select(&a, &f).map(|s| s.focus).map_err(|e| e.code), want, "{what} {a:?} {f:?}");
            }
            assert_eq!(e.select(&own, &top).expect(&what).focus.cell, own.cell, "{what}");
        }
    }
}

/// 여러 쪽에 그려지는 머리말의 칸: 들어온 쪽의 네모를 준다. 그 쪽 밖의 글은 전과 같이 머리말 글로 간다.
#[test]
fn a_cell_is_drawn_on_the_page_it_was_entered_on() {
    for hwpx in [false, true] {
        let mut core = DocumentCore::from_bytes(&fixture(hwpx)).expect("열기");
        for _ in 0..60 {
            core.split_paragraph_native(0, 0, 0, None).expect("문단 나누기");
        }
        let o = if hwpx { core.export_hwpx_native() } else { core.export_hwp_native() }.expect("내보내기");
        let mut e = open(&o);
        assert!(e.page_count() >= 2, "hwpx={hwpx}: {}", e.page_count());
        let pos = at(&e, true, 4, 0, 1);
        let first = e.caret_rect(&pos).expect("커서").expect("네모");
        assert_eq!(first.page, 0, "hwpx={hwpx}");
        let z = e.zone_info(1, MarginKind::Header, Some((first.x, first.y + first.height / 2.0))).expect("누르기");
        assert_eq!(z.caret.expect("자리").pos, pos, "hwpx={hwpx}");
        let second = e.caret_rect(&pos).expect("커서").expect("네모");
        assert_eq!((second.page, second.x, second.y), (1, first.x, first.y), "hwpx={hwpx}");
        // 고친 뒤의 커서도 그 쪽이다.
        let r = e.apply(&[insert(pos, "가")], 0).expect("넣기");
        assert_eq!(r.caret.rect.expect("네모").page, 1, "hwpx={hwpx}");
    }
}

/// 꼬리말의 표(글자처럼 놓이지 않은 것)도 같다. 쪽 번호가 든 칸에서는 번호가 글자 하나처럼 움직이고, 새 번호도 넣는다.
#[test]
fn a_footer_cell_keeps_its_page_number() {
    let numbers = |e: &DocEngine, i: usize| {
        let c = &table(e.core_for_test(), false).cells[i];
        c.paragraphs.iter().flat_map(|p| &p.controls).filter(|c| matches!(c, Control::AutoNumber(_))).count()
    };
    for hwpx in [false, true] {
        let o = fixture(hwpx);
        let e = open(&o);
        assert_eq!((numbers(&e, 5), numbers(&e, 4)), (1, 0), "hwpx={hwpx}");
        let p = |cell, offset| at(&e, false, cell, 0, offset);
        for (what, cell, cmd, left) in [
            ("앞에 넣기", 5, insert(p(5, 0), "앞 "), 1),
            ("뒤에 넣기", 5, insert(p(5, 4), " 쪽"), 1),
            ("번호 지우기", 5, EditCmd::DeleteRange { from: p(5, 3), to: p(5, 4) }, 0),
            ("번호 넣기", 4, EditCmd::InsertZoneField { at: p(4, 1), kind: ZoneField::Page }, 1),
            ("다른 칸에 넣기", 0, insert(p(0, 0), "가"), 0),
        ] {
            let what = format!("{what} hwpx={hwpx}");
            let mut e = open(&o);
            let first = laid(&mut open(&o));
            let r = e.apply(&[cmd], 0).expect(&what);
            assert_eq!(r.caret.zone, Some(CaretZone::Footer), "{what}");
            assert_eq!(numbers(&e, cell), left, "{what}");
            let out = save(&mut e);
            others_untouched(&o, &out, hwpx, 6 + cell, &what);
            let mut re = open(&out);
            assert_eq!((numbers(&re, cell), walks(&re)), (left, walks(&e)), "{what}: 저장본");
            assert_eq!(laid(&mut re), screen(&mut e), "{what}: 저장본의 화면");
            undo(&mut e);
            assert_eq!((screen(&mut e), save(&mut e)), (first, o.clone()), "{what}: 되돌리기");
        }
    }
}

/// 글자 모양과 문단 모양. 값이 저장본에 들어가고 되돌아오며, 같은 값이면 기록하지 않는다.
#[test]
fn shapes_are_saved_and_undone() {
    for hwpx in [false, true] {
        let o = fixture(hwpx);
        let e = open(&o);
        let (a, b) = (at(&e, true, 3, 0, 0), at(&e, true, 3, 1, 4));
        let bold = CharProps { bold: Some(true), ..CharProps::default() };
        let big = CharProps { size: Some(2400), ..CharProps::default() };
        let right = ParaProps { align: Some(Align::Right), ..ParaProps::default() };
        for (what, cmd) in [
            ("굵게", EditCmd::FormatChars { start: a.clone(), end: b.clone(), props: bold }),
            ("크기", EditCmd::FormatChars { start: a.clone(), end: b.clone(), props: big }),
            ("정렬", EditCmd::FormatParas { start: a.clone(), end: b.clone(), props: right }),
        ] {
            let what = format!("{what} hwpx={hwpx}");
            let mut e = open(&o);
            let (first, shapes) = (laid(&mut open(&o)), note_format_walk(e.core_for_test()));
            assert!(!e.format_state(&a, &b).expect(&what).locked, "{what}");
            let r = e.apply(std::slice::from_ref(&cmd), 0).expect(&what);
            assert_eq!(r.skipped, 0, "{what}");
            assert_ne!(note_format_walk(e.core_for_test()), shapes, "{what}: 모양이 바뀜");
            let out = save(&mut e);
            others_untouched(&o, &out, hwpx, 3, &what);
            let mut re = open(&out);
            assert_eq!(note_format_walk(re.core_for_test()), note_format_walk(e.core_for_test()), "{what}: 저장본");
            assert_eq!(laid(&mut re), screen(&mut e), "{what}: 저장본의 화면");
            let revision = e.revision();
            e.apply(&[cmd], 0).expect(&what);
            assert_eq!(e.revision(), revision, "{what}: 같은 값");
            undo(&mut e);
            assert_eq!((screen(&mut e), save(&mut e)), (first, o.clone()), "{what}: 되돌리기");
        }
    }
}

/// 조합 글은 보이기만 한다. 취소하면 조합하기 전과 같고, 확정한 화면은 조합하던 화면과 같다.
#[test]
fn composing_leaves_no_trace() {
    for hwpx in [false, true] {
        let o = fixture(hwpx);
        let first = laid(&mut open(&o));
        let mut e = open(&o);
        let (walk, p) = (walks(&e), at(&e, true, 1, 0, 3));
        for t in ["ㅎ", "하", "한"] {
            let r = e.compose(&p, t).expect("조합");
            assert_eq!((r.caret.pos.offset, r.caret.zone), (4, Some(CaretZone::Header)), "hwpx={hwpx}");
            assert_eq!(cells(&e, true)[1], [format!("머01{t}")], "hwpx={hwpx}");
        }
        let composing = screen(&mut e);
        e.clear_composition().expect("비우기");
        assert_eq!((walks(&e), screen(&mut e), save(&mut e)), (walk, first, o), "hwpx={hwpx}");
        e.apply(&[insert(p, "한")], 0).expect("확정");
        assert_eq!(screen(&mut e), composing, "hwpx={hwpx}: 확정한 화면");
    }
}

// ---- 닫아 둔 것 ----

/// 표 구조와 표·그림 넣기, 스타일은 닫아 둔다. 표 칸보다 깊은 곳도 받지 않는다. 거절하면 문서는 그대로다.
#[test]
fn table_commands_stay_shut() {
    for hwpx in [false, true] {
        let o = fixture(hwpx);
        let mut e = open(&o);
        let p = at(&e, true, 1, 0, 1);
        let table = PicRef { section: 0, para: 0, cell: vec![CellStep { para: p.cell[0].para, ..p.cell[0] }], control: p.cell[1].control };
        for cmd in [
            EditCmd::TableInsertRow { table: table.clone(), row: 0, below: true },
            EditCmd::TableDeleteRows { table: table.clone(), top: 0, bottom: 0 },
            EditCmd::TableDelete { table },
            EditCmd::TableCreate { at: p.clone(), rows: 1, cols: 1 },
            EditCmd::ApplyStyle { start: p.clone(), end: p.clone(), style: 0 },
            EditCmd::MakeNote { at: p.clone(), after: None },
            EditCmd::DropZone { at: p.clone() },
            EditCmd::SplitOddEven { at: p.clone(), on: true },
        ] {
            assert_eq!(code(e.apply(std::slice::from_ref(&cmd), 0)), ErrorCode::ZoneUnsupported, "hwpx={hwpx} {cmd:?}");
        }
        // 두 칸에 걸친 범위와 없는 자리.
        for cmd in [
            EditCmd::DeleteRange { from: p.clone(), to: at(&open(&o), true, 2, 0, 1) },
            insert(at(&open(&o), true, 9, 0, 0), "가"),
            insert(at(&open(&o), true, 1, 5, 0), "가"),
            insert(at(&open(&o), true, 1, 0, 99), "가"),
        ] {
            assert_eq!(code(e.apply(std::slice::from_ref(&cmd), 0)), ErrorCode::BadPosition, "hwpx={hwpx} {cmd:?}");
        }
        assert_eq!((e.revision(), save(&mut e)), (0, o), "hwpx={hwpx}");
    }
}

/// 머리말을 품은 문단이 잠겼으면 칸도 고치기 전에 막는다.
#[test]
fn a_locked_header_locks_its_cells() {
    for hwpx in [false, true] {
        let o = lock_paras(fixture(hwpx), hwpx, |p| p == 0);
        let mut e = open(&o);
        let p = at(&e, true, 1, 0, 1);
        assert_eq!(code(e.apply(&[insert(p.clone(), "가")], 0)), ErrorCode::PartLocked, "hwpx={hwpx}");
        assert!(e.format_state(&p, &p).expect("모양").locked, "hwpx={hwpx}");
        assert_eq!((e.revision(), save(&mut e)), (0, o), "hwpx={hwpx}");
    }
}
