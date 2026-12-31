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
    put_picture(&mut e, host, 12_000, 12_000, placement);
    export(&mut e, hwpx)
}

/// `para`번 문단 처음에 그림을 단다. 줄은 받은 문서처럼 놓는다: 둘러싸기면 그림 옆의 줄만 그림을 비켜 간다. 그림을 놓는 명령은 둘레의 줄을
/// 맞추지 않으므로 여기서 다시 잰다.
fn put_picture(e: &mut DocEngine, para: u32, width: u32, height: u32, placement: Placement) {
    let flat = segs(e);
    let name = e.put_picture(png_bytes(30, 30)).expect("그림").name;
    e.apply(&[EditCmd::InsertPicture { at: at(para, 0), name, width: Some(width), height: Some(height), placement }], 0).expect("그림");
    if placement == Placement::Inline {
        return;
    }
    let core = e.core_mut_for_test();
    for (p, flat) in core.document_mut().sections[0].paragraphs.iter_mut().zip(flat) {
        (p.line_segs, p.layout_float_band) = (flat, false);
    }
    if placement == Placement::Wrap {
        core.delete_text_native(0, para as usize, 0, 0).expect("그림 옆의 줄");
    }
}

/// `para`번 문단에 한 글자를 넣었다 지운다. 그 문단의 줄이 제자리에 맞게 다시 놓인다.
fn touch(e: &mut DocEngine, para: u32) {
    e.apply(&[typed(para, 0, "가")], 0).expect("넣기");
    e.apply(&[erase(at(para, 0), at(para, 1))], 0).expect("지우기");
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

/// 저장본을 다시 연 줄이 지금 줄과 같은가. rhwp가 잰 줄(표지가 있다)은 hwpx에 적히지 않는다. 쪽마다 다시 세지 않고 받은 구역이 여러 쪽이면 저장할 때
/// 쪽마다 다시 세어 적으므로(`page_lines`), 그때는 줄의 세로 자리 대신 글이 보이는 자리를 견준다.
fn saved_alike(e: &mut DocEngine, what: &str) -> bool {
    let mut again = again(e, what);
    let (now, saved) = (segs(e), segs(&again));
    let made = |p: &[LineSeg]| p.iter().any(|l| l.tag & LineSeg::TAG_IMPLEMENTATION_PROPERTY != 0);
    let same = |now: &[Vec<LineSeg>]| now.len() == saved.len() && now.iter().zip(&saved).all(|(now, saved)| now == saved || made(now) && saved.is_empty());
    let turns = |p: &[Vec<LineSeg>]| p.iter().flatten().zip(p.iter().flatten().skip(1)).any(|(a, b)| b.vertical_pos < a.vertical_pos);
    if same(&now) || turns(&now) || !turns(&saved) {
        return same(&now);
    }
    let tops = saved.iter().flatten().map(|l| l.vertical_pos).collect::<Vec<_>>();
    let mut moved = now.clone();
    moved.iter_mut().flatten().zip(tops).for_each(|(l, top)| l.vertical_pos = top);
    same(&moved) && look(e) == look(&mut again)
}

/// 문단마다 처음과 끝이 보이는 쪽과 높이.
fn look(e: &mut DocEngine) -> Vec<Option<(u32, i32)>> {
    let ends = paras(e).iter().map(|p| p.text.chars().count() as u32).enumerate();
    let spots: Vec<TextPos> = ends.flat_map(|(p, end)| [at(p as u32, 0), at(p as u32, end)]).collect();
    spots.iter().map(|p| e.caret_rect(p).expect("자리").map(|r| (r.page, r.y.round() as i32))).collect()
}

/// 되돌리면 받은 줄과 받은 바이트이고, 다시 하면 처음 한 줄이다. 저장본을 다시 연 줄도 같다.
fn there_and_back(e: &mut DocEngine, o: &[u8], what: &str) {
    let (now, was) = (segs(e), segs(&open(o)));
    assert!(saved_alike(e, what), "{what}: 저장본의 줄");
    e.undo(0).expect("되돌리기").expect("기록");
    let left: Vec<_> = segs(e).iter().zip(&was).enumerate().filter(|(_, (a, b))| a != b).map(|(k, (a, b))| format!("문단 {k}: {a:?} 받은 줄 {b:?}")).collect();
    assert!(left.is_empty() && paras(e).len() == was.len(), "{what}: 되돌린 줄 {left:#?}");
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

/// 그림이 든 문단을 글과 함께 지우면 옆의 줄이 전폭으로 돌아온다.
#[test]
fn erasing_the_picture_with_its_paragraph() {
    for (hwpx, host) in DOCS.into_iter().filter(|(_, host)| *host > 0) {
        let what = format!("hwpx={hwpx} 그림 문단 {host}");
        let o = beside(hwpx, host);
        let mut e = open(&o);
        e.apply(&[erase(at(host - 1, 3), at(host + 1, 2))], 0).unwrap_or_else(|x| panic!("{what}: {x:?}"));
        assert!(picture(&e).is_none() && goes_around(&e), "{what}: {:?} {:?}", picture(&e), lines(&e));
        there_and_back(&mut e, &o, &what);
    }
}

/// 그림을 바꾸고 지우고 옆에 표를 넣어도 둘레의 줄이 맞는다: 그림이 없어진 자리의 글은 전폭으로 펴지고, 커지거나 내려간 그림은 옆의 글이 비켜 간다.
/// 저장본을 다시 열어도 같고, 되돌리면 받은 바이트다. 한 번 더 고쳐도 그대로다.
#[test]
fn placing_objects_and_tables_keeps_the_lines_around_the_picture() {
    let mut wrong = Vec::new();
    for (hwpx, host) in DOCS {
        let (o, n) = (beside(hwpx, host), host + 1);
        let target = object(&open(&o), is_pic);
        let set = |width, dy, placement| EditCmd::SetPicture { target: target.clone(), width, height: width, natural: false, dx: 0, dy, placement };
        let cases = [
            ("그림 지우기", EditCmd::DeletePicture { target: target.clone() }),
            ("그림을 글자처럼", set(None, 0, Some(Placement::Inline))),
            ("그림을 글 앞으로", set(None, 0, Some(Placement::Front))),
            ("그림 크게", set(Some(15_000), 0, None)),
            ("그림을 아래로", set(None, 4_000, None)),
            ("표 넣기", EditCmd::TableCreate { at: at(n, 60), rows: 2, cols: 2 }),
        ];
        for (name, cmd) in cases {
            let what = format!("hwpx={hwpx} 그림 문단 {host} {name}");
            let mut e = open(&o);
            let was = segs(&e);
            e.apply(&[cmd], 0).unwrap_or_else(|x| panic!("{what}: {x:?}"));
            let now = segs(&e);
            let settled = match name {
                "그림 크게" | "그림을 아래로" => goes_around(&e),
                // 표는 그림 아래로 밀리므로 표 앞의 글만 그림을 비켜 간다.
                "표 넣기" => lines(&e)[n as usize].iter().all(|l| l.2 > 0),
                _ => now.iter().flatten().all(|l| l.column_start == 0),
            };
            if !settled {
                wrong.push(format!("{what}: 줄이 맞지 않는다 {:?}", lines(&e)));
            }
            let reopened = again(&mut e, &what);
            assert_eq!((on_picture(&e), on_picture(&reopened)), (vec![], vec![]), "{what}: 그림과 겹친 표");
            e.undo(0).expect("되돌리기").expect("기록");
            assert!(segs(&e) == was && save(&mut e) == o, "{what}: 되돌린 저장본");
            e.redo(0).expect("다시 하기").expect("기록");
            assert_eq!(segs(&e), now, "{what}: 다시 한 줄");
        }
    }
    assert!(wrong.is_empty(), "{}건\n{}", wrong.len(), wrong.join("\n"));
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
        put_picture(&mut e, below, 9_000, 3_000, Placement::Wrap);
        if two {
            let mut second = paras(&e)[host as usize].controls.iter().find(|c| is_pic(c)).expect("그림").clone();
            if let Control::Picture(p) = &mut second {
                (p.common.width, p.common.height) = (3_000, 3_000);
            }
            put_mark(e.core_mut_for_test(), &at(host, 0), second);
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
/// 그림 옆을 고쳐도 저장되고, 저장본을 다시 연 줄도 같다.
#[test]
fn a_paragraph_without_lines_stays_so() {
    for (host, bare) in [(0, 2), (2, 0), (2, 3)] {
        let mut e = open(&beside(true, host));
        e.core_mut_for_test().document_mut().sections[0].paragraphs[bare..].iter_mut().for_each(|p| p.line_segs.clear());
        let o = export(&mut e, true);
        let was = segs(&open(&o));
        assert!(was[bare..].iter().all(Vec::is_empty) && was[..bare].iter().all(|l| !l.is_empty()), "시험 문서 {was:?}");
        for (name, cmds, edited) in cases(host + 1) {
            let what = format!("그림 문단 {host}, 줄 없는 문단 {bare}부터, {name} {edited:?}");
            let mut e = open(&o);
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

/// 표가 있는 문서를 받아 표 앞이나 뒤의 글을 고친다. 표 뒤의 자리는 적힌 줄이 아니라 그려진 데서 센다.
#[test]
fn edits_around_a_received_table() {
    let mut wrong = Vec::new();
    for (hwpx, host) in DOCS {
        let n = host + 1;
        let mut e = open(&beside(hwpx, host));
        e.apply(&[EditCmd::TableCreate { at: at(n, 60), rows: 2, cols: 2 }], 0).expect("표");
        // 표를 넣은 둘레의 줄은 맞지 않는다. 고친 문단은 제자리를 찾는다.
        let made = object(&e, |c| matches!(c, Control::Table(_))).para;
        (n..n + 6).filter(|p| *p != made).for_each(|p| touch(&mut e, p));
        let o = save(&mut e);
        // 표지 없는 줄로만 받은 표는 rhwp가 그림 아래로 밀지 않는다. 그런 표 뒤의 글은 표 아래에서도 그림을 비켜야 한다.
        // 빛글은 hwpx의 새 표에 줄을 남기지 않으므로(`unline`) 줄은 같은 표를 rhwp로 바로 만들어 얻는다.
        let mut raw = open(&beside(hwpx, host));
        raw.core_mut_for_test().create_table_native(0, n as usize, 60, 2, 2).expect("rhwp 표");
        assert_eq!(object(&raw, |c| matches!(c, Control::Table(_))).para, made);
        for p in made as usize..made as usize + 2 {
            let from = paras(&raw)[p].line_segs.clone();
            let to = &mut e.core_mut_for_test().document_mut().sections[0].paragraphs[p].line_segs;
            if to.is_empty() {
                *to = from;
            }
        }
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
            ("표 문단에 치기", typed(table.para, 0, "가"), table.para),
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
            if (0..edited as usize).any(|i| flat(&was[i]) != flat(&now[i])) {
                wrong.push(format!("{what}: 앞 문단의 줄이 바뀜"));
            }
            if name.starts_with("앞") && (edited as usize + 1..was.len()).any(|i| flat(&was[i]) != flat(&now[i])) {
                wrong.push(format!("{what}: 뒤 문단의 줄이 바뀜 {:?} -> {:?}", lines(&open(&o)), lines(&e)));
            }
            let reopened = again(&mut e, &what);
            for (whose, e) in [("화면", &e), ("저장본", &reopened)] {
                if !on_picture(e).is_empty() {
                    wrong.push(format!("{what}: {whose}의 표 {:?}가 그림 {:?}과 겹침", on_picture(e), drawn(e).1));
                }
            }
            there_and_back(&mut e, &o, &what);
        }
        // 표가 든 문단에 글이 있는 문서에서 그 글을 지운다.
        let mut e = open(&o);
        e.apply(&[typed(table.para, 0, "가나다라")], 0).expect("표 문단에 치기");
        let worded = save(&mut e);
        for (name, from, to) in [("표 문단의 글 지우기", 1, 2), ("표 문단의 글 다 지우기", 0, 4)] {
            let what = format!("hwpx={hwpx} 그림 문단 {host} {name}");
            let mut e = open(&worded);
            e.apply(&[erase(at(table.para, from), at(table.para, to))], 0).unwrap_or_else(|x| panic!("{what}: {x:?}"));
            let bad = drawn_wrong(&e);
            let reopened = again(&mut e, &what);
            if !bad.is_empty() || !on_picture(&e).is_empty() || !on_picture(&reopened).is_empty() {
                wrong.push(format!("{what}: {bad:?} 겹친 표 {:?} 저장본 {:?} {:?}", on_picture(&e), on_picture(&reopened), lines(&e)));
            }
            there_and_back(&mut e, &worded, &what);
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

/// 글 앞에 놓인 그림은 줄과 상관없다. 둘러싸기 그림의 옆에 있어도, 그 문단과 뒤 문단을 고친 줄은 둘러싸기 그림만 비켜 간다.
#[test]
fn a_picture_in_front_does_not_matter() {
    for (hwpx, host) in DOCS {
        let n = host + 1;
        let what = format!("hwpx={hwpx} 그림 문단 {host}");
        let mut e = open(&beside(hwpx, host));
        put_picture(&mut e, n, 5_000, 5_000, Placement::Front);
        let o = export(&mut e, hwpx);
        let mut e = open(&o);
        assert!(goes_around(&e), "{what}: 시험 문서 {:?}", lines(&e));
        let edits = [typed(n, 8, "가"), erase(at(n + 1, 3), at(n + 1, 5)), EditCmd::SplitParagraph { at: at(n, 30) }];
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

/// 두 쪽 넘는 문서. 받은 문서처럼 줄의 세로 자리를 쪽마다 맨 위부터 센다. 쪽은 문단과 문단 사이에서 갈리거나, 문단 가운데에서도
/// 갈린다(`across`).
fn pages(hwpx: bool, across: bool) -> Vec<u8> {
    let mut e = open(&words(false, 0));
    let core = e.core_mut_for_test();
    for p in 2..32 {
        let end = core.document().sections[0].paragraphs[p].text.chars().count();
        core.split_paragraph_native(0, p, end, None).expect("문단");
        let times = if across && p == 4 { 9 } else { 6 };
        core.insert_text_native(0, p + 1, 0, &LONG.repeat(times)).expect("글");
    }
    let sec = &mut core.document_mut().sections[0];
    let page = PageAreas::from_page_def_for_page(&sec.section_def.page_def, 1).body_area;
    let mut y = 0;
    for p in &mut sec.paragraphs {
        p.source_line_seg_vertical_pos = None;
        let high: i32 = p.line_segs.iter().map(|l| l.line_height + l.line_spacing).sum();
        let below = |y: i32, high: i32| y + high > page.bottom - page.top;
        y = if !across && below(y, high) { 0 } else { y };
        for l in &mut p.line_segs {
            y = if below(y, l.line_height) { 0 } else { y };
            (l.vertical_pos, y) = (y, y + l.line_height + l.line_spacing);
        }
    }
    export(&mut e, hwpx)
}

/// 쪽 아래쪽에 둘러싸기 그림이 있는 문서에서 그 옆의 글을 고쳐도, 그림이 없는 다음 쪽의 줄은 비켜 가지 않는다. rhwp는 쪽의 끝을 보지 않고 다음
/// 쪽 문단까지 비켜 놓는다. 줄이 그대로인 고침이면 받은 자리 그대로이고, 글을 키워 쪽에서 넘친 줄이 있으면 그만큼 고르게 밀린다.
#[test]
fn a_low_picture_leaves_the_next_page_alone() {
    let mut wrong = Vec::new();
    for hwpx in [false, true] {
        let plain = pages(hwpx, false);
        let tops: Vec<i32> = lines(&open(&plain)).iter().map(|p| p[0].1).collect();
        let next = (1..tops.len()).find(|k| tops[*k] < tops[*k - 1]).expect("다음 쪽");
        assert!(open(&plain).page_count() > 1 && next > 8, "시험 문서 {tops:?}");
        let half = tops[..next].iter().position(|y| *y > tops[next - 1] * 55 / 100).expect("아래쪽 문단");
        for (name, host) in [("절반 아래", half), ("쪽 끝", next - 2), ("첫 쪽 위", 2)] {
            let mut e = open(&plain);
            let flat = segs(&e);
            put_picture(&mut e, host as u32, 12_000, 12_000, Placement::Wrap);
            let list = &mut e.core_mut_for_test().document_mut().sections[0].paragraphs;
            list[next..].iter_mut().zip(&flat[next..]).for_each(|(p, flat)| p.line_segs = flat.clone());
            let o = export(&mut e, hwpx);
            let was = segs(&open(&o));
            assert!(was[host + 1].iter().any(|l| l.column_start > 0) && was[next..] == flat[next..], "hwpx={hwpx} {name}: 시험 문서");
            let near = host as u32 + 1;
            for (how, cmd) in [("치기", typed(near, 3, "가")), ("지우기", erase(at(near, 3), at(near, 5))), ("크게", EditCmd::FormatChars { start: at(near, 1), end: at(near, 4), props: CharProps { size: Some(1200), ..CharProps::default() } })] {
                let what = format!("hwpx={hwpx} {name} 문단 {host} {how}");
                let mut e = open(&o);
                e.apply(&[cmd], 0).unwrap_or_else(|x| panic!("{what}: {x:?}"));
                let now = segs(&e);
                let by = if how == "크게" { now[next][0].vertical_pos - was[next][0].vertical_pos } else { 0 };
                let down = |p: &[LineSeg]| p.iter().map(|l| LineSeg { vertical_pos: l.vertical_pos + by, ..l.clone() }).collect::<Vec<_>>();
                let changed: Vec<usize> = (next..was.len()).filter(|k| now[*k] != down(&was[*k])).collect();
                if !changed.is_empty() {
                    wrong.push(format!("{what}: 다음 쪽 {next}부터 바뀐 문단 {changed:?} {:?} 처음 {:?}", lines(&e)[changed[0]], lines(&open(&o))[changed[0]]));
                }
                if now[host + 1].iter().chain(&now[host]).all(|l| l.column_start == 0) {
                    wrong.push(format!("{what}: 비켜 가지 않음"));
                }
                there_and_back(&mut e, &o, &what);
            }
        }
    }
    assert!(wrong.is_empty(), "{}건\n{}", wrong.len(), wrong.join("\n"));
}

/// 쪽을 넘어가는 문단은 넘어간 줄의 자리를 새 쪽의 맨 위부터 다시 센다. 그림 옆의 글이 줄거나 늘어 그 문단이 오르내리면 넘어가는 데도 다시 정하고,
/// 줄마다의 자리는 처음부터 쪽을 나눈 것과 같다.
#[test]
fn lines_carried_to_the_next_page_follow() {
    for hwpx in [false, true] {
        let mut e = open(&pages(hwpx, true));
        put_picture(&mut e, 2, 12_000, 12_000, Placement::Wrap);
        // 그림 옆이 길어진 만큼 쪽을 다시 센다.
        let room = {
            let page = &e.core_for_test().document().sections[0].section_def.page_def;
            let body = PageAreas::from_page_def_for_page(page, 1).body_area;
            body.bottom - body.top
        };
        let mut y = 0;
        for l in e.core_mut_for_test().document_mut().sections[0].paragraphs.iter_mut().flat_map(|p| &mut p.line_segs) {
            y = if y + l.line_height > room { 0 } else { y };
            (l.vertical_pos, y) = (y, y + l.line_height + l.line_spacing);
        }
        let o = export(&mut e, hwpx);
        let was = lines(&open(&o));
        let turns = |p: &[Line]| p.windows(2).position(|w| w[1].1 < w[0].1);
        let (across, turn) = was.iter().enumerate().find_map(|(k, p)| Some((k, turns(p)? + 1))).expect("쪽을 넘어가는 문단");
        assert!(across > 5, "시험 문서 {was:?}");
        for (name, cmd) in [("줄 줄이기", erase(at(3, 5), at(3, 60))), ("줄 늘리기", typed(3, 5, &LONG.repeat(4)))] {
            let what = format!("hwpx={hwpx} {name}");
            let mut e = open(&o);
            e.apply(&[cmd], 0).unwrap_or_else(|x| panic!("{what}: {x:?}"));
            let now = lines(&e);
            assert_ne!(now[across][0].1, was[across][0].1, "{what}: 넘어가는 문단이 움직인다");
            assert_ne!(turns(&now[across]), Some(turn - 1), "{what}: 문단 {across}의 넘어가는 데");
            let mut y = 0;
            for (k, l) in segs(&e).iter().enumerate().flat_map(|(k, p)| p.iter().map(move |l| (k, l))) {
                y = if y + l.line_height > room { 0 } else { y };
                assert_eq!(l.vertical_pos, y, "{what}: 문단 {k} {now:?}");
                y += l.line_height + l.line_spacing;
            }
            there_and_back(&mut e, &o, &what);
        }
    }
}

/// 한/글은 자리차지 표의 높이를 줄의 세로 자리에 넣는다: 표 뒤 문단을 그만큼 내려 적거나, 표가 든 문단의 줄을 표 아래에 적는다. 그런 표를
/// 앞뒤 글과 함께 지우면 뒤 글이 표가 있던 자리로 올라온다.
#[test]
fn a_table_erased_with_its_words_leaves_no_hole() {
    const HIGH: i32 = 9_000;
    let mut wrong = Vec::new();
    for (hwpx, host) in DOCS {
        for (name, below, own) in [("뒤 문단을 내려 적은 표", 1, false), ("줄을 표 아래에 적은 표", 0, false), ("그림과 한 문단의 표", 1, true)] {
            for (place, para, offset) in [("그림 옆", host + 2, 60), ("그림 아래", host + 3, 1)] {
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
                put_mark(core, &at(on, 2), table);
                let list = &mut core.document_mut().sections[0].paragraphs;
                list[on as usize + below..].iter_mut().flat_map(|p| &mut p.line_segs).for_each(|l| l.vertical_pos += HIGH);
                let o = export(&mut o, hwpx);
                let mut e = open(&o);
                let tops = |e: &DocEngine| lines(e).iter().map(|p| p[0].1).collect::<Vec<_>>();
                let was = tops(&e);
                e.apply(&[erase(at(on, 1), at(on, 4))], 0).unwrap_or_else(|x| panic!("{what}: {x:?}"));
                if paras(&e).iter().flat_map(|p| &p.controls).any(|c| matches!(c, Control::Table(_))) {
                    wrong.push(format!("{what}: 표가 남음"));
                }
                if !goes_around(&e) {
                    wrong.push(format!("{what}: {:?} 처음 {was:?}", lines(&e)));
                }
                there_and_back(&mut e, &o, &what);
            }
        }
    }
    assert!(wrong.is_empty(), "{}건\n{}", wrong.len(), wrong.join("\n"));
}

/// 한 문단에 그림이 둘이면 rhwp가 옆의 줄을 재지 못한다. 그래도 고친 문단에 rhwp가 잰 줄이라는 표지를 남기지 않는다. 저장본에는 그
/// 표지가 없어, 화면과 쪽이 다르게 나뉘고 저장이 거절될 수 있다.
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
            ("치기", typed(n, 6, "가")),
            ("나누기", EditCmd::SplitParagraph { at: at(n, 60) }),
            ("지우기", erase(at(n, 10), at(n, 40))),
        ];
        for (name, cmd) in cases {
            let what = format!("hwpx={hwpx} 그림 문단 {host} {name}");
            let mut e = open(&o);
            e.apply(&[cmd], 0).unwrap_or_else(|x| panic!("{what}: {x:?}"));
            let marked = segs(&e).iter().flatten().filter(|l| l.tag & LineSeg::TAG_IMPLEMENTATION_PROPERTY != 0).count();
            assert_eq!(marked, 0, "{what}: 표지가 남은 줄 {:?}", lines(&e));
            there_and_back(&mut e, &o, &what);
        }
    }
}

/// 지금 놓인 줄을 받은 줄로 한 문서.
fn received(e: &mut DocEngine, hwpx: bool) -> Vec<u8> {
    unmark(e);
    export(e, hwpx)
}

fn unmark(e: &mut DocEngine) {
    for p in &mut e.core_mut_for_test().document_mut().sections[0].paragraphs {
        p.line_segs.iter_mut().for_each(|l| l.tag &= !LineSeg::TAG_IMPLEMENTATION_PROPERTY);
        p.layout_float_band = false;
    }
}

/// 둘러싸기 그림 옆의 문단에 그림을 글자처럼 넣거나 바꾸면 rhwp는 앞의 그림 문단부터 줄을 다시 잰다. 되돌리면 앞 문단의 줄까지 받은
/// 대로다. 다른 곳을 고쳐 둔 문서도 그 고침만 한 문서와 바이트까지 같다.
#[test]
fn undoing_a_picture_in_the_line_returns_the_lines_before_it() {
    let mut wrong = Vec::new();
    for (hwpx, host) in DOCS {
        let n = host + 1;
        let with = |placement| {
            let mut e = open(&beside(hwpx, host));
            let name = e.put_picture(png_bytes(20, 20)).expect("그림").name;
            e.apply(&[EditCmd::InsertPicture { at: at(n, 4), name, width: Some(3_000), height: Some(3_000), placement }], 0).expect("그림");
            received(&mut e, hwpx)
        };
        let set = |o: &[u8], width, placement| {
            let control = paras(&open(o))[n as usize].controls.iter().position(is_pic).expect("그림") as u32;
            let target = PicRef { section: 0, para: n, cell: Vec::new(), control };
            EditCmd::SetPicture { target, width, height: width, natural: false, dx: 0, dy: 0, placement }
        };
        let insert = |para| EditCmd::InsertPicture { at: at(para, 4), name: String::new(), width: Some(3_000), height: Some(3_000), placement: Placement::Inline };
        let (plain, inline, wrap) = (beside(hwpx, host), with(Placement::Inline), with(Placement::Wrap));
        let cases = [
            ("옆 문단에 넣기", &plain, insert(n)),
            ("다음 문단에 넣기", &plain, insert(n + 1)),
            ("글자처럼 놓인 그림 크게", &inline, set(&inline, Some(5_000), None)),
            ("둘러싸기 그림을 글자처럼", &wrap, set(&wrap, None, Some(Placement::Inline))),
        ];
        for (name, o, cmd) in cases {
            for other in [false, true] {
                let what = format!("hwpx={hwpx} 그림 문단 {host} {name} 다른 고침 {other}");
                let mut e = open(o);
                let mut cmd = cmd.clone();
                if let EditCmd::InsertPicture { name, .. } = &mut cmd {
                    *name = e.put_picture(png_bytes(20, 20)).expect("그림").name;
                }
                if other {
                    let last = paras(&e).len() as u32 - 1;
                    e.apply(&[typed(last, 0, "가")], 0).unwrap_or_else(|x| panic!("{what}: {x:?}"));
                }
                let (was, kept) = (segs(&e), save(&mut e));
                e.apply(&[cmd], 10_000).unwrap_or_else(|x| panic!("{what}: {x:?}"));
                let now = segs(&e);
                assert_ne!(now[n as usize - 1..], was[n as usize - 1..], "{what}: 달라지는 줄");
                e.undo(0).expect("되돌리기").expect("기록");
                let back = segs(&e);
                let differ: Vec<usize> = (0..was.len()).filter(|k| back[*k] != was[*k]).collect();
                if !differ.is_empty() {
                    wrong.push(format!("{what}: 되돌린 줄이 다른 문단 {differ:?}"));
                }
                if save(&mut e) != kept {
                    wrong.push(format!("{what}: 되돌린 저장본이 다름"));
                }
                e.redo(0).expect("다시 하기").expect("기록");
                if segs(&e) != now {
                    wrong.push(format!("{what}: 다시 한 줄이 다름"));
                }
            }
        }
    }
    assert!(wrong.is_empty(), "{}건\n{}", wrong.len(), wrong.join("\n"));
}

/// 그림이 둘인 문서에서 두 그림의 옆을 한 요청에 바꾼다(모두 바꾸기). 고친 문단에 rhwp가 잰 줄이라는 표지가 남으면 hwpx 저장본에서 그
/// 문단의 줄이 빠지고, 다시 열면 글이 그림 밑을 지난다.
#[test]
fn one_request_beside_two_pictures_leaves_no_mark() {
    let mut wrong = Vec::new();
    for hwpx in [false, true] {
        for (name, across, second) in [("나란한 두 그림", false, Some(4)), ("다음 쪽 첫 문단", false, None), ("쪽을 넘는 문단 뒤", true, None)] {
            let what = format!("hwpx={hwpx} {name}");
            let mut e = open(&pages(false, across));
            let turned = |e: &DocEngine| {
                let l = lines(e);
                let k = (1..l.len()).find(|k| l[*k][0].1 < l[*k - 1][0].1).expect("다음 쪽");
                if across { k + 1 } else { k }
            };
            let b = second.unwrap_or_else(|| turned(&e));
            put_picture(&mut e, 2, 12_000, 12_000, Placement::Wrap);
            let mut e = open(&received(&mut e, hwpx));
            put_picture(&mut e, b as u32, 12_000, 12_000, Placement::Wrap);
            let o = received(&mut e, hwpx);
            let mut e = open(&o);
            let was = lines(&e);
            assert!([3, b + 1].iter().all(|k| was[*k].iter().any(|l| l.2 > 0)), "{what}: 시험 문서 {b} {was:?}");
            let swap = |para: usize| {
                let expect: String = paras(&e)[para].text.chars().skip(2).take(2).collect();
                EditCmd::ReplaceRange { start: at(para as u32, 2), end: at(para as u32, 4), text: "바꾼 말".into(), expect }
            };
            let cmds = [swap(3), swap(b + 1)];
            e.apply(&cmds, 0).unwrap_or_else(|x| panic!("{what}: {x:?}"));
            let marked: Vec<usize> = (0..was.len()).filter(|k| segs(&e)[*k].iter().any(|l| l.tag & LineSeg::TAG_IMPLEMENTATION_PROPERTY != 0)).collect();
            if !marked.is_empty() {
                wrong.push(format!("{what}: 그림 문단 2, {b}. 표지가 남은 문단 {marked:?}"));
            }
            let reopened = open(&save(&mut e));
            if !saved_alike(&mut e, &what) || reopened.page_count() != e.page_count() {
                let differ: Vec<usize> = (0..was.len()).filter(|k| lines(&reopened)[*k] != lines(&e)[*k]).collect();
                let pages = (e.page_count(), reopened.page_count());
                wrong.push(format!("{what}: 쪽 {pages:?} 다시 연 줄이 다른 문단 {differ:?} {:?}", differ.first().map(|k| (lines(&e)[*k].clone(), lines(&reopened)[*k].clone()))));
                continue;
            }
            there_and_back(&mut e, &o, &what);
        }
    }
    assert!(wrong.is_empty(), "{}건\n{}", wrong.len(), wrong.join("\n"));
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

/// 글 뒤쪽에 달린 그림(용지에서 자리를 센다)의 문단을 그림보다 앞에서 나누어도, 그림은 앞 문단에 남아 두 문단의 글이 모두 그림을 비켜 간다. 뒤 문단으로
/// 따라가면 rhwp는 앞 문단의 줄을 깎지 못해 글이 그림에 가린다.
#[test]
fn a_split_leaves_the_picture_with_the_first_half() {
    for (hwpx, host) in DOCS {
        let what = format!("hwpx={hwpx} 문단 {host}");
        let n = host + 1;
        let mut e = open(&words(hwpx, host));
        let flat = segs(&e);
        let name = e.put_picture(png_bytes(30, 30)).expect("그림").name;
        e.apply(&[EditCmd::InsertPicture { at: at(n, 70), name, width: Some(12_000), height: Some(9_000), placement: Placement::Wrap }], 0).expect("그림");
        let r = object(&e, is_pic);
        let core = e.core_mut_for_test();
        core.set_picture_properties_native(0, r.para as usize, r.control as usize, r#"{"horzRelTo":"Column","horzOffset":0}"#).expect("왼쪽 끝");
        for (p, flat) in core.document_mut().sections[0].paragraphs.iter_mut().zip(flat) {
            (p.line_segs, p.layout_float_band) = (flat, false);
        }
        core.delete_text_native(0, n as usize, 0, 0).expect("그림 옆의 줄");
        let o = export(&mut e, hwpx);
        let mut e = open(&o);
        let seat = |e: &DocEngine| {
            let r = object(e, is_pic);
            (r.para, paras(e)[r.para as usize].control_text_positions()[r.control as usize])
        };
        assert!(goes_around(&e), "{what}: 시험 문서 {:?}", lines(&e));
        assert_eq!(seat(&e), (n, 70), "{what}");
        for offset in [0, 20, 70, 71] {
            let what = format!("{what} {offset}에서");
            e.apply(&[EditCmd::SplitParagraph { at: at(n, offset) }], 0).expect("나누기");
            assert_eq!(seat(&e), (n, offset.min(70) as usize), "{what}");
            assert!(goes_around(&e), "{what}: {:?}", lines(&e));
            there_and_back(&mut e, &o, &what);
            e.apply(&[typed(n + 1, 2, "새로 친 글")], 5000).expect("치기");
            assert!(goes_around(&e), "{what} 친 뒤: {:?}", lines(&e));
            save(&mut e);
            (0..2).for_each(|_| drop(e.undo(0).expect("되돌리기").expect("기록")));
            assert!(save(&mut e) == o && seat(&e) == (n, 70), "{what}: 되돌린 저장본");
        }
    }
}
