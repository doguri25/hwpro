//! 머리말·꼬리말·각주·글상자까지 찾고 바꾸기와, 모두 바꾸기에서 커서 지키기.
//! `cargo test -p bitgeul-core --all-features --test find_zones`
//!
//! 글 하나는 한 곳이다(머리말이 쪽마다 보여도 하나). 고칠 수 없는 자리도 찾되 잠긴 곳이고, 잠긴 곳을 뺀 나머지는 한 번에 바뀐다.
//! 표본은 `BITGEUL_CORPUS_DIR=<폴더> cargo test --release … --test zone_measure replace_all -- --ignored --nocapture`가 잰다.
#![cfg(feature = "testkit")]

use bitgeul_core::engine::DocEngine;
use bitgeul_core::protocol::{
    CaretSpot, CellStep, EditCmd, EditResult, ErrorCode, FindMatch, FindOptions, FindRange, FindResult, FindZone, MarginKind, TextPos, CAPTION_STEP,
};
use bitgeul_core::testkit::{
    box_fixture, caption_table_fixture, cell_note_fixture, edit_fixture, inner_first_para, lock_paras, paragraph_of, put_margin, slot_fixture,
    wide_fixture, zone_fixture, BoxSpot, EditFixture, SlotKind, ZoneSpot,
};
use rhwp::model::control::Control;
use rhwp::model::paragraph::Paragraph;
use rhwp::DocumentCore;

use FindZone::{Caption, Endnote, Footer, Footnote, Header, TextBox};

const FORMATS: [bool; 2] = [false, true];
const EVEN: u8 = 1;
const ODD: u8 = 2;

// ---- 도우미 ----

fn open(o: &[u8]) -> DocEngine {
    DocEngine::open(o).expect("열기")
}

fn export(core: &mut DocumentCore, hwpx: bool) -> Vec<u8> {
    for s in &mut core.document_mut().sections {
        s.raw_stream = None;
    }
    if hwpx { core.export_hwpx_native() } else { core.export_hwp_native() }.expect("내보내기")
}

/// `o`를 rhwp로 고쳐 다시 쓴 것.
fn changed(o: &[u8], hwpx: bool, f: impl FnOnce(&mut DocumentCore)) -> Vec<u8> {
    let mut core = DocumentCore::from_bytes(o).expect("열기");
    f(&mut core);
    export(&mut core, hwpx)
}

fn body(para: u32, offset: u32) -> TextPos {
    TextPos { section: 0, para, offset, cell: vec![] }
}

fn at(p: &TextPos, offset: u32) -> TextPos {
    TextPos { offset, ..p.clone() }
}

fn spot(pos: &TextPos) -> CaretSpot {
    CaretSpot { pos: pos.clone(), after: None }
}

fn find(e: &mut DocEngine, q: &str) -> FindResult {
    e.find(q).expect("찾기")
}

fn with(e: &mut DocEngine, q: &str, f: impl FnOnce(&mut FindOptions)) -> Vec<FindMatch> {
    let mut o = FindOptions::default();
    f(&mut o);
    e.find_with(q, &o, 0).expect("찾기").matches
}

fn ranges(ms: &[FindMatch]) -> Vec<FindRange> {
    ms.iter().map(|m| FindRange { start: m.start.clone(), end: m.end.clone() }).collect()
}

/// 화면이 보내는 것과 같다: 잠기지 않은 곳을 뒤에서부터.
fn all(r: &FindResult, text: &str) -> Vec<EditCmd> {
    let one = |m: &FindMatch| EditCmd::ReplaceRange { start: m.start.clone(), end: m.end.clone(), text: text.into(), expect: m.text.clone() };
    r.matches.iter().rev().filter(|m| !m.locked).map(one).collect()
}

fn zones(r: &FindResult) -> Vec<Option<FindZone>> {
    r.matches.iter().map(|m| m.zone).collect()
}

fn save(e: &mut DocEngine) -> Vec<u8> {
    let snap = e.export_for_save().expect("내보내기");
    let bytes = snap.merged().expect("병합");
    snap.check(&bytes).expect("검증");
    bytes
}

fn screen(e: &DocEngine) -> Vec<String> {
    (0..e.page_count()).map(|p| e.core_for_test().render_page_svg_native(p).expect("그림")).collect()
}

/// 쪽마다 그려진 글자. 받은 문서를 막 연 화면은 rhwp가 줄 자리를 조금 달리 놓으므로(봉인) 되돌린 화면과는 글만 견준다.
fn glyphs(e: &DocEngine) -> Vec<String> {
    let text = |svg: &String| svg.split("<text ").skip(1).filter_map(|t| t.split_once('>')?.1.split('<').next()).collect();
    screen(e).iter().map(text).collect()
}

/// `m` 하나를 바꾸는 명령이 되는가. 되면 되돌려 둔다.
fn can_replace(e: &mut DocEngine, m: &FindMatch) -> bool {
    let cmd = EditCmd::ReplaceRange { start: m.start.clone(), end: m.end.clone(), text: "새".into(), expect: m.text.clone() };
    let ok = e.apply(&[cmd], 0).is_ok();
    if ok {
        e.undo(0).expect("되돌리기").expect("기록");
    }
    ok
}

fn undo(e: &mut DocEngine, caret: &TextPos) -> EditResult {
    e.undo_held(Some(&spot(caret)), 0).expect("되돌리기").expect("기록")
}

// ---- 어디까지 찾는가 ----

/// 본문, 칸, 머리말과 그 표의 칸, 꼬리말, 각주, 칸의 각주가 모두 고칠 수 있는 곳이다. 차례는 문서 차례이고 그릇의 이름이 붙는다.
#[test]
fn every_place_we_can_edit_is_found() {
    for hwpx in FORMATS {
        let o = zone_fixture(hwpx);
        let mut e = open(&o);
        let place = |e: &DocEngine, s: ZoneSpot| s.find(e.core_for_test());
        let r = find(&mut e, "글");
        let want = [(ZoneSpot::Header, 4, Header), (ZoneSpot::Footer, 4, Footer), (ZoneSpot::NoteInCell, 5, Footnote), (ZoneSpot::Footnote, 5, Footnote)];
        let got: Vec<_> = r.matches.iter().map(|m| (m.start.clone(), m.zone, m.hidden)).collect();
        assert_eq!(got, want.map(|(s, o, z)| (at(&place(&e, s), o), Some(z), false)), "hwpx={hwpx}");
        // hwp에서는 미주가 함께 달린 문단이 통째로 잠겨 있다.
        assert_eq!(r.matches.iter().map(|m| m.locked).collect::<Vec<_>>(), [false, false, false, !hwpx], "hwpx={hwpx}");
        assert_eq!(can_replace(&mut e, &r.matches[3]), hwpx);
        assert_eq!((r.total, r.truncated), (4, false));

        // "칸": 머리말 표의 다섯, 본문 표의 다섯. 본문 표의 칸에는 이름이 없다.
        let r = find(&mut e, "칸");
        assert_eq!(zones(&r), [[Some(Header); 5], [None; 5]].concat(), "hwpx={hwpx}");
        // 머리말 표의 안쪽 표는 글 자리가 아니라 잠긴 곳이다.
        let deep: Vec<_> = r.matches.iter().map(|m| (m.start.cell.len(), m.locked)).collect();
        assert_eq!(deep, [(2, false), (3, true), (2, false), (2, false), (2, false), (1, false), (2, false), (1, false), (1, false), (1, false)], "hwpx={hwpx}");
    }
}

/// 쪽 첫머리의 문단은 그 쪽에만 있다. 앞 쪽에서 넘어온 것으로 답하면 화면이 다른 쪽에 있는 곳을 덜 센다.
#[test]
fn a_paragraph_at_the_top_of_a_page_is_only_there() {
    for hwpx in FORMATS {
        let mut e = open(&wide_fixture(hwpx, 3, |_| {}));
        let r = find(&mut e, "시험");
        let body: Vec<_> = r.matches.iter().filter(|m| m.zone.is_none()).map(|m| (m.page, m.last_page)).collect();
        let want: Vec<_> = (0..30).map(|i| (Some(i / 10), Some(i / 10))).collect();
        assert_eq!(body, want, "hwpx={hwpx}");
    }
}

/// 각주의 번호와 그 뒤를 띄운 빈칸은 글이 아니다.
#[test]
fn the_note_number_is_not_text() {
    for hwpx in FORMATS {
        let mut e = open(&wide_fixture(hwpx, 1, |_| {}));
        assert_eq!(zones(&find(&mut e, "  ")), [], "hwpx={hwpx}");
        assert_eq!(find(&mut e, " 둘째").total, 0, "hwpx={hwpx}");
        let r = find(&mut e, "둘째 ");
        assert_eq!((r.matches[0].start.offset, r.matches[0].zone), (2, Some(Footnote)), "hwpx={hwpx}");
        // 빈칸은 각주에서 글 사이의 것만 센다.
        let notes = |r: FindResult| r.matches.into_iter().filter(|m| m.zone == Some(Footnote)).map(|m| m.start.offset).collect::<Vec<_>>();
        assert_eq!(notes(find(&mut e, " ")), [4, 4, 7], "hwpx={hwpx}");
    }
}

/// 캡션과 세로쓰기 글상자도 찾되 잠긴 곳이다. 네모는 모른다(물음은 실패하지 않는다). 나머지는 한 번에 바뀐다. 표 칸 안의 글상자와 미주는 바꿀 수 있다.
#[test]
fn places_we_cannot_edit_are_locked() {
    for hwpx in FORMATS {
        let mut e = open(&box_fixture(hwpx, false));
        let r = find(&mut e, "상자");
        let got: Vec<_> = r.matches.iter().map(|m| (m.zone, m.locked, m.start.para)).collect();
        let want = [
            (Some(TextBox), false, 0),
            (Some(TextBox), false, 0),
            (Some(TextBox), false, 0),
            (Some(Caption), true, 0),
            (Some(TextBox), false, 3),
            (Some(TextBox), false, 5),
        ];
        assert_eq!(got, want, "hwpx={hwpx}");
        assert_eq!(r.matches[3].start.cell, [CellStep { cell: CAPTION_STEP, ..r.matches[0].start.cell[0] }], "hwpx={hwpx}");
        assert_eq!(r.matches[5].start, at(&BoxSpot::InCell.find(e.core_for_test()), 4), "hwpx={hwpx}");
        let v = find(&mut e, "세로");
        assert_eq!((v.matches[0].zone, v.matches[0].locked), (Some(TextBox), true), "hwpx={hwpx}");
        let rects = e.find_rects(&ranges(&r.matches)).expect("네모").rects;
        assert_eq!(rects.iter().map(Vec::len).collect::<Vec<_>>(), [1, 1, 1, 0, 1, 1], "hwpx={hwpx}");
        e.apply(&all(&r, "네모"), 0).expect("모두 바꾸기");
        assert_eq!((find(&mut e, "네모").total, find(&mut e, "상자").total), (5, 1), "hwpx={hwpx}");

        let mut e = open(&caption_table_fixture(hwpx));
        let r = find(&mut e, "제목");
        assert_eq!((r.matches.len(), r.matches[0].zone, r.matches[0].locked), (1, Some(Caption), true), "hwpx={hwpx}");

        let noted = changed(&zone_fixture(hwpx), hwpx, |d| {
            let notes = d.document_mut().sections[0].paragraphs[2].controls.iter_mut();
            let end = notes.filter_map(|c| if let Control::Endnote(n) = c { Some(n) } else { None }).next().expect("미주");
            let n = end.paragraphs[0].text.chars().count();
            end.paragraphs[0].insert_text_at(n, "미주 글");
        });
        let mut e = open(&noted);
        let r = find(&mut e, "미주");
        assert_eq!((r.matches.len(), r.matches[0].zone, r.matches[0].locked), (1, Some(Endnote), false), "hwpx={hwpx}");
        assert_eq!(e.find_rects(&ranges(&r.matches)).expect("네모").rects[0].len(), 1, "hwpx={hwpx}");
        // 미주의 번호도 글이 아니다.
        assert!(find(&mut e, " ").matches.iter().all(|m| m.zone != Some(Endnote) || m.start.offset > 2), "hwpx={hwpx}");
        assert!(can_replace(&mut e, &r.matches[0]), "hwpx={hwpx}");
    }
}

/// 잠긴 본문 문단에 붙은 머리말과 각주도 잠긴 곳이다. 보기만 되는 문서는 모두 잠긴다. 찾기의 표시는 바꾸기가 정말 되는지와 같다.
#[test]
fn a_lock_says_what_replacing_would_say() {
    for hwpx in FORMATS {
        // 문단 2(각주가 달린 곳)만 잠근다.
        let mut e = open(&lock_paras(wide_fixture(hwpx, 1, |_| {}), hwpx, |i| i == 2));
        for q in ["시험", "각주", "머리말", "빛글 ", " 1-"] {
            let r = find(&mut e, q);
            assert!(!r.matches.is_empty());
            for m in &r.matches {
                assert_eq!(m.locked, !can_replace(&mut e, m), "hwpx={hwpx} {q:?} {m:?}");
            }
            e.apply(&all(&r, "새"), 0).expect("모두 바꾸기");
            e.undo(0).expect("되돌리기").expect("기록");
        }
        assert!(find(&mut e, "빛글").matches.iter().any(|m| m.locked));
    }
}

/// 글자처럼 놓인 표가 붙은 글자를 지우는 자리는 문단이 통째로 열려야 바꿀 수 있다. 찾기도 그렇게 말해 모두 바꾸기가 막히지 않는다.
#[test]
fn replacing_a_letter_that_holds_an_object_needs_the_whole_paragraph() {
    for hwpx in FORMATS {
        let o = inner_first_para(
            changed(&edit_fixture(EditFixture::Plain { pages: 1 }), hwpx, |d| {
                d.create_table_ex_native(0, 0, 3, 1, 1, true, Some(&[4000]), None).expect("표");
            }),
            hwpx,
        );
        let mut e = open(&o);
        let r = find(&mut e, "시험");
        let first = &r.matches[0];
        let cmd = EditCmd::ReplaceRange { start: first.start.clone(), end: first.end.clone(), text: "새".into(), expect: first.text.clone() };
        let ok = e.apply(&[cmd], 0).is_ok();
        assert_eq!(first.locked, !ok, "hwpx={hwpx}");
        if ok {
            e.undo(0).expect("되돌리기");
        }
        e.apply(&all(&r, "새"), 0).expect("모두 바꾸기");
    }
}

// ---- 머리말은 글 하나가 한 곳 ----

/// 쪽마다 보여도 한 곳이고, 쪽 길잡이는 처음 보이는 쪽과 끝으로 보이는 쪽이다. 어느 쪽에도 안 보이면 그렇다고 답한다.
#[test]
fn a_header_is_one_place_and_tells_its_pages() {
    for hwpx in FORMATS {
        let mut e = open(&wide_fixture(hwpx, 5, |_| {}));
        let heads: Vec<_> = find(&mut e, "시험").matches.into_iter().filter(|m| m.zone.is_some()).collect();
        let got: Vec<_> = heads.iter().map(|m| (m.zone.unwrap(), m.page, m.last_page, m.hidden)).collect();
        let p = |z, a, b| (z, Some(a), Some(b), false);
        assert_eq!(got, [p(Header, 0, 4), p(Footer, 0, 4), p(Footnote, 0, 0), p(Footnote, 0, 0)], "hwpx={hwpx}");

        let sided = |pages| {
            changed(&edit_fixture(EditFixture::Plain { pages }), hwpx, |d| {
                put_margin(d, 0, true, ODD, "홀수 머리말");
                put_margin(d, 0, true, EVEN, "짝수 머리말");
            })
        };
        let pages = |o: &[u8]| find(&mut open(o), "머리말").matches.into_iter().map(|m| (m.page, m.last_page, m.hidden)).collect::<Vec<_>>();
        assert_eq!(pages(&sided(5)), [(Some(0), Some(4), false), (Some(1), Some(3), false)], "hwpx={hwpx}");
        // 한 쪽뿐이면 짝수 쪽 머리말은 어디에도 없다.
        assert_eq!(pages(&sided(1)), [(Some(0), Some(0), false), (None, None, true)], "hwpx={hwpx}");
    }
}

/// 머리말이 많으면 한 번에 다 보지 못한다. 못 본 것은 쪽을 모른다고 답하고(다른 쪽을 대지 않는다) 다음 찾기가 이어서 본다.
#[test]
fn a_header_we_did_not_reach_has_no_page() {
    const SECTIONS: usize = 18;
    for hwpx in FORMATS {
        let o = changed(&edit_fixture(EditFixture::Plain { pages: 22 }), hwpx, |d| {
            for s in 0..SECTIONS - 1 {
                d.split_section_native(s, 10, 0).expect("구역 나누기");
            }
            (0..SECTIONS).for_each(|s| put_margin(d, s, true, 0, "구역 머리말"));
        });
        let mut e = open(&o);
        let mut pages = || find(&mut e, "머리말").matches.iter().map(|m| (m.page, m.last_page, m.hidden)).collect::<Vec<_>>();
        let on = |a, b| (Some(a), Some(b), false);
        // 구역 나눔이 쪽 나눔과 겹쳐 구역마다 두 쪽이고, 마지막 구역은 다섯 쪽이다.
        let mut want: Vec<_> = (0..SECTIONS as u32 - 1).map(|s| on(2 * s, 2 * s + 1)).collect();
        want.push(on(34, 38));
        let first = pages();
        assert_eq!(first[..16], want[..16], "hwpx={hwpx}");
        assert_eq!(first[16..], [(None, None, false); 2], "hwpx={hwpx}");
        assert_eq!(pages(), want, "hwpx={hwpx}");
    }
}

/// 같은 이름의 뒤엣것은 고칠 수 없으니 잠긴 곳이다. 하나 때문에 나머지까지 막히지 않는다.
#[test]
fn the_second_header_of_the_same_kind_is_locked() {
    for hwpx in FORMATS {
        let o = wide_fixture(hwpx, 3, |d| {
            let paras = &mut d.document_mut().sections[0].paragraphs;
            let head = |p: &Paragraph| p.controls.iter().position(|c| matches!(c, Control::Header(_)));
            let c = head(&paras[0]).expect("머리말");
            let copy = paras[0].controls[c].clone();
            d.insert_new_number_native(0, 12, 0, 1).expect("자리 만들기");
            let para = &mut d.document_mut().sections[0].paragraphs[12];
            let c = para.controls.iter().position(|c| matches!(c, Control::NewNumber(_))).expect("새 번호");
            para.controls[c] = copy;
        });
        let mut e = open(&o);
        let r = find(&mut e, "시험 머리말");
        assert_eq!(r.matches.iter().map(|m| (m.start.para, m.zone, m.locked)).collect::<Vec<_>>(), [(0, Some(Header), false), (12, Some(Header), true)], "hwpx={hwpx}");
        // 앞엣것은 첫 쪽에만, 뒤엣것은 그 뒤에 보인다.
        assert_eq!(r.matches.iter().map(|m| m.page).collect::<Vec<_>>(), [Some(0), Some(1)], "hwpx={hwpx}");
        let r = find(&mut e, "시험");
        e.apply(&all(&r, "검사"), 0).expect("모두 바꾸기");
        assert_eq!(find(&mut e, "시험").total, 1, "hwpx={hwpx}");
    }
}

/// 보고 있는 쪽을 함께 물으면 머리말의 네모를 그 쪽마다 준다. 그 쪽들에 없으면 가장 가까운 쪽의 것을 준다.
#[test]
fn header_boxes_follow_the_pages_in_view() {
    for hwpx in FORMATS {
        let mut e = open(&wide_fixture(hwpx, 6, |_| {}));
        let r = find(&mut e, "시험");
        let one = |z| r.matches.iter().find(|m| m.zone == Some(z)).cloned().expect("찾은 곳");
        let ms = [one(Header), one(Footer), one(Footnote), r.matches.iter().find(|m| m.zone.is_none()).cloned().unwrap()];
        let mut pages = |view| {
            let rects = e.find_rects_on(&ranges(&ms), view).expect("네모").rects;
            rects.iter().map(|r| r.iter().map(|b| b.page).collect::<Vec<_>>()).collect::<Vec<_>>()
        };
        assert_eq!(pages(None), [[0], [0], [0], [0]], "hwpx={hwpx}");
        assert_eq!(pages(Some((2, 4))), [vec![2, 3, 4], vec![2, 3, 4], vec![0], vec![0]], "hwpx={hwpx}");
        assert_eq!(pages(Some((4, 99))), [vec![4, 5], vec![4, 5], vec![0], vec![0]], "hwpx={hwpx}");

        let o = changed(&edit_fixture(EditFixture::Plain { pages: 6 }), hwpx, |d| put_margin(d, 0, true, ODD, "홀수 머리말"));
        let mut e = open(&o);
        let r = find(&mut e, "머리말");
        let mut pages = |view| e.find_rects_on(&ranges(&r.matches), view).expect("네모").rects[0].iter().map(|b| b.page).collect::<Vec<_>>();
        assert_eq!([pages(Some((0, 3))), pages(Some((3, 3))), pages(Some((5, 5)))], [vec![0, 2], vec![2], vec![4]], "hwpx={hwpx}");
    }
}

/// 찾은 곳 네모를 물어도 머리말에 들어온 쪽을 잊지 않는다.
#[test]
fn asking_for_boxes_keeps_the_page_we_entered() {
    for hwpx in FORMATS {
        let mut e = open(&wide_fixture(hwpx, 4, |_| {}));
        let pos = e.zone_info(2, MarginKind::Header, None).expect("들어가기").caret.expect("자리").pos;
        let r = find(&mut e, "시험");
        e.find_rects_on(&ranges(&r.matches[..20]), Some((0, 1))).expect("네모");
        assert_eq!(e.caret_rect(&pos).expect("커서").expect("네모").page, 2, "hwpx={hwpx}");
    }
}

// ---- 찾는 법 ----

/// 본문 문단 `para`의 글을 `text`로 바꾼 것.
fn lines(texts: &[&str]) -> Vec<u8> {
    changed(&edit_fixture(EditFixture::Plain { pages: 1 }), false, |d| {
        for (p, t) in texts.iter().enumerate() {
            let n = d.document().sections[0].paragraphs[p].text.chars().count();
            d.delete_text_native(0, p, 0, n).expect("비우기");
            d.insert_text_native(0, p, 0, t).expect("글");
        }
    })
}

fn spans(ms: &[FindMatch]) -> Vec<(u32, u32, u32)> {
    ms.iter().map(|m| (m.start.para, m.start.offset, m.end.offset)).collect()
}

/// 묶음 빈칸(U+00A0)과 고정폭 빈칸(U+2007)은 보통 빈칸과 같다. 찾은 글은 문서에 있는 그대로 돌려준다.
#[test]
fn hard_spaces_match_plain_ones() {
    let mut e = open(&lines(&["제3조 나", "제3조\u{a0}나", "제3조\u{2007}나", "제3조나"]));
    let r = find(&mut e, "제3조 나");
    assert_eq!(spans(&r.matches), [(0, 0, 5), (1, 0, 5), (2, 0, 5)]);
    assert_eq!(r.matches.iter().map(|m| m.text.as_str()).collect::<Vec<_>>(), ["제3조 나", "제3조\u{a0}나", "제3조\u{2007}나"]);
    assert_eq!(find(&mut e, "조\u{a0}나").total, 3);
}

/// 띄어쓰기를 무시하면 빈칸을 뺀 글끼리 견준다. 찾은 자리는 첫 글자부터 끝 글자까지다.
#[test]
fn spacing_can_be_ignored() {
    let mut e = open(&lines(&["운영 계획", "운영계획", " 운영\u{a0} 계 획 서", "운 영계\t획", "운영 게획"]));
    let on = |o: &mut FindOptions| o.ignore_space = true;
    for q in ["운영계획", "운영 계획", " 운 영 계획 "] {
        assert_eq!(spans(&with(&mut e, q, on)), [(0, 0, 5), (1, 0, 4), (2, 1, 8)], "{q:?}");
    }
    assert_eq!(with(&mut e, "운영계획", on)[2].text, "운영\u{a0} 계 획");
    // 빈칸뿐인 말은 찾지 않는다.
    assert_eq!(with(&mut e, "  ", on), []);
    assert_eq!(find(&mut e, "운영계획").total, 1);
}

#[test]
fn case_can_matter() {
    let mut e = open(&lines(&["AI ai Ai", "aI"]));
    assert_eq!(find(&mut e, "ai").total, 4);
    let on = |o: &mut FindOptions| o.match_case = true;
    assert_eq!(spans(&with(&mut e, "ai", on)), [(0, 3, 5)]);
    assert_eq!(spans(&with(&mut e, "AI", on)), [(0, 0, 2)]);
}

/// 온 낱말: 숫자나 로마자로 시작하고 끝나는 쪽에 같은 글자가 이어지면 맞지 않는다. 한글은 그대로다.
#[test]
fn whole_words_of_digits_and_letters() {
    let mut e = open(&lines(&["3 13 30 3월 제3조 (3)", "cat category Cat, 1cat", "월 3월 월요일"]));
    let on = |o: &mut FindOptions| o.whole_word = true;
    assert_eq!(spans(&with(&mut e, "3", on)), [(0, 0, 1), (0, 8, 9), (0, 12, 13), (0, 16, 17), (2, 2, 3)]);
    assert_eq!(spans(&with(&mut e, "cat", on)), [(1, 0, 3), (1, 13, 16)]);
    assert_eq!(with(&mut e, "월", on).len(), 4);
    assert_eq!(find(&mut e, "3").total, 7);
}

// ---- 모두 바꾸기 ----

/// 메모가 걸린 글을 빈 글로 바꾸면 메모가 빠져 뒤에 달린 각주의 순번이 당겨진다. 그 각주 글이나 번호 뒤에 있던 커서는 같은 각주에 남는다.
#[test]
fn a_caret_in_a_note_stays_when_a_memo_before_it_goes() {
    let cell = |offset| TextPos { section: 0, para: 1, offset, cell: vec![CellStep { control: 0, cell: 1, para: 0 }] };
    for hwpx in FORMATS {
        for host in [body(2, 0), cell(0)] {
            // "앞말뒷말끝말"의 "뒷말"에 메모, "끝"과 "말" 뒤에 각주.
            let mut e = open(&slot_fixture(hwpx, SlotKind::Memo));
            for (offset, text) in [(5, "첫째"), (6, "둘째")] {
                let r = e.apply(&[EditCmd::MakeNote { at: at(&host, offset), after: None }], 0).expect("각주");
                e.apply(&[EditCmd::InsertText { at: r.caret.pos, text: text.into() }], 0).expect("각주 글");
            }
            let o = save(&mut e);
            let mut e = open(&o);
            let notes = |e: &DocEngine| -> Vec<u32> {
                let p = paragraph_of(e.core_for_test(), &host);
                p.controls.iter().enumerate().filter(|(_, c)| matches!(c, Control::Footnote(_))).map(|(i, _)| i as u32).collect()
            };
            let was = notes(&e);
            assert_eq!(was.len(), 2, "hwpx={hwpx} {host:?}: 시험 문서");
            let inside = |control: u32| {
                let mut p = at(&host, 3);
                p.cell.push(CellStep { control, cell: 0, para: 0 });
                p
            };
            for (k, &control) in was.iter().enumerate() {
                for (from, to) in [
                    (spot(&inside(control)), spot(&inside(control - 1))),
                    (
                        CaretSpot { pos: at(&host, 5 + k as u32), after: Some(control) },
                        CaretSpot { pos: at(&host, 3 + k as u32), after: Some(control - 1) },
                    ),
                ] {
                    let what = format!("hwpx={hwpx} {from:?}");
                    let cmds = all(&find(&mut e, "뒷말"), "");
                    assert_eq!(cmds.len(), 2, "{what}: 본문과 칸에 하나씩");
                    let r = e.apply_held(&cmds, Some(&from), 0).expect("모두 바꾸기");
                    assert_eq!(notes(&e), was.iter().map(|c| c - 1).collect::<Vec<_>>(), "{what}: 메모가 빠졌다");
                    assert_eq!((&r.caret.pos, r.caret.after, r.held_caret), (&to.pos, to.after, true), "{what}: 바꾼 뒤");
                    assert_eq!(r.shifts.iter().map(|s| s.delta).collect::<Vec<_>>(), [-1, -1], "{what}: 민 순번도 알린다");
                    let r = e.undo_held(Some(&to), 0).expect("되돌리기").expect("기록");
                    assert_eq!((&r.caret.pos, r.caret.after, r.held_caret), (&from.pos, from.after, true), "{what}: 되돌린 뒤");
                    assert_eq!(r.shifts.iter().map(|s| s.delta).collect::<Vec<_>>(), [1, 1], "{what}: 되돌리기도 알린다");
                    let r = e.redo_held(Some(&from), 0).expect("다시 하기").expect("기록");
                    assert_eq!((&r.caret.pos, r.caret.after), (&to.pos, to.after), "{what}: 다시 한 뒤");
                    e.undo_held(Some(&to), 0).expect("되돌리기").expect("기록");
                    assert!(save(&mut e) == o, "{what}: 되돌린 저장본");
                }
            }
        }
    }
}

/// 바꿀 낱말의 바로 앞이나 바로 뒤에 각주 번호가 있고 커서가 그 번호의 뒤에 있으면, 낱말을 빈 글로 바꾸었다가 되돌려도 커서는 그 번호의
/// 뒤다. 거기서 친 글은 번호 뒤에 들어간다.
#[test]
fn a_caret_behind_a_note_goes_back_with_the_note() {
    let cell = |offset| TextPos { section: 0, para: 1, offset, cell: vec![CellStep { control: 0, cell: 1, para: 0 }] };
    for (hwpx, memo) in [(false, true), (true, true), (false, false), (true, false)] {
        // "앞말뒷말끝말". 메모가 있으면 "뒷말"에 걸려 있어 낱말과 함께 빠진다.
        let o = if memo {
            slot_fixture(hwpx, SlotKind::Memo)
        } else {
            changed(&edit_fixture(EditFixture::Table), hwpx, |core| {
                core.insert_text_native(0, 2, 0, "앞말뒷말끝말").expect("본문 글");
                core.insert_text_in_cell_by_path(0, 1, &[(0, 1, 0)], 0, "앞말뒷말끝말").expect("칸 글");
            })
        };
        for (host, offset) in [(body(2, 0), 4), (body(2, 0), 2), (cell(0), 4), (cell(0), 2)] {
            // 메모가 시작하는 자리에 각주도 있으면 빈 글로 바꾸는 것은 거절된다.
            if memo && offset == 2 {
                continue;
            }
            let what = format!("hwpx={hwpx} 메모={memo} {host:?} {offset}");
            let mut e = open(&o);
            let r = e.apply(&[EditCmd::MakeNote { at: at(&host, offset), after: None }], 0).expect("각주");
            e.apply(&[EditCmd::InsertText { at: r.caret.pos, text: "각주 글".into() }], 0).expect("각주 글");
            let o = save(&mut e);
            let mut e = open(&o);
            let note = |e: &DocEngine| {
                let p = paragraph_of(e.core_for_test(), &host);
                p.controls.iter().position(|c| matches!(c, Control::Footnote(_))).expect("각주") as u32
            };
            let from = CaretSpot { pos: at(&host, offset), after: Some(note(&e)) };
            let cmds = all(&find(&mut e, "뒷말"), "");
            let r = e.apply_held(&cmds, Some(&from), 0).expect("모두 바꾸기");
            let to = CaretSpot { pos: at(&host, 2), after: Some(note(&e)) };
            let place = |r: &EditResult| CaretSpot { pos: r.caret.pos.clone(), after: r.caret.after };
            assert_eq!(place(&r), to, "{what}: 바꾼 뒤");
            let r = e.undo_held(Some(&to), 0).expect("되돌리기").expect("기록");
            assert_eq!(place(&r), from, "{what}: 되돌린 뒤");
            let r = e.redo_held(Some(&from), 0).expect("다시 하기").expect("기록");
            assert_eq!(place(&r), to, "{what}: 다시 한 뒤");
            // 없는 번호를 말하는 낡은 커서는 번호를 버린다.
            let stale = CaretSpot { after: Some(99), ..to.clone() };
            assert_eq!(place(&e.undo_held(Some(&stale), 0).expect("되돌리기").expect("기록")).after, None, "{what}: 낡은 커서");
            assert!(save(&mut e) == o, "{what}: 되돌린 저장본");
            let typed = EditCmd::InsertTextAfter { at: from.pos.clone(), control: note(&e), text: "새".into() };
            let r = e.apply(&[typed], 0).unwrap_or_else(|x| panic!("{what}: 번호 뒤에 치기 {x:?}"));
            assert_eq!(r.caret.pos, at(&host, offset + 1), "{what}: 친 뒤");
        }
    }
}

/// 모든 그릇을 한 번에 바꾸고, 저장본이 화면과 같고, 되돌리기 한 번이면 받은 파일이다.
#[test]
fn replacing_everywhere_goes_back_in_one_step() {
    for hwpx in FORMATS {
        let docs = [zone_fixture(hwpx), wide_fixture(hwpx, 3, |_| {}), cell_note_fixture(hwpx, true), box_fixture(hwpx, true)];
        for (i, o) in docs.into_iter().enumerate() {
            let what = format!("hwpx={hwpx} {i}");
            let mut e = open(&o);
            let first = glyphs(&e);
            for q in ["글", "각주", "시험", "칸", "상자"] {
                let r = find(&mut e, q);
                let cmds = all(&r, "새로운 말");
                if cmds.is_empty() {
                    continue;
                }
                let a = e.apply_held(&cmds, Some(&spot(&body(0, 0))), 0).unwrap_or_else(|x| panic!("{what} {q}: {x:?}"));
                assert_eq!((a.held_caret, a.caret.pos), (true, body(0, 0)), "{what} {q}");
                assert_eq!(find(&mut e, "새로운 말").total as usize, cmds.len(), "{what} {q}");
                let saved = save(&mut e);
                assert!(screen(&open(&saved)) == screen(&e), "{what} {q}: 저장본의 화면");
                undo(&mut e, &body(0, 0));
                assert_eq!(glyphs(&e), first, "{what} {q}: 되돌린 화면의 글");
                assert!(save(&mut e) == o, "{what} {q}: 되돌린 저장본");
            }
        }
    }
}

/// 커서는 보던 자리에 있다. 같은 문단의 앞이 바뀌면 그만큼 밀리고, 바뀐 말 안에 있었으면 그 안에 남는다. 되돌리기와 다시 하기도 같다.
#[test]
fn the_caret_stays_where_it_was() {
    let o = lines(&["가나 다 가나 라 가나", "가나"]);
    let mut e = open(&o);
    let all_of = |e: &mut DocEngine, t: &str| all(&find(e, "가나"), t);
    // 문단 0: 가나_다_가나_라_가나. (커서, 바꾼 뒤, 되돌린 뒤)
    for (from, to, back) in [(0, 0, 0), (1, 1, 1), (2, 4, 2), (4, 6, 4), (6, 8, 6), (7, 11, 7), (8, 12, 8), (12, 18, 12)] {
        let cmds = all_of(&mut e, "하나둘셋");
        let r = e.apply_held(&cmds, Some(&spot(&body(0, from))), 0).expect("모두 바꾸기");
        assert_eq!((r.caret.pos, r.held_caret, r.keep_caret), (body(0, to), true, false), "{from}");
        assert!(r.caret.rect.is_some());
        let r = undo(&mut e, &body(0, to));
        assert_eq!((r.caret.pos, r.held_caret), (body(0, back), true), "{from}");
        let r = e.redo_held(Some(&spot(&body(0, back))), 0).expect("다시 하기").expect("기록");
        assert_eq!((r.caret.pos, r.held_caret), (body(0, to), true), "{from}");
        // 그 사이 다른 곳에 가 있었으면 거기 남는다.
        assert_eq!(undo(&mut e, &body(3, 1)).caret.pos, body(3, 1));
        assert!(save(&mut e) == o);
    }
    // 커서를 주지 않으면 지금까지와 같다: 결과 커서는 고친 자리다.
    let cmds = all_of(&mut e, "하나둘셋");
    let r = e.apply(&cmds, 0).expect("모두 바꾸기");
    assert_eq!((r.held_caret, r.caret.pos), (false, body(0, 4)));
    let r = undo(&mut e, &body(3, 1));
    assert_eq!((r.held_caret, r.caret.pos), (false, body(1, 0)));
    // 커서를 지킨 묶음도 커서를 모르면 그렇게 답한다.
    e.apply_held(&cmds, Some(&spot(&body(3, 0))), 0).expect("모두 바꾸기");
    assert!(!e.undo(0).expect("되돌리기").expect("기록").held_caret);
}

/// 머리말을 고치다가 모두 바꾸면 들어와 있던 쪽의 머리말에 남고, 본문에 있었으면 본문에 남는다(머리말로 들어가지 않는다).
#[test]
fn the_caret_stays_in_its_zone() {
    for hwpx in FORMATS {
        let mut e = open(&wide_fixture(hwpx, 4, |_| {}));
        let head = e.zone_info(2, MarginKind::Header, None).expect("들어가기").caret.expect("자리").pos;
        let cmds = all(&find(&mut e, "시험"), "점검표");
        let r = e.apply_held(&cmds, Some(&spot(&at(&head, 3))), 0).expect("모두 바꾸기");
        assert_eq!((r.caret.pos, r.caret.rect.map(|r| r.page)), (at(&head, 4), Some(2)), "hwpx={hwpx}");
        let r = undo(&mut e, &at(&head, 4));
        assert_eq!((r.caret.pos, r.caret.rect.map(|r| r.page)), (at(&head, 3), Some(2)), "hwpx={hwpx}");
        let r = e.apply_held(&cmds, Some(&spot(&body(1, 0))), 0).expect("모두 바꾸기");
        assert_eq!((r.caret.pos, r.caret.zone), (body(1, 0), None), "hwpx={hwpx}");

        // 문서에 없는 커서를 주어도 바꾸기는 된다. 커서는 품은 문단의 처음, 그것도 없으면 문서의 처음이다.
        undo(&mut e, &body(1, 0));
        let gone = TextPos { para: 3, cell: vec![CellStep { control: 9, cell: 0, para: 0 }], ..body(0, 1) };
        assert_eq!(e.apply_held(&cmds, Some(&spot(&gone)), 0).expect("모두 바꾸기").caret.pos, body(3, 0), "hwpx={hwpx}");
        assert_eq!(undo(&mut e, &body(999, 0)).caret.pos, body(0, 0), "hwpx={hwpx}");
    }
}

/// 자리가 낡은 명령이 하나라도 있으면 지금처럼 통째로 거절하고 아무것도 바꾸지 않는다.
#[test]
fn a_stale_place_still_refuses_the_batch() {
    for hwpx in FORMATS {
        let o = wide_fixture(hwpx, 1, |_| {});
        let mut e = open(&o);
        let mut cmds = all(&find(&mut e, "시험"), "점검");
        let Some(EditCmd::ReplaceRange { expect, .. }) = cmds.last_mut() else { unreachable!() };
        *expect = "다른".into();
        assert_eq!(e.apply_held(&cmds, Some(&spot(&body(0, 0))), 0).unwrap_err().code, ErrorCode::BadPosition, "hwpx={hwpx}");
        assert!(save(&mut e) == o, "hwpx={hwpx}");
    }
}
