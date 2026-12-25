//! 글자와 나란히 놓인 그림·도형 곁의 마지막 글을 없애는 일들. 그 뒤에 글이 더 없는 자리다.
//! `cargo test -p bitgeul-core --all-features --test undo_beside_object`
//!
//! 그런 자리에서 rhwp는 넣은 글을 지우는 것을 거절한다("편집 결과를 완전한 줄 배치로 만들 수 없습니다"). 되돌리기와 한글 조합이 그 길로
//! 지운다(`engine/erase.rs`).
#![cfg(feature = "testkit")]

use std::time::Duration;

use bitgeul_core::commands::{dispatch, Core};
use bitgeul_core::engine::DocEngine;
use bitgeul_core::preserve::{merge, verify, verify_units, PreserveOptions};
use bitgeul_core::protocol::{CellStep, EditCmd, TextPos};
use bitgeul_core::testkit::png_bytes;
use rhwp::model::control::Control;
use rhwp::model::paragraph::{LineSeg, Paragraph};
use rhwp::DocumentCore;
use serde_json::{json, Value};

/// 개체 곁의 문단들이 있는 곳.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Place {
    /// 문단 0이 개체를 품고, 문단 `n`개로 끝나는 본문.
    Body { n: usize },
    Cell,
    Header,
    Note,
}

const PLACES: [Place; 5] = [Place::Body { n: 1 }, Place::Body { n: 3 }, Place::Cell, Place::Header, Place::Note];

fn blank() -> DocumentCore {
    let mut doc = DocumentCore::new_empty();
    doc.create_blank_document_native().unwrap();
    doc
}

fn put_object(doc: &mut DocumentCore, para: usize, shape: bool) {
    if shape {
        doc.create_shape_control_native(0, para, 0, 9_000, 9_000, 20_000, 8_504, false, "Square", "rectangle", false, false, &[]).unwrap();
    } else {
        doc.insert_picture_native(0, para, 0, &[], &png_bytes(80, 60), 9_000, 9_000, 80, 60, "png", "", Some(20_000), Some(8_504)).unwrap();
    }
}

/// `place`의 개체 곁에 글이 `text`뿐인 문서와, 그 글의 자리.
fn fixture(hwpx: bool, shape: bool, place: Place, text: &str) -> (Vec<u8>, TextPos) {
    let mut doc = blank();
    if let Place::Body { n } = place {
        (1..n).for_each(|i| drop(doc.split_paragraph_native(0, i - 1, 0, None).unwrap()));
        put_object(&mut doc, 0, shape);
    } else {
        doc.split_paragraph_native(0, 0, 0, None).unwrap();
        doc.split_paragraph_native(0, 1, 0, None).unwrap();
        put_object(&mut doc, 1, shape);
        let host = doc.document().sections[0].paragraphs[1].clone();
        doc.document_mut().sections[0].paragraphs[1].controls.clear();
        doc.delete_paragraph_native(0, 1).unwrap();
        match place {
            Place::Cell => drop(doc.create_table_native(0, 1, 0, 1, 2).unwrap()),
            Place::Header => drop(doc.create_header_footer_native(0, true, 0).unwrap()),
            _ => {
                doc.insert_text_native(0, 1, 0, "본문").unwrap();
                doc.insert_footnote_native(0, 1, 1).unwrap();
            }
        }
        for c in doc.document_mut().sections[0].paragraphs.iter_mut().flat_map(|p| &mut p.controls) {
            match c {
                Control::Table(t) => t.cells[1].paragraphs = vec![host.clone()],
                Control::Header(h) => h.paragraphs.push(host.clone()),
                // 각주에서는 개체를 품은 문단을 고치지 않는다. 그 뒤의 빈 문단에 친다.
                Control::Footnote(f) => f.paragraphs.extend([host.clone(), Paragraph { controls: vec![], ..host.clone() }]),
                _ => {}
            }
        }
        doc.document_mut().sections[0].raw_stream = None;
    }
    // 저장한 것을 다시 열어 쓴 것을 받은 문서로 삼는다.
    let out = |d: &DocumentCore| if hwpx { d.export_hwpx_native().unwrap() } else { d.export_hwp_native().unwrap() };
    let mut doc = DocumentCore::from_bytes(&out(&doc)).unwrap();
    let at = spot(&doc, place);
    if !text.is_empty() {
        let bytes = out(&doc);
        let mut e = DocEngine::open(&bytes).unwrap();
        e.apply(&[insert(&at, text)], 0).unwrap();
        doc = DocumentCore::from_bytes(&save(&mut e)).unwrap();
    }
    (out(&doc), at)
}

/// 개체 곁에서 글을 칠 자리.
fn spot(doc: &DocumentCore, place: Place) -> TextPos {
    let (para, cell) = match place {
        Place::Body { n } => ((n.min(2) - 1) as u32, vec![]),
        _ => doc.document().sections[0].paragraphs.iter().enumerate().find_map(|(p, host)| {
            host.controls.iter().enumerate().find_map(|(c, x)| {
                let (cell, para) = match x {
                    Control::Table(_) if place == Place::Cell => (1, 0),
                    Control::Header(_) if place == Place::Header => (0, 1),
                    Control::Footnote(_) if place == Place::Note => (0, 2),
                    _ => return None,
                };
                Some((p as u32, vec![CellStep { control: c as u32, cell, para }]))
            })
        }).unwrap(),
    };
    TextPos { section: 0, para, offset: 0, cell }
}

fn insert(at: &TextPos, text: &str) -> EditCmd {
    EditCmd::InsertText { at: at.clone(), text: text.into() }
}

fn moved(at: &TextPos, offset: u32) -> TextPos {
    TextPos { offset, ..at.clone() }
}

fn delete(at: &TextPos, a: u32, b: u32) -> EditCmd {
    EditCmd::DeleteRange { from: moved(at, a), to: moved(at, b) }
}

fn swap(at: &TextPos, old: &str, new: &str) -> EditCmd {
    EditCmd::ReplaceRange { start: at.clone(), end: moved(at, old.chars().count() as u32), text: new.into(), expect: old.into() }
}

/// 제품 저장 길: 내보내기 → 병합 → 단위 검사 → 검증.
fn save(e: &mut DocEngine) -> Vec<u8> {
    let snap = e.export_for_save().expect("내보내기");
    let (out, _) = merge(&snap.base, &snap.r1, &snap.journal, &PreserveOptions::default()).expect("병합");
    verify_units(&snap.base, &out, &snap.r1, &snap.journal).expect("단위 검사");
    verify(&out, &snap.r1, &snap.text, &snap.pictures, &snap.shapes).expect("검증");
    out
}

/// 문단 하나의 글, 줄, 그림·도형 수.
type Seen = (String, Vec<LineSeg>, usize);

/// 모든 문단(칸·머리말·각주까지).
fn seen(doc: &DocumentCore) -> Vec<Seen> {
    fn walk(p: &Paragraph, out: &mut Vec<Seen>) {
        let objects = p.controls.iter().filter(|c| matches!(c, Control::Picture(_) | Control::Shape(_))).count();
        // 다시 잰 줄에는 rhwp가 쟀다는 표지(끝 비트)가 붙는다. 저장본에서는 빠진다.
        let lines = p.line_segs.iter().map(|l| LineSeg { tag: l.tag & !(1 << 31), ..l.clone() }).collect();
        out.push((p.text.clone(), lines, objects));
        for c in &p.controls {
            match c {
                Control::Table(t) => t.cells.iter().flat_map(|c| &c.paragraphs).for_each(|p| walk(p, out)),
                Control::Header(h) => h.paragraphs.iter().for_each(|p| walk(p, out)),
                Control::Footnote(f) => f.paragraphs.iter().for_each(|p| walk(p, out)),
                _ => {}
            }
        }
    }
    let mut out = Vec::new();
    doc.document().sections.iter().flat_map(|s| &s.paragraphs).for_each(|p| walk(p, &mut out));
    out
}

fn open(bytes: &[u8], hwpx: bool) -> DocEngine {
    let mut e = DocEngine::open(bytes).unwrap();
    if hwpx {
        e.force_editable_for_test();
    }
    e
}

/// 모두 되돌리면 받은 것인가: 글과 개체, 저장본, 받은 곳이 비어 있었으면 줄까지. 받은 글의 줄은 rhwp가 다시 재면서 개체 옆으로 옮기고, 칸을
/// 품은 문단의 줄도 다시 재므로 줄은 견주지 않는다.
fn undo_to_received(e: &mut DocEngine, bytes: &[u8], lines: bool, what: &str) {
    let mut now = 1_000_000;
    while e.undo(now).unwrap_or_else(|x| panic!("{what}: {}", x.detail)).is_some() {
        now += 5_000;
    }
    let (now, was) = (seen(e.core_for_test()), seen(DocEngine::open(bytes).unwrap().core_for_test()));
    let bare = |v: &[Seen]| v.iter().map(|p| (p.0.clone(), p.2)).collect::<Vec<_>>();
    assert_eq!(bare(&now), bare(&was), "{what}: 되돌린 글과 개체");
    if lines {
        assert_eq!(now, was, "{what}: 되돌린 줄");
    }
    assert!(save(e) == bytes, "{what}: 되돌린 저장본이 받은 바이트");
}

/// 자리마다 두 형식으로: 개체 곁이 빈 문서, "가나"만 있는 문서, 그 글의 자리.
fn each(mut f: impl FnMut(bool, Place, &[u8], &[u8], &TextPos, &str)) {
    for hwpx in [false, true] {
        for (shape, place) in PLACES.into_iter().map(|p| (false, p)).chain([(true, PLACES[0]), (true, PLACES[1])]) {
            let (empty, at) = fixture(hwpx, shape, place, "");
            let (held, _) = fixture(hwpx, shape, place, "가나");
            f(hwpx, place, &empty, &held, &at, &format!("hwpx={hwpx} 도형={shape} {place:?}"));
        }
    }
}

#[test]
fn the_last_text_beside_an_object_goes_and_comes_back() {
    each(|hwpx, place, empty, held, at, what| {
        let one = |c: EditCmd| vec![vec![c]];
        let scenes = [
            ("치기", empty, one(insert(at, "가")), "가"),
            ("이어 치기", empty, vec![vec![insert(at, "가")], vec![insert(&moved(at, 1), "나")], vec![insert(&moved(at, 2), "다")]], "가나다"),
            ("치고 지우기", empty, vec![vec![insert(at, "가")], vec![delete(at, 0, 1)]], ""),
            ("한 글자씩 지우기", held, vec![vec![delete(at, 1, 2)], vec![delete(at, 0, 1)]], ""),
            ("골라 지우기", held, one(delete(at, 0, 2)), ""),
            ("골라 바꿔 치기", held, one(swap(at, "가나", "다")), "다"),
            ("골라 지우고 치기", held, vec![vec![delete(at, 0, 2), insert(at, "다")]], "다"),
            ("빈 글로 바꾸기", held, one(swap(at, "가나", "")), ""),
            ("빈칸으로 바꾸기", held, one(swap(at, "가나", " ")), " "),
        ];
        for (name, bytes, steps, want) in scenes {
            let what = format!("{what} {name}");
            let mut e = open(bytes, hwpx);
            for (k, step) in steps.iter().enumerate() {
                e.apply(step, k as u64 * 5_000).unwrap_or_else(|x| panic!("{what}: {}", x.detail));
            }
            // 받은 문서에서 "가나"나 빈 글이던 문단 하나만 `want`가 됐다. 개체는 남았다.
            let was = seen(DocEngine::open(bytes).unwrap().core_for_test());
            let now = seen(e.core_for_test());
            let changed: Vec<&str> = now.iter().zip(&was).filter(|(a, b)| a.0 != b.0).map(|(a, _)| a.0.as_str()).collect();
            let expect: Vec<&str> = if want.is_empty() && bytes == empty { vec![] } else { vec![want] };
            assert_eq!(changed, expect, "{what}");
            assert!(now.iter().map(|p| p.2).eq(was.iter().map(|p| p.2)), "{what}: 개체");
            save(&mut e);
            undo_to_received(&mut e, bytes, bytes == empty && place != Place::Cell, &what);
        }
    });
}

#[test]
fn composing_beside_an_object_is_dropped_and_committed() {
    each(|hwpx, place, empty, _, at, what| {
        for commit in [false, true] {
            let what = format!("{what} 확정={commit}");
            let mut e = open(empty, hwpx);
            for t in ["ㄱ", "가", "간", if commit { "간" } else { "" }] {
                e.compose(at, t).unwrap_or_else(|x| panic!("{what} {t}: {}", x.detail));
            }
            if commit {
                e.apply(&[insert(at, "간")], 0).unwrap_or_else(|x| panic!("{what}: {}", x.detail));
                assert!(seen(e.core_for_test()).iter().any(|p| p.0 == "간" || p.0.ends_with("간")), "{what}");
                save(&mut e);
            }
            undo_to_received(&mut e, empty, place != Place::Cell, &what);
        }
    });
}

/// 앱이 부르는 명령의 길로도: 치고 되돌리기, 조합하고 확정하고 되돌리기.
#[test]
fn commands_undo_what_was_typed_beside_an_object() {
    for hwpx in [false, true] {
        let dir = std::env::temp_dir().join(format!("bitgeul-beside-{}-{hwpx}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let name = if hwpx { "a.hwpx" } else { "a.hwp" };
        std::fs::write(dir.join(name), fixture(hwpx, true, PLACES[0], "").0).unwrap();
        let core = Core::with_fixture_root(dir.clone());
        let id = dispatch(&core, "doc_open_path", json!({ "path": name })).unwrap()["docId"].as_str().unwrap().to_string();
        core.docs.wait_settled(&id, Duration::from_secs(20)).unwrap();
        let call = |name: &str, mut args: Value| {
            args["docId"] = json!(id);
            dispatch(&core, name, args).unwrap_or_else(|e| panic!("hwpx={hwpx} {name}: {e:?}"))
        };
        let at = |offset: u32| json!({ "section": 0, "para": 0, "offset": offset, "cell": [] });
        let kind = |offset: u32, text: &str| drop(call("doc_edit", json!({ "cmds": [{ "kind": "InsertText", "at": at(offset), "text": text }] })));
        let text = |n: u32| call("doc_text", json!({ "from": at(0), "to": at(n) }));

        kind(0, "가");
        kind(1, "나");
        assert_eq!(text(2), "가나");
        call("doc_undo", json!({}));
        ["ㄱ", "가", "간"].iter().for_each(|t| drop(call("doc_compose", json!({ "at": at(0), "text": t }))));
        assert_eq!(text(1), "간");
        kind(0, "간");
        call("doc_undo", json!({}));
        assert!(call("doc_undo", json!({})).is_null(), "hwpx={hwpx}: 되돌릴 것이 남지 않는다");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
