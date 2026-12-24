//! 받은 문서의 메모(`doc_memos`)와 누른 자리의 링크(`doc_link_at`). 둘 다 읽기만 하며 문서를 바꾸지 않는다.
//! `cargo test -p bitgeul-core --all-features --test memo_link`
#![cfg(feature = "testkit")]

use std::time::Duration;

use bitgeul_core::commands::{dispatch, Core};
use bitgeul_core::engine::DocEngine;
use bitgeul_core::preserve::{merge, verify, verify_units, PreserveOptions};
use bitgeul_core::protocol::{CellStep, EditCmd, ErrorCode, TextPos};
use bitgeul_core::testkit::{edit_fixture, memo_link_fixture, paged_memo_fixture, zone_link_fixture, EditFixture};
use serde_json::{json, Value};

fn body(para: u32, offset: u32) -> TextPos {
    TextPos { section: 0, para, offset, cell: vec![] }
}

fn cell(cell: u32, offset: u32) -> TextPos {
    TextPos { section: 0, para: 1, offset, cell: vec![CellStep { control: 0, cell, para: 0 }] }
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

/// 글자 하나의 가운데(쪽, x, y).
fn middle(e: &mut DocEngine, at: &TextPos) -> (u32, f32, f32) {
    let sel = e.select(at, &TextPos { offset: at.offset + 1, ..at.clone() }).expect("선택");
    let r = sel.rects.first().expect("네모");
    (r.page, r.x + r.width / 2.0, r.y + r.height / 2.0)
}

fn link(e: &mut DocEngine, at: &TextPos) -> Option<String> {
    let (page, x, y) = middle(e, at);
    e.link_at(page, x, y).expect("링크")
}

#[test]
fn memos_come_in_order_with_their_place() {
    for hwpx in [false, true] {
        let o = memo_link_fixture(hwpx);
        let mut e = open(&o);
        let got = e.memos().expect("메모");
        let brief: Vec<_> = got.memos.iter().map(|m| (m.author.as_str(), m.text.as_str(), m.quote.as_str(), m.page)).collect();
        assert_eq!(brief, [("홍길동", "첫 메모\n둘째 줄", "메모", Some(0)), ("", "칸 메모", "칸2", Some(0))], "hwpx={hwpx}");
        assert_eq!((got.total, got.revision), (2, 0));
        let places: Vec<_> = got.memos.iter().map(|m| (m.start.clone(), m.end.clone())).collect();
        assert_eq!(places, [(Some(body(0, 0)), Some(body(0, 2))), (Some(cell(1, 0)), Some(cell(1, 2)))], "hwpx={hwpx}");
        // 자리는 고친 글을 따라간다.
        e.apply(&[EditCmd::InsertText { at: body(0, 4), text: "새 글".into() }], 0).expect("넣기");
        e.apply(&[EditCmd::SplitParagraph { at: body(4, 2) }], 0).expect("나누기");
        let again = e.memos().expect("메모");
        assert_eq!((again.revision, again.memos.len()), (2, 2));
        assert_eq!(again.memos, got.memos, "hwpx={hwpx}");
        e.undo(0).unwrap();
        e.undo(0).unwrap();
        assert!(save(&mut e) == o, "hwpx={hwpx}: 되돌린 저장본");
    }
}

fn para<'a>(e: &'a DocEngine, at: &TextPos) -> &'a rhwp::model::paragraph::Paragraph {
    let host = &e.core_for_test().document().sections[0].paragraphs[at.para as usize];
    let Some(step) = at.cell.first() else { return host };
    let rhwp::model::control::Control::Table(t) = &host.controls[step.control as usize] else { panic!("표") };
    &t.cells[step.cell as usize].paragraphs[step.para as usize]
}

/// 링크와 메모 안에서 문단을 나누고 줄을 나눠도 되돌리면 받은 파일이다.
#[test]
fn splitting_inside_a_link_or_memo_is_undone() {
    let mut bad = Vec::new();
    for hwpx in [false, true] {
        let o = memo_link_fixture(hwpx);
        for head in [body(3, 0), body(0, 0), cell(1, 0), cell(3, 0)] {
            let n = para(&open(&o), &head).text.chars().count() as u32;
            for k in 0..=n {
                for brk in [false, true] {
                    let mut e = open(&o);
                    let at = TextPos { offset: k, ..head.clone() };
                    let cmd = if brk { EditCmd::InsertText { at: at.clone(), text: "\n".into() } } else { EditCmd::SplitParagraph { at: at.clone() } };
                    if e.apply(&[cmd], 0).is_err() {
                        bad.push(format!("거절 hwpx={hwpx} {head:?} {k} {brk}"));
                        continue;
                    }
                    e.undo(0).unwrap();
                    if save(&mut e) != o {
                        bad.push(format!("다름 hwpx={hwpx} {head:?} {k} {brk}"));
                    }
                }
            }
        }
    }
    assert!(bad.is_empty(), "{bad:#?}");
}

/// 쪽의 맨 위 문단과 여러 쪽에 걸친 표의 칸: 적힌 쪽이 그 글이 그려진 쪽이다. 쪽을 재도 들어온 쪽과 문서는 그대로다.
#[test]
fn the_page_of_a_memo_is_where_its_text_is_drawn() {
    for hwpx in [false, true] {
        let o = paged_memo_fixture(hwpx);
        let mut e = open(&o);
        let got = e.memos().expect("메모").memos;
        let pages: Vec<_> = got.iter().map(|m| (m.text.clone(), m.page)).collect();
        let drawn: Vec<_> = got.iter().map(|m| (m.text.clone(), Some(middle(&mut e, m.start.as_ref().expect("자리")).0))).collect();
        assert_eq!(pages, drawn, "hwpx={hwpx}");
        let brief: Vec<_> = pages.iter().map(|(t, p)| (t.as_str(), p.expect("쪽"))).collect();
        assert_eq!(brief[..3], [("첫 쪽", 0), ("새 쪽의 첫 문단", 1), ("표의 첫 줄", 1)], "hwpx={hwpx}");
        assert!(brief[3].0 == "표의 끝 줄" && brief[3].1 >= 3, "hwpx={hwpx}: {brief:?}");
        assert_eq!(e.revision(), 0);
        assert!(save(&mut e) == o, "hwpx={hwpx}");
    }
}

#[test]
fn a_document_without_memos_says_none() {
    let mut e = open(&edit_fixture(EditFixture::Table));
    let got = e.memos().expect("메모");
    assert_eq!((got.total, got.memos.len()), (0, 0));
}

#[test]
fn a_link_is_found_on_its_letters_only() {
    for hwpx in [false, true] {
        let mut e = open(&memo_link_fixture(hwpx));
        let web = Some("https://example.com/길?a=1");
        for o in 0..4 {
            assert_eq!(link(&mut e, &body(3, o)).as_deref(), web, "hwpx={hwpx} 글자 {o}");
        }
        assert_eq!(link(&mut e, &body(3, 4)), None, "hwpx={hwpx}: 링크 뒤 글자");
        assert_eq!(link(&mut e, &body(3, 7)).as_deref(), Some("file:///home/a.hwp"), "hwpx={hwpx}");
        assert_eq!(link(&mut e, &cell(3, 0)).as_deref(), Some("mailto:a@example.com"), "hwpx={hwpx}: 칸");
        // 메모가 걸린 글과 링크가 없는 글.
        assert_eq!((link(&mut e, &body(0, 0)), link(&mut e, &cell(0, 0)), link(&mut e, &body(4, 0))), (None, None, None), "hwpx={hwpx}");
        // 링크 줄의 오른쪽 빈 곳과 쪽 밖.
        let (page, _, y) = middle(&mut e, &body(3, 0));
        for (x, y) in [(700.0, y), (-5.0, y), (f32::NAN, y), (f32::INFINITY, y), (100.0, 1.0e9)] {
            assert_eq!(e.link_at(page, x, y).expect("링크"), None, "hwpx={hwpx} {x} {y}");
        }
        assert_eq!(e.link_at(99, 1.0, 1.0).expect_err("없는 쪽").code, ErrorCode::PageOutOfRange);
        assert_eq!(e.revision(), 0);
    }
}

/// rhwp의 링크 목록이 빼는 주소(빈칸, `@` 앞머리, 역빗금)도 본문과 칸에서 찾는다. 열지 말지는 `link::describe`가 정한다.
#[test]
fn odd_addresses_in_the_body_are_found_too() {
    use rhwp::model::control::{Control, Field};
    fn link_field(p: &mut rhwp::model::paragraph::Paragraph) -> &mut Field {
        p.controls.iter_mut().find_map(|c| if let Control::Field(f) = c { Some(f) } else { None }).expect("링크 필드")
    }
    for hwpx in [false, true] {
        for (command, address) in [
            ("http\\://www.example.go.kr/자료/2026 계획.pdf;1;0;0;", "http://www.example.go.kr/자료/2026 계획.pdf"),
            ("https\\://믿을.곳@다른.곳/;1;0;0;", "https://믿을.곳@다른.곳/"),
            ("https\\://example.com\\\\a;1;0;0;", "https://example.com\\a"),
        ] {
            let mut core = rhwp::DocumentCore::from_bytes(&memo_link_fixture(false)).expect("열기");
            let sec = &mut core.document_mut().sections[0];
            sec.raw_stream = None;
            link_field(&mut sec.paragraphs[3]).command = command.into();
            let Some(Control::Table(t)) = sec.paragraphs[1].controls.first_mut() else { panic!("표") };
            link_field(&mut t.cells[3].paragraphs[0]).command = command.into();
            core.refresh_section_native(0).expect("조판");
            let o = if hwpx { core.export_hwpx_native() } else { core.export_hwp_native() }.expect("내보내기");
            let mut e = open(&o);
            for at in [body(3, 0), body(3, 3), cell(3, 0), cell(3, 1)] {
                assert_eq!(link(&mut e, &at).as_deref(), Some(address), "hwpx={hwpx} {at:?}");
            }
            for at in [body(3, 4), body(4, 0), cell(0, 0)] {
                assert_eq!(link(&mut e, &at), None, "hwpx={hwpx} {address} {at:?}");
            }
            assert_eq!(e.revision(), 0);
        }
    }
}

/// 머리말·꼬리말·각주(칸의 각주까지)의 링크도 글자 위에서만 찾는다. 찾아도 들어온 쪽과 문서는 그대로다.
#[test]
fn links_outside_the_body_are_found_too() {
    for hwpx in [false, true] {
        let (o, spots) = zone_link_fixture(hwpx);
        let mut e = open(&o);
        for (i, spot) in spots.iter().enumerate() {
            let head = spot.find(e.core_for_test());
            let last = para_in(&e, &head).chars().count() as u32 - 1;
            let at = |offset| TextPos { offset, ..head.clone() };
            assert_eq!(link(&mut e, &at(last)), Some(format!("https://example.com/{i}")), "hwpx={hwpx} {spot:?}");
            assert_eq!(link(&mut e, &at(last - 1)), None, "hwpx={hwpx} {spot:?}: 링크 앞 글자");
            let (page, x, y) = middle(&mut e, &at(last));
            assert_eq!(e.link_at(page, x + 200.0, y).expect("링크"), None, "hwpx={hwpx} {spot:?}: 줄 오른쪽");
        }
        assert_eq!(e.revision(), 0);
        assert!(save(&mut e) == o, "hwpx={hwpx}");
    }
}

/// 그 자리 문단의 글.
fn para_in(e: &DocEngine, at: &TextPos) -> String {
    use rhwp::model::control::Control;
    let mut p = &e.core_for_test().document().sections[0].paragraphs[at.para as usize];
    for step in &at.cell {
        let paras = match &p.controls[step.control as usize] {
            Control::Table(t) => &t.cells[step.cell as usize].paragraphs,
            Control::Header(h) => &h.paragraphs,
            Control::Footer(f) => &f.paragraphs,
            Control::Footnote(n) => &n.paragraphs,
            c => panic!("글 자리가 아니다: {c:?}"),
        };
        p = &paras[step.para as usize];
    }
    p.text.clone()
}

fn open_in(core: &Core, name: &str) -> String {
    let sum = dispatch(core, "doc_open_path", json!({ "path": name })).unwrap();
    let id = sum["docId"].as_str().unwrap().to_string();
    core.docs.wait_settled(&id, Duration::from_secs(20)).unwrap();
    id
}

fn link_of(core: &Core, id: &str, para: u32, offset: u32) -> Value {
    let pos = |o: u32| json!({ "section": 0, "para": para, "offset": o, "cell": [] });
    let sel = dispatch(core, "doc_select", json!({ "docId": id, "anchor": pos(offset), "focus": pos(offset + 1) })).unwrap();
    let r = &sel["rects"][0];
    let at = |k: &str, half: &str| r[k].as_f64().unwrap() + r[half].as_f64().unwrap() / 2.0;
    dispatch(core, "doc_link_at", json!({ "docId": id, "page": r["page"], "x": at("x", "width"), "y": at("y", "height") })).unwrap()
}

/// 명령의 답: 열 수 있는 주소는 `url`이 따로 오고, 파일 주소는 오지 않는다. 원본 바이트는 그대로다.
#[test]
fn commands_answer_and_never_change_the_document() {
    let dir = tempfile::tempdir().unwrap();
    for (name, hwpx) in [("a.hwp", false), ("a.hwpx", true)] {
        std::fs::write(dir.path().join(name), memo_link_fixture(hwpx)).unwrap();
    }
    let core = Core::with_fixture_root(dir.path().to_path_buf());
    for (name, hwpx) in [("a.hwp", false), ("a.hwpx", true)] {
        let id = open_in(&core, name);
        let v = dispatch(&core, "doc_memos", json!({ "docId": id })).unwrap();
        assert_eq!((&v["docId"], &v["total"], &v["memos"][0]["author"]), (&json!(id), &json!(2), &json!("홍길동")));
        assert_eq!(link_of(&core, &id, 3, 0), json!({ "address": "https://example.com/길?a=1", "url": "https://example.com/%EA%B8%B8?a=1", "host": "example.com", "odd": false }));
        assert_eq!(link_of(&core, &id, 3, 7), json!({ "address": "file:///home/a.hwp", "url": null, "host": null, "odd": false }));
        assert!(link_of(&core, &id, 0, 0).is_null());
        assert!(dispatch(&core, "doc_undo", json!({ "docId": id })).unwrap().is_null());
        dispatch(&core, "doc_flush", json!({ "docId": id })).unwrap();
        assert!(std::fs::read(dir.path().join(name)).unwrap() == memo_link_fixture(hwpx), "{name}");
    }
    assert_eq!(dispatch(&core, "doc_memos", json!({})).unwrap_err().code, ErrorCode::BadArgs);
    assert_eq!(dispatch(&core, "doc_link_at", json!({ "docId": "d1" })).unwrap_err().code, ErrorCode::BadArgs);
}

/// 마크다운의 링크도 글자 위에서만 찾는다. 원문의 이스케이프는 푼다. 메모는 없다.
#[test]
fn markdown_links_are_found_too() {
    let dir = tempfile::tempdir().unwrap();
    let md = "앞 [가나](https://example.com/a?b=1&amp;c=2 \"제목\") 뒤 [다](<../b c.md>)\n\n링크 없음\n";
    std::fs::write(dir.path().join("a.md"), md).unwrap();
    let core = Core::with_fixture_root(dir.path().to_path_buf());
    let id = open_in(&core, "a.md");
    let url = "https://example.com/a?b=1&c=2";
    for o in [2, 3] {
        assert_eq!(link_of(&core, &id, 0, o), json!({ "address": url, "url": url, "host": "example.com", "odd": false }), "{o}");
    }
    assert_eq!(link_of(&core, &id, 0, 7), json!({ "address": "../b c.md", "url": null, "host": null, "odd": false }));
    for (p, o) in [(0, 0), (0, 1), (0, 4), (0, 5), (1, 0)] {
        assert!(link_of(&core, &id, p, o).is_null(), "{p}:{o}");
    }
    assert_eq!(dispatch(&core, "doc_memos", json!({ "docId": id })).unwrap()["total"], json!(0));
}
