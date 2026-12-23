//! 두 번째 바퀴 N5 ②: 머리말·꼬리말의 글 고치기(넣기·지우기·바꾸기·나누기·합치기·조합), 되돌리기, 저장.
//! `cargo test -p bitgeul-core --all-features --test zone_edit`
//!
//! 저장은 제품과 같은 길이다(내보내기 → 병합 → 단위 검사 → 검증). 화면은 연 직후가 아니라 고치지 않고 다시 조판한 화면과 견준다.
//! 안쪽만 열린 첫 문단은 `tests/section_head.rs`, 연 명령 밖의 거절은 `tests/zone.rs`에 있다.
#![cfg(feature = "testkit")]

use std::io::Cursor;
use std::sync::Arc;

use bitgeul_core::engine::DocEngine;
use bitgeul_core::preserve::records::{
    cfb_streams, compressed, parse_recs, plain, TAG_CTRL_HEADER, TAG_PARA_HEADER, TAG_PARA_LINE_SEG,
};
use bitgeul_core::preserve::{merge, note_walk, text_walk, verify, verify_units, PreserveOptions};
use bitgeul_core::protocol::{CaretZone, CellStep, EditCmd, EditResult, ErrorCode, MarginKind, TextPos};
use bitgeul_core::testkit::{edit_fixture, picture_fixture, zone_fixture, EditFixture};
use rhwp::model::control::Control;
use rhwp::model::paragraph::{CharShapeRef, Paragraph};
use rhwp::DocumentCore;

const TAGS: &str = "/RhwpLineSegTags";
const BOTH: u8 = 0;
const EVEN: u8 = 1;
const ODD: u8 = 2;

// ---- 시험 문서 ----

/// 구역 `s`의 `n`째 머리말(`header`가 거짓이면 꼬리말)이 있는 (문단, 컨트롤). 문단 차례, 컨트롤 차례로 센다.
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

fn inner_mut(core: &mut DocumentCore, s: usize, header: bool, n: usize) -> &mut Vec<Paragraph> {
    let (p, c) = place(core, s, header, n);
    let sec = &mut core.document_mut().sections[s];
    sec.raw_stream = None;
    match &mut sec.paragraphs[p].controls[c] {
        Control::Header(h) => &mut h.paragraphs,
        Control::Footer(f) => &mut f.paragraphs,
        _ => panic!("머리말·꼬리말이 아님"),
    }
}

/// 머리말을 만들고 문단마다 글을 넣는다.
fn make(core: &mut DocumentCore, header: bool, apply: u8, texts: &[&str]) {
    core.create_header_footer_native(0, header, apply).expect("만들기");
    for (i, t) in texts.iter().enumerate() {
        if i > 0 {
            let end = texts[i - 1].chars().count();
            core.split_paragraph_in_header_footer_native(0, header, apply, i - 1, end, None).expect("나누기");
        }
        core.insert_text_in_header_footer_native(0, header, apply, i, 0, t).expect("글");
    }
}

/// 내보낸다. 머리말·꼬리말의 줄 배치를 rhwp 계산과 다르게 바꾸고 rhwp의 줄 배치 표지를 빼, 한/글이 쓴 문서처럼 만든다.
fn export(mut core: DocumentCore, hwpx: bool) -> Vec<u8> {
    for sec in &mut core.document_mut().sections {
        sec.raw_stream = None;
        for c in sec.paragraphs.iter_mut().flat_map(|p| &mut p.controls) {
            let paras = match c {
                Control::Header(h) => &mut h.paragraphs,
                Control::Footer(f) => &mut f.paragraphs,
                _ => continue,
            };
            for l in paras.iter_mut().flat_map(|p| &mut p.line_segs) {
                l.line_height += 300;
                l.text_height += 300;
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

/// 본문 글과 머리말 세 문단("머 첫째", "머 둘째", "머 셋째"), 꼬리말 세 문단("꼬 …").
fn three(hwpx: bool) -> Vec<u8> {
    let mut core = DocumentCore::from_bytes(&edit_fixture(EditFixture::Plain { pages: 3 })).expect("열기");
    for (header, k) in [(true, "머"), (false, "꼬")] {
        make(&mut core, header, BOTH, &texts_of(k).iter().map(String::as_str).collect::<Vec<_>>());
    }
    export(core, hwpx)
}

fn texts_of(k: &str) -> [String; 3] {
    ["첫째", "둘째", "셋째"].map(|t| format!("{k} {t}"))
}

// ---- 도우미 ----

fn open(o: &[u8]) -> DocEngine {
    DocEngine::open(o).expect("열기")
}

/// 구역 0의 첫 머리말·꼬리말 안 자리.
fn at(e: &DocEngine, header: bool, para: u32, offset: u32) -> TextPos {
    nth(e, header, 0, para, offset)
}

fn nth(e: &DocEngine, header: bool, n: usize, para: u32, offset: u32) -> TextPos {
    let (p, c) = place(e.core_for_test(), 0, header, n);
    TextPos { section: 0, para: p as u32, offset, cell: vec![CellStep { control: c as u32, cell: 0, para }] }
}

fn body(para: u32, offset: u32) -> TextPos {
    TextPos { section: 0, para, offset, cell: vec![] }
}

fn insert(at: TextPos, text: &str) -> EditCmd {
    EditCmd::InsertText { at, text: text.into() }
}

fn texts(e: &DocEngine, header: bool) -> Vec<String> {
    nth_texts(e, header, 0)
}

fn nth_texts(e: &DocEngine, header: bool, n: usize) -> Vec<String> {
    let core = e.core_for_test();
    let (p, c) = place(core, 0, header, n);
    inner(&core.document().sections[0].paragraphs[p].controls[c]).iter().map(|p| p.text.clone()).collect()
}

fn save(e: &mut DocEngine) -> Vec<u8> {
    let snap = e.export_for_save().expect("내보내기");
    let (out, _) = merge(&snap.base, &snap.r1, &snap.journal, &PreserveOptions::default()).expect("병합");
    verify_units(&snap.base, &out, &snap.r1, &snap.journal).expect("단위 검사");
    verify(&out, &snap.r1, &snap.text, &snap.pictures, &snap.shapes).expect("검증");
    out
}

/// 쪽마다의 그림. 잘라내기 이름(`body-clip-…`)의 번호는 뺀다: 그 쪽의 몇째 마디인가일 뿐이고, 같은 모양이어도 글 조각의 수가
/// 다르면 달라진다.
fn screen(e: &mut DocEngine) -> Vec<String> {
    let plain = |svg: Arc<str>| {
        let mut parts = svg.split("body-clip-");
        let first = parts.next().unwrap_or_default().to_string();
        parts.fold(first, |all, x| all + "body-clip-" + x.trim_start_matches(|c: char| c.is_ascii_digit()))
    };
    (0..e.page_count()).map(|p| plain(e.render_svg(p).expect("그리기"))).collect()
}

/// 고치지 않고 모든 구역을 다시 조판한 화면. 봉인을 떼고 조판해 막 연 문서와 같은 규칙으로 짠다(남겨 두면 rhwp가 저장본까지 고친
/// 문서로 보고 본문의 세로 자리를 다르게 놓는다).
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

/// 머리말·꼬리말 밖의 글과 머리말·꼬리말·각주의 글.
fn walks(e: &DocEngine) -> (Vec<String>, Vec<String>) {
    (text_walk(e.core_for_test()), note_walk(e.core_for_test()))
}

fn code(r: Result<EditResult, bitgeul_core::engine::EngineError>) -> ErrorCode {
    r.expect_err("막음").code
}

// ---- 명령과 되돌리기 ----

struct Case {
    what: &'static str,
    cmds: Vec<EditCmd>,
    texts: Vec<String>,
    caret: (u32, u32),
}

/// 세 문단("{k} 첫째", "{k} 둘째", "{k} 셋째")에 하는 일들.
fn cases(e: &DocEngine, header: bool, k: &str) -> Vec<Case> {
    let p = |para, offset| at(e, header, para, offset);
    let del = |a: (u32, u32), b: (u32, u32)| vec![EditCmd::DeleteRange { from: p(a.0, a.1), to: p(b.0, b.1) }];
    let replace = |text: &str| {
        vec![EditCmd::ReplaceRange { start: p(1, 2), end: p(1, 4), text: text.into(), expect: "둘째".into() }]
    };
    let [a, b, c] = texts_of(k);
    let case = |what, cmds, texts: &[&str], caret| Case { what, cmds, texts: texts.iter().map(|t| t.to_string()).collect(), caret };
    vec![
        case("넣기", vec![insert(p(0, 1), "리말\t")], &[&format!("{k}리말\t 첫째"), &b, &c], (0, 4)),
        case("지우기", del((0, 1), (0, 3)), &[&format!("{k}째"), &b, &c], (0, 1)),
        case("여러 문단 지우기", del((0, 2), (2, 2)), &[&format!("{k} 셋째")], (0, 2)),
        case("모두 지우기", del((0, 0), (2, 4)), &[""], (0, 0)),
        case("경계 지우기", del((0, 4), (1, 0)), &[&format!("{a}{b}"), &c], (0, 4)),
        case("바꾸기", replace("두 번째"), &[&a, &format!("{k} 두 번째"), &c], (1, 6)),
        case("빈 글로 바꾸기", replace(""), &[&a, &format!("{k} "), &c], (1, 2)),
        case("나누기", vec![EditCmd::SplitParagraph { at: p(1, 1) }], &[&a, k, " 둘째", &c], (2, 0)),
        case("끝에서 나누기", vec![EditCmd::SplitParagraph { at: p(2, 4) }], &[&a, &b, &c, ""], (3, 0)),
        case("합치기", vec![EditCmd::JoinWithPrevious { at: p(2, 0) }], &[&a, &format!("{b}{c}")], (1, 4)),
        case(
            "여러 문단 붙여넣기",
            vec![
                insert(p(0, 4), "가"),
                EditCmd::SplitParagraph { at: p(0, 5) },
                insert(p(1, 0), "나"),
                EditCmd::SplitParagraph { at: p(1, 1) },
                insert(p(2, 0), "다"),
            ],
            &[&format!("{a}가"), "나", "다", &b, &c],
            (2, 1),
        ),
    ]
}

/// 글이 바뀌고 저장본에 들어간다. 되돌리면 글·화면·저장본이 받은 것과 같고, 다시 하면 되돌리기 전과 같다.
#[test]
fn text_commands_are_saved_and_undone() {
    for hwpx in [false, true] {
        let o = three(hwpx);
        let first = laid(&mut open(&o));
        for (header, k, other) in [(true, "머", "꼬"), (false, "꼬", "머")] {
            for case in cases(&open(&o), header, k) {
                let what = format!("{} hwpx={hwpx} header={header}", case.what);
                let mut e = open(&o);
                let (start, walk) = (at(&e, header, 0, 0), walks(&e));
                let r = e.apply(&case.cmds, 0).expect(&what);
                assert_eq!(texts(&e, header), case.texts, "{what}");
                assert_eq!(texts(&e, !header), texts_of(other), "{what}: 다른 자리");
                assert_eq!(walks(&e).0, walk.0, "{what}: 본문");
                assert_eq!(r.caret.pos, at(&e, header, case.caret.0, case.caret.1), "{what}");
                assert_eq!(r.caret.zone, Some(if header { CaretZone::Header } else { CaretZone::Footer }), "{what}");

                let (out, shown) = (save(&mut e), screen(&mut e));
                let mut re = open(&out);
                assert_eq!(texts(&re, header), case.texts, "{what}: 저장본");
                assert_eq!(walks(&re), walks(&e), "{what}: 저장본");
                assert_eq!(laid(&mut re), shown, "{what}: 저장본의 화면");

                let back = undo(&mut e);
                assert_eq!(back.caret.pos.cell[0].control, start.cell[0].control, "{what}: 되돌린 커서");
                assert_eq!(walks(&e), walk, "{what}: 되돌리기");
                assert_eq!(screen(&mut e), first, "{what}: 되돌린 화면");
                assert_eq!(save(&mut e), o, "{what}: 되돌린 저장본");

                e.redo(0).expect("다시 하기").expect("다시 할 것");
                assert_eq!(texts(&e, header), case.texts, "{what}: 다시 하기");
                assert_eq!((save(&mut e), screen(&mut e)), (out, shown), "{what}: 다시 한 저장본과 화면");
                undo(&mut e);
                assert_eq!(save(&mut e), o, "{what}: 두 번째로 되돌린 저장본");
            }
        }
    }
}

/// 바꾸거나 여러 문단을 지워도 남은 글과 새 글의 모양은 본문과 같은 규칙이다: 새 글은 바꾼 글의 모양을 잇는다.
#[test]
fn replaced_text_keeps_the_old_shape() {
    for hwpx in [false, true] {
        let mut core = DocumentCore::from_bytes(&three(false)).expect("열기");
        let shapes = core.document().doc_info.char_shapes.len() as u32;
        assert!(shapes > 1, "글자 모양 둘 이상");
        let p = &mut inner_mut(&mut core, 0, true, 0)[1];
        let base = p.char_shapes[0].char_shape_id;
        let other = (0..shapes).find(|i| *i != base).expect("다른 모양");
        let start = p.char_offsets[2];
        p.char_shapes.push(CharShapeRef { start_pos: start, char_shape_id: other });
        let mut e = open(&export(core, hwpx));
        let cmd = EditCmd::ReplaceRange { start: at(&e, true, 1, 2), end: at(&e, true, 1, 4), text: "새 글자".into(), expect: "둘째".into() };
        e.apply(&[cmd], 0).expect("바꾸기");
        let ids = |e: &DocEngine| -> Vec<Option<u32>> {
            let core = e.core_for_test();
            let (p, c) = place(core, 0, true, 0);
            let q = &inner(&core.document().sections[0].paragraphs[p].controls[c])[1];
            (0..q.text.chars().count()).map(|i| q.char_shape_id_at(i)).collect()
        };
        let got = ids(&e);
        assert_eq!(got.len(), 6);
        assert!(got[..2].iter().all(|i| *i == got[0]) && got[2..].iter().all(|i| *i == got[2]) && got[0] != got[2], "hwpx={hwpx}: {got:?}");
        assert_eq!(ids(&open(&save(&mut e))), got, "hwpx={hwpx}: 저장본");
    }
}

/// 이어 친 40자는 되돌리기 한 번에 사라지고 그 앞의 기록은 남는다.
#[test]
fn forty_letters_vanish_in_one_undo() {
    for hwpx in [false, true] {
        let o = three(hwpx);
        let mut e = open(&o);
        let first = laid(&mut open(&o));
        e.apply(&[insert(body(1, 0), "앞")], 0).expect("본문 넣기");
        let before = walks(&e);
        for i in 0..40 {
            let p = at(&e, true, 0, 4 + i);
            e.apply(&[insert(p, "가")], 5_000 + u64::from(i) * 20).expect("이어 치기");
        }
        assert_eq!(texts(&e, true)[0], format!("머 첫째{}", "가".repeat(40)));
        let typed = (walks(&e), save(&mut e));
        let r = undo(&mut e);
        assert_eq!((walks(&e), &r.caret.pos), (before.clone(), &at(&e, true, 0, 4)), "hwpx={hwpx}");
        e.redo(0).expect("다시 하기").expect("다시 할 것");
        assert_eq!((walks(&e), save(&mut e)), typed, "hwpx={hwpx}: 다시 하기");
        undo(&mut e);
        assert_eq!(walks(&e), before, "hwpx={hwpx}");
        undo(&mut e);
        assert_eq!((screen(&mut e), save(&mut e)), (first, o), "hwpx={hwpx}");
        assert!(e.undo(0).expect("되돌리기").is_none(), "hwpx={hwpx}: 기록은 둘");
    }
}

/// 한 요청에 본문·머리말·꼬리말이 섞여도 되돌리기 한 번에 모두 돌아온다. 중간에 실패하면 앞 명령도 되돌린다.
#[test]
fn mixed_commands_go_back_together() {
    for hwpx in [false, true] {
        let o = three(hwpx);
        let mut e = open(&o);
        let walk = walks(&e);
        let (h, f) = (at(&e, true, 0, 0), at(&e, false, 1, 0));
        let mut cmds = vec![
            insert(h.clone(), "하나"),
            insert(h.clone(), "둘"),
            insert(f.clone(), "셋"),
            insert(body(1, 0), "넷"),
            insert(h.clone(), "다섯"),
        ];
        e.apply(&cmds, 0).expect("섞은 명령");
        assert_eq!((texts(&e, true)[0].as_str(), texts(&e, false)[1].as_str()), ("다섯둘하나머 첫째", "셋꼬 둘째"));
        undo(&mut e);
        assert_eq!((walks(&e), save(&mut e)), (walk.clone(), o.clone()), "hwpx={hwpx}");

        cmds.push(insert(TextPos { offset: 99, ..h }, "여섯"));
        assert_eq!(code(e.apply(&cmds, 0)), ErrorCode::BadPosition, "hwpx={hwpx}");
        assert_eq!((walks(&e), save(&mut e)), (walk.clone(), o.clone()), "hwpx={hwpx}: 실패");
        cmds.pop();
        for n in 0..cmds.len() {
            e.fail_after_for_test(n);
            assert_eq!(code(e.apply(&cmds, 0)), ErrorCode::EditFailed, "hwpx={hwpx} {n}");
            assert_eq!((walks(&e), save(&mut e)), (walk.clone(), o.clone()), "hwpx={hwpx} {n}: 실패");
        }
    }
}

/// 첫 문단에서 합치기와 빈 글 넣기는 할 일이 없다. 문서에 없는 자리와 두 자리에 걸친 범위는 거절한다.
#[test]
fn nothing_to_do_and_bad_places() {
    for hwpx in [false, true] {
        let o = three(hwpx);
        let mut e = open(&o);
        let p = |para, offset| at(&open(&o), true, para, offset);
        for cmd in [
            EditCmd::JoinWithPrevious { at: p(0, 0) },
            insert(p(1, 2), ""),
            EditCmd::DeleteRange { from: p(1, 2), to: p(1, 2) },
        ] {
            e.apply(std::slice::from_ref(&cmd), 0).expect("할 일 없음");
        }
        assert_eq!((e.revision(), e.undo(0).expect("되돌리기").is_none()), (0, true), "hwpx={hwpx}");
        let replace = |a, b, expect: &str| EditCmd::ReplaceRange { start: p(1, a), end: p(1, b), text: "나".into(), expect: expect.into() };
        for cmd in [
            insert(p(0, 5), "가"),
            insert(p(3, 0), "가"),
            EditCmd::SplitParagraph { at: p(2, 5) },
            EditCmd::JoinWithPrevious { at: p(3, 0) },
            EditCmd::DeleteRange { from: p(0, 0), to: p(2, 5) },
            EditCmd::DeleteRange { from: p(0, 0), to: p(3, 0) },
            EditCmd::DeleteRange { from: p(1, 0), to: p(0, 1) },
            EditCmd::DeleteRange { from: p(0, 0), to: at(&e, false, 0, 1) },
            EditCmd::DeleteRange { from: p(0, 0), to: body(1, 1) },
            replace(2, 4, "셋째"),
            replace(2, 9, "둘째"),
        ] {
            assert_eq!(code(e.apply(std::slice::from_ref(&cmd), 0)), ErrorCode::BadPosition, "hwpx={hwpx} {cmd:?}");
        }
        assert_eq!((texts(&e, true), e.revision(), save(&mut e)), (texts_of("머").to_vec(), 0, o), "hwpx={hwpx}");
    }
}

// ---- 어느 머리말인가 ----

/// 문단 `p`의 맨 앞에 구역 첫 머리말의 사본(글만 `text`)을 하나 더 놓는다.
fn add_copy(core: &mut DocumentCore, p: usize, text: &str) {
    let (hp, hc) = place(core, 0, true, 0);
    let mut copy = core.document().sections[0].paragraphs[hp].controls[hc].clone();
    let Control::Header(h) = &mut copy else { unreachable!() };
    h.paragraphs = vec![Paragraph::default()];
    h.paragraphs[0].insert_text_at(0, text);
    core.insert_new_number_native(0, p, 0, 1).expect("자리 만들기");
    let para = &mut core.document_mut().sections[0].paragraphs[p];
    let c = para.controls.iter().position(|c| matches!(c, Control::NewNumber(_))).expect("새 번호");
    para.controls[c] = copy;
}

/// 같은 종류·같은 적용 쪽이 한 구역에 둘이면 rhwp는 앞엣것만 고친다. 뒤엣것은 고치기 전에 거절한다.
#[test]
fn the_second_of_the_same_kind_is_refused() {
    for hwpx in [false, true] {
        let mut core = DocumentCore::from_bytes(&three(false)).expect("열기");
        add_copy(&mut core, 2, "뒤 머리말");
        let o = export(core, hwpx);
        let mut e = open(&o);
        let second = nth(&e, true, 1, 0, 0);
        assert_eq!(nth_texts(&e, true, 1), ["뒤 머리말"]);
        // 들어갈 때 이미 알린다: 뒤엣것이 걸린 쪽은 `later`이고 앞엣것이 걸린 쪽은 아니다.
        for page in 0..3 {
            let z = e.zone_info(page, MarginKind::Header, None).expect("묻기");
            let is_second = z.caret.expect("자리").pos.para == second.para;
            assert_eq!((z.later, z.locked), (is_second, is_second), "hwpx={hwpx} {page}쪽");
        }
        assert!(e.zone_info(2, MarginKind::Header, None).expect("묻기").later, "hwpx={hwpx} 뒤엣것이 보이는 쪽이 있다");
        let end = TextPos { offset: 1, ..second.clone() };
        for cmd in [
            insert(second.clone(), "가"),
            EditCmd::DeleteRange { from: second.clone(), to: end.clone() },
            EditCmd::ReplaceRange { start: second.clone(), end, text: "가".into(), expect: "뒤".into() },
            EditCmd::SplitParagraph { at: second.clone() },
            EditCmd::JoinWithPrevious { at: second.clone() },
        ] {
            assert_eq!(code(e.apply(std::slice::from_ref(&cmd), 0)), ErrorCode::ZoneUnsupported, "hwpx={hwpx} {cmd:?}");
        }
        assert_eq!(code(e.compose(&second, "ㄱ")), ErrorCode::ZoneUnsupported, "hwpx={hwpx}");
        assert_eq!((texts(&e, true), nth_texts(&e, true, 1)), (texts_of("머").to_vec(), vec!["뒤 머리말".into()]), "hwpx={hwpx}");
        // 앞엣것은 되고 뒤엣것은 그대로다.
        let p = at(&e, true, 0, 0);
        e.apply(&[insert(p, "앞")], 0).expect("앞엣것");
        assert_eq!((texts(&e, true)[0].as_str(), nth_texts(&e, true, 1)), ("앞머 첫째", vec!["뒤 머리말".into()]), "hwpx={hwpx}");
        let re = open(&save(&mut e));
        assert_eq!((texts(&re, true)[0].as_str(), nth_texts(&re, true, 1)), ("앞머 첫째", vec!["뒤 머리말".into()]), "hwpx={hwpx}");
        undo(&mut e);
        assert_eq!(save(&mut e), o, "hwpx={hwpx}");
    }
}

/// 홀수 쪽·짝수 쪽 머리말과 꼬리말이 함께 있어도 가리킨 것만 바뀐다.
#[test]
fn only_the_pointed_one_changes() {
    for hwpx in [false, true] {
        let mut core = DocumentCore::from_bytes(&edit_fixture(EditFixture::Plain { pages: 3 })).expect("열기");
        for (header, apply, t) in [(true, ODD, "홀수 머리"), (false, EVEN, "짝수 꼬리"), (true, EVEN, "짝수 머리"), (false, ODD, "홀수 꼬리")] {
            make(&mut core, header, apply, &[t]);
        }
        let o = export(core, hwpx);
        for (header, n) in [(true, 0), (true, 1), (false, 0), (false, 1)] {
            let mut e = open(&o);
            let all = |e: &DocEngine| [(true, 0), (true, 1), (false, 0), (false, 1)].map(|(h, n)| nth_texts(e, h, n).concat());
            let mut want = all(&e);
            let i = usize::from(!header) * 2 + n;
            let p = nth(&e, header, n, 0, 2);
            let end = TextPos { offset: 5, ..p.clone() };
            let cmds = [
                EditCmd::DeleteRange { from: p.clone(), to: end },
                insert(p.clone(), " 고침"),
                EditCmd::SplitParagraph { at: p },
            ];
            e.apply(&cmds, 0).expect("고치기");
            want[i] = format!("{} 고침", want[i].chars().take(2).collect::<String>());
            assert_eq!(all(&e), want, "hwpx={hwpx} {header} {n}");
            assert_eq!(all(&open(&save(&mut e))), want, "hwpx={hwpx} {header} {n}: 저장본");
            undo(&mut e);
            assert_eq!(save(&mut e), o, "hwpx={hwpx} {header} {n}");
        }
    }
}

/// 앞 구역에서 이어받은 머리말은 앞 구역 것을 고치면 뒤 구역의 쪽에서도 바뀐다.
#[test]
fn a_later_section_shows_the_edited_header() {
    for hwpx in [false, true] {
        let mut core = DocumentCore::from_bytes(&edit_fixture(EditFixture::TwoSections)).expect("열기");
        make(&mut core, true, BOTH, &["이어받는 글"]);
        let o = export(core, hwpx);
        let mut e = open(&o);
        let first = laid(&mut open(&o));
        let last = first.len() - 1;
        assert!(last >= 1, "두 쪽 이상");
        // 줄이 늘어 머리말이 본문 쪽으로 내려오는 것까지.
        for i in 0..12 {
            let p = at(&e, true, i, 0);
            e.apply(&[EditCmd::SplitParagraph { at: p }], 0).expect("나누기");
        }
        let shown = screen(&mut e);
        assert_ne!(shown[last], first[last], "hwpx={hwpx}: 뒤 구역의 쪽");
        assert_eq!(shown, laid(&mut e), "hwpx={hwpx}: 모두 다시 조판한 화면");
        for _ in 0..12 {
            undo(&mut e);
        }
        assert_eq!((screen(&mut e), save(&mut e)), (first, o), "hwpx={hwpx}");
    }
}

/// 꼬리말 여백이 다른 구역이 이어받은 꼬리말을 고친 화면은 저장본을 막 연 화면과 같다. 줄 배치 없이 저장된 꼬리말(`bare`)을 고치면
/// rhwp가 줄을 재 넣는데 hwpx의 저장본에는 그 줄이 없어, 그대로 두면 꼬리말의 아래 맞춤이 달라진다.
#[test]
fn an_edited_footer_sits_where_the_saved_one_does() {
    for (hwpx, bare) in [(false, false), (true, false), (true, true)] {
        let mut core = DocumentCore::from_bytes(&edit_fixture(EditFixture::TwoSections)).expect("열기");
        // 한/글이 쓴 hwpx에는 rhwp가 hwp에서 옮겼다는 표지가 없다.
        if hwpx {
            core = DocumentCore::from_bytes(&export(core, true)).expect("열기");
            core.document_mut().hwpx_aux_entries.retain(|(path, _)| path != rhwp::model::document::HWP5_ORIGIN_HWPX_MARKER_PATH);
        }
        make(&mut core, false, BOTH, &["아랫글"]);
        for c in core.document_mut().sections[0].paragraphs.iter_mut().flat_map(|p| &mut p.controls) {
            if let Control::Footer(f) = c {
                (f.list_attr, f.text_height) = (2 << 21, 4252);
            }
        }
        let other = &mut core.document_mut().sections[1];
        other.section_def.page_def.margin_footer = 1400;
        for c in other.paragraphs.iter_mut().flat_map(|p| &mut p.controls) {
            if let Control::SectionDef(d) = c {
                d.page_def.margin_footer = 1400;
            }
        }
        let o = if bare {
            inner_mut(&mut core, 0, false, 0).iter_mut().for_each(|p| p.line_segs.clear());
            core.export_hwpx_native().expect("hwpx 내보내기")
        } else {
            export(core, hwpx)
        };
        let mut e = open(&o);
        assert_eq!(inner_mut(&mut DocumentCore::from_bytes(&o).expect("열기"), 0, false, 0)[0].line_segs.is_empty(), bare);
        let p = at(&e, false, 0, 1);
        for (what, cmd) in [
            ("넣기", insert(p.clone(), "가")),
            ("지우기", EditCmd::DeleteRange { from: at(&e, false, 0, 0), to: p.clone() }),
            ("나누기", EditCmd::SplitParagraph { at: p.clone() }),
        ] {
            e.apply(&[cmd], 0).expect(what);
            let mut again = open(&save(&mut e));
            assert_eq!(screen(&mut again), screen(&mut e), "hwpx={hwpx} bare={bare} {what}");
            undo(&mut e);
            assert!(save(&mut e) == o, "hwpx={hwpx} bare={bare} {what}: 되돌리기");
        }
        // 조합하는 동안의 화면은 확정한 화면과 같다.
        e.compose(&p, "가").expect("조합");
        let composing = screen(&mut e);
        e.clear_composition().expect("비우기");
        e.apply(&[insert(p, "가")], 0).expect("확정");
        assert_eq!(screen(&mut e), composing, "hwpx={hwpx} bare={bare} 조합");
    }
}

// ---- 쪽 번호와 개체 ----

/// 쪽 번호 필드는 글자 하나처럼 지운다. 앞뒤에 글을 넣거나 나누어도 번호는 남는다.
#[test]
fn a_page_number_is_one_letter() {
    let numbers = |e: &DocEngine| {
        let core = e.core_for_test();
        let (p, c) = place(core, 0, true, 0);
        inner(&core.document().sections[0].paragraphs[p].controls[c])
            .iter()
            .map(|p| p.controls.iter().filter(|c| matches!(c, Control::AutoNumber(_))).count())
            .collect::<Vec<_>>()
    };
    for hwpx in [false, true] {
        let mut core = DocumentCore::from_bytes(&edit_fixture(EditFixture::Plain { pages: 3 })).expect("열기");
        make(&mut core, true, BOTH, &["- / -"]);
        core.insert_field_in_hf_native(0, true, 0, 0, 4, 2).expect("전체 쪽수");
        core.insert_field_in_hf_native(0, true, 0, 0, 2, 1).expect("쪽 번호");
        let o = export(core, hwpx);
        let first = laid(&mut open(&o));
        let e = open(&o);
        assert_eq!((numbers(&e), texts(&e, true)[0].chars().count()), (vec![2], 7), "hwpx={hwpx}");
        let p = |para, offset| at(&e, true, para, offset);
        let del = |a, b| EditCmd::DeleteRange { from: p(0, a), to: p(0, b) };
        for (what, cmds, left, len) in [
            ("쪽 번호 지우기", vec![del(2, 3)], vec![1], vec![6]),
            ("전체 쪽수 지우기", vec![del(5, 6)], vec![1], vec![6]),
            ("모두 지우기", vec![del(0, 7)], vec![0], vec![0]),
            ("앞에 넣기", vec![insert(p(0, 2), "가")], vec![2], vec![8]),
            ("뒤에 넣기", vec![insert(p(0, 3), "가")], vec![2], vec![8]),
            ("앞에서 나누기", vec![EditCmd::SplitParagraph { at: p(0, 2) }], vec![0, 2], vec![2, 5]),
            ("뒤에서 나누기", vec![EditCmd::SplitParagraph { at: p(0, 3) }], vec![1, 1], vec![3, 4]),
            ("나누고 합치기", vec![EditCmd::SplitParagraph { at: p(0, 3) }, EditCmd::JoinWithPrevious { at: p(1, 0) }], vec![2], vec![7]),
        ] {
            let what = format!("{what} hwpx={hwpx}");
            let mut e = open(&o);
            e.apply(&cmds, 0).expect(&what);
            let lens = |e: &DocEngine| texts(e, true).iter().map(|t| t.chars().count()).collect::<Vec<_>>();
            assert_eq!((numbers(&e), lens(&e)), (left.clone(), len.clone()), "{what}");
            let mut re = open(&save(&mut e));
            assert_eq!((numbers(&re), lens(&re)), (left, len), "{what}: 저장본");
            assert_eq!(laid(&mut re), screen(&mut e), "{what}: 저장본의 화면");
            undo(&mut e);
            assert_eq!((screen(&mut e), save(&mut e)), (first.clone(), o.clone()), "{what}: 되돌리기");
        }
        // 번호 글자가 든 범위는 바꾸지 않는다(지우고 넣는 것은 된다).
        let shown: String = texts(&e, true)[0].chars().skip(2).take(1).collect();
        let cmd = EditCmd::ReplaceRange { start: p(0, 2), end: p(0, 3), text: "3".into(), expect: shown };
        let mut e = open(&o);
        assert_eq!(code(e.apply(&[cmd], 0)), ErrorCode::BadPosition, "hwpx={hwpx}");
        assert_eq!(numbers(&e), [2], "hwpx={hwpx}");
    }
}

/// 범위 안의 표·그림은 머리말에서 지우지 않는다: 고치기 전에 거절한다. 범위의 끝에 붙은 것은 남는다.
#[test]
fn objects_in_the_range_are_not_deleted() {
    for hwpx in [false, true] {
        // 머리말 문단 0 "머리말 글", 문단 1 표. 끝에 문단 2를 더한다.
        let mut core = DocumentCore::from_bytes(&zone_fixture(false)).expect("열기");
        let paras = inner_mut(&mut core, 0, true, 0);
        let mut last = Paragraph::new_empty_like(&paras[0]);
        last.insert_text_at(0, "끝 문단");
        paras.push(last);
        let o = export(core, hwpx);
        let tables = |e: &DocEngine| {
            let core = e.core_for_test();
            let (p, c) = place(core, 0, true, 0);
            inner(&core.document().sections[0].paragraphs[p].controls[c])
                .iter()
                .map(|p| p.controls.iter().filter(|c| matches!(c, Control::Table(_))).count())
                .collect::<Vec<_>>()
        };
        let mut e = open(&o);
        assert_eq!(tables(&e), [0, 1, 0], "hwpx={hwpx}");
        let walk = walks(&e);
        let p = |para, offset| at(&open(&o), true, para, offset);
        let over = EditCmd::DeleteRange { from: p(0, 1), to: p(2, 1) };
        assert_eq!(code(e.apply(&[over], 0)), ErrorCode::ZoneUnsupported, "hwpx={hwpx}");
        assert_eq!((walks(&e), e.revision()), (walk, 0), "hwpx={hwpx}");
        for (what, cmd, left) in [
            ("앞 경계까지", EditCmd::DeleteRange { from: p(0, 1), to: p(1, 0) }, vec![1, 0]),
            ("뒤 경계부터", EditCmd::DeleteRange { from: p(1, 0), to: p(2, 1) }, vec![0, 1]),
            ("표 문단에 넣기", insert(p(1, 0), "표 앞"), vec![0, 1, 0]),
            ("표 문단 합치기", EditCmd::JoinWithPrevious { at: p(1, 0) }, vec![1, 0]),
        ] {
            let what = format!("{what} hwpx={hwpx}");
            let mut e = open(&o);
            let first = laid(&mut open(&o));
            e.apply(&[cmd], 0).expect(&what);
            assert_eq!(tables(&e), left, "{what}");
            let re = open(&save(&mut e));
            assert_eq!((tables(&re), walks(&re)), (left, walks(&e)), "{what}: 저장본");
            undo(&mut e);
            assert_eq!((screen(&mut e), save(&mut e)), (first, o.clone()), "{what}: 되돌리기");
        }
    }
}

/// hwp 저장본의 구역 0 머리말 문단마다 (그리기 개체가 있는가, 줄 배치의 줄 수, 문단 머리에 적힌 줄 수).
fn saved_lines(file: &[u8]) -> Vec<(bool, usize, u16)> {
    let s = cfb_streams(file).expect("CFB");
    let b = plain(&s, "/BodyText/Section0", compressed(&s).expect("압축")).expect("구역");
    let mut out = Vec::new();
    let mut in_head = false;
    for r in parse_recs(&b).expect("레코드") {
        let v = &b[r.body..r.end];
        match (r.tag, r.level) {
            (_, 0) => in_head = false,
            (TAG_CTRL_HEADER, 1) => in_head = v.starts_with(b"daeh"),
            (TAG_PARA_HEADER, 2) if in_head => out.push((false, 0, u16::from_le_bytes([v[16], v[17]]))),
            (TAG_PARA_LINE_SEG, 3) if in_head => out.last_mut().expect("문단").1 += v.len() / 36,
            (TAG_CTRL_HEADER, 3) if in_head && v.starts_with(b" osg") => out.last_mut().expect("문단").0 = true,
            _ => {}
        }
    }
    out
}

/// 한/글이 쓴 hwp에는 rhwp가 스스로 잰 줄이라는 표지를 남길 수 없어, 다시 열면 저장된 줄로 읽혀 개체 둘레의 글이 화면과 다른
/// 자리에 그려진다. 본문처럼 개체를 품은 문단을 고쳤을 때만 줄 배치를 빼고, 글만 있는 문단과 고치지 않은 문단은 둔다.
#[test]
fn lines_of_an_edited_object_paragraph_are_left_out() {
    let mut core = DocumentCore::from_bytes(&picture_fixture(false)).expect("열기");
    let is_picture = |p: &&Paragraph| p.controls.iter().any(|c| matches!(c, Control::Picture(_)));
    let mut picture = core.document().sections[0].paragraphs.iter().find(is_picture).expect("그림 문단").clone();
    // 글자처럼 놓인 그림이 있는 문단을 고치면 rhwp가 줄을 새로 재고 스스로 잰 줄이라고 적는다.
    for c in &mut picture.controls {
        if let Control::Picture(p) = c {
            p.common.treat_as_char = true;
        }
    }
    make(&mut core, true, BOTH, &["글만 있는 문단"]);
    inner_mut(&mut core, 0, true, 0).push(picture);
    let o = export(core, false);
    let before = saved_lines(&o);
    assert!(matches!(before[..], [(false, 1.., 1..), (true, 1.., 1..)]), "{before:?}");
    for para in [0, 1] {
        let mut e = open(&o);
        let cmd = insert(at(&e, true, para, 0), "고침 ");
        e.apply(&[cmd], 0).expect("넣기");
        let x = save(&mut e);
        let lines = saved_lines(&x);
        let want = if para == 0 { before[1] } else { (true, 0, 0) };
        assert_eq!(lines, [before[0], want], "고친 문단 {para}");
        assert_eq!(screen(&mut open(&x)), screen(&mut e), "고친 문단 {para}: 막 연 저장본의 화면");
        assert_eq!(laid(&mut open(&x)), laid(&mut e), "고친 문단 {para}: 저장본의 화면");
        undo(&mut e);
        assert_eq!(save(&mut e), o, "고친 문단 {para}: 되돌린 저장본");
    }
}

// ---- 조합 ----

/// 조합 글은 보이기만 하고 기록에 남지 않는다. 취소하면 글·화면·내보낸 바이트가 조합하기 전과 같다.
#[test]
fn composing_leaves_no_trace() {
    for hwpx in [false, true] {
        let o = three(hwpx);
        let first = laid(&mut open(&o));
        for header in [true, false] {
            for how in ["취소", "비우기", "다른 자리로", "되돌리기"] {
                let what = format!("{how} hwpx={hwpx} header={header}");
                let mut e = open(&o);
                let walk = walks(&e);
                let r1 = {
                    let mut e = open(&o);
                    laid(&mut e);
                    e.export_for_save().expect("내보내기").r1
                };
                let p = at(&e, header, 1, 2);
                for t in ["ㅎ", "하", "한", "한ㄱ", "한그", "한글"] {
                    let r = e.compose(&p, t).expect(&what);
                    assert_eq!(r.caret.pos, TextPos { offset: 2 + t.chars().count() as u32, ..p.clone() }, "{what}");
                    let k = if header { "머" } else { "꼬" };
                    assert_eq!(texts(&e, header)[1], format!("{k} {t}둘째"), "{what}");
                    assert!(e.is_composing(), "{what}");
                }
                match how {
                    "취소" => drop(e.compose(&p, "").expect(&what)),
                    "비우기" => assert!(e.clear_composition().expect(&what)),
                    "다른 자리로" => {
                        let q = at(&e, !header, 0, 0);
                        e.compose(&q, "ㄴ").expect(&what);
                        assert_eq!(texts(&e, header), texts_of(if header { "머" } else { "꼬" }), "{what}");
                        e.compose(&body(1, 0), "ㄷ").expect(&what);
                        assert_eq!(walks(&e).1, walk.1, "{what}");
                        e.compose(&body(1, 0), "").expect(&what);
                    }
                    _ => assert!(e.undo(0).expect(&what).is_none(), "{what}: 기록 없음"),
                }
                assert!(!e.is_composing(), "{what}");
                assert_eq!((walks(&e), screen(&mut e)), (walk, first.clone()), "{what}");
                if how != "다른 자리로" {
                    assert_eq!(e.export_for_save().expect("내보내기").r1, r1, "{what}: 내보낸 바이트");
                }
                assert_eq!(save(&mut e), o, "{what}: 저장본");
            }
        }
    }
}

/// 조합을 마치면 넣은 글 하나로 기록된다. 조합하다 실패하면 앞 조합 글이 그대로 남는다.
#[test]
fn composed_text_is_committed_once() {
    for hwpx in [false, true] {
        let o = three(hwpx);
        let mut e = open(&o);
        let p = at(&e, true, 0, 4);
        e.compose(&p, "하").expect("조합");
        e.compose(&p, "한").expect("조합");
        let shown = (walks(&e), screen(&mut e));
        e.fail_after_for_test(0);
        assert_eq!(code(e.compose(&p, "한ㄱ")), ErrorCode::EditFailed, "hwpx={hwpx}");
        assert_eq!((walks(&e), screen(&mut e)), shown, "hwpx={hwpx}: 실패");
        assert_eq!(code(e.compose(&TextPos { offset: 5, ..p.clone() }, "가")), ErrorCode::BadPosition, "hwpx={hwpx}");
        assert_eq!((walks(&e), e.is_composing()), (shown.0.clone(), true), "hwpx={hwpx}: 없는 자리");

        e.apply(&[insert(p.clone(), "한")], 0).expect("마치기");
        assert_eq!((walks(&e), screen(&mut e)), shown, "hwpx={hwpx}: 마친 뒤");
        assert_eq!(texts(&open(&save(&mut e)), true)[0], "머 첫째한", "hwpx={hwpx}");
        undo(&mut e);
        assert_eq!(save(&mut e), o, "hwpx={hwpx}");
        assert!(e.undo(0).expect("되돌리기").is_none(), "hwpx={hwpx}");
    }
}

/// 머리말·꼬리말에서도 문단을 나누고 합치면 한/글의 제어 문자로 적힌 고정폭 빈칸이 그대로다(본문·칸은 `undo_bytes`).
#[test]
fn split_and_join_keep_fixed_width_blanks() {
    const FIGURE: u32 = 1 << 31;
    for (hwpx, header) in [(false, true), (false, false), (true, true), (true, false)] {
        let mut core = DocumentCore::from_bytes(&three(false)).expect("열기");
        let paras = inner_mut(&mut core, 0, header, 0);
        for p in &mut paras[..2] {
            p.text = p.text.replace(' ', "\u{2007}");
            p.control_mask |= FIGURE;
        }
        let o = export(core, hwpx);
        let marks = |e: &DocEngine| -> Vec<(String, bool)> {
            let core = e.core_for_test();
            let (p, c) = place(core, 0, header, 0);
            let one = |p: &Paragraph| (p.text.replace('\u{2007}', "_"), p.control_mask & FIGURE != 0 && p.literal_figure_spaces.is_empty());
            inner(&core.document().sections[0].paragraphs[p].controls[c]).iter().map(one).collect()
        };
        let k = if header { "머" } else { "꼬" };
        let row = |t: &str, on: bool| (t.replace('k', k), on);
        let before = [row("k_첫째", true), row("k_둘째", true), row("k 셋째", false)];
        let cases = [
            ("나누기", EditCmd::SplitParagraph { at: at(&open(&o), header, 0, 3) }, vec![row("k_첫", true), row("째", false), row("k_둘째", true), row("k 셋째", false)]),
            ("합치기", EditCmd::JoinWithPrevious { at: at(&open(&o), header, 2, 0) }, vec![row("k_첫째", true), row("k_둘째k 셋째", true)]),
        ];
        for (what, cmd, want) in cases {
            let why = format!("hwpx {hwpx}, 머리말 {header}, {what}");
            let mut e = open(&o);
            assert_eq!(marks(&e), before, "{why}: 연 문서");
            e.apply(&[cmd], 0).unwrap_or_else(|x| panic!("{why}: {x:?}"));
            assert_eq!(marks(&e), want, "{why}");
            assert_eq!(marks(&open(&save(&mut e))), want, "{why}: 저장본");
            undo(&mut e);
            assert_eq!(marks(&e), before, "{why}: 되돌린 뒤");
            assert!(save(&mut e) == o, "{why}: 되돌린 뒤 저장은 받은 바이트");
        }
    }
}
