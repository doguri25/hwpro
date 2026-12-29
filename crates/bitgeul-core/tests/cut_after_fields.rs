//! 채운 누름틀 뒤에 그림, 글상자, 표를 넣었다 지워도 앞의 필드가 밀리지 않고 저장되는가(`engine/cut_slot.rs`).
//! `cargo test -p bitgeul-core --all-features --test cut_after_fields`
#![cfg(feature = "testkit")]

use bitgeul_core::engine::DocEngine;
use bitgeul_core::protocol::{CharProps, EditCmd, PicRef, Placement, TextPos};
use bitgeul_core::testkit::{edit_fixture, png_bytes, EditFixture};

fn at(offset: u32) -> TextPos {
    TextPos { section: 0, para: 0, offset, cell: vec![] }
}

fn save(e: &mut DocEngine) -> Result<Vec<u8>, String> {
    let snap = e.export_for_save().map_err(|e| format!("내보내기 {e:?}"))?;
    let bytes = snap.merged().map_err(|e| format!("병합 {e:?}"))?;
    snap.check(&bytes).map_err(|e| format!("검사 {e:?}"))?;
    Ok(bytes)
}

/// 첫 문단이 "가〔하나〕나다라〔둘값〕마"인 문서. "라"와 "마"는 굵다.
fn doc(hwpx: bool) -> Vec<u8> {
    let mut e = DocEngine::open(&edit_fixture(EditFixture::Plain { pages: 1 })).unwrap();
    let n = e.core_for_test().document().sections[0].paragraphs[0].text.chars().count() as u32;
    e.apply(&[EditCmd::DeleteRange { from: at(0), to: at(n) }], 0).unwrap();
    e.apply(&[EditCmd::InsertText { at: at(0), text: "가나다라마".into() }], 10_000).unwrap();
    let core = e.core_mut_for_test();
    core.insert_click_here_field_at(0, 0, 4, "둘째", "", "둘", true).unwrap();
    core.insert_click_here_field_at(0, 0, 1, "첫째", "", "하나", true).unwrap();
    let bytes = if hwpx { core.export_hwpx_native() } else { core.export_hwp_native() }.unwrap();
    let mut e = DocEngine::open(&bytes).unwrap();
    e.apply(&[EditCmd::InsertText { at: at(4), text: "둘값".into() }], 20_000).unwrap();
    e.apply(&[EditCmd::InsertText { at: at(1), text: "하나".into() }], 30_000).unwrap();
    let bold = CharProps { bold: Some(true), ..CharProps::default() };
    e.apply(&[EditCmd::FormatChars { start: at(5), end: at(6), props: bold.clone() }], 40_000).unwrap();
    e.apply(&[EditCmd::FormatChars { start: at(8), end: at(9), props: bold }], 50_000).unwrap();
    save(&mut e).unwrap()
}

#[test]
fn a_deleted_object_leaves_the_fields_before_it_alone() {
    for hwpx in [false, true] {
        let bytes = doc(hwpx);
        assert_eq!(DocEngine::open(&bytes).unwrap().core_for_test().document().sections[0].paragraphs[0].text, "가하나나다라둘값마");
        for what in ["그림", "글상자", "표"] {
            for offset in 0..=9 {
                let said = format!("hwpx {hwpx} {what} {offset}");
                let mut e = DocEngine::open(&bytes).unwrap();
                let shape = |e: &DocEngine| {
                    let p = &e.core_for_test().document().sections[0].paragraphs[0];
                    let looks: Vec<_> = p.char_shapes.iter().map(|s| (s.start_pos, s.char_shape_id)).collect();
                    (p.text.clone(), p.char_offsets.clone(), looks, p.line_segs.iter().map(|l| l.text_start).collect::<Vec<_>>())
                };
                let was = shape(&e);
                let make = match what {
                    "그림" => {
                        let name = e.put_picture(png_bytes(20, 20)).unwrap().name;
                        EditCmd::InsertPicture { at: at(offset), name, width: None, height: None, placement: Placement::Inline }
                    }
                    "글상자" => EditCmd::InsertBox { at: at(offset), width: 5_000, height: 2_000, placement: Placement::Inline },
                    _ => EditCmd::TableCreate { at: at(offset), rows: 1, cols: 1 },
                };
                // 필드 안에는 표를 넣지 못한다.
                let Ok(made) = e.apply(&[make], 60_000) else {
                    assert_eq!((what, matches!(offset, 1..=3 | 6..=8)), ("표", true), "{said}");
                    continue;
                };
                save(&mut e).unwrap_or_else(|x| panic!("{said}: 넣은 뒤 {x}"));
                let drop = match (made.picture, made.caret.pos.cell.first()) {
                    (Some(target), _) if what != "표" => EditCmd::DeletePicture { target },
                    (_, Some(step)) => {
                        let table = PicRef { section: 0, para: made.caret.pos.para, cell: vec![], control: step.control };
                        EditCmd::TableDelete { table }
                    }
                    other => panic!("{said}: {other:?}"),
                };
                e.apply(&[drop], 70_000).unwrap();
                if what != "표" {
                    assert_eq!(shape(&e), was, "{said}");
                }
                let out = save(&mut e).unwrap_or_else(|x| panic!("{said}: 지운 뒤 {x}"));
                if what != "표" {
                    assert_eq!(shape(&DocEngine::open(&out).unwrap()), was, "{said}: 저장본");
                    assert!(!hwpx || out == bytes, "{said}: 지우면 받은 파일 그대로");
                }
                while e.undo(80_000).unwrap().is_some() {}
                assert_eq!(save(&mut e).unwrap(), bytes, "{said}: 되돌림");
            }
        }
    }
}
