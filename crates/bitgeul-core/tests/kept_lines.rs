//! 고치지 않은 문단의 줄은 그대로다: 너비가 적힌 오른쪽 탭 문단에서 조합하고 되돌릴 때의 줄 자리와, 그림 곁에서 글을 줄일 때 이웃 문단의 줄 너비.
//! `cargo test -p bitgeul-core --all-features --test kept_lines`
#![cfg(feature = "testkit")]

use bitgeul_core::engine::DocEngine;
use bitgeul_core::preserve::{merge, verify, verify_units, PreserveOptions};
use bitgeul_core::protocol::{CellStep, EditCmd, TextPos};
use bitgeul_core::testkit::png_bytes;
use rhwp::model::control::Control;
use rhwp::model::paragraph::{LineSeg, Paragraph};
use rhwp::model::style::ParaShape;
use rhwp::DocumentCore;

fn doc_of(texts: &[&str]) -> DocumentCore {
    let mut doc = DocumentCore::new_empty();
    doc.create_blank_document_native().unwrap();
    for (i, text) in texts.iter().enumerate() {
        if i > 0 {
            let end = texts[i - 1].chars().count();
            doc.split_paragraph_native(0, i - 1, end, None).unwrap();
        }
        doc.insert_text_native(0, i, 0, text).unwrap();
    }
    doc
}

fn export(doc: &DocumentCore, hwpx: bool) -> Vec<u8> {
    if hwpx { doc.export_hwpx_native().unwrap() } else { doc.export_hwp_native().unwrap() }
}

fn open(bytes: &[u8], hwpx: bool) -> DocEngine {
    let mut e = DocEngine::open(bytes).unwrap();
    if hwpx {
        e.force_editable_for_test();
    }
    e
}

/// 제품 저장 길: 내보내기 → 병합 → 단위 검사 → 검증.
fn save(e: &mut DocEngine) -> Vec<u8> {
    let snap = e.export_for_save().expect("내보내기");
    let (out, _) = merge(&snap.base, &snap.r1, &snap.journal, &PreserveOptions::default()).expect("병합");
    verify_units(&snap.base, &out, &snap.r1, &snap.journal).expect("단위 검사");
    verify(&out, &snap.r1, &snap.text, &snap.pictures, &snap.shapes).expect("검증");
    out
}

/// 줄마다 자리, 왼쪽, 너비.
type Row = (i32, i32, i32);

/// 문단마다의 줄. 칸이 있는 문단 뒤에는 그 칸들의 문단이 온다.
fn rows(doc: &DocumentCore) -> Vec<Vec<Row>> {
    fn walk(p: &Paragraph, out: &mut Vec<Vec<Row>>) {
        out.push(p.line_segs.iter().map(|l| (l.vertical_pos, l.column_start, l.segment_width)).collect());
        for c in &p.controls {
            if let Control::Table(t) = c {
                t.cells.iter().flat_map(|c| &c.paragraphs).for_each(|p| walk(p, out));
            }
        }
    }
    let mut out = Vec::new();
    doc.document().sections[0].paragraphs.iter().for_each(|p| walk(p, &mut out));
    out
}

fn at(para: u32, offset: u32) -> TextPos {
    TextPos { section: 0, para, offset, cell: vec![] }
}

fn insert(at: &TextPos, text: &str) -> EditCmd {
    EditCmd::InsertText { at: at.clone(), text: text.into() }
}

// ---- 오른쪽 탭 문단의 줄 자리 ----

/// 오른쪽 탭 문단이 놓인 곳.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Spot {
    /// 바로 뒤가 문단 기준 '자리 차지' 표를 단 문단.
    BeforeFloat,
    /// 쪽의 첫 문단(줄 자리가 0에서 다시 시작한다).
    PageTop,
    /// '자리 차지' 표 바로 뒤.
    AfterFloat,
    /// 칸의 가운데 문단.
    Cell,
}

const SPOTS: [Spot; 4] = [Spot::BeforeFloat, Spot::PageTop, Spot::AfterFloat, Spot::Cell];
/// 오른쪽 탭 문단의 번호.
const P: u32 = 5;

/// 문단의 글을 "제목⇥12"로 바꾼다. 오른쪽 탭의 너비는 `width`.
fn tabbed(p: &mut Paragraph, width: u16) {
    p.text = "제목\t12".into();
    (p.char_offsets, p.char_count, p.has_para_text) = (vec![0, 1, 2, 10, 11], 13, true);
    p.tab_extended = vec![[width, 0, 0x0203, 0, 0, 0, 9]];
}

/// 문단마다 한 줄인 문서. 문단 [`P`](또는 칸의 문단 1)가 "제목⇥12"이고 그 탭에 너비 `width`가 적혀 있다. 줄에는 rhwp가 쟀다는 표지가 없다.
fn tab_doc(spot: Spot, width: u16, hwpx: bool) -> Vec<u8> {
    let host = match spot {
        Spot::BeforeFloat => P as usize + 1,
        Spot::AfterFloat => P as usize - 1,
        _ => 8,
    };
    let mut doc = doc_of(&["가나"; 10]);
    doc.delete_text_native(0, host, 0, 2).unwrap();
    doc.create_table_native(0, host, 0, 1, 2).unwrap();
    let paras = &doc.document().sections[0].paragraphs;
    assert!(matches!(paras[host].controls[..], [Control::Table(_)]), "{spot:?}: 표가 든 문단");
    if spot != Spot::Cell {
        let float = r#"{"treatAsChar":false,"textWrap":"TopAndBottom","vertRelTo":"Para","vertOffset":0}"#;
        doc.set_table_properties_native(0, host, 0, float).unwrap();
        let Control::Table(t) = &mut doc.document_mut().sections[0].paragraphs[host].controls[0] else { unreachable!() };
        t.common.flow_with_text = true;
    }
    let line = LineSeg { tag: doc.document().sections[0].paragraphs[1].line_segs[0].tag & !(1 << 31), ..doc.document().sections[0].paragraphs[1].line_segs[0].clone() };
    let step = line.line_height + line.line_spacing;
    let s = &mut doc.document_mut().sections[0];
    s.raw_stream = None;
    let mut y = 0;
    let (mut held, plain) = (0, s.paragraphs[1].clone());
    for (i, p) in s.paragraphs.iter_mut().enumerate() {
        if i == P as usize && spot != Spot::Cell {
            tabbed(p, width);
        }
        if let Some(Control::Table(t)) = p.controls.first_mut() {
            held = t.common.height as i32 + i32::from(t.outer_margin_top) + i32::from(t.outer_margin_bottom);
            if spot == Spot::Cell {
                let mut inner = vec![plain.clone(); 3];
                tabbed(&mut inner[1], width);
                for (k, q) in inner.iter_mut().enumerate() {
                    q.line_segs = vec![LineSeg { vertical_pos: k as i32 * step, segment_width: 19_956, ..line.clone() }];
                }
                t.cells[1].paragraphs = inner;
                continue;
            }
        }
        match spot {
            // 한/글은 표가 차지한 높이만큼 아래에 그 문단의 줄을 둔다.
            Spot::BeforeFloat if i == host => y += held,
            Spot::PageTop if i == P as usize => y = 0,
            Spot::AfterFloat if i == P as usize => y += held - step,
            _ => {}
        }
        p.line_segs = vec![LineSeg { vertical_pos: y, ..line.clone() }];
        y += step;
    }
    // 만든 표의 hwp 머리에는 바꾼 놓임이 적히지 않아 hwpx를 거친다.
    export(&DocumentCore::from_bytes(&export(&doc, true)).unwrap(), hwpx)
}

fn tab_at(spot: Spot, offset: u32) -> TextPos {
    match spot {
        Spot::Cell => TextPos { cell: vec![CellStep { control: 0, cell: 1, para: 1 }], ..at(8, offset) },
        _ => at(P, offset),
    }
}

/// 조합을 이어 가고, 확정하고, 버리고, 되돌려도 줄 자리는 너비가 적히지 않은 탭 문단에서와 같다. 버리거나 되돌리면 받은 자리고, 그 뒤 다른
/// 문단을 고쳐 저장한 줄도 받은 자리다.
#[test]
fn a_right_tab_paragraph_keeps_every_line_in_place() {
    for (spot, hwpx) in SPOTS.into_iter().flat_map(|s| [(s, false), (s, true)]) {
        let docs = [4000, 0].map(|width| tab_doc(spot, width, hwpx));
        let spots = |f: &dyn Fn(&mut DocEngine) -> Vec<Vec<Row>>| docs.each_ref().map(|o| f(&mut open(o, hwpx)));
        let compose = |e: &mut DocEngine, from: u32| {
            for t in ["ㅎ", "하", "한"] {
                e.compose(&tab_at(spot, from), t).expect("조합");
            }
        };
        let check = |name: &str, received: bool, f: &dyn Fn(&mut DocEngine)| {
            let [tab, bare] = spots(&|e| {
                f(e);
                rows(e.core_for_test())
            });
            assert_eq!(tab, bare, "{spot:?} hwpx={hwpx} {name}");
            if received {
                assert_eq!(tab, rows(open(&docs[0], hwpx).core_for_test()), "{spot:?} hwpx={hwpx} {name}: 받은 자리");
            }
        };
        check("조합", false, &|e| compose(e, 5));
        check("확정", false, &|e| {
            compose(e, 5);
            e.apply(&[insert(&tab_at(spot, 5), "한")], 0).unwrap();
            compose(e, 6);
            e.apply(&[insert(&tab_at(spot, 6), "한")], 100).unwrap();
        });
        check("버리기", true, &|e| {
            for _ in 0..3 {
                compose(e, 2);
                e.compose(&tab_at(spot, 2), "").unwrap();
            }
        });
        check("되돌리기", true, &|e| {
            e.apply(&[insert(&tab_at(spot, 0), "한")], 0).unwrap();
            e.undo(5_000).unwrap().unwrap();
        });
        // 버린 뒤 끝 문단을 고쳐 저장한다.
        let mut e = open(&docs[0], hwpx);
        compose(&mut e, 5);
        e.compose(&tab_at(spot, 5), "").unwrap();
        e.apply(&[insert(&at(9, 0), "다")], 0).unwrap();
        let saved = DocumentCore::from_bytes(&save(&mut e)).unwrap();
        assert_eq!(rows(&saved), rows(open(&docs[0], hwpx).core_for_test()), "{spot:?} hwpx={hwpx}: 저장본의 줄");
    }
}

// ---- 그림 곁의 이웃 문단 ----

const LONG: &str = "가나다라마 바사아자차 카타파하가 나다라마바 사아자차카 타파하가나 다라마바사 아자차카타 ";

/// 문단 0의 오른쪽에 그림을 놓는다. `y`는 종이 위에서의 자리.
fn put_picture(doc: &mut DocumentCore, y: i32) {
    doc.insert_picture_native(0, 0, 0, &[], &png_bytes(80, 60), 18_000, 14_000, 80, 60, "png", "", Some(33_000), Some(y)).unwrap();
}

/// 한/글이 적은 문서처럼, 문단 0의 그림 곁의 줄을 그림 곁의 너비로 적어 둔다. 받은 줄이 본문 폭이면 고치지 않은 문단의 줄도 그대로 본문 폭이다.
fn lay_beside(doc: &mut DocumentCore) {
    doc.delete_text_native(0, 0, 0, 0).unwrap();
    for p in &mut doc.document_mut().sections[0].paragraphs {
        p.layout_float_band = false;
        p.line_segs.iter_mut().for_each(|l| l.tag &= !(1 << 31));
    }
}

/// 문단 0이 오른쪽에 그림을 품고, 문단 0·1·2가 그 왼쪽을 채우고, 문단 3에는 위 간격이 있는 문서. `tail`은 문단 2의 글.
fn beside_doc(tail: &str, hwpx: bool) -> Vec<u8> {
    let mut doc = doc_of(&[LONG, LONG, tail, "제목"]);
    let d = doc.document_mut();
    let shape = d.doc_info.para_shapes[d.sections[0].paragraphs[3].para_shape_id as usize].clone();
    d.doc_info.para_shapes.push(ParaShape { spacing_before: 1_000, raw_data: None, ..shape });
    d.sections[0].paragraphs[3].para_shape_id = d.doc_info.para_shapes.len() as u16 - 1;
    put_picture(&mut doc, 8_504);
    lay_beside(&mut doc);
    export(&DocumentCore::from_bytes(&export(&doc, hwpx)).unwrap(), hwpx)
}

fn text_of(e: &DocEngine, para: usize) -> String {
    e.core_for_test().document().sections[0].paragraphs[para].text.clone()
}

/// 줄마다 왼쪽과 너비.
fn widths(doc: &DocumentCore, para: usize) -> Vec<(i32, i32)> {
    rows(doc)[para].iter().map(|r| (r.1, r.2)).collect()
}

/// 그림 곁의 오른쪽 탭 문단에서 조합을 버리거나 넣기를 되돌려도 그 문단의 줄은 그림 곁의 너비고, 탭의 너비도 돌아온다.
#[test]
fn a_right_tab_paragraph_beside_a_picture_stays_beside_it() {
    for hwpx in [false, true] {
        let mut doc = DocumentCore::from_bytes(&beside_doc(&LONG.repeat(4), hwpx)).unwrap();
        let s = &mut doc.document_mut().sections[0];
        s.raw_stream = None;
        tabbed(&mut s.paragraphs[1], 4_000);
        lay_beside(&mut doc);
        let mut e = open(&export(&doc, hwpx), hwpx);
        let tab = |e: &DocEngine| e.core_for_test().document().sections[0].paragraphs[1].tab_extended.clone();
        let had = tab(&e);
        assert_eq!(had[0][0], 4_000, "hwpx={hwpx}: 시험 준비");
        e.compose(&at(1, 5), "하").unwrap();
        let narrow = widths(e.core_for_test(), 1);
        assert!(narrow.iter().all(|w| w.1 < 30_000), "hwpx={hwpx}: 그림 곁의 줄 {narrow:?}");
        e.compose(&at(1, 5), "").unwrap();
        assert_eq!((widths(e.core_for_test(), 1), tab(&e)), (narrow.clone(), had.clone()), "hwpx={hwpx}: 조합을 버린 뒤");
        e.apply(&[insert(&at(1, 5), "하")], 0).unwrap();
        e.undo(5_000).unwrap().unwrap();
        assert_eq!((widths(e.core_for_test(), 1), tab(&e)), (narrow, had), "hwpx={hwpx}: 되돌린 뒤");
    }
}

/// 오른쪽 탭 문단 여럿을 골라 지우고 되돌려도 줄 자리가 0으로 남지 않고, 그림 곁에서는 그림 곁의 너비다. 탭의 너비도 돌아온다.
#[test]
fn undoing_a_delete_of_many_right_tab_paragraphs_keeps_their_places() {
    for (picture, hwpx) in [(false, false), (false, true), (true, false), (true, true)] {
        let what = format!("그림={picture} hwpx={hwpx}");
        let long = LONG.repeat(4);
        let mut doc = doc_of(&["가나", "가나", "가나", "가나", "가나", &long]);
        if picture {
            put_picture(&mut doc, 8_504);
        }
        let s = &mut doc.document_mut().sections[0];
        s.raw_stream = None;
        s.paragraphs[1..5].iter_mut().for_each(|p| tabbed(p, 4_000));
        if picture {
            lay_beside(&mut doc);
        }
        let o = export(&DocumentCore::from_bytes(&export(&doc, hwpx)).unwrap(), hwpx);
        let mut e = open(&o, hwpx);
        let tabs = |e: &DocEngine| e.core_for_test().document().sections[0].paragraphs.iter().map(|p| p.tab_extended.clone()).collect::<Vec<_>>();
        let had = tabs(&e);
        assert_eq!(had[4][0][0], 4_000, "{what}: 시험 준비");
        e.apply(&[EditCmd::DeleteRange { from: at(1, 0), to: at(4, 5) }], 0).unwrap();
        e.undo(5_000).unwrap().unwrap();
        assert_eq!(tabs(&e), had, "{what}: 탭의 너비");
        let now = rows(e.core_for_test());
        let first: Vec<i32> = now.iter().map(|p| p[0].0).collect();
        assert_eq!(first[..6], [0, 1_600, 3_200, 4_800, 6_400, 8_000], "{what}: 줄 자리");
        assert!(now[..5].iter().flatten().all(|r| (r.2 < 30_000) == picture), "{what}: 줄 너비 {now:?}");
        assert!(save(&mut e) == o, "{what}: 되돌린 저장본");
    }
}

/// 저장본에서도 문단 0·1의 줄은 너비가 `narrow`를 넘지 않는다. hwpx에는 rhwp가 잰 줄을 적지 않으므로 저장되는지만 본다.
fn saved_beside(e: &mut DocEngine, hwpx: bool, narrow: i32) {
    let saved = DocumentCore::from_bytes(&save(e)).unwrap();
    let got = [0, 1].map(|p| widths(&saved, p));
    assert!(hwpx || got.iter().flatten().all(|w| w.1 <= narrow), "저장본의 줄 {got:?}");
}

/// 그림 곁의 문단 2를 줄여 그림 곁의 줄을 끝까지 짤 수 없게 되어도, 고치지 않은 문단 0·1의 줄은 그대로다. 글이 남는 바꾸기는 거절하고 문서도 그대로다.
#[test]
fn shortening_beside_a_picture_leaves_the_neighbours() {
    let n = |s: &str| s.chars().count() as u32;
    for hwpx in [false, true] {
        let long = LONG.repeat(2);
        let mut e = open(&beside_doc(&long, hwpx), hwpx);
        e.apply(&[insert(&at(1, 0), "하")], 0).unwrap();
        let had = rows(e.core_for_test());
        let narrow = widths(e.core_for_test(), 1)[0];
        assert!(widths(e.core_for_test(), 0).iter().all(|w| *w == narrow) && narrow.1 < 30_000, "hwpx={hwpx}: 그림 곁의 줄 {had:?}");
        let short = EditCmd::ReplaceRange { start: at(2, 0), end: at(2, n(&long)), text: "짧게".into(), expect: long.clone() };
        let done = e.apply(&[short], 5_000);
        assert!(done.is_err(), "hwpx={hwpx}: 글이 남는 바꾸기는 거절");
        assert_eq!((text_of(&e, 2), rows(e.core_for_test())), (long.clone(), had.clone()), "hwpx={hwpx}: 문서는 그대로");
        saved_beside(&mut e, hwpx, narrow.1);

        // 친 글을 되돌려 문단 2가 다시 짧아지는 것은 막지 않는다. 이웃의 줄은 그대로다.
        let mut e = open(&beside_doc("짧게", hwpx), hwpx);
        e.apply(&[insert(&at(2, 2), &long)], 0).unwrap();
        e.apply(&[insert(&at(2, 2), "하")], 50_000).unwrap();
        let had = [0, 1].map(|p| widths(e.core_for_test(), p));
        assert!(had.iter().flatten().all(|w| w.1 == narrow.1), "hwpx={hwpx}: 그림 곁의 줄 {had:?}");
        for now in [100_000, 200_000] {
            e.undo(now).unwrap_or_else(|x| panic!("hwpx={hwpx}: {}", x.detail)).expect("되돌릴 것");
            assert_eq!([0, 1].map(|p| widths(e.core_for_test(), p)), had, "hwpx={hwpx}: 되돌린 뒤 이웃의 줄");
        }
        assert_eq!(text_of(&e, 2), "짧게");
        e.apply(&[insert(&at(3, 0), "새 ")], 300_000).unwrap();
        saved_beside(&mut e, hwpx, narrow.1);
    }
}

/// 그림이 둘째 줄부터 놓인 문단에서 둘째 줄의 마지막 글을 지우는 것은 된다: 남은 글은 그림보다 위에 있다.
#[test]
fn text_above_a_picture_can_still_lose_its_last_row() {
    for hwpx in [false, true] {
        let long = LONG.repeat(2);
        let first = doc_of(&[&long]).document().sections[0].paragraphs[0].line_segs[1].text_start;
        let text: String = long.chars().take(first as usize).collect();
        let mut doc = doc_of(&[&text]);
        put_picture(&mut doc, 8_504 + 1_600);
        let o = export(&DocumentCore::from_bytes(&export(&doc, hwpx)).unwrap(), hwpx);
        let mut e = open(&o, hwpx);
        e.apply(&[insert(&at(0, first), "가")], 0).unwrap();
        e.apply(&[insert(&at(0, first + 1), "나")], 100).unwrap();
        for k in [2, 1] {
            let cut = EditCmd::DeleteRange { from: at(0, first + k - 1), to: at(0, first + k) };
            e.apply(&[cut], 10_000 * u64::from(k)).unwrap_or_else(|x| panic!("hwpx={hwpx} {k}: {}", x.detail));
        }
        assert_eq!(text_of(&e, 0), text);
        while e.undo(900_000).unwrap().is_some() {}
        assert!(save(&mut e) == o, "hwpx={hwpx}: 되돌린 저장본");
    }
}
