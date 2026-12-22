//! 두 번째 바퀴 N6 ①: 이미 있는 각주의 글 고치기(넣기·지우기·바꾸기·나누기·합치기·조합)와 커서·누르기·선택·이동.
//! `cargo test -p bitgeul-core --all-features --test zone_note`
//!
//! 저장은 제품과 같은 길이다(내보내기 → 병합 → 단위 검사 → 검증). 화면은 저장본을 막 연 화면과 그림째 견준다.
//! 열지 않은 명령의 거절은 `tests/zone.rs`에 있다. 표본은 `zone_measure`의 `note_edits`가 잰다.
#![cfg(feature = "testkit")]

use std::io::Cursor;

use bitgeul_core::engine::{DocEngine, EngineError};
use bitgeul_core::preserve::{note_walk, text_walk};
use bitgeul_core::protocol::{CaretRect, CaretZone, CellStep, EditCmd, EditResult, ErrorCode, Motion, TextPos};
use bitgeul_core::testkit::{edit_fixture, head_fixture, lock_paras, picture_fixture, zone_fixture, EditFixture, HeadDiff, ZoneSpot, HEAD_NOTE_PARA};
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

/// 구역 `section` 본문 문단 `host`에 달린 각주 안 자리.
fn at_in(e: &DocEngine, section: usize, host: u32, para: u32, offset: u32) -> TextPos {
    let control = control_of(e.core_for_test(), section, host);
    TextPos { section: section as u32, para: host, offset, cell: vec![CellStep { control, cell: 0, para }] }
}

/// 가운데 각주 안 자리.
fn mid(e: &DocEngine, para: u32, offset: u32) -> TextPos {
    at_in(e, 0, HOSTS[1], para, offset)
}

fn body(para: u32, offset: u32) -> TextPos {
    TextPos { section: 0, para, offset, cell: vec![] }
}

fn insert(at: TextPos, text: &str) -> EditCmd {
    EditCmd::InsertText { at, text: text.into() }
}

fn texts(e: &DocEngine, host: u32) -> Vec<String> {
    inner(e.core_for_test(), 0, host).iter().map(|p| p.text.clone()).collect()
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

/// 각주 밖의 글과 각주의 글.
fn walks(e: &DocEngine) -> (Vec<String>, Vec<String>) {
    (text_walk(e.core_for_test()), note_walk(e.core_for_test()))
}

fn code<T>(r: Result<T, EngineError>) -> ErrorCode {
    r.map(drop).expect_err("막음").code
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

// ---- 명령과 되돌리기 ----

struct Case {
    what: &'static str,
    cmds: Vec<EditCmd>,
    texts: Vec<String>,
    caret: (u32, u32),
}

/// 가운데 각주("  주 첫째", "주 둘째", "주 셋째")에 하는 일들.
fn cases(e: &DocEngine) -> Vec<Case> {
    let p = |para, offset| mid(e, para, offset);
    let del = |a: (u32, u32), b: (u32, u32)| vec![EditCmd::DeleteRange { from: p(a.0, a.1), to: p(b.0, b.1) }];
    let replace = |text: &str| vec![EditCmd::ReplaceRange { start: p(1, 2), end: p(1, 4), text: text.into(), expect: "둘째".into() }];
    let case = |what, cmds, texts: &[&str], caret| Case { what, cmds, texts: texts.iter().map(|t| t.to_string()).collect(), caret };
    let long = "각주가 길어지면 줄이 늘어난다 ".repeat(8);
    vec![
        case("번호 바로 뒤에 넣기", vec![insert(p(0, 2), "맨 ")], &["  맨 주 첫째", "주 둘째", "주 셋째"], (0, 4)),
        case("가운데 넣기", vec![insert(p(0, 3), "석\t")], &["  주석\t 첫째", "주 둘째", "주 셋째"], (0, 5)),
        case("여러 줄 넣기", vec![insert(p(2, 4), &long)], &["  주 첫째", "주 둘째", &format!("주 셋째{long}")], (2, 4 + long.chars().count() as u32)),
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

/// 글이 바뀌고 저장본에 들어간다. 번호와 다른 각주는 그대로이고, 고친 화면은 저장본을 막 연 화면과 같다. 되돌리면 받은 파일이다.
#[test]
fn text_commands_are_saved_and_undone() {
    for hwpx in FORMATS {
        let o = three(hwpx);
        let first = numbers(&open(&o), 0);
        assert_eq!(first.iter().map(|n| n.0.as_str()).collect::<Vec<_>>(), ["1)", "2)", "3)"], "hwpx={hwpx}");
        for case in cases(&open(&o)) {
            let what = format!("{} hwpx={hwpx}", case.what);
            let mut e = open(&o);
            let walk = walks(&e);
            let r = e.apply(&case.cmds, 0).expect(&what);
            assert_eq!(texts(&e, HOSTS[1]), case.texts, "{what}");
            assert_eq!((texts(&e, HOSTS[0]), texts(&e, HOSTS[2])), (vec!["  앞 각주".to_string()], vec!["  뒤 각주".to_string()]), "{what}");
            assert_eq!(walks(&e).0, walk.0, "{what}: 본문");
            assert_eq!((&r.caret.pos, r.caret.zone), (&mid(&e, case.caret.0, case.caret.1), Some(CaretZone::Footnote)), "{what}");
            assert_eq!(numbers(&e, 0), first, "{what}: 그려진 번호");

            let (out, shown) = (save(&mut e), screen(&e));
            let re = open(&out);
            assert_eq!(walks(&re), walks(&e), "{what}: 저장본");
            for (i, host) in HOSTS.into_iter().enumerate() {
                assert!(numbered(re.core_for_test(), 0, host, i as u16 + 1), "{what}: 저장본의 번호 {host}");
            }
            assert!(screen(&re) == shown, "{what}: 저장본의 화면");

            let back = undo(&mut e);
            assert_eq!(back.caret.pos.cell[0].control, mid(&e, 0, 0).cell[0].control, "{what}: 되돌린 커서");
            assert_eq!(back.caret.zone, Some(CaretZone::Footnote), "{what}: 되돌린 커서");
            assert_eq!(walks(&e), walk, "{what}: 되돌리기");
            assert_eq!(numbers(&e, 0), first, "{what}: 되돌린 번호");
            assert!(save(&mut e) == o, "{what}: 되돌린 저장본");

            e.redo(0).expect("다시 하기").expect("다시 할 것");
            assert_eq!(texts(&e, HOSTS[1]), case.texts, "{what}: 다시 하기");
            assert!((save(&mut e), screen(&e)) == (out, shown), "{what}: 다시 한 저장본과 화면");
            undo(&mut e);
            assert!(save(&mut e) == o, "{what}: 두 번째로 되돌린 저장본");
        }
    }
}

/// 번호와 그 자리표는 넣기·지우기·바꾸기·나누기가 건드리지 못한다. 첫 문단의 합치기는 할 일이 없다.
#[test]
fn the_number_cannot_be_touched() {
    for hwpx in FORMATS {
        let o = three(hwpx);
        let mut e = open(&o);
        let p = |para, offset| mid(&open(&o), para, offset);
        for cmd in [
            insert(p(0, 0), "가"),
            insert(p(0, 1), "가"),
            EditCmd::SplitParagraph { at: p(0, 1) },
            EditCmd::DeleteRange { from: p(0, 1), to: p(0, 2) },
            EditCmd::DeleteRange { from: p(0, 0), to: p(0, 4) },
            EditCmd::DeleteRange { from: p(0, 0), to: p(2, 4) },
            EditCmd::ReplaceRange { start: p(0, 0), end: p(0, 3), text: "나".into(), expect: "  주".into() },
            EditCmd::ReplaceRange { start: p(0, 1), end: p(0, 3), text: "나".into(), expect: " 주".into() },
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

/// 번호 앞에 글이 있거나 번호 뒤에 빈칸이 없는 각주: 막는 자리는 번호가 있는 곳으로 센다. 번호가 없는 각주는 처음부터 고친다.
#[test]
fn the_floor_follows_the_number() {
    for hwpx in FORMATS {
        // 번호 뒤 빈칸이 없음.
        let bare = three_with(hwpx, |core| {
            let c = control_of(core, 0, HOSTS[1]) as usize;
            core.delete_text_in_footnote_native(0, HOSTS[1] as usize, c, 0, 1, 1).expect("빈칸 지우기");
        });
        let mut e = open(&bare);
        assert_eq!(texts(&e, HOSTS[1])[0], " 주 첫째", "hwpx={hwpx}");
        let (one, zero) = (mid(&e, 0, 1), mid(&e, 0, 0));
        assert_eq!(code(e.apply(&[insert(zero.clone(), "가")], 0)), ErrorCode::BadPosition, "hwpx={hwpx}");
        assert_eq!(e.move_caret(&one, Motion::Left, None).expect("왼쪽").pos, one, "hwpx={hwpx}");
        e.apply(&[insert(one, "가")], 0).expect("번호 바로 뒤");
        assert_eq!(texts(&e, HOSTS[1])[0], " 가주 첫째", "hwpx={hwpx}");
        assert!(numbered(open(&save(&mut e)).core_for_test(), 0, HOSTS[1], 2), "hwpx={hwpx}");

        // 번호가 없음(번호 컨트롤을 자리표와 함께 지운 문서).
        let none = three_with(hwpx, |core| {
            let c = control_of(core, 0, HOSTS[1]) as usize;
            core.delete_text_in_footnote_native(0, HOSTS[1] as usize, c, 0, 0, 2).expect("번호 지우기");
        });
        let mut e = open(&none);
        assert_eq!(texts(&e, HOSTS[1])[0], "주 첫째", "hwpx={hwpx}");
        e.apply(&[insert(zero, "가")], 0).expect("처음에 넣기");
        assert_eq!(texts(&e, HOSTS[1])[0], "가주 첫째", "hwpx={hwpx}");
        let shown = screen(&e);
        assert!(screen(&open(&save(&mut e))) == shown, "hwpx={hwpx}");
    }
}

/// 각주마다 다른 번호 모양: 고쳐도 손대지 않은 것과 같은 모양으로 남고 저장본도 같다.
#[test]
fn a_decorated_number_keeps_its_look() {
    for hwpx in FORMATS {
        let o = three_with(hwpx, |core| {
            for host in HOSTS {
                let c = control_of(core, 0, host) as usize;
                let sec = &mut core.document_mut().sections[0];
                let Control::Footnote(n) = &mut sec.paragraphs[host as usize].controls[c] else { unreachable!() };
                for c in &mut n.paragraphs[0].controls {
                    if let Control::AutoNumber(a) = c {
                        (a.prefix_char, a.suffix_char) = ('[', ']');
                    }
                }
            }
        });
        let mut e = open(&o);
        let first = numbers(&e, 0);
        let at = mid(&e, 0, 2);
        e.apply(&[insert(at, "가")], 0).expect("넣기");
        assert_eq!(numbers(&e, 0), first, "hwpx={hwpx}");
        let shown = screen(&e);
        assert!(screen(&open(&save(&mut e))) == shown, "hwpx={hwpx}");
    }
}

/// 이어 친 40자는 되돌리기 한 번에 사라지고 그 앞의 기록은 남는다. 본문과 섞인 묶음도 한 번에 돌아온다.
#[test]
fn typing_and_mixed_commands_go_back_together() {
    for hwpx in FORMATS {
        let o = three(hwpx);
        let mut e = open(&o);
        e.apply(&[insert(body(1, 0), "앞")], 0).expect("본문 넣기");
        let before = walks(&e);
        for i in 0..40 {
            let p = mid(&e, 0, 6 + i);
            e.apply(&[insert(p, "가")], 5_000 + u64::from(i) * 20).expect("이어 치기");
        }
        assert_eq!(texts(&e, HOSTS[1])[0], format!("  주 첫째{}", "가".repeat(40)));
        assert_eq!((undo(&mut e).caret.pos, walks(&e)), (mid(&e, 0, 6), before), "hwpx={hwpx}");
        undo(&mut e);
        assert!(save(&mut e) == o, "hwpx={hwpx}");

        let mut cmds = vec![insert(mid(&e, 0, 2), "하나"), insert(body(1, 0), "둘"), insert(at_in(&e, 0, HOSTS[2], 0, 2), "셋"), insert(mid(&e, 1, 0), "넷")];
        let walk = walks(&e);
        e.apply(&cmds, 0).expect("섞은 명령");
        assert_eq!((texts(&e, HOSTS[1])[0].as_str(), texts(&e, HOSTS[2])[0].as_str()), ("  하나주 첫째", "  셋뒤 각주"));
        undo(&mut e);
        assert!(walks(&e) == walk && save(&mut e) == o, "hwpx={hwpx}");
        cmds.push(insert(mid(&e, 0, 99), "다섯"));
        assert_eq!(code(e.apply(&cmds, 0)), ErrorCode::BadPosition, "hwpx={hwpx}");
        assert!(walks(&e) == walk && save(&mut e) == o, "hwpx={hwpx}: 실패");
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
fn composing_in_a_note() {
    for hwpx in FORMATS {
        let o = three(hwpx);
        let mut e = open(&o);
        let (p, walk) = (mid(&e, 0, 6), walks(&e));
        for (t, len) in [("ㅎ", 1), ("하", 1), ("한", 1)] {
            let r = e.compose(&p, t).expect("조합");
            assert_eq!((r.caret.pos, r.caret.zone), (mid(&e, 0, 6 + len), Some(CaretZone::Footnote)), "hwpx={hwpx} {t}");
        }
        assert_eq!(texts(&e, HOSTS[1])[0], "  주 첫째한", "hwpx={hwpx}");
        let mut typed = open(&o);
        typed.apply(&[insert(p.clone(), "한")], 0).expect("넣기");
        assert!(screen(&e) == screen(&typed), "hwpx={hwpx}: 조합 화면");
        e.compose(&p, "").expect("취소");
        assert!(!e.is_composing() && walks(&e) == walk, "hwpx={hwpx}");
        assert!(e.undo(0).expect("되돌리기").is_none(), "hwpx={hwpx}: 기록 없음");
        assert!(save(&mut e) == o, "hwpx={hwpx}: 취소한 저장본");
    }
}

/// 두 구역의 문서에서 한 구역의 각주를 고치면 다른 구역의 각주는 그대로다.
#[test]
fn the_other_section_stays() {
    for hwpx in FORMATS {
        let mut core = DocumentCore::from_bytes(&edit_fixture(EditFixture::TwoSections)).expect("열기");
        note(&mut core, 0, 1, 2, &["첫 구역 각주"]);
        note(&mut core, 1, 1, 2, &["둘째 구역 각주"]);
        let o = export(core, hwpx);
        for (section, other) in [(0, 1), (1, 0)] {
            let mut e = open(&o);
            let (kept, page) = (numbers(&e, other), screen(&e)[other as usize].clone());
            let p = at_in(&e, section, 1, 0, 2);
            let r = e.apply(&[insert(p, "새 ")], 0).expect("넣기");
            assert_eq!(r.caret.rect.expect("네모").page, section as u32, "hwpx={hwpx} {section}");
            let want = ["  첫 구역 각주", "  둘째 구역 각주"][other as usize];
            assert_eq!(inner(e.core_for_test(), other as usize, 1)[0].text, want, "hwpx={hwpx} {section}");
            assert!(numbers(&e, other) == kept && screen(&e)[other as usize] == page, "hwpx={hwpx} {section}: 다른 구역 화면");
            let shown = screen(&e);
            assert!(screen(&open(&save(&mut e))) == shown, "hwpx={hwpx} {section}: 저장본의 화면");
            undo(&mut e);
            assert!(save(&mut e) == o, "hwpx={hwpx} {section}");
        }
    }
}

/// 표 칸 안 각주와 미주는 거절되고, 잠긴 문단의 각주는 잠겼다고 답한다. 문서는 그대로다.
#[test]
fn places_that_stay_closed() {
    for hwpx in FORMATS {
        let o = zone_fixture(hwpx);
        let mut e = open(&o);
        for spot in [ZoneSpot::NoteInCell, ZoneSpot::Endnote] {
            let at = TextPos { offset: 2, ..spot.find(e.core_for_test()) };
            assert_eq!(code(e.apply(&[insert(at.clone(), "가")], 0)), ErrorCode::ZoneUnsupported, "{spot:?} hwpx={hwpx}");
            assert_eq!(code(e.compose(&at, "ㄱ")), ErrorCode::ZoneUnsupported, "{spot:?} hwpx={hwpx}");
        }
        assert!(save(&mut e) == o, "hwpx={hwpx}");

        let o = lock_paras(three(hwpx), hwpx, |k| k == HOSTS[1] as usize);
        let mut e = open(&o);
        let (p, open_note) = (mid(&e, 0, 2), at_in(&e, 0, HOSTS[0], 0, 2));
        assert_eq!(code(e.apply(&[insert(p.clone(), "가")], 0)), ErrorCode::PartLocked, "hwpx={hwpx}");
        assert_eq!(code(e.compose(&p, "ㄱ")), ErrorCode::PartLocked, "hwpx={hwpx}");
        assert!(save(&mut e) == o, "hwpx={hwpx}");
        e.apply(&[insert(open_note, "가")], 0).expect("열린 문단의 각주");
        assert_eq!(texts(&e, HOSTS[0])[0], "  가앞 각주", "hwpx={hwpx}");
        save(&mut e);
    }
}

/// 각주에서 표나 그림을 품은 문단은 손대지 않는다: rhwp가 그 줄을 다시 재면 표가 화면에서 사라진다. 같은 각주의 다른 문단은
/// 고치고, 그때 개체는 그대로 그려진다.
#[test]
fn a_note_paragraph_with_an_object_stays_closed() {
    // 쪽마다 그린 선·상자·그림의 수.
    let drawn = |e: &DocEngine| -> Vec<usize> {
        screen(e).iter().map(|s| ["<line", "<rect", "<path", "<image"].iter().map(|k| s.matches(k).count()).sum()).collect()
    };
    let holder = |core: &DocumentCore, want: fn(&Control) -> bool| {
        let paras = &core.document().sections[0].paragraphs;
        paras.iter().find(|p| p.controls.iter().any(want)).expect("개체 문단").clone()
    };
    let tables = DocumentCore::from_bytes(&edit_fixture(EditFixture::Table)).expect("열기");
    let pictures = DocumentCore::from_bytes(&picture_fixture(false)).expect("열기");
    let table = holder(&tables, |c| matches!(c, Control::Table(_)));
    let mut picture = holder(&pictures, |c| matches!(c, Control::Picture(_)));
    // 띄운 그림은 rhwp가 각주 안에서 그리지 않는다. 글자처럼 놓는다.
    for c in &mut picture.controls {
        if let Control::Picture(p) = c {
            p.common.treat_as_char = true;
        }
    }
    for hwpx in FORMATS {
        for (what, object) in [("표", &table), ("그림", &picture)] {
            let o = three_with(hwpx, |core| {
                let c = control_of(core, 0, HOSTS[1]) as usize;
                // 그림 바이트가 없으면 내보내기가 그림을 뺀다.
                core.document_mut().bin_data_content = pictures.document().bin_data_content.clone();
                core.document_mut().doc_info.bin_data_list = pictures.document().doc_info.bin_data_list.clone();
                let host = &mut core.document_mut().sections[0].paragraphs[HOSTS[1] as usize];
                let Control::Footnote(n) = &mut host.controls[c] else { unreachable!() };
                n.paragraphs.push(object.clone());
            });
            let mut e = open(&o);
            let kept = inner(e.core_for_test(), 0, HOSTS[1]).last().expect("끝 문단");
            assert!(kept.controls.iter().any(|c| matches!(c, Control::Table(_) | Control::Picture(_))), "{what} hwpx={hwpx}");
            let (shown, marks) = (screen(&e), drawn(&e));
            assert!(marks[0] > drawn(&open(&three(hwpx)))[0], "{what} hwpx={hwpx}: 개체가 보인다 {marks:?}");
            // 문단 3이 개체를 품었다.
            let closed = [
                insert(mid(&e, 3, 0), "가"),
                EditCmd::SplitParagraph { at: mid(&e, 3, 0) },
                EditCmd::JoinWithPrevious { at: mid(&e, 3, 0) },
                EditCmd::DeleteRange { from: mid(&e, 2, 1), to: mid(&e, 3, 0) },
            ];
            for cmd in closed {
                assert_eq!(code(e.apply(std::slice::from_ref(&cmd), 0)), ErrorCode::ZoneUnsupported, "{what} hwpx={hwpx} {cmd:?}");
            }
            assert_eq!(code(e.compose(&mid(&e, 3, 0), "ㄱ")), ErrorCode::ZoneUnsupported, "{what} hwpx={hwpx}");
            assert!(e.revision() == 0 && screen(&e) == shown && save(&mut e) == o, "{what} hwpx={hwpx}: 문서는 그대로");
            let open_ones = [
                insert(mid(&e, 0, 2), "가"),
                insert(mid(&e, 2, 1), "나"),
                EditCmd::DeleteRange { from: mid(&e, 0, 3), to: mid(&e, 1, 1) },
            ];
            for cmd in open_ones {
                let mut e = open(&o);
                e.apply(std::slice::from_ref(&cmd), 0).unwrap_or_else(|x| panic!("{what} hwpx={hwpx} {cmd:?}: {x:?}"));
                assert_eq!(drawn(&e), marks, "{what} hwpx={hwpx} {cmd:?}: 개체는 그대로 보인다");
                let now = screen(&e);
                assert!(screen(&open(&save(&mut e))) == now, "{what} hwpx={hwpx} {cmd:?}: 저장본의 화면");
                undo(&mut e);
                assert!(save(&mut e) == o, "{what} hwpx={hwpx} {cmd:?}: 되돌린 저장본");
            }
        }
    }
}

// ---- 커서 ----

fn rect(e: &mut DocEngine, p: &TextPos) -> CaretRect {
    e.caret_rect(p).expect("커서").expect("네모")
}

/// 각주의 모든 글자 자리에 네모가 있고, 그 네모를 누르면 그 자리다.
#[test]
fn every_place_has_a_caret_and_a_press_finds_it() {
    for hwpx in FORMATS {
        let mut e = open(&three(hwpx));
        for host in HOSTS {
            let lens: Vec<u32> = texts(&e, host).iter().map(|t| t.chars().count() as u32).collect();
            for (para, len) in lens.into_iter().enumerate() {
                let mut last = 0.0;
                for offset in if para == 0 { 2 } else { 0 }..=len {
                    let p = at_in(&e, 0, host, para as u32, offset);
                    let r = rect(&mut e, &p);
                    let what = format!("hwpx={hwpx} {host} {para} {offset}: {r:?}");
                    assert!(r.page == 0 && r.height > 3.0 && r.x > last, "{what}");
                    last = r.x;
                    let c = e.hit(0, r.x, r.y + r.height / 2.0).expect("누르기").expect("각주 자리");
                    assert_eq!((c.pos, c.zone), (p, Some(CaretZone::Footnote)), "{what}");
                    let c = c.rect.expect("네모");
                    assert!((c.x - r.x).abs() < 0.5 && (c.y - r.y).abs() < 0.5, "{what} {c:?}");
                }
            }
        }
        // 번호를 누르면 번호 뒤, 줄 오른쪽 빈 곳을 누르면 줄 끝이다.
        let (a, b) = (mid(&e, 0, 2), mid(&e, 0, 6));
        let r = rect(&mut e, &a);
        assert_eq!(e.hit(0, r.x - 12.0, r.y + 2.0).unwrap().expect("번호").pos, a, "hwpx={hwpx}");
        assert_eq!(e.hit(0, r.x + 300.0, r.y + 2.0).unwrap().expect("빈 곳").pos, b, "hwpx={hwpx}");
        // 본문의 각주 번호를 누르면 본문 커서다.
        let at = rect(&mut e, &body(HOSTS[1], 2));
        let c = e.hit(0, at.x + 1.0, at.y + at.height / 2.0).unwrap().expect("본문");
        assert_eq!((c.pos.para, c.pos.cell.len(), c.zone), (HOSTS[1], 0, None), "hwpx={hwpx}");
    }
}

#[test]
fn moving_and_selecting_stay_in_the_note() {
    for hwpx in FORMATS {
        let mut e = open(&three(hwpx));
        let p = |para, offset| mid(&open(&three(hwpx)), para, offset);
        let (start, end) = (p(0, 2), p(2, 4));
        let go = |e: &mut DocEngine, from: &TextPos, m| {
            let r = e.move_caret(from, m, None).expect("이동");
            assert_eq!((r.zone, r.rect.map(|r| r.page)), (Some(CaretZone::Footnote), Some(0)), "hwpx={hwpx} {from:?} {m:?}");
            r.pos
        };
        for (from, motion, to) in [
            (&start, Motion::Left, &start),
            (&start, Motion::Up, &start),
            (&start, Motion::LineStart, &start),
            (&p(0, 5), Motion::LineStart, &start),
            (&p(0, 3), Motion::LineEnd, &p(0, 6)),
            (&p(0, 6), Motion::Right, &p(1, 0)),
            (&p(1, 0), Motion::Left, &p(0, 6)),
            (&p(1, 0), Motion::LineEnd, &p(1, 4)),
            (&p(1, 2), Motion::DocStart, &start),
            (&start, Motion::DocEnd, &end),
            (&end, Motion::Right, &end),
            (&end, Motion::Down, &end),
            // 번호 앞의 자리를 보내도 번호 뒤에서 시작한다.
            (&p(0, 0), Motion::Left, &start),
            (&p(0, 0), Motion::Right, &p(0, 3)),
        ] {
            assert_eq!(&go(&mut e, from, motion), to, "hwpx={hwpx} {from:?} {motion:?}");
        }
        let down = go(&mut e, &start, Motion::Down);
        assert_eq!(down.cell[0].para, 1, "hwpx={hwpx}");
        assert_eq!(go(&mut e, &down, Motion::Up).cell[0].para, 0, "hwpx={hwpx}");

        let s = e.select(&end, &p(0, 0)).expect("선택");
        assert_eq!((&s.anchor, &s.focus, s.zone, s.rects.len()), (&end, &start, Some(CaretZone::Footnote), 3), "hwpx={hwpx}");
        assert_eq!(e.text(&p(0, 0), &end).expect("글"), "주 첫째\n주 둘째\n주 셋째", "hwpx={hwpx}");
        let other = at_in(&e, 0, HOSTS[0], 0, 2);
        for far in [&other, &body(1, 1)] {
            assert_eq!(code(e.select(&start, far)), ErrorCode::BadPosition, "hwpx={hwpx}");
        }
        // 본문에서 각주까지 고르면 그 번호가 달린 자리에서 멈춘다(앞에서 골라도 뒤에서 골라도).
        for from in [body(1, 0), body(HOSTS[1] + 3, 1)] {
            assert_eq!(e.select(&from, &end).expect("본문 선택").focus, body(HOSTS[1], 2), "hwpx={hwpx}");
        }
        // 모두 고르고 지워도 번호는 남고, 이어서 칠 수 있다.
        e.apply(&[EditCmd::DeleteRange { from: s.focus, to: s.anchor }], 0).expect("모두 지우기");
        assert!(texts(&e, HOSTS[1]) == ["  "] && numbered(e.core_for_test(), 0, HOSTS[1], 2), "hwpx={hwpx}");
        let empty = rect(&mut e, &start);
        assert_eq!(e.hit(0, empty.x + 40.0, empty.y + 2.0).unwrap().expect("빈 각주").pos, start, "hwpx={hwpx}");
        let r = e.apply(&[insert(start.clone(), "새 글")], 10_000).expect("이어 치기");
        assert!(r.caret.rect.expect("네모").x > empty.x + 5.0, "hwpx={hwpx}");
        // 각주의 모양은 아직 묻지 않고, 각주 글은 AI에 보내지 않는다.
        assert_eq!(code(e.format_state(&start, &start)), ErrorCode::BadPosition, "hwpx={hwpx}");
        assert_eq!(code(e.ai_paras(&start, &start)), ErrorCode::BadPosition, "hwpx={hwpx}");
    }
}

/// 본문의 위아래 이동과 줄 끝은 각주로 새지 않는다.
#[test]
fn body_moves_do_not_fall_into_a_note() {
    for hwpx in FORMATS {
        let mut e = open(&three(hwpx));
        let mut at = body(0, 0);
        for i in 0..40 {
            let m = e.move_caret(&at, Motion::Down, None).expect("아래");
            assert_eq!((m.zone, m.pos.cell.len()), (None, 0), "hwpx={hwpx} {i}: {:?}", m.pos);
            at = m.pos;
        }
        assert!(at.para > 20, "hwpx={hwpx}: {at:?}");
        for host in HOSTS {
            for m in [Motion::LineStart, Motion::LineEnd, Motion::Up, Motion::Down] {
                assert_eq!(e.move_caret(&body(host, 3), m, None).expect("이동").zone, None, "hwpx={hwpx} {host} {m:?}");
            }
        }
    }
}

/// 각주가 길어져 쪽을 넘으면 커서와 선택이 이어진 쪽에 선다. 화면은 저장본과 같다.
#[test]
fn a_long_note_goes_over_the_page() {
    for hwpx in FORMATS {
        let o = three(hwpx);
        let mut e = open(&o);
        let long = "쪽을 넘도록 긴 각주의 글을 넣는다 ".repeat(150);
        let r = e.apply(&[insert(mid(&e, 2, 4), long.trim_end())], 0).expect("긴 글");
        let c = r.caret.rect.expect("네모");
        assert!(c.page > 0, "hwpx={hwpx}: {c:?}");
        let hit = e.hit(c.page, c.x, c.y + c.height / 2.0).unwrap().expect("이어진 쪽");
        assert_eq!(hit.pos, r.caret.pos, "hwpx={hwpx}");
        let first = rect(&mut e, &mid(&open(&o), 0, 2));
        let s = e.select(&mid(&open(&o), 0, 2), &r.caret.pos).expect("선택");
        let pages: std::collections::BTreeSet<u32> = s.rects.iter().map(|r| r.page).collect();
        assert_eq!((pages.first(), pages.last()), (Some(&first.page), Some(&c.page)), "hwpx={hwpx}");
        // 위로 가면 앞 쪽의 마지막 줄로 넘어가고, 거기서 아래로 가면 돌아온다.
        let (mut at, mut last) = (r.caret.pos.clone(), c);
        while last.page == c.page {
            let m = e.move_caret(&at, Motion::Up, Some(c.x)).expect("위");
            let to = m.rect.expect("네모");
            assert!(to.page < last.page || to.y < last.y, "hwpx={hwpx}: {last:?} {to:?}");
            (at, last) = (m.pos, to);
        }
        assert_eq!(last.page + 1, c.page, "hwpx={hwpx}");
        let down = e.move_caret(&at, Motion::Down, Some(c.x)).expect("아래");
        assert_eq!((down.rect.expect("네모").page, down.zone), (c.page, Some(CaretZone::Footnote)), "hwpx={hwpx}");
        let shown = screen(&e);
        assert!(screen(&open(&save(&mut e))) == shown, "hwpx={hwpx}");
        undo(&mut e);
        assert!(save(&mut e) == o, "hwpx={hwpx}");
    }
}

/// 구역 첫 문단이 안쪽만 열린 문서에서도 다른 문단의 각주는 고친다(그 문단은 통째로 열렸다).
#[test]
fn a_note_next_to_a_locked_head() {
    for (hwpx, diff) in [(false, HeadDiff::SecdHead), (true, HeadDiff::GridAttr)] {
        let o = head_fixture(hwpx, diff);
        let mut e = open(&o);
        let p = at_in(&e, 0, HEAD_NOTE_PARA, 0, 2);
        e.apply(&[insert(p, "새 글 ")], 0).expect("넣기");
        let shown = screen(&e);
        assert!(screen(&open(&save(&mut e))) == shown, "{diff:?}");
        undo(&mut e);
        assert!(save(&mut e) == o, "{diff:?}");
    }
}
