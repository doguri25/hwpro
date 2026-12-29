//! 글상자 만들기와 크기·자리·배치 바꾸기, 지우기(`InsertBox`, `SetPicture`, `DeletePicture`): 저장한 파일을 다시 연 글과 모든 쪽의 그림이 화면과
//! 같은지, 되돌리면 받은 파일과 바이트까지 같은지.
//! `cargo test -p bitgeul-core --all-features --test box_make`
#![cfg(feature = "testkit")]

use std::path::Path;
use std::sync::mpsc::sync_channel;
use std::sync::Arc;
use std::time::Duration;

use bitgeul_core::config::CoreConfig;
use bitgeul_core::engine::DocEngine;
use bitgeul_core::preserve::text_walk;
use bitgeul_core::protocol::{DocStatus, EditCmd, ErrorCode, PicItem, PicRef, Placement, SaveState, TextPos};
use bitgeul_core::session::DocManager;
use bitgeul_core::testkit::{box_fixture, edit_fixture, marked, picture_fixture, BoxSpot, EditFixture};

const LONG: Duration = Duration::from_secs(60);
const PLACEMENTS: [Placement; 3] = [Placement::Inline, Placement::Wrap, Placement::Front];
/// 60mm × 25mm.
const SIZE: (u32, u32) = (17_008, 7_087);

fn at(para: u32, offset: u32) -> TextPos {
    TextPos { section: 0, para, offset, cell: vec![] }
}

fn insert(at: TextPos, placement: Placement) -> EditCmd {
    EditCmd::InsertBox { at, width: SIZE.0, height: SIZE.1, placement }
}

fn set(target: &PicRef) -> EditCmd {
    EditCmd::SetPicture { target: target.clone(), width: None, height: None, natural: false, dx: 0, dy: 0, placement: None }
}

/// 쪽마다 그려진 것. 자리의 셈 순서에 따라 갈리는 끝자리(1e-13px)는 보지 않는다.
fn svgs(e: &mut DocEngine) -> Vec<String> {
    let round = |svg: &str| {
        let number = |c: char| c.is_ascii_digit() || c == '.';
        let mut out = String::with_capacity(svg.len());
        let mut rest = svg;
        while let Some(i) = rest.find(number) {
            let end = rest[i..].find(|c| !number(c)).map_or(rest.len(), |n| i + n);
            let word = &rest[i..end];
            out.push_str(&rest[..i]);
            match word.parse::<f64>().ok().filter(|_| word.contains('.')) {
                Some(v) => out.push_str(format!("{v:.3}").trim_end_matches('0').trim_end_matches('.')),
                None => out.push_str(word),
            }
            rest = &rest[end..];
        }
        out + rest
    };
    (0..e.page_count()).map(|p| round(&e.render_svg(p).unwrap())).collect()
}

/// 문서의 글상자들(첫 쪽부터).
fn boxes(e: &mut DocEngine) -> Vec<PicItem> {
    let pages: Vec<u32> = (0..e.page_count().min(8)).collect();
    e.pictures(&pages).unwrap().pages.into_iter().flat_map(|p| p.pictures).filter(|p| p.boxed).collect()
}

/// 넣고, 그 안에 글을 친다. 글상자의 자리를 준다.
fn made(e: &mut DocEngine, at: TextPos, placement: Placement) -> PicRef {
    let r = e.apply(&[insert(at.clone(), placement)], marked::NOW).unwrap();
    let target = r.picture.expect("글상자 자리");
    let inside = r.caret.pos.clone();
    assert_eq!((inside.para, inside.offset, inside.cell.len(), inside.cell[0].control), (at.para, 0, 1, target.control), "커서가 글상자 안에 선다");
    e.apply(&[EditCmd::InsertText { at: inside, text: "상자에 적은 글".into() }], marked::NOW + 5_000).unwrap();
    target
}

/// 저장하고 다시 연 것이 화면과 같은가.
fn saved_as_seen(e: &mut DocEngine) -> Result<DocEngine, String> {
    let (text, before) = (text_walk(e.core_for_test()), svgs(e));
    let out = marked::save(e)?;
    let mut again = DocEngine::open(&out).map_err(|x| format!("{x:?}"))?;
    if text_walk(again.core_for_test()) != text {
        return Err("글이 다름".into());
    }
    let after = svgs(&mut again);
    if after.len() != before.len() {
        return Err(format!("쪽 수: 저장본 {}, 화면 {}", after.len(), before.len()));
    }
    match (0..after.len()).find(|&p| after[p] != before[p]) {
        Some(p) => Err(format!("{p}쪽 그림이 다름")),
        None => Ok(again),
    }
}

#[test]
fn a_new_box_is_typed_saved_and_undone() {
    let mut failed = Vec::new();
    for hwpx in [false, true] {
        for (name, bytes) in [("글", if hwpx { bitgeul_core::testkit::edit_fixture_hwpx(EditFixture::LongParagraph) } else { edit_fixture(EditFixture::LongParagraph) }), ("그림과 표", picture_fixture(hwpx))] {
            for placement in PLACEMENTS {
                for spot in [at(1, 0), at(1, 2)] {
                    let what = format!("hwpx {hwpx} {name} {placement:?} {}", spot.offset);
                    let mut e = DocEngine::open(&bytes).unwrap();
                    let was = svgs(&mut e);
                    let target = made(&mut e, spot, placement);
                    let list = boxes(&mut e);
                    let it = list.iter().find(|b| b.at == target).unwrap_or_else(|| panic!("{what}: 목록에 없음"));
                    assert_eq!((it.placement, it.natural, it.locked), (placement, None, false), "{what}");
                    assert!((it.width - 226.8).abs() < 1.0 && (it.height - 94.5).abs() < 1.0, "{what}: {}×{}", it.width, it.height);
                    match saved_as_seen(&mut e) {
                        Ok(mut again) => {
                            let same = boxes(&mut again).into_iter().find(|b| b.at == target).expect("저장본의 글상자");
                            assert_eq!((same.placement, same.width, same.height), (placement, it.width, it.height), "{what}");
                        }
                        Err(why) => failed.push(format!("{what}: {why}")),
                    }
                    e.undo(marked::NOW).unwrap();
                    e.undo(marked::NOW).unwrap();
                    assert_eq!(svgs(&mut e), was, "{what}: 되돌린 화면");
                    assert_eq!(marked::save(&mut e).unwrap(), bytes, "{what}: 되돌리면 받은 파일 그대로");
                }
            }
        }
    }
    assert!(failed.is_empty(), "{}", failed.join("\n"));
}

#[test]
fn a_box_is_moved_resized_placed_and_deleted() {
    let mut failed = Vec::new();
    for hwpx in [false, true] {
        let bytes = picture_fixture(hwpx);
        for placement in PLACEMENTS {
            let mut e = DocEngine::open(&bytes).unwrap();
            let target = made(&mut e, at(7, 1), placement);
            let steps: Vec<(&str, EditCmd)> = vec![
                ("크기", match set(&target) { EditCmd::SetPicture { target, natural, dx, dy, placement, .. } => EditCmd::SetPicture { target, width: Some(20_000), height: Some(12_000), natural, dx, dy, placement }, _ => unreachable!() }),
                ("글 앞으로", match set(&target) { EditCmd::SetPicture { target, .. } => EditCmd::SetPicture { target, width: None, height: None, natural: false, dx: 0, dy: 0, placement: Some(Placement::Front) }, _ => unreachable!() }),
                ("옮기기", match set(&target) { EditCmd::SetPicture { target, .. } => EditCmd::SetPicture { target, width: None, height: None, natural: false, dx: 3_000, dy: 6_000, placement: None }, _ => unreachable!() }),
                ("글자처럼", match set(&target) { EditCmd::SetPicture { target, .. } => EditCmd::SetPicture { target, width: None, height: None, natural: false, dx: 0, dy: 0, placement: Some(Placement::Inline) }, _ => unreachable!() }),
                ("지우기", EditCmd::DeletePicture { target: target.clone() }),
            ];
            let mut was = boxes(&mut e);
            for (name, cmd) in steps {
                let what = format!("hwpx {hwpx} {placement:?} {name}");
                e.apply(&[cmd], marked::NOW).unwrap_or_else(|x| panic!("{what}: {x:?}"));
                let now = boxes(&mut e);
                match name {
                    "크기" => assert!((now[0].width - 266.7).abs() < 1.0 && (now[0].height - 160.0).abs() < 1.0, "{what}: {now:?}"),
                    "옮기기" => assert!((now[0].x - was[0].x - 40.0).abs() < 0.6 && (now[0].y - was[0].y - 80.0).abs() < 0.6, "{what}: {was:?} → {now:?}"),
                    "지우기" => assert!(now.is_empty(), "{what}"),
                    _ => {}
                }
                if let Err(why) = saved_as_seen(&mut e) {
                    failed.push(format!("{what}: {why}"));
                }
                was = now;
            }
            while e.undo(marked::NOW).unwrap().is_some() {}
            assert_eq!(marked::save(&mut e).unwrap(), bytes, "hwpx {hwpx} {placement:?}: 모두 되돌림");
        }
    }
    assert!(failed.is_empty(), "{}", failed.join("\n"));
}

/// 받은 문서의 글상자도 고르고 옮기고 지운다. 묶음 안의 것과 칸 안의 것은 목록에 없다.
#[test]
fn received_boxes_can_be_moved() {
    for hwpx in [false, true] {
        let bytes = box_fixture(hwpx, false);
        let mut e = DocEngine::open(&bytes).unwrap();
        let list = boxes(&mut e);
        let spot = |s: BoxSpot| s.find(e.core_for_test());
        let paras: Vec<u32> = list.iter().map(|b| b.at.para).collect();
        for s in [BoxSpot::Plain, BoxSpot::WithTable, BoxSpot::Inline] {
            assert!(paras.contains(&spot(s).para), "hwpx {hwpx} {s:?}: {paras:?}");
        }
        assert!(!paras.contains(&spot(BoxSpot::GroupFirst).para), "묶음은 통째로 다루지 않는다: {paras:?}");
        assert!(list.iter().all(|b| b.at.cell.is_empty() && !b.locked));
        let plain = list.iter().find(|b| b.at.para == spot(BoxSpot::Plain).para).unwrap().clone();
        let mv = EditCmd::SetPicture { target: plain.at.clone(), width: None, height: None, natural: false, dx: 1_500, dy: 1_500, placement: None };
        e.apply(&[mv], marked::NOW).unwrap();
        saved_as_seen(&mut e).unwrap_or_else(|why| panic!("hwpx {hwpx}: {why}"));
        e.undo(marked::NOW).unwrap();
        assert_eq!(marked::save(&mut e).unwrap(), bytes);
        // 원래 크기는 그림에만 있다.
        let natural = EditCmd::SetPicture { target: plain.at.clone(), width: None, height: None, natural: true, dx: 0, dy: 0, placement: None };
        assert_eq!(e.apply(&[natural], marked::NOW).unwrap_err().code, ErrorCode::BadPosition);
        // 글상자 도형이 rhwp가 다르게 쓰는 것이면 글만 고칠 수 있다.
        let mut e = DocEngine::open(&box_fixture(hwpx, true)).unwrap();
        assert!(boxes(&mut e).iter().any(|b| b.locked), "hwpx {hwpx}");
    }
}

#[test]
fn boxes_go_only_into_the_body() {
    let mut e = DocEngine::open(&picture_fixture(false)).unwrap();
    let cell = TextPos { cell: vec![bitgeul_core::protocol::CellStep { control: 0, cell: 0, para: 0 }], ..at(6, 0) };
    assert_eq!(e.apply(&[insert(cell, Placement::Front)], 0).unwrap_err().code, ErrorCode::BadPosition);
    let small = EditCmd::InsertBox { at: at(1, 0), width: 100, height: 5_000, placement: Placement::Front };
    assert_eq!(e.apply(&[small], 0).unwrap_err().code, ErrorCode::BadPosition);
    assert_eq!(e.revision(), 0);
}

fn manager(data: &Path) -> DocManager {
    DocManager::with_config(Arc::new(CoreConfig::new(data.to_path_buf())))
}

/// 제품의 저장 길 전부(문서 관리자)로도 저장된다.
#[test]
fn a_new_box_is_saved_by_the_manager() {
    for hwpx in [false, true] {
        let (dir, data) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let path = dir.path().join(if hwpx { "상자.hwpx" } else { "상자.hwp" });
        std::fs::write(&path, picture_fixture(hwpx)).unwrap();
        let m = manager(data.path());
        let id = m.open_path(&path).doc_id;
        assert!(matches!(m.wait_settled(&id, LONG).unwrap().status, DocStatus::Ready { .. }));
        let r = m.edit(&id, vec![insert(at(5, 1), Placement::Wrap)]).unwrap();
        m.edit(&id, vec![EditCmd::InsertText { at: r.caret.pos, text: "상자 글".into() }]).unwrap();
        assert_eq!(m.save_now(&id).unwrap(), SaveState::Saved, "hwpx {hwpx}");
        let (tx, rx) = sync_channel(1);
        m.engine_for_test(&id, move |e: &mut DocEngine| tx.send(text_walk(e.core_for_test())).unwrap()).unwrap();
        let saved = DocEngine::open(&std::fs::read(&path).unwrap()).unwrap();
        assert_eq!(text_walk(saved.core_for_test()), rx.recv().unwrap());
    }
}
