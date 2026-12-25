//! 둘러싸기로 놓인 그림 옆을 비켜 흐르는 문단: 글을 지우고 나누고 합치고 글자를 키운 뒤에도 줄이 그림을 비켜 가는가.
//! `cargo test -p bitgeul-core --all-features --test beside_picture`
#![cfg(feature = "testkit")]

use bitgeul_core::engine::DocEngine;
use bitgeul_core::protocol::{Align, CellStep, CharProps, EditCmd, ParaProps, PicRef, Placement, TextPos};
use bitgeul_core::testkit::{clear_synth_lines, edit_fixture, png_bytes, put_mark, slot_fixture, EditFixture, SlotKind};
use rhwp::model::control::Control;
use rhwp::model::page::PageAreas;
use rhwp::model::paragraph::{LineSeg, Paragraph};
use rhwp::model::shape::VertRelTo;
use rhwp::renderer::render_tree::{RenderNode, RenderNodeType};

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

/// 저장되는 줄 값 전부.
fn segs(e: &DocEngine) -> Vec<Vec<LineSeg>> {
    paras(e).iter().map(|p| p.line_segs.clone()).collect()
}

/// "rhwp가 잰 줄" 표지를 뺀 줄 값.
fn bare(e: &DocEngine) -> Vec<Vec<LineSeg>> {
    let unmarked = |l: LineSeg| LineSeg { tag: l.tag & !LineSeg::TAG_IMPLEMENTATION_PROPERTY, ..l };
    segs(e).into_iter().map(|p| p.into_iter().map(unmarked).collect()).collect()
}

const LONG: &str = " 낱말이 이어지는 긴 글";

fn is_pic(c: &Control) -> bool {
    matches!(c, Control::Picture(_))
}

/// 본문의 문단에 달린 첫 개체의 자리.
fn object(e: &DocEngine, is: fn(&Control) -> bool) -> PicRef {
    let (para, control) = paras(e).iter().enumerate().find_map(|(p, x)| Some((p, x.controls.iter().position(is)?))).expect("개체");
    PicRef { section: 0, para: para as u32, cell: Vec::new(), control: control as u32 }
}

/// 문서 넷: (hwpx인가, 그림 문단).
const DOCS: [(bool, u32); 4] = [(false, 0), (true, 0), (false, 2), (true, 2)];

fn export(e: &mut DocEngine, hwpx: bool) -> Vec<u8> {
    clear_synth_lines(e.core_mut_for_test());
    let core = e.core_for_test();
    if hwpx { core.export_hwpx_native() } else { core.export_hwp_native() }.expect("내보내기")
}

/// 문단 `host`에 둘러싸기 그림(용지에서 자리를 센다)이 있고, 다음 문단("앞말뒷말끝말"과 긴 글, "뒷말"에 메모)과 그다음 문단(긴 글)이 그
/// 옆을 비켜 흐르는 문서. 줄은 모두 받은 것이다.
fn beside(hwpx: bool, host: u32) -> Vec<u8> {
    placed(hwpx, host, Placement::Wrap)
}

/// [`beside`]와 같고 그림의 놓임이 `placement`인 문서.
fn placed(hwpx: bool, host: u32, placement: Placement) -> Vec<u8> {
    let mut e = open(&words(hwpx, host));
    let name = e.put_picture(png_bytes(30, 30)).expect("그림").name;
    let pic = EditCmd::InsertPicture { at: at(host, 0), name, width: Some(12_000), height: Some(12_000), placement };
    e.apply(&[pic], 0).expect("그림");
    export(&mut e, hwpx)
}

/// [`beside`]에서 그림을 뺀 문서.
fn words(hwpx: bool, host: u32) -> Vec<u8> {
    let memo = open(&slot_fixture(false, SlotKind::Memo));
    let noted = |p: &&Paragraph| p.controls.iter().any(|c| matches!(c, Control::Field(f) if !f.memo_paragraphs.is_empty()));
    let words = paras(&memo).iter().find(noted).expect("메모").clone();
    let mut e = open(&edit_fixture(EditFixture::Plain { pages: 1 }));
    let core = e.core_mut_for_test();
    let next = host as usize + 1;
    core.document_mut().sections[0].paragraphs[next] = words;
    core.insert_text_native(0, next, 6, &LONG.repeat(8)).expect("긴 글");
    core.insert_text_native(0, next + 1, 0, &LONG.repeat(8)).expect("긴 글");
    // 갈아 끼운 문단의 뒤를 이어 센다.
    let mut y = 0;
    for l in core.document_mut().sections[0].paragraphs.iter_mut().flat_map(|p| &mut p.line_segs) {
        (l.vertical_pos, y) = (y, y + l.line_height + l.line_spacing);
    }
    export(&mut e, hwpx)
}

/// 그림의 (위, 아래, 너비). 자리는 줄과 같이 본문 맨 위에서 센다.
fn picture(e: &DocEngine) -> Option<(i32, i32, i32)> {
    let sec = &e.core_for_test().document().sections[0];
    let page = &sec.section_def.page_def;
    let pic = sec.paragraphs.iter().flat_map(|p| &p.controls).find_map(|c| if let Control::Picture(p) = c { Some(&p.common) } else { None })?;
    assert_eq!(pic.vert_rel_to, VertRelTo::Paper, "용지에서 센 그림");
    let y = pic.vertical_offset as i32 - (page.margin_top + page.margin_header) as i32;
    Some((y, y + pic.height as i32, pic.width as i32))
}

/// 그림 옆의 줄은 모두 비켜 가고 나머지 줄은 모두 전폭이며, 문단이 틈도 겹침도 없이 이어지는가.
fn goes_around(e: &DocEngine) -> bool {
    let all = segs(e);
    let full = all.iter().flatten().map(|l| l.segment_width).max().unwrap_or(0);
    let pic = picture(e);
    let beside = |l: &LineSeg| pic.is_some_and(|(y, end, _)| l.vertical_pos < end && l.vertical_pos + l.text_height > y);
    let clear = |l: &LineSeg| l.column_start >= pic.map_or(1, |p| p.2);
    let flat: Vec<&LineSeg> = all.iter().flatten().collect();
    let joined = flat.windows(2).all(|w| w[1].vertical_pos == w[0].vertical_pos + w[0].line_height + w[0].line_spacing);
    joined && flat.iter().all(|l| beside(l) == clear(l) && beside(l) == (l.segment_width < full))
}

fn typed(para: u32, offset: u32, text: &str) -> EditCmd {
    EditCmd::InsertText { at: at(para, offset), text: text.into() }
}

/// 명령들: (이름, 차례로 할 명령, 고친 문단들). `n`은 그림 다음 문단이다.
fn cases(n: u32) -> Vec<(&'static str, Vec<EditCmd>, std::ops::Range<u32>)> {
    let split = |offset| EditCmd::SplitParagraph { at: at(n, offset) };
    vec![
        ("메모가 걸린 글을 빈 글로", vec![EditCmd::ReplaceRange { start: at(n, 2), end: at(n, 4), text: String::new(), expect: "뒷말".into() }], n..n + 1),
        ("글 지우기", vec![erase(at(n + 1, 1), at(n + 1, 3))], n + 1..n + 2),
        ("글 두 번 지우기", vec![erase(at(n + 1, 5), at(n + 1, 6)), erase(at(n + 1, 4), at(n + 1, 5))], n + 1..n + 2),
        ("많이 지워 아래 문단이 올라오기", vec![erase(at(n + 1, 1), at(n + 1, 60)), erase(at(n, 10), at(n, 80))], n..n + 2),
        ("여러 문단에 걸쳐 지우기", vec![erase(at(n, 5), at(n + 1, 3))], n..n + 1),
        ("문단 나누기", vec![split(20)], n..n + 2),
        ("문단 두 번 나누기", vec![split(20), EditCmd::SplitParagraph { at: at(n + 1, 0) }], n..n + 3),
        ("메모가 걸린 글 안에서 나누기", vec![split(3)], n..n + 2),
        ("그림 문단에서 나누기", vec![EditCmd::SplitParagraph { at: at(n - 1, 3) }], n - 1..n + 1),
        ("문단 합치기", vec![EditCmd::JoinWithPrevious { at: at(n + 1, 0) }], n..n + 1),
        ("글자 크게", vec![EditCmd::FormatChars { start: at(n + 1, 1), end: at(n + 1, 6), props: CharProps { size: Some(2000), ..CharProps::default() } }], n + 1..n + 2),
        ("글 넣기", vec![typed(n, 6, "가"), typed(n, 7, "나"), typed(n, 8, &LONG.repeat(3))], n..n + 1),
    ]
}

/// 저장본을 다시 연 문서. 쪽 수가 같아야 한다.
fn again(e: &mut DocEngine, what: &str) -> DocEngine {
    let saved = open(&save(e));
    assert_eq!(saved.page_count(), e.page_count(), "{what}: 저장본의 쪽 수");
    saved
}

/// 글을 지우고 나누고 합치고 글자를 키워도 그림 옆의 줄은 그림을 비켜 간다. 그림이 쪽의 맨 위에 있든 가운데에 있든, 이어서 여러 번 고치든
/// 같다. 고치지 않은 문단의 줄은 비켜 가는 자리가 그대로면 바이트까지 받은 대로다. 저장본을 다시 연 줄도 같고, 되돌리면 받은 줄과
/// 받은 바이트다.
#[test]
fn lines_keep_going_around_the_picture() {
    let mut wrong = Vec::new();
    for (hwpx, host) in DOCS {
        let o = beside(hwpx, host);
        let start = open(&o);
        let (was, was_segs) = (lines(&start), segs(&start));
        assert!(goes_around(&start) && was[host as usize + 1].len() > 2, "hwpx={hwpx} host={host}: 시험 문서 {was:?}");
        for (name, cmds, edited) in cases(host + 1) {
            let what = format!("hwpx={hwpx} 그림 문단 {host} {name}");
            let mut e = open(&o);
            for (k, cmd) in cmds.iter().enumerate() {
                e.apply(std::slice::from_ref(cmd), k as u64 * 5000).unwrap_or_else(|x| panic!("{what}: {x:?}"));
                if !goes_around(&e) {
                    wrong.push(format!("{what} {k}: {:?}", lines(&e)));
                }
            }
            let now = segs(&e);
            let grown = now.len() as i64 - was_segs.len() as i64;
            for (i, p) in was_segs.iter().enumerate() {
                let to = if (i as u32) < edited.start { i } else { (i as i64 + grown) as usize };
                if edited.contains(&(to as u32)) || to < edited.start as usize && i >= edited.start as usize {
                    continue;
                }
                let flat = |all: &[LineSeg]| all.iter().map(|l| LineSeg { vertical_pos: l.vertical_pos - all[0].vertical_pos, ..l.clone() }).collect::<Vec<_>>();
                let cuts = |l: &[LineSeg]| l.iter().map(|l| (l.text_start, l.column_start, l.segment_width)).collect::<Vec<_>>();
                if cuts(p) == cuts(&now[to]) && flat(p) != flat(&now[to]) {
                    wrong.push(format!("{what}: 고치지 않은 문단 {i}의 줄이 바뀜 {:?} -> {:?}", p, now[to]));
                }
            }
            let saved = again(&mut e, &what);
            if segs(&saved) != now {
                wrong.push(format!("{what}: 저장본의 줄"));
            }
            (0..cmds.len()).for_each(|_| drop(e.undo(0).expect("되돌리기").expect("기록")));
            if segs(&e) != was_segs {
                wrong.push(format!("{what}: 되돌린 줄 {:?}", lines(&e)));
            }
            if save(&mut e) != o {
                wrong.push(format!("{what}: 되돌린 저장본"));
            }
            (0..cmds.len()).for_each(|_| drop(e.redo(0).expect("다시 하기").expect("기록")));
            if segs(&e) != now {
                wrong.push(format!("{what}: 다시 한 줄"));
            }
        }
    }
    assert!(wrong.is_empty(), "{}건\n{}", wrong.len(), wrong.join("\n"));
}

/// 취소선과 형광펜은 줄을 바꾸지 않으므로 그림 옆의 줄을 다시 재지 않고 받은 대로 둔다. 옆의 글을 지우는 일과 한 요청에 들어도 줄은 하나씩 한
/// 것과 같다.
#[test]
fn strikes_and_highlights_leave_the_lines_alone() {
    for (hwpx, host) in DOCS {
        let what = format!("hwpx={hwpx} 그림 문단 {host}");
        let (o, n) = (beside(hwpx, host), host + 1);
        let deco = |para, end| EditCmd::FormatChars {
            start: at(para, 1),
            end: at(para, end),
            props: CharProps { strike: Some(true), shade: Some("#ffff00".into()), ..CharProps::default() },
        };
        let was = segs(&open(&o));
        let lines_after = |steps: &[Vec<EditCmd>]| {
            let mut e = open(&o);
            for (k, cmds) in steps.iter().enumerate() {
                e.apply(cmds, k as u64 * 5000).unwrap_or_else(|x| panic!("{what} {k}: {x:?}"));
            }
            let now = segs(&e);
            assert_eq!(segs(&again(&mut e, &what)), now, "{what}: 저장본의 줄");
            steps.iter().for_each(|_| drop(e.undo(0).expect("되돌리기").expect("기록")));
            assert!(segs(&e) == was && save(&mut e) == o, "{what}: 되돌린 줄과 저장본");
            now
        };
        assert_eq!(lines_after(&[vec![deco(n, 6), deco(n + 1, 5)]]), was, "{what}: 받은 줄 그대로");
        let steps = [vec![deco(n, 6)], vec![erase(at(n + 1, 1), at(n + 1, 60))], vec![deco(n + 1, 5)]];
        let apart = lines_after(&steps);
        assert_ne!(apart, was, "{what}: 지운 문단의 줄은 바뀐다");
        assert_eq!(lines_after(&[steps.concat()]), apart, "{what}: 한 요청");
    }
}

/// 그림이 앞에 있는 문단에 스타일을 입혀도 문단은 제자리에 있고(쪽이 늘지 않는다) 저장할 수 있다.
#[test]
fn a_style_keeps_the_paragraph_in_place() {
    for hwpx in [false, true] {
        let o = beside(hwpx, 0);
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

/// 저장본을 다시 연 줄이 지금 줄과 같은가. rhwp가 잰 줄(표지가 있다)은 hwpx에 적히지 않는다.
fn saved_alike(e: &mut DocEngine, what: &str) -> bool {
    let (now, saved) = (segs(e), segs(&again(e, what)));
    let made = |p: &[LineSeg]| p.iter().any(|l| l.tag & LineSeg::TAG_IMPLEMENTATION_PROPERTY != 0);
    now.len() == saved.len() && now.iter().zip(&saved).all(|(now, saved)| now == saved || made(now) && saved.is_empty())
}

/// 되돌리면 받은 줄과 받은 바이트이고, 다시 하면 처음 한 줄이다. 저장본을 다시 연 줄도 같다.
fn there_and_back(e: &mut DocEngine, o: &[u8], what: &str) {
    let (now, was) = (segs(e), segs(&open(o)));
    assert!(saved_alike(e, what), "{what}: 저장본의 줄");
    e.undo(0).expect("되돌리기").expect("기록");
    assert_eq!(segs(e), was, "{what}: 되돌린 줄");
    assert!(save(e) == o, "{what}: 되돌린 저장본");
    e.redo(0).expect("다시 하기").expect("기록");
    assert_eq!(segs(e), now, "{what}: 다시 한 줄");
}

/// 한글은 늘 조합으로 들어온다. 조합하는 동안에도 줄은 그림을 비켜 가고, 조합을 버리면 받은 줄 그대로다.
#[test]
fn composing_goes_around_the_picture() {
    for (hwpx, host) in DOCS {
        let what = format!("hwpx={hwpx} 그림 문단 {host}");
        let (o, n) = (beside(hwpx, host), host + 1);
        let mut e = open(&o);
        let was = segs(&e);
        for (at, text) in [(at(n, 6), "ㅎ"), (at(n, 6), "하"), (at(n, 6), "한"), (at(n + 1, 3), "가"), (at(n + 1, 3), "각"), (at(n + 3, 1), "나")] {
            e.compose(&at, text).expect("조합");
            assert!(goes_around(&e), "{what} {text}: {:?}", lines(&e));
        }
        e.compose(&at(n + 3, 1), "").expect("조합 버리기");
        assert_eq!(segs(&e), was, "{what}: 버린 뒤의 줄");
        assert!(save(&mut e) == o, "{what}: 버린 뒤의 저장본");
        e.compose(&at(n, 6), "한").expect("조합");
        e.apply(&[typed(n, 6, "한")], 0).expect("넣기");
        assert!(goes_around(&e), "{what}: {:?}", lines(&e));
        there_and_back(&mut e, &o, &what);
    }
}

/// 그림을 지우거나 옮기거나 크기를 바꾸거나 그림이 든 문단을 지우면 옆의 줄이 따라간다.
#[test]
fn lines_follow_the_picture() {
    for (hwpx, host) in DOCS {
        let o = beside(hwpx, host);
        let start = open(&o);
        let is_pic = |c: &Control| matches!(c, Control::Picture(_));
        let control = paras(&start)[host as usize].controls.iter().position(is_pic).expect("그림") as u32;
        let target = PicRef { section: 0, para: host, cell: Vec::new(), control };
        let set = |width, height, dx, dy| EditCmd::SetPicture { target: target.clone(), width, height, natural: false, dx, dy, placement: None };
        let mut cases = vec![
            ("그림 지우기", EditCmd::DeletePicture { target: target.clone() }),
            ("그림 크게", set(Some(15_000), Some(15_000), 0, 0)),
            ("그림 작게", set(Some(12_000), Some(5_000), 0, 0)),
            ("그림을 아래로", set(None, None, 0, 4_000)),
        ];
        if host > 0 {
            cases.push(("그림이 든 문단 지우기", erase(at(host - 1, 3), at(host + 1, 2))));
        }
        for (name, cmd) in cases {
            let what = format!("hwpx={hwpx} 그림 문단 {host} {name}");
            let mut e = open(&o);
            e.apply(&[cmd], 0).unwrap_or_else(|x| panic!("{what}: {x:?}"));
            assert!(goes_around(&e), "{what}: {:?} {:?}", picture(&e), lines(&e));
            there_and_back(&mut e, &o, &what);
        }
    }
}

/// 그림 옆에서 쪽을 나누면 앞 절반은 그대로 비켜 가고, 새 쪽으로 넘어간 문단은 전폭이다.
#[test]
fn a_page_break_beside_the_picture() {
    for (hwpx, host) in DOCS {
        let what = format!("hwpx={hwpx} 그림 문단 {host}");
        let (o, n) = (beside(hwpx, host), host as usize + 1);
        let mut e = open(&o);
        let was = segs(&e);
        e.apply(&[EditCmd::PageBreak { at: at(n as u32, 60), on: true }], 0).expect("쪽 나누기");
        let now = segs(&e);
        assert_eq!(e.page_count(), 2, "{what}");
        assert_eq!(now[..n], was[..n], "{what}: 앞 문단");
        assert!(now[n].iter().all(|l| l.column_start >= 12_000), "{what}: 앞 절반 {:?}", now[n]);
        let full = now.iter().flatten().map(|l| l.segment_width).max();
        assert!(now[n + 1..].iter().flatten().all(|l| l.column_start == 0 && Some(l.segment_width) == full), "{what}: 새 쪽 {:?}", lines(&e));
        there_and_back(&mut e, &o, &what);
    }
}

/// 그림 아래의 문단에 위 간격을 주면 그 문단과 뒤 문단이 그만큼 내려간다.
#[test]
fn a_gap_below_the_picture_stays() {
    for (hwpx, host) in DOCS {
        let what = format!("hwpx={hwpx} 그림 문단 {host}");
        let (o, p) = (beside(hwpx, host), host + 4);
        let mut e = open(&o);
        let was = segs(&e);
        let props = ParaProps { space_before: Some(1000), ..ParaProps::default() };
        e.apply(&[EditCmd::FormatParas { start: at(p, 0), end: at(p, 0), props }], 0).expect("문단 모양");
        let now = segs(&e);
        let down: Vec<i32> = was.iter().zip(&now).map(|(a, b)| b[0].vertical_pos - a[0].vertical_pos).collect();
        let gap = down[p as usize];
        assert!(gap > 0, "{what}: {down:?}");
        assert!(down[..p as usize].iter().all(|d| *d == 0) && down[p as usize..].iter().all(|d| *d == gap), "{what}: {down:?}");
        there_and_back(&mut e, &o, &what);
    }
}

/// 앞 그림 옆을 고쳐 뒤 그림의 문단이 오르내려도, 용지에 놓인 뒤 그림 옆의 줄은 그 그림을 비켜 간다. 앞 문단에 그림이 둘이라 rhwp가 그 옆을
/// 재지 못해도 같다.
#[test]
fn a_picture_below_is_measured_where_it_lands() {
    for (hwpx, host, two) in DOCS.iter().flat_map(|(x, h)| [(*x, *h, false), (*x, *h, true)]) {
        let below = host + 4;
        let mut e = open(&beside(hwpx, host));
        let name = e.put_picture(png_bytes(20, 20)).expect("그림").name;
        let pic = EditCmd::InsertPicture { at: at(below, 0), name, width: Some(9_000), height: Some(3_000), placement: Placement::Wrap };
        e.apply(&[pic], 0).expect("그림");
        if two {
            let name = e.put_picture(png_bytes(10, 10)).expect("그림").name;
            let pic = EditCmd::InsertPicture { at: at(host, 0), name, width: Some(3_000), height: Some(3_000), placement: Placement::Wrap };
            e.apply(&[pic], 10_000).expect("그림");
        }
        let o = export(&mut e, hwpx);
        // 뒤 그림이 든 문단부터의 줄은 뒤 그림 옆일 때만 좁다(그 앞의 줄은 rhwp가 깎지 못한다).
        let lands = |e: &DocEngine| {
            let sec = &e.core_for_test().document().sections[0];
            let has = |p: &Paragraph| p.controls.iter().filter_map(|c| if let Control::Picture(p) = c { Some(p.common.clone()) } else { None }).next();
            let (k, pic) = sec.paragraphs.iter().enumerate().filter_map(|(k, p)| Some((k, has(p)?))).nth(1).expect("뒤 그림");
            let y = pic.vertical_offset as i32 - (sec.section_def.page_def.margin_top + sec.section_def.page_def.margin_header) as i32;
            let beside = |l: &LineSeg| l.vertical_pos < y + pic.height as i32 && l.vertical_pos + l.text_height > y;
            let rows: Vec<&LineSeg> = sec.paragraphs[k..].iter().flat_map(|p| &p.line_segs).collect();
            (rows.iter().all(|l| beside(l) == (l.column_start >= 9_000)), rows.iter().filter(|l| beside(l)).count())
        };
        let start = lands(&open(&o));
        assert!(start.0 && start.1 == 2, "hwpx={hwpx} 그림 문단 {host} 둘 {two}: 시험 문서 {start:?}");
        for (name, cmd) in [
            ("나누기", EditCmd::SplitParagraph { at: at(host + 3, 1) }),
            ("줄 늘리기", typed(host + 1, 6, &LONG.repeat(6))),
            ("줄 줄이기", erase(at(host + 2, 1), at(host + 2, 40))),
        ] {
            let what = format!("hwpx={hwpx} 그림 문단 {host} 둘 {two} {name}");
            let mut e = open(&o);
            e.apply(&[cmd], 0).unwrap_or_else(|x| panic!("{what}: {x:?}"));
            assert!(two || lines(&e).last() != lines(&open(&o)).last(), "{what}: 뒤 문단이 움직인다");
            assert!(lands(&e).0, "{what}: {:?}", lines(&e));
            there_and_back(&mut e, &o, &what);
        }
    }
}

/// 다른 도구가 만든 hwpx에는 줄 배치가 없는 문단이 있다. 고치지 않은 그런 문단에는 줄을 적지 않는다(저장본에는 없는 줄이라 쪽이 갈린다).
/// 그림 옆을 고치거나 그림을 새로 넣어도 저장되고, 저장본을 다시 연 줄도 같다.
#[test]
fn a_paragraph_without_lines_stays_so() {
    for (host, bare) in [(0, 2), (2, 0), (2, 3)] {
        let mut e = open(&beside(true, host));
        e.core_mut_for_test().document_mut().sections[0].paragraphs[bare..].iter_mut().for_each(|p| p.line_segs.clear());
        let o = export(&mut e, true);
        let was = segs(&open(&o));
        assert!(was[bare..].iter().all(Vec::is_empty) && was[..bare].iter().all(|l| !l.is_empty()), "시험 문서 {was:?}");
        let mut all = cases(host + 1);
        for (para, placement) in [(host + 1, Placement::Wrap), (host + 2, Placement::Wrap), (host + 1, Placement::Inline)] {
            let name = open(&o).put_picture(png_bytes(20, 20)).expect("그림").name;
            let pic = EditCmd::InsertPicture { at: at(para, 0), name, width: Some(9_000), height: Some(6_000), placement };
            all.push(("그림 넣기", vec![pic], para..para + 1));
        }
        for (name, cmds, edited) in all {
            let what = format!("그림 문단 {host}, 줄 없는 문단 {bare}부터, {name} {edited:?}");
            let mut e = open(&o);
            e.put_picture(png_bytes(20, 20)).expect("그림");
            for (k, cmd) in cmds.iter().enumerate() {
                e.apply(std::slice::from_ref(cmd), k as u64 * 5000).unwrap_or_else(|x| panic!("{what}: {x:?}"));
            }
            let now = segs(&e);
            // 받은 번호로 `bare`부터인 문단 가운데 고친 문단의 뒤.
            let from = (bare + now.len()).saturating_sub(was.len()).max(edited.end as usize);
            assert!(now[from..].iter().all(Vec::is_empty), "{what}: {:?}", lines(&e));
            again(&mut e, &what);
            (0..cmds.len()).for_each(|_| drop(e.undo(0).expect("되돌리기").expect("기록")));
            assert_eq!(segs(&e), was, "{what}: 되돌린 줄");
            assert!(save(&mut e) == o, "{what}: 되돌린 저장본");
            (0..cmds.len()).for_each(|_| drop(e.redo(0).expect("다시 하기").expect("기록")));
            assert_eq!(segs(&e), now, "{what}: 다시 한 줄");
        }
    }
}

/// 그림 옆에 서식까지 붙여도 줄은 그림을 비켜 간다. 붙인 바로 뒤에 치거나 조합하는 글도 같고, 되돌리면 받은 줄과 받은 바이트다.
#[test]
fn a_paste_with_looks_goes_around_the_picture() {
    let mut from = open(&edit_fixture(EditFixture::Plain { pages: 1 }));
    let big = CharProps { size: Some(1600), ..CharProps::default() };
    let centered = ParaProps { align: Some(Align::Center), ..ParaProps::default() };
    let look = |p| EditCmd::FormatChars { start: at(p, 0), end: at(p, 5), props: big.clone() };
    let cmds = [typed(0, 0, LONG), typed(1, 0, &LONG.repeat(4)), typed(2, 0, LONG), look(0), look(1), look(2)];
    from.apply(&cmds, 0).expect("뜰 글");
    from.apply(&[EditCmd::FormatParas { start: at(1, 0), end: at(1, 0), props: centered }], 0).expect("뜰 글");
    let rich = from.copy_rich(&at(0, 1), &at(2, 9)).expect("뜨기").expect("뜬 것").0.away();
    let mut wrong = Vec::new();
    for (hwpx, host) in DOCS {
        for (para, offset) in [(host + 1, 20), (host + 1, 6), (host + 2, 0)] {
            let what = format!("hwpx={hwpx} 그림 문단 {host} 문단 {para} 자리 {offset}");
            let o = beside(hwpx, host);
            let mut e = open(&o);
            e.apply(&[EditCmd::PasteRich { at: at(para, offset), after: None, clip: 0, rich: Some(rich.clone()) }], 0).expect("붙이기");
            let now = lines(&e);
            let kept = segs(&e);
            if !goes_around(&e) {
                wrong.push(format!("{what} 붙이기: {now:?}"));
                continue;
            }
            for text in ["ㅎ", "한", ""] {
                e.compose(&at(para + 2, 9), text).expect("조합");
                assert!(goes_around(&e), "{what} 조합 {text}: {:?}", lines(&e));
            }
            assert_eq!(segs(&e), kept, "{what}: 조합을 버린 줄");
            there_and_back(&mut e, &o, &what);
            e.apply(&[typed(para + 2, 9, &LONG.repeat(3))], 10_000).expect("이어 치기");
            assert!(goes_around(&e), "{what} 이어 치기: {:?}", lines(&e));
            assert_eq!(segs(&again(&mut e, &what)), segs(&e), "{what}: 이어 친 저장본의 줄");
        }
    }
    assert!(wrong.is_empty(), "{}\n{}", wrong.len(), wrong.join("\n"));
}

/// 화면은 그림을 늘 글자처럼 넣고, 놓임은 그 뒤에 바꾼다. 놓임과 크기를 어떻게 바꾸든 줄은 처음부터 그렇게 넣은 것과 같다: 둘러싸기면
/// 옆의 줄이 그림을 비켜 가고 아니면 모두 전폭이다.
#[test]
fn a_changed_placement_is_like_a_fresh_one() {
    use Placement::{Front, Inline, Wrap};
    let mut wrong = Vec::new();
    for (hwpx, host) in DOCS {
        let o = words(hwpx, host);
        for (from, to, size) in [Inline, Wrap, Front].iter().flat_map(|f| [Inline, Wrap, Front].map(|t| [(*f, t, 12_000), (*f, t, 9_000)])).flatten() {
            if from == to && size == 12_000 {
                continue;
            }
            let what = format!("hwpx={hwpx} 그림 문단 {host} {from:?} → {to:?} {size}");
            let mut e = open(&o);
            let name = e.put_picture(png_bytes(30, 30)).expect("그림").name;
            let put = |placement, size| EditCmd::InsertPicture { at: at(host, 0), name: name.clone(), width: Some(size), height: Some(size), placement };
            e.apply(&[put(to, size)], 0).unwrap_or_else(|x| panic!("{what}: {x:?}"));
            let (fresh, drawn) = (bare(&e), lines(&e));
            e.undo(0).expect("되돌리기").expect("기록");
            e.apply(&[put(from, 12_000)], 10_000).unwrap_or_else(|x| panic!("{what}: {x:?}"));
            let new = Some(size).filter(|s| *s != 12_000);
            let set = EditCmd::SetPicture { target: object(&e, is_pic), width: new, height: new, natural: false, dx: 0, dy: 0, placement: Some(to).filter(|t| *t != from) };
            e.apply(&[set], 20_000).unwrap_or_else(|x| panic!("{what}: {x:?}"));
            if bare(&e) != fresh {
                wrong.push(format!("{what}: {:?} 처음부터 {drawn:?}", lines(&e)));
            }
            if to == Wrap && !goes_around(&e) {
                wrong.push(format!("{what}: 비켜 가지 않음"));
            }
            if !saved_alike(&mut e, &what) {
                wrong.push(format!("{what}: 저장본의 줄"));
            }
            let now = segs(&e);
            (0..2).for_each(|_| drop(e.undo(0).expect("되돌리기").expect("기록")));
            if save(&mut e) != o {
                wrong.push(format!("{what}: 되돌린 저장본"));
            }
            (0..2).for_each(|_| drop(e.redo(0).expect("다시 하기").expect("기록")));
            if segs(&e) != now {
                wrong.push(format!("{what}: 다시 한 줄"));
            }
        }
    }
    assert!(wrong.is_empty(), "{}건\n{}", wrong.len(), wrong.join("\n"));
}

/// 받은 그림의 놓임을 바꾸거나 바꾸면서 옮겨도 같다. 옆이 아니던 문단이 여전히 옆이 아니면 줄은 받은 대로다(세로로만 움직인다).
#[test]
fn a_received_picture_changes_its_placement() {
    use Placement::{Front, Inline, Wrap};
    for (hwpx, host) in DOCS {
        for (from, to, dy) in [(Inline, Wrap, 0), (Inline, Wrap, 3_000), (Wrap, Inline, 0), (Front, Wrap, 0), (Wrap, Front, 0), (Inline, Front, 0)] {
            let what = format!("hwpx={hwpx} 그림 문단 {host} {from:?} → {to:?} {dy}");
            let o = placed(hwpx, host, from);
            let mut e = open(&o);
            let was = segs(&e);
            let set = EditCmd::SetPicture { target: object(&e, is_pic), width: None, height: None, natural: false, dx: 0, dy, placement: Some(to) };
            e.apply(&[set], 0).unwrap_or_else(|x| panic!("{what}: {x:?}"));
            let now = segs(&e);
            if to == Wrap {
                assert!(goes_around(&e), "{what}: {:?} {:?}", picture(&e), lines(&e));
            }
            let clear = |p: &[LineSeg]| p.iter().all(|l| l.column_start == 0);
            assert!(to == Wrap || now.iter().all(|p| clear(p)), "{what}: {:?}", lines(&e));
            let flat = |p: &[LineSeg]| p.iter().map(|l| LineSeg { vertical_pos: 0, ..l.clone() }).collect::<Vec<_>>();
            for (i, (a, b)) in was.iter().zip(&now).enumerate().filter(|(i, (a, b))| *i != host as usize && clear(a) && clear(b)) {
                assert_eq!(flat(a), flat(b), "{what}: 문단 {i}");
            }
            there_and_back(&mut e, &o, &what);
        }
    }
}

/// 본문에 그려진 줄과 그림: 줄마다 (문단, 줄, 위, 아래, 왼쪽), 그림의 (위, 아래, 오른쪽). 모두 px다.
type Drawn = (Vec<(usize, u32, f64, f64, f64)>, Option<(f64, f64, f64)>);

fn drawn(e: &DocEngine) -> Drawn {
    fn walk(n: &RenderNode, out: &mut Drawn) {
        let b = &n.bbox;
        match &n.node_type {
            RenderNodeType::TextLine(l) if l.section_index == Some(0) => out.0.push((l.para_index.unwrap_or(0), l.line_index.unwrap_or(0), b.y, b.y + b.height, b.x)),
            RenderNodeType::Table(_) => {}
            RenderNodeType::Image(_) => out.1 = Some((b.y, b.y + b.height, b.x + b.width)),
            _ => n.children.iter().for_each(|c| walk(c, out)),
        }
    }
    let mut out = Drawn::default();
    walk(&e.core_for_test().build_page_render_tree(0).expect("쪽").root, &mut out);
    out
}

/// 그려진 대로 보아, 글이 있는 줄은 그림 옆이면 비켜 가고 아니면 전폭인가. 어긋난 줄을 돌려준다.
fn drawn_wrong(e: &DocEngine) -> Vec<String> {
    let (rows, pic) = drawn(e);
    let (top, bottom, right) = pic.expect("그려진 그림");
    let text = |p: usize| !paras(e)[p].text.is_empty();
    let beside = |(_, _, y, end, _): &(usize, u32, f64, f64, f64)| *y < bottom - 1.0 && *end > top + 1.0;
    let wrong = |l: &&(usize, u32, f64, f64, f64)| text(l.0) && beside(l) != (l.4 >= right - 1.0);
    rows.iter().filter(wrong).map(|l| format!("{l:?}")).collect()
}

/// 그림과 겹쳐 그려진 표들의 (위, 아래).
fn on_picture(e: &DocEngine) -> Vec<(i32, i32)> {
    fn walk(n: &RenderNode, tables: &mut Vec<(f64, f64)>, pics: &mut Vec<(f64, f64)>) {
        let row = (n.bbox.y, n.bbox.y + n.bbox.height);
        match n.node_type {
            RenderNodeType::Table(_) => tables.push(row),
            RenderNodeType::Image(_) => pics.push(row),
            _ => {}
        }
        n.children.iter().for_each(|c| walk(c, tables, pics));
    }
    let (mut tables, mut pics) = (Vec::new(), Vec::new());
    walk(&e.core_for_test().build_page_render_tree(0).expect("쪽").root, &mut tables, &mut pics);
    let meets = |(y, end): &&(f64, f64)| pics.iter().any(|(top, bottom)| *y < bottom - 1.0 && *end > top + 1.0);
    tables.iter().filter(meets).map(|(y, end)| (*y as i32, *end as i32)).collect()
}

/// 그림 옆에서 표를 넣고 지워도 표 앞의 글은 그림을 비켜 가고, 그림 아래로 밀린 표 뒤의 글은 전폭이다. 지우면 다시 옆으로 올라와 비켜 간다.
#[test]
fn a_table_beside_the_picture() {
    let mut wrong = Vec::new();
    for (hwpx, host) in DOCS {
        let o = beside(hwpx, host);
        let n = host + 1;
        assert!(drawn_wrong(&open(&o)).is_empty(), "시험 문서 {:?}", drawn_wrong(&open(&o)));
        let places = [("글 가운데", n, 60), ("글 처음", n, 0), ("글 끝", n + 1, 104), ("다음 문단 처음", n + 1, 0), ("그림 문단 처음", host, 0), ("그림 문단 가운데", host, 3), ("그림 아래", n + 3, 1)];
        for (name, p, offset) in places {
            let what = format!("hwpx={hwpx} 그림 문단 {host} {name}");
            let mut e = open(&o);
            let was = segs(&e);
            e.apply(&[EditCmd::TableCreate { at: at(p, offset), rows: 2, cols: 2 }], 0).unwrap_or_else(|x| panic!("{what}: {x:?}"));
            let bad = drawn_wrong(&e);
            if !bad.is_empty() {
                wrong.push(format!("{what} 넣기: {bad:?} {:?}", drawn(&e).1));
            }
            let reopened = again(&mut e, &what);
            for (whose, e) in [("화면", &e), ("저장본", &reopened)] {
                if !on_picture(e).is_empty() {
                    wrong.push(format!("{what} 넣기: {whose}의 표 {:?}가 그림 {:?}과 겹침", on_picture(e), drawn(e).1));
                }
            }
            let made = segs(&e);
            if !saved_alike(&mut e, &what) || drawn(&again(&mut e, &what)) != drawn(&e) {
                wrong.push(format!("{what} 넣기: 저장본의 줄"));
            }
            let table = object(&e, |c| matches!(c, Control::Table(_)));
            e.apply(&[EditCmd::TableDelete { table }], 10_000).unwrap_or_else(|x| panic!("{what}: {x:?}"));
            let bad = drawn_wrong(&e);
            if !bad.is_empty() || !goes_around(&e) {
                wrong.push(format!("{what} 지우기: {bad:?} {:?}", lines(&e)));
            }
            let gone = segs(&e);
            if !saved_alike(&mut e, &what) || drawn(&again(&mut e, &what)) != drawn(&e) {
                wrong.push(format!("{what} 지우기: 저장본의 줄"));
            }
            e.undo(0).expect("되돌리기").expect("기록");
            if segs(&e) != made {
                wrong.push(format!("{what}: 지우기를 되돌린 줄"));
            }
            e.undo(0).expect("되돌리기").expect("기록");
            if segs(&e) != was || save(&mut e) != o {
                wrong.push(format!("{what}: 되돌린 저장본"));
            }
            (0..2).for_each(|_| drop(e.redo(0).expect("다시 하기").expect("기록")));
            if segs(&e) != gone {
                wrong.push(format!("{what}: 다시 한 줄"));
            }
        }
    }
    assert!(wrong.is_empty(), "{}건\n{}", wrong.len(), wrong.join("\n"));
}

/// 표가 있는 문서를 받아 표 앞이나 뒤의 글을 고치고 표를 지운다. 표 뒤의 자리는 적힌 줄이 아니라 그려진 데서 센다.
#[test]
fn edits_around_a_received_table() {
    let mut wrong = Vec::new();
    for (hwpx, host) in DOCS {
        let n = host + 1;
        let mut e = open(&beside(hwpx, host));
        e.apply(&[EditCmd::TableCreate { at: at(n, 60), rows: 2, cols: 2 }], 0).expect("표");
        let o = save(&mut e);
        // 표지 없는 줄로만 받은 표는 rhwp가 그림 아래로 밀지 않는다. 그런 표 뒤의 글은 표 아래에서도 그림을 비켜야 한다.
        let flat_table = export(&mut e, hwpx);
        let e = open(&o);
        assert!(drawn_wrong(&e).is_empty(), "시험 문서 {:?}", drawn_wrong(&e));
        let (was, table) = (segs(&e), object(&e, |c| matches!(c, Control::Table(_))));
        let after = table.para + 2;
        let cases = [
            ("앞에 치기", typed(n, 6, "가"), n),
            ("앞을 지우기", erase(at(n, 10), at(n, 40)), n),
            ("뒤에 치기", typed(after, 5, "가"), after),
            ("뒤를 나누기", EditCmd::SplitParagraph { at: at(after, 5) }, after),
            ("뒤를 지우기", erase(at(after, 5), at(after, 7)), after),
            ("표 지우기", EditCmd::TableDelete { table: table.clone() }, table.para),
        ];
        for (name, cmd, edited) in cases {
            let what = format!("hwpx={hwpx} 그림 문단 {host} {name}");
            let mut e = open(&o);
            e.apply(&[cmd], 0).unwrap_or_else(|x| panic!("{what}: {x:?}"));
            let bad = drawn_wrong(&e);
            if !bad.is_empty() {
                wrong.push(format!("{what}: {bad:?} {:?}", lines(&e)));
            }
            let flat = |p: &[LineSeg]| p.iter().map(|l| LineSeg { vertical_pos: l.vertical_pos - p[0].vertical_pos, ..l.clone() }).collect::<Vec<_>>();
            let now = segs(&e);
            if name != "표 지우기" && (0..edited as usize).any(|i| flat(&was[i]) != flat(&now[i])) {
                wrong.push(format!("{what}: 앞 문단의 줄이 바뀜"));
            }
            if name.starts_with("앞") && (edited as usize + 1..was.len()).any(|i| flat(&was[i]) != flat(&now[i])) {
                wrong.push(format!("{what}: 뒤 문단의 줄이 바뀜 {:?} -> {:?}", lines(&open(&o)), lines(&e)));
            }
            there_and_back(&mut e, &o, &what);
        }
        let what = format!("hwpx={hwpx} 그림 문단 {host} 밀리지 않은 표 뒤에 치기");
        let mut e = open(&flat_table);
        assert!(drawn_wrong(&e).iter().any(|l| l.starts_with(&format!("({after}, 0"))), "{what}: 시험 문서 {:?}", drawn(&e));
        e.apply(&[typed(after, 5, "가")], 0).expect("치기");
        if let Some(l) = drawn_wrong(&e).iter().find(|l| l.starts_with(&format!("({after},"))) {
            wrong.push(format!("{what}: {l} {:?}", lines(&e)));
        }
        there_and_back(&mut e, &flat_table, &what);
    }
    assert!(wrong.is_empty(), "{}건\n{}", wrong.len(), wrong.join("\n"));
}

/// 각주는 각주 안에 커서를 두고도 지운다. 그때도 본문에서 지운 것과 줄이 같다.
#[test]
fn dropping_a_note_from_inside() {
    for (hwpx, host) in DOCS {
        let n = host + 1;
        let mut e = open(&beside(hwpx, host));
        e.apply(&[EditCmd::MakeNote { at: at(n, 20), after: None }], 0).expect("각주");
        let o = export(&mut e, hwpx);
        let note = object(&open(&o), |c| matches!(c, Control::Footnote(_)));
        assert_eq!(note.para, n);
        let mut body = open(&o);
        assert!(goes_around(&body), "각주를 넣은 줄 {:?}", lines(&body));
        body.apply(&[EditCmd::DropNote { at: at(n, 20), control: Some(note.control) }], 0).expect("본문에서");
        assert!(goes_around(&body), "본문에서 지운 줄 {:?}", lines(&body));
        let mut inside = open(&o);
        let on = TextPos { cell: vec![CellStep { control: note.control, cell: 0, para: 0 }], ..at(n, 0) };
        inside.apply(&[EditCmd::DropNote { at: on, control: None }], 0).expect("각주 안에서");
        let what = format!("hwpx={hwpx} 그림 문단 {host}");
        assert_eq!(segs(&inside), segs(&body), "{what}: 줄");
        assert!(save(&mut inside) == save(&mut body), "{what}: 저장본");
        there_and_back(&mut inside, &o, &what);
    }
}

/// 글 앞에 놓인 그림은 줄과 상관없다. 둘러싸기 그림의 옆에 넣고, 그 문단과 뒤 문단을 고쳐도 줄은 둘러싸기 그림만 비켜 간다.
#[test]
fn a_picture_in_front_does_not_matter() {
    for (hwpx, host) in DOCS {
        let (o, n) = (beside(hwpx, host), host + 1);
        let what = format!("hwpx={hwpx} 그림 문단 {host}");
        let mut e = open(&o);
        let name = e.put_picture(png_bytes(20, 20)).expect("그림").name;
        let front = EditCmd::InsertPicture { at: at(n, 6), name, width: Some(5_000), height: Some(5_000), placement: Placement::Front };
        let edits = [front, typed(n, 8, "가"), erase(at(n + 1, 3), at(n + 1, 5)), EditCmd::SplitParagraph { at: at(n, 30) }];
        let steps = edits.len();
        for (k, cmd) in edits.into_iter().enumerate() {
            e.apply(&[cmd], k as u64 * 10_000).unwrap_or_else(|x| panic!("{what} {k}: {x:?}"));
            assert!(goes_around(&e), "{what} {k}: {:?}", lines(&e));
        }
        assert!(saved_alike(&mut e, &what), "{what}: 저장본의 줄");
        (0..steps).for_each(|_| drop(e.undo(0).expect("되돌리기").expect("기록")));
        assert!(save(&mut e) == o, "{what}: 되돌린 저장본");
    }
}

/// 두 쪽 넘는 문서. 받은 문서처럼 줄의 세로 자리를 쪽마다 맨 위부터 세고, 쪽은 문단과 문단 사이에서 갈린다.
fn pages(hwpx: bool) -> Vec<u8> {
    let mut e = open(&words(false, 0));
    let core = e.core_mut_for_test();
    for p in 2..32 {
        let end = core.document().sections[0].paragraphs[p].text.chars().count();
        core.split_paragraph_native(0, p, end, None).expect("문단");
        core.insert_text_native(0, p + 1, 0, &LONG.repeat(6)).expect("글");
    }
    let sec = &mut core.document_mut().sections[0];
    let page = PageAreas::from_page_def_for_page(&sec.section_def.page_def, 1).body_area;
    let mut y = 0;
    for p in &mut sec.paragraphs {
        p.source_line_seg_vertical_pos = None;
        let high: i32 = p.line_segs.iter().map(|l| l.line_height + l.line_spacing).sum();
        y = if y + high > page.bottom - page.top { 0 } else { y };
        for l in &mut p.line_segs {
            (l.vertical_pos, y) = (y, y + l.line_height + l.line_spacing);
        }
    }
    export(&mut e, hwpx)
}

/// 쪽 아래쪽에 둘러싸기 그림을 놓아도 그림이 없는 다음 쪽의 줄은 받은 그대로다. rhwp는 쪽의 끝을 보지 않고 다음 쪽 문단까지 비켜 놓는다.
#[test]
fn a_low_picture_leaves_the_next_page_alone() {
    let mut wrong = Vec::new();
    for hwpx in [false, true] {
        let o = pages(hwpx);
        let (was, tops) = (segs(&open(&o)), lines(&open(&o)).iter().map(|p| p[0].1).collect::<Vec<_>>());
        let next = (1..tops.len()).find(|k| tops[*k] < tops[*k - 1]).expect("다음 쪽");
        let pages = open(&o).page_count();
        assert!(pages > 1 && next > 8, "시험 문서 {pages}쪽 {tops:?}");
        let half = tops[..next].iter().position(|y| *y > tops[next - 1] * 55 / 100).expect("아래쪽 문단");
        for (name, host, straight) in [("절반 아래", half, false), ("쪽 끝", next - 2, false), ("절반 아래에 바로", half, true), ("쪽 끝에 바로", next - 2, true), ("첫 쪽 위", 2, false)] {
            let what = format!("hwpx={hwpx} {name} 문단 {host}");
            let mut e = open(&o);
            let picture = e.put_picture(png_bytes(30, 30)).expect("그림").name;
            let put = |placement| EditCmd::InsertPicture { at: at(host as u32, 0), name: picture.clone(), width: Some(12_000), height: Some(12_000), placement };
            let mut steps = 1;
            if straight {
                e.apply(&[put(Placement::Wrap)], 0).unwrap_or_else(|x| panic!("{what}: {x:?}"));
            } else {
                e.apply(&[put(Placement::Inline)], 0).unwrap_or_else(|x| panic!("{what}: {x:?}"));
                let set = EditCmd::SetPicture { target: object(&e, is_pic), width: None, height: None, natural: false, dx: 0, dy: 0, placement: Some(Placement::Wrap) };
                e.apply(&[set], 10_000).unwrap_or_else(|x| panic!("{what}: {x:?}"));
                steps = 2;
            }
            let now = segs(&e);
            let changed: Vec<usize> = (next..was.len()).filter(|k| now[*k] != was[*k]).collect();
            if !changed.is_empty() {
                wrong.push(format!("{what}: 다음 쪽 {next}부터 바뀐 문단 {changed:?} {:?} 처음 {:?}", lines(&e)[changed[0]], lines(&open(&o))[changed[0]]));
            }
            if now[host + 1].iter().chain(&now[host]).all(|l| l.column_start == 0) {
                wrong.push(format!("{what}: 비켜 가지 않음"));
            }
            if !saved_alike(&mut e, &what) {
                wrong.push(format!("{what}: 저장본의 줄"));
            }
            // 그 뒤의 글을 쳐도 다음 쪽은 그대로다.
            e.apply(&[typed(host as u32 + 1, 3, "가")], 20_000).expect("치기");
            let typed: Vec<usize> = (next..was.len()).filter(|k| segs(&e)[*k] != was[*k]).collect();
            if !typed.is_empty() {
                wrong.push(format!("{what}: 친 뒤 바뀐 문단 {typed:?}"));
            }
            e.undo(0).expect("되돌리기").expect("기록");
            (0..steps).for_each(|_| drop(e.undo(0).expect("되돌리기").expect("기록")));
            if segs(&e) != was || save(&mut e) != o {
                wrong.push(format!("{what}: 되돌린 저장본"));
            }
            (0..steps).for_each(|_| drop(e.redo(0).expect("다시 하기").expect("기록")));
            if segs(&e) != now {
                wrong.push(format!("{what}: 다시 한 줄"));
            }
        }
    }
    assert!(wrong.is_empty(), "{}건\n{}", wrong.len(), wrong.join("\n"));
}

/// 한/글은 자리차지 표의 높이를 줄의 세로 자리에 넣는다: 표 뒤 문단을 그만큼 내려 적거나, 표가 든 문단의 줄을 표 아래에 적는다. 그런 표를
/// 지우면 뒤 글이 표가 있던 자리로 올라온다.
#[test]
fn a_deleted_table_leaves_no_hole() {
    const HIGH: i32 = 9_000;
    let mut wrong = Vec::new();
    for (hwpx, host) in DOCS {
        for (name, below, own) in [("뒤 문단을 내려 적은 표", 1, false), ("줄을 표 아래에 적은 표", 0, false), ("그림과 한 문단의 표", 1, true)] {
            for (place, para, offset) in [("그림 옆", host + 1, 60), ("그림 아래", host + 3, 1)] {
                let what = format!("hwpx={hwpx} 그림 문단 {host} {name} {place}");
                if own && place == "그림 아래" {
                    continue;
                }
                let mut e = open(&beside(false, host));
                e.apply(&[EditCmd::TableCreate { at: at(para, offset), rows: 2, cols: 2 }], 0).expect("표");
                let made = object(&e, |c| matches!(c, Control::Table(_)));
                let core = e.core_mut_for_test();
                let list = &mut core.document_mut().sections[0].paragraphs;
                let mut table = list[made.para as usize].controls[made.control as usize].clone();
                if let Control::Table(t) = &mut table {
                    t.cells.iter_mut().for_each(|c| c.height = HIGH as u32 / 2);
                    t.common.height = HIGH as u32;
                    if let Some(raw) = t.raw_ctrl_data.get_mut(16..20) {
                        raw.copy_from_slice(&(HIGH as u32).to_le_bytes());
                    }
                }
                let mut o = open(&beside(false, host));
                let core = o.core_mut_for_test();
                let on = if own { host } else { para };
                put_mark(core, &at(on, 0), table);
                let list = &mut core.document_mut().sections[0].paragraphs;
                list[on as usize + below..].iter_mut().flat_map(|p| &mut p.line_segs).for_each(|l| l.vertical_pos += HIGH);
                let o = export(&mut o, hwpx);
                let mut e = open(&o);
                let tops = |e: &DocEngine| lines(e).iter().map(|p| p[0].1).collect::<Vec<_>>();
                let was = tops(&e);
                e.apply(&[EditCmd::TableDelete { table: object(&e, |c| matches!(c, Control::Table(_))) }], 0).unwrap_or_else(|x| panic!("{what}: {x:?}"));
                if !goes_around(&e) {
                    wrong.push(format!("{what}: {:?} 처음 {was:?}", lines(&e)));
                }
                there_and_back(&mut e, &o, &what);
            }
        }
    }
    assert!(wrong.is_empty(), "{}건\n{}", wrong.len(), wrong.join("\n"));
}

/// 한 문단에 그림이 둘이면 rhwp가 옆의 줄을 재지 못한다. 그래도 고친 글 문단에 rhwp가 잰 줄이라는 표지를 남기지 않는다. 저장본에는 그
/// 표지가 없어, 화면과 쪽이 다르게 나뉘고 저장이 거절될 수 있다. 넣은 표의 문단에는 남긴다: rhwp는 그 표지가 있어야 표를 그림 아래로 민다.
#[test]
fn edits_beside_two_pictures_leave_no_mark() {
    for (hwpx, host) in DOCS {
        let mut e = open(&beside(false, host));
        let mut second = paras(&e)[host as usize].controls.iter().find(|c| is_pic(c)).expect("그림").clone();
        if let Control::Picture(p) = &mut second {
            p.common.horizontal_offset += 20_000;
        }
        put_mark(e.core_mut_for_test(), &at(host, 0), second);
        let o = export(&mut e, hwpx);
        assert_eq!(paras(&open(&o))[host as usize].controls.iter().filter(|c| is_pic(c)).count(), 2, "시험 문서");
        let n = host + 1;
        let cases = [
            ("표 넣기", EditCmd::TableCreate { at: at(n, 60), rows: 2, cols: 2 }),
            ("치기", typed(n, 6, "가")),
            ("나누기", EditCmd::SplitParagraph { at: at(n, 60) }),
            ("지우기", erase(at(n, 10), at(n, 40))),
        ];
        for (name, cmd) in cases {
            let what = format!("hwpx={hwpx} 그림 문단 {host} {name}");
            let mut e = open(&o);
            e.apply(&[cmd], 0).unwrap_or_else(|x| panic!("{what}: {x:?}"));
            let holds = |p: &Paragraph| p.controls.iter().any(|c| matches!(c, Control::Table(_)));
            let marked = |p: &&Paragraph| p.line_segs.iter().any(|l| l.tag & LineSeg::TAG_IMPLEMENTATION_PROPERTY != 0);
            assert!(paras(&e).iter().filter(marked).all(holds), "{what}: 표지가 남은 줄 {:?}", lines(&e));
            let reopened = again(&mut e, &what);
            assert_eq!((on_picture(&e), on_picture(&reopened)), (vec![], vec![]), "{what}: 그림과 겹친 표");
            there_and_back(&mut e, &o, &what);
        }
    }
}

/// 이어 누른 Backspace는 되돌리기 한 번이다. 줄이 줄어 뒤 문단이 올라왔어도 한 번에 되돌리면 받은 그대로다. 그림이 든 문단도 그렇다.
#[test]
fn erasing_letter_by_letter_beside_the_picture_returns_at_once() {
    for (hwpx, host) in DOCS {
        for (name, para, times) in [("옆 문단", host + 1, 60), ("다음 문단", host + 2, 60), ("그림 문단", host, 3)] {
            let what = format!("hwpx={hwpx} 그림 문단 {host} {name}");
            let o = beside(hwpx, host);
            let mut e = open(&o);
            let end = paras(&e)[para as usize].text.chars().count() as u32;
            for k in 0..times.min(end) {
                e.apply(&[erase(at(para, end - k - 1), at(para, end - k))], u64::from(k) * 100).unwrap_or_else(|x| panic!("{what} {k}: {x:?}"));
            }
            assert!(goes_around(&e), "{what}: {:?}", lines(&e));
            there_and_back(&mut e, &o, &what);
            e.undo(0).expect("되돌리기").expect("기록");
            assert!(e.undo(0).expect("되돌리기").is_none(), "{what}: 한 묶음");
        }
    }
}
