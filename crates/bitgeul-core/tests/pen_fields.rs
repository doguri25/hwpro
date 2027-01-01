//! 형광펜(`markpenBegin`) 뒤의 링크·메모·누름틀(hwpx). rhwp 0.9.2는 그 자리를 표지의 색 이름만큼 밀어 읽으므로 여는 길(`open_core`)에서
//! 바로잡는다(`preserve/unpen.rs`). `cargo test -p bitgeul-core --all-features --test pen_fields`
//!
//! 견줄 답은 형광펜이 없는 같은 문서다: 같은 고침을 하면 같은 글과 같은 필드 자리가 남아야 한다.
#![cfg(feature = "testkit")]

use std::io::{Cursor, Read, Write};

use bitgeul_core::engine::{DocEngine, EngineError};
use bitgeul_core::preserve::hwpx::top_units;
use bitgeul_core::preserve::open_core;
use bitgeul_core::protocol::{EditCmd, ErrorCode, TextPos};
use bitgeul_core::testkit::{form_fixture, marked, memo_link_fixture, put_slot, slot_fixture, zone_link_fixture, SlotKind};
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
const GUIDE: &str = "값을 적으세요";

#[derive(Clone, Copy, Debug, PartialEq)]
enum Kind {
    Link,
    Memo,
    /// 값이 든 누름틀.
    Slot,
    /// 채우지 않은 누름틀. 파일에는 "끝말" 대신 안내문 `GUIDE`가 글로 들어 있고, 열면 빈 틀이 된다.
    Blank,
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
    let body: String = text.chars().enumerate().filter(|(i, _)| !matches!(kind, Kind::Slot | Kind::Blank) || !(7..9).contains(i)).map(|(_, c)| c).collect();
    doc.insert_text_native(0, 0, 0, &body).expect("글");
    doc.split_paragraph_native(0, 0, body.chars().count(), None).expect("나누기");
    doc.insert_text_native(0, 1, 0, "다음 문단").expect("글");
    match kind {
        Kind::Link => doc.insert_hyperlink_native(&HyperlinkTarget::body(0, 0), 7, 9, "https://example.com").map(drop).expect("링크"),
        Kind::Memo => doc.insert_memo_at(0, 0, 7, 9, "홍길동", "확인").map(drop).expect("메모"),
        Kind::Slot => put_slot(&mut doc, &at(0, 7), GUIDE, "끝말"),
        Kind::Blank => put_slot(&mut doc, &at(0, 7), GUIDE, GUIDE),
    }
    let text = if kind == Kind::Blank { text.replace("끝말", GUIDE) } else { text };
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

/// 문단의 글과 필드 자리, 다른 문단으로 이어진 필드의 끝.
type Shape = (String, Vec<(usize, usize)>, Vec<usize>);

/// 본문 문단마다의 모습.
fn shape(core: &DocumentCore) -> Vec<Shape> {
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

/// `cmds`를 하나씩 하고 저장한 문서의 모습. 저장본도 화면과 같고, 시작 표지가 끝 표지보다 앞이고, 되돌리면 받은 바이트여야 한다.
fn edited(o: &[u8], cmds: &[EditCmd]) -> Result<Vec<Shape>, String> {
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
                let what = format!("{kind:?} {} {what}", if rest { "가운데" } else { "끝" });
                let run = |o: &[u8]| edited(o, cmds);
                let (want, got) = (run(&bare), run(&pen));
                if want != got {
                    bad.push(format!("{what}\n  형광펜 없이 {want:?}\n  형광펜 뒤 {got:?}"));
                }
            }
        }
    }
    assert!(bad.is_empty(), "{}가지\n{}", bad.len(), bad.join("\n"));
}

/// 최상위 문단마다의 XML.
fn units(b: &[u8]) -> Vec<String> {
    let x = section_xml(b);
    top_units(&x, "hp").expect("단위").into_iter().map(|r| x[r].to_string()).collect()
}

/// 문단 0의 필드들에 남은 안내문과 그 글자 모양.
fn guides(core: &DocumentCore) -> Vec<Option<(String, u32)>> {
    let fields = core.document().sections[0].paragraphs[0].controls.iter().filter_map(|c| if let Control::Field(f) = c { Some(f) } else { None });
    fields.map(|f| f.guide_residue.as_ref().map(|g| (g.text.clone(), g.char_shape_id))).collect()
}

/// 채우지 않은 누름틀은 형광펜 뒤에서도 빈 틀로 열린다. 안내문은 파일에 있는 글이므로, 고치지 않고 저장하면 받은 바이트이고 다른 문단만
/// 고쳐도 이 문단은 받은 바이트다.
#[test]
fn an_unfilled_slot_after_a_pen_opens_blank_and_keeps_its_guide() {
    for rest in [false, true] {
        let bare = plain(Kind::Blank, rest);
        let o = penned(&bare, PEN);
        let want = open_core(&bare).expect("열기");
        assert_eq!(guides(&want).iter().flatten().map(|g| g.0.as_str()).collect::<Vec<_>>(), [GUIDE]);
        let mut e = open(&o);
        let got = e.core_for_test();
        assert_eq!((shape(got), guides(got)), (shape(&want), guides(&want)));
        assert_eq!(ranges(&got.document().sections[0].paragraphs[0]), [(FROM as usize, FROM as usize)]);
        let slot = e.slot_from(None, None, false, true).expect("채울 곳").expect("빈 틀");
        assert_eq!((slot.start.clone(), slot.filled), (at(0, FROM), false));
        assert!(!e.pos_locked_for_test(&at(0, FROM)).expect("잠금"));
        assert!(save(&mut e).expect("저장") == o);

        e.apply(&[EditCmd::InsertText { at: at(1, 0), text: "고친 ".into() }], NOW).expect("고치기");
        let out = save(&mut e).expect("저장");
        assert_eq!(units(&out)[0], units(&o)[0]);
        assert_ne!(units(&out)[1], units(&o)[1]);
    }
}

/// 형광펜 뒤의 빈 누름틀을 채우고, 비우고, 곁을 고친다. 답은 형광펜이 없는 같은 문서와 같다.
#[test]
fn a_blank_slot_after_a_pen_is_filled_like_one_without() {
    let text = |at: TextPos, text: &str| EditCmd::InsertText { at, text: text.into() };
    let cut = |a, b| EditCmd::DeleteRange { from: at(0, a), to: at(0, b) };
    let fill = || text(at(0, FROM), "홍길동");
    let cases: Vec<(&str, Vec<EditCmd>)> = vec![
        ("채우기", vec![fill()]),
        ("채우고 더 치기", vec![fill(), text(at(0, FROM + 3), " 드림")]),
        ("채우고 한 글자 지우기", vec![fill(), cut(FROM + 2, FROM + 3)]),
        ("채우고 비우기", vec![fill(), cut(FROM, FROM + 3)]),
        ("채우고 뒤에서 나누기", vec![fill(), EditCmd::SplitParagraph { at: at(0, FROM + 3) }]),
        ("앞에 넣기", vec![text(at(0, 0), "앞 ")]),
        ("형광펜 글 지우기", vec![cut(3, 5)]),
        ("형광펜과 틀 사이에서 나누기", vec![EditCmd::SplitParagraph { at: at(0, 6) }]),
        ("다음 문단 합치기", vec![EditCmd::JoinWithPrevious { at: at(1, 0) }]),
        ("뒤 문단 고치기", vec![text(at(1, 0), "앞 ")]),
    ];
    let mut bad = Vec::new();
    for rest in [false, true] {
        let bare = plain(Kind::Blank, rest);
        for (what, cmds) in &cases {
            let (want, got) = (edited(&bare, cmds), edited(&penned(&bare, PEN), cmds));
            if want != got || want.is_err() {
                bad.push(format!("{} {what}\n  형광펜 없이 {want:?}\n  형광펜 뒤 {got:?}", if rest { "가운데" } else { "끝" }));
            }
        }
    }
    assert!(bad.is_empty(), "{}가지\n{}", bad.len(), bad.join("\n"));
}

/// 안내문을 걷지 않는 자리: 안내문에 칠한 형광펜은 걷은 뒤 어디에 적을지 알 수 없으므로 글로 둔다. 자리는 바르고 받은 바이트로 저장된다.
/// 형광펜이 이름표와 누름틀을 함께 덮으면 표지가 틀의 밖이라 걷는다.
#[test]
fn a_highlighted_guide_stays_as_text() {
    let bare = plain(Kind::Blank, true);
    let o = with_section(&bare, |x| x.replace(&format!("<hp:t>{GUIDE}</hp:t>"), &format!("<hp:t><hp:markpenBegin color=\"{COLOR}\"/>{GUIDE}<hp:markpenEnd/></hp:t>")));
    let mut e = open(&o);
    let n = GUIDE.chars().count();
    assert_eq!(ranges(&e.core_for_test().document().sections[0].paragraphs[0]), [(FROM as usize, FROM as usize + n)]);
    assert_eq!(guides(e.core_for_test()), [None]);
    assert!(save(&mut e).expect("저장") == o);

    let o = with_section(&bare, |x| {
        let x = x.replace("칠한 낱말과 ", &format!("칠한 <hp:markpenBegin color=\"{COLOR}\"/>낱말과 "));
        x.replace("을 잇는", "을<hp:markpenEnd/> 잇는")
    });
    let mut e = open(&o);
    let want = open_core(&bare).expect("열기");
    assert_eq!((shape(e.core_for_test()), guides(e.core_for_test())), (shape(&want), guides(&want)));
    let marks = e.core_for_test().document().sections[0].paragraphs[0].markpen_marks.iter().map(|m| m.char_idx).collect::<Vec<_>>();
    assert_eq!(marks, [3, FROM as usize + 1]);
    assert!(save(&mut e).expect("저장") == o);
    e.apply(&[EditCmd::InsertText { at: at(0, FROM), text: "홍길동".into() }], NOW).expect("채우기");
    let x = section_xml(&save(&mut e).expect("저장"));
    assert!(x.contains("을</hp:t><hp:t><hp:markpenEnd/></hp:t><hp:t> 잇는") || x.contains("을<hp:markpenEnd/> 잇는"), "{x}");
}

/// 형광펜보다 앞의 빈 누름틀은 rhwp가 안내문을 걷으며 형광펜의 자리를 두고 간다. 걷힌 만큼 당기므로 문단이 열려 있고, 다른 문단을 고쳐도 받은
/// 바이트로 남는다.
#[test]
fn a_paragraph_whose_guide_was_taken_before_the_pen_opens() {
    let mut doc = DocumentCore::new_empty();
    doc.create_blank_document_native().expect("빈 문서");
    doc.insert_text_native(0, 0, 0, "이름 과 칠한 낱말 뒤의 링크").expect("글");
    doc.split_paragraph_native(0, 0, 16, None).expect("나누기");
    doc.insert_text_native(0, 1, 0, "다음 문단").expect("글");
    doc.insert_hyperlink_native(&HyperlinkTarget::body(0, 0), 14, 16, "https://example.com").expect("링크");
    put_slot(&mut doc, &at(0, 3), GUIDE, GUIDE);
    let o = penned(&doc.export_hwpx_native().expect("내보내기"), PEN);
    let mut e = open(&o);
    for x in [0, 3, 8, 16] {
        assert!(!e.pos_locked_for_test(&at(0, x)).expect("잠금"), "{x}");
    }
    e.apply(&[EditCmd::InsertText { at: at(1, 0), text: "고친 ".into() }], NOW).expect("고치기");
    assert_eq!(units(&save(&mut e).expect("저장"))[0], units(&o)[0]);
    e.apply(&[EditCmd::InsertText { at: at(0, 0), text: "내 ".into() }], NOW).expect("고치기");
    assert_eq!(marked::written(&save(&mut e).expect("저장"), marked::Place::Body)[0], format!("내 이름 {{S{GUIDE}}}과 칠한 ①낱말② 뒤의 {{L링크}}"));
}

/// 형광펜보다 앞의 채운 누름틀을 비우면 저장본에는 안내문이 적히고, 다시 열 때 rhwp가 그것을 걷으며 형광펜의 자리를 두고 간다. 뒤에 다른 필드가
/// 있어도 저장되고, 값을 다시 채우거나 되돌려도 저장된다.
#[test]
fn a_slot_before_a_pen_can_be_emptied() {
    for link in [true, false] {
        let mut doc = DocumentCore::new_empty();
        doc.create_blank_document_native().expect("빈 문서");
        doc.insert_text_native(0, 0, 0, "이름 과 칠한 낱말 뒤의 링크").expect("글");
        if link {
            doc.insert_hyperlink_native(&HyperlinkTarget::body(0, 0), 14, 16, "https://example.com").expect("링크");
        }
        put_slot(&mut doc, &at(0, 3), GUIDE, "홍길동");
        let o = penned(&doc.export_hwpx_native().expect("내보내기"), PEN);
        let mut e = open(&o);
        e.apply(&[EditCmd::DeleteRange { from: at(0, 3), to: at(0, 6) }], NOW).expect("비우기");
        save(&mut e).expect("비운 저장");
        e.apply(&[EditCmd::InsertText { at: at(0, 3), text: "성춘향".into() }], NOW).expect("채우기");
        save(&mut e).expect("저장");
        while e.undo(NOW).expect("되돌리기").is_some() {}
        assert!(save(&mut e).expect("저장") == o);
    }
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
                let r = e.select(&at(0, i), &at(0, i + 1)).expect("선택").rects[0];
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
        for key in ["field_ranges: [", "orphan_field_ends: [", "guide_residue: ", "char_offsets: [", " char_count: "] {
            out.extend(all.split(key).skip(1).map(|x| format!("{key}{}", x.split([']', '}', '\n']).next().expect("끝"))));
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
    // 한 문단에 빈 틀 둘과 채운 틀 하나, 묶음 빈칸.
    let many = {
        let mut doc = DocumentCore::new_empty();
        doc.create_blank_document_native().expect("빈 문서");
        doc.insert_text_native(0, 0, 0, "이름 , 소속\u{A0} , 날짜  끝").expect("글");
        for (offset, guide, value) in [(16, "날짜", "오늘"), (10, "소속을 적으세요", "소속을 적으세요"), (3, "이름", "이름")] {
            put_slot(&mut doc, &at(0, offset), guide, value);
        }
        doc.export_hwpx_native().expect("내보내기")
    };
    let mut all: Vec<(String, Vec<u8>)> = vec![("메모와 링크".into(), memo_link_fixture(true)), ("영역".into(), zone_link_fixture(true).0), ("두 문단".into(), two), ("빈 양식".into(), form_fixture(true)), ("빈 틀 여럿".into(), many)];
    all.extend([SlotKind::Memo, SlotKind::Link, SlotKind::ClickHere].map(|k| (format!("{k:?}"), slot_fixture(true, k))));
    for (name, o) in &all {
        let want = places(&open_core(o).expect("열기"));
        assert!(want.iter().any(|x| x.contains("char_idx")), "{name}");
        for (before, inside, after) in [(1, 0, 0), (0, 1, 0), (1, 1, 1), (3, 2, 0), (0, 0, 2), (2, 0, 1)] {
            // 안내문에 칠한 형광펜은 `a_highlighted_guide_stays_as_text`가 본다.
            if name.starts_with("빈 ") && inside > 0 {
                continue;
            }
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
    found.sort();
    // 여는 것 하나와, 거기서 걷기 전의 문서를 다시 읽는 것 하나. 미리보기에 적을 글은 안내문이 걷히지 않은 문서에서 읽는다(화면에 쓰지 않는다).
    assert_eq!(found, ["preserve/preview.rs", "preserve/verify.rs", "preserve/verify.rs"], "open_core를 쓴다");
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

/// 형광펜이 안내문의 어느 경계에 걸려도, 표 칸이나 머리말에 그런 문단이 있다고 문서의 저장이 막히지 않는다. rhwp는 다시 내보낼 때 틀 안의 끝에 걸린 표지를 틀 뒤에
/// 적으므로, 받은 문단과 내보낸 문단에서 안내문을 달리 걷으면 표의 글이 갈린다.
#[test]
fn a_pen_on_the_edge_of_a_guide_does_not_stop_saving() {
    use marked::Place;
    const ALONE: &str = "가{B안내말}나";
    let mut bad = Vec::new();
    let mut seen = 0;
    let cells = [ALONE, "{B안내말}가{B성명}나", "가{B안내말}{L링}나", "{B안내말}"].map(|para| (Place::Cell, para));
    for (place, para) in cells.into_iter().chain([Place::Body, Place::Note, Place::Header].map(|place| (place, ALONE))) {
        // 표지를 놓을 수 있는 틈: 필드의 시작과 그 종류 사이는 뺀다.
        let c: Vec<char> = para.chars().collect();
        let gaps: Vec<usize> = (0..=c.len()).filter(|&i| i == 0 || c[i - 1] != '{').collect();
        for (n, &i) in gaps.iter().enumerate() {
            for &j in &gaps[n..] {
                let one = |r: std::ops::Range<usize>| c[r].iter().collect::<String>();
                let para = format!("{}①{}②{}", one(0..i), one(i..j), one(j..c.len()));
                let bytes = marked::build(place, true, &[&para, "딴 문단"]);
                let mut e = DocEngine::open(&bytes).expect("열기");
                let last = e.core_for_test().document().sections[0].paragraphs.len() as u32 - 1;
                seen += 1;
                for (name, cmd) in [
                    ("손대지 않고", None),
                    ("본문의 끝 문단을 고치고", Some(EditCmd::InsertText { at: at(last, 0), text: "딴 ".into() })),
                    ("같은 곳의 다른 문단을 고치고", Some(EditCmd::InsertText { at: place.at(1, 1), text: "딴 ".into() })),
                ] {
                    if let Some(cmd) = &cmd {
                        // 각주와 머리말은 한 문단이 잠기면 통째로 잠긴다.
                        let locked = |x: &EngineError| name.starts_with("같은 곳") && x.code == ErrorCode::PartLocked;
                        if let Some(x) = e.apply(std::slice::from_ref(cmd), NOW).err().filter(|x| !locked(x)) {
                            bad.push(format!("{place:?} {para} {name}: {x:?}"));
                        }
                    }
                    if let Err(x) = marked::save(&mut e) {
                        bad.push(format!("{place:?} {para} {name}: {x}"));
                    }
                }
                while e.undo(NOW).expect("되돌리기").is_some() {}
                if !marked::save(&mut e).is_ok_and(|x| x == bytes) {
                    bad.push(format!("{place:?} {para} 되돌리고"));
                }
            }
        }
    }
    assert!(bad.is_empty() && seen > 100, "{seen}개 가운데 {}: {bad:#?}", bad.len());
}
