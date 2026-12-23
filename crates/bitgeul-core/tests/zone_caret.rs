//! 두 번째 바퀴 N5 ③: 머리말·꼬리말에 들어가기(`zone_info`)와 그 안의 커서·누르기·선택·이동.
//! `cargo test -p bitgeul-core --all-features --test zone_caret`
//!
//! 머리말 글을 고치는 명령은 다른 과제의 것이라 여기서는 rhwp 모형을 바로 고친다.
//! 표본은 `BITGEUL_CORPUS_DIR=<폴더> cargo test --release -p bitgeul-core --all-features --test zone_caret -- --ignored --nocapture`.
//! 남의 문서이므로 이름·경로·내용을 찍지 않는다. 순번과 숫자만 찍는다.
#![cfg(feature = "testkit")]

use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::Duration;

use bitgeul_core::commands::{dispatch, Core};
use bitgeul_core::engine::DocEngine;
use bitgeul_core::protocol::{ApplyPages, BodyBox, CaretRect, CaretZone, CellStep, EditCmd, ErrorCode, FindRange, MarginKind, Motion, PageSetup, TextPos, ZoneInfo};
use bitgeul_core::testkit::{edit_fixture, edit_fixture_hwpx, zone_fixture, EditFixture, ZoneSpot};
use rhwp::model::control::{Control, PageHide};
use rhwp::DocumentCore;
use serde_json::json;

use MarginKind::{Footer, Header};

const FORMATS: [bool; 2] = [false, true];
const BOTH: u8 = 0;
const EVEN: u8 = 1;
const ODD: u8 = 2;

fn fixture(kind: EditFixture, hwpx: bool) -> Vec<u8> {
    if hwpx {
        edit_fixture_hwpx(kind)
    } else {
        edit_fixture(kind)
    }
}

/// `kind` 문서를 rhwp로 고쳐 저장한 뒤 다시 연 것. 파일에서 읽은 꼴이 된다.
fn made(kind: EditFixture, hwpx: bool, f: impl FnOnce(&mut DocumentCore)) -> DocEngine {
    let mut d = DocumentCore::from_bytes(&fixture(kind, hwpx)).expect("열기");
    f(&mut d);
    let bytes = if hwpx { d.export_hwpx_native() } else { d.export_hwp_native() }.expect("내보내기");
    DocEngine::open(&bytes).expect("다시 열기")
}

/// 머리말(꼬리말)을 만들고 문단마다 글을 넣는다. 글의 `#`는 쪽 번호, `$`는 총 쪽수 필드다.
fn put(d: &mut DocumentCore, section: usize, which: MarginKind, apply: u8, paras: &[&str]) {
    let header = which == Header;
    d.create_header_footer_native(section, header, apply).expect("머리말 만들기");
    fill(d, section, which, apply, paras);
}

fn fill(d: &mut DocumentCore, section: usize, which: MarginKind, apply: u8, paras: &[&str]) {
    let header = which == Header;
    for (p, text) in paras.iter().enumerate() {
        let mut at = 0;
        for c in text.chars() {
            match c {
                '#' => d.insert_field_in_hf_native(section, header, apply, p, at, 1),
                '$' => d.insert_field_in_hf_native(section, header, apply, p, at, 2),
                c => d.insert_text_in_header_footer_native(section, header, apply, p, at, &c.to_string()),
            }
            .expect("머리말 글");
            at += 1;
        }
        if p + 1 < paras.len() {
            d.split_paragraph_in_header_footer_native(section, header, apply, p, at, None).expect("머리말 문단 나누기");
        }
    }
}

fn zone(e: &mut DocEngine, page: u32, which: MarginKind) -> ZoneInfo {
    e.zone_info(page, which, None).expect("들어가기 물음")
}

/// `page`쪽에 들어가 처음 자리를 받는다.
fn enter(e: &mut DocEngine, page: u32, which: MarginKind) -> TextPos {
    let z = zone(e, page, which);
    assert!(z.exists && !z.hidden, "{z:?}");
    z.caret.expect("자리").pos
}

fn at(pos: &TextPos, para: u32, offset: u32) -> TextPos {
    let step = CellStep { para, ..pos.cell[0] };
    TextPos { offset, cell: vec![step], ..pos.clone() }
}

fn body(para: u32, offset: u32) -> TextPos {
    TextPos { section: 0, para, offset, cell: vec![] }
}

fn rect(e: &mut DocEngine, pos: &TextPos) -> CaretRect {
    e.caret_rect(pos).expect("커서").expect("네모")
}

/// 그 자리의 목록에 든 문단마다의 글자 수.
fn lens(core: &DocumentCore, pos: &TextPos) -> Vec<u32> {
    let c = &core.document().sections[pos.section as usize].paragraphs[pos.para as usize].controls[pos.cell[0].control as usize];
    let paras = match c {
        Control::Header(h) => &h.paragraphs,
        Control::Footer(f) => &f.paragraphs,
        _ => panic!("머리말이 아님"),
    };
    paras.iter().map(|p| p.text.chars().count() as u32).collect()
}

/// 들어간 머리말의 모든 글자 자리를 본 결과(개수).
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
struct Tally {
    spots: usize,
    /// 네모가 없음, 다른 쪽, 여백 상자 밖(±2px), 같은 줄에서 x가 줄어듦, 네모 가운데를 누르면 다른 자리.
    none: usize,
    other_page: usize,
    outside: usize,
    back: usize,
    moved: usize,
}

impl Tally {
    fn clean(&self) -> bool {
        self.none + self.other_page + self.outside + self.back + self.moved == 0
    }
}

/// 이 네모가 여백 상자 안인가(±2px).
fn inside(b: &BodyBox, r: &CaretRect) -> bool {
    r.x >= b.x - 2.0 && r.x <= b.x + b.width + 2.0 && r.y >= b.y - 2.0 && r.y + r.height <= b.y + b.height + 2.0
}

fn tally(e: &mut DocEngine, page: u32, which: MarginKind) -> Tally {
    let z = zone(e, page, which);
    let start = z.caret.expect("자리").pos;
    let mut t = Tally::default();
    for (p, len) in lens(e.core_for_test(), &start).into_iter().enumerate() {
        let mut last: Option<CaretRect> = None;
        for o in 0..=len {
            let pos = at(&start, p as u32, o);
            t.spots += 1;
            let Some(r) = e.caret_rect(&pos).expect("커서") else {
                t.none += 1;
                continue;
            };
            t.other_page += usize::from(r.page != page);
            t.outside += usize::from(!inside(&z.rect, &r));
            t.back += usize::from(last.is_some_and(|l| (l.y - r.y).abs() < 0.5 && r.x < l.x - 0.05));
            last = Some(r);
            let again = e.zone_info(page, which, Some((r.x, r.y + r.height / 2.0))).expect("누르기").caret.expect("자리");
            // 너비가 없는 글자 옆이면 같은 네모의 다른 자리도 맞다.
            t.moved += usize::from(again.pos != pos && again.rect != Some(r));
        }
    }
    t
}

fn assert_clean(e: &mut DocEngine, page: u32, which: MarginKind, what: &str) {
    let t = tally(e, page, which);
    assert!(t.clean() && t.spots > 0, "{what}: {t:?}");
}

// ---- 들어가기 ----

#[test]
fn a_page_without_one_answers_only_its_box() {
    for hwpx in FORMATS {
        let mut e = made(EditFixture::Plain { pages: 2 }, hwpx, |_| {});
        let p = e.pages()[1];
        for which in [Header, Footer] {
            let z = zone(&mut e, 1, which);
            assert_eq!((z.exists, &z.caret, z.apply, z.section, z.inherited, z.hidden, z.locked), (false, &None, None, 0, false, false, false));
            assert_eq!((z.page, z.which), (1, which));
            let (top, bottom) = (z.rect.y, z.rect.y + z.rect.height);
            match which {
                Header => assert!(top > 0.0 && (bottom - p.header_bottom).abs() < 0.5, "{z:?} {p:?}"),
                Footer => assert!((top - p.footer_top).abs() < 0.5 && bottom <= p.height + 0.5, "{z:?} {p:?}"),
            }
            assert_eq!(e.zone_info(2, which, None).unwrap_err().code, ErrorCode::PageOutOfRange);
        }
    }
}

#[test]
fn entering_gives_the_first_place_or_the_pressed_one() {
    for hwpx in FORMATS {
        let mut e = made(EditFixture::Plain { pages: 3 }, hwpx, |d| {
            put(d, 0, Header, BOTH, &["머리말 첫 줄", "둘째"]);
            put(d, 0, Footer, BOTH, &["꼬리말 글"]);
        });
        for (which, kind) in [(Header, CaretZone::Header), (Footer, CaretZone::Footer)] {
            let z = zone(&mut e, 1, which);
            let c = z.caret.expect("자리");
            assert_eq!((z.exists, z.apply, z.section, z.inherited, z.hidden, z.locked), (true, Some(ApplyPages::Both), 0, false, false, false));
            assert_eq!((c.pos.offset, c.pos.cell.len(), c.pos.cell[0].para, c.zone), (0, 1, 0, Some(kind)));
            let r = c.rect.expect("네모");
            assert!(r.page == 1 && inside(&z.rect, &r), "{r:?} {:?}", z.rect);
            assert_clean(&mut e, 1, which, &format!("hwpx={hwpx} {which:?}"));
            // 글 오른쪽 빈 곳은 그 줄 끝, 한 번 누르기는 여전히 아무것도 아니다.
            let far = e.zone_info(1, which, Some((z.rect.x + z.rect.width, r.y + 1.0))).unwrap().caret.unwrap();
            assert_eq!(far.pos, at(&c.pos, 0, lens(e.core_for_test(), &c.pos)[0]), "hwpx={hwpx} {which:?}");
            assert_eq!(e.hit(1, r.x + 1.0, r.y + 1.0).unwrap(), None, "hwpx={hwpx} {which:?}");
        }
    }
}

#[test]
fn a_later_section_tells_whose_it_is() {
    for hwpx in FORMATS {
        let mut e = made(EditFixture::TwoSections, hwpx, |d| {
            put(d, 0, Header, BOTH, &["앞 구역 머리말"]);
            put(d, 0, Footer, BOTH, &["앞 구역 꼬리말"]);
            put(d, 1, Footer, BOTH, &["뒤 구역 꼬리말"]);
        });
        let last = e.page_count() - 1;
        for (page, which, section, inherited) in [(0, Header, 0, false), (last, Header, 0, true), (0, Footer, 0, false), (last, Footer, 1, false)] {
            let z = zone(&mut e, page, which);
            let c = z.caret.expect("자리");
            assert_eq!((z.section, z.inherited, c.pos.section), (section, inherited, section), "hwpx={hwpx} {page} {which:?}");
            assert_eq!(c.rect.expect("네모").page, page, "이어받은 쪽에 선다");
            assert_clean(&mut e, page, which, &format!("hwpx={hwpx} {page} {which:?}"));
        }
    }
}

#[test]
fn a_hidden_first_page_still_answers() {
    type Hide = fn(&mut DocumentCore);
    // 구역의 "첫 쪽 감추기"와 감추기 컨트롤.
    let first: Hide = |d| d.document_mut().sections[0].section_def.hide_header = true;
    let control: Hide = |d| {
        let hide = PageHide { hide_header: true, ..PageHide::default() };
        d.document_mut().sections[0].paragraphs[0].controls.push(Control::PageHide(hide));
    };
    for hwpx in FORMATS {
        for (name, hide) in [("첫 쪽", first), ("컨트롤", control)] {
            // 저장본에 감추기를 남기는 일은 rhwp의 몫이라 연 뒤에 켠다.
            let mut e = made(EditFixture::Plain { pages: 3 }, hwpx, |d| {
                put(d, 0, Header, BOTH, &["머리말 글"]);
                put(d, 0, Footer, BOTH, &["꼬리말 글"]);
            });
            hide(e.core_mut_for_test());
            e.core_mut_for_test().refresh_section_native(0).expect("다시 조판");
            e.after_change_for_test();
            let what = format!("hwpx={hwpx} {name}");
            let z = zone(&mut e, 0, Header);
            assert_eq!((z.exists, z.hidden, z.apply), (true, true, Some(ApplyPages::Both)), "{what}");
            let c = z.caret.expect("자리");
            assert_eq!((c.pos.offset, c.rect.expect("네모").page), (0, 1), "{what}: 보이는 가장 가까운 쪽");
            assert_eq!((zone(&mut e, 0, Footer).hidden, zone(&mut e, 1, Header).hidden), (false, false), "{what}");
        }
    }
}

#[test]
fn odd_and_even_pages_have_their_own() {
    for hwpx in FORMATS {
        let mut e = made(EditFixture::Plain { pages: 4 }, hwpx, |d| {
            put(d, 0, Header, ODD, &["홀수 쪽"]);
            put(d, 0, Header, EVEN, &["짝수 쪽 머리말"]);
        });
        let odd = zone(&mut e, 2, Header);
        let even = zone(&mut e, 1, Header);
        assert_eq!((odd.apply, even.apply), (Some(ApplyPages::Odd), Some(ApplyPages::Even)));
        let (odd, even) = (odd.caret.unwrap(), even.caret.unwrap());
        assert_ne!(odd.pos.cell, even.pos.cell);
        assert_eq!((odd.rect.unwrap().page, even.rect.unwrap().page), (2, 1));
        // 들어온 쪽(둘째)에 없는 홀수 쪽 머리말은 가까운 쪽의 것이고, 같은 거리면 앞쪽이다.
        assert_eq!(rect(&mut e, &odd.pos).page, 0, "hwpx={hwpx}");
        for page in 0..4 {
            assert_clean(&mut e, page, Header, &format!("hwpx={hwpx} {page}"));
        }
    }
}

// ---- 들어온 쪽 ----

#[test]
fn typing_on_the_second_page_keeps_the_caret_there() {
    for hwpx in FORMATS {
        let mut e = made(EditFixture::Plain { pages: 3 }, hwpx, |d| put(d, 0, Footer, BOTH, &["꼬리말 글"]));
        let start = enter(&mut e, 1, Footer);
        let mut last = rect(&mut e, &start);
        for o in 1..=3 {
            e.core_mut_for_test().insert_text_in_header_footer_native(0, false, BOTH, 0, 0, "가").expect("넣기");
            e.after_change_for_test();
            let r = rect(&mut e, &at(&start, 0, o));
            assert!(r.page == 1 && r.x > last.x, "hwpx={hwpx} {o}: {last:?} → {r:?}");
            last = r;
        }
        let end = e.move_caret(&start, Motion::DocEnd, None).unwrap();
        let s = e.select(&start, &end.pos).unwrap();
        assert_eq!((end.rect.unwrap().page, s.rects.len(), s.rects[0].page), (1, 1, 1), "hwpx={hwpx}");
    }
}

#[test]
fn asking_about_the_body_forgets_the_page() {
    for hwpx in FORMATS {
        let mut e = made(EditFixture::Plain { pages: 3 }, hwpx, |d| put(d, 0, Footer, BOTH, &["꼬리말 글"]));
        let b = rect(&mut e, &body(12, 0));
        type Ask = fn(&mut DocEngine, CaretRect);
        let forget: [Ask; 4] = [
            |e, _| assert!(e.caret_rect(&body(0, 0)).unwrap().is_some()),
            |e, _| drop(e.select(&body(0, 0), &body(0, 1)).unwrap()),
            |e, _| drop(e.move_caret(&body(0, 0), Motion::Right, None).unwrap()),
            |e, b| assert!(e.hit(b.page, b.x + 1.0, b.y + 1.0).unwrap().is_some()),
        ];
        for (i, f) in forget.into_iter().enumerate() {
            let pos = enter(&mut e, 2, Footer);
            assert_eq!(rect(&mut e, &pos).page, 2);
            f(&mut e, b);
            assert_eq!(rect(&mut e, &pos).page, 0, "hwpx={hwpx} {i}: 처음 보이는 쪽");
        }
        // 여백을 한 번 누른 것, 찾은 곳 네모, 글 물음은 잊게 하지 않는다.
        let pos = enter(&mut e, 2, Footer);
        let r = rect(&mut e, &pos);
        assert_eq!(e.hit(2, r.x + 1.0, r.y + 1.0).unwrap(), None);
        e.find_rects(&[FindRange { start: body(0, 0), end: body(0, 2) }]).expect("찾은 곳");
        e.text(&body(0, 0), &body(0, 2)).expect("글");
        assert_eq!(rect(&mut e, &pos).page, 2, "hwpx={hwpx}");
    }
}

/// 머리말·꼬리말 상자는 답하지 않지만, 상자 밖의 여백(종이의 위아래 끝, 옆)은 가장 가까운 본문을 답한다. 그래서 끌어 놓은 그림이 여백에
/// 떨어졌는지는 화면이 가린다(`DocView`의 `dropHere`, 가짜 핵심부의 `docHit`도 이 규칙이다).
#[test]
fn a_blank_margin_answers_the_nearest_body() {
    for hwpx in FORMATS {
        let mut e = made(EditFixture::Plain { pages: 3 }, hwpx, |d| put(d, 0, Header, BOTH, &["머리말"]));
        let height = e.pages()[1].height;
        for which in [Header, Footer] {
            let area = zone(&mut e, 1, which).rect;
            let x = area.x + area.width / 2.0;
            assert_eq!(e.hit(1, x, area.y + area.height / 2.0).unwrap(), None, "hwpx={hwpx} {which:?}");
            let edge = if which == Header { 2.0 } else { height - 2.0 };
            for (x, y) in [(x, edge), (2.0, area.y + area.height / 2.0)] {
                let c = e.hit(1, x, y).unwrap().unwrap_or_else(|| panic!("hwpx={hwpx} {which:?} ({x}, {y})"));
                assert_eq!((c.zone, c.pos.cell.len(), c.rect.map(|r| r.page)), (None, 0, Some(1)), "hwpx={hwpx} {which:?} ({x}, {y})");
            }
        }
    }
}

#[test]
fn a_page_that_goes_away_leaves_the_nearest_one() {
    for hwpx in FORMATS {
        let mut e = made(EditFixture::Plain { pages: 4 }, hwpx, |d| {
            put(d, 0, Header, ODD, &["홀수 쪽"]);
            put(d, 0, Header, EVEN, &["짝수 쪽"]);
        });
        let pos = enter(&mut e, 3, Header);
        let all = e.core_for_test().document().sections[0].paragraphs.clone();
        let pages = |e: &mut DocEngine, keep: usize| {
            let core = e.core_mut_for_test();
            core.document_mut().sections[0].paragraphs = all[..keep].to_vec();
            core.document_mut().sections[0].raw_stream = None;
            core.refresh_section_native(0).expect("다시 조판");
            e.after_change_for_test();
            e.page_count()
        };
        assert_eq!(pages(&mut e, 30), 3);
        assert_eq!(rect(&mut e, &pos).page, 1, "hwpx={hwpx}: 셋째 쪽은 홀수 쪽이라 둘째로");
        // 되돌리면 들어온 쪽으로 돌아온다.
        assert_eq!(pages(&mut e, 40), 4);
        assert_eq!(rect(&mut e, &pos).page, 3, "hwpx={hwpx}");
        // 보이는 쪽이 없으면 네모가 없다. 자리는 그대로 받는다.
        assert_eq!(pages(&mut e, 5), 1);
        assert_eq!(e.caret_rect(&pos), Ok(None), "hwpx={hwpx}");
        assert_eq!(e.move_caret(&pos, Motion::Right, None).unwrap().pos, at(&pos, 0, 1), "hwpx={hwpx}");
        assert_eq!(e.select(&pos, &at(&pos, 0, 2)).unwrap().rects, []);
    }
}

/// 한 구역에 같은 머리말이 둘이면 컨트롤마다 제가 보이는 쪽을 준다.
#[test]
fn two_of_the_same_kind_are_told_apart() {
    for hwpx in FORMATS {
        let mut e = made(EditFixture::Plain { pages: 4 }, hwpx, |d| {
            put(d, 0, Header, BOTH, &["앞 머리말"]);
            let sec = &mut d.document_mut().sections[0];
            let mut later = sec.paragraphs[0].controls.iter().find(|c| matches!(c, Control::Header(_))).cloned().unwrap();
            if let Control::Header(h) = &mut later {
                h.paragraphs[0].insert_text_at(0, "새 ");
            }
            // 셋째 쪽 첫 문단.
            let p = &mut sec.paragraphs[20];
            p.controls.push(later);
            p.ctrl_data_records.push(None);
            p.char_count += 8;
            p.char_offsets.iter_mut().for_each(|o| *o += 8);
            p.control_mask |= 1 << 16;
            sec.raw_stream = None;
        });
        let (first, later) = (enter(&mut e, 1, Header), enter(&mut e, 2, Header));
        assert_eq!((first.para, later.para), (0, 20), "hwpx={hwpx}");
        assert_eq!((rect(&mut e, &first).page, rect(&mut e, &later).page), (1, 2), "hwpx={hwpx}");
        // 기억이 없으면 처음 보이는 쪽.
        e.caret_rect(&body(0, 0)).unwrap();
        assert_eq!((rect(&mut e, &first).page, rect(&mut e, &later).page), (0, 2), "hwpx={hwpx}");
    }
}

// ---- 필드 ----

/// 화면에서는 "12"인 글자 하나의 앞과 뒤에 선다. 파일에서 연 것(자동 번호 컨트롤)과 지금 넣은 것(표지 글자) 모두.
#[test]
fn a_page_number_field_has_a_front_and_a_back() {
    for hwpx in FORMATS {
        for live in [false, true] {
            let text: &[&str] = &["- # / $ -", "#", "앞#$뒤"];
            let pages = EditFixture::Plain { pages: 12 };
            let mut e = if live {
                let mut e = made(pages, hwpx, |d| put(d, 0, Footer, BOTH, &[""]));
                fill(e.core_mut_for_test(), 0, Footer, BOTH, text);
                e.after_change_for_test();
                e
            } else {
                made(pages, hwpx, |d| put(d, 0, Footer, BOTH, text))
            };
            let what = format!("hwpx={hwpx} live={live}");
            let start = enter(&mut e, 11, Footer);
            assert_eq!(lens(e.core_for_test(), &start), [9, 1, 4], "{what}");
            assert_clean(&mut e, 11, Footer, &what);
            // 앞뒤 간격은 숫자 두 개의 너비다(글자 하나보다 넓다).
            let width = |e: &mut DocEngine, p: u32, o: u32| rect(e, &at(&start, p, o + 1)).x - rect(e, &at(&start, p, o)).x;
            let digits = width(&mut e, 0, 2);
            let height = rect(&mut e, &start).height;
            assert!(digits > height * 0.8, "{what}: {digits} {height}");
            for (p, o) in [(0, 6), (1, 0)] {
                assert!((width(&mut e, p, o) - digits).abs() < 1.0, "{what} {p} {o}");
            }
            // 필드 하나를 고르면 두 숫자가 모두 덮인다.
            let s = e.select(&at(&start, 1, 0), &at(&start, 1, 1)).unwrap();
            assert_eq!(s.rects.len(), 1);
            assert!((s.rects[0].width - digits).abs() < 1.0, "{what}: {s:?}");
            // 한 자리 쪽에서는 좁다.
            enter(&mut e, 4, Footer);
            assert!(width(&mut e, 0, 2) < digits * 0.7, "{what}");
        }
    }
}

// ---- 이동·선택·글 ----

#[test]
fn moving_stays_in_the_list() {
    for hwpx in FORMATS {
        let mut e = made(EditFixture::Plain { pages: 3 }, hwpx, |d| put(d, 0, Header, BOTH, &["가나다", "", "라마바사"]));
        let start = enter(&mut e, 1, Header);
        let last = at(&start, 2, 4);
        let mut seen = vec![start.clone()];
        for _ in 0..9 {
            let m = e.move_caret(seen.last().unwrap(), Motion::Right, None).unwrap();
            assert_eq!((m.rect.expect("네모").page, m.zone), (1, Some(CaretZone::Header)), "hwpx={hwpx} {:?}", m.pos);
            seen.push(m.pos);
        }
        let want: Vec<TextPos> = [(0, 0), (0, 1), (0, 2), (0, 3), (1, 0), (2, 0), (2, 1), (2, 2), (2, 3), (2, 4)].map(|(p, o)| at(&start, p, o)).to_vec();
        assert_eq!(seen, want, "hwpx={hwpx}");
        for w in want.windows(2) {
            assert_eq!(e.move_caret(&w[1], Motion::Left, None).unwrap().pos, w[0]);
        }
        let mut go = |from: &TextPos, m: Motion, x: Option<f32>| {
            let m = e.move_caret(from, m, x).unwrap();
            assert_eq!((m.rect.map(|r| r.page), m.zone), (Some(1), Some(CaretZone::Header)));
            (m.pos, m.preferred_x)
        };
        // 끝에서 멈춘다.
        assert_eq!(go(&last, Motion::Right, None).0, last);
        assert_eq!(go(&start, Motion::Left, None).0, start);
        assert_eq!(go(&start, Motion::Up, None).0, start);
        assert_eq!(go(&last, Motion::Down, None).0, last);
        assert_eq!(go(&at(&start, 1, 0), Motion::DocStart, None).0, start);
        assert_eq!(go(&start, Motion::DocEnd, None).0, last);
        // 위아래는 x를 지킨다.
        let (down, x) = go(&at(&start, 0, 2), Motion::Down, None);
        assert_eq!(down, at(&start, 1, 0));
        let (down, x) = go(&down, Motion::Down, x);
        assert_eq!(down, at(&start, 2, 2));
        let (up, x) = go(&down, Motion::Up, x);
        assert_eq!(go(&up, Motion::Up, x).0, at(&start, 0, 2));
        for (from, a, b) in [(at(&start, 0, 1), 0, 3), (at(&start, 1, 0), 0, 0), (at(&start, 2, 4), 0, 4)] {
            assert_eq!(go(&from, Motion::LineStart, None).0, TextPos { offset: a, ..from.clone() });
            assert_eq!(go(&from, Motion::LineEnd, None).0, TextPos { offset: b, ..from.clone() });
        }
    }
}

/// 여러 줄로 넘어가는 문단과 맞춤.
#[test]
fn wrapped_and_aligned_paragraphs() {
    for hwpx in FORMATS {
        let long = "가나다라 마바사아 ".repeat(12);
        let mut e = made(EditFixture::Plain { pages: 2 }, hwpx, |d| {
            put(d, 0, Header, BOTH, &["가운데 글", "오른쪽 글 #", &long]);
            for (p, align) in [(0, "center"), (1, "right")] {
                d.apply_para_format_in_hf_native(0, true, BOTH, p, &format!(r#"{{"alignment":"{align}"}}"#)).expect("맞춤");
            }
        });
        let what = format!("hwpx={hwpx}");
        // 여백 상자가 세 문단을 모두 품게 한다.
        let PageSetup { section, width, height, landscape, mut margins, .. } = e.page_setup(0).unwrap();
        margins.header = 12000;
        e.apply(&[EditCmd::SetPage { section, width, height, landscape, margins }], 0).expect("용지");
        let z = zone(&mut e, 1, Header);
        let start = z.caret.unwrap().pos;
        assert_clean(&mut e, 1, Header, &what);
        let (left, mid) = (z.rect.x, z.rect.x + z.rect.width / 2.0);
        assert!(rect(&mut e, &start).x > left + 100.0 && rect(&mut e, &start).x < mid, "{what}: 가운데");
        assert!(rect(&mut e, &at(&start, 1, 0)).x > mid, "{what}: 오른쪽");
        // 아래로만 가면 줄마다 한 번씩 서고 끝 줄에서 멈춘다. 위로도 그렇다.
        let mut walk = |from: TextPos, motion: Motion| {
            let (mut pos, mut x, mut ys) = (from, None, Vec::new());
            loop {
                let m = e.move_caret(&pos, motion, x).unwrap();
                if m.pos == pos {
                    return (pos, ys);
                }
                ys.push(m.rect.unwrap().y);
                (pos, x) = (m.pos, m.preferred_x);
                assert!(ys.len() < 20, "{what}: 끝나지 않음");
            }
        };
        let (bottom, down) = walk(at(&start, 2, 0), Motion::Down);
        assert!(!down.is_empty() && down.windows(2).all(|w| w[1] > w[0] + 5.0), "{what}: {down:?}");
        let (top, up) = walk(bottom, Motion::Up);
        assert_eq!((top.cell[0].para, up.len()), (0, down.len() + 2), "{what}: {up:?}");
        // 넘어간 줄의 선택은 줄마다 네모 하나다.
        let len = lens(e.core_for_test(), &start)[2];
        let s = e.select(&at(&start, 2, len), &at(&start, 2, 0)).unwrap();
        assert_eq!((s.rects.len(), s.zone), (down.len() + 1, Some(CaretZone::Header)), "{what}");
    }
}

#[test]
fn a_selection_does_not_leave_the_list() {
    for hwpx in FORMATS {
        let mut e = made(EditFixture::Plain { pages: 2 }, hwpx, |d| {
            put(d, 0, Header, BOTH, &["머리말", "둘째 줄"]);
            put(d, 0, Footer, BOTH, &["- # -"]);
        });
        let (head, foot) = (enter(&mut e, 1, Header), enter(&mut e, 1, Footer));
        let s = e.select(&at(&head, 1, 2), &at(&head, 0, 1)).unwrap();
        assert_eq!((s.focus, s.rects.len()), (at(&head, 0, 1), 2), "hwpx={hwpx}");
        for (a, b) in [(&head, &foot), (&foot, &head), (&head, &body(0, 0))] {
            assert_eq!(e.select(a, b).unwrap_err().code, ErrorCode::BadPosition, "hwpx={hwpx}");
            assert_eq!(e.text(a, b).unwrap_err().code, ErrorCode::BadPosition, "hwpx={hwpx}");
        }
        for bad in [at(&head, 0, 9), at(&head, 9, 0)] {
            assert_eq!(e.caret_rect(&bad).unwrap_err().code, ErrorCode::BadPosition);
            assert_eq!(e.select(&head, &bad).unwrap_err().code, ErrorCode::BadPosition);
            assert_eq!(e.move_caret(&bad, Motion::Left, None).unwrap_err().code, ErrorCode::BadPosition);
        }
        assert_eq!(e.text(&head, &at(&head, 1, 2)).unwrap(), "머리말\n둘째");
        // 필드는 두 갈래 모두 공백 하나다.
        assert_eq!(e.text(&foot, &at(&foot, 0, 5)).unwrap(), "-   -", "hwpx={hwpx}");
        e.core_mut_for_test().insert_field_in_hf_native(0, false, BOTH, 0, 0, 1).unwrap();
        assert_eq!(e.text(&foot, &at(&foot, 0, 6)).unwrap(), " -   -", "hwpx={hwpx}");
        // AI에는 보내지 않는다.
        assert_eq!(e.ai_paras(&head, &head).map(drop).unwrap_err().code, ErrorCode::BadPosition);
    }
}

/// 표가 함께 든 머리말에서도 글 문단은 그대로 된다.
#[test]
fn a_header_with_a_table_below_its_text() {
    for hwpx in FORMATS {
        let mut e = DocEngine::open(&zone_fixture(hwpx)).unwrap();
        let start = enter(&mut e, 0, Header);
        assert_eq!(start, TextPos { offset: 0, ..ZoneSpot::Header.find(e.core_for_test()) });
        let xs: Vec<f32> = (0..=5).map(|o| rect(&mut e, &at(&start, 0, o)).x).collect();
        assert!(xs.windows(2).all(|w| w[0] < w[1]), "hwpx={hwpx}: {xs:?}");
        // 표만 있는 문단에도 설 수 있고 글 아래에 보인다.
        let m = e.move_caret(&at(&start, 0, 5), Motion::Right, None).unwrap();
        assert_eq!(m.pos, at(&start, 1, 0), "hwpx={hwpx}");
        let (text, table) = (rect(&mut e, &start), m.rect.expect("네모"));
        assert!(table.page == 0 && table.y > text.y && table.height > 5.0, "hwpx={hwpx}: {text:?} {table:?}");
    }
}

// ---- 명령 ----

#[test]
fn the_command_answers_in_the_agreed_shape() {
    let dir = tempfile::tempdir().unwrap();
    let mut d = DocumentCore::from_bytes(&edit_fixture_hwpx(EditFixture::Plain { pages: 2 })).unwrap();
    put(&mut d, 0, Footer, BOTH, &["꼬리말"]);
    std::fs::write(dir.path().join("a.hwpx"), d.export_hwpx_native().unwrap()).unwrap();
    let core = Core::with_fixture_root(dir.path().to_path_buf());
    let id = dispatch(&core, "doc_open_path", json!({ "path": "a.hwpx" })).unwrap()["docId"].as_str().unwrap().to_string();
    core.docs.wait_settled(&id, Duration::from_secs(60)).unwrap();
    let ask = |name: &str, args: serde_json::Value| dispatch(&core, name, args);

    let z = ask("doc_zone", json!({ "docId": id, "page": 1, "which": "footer" })).unwrap();
    assert_eq!((&z["docId"], &z["exists"], &z["apply"], &z["which"]), (&json!(id), &json!(true), &json!("both"), &json!("footer")));
    let (pos, r) = (z["caret"]["pos"].clone(), z["caret"]["rect"].clone());
    assert_eq!((&z["caret"]["zone"], &r["page"]), (&json!("footer"), &json!(1)));
    let z = ask("doc_zone", json!({ "docId": id, "page": 1, "which": "footer", "x": 700.0, "y": r["y"] })).unwrap();
    let end = z["caret"]["pos"].clone();
    assert_eq!(end["offset"], 3);
    let none = ask("doc_zone", json!({ "docId": id, "page": 0, "which": "header" })).unwrap();
    assert_eq!((&none["exists"], &none["caret"], &none["apply"]), (&json!(false), &json!(null), &json!(null)));

    // 다른 물음의 답에도 종류가 붙는다. 본문이면 없다.
    let c = ask("doc_caret", json!({ "docId": id, "pos": pos })).unwrap();
    assert_eq!((&c["zone"], &c["page"], &c["x"]), (&json!("footer"), &json!(1), &r["x"]));
    let s = ask("doc_select", json!({ "docId": id, "anchor": pos, "focus": end })).unwrap();
    assert_eq!((&s["zone"], s["rects"].as_array().unwrap().len()), (&json!("footer"), 1));
    let m = ask("doc_move", json!({ "docId": id, "pos": pos, "motion": "right", "preferredX": null })).unwrap();
    assert_eq!((&m["zone"], &m["pos"]["offset"]), (&json!("footer"), &json!(1)));
    let body = json!({ "section": 0, "para": 0, "offset": 0, "cell": [] });
    for v in [
        ask("doc_caret", json!({ "docId": id, "pos": body })),
        ask("doc_select", json!({ "docId": id, "anchor": body, "focus": body })),
        ask("doc_move", json!({ "docId": id, "pos": body, "motion": "right", "preferredX": null })),
    ] {
        assert!(!v.unwrap().as_object().unwrap().contains_key("zone"));
    }

    for (args, code) in [
        (json!({ "docId": id, "page": 1, "which": "footnote" }), ErrorCode::BadArgs),
        (json!({ "docId": id, "page": 1, "which": "footer", "x": 1.0 }), ErrorCode::BadArgs),
        (json!({ "docId": id, "page": 2, "which": "footer" }), ErrorCode::PageOutOfRange),
        (json!({ "docId": "없음", "page": 0, "which": "footer" }), ErrorCode::UnknownDoc),
    ] {
        assert_eq!(ask("doc_zone", args.clone()).unwrap_err().code, code, "{args}");
    }
}

// ---- 표본 ----

fn collect(dir: &Path, ext: &str, out: &mut Vec<PathBuf>) {
    for p in std::fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.path()) {
        if p.is_dir() {
            collect(&p, ext, out);
        } else if p.extension().is_some_and(|e| e.eq_ignore_ascii_case(ext)) {
            out.push(p);
        }
    }
}

/// 문서 하나에서 머리말·꼬리말마다(보이는 첫 쪽에서) 본 것.
#[derive(Debug, Default)]
struct Seen {
    lists: usize,
    /// 자리 가운데 하나라도 어긋난 목록.
    dirty: usize,
    /// 표 칸 안에 놓여 들어갈 수 없는 것이 걸린 쪽.
    in_cells: usize,
    hidden: usize,
    inherited: usize,
    sum: Tally,
}

const PAGES_MAX: u32 = 40;

fn look(bytes: Vec<u8>) -> Option<Seen> {
    let mut e = DocEngine::open(&bytes).ok()?;
    let mut s = Seen::default();
    let mut done = Vec::new();
    for page in 0..e.page_count().min(PAGES_MAX) {
        for which in [Header, Footer] {
            let z = zone(&mut e, page, which);
            if !z.exists {
                continue;
            }
            s.hidden += usize::from(z.hidden);
            s.inherited += usize::from(z.inherited);
            let Some(c) = z.caret else {
                s.in_cells += 1;
                continue;
            };
            let key = (c.pos.section, c.pos.para, c.pos.cell[0].control);
            if z.hidden || done.contains(&key) {
                continue;
            }
            done.push(key);
            let t = tally(&mut e, page, which);
            s.lists += 1;
            s.dirty += usize::from(!t.clean());
            s.sum.spots += t.spots;
            s.sum.none += t.none;
            s.sum.other_page += t.other_page;
            s.sum.outside += t.outside;
            s.sum.back += t.back;
            s.sum.moved += t.moved;
        }
    }
    (s.lists + s.in_cells + s.hidden > 0).then_some(s)
}

#[test]
#[ignore = "표본 폴더가 있어야 한다"]
fn corpus() {
    let dir = std::env::var_os("BITGEUL_CORPUS_DIR").expect("BITGEUL_CORPUS_DIR");
    for ext in ["hwp", "hwpx"] {
        let mut files = Vec::new();
        collect(Path::new(&dir), ext, &mut files);
        files.sort();
        let (mut docs, mut late, mut panics, mut all) = (0, Vec::new(), Vec::new(), Seen::default());
        for (i, p) in files.iter().enumerate() {
            let Ok(bytes) = std::fs::read(p) else { continue };
            let (tx, rx) = mpsc::channel();
            let run = move || {
                let _ = tx.send(std::panic::catch_unwind(move || look(bytes)));
            };
            std::thread::Builder::new().stack_size(64 << 20).spawn(run).unwrap();
            let s = match rx.recv_timeout(Duration::from_secs(300)) {
                Err(_) => {
                    late.push(i);
                    continue;
                }
                Ok(Err(_)) => {
                    panics.push(i);
                    continue;
                }
                Ok(Ok(None)) => continue,
                Ok(Ok(Some(s))) => s,
            };
            docs += 1;
            if s.dirty > 0 {
                eprintln!("{ext}:{i} {s:?}");
            }
            all.lists += s.lists;
            all.dirty += s.dirty;
            all.in_cells += s.in_cells;
            all.hidden += s.hidden;
            all.inherited += s.inherited;
            let (a, b) = (&mut all.sum, s.sum);
            a.spots += b.spots;
            a.none += b.none;
            a.other_page += b.other_page;
            a.outside += b.outside;
            a.back += b.back;
            a.moved += b.moved;
        }
        eprintln!("==== {ext}: 파일 {}, 머리말이 있는 문서 {docs}, 시간 초과 {late:?}, 패닉 {panics:?} {all:?} ====", files.len());
    }
}
