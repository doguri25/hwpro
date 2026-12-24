//! 두 번째 바퀴 N5 ④: 머리말·꼬리말 만들기·지우기·홀짝·첫 쪽 감추기·쪽 번호 필드, 되돌리기, 저장.
//! `cargo test -p bitgeul-core --all-features --test zone_make`
//!
//! 저장은 제품과 같은 길이다(내보내기 → 병합 → 단위 검사 → 검증). 화면은 고치지 않고 다시 조판한 화면끼리 견준다. 묶음 되돌리기
//! 도중의 실패는 `engine/history.rs`의 시험이, 다른 자리의 거절은 `tests/zone.rs`가 본다.
#![cfg(feature = "testkit")]

use std::sync::Arc;

use bitgeul_core::engine::{DocEngine, EngineError};
use bitgeul_core::preserve::{merge, note_walk, text_walk, verify, verify_units, PreserveOptions};
use bitgeul_core::protocol::MarginKind::{Footer, Header};
use bitgeul_core::protocol::{
    ApplyPages, CaretZone, CellStep, ControlShift, EditCmd, EditResult, ErrorCode, FirstHidden, MarginKind, PicRef, TextPos,
    ZoneField, ZoneInfo,
};
use bitgeul_core::testkit::{
    edit_fixture, edit_fixture_hwpx, head_fixture, lock_paras, object_fixture, picture_fixture, table_fixture2, zone_fixture,
    EditFixture, HeadDiff, ObjectKind, TABLE2_FIRST_CONTROL, TABLE2_INNER_HOST, TABLE2_MAIN_PARA,
};
use rhwp::model::control::{AutoNumberType, Control, PageHide, PageNumberPos};
use rhwp::model::header_footer::HeaderFooterApply;
use rhwp::model::paragraph::Paragraph;
use rhwp::DocumentCore;

const FORMATS: [bool; 2] = [false, true];
const KINDS: [MarginKind; 2] = [Header, Footer];

// ---- 도우미 ----

fn fixture(kind: EditFixture, hwpx: bool) -> Vec<u8> {
    if hwpx {
        edit_fixture_hwpx(kind)
    } else {
        edit_fixture(kind)
    }
}

fn plain(pages: u32, hwpx: bool) -> Vec<u8> {
    fixture(EditFixture::Plain { pages }, hwpx)
}

/// `o`를 rhwp로 고쳐 내보낸 파일.
fn made(o: &[u8], hwpx: bool, f: impl FnOnce(&mut DocumentCore)) -> Vec<u8> {
    let mut d = DocumentCore::from_bytes(o).expect("열기");
    f(&mut d);
    d.document_mut().sections.iter_mut().for_each(|s| s.raw_stream = None);
    if hwpx { d.export_hwpx_native() } else { d.export_hwp_native() }.expect("내보내기")
}

/// 구역 0에 `text`가 든 머리말(꼬리말)이 있는 문서.
fn with(o: &[u8], hwpx: bool, which: MarginKind, applies: &[(u8, &str)]) -> Vec<u8> {
    made(o, hwpx, |d| {
        for (apply, text) in applies {
            d.create_header_footer_native(0, which == Header, *apply).expect("만들기");
            d.insert_text_in_header_footer_native(0, which == Header, *apply, 0, 0, text).expect("글");
        }
    })
}

/// 구역 0의 첫 문단에 감추기를 넣은 문서(놓는 자리는 "새 번호"를 넣는 길로 만든다).
fn hiding(o: &[u8], hwpx: bool, hide: PageHide) -> Vec<u8> {
    made(o, hwpx, |d| {
        let json: serde_json::Value = serde_json::from_str(&d.insert_new_number_native(0, 0, 0, 1).expect("자리")).expect("답");
        let at = json["controlIdx"].as_u64().expect("번호") as usize;
        d.document_mut().sections[0].paragraphs[0].controls[at] = Control::PageHide(hide);
    })
}

fn open(o: &[u8]) -> DocEngine {
    DocEngine::open(o).expect("열기")
}

fn save(e: &mut DocEngine) -> Vec<u8> {
    let snap = e.export_for_save().expect("내보내기");
    let (out, _) = merge(&snap.base, &snap.r1, &snap.journal, &PreserveOptions::default()).expect("병합");
    verify_units(&snap.base, &out, &snap.r1, &snap.journal).expect("단위 검사");
    verify(&out, &snap.r1, &snap.text, &snap.pictures, &snap.shapes).expect("검증");
    out
}

/// 그림의 소수를 셋째 자리까지만 남긴다. 상자 아래에 붙인 꼬리말의 높이는 더하는 차례에 따라 끝자리가 다르다.
fn rounded(svg: &str) -> String {
    let mut out = String::with_capacity(svg.len());
    let mut left = None;
    for c in svg.chars() {
        left = match (c, left) {
            ('.', None) if out.ends_with(|c: char| c.is_ascii_digit()) => Some(3),
            ('0'..='9', Some(0)) => continue,
            ('0'..='9', Some(n)) => Some(n - 1),
            _ => None,
        };
        out.push(c);
    }
    out
}

/// 쪽마다의 그림(`body-clip-…`의 번호는 뺀다, `tests/zone_edit.rs`와 같다).
fn screen(e: &mut DocEngine) -> Vec<String> {
    let plain = |svg: Arc<str>| {
        let mut parts = svg.split("body-clip-");
        let first = parts.next().unwrap_or_default().to_string();
        parts.fold(first, |all, x| all + "body-clip-" + x.trim_start_matches(|c: char| c.is_ascii_digit()))
    };
    (0..e.page_count()).map(|p| rounded(&plain(e.render_svg(p).expect("그리기")))).collect()
}

/// 고치지 않고 모든 구역을 다시 조판한 화면. 봉인을 떼고 조판해 막 연 문서와 같은 규칙으로 짠다(남겨 두면 rhwp가 저장본까지 고친
/// 문서로 보고 본문의 세로 자리를 다르게 놓는다).
fn laid(e: &mut DocEngine) -> Vec<String> {
    for s in 0..e.core_for_test().document().sections.len() {
        e.core_mut_for_test().document_mut().sections[s].raw_provenance = None;
        e.core_mut_for_test().refresh_section_native(s).expect("다시 조판");
    }
    e.after_change_for_test();
    screen(e)
}

/// 본문 글과 머리말·꼬리말·각주의 글.
fn walks(e: &DocEngine) -> (Vec<String>, Vec<String>) {
    (text_walk(e.core_for_test()), note_walk(e.core_for_test()))
}

/// 다른 쪽이 있으면 첫 쪽의 앞뒤만 보이고 멈춘다(그림을 통째로 찍지 않는다).
fn same_screen(a: &[String], b: &[String], what: &str) {
    assert_eq!(a.len(), b.len(), "{what}: 쪽 수");
    for (p, (a, b)) in a.iter().zip(b).enumerate() {
        if a != b {
            let (a, b): (Vec<&str>, Vec<&str>) = (a.lines().collect(), b.lines().collect());
            let i = a.iter().zip(&b).position(|x| x.0 != x.1).unwrap_or(a.len().min(b.len()));
            panic!("{what}: {p}쪽이 다름, 줄 {} / {}, {i}째\n  {:?}\n  {:?}", a.len(), b.len(), a.get(i), b.get(i));
        }
    }
}

/// 저장하고, 다시 연 저장본의 글과 화면이 편집본과 같은지 본다.
fn saved_like_screen(e: &mut DocEngine, what: &str) -> Vec<u8> {
    let out = save(e);
    let mut again = open(&out);
    assert_eq!(walks(&again), walks(e), "{what}: 저장본의 글");
    same_screen(&laid(&mut again), &laid(e), &format!("{what}: 저장본의 화면"));
    out
}

fn undo(e: &mut DocEngine) -> EditResult {
    e.undo(0).expect("되돌리기").expect("되돌릴 것")
}

fn redo(e: &mut DocEngine) -> EditResult {
    e.redo(0).expect("다시 하기").expect("다시 할 것")
}

fn code(r: Result<EditResult, EngineError>) -> ErrorCode {
    r.expect_err("막음").code
}

fn make(page: u32, which: MarginKind) -> EditCmd {
    EditCmd::MakeZone { page, which, spot: None }
}

fn insert(at: TextPos, text: &str) -> EditCmd {
    EditCmd::InsertText { at, text: text.into() }
}

fn hide(which: MarginKind, on: bool) -> EditCmd {
    EditCmd::HideOnFirst { section: 0, which, on, para: None }
}

fn body(para: u32, offset: u32) -> TextPos {
    TextPos { section: 0, para, offset, cell: vec![] }
}

fn zone(e: &mut DocEngine, page: u32, which: MarginKind) -> ZoneInfo {
    e.zone_info(page, which, None).expect("물음")
}

/// `page`쪽에 걸린 것의 처음 자리.
fn enter(e: &mut DocEngine, page: u32, which: MarginKind) -> TextPos {
    zone(e, page, which).caret.expect("자리").pos
}

fn inner(c: &Control, which: MarginKind) -> Option<(HeaderFooterApply, &[Paragraph])> {
    match (c, which) {
        (Control::Header(h), Header) => Some((h.apply_to, &h.paragraphs)),
        (Control::Footer(f), Footer) => Some((f.apply_to, &f.paragraphs)),
        _ => None,
    }
}

/// 최상위 문단에 붙은 머리말(꼬리말)마다 (구역, 문단, 적용 쪽, 글).
fn all(core: &DocumentCore, which: MarginKind) -> Vec<(usize, usize, HeaderFooterApply, String)> {
    let mut out = Vec::new();
    for (s, sec) in core.document().sections.iter().enumerate() {
        for (p, para) in sec.paragraphs.iter().enumerate() {
            for (apply, paras) in para.controls.iter().filter_map(|c| inner(c, which)) {
                out.push((s, p, apply, paras.iter().map(|p| p.text.as_str()).collect::<Vec<_>>().join("\n")));
            }
        }
    }
    out
}

/// 구역 0의 감추기마다 여섯 값.
fn hides(core: &DocumentCore) -> Vec<[bool; 6]> {
    let controls = core.document().sections[0].paragraphs.iter().flat_map(|p| &p.controls);
    controls
        .filter_map(|c| match c {
            Control::PageHide(h) => {
                Some([h.hide_header, h.hide_footer, h.hide_master_page, h.hide_border, h.hide_fill, h.hide_page_num])
            }
            _ => None,
        })
        .collect()
}

/// `page`쪽에 `text`가 보이는가(글자마다 따로 그려도 되게 태그를 떼고 본다).
fn shows(e: &mut DocEngine, page: u32, text: &str) -> bool {
    let svg = e.render_svg(page).expect("그리기");
    let mut plain = String::new();
    svg.split('<').for_each(|t| plain.push_str(t.split_once('>').map_or("", |x| x.1)));
    plain.split_whitespace().collect::<String>().contains(text)
}

/// 고치기 전과 똑같다: 수정 번호, 기록, 사본, 글, 저장본.
fn assert_untouched(e: &mut DocEngine, o: &[u8], what: &str) {
    assert_eq!(e.revision(), 0, "{what}");
    assert!(e.undo(0).expect("되돌리기").is_none(), "{what}: 기록 없음");
    assert!(e.snapshot_ids_for_test().is_empty(), "{what}: 남은 사본 없음");
    assert_eq!(walks(e), walks(&open(o)), "{what}: 글");
    assert!(save(e) == o, "{what}: 저장본");
}

// ---- 밀린 순번 ----

fn number(pos: u8) -> EditCmd {
    EditCmd::SetPageNumber { section: 0, pos, style: 0, dash: false, para: None }
}

/// 구역 0에서 화면이 순번으로 가리키는 것마다 (글, 자리). 표는 첫 칸의 글로, 머리말·꼬리말은 종류와 적용 쪽으로 부른다. 칸 안의
/// 표까지 센다.
fn pointed(core: &DocumentCore) -> Vec<(String, PicRef)> {
    fn walk(paras: &[Paragraph], top: Option<u32>, cell: &[CellStep], out: &mut Vec<(String, PicRef)>) {
        for (i, p) in (0u32..).zip(paras) {
            // 칸 문단이면 길의 끝 걸음에 몇째 문단인지 적는다.
            let mut at = cell.to_vec();
            if let Some(last) = at.last_mut() {
                last.para = i;
            }
            let para = top.unwrap_or(i);
            for (control, c) in (0u32..).zip(&p.controls) {
                let name = match c {
                    Control::Table(t) => format!("표 {}", t.cells[0].paragraphs[0].text),
                    Control::Header(h) => format!("머리말 {:?} {}", h.apply_to, h.paragraphs[0].text),
                    Control::Footer(f) => format!("꼬리말 {:?} {}", f.apply_to, f.paragraphs[0].text),
                    _ => continue,
                };
                out.push((name, PicRef { section: 0, para, cell: at.clone(), control }));
                if let Control::Table(t) = c {
                    for (k, inner) in (0u32..).zip(&t.cells) {
                        let mut path = at.clone();
                        path.push(CellStep { control, cell: k, para: 0 });
                        walk(&inner.paragraphs, Some(para), &path, out);
                    }
                }
            }
        }
    }
    let mut out = Vec::new();
    walk(&core.document().sections[0].paragraphs, None, &[], &mut out);
    out
}

/// 화면이 하는 셈(`follow.ts`의 `shiftRef`)과 같다: 자리 하나를 `shift`에 맞춰 옮긴다. 빠진 것이면 `None`.
fn shifted(at: &PicRef, shift: &ControlShift) -> Option<PicRef> {
    let d = shift.at.cell.len();
    let under = (at.section, at.para) == (shift.at.section, shift.at.para) && at.cell.starts_with(&shift.at.cell);
    if !under {
        return Some(at.clone());
    }
    let mut at = at.clone();
    let n = at.cell.get_mut(d).map_or(&mut at.control, |s| &mut s.control);
    match shift.delta {
        1 if *n >= shift.at.control => *n += 1,
        -1 if *n == shift.at.control => return None,
        -1 if *n > shift.at.control => *n -= 1,
        _ => {}
    }
    Some(at)
}

/// 한 단계의 앞(`was`)에 있던 것마다, 답이 알린 대로 옮기면 지금 문서의 제자리다. 없어진 것은 옮길 곳이 없다.
fn assert_told(was: &[(String, PicRef)], e: &DocEngine, r: &EditResult, what: &str) {
    let now = pointed(e.core_for_test());
    for (name, at) in was {
        let to = r.shifts.iter().try_fold(at.clone(), |at, s| shifted(&at, s));
        let want = now.iter().find(|x| x.0 == *name).map(|x| x.1.clone());
        // 홀짝을 나누거나 합치면 이름(적용 쪽)이 바뀐다: 표만 견준다.
        if want.is_some() || name.starts_with('표') {
            assert_eq!(to, want, "{what}: {name}, 알린 것 {:?}", r.shifts);
        }
    }
}

/// 구역 첫 문단에 표가 둘("첫00", "둘")인 문서.
fn two_tables(hwpx: bool) -> Vec<u8> {
    made(&table_fixture2(hwpx), hwpx, |d| {
        let p = &mut d.document_mut().sections[0].paragraphs[0];
        let at = TABLE2_FIRST_CONTROL as usize;
        let mut second = p.controls[at].clone();
        let Control::Table(t) = &mut second else { panic!("첫 문단의 표") };
        let words = &mut t.cells[0].paragraphs[0];
        words.text = "둘".into();
        words.char_count = 2;
        words.char_offsets = vec![0];
        p.align_ctrl_data_records();
        p.controls.insert(at + 1, second);
        p.ctrl_data_records.insert(at + 1, None);
        p.char_count += 8;
    })
}

/// 쪽 번호·머리말·감추기는 구역 첫 문단의 표 앞에 끼고 빠진다. 그때마다(되돌리기와 다시 하기도) 답이 민 것을 알린다.
#[test]
fn page_controls_tell_what_they_moved() {
    for x in FORMATS {
        let mut e = open(&two_tables(x));
        let first = |e: &DocEngine| -> Vec<u32> {
            pointed(e.core_for_test()).iter().filter(|(n, a)| a.para == 0 && n.starts_with('표')).map(|x| x.1.control).collect()
        };
        assert_eq!(first(&e), [2, 3], "{x}: 첫 문단의 표 둘");
        // 명령마다 첫 표의 순번이 얼마나 달라지는가.
        let steps: [(&str, i64); 8] = [
            ("쪽 번호", 1),
            ("머리말", 1),
            ("홀짝 나누기", 1),
            ("홀짝 합치기", -1),
            ("감추기", 1),
            ("감추지 않기", -1),
            ("머리말 지우기", -1),
            ("쪽 번호 없애기", -1),
        ];
        let mut seen = vec![first(&e)];
        for (what, by) in steps {
            let was = pointed(e.core_for_test());
            let head = |e: &mut DocEngine| enter(e, 0, Header);
            let cmd = match what {
                "쪽 번호" => number(5),
                "머리말" => make(0, Header),
                "홀짝 나누기" => EditCmd::SplitOddEven { at: head(&mut e), on: true },
                "홀짝 합치기" => EditCmd::SplitOddEven { at: head(&mut e), on: false },
                "감추기" => hide(Header, true),
                "감추지 않기" => hide(Header, false),
                "머리말 지우기" => EditCmd::DropZone { at: head(&mut e) },
                _ => number(0),
            };
            let r = e.apply(&[cmd], 0).unwrap_or_else(|x| panic!("{what}: {x:?}"));
            let now = first(&e);
            assert_eq!(i64::from(now[0]) - i64::from(seen.last().expect("앞")[0]), by, "{x} {what}: 첫 표의 순번");
            assert_told(&was, &e, &r, &format!("{x} {what}"));
            seen.push(now);
        }
        for (i, (what, _)) in steps.iter().enumerate().rev() {
            let was = pointed(e.core_for_test());
            let r = undo(&mut e);
            assert_eq!(first(&e), seen[i], "{x} {what} 되돌리기");
            assert_told(&was, &e, &r, &format!("{x} {what} 되돌리기"));
        }
        for (i, (what, _)) in steps.iter().enumerate() {
            let was = pointed(e.core_for_test());
            let r = redo(&mut e);
            assert_eq!(first(&e), seen[i + 1], "{x} {what} 다시 하기");
            assert_told(&was, &e, &r, &format!("{x} {what} 다시 하기"));
        }
    }
}

/// 표 칸에 놓인 쪽 번호를 지우고 구역 첫 문단에 새로 넣으면 두 문단이 다 밀린다. 순번이 그대로인 고침은 아무것도 알리지 않는다.
#[test]
fn a_number_leaving_a_cell_moves_that_cell_too() {
    for x in FORMATS {
        let bytes = made(&table_fixture2(x), x, |d| {
            let Control::Table(t) = &mut d.document_mut().sections[0].paragraphs[TABLE2_MAIN_PARA as usize].controls[0] else {
                panic!("큰 표")
            };
            let host = t.cells.iter_mut().find(|c| (c.row, c.col) == TABLE2_INNER_HOST).expect("칸");
            let p = &mut host.paragraphs[1];
            p.align_ctrl_data_records();
            p.controls.insert(0, Control::PageNumberPos(PageNumberPos { position: 0, ..Default::default() }));
            p.ctrl_data_records.insert(0, None);
            p.char_count += 8;
        });
        let mut e = open(&bytes);
        for what in ["넣기", "되돌리기", "다시 하기"] {
            let was = pointed(e.core_for_test());
            let r = match what {
                "넣기" => e.apply(&[number(5)], 0).expect("넣기"),
                "되돌리기" => undo(&mut e),
                _ => redo(&mut e),
            };
            assert_eq!(r.shifts.len(), 2, "{x} {what}: {:?}", r.shifts);
            assert_told(&was, &e, &r, &format!("{x} {what}"));
        }
        let r = e.apply(&[number(2)], 0).expect("자리만 바꾸기");
        assert_eq!(r.shifts, [], "{x}: 그 자리에서 바꾼다");
        assert_eq!(undo(&mut e).shifts, [], "{x}");
        assert_eq!(e.apply(&[insert(body(1, 0), "가")], 0).expect("글").shifts, [], "{x}: 글");
        assert_eq!(undo(&mut e).shifts, [], "{x}: 글 되돌리기");
    }
}

// ---- 만들기 ----

/// 만들고 한글 조합으로 친 것은 사이가 떠도 되돌리기 한 번에 함께 사라지고, 앞 기록은 남는다.
#[test]
fn making_and_typing_go_back_together() {
    for x in FORMATS {
        for which in KINDS {
            let what = format!("hwpx={x} {which:?}");
            let o = plain(3, x);
            let mut e = open(&o);
            e.apply(&[insert(body(1, 0), "앞")], 0).expect("본문 글");
            let (walk, first) = (walks(&e), save(&mut e));

            let r = e.apply(&[make(1, which)], 100).expect(&what);
            let want = if which == Header { CaretZone::Header } else { CaretZone::Footer };
            assert_eq!((r.caret.zone, r.caret.pos.offset), (Some(want), 0), "{what}");
            assert_eq!(r.caret.rect.expect("네모").page, 1, "{what}: 보던 쪽");
            assert!(!r.keep_caret, "{what}");
            let at = r.caret.pos;
            for t in ["ㅎ", "하", "한"] {
                e.compose(&at, t).expect(&what);
            }
            let r = e.apply(&[insert(at.clone(), "한")], 50_000).expect(&what);
            let r = e.apply(&[insert(r.caret.pos, "글")], 100_000).expect(&what);
            assert_eq!(r.caret.pos.offset, 2, "{what}");
            assert_eq!(all(e.core_for_test(), which), [(0, 0, HeaderFooterApply::Both, "한글".into())], "{what}");
            assert!((0..3).all(|p| shows(&mut e, p, "한글")), "{what}: 모든 쪽");
            let saved = saved_like_screen(&mut e, &what);

            let r = undo(&mut e);
            assert_eq!((r.caret.zone, r.caret.pos.cell.len()), (None, 0), "{what}: 본문으로");
            assert_eq!(walks(&e), walk, "{what}: 함께 사라짐");
            assert!(save(&mut e) == first, "{what}: 앞 기록만 남은 저장본");
            undo(&mut e);
            assert!(save(&mut e) == o, "{what}: 받은 파일");
            assert!(e.undo(0).expect("되돌리기").is_none(), "{what}");

            redo(&mut e);
            let r = redo(&mut e);
            assert_eq!((r.caret.pos.offset, r.caret.zone), (2, Some(want)), "{what}: 다시 하기");
            assert!(save(&mut e) == saved, "{what}: 다시 한 저장본");
            undo(&mut e);
            assert!(save(&mut e) == first, "{what}: 다시 되돌리기");
        }
    }
}

/// 묶음 규칙은 만든 것에 바로 이어 친 글에만 더했다.
#[test]
fn only_text_typed_on_joins_the_making() {
    let start = |e: &mut DocEngine| e.apply(&[make(0, Header)], 0).expect("만들기").caret.pos;
    // 떨어진 자리(본문, 앞으로 돌아가 친 글)와 글이 아닌 명령은 따로다.
    let mut e = open(&plain(1, false));
    let at = start(&mut e);
    e.apply(&[insert(at.clone(), "가나")], 0).expect("이어 친 글");
    e.apply(&[insert(at.clone(), "다")], 0).expect("앞에 친 글");
    undo(&mut e);
    assert_eq!(all(e.core_for_test(), Header)[0].3, "가나");
    undo(&mut e);
    assert!(all(e.core_for_test(), Header).is_empty());

    for (what, cmd) in [
        ("본문", insert(body(1, 0), "가")),
        ("나누기", EditCmd::SplitParagraph { at: at.clone() }),
        ("필드", EditCmd::InsertZoneField { at: at.clone(), kind: ZoneField::Page }),
    ] {
        let mut e = open(&plain(1, false));
        start(&mut e);
        e.apply(&[cmd], 0).expect(what);
        undo(&mut e);
        assert_eq!(all(e.core_for_test(), Header).len(), 1, "{what}: 만든 것은 남음");
        undo(&mut e);
        assert!(all(e.core_for_test(), Header).is_empty(), "{what}");
    }
    // 되돌리기 뒤에 친 글은 앞 묶음에 붙지 않는다(원래 규칙).
    let mut e = open(&plain(1, false));
    start(&mut e);
    e.apply(&[insert(body(1, 0), "가")], 0).expect("본문");
    undo(&mut e);
    e.apply(&[insert(at, "나")], 0).expect("되돌린 뒤");
    undo(&mut e);
    assert_eq!(all(e.core_for_test(), Header).len(), 1);
}

/// 만들기만 하고 되돌리면(조합하다 그만둔 것까지) 저장본이 받은 파일과 바이트까지 같다.
#[test]
fn making_alone_leaves_no_trace_when_undone() {
    for x in FORMATS {
        for which in KINDS {
            let what = format!("hwpx={x} {which:?}");
            let o = plain(2, x);
            let mut e = open(&o);
            let first = laid(&mut open(&o));
            let at = e.apply(&[make(0, which)], 0).expect(&what).caret.pos;
            for t in ["ㄱ", "가", ""] {
                e.compose(&at, t).expect(&what);
            }
            assert_eq!(all(e.core_for_test(), which)[0].3, "", "{what}: 조합을 그만둠");
            assert_eq!(e.snapshot_ids_for_test().len(), 1, "{what}");
            undo(&mut e);
            assert_eq!(walks(&e), walks(&open(&o)), "{what}");
            same_screen(&laid(&mut e), &first, &what);
            assert!(save(&mut e) == o, "{what}");
        }
    }
}

/// 첫 문단을 지켜야 하면 첫 쪽의 다른 열린 문단에 놓고, 첫 쪽부터 보인다. 놓을 곳이 없으면 고치기 전에 알린다.
#[test]
fn a_locked_first_paragraph_sends_it_to_the_next_open_one() {
    for x in FORMATS {
        for which in KINDS {
            let what = format!("hwpx={x} {which:?}");
            let o = lock_paras(plain(2, x), x, |i| i < 3);
            let mut e = open(&o);
            assert!(zone(&mut e, 0, which).can_make, "{what}: 놓을 곳이 있다");
            let at = e.apply(&[make(1, which)], 0).expect(&what).caret.pos;
            e.apply(&[insert(at, "가운데글")], 0).expect(&what);
            assert_eq!(all(e.core_for_test(), which), [(0, 3, HeaderFooterApply::Both, "가운데글".into())], "{what}");
            assert!((0..2).all(|p| shows(&mut e, p, "가운데글")), "{what}: 첫 쪽부터");
            let saved = saved_like_screen(&mut e, &what);
            undo(&mut e);
            assert!(save(&mut e) == o, "{what}");
            redo(&mut e);
            assert!(save(&mut e) == saved, "{what}: 같은 문단에 다시");
        }
        let o = lock_paras(plain(2, x), x, |i| i < 10);
        let mut e = open(&o);
        let z = zone(&mut e, 0, Header);
        assert_eq!((z.exists, z.can_make, z.can_arrange), (false, false, false), "hwpx={x}: 미리 알린다");
        assert_eq!(code(e.apply(&[make(0, Header)], 0)), ErrorCode::PartLocked, "hwpx={x}");
        assert_untouched(&mut e, &o, &format!("hwpx={x} 놓을 곳 없음"));
    }
}

/// 표 칸에 엔진이 만든 줄이 든 문단은(줄 배치 없이 저장된 hwp가 그렇다) 통째로 다시 적으면 저장본의 쪽 수가 달라질 수 있다. 바꾼
/// 뒤 저장본과 견줘 보고, 다르거나 견줄 수 없으면 되돌리고 거절한다.
#[test]
fn a_table_with_made_lines_is_compared_before_it_is_allowed() {
    let mut table = 0;
    let o = made(&plain(1, false), false, |d| {
        d.create_table_native(0, 1, 0, 2, 2).expect("표");
        let is = |p: &Paragraph| p.controls.iter().any(|c| matches!(c, Control::Table(_)));
        table = d.document().sections[0].paragraphs.iter().position(is).expect("표 문단");
        d.insert_text_in_cell_native(0, table, 0, 0, 0, 0, "칸 글").expect("칸 글");
        // 줄 배치 없이 저장된 문서: 열 때 엔진이 줄을 만든다.
        for p in &mut d.document_mut().sections[0].paragraphs {
            p.line_segs.clear();
            for c in &mut p.controls {
                let Control::Table(t) = c else { continue };
                t.cells.iter_mut().flat_map(|c| &mut c.paragraphs).for_each(|p| p.line_segs.clear());
            }
        }
    });
    let o = lock_paras(o, false, |i| i < table);
    let start = |e: &mut DocEngine| {
        let at = e.apply(&[make(0, Header)], 0).expect("쪽 수가 같으면 된다").caret.pos;
        assert_eq!(at.para as usize, table);
        e.apply(&[insert(at, "윗글")], 0).expect("글").caret.pos
    };
    let mut e = open(&o);
    start(&mut e);
    saved_like_screen(&mut e, "표 문단");
    for (n, op) in ["만들기", "지우기", "홀짝", "감추기"].into_iter().enumerate() {
        let mut e = open(&o);
        let at = start(&mut e);
        let kept = save(&mut e);
        let cmd = [make(0, Footer), EditCmd::DropZone { at: at.clone() }, EditCmd::SplitOddEven { at, on: true }, hide(Header, true)][n].clone();
        let (rev, copies) = (e.revision(), e.snapshot_ids_for_test().len());
        e.force_other_pages_for_test(if n % 2 == 0 { Ok(false) } else { Err(EngineError::edit_failed("시험")) });
        assert_eq!(code(e.apply(&[cmd], 0)), ErrorCode::PartLocked, "{op}");
        assert_eq!((e.revision(), e.snapshot_ids_for_test().len()), (rev, copies), "{op}");
        assert!(save(&mut e) == kept, "{op}: 그대로");
        undo(&mut e);
        assert!(save(&mut e) == o, "{op}: 되돌림");
    }
    // 견줌은 이런 문단에서만 한다.
    let mut e = open(&plain(1, false));
    e.force_other_pages_for_test(Ok(false));
    e.apply(&[make(0, Header)], 0).expect("보통 문서");
}

/// 만들어도 그 쪽에 보이지 않으면 되돌리고 오류로 답한다.
#[test]
fn one_that_would_not_show_is_taken_back() {
    for x in FORMATS {
        let by_code = hiding(&plain(2, x), x, PageHide { hide_header: true, ..PageHide::default() });
        let by_section = made(&plain(2, x), x, |d| {
            let sec = &mut d.document_mut().sections[0];
            sec.section_def.hide_header = true;
            sec.section_def.flags |= 1;
            for c in &mut sec.paragraphs[0].controls {
                if let Control::SectionDef(s) = c {
                    s.hide_header = true;
                    s.flags |= 1;
                }
            }
        });
        for (how, o) in [("감추기", by_code), ("구역 정의", by_section)] {
            let what = format!("hwpx={x} {how}");
            let mut e = open(&o);
            let z = zone(&mut e, 0, Header);
            assert_eq!((z.exists, z.can_make), (false, false), "{what}");
            assert_eq!(code(e.apply(&[make(0, Header)], 0)), ErrorCode::ZoneUnsupported, "{what}");
            assert_untouched(&mut e, &o, &what);
            // 감추지 않은 쪽에서는 된다.
            let mut e = open(&o);
            assert!(zone(&mut e, 1, Header).can_make && zone(&mut e, 0, Footer).can_make, "{what}");
            let at = e.apply(&[make(1, Header)], 0).expect(&what).caret.pos;
            e.apply(&[insert(at, "둘째쪽")], 0).expect(&what);
            assert_eq!([0, 1].map(|p| shows(&mut e, p, "둘째쪽")), [false, true], "{what}");
            saved_like_screen(&mut e, &what);
        }
    }
}

/// 있는 것(감춘 것, 앞 구역에서 이어받은 것)이 있으면 만들지 않는다. 명령은 혼자 온다. 실패는 흔적을 남기지 않는다.
#[test]
fn an_existing_one_a_mixed_batch_and_a_failure_change_nothing() {
    for x in FORMATS {
        let o = with(&fixture(EditFixture::TwoSections, x), x, Header, &[(0, "앞 구역")]);
        let mut e = open(&o);
        for page in 0..2 {
            let z = zone(&mut e, page, Header);
            assert_eq!((z.exists, z.inherited, z.can_make), (true, page == 1, false), "hwpx={x} {page}");
            assert_eq!(code(e.apply(&[make(page, Header)], 0)), ErrorCode::BadArgs, "hwpx={x} {page}");
        }
        assert_eq!(code(e.apply(&[make(9, Footer)], 0)), ErrorCode::PageOutOfRange, "hwpx={x}");
        let at = enter(&mut e, 0, Header);
        for cmd in [
            make(0, Footer),
            EditCmd::DropZone { at: at.clone() },
            EditCmd::SplitOddEven { at: at.clone(), on: true },
            hide(Header, true),
        ] {
            let what = format!("hwpx={x} {cmd:?}");
            assert_eq!(code(e.apply(&[cmd.clone(), insert(body(0, 0), "가")], 0)), ErrorCode::BadArgs, "{what}");
            assert_eq!(code(e.apply(&[insert(body(0, 0), "가"), cmd.clone()], 0)), ErrorCode::BadArgs, "{what}");
            e.fail_after_for_test(0);
            assert_eq!(code(e.apply(&[cmd], 0)), ErrorCode::EditFailed, "{what}");
            assert_untouched(&mut e, &o, &what);
        }
        // 이어받은 구역의 것이 아니라 뒤 구역의 첫 꼬리말은 그 구역에 놓인다.
        let at = e.apply(&[make(1, Footer)], 0).expect("꼬리말").caret.pos;
        assert_eq!(at.section, 1, "hwpx={x}");
        e.apply(&[insert(at, "뒤구역")], 0).expect("글");
        assert_eq!([0, 1].map(|p| shows(&mut e, p, "뒤구역")), [false, true], "hwpx={x}");
        saved_like_screen(&mut e, &format!("hwpx={x} 뒤 구역"));
        undo(&mut e);
        assert!(save(&mut e) == o, "hwpx={x}");
    }
}

/// 한쪽(홀수)에만 있는 구역의 빈 쪽(짝수)에 만들면 그 쪽용이다.
#[test]
fn an_empty_parity_gets_its_own_kind() {
    for x in FORMATS {
        for (there, page, want) in [(2, 1, HeaderFooterApply::Even), (1, 0, HeaderFooterApply::Odd)] {
            let what = format!("hwpx={x} {want:?}");
            let o = with(&plain(3, x), x, Header, &[(there, "먼저")]);
            let mut e = open(&o);
            let z = zone(&mut e, page, Header);
            assert_eq!((z.exists, z.can_make, z.odd_even), (false, true, true), "{what}");
            let at = e.apply(&[make(page, Header)], 0).expect(&what).caret.pos;
            e.apply(&[insert(at, "나중")], 0).expect(&what);
            assert_eq!(all(e.core_for_test(), Header).iter().filter(|h| h.2 == want).count(), 1, "{what}");
            for p in 0..3 {
                let new = p % 2 == page % 2;
                assert_eq!((shows(&mut e, p, "나중"), shows(&mut e, p, "먼저")), (new, !new), "{what} {p}쪽");
            }
            saved_like_screen(&mut e, &what);
            undo(&mut e);
            assert!(save(&mut e) == o, "{what}");
        }
    }
}

// ---- 지우기 ----

/// 만들고 지우거나 원래 있던 것을 지우면 저장본에 빈 머리말이 남지 않는다. 표가 든 것도 통째로 지운다.
#[test]
fn dropping_leaves_no_empty_one() {
    for x in FORMATS {
        // 만들고, 쓰고, 지운다: 컨트롤이 남지 않아 받은 파일과 같다.
        let o = plain(2, x);
        let mut e = open(&o);
        let at = e.apply(&[make(0, Header)], 0).expect("만들기").caret.pos;
        let at = e.apply(&[insert(at, "가")], 0).expect("글").caret.pos;
        let r = e.apply(&[EditCmd::DropZone { at }], 0).expect("지우기");
        assert_eq!((r.caret.zone, r.caret.pos.cell.len()), (None, 0), "hwpx={x}: 본문으로");
        assert!(all(e.core_for_test(), Header).is_empty(), "hwpx={x}");
        assert!(save(&mut e) == o, "hwpx={x}: 받은 파일");
        undo(&mut e);
        assert_eq!(all(e.core_for_test(), Header)[0].3, "가", "hwpx={x}");

        let o = zone_fixture(x);
        for which in KINDS {
            let what = format!("hwpx={x} {which:?}");
            let mut e = open(&o);
            let other = if which == Header { Footer } else { Header };
            let kept = all(e.core_for_test(), other);
            let first = laid(&mut open(&o));
            let at = enter(&mut e, 0, which);
            assert!(zone(&mut e, 0, which).can_arrange, "{what}");
            e.apply(&[EditCmd::DropZone { at }], 0).expect(&what);
            let saved = saved_like_screen(&mut e, &what);
            let again = open(&saved);
            assert_eq!((all(again.core_for_test(), which).len(), all(again.core_for_test(), other)), (0, kept), "{what}");
            undo(&mut e);
            same_screen(&laid(&mut e), &first, &format!("{what}: 되돌린 화면"));
            assert!(save(&mut e) == o, "{what}");
            redo(&mut e);
            assert!(save(&mut e) == saved, "{what}: 다시 하기");
        }
    }
}

/// 가리킨 하나만 지운다(같은 종류의 뒤엣것도 된다). 머리말이 아닌 자리는 없는 자리다.
#[test]
fn only_the_pointed_one_is_dropped() {
    for x in FORMATS {
        let o = made(&with(&plain(2, x), x, Header, &[(0, "첫째")]), x, |d| {
            // 같은 이름의 둘째를 셋째 문단에 놓는다.
            let copy = d.document().sections[0].paragraphs[0].controls.iter().find(|c| matches!(c, Control::Header(_))).cloned();
            let json: serde_json::Value = serde_json::from_str(&d.insert_new_number_native(0, 2, 0, 1).unwrap()).unwrap();
            let at = json["controlIdx"].as_u64().unwrap() as usize;
            d.document_mut().sections[0].paragraphs[2].controls[at] = copy.expect("머리말");
        });
        for para in [0, 2] {
            let mut e = open(&o);
            let control = e.core_for_test().document().sections[0].paragraphs[para as usize]
                .controls
                .iter()
                .position(|c| matches!(c, Control::Header(_)))
                .expect("머리말") as u32;
            let at = TextPos { section: 0, para, offset: 0, cell: vec![CellStep { control, cell: 0, para: 0 }] };
            e.apply(&[EditCmd::DropZone { at }], 0).expect("지우기");
            let left: Vec<usize> = all(e.core_for_test(), Header).iter().map(|h| h.1).collect();
            assert_eq!(left, [2 - para as usize], "hwpx={x}");
            saved_like_screen(&mut e, &format!("hwpx={x} {para}"));
        }
        let mut e = open(&o);
        for cmd in [
            EditCmd::DropZone { at: body(0, 0) },
            EditCmd::SplitOddEven { at: body(0, 0), on: true },
            EditCmd::InsertZoneField { at: body(0, 0), kind: ZoneField::Page },
        ] {
            assert_eq!(code(e.apply(&[cmd], 0)), ErrorCode::BadPosition, "hwpx={x}");
        }
        assert_untouched(&mut e, &o, &format!("hwpx={x}"));
    }
}

// ---- 홀짝 ----

/// 켜면 같은 글의 홀수용·짝수용이 되고, 짝수용만 고칠 수 있고, 끄면 가리킨 것이 양쪽용으로 남는다.
#[test]
fn odd_and_even_are_split_and_joined() {
    for x in FORMATS {
        for which in KINDS {
            let what = format!("hwpx={x} {which:?}");
            let o = with(&plain(3, x), x, which, &[(0, "같은글")]);
            let mut e = open(&o);
            assert!(!zone(&mut e, 1, which).odd_even, "{what}");
            let at = enter(&mut e, 1, which);
            let at = e.apply(&[EditCmd::SplitOddEven { at, on: true }], 0).expect(&what).caret.pos;
            let mut now = all(e.core_for_test(), which);
            now.sort_by_key(|h| h.2 == HeaderFooterApply::Odd);
            assert_eq!(
                now,
                [(0, 0, HeaderFooterApply::Even, "같은글".into()), (0, 0, HeaderFooterApply::Odd, "같은글".into())],
                "{what}"
            );
            let split = saved_like_screen(&mut e, &what);
            assert_eq!(creation_ids(open(&split).core_for_test(), which), 2, "{what}: 서로 다른 번호");
            // 답의 커서는 보던 쪽(둘째 쪽)의 것이다.
            assert_eq!(enter(&mut e, 1, which), at, "{what}");
            assert!(zone(&mut e, 1, which).odd_even && zone(&mut e, 0, which).odd_even, "{what}");
            // 이미 나뉘었으면 할 일이 없다.
            let rev = e.revision();
            e.apply(&[EditCmd::SplitOddEven { at: at.clone(), on: true }], 0).expect(&what);
            assert_eq!(e.revision(), rev, "{what}: 할 일 없음");

            e.apply(&[insert(at.clone(), "짝수만")], 0).expect(&what);
            assert_eq!([0, 1, 2].map(|p| shows(&mut e, p, "짝수만")), [false, true, false], "{what}");
            assert!((0..3).all(|p| shows(&mut e, p, "같은글")), "{what}");
            let edited = saved_like_screen(&mut e, &what);

            // 저장본을 다시 열어 짝수용에서 끈다.
            let mut again = open(&edited);
            let at = enter(&mut again, 1, which);
            again.apply(&[EditCmd::SplitOddEven { at, on: false }], 0).expect(&what);
            assert_eq!(all(again.core_for_test(), which), [(0, 0, HeaderFooterApply::Both, "짝수만같은글".into())], "{what}");
            assert!((0..3).all(|p| shows(&mut again, p, "짝수만같은글")), "{what}");
            saved_like_screen(&mut again, &what);
            undo(&mut again);
            assert!(save(&mut again) == edited, "{what}: 끄기 되돌리기");

            undo(&mut e);
            assert!(save(&mut e) == split, "{what}: 글만 되돌림");
            undo(&mut e);
            assert!(save(&mut e) == o, "{what}: 켜기 되돌리기");
            redo(&mut e);
            assert!(save(&mut e) == split, "{what}: 다시 하기");
        }
    }
}

/// 컨트롤마다의 만든 번호(hwpx는 `id`)가 몇 가지인가.
fn creation_ids(core: &DocumentCore, which: MarginKind) -> usize {
    let raw = |c: &Control| match (c, which) {
        (Control::Header(h), Header) => Some(h.raw_ctrl_extra.clone()),
        (Control::Footer(f), Footer) => Some(f.raw_ctrl_extra.clone()),
        _ => None,
    };
    let paras = core.document().sections.iter().flat_map(|s| &s.paragraphs);
    paras.flat_map(|p| &p.controls).filter_map(raw).collect::<std::collections::BTreeSet<_>>().len()
}

/// 표나 그림이 든 것은 복사하지 않는다. 셋 이상으로 얽힌 것도 건드리지 않는다.
#[test]
fn ones_with_objects_are_not_copied() {
    for x in FORMATS {
        let o = zone_fixture(x);
        let mut e = open(&o);
        let at = enter(&mut e, 0, Header);
        assert_eq!(code(e.apply(&[EditCmd::SplitOddEven { at, on: true }], 0)), ErrorCode::ZoneUnsupported, "hwpx={x}: 표");
        assert_untouched(&mut e, &o, &format!("hwpx={x} 표"));
        // 표가 없는 꼬리말은 된다.
        let at = enter(&mut e, 0, Footer);
        e.apply(&[EditCmd::SplitOddEven { at, on: true }], 0).expect("꼬리말");
        saved_like_screen(&mut e, &format!("hwpx={x} 꼬리말"));

        let o = made(&picture_fixture(x), x, |d| {
            let with_picture = d.document().sections[0].paragraphs.iter().find(|p| p.controls.iter().any(|c| matches!(c, Control::Picture(_)))).cloned();
            d.create_header_footer_native(0, true, 0).expect("머리말");
            for c in &mut d.document_mut().sections[0].paragraphs[0].controls {
                if let Control::Header(h) = c {
                    h.paragraphs.push(with_picture.clone().expect("그림 문단"));
                }
            }
        });
        let mut e = open(&o);
        let at = enter(&mut e, 0, Header);
        assert_eq!(code(e.apply(&[EditCmd::SplitOddEven { at, on: true }], 0)), ErrorCode::ZoneUnsupported, "hwpx={x}: 그림");

        let o = with(&plain(2, x), x, Header, &[(0, "양쪽"), (1, "짝수"), (2, "홀수")]);
        let mut e = open(&o);
        let at = enter(&mut e, 0, Header);
        assert_eq!(code(e.apply(&[EditCmd::SplitOddEven { at, on: false }], 0)), ErrorCode::ZoneUnsupported, "hwpx={x}: 셋");
        assert_untouched(&mut e, &o, &format!("hwpx={x} 셋"));
    }
}

// ---- 첫 쪽 감추기 ----

/// 감추기에서 머리말(꼬리말) 값만 바꾼다. 없으면 새로 놓고, 우리가 놓은 것을 끄면 컨트롤까지 사라진다.
#[test]
fn hiding_on_the_first_page_changes_only_its_own_value() {
    for x in FORMATS {
        let both = |o: &[u8]| with(&with(o, x, Header, &[(0, "윗글")]), x, Footer, &[(0, "아랫글")]);
        // 감추기가 없던 문서.
        let o = both(&plain(2, x));
        for (which, text, other, value) in [
            (Header, "윗글", "아랫글", [true, false, false, false, false, false]),
            (Footer, "아랫글", "윗글", [false, true, false, false, false, false]),
        ] {
            let what = format!("hwpx={x} {which:?}");
            let mut e = open(&o);
            assert_eq!(zone(&mut e, 0, which).first_hidden, FirstHidden::Off, "{what}");
            let at = enter(&mut e, 1, which);
            let r = e.apply(&[hide(which, true)], 0).expect(&what);
            assert_eq!(hides(e.core_for_test()), [value], "{what}");
            assert_eq!([0, 1].map(|p| shows(&mut e, p, text)), [false, true], "{what}");
            assert!(shows(&mut e, 0, other), "{what}: 다른 쪽은 그대로");
            let z = zone(&mut e, 0, which);
            assert_eq!((z.exists, z.hidden, z.first_hidden, z.can_arrange), (true, true, FirstHidden::On, true), "{what}");
            assert_eq!(r.caret.pos, enter(&mut e, 1, which), "{what}: 보던 머리말의 지금 자리");
            let saved = saved_like_screen(&mut e, &what);
            let rev = e.revision();
            e.apply(&[hide(which, true)], 0).expect(&what);
            assert_eq!(e.revision(), rev, "{what}: 할 일 없음");

            e.apply(&[hide(which, false)], 0).expect(&what);
            assert!(hides(e.core_for_test()).is_empty(), "{what}: 빈 감추기를 남기지 않음");
            assert!(save(&mut e) == o, "{what}: 받은 파일");
            undo(&mut e);
            assert!(save(&mut e) == saved, "{what}");
            assert_eq!(undo(&mut e).caret.pos, at, "{what}: 되돌린 자리");
            assert!(save(&mut e) == o, "{what}");
            redo(&mut e);
            assert!(save(&mut e) == saved, "{what}: 다시 하기");
        }
        // 다른 값이 켜진 감추기가 있던 문서: 그 네 값과 다른 쪽 값은 그대로다.
        let old = PageHide { hide_footer: true, hide_border: true, hide_page_num: true, ..PageHide::default() };
        let o = hiding(&both(&plain(2, x)), x, old);
        let mut e = open(&o);
        assert_eq!((zone(&mut e, 0, Header).first_hidden, zone(&mut e, 0, Footer).first_hidden), (FirstHidden::Off, FirstHidden::On));
        e.apply(&[hide(Header, true)], 0).expect("켜기");
        assert_eq!(hides(e.core_for_test()), [[true, true, false, true, false, true]], "hwpx={x}");
        e.apply(&[hide(Footer, false)], 0).expect("끄기");
        assert_eq!(hides(e.core_for_test()), [[true, false, false, true, false, true]], "hwpx={x}");
        let what = format!("hwpx={x} 있던 감추기");
        let again = open(&saved_like_screen(&mut e, &what));
        assert_eq!(hides(again.core_for_test()), [[true, false, false, true, false, true]], "{what}: 저장본");
        undo(&mut e);
        undo(&mut e);
        assert!(save(&mut e) == o, "{what}");
    }
}

/// 구역 정의가 감춘 것은 바꾸지 못한다고 답한다. 놓을 문단이 모두 잠겼으면 고치기 전에 거절한다.
#[test]
fn a_fixed_or_locked_first_page_is_refused() {
    for x in FORMATS {
        let o = made(&with(&plain(2, x), x, Header, &[(0, "윗글")]), x, |d| {
            let sec = &mut d.document_mut().sections[0];
            sec.section_def.hide_header = true;
            sec.section_def.flags |= 1;
            for c in &mut sec.paragraphs[0].controls {
                if let Control::SectionDef(s) = c {
                    s.hide_header = true;
                    s.flags |= 1;
                }
            }
        });
        let mut e = open(&o);
        assert_eq!(zone(&mut e, 1, Header).first_hidden, FirstHidden::Fixed, "hwpx={x}");
        for on in [true, false] {
            assert_eq!(code(e.apply(&[hide(Header, on)], 0)), ErrorCode::ZoneUnsupported, "hwpx={x} {on}");
        }
        assert_untouched(&mut e, &o, &format!("hwpx={x} 구역 정의"));

        let o = lock_paras(with(&plain(2, x), x, Header, &[(0, "윗글")]), x, |i| i < 10);
        let mut e = open(&o);
        let z = zone(&mut e, 0, Header);
        assert_eq!((z.exists, z.locked, z.can_arrange), (true, true, false), "hwpx={x}");
        let at = z.caret.expect("자리").pos;
        for cmd in [
            hide(Header, true),
            EditCmd::DropZone { at: at.clone() },
            EditCmd::SplitOddEven { at: at.clone(), on: true },
            EditCmd::InsertZoneField { at, kind: ZoneField::Page },
        ] {
            assert_eq!(code(e.apply(&[cmd], 0)), ErrorCode::PartLocked, "hwpx={x}");
        }
        assert_untouched(&mut e, &o, &format!("hwpx={x} 잠김"));
        assert_eq!(code(e.apply(&[EditCmd::HideOnFirst { section: 9, which: Header, on: true, para: None }], 0)), ErrorCode::BadPosition);
    }
}

// ---- 쪽 번호 필드 ----

fn numbers(e: &DocEngine, which: MarginKind) -> Vec<(AutoNumberType, u16)> {
    let paras = e.core_for_test().document().sections[0].paragraphs.iter().flat_map(|p| &p.controls);
    paras
        .filter_map(|c| inner(c, which))
        .flat_map(|(_, v)| v.iter().flat_map(|p| &p.controls))
        .filter_map(|c| match c {
            Control::AutoNumber(n) => Some((n.number_type, n.number)),
            _ => None,
        })
        .collect()
}

/// 쪽 번호와 전체 쪽수는 글자 하나로 들어가고, 쪽마다 제 값이 보이고, 저장본도 같다.
#[test]
fn page_numbers_go_in_as_one_letter() {
    for x in FORMATS {
        for which in KINDS {
            let what = format!("hwpx={x} {which:?}");
            let o = with(&plain(12, x), x, which, &[(0, "가-나")]);
            let mut e = open(&o);
            let at = |e: &mut DocEngine, offset| TextPos { offset, ..enter(e, 0, which) };
            let p = at(&mut e, 2);
            let r = e.apply(&[EditCmd::InsertZoneField { at: p, kind: ZoneField::Pages }], 0).expect(&what);
            assert_eq!(r.caret.pos.offset, 3, "{what}: 글자 하나");
            let p = at(&mut e, 1);
            e.apply(&[EditCmd::InsertZoneField { at: p, kind: ZoneField::Page }], 0).expect(&what);
            assert_eq!(numbers(&e, which).iter().map(|n| n.0).collect::<Vec<_>>(), [AutoNumberType::Page, AutoNumberType::TotalPage], "{what}");
            for (page, text) in [(0, "가1-12나"), (4, "가5-12나"), (11, "가12-12나")] {
                assert!(shows(&mut e, page, text), "{what} {page}쪽");
            }
            // 앞뒤로 글을 이어 넣을 수 있다.
            let p = at(&mut e, 2);
            e.apply(&[insert(p, "쪽")], 0).expect(&what);
            assert!(shows(&mut e, 4, "가5쪽-12나"), "{what}");
            let mut again = open(&saved_like_screen(&mut e, &what));
            assert!(shows(&mut again, 11, "가12쪽-12나"), "{what}: 저장본");
            assert_eq!(zone(&mut again, 4, which).caret.expect("자리").pos.offset, 0, "{what}");
            for _ in 0..3 {
                undo(&mut e);
            }
            assert!(save(&mut e) == o, "{what}");
        }
    }
}

/// 빈 머리말에 번호만 넣어도 되고, 글 모양은 그 자리의 것을 따른다.
#[test]
fn a_page_number_alone_in_a_new_header() {
    for x in FORMATS {
        let o = plain(2, x);
        let mut e = open(&o);
        let at = e.apply(&[make(1, Footer)], 0).expect("만들기").caret.pos;
        e.apply(&[EditCmd::InsertZoneField { at, kind: ZoneField::Page }], 0).expect("쪽 번호");
        assert_eq!(numbers(&e, Footer).len(), 1, "hwpx={x}");
        saved_like_screen(&mut e, &format!("hwpx={x}"));
        undo(&mut e);
        undo(&mut e);
        assert!(save(&mut e) == o, "hwpx={x}");
    }
}

/// 안쪽만 열린 첫 문단의 머리말: 쪽 번호와 글은 들어가 저장되고, 통째로 바꾸는 일은 고치기 전에 거절한다. 감추기는 다른 열린
/// 문단에 놓인다. 원본에 번호가 있던 문서는 `tests/section_head.rs`가 본다.
#[test]
fn an_inner_open_paragraph_takes_fields_only() {
    for (x, d) in [(true, HeadDiff::GridAttr), (true, HeadDiff::TableHead), (false, HeadDiff::SecdHead), (false, HeadDiff::TableHead)] {
        let what = format!("hwpx={x} {d:?}");
        let o = head_fixture(x, d);
        let mut e = open(&o);
        let z = zone(&mut e, 0, Header);
        assert_eq!((z.locked, z.can_arrange), (false, false), "{what}");
        let at = z.caret.expect("자리").pos;
        for cmd in [EditCmd::DropZone { at: at.clone() }, EditCmd::SplitOddEven { at: at.clone(), on: true }] {
            assert_eq!(code(e.apply(&[cmd], 0)), ErrorCode::PartLocked, "{what}");
        }
        assert_untouched(&mut e, &o, &what);
        for kind in [ZoneField::Page, ZoneField::Page, ZoneField::Pages] {
            e.apply(&[EditCmd::InsertZoneField { at: at.clone(), kind }], 0).expect(&what);
        }
        let mut values = numbers(&e, Header);
        assert_eq!(values.len(), 3, "{what}");
        values.sort_by_key(|n| n.1);
        values.dedup_by_key(|n| n.1);
        assert_eq!(values.len(), 3, "{what}: 저마다 다른 값");
        saved_like_screen(&mut e, &what);
        for _ in 0..3 {
            undo(&mut e);
        }
        assert!(save(&mut e) == o, "{what}");
    }
}

// ---- 저장본을 다시 연 화면(10절) ----

/// 고친 화면 그대로와 저장본을 막 연 화면이 같은지 본다(`saved_like_screen`은 둘 다 다시 조판해 견준다).
fn opens_as_shown(e: &mut DocEngine, what: &str) -> Vec<u8> {
    let out = saved_like_screen(e, what);
    same_screen(&screen(&mut open(&out)), &screen(e), &format!("{what}: 막 연 저장본"));
    out
}

/// 다른 프로그램이 쓴 hwpx처럼 만든다. rhwp가 hwp에서 옮긴 hwpx에는 표지가 있어, 줄 배치 없는 문단을 열 때 새로 재지 않는다.
fn foreign(d: &mut DocumentCore) {
    d.document_mut().hwpx_aux_entries.retain(|(path, _)| path != rhwp::model::document::HWP5_ORIGIN_HWPX_MARKER_PATH);
}

/// 문단 0에 글자처럼 놓인 그림과 글 옆에 놓인 도형이 있고 그 문단에만 줄 배치가 없는 두 쪽 문서. rhwp는 열 때 도형을 비켜 가는
/// 줄을 새로 만든다.
fn beside_a_shape() -> Vec<u8> {
    let png = bitgeul_core::testkit::png_bytes(80, 60);
    made(&plain(2, true), true, |d| {
        d.insert_text_native(0, 0, 0, &"도형 옆으로 흐르는 글이다. ".repeat(12)).expect("글");
        d.insert_picture_native(0, 0, 0, &[], &png, 12_000, 9000, 80, 60, "png", "", None, None).expect("그림");
        let at = d.document().sections[0].paragraphs[0].controls.iter().position(|c| matches!(c, Control::Picture(_))).expect("그림");
        d.set_picture_properties_native(0, 0, at, r#"{"treatAsChar":true}"#).expect("글자처럼");
        d.create_shape_control_native(0, 0, 0, 12_000, 9000, 0, 0, false, "Square", "rectangle", false, false, &[]).expect("도형");
        let paras = &mut d.document_mut().sections[0].paragraphs;
        for c in &mut paras[0].controls {
            if let Control::Shape(s) = c {
                let c = s.common_mut();
                (c.vert_rel_to, c.horz_rel_to) = (rhwp::model::shape::VertRelTo::Para, rhwp::model::shape::HorzRelTo::Para);
            }
        }
        paras[0].line_segs.clear();
        // "스스로 잰 줄"이라는 표지가 있는 줄은 내보내기가 뺀다.
        paras[1..].iter_mut().flat_map(|p| &mut p.line_segs).for_each(|l| l.tag &= !(1 << 31));
    })
}

/// 줄 배치 없이 저장된 문단은 다시 열 때 줄을 새로 잰다. 도형이 있는 그런 문단에 머리말을 끼우면 재는 규칙이 달라져 글이 도형을
/// 비켜 가지 않으므로, 줄 배치가 있는 다른 문단에 놓는다.
#[test]
fn one_goes_where_the_lines_are_kept() {
    let o = beside_a_shape();
    for which in KINDS {
        let mut e = open(&o);
        let at = e.apply(&[make(0, which)], 0).expect("만들기").caret.pos;
        assert_eq!(at.para, 1, "{which:?}: 줄 배치가 있는 문단");
        e.apply(&[insert(at, "가나")], 0).expect("글");
        assert!(shows(&mut e, 0, "가나"), "{which:?}: 첫 쪽에 보임");
        opens_as_shown(&mut e, &format!("{which:?}"));
        undo(&mut e);
        assert!(save(&mut e) == o, "{which:?}: 되돌림");
    }
}

/// 놓을 만한 문단이 그런 것뿐이고 저장본의 화면이 정말 달라지면 고치지 않는다.
#[test]
fn one_that_would_move_the_text_when_reopened_is_refused() {
    let o = lock_paras(beside_a_shape(), true, |i| i > 0);
    for which in KINDS {
        let mut e = open(&o);
        assert_eq!(code(e.apply(&[make(0, which)], 0)), ErrorCode::PartLocked, "{which:?}");
        assert_untouched(&mut e, &o, &format!("{which:?}"));
    }
    // 줄 배치가 없어도 화면이 그대로인 문서는 된다.
    let o = made(&plain(2, true), true, |d| {
        foreign(d);
        d.document_mut().sections[0].paragraphs.iter_mut().for_each(|p| p.line_segs.clear());
    });
    let mut e = open(&o);
    e.apply(&[make(0, Header)], 0).expect("만들기");
    opens_as_shown(&mut e, "줄 배치 없는 문서");
}

/// 꼬리말 여백이 다른 구역이 꼬리말을 이어받아도 저장본의 글 높이가 화면과 같다.
#[test]
fn a_footer_sits_the_same_in_a_section_with_another_margin() {
    for x in FORMATS {
        for which in KINDS {
            let what = format!("hwpx={x} {which:?}");
            let o = made(&fixture(EditFixture::TwoSections, x), x, |d| {
                foreign(d);
                let s = &mut d.document_mut().sections[1];
                (s.section_def.page_def.margin_footer, s.section_def.page_def.margin_header) = (1400, 1400);
                for c in s.paragraphs.iter_mut().flat_map(|p| &mut p.controls) {
                    if let Control::SectionDef(d) = c {
                        (d.page_def.margin_footer, d.page_def.margin_header) = (1400, 1400);
                    }
                }
            });
            let mut e = open(&o);
            let last = e.page_count() - 1;
            let at = e.apply(&[make(0, which)], 0).expect(&what).caret.pos;
            e.apply(&[insert(at, "이어받음")], 0).expect(&what);
            assert!(shows(&mut e, last, "이어받음"), "{what}: 뒤 구역");
            opens_as_shown(&mut e, &what);
        }
    }
}

/// 문서에 없는 글자 모양을 가리키는 스타일은 쓰지 않는다. 쓰면 저장이 막힌다.
#[test]
fn a_style_with_a_missing_shape_is_not_used() {
    for x in FORMATS {
        for name in ["머리말", "바탕글"] {
            let o = made(&plain(1, x), x, |d| {
                let info = &mut d.document_mut().doc_info;
                (info.raw_stream, info.raw_stream_dirty) = (None, true);
                info.styles.truncate(1);
                (info.styles[0].local_name, info.styles[0].char_shape_id) = (name.into(), 9999);
            });
            let mut e = open(&o);
            assert_eq!(e.core_for_test().document().doc_info.styles[0].char_shape_id, 9999, "hwpx={x} {name}: 시험 문서");
            let at = e.apply(&[make(0, Header)], 0).expect("만들기").caret.pos;
            let (shapes, letters) = {
                let info = &e.core_for_test().document().doc_info;
                (info.para_shapes.len(), info.char_shapes.len())
            };
            let paras = zone_paras(&e, &at);
            assert!(paras.iter().all(|p| usize::from(p.para_shape_id) < shapes), "hwpx={x} {name}");
            assert!(paras.iter().flat_map(|p| &p.char_shapes).all(|c| (c.char_shape_id as usize) < letters), "hwpx={x} {name}");
            opens_as_shown(&mut e, &format!("hwpx={x} {name}"));
        }
    }
}

/// 자리가 가리키는 머리말·꼬리말의 문단들.
fn zone_paras(e: &DocEngine, at: &TextPos) -> Vec<Paragraph> {
    let c = &e.core_for_test().document().sections[at.section as usize].paragraphs[at.para as usize].controls;
    let c = &c[at.cell[0].control as usize];
    [Header, Footer].into_iter().find_map(|k| inner(c, k)).expect("머리말·꼬리말").1.to_vec()
}

/// 머리말의 글상자 안에 쪽 번호가 이미 있어도 새 쪽 번호는 다른 번호를 받아 저장된다(저장은 번호로 짝을 짓는다).
#[test]
fn a_number_inside_a_box_is_counted() {
    for x in FORMATS {
        let numbered = {
            let mut e = open(&with(&plain(1, x), x, Header, &[(0, "가")]));
            let at = enter(&mut e, 0, Header);
            e.apply(&[EditCmd::InsertZoneField { at: at.clone(), kind: ZoneField::Page }], 0).expect("쪽 번호");
            zone_paras(&e, &at).remove(0)
        };
        let o = made(&plain(2, x), x, |d| {
            d.create_header_footer_native(0, true, 0).expect("머리말");
            d.insert_text_in_header_footer_native(0, true, 0, 0, 0, "윗글").expect("글");
            d.create_shape_control_native(0, 1, 0, 9000, 3000, 0, 0, false, "InFrontOfText", "textbox", false, false, &[])
                .expect("글상자");
            let paras = &mut d.document_mut().sections[0].paragraphs;
            // 글상자가 든 문단을 통째로 머리말에 옮긴다.
            let i = paras.iter().position(|p| p.controls.iter().any(|c| matches!(c, Control::Shape(_)))).expect("글상자 문단");
            let mut boxed = paras[i].clone();
            for c in &mut boxed.controls {
                if let Control::Shape(s) = c {
                    let text = s.drawing_mut().and_then(|d| d.text_box.as_mut()).expect("글상자 글");
                    text.paragraphs = vec![numbered.clone()];
                }
            }
            paras[i].controls.clear();
            let fresh = paras[i + 1].clone();
            paras[i] = fresh;
            for c in &mut paras[0].controls {
                if let Control::Header(h) = c {
                    h.paragraphs.push(boxed.clone());
                }
            }
        });
        let mut e = open(&o);
        let at = enter(&mut e, 0, Header);
        e.apply(&[EditCmd::InsertZoneField { at, kind: ZoneField::Page }], 0).expect("쪽 번호");
        assert_eq!(numbers(&e, Header).iter().map(|n| n.1).collect::<Vec<_>>(), [2], "hwpx={x}: 글상자 안의 1을 피한다");
        saved_like_screen(&mut e, &format!("hwpx={x}"));
    }
}

/// hwp에서 머리말을 지우면 그 안의 그림이 혼자 쓰던 묶음도 사라져 뒤 그림의 번호가 당겨진다. 뒤 그림이 잠긴 문단에 있으면 그 문단은
/// 받은 바이트 그대로여야 하므로 고치기 전에 거절한다.
#[test]
fn dropping_one_with_a_picture_keeps_locked_pictures() {
    let o = |locked: bool| {
        let o = made(&object_fixture(ObjectKind::Picture), false, |d| {
            d.create_header_footer_native(0, true, 0).expect("머리말");
            let paras = &mut d.document_mut().sections[0].paragraphs;
            // 묶음 1을 쓰는 그림을 문단 1에서 머리말로 옮긴다. 뒤의 그림들은 묶음 2부터다.
            let with_picture = paras[1].clone();
            paras[1] = paras.last().expect("문단").clone();
            for c in &mut paras[0].controls {
                if let Control::Header(h) = c {
                    h.paragraphs.push(with_picture.clone());
                }
            }
        });
        if locked { lock_paras(o, false, |i| i == 3) } else { o }
    };
    let file = o(true);
    let mut e = open(&file);
    let at = enter(&mut e, 0, Header);
    assert_eq!(code(e.apply(&[EditCmd::DropZone { at }], 0)), ErrorCode::PartLocked);
    assert_untouched(&mut e, &file, "잠긴 그림");
    // 잠긴 그림이 없으면 된다.
    let mut e = open(&o(false));
    let at = enter(&mut e, 0, Header);
    e.apply(&[EditCmd::DropZone { at }], 0).expect("열린 그림");
    saved_like_screen(&mut e, "열린 그림");
}

/// rhwp는 고친 hwp의 본문을 다른 규칙으로 놓는데(`session_edited`) 저장본을 다시 열면 그 규칙이 아니다. 머리말을 고친 화면은
/// 저장본의 규칙으로 짠다.
#[test]
fn the_body_keeps_the_place_it_has_in_the_file() {
    let o = with(&plain(2, false), false, Footer, &[(0, "아랫글")]);
    let edited = |e: &DocEngine| e.core_for_test().document().layout_profile().session_edited();
    let mut e = open(&o);
    let at = enter(&mut e, 0, Footer);
    for (what, cmd) in [
        ("만들기", make(0, Header)),
        ("감추기", hide(Footer, true)),
        ("글", insert(at.clone(), "가")),
        ("쪽 번호", EditCmd::InsertZoneField { at: at.clone(), kind: ZoneField::Page }),
        ("지우기", EditCmd::DropZone { at }),
    ] {
        let mut e = open(&o);
        // 만들기는 꼬리말 앞에 놓이지 않으므로 자리가 그대로다.
        e.apply(&[cmd], 0).expect(what);
        assert!(!edited(&e), "{what}");
        opens_as_shown(&mut e, what);
        undo(&mut e);
        assert!(save(&mut e) == o, "{what}: 되돌림");
        redo(&mut e);
        assert!(!edited(&e), "{what}: 다시 하기");
        opens_as_shown(&mut e, what);
    }
}

// ---- 물음의 답 ----

#[test]
fn the_answer_tells_what_can_be_done() {
    for x in FORMATS {
        // 아무것도 없는 문서.
        let mut e = open(&plain(2, x));
        let z = zone(&mut e, 0, Header);
        assert_eq!(
            (z.exists, z.can_make, z.odd_even, z.first_hidden, z.can_arrange, z.locked),
            (false, true, false, FirstHidden::Off, false, false),
            "hwpx={x}"
        );
        // 있는 문서.
        let mut e = open(&with(&plain(2, x), x, Header, &[(2, "홀"), (1, "짝")]));
        let z = zone(&mut e, 1, Header);
        assert_eq!((z.exists, z.can_make, z.odd_even, z.can_arrange), (true, false, true, true), "hwpx={x}");
        assert_eq!(z.apply, Some(ApplyPages::Even), "hwpx={x}");
        assert!(!zone(&mut e, 1, Footer).odd_even, "hwpx={x}: 종류마다 따로");
    }
}
