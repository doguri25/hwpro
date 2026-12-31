//! 두 번째 바퀴 E1 뒤: 각주·글자처럼 놓인 개체가 있는 문단의 커서·누르기·선택·찾기·위아래 이동·조합.
//! `cargo test -p bitgeul-core --all-features --test caret_inline`
//!
//! 보이는 커서가 글이 들어가는 자리와 같은지 본다. 글자 네모는 커서 함수가 아니라 rhwp의 글자 배치
//! (`get_page_text_layout_native`)에서 얻는다. 본문과 표 칸, hwp와 hwpx에서 본다.
#![cfg(feature = "testkit")]

use std::collections::BTreeMap;
use std::sync::Mutex;

use bitgeul_core::engine::DocEngine;
use bitgeul_core::preserve::{merge, verify, verify_units, PreserveOptions};
use bitgeul_core::protocol::{
    Align, CaretRect, CellStep, EditCmd, FindRange, HeadSet, Motion, ParaProps, Placement, SelRect, TextPos,
};
use bitgeul_core::testkit::{edit_fixture, png_bytes, EditFixture};
use rhwp::model::control::Control;
use rhwp::model::paragraph::Paragraph;
use serde_json::Value;

/// 시험하는 자리: 본문(문단 1부터), 표 칸(문단 1의 표, 칸 1의 칸 문단 0부터).
#[derive(Debug, Clone, Copy, PartialEq)]
enum At {
    Body,
    Cell,
}

/// 문단에 붙이는 것.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Obj {
    Note,
    /// 글자처럼 놓인 그림(30×20px).
    Inline,
    /// 글자처럼 놓인 높은 그림(40×160px).
    Tall,
    /// 떠 있는 그림.
    Float,
}
use Obj::{Float, Inline, Note, Tall};

/// (글 위치, 붙일 것).
type Objs<'a> = &'a [(u32, Obj)];
/// 문단 하나: 글과 붙일 것.
type Para<'a> = (&'a str, Objs<'a>);

const PLACES: [(At, bool); 4] = [(At::Body, false), (At::Body, true), (At::Cell, false), (At::Cell, true)];
/// 오래 걸리는 시험은 본문·칸과 hwp·hwpx를 하나씩만 본다.
const PAIR: [(At, bool); 2] = [(At::Body, false), (At::Cell, true)];
/// 좌표를 0.1px로 어림한 글자 배치와 견줄 때의 너그러움.
const EPS: f32 = 0.25;

/// 개체 하나, 둘, 이웃한 둘, 문단 맨 앞·끝.
const CASES: [Para; 17] = [
    ("가나다라마바", &[(2, Note)]),
    ("가나다라마바", &[(2, Inline)]),
    ("가나다라마바", &[(2, Note), (4, Note)]),
    ("가나다라마바", &[(2, Inline), (4, Note)]),
    ("가나다라마바", &[(2, Note), (2, Note)]),
    ("가나다라마바", &[(2, Note), (2, Inline)]),
    ("가나다라마바", &[(0, Note)]),
    ("가나다라마바", &[(0, Inline)]),
    ("가나다라마바", &[(0, Note), (0, Inline), (3, Note)]),
    ("가나다라마바", &[(6, Note)]),
    ("가나다라마바", &[(6, Inline)]),
    ("가나다라마바", &[(0, Note), (6, Note), (6, Inline)]),
    ("가나다라마바", &[(2, Float), (2, Note)]),
    ("가나다라마바", &[(1, Note), (4, Float)]),
    ("가가가가", &[(0, Note), (2, Note)]),
    ("a 1, (b) 끝.", &[(0, Inline), (3, Note), (8, Note)]),
    ("가\t나다라", &[(2, Note), (3, Inline)]),
];

fn pos(place: At, para: u32, offset: u32) -> TextPos {
    match place {
        At::Body => TextPos { section: 0, para: 1 + para, offset, cell: vec![] },
        At::Cell => TextPos { section: 0, para: 1, offset, cell: vec![CellStep { control: 0, cell: 1, para }] },
    }
}

fn at(p: &TextPos, offset: u32) -> TextPos {
    TextPos { offset, ..p.clone() }
}

fn insert(at: TextPos, text: &str) -> EditCmd {
    EditCmd::InsertText { at, text: text.into() }
}

fn chars(s: &str) -> u32 {
    s.chars().count() as u32
}

fn paragraph<'a>(e: &'a DocEngine, p: &TextPos) -> &'a Paragraph {
    let mut paras = &e.core_for_test().document().sections[0].paragraphs;
    let mut i = p.para;
    for step in &p.cell {
        let Control::Table(t) = &paras[i as usize].controls[step.control as usize] else { panic!("표가 아님") };
        paras = &t.cells[step.cell as usize].paragraphs;
        i = step.para;
    }
    &paras[i as usize]
}

fn put_note(e: &mut DocEngine, p: &TextPos) {
    let path: Vec<_> = p.cell.iter().map(|c| (c.control as usize, c.cell as usize, c.para as usize)).collect();
    let (para, offset) = (p.para as usize, p.offset as usize);
    let core = e.core_mut_for_test();
    if path.is_empty() {
        core.insert_footnote_native(0, para, offset)
    } else {
        core.insert_footnote_by_path_native(0, para, &path, offset)
    }
    .expect("각주 넣기");
}

/// `paras`를 차례로 넣고 내보낸 문서를 다시 연 것. 본문은 앞뒤에 문단이 하나씩 더 있다. 같은 문서는 한 번만 만든다.
fn doc(place: At, hwpx: bool, paras: &[Para]) -> DocEngine {
    static MADE: Mutex<BTreeMap<String, Vec<u8>>> = Mutex::new(BTreeMap::new());
    let key = format!("{place:?} {hwpx} {paras:?}");
    let made = MADE.lock().unwrap().get(&key).cloned();
    let bytes = made.unwrap_or_else(|| {
        let bytes = make(place, hwpx, paras);
        MADE.lock().unwrap().insert(key, bytes.clone());
        bytes
    });
    open(&bytes)
}

fn make(place: At, hwpx: bool, paras: &[Para]) -> Vec<u8> {
    let kind = if place == At::Body { EditFixture::LongParagraph } else { EditFixture::Table };
    let mut e = DocEngine::open(&edit_fixture(kind)).expect("열기");
    let mut cmds = Vec::new();
    if place == At::Cell {
        cmds.push(EditCmd::DeleteRange { from: pos(place, 0, 0), to: pos(place, 0, 2) });
    }
    for (i, (text, _)) in paras.iter().enumerate() {
        if !text.is_empty() {
            cmds.push(insert(pos(place, i as u32, 0), text));
        }
        cmds.push(EditCmd::SplitParagraph { at: pos(place, i as u32, chars(text)) });
    }
    e.apply(&cmds, 0).expect("글 넣기");
    let small = e.put_picture(png_bytes(30, 20)).expect("그림").name;
    let tall = e.put_picture(png_bytes(40, 160)).expect("그림").name;
    for (i, (text, objs)) in paras.iter().enumerate() {
        for &(offset, obj) in *objs {
            let at = pos(place, i as u32, offset);
            let (name, placement) = match obj {
                // 둘러싸기 그림이 있는 문단에는 제품의 명령으로 넣는다. rhwp의 함수로 바로 넣으면 줄이 전폭이 되어 글이 그림에 깔린다.
                Note if place == At::Body && objs.iter().any(|(_, o)| *o == Float) => {
                    e.apply(&[EditCmd::MakeNote { at, after: None }], 0).expect("각주 넣기");
                    continue;
                }
                Note => {
                    put_note(&mut e, &at);
                    continue;
                }
                Inline => (&small, Placement::Inline),
                Tall => (&tall, Placement::Inline),
                Float => (&small, Placement::Wrap),
            };
            let cmd = EditCmd::InsertPicture { at, name: name.clone(), width: None, height: None, placement };
            e.apply(&[cmd], 0).expect("그림 넣기");
        }
        let p = paragraph(&e, &pos(place, i as u32, 0));
        assert_eq!((p.text.as_str(), p.controls.len()), (*text, objs.len()), "{place:?}: 시험 문서 문단 {i}");
    }
    let core = e.core_mut_for_test();
    if hwpx { core.export_hwpx_native() } else { core.export_hwp_native() }.expect("내보내기")
}

fn open(o: &[u8]) -> DocEngine {
    let mut e = DocEngine::open(o).expect("열기");
    e.force_editable_for_test();
    e
}

/// 제품 저장 길(파일 쓰기 빼고).
fn save(e: &mut DocEngine) -> Vec<u8> {
    let snap = e.export_for_save().expect("내보내기");
    let (out, _) = merge(&snap.base, &snap.r1, &snap.journal, &PreserveOptions::default()).expect("병합");
    verify_units(&snap.base, &out, &snap.r1, &snap.journal).expect("단위 검사");
    verify(&out, &snap.r1, &snap.text, &snap.pictures, &snap.shapes).expect("검증");
    out
}

/// 글자 하나의 네모(rhwp 글자 배치).
#[derive(Debug, Clone, Copy)]
struct Glyph {
    page: u32,
    x0: f32,
    x1: f32,
    y: f32,
    h: f32,
}

/// `p` 문단의 글자 네모를 글 차례로. 이어 붙인 글이 문단 글과 같아야 한다.
fn glyphs(e: &DocEngine, p: &TextPos) -> Vec<Glyph> {
    let num = |v: &Value, k: &str| v[k].as_f64().unwrap() as f32;
    let id = |v: &Value, k: &str| v[k].as_u64().map(|n| n as u32);
    let mut out = Vec::new();
    let mut text = String::new();
    for page in 0..e.page_count() {
        let json: Value =
            serde_json::from_str(&e.core_for_test().get_page_text_layout_native(page).unwrap()).unwrap();
        for r in json["runs"].as_array().unwrap() {
            let path: Vec<CellStep> = r["cellPath"].as_array().map_or(vec![], |a| {
                a.iter()
                    .map(|c| CellStep {
                        control: id(c, "controlIndex").unwrap(),
                        cell: id(c, "cellIndex").unwrap(),
                        para: id(c, "cellParaIndex").unwrap(),
                    })
                    .collect()
            });
            let para = if path.is_empty() { id(r, "paraIdx") } else { id(r, "parentParaIdx") };
            if r["charStart"].is_null() || para != Some(p.para) || path != p.cell {
                continue;
            }
            let run = r["text"].as_str().unwrap();
            text.push_str(run);
            let x = num(r, "x");
            let at: Vec<f32> = r["charX"].as_array().unwrap().iter().map(|v| v.as_f64().unwrap() as f32).collect();
            for i in 0..run.chars().count() {
                out.push(Glyph { page, x0: x + at[i], x1: x + at[i + 1], y: num(r, "y"), h: num(r, "h") });
            }
        }
    }
    assert_eq!(text, paragraph(e, p).text, "글자 배치의 글");
    out
}

fn caret(e: &mut DocEngine, p: &TextPos) -> CaretRect {
    e.caret_rect(p).unwrap_or_else(|err| panic!("{p:?}: {err:?}")).unwrap_or_else(|| panic!("{p:?}: 커서 없음"))
}

fn click(e: &mut DocEngine, page: u32, x: f32, y: f32, what: &str) -> TextPos {
    let c = e.hit(page, x, y).unwrap().unwrap_or_else(|| panic!("{what}: ({x}, {y})를 눌렀는데 자리가 없음"));
    let r = c.rect.unwrap_or_else(|| panic!("{what}: 커서 없음"));
    assert!((r.page, r.height > 0.0) == (page, true) && r.y - 0.5 <= y.max(r.y), "{what}: {r:?}");
    c.pos
}

fn near(a: f32, b: f32) -> bool {
    (a - b).abs() <= EPS
}

/// `places`의 모든 시험 문서에 대해.
fn every(places: &[(At, bool)], f: impl Fn(&mut DocEngine, TextPos, &str, Objs, &str)) {
    for &(place, hwpx) in places {
        for (text, objs) in CASES {
            let mut e = doc(place, hwpx, &[(text, objs)]);
            f(&mut e, pos(place, 0, 0), text, objs, &format!("{place:?} hwpx {hwpx} {text} {objs:?}"));
        }
    }
}

// ---- 보이는 커서 ----

#[test]
fn caret_stands_where_text_goes_in() {
    every(&PLACES, |e, p, text, objs, what| {
        let g = glyphs(e, &p);
        let mut last = f32::MIN;
        for k in 0..=chars(text) {
            let c = caret(e, &at(&p, k));
            let i = k as usize;
            let line = g[i.saturating_sub(1)];
            let inside = c.y >= line.y - 1.0 && c.y + c.height <= line.y + line.h + 1.0;
            assert!(c.page == line.page && inside, "{what} {k}: {c:?} {line:?}");
            // 넣은 글은 그 자리의 개체 앞에 들어간다: 앞 글자 바로 오른쪽.
            if i > 0 {
                assert!(near(c.x, g[i - 1].x1), "{what} {k}: 커서 {}, 앞 글자 오른쪽 {}", c.x, g[i - 1].x1);
            }
            if let Some(next) = g.get(i) {
                let gap = if objs.iter().any(|&(o, k)| o == 0 && k != Float) && i == 0 { 5.0 } else { -EPS };
                assert!(c.x <= next.x0 - gap, "{what} {k}: 커서 {}, 뒤 글자 왼쪽 {}", c.x, next.x0);
            }
            assert!(c.x > last, "{what} {k}: {} 다음에 {}", last, c.x);
            last = c.x;
        }
    });
}

#[test]
fn caret_before_objects_in_an_empty_paragraph() {
    for (place, hwpx) in PLACES {
        // 글도 개체도 없는 문단의 커서 자리.
        let plain = {
            let mut e = doc(place, hwpx, &[("", &[])]);
            caret(&mut e, &pos(place, 0, 0)).x
        };
        for objs in [&[(0, Note)][..], &[(0, Inline)], &[(0, Note), (0, Inline)]] {
            let what = format!("{place:?} hwpx {hwpx} {objs:?}");
            let mut e = doc(place, hwpx, &[("", objs)]);
            let p = pos(place, 0, 0);
            let c = caret(&mut e, &p);
            assert!(near(c.x, plain), "{what}: 커서 {}, 줄 처음 {plain}", c.x);
            for dx in [2.0, 6.0, 60.0] {
                assert_eq!(click(&mut e, c.page, c.x + dx, c.y + c.height / 2.0, &what), p, "{what}: +{dx}");
            }
        }
    }
}

// ---- 누르기 ----

#[test]
fn click_gives_the_nearer_side_of_the_letter() {
    every(&PLACES, |e, p, text, _, what| {
        for (i, g) in glyphs(e, &p).into_iter().enumerate() {
            let (w, y) = (g.x1 - g.x0, g.y + g.h / 2.0);
            for (part, want) in [(0.2, i as u32), (0.8, i as u32 + 1)] {
                let got = click(e, g.page, g.x0 + w * part, y, what);
                assert_eq!(got, at(&p, want), "{what}: 글자 {i}의 {part}");
            }
        }
        assert_eq!(chars(text), glyphs(e, &p).len() as u32);
    });
}

#[test]
fn click_past_the_end_gives_the_end() {
    every(&PAIR, |e, p, text, _, what| {
        let g = *glyphs(e, &p).last().unwrap();
        // 끝에 개체가 있으면 그 위, 없으면 빈 곳.
        for dx in [4.0, 25.0, 80.0] {
            assert_eq!(click(e, g.page, g.x1 + dx, g.y + g.h / 2.0, what), at(&p, chars(text)), "{what}: +{dx}");
        }
    });
}

#[test]
fn click_on_an_object_goes_before_it() {
    every(&PAIR, |e, p, _, objs, what| {
        let g = glyphs(e, &p);
        for &(o, kind) in objs {
            if kind == Float || objs.contains(&(o, Float)) {
                continue;
            }
            let c = caret(e, &at(&p, o));
            let line = g[(o as usize).min(g.len() - 1)];
            // 개체의 왼쪽 끝 바로 안.
            assert_eq!(click(e, c.page, c.x + 2.0, line.y + line.h / 2.0, what), at(&p, o), "{what}: 개체 {o}");
        }
    });
}

/// 누른 곳에 글이 들어가고 저장본에도 그 자리에 있다.
#[test]
fn typed_text_lands_where_clicked() {
    every(&PAIR, |e, p, text, objs, what| {
        let n = chars(text) as usize;
        // 처음 글자 왼쪽, 개체 바로 뒤 글자의 오른쪽, 끝 글자의 오른쪽.
        let after = objs.iter().map(|o| o.0 as usize).find(|&o| o < n).unwrap_or(n - 1);
        for (i, part) in [(0, 0.2), (after, 0.8), (n - 1, 0.8)] {
            let g = glyphs(e, &p)[i];
            let to = click(e, g.page, g.x0 + (g.x1 - g.x0) * part, g.y + g.h / 2.0, what);
            e.apply(&[insert(to.clone(), "★")], 0).unwrap();
            let k = i + usize::from(part > 0.5);
            let mut want: Vec<char> = text.chars().collect();
            want.insert(k, '★');
            let want: String = want.into_iter().collect();
            let saved = open(&save(e));
            assert_eq!(paragraph(&saved, &p).text, want, "{what}: 저장본");
            // 넣은 글자가 누른 곳에 보인다(맨 앞 개체 앞에 넣으면 그 개체 왼쪽).
            let star = glyphs(e, &p)[k];
            assert!(star.x0 <= g.x0 + (g.x1 - g.x0) * part + 7.0, "{what}: {star:?} {g:?}");
            assert!(near(caret(e, &at(&p, k as u32 + 1)).x, star.x1), "{what}: 넣은 뒤 커서");
            e.apply(&[EditCmd::DeleteRange { from: at(&p, k as u32), to: at(&p, k as u32 + 1) }], 0).unwrap();
            assert_eq!(paragraph(e, &p).text, text);
        }
    });
}

// ---- 선택·찾기·조합 ----

fn covers(rects: &[SelRect], g: &[Glyph], what: &str) {
    assert_eq!(rects.len(), 1, "{what}: {rects:?}");
    let r = rects[0];
    let (x0, x1) = (g[0].x0, g[g.len() - 1].x1);
    assert!(near(r.x, x0) && near(r.x + r.width, x1), "{what}: 네모 {}~{}, 글자 {x0}~{x1}", r.x, r.x + r.width);
    // 글자처럼 놓인 표의 줄은 기준선이 줄 아래 끝이라 네모가 줄 밖으로 3px쯤 나간다.
    assert!(r.page == g[0].page && r.y >= g[0].y - 1.0 && r.y + r.height <= g[0].y + g[0].h + 3.0, "{what}: {r:?}");
}

#[test]
fn selection_covers_the_letters() {
    every(&PAIR, |e, p, text, _, what| {
        let g = glyphs(e, &p);
        let n = chars(text);
        for a in 0..n {
            for b in [a + 1, n] {
                let what = format!("{what} {a}..{b}");
                let s = e.select(&at(&p, a), &at(&p, b)).unwrap();
                covers(&s.rects, &g[a as usize..b as usize], &what);
            }
        }
        let back = e.select(&at(&p, n), &at(&p, 1)).unwrap().rects;
        covers(&back, &g[1..], what);
        assert!(e.select(&at(&p, 1), &at(&p, 1)).unwrap().rects.is_empty());
    });
}

/// 선택 네모는 처음과 끝에 붙은 개체를 덮지 않는다. 그 개체는 지워도 남아야 한다.
#[test]
fn objects_at_the_edges_survive_delete() {
    for (place, hwpx) in PLACES {
        for kind in [Note, Inline] {
            for (a, b) in [(2u32, 4u32), (0, 2), (4, 6)] {
                let what = format!("{place:?} hwpx {hwpx} {kind:?} {a}..{b}");
                let mut e = doc(place, hwpx, &[("가나다라마바", &[(a, kind), (b, kind)])]);
                let p = pos(place, 0, 0);
                e.apply(&[EditCmd::DeleteRange { from: at(&p, a), to: at(&p, b) }], 0).unwrap();
                let left = paragraph(&e, &p);
                assert_eq!((left.text.chars().count(), left.controls.len()), (4, 2), "{what}");
                assert_eq!(left.control_text_positions(), [a as usize; 2], "{what}");
            }
        }
    }
}

#[test]
fn find_boxes_cover_the_match() {
    every(&PAIR, |e, p, text, _, what| {
        let word: String = text.chars().skip(2).take(2).collect();
        let found = e.find(&word).unwrap();
        let ranges: Vec<_> = found
            .matches
            .iter()
            .filter(|m| at(&m.start, 0) == p)
            .map(|m| FindRange { start: m.start.clone(), end: m.end.clone() })
            .collect();
        assert!(!ranges.is_empty(), "{what}");
        let g = glyphs(e, &p);
        let boxes = e.find_rects(&ranges).unwrap().rects;
        for (r, b) in ranges.iter().zip(&boxes) {
            covers(b, &g[r.start.offset as usize..r.end.offset as usize], what);
        }
    });
}

/// 조합 중 글자는 누르기 전 커서와 그 뒤 커서 사이에 그려진다(화면은 이 두 커서로 밑줄을 긋는다).
#[test]
fn composing_letter_is_between_the_carets() {
    every(&PAIR, |e, p, text, objs, what| {
        for k in [0, 2, chars(text)] {
            let before = caret(e, &at(&p, k));
            e.compose(&at(&p, k), "ㅎ").unwrap();
            let r = e.compose(&at(&p, k), "한").unwrap();
            let after = r.caret.rect.unwrap();
            assert_eq!(r.caret.pos, at(&p, k + 1));
            let g = glyphs(e, &p)[k as usize];
            // 본문의 둘러싸기 그림이 이 자리에서 줄을 가르면 앞 커서는 왼쪽 조각의 끝에 서고, 글자는 그림(30px) 너머 오른쪽 조각의 처음에 놓인다.
            let from = if p.cell.is_empty() && objs.contains(&(k, Float)) { g.x0 - 30.0 } else { g.x0 };
            // 영문·숫자 뒤에 한글을 넣으면 앞 글자 폭이 0.5px쯤 바뀐다.
            assert!((before.x - from).abs() < 1.0 && near(after.x, g.x1), "{what} {k}: {} {} {g:?}", before.x, after.x);
            covers(&e.select(&at(&p, k), &at(&p, k + 1)).unwrap().rects, &[g], what);
            e.compose(&at(&p, k), "").unwrap();
        }
    });
}

// ---- 위아래·줄 처음과 끝 ----

#[test]
fn up_and_down_keep_the_column() {
    for (place, hwpx) in PAIR {
        for (_, objs) in CASES.iter().filter(|c| c.0 == "가나다라마바" && c.1.iter().all(|o| o.1 == Note)) {
            let what = format!("{place:?} hwpx {hwpx} {objs:?}");
            let mut e = doc(place, hwpx, &[("가나다라마바", &[]), ("가나다라마바", objs), ("가나다라마바", &[])]);
            let xs: Vec<Vec<f32>> =
                (0..3).map(|i| (0..=6).map(|k| caret(&mut e, &pos(place, i, k)).x).collect()).collect();
            let ways = [(0, Motion::Down, 1), (1, Motion::Down, 2), (2, Motion::Up, 1), (1, Motion::Up, 0)];
            for (from, motion, to) in ways {
                for k in [0, 1, 3, 6] {
                    let what = format!("{what} {from}→{to} {k}");
                    let m = e.move_caret(&pos(place, from, k), motion, None);
                    let m = m.unwrap_or_else(|err| panic!("{what}: {err:?}"));
                    assert_eq!(at(&m.pos, 0), pos(place, to, 0), "{what}");
                    let x = xs[from as usize][k as usize];
                    let got = xs[to as usize][m.pos.offset as usize];
                    // 가장 가까운 자리(각주 번호 위에서는 그 앞).
                    let best = xs[to as usize].iter().map(|v| (v - x).abs()).fold(f32::MAX, f32::min);
                    assert!((got - x).abs() <= best + 8.7, "{what}: x {x} → {got}");
                    assert!(near(m.rect.unwrap().x, got), "{what}");
                    assert!(near(m.preferred_x.unwrap(), x), "{what}");
                }
            }
        }
    }
}

/// 높은 그림이 든 줄에서도 바로 윗줄·아랫줄로 간다.
#[test]
fn up_and_down_leave_a_tall_line() {
    for (place, hwpx) in PLACES {
        let mut e = doc(place, hwpx, &[("가나다라", &[]), ("가나다라", &[(2, Tall)]), ("가나다라", &[])]);
        let what = format!("{place:?} hwpx {hwpx}");
        for (from, motion, to) in [(1, Motion::Up, 0), (1, Motion::Down, 2), (0, Motion::Down, 1), (2, Motion::Up, 1)] {
            let m = e.move_caret(&pos(place, from, 1), motion, None).unwrap();
            assert_eq!(m.pos, pos(place, to, 1), "{what} {from}→{to}");
        }
    }
}

#[test]
fn home_and_end_reach_the_edges() {
    every(&PAIR, |e, p, text, _, what| {
        for k in [2, chars(text)] {
            for (motion, to) in [(Motion::LineStart, 0), (Motion::LineEnd, chars(text))] {
                assert_eq!(e.move_caret(&at(&p, k), motion, None).unwrap().pos, at(&p, to), "{what} {k}: {motion:?}");
            }
        }
    });
}

/// 가운데·오른쪽 맞춤, 나눠 맞춤, 문단 번호.
#[test]
fn aligned_and_numbered_paragraphs() {
    let align = |a| ParaProps { align: Some(a), ..ParaProps::default() };
    let styles = [
        align(Align::Center),
        align(Align::Right),
        align(Align::Distribute),
        ParaProps { head: Some(HeadSet::Level(1)), ..ParaProps::default() },
    ];
    for (place, hwpx) in PAIR {
        for props in &styles {
            let what = format!("{place:?} hwpx {hwpx} {props:?}");
            let mut e = doc(place, hwpx, &[("가나 다라마바", &[(0, Note), (3, Inline), (5, Note)])]);
            let p = pos(place, 0, 0);
            let cmd = EditCmd::FormatParas { start: p.clone(), end: at(&p, 1), props: props.clone() };
            e.apply(&[cmd], 0).unwrap();
            let g = glyphs(&e, &p);
            let first = caret(&mut e, &p);
            assert!(first.x < g[0].x0 - 5.0 && first.x > g[0].x0 - 12.0, "{what}: {first:?} {:?}", g[0]);
            for (i, r) in g.iter().enumerate() {
                assert!(near(caret(&mut e, &at(&p, i as u32 + 1)).x, r.x1), "{what} {i}");
                let y = r.y + r.h / 2.0;
                assert_eq!(click(&mut e, 0, r.x0 + 1.0, y, &what), at(&p, i as u32), "{what} {i}");
                assert_eq!(click(&mut e, 0, r.x1 - 1.0, y, &what), at(&p, i as u32 + 1), "{what} {i}");
            }
        }
    }
}

// ---- 여러 줄·여러 쪽 ----

/// 줄이 넘어간 문단: 줄마다 개체 앞뒤에서 맞고, 누른 줄에 커서가 선다.
#[test]
fn wrapped_lines() {
    let text = "가나다라마바사아자차".repeat(14);
    let objs: Objs = &[(0, Note), (10, Note), (50, Inline), (50, Note), (75, Note), (100, Inline), (140, Note)];
    for (place, hwpx) in PAIR {
        let what = format!("{place:?} hwpx {hwpx}");
        let mut e = doc(place, hwpx, &[(&text, objs)]);
        let p = pos(place, 0, 0);
        // 내보낸 줄 나눔은 칸 너비를 따르지 않는다. 한 번 고쳐 다시 나누게 한다.
        let edit = [insert(p.clone(), "가"), EditCmd::DeleteRange { from: p.clone(), to: at(&p, 1) }];
        e.apply(&edit, 0).unwrap();
        let g = glyphs(&e, &p);
        for k in 1..=140u32 {
            let (c, before) = (caret(&mut e, &at(&p, k)), g[k as usize - 1]);
            let on_line = c.y >= before.y - 1.0 && c.y < before.y + before.h;
            assert!(near(c.x, before.x1) && on_line, "{what} {k}: {c:?} {before:?}");
        }
        let mut lines = vec![(0u32, g[0])];
        for (i, w) in g.windows(2).enumerate() {
            if w[1].y > w[0].y + 2.0 {
                lines.push((i as u32 + 1, w[1]));
            }
        }
        assert!(lines.len() >= 4, "{what}: 줄 {}", lines.len());
        for &(start, first) in &lines[1..] {
            let c = e.hit(0, first.x0 + 1.0, first.y + first.h / 2.0).unwrap().unwrap();
            let r = c.rect.unwrap();
            assert_eq!(c.pos, at(&p, start), "{what}: 줄 처음");
            assert!(r.y >= first.y - 1.0 && r.x <= first.x0 + EPS, "{what}: 누른 줄이 아님 {r:?} {first:?}");
            let last = g[start as usize - 1];
            assert_eq!(click(&mut e, 0, last.x1 - 1.0, last.y + last.h / 2.0, &what), at(&p, start), "{what}: 줄 끝");
        }
        // 줄마다 네모 하나.
        let s = e.select(&at(&p, 3), &at(&p, 137)).unwrap();
        assert_eq!(s.rects.len(), lines.len(), "{what}: {:?}", s.rects);
        for (r, &(start, first)) in s.rects.iter().zip(&lines) {
            let x0 = if start == 0 { g[3].x0 } else { first.x0 };
            assert!(near(r.x, x0) && r.y >= first.y - 1.0 && r.y < first.y + first.h, "{what}: {r:?} {first:?}");
        }
    }
}

/// 쪽을 넘는 문단과 여러 문단 선택.
#[test]
fn across_pages() {
    let text = "가나다라마바사아자차".repeat(260);
    let objs: Objs = &[(0, Note), (5, Note), (1300, Inline), (2590, Note)];
    for hwpx in [false, true] {
        let mut e = doc(At::Body, hwpx, &[(&text, objs), ("끝 문단", &[(1, Note)])]);
        let p = pos(At::Body, 0, 0);
        let g = glyphs(&e, &p);
        let turn = g.windows(2).position(|w| w[0].page != w[1].page).expect("쪽을 넘는다") as u32 + 1;
        for k in [1, 5, 6, 700, 1300, 1301, turn - 1, turn, turn + 1, turn + 60, 2589, 2590, 2591, 2600] {
            let (c, before) = (caret(&mut e, &at(&p, k)), g[k as usize - 1]);
            assert!(c.page == before.page && near(c.x, before.x1), "hwpx {hwpx} {k}: {c:?} {before:?}");
            let y = before.y + before.h / 2.0;
            assert_eq!(click(&mut e, before.page, before.x1 - 2.0, y, "쪽 넘김"), at(&p, k), "hwpx {hwpx} {k}");
        }
        let end = pos(At::Body, 1, 2);
        let s = e.select(&at(&p, turn - 3), &end).unwrap();
        assert!(near(s.rects[0].x, g[turn as usize - 3].x0) && s.rects[0].page == 0, "{:?}", s.rects[0]);
        let (last, g2) = (*s.rects.last().unwrap(), glyphs(&e, &end));
        assert!(near(last.x, g2[0].x0) && near(last.x + last.width, g2[1].x1), "{last:?} {g2:?}");
    }
}

// ---- 글자처럼 놓인 표, 안쪽 표 ----

#[test]
fn inline_table_in_the_line() {
    for offset in [0u32, 3, 6] {
        let mut e = doc(At::Body, false, &[("가나다라마바", &[])]);
        let core = e.core_mut_for_test();
        core.create_table_ex_native(0, 1, offset as usize, 1, 2, true, Some(&[6000, 6000]), None).unwrap();
        let p = pos(At::Body, 0, 0);
        let g = glyphs(&e, &p);
        for k in 0..=6u32 {
            let c = caret(&mut e, &at(&p, k));
            match k.checked_sub(1) {
                Some(i) => assert!(near(c.x, g[i as usize].x1), "표 {offset}, {k}: {c:?}"),
                None if offset == 0 => assert!(c.x < g[0].x0 - 100.0, "표 앞: {c:?}"),
                None => assert!(near(c.x, g[0].x0), "{c:?}"),
            }
        }
        for (i, r) in g.iter().enumerate() {
            let y = r.y + r.h / 2.0;
            assert_eq!(click(&mut e, 0, r.x0 + 1.0, y, "표"), at(&p, i as u32), "표 {offset}");
            assert_eq!(click(&mut e, 0, r.x1 - 1.0, y, "표"), at(&p, i as u32 + 1), "표 {offset}");
        }
        covers(&e.select(&at(&p, 1), &at(&p, 5)).unwrap().rects, &g[1..5], "표");
        // 표 안을 누르면 칸이다.
        let left = if offset == 0 { caret(&mut e, &p).x } else { g[offset as usize - 1].x1 };
        let c = e.hit(0, left + 30.0, g[0].y + g[0].h / 2.0).unwrap().unwrap();
        assert_eq!(c.pos.cell.len(), 1, "표 {offset}: {:?}", c.pos);
    }
}

#[test]
fn note_in_a_table_inside_a_cell() {
    let mut e = open(&edit_fixture(EditFixture::Table));
    let step = |control, cell, para| CellStep { control, cell, para };
    let p = TextPos { section: 0, para: 1, offset: 0, cell: vec![step(0, 0, 1), step(0, 0, 0)] };
    let text = paragraph(&e, &p).text.clone();
    assert_eq!(text, "안칸");
    put_note(&mut e, &at(&p, 1));
    let g = glyphs(&e, &p);
    for k in 1..=2u32 {
        assert!(near(caret(&mut e, &at(&p, k)).x, g[k as usize - 1].x1), "{k}");
    }
    assert!(near(caret(&mut e, &p).x, g[0].x0));
    for (i, r) in g.iter().enumerate() {
        let y = r.y + r.h / 2.0;
        assert_eq!(click(&mut e, 0, r.x0 + 1.0, y, "안쪽"), at(&p, i as u32));
        assert_eq!(click(&mut e, 0, r.x1 - 1.0, y, "안쪽"), at(&p, i as u32 + 1));
    }
    assert_eq!(click(&mut e, 0, g[1].x1 + 30.0, g[1].y + g[1].h / 2.0, "안쪽"), at(&p, 2));
    covers(&e.select(&p, &at(&p, 2)).unwrap().rects, &g, "안쪽");
}

