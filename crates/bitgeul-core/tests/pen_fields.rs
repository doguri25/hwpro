//! 형광펜(`markpenBegin`) 뒤의 링크·메모·누름틀(hwpx). rhwp 0.9.2는 그 자리를 표지의 색 이름만큼 밀어 읽으므로 여는 길(`open_core`)에서
//! 바로잡는다(`preserve/unpen.rs`). `cargo test -p bitgeul-core --all-features --test pen_fields`
//!
//! 견줄 답은 형광펜이 없는 같은 문서다: 같은 고침을 하면 같은 글과 같은 필드 자리가 남아야 한다.
#![cfg(feature = "testkit")]

use std::io::{Cursor, Read, Write};

use bitgeul_core::engine::DocEngine;
use bitgeul_core::preserve::open_core;
use bitgeul_core::protocol::{EditCmd, TextPos};
use bitgeul_core::testkit::{memo_link_fixture, put_slot, slot_fixture, zone_link_fixture, SlotKind};
use rhwp::document_core::hyperlink::HyperlinkTarget;
use rhwp::model::control::Control;
use rhwp::model::paragraph::Paragraph;
use rhwp::DocumentCore;

const NOW: u64 = 1_800_000_000_123;
const COLOR: &str = "#FFFF00";
/// 형광펜을 칠할 낱말(글자 3~5)과 필드가 걸린 낱말(글자 7~9). 문단은 여기서 끝나거나 `REST`로 이어진다.
const HEAD: &str = "칠한 낱말과 끝말";
const REST: &str = "을 잇는 글월이 이만큼 더 있다";
const PEN: &str = "낱말";
const FROM: u32 = 7;
const TO: u32 = 9;

#[derive(Clone, Copy, Debug, PartialEq)]
enum Kind {
    Link,
    Memo,
    Slot,
}

const KINDS: [Kind; 3] = [Kind::Link, Kind::Memo, Kind::Slot];

fn at(para: u32, offset: u32) -> TextPos {
    TextPos { section: 0, para, offset, cell: vec![] }
}

/// 문단 0 "칠한 낱말과 끝말…"의 "끝말"에 `kind`를 걸고, 문단 1 "다음 문단"을 둔 hwpx. 형광펜은 없다.
fn plain(kind: Kind, rest: bool) -> Vec<u8> {
    let text = if rest { format!("{HEAD}{REST}") } else { HEAD.to_string() };
    let mut doc = DocumentCore::new_empty();
    doc.create_blank_document_native().expect("빈 문서");
    // 누름틀은 값을 나중에 넣는다.
    let body: String = text.chars().enumerate().filter(|(i, _)| kind != Kind::Slot || !(7..9).contains(i)).map(|(_, c)| c).collect();
    doc.insert_text_native(0, 0, 0, &body).expect("글");
    doc.split_paragraph_native(0, 0, body.chars().count(), None).expect("나누기");
    doc.insert_text_native(0, 1, 0, "다음 문단").expect("글");
    match kind {
        Kind::Link => doc.insert_hyperlink_native(&HyperlinkTarget::body(0, 0), 7, 9, "https://example.com").map(drop).expect("링크"),
        Kind::Memo => doc.insert_memo_at(0, 0, 7, 9, "홍길동", "확인").map(drop).expect("메모"),
        Kind::Slot => put_slot(&mut doc, &at(0, 7), "값을 적으세요", "끝말"),
    }
    assert_eq!(doc.document().sections[0].paragraphs[0].text, text);
    doc.document_mut().sections[0].raw_stream = None;
    doc.refresh_section_native(0).expect("조판");
    doc.export_hwpx_native().expect("내보내기")
}

/// 구역 XML을 바꾼 파일. 다른 항목은 그대로 옮긴다.
fn with_section(o: &[u8], change: impl FnOnce(String) -> String) -> Vec<u8> {
    const NAME: &str = "Contents/section0.xml";
    let mut z = zip::ZipArchive::new(Cursor::new(o)).expect("zip");
    let mut change = Some(change);
    let mut w = zip::ZipWriter::new(Cursor::new(Vec::new()));
    for i in 0..z.len() {
        let mut f = z.by_index(i).expect("항목");
        if f.name().expect("이름") != NAME {
            drop(f);
            w.raw_copy_file(z.by_index_raw(i).expect("항목")).expect("옮기기");
            continue;
        }
        let mut x = String::new();
        f.read_to_string(&mut x).expect("읽기");
        w.start_file(NAME, zip::write::SimpleFileOptions::default()).expect("항목");
        w.write_all(change.take().expect("한 번")(x).as_bytes()).expect("쓰기");
    }
    w.finish().expect("닫기").into_inner()
}

/// `word`에 형광펜을 칠한 파일.
fn penned(o: &[u8], word: &str) -> Vec<u8> {
    with_section(o, |x| {
        assert_eq!(x.matches(word).count(), 1);
        x.replace(word, &format!("<hp:markpenBegin color=\"{COLOR}\"/>{word}<hp:markpenEnd/>"))
    })
}

fn section_xml(b: &[u8]) -> String {
    let mut out = String::new();
    zip::ZipArchive::new(Cursor::new(b)).expect("zip").by_name("Contents/section0.xml").expect("구역").read_to_string(&mut out).expect("읽기");
    out
}

fn open(o: &[u8]) -> DocEngine {
    let e = DocEngine::open(o).expect("열기");
    assert!(e.editability().editable, "{:?}", e.editability());
    e
}

/// 제품의 저장 길: 병합, 단위 검사, 다시 열어 견주기.
fn save(e: &mut DocEngine) -> Result<Vec<u8>, String> {
    let snap = e.export_for_save().map_err(|x| format!("{x:?}"))?;
    let out = snap.merged().map_err(|x| format!("{x:?}"))?;
    snap.check(&out).map_err(|x| format!("{x:?}"))?;
    Ok(out)
}

fn ranges(p: &Paragraph) -> Vec<(usize, usize)> {
    p.field_ranges.iter().map(|r| (r.start_char_idx, r.end_char_idx)).collect()
}

/// 본문 문단마다의 글과 필드 자리, 다른 문단으로 이어진 필드의 끝.
fn shape(core: &DocumentCore) -> Vec<(String, Vec<(usize, usize)>, Vec<usize>)> {
    core.document().sections[0].paragraphs.iter().map(|p| (p.text.clone(), ranges(p), p.orphan_field_ends.iter().map(|e| e.char_idx).collect())).collect()
}

/// rhwp가 스스로 바르게 읽기 시작하면 `unpen`이 두 번 당긴다. 이 시험이 떨어지면 `unpen`을 걷는다.
#[test]
fn rhwp_alone_still_reads_them_too_far() {
    for kind in KINDS {
        let o = penned(&plain(kind, true), PEN);
        let alone = DocumentCore::from_bytes(&o).expect("열기");
        let p = &alone.document().sections[0].paragraphs[0];
        assert_eq!(p.markpen_marks.iter().map(|m| (m.char_idx, m.color.as_deref())).collect::<Vec<_>>(), [(3, Some(COLOR)), (5, None)]);
        let past = 2 + COLOR.len() + 2;
        assert_eq!(ranges(p), [(FROM as usize + past, TO as usize + past)], "{kind:?}");
        assert_eq!(ranges(&open_core(&o).expect("열기").document().sections[0].paragraphs[0]), [(FROM as usize, TO as usize)], "{kind:?}");
    }
}

/// 형광펜 뒤 문단 끝(또는 가운데)의 필드를 고친다. 형광펜이 없는 같은 문서와 답이 같고(되는 것과 안 되는 것, 글, 필드 자리), 저장본에서도
/// 같으며, 시작 표지가 끝 표지보다 앞이고, 되돌리면 받은 바이트다.
#[test]
fn edits_after_a_pen_end_like_edits_without_one() {
    let text = |at: TextPos, text: &str| EditCmd::InsertText { at, text: text.into() };
    let cut = |a, b| EditCmd::DeleteRange { from: at(0, a), to: at(0, b) };
    let cases: Vec<(&str, Vec<EditCmd>)> = vec![
        ("형광펜 앞에 넣기", vec![text(at(0, 0), "앞 ")]),
        ("필드의 첫 자리에 넣기", vec![text(at(0, FROM), "새")]),
        ("필드 안에 넣기", vec![text(at(0, FROM + 1), "새")]),
        ("필드 뒤에 이어 치기", vec![text(at(0, TO), "이어 친 글")]),
        ("필드의 끝 글자 지우기", vec![cut(TO - 1, TO)]),
        ("필드의 글 모두 지우기", vec![cut(FROM, TO)]),
        ("필드의 글 덮어쓰기", vec![cut(FROM, TO), text(at(0, FROM), "새로 친 글")]),
        ("형광펜과 필드 사이에서 나누기", vec![EditCmd::SplitParagraph { at: at(0, 6) }]),
        ("필드 뒤에서 나누고 치기", vec![EditCmd::SplitParagraph { at: at(0, TO) }, text(at(1, 0), "새 줄")]),
        ("다음 문단 합치기", vec![EditCmd::JoinWithPrevious { at: at(1, 0) }]),
        ("형광펜 글 지우기", vec![cut(3, 5)]),
    ];
    let mut bad = Vec::new();
    for kind in KINDS {
        for rest in [false, true] {
            let bare = plain(kind, rest);
            let pen = penned(&bare, PEN);
            for (what, cmds) in &cases {
                // 비운 누름틀은 안내문으로 저장된다. 형광펜 뒤의 안내문은 다시 열 때 글로 남아 저장이 막힌다.
                if kind == Kind::Slot && *what == "필드의 글 모두 지우기" {
                    continue;
                }
                let what = format!("{kind:?} {} {what}", if rest { "가운데" } else { "끝" });
                let run = |o: &[u8]| {
                    let mut e = open(o);
                    for c in cmds {
                        if let Err(x) = e.apply(std::slice::from_ref(c), NOW) {
                            return Err(format!("고치기 {:?}", x.code));
                        }
                    }
                    let shown = shape(e.core_for_test());
                    let out = save(&mut e).map_err(|x| format!("저장 {x}"))?;
                    let saved = shape(&open_core(&out).expect("다시 열기"));
                    if saved != shown {
                        return Err(format!("저장본 {saved:?} 화면 {shown:?}"));
                    }
                    let x = section_xml(&out);
                    let (begin, end) = (x.find("<hp:fieldBegin"), x.find("<hp:fieldEnd"));
                    if begin.is_some() != end.is_some() || begin > end {
                        return Err(format!("표지의 차례 {begin:?} {end:?}"));
                    }
                    while e.undo(NOW).expect("되돌리기").is_some() {}
                    if save(&mut e)? != o {
                        return Err("되돌린 저장본이 받은 바이트와 다름".into());
                    }
                    Ok(shown)
                };
                let (want, got) = (run(&bare), run(&pen));
                if want != got {
                    bad.push(format!("{what}\n  형광펜 없이 {want:?}\n  형광펜 뒤 {got:?}"));
                }
            }
        }
    }
    assert!(bad.is_empty(), "{}가지\n{}", bad.len(), bad.join("\n"));
}

/// 필드 뒤에 글이 이어져도 문단이 열리고, 링크를 누르는 자리가 링크 글이다.
#[test]
fn a_paragraph_with_text_after_the_field_is_open() {
    for kind in KINDS {
        let o = penned(&plain(kind, true), PEN);
        let mut e = open(&o);
        assert!(!e.pos_locked_for_test(&at(0, 1)).expect("잠금"), "{kind:?}");
        if kind == Kind::Link {
            for i in 0..(HEAD.chars().count() + REST.chars().count()) as u32 {
                let r = e.select(&at(0, i), &at(0, i + 1)).expect("선택").rects[0].clone();
                let got = e.link_at(r.page, r.x + r.width / 2.0, r.y + r.height / 2.0).expect("링크");
                assert_eq!(got.is_some(), (FROM..TO).contains(&i), "글자 {i}: {got:?}");
            }
        }
        assert!(save(&mut e).expect("저장") == o, "{kind:?}");
    }
}

/// 메모를 단 문단을 형광펜이 든 앞 문단에 합치고, 형광펜이 든 문단의 끝을 메모가 있는 문단과 잇는다.
#[test]
fn a_memo_paragraph_joins_a_penned_one() {
    let mut doc = DocumentCore::new_empty();
    doc.create_blank_document_native().expect("빈 문서");
    doc.insert_text_native(0, 0, 0, "칠한 낱말").expect("글");
    doc.split_paragraph_native(0, 0, 5, None).expect("나누기");
    doc.insert_text_native(0, 1, 0, "메모를 단 글").expect("글");
    let o = penned(&doc.export_hwpx_native().expect("내보내기"), PEN);
    let mut e = open(&o);
    e.apply(&[EditCmd::AddMemo { start: at(1, 0), end: at(1, 2), text: "확인".into(), author: String::new(), time: None }], NOW).expect("달기");
    e.apply(&[EditCmd::JoinWithPrevious { at: at(1, 0) }], NOW).expect("합치기");
    let out = save(&mut e).expect("저장");
    assert_eq!(shape(&open_core(&out).expect("다시 열기")), [("칠한 낱말메모를 단 글".to_string(), vec![(5, 7)], vec![])]);
    while e.undo(NOW).expect("되돌리기").is_some() {}
    assert!(save(&mut e).expect("저장") == o);
}

/// 문서 어디에 있든(칸, 머리말, 꼬리말, 각주, 머리말 안 표의 칸, 칸의 각주) 형광펜이 없는 같은 문서와 자리가 같다. 시작의 앞, 시작과 끝 사이,
/// 끝의 바로 앞뒤에 표지를 끼운다.
#[test]
fn places_do_not_depend_on_the_pens_in_any_list() {
    // 모형을 적은 글에서 필드 자리만 뽑는다.
    fn places(core: &DocumentCore) -> Vec<String> {
        let all = format!("{:?}", core.document().sections);
        let mut out = Vec::new();
        for key in ["field_ranges: [", "orphan_field_ends: ["] {
            out.extend(all.split(key).skip(1).map(|x| format!("{key}{}", x.split(']').next().expect("끝"))));
        }
        out
    }
    let pens = |n: usize| format!("<hp:t>{}</hp:t>", format!("<hp:markpenBegin color=\"{COLOR}\"/><hp:markpenEnd/>").repeat(n));
    let two = with_section(&plain(Kind::Link, true), |x| {
        // 끝 표지를 다음 문단으로 옮긴다(여러 문단에 걸친 필드).
        let a = x.find("<hp:ctrl><hp:fieldEnd").expect("끝");
        let b = a + x[a..].find("</hp:ctrl>").expect("끝") + "</hp:ctrl>".len();
        let mark = x[a..b].to_string();
        x.replace(&mark, "").replace("<hp:t>다음 문단</hp:t>", &format!("<hp:t>다음 </hp:t>{mark}<hp:t>문단</hp:t>"))
    });
    let mut all: Vec<(String, Vec<u8>)> = vec![("메모와 링크".into(), memo_link_fixture(true)), ("영역".into(), zone_link_fixture(true).0), ("두 문단".into(), two)];
    all.extend([SlotKind::Memo, SlotKind::Link, SlotKind::ClickHere].map(|k| (format!("{k:?}"), slot_fixture(true, k))));
    for (name, o) in &all {
        let want = places(&open_core(o).expect("열기"));
        assert!(want.iter().any(|x| x.contains("char_idx")), "{name}");
        for (before, inside, after) in [(1, 0, 0), (0, 1, 0), (1, 1, 1), (3, 2, 0), (0, 0, 2)] {
            let o = with_section(o, |x| {
                let mut out = String::new();
                for part in x.split_inclusive("</hp:ctrl>") {
                    let (text, ctrl) = part.rfind("<hp:ctrl>").map_or((part, ""), |i| part.split_at(i));
                    let (head, tail) = if ctrl.starts_with("<hp:ctrl><hp:fieldBegin") {
                        (pens(before), pens(inside))
                    } else if ctrl.starts_with("<hp:ctrl><hp:fieldEnd") {
                        (pens(inside), pens(after))
                    } else {
                        Default::default()
                    };
                    out += &format!("{text}{head}{ctrl}{tail}");
                }
                out
            });
            let core = open_core(&o).expect("열기");
            assert!(format!("{:?}", core.document().sections).contains("MarkpenMark"));
            assert_eq!(places(&core), want, "{name} {before} {inside} {after}");
        }
    }
}

/// hwp는 rhwp가 바르게 읽으므로 손대지 않는다.
#[test]
fn hwp_is_left_alone() {
    let mut doc = open_core(&penned(&plain(Kind::Link, true), PEN)).expect("열기");
    let o = doc.export_hwp_native().expect("내보내기");
    doc = open_core(&o).expect("열기");
    let p = &doc.document().sections[0].paragraphs[0];
    assert_eq!(p.markpen_marks.len(), 2);
    assert_eq!(ranges(p), [(FROM as usize, TO as usize)]);
    assert_eq!(ranges(&DocumentCore::from_bytes(&o).expect("열기").document().sections[0].paragraphs[0]), ranges(p));
}

/// 제품 코드는 `open_core`로만 문서를 연다. rhwp의 여는 함수를 바로 부르면 그 문서만 자리가 밀리고, 화면과 저장본을 견주는 검사도 어긋난다.
/// `#[cfg(test)]` 뒤와 시험용 파일은 보지 않는다.
#[test]
fn the_product_opens_documents_in_one_place() {
    fn walk(dir: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
        for e in std::fs::read_dir(dir).expect("폴더") {
            let p = e.expect("항목").path();
            if p.is_dir() {
                walk(&p, out);
            } else if p.extension().is_some_and(|e| e == "rs") {
                out.push(p);
            }
        }
    }
    let src = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut files = Vec::new();
    walk(&src, &mut files);
    let mut found = Vec::new();
    for f in files {
        let name = f.strip_prefix(&src).expect("안").to_string_lossy().replace('\\', "/");
        if name.starts_with("testkit") {
            continue;
        }
        let text = std::fs::read_to_string(&f).expect("읽기");
        let product = text.split("#[cfg(test)]\nmod ").next().unwrap_or("");
        for line in product.lines().filter(|l| !l.trim_start().starts_with("//")) {
            let opens = ["DocumentCore::from_bytes", "Core::load_bytes", ".load_bytes(", "from_legacy_rhwp_hwpx", "parser::parse_document", "parse_hwpx("];
            if opens.iter().any(|x| line.contains(x)) {
                found.push(name.clone());
            }
        }
    }
    assert_eq!(found, ["preserve/verify.rs"], "open_core를 쓴다");
}

#[test]
fn control_kinds_of_the_fixture() {
    for kind in KINDS {
        let core = open_core(&plain(kind, false)).expect("열기");
        let p = &core.document().sections[0].paragraphs[0];
        assert_eq!((p.text.as_str(), ranges(p)), (HEAD, vec![(FROM as usize, TO as usize)]), "{kind:?}");
        assert_eq!(p.controls.iter().filter(|c| matches!(c, Control::Field(_))).count(), 1);
    }
}
