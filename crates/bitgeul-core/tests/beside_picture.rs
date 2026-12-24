//! 둘러싸기로 놓인 그림 옆을 비켜 흐르는 문단: 글을 지우고 나누고 합치고 글자를 키운 뒤에도 줄이 그림을 비켜 가는가.
//! `cargo test -p bitgeul-core --all-features --test beside_picture`
#![cfg(feature = "testkit")]

use bitgeul_core::engine::DocEngine;
use bitgeul_core::protocol::{CharProps, EditCmd, Placement, TextPos};
use bitgeul_core::testkit::{clear_synth_lines, edit_fixture, png_bytes, slot_fixture, EditFixture, SlotKind};
use rhwp::model::control::Control;
use rhwp::model::paragraph::Paragraph;

fn at(para: u32, offset: u32) -> TextPos {
    TextPos { section: 0, para, offset, cell: vec![] }
}

fn erase(from: TextPos, to: TextPos) -> EditCmd {
    EditCmd::DeleteRange { from, to }
}

fn open(o: &[u8]) -> DocEngine {
    DocEngine::open(o).expect("열기")
}

fn save(e: &mut DocEngine) -> Vec<u8> {
    let snap = e.export_for_save().expect("내보내기");
    let bytes = snap.merged().expect("병합");
    snap.check(&bytes).expect("검증");
    bytes
}

fn paras(e: &DocEngine) -> &[Paragraph] {
    &e.core_for_test().document().sections[0].paragraphs
}

/// 줄 하나: (글 자리, 세로 자리, 왼쪽 자리, 너비).
type Line = (u32, i32, i32, i32);

fn lines(e: &DocEngine) -> Vec<Vec<Line>> {
    let of = |p: &Paragraph| p.line_segs.iter().map(|l| (l.text_start, l.vertical_pos, l.column_start, l.segment_width)).collect();
    paras(e).iter().map(of).collect()
}

const LONG: &str = " 낱말이 이어지는 긴 글";

/// 문단 0에 둘러싸기 그림이 있고, 문단 1("앞말뒷말끝말"과 긴 글, "뒷말"에 메모)과 문단 2(긴 글)가 그 옆을 비켜 흐르는 문서.
fn beside(hwpx: bool) -> Vec<u8> {
    let memo = open(&slot_fixture(false, SlotKind::Memo));
    let noted = |p: &&Paragraph| p.controls.iter().any(|c| matches!(c, Control::Field(f) if !f.memo_paragraphs.is_empty()));
    let words = paras(&memo).iter().find(noted).expect("메모").clone();
    let mut e = open(&edit_fixture(EditFixture::Plain { pages: 1 }));
    let core = e.core_mut_for_test();
    core.document_mut().sections[0].paragraphs[1] = words;
    core.insert_text_native(0, 1, 6, &LONG.repeat(8)).expect("긴 글");
    core.insert_text_native(0, 2, 0, &LONG.repeat(8)).expect("긴 글");
    let name = e.put_picture(png_bytes(30, 30)).expect("그림").name;
    let pic = EditCmd::InsertPicture { at: at(0, 0), name, width: Some(12_000), height: Some(12_000), placement: Placement::Wrap };
    e.apply(&[pic], 0).expect("그림");
    clear_synth_lines(e.core_mut_for_test());
    let core = e.core_for_test();
    if hwpx { core.export_hwpx_native() } else { core.export_hwp_native() }.expect("내보내기")
}

/// 그림의 높이. 이 위에서 시작하는 줄은 그림을 비켜 간다.
const TALL: i32 = 12_000;

/// 그림 옆의 줄은 모두 비켜 가고 그 아래 줄은 모두 전폭인가.
fn goes_around(all: &[Vec<Line>]) -> bool {
    let full = all.iter().flatten().map(|l| l.3).max().unwrap_or(0);
    all[1..].iter().flatten().all(|&(_, v, left, width)| (v < TALL) == (left > 0) && (v < TALL) == (width < full))
}

/// 명령들: (이름, 명령).
fn cases() -> Vec<(&'static str, EditCmd)> {
    vec![
        ("메모가 걸린 글을 빈 글로", EditCmd::ReplaceRange { start: at(1, 2), end: at(1, 4), text: String::new(), expect: "뒷말".into() }),
        ("글 지우기", erase(at(2, 1), at(2, 3))),
        ("여러 문단에 걸쳐 지우기", erase(at(1, 5), at(2, 3))),
        ("문단 나누기", EditCmd::SplitParagraph { at: at(1, 20) }),
        ("문단 합치기", EditCmd::JoinWithPrevious { at: at(2, 0) }),
        ("글자 크게", EditCmd::FormatChars { start: at(2, 1), end: at(2, 6), props: CharProps { size: Some(2000), ..CharProps::default() } }),
    ]
}

/// 글을 지우고 나누고 합치고 글자를 키워도 그림 옆의 줄은 그림을 비켜 간다. 저장본을 다시 연 줄도 같고, 되돌리면 받은 줄과 받은 바이트다.
#[test]
fn lines_keep_going_around_the_picture() {
    for hwpx in [false, true] {
        let o = beside(hwpx);
        let was = lines(&open(&o));
        assert!(goes_around(&was) && was[1].len() > 2, "hwpx={hwpx}: 시험 문서 {was:?}");
        for (name, cmd) in cases() {
            let what = format!("hwpx={hwpx} {name}");
            let mut e = open(&o);
            e.apply(&[cmd], 0).unwrap_or_else(|x| panic!("{what}: {x:?}"));
            let now = lines(&e);
            assert!(goes_around(&now), "{what}: {now:?}");
            let saved = open(&save(&mut e));
            assert_eq!(saved.page_count(), e.page_count(), "{what}: 저장본의 쪽 수");
            // hwpx는 병합이 rhwp가 잰 줄을 빼고 적어, 다시 열 때 새로 잰다.
            if !hwpx {
                assert_eq!(lines(&saved), now, "{what}: 저장본의 줄");
            }
            e.undo(0).expect("되돌리기").expect("기록");
            assert_eq!(lines(&e), was, "{what}: 되돌린 줄");
            assert!(save(&mut e) == o, "{what}: 되돌린 저장본");
            e.redo(0).expect("다시 하기").expect("기록");
            assert_eq!(lines(&e), now, "{what}: 다시 한 줄");
        }
    }
}

/// 그림이 앞에 있는 문단에 스타일을 입혀도 문단은 제자리에 있고(쪽이 늘지 않는다) 저장할 수 있다.
#[test]
fn a_style_keeps_the_paragraph_in_place() {
    for hwpx in [false, true] {
        let o = beside(hwpx);
        let was = lines(&open(&o));
        // 그림 아래의 문단 하나, 그림 옆의 문단 하나, 이어진 두 문단.
        for (first, last) in [(3, 3), (2, 2), (3, 4), (2, 5)] {
            let what = format!("hwpx={hwpx} 문단 {first}~{last}");
            let mut e = open(&o);
            let pages = e.page_count();
            e.apply(&[EditCmd::ApplyStyle { start: at(first, 0), end: at(last, 0), style: 1 }], 0).expect("스타일");
            let now = lines(&e);
            assert_eq!(e.page_count(), pages, "{what}: 쪽 수");
            let top = |l: &[Vec<Line>], p: u32| l[p as usize][0].1;
            assert_eq!(top(&now, first), top(&was, first), "{what}: 첫 문단의 자리");
            for w in now.windows(2) {
                let (a, b) = (&w[0], &w[1]);
                assert_eq!(b[0].1 - a[a.len() - 1].1, 1600, "{what}: 문단이 틈도 겹침도 없이 이어진다 {now:?}");
            }
            assert_ne!(now[first as usize], was[first as usize], "{what}: 스타일의 여백이 줄에 들었다");
            assert_eq!(open(&save(&mut e)).page_count(), pages, "{what}: 저장본의 쪽 수");
            e.undo(0).expect("되돌리기").expect("기록");
            assert_eq!(lines(&e), was, "{what}: 되돌린 줄");
            assert!(save(&mut e) == o, "{what}: 되돌린 저장본");
        }
    }
}
