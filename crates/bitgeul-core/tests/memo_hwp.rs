//! hwp에 메모를 단다. hwp는 메모의 글을 마지막 구역의 끝에 문서의 메모와 함께 모아 적으므로(`preserve/memo_tail.rs`), 걸린 문단과 새 메모의 글 말고는
//! 받은 바이트 그대로인지를 레코드로 견준다. 병합과 따로 보는 검사(`verify_units`)가 망가진 메모를 거절하는지도 본다.
//! `cargo test -p bitgeul-core --all-features --test memo_hwp`
#![cfg(feature = "testkit")]

use std::collections::BTreeMap;
use std::io::{Cursor, Write};

use bitgeul_core::engine::DocEngine;
use bitgeul_core::preserve::records::{cfb_streams, compressed, deflate, parse_recs, plain, section_names, split_tail, unit_slices};
use bitgeul_core::preserve::{open_core, verify_units, VerifyFailure};
use bitgeul_core::protocol::{CellStep, DocFormat, EditCmd, ErrorCode, MemoFixed, NoMemo, TextPos};
use bitgeul_core::testkit::{hwp_fixture, memo_link_fixture};
use rhwp::document_core::hyperlink::HyperlinkTarget;
use rhwp::model::control::{Control, Field};
use rhwp::DocumentCore;

const NOW: u64 = 1_800_000_000_123;
const MEMO_LIST: u16 = 93;

fn at(section: u32, para: u32, offset: u32) -> TextPos {
    TextPos { section, para, offset, cell: vec![] }
}

fn in_cell(cell: u32, offset: u32) -> TextPos {
    TextPos { cell: vec![CellStep { control: 0, cell, para: 0 }], ..at(0, 1, offset) }
}

fn add(start: TextPos, end: u32, text: &str) -> EditCmd {
    let end = TextPos { offset: end, ..start.clone() };
    EditCmd::AddMemo { start, end, text: text.into(), author: "검토".into(), time: None }
}

fn open(o: &[u8]) -> DocEngine {
    let e = DocEngine::open(o).expect("열기");
    assert!(e.editability().editable, "{:?}", e.editability());
    assert_eq!(e.format(), DocFormat::Hwp);
    e
}

fn save(e: &mut DocEngine) -> Vec<u8> {
    let snap = e.export_for_save().expect("내보내기");
    let out = snap.merged().expect("병합");
    snap.check(&out).expect("검증");
    out
}

/// 구역마다의 레코드 스트림(푼 것).
fn sections(b: &[u8]) -> Vec<Vec<u8>> {
    let s = cfb_streams(b).expect("cfb");
    let comp = compressed(&s).expect("머리");
    section_names(&s).expect("구역").iter().map(|n| plain(&s, n, comp).expect("풀기")).collect()
}

/// 문단 단위들, 번호마다의 메모, 메모의 차례.
type Parts = (Vec<Vec<u8>>, BTreeMap<u32, Vec<u8>>, Vec<u32>);

/// 구역의 문단 단위들과, 구역 끝 목록의 메모마다의 바이트.
fn parts(section: &[u8]) -> Parts {
    let (body, tail) = split_tail(section).expect("끝 목록");
    let recs = parse_recs(tail).expect("레코드");
    let starts: Vec<usize> = recs.iter().filter(|r| r.tag == MEMO_LIST).map(|r| r.start).chain([tail.len()]).collect();
    let memos: Vec<(u32, Vec<u8>)> = starts
        .windows(2)
        .map(|w| (u32::from_le_bytes(tail[w[0] + 4..w[0] + 8].try_into().expect("번호")), tail[w[0]..w[1]].to_vec()))
        .collect();
    let order = memos.iter().map(|m| m.0).collect();
    (unit_slices(body).expect("단위").into_iter().map(<[u8]>::to_vec).collect(), memos.into_iter().collect(), order)
}

/// 본문과 표 칸에 받은 메모 둘(1, 2번)과 링크 셋이 든 문서. 문단은 `testkit::memo_link_fixture`의 표에 있다.
fn received() -> Vec<u8> {
    memo_link_fixture(false)
}

/// 구역이 둘이고 메모가 없는 문서: 첫 구역에 메모를 달면 글은 둘째 구역의 끝에 적힌다.
fn two_sections() -> Vec<u8> {
    let mut core = open_core(&hwp_fixture(1)).expect("열기");
    let last = core.document().sections[0].paragraphs.len() - 1;
    core.split_section_native(0, last, 0).expect("구역 나누기");
    core.document_mut().sections.iter_mut().for_each(|s| s.raw_stream = None);
    core.export_hwp_native().expect("내보내기")
}

fn memo_fields(core: &DocumentCore) -> Vec<Field> {
    let mut out = Vec::new();
    for p in core.document().sections.iter().flat_map(|s| &s.paragraphs) {
        for c in &p.controls {
            match c {
                Control::Field(f) if f.command.starts_with("MEMO/") => out.push(f.clone()),
                Control::Table(t) => {
                    let inner = t.cells.iter().flat_map(|c| &c.paragraphs).flat_map(|p| &p.controls);
                    out.extend(inner.filter_map(|c| if let Control::Field(f) = c { Some(f.clone()) } else { None }).filter(|f| f.command.starts_with("MEMO/")));
                }
                _ => {}
            }
        }
    }
    out
}

/// 저장하고 다시 열면 글과 이름과 걸린 글이 같고, 걸린 문단과 새 메모의 글 말고는 받은 바이트다. 되돌린 저장본은 받은 파일이고, 다시 하면 같은
/// 파일이 나온다.
#[test]
fn a_memo_is_saved_and_nothing_else_changes() {
    for (what, o, start, end, quote) in [
        ("본문", received(), at(0, 4, 0), 3, "마지막"),
        ("받은 메모가 있는 문단", received(), at(0, 0, 3), 5, "둘과"),
        ("칸", received(), in_cell(2, 0), 2, "칸3"),
        ("메모 없는 문서", hwp_fixture(3), at(0, 1, 0), 1, ""),
        ("앞 구역", two_sections(), at(0, 0, 0), 2, ""),
    ] {
        let e = &mut open(&o);
        let had = e.memos().expect("목록").total;
        let r = e.apply(&[add(start.clone(), end, "\n근거 확인\n\n둘째 줄\n")], NOW).unwrap_or_else(|x| panic!("{what}: {x:?}"));
        assert!(r.keep_caret);
        let out = save(e);
        let numbers: Vec<u32> = memo_fields(&open_core(&o).expect("열기")).iter().map(|f| f.memo_index).collect();
        let n = numbers.iter().max().copied().unwrap_or(0) + 1;
        for doc in [&mut *e, &mut open(&out)] {
            let list = doc.memos().expect("목록");
            assert_eq!(list.total, had + 1, "{what}");
            let m = list.memos.iter().find(|m| m.number == n).unwrap_or_else(|| panic!("{what}: 새 메모"));
            assert_eq!((m.text.as_str(), m.author.as_str()), ("근거 확인\n\n둘째 줄", "검토"), "{what}");
            assert_eq!((m.start.clone(), m.end.clone()), (Some(start.clone()), Some(TextPos { offset: end, ..start.clone() })), "{what}");
            assert!(quote.is_empty() || m.quote == quote, "{what}: {}", m.quote);
        }
        let (was, now) = (sections(&o), sections(&out));
        assert_eq!(was.len(), now.len());
        for (k, (a, b)) in was.iter().zip(&now).enumerate() {
            let ((units, memos, order), (units_now, memos_now, order_now)) = (parts(a), parts(b));
            assert_eq!(units.len(), units_now.len(), "{what}");
            for (i, (a, b)) in units.iter().zip(&units_now).enumerate() {
                assert_eq!(a == b, (k, i) != (start.section as usize, start.para as usize), "{what}: 구역 {k} 단위 {i}");
            }
            // 받은 메모의 글은 바이트까지 그대로이고 새 메모는 맨 뒤다.
            assert!(memos.iter().all(|(n, b)| memos_now.get(n) == Some(b)), "{what}: 받은 메모");
            let fresh = if k + 1 == was.len() { vec![n] } else { vec![] };
            assert_eq!(order_now, [order, fresh].concat(), "{what}");
        }
        // 다른 스트림은 그대로다(문서 정보도: 새 모양이 필요 없다). 미리보기는 저장할 때마다 새로 만든다.
        let (a, b) = (cfb_streams(&o).expect("cfb"), cfb_streams(&out).expect("cfb"));
        assert_eq!(a.keys().collect::<Vec<_>>(), b.keys().collect::<Vec<_>>(), "{what}");
        for (name, body) in a.iter().filter(|(n, _)| !n.starts_with("/BodyText/") && !n.starts_with("/Prv") && n.as_str() != "/RhwpLineSegTags") {
            assert!(b[name] == *body, "{what}: {name} 바뀜");
        }

        e.undo(NOW).expect("되돌리기");
        assert!(save(e) == o, "{what}: 되돌린 저장본");
        e.redo(NOW).expect("다시 하기");
        assert!(save(e) == out, "{what}: 다시 한 저장본");
    }
}

/// 필드의 값: 한컴처럼 메모 모양은 따로 정하지 않고(65535), 번호와 단 때를 명령에 적는다. `fieldid`는 hwpx에만 있다.
#[test]
fn the_field_says_what_hancom_says() {
    let e = &mut open(&received());
    e.apply(&[add(at(0, 4, 0), 3, "글")], NOW).expect("달기");
    let time = (NOW + 11_644_473_600_000) * 10_000;
    let out = save(e);
    for core in [e.core_for_test(), &open_core(&out).expect("열기")] {
        let all = memo_fields(core);
        let f = all.last().expect("새 메모");
        assert_eq!(f.command, format!("MEMO/65535/3/{}/{}/검토/\\;;", time as u32, time >> 32));
        assert_eq!((f.memo_index, f.instance_id), (3, None));
        let others: Vec<u32> = all.iter().rev().skip(1).map(|f| f.field_id).collect();
        assert!(!others.contains(&f.field_id));
    }
}

/// 여러 번 달고, 메모가 걸린 글을 지워도 남은 메모의 글은 받은 바이트다. 저장한 것을 다시 고쳐도 그렇다.
#[test]
fn memos_come_and_go_and_the_others_stay() {
    let o = received();
    let e = &mut open(&o);
    let (_, was, _) = parts(&sections(&o)[0]);
    e.apply(&[add(at(0, 4, 0), 3, "셋")], NOW).expect("달기");
    e.apply(&[add(at(0, 3, 5), 6, "넷")], NOW).expect("달기");
    // 1번 메모가 걸린 글을 지운다.
    e.apply(&[EditCmd::DeleteRange { from: at(0, 0, 0), to: at(0, 0, 3) }], NOW).expect("지우기");
    let out = save(e);
    let (_, now, order) = parts(&sections(&out)[0]);
    assert_eq!(order.len(), 3);
    assert_eq!((order[0], now[&2] == was[&2]), (2, true));
    assert_eq!(order.iter().copied().collect::<std::collections::BTreeSet<_>>(), [2, 3, 4].into());
    let again = &mut open(&out);
    again.apply(&[add(at(0, 0, 0), 2, "다섯")], NOW).expect("달기");
    let (_, last, order) = parts(&sections(&save(again))[0]);
    assert_eq!(order.last(), Some(&5));
    assert!([2, 3, 4].iter().all(|n| last[n] == now[n]));
    for _ in 0..3 {
        e.undo(NOW).expect("되돌리기");
    }
    assert!(save(e) == o);
}

/// 링크를 통째로 감싸거나 링크 안에 단 메모는 되고, 링크에 반만 걸친 것은 안 된다: hwp의 끝 표지는 가장 가까운 시작을 닫는다.
#[test]
fn a_memo_does_not_cross_a_link() {
    let o = {
        let mut core = open_core(&hwp_fixture(1)).expect("열기");
        core.insert_text_native(0, 0, 0, "가나다라마바사아").expect("글");
        core.insert_hyperlink_native(&HyperlinkTarget::body(0, 0), 2, 5, "https://a.kr").expect("링크");
        core.document_mut().sections[0].raw_stream = None;
        core.export_hwp_native().expect("내보내기")
    };
    for (a, b, why) in [
        (0, 2, None),
        (0, 3, Some(NoMemo::Crossed)),
        (0, 5, None),
        (0, 7, None),
        (2, 3, None),
        (2, 5, None),
        (2, 7, None),
        (3, 4, None),
        (3, 5, None),
        (3, 7, Some(NoMemo::Crossed)),
        (5, 7, None),
    ] {
        let e = &mut open(&o);
        // 저장 기준은 첫 고침에 생긴다.
        e.apply(&[EditCmd::InsertText { at: at(0, 1, 0), text: "글".into() }], NOW).expect("넣기");
        assert_eq!(e.format_state(&at(0, 0, a), &at(0, 0, b)).expect("상태").no_memo, why, "{a}~{b}");
        let r = e.apply(&[add(at(0, 0, a), b, "확인")], NOW);
        if why.is_some() {
            assert_eq!(r.expect_err("거절").code, ErrorCode::NotEditable, "{a}~{b}");
            continue;
        }
        r.expect("달기");
        let mut back = open(&save(e));
        let m = &back.memos().expect("목록").memos[0];
        assert_eq!((m.start.as_ref().map(|p| p.offset), m.end.as_ref().map(|p| p.offset)), (Some(a), Some(b)), "{a}~{b}");
        let p = &back.core_for_test().document().sections[0].paragraphs[0];
        let link = p.field_ranges.iter().find(|r| matches!(&p.controls[r.control_idx], Control::Field(f) if !f.command.starts_with("MEMO/"))).expect("링크");
        assert_eq!((link.start_char_idx, link.end_char_idx), (2, 5), "{a}~{b}");
    }
}

/// 받은 파일의 메모 둘이 번호를 함께 쓰면 그 메모는 고치지도 지우지도 못한다. 다른 메모를 달거나 글을 지우는 일은 그대로 저장된다.
#[test]
fn memos_that_share_a_number_do_not_stop_saving() {
    let o = {
        let mut core = open_core(&hwp_fixture(1)).expect("열기");
        core.insert_text_native(0, 0, 0, "가나다라마바사아").expect("글");
        core.insert_memo_at(0, 0, 5, 6, "검토", "둘").expect("메모");
        core.insert_memo_at(0, 0, 1, 2, "검토", "하나").expect("메모");
        for c in &mut core.document_mut().sections[0].paragraphs[0].controls {
            let Control::Field(f) = c else { continue };
            f.command = f.command.replacen("MEMO/65535/2/", "MEMO/65535/1/", 1);
            f.memo_index = 1;
        }
        core.document_mut().sections[0].raw_stream = None;
        core.export_hwp_native().expect("내보내기")
    };
    // 구역 끝 목록의 메모마다의 바이트(번호가 겹쳐 `parts`로는 하나만 보인다).
    let lists = |b: &[u8]| {
        let all = sections(b).remove(0);
        let tail = split_tail(&all).expect("끝 목록").1;
        let starts: Vec<usize> = parse_recs(tail).expect("레코드").iter().filter(|r| r.tag == MEMO_LIST).map(|r| r.start).chain([tail.len()]).collect();
        starts.windows(2).map(|w| tail[w[0]..w[1]].to_vec()).collect::<Vec<_>>()
    };
    let was = lists(&o);
    assert_eq!(was.len(), 2);
    let e = &mut open(&o);
    e.apply(&[add(at(0, 1, 0), 1, "셋")], NOW).expect("달기");
    let now = lists(&save(e));
    assert_eq!((now.len(), &now[..2]), (3, &was[..]));
    let list = e.memos().expect("목록").memos;
    assert_eq!(list.iter().map(|m| (m.number, m.text.as_str(), m.no_edit, m.no_drop)).collect::<Vec<_>>(), [
        (1, "하나", Some(MemoFixed::Locked), Some(MemoFixed::Locked)),
        (1, "둘", Some(MemoFixed::Locked), Some(MemoFixed::Locked)),
        (2, "셋", None, None),
    ]);
    for cmd in [EditCmd::DropMemo { at: at(0, 0, 1), number: 1 }, EditCmd::SetMemo { at: at(0, 0, 1), number: 1, text: "새 글".into() }] {
        assert_eq!(e.apply(&[cmd], NOW).expect_err("거절").code, ErrorCode::PartLocked);
    }
    // 메모가 걸린 글을 지우면 그 메모의 글만 빠진다.
    for (a, left) in [(1, 1), (5, 0)] {
        let e = &mut open(&o);
        e.apply(&[EditCmd::DeleteRange { from: at(0, 0, a), to: at(0, 0, a + 1) }], NOW).expect("지우기");
        assert_eq!(lists(&save(e)), [was[left].clone()]);
    }
}

// ---- 병합과 따로 보는 검사 ----

/// `k`번 구역의 레코드를 `f`로 바꾼 파일.
fn with_section(b: &[u8], k: usize, f: impl FnOnce(Vec<u8>) -> Vec<u8>) -> Vec<u8> {
    let s = cfb_streams(b).expect("cfb");
    let comp = compressed(&s).expect("머리");
    let name = section_names(&s).expect("구역")[k].clone();
    let was = plain(&s, &name, comp).expect("풀기");
    let now = f(was.clone());
    assert!(now != was, "바뀐 것이 없음");
    let mut c = cfb::CompoundFile::open(Cursor::new(b.to_vec())).expect("cfb");
    c.create_stream(&name).expect("스트림").write_all(&if comp { deflate(&now) } else { now }).expect("쓰기");
    c.flush().expect("닫기");
    c.into_inner().into_inner()
}

/// 스트림에서 `from`을 찾아 `to`로 바꾼다(처음 하나).
fn swap(mut b: Vec<u8>, from: &[u8], to: &[u8]) -> Vec<u8> {
    let i = b.windows(from.len()).position(|w| w == from).expect("찾을 바이트");
    b.splice(i..i + from.len(), to.iter().copied());
    b
}

fn utf16(s: &str) -> Vec<u8> {
    s.encode_utf16().flat_map(u16::to_le_bytes).collect()
}

/// 새 메모 하나가 든 병합본을 망가뜨리면 단위 검사가 거절한다.
#[test]
fn the_check_refuses_broken_memos() {
    let o = received();
    let e = &mut open(&o);
    e.apply(&[add(at(0, 3, 5), 6, "새로 단 글")], NOW).expect("달기");
    let snap = e.export_for_save().expect("내보내기");
    let good = snap.merged().expect("병합");
    let refuse = |what: &str, bad: Vec<u8>| {
        let got = verify_units(&snap.base, &bad, &snap.r1, &snap.journal);
        assert!(matches!(got, Err(VerifyFailure::Outside { section: 0, .. })), "{what}: {got:?}");
    };
    verify_units(&snap.base, &good, &snap.r1, &snap.journal).expect("온전한 병합본");
    let (_, memos, _) = parts(&sections(&good)[0]);
    let without = |n: u32| with_section(&good, 0, |b| swap(b, &memos[&n], &[]));
    refuse("받은 메모의 글이 바뀜", with_section(&good, 0, |b| swap(b, &utf16("첫 메모"), &utf16("헛 메모"))));
    refuse("새 메모의 글이 R1과 다름", with_section(&good, 0, |b| swap(b, &utf16("새로 단 글"), &utf16("새로 단 말"))));
    refuse("새 메모의 글이 없음", without(3));
    refuse("받은 메모의 글이 없음", without(2));
    refuse("글이 두 번", with_section(&good, 0, |mut b| {
        b.extend_from_slice(&memos[&3]);
        b
    }));
    // 끝 표지의 번호(다섯째 단위)가 다른 메모를 가리킨다. 문단은 R1과 달라지므로 어느 쪽 검사든 거절해야 한다.
    let end = |n: u16| [&[4, 0][..], b"em%\0", &[1, 0xff, 0xff, 0], &n.to_le_bytes()].concat();
    refuse("끝 표지의 번호", with_section(&good, 0, |b| swap(b, &end(3), &end(2))));
}

/// 달 수 없는 곳은 hwpx와 같다.
#[test]
fn what_cannot_have_a_memo_is_refused() {
    let e = &mut open(&received());
    e.apply(&[EditCmd::InsertText { at: at(0, 4, 0), text: "글".into() }], NOW).expect("넣기");
    for (start, end, why, code) in [
        (at(0, 0, 1), at(0, 0, 3), NoMemo::Taken, ErrorCode::NotEditable),
        (in_cell(1, 0), in_cell(1, 1), NoMemo::Taken, ErrorCode::NotEditable),
        (at(0, 0, 3), at(0, 3, 1), NoMemo::Many, ErrorCode::BadArgs),
    ] {
        assert_eq!(e.format_state(&start, &end).expect("상태").no_memo, Some(why));
        let cmd = EditCmd::AddMemo { start, end, text: "글".into(), author: String::new(), time: None };
        assert_eq!(e.apply(&[cmd], NOW).expect_err("거절").code, code);
    }
}
