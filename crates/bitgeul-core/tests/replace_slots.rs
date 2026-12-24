//! 개체나 필드가 든 문단의 바꾸기(`ReplaceRange`): 개체와 필드는 제자리에 남고, 되돌리면 받은 파일이다.
//! `cargo test -p bitgeul-core --all-features --test replace_slots`
//! 재기: `cargo test -p bitgeul-core --all-features --test replace_slots -- --ignored --nocapture replace_all_timing`
#![cfg(feature = "testkit")]

use std::time::Instant;

use bitgeul_core::engine::{DocEngine, UndoView};
use bitgeul_core::preserve::{merge, verify, verify_units, PreserveOptions};
use bitgeul_core::protocol::{CellStep, EditCmd, ErrorCode, TextPos};
use bitgeul_core::testkit::{big_table_fixture, box_fixture, edit_fixture, slot_fixture, zone_link_fixture, BoxSpot, EditFixture, SlotKind};
use rhwp::model::control::{AutoNumber, Bookmark, Control};
use rhwp::model::paragraph::{MarkpenMark, Paragraph, RangeTag};
use rhwp::DocumentCore;

/// `slot_fixture`의 두 자리: 본문 문단 2와 칸 1.
fn body(offset: u32) -> TextPos {
    TextPos { section: 0, para: 2, offset, cell: vec![] }
}

fn cell(offset: u32) -> TextPos {
    TextPos { section: 0, para: 1, offset, cell: vec![CellStep { control: 0, cell: 1, para: 0 }] }
}

fn open(o: &[u8]) -> DocEngine {
    DocEngine::open(o).expect("열기")
}

fn para<'a>(core: &'a DocumentCore, at: &TextPos) -> &'a Paragraph {
    let host = &core.document().sections[0].paragraphs[at.para as usize];
    let Some(step) = at.cell.first() else { return host };
    let Control::Table(t) = &host.controls[step.control as usize] else { panic!("표") };
    &t.cells[step.cell as usize].paragraphs[step.para as usize]
}

/// 제품 저장 길: 내보내기 → 병합 → 단위 검사 → 검증.
fn save(e: &mut DocEngine) -> Vec<u8> {
    let snap = e.export_for_save().expect("내보내기");
    let (out, _) = merge(&snap.base, &snap.r1, &snap.journal, &PreserveOptions::default()).expect("병합");
    verify_units(&snap.base, &out, &snap.r1, &snap.journal).expect("단위 검사");
    verify(&out, &snap.r1, &snap.text, &snap.pictures, &snap.shapes).expect("검증");
    out
}

/// 문단의 글과, 글 사이에 놓인 것들: 컨트롤마다 글자 자리와 걸린 범위, 메모의 내용.
#[derive(Debug, Clone, PartialEq)]
struct State {
    text: String,
    at: Vec<usize>,
    fields: Vec<(usize, usize, usize)>,
    memos: Vec<String>,
}

fn state(p: &Paragraph) -> State {
    let memo = |c: &Control| match c {
        Control::Field(f) if !f.memo_paragraphs.is_empty() => Some(f.memo_paragraphs.iter().map(|p| p.text.as_str()).collect()),
        _ => None,
    };
    State {
        text: p.text.clone(),
        at: p.control_text_positions(),
        fields: p.field_ranges.iter().map(|r| (r.control_idx, r.start_char_idx, r.end_char_idx)).collect(),
        memos: p.controls.iter().filter_map(memo).collect(),
    }
}

fn replace(from: TextPos, to: u32, text: &str, was: &State) -> EditCmd {
    let expect = was.text.chars().skip(from.offset as usize).take((to - from.offset) as usize).collect();
    let end = TextPos { offset: to, ..from.clone() };
    EditCmd::ReplaceRange { start: from, end, text: text.into(), expect }
}

/// 바꾼 뒤 있어야 할 모습. 바꿀 글 앞 자리에 놓인 것은 새 글 앞에, 그 뒤에 놓인 것은 새 글 뒤에 남는다. 걸린 글이 모두 사라진 메모는
/// 사용자가 그 글을 지운 것과 같이 함께 사라진다.
fn wanted(was: &State, (a, b): (usize, usize), text: &str) -> State {
    let n = text.chars().count();
    let place = |x: usize| match x {
        x if x <= a => x,
        x if x <= b => a + n,
        x => x - (b - a) + n,
    };
    let keep = |x: &usize| *x < a || *x >= b;
    let old: Vec<char> = was.text.chars().collect();
    let gone = n == 0 && !was.memos.is_empty() && was.fields.iter().any(|f| a <= f.1 && f.2 <= b);
    State {
        text: old[..a].iter().copied().chain(text.chars()).chain((0..old.len()).filter(|x| keep(x) && *x >= b).map(|x| old[x])).collect(),
        at: if gone { vec![] } else { was.at.iter().map(|x| place(*x)).collect() },
        fields: if gone { vec![] } else { was.fields.iter().map(|f| (f.0, place(f.1), place(f.2))).collect() },
        memos: if gone { vec![] } else { was.memos.clone() },
    }
}

/// 바꿀 자리(글자 2 앞에 개체, 또는 글자 2..4에 필드)와 새 글.
const EDITS: [(u32, u32, &str); 10] = [
    (2, 3, "새"),
    (2, 4, "다른 낱말"),
    (1, 2, "앞쪽"),
    (4, 6, "꼬리"),
    (3, 5, "걸침"),
    (2, 6, "모두 다"),
    (2, 3, ""),
    (2, 4, ""),
    (3, 5, ""),
    (0, 2, ""),
];

#[test]
fn objects_and_fields_keep_their_place_in_hwp() {
    keep_their_place(false);
}

#[test]
fn objects_and_fields_keep_their_place_in_hwpx() {
    keep_their_place(true);
}

/// 바꾸기 → 되돌리기 → 다시 → 되돌리기. 어긋난 것을 모두 모아 한 번에 알린다.
fn keep_their_place(hwpx: bool) {
    let mut bad = Vec::new();
    for kind in SlotKind::ALL {
        let o = slot_fixture(hwpx, kind);
        for (place, head) in [("본문", body(0)), ("칸", cell(0))] {
            // 빈 글로 바꾸는 것은 사용자가 그 범위를 지운 것과 같다.
            for (a, b, text, erase) in EDITS.into_iter().flat_map(|(a, b, text)| [Some(false), text.is_empty().then_some(true)].into_iter().flatten().map(move |e| (a, b, text, e))) {
                let mut say = |what: &str| bad.push(format!("{kind:?} {place} {a}..{b} {}: {what}", if erase { "지우기".into() } else { format!("{text:?}") }));
                let mut e = open(&o);
                let was = state(para(e.core_for_test(), &head));
                assert_eq!((was.text.as_str(), was.at.as_slice()), ("앞말뒷말끝말", &[2][..]), "{kind:?} 시험 문서");
                let at = TextPos { offset: a, ..head.clone() };
                let cmd = if erase { EditCmd::DeleteRange { from: at.clone(), to: TextPos { offset: b, ..at } } } else { replace(at, b, text, &was) };
                if let Err(err) = e.apply(&[cmd], 0) {
                    say(&format!("거절 {:?} {}", err.code, err.detail));
                    continue;
                }
                let want = wanted(&was, (a as usize, b as usize), text);
                let now = state(para(e.core_for_test(), &head));
                if now != want {
                    say(&format!("바꾼 뒤 {now:?}, 있어야 할 것 {want:?}"));
                }
                let out = save(&mut e);
                if state(para(open(&out).core_for_test(), &head)) != want {
                    say("다시 연 저장본이 다름");
                }
                for round in ["되돌린", "다시 하고 또 되돌린"] {
                    e.undo(0).unwrap().expect("되돌리기");
                    if state(para(e.core_for_test(), &head)) != was {
                        say(&format!("{round} 뒤 {:?}", state(para(e.core_for_test(), &head))));
                    }
                    if save(&mut e) != o {
                        say(&format!("{round} 저장본이 받은 파일과 다름"));
                    }
                    if round == "되돌린" {
                        e.redo(0).unwrap().expect("다시 하기");
                        if state(para(e.core_for_test(), &head)) != now {
                            say("다시 한 것이 처음과 다름");
                        }
                    }
                }
            }
        }
    }
    assert!(bad.is_empty(), "{}개\n{}", bad.len(), bad.join("\n"));
}

/// 자리마다 앞의 개체 바로 뒤 글자와 그 뒤 글자를 한 요청으로 바꾼다(뒤에서부터, 모두 바꾸기의 차례).
#[test]
fn one_request_over_many_places_is_one_undo() {
    for hwpx in [false, true] {
        for kind in SlotKind::ALL {
            let o = slot_fixture(hwpx, kind);
            let mut e = open(&o);
            let was = [state(para(e.core_for_test(), &body(0))), state(para(e.core_for_test(), &cell(0)))];
            let cmds = [
                replace(body(4), 6, "꼬리말", &was[0]),
                replace(body(2), 3, "새", &was[0]),
                replace(cell(4), 6, "꼬리말", &was[1]),
                replace(cell(2), 3, "새", &was[1]),
            ];
            e.apply(&cmds, 0).unwrap();
            let after = [state(para(e.core_for_test(), &body(0))), state(para(e.core_for_test(), &cell(0)))];
            for (now, was) in after.iter().zip(&was) {
                let first = wanted(was, (4, 6), "꼬리말");
                assert_eq!(*now, wanted(&first, (2, 3), "새"), "hwpx={hwpx} {kind:?}");
            }
            let out = save(&mut e);
            for _ in 0..2 {
                e.undo(0).unwrap().expect("되돌리기");
                assert!(save(&mut e) == o, "hwpx={hwpx} {kind:?}: 되돌린 저장본");
                assert!(e.undo(0).unwrap().is_none(), "되돌리기 한 번에 모두");
                e.redo(0).unwrap().expect("다시 하기");
                assert!(save(&mut e) == out, "hwpx={hwpx} {kind:?}: 다시 한 저장본");
            }
        }
    }
}

/// 묶음 가운데 하나가 어긋나면 앞의 것까지 되돌아가 받은 파일 그대로다.
#[test]
fn a_refused_request_leaves_the_file_as_it_was() {
    for hwpx in [false, true] {
        for kind in SlotKind::ALL {
            let o = slot_fixture(hwpx, kind);
            let mut e = open(&o);
            let was = [state(para(e.core_for_test(), &body(0))), state(para(e.core_for_test(), &cell(0)))];
            let mut wrong = replace(cell(0), 1, "가", &was[1]);
            if let EditCmd::ReplaceRange { expect, .. } = &mut wrong {
                *expect = "틀림".into();
            }
            let err = e.apply(&[replace(body(2), 3, "새", &was[0]), replace(cell(2), 4, "새", &was[1]), wrong], 0).unwrap_err();
            assert_eq!(err.code, ErrorCode::BadPosition);
            let now = [state(para(e.core_for_test(), &body(0))), state(para(e.core_for_test(), &cell(0)))];
            assert_eq!(now, was, "hwpx={hwpx} {kind:?}");
            assert!(save(&mut e) == o, "hwpx={hwpx} {kind:?}: 저장본");
            assert!(e.undo(0).unwrap().is_none(), "기록도 없다");
        }
    }
}

/// 시험 문서의 모형을 고쳐 다시 쓴다.
fn reshape(src: &[u8], hwpx: bool, f: impl FnOnce(&mut Vec<Paragraph>)) -> Vec<u8> {
    let mut core = DocumentCore::from_bytes(src).expect("열기");
    let sec = &mut core.document_mut().sections[0];
    sec.raw_stream = None;
    f(&mut sec.paragraphs);
    core.refresh_section_native(0).expect("다시 조판");
    if hwpx { core.export_hwpx_native() } else { core.export_hwp_native() }.expect("내보내기")
}

fn cell_of(paras: &mut [Paragraph]) -> &mut Paragraph {
    let Control::Table(t) = &mut paras[1].controls[0] else { panic!("표") };
    &mut t.cells[1].paragraphs[0]
}

/// 형광펜(hwp는 영역 표지, hwpx는 형광펜 표지)이 칠해진 낱말을 바꾸면 새 글도 칠해져 있다. 뒤 글의 칠도 제 글자에 남는다.
#[test]
fn highlighted_words_stay_highlighted() {
    for hwpx in [false, true] {
        let pen = |char_idx, color: Option<&str>| MarkpenMark { char_idx, color: color.map(Into::into), utf16_pos: None };
        let paint = |p: &mut Paragraph| {
            if hwpx {
                p.markpen_marks = vec![pen(2, Some("#FFFF00")), pen(4, None), pen(5, Some("#FFFF00")), pen(6, None)];
            } else {
                p.range_tags = vec![RangeTag { start: 2, end: 4, tag: 0x0200_FFFF }, RangeTag { start: 5, end: 6, tag: 0x0200_FFFF }];
            }
        };
        // 개체가 없는 문단이어야 표지만 본다.
        let o = reshape(&slot_fixture(false, SlotKind::Link), hwpx, |paras| {
            for p in [2, 1] {
                let p = if p == 2 { &mut paras[2] } else { cell_of(paras) };
                let end = p.text.chars().count() as u32;
                (p.controls, p.field_ranges, p.ctrl_data_records) = (vec![], vec![], vec![]);
                (p.char_offsets, p.char_count) = ((0..end).collect(), end + 1);
                paint(p);
            }
        });
        for head in [body(0), cell(0)] {
            let mut e = open(&o);
            let was = state(para(e.core_for_test(), &head));
            assert!(was.at.is_empty(), "개체 없음");
            e.apply(&[replace(TextPos { offset: 2, ..head.clone() }, 4, "새 낱말", &was)], 0).unwrap();
            let marks = |p: &Paragraph| match hwpx {
                true => p.markpen_marks.chunks(2).map(|m| (m[0].char_idx, m[1].char_idx)).collect::<Vec<_>>(),
                false => p.range_tags.iter().map(|t| (t.start as usize, t.end as usize)).collect(),
            };
            let out = save(&mut e);
            for e in [&e, &open(&out)] {
                let p = para(e.core_for_test(), &head);
                assert_eq!((p.text.as_str(), marks(p)), ("앞말새 낱말끝말", vec![(2, 6), (7, 8)]), "hwpx={hwpx} {head:?}");
            }
            e.undo(0).unwrap().expect("되돌리기");
            assert!(save(&mut e) == o, "hwpx={hwpx} {head:?}: 되돌린 저장본");
        }
    }
}

/// 자동 번호가 차지한 빈칸은 바꾸지 않는다. 그 앞뒤 글자는 바꿔도 번호가 제자리다.
#[test]
fn the_seat_of_an_auto_number_is_not_text() {
    for hwpx in [false, true] {
        let o = reshape(&edit_fixture(EditFixture::Table), hwpx, |paras| {
            let p = &mut paras[2];
            (p.text, p.char_offsets, p.char_count) = ("가 나".into(), vec![0, 1, 9], 11);
            p.controls = vec![Control::AutoNumber(AutoNumber { number: 1, assigned_number: 1, ..AutoNumber::default() })];
            p.ctrl_data_records = vec![None];
        });
        let mut e = open(&o);
        let was = state(para(e.core_for_test(), &body(0)));
        assert_eq!((was.text.as_str(), was.at.as_slice()), ("가 나", &[1][..]));
        for (a, b) in [(1, 2), (0, 2), (1, 3)] {
            assert_eq!(e.apply(&[replace(body(a), b, "다", &was)], 0).unwrap_err().code, ErrorCode::BadPosition, "{a}..{b}");
        }
        let found = e.find(" 나").expect("찾기");
        assert_eq!(found.matches.iter().map(|m| m.locked).collect::<Vec<_>>(), [true], "찾기도 바꿀 수 없다고 한다");
        for (a, b, at) in [(2, 3, 1), (0, 1, 2)] {
            e.apply(&[replace(body(a), b, "다라", &was)], 0).unwrap();
            assert_eq!(state(para(e.core_for_test(), &body(0))).at, [at]);
            let out = save(&mut e);
            assert_eq!(state(para(open(&out).core_for_test(), &body(0))).at, [at], "저장본");
            e.undo(0).unwrap().expect("되돌리기");
            assert!(save(&mut e) == o, "hwpx={hwpx} {a}..{b}: 되돌린 저장본");
        }
    }
}

/// 머리말·꼬리말·각주와 그 안의 표에서도 링크의 첫 글자를 바꾸면 새 글이 링크 안에 남는다.
#[test]
fn links_beside_the_body_keep_their_words() {
    for hwpx in [false, true] {
        let (o, spots) = zone_link_fixture(hwpx);
        for spot in spots {
            for text in ["새 낱말", ""] {
                let mut e = open(&o);
                let head = spot.find(e.core_for_test());
                let was = state(deep(e.core_for_test(), &head));
                let (i, a, b) = was.fields[0];
                e.apply(&[replace(TextPos { offset: a as u32, ..head.clone() }, b as u32, text, &was)], 0).unwrap();
                let now = state(deep(e.core_for_test(), &head));
                let old: String = was.text.chars().take(a).collect();
                assert_eq!((now.text, &now.fields[0]), (old + text, &(i, a, a + text.chars().count())), "hwpx={hwpx} {spot:?}");
                let out = save(&mut e);
                assert_eq!(state(deep(open(&out).core_for_test(), &head)).fields[0], now.fields[0], "저장본");
                e.undo(0).unwrap().expect("되돌리기");
                assert!(save(&mut e) == o, "hwpx={hwpx} {spot:?} {text:?}: 되돌린 저장본");
            }
        }
    }
}

/// 표·머리말·꼬리말·각주·글상자를 몇 겹이든 따라 들어간 문단.
fn deep<'a>(core: &'a DocumentCore, at: &TextPos) -> &'a Paragraph {
    let mut p = &core.document().sections[0].paragraphs[at.para as usize];
    for step in &at.cell {
        let paras = match &p.controls[step.control as usize] {
            Control::Table(t) => &t.cells[step.cell as usize].paragraphs,
            Control::Header(h) => &h.paragraphs,
            Control::Footer(f) => &f.paragraphs,
            Control::Footnote(n) => &n.paragraphs,
            Control::Shape(s) => &s.drawing().and_then(|d| d.text_box.as_ref()).expect("글상자").paragraphs,
            _ => panic!("글이 든 자리"),
        };
        p = &paras[step.para as usize];
    }
    p
}

/// 글자처럼 놓인 표의 칸에서 링크를 긴 글로 바꾸면 표가 자라고, 뒤 문단이 저장본과 같은 자리에 선다.
#[test]
fn an_inline_table_grows_with_the_new_words() {
    for hwpx in [false, true] {
        let o = reshape(&slot_fixture(false, SlotKind::Link), hwpx, |paras| {
            let Control::Table(t) = &mut paras[1].controls[0] else { panic!("표") };
            t.common.treat_as_char = true;
            t.common.attr |= 1;
        });
        let mut e = open(&o);
        let top = |e: &mut DocEngine| e.select(&body(0), &body(1)).expect("선택").rects[0].y;
        let was = state(para(e.core_for_test(), &cell(0)));
        let before = top(&mut e);
        e.apply(&[replace(cell(2), 4, &"긴 낱말을 쓴다 ".repeat(20), &was), replace(body(0), 1, "뒤", &state(para(open(&o).core_for_test(), &body(0))))], 0).unwrap();
        let grown = top(&mut e);
        assert!(grown > before + 30.0, "표가 자란다: {before} → {grown}");
        let out = save(&mut e);
        assert!((top(&mut open(&out)) - grown).abs() < 0.5, "hwpx={hwpx}: 저장본과 같은 자리");
        e.undo(0).unwrap().expect("되돌리기");
        assert!((top(&mut e) - before).abs() < 0.5, "hwpx={hwpx}: 되돌리면 표도 줄어든다");
        assert!(save(&mut e) == o, "hwpx={hwpx}: 되돌린 저장본");
    }
}

/// 메모가 걸린 글을 지우면(앞뒤 글까지 함께여도, 자리마다 한 요청으로 지워도) 메모도 사라지고, 되돌리면 내용째 돌아온다.
#[test]
fn an_erased_memo_comes_back_with_its_words() {
    for hwpx in [false, true] {
        let o = slot_fixture(hwpx, SlotKind::Memo);
        for (a, b) in [(2, 4), (1, 5), (0, 6)] {
            let mut e = open(&o);
            let was = [body(0), cell(0)].map(|at| state(para(e.core_for_test(), &at)));
            let erase = |at: TextPos| EditCmd::DeleteRange { from: at.clone(), to: TextPos { offset: b, ..at } };
            for cmds in [vec![erase(body(a))], vec![erase(cell(a))], vec![erase(body(a)), erase(cell(a))]] {
                e.apply(&cmds, 0).unwrap();
                for c in &cmds {
                    let EditCmd::DeleteRange { from, .. } = c else { unreachable!() };
                    let now = state(para(e.core_for_test(), from));
                    assert_eq!((now.at.len(), now.memos.len()), (0, 0), "hwpx={hwpx} {a}..{b} {from:?}: 메모도 사라진다");
                }
                save(&mut e);
                e.undo(0).unwrap().expect("되돌리기");
                assert_eq!([body(0), cell(0)].map(|at| state(para(e.core_for_test(), &at))), was, "hwpx={hwpx} {a}..{b}");
                assert!(save(&mut e) == o, "hwpx={hwpx} {a}..{b}: 되돌린 저장본");
            }
        }
    }
}

/// 글상자와 그 안 표의 칸에서도 같다. 지우든 빈 글로 바꾸든 메모가 사라지고, 되돌리면 내용째 돌아온다. 다른 글로 바꾸면 남는다.
#[test]
fn a_memo_in_a_box_follows_its_words() {
    for hwpx in [false, true] {
        let memo = para(open(&slot_fixture(false, SlotKind::Memo)).core_for_test(), &cell(0)).clone();
        let o = reshape(&box_fixture(false, false), hwpx, |paras| {
            let Some(Control::Shape(s)) = paras[0].controls.iter_mut().find(|c| matches!(c, Control::Shape(_))) else { panic!("글상자") };
            s.drawing_mut().and_then(|d| d.text_box.as_mut()).expect("글상자").paragraphs[0] = memo.clone();
            let Some(Control::Shape(s)) = paras[2].controls.iter_mut().find(|c| matches!(c, Control::Shape(_))) else { panic!("글상자") };
            let inner = &mut s.drawing_mut().and_then(|d| d.text_box.as_mut()).expect("글상자").paragraphs;
            let Some(Control::Table(t)) = inner.iter_mut().flat_map(|p| &mut p.controls).next() else { panic!("표") };
            t.cells[0].paragraphs[0] = memo.clone();
        });
        for spot in [BoxSpot::Plain, BoxSpot::TableCell(0)] {
            let mut e = open(&o);
            let head = spot.find(e.core_for_test());
            let was = state(deep(e.core_for_test(), &head));
            assert_eq!((was.text.as_str(), was.memos.len()), ("앞말뒷말끝말", 1), "hwpx={hwpx} {spot:?} 시험 문서");
            let at = TextPos { offset: 2, ..head.clone() };
            let erase = EditCmd::DeleteRange { from: at.clone(), to: TextPos { offset: 4, ..at.clone() } };
            for (cmd, text) in [(replace(at.clone(), 4, "새 낱말", &was), "새 낱말"), (replace(at.clone(), 4, "", &was), ""), (erase, "")] {
                e.apply(&[cmd], 0).unwrap();
                let want = wanted(&was, (2, 4), text);
                assert_eq!(state(deep(e.core_for_test(), &head)), want, "hwpx={hwpx} {spot:?} {text:?}");
                let out = save(&mut e);
                assert_eq!(state(deep(open(&out).core_for_test(), &head)), want, "hwpx={hwpx} {spot:?} {text:?}: 저장본");
                e.undo(0).unwrap().expect("되돌리기");
                assert_eq!(state(deep(e.core_for_test(), &head)), was, "hwpx={hwpx} {spot:?} {text:?}: 되돌린 뒤");
                assert!(save(&mut e) == o, "hwpx={hwpx} {spot:?} {text:?}: 되돌린 저장본");
            }
        }
    }
}

/// 줄 나눔까지 걸친 링크의 글을 바꾸면 이어진 글이 한 줄로 선다. 되돌리면 두 줄이다.
#[test]
fn a_line_break_goes_with_the_words_it_was_in() {
    for hwpx in [false, true] {
        let mut e = open(&slot_fixture(hwpx, SlotKind::Link));
        let breaks = [body(3), cell(3)].map(|at| EditCmd::InsertText { at, text: "\n".into() });
        e.apply(&breaks, 0).unwrap();
        let o = save(&mut e);
        for head in [body(0), cell(0)] {
            let mut e = open(&o);
            let was = state(para(e.core_for_test(), &head));
            assert_eq!((was.text.as_str(), was.fields[0]), ("앞말뒷\n말끝말", (0, 2, 5)));
            let lines = |e: &DocEngine| para(e.core_for_test(), &head).line_segs.iter().map(|l| l.text_start).collect::<Vec<_>>();
            // hwpx는 고친 문단의 줄을 적지 않으므로 다시 연 문서에는 줄이 없다.
            let two = lines(&e);
            assert_eq!(two.len(), if hwpx { 0 } else { 2 }, "hwpx={hwpx} {head:?}");
            for text in ["새", ""] {
                e.apply(&[replace(TextPos { offset: 2, ..head.clone() }, 5, text, &was)], 0).unwrap();
                assert_eq!(lines(&e).len(), 1, "hwpx={hwpx} {head:?} {text:?}: 한 줄");
                let out = save(&mut e);
                assert!(hwpx || lines(&open(&out)) == lines(&e), "{head:?} {text:?}: 저장본의 줄");
                e.undo(0).unwrap().expect("되돌리기");
                assert!(lines(&e) == two || lines(&e).len() == 2, "hwpx={hwpx} {head:?} {text:?}: 되돌린 줄 {:?}", lines(&e));
                assert!(save(&mut e) == o, "hwpx={hwpx} {head:?} {text:?}: 되돌린 저장본");
            }
        }
    }
}

/// 문단의 글자 `at` 앞에 책갈피를 놓는다.
fn mark(p: &mut Paragraph, at: usize) {
    p.char_offsets[at..].iter_mut().for_each(|o| *o += 8);
    p.char_count += 8;
    p.controls.push(Control::Bookmark(Bookmark { name: "자리".into() }));
    p.ctrl_data_records.push(None);
}

/// 본문 문단(`rows`가 0)이나 표의 칸마다 글자 1 앞에 책갈피가 있는 문서와, 그 책갈피 바로 뒤의 한 글자를 바꾸는 명령들(뒤에서부터).
fn many(n: usize, in_cells: bool, hwpx: bool) -> (Vec<u8>, Vec<EditCmd>) {
    let src = if in_cells { big_table_fixture(false, (n / 10) as u16) } else { edit_fixture(EditFixture::Plain { pages: (n / 10) as u32 }) };
    let mut core = DocumentCore::from_bytes(&src).expect("열기");
    let sec = &mut core.document_mut().sections[0];
    sec.raw_stream = None;
    let mut cmds = Vec::new();
    let mut touch = |p: &mut Paragraph, start: TextPos| {
        mark(p, 1);
        cmds.push(replace(start, 2, "새말", &state(p)));
    };
    if in_cells {
        let Control::Table(t) = &mut sec.paragraphs[1].controls[0] else { panic!("표") };
        for (i, c) in t.cells.iter_mut().enumerate() {
            touch(&mut c.paragraphs[0], TextPos { section: 0, para: 1, offset: 1, cell: vec![CellStep { control: 0, cell: i as u32, para: 0 }] });
        }
    } else {
        for (i, p) in sec.paragraphs.iter_mut().enumerate() {
            touch(p, TextPos { section: 0, para: i as u32, offset: 1, cell: vec![] });
        }
    }
    cmds.reverse();
    (if hwpx { core.export_hwpx_native() } else { core.export_hwp_native() }.expect("내보내기"), cmds)
}

#[test]
fn more_than_two_hundred_places_come_back_at_once() {
    for (in_cells, hwpx) in [(false, false), (false, true), (true, false), (true, true)] {
        let (o, cmds) = many(250, in_cells, hwpx);
        assert_eq!(cmds.len(), 250);
        let mut e = open(&o);
        e.apply(&cmds, 0).unwrap();
        let undo = |f: fn(&UndoView) -> bool| e.last_applied_for_test().iter().filter(|a| f(&a.undo)).count();
        assert_eq!(undo(|u| matches!(u, UndoView::Held)), 249, "칸={in_cells}: 하나만 잡는다");
        for c in &cmds {
            let EditCmd::ReplaceRange { start, .. } = c else { unreachable!() };
            let p = para(e.core_for_test(), start);
            assert_eq!(p.text.chars().skip(1).take(2).collect::<String>(), "새말");
            assert_eq!(p.control_text_positions().last(), Some(&1), "책갈피는 새 글 앞에 남는다");
        }
        let out = save(&mut e);
        e.undo(0).unwrap().expect("되돌리기");
        assert!(save(&mut e) == o, "칸={in_cells} hwpx={hwpx}: 되돌린 저장본");
        assert!(e.undo(0).unwrap().is_none(), "되돌리기 한 번에 모두");
        e.redo(0).unwrap().expect("다시 하기");
        assert!(save(&mut e) == out, "칸={in_cells} hwpx={hwpx}: 다시 한 저장본");
        e.undo(0).unwrap().expect("되돌리기");
        assert!(save(&mut e) == o, "칸={in_cells} hwpx={hwpx}: 끝으로 되돌린 저장본");
    }
}

#[test]
#[ignore = "시간 재기"]
fn replace_all_timing() {
    for in_cells in [false, true] {
        for n in [250, 1000, 2000] {
            let (o, cmds) = many(n, in_cells, false);
            let mut e = open(&o);
            e.ensure_base_for_test().unwrap();
            let t = Instant::now();
            e.apply(&cmds, 0).unwrap();
            let (apply, t) = (t.elapsed(), Instant::now());
            e.undo(0).unwrap().expect("되돌리기");
            println!("칸={in_cells} {n}곳: 바꾸기 {:.2}초, 되돌리기 {:.2}초", apply.as_secs_f32(), t.elapsed().as_secs_f32());
        }
    }
}
