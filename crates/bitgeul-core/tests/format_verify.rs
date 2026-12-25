//! M3d 저장 검증의 모양 값과 참조 범위(T7). `cargo test -p bitgeul-core --all-features --test format_verify`
//!
//! `format_walk`는 문단마다 한 줄(글 차례, 표 칸 안 문단 포함)이고, 모양 번호가 아니라 풀어 낸 값이다.
//! 저장본을 다시 읽은 값이 저장 직전 모형의 값과 다르면 `Format`, 모양 참조가 범위 밖이면 `Refs`다.
#![cfg(feature = "testkit")]

use bitgeul_core::engine::{DocEngine, SaveSnapshot};
use bitgeul_core::preserve::{
    format_bad_refs, format_expect, format_walk, merge, text_walk, verify, verify_units, PreserveOptions, VerifyFailure,
};
use bitgeul_core::protocol::{
    Align, CellStep, CharProps, EditCmd, HeadSet, LineSpacing, NotEditableReason, ParaProps, TextPos,
};
use bitgeul_core::testkit::{format_fixture, format_fixture_with};
use rhwp::model::style::{CharShape, UnderlineType};
use rhwp::DocumentCore;

// ---- 도우미 ----

fn open(bytes: &[u8]) -> DocEngine {
    let mut e = DocEngine::open(bytes).expect("열기");
    if e.editability().reason == Some(NotEditableReason::HwpxNotReady) {
        e.force_editable_for_test();
    }
    assert!(e.editability().editable, "고칠 수 있어야 한다: {:?}", e.editability());
    e
}

fn body(para: u32, offset: u32) -> TextPos {
    TextPos { section: 0, para, offset, cell: Vec::new() }
}

/// 문단 6 표의 칸 0, 칸 문단 `para`.
fn cell(para: u32, offset: u32) -> TextPos {
    TextPos { section: 0, para: 6, offset, cell: vec![CellStep { control: 0, cell: 0, para }] }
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

fn center() -> ParaProps {
    ParaProps { align: Some(Align::Center), ..ParaProps::default() }
}

/// 저장 길의 병합·단위 검사까지 하고 검증은 부르는 쪽이 한다. (스냅숏, 저장본)
fn merged(e: &mut DocEngine) -> (SaveSnapshot, Vec<u8>) {
    let snap = e.export_for_save().expect("내보내기");
    let (out, _) = merge(&snap.base, &snap.r1, &snap.journal, &PreserveOptions::default()).expect("병합");
    verify_units(&snap.base, &out, &snap.r1, &snap.journal).expect("단위 검사");
    (snap, out)
}

/// 저장 길 전부가 통과해야 한다. 저장본을 다시 읽은 모양 값이 저장 직전 값과 같다.
fn save_ok(e: &mut DocEngine) -> (SaveSnapshot, Vec<u8>) {
    let (snap, out) = merged(e);
    let v = verify(&out, &snap.r1, &snap.text, &snap.pictures, &snap.shapes).expect("검증");
    assert_eq!(v.page_count, v.r1_page_count, "쪽 수");
    let back = DocumentCore::from_bytes(&out).expect("다시 열기");
    assert_eq!(format_walk(&back), snap.shapes.lines, "다시 읽은 모양 값");
    assert_eq!(format_bad_refs(&back), snap.shapes.bad_refs);
    (snap, out)
}

fn walk_of(bytes: &[u8]) -> Vec<String> {
    format_walk(&DocumentCore::from_bytes(bytes).expect("열기"))
}

/// `text_walk` 순서에서 글이 `text`인 문단 번호.
fn index_of(core: &DocumentCore, text: &str) -> usize {
    text_walk(core).iter().position(|t| t == text).unwrap_or_else(|| panic!("{text} 없음"))
}

/// 시작 모양과 다른 문단 스타일의 id.
fn other_style(e: &DocEngine, para: usize) -> u32 {
    let doc = e.core_for_test().document();
    let now = usize::from(doc.sections[0].paragraphs[para].style_id);
    let id = (0..doc.doc_info.styles.len())
        .find(|&i| i != now && i <= 255 && doc.doc_info.styles[i].style_type == 0)
        .expect("다른 문단 스타일");
    id as u32
}

// ---- 시험 ----

#[test]
fn walk_lists_runs_and_para_values_in_text_order() {
    let mut e = open(&format_fixture(false));
    e.apply(&[chars(body(1, 0), body(1, 3), bold())], 1_000).expect("굵게");
    e.apply(&[chars(cell(0, 0), cell(0, 4), bold())], 20_000).expect("칸 굵게");
    e.apply(&[paras(body(2, 0), body(2, 0), center())], 40_000).expect("가운데");
    let core = e.core_for_test();
    let walk = format_walk(core);
    assert_eq!(walk.len(), text_walk(core).len(), "문단마다 한 줄, 칸 안 문단 포함");

    // 굵은 구간 [0,3)과 나머지 [3,7)이 따로 적히고, 굵게 칸(셋째)만 true다.
    let line = &walk[1];
    let runs: Vec<&str> = line.split('/').next().unwrap().split_terminator(';').collect();
    assert_eq!(runs.len(), 2, "{line}");
    assert!(runs[0].starts_with("[0,3)") && runs[0].contains("|true|"), "{line}");
    assert!(runs[1].starts_with("[3,7)") && runs[1].contains("|false|"), "{line}");
    // 글자 모양 열: 글꼴|크기|굵게|기울임|밑줄|색|자간|장평|밑줄 모양:색|취소선 모양:색|첨자|음영.
    assert_eq!(runs[0].trim_start_matches("[0,3)").split('|').count(), 12, "{line}");

    // 칸 안 문단은 text_walk 순서 자리에 있다.
    let i = index_of(core, "칸 첫째");
    assert!(walk[i].starts_with("[0,4)") && walk[i].contains("|true|"), "{}", walk[i]);
    let j = index_of(core, "칸 둘째");
    assert_eq!(j, i + 1);
    assert!(walk[j].contains("|false|"), "{}", walk[j]);

    // 문단 값: 가운데 정렬, 줄 간격 종류·값, 머리 종류·수준, 스타일 이름이 이어 붙는다.
    let parts: Vec<&str> = walk[2].split('/').collect();
    assert!(parts[1].starts_with("center|percent:"), "{}", walk[2]);
    assert!(parts[1].ends_with("|none:0"), "{}", walk[2]);
    assert_eq!(parts.len(), 3, "{}", walk[2]);
    assert!(!parts[2].is_empty(), "스타일 이름");
    assert!(walk[3].split('/').nth(1).unwrap().starts_with("justify|") || walk[3].split('/').nth(1).unwrap().starts_with("left|"));
}

#[test]
fn same_values_with_different_ids_are_equal() {
    // 값이 같은 이웃 구간은 하나로 묶인다: 굵게 했다가 되돌리면 처음과 같은 줄이다.
    let o = format_fixture(false);
    let before = walk_of(&o);
    let mut e = open(&o);
    e.apply(&[chars(body(1, 0), body(1, 3), bold())], 1_000).expect("굵게");
    assert_ne!(format_walk(e.core_for_test()), before);
    e.undo(20_000).expect("되돌리기").expect("기록");
    assert_eq!(format_walk(e.core_for_test()), before);
}

#[test]
fn verify_catches_lost_bold() {
    for hwpx in [false, true] {
        let o = format_fixture(hwpx);
        let mut e = open(&o);
        e.apply(&[chars(body(1, 0), body(1, 3), bold())], 1_000).expect("굵게");
        let snap = e.export_for_save().expect("내보내기");
        // 굵게가 빠진 저장본(받은 파일 그대로)은 글·쪽 수는 맞지만 모양 값이 다르다.
        match verify(&o, &snap.r1, &snap.text, &snap.pictures, &snap.shapes) {
            Err(VerifyFailure::Format { index }) => assert_eq!(index, 1, "hwpx={hwpx}"),
            other => panic!("hwpx={hwpx}: {other:?}"),
        }
        // 제대로 저장하면 통과한다.
        let (snap, out) = save_ok(&mut e);
        verify(&out, &snap.r1, &snap.text, &snap.pictures, &snap.shapes).expect("검증");
        // 문단 수가 다르면 짧은 쪽 길이다.
        let mut short = snap.shapes.clone();
        short.lines.pop();
        let n = short.lines.len();
        assert_eq!(
            verify(&out, &snap.r1, &snap.text, &snap.pictures, &short).unwrap_err(),
            VerifyFailure::Format { index: n }
        );
    }
}

/// 글자 꾸밈 값이 저장에서 사라지거나 바뀌면 검증이 잡는다(취소선, 첨자, 음영, 밑줄 모양·색).
#[test]
fn verify_catches_lost_decorations() {
    type Set = fn(&mut CharShape);
    // (이름, 있어야 하는 값, 저장본에 남은 값)
    let cases: [(&str, Set, Set); 10] = [
        ("취소선이 사라짐", |c| c.strikethrough = true, |_| {}),
        ("취소선 모양", |c| c.strikethrough = true, |c| {
            c.strikethrough = true;
            c.strike_shape = 2;
        }),
        ("취소선 색", |c| {
            c.strikethrough = true;
            c.strike_color = 0x0000_00FF;
        }, |c| c.strikethrough = true),
        ("위첨자", |c| c.superscript = true, |_| {}),
        ("아래첨자가 위첨자로", |c| c.subscript = true, |c| c.superscript = true),
        ("음영이 사라짐", |c| c.shade_color = 0x0000_FFFF, |_| {}),
        ("음영 색", |c| c.shade_color = 0x0000_FFFF, |c| c.shade_color = 0x00D9_D9D9),
        ("없음이 흰 음영으로", |_| {}, |c| c.shade_color = 0x00FF_FFFF),
        ("밑줄 모양", |c| {
            c.underline_type = UnderlineType::Bottom;
            c.underline_shape = 7;
        }, |c| c.underline_type = UnderlineType::Bottom),
        ("밑줄 색", |c| {
            c.underline_type = UnderlineType::Bottom;
            c.underline_color = 0x0000_00FF;
        }, |c| c.underline_type = UnderlineType::Bottom),
    ];
    for hwpx in [false, true] {
        let o = format_fixture(hwpx);
        let made = |set: Set| {
            let mut core = DocumentCore::from_bytes(&o).expect("열기");
            let doc = core.document_mut();
            let base = doc.sections[0].paragraphs[1].char_shapes[0].char_shape_id as usize;
            let mut cs = doc.doc_info.char_shapes[base].clone();
            (cs.raw_data, cs.strike_shape, cs.shade_color) = (None, 0, 0xFFFF_FFFF);
            set(&mut cs);
            doc.doc_info.char_shapes.push(cs);
            doc.doc_info.raw_stream = None;
            let id = doc.doc_info.char_shapes.len() as u32 - 1;
            doc.sections[0].raw_stream = None;
            doc.sections[0].paragraphs[1].apply_char_shape_range(0, 3, id);
            if hwpx { core.export_hwpx_native() } else { core.export_hwp_native() }.expect("내보내기")
        };
        let mut e = open(&o);
        let snap = e.export_for_save().expect("내보내기");
        for (name, want, left) in cases {
            let (good, bad) = (made(want), made(left));
            let shapes = format_expect(&DocumentCore::from_bytes(&good).expect("열기"));
            verify(&good, &good, &snap.text, &snap.pictures, &shapes)
                .unwrap_or_else(|f| panic!("hwpx={hwpx} {name}: 멀쩡한 저장본을 거절했다 {f:?}"));
            match verify(&bad, &good, &snap.text, &snap.pictures, &shapes) {
                Err(VerifyFailure::Format { index }) => assert_eq!(index, 1, "hwpx={hwpx} {name}"),
                other => panic!("hwpx={hwpx} {name}: {other:?}"),
            }
        }
    }
}

/// 화면과 파일에서 뜻이 같은 값은 같은 줄이다: 꺼진 취소선·밑줄의 모양과 색, '없음'의 여러 꼴.
#[test]
fn walk_ignores_values_that_mean_nothing() {
    let mut core = DocumentCore::from_bytes(&format_fixture(false)).expect("열기");
    let id = core.document().sections[0].paragraphs[1].char_shapes[0].char_shape_id as usize;
    core.document_mut().doc_info.char_shapes[id].shade_color = 0xFFFF_FFFF;
    let before = format_walk(&core);
    let cs = &mut core.document_mut().doc_info.char_shapes[id];
    (cs.strike_shape, cs.strike_color, cs.underline_shape, cs.underline_color) = (15, 0xFF, 7, 0xFF);
    cs.shade_color = 0xFF00_0000;
    assert_eq!(format_walk(&core), before);
}

#[test]
fn verify_catches_lost_para_value_and_style_name() {
    let o = format_fixture(false);
    let mut e = open(&o);
    e.apply(&[paras(body(2, 0), body(2, 0), center())], 1_000).expect("가운데");
    let snap = e.export_for_save().expect("내보내기");
    match verify(&o, &snap.r1, &snap.text, &snap.pictures, &snap.shapes) {
        Err(VerifyFailure::Format { index }) => assert_eq!(index, 2),
        other => panic!("{other:?}"),
    }
    // 스타일 이름이 다른 가짜 기대값.
    let (snap, out) = save_ok(&mut e);
    let mut fake = snap.shapes.clone();
    let cut = fake.lines[4].rfind('/').unwrap();
    fake.lines[4].truncate(cut);
    fake.lines[4].push_str("/다른 이름");
    assert_eq!(
        verify(&out, &snap.r1, &snap.text, &snap.pictures, &fake).unwrap_err(),
        VerifyFailure::Format { index: 4 }
    );
}

#[test]
fn verify_catches_out_of_range_ref() {
    for hwpx in [false, true] {
        let o = format_fixture(hwpx);
        let mut e = open(&o);
        e.apply(&[chars(body(1, 0), body(1, 3), bold())], 1_000).expect("굵게");
        let (snap, _) = save_ok(&mut e);
        // 문단이 개수 이상의 문단 모양·글자 모양·스타일을 가리키는 가짜.
        type Hack = fn(&mut DocumentCore);
        let hacks: [(&str, Hack); 3] = [
            ("문단 모양", |c| {
                let n = c.document().doc_info.para_shapes.len();
                c.document_mut().sections[0].paragraphs[1].para_shape_id = n as u16;
            }),
            ("글자 모양", |c| {
                let n = c.document().doc_info.char_shapes.len();
                c.document_mut().sections[0].paragraphs[1].char_shapes[0].char_shape_id = n as u32;
            }),
            ("스타일", |c| {
                let n = c.document().doc_info.styles.len();
                c.document_mut().sections[0].paragraphs[1].style_id = n as u8;
            }),
        ];
        for (name, hack) in hacks {
            let mut core = DocumentCore::from_bytes(&format_fixture(hwpx)).expect("열기");
            hack(&mut core);
            assert!(format_bad_refs(&core) > 0, "{name}");
            if hwpx {
                // hwpx 쓰기는 범위 밖 참조를 스스로 거절해 바이트로 만들 수 없다. 모형 검사만 한다.
                continue;
            }
            let bytes = core.export_hwp_native().expect("내보내기");
            match verify(&bytes, &snap.r1, &snap.text, &snap.pictures, &snap.shapes) {
                Err(VerifyFailure::Refs) => {}
                other => panic!("hwpx={hwpx} {name}: {other:?}"),
            }
        }
    }
}

#[test]
fn refs_cover_fonts_style_targets_and_heads() {
    let core = DocumentCore::from_bytes(&format_fixture_with(false, true)).expect("열기");
    assert_eq!(format_bad_refs(&core), 0);
    let mut c = core;
    // 글자 모양의 한글 글꼴 번호가 개수 이상이다.
    let n = c.document().doc_info.font_faces[0].len();
    c.document_mut().doc_info.char_shapes[0].font_ids[0] = n as u16;
    assert!(format_bad_refs(&c) > 0);
    let mut c = DocumentCore::from_bytes(&format_fixture_with(false, true)).expect("열기");
    let n = c.document().doc_info.para_shapes.len();
    c.document_mut().doc_info.styles[1].para_shape_id = n as u16;
    assert!(format_bad_refs(&c) > 0);
    let mut c = DocumentCore::from_bytes(&format_fixture_with(false, true)).expect("열기");
    let ps = &mut c.document_mut().doc_info.para_shapes[0];
    ps.head_type = rhwp::model::style::HeadType::Number;
    ps.numbering_id = 1;
    assert_eq!(format_bad_refs(&c), 0);
    let n = c.document().doc_info.numberings.len();
    c.document_mut().doc_info.para_shapes[0].numbering_id = n as u16 + 1;
    assert!(format_bad_refs(&c) > 0);
}

#[test]
fn verify_passes_for_all_format_saves() {
    for hwpx in [false, true] {
        let cases: Vec<(&str, Vec<EditCmd>)> = vec![
            ("굵게", vec![chars(body(1, 0), body(1, 3), bold())]),
            ("기울임·색", vec![
                chars(body(1, 2), body(1, 5), CharProps { italic: Some(true), ..CharProps::default() }),
                chars(body(3, 0), body(3, 2), CharProps { color: Some("#ff0000".into()), ..CharProps::default() }),
            ]),
            ("크기", vec![chars(body(1, 0), body(1, 3), CharProps { size: Some(2000), ..CharProps::default() })]),
            ("밑줄·자간·장평", vec![chars(
                body(2, 0),
                body(2, 3),
                CharProps { underline: Some(true), spacing: Some(5), ratio: Some(90), ..CharProps::default() },
            )]),
            ("가운데·줄 간격", vec![
                paras(body(2, 0), body(2, 0), center()),
                paras(body(3, 0), body(3, 0), ParaProps { line_spacing: Some(LineSpacing::Fixed(2000)), ..ParaProps::default() }),
            ]),
            ("들여쓰기·여백·간격", vec![paras(
                body(4, 0),
                body(5, 0),
                ParaProps { indent: Some(1000), margin_left: Some(2000), space_before: Some(500), ..ParaProps::default() },
            )]),
            ("칸 안 굵게·가운데", vec![
                chars(cell(0, 0), cell(0, 4), bold()),
                paras(cell(1, 0), cell(1, 0), center()),
            ]),
            ("여러 문단 범위", vec![chars(body(1, 2), body(3, 3), bold())]),
        ];
        for (name, cmds) in cases {
            let mut e = open(&format_fixture(hwpx));
            for (k, c) in cmds.into_iter().enumerate() {
                e.apply(&[c], 1_000 + 20_000 * k as u64).unwrap_or_else(|er| panic!("{name}: {er:?}"));
            }
            let (snap, _) = save_ok(&mut e);
            assert_ne!(snap.shapes.lines, walk_of(&format_fixture(hwpx)), "{name}: 모양이 바뀌었다");
        }

        // 스타일, 번호·글머리표 수준.
        let mut e = open(&format_fixture_with(hwpx, true));
        let sid = other_style(&e, 1);
        e.apply(&[EditCmd::ApplyStyle { start: body(1, 0), end: body(1, 0), style: sid }], 1_000).expect("스타일");
        e.apply(
            &[paras(body(2, 0), body(2, 0), ParaProps { head: Some(HeadSet::Bullet(1)), ..ParaProps::default() })],
            20_000,
        )
        .expect("글머리표");
        e.apply(
            &[paras(body(3, 0), body(3, 0), ParaProps { head: Some(HeadSet::Number(1)), ..ParaProps::default() })],
            40_000,
        )
        .expect("번호");
        let (snap, _) = save_ok(&mut e);
        assert!(snap.shapes.lines[2].contains("|bullet:"), "{}", snap.shapes.lines[2]);
        assert!(snap.shapes.lines[3].contains("|number:"), "{}", snap.shapes.lines[3]);

        // 모양을 바꿨다가 되돌린 저장(꼬리 모양을 잘라 냄): 모양 번호는 달라도 값은 처음과 같다.
        let o = format_fixture(hwpx);
        let mut e = open(&o);
        e.apply(&[chars(body(1, 0), body(1, 3), bold())], 1_000).expect("굵게");
        e.apply(&[paras(body(2, 0), body(2, 0), center())], 20_000).expect("가운데");
        e.undo(40_000).expect("되돌리기").expect("기록");
        e.undo(60_000).expect("되돌리기").expect("기록");
        let (snap, _) = save_ok(&mut e);
        assert_eq!(snap.shapes.lines, walk_of(&o), "hwpx={hwpx}");
    }
}

#[test]
fn style_name_survives() {
    for hwpx in [false, true] {
        let o = format_fixture(hwpx);
        let mut e = open(&o);
        let sid = other_style(&e, 3);
        let name = e.core_for_test().document().doc_info.styles[sid as usize].local_name.clone();
        e.apply(&[EditCmd::ApplyStyle { start: body(3, 0), end: body(3, 0), style: sid }], 1_000).expect("스타일");
        let (snap, out) = save_ok(&mut e);
        let line = &snap.shapes.lines[3];
        assert!(line.ends_with(&format!("/{name}")), "{line}");
        let back = walk_of(&out);
        assert_eq!(back[3], *line, "hwpx={hwpx}");
        assert_ne!(back[3], walk_of(&o)[3], "스타일 이름이 바뀌었다");
    }
}

#[test]
fn walk_is_empty_free_and_panic_free_for_empty_paragraph() {
    // 글자가 없는 문단도 한 줄이다(첫 구간 모양을 적는다).
    let core = DocumentCore::from_bytes(&format_fixture(false)).expect("열기");
    let walk = format_walk(&core);
    let texts = text_walk(&core);
    assert_eq!(walk.len(), texts.len());
    for (t, l) in texts.iter().zip(&walk) {
        assert_eq!(t.is_empty(), l.starts_with('∅'), "{t:?} / {l}");
    }
    assert!(texts.iter().any(String::is_empty), "빈 문단이 있는 문서");
}

/// 받은 파일에 처음부터 깨진 문단 모양 참조가 하나 있는 hwp(바이트로 만든 가짜). 깨진 문단은 `bad_para`.
fn broken_hwp(bad_para: usize) -> Vec<u8> {
    let mut core = DocumentCore::from_bytes(&format_fixture(false)).expect("열기");
    let n = core.document().doc_info.para_shapes.len();
    core.document_mut().sections[0].paragraphs[bad_para].para_shape_id = n as u16;
    core.export_hwp_native().expect("내보내기")
}

/// `bytes`에서 문단 `para`의 문단 모양 참조를 하나 더 깨뜨린 hwp.
fn break_more(bytes: &[u8], para: usize) -> Vec<u8> {
    let mut core = DocumentCore::from_bytes(bytes).expect("열기");
    let n = core.document().doc_info.para_shapes.len();
    core.document_mut().sections[0].paragraphs[para].para_shape_id = n as u16;
    core.export_hwp_native().expect("내보내기")
}

#[test]
fn refs_already_broken_in_received_file_do_not_block_text_save() {
    let o = broken_hwp(4);
    let mut e = open(&o);
    assert_eq!(format_bad_refs(e.core_for_test()), 1);
    // 깨진 문단 밖을 글만 고쳐 저장한다: 수가 같아 통과한다.
    e.apply(&[EditCmd::InsertText { at: body(1, 0), text: "가".into() }], 1_000).expect("글");
    let (snap, out) = merged(&mut e);
    assert_eq!(snap.shapes.bad_refs, 1);
    verify(&out, &snap.r1, &snap.text, &snap.pictures, &snap.shapes).expect("처음부터 있던 깨진 참조는 눈감는다");
    // 모양도 바꾼다(굵게): 깨진 문단은 `?`로 양쪽이 같다.
    let mut e = open(&o);
    e.apply(&[chars(body(1, 0), body(1, 3), bold())], 1_000).expect("굵게");
    let (snap, out) = merged(&mut e);
    verify(&out, &snap.r1, &snap.text, &snap.pictures, &snap.shapes).expect("검증");
    assert!(snap.shapes.lines[4].contains("/?/"), "{}", snap.shapes.lines[4]);

    // 저장본의 참조를 하나 더 깨뜨린 가짜는 걸린다.
    let worse = break_more(&out, 3);
    assert_eq!(
        verify(&worse, &snap.r1, &snap.text, &snap.pictures, &snap.shapes).unwrap_err(),
        VerifyFailure::Refs
    );
    // 멀쩡한 문서에서 하나 깨뜨려도 걸린다.
    let fine = format_fixture(false);
    let mut e = open(&fine);
    e.apply(&[chars(body(1, 0), body(1, 3), bold())], 1_000).expect("굵게");
    let (snap, _) = save_ok(&mut e);
    assert_eq!(snap.shapes.bad_refs, 0);
    let broke = break_more(&fine, 3);
    assert!(matches!(
        verify(&broke, &snap.r1, &snap.text, &snap.pictures, &snap.shapes),
        Err(VerifyFailure::Refs)
    ));
}
