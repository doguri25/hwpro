//! 글상자 만들기와 크기·자리·배치, 선과 배경 바꾸기, 지우기(`InsertBox`, `SetPicture`, `SetBox`, `DeletePicture`): 저장한 파일을 다시 연 글과 모든 쪽의 그림이 화면과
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
use bitgeul_core::protocol::{
    BorderLine, BoxEdge, BoxFill, BoxLook, CellStep, DocStatus, EditCmd, ErrorCode, LineStyle, PicItem, PicRef, Placement, SaveState, TextPos,
};
use bitgeul_core::session::DocManager;
use bitgeul_core::testkit::{box_fixture, edit_fixture, edit_fixture_hwpx, marked, picture_fixture, BoxSpot, EditFixture};
use rhwp::model::control::Control;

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
    let (step, outer) = inside.cell.split_last().unwrap();
    assert_eq!((inside.para, inside.offset, outer, step.control), (at.para, 0, &at.cell[..], target.control), "커서가 글상자 안에 선다");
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

/// 받은 문서의 글상자도 고르고 옮기고 지운다. 묶음 안의 것은 목록에 없다.
#[test]
fn received_boxes_can_be_moved() {
    for hwpx in [false, true] {
        let bytes = box_fixture(hwpx, false);
        let mut e = DocEngine::open(&bytes).unwrap();
        let list = boxes(&mut e);
        let spot = |s: BoxSpot| s.find(e.core_for_test());
        let paras: Vec<u32> = list.iter().map(|b| b.at.para).collect();
        for s in [BoxSpot::Plain, BoxSpot::WithTable, BoxSpot::Inline, BoxSpot::InCell] {
            assert!(paras.contains(&spot(s).para), "hwpx {hwpx} {s:?}: {paras:?}");
        }
        assert!(!paras.contains(&spot(BoxSpot::GroupFirst).para), "묶음은 통째로 다루지 않는다: {paras:?}");
        assert!(list.iter().all(|b| b.at.cell.is_empty() == (b.at.para != 5) && !b.locked), "{list:?}");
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

/// 그림 문서의 표(문단 6)의 칸.
fn cell(k: u32) -> TextPos {
    TextPos { cell: vec![CellStep { control: 0, cell: k, para: 0 }], ..at(6, 0) }
}

/// 그 칸의 높이와 표의 높이.
fn heights(e: &DocEngine, k: usize) -> (u32, u32) {
    let Some(Control::Table(t)) = e.core_for_test().document().sections[0].paragraphs[6].controls.first() else { panic!("표") };
    (t.cells[k].height, t.common.height)
}

/// 표 칸 안에도 넣고 쓴다. 칸보다 넓으면 칸에 맞추고, 칸은 글상자가 들어갈 만큼 높아진다. 되돌리면 받은 파일과 같다.
#[test]
fn a_box_is_made_in_a_cell() {
    let mut failed = Vec::new();
    for hwpx in [false, true] {
        let bytes = picture_fixture(hwpx);
        // hwpx의 칸에 떠 있는 그림이 이미 있으면(칸 1), 다시 연 rhwp가 줄이 적히지 않은 그 문단에서 글상자를 줄에 앉히지 못한다. 한글은 줄을 새로 잰다.
        for (k, placement) in [0, 1].into_iter().flat_map(|k| PLACEMENTS.map(|p| (k, p))).filter(|(k, _)| !(hwpx && *k == 1)) {
            let what = format!("hwpx {hwpx} {k} {placement:?}");
            let mut e = DocEngine::open(&bytes).unwrap();
            let (was, before) = (svgs(&mut e), heights(&e, k as usize));
            let target = made(&mut e, cell(k), placement);
            assert_eq!(target.cell, cell(k).cell, "{what}");
            let it = boxes(&mut e).into_iter().find(|b| b.at == target).unwrap_or_else(|| panic!("{what}: 목록에 없음"));
            assert_eq!((it.placement, it.locked), (placement, false), "{what}");
            assert!(it.width <= 226.8 && (it.height - 94.5).abs() < 1.0, "{what}: {}×{}", it.width, it.height);
            let after = heights(&e, k as usize);
            assert!(placement == Placement::Inline || after.0 >= SIZE.1 && after.1 > before.1, "{what}: {before:?} → {after:?}");
            match saved_as_seen(&mut e) {
                Ok(mut again) => {
                    let same = boxes(&mut again).into_iter().find(|b| b.at == target).expect("저장본의 글상자");
                    assert_eq!((same.placement, same.width, same.height, &same.look), (placement, it.width, it.height, &it.look), "{what}");
                    // 다시 연 파일에서도 이어서 쓴다.
                    let mut pos = TextPos { offset: 0, ..cell(k) };
                    pos.cell.push(CellStep { control: target.control, cell: 0, para: 0 });
                    again.apply(&[EditCmd::InsertText { at: pos, text: "더 ".into() }], marked::NOW).unwrap();
                    if let Err(why) = saved_as_seen(&mut again) {
                        failed.push(format!("{what} 이어 쓰기: {why}"));
                    }
                }
                Err(why) => failed.push(format!("{what}: {why}")),
            }
            if placement != Placement::Inline {
                // 오른쪽 아래로 옮겼다가 처음 자리보다 왼쪽으로 옮긴다.
                let go = |dx, dy| EditCmd::SetPicture { target: target.clone(), width: None, height: None, natural: false, dx, dy, placement: None };
                e.apply(&[go(1_500, 1_500)], marked::NOW).unwrap();
                e.apply(&[go(-2_250, -1_500)], marked::NOW).unwrap();
                let now = boxes(&mut e).into_iter().find(|b| b.at == target).expect("옮긴 글상자");
                assert!((now.x - it.x + 10.0).abs() < 0.1 && (now.y - it.y).abs() < 0.1, "{what} 왼쪽으로: {it:?} → {now:?}");
                if let Err(why) = saved_as_seen(&mut e) {
                    failed.push(format!("{what} 왼쪽으로: {why}"));
                }
            }
            for (name, cmd) in [
                ("크기", EditCmd::SetPicture { target: target.clone(), width: Some(8_000), height: Some(12_000), natural: false, dx: 0, dy: 0, placement: None }),
                ("둘러싸기", EditCmd::SetPicture { target: target.clone(), width: None, height: None, natural: false, dx: 0, dy: 0, placement: Some(Placement::Wrap) }),
                ("글자처럼", EditCmd::SetPicture { target: target.clone(), width: None, height: None, natural: false, dx: 0, dy: 0, placement: Some(Placement::Inline) }),
                ("선과 배경", look(&target, Some(Some((LineStyle::Dash, 6, "#c00000"))), Some(Some("#fff2cc")))),
                ("지우기", EditCmd::DeletePicture { target: target.clone() }),
            ] {
                e.apply(&[cmd], marked::NOW).unwrap_or_else(|x| panic!("{what} {name}: {x:?}"));
                if let Err(why) = saved_as_seen(&mut e) {
                    failed.push(format!("{what} {name}: {why}"));
                }
            }
            while e.undo(marked::NOW).unwrap().is_some() {}
            assert_eq!(svgs(&mut e), was, "{what}: 되돌린 화면");
            assert_eq!(marked::save(&mut e).unwrap(), bytes, "{what}: 되돌리면 받은 파일 그대로");
        }
    }
    assert!(failed.is_empty(), "{}", failed.join("\n"));
}

/// 표 안의 표에도 넣는다. 쪽의 개체 목록은 도형이 든 바로 바깥 칸만 적으므로, 번호가 겹치는 바깥 칸의 글상자와 헷갈리지 않아야 한다.
#[test]
fn boxes_in_nested_cells_keep_their_places() {
    let step = |para| CellStep { control: 0, cell: 0, para };
    for hwpx in [false, true] {
        for placement in PLACEMENTS {
            let what = format!("hwpx {hwpx} {placement:?}");
            let mut e = DocEngine::open(&(if hwpx { edit_fixture_hwpx } else { edit_fixture })(EditFixture::Table)).unwrap();
            // 본문 문단 1의 표, 그 첫 칸 문단 1의 표. 두 표 모두 "문단 1의 컨트롤 0"이다.
            let inner = made(&mut e, TextPos { cell: vec![step(1), step(0)], ..at(1, 0) }, placement);
            let outer = made(&mut e, TextPos { cell: vec![step(0)], ..at(1, 0) }, placement);
            let mut found: Vec<PicRef> = boxes(&mut e).into_iter().map(|b| b.at).collect();
            found.sort_by_key(|r| r.cell.len());
            assert_eq!(found, [outer, inner.clone()], "{what}");
            e.apply(&[look(&inner, None, Some(Some("#fff2cc")))], marked::NOW).unwrap();
            let filled: Vec<PicRef> = boxes(&mut e).into_iter().filter(|b| b.look.as_ref().unwrap().fill.as_deref() == Some("#fff2cc")).map(|b| b.at).collect();
            assert_eq!(filled, [inner], "{what}");
            let seen = |e: &mut DocEngine| boxes(e).into_iter().map(|b| (b.at, b.placement, b.look)).collect::<Vec<_>>();
            let mut again = DocEngine::open(&marked::save(&mut e).unwrap()).unwrap();
            assert_eq!((seen(&mut again), text_walk(again.core_for_test())), (seen(&mut e), text_walk(e.core_for_test())), "{what}: 저장본");
        }
    }
}

type Line = (LineStyle, u8, &'static str);

/// 바깥 `None`은 그대로 두기, 안쪽 `None`은 없애기.
fn look(target: &PicRef, line: Option<Option<Line>>, fill: Option<Option<&str>>) -> EditCmd {
    let line = line.map(|l| BoxEdge { line: l.map(|(style, width, color)| BorderLine { style: Some(style), width: Some(width), color: Some(color.into()) }) });
    EditCmd::SetBox { target: target.clone(), edge: line, fill: fill.map(|c| BoxFill { color: c.map(Into::into) }) }
}

/// 선과 배경을 바꾸고 없애고 다시 준다. 저장한 파일을 다시 열어도 그대로이고, 되돌리면 받은 파일과 같다.
#[test]
fn the_line_and_the_fill_of_a_box_change() {
    let mut failed = Vec::new();
    let line = |style, width, color: &str| Some(BorderLine { style: Some(style), width: Some(width), color: Some(color.into()) });
    for hwpx in [false, true] {
        let bytes = box_fixture(hwpx, false);
        for spot in [BoxSpot::Plain, BoxSpot::Inline, BoxSpot::InCell] {
            let mut e = DocEngine::open(&bytes).unwrap();
            let was = svgs(&mut e);
            let mut target = spot.find(e.core_for_test());
            let control = target.cell.pop().unwrap().control;
            let target = PicRef { section: 0, para: target.para, cell: target.cell, control };
            let now = |e: &mut DocEngine| boxes(e).into_iter().find(|b| b.at == target).expect("글상자").look.expect("모양");
            assert_eq!(now(&mut e), BoxLook { line: line(LineStyle::Solid, 1, "#000000"), fill: Some("#ffffff".into()), fancy: false });
            let steps = [
                ("점선", look(&target, Some(Some((LineStyle::Dash, 6, "#c00000"))), None), line(LineStyle::Dash, 6, "#c00000"), Some("#ffffff")),
                ("배경", look(&target, None, Some(Some("#fff2cc"))), line(LineStyle::Dash, 6, "#c00000"), Some("#fff2cc")),
                ("선 없앰", look(&target, Some(None), None), None, Some("#fff2cc")),
                ("배경 없앰", look(&target, None, Some(None)), None, None),
                (
                    "색만 준 선",
                    EditCmd::SetBox { target: target.clone(), edge: Some(BoxEdge { line: Some(BorderLine { color: Some("#0000ff".into()), ..Default::default() }) }), fill: None },
                    line(LineStyle::Solid, 1, "#0000ff"),
                    None,
                ),
                ("둘 다", look(&target, Some(Some((LineStyle::Double, 10, "#000000"))), Some(Some("#00ff00"))), line(LineStyle::Double, 10, "#000000"), Some("#00ff00")),
            ];
            for (name, cmd, want_line, want_fill) in steps {
                let what = format!("hwpx {hwpx} {spot:?} {name}");
                let r = e.apply(&[cmd], marked::NOW).unwrap_or_else(|x| panic!("{what}: {x:?}"));
                assert_eq!(r.picture.as_ref(), Some(&target), "{what}");
                let want = BoxLook { line: want_line, fill: want_fill.map(Into::into), fancy: false };
                assert_eq!(now(&mut e), want, "{what}");
                match saved_as_seen(&mut e) {
                    Ok(mut again) => assert_eq!(now(&mut again), want, "{what}: 저장본"),
                    Err(why) => failed.push(format!("{what}: {why}")),
                }
            }
            // 이미 그런 모양이면 할 일이 없다.
            let revision = e.revision();
            e.apply(&[look(&target, Some(Some((LineStyle::Double, 10, "#000000"))), Some(Some("#00ff00")))], marked::NOW).unwrap();
            assert_eq!(e.revision(), revision);
            while e.undo(marked::NOW).unwrap().is_some() {}
            assert_eq!(svgs(&mut e), was, "hwpx {hwpx} {spot:?}: 되돌린 화면");
            assert_eq!(marked::save(&mut e).unwrap(), bytes, "hwpx {hwpx} {spot:?}: 되돌리면 받은 파일 그대로");
        }
    }
    assert!(failed.is_empty(), "{}", failed.join("\n"));
}

#[test]
fn odd_orders_are_refused() {
    let mut e = DocEngine::open(&picture_fixture(false)).unwrap();
    let small = EditCmd::InsertBox { at: at(1, 0), width: 100, height: 5_000, placement: Placement::Front };
    assert_eq!(e.apply(&[small], 0).unwrap_err().code, ErrorCode::BadPosition);
    let none = TextPos { cell: vec![CellStep { control: 0, cell: 99, para: 0 }], ..at(6, 0) };
    assert_eq!(e.apply(&[insert(none, Placement::Front)], 0).unwrap_err().code, ErrorCode::BadPosition);
    assert_eq!(e.revision(), 0);
    let mut e = DocEngine::open(&box_fixture(false, false)).unwrap();
    // 글상자 안에는 넣지 않는다.
    let inside = BoxSpot::Plain.find(e.core_for_test());
    assert_eq!(e.apply(&[insert(inside.clone(), Placement::Front)], 0).unwrap_err().code, ErrorCode::ZoneUnsupported);
    let target = PicRef { section: 0, para: 0, cell: vec![], control: inside.cell[0].control };
    for bad in [look(&target, Some(Some((LineStyle::Solid, 16, "#000000"))), None), look(&target, Some(Some((LineStyle::Solid, 1, "빨강"))), None), look(&target, None, Some(Some("#12")))] {
        assert_eq!(e.apply(&[bad], 0).unwrap_err().code, ErrorCode::BadArgs);
    }
    // 그림에는 선과 배경을 주지 않는다.
    let mut p = DocEngine::open(&picture_fixture(false)).unwrap();
    let pic = p.pictures(&[0]).unwrap().pages.remove(0).pictures.remove(0).at;
    assert_eq!(p.apply(&[look(&pic, Some(None), None)], 0).unwrap_err().code, ErrorCode::BadPosition);
    assert_eq!((e.revision(), p.revision()), (0, 0));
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

/// 칸에 만든 같은 크기의 글상자들과 본문의 글상자는 제 번호가 서로 다르다. 연결선이 그 번호로 도형을 찾는다.
#[test]
fn boxes_do_not_share_their_numbers() {
    for hwpx in [false, true] {
        let mut e = DocEngine::open(&picture_fixture(hwpx)).unwrap();
        for place in [cell(0), cell(1), at(0, 0), at(0, 0)] {
            made(&mut e, place, Placement::Inline);
        }
        let mut ids = Vec::new();
        for p in &e.core_for_test().document().sections[0].paragraphs {
            let inner = p.controls.iter().filter_map(|c| if let Control::Table(t) = c { Some(t) } else { None }).flat_map(|t| &t.cells).flat_map(|c| &c.paragraphs);
            for c in std::iter::once(p).chain(inner).flat_map(|p| &p.controls) {
                if let Control::Shape(s) = c {
                    ids.extend([Some(s.common().instance_id), s.drawing().map(|d| d.inst_id)].into_iter().flatten());
                }
            }
        }
        let count = ids.len();
        ids.sort_unstable();
        ids.dedup();
        assert_eq!((ids.len(), count), (8, 8), "hwpx {hwpx}");
    }
}
