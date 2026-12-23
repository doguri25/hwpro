//! 두 번째 바퀴 N5 ⑤: 머리말·꼬리말의 글자·문단 모양(입히기, 되돌리기, 저장, 물음).
//! `cargo test -p bitgeul-core --all-features --test zone_format`
//!
//! 저장은 제품과 같은 길이다(내보내기 → 병합 → 단위 검사 → 검증). 화면은 고친 그대로의 것과 저장본을 막 연 것을 견준다. 안쪽만
//! 열린 첫 문단과 잠긴 문단은 `tests/section_head.rs`, 연 명령 밖의 거절은 `tests/zone.rs`에 있다.
#![cfg(feature = "testkit")]

use std::sync::Arc;

use bitgeul_core::engine::DocEngine;
use bitgeul_core::preserve::{
    format_walk, merge, note_format_walk, note_walk, text_walk, verify, verify_units, PreserveOptions,
};
use bitgeul_core::protocol::{
    Align, CellStep, CharProps, EditCmd, EditResult, ErrorCode, FormatState, HeadKind, HeadSet, LineSpacing, LineSpacingVal,
    ParaProps, TextPos,
};
use bitgeul_core::testkit::{edit_fixture, format_fixture_with, zone_fixture, EditFixture, ZoneSpot};
use rhwp::model::control::Control;
use rhwp::model::paragraph::Paragraph;
use rhwp::DocumentCore;

const BOTH: u8 = 0;
const EVEN: u8 = 1;
const ODD: u8 = 2;

// ---- 시험 문서 ----

/// 구역 `s`의 `n`째 머리말(`header`가 거짓이면 꼬리말)이 있는 (문단, 컨트롤).
fn place(core: &DocumentCore, s: usize, header: bool, n: usize) -> (usize, usize) {
    let is = |c: &Control| if header { matches!(c, Control::Header(_)) } else { matches!(c, Control::Footer(_)) };
    let paras = &core.document().sections[s].paragraphs;
    let mut all = paras.iter().enumerate().flat_map(|(p, x)| {
        x.controls.iter().enumerate().filter(|(_, c)| is(c)).map(move |(c, _)| (p, c)).collect::<Vec<_>>()
    });
    all.nth(n).expect("머리말·꼬리말")
}

fn inner(c: &Control) -> &Vec<Paragraph> {
    match c {
        Control::Header(h) => &h.paragraphs,
        Control::Footer(f) => &f.paragraphs,
        _ => panic!("머리말·꼬리말이 아님"),
    }
}

/// 구역 `s`에 머리말·꼬리말을 만들고 문단마다 글을 넣는다.
fn make(core: &mut DocumentCore, s: usize, header: bool, apply: u8, texts: &[&str]) {
    core.create_header_footer_native(s, header, apply).expect("만들기");
    for (i, t) in texts.iter().enumerate() {
        if i > 0 {
            let end = texts[i - 1].chars().count();
            core.split_paragraph_in_header_footer_native(s, header, apply, i - 1, end, None).expect("나누기");
        }
        core.insert_text_in_header_footer_native(s, header, apply, i, 0, t).expect("글");
    }
}

/// 내보낸다. 머리말·꼬리말의 줄 배치에서 rhwp가 스스로 쟀다는 표지를 빼, 한/글이 쓴 줄처럼 남게 한다.
fn export(mut core: DocumentCore, hwpx: bool) -> Vec<u8> {
    for sec in &mut core.document_mut().sections {
        sec.raw_stream = None;
        for c in sec.paragraphs.iter_mut().flat_map(|p| &mut p.controls) {
            let paras = match c {
                Control::Header(h) => &mut h.paragraphs,
                Control::Footer(f) => &mut f.paragraphs,
                _ => continue,
            };
            paras.iter_mut().flat_map(|p| &mut p.line_segs).for_each(|l| l.tag &= !(1u32 << 31));
        }
    }
    if hwpx { core.export_hwpx_native() } else { core.export_hwp_native() }.expect("내보내기")
}

fn plain() -> DocumentCore {
    DocumentCore::from_bytes(&edit_fixture(EditFixture::Plain { pages: 3 })).expect("열기")
}

/// 본문 글과 머리말 세 문단("머 첫째", "머 둘째", "머 셋째"), 꼬리말 세 문단("꼬 …").
fn three(hwpx: bool) -> Vec<u8> {
    let mut core = plain();
    for (header, k) in [(true, "머"), (false, "꼬")] {
        make(&mut core, 0, header, BOTH, &["첫째", "둘째", "셋째"].map(|t| format!("{k} {t}")).each_ref().map(String::as_str));
    }
    export(core, hwpx)
}

// ---- 도우미 ----

fn open(o: &[u8]) -> DocEngine {
    DocEngine::open(o).expect("열기")
}

/// 구역 `s`의 `n`째 머리말·꼬리말 안 자리.
fn nth(e: &DocEngine, s: usize, header: bool, n: usize, para: u32, offset: u32) -> TextPos {
    let (p, c) = place(e.core_for_test(), s, header, n);
    TextPos { section: s as u32, para: p as u32, offset, cell: vec![CellStep { control: c as u32, cell: 0, para }] }
}

fn at(e: &DocEngine, header: bool, para: u32, offset: u32) -> TextPos {
    nth(e, 0, header, 0, para, offset)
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

fn head(h: HeadSet) -> ParaProps {
    ParaProps { head: Some(h), ..ParaProps::default() }
}

fn save(e: &mut DocEngine) -> Vec<u8> {
    let snap = e.export_for_save().expect("내보내기");
    let (out, _) = merge(&snap.base, &snap.r1, &snap.journal, &PreserveOptions::default()).expect("병합");
    verify_units(&snap.base, &out, &snap.r1, &snap.journal).expect("단위 검사");
    verify(&out, &snap.r1, &snap.text, &snap.pictures, &snap.shapes).expect("검증");
    out
}

/// 쪽마다의 그림. 잘라내기 이름(`body-clip-…`)의 번호는 뺀다(그 쪽의 몇째 마디인가일 뿐이다).
fn screen(e: &mut DocEngine) -> Vec<String> {
    let plain = |svg: Arc<str>| {
        let mut parts = svg.split("body-clip-");
        let first = parts.next().unwrap_or_default().to_string();
        parts.fold(first, |all, x| all + "body-clip-" + x.trim_start_matches(|c: char| c.is_ascii_digit()))
    };
    (0..e.page_count()).map(|p| plain(e.render_svg(p).expect("그리기"))).collect()
}

fn undo(e: &mut DocEngine) -> EditResult {
    e.undo(0).expect("되돌리기").expect("되돌릴 것")
}

fn redo(e: &mut DocEngine) -> EditResult {
    e.redo(0).expect("다시 하기").expect("다시 할 것")
}

/// 본문의 글과 모양, 머리말·꼬리말·각주의 글.
fn others(e: &DocEngine) -> (Vec<String>, Vec<String>, Vec<String>) {
    let core = e.core_for_test();
    (text_walk(core), format_walk(core), note_walk(core))
}

fn shapes(e: &DocEngine) -> Vec<String> {
    note_format_walk(e.core_for_test())
}

fn code<T: std::fmt::Debug>(r: Result<T, bitgeul_core::engine::EngineError>) -> ErrorCode {
    r.expect_err("막음").code
}

/// 앞뒤로 다른 줄의 순번.
fn changed(a: &[String], b: &[String]) -> Vec<usize> {
    assert_eq!(a.len(), b.len());
    (0..a.len()).filter(|&i| a[i] != b[i]).collect()
}

/// 저장본을 막 연 화면이 고친 화면과 같다. 저장본을 돌려준다.
fn saved_as_shown(e: &mut DocEngine, what: &str) -> Vec<u8> {
    let out = save(e);
    let mut re = open(&out);
    assert_eq!((others(&re), shapes(&re)), (others(e), shapes(e)), "{what}: 저장본");
    assert_eq!(screen(&mut re), screen(e), "{what}: 막 연 저장본의 화면");
    out
}

// ---- 입히기와 되돌리기 ----

/// 모양이 가리킨 문단에만 들어가고 저장된다. 되돌리면 모양·화면·저장본이 받은 것과 같고, 다시 하면 되돌리기 전과 같다.
#[test]
fn formats_are_saved_and_undone() {
    for hwpx in [false, true] {
        let o = three(hwpx);
        let first = screen(&mut open(&o));
        for header in [true, false] {
            let p = |para, offset| at(&open(&o), header, para, offset);
            let many = CharProps { italic: Some(true), underline: Some(true), color: Some("#c00000".into()), spacing: Some(20), ratio: Some(80), ..size(1600) };
            let wide = ParaProps {
                line_spacing: Some(LineSpacing::Percent(250)),
                indent: Some(1000),
                margin_left: Some(2000),
                space_before: Some(600),
                ..ParaProps::default()
            };
            let cases: [(&str, Vec<EditCmd>, Vec<usize>, &str); 7] = [
                ("굵게", vec![chars(p(0, 1), p(0, 3), bold())], vec![0], "|true|false|false|"),
                ("크기", vec![chars(p(1, 0), p(1, 4), size(2400))], vec![1], "|2400|"),
                ("여러 문단의 여러 값", vec![chars(p(0, 2), p(2, 2), many)], vec![0, 1, 2], "|1600|false|true|true|#0000c0|20|80"),
                ("가운데", vec![paras(p(1, 2), p(1, 2), center())], vec![1], "/center|"),
                ("줄 간격과 여백", vec![paras(p(0, 0), p(2, 0), wide)], vec![0, 1, 2], "|percent:250|1000|2000|0|600|"),
                ("고정 줄 간격", vec![paras(p(1, 0), p(1, 4), ParaProps { line_spacing: Some(LineSpacing::Fixed(3000)), ..ParaProps::default() })], vec![1], "|fixed:3000|"),
                ("가운데 굵게 크게", vec![paras(p(0, 0), p(0, 0), center()), chars(p(0, 0), p(0, 4), bold()), chars(p(0, 0), p(0, 4), size(2000))], vec![0], "|2000|true|"),
            ];
            for (what, cmds, lines, value) in cases {
                let what = format!("{what} hwpx={hwpx} header={header}");
                let mut e = open(&o);
                let (before, other) = (shapes(&e), others(&e));
                let r = e.apply(&cmds, 0).expect(&what);
                assert_eq!(r.skipped, 0, "{what}");
                assert_eq!(r.caret.pos, match cmds.last() { Some(EditCmd::FormatChars { end, .. } | EditCmd::FormatParas { end, .. }) => end.clone(), _ => unreachable!() }, "{what}");
                let after = shapes(&e);
                let base = if header { 0 } else { 3 };
                assert_eq!(changed(&before, &after), lines.iter().map(|i| base + i).collect::<Vec<_>>(), "{what}");
                assert!(lines.iter().all(|i| format!("|{}", after[base + i]).contains(value) || after[base + i].contains(value)), "{what}: {after:?}");
                assert_eq!(others(&e), other, "{what}: 글과 본문");

                let out = saved_as_shown(&mut e, &what);
                let shown = screen(&mut e);
                assert_ne!(shown, first, "{what}: 화면이 바뀐다");
                let back = undo(&mut e);
                assert_eq!(back.caret.pos.cell[0].control, p(0, 0).cell[0].control, "{what}: 되돌린 커서");
                assert_eq!((shapes(&e), others(&e)), (before, other), "{what}: 되돌리기");
                assert_eq!(screen(&mut e), first, "{what}: 되돌린 화면");
                assert!(save(&mut e) == o, "{what}: 되돌린 저장본");
                redo(&mut e);
                assert_eq!((shapes(&e), screen(&mut e)), (after, shown), "{what}: 다시 하기");
                assert!(save(&mut e) == out, "{what}: 다시 한 저장본");
                undo(&mut e);
                assert!(save(&mut e) == o, "{what}: 두 번째로 되돌린 저장본");
                assert!(e.undo(0).expect("되돌리기").is_none(), "{what}: 기록은 하나");
            }
        }
    }
}

/// 글꼴도 바뀐다. 글꼴을 더할 수 없는 문서면 본문처럼 고치기 전에 거절한다.
#[test]
fn the_font_changes_when_the_document_can_take_it() {
    for hwpx in [false, true] {
        let o = three(hwpx);
        for name in ["맑은 고딕", "없는 글꼴 이름"] {
            let mut e = open(&o);
            let (addable, before) = (e.catalog().expect("카탈로그").font_addable, shapes(&e));
            let props = CharProps { font: Some(name.into()), ..CharProps::default() };
            let body = |para, offset| TextPos { section: 0, para, offset, cell: vec![] };
            let want = open(&o).apply(&[chars(body(1, 0), body(1, 1), props.clone())], 0).map(drop).map_err(|e| e.code);
            let cmd = chars(at(&e, true, 0, 0), at(&e, true, 0, 2), props);
            assert_eq!(e.apply(&[cmd], 0).map(drop).map_err(|e| e.code), want, "hwpx={hwpx} {name}: 본문과 같은 답");
            if want.is_ok() {
                assert!(addable && shapes(&e)[0].contains(&format!("[0,2){name}|")), "{:?}", shapes(&e));
                saved_as_shown(&mut e, name);
                undo(&mut e);
            }
            assert_eq!(shapes(&e), before);
            assert!(save(&mut e) == o, "hwpx={hwpx} {name}");
        }
    }
}

/// 글자를 키우면 그 줄이 높아져 아래 문단이 내려간다. 저장본을 막 연 것도 같은 자리다.
#[test]
fn bigger_letters_push_the_next_line_down() {
    for hwpx in [false, true] {
        let mut e = open(&three(hwpx));
        let y = |e: &mut DocEngine| {
            let p = at(e, true, 1, 0);
            e.caret_rect(&p).expect("커서").expect("네모").y
        };
        let before = y(&mut e);
        let cmd = chars(at(&e, true, 0, 0), at(&e, true, 0, 4), size(3000));
        e.apply(&[cmd], 0).expect("크게");
        let after = y(&mut e);
        assert!(after > before + 10.0, "hwpx={hwpx}: {before} → {after}");
        let again = y(&mut open(&save(&mut e)));
        assert!((again - after).abs() < 0.01, "hwpx={hwpx}: {after} / {again}");
        undo(&mut e);
        assert!((y(&mut e) - before).abs() < 0.01, "hwpx={hwpx}: 되돌리기");
    }
}

/// 지금과 같은 값이면 문서도 기록도 그대로다. 크기는 rhwp가 줄을 다시 재므로 줄까지 되살려야 저장본이 받은 것과 같다.
#[test]
fn the_same_value_changes_nothing() {
    for hwpx in [false, true] {
        let o = three(hwpx);
        let mut e = open(&o);
        let (a, b) = (at(&e, true, 0, 0), at(&e, true, 2, 4));
        let now = e.format_state(&a, &b).expect("묻기");
        let same = CharProps { bold: now.chars.bold, size: now.chars.size, color: now.chars.color.clone(), ..CharProps::default() };
        let line = match now.paras.line_spacing {
            Some(LineSpacingVal::Percent(n)) => LineSpacing::Percent(n),
            v => panic!("줄 간격 {v:?}"),
        };
        for cmd in [
            chars(a.clone(), b.clone(), same),
            paras(a.clone(), b.clone(), ParaProps { align: now.paras.align, line_spacing: Some(line), indent: now.paras.indent, ..ParaProps::default() }),
            paras(a.clone(), b.clone(), head(HeadSet::Off)),
            // 빈 범위에는 입힐 글자가 없다(본문과 같다).
            chars(a.clone(), a.clone(), bold()),
        ] {
            e.apply(std::slice::from_ref(&cmd), 0).expect("같은 값");
            assert_eq!((e.revision(), e.undo(0).expect("되돌리기").is_none()), (0, true), "hwpx={hwpx} {cmd:?}");
            assert!(save(&mut e) == o, "hwpx={hwpx} {cmd:?}");
        }
    }
}

/// 한 묶음에 글과 모양, 본문과 머리말이 섞여도 되돌리기 한 번이다(선택 없이 켠 모양은 화면이 이렇게 보낸다). 뒤가 실패하면 앞도
/// 되돌린다.
#[test]
fn typed_text_and_its_shape_go_back_together() {
    for hwpx in [false, true] {
        let o = three(hwpx);
        let mut e = open(&o);
        let (before, other) = (shapes(&e), others(&e));
        let (p, q) = (at(&e, true, 0, 4), at(&e, true, 0, 6));
        let body = TextPos { section: 0, para: 1, offset: 0, cell: vec![] };
        let mut cmds = vec![
            EditCmd::InsertText { at: p.clone(), text: "굵은".into() },
            chars(p, q.clone(), bold()),
            chars(body.clone(), TextPos { offset: 2, ..body }, bold()),
            paras(q.clone(), q.clone(), center()),
        ];
        e.apply(&cmds, 0).expect("묶음");
        assert!(shapes(&e)[0].contains("[4,6)") && shapes(&e)[0].contains("/center|"), "{:?}", shapes(&e));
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

/// 문서에 없는 자리, 두 자리에 걸친 범위, 틀린 값은 거절한다.
#[test]
fn bad_places_and_values_are_refused() {
    for hwpx in [false, true] {
        let o = three(hwpx);
        let mut e = open(&o);
        let p = |para, offset| at(&open(&o), true, para, offset);
        let foot = at(&e, false, 0, 1);
        let body = TextPos { section: 0, para: 1, offset: 1, cell: vec![] };
        for (a, b) in [(p(0, 0), p(0, 5)), (p(0, 0), p(3, 0)), (p(1, 0), p(0, 0)), (p(0, 0), foot), (p(0, 0), body.clone()), (body, p(0, 0))] {
            for cmd in [chars(a.clone(), b.clone(), bold()), paras(a.clone(), b.clone(), center())] {
                assert_eq!(code(e.apply(std::slice::from_ref(&cmd), 0)), ErrorCode::BadPosition, "hwpx={hwpx} {cmd:?}");
            }
            assert_eq!(code(e.format_state(&a, &b)), ErrorCode::BadPosition, "hwpx={hwpx} {a:?} {b:?}");
        }
        for (cmd, want) in [
            (chars(p(0, 0), p(0, 1), CharProps::default()), ErrorCode::BadArgs),
            (chars(p(0, 0), p(0, 1), size(1)), ErrorCode::BadArgs),
            (paras(p(0, 0), p(0, 1), head(HeadSet::Bullet(9))), ErrorCode::NoBullet),
        ] {
            assert_eq!(code(e.apply(std::slice::from_ref(&cmd), 0)), want, "hwpx={hwpx} {cmd:?}");
        }
        assert_eq!(e.revision(), 0);
        assert!(save(&mut e) == o, "hwpx={hwpx}");
    }
}

// ---- 필드, 빈 문단, 번호 ----

/// 쪽 번호 필드도 모양을 받는다. 필드는 그대로 남고 다른 글자의 모양은 바뀌지 않는다.
#[test]
fn a_page_number_takes_the_shape() {
    for hwpx in [false, true] {
        let mut core = plain();
        make(&mut core, 0, true, BOTH, &["- / -"]);
        core.insert_field_in_hf_native(0, true, 0, 0, 4, 2).expect("전체 쪽수");
        core.insert_field_in_hf_native(0, true, 0, 0, 2, 1).expect("쪽 번호");
        let o = export(core, hwpx);
        for (a, b) in [(2, 3), (0, 7), (3, 6)] {
            let mut e = open(&o);
            let other = others(&e);
            let cmds = [chars(at(&e, true, 0, a), at(&e, true, 0, b), CharProps { bold: Some(true), ..size(1800) }), paras(at(&e, true, 0, 0), at(&e, true, 0, 0), center())];
            e.apply(&cmds, 0).expect("입히기");
            let line = &shapes(&e)[0];
            assert!(line.contains(&format!("[{a},{b})")) && line.contains("|1800|true|"), "hwpx={hwpx} {line}");
            assert_eq!(others(&e), other, "hwpx={hwpx}: 필드와 글");
            saved_as_shown(&mut e, "쪽 번호");
            undo(&mut e);
            assert!(save(&mut e) == o, "hwpx={hwpx}");
        }
        // 명령으로 넣은 번호도 같다.
        let mut e = open(&o);
        let p = at(&e, true, 0, 7);
        e.apply(&[EditCmd::InsertZoneField { at: p.clone(), kind: bitgeul_core::protocol::ZoneField::Page }], 0).expect("번호 넣기");
        e.apply(&[chars(p.clone(), TextPos { offset: 8, ..p }, bold())], 10_000).expect("굵게");
        assert!(shapes(&e)[0].contains("[7,8)"), "{:?}", shapes(&e));
        saved_as_shown(&mut e, "넣은 번호");
        undo(&mut e);
        undo(&mut e);
        assert!(save(&mut e) == o, "hwpx={hwpx}");
    }
}

/// 빈 문단은 문단 모양을 받고 글자 모양은 건너뛴다(본문과 같다).
#[test]
fn an_empty_paragraph_takes_only_the_paragraph_shape() {
    for hwpx in [false, true] {
        let mut core = plain();
        make(&mut core, 0, true, BOTH, &["첫째", "", "셋째"]);
        let o = export(core, hwpx);
        let mut e = open(&o);
        let before = shapes(&e);
        let (a, b) = (at(&e, true, 0, 0), at(&e, true, 2, 2));
        e.apply(&[chars(a.clone(), b.clone(), bold())], 0).expect("굵게");
        assert_eq!(changed(&before, &shapes(&e)), [0, 2], "hwpx={hwpx}");
        saved_as_shown(&mut e, "빈 문단이 낀 굵게");
        let empty = at(&e, true, 1, 0);
        e.apply(&[paras(empty.clone(), empty.clone(), center())], 10_000).expect("가운데");
        assert_eq!(changed(&before, &shapes(&e)), [0, 1, 2], "hwpx={hwpx}");
        assert_eq!(e.format_state(&empty, &empty).expect("묻기").paras.align, Some(Align::Center));
        saved_as_shown(&mut e, "빈 문단 가운데");
        undo(&mut e);
        undo(&mut e);
        assert_eq!(shapes(&e), before, "hwpx={hwpx}");
        assert!(save(&mut e) == o, "hwpx={hwpx}");
    }
}

/// 글머리표·번호·수준도 문단 모양이다.
#[test]
fn bullets_and_numbers_are_paragraph_shapes() {
    for hwpx in [false, true] {
        let mut core = DocumentCore::from_bytes(&format_fixture_with(false, true)).expect("열기");
        make(&mut core, 0, true, BOTH, &["첫째", "둘째"]);
        let o = export(core, hwpx);
        for (h, kind) in [(HeadSet::Bullet(1), HeadKind::Bullet), (HeadSet::Number(1), HeadKind::Number)] {
            let mut e = open(&o);
            let (a, b) = (at(&e, true, 0, 0), at(&e, true, 1, 0));
            e.apply(&[paras(a.clone(), b.clone(), head(h))], 0).expect("머리");
            assert_eq!(e.format_state(&a, &b).expect("묻기").paras.head, Some(kind), "hwpx={hwpx}");
            saved_as_shown(&mut e, "머리");
            e.apply(&[paras(b.clone(), b.clone(), head(HeadSet::Level(1)))], 10_000).expect("수준");
            assert_eq!(e.format_state(&a, &b).expect("묻기").paras.level, None, "hwpx={hwpx}: 섞임");
            saved_as_shown(&mut e, "수준");
            undo(&mut e);
            undo(&mut e);
            assert!(save(&mut e) == o, "hwpx={hwpx} {kind:?}");
        }
    }
}

// ---- 어느 머리말인가 ----

/// 홀수 쪽·짝수 쪽 것, 다른 구역의 같은 이름이 함께 있어도 가리킨 것만 바뀐다.
#[test]
fn only_the_pointed_one_changes() {
    for hwpx in [false, true] {
        let mut core = DocumentCore::from_bytes(&edit_fixture(EditFixture::TwoSections)).expect("열기");
        for s in 0..2 {
            for (header, apply) in [(true, ODD), (true, EVEN), (false, ODD), (false, EVEN)] {
                make(&mut core, s, header, apply, &["같은 글"]);
            }
        }
        let o = export(core, hwpx);
        let before = shapes(&open(&o));
        assert_eq!(before.len(), 8);
        let spots: Vec<TextPos> = {
            let e = open(&o);
            let core = e.core_for_test();
            let mut v = Vec::new();
            for (s, sec) in core.document().sections.iter().enumerate() {
                for (p, para) in sec.paragraphs.iter().enumerate() {
                    for (c, ctrl) in para.controls.iter().enumerate() {
                        if matches!(ctrl, Control::Header(_) | Control::Footer(_)) {
                            assert_eq!(inner(ctrl)[0].text, "같은 글");
                            v.push(TextPos { section: s as u32, para: p as u32, offset: 0, cell: vec![CellStep { control: c as u32, cell: 0, para: 0 }] });
                        }
                    }
                }
            }
            v
        };
        assert_eq!(spots.len(), 8);
        for (i, a) in spots.into_iter().enumerate() {
            let b = TextPos { offset: 4, ..a.clone() };
            for cmd in [chars(a.clone(), b.clone(), size(1500)), paras(a.clone(), b.clone(), center())] {
                let mut e = open(&o);
                let other = others(&e);
                e.apply(std::slice::from_ref(&cmd), 0).expect("입히기");
                assert_eq!((changed(&before, &shapes(&e)), others(&e)), (vec![i], other), "hwpx={hwpx} {i}");
                saved_as_shown(&mut e, "가리킨 것");
                undo(&mut e);
                assert!(save(&mut e) == o, "hwpx={hwpx} {i}");
            }
        }
    }
}

/// 같은 종류·같은 적용 쪽이 한 구역에 둘이면 rhwp는 앞엣것만 고친다. 뒤엣것은 고치기 전에 거절하고, 물음은 잠겼다고 답한다.
#[test]
fn the_second_of_the_same_kind_is_refused() {
    for hwpx in [false, true] {
        let mut core = plain();
        make(&mut core, 0, true, BOTH, &["앞 머리말"]);
        let (p, c) = place(&core, 0, true, 0);
        let copy = core.document().sections[0].paragraphs[p].controls[c].clone();
        core.insert_new_number_native(0, 2, 0, 1).expect("자리 만들기");
        let para = &mut core.document_mut().sections[0].paragraphs[2];
        let at_new = para.controls.iter().position(|c| matches!(c, Control::NewNumber(_))).expect("새 번호");
        para.controls[at_new] = copy;
        let o = export(core, hwpx);
        let mut e = open(&o);
        let before = shapes(&e);
        let (a, b) = (nth(&e, 0, true, 1, 0, 0), nth(&e, 0, true, 1, 0, 1));
        for cmd in [chars(a.clone(), b.clone(), bold()), paras(a.clone(), b.clone(), center())] {
            assert_eq!(code(e.apply(std::slice::from_ref(&cmd), 0)), ErrorCode::ZoneUnsupported, "hwpx={hwpx} {cmd:?}");
        }
        assert_eq!((shapes(&e), e.revision()), (before.clone(), 0), "hwpx={hwpx}");
        assert!(e.format_state(&a, &b).expect("묻기").locked, "hwpx={hwpx}");
        let (a, b) = (at(&e, true, 0, 0), at(&e, true, 0, 1));
        assert!(!e.format_state(&a, &b).expect("묻기").locked, "hwpx={hwpx}");
        e.apply(&[chars(a, b, bold())], 0).expect("앞엣것");
        assert_eq!(changed(&before, &shapes(&e)), [0], "hwpx={hwpx}");
        let out = save(&mut e);
        assert_eq!(shapes(&open(&out)), shapes(&e), "hwpx={hwpx}");
        undo(&mut e);
        assert!(save(&mut e) == o, "hwpx={hwpx}");
    }
}

// ---- 물음 ----

/// 머리말·꼬리말의 자리와 선택에서 모양을 답한다. 미주·머리말 안의 표·표 칸 안의 각주는 아직 없는 자리다(각주는 `note_format.rs`).
#[test]
fn the_shape_is_told_in_headers_and_footers() {
    for hwpx in [false, true] {
        let mut e = open(&three(hwpx));
        for header in [true, false] {
            let p = |e: &DocEngine, para, offset| at(e, header, para, offset);
            let (a, b, end) = (p(&e, 0, 0), p(&e, 0, 2), p(&e, 2, 4));
            e.apply(&[chars(a.clone(), b.clone(), CharProps { bold: Some(true), ..size(1700) }), paras(p(&e, 1, 0), p(&e, 1, 0), center())], 0)
                .expect("입히기");
            let ask = |e: &mut DocEngine, a: &TextPos, b: &TextPos| -> FormatState { e.format_state(a, b).expect("묻기") };
            let s = ask(&mut e, &a, &b);
            assert_eq!((s.chars.bold, s.chars.size, s.locked, s.page_break), (Some(true), Some(1700), false, false), "hwpx={hwpx}");
            assert_eq!(s.revision, e.revision());
            // 커서는 앞 글자의 모양이다.
            assert_eq!(ask(&mut e, &b, &b).chars.bold, Some(true), "hwpx={hwpx}");
            let three = p(&e, 0, 3);
            assert_eq!(ask(&mut e, &three, &three).chars.bold, Some(false), "hwpx={hwpx}");
            // 섞이면 값이 없고 첫 값은 있다.
            let s = ask(&mut e, &a, &end);
            assert_eq!((s.chars.bold, s.chars.size, s.paras.align), (None, None, None), "hwpx={hwpx}");
            assert_eq!((s.chars_first.bold, s.chars_first.size), (true, 1700), "hwpx={hwpx}");
            let one = p(&e, 1, 1);
            assert_eq!(ask(&mut e, &one, &one).paras.align, Some(Align::Center), "hwpx={hwpx}");
            assert!(s.style.is_some(), "hwpx={hwpx}");
        }
        let mut e = open(&zone_fixture(hwpx));
        for spot in [ZoneSpot::Endnote, ZoneSpot::TableInHeader, ZoneSpot::NoteInCell] {
            let a = spot.find(e.core_for_test());
            assert_eq!(code(e.format_state(&a, &a)), ErrorCode::BadPosition, "{spot:?} hwpx={hwpx}");
        }
    }
}
