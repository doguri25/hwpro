//! 두 번째 바퀴 N4 화면: 쪽으로 묻는 지금 용지(`DocEngine::page_setup`)의 본문 자리·넓은 표와, 용지를 바꾼 뒤 보던 자리 지키기.
//! `cargo test -p bitgeul-core --all-features --test page_query`
#![cfg(feature = "testkit")]

use bitgeul_core::engine::DocEngine;
use bitgeul_core::protocol::{BodyBox, EditCmd, ErrorCode, PageMargins, PageSetup, TextPos, BODY_MIN_HU, HU_PER_PX};
use bitgeul_core::testkit::{edit_fixture, edit_fixture_hwpx, EditFixture};
use rhwp::model::control::Control;
use rhwp::model::page::{BindingMethod, PageDef};
use rhwp::DocumentCore;

const FORMATS: [bool; 2] = [false, true];

fn fixture(kind: EditFixture, hwpx: bool) -> Vec<u8> {
    if hwpx {
        edit_fixture_hwpx(kind)
    } else {
        edit_fixture(kind)
    }
}

fn open(bytes: &[u8]) -> DocEngine {
    DocEngine::open(bytes).expect("열기")
}

/// 구역 0의 용지를 고쳐 만든 문서(구역 정의는 첫 문단의 컨트롤에도 있다).
fn with_page(o: &[u8], hwpx: bool, f: impl Fn(&mut PageDef)) -> Vec<u8> {
    let mut d = DocumentCore::from_bytes(o).expect("열기");
    let s = &mut d.document_mut().sections[0];
    f(&mut s.section_def.page_def);
    for c in &mut s.paragraphs[0].controls {
        if let Control::SectionDef(d) = c {
            f(&mut d.page_def);
        }
    }
    s.raw_stream = None;
    if hwpx { d.export_hwpx_native() } else { d.export_hwp_native() }.expect("내보내기")
}

fn set(p: &PageSetup, f: impl FnOnce(&mut PageSetup)) -> EditCmd {
    let mut p = p.clone();
    f(&mut p);
    let PageSetup { section, width, height, landscape, margins, .. } = p;
    EditCmd::SetPage { section, width, height, landscape, margins }
}

/// 종이에 그려진 첫 글자의 (왼쪽, 밑줄 자리).
fn first_glyph(e: &mut DocEngine, page: u32) -> (f32, f32) {
    let svg = e.render_svg(page).expect("그리기");
    let tag = svg.split("<text ").skip(1).find(|t| t.split_once('>').is_some_and(|(_, r)| !r.starts_with([' ', '<'])));
    let tag = tag.expect("글자");
    let num = |name: &str| -> f32 {
        let rest = &tag[tag.find(name).expect("자리") + name.len()..];
        rest[..rest.find('"').expect("끝")].parse().expect("수")
    };
    (num("x=\""), num("y=\""))
}

fn px(hu: i32) -> f32 {
    hu as f32 / HU_PER_PX as f32
}

fn near(a: f32, b: f32, by: f32) -> bool {
    (a - b).abs() <= by
}

#[test]
fn a_page_answers_for_its_own_section() {
    for x in FORMATS {
        let mut e = open(&fixture(EditFixture::TwoSections, x));
        let second = e.page_setup(1).expect("둘째 쪽");
        assert_eq!((second.section, second.sections), (1, 2), "hwpx {x}");
        e.apply(&[set(&second, |p| p.margins.left += 3000)], 0).expect("용지");
        let (a, b) = (e.page_setup(0).expect("첫 쪽"), e.page_setup(1).expect("둘째 쪽"));
        assert_eq!((a.section, a.margins), (0, second.margins), "hwpx {x}: 첫 구역은 그대로");
        assert_eq!(b.margins.left, second.margins.left + 3000, "hwpx {x}");
        assert!(near(b.body.x - a.body.x, px(3000), 0.2), "hwpx {x}: {:?} {:?}", a.body, b.body);
        assert_eq!(e.page_setup(2).expect_err("없는 쪽").code, ErrorCode::PageOutOfRange, "hwpx {x}");
    }
}

/// 본문 자리는 rhwp가 그린 첫 글자와 맞는다: 세로·가로, 맞쪽 제본의 짝수 쪽, 위로 제본(제본 여백은 왼쪽에 든다).
#[test]
fn the_body_box_is_where_the_text_starts() {
    let margins = PageMargins { left: 9000, right: 5000, top: 6000, bottom: 4500, header: 3000, footer: 2500, gutter: 2000 };
    let cases = [
        ("한쪽", BindingMethod::SingleSided, false),
        ("한쪽 가로", BindingMethod::SingleSided, true),
        ("맞쪽", BindingMethod::DuplexSided, false),
        ("맞쪽 가로", BindingMethod::DuplexSided, true),
        ("위로", BindingMethod::TopFlip, false),
        ("위로 가로", BindingMethod::TopFlip, true),
    ];
    for x in FORMATS {
        let o = fixture(EditFixture::Plain { pages: 3 }, x);
        for (name, binding, landscape) in cases {
            let made = with_page(&o, x, |d| {
                d.binding = binding;
                d.attr = (d.attr & !7) | ((binding as u32) << 1) | u32::from(landscape);
                d.landscape = landscape;
                (d.margin_left, d.margin_right) = (margins.left as u32, margins.right as u32);
                (d.margin_top, d.margin_bottom) = (margins.top as u32, margins.bottom as u32);
                (d.margin_header, d.margin_footer) = (margins.header as u32, margins.footer as u32);
                d.margin_gutter = margins.gutter as u32;
            });
            let mut e = open(&made);
            assert!(e.page_count() >= 2, "{name} hwpx {x}");
            for page in 0..2 {
                let what = format!("{name} hwpx {x} {page}쪽");
                let p = e.page_setup(page).expect("지금 용지");
                assert_eq!((p.landscape, p.margins), (landscape, margins), "{what}");
                assert_eq!(p.mirrored, binding == BindingMethod::DuplexSided && page == 1, "{what}");
                let paper = e.pages()[page as usize];
                let (left, right) = if p.mirrored {
                    (margins.right, margins.left + margins.gutter)
                } else {
                    (margins.left + margins.gutter, margins.right)
                };
                let BodyBox { x: bx, y, width, height } = p.body;
                assert!(near(bx, px(left), 0.2) && near(bx + width, paper.width - px(right), 0.2), "{what}: {:?}", p.body);
                assert!(near(y, px(margins.top + margins.header), 0.2), "{what}: {:?}", p.body);
                assert!(near(y + height, paper.height - px(margins.bottom + margins.footer), 0.2), "{what}: {:?}", p.body);
                let (gx, gy) = first_glyph(&mut e, page);
                assert!(near(gx, bx, 0.5), "{what}: 글자 {gx} 본문 {bx}");
                assert!(gy > y && gy < y + 30.0, "{what}: 글자 {gy} 본문 {y}");
            }
        }
    }
}

/// 본문보다 넓은 표만 센다. 표 안의 표는 넓어도 세지 않고, 되돌리면 처음 수다.
#[test]
fn wide_tables_are_counted_without_the_inner_ones() {
    for x in FORMATS {
        let mut e = open(&fixture(EditFixture::Table, x));
        let p = e.page_setup(0).expect("지금 용지");
        assert_eq!(p.wide, 0, "hwpx {x}: 표가 본문 안에 든다");
        let table = e.core_for_test().document().sections[0].paragraphs[1].controls.iter().find_map(|c| match c {
            Control::Table(t) => Some(t.common.width as i32),
            _ => None,
        });
        // 본문이 표보다 0.35mm 좁은 것까지는 봐주고, 1mm 좁으면 센다.
        let body = |less: i32| p.width - p.margins.left - (table.expect("표") - less);
        e.apply(&[set(&p, |p| p.margins.right = body(100))], 0).expect("조금");
        assert_eq!(e.page_setup(0).expect("지금 용지").wide, 0, "hwpx {x}");
        e.apply(&[set(&p, |p| p.margins.right = body(283))], 0).expect("1mm");
        assert_eq!(e.page_setup(0).expect("지금 용지").wide, 1, "hwpx {x}");
        // 본문이 안쪽 표보다도 좁다.
        e.apply(&[set(&p, |p| p.margins.right = p.width - p.margins.left - BODY_MIN_HU)], 0).expect("30mm");
        assert_eq!(e.page_setup(0).expect("지금 용지").wide, 1, "hwpx {x}");
        for want in [1, 0, 0] {
            e.undo(0).expect("되돌리기").expect("있음");
            assert_eq!(e.page_setup(0).expect("지금 용지").wide, want, "hwpx {x}");
        }
    }
}

/// 용지만 바꾸는 것은 하기·되돌리기·다시 하기 모두 보던 자리를 지키라고 답한다. 글을 함께 고치면 그 자리로 간다.
#[test]
fn a_page_change_asks_the_screen_to_stay() {
    for x in FORMATS {
        let mut e = open(&fixture(EditFixture::Plain { pages: 2 }, x));
        let p = e.page_setup(0).expect("지금 용지");
        let wider = set(&p, |p| p.margins.left -= 1417);
        assert!(e.apply(std::slice::from_ref(&wider), 0).expect("용지").keep_caret, "hwpx {x}");
        assert!(e.undo(0).expect("되돌리기").expect("있음").keep_caret, "hwpx {x}");
        assert!(e.redo(0).expect("다시 하기").expect("있음").keep_caret, "hwpx {x}");
        assert!(e.apply(&[wider], 0).expect("같은 값").keep_caret, "hwpx {x}: 할 일이 없어도 옮기지 않는다");
        let at = TextPos { section: 0, para: 3, offset: 0, cell: vec![] };
        let both = [set(&p, |_| {}), EditCmd::InsertText { at: at.clone(), text: "가".into() }];
        let r = e.apply(&both, 10_000).expect("글과 함께");
        assert!(!r.keep_caret && r.caret.pos.para == 3, "hwpx {x}");
        assert!(!e.undo(0).expect("되돌리기").expect("있음").keep_caret, "hwpx {x}");
    }
}
