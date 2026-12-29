//! 단 메모의 글을 고치고(`EditCmd::SetMemo`) 메모를 지운다(`EditCmd::DropMemo`). hwp와 hwpx.
//! `cargo test -p bitgeul-core --all-features --test memo_change`
#![cfg(feature = "testkit")]

use std::io::Read;

use bitgeul_core::engine::DocEngine;
use bitgeul_core::preserve::hwpx::{section_prefix, top_units};
use bitgeul_core::preserve::records::{cfb_streams, compressed, plain, section_names, split_tail, unit_slices};
use bitgeul_core::preserve::{open_core, verify_units};
use bitgeul_core::protocol::{CellStep, DocFormat, EditCmd, ErrorCode, Memo, MemoFixed, TextPos};
use bitgeul_core::testkit::marked::{build, Place};
use bitgeul_core::testkit::memo_link_fixture;
use rhwp::model::control::Control;
use rhwp::model::paragraph::{CharShapeRef, LineSeg, Paragraph};
use rhwp::DocumentCore;

const NOW: u64 = 1_800_000_000_123;

fn at(para: u32, offset: u32) -> TextPos {
    TextPos { section: 0, para, offset, cell: vec![] }
}

fn in_cell(cell: u32, offset: u32) -> TextPos {
    TextPos { cell: vec![CellStep { control: 0, cell, para: 0 }], ..at(1, offset) }
}

fn open(o: &[u8]) -> DocEngine {
    let e = DocEngine::open(o).expect("열기");
    assert!(e.editability().editable, "{:?}", e.editability());
    e
}

fn save(e: &mut DocEngine) -> Vec<u8> {
    let snap = e.export_for_save().expect("내보내기");
    let out = snap.merged().expect("병합");
    snap.check(&out).expect("검증");
    out
}

/// 받은 메모 둘: 본문 문단 0의 1번("첫 메모\n둘째 줄", 쓴 이 홍길동)과 칸 1의 2번("칸 메모"). `more`로 더 고친다. 줄 높이를 rhwp의 셈과 다르게 해
/// 두어, 줄을 다시 접으면 드러난다.
fn received_with(hwpx: bool, more: impl FnOnce(&mut DocumentCore)) -> Vec<u8> {
    let mut core = open_core(&memo_link_fixture(hwpx)).expect("열기");
    let section = &mut core.document_mut().sections[0];
    section.raw_stream = None;
    for p in section.paragraphs.iter_mut().filter(|p| !p.controls.iter().any(|c| matches!(c, Control::Table(_)))) {
        for l in &mut p.line_segs {
            l.line_height += 400;
            l.text_height += 400;
            l.tag &= !LineSeg::TAG_IMPLEMENTATION_PROPERTY;
        }
    }
    more(&mut core);
    if hwpx { core.export_hwpx_native() } else { core.export_hwp_native() }.expect("내보내기")
}

fn received(hwpx: bool) -> Vec<u8> {
    received_with(hwpx, |_| {})
}

fn memos(e: &mut DocEngine) -> Vec<Memo> {
    e.memos().expect("목록").memos
}

fn brief(m: &Memo) -> (u32, &str, &str, &str) {
    (m.number, m.author.as_str(), m.text.as_str(), m.quote.as_str())
}

/// 첫 구역의 문단 단위들과, hwp면 구역 끝 목록.
fn units(b: &[u8]) -> (Vec<Vec<u8>>, Vec<u8>) {
    if b.starts_with(b"PK") {
        let mut x = String::new();
        zip::ZipArchive::new(std::io::Cursor::new(b)).expect("zip").by_name("Contents/section0.xml").expect("구역").read_to_string(&mut x).expect("읽기");
        let at = top_units(&x, &section_prefix(&x).expect("머리")).expect("단위");
        return (at.into_iter().map(|r| x[r].as_bytes().to_vec()).collect(), vec![]);
    }
    let s = cfb_streams(b).expect("cfb");
    let whole = plain(&s, &section_names(&s).expect("구역")[0], compressed(&s).expect("머리")).expect("풀기");
    let (body, tail) = split_tail(&whole).expect("끝 목록");
    (unit_slices(body).expect("단위").into_iter().map(<[u8]>::to_vec).collect(), tail.to_vec())
}

fn lines(e: &DocEngine, para: usize) -> Vec<(i32, i32)> {
    e.core_for_test().document().sections[0].paragraphs[para].line_segs.iter().map(|l| (l.vertical_pos, l.line_height)).collect()
}

/// 고친 글만 바뀐다: 쓴 이와 단 때, 다른 메모, 걸린 글과 줄은 그대로다. 되돌리면 받은 파일이고 다시 하면 같은 파일이다.
#[test]
fn the_text_of_a_memo_is_changed() {
    for hwpx in [false, true] {
        let o = received(hwpx);
        for (spot, n, host) in [(at(0, 0), 1, 0), (in_cell(1, 0), 2, 1)] {
            let what = format!("hwpx={hwpx} {n}번");
            let e = &mut open(&o);
            let was = memos(e);
            assert!(was.iter().all(|m| (m.no_edit, m.no_drop) == (None, None)), "{what}: {was:?}");
            let set = lines(e, host);
            let r = e.apply(&[EditCmd::SetMemo { at: spot.clone(), number: n, text: "\n고친 글\n\n셋째 줄\n".into() }], NOW).unwrap_or_else(|x| panic!("{what}: {x:?}"));
            assert!(r.keep_caret);
            assert_eq!(lines(e, host), set, "{what}");
            let out = save(e);
            for doc in [&mut *e, &mut open(&out)] {
                let now = memos(doc);
                assert_eq!(now.len(), was.len());
                for (a, b) in was.iter().zip(&now) {
                    let want = Memo { text: if a.number == n { "고친 글\n\n셋째 줄".into() } else { a.text.clone() }, ..a.clone() };
                    assert_eq!(*b, want, "{what}");
                }
            }
            let ((a, tail), (b, tail_now)) = (units(&o), units(&out));
            assert_eq!(a.len(), b.len());
            for (i, (a, b)) in a.iter().zip(&b).enumerate() {
                // hwp의 메모 글은 문단 밖에 있다: 걸린 문단까지 받은 바이트다.
                assert_eq!(a == b, !hwpx || i != host, "{what}: 단위 {i}");
            }
            assert_eq!(tail == tail_now, hwpx, "{what}: 끝 목록");
            e.undo(NOW).expect("되돌리기");
            assert!(save(e) == o, "{what}: 되돌린 저장본");
            e.redo(NOW).expect("다시 하기");
            assert!(save(e) == out, "{what}: 다시 한 저장본");
        }
    }
}

/// 메모 글의 모양은 고치기 전의 것이다.
#[test]
fn the_look_of_the_memo_text_stays() {
    for hwpx in [false, true] {
        let look = |e: &DocEngine| match &e.core_for_test().document().sections[0].paragraphs[0].controls.iter().find(|c| matches!(c, Control::Field(_))) {
            Some(Control::Field(f)) => f.memo_paragraphs.iter().map(|p| (p.style_id, p.para_shape_id, p.char_shapes[0].char_shape_id)).collect::<Vec<_>>(),
            _ => panic!("메모"),
        };
        let o = received_with(hwpx, |core| {
            let Some(Control::Field(f)) = core.document_mut().sections[0].paragraphs[0].controls.iter_mut().find(|c| matches!(c, Control::Field(_))) else { panic!("메모") };
            for p in &mut f.memo_paragraphs {
                (p.style_id, p.para_shape_id) = (1, 1);
                p.char_shapes = vec![CharShapeRef { start_pos: 0, char_shape_id: 1 }];
            }
        });
        let e = &mut open(&o);
        let was = look(e);
        e.apply(&[EditCmd::SetMemo { at: at(0, 0), number: 1, text: "하나\n\n셋".into() }], NOW).expect("고치기");
        assert_eq!(look(e), [was[0]; 3]);
        assert_eq!(look(&open(&save(e))), [was[0]; 3], "hwpx={hwpx}");
    }
}

/// 메모만 없어지고 걸린 글과 줄, 다른 메모는 그대로다.
#[test]
fn a_memo_is_deleted_and_its_text_stays() {
    for hwpx in [false, true] {
        let o = received(hwpx);
        for (spot, n, host) in [(at(0, 0), 1, 0), (in_cell(1, 0), 2, 1)] {
            let what = format!("hwpx={hwpx} {n}번");
            let e = &mut open(&o);
            let (was, set) = (memos(e), lines(e, host));
            let text = |e: &DocEngine| bitgeul_core::preserve::text_walk(e.core_for_test());
            let words = text(e);
            let r = e.apply(&[EditCmd::DropMemo { at: spot.clone(), number: n }], NOW).unwrap_or_else(|x| panic!("{what}: {x:?}"));
            assert!(r.keep_caret);
            let out = save(e);
            for doc in [&mut *e, &mut open(&out)] {
                let left: Vec<Memo> = memos(doc);
                assert_eq!(left.iter().map(brief).collect::<Vec<_>>(), was.iter().filter(|m| m.number != n).map(brief).collect::<Vec<_>>(), "{what}");
                assert_eq!((text(doc), lines(doc, host)), (words.clone(), set.clone()), "{what}");
            }
            let ((a, tail), (b, tail_now)) = (units(&o), units(&out));
            for (i, (a, b)) in a.iter().zip(&b).enumerate() {
                assert_eq!(a == b, i != host, "{what}: 단위 {i}");
            }
            // 남은 메모의 글은 받은 바이트다.
            assert!(hwpx || (tail_now.len() < tail.len() && tail.windows(tail_now.len()).any(|w| w == tail_now)), "{what}: 끝 목록");
            e.undo(NOW).expect("되돌리기");
            assert!(save(e) == o, "{what}: 되돌린 저장본");
            e.redo(NOW).expect("다시 하기");
            assert!(save(e) == out, "{what}: 다시 한 저장본");
        }
    }
}

/// 달고 고치고 지우면 받은 파일이다. 지운 메모의 번호는 새 메모가 쓰지 않는다.
#[test]
fn adding_and_deleting_leaves_the_received_file() {
    for hwpx in [false, true] {
        let o = received(hwpx);
        let e = &mut open(&o);
        e.apply(&[EditCmd::AddMemo { start: at(4, 0), end: at(4, 3), text: "새 글".into(), author: "검토".into(), time: None }], NOW).expect("달기");
        e.apply(&[EditCmd::SetMemo { at: at(4, 0), number: 3, text: "고친 글".into() }], NOW).expect("고치기");
        let m = memos(&mut open(&save(e)));
        assert_eq!(brief(&m[2]), (3, "검토", "고친 글", "마지막"));
        e.apply(&[EditCmd::DropMemo { at: at(4, 0), number: 3 }], NOW).expect("지우기");
        assert!(save(e) == o, "hwpx={hwpx}");
        e.apply(&[EditCmd::DropMemo { at: at(0, 0), number: 1 }], NOW).expect("지우기");
        e.apply(&[EditCmd::DropMemo { at: in_cell(1, 0), number: 2 }], NOW).expect("지우기");
        e.apply(&[EditCmd::AddMemo { start: at(0, 0), end: at(0, 2), text: "다시".into(), author: String::new(), time: None }], NOW).expect("달기");
        let m = memos(&mut open(&save(e)));
        assert_eq!(m.iter().map(brief).collect::<Vec<_>>(), [(3, "", "다시", "메모")], "hwpx={hwpx}");
    }
}

/// 겹쳐 달린 메모(댓글)는 번호로 가린다.
#[test]
fn memos_on_the_same_text_are_told_apart() {
    for hwpx in [false, true] {
        let o = received_with(hwpx, |core| {
            core.insert_memo_reply_json_native(memo_id(core, 0), r#"{"author":"답","text":"댓글"}"#).expect("댓글");
        });
        // rhwp가 방금 단 댓글은 끝 표지가 바깥부터 닫힌다. 한 번 읽었다 쓰면 안쪽부터 닫힌 파일이 된다.
        let mut core = open_core(&o).expect("열기");
        core.document_mut().sections[0].raw_stream = None;
        let o = if hwpx { core.export_hwpx_native() } else { core.export_hwp_native() }.expect("내보내기");
        let e = &mut open(&o);
        let was = memos(e);
        assert_eq!(was.len(), 3, "hwpx={hwpx}");
        let (first, reply) = (was.iter().find(|m| m.number == 1).expect("1번"), was.iter().find(|m| m.text == "댓글").expect("댓글"));
        assert_eq!(first.start, reply.start);
        // 댓글로 이어진 메모는 고칠 수는 있고 지울 수는 없다: 이어진 관계가 파일의 다른 곳에 따로 적혀 있다.
        assert_eq!([(first.no_edit, first.no_drop), (reply.no_edit, reply.no_drop)], [(None, Some(MemoFixed::Reply)); 2], "hwpx={hwpx}");
        let (n, start) = (reply.number, reply.start.clone().expect("자리"));
        assert_eq!(e.apply(&[EditCmd::DropMemo { at: start.clone(), number: n }], NOW).expect_err("거절").code, ErrorCode::NotEditable);
        e.apply(&[EditCmd::SetMemo { at: start, number: n, text: "고친 댓글".into() }], NOW).expect("고치기");
        let now = memos(&mut open(&save(e)));
        assert_eq!(now.iter().map(|m| m.text.as_str()).collect::<Vec<_>>(), was.iter().map(|m| if m.number == n { "고친 댓글" } else { m.text.as_str() }).collect::<Vec<_>>());
    }
}

fn memo_id(core: &DocumentCore, para: usize) -> u32 {
    let find = |c: &Control| if let Control::Field(f) = c { f.command.starts_with("MEMO/").then_some(f.field_id) } else { None };
    core.document().sections[0].paragraphs[para].controls.iter().find_map(find).expect("메모")
}

/// 고치거나 지울 수 없는 메모와 잘못 가리킨 메모.
#[test]
fn what_cannot_be_changed_is_refused() {
    for hwpx in [false, true] {
        let o = received_with(hwpx, |core| {
            let Some(Control::Field(f)) = core.document_mut().sections[0].paragraphs[0].controls.iter_mut().find(|c| matches!(c, Control::Field(_))) else { panic!("메모") };
            f.memo_paragraphs[0].char_shapes.push(CharShapeRef { start_pos: 1, char_shape_id: 1 });
        });
        let e = &mut open(&o);
        assert_eq!(memos(e).iter().map(|m| (m.no_edit, m.no_drop)).collect::<Vec<_>>(), [(Some(MemoFixed::Rich), None), (None, None)], "hwpx={hwpx}");
        let set = |at: TextPos, number: u32, text: &str| EditCmd::SetMemo { at, number, text: text.into() };
        for (cmd, code) in [
            (set(at(0, 0), 1, "글"), ErrorCode::NotEditable),
            (set(at(0, 0), 2, "글"), ErrorCode::BadPosition),
            (set(at(0, 1), 1, "글"), ErrorCode::BadPosition),
            (set(at(9, 0), 1, "글"), ErrorCode::BadPosition),
            (set(in_cell(1, 0), 2, " \n "), ErrorCode::BadArgs),
            (set(in_cell(1, 0), 2, "가\u{FFFC}"), ErrorCode::BadArgs),
            (set(in_cell(1, 0), 2, &"가".repeat(4001)), ErrorCode::BadArgs),
            (EditCmd::DropMemo { at: at(4, 0), number: 1 }, ErrorCode::BadPosition),
        ] {
            assert_eq!(e.apply(std::slice::from_ref(&cmd), NOW).expect_err("거절").code, code, "hwpx={hwpx} {cmd:?}");
        }
        let two = [EditCmd::DropMemo { at: at(0, 0), number: 1 }, EditCmd::DropMemo { at: in_cell(1, 0), number: 2 }];
        assert_eq!(e.apply(&two, NOW).expect_err("거절").code, ErrorCode::BadArgs);
        assert!(e.undo(NOW).expect("되돌리기").is_none());
        assert!(save(e) == o);
        // 서식이 섞인 메모도 지울 수는 있다.
        e.apply(&[EditCmd::DropMemo { at: at(0, 0), number: 1 }], NOW).expect("지우기");
        assert_eq!(memos(&mut open(&save(e))).len(), 1);
    }
}

/// 여러 문단에 걸친 메모는 아직 고치지도 지우지도 못한다.
#[test]
fn a_memo_over_two_paragraphs_waits() {
    for hwpx in [false, true] {
        let out = build(Place::Body, hwpx, &["가{M나다", "라마}바", "끝"]);
        let m = memos(&mut open(&out));
        assert_eq!(m.len(), 1);
        assert_eq!((m[0].no_edit, m[0].no_drop), (Some(MemoFixed::Place), Some(MemoFixed::Place)), "hwpx={hwpx}");
        let cmd = EditCmd::DropMemo { at: m[0].start.clone().expect("자리"), number: m[0].number };
        assert_eq!(open(&out).apply(&[cmd], NOW).expect_err("거절").code, ErrorCode::ZoneUnsupported);
    }
}

/// hwp: 고쳤다고 적히지 않은 메모의 글이 R1의 것이면 단위 검사가 거절한다. rhwp는 메모가 하나라도 바뀌면 모든 메모의 글을 다시 쓴다.
#[test]
fn only_the_changed_memo_may_come_from_rhwp() {
    let e = &mut open(&received(false));
    e.apply(&[EditCmd::SetMemo { at: at(0, 0), number: 1, text: "고친 글".into() }], NOW).expect("고치기");
    let mut snap = e.export_for_save().expect("내보내기");
    let out = snap.merged().expect("병합");
    // 편집 지도를 잃으면 고친 글을 받지 않는다.
    snap.journal = bitgeul_core::engine::journal::EditJournal::new(1);
    snap.journal.touch(0, 5);
    assert!(verify_units(&snap.base, &out, &snap.r1, &snap.journal).is_err());
    let kept = snap.merged().expect("병합");
    assert!(snap.check(&kept).is_err(), "고친 것을 잃은 저장본은 화면과 다르다");
}

/// 줄 배치가 파일에 없는 문단의 메모도 지우고 저장한다.
#[test]
fn a_paragraph_without_saved_lines() {
    for hwpx in [false, true] {
        let o = received_with(hwpx, |core| {
            let strip = |p: &mut Paragraph| p.line_segs.clear();
            strip(&mut core.document_mut().sections[0].paragraphs[0]);
        });
        let e = &mut open(&o);
        assert_eq!(e.format(), if hwpx { DocFormat::Hwpx } else { DocFormat::Hwp });
        e.apply(&[EditCmd::SetMemo { at: at(0, 0), number: 1, text: "고친 글".into() }], NOW).expect("고치기");
        assert_eq!(memos(&mut open(&save(e)))[0].text, "고친 글");
        e.apply(&[EditCmd::DropMemo { at: at(0, 0), number: 1 }], NOW).expect("지우기");
        assert_eq!(memos(&mut open(&save(e))).len(), 1);
        e.undo(NOW).expect("되돌리기");
        e.undo(NOW).expect("되돌리기");
        assert!(save(e) == o, "hwpx={hwpx}");
    }
}
