//! 그림 자르기와 돌리기(`ShapePicture`): 저장한 파일을 다시 연 모양과 모든 쪽의 그림이 화면과 같은지, 자르고 돌린 그림이 제자리에 남는지,
//! 되돌리면 받은 파일과 바이트까지 같은지.
//! `cargo test -p bitgeul-core --all-features --test picture_shape`
#![cfg(feature = "testkit")]

use bitgeul_core::engine::DocEngine;
use bitgeul_core::protocol::{CellStep, EditCmd, ErrorCode, PicCrop, PicItem, PicRef, PicFlip, PicShape, Placement, TextPos};
use bitgeul_core::testkit::{e2e_pictures_fixture, marked, picture_fixture, png_bytes, PICTURE_FIXTURE_TABLE_PARA};
use rhwp::model::control::Control;
use rhwp::model::image::Picture;
use rhwp::model::shape::{HorzAlign, HorzRelTo, VertAlign};
use rhwp::DocumentCore;

const NONE: PicCrop = PicCrop { left: 0, top: 0, right: 0, bottom: 0 };
const PLACEMENTS: [Placement; 3] = [Placement::Inline, Placement::Wrap, Placement::Front];

fn cut(left: u32, top: u32, right: u32, bottom: u32) -> PicCrop {
    PicCrop { left, top, right, bottom }
}

fn shape(target: &PicRef, crop: Option<PicCrop>, angle: Option<u32>) -> EditCmd {
    EditCmd::ShapePicture { target: target.clone(), crop, angle, flip: None }
}

fn set(target: &PicRef, size: Option<(u32, u32)>, natural: bool, placement: Option<Placement>) -> EditCmd {
    EditCmd::SetPicture { target: target.clone(), width: size.map(|s| s.0), height: size.map(|s| s.1), natural, dx: 0, dy: 0, placement }
}

fn svgs(e: &mut DocEngine) -> Vec<String> {
    (0..e.page_count()).map(|p| e.render_svg(p).unwrap().to_string()).collect()
}

fn item(e: &mut DocEngine, target: &PicRef) -> PicItem {
    let pages: Vec<u32> = (0..e.page_count().min(8)).collect();
    let found = e.pictures(&pages).unwrap().pages.into_iter().flat_map(|p| p.pictures).find(|p| p.at == *target);
    found.unwrap_or_else(|| panic!("목록에 없는 그림 {target:?}"))
}

fn model_mut<'a>(core: &'a mut DocumentCore, r: &PicRef) -> &'a mut Picture {
    let mut p = &mut core.document_mut().sections[r.section as usize].paragraphs[r.para as usize];
    for s in &r.cell {
        let Control::Table(t) = &mut p.controls[s.control as usize] else { panic!("표 아님") };
        p = &mut t.cells[s.cell as usize].paragraphs[s.para as usize];
    }
    let Control::Picture(pic) = &mut p.controls[r.control as usize] else { panic!("그림 아님") };
    pic
}

/// 네모의 왼쪽, 위, 오른쪽, 아래.
fn edges(it: &PicItem) -> [f32; 4] {
    [it.x, it.y, it.x + it.width, it.y + it.height]
}

fn near(a: [f32; 4], b: [f32; 4]) -> bool {
    a.iter().zip(b).all(|(a, b)| (a - b).abs() < 0.1)
}

/// 저장하고 다시 연다. 그 그림의 모양과 네모, 모든 쪽의 그림이 화면과 같아야 한다.
fn saved_as_seen(e: &mut DocEngine, target: &PicRef) -> Result<DocEngine, String> {
    let (was, before) = (item(e, target), svgs(e));
    let mut again = DocEngine::open(&marked::save(e)?).map_err(|x| format!("{x:?}"))?;
    let now = item(&mut again, target);
    if (now.shape, now.placement) != (was.shape, was.placement) || !near(edges(&now), edges(&was)) {
        return Err(format!("모양이 다름: {now:?} 화면 {was:?}"));
    }
    let after = svgs(&mut again);
    match (0..before.len().max(after.len())).find(|&p| before.get(p) != after.get(p)) {
        Some(p) => Err(format!("{p}쪽 그림이 다름")),
        None => Ok(again),
    }
}

/// 새 그림(200×100px)을 넣은 문서와 그 자리.
fn with_new(bytes: &[u8], at: TextPos, placement: Placement, size: (u32, u32)) -> (DocEngine, PicRef) {
    let mut e = DocEngine::open(bytes).unwrap();
    let name = e.put_picture(png_bytes(200, 100)).unwrap().name;
    let r = e.apply(&[EditCmd::InsertPicture { at, name, width: Some(size.0), height: Some(size.1), placement }], marked::NOW).unwrap();
    let target = r.picture.expect("그림 자리");
    (e, target)
}

fn body(para: u32, offset: u32) -> TextPos {
    TextPos { section: 0, para, offset, cell: vec![] }
}

fn in_cell(cell: u32) -> TextPos {
    TextPos { section: 0, para: PICTURE_FIXTURE_TABLE_PARA, offset: 0, cell: vec![CellStep { control: 0, cell, para: 0 }] }
}

/// 자르고, 돌리고, 돌린 채 더 자르고, 다 되돌린다. 본문과 칸, 배치마다, 두 형식 모두.
#[test]
fn cropped_and_turned_pictures_are_saved_as_seen_and_undone() {
    let mut failed = Vec::new();
    for hwpx in [false, true] {
        let bytes = picture_fixture(hwpx);
        for placement in PLACEMENTS {
            for (spot, size) in [(body(7, 1), (15_000, 7_500)), (in_cell(0), (9_000, 4_500))] {
                let what = format!("hwpx {hwpx} {placement:?} 칸 {}", !spot.cell.is_empty());
                let (mut e, target) = with_new(&bytes, spot, placement, size);
                let steps = [
                    (Some(cut(2_500, 0, 0, 5_000)), None),
                    (None, Some(90)),
                    (Some(cut(2_500, 2_000, 1_000, 5_000)), None),
                    (None, Some(30)),
                    (Some(NONE), Some(0)),
                ];
                let mut want = PicShape { crop: Some(NONE), angle: 0, flip: PicFlip::default() };
                assert_eq!(item(&mut e, &target).shape, Some(want), "{what}");
                let first = edges(&item(&mut e, &target));
                let mut seen = vec![svgs(&mut e)];
                for (i, (crop, angle)) in steps.into_iter().enumerate() {
                    e.apply(&[shape(&target, crop, angle)], marked::NOW + 1_000 * i as u64).unwrap_or_else(|x| panic!("{what} {i}: {x:?}"));
                    want = PicShape { crop: crop.or(want.crop), angle: angle.unwrap_or(want.angle), flip: PicFlip::default() };
                    assert_eq!(item(&mut e, &target).shape, Some(want), "{what} {i}");
                    if let Err(why) = saved_as_seen(&mut e, &target) {
                        failed.push(format!("{what} {i}: {why}"));
                    }
                    seen.push(svgs(&mut e));
                }
                // 남은 부분의 가운데로 돌린 뒤라 떠 있는 그림의 자리는 처음과 다르다. 크기는 같다.
                let last = item(&mut e, &target);
                assert!((last.width - (first[2] - first[0])).abs() < 0.1 && (last.height - (first[3] - first[1])).abs() < 0.1, "{what}: 다 풀면 처음 크기: {last:?}");
                if placement == Placement::Inline {
                    assert_eq!(seen.first(), seen.last(), "{what}: 다 풀면 처음 그림");
                }
                while seen.len() > 1 {
                    seen.pop();
                    e.undo(marked::NOW).unwrap();
                    assert_eq!(Some(&svgs(&mut e)), seen.last(), "{what}: 되돌리기 {}", seen.len());
                }
                e.undo(marked::NOW).unwrap();
                assert_eq!(marked::save(&mut e).unwrap(), bytes, "{what}: 다 되돌리면 받은 파일 그대로");
            }
        }
    }
    assert!(failed.is_empty(), "{}", failed.join("\n"));
}

/// 떠 있는 그림을 자르면 남은 부분이 있던 자리에 남고, 돌리면 가운데가 그대로다. 돌린 그림도 보이는 자리에서 잘린다.
#[test]
fn what_is_left_stays_where_it_was() {
    for hwpx in [false, true] {
        let bytes = e2e_pictures_fixture(hwpx);
        let mut e = DocEngine::open(&bytes).unwrap();
        let target = PicRef { section: 0, para: 1, cell: vec![], control: 0 };
        let [l, t, r, b] = edges(&item(&mut e, &target));
        let (w, h) = (r - l, b - t);
        e.apply(&[shape(&target, Some(cut(2_500, 5_000, 0, 0)), None)], marked::NOW).unwrap();
        let got = edges(&item(&mut e, &target));
        assert!(near(got, [l + w * 0.25, t + h * 0.5, r, b]), "왼쪽과 위를 자름: {got:?}");
        e.undo(marked::NOW).unwrap();

        e.apply(&[shape(&target, None, Some(90))], marked::NOW).unwrap();
        let (cx, cy) = ((l + r) / 2.0, (t + b) / 2.0);
        let turned = [cx - h / 2.0, cy - w / 2.0, cx + h / 2.0, cy + w / 2.0];
        let got = edges(&item(&mut e, &target));
        assert!(near(got, turned), "오른쪽으로 90도: {got:?} {turned:?}");
        // 그림의 왼쪽은 이제 위에 있다.
        e.apply(&[shape(&target, Some(cut(2_500, 0, 0, 0)), None)], marked::NOW).unwrap();
        let got = edges(&item(&mut e, &target));
        assert!(near(got, [turned[0], turned[1] + w * 0.25, turned[2], turned[3]]), "돌린 뒤 자름: {got:?}");

        // 돌린 그림의 크기는 보이는 네모의 것이다.
        let now = item(&mut e, &target);
        e.apply(&[set(&target, Some(((now.width * 75.0) as u32 * 2, (now.height * 75.0) as u32 * 3)), false, None)], marked::NOW).unwrap();
        let big = item(&mut e, &target);
        assert!((big.width - now.width * 2.0).abs() < 0.1 && (big.height - now.height * 3.0).abs() < 0.1, "돌린 그림 키우기: {big:?}");
        assert!((big.x - now.x).abs() < 0.1 && (big.y - now.y).abs() < 0.1, "왼쪽 위는 그대로: {big:?}");
        saved_as_seen(&mut e, &target).unwrap();
        // 원래 크기는 자르고 돌린 뒤의 것이다: 80×60px에서 왼쪽 4분의 1을 자르고 눕혔다.
        e.apply(&[set(&target, None, true, None)], marked::NOW).unwrap();
        let natural = item(&mut e, &target);
        assert!((natural.width - 60.0).abs() < 0.1 && (natural.height - 60.0).abs() < 0.1, "원래 크기: {natural:?}");
        saved_as_seen(&mut e, &target).unwrap();
    }
}

/// 기울인 그림: 바깥 네모가 커지고, 크기를 바꾸면 비율을 지키며, 바로 세우면 기울이기 전과 같다.
#[test]
fn a_tilted_picture_keeps_its_middle() {
    for hwpx in [false, true] {
        let mut e = DocEngine::open(&e2e_pictures_fixture(hwpx)).unwrap();
        let target = PicRef { section: 0, para: 1, cell: vec![], control: 0 };
        let was = item(&mut e, &target);
        e.apply(&[shape(&target, None, Some(330))], marked::NOW).unwrap();
        let now = item(&mut e, &target);
        let (sin, cos) = 30f32.to_radians().sin_cos();
        assert!((now.width - (was.width * cos + was.height * sin)).abs() < 0.1, "{now:?}");
        assert!((now.height - (was.width * sin + was.height * cos)).abs() < 0.1, "{now:?}");
        let middle = |i: &PicItem| [i.x + i.width / 2.0, i.y + i.height / 2.0, 0.0, 0.0];
        assert!(near(middle(&now), middle(&was)));
        saved_as_seen(&mut e, &target).unwrap();
        e.apply(&[set(&target, Some(((now.width * 150.0) as u32, (now.height * 150.0) as u32)), false, None)], marked::NOW).unwrap();
        let big = item(&mut e, &target);
        assert!((big.width - now.width * 2.0).abs() < 0.2 && (big.height - now.height * 2.0).abs() < 0.2, "{big:?}");
        saved_as_seen(&mut e, &target).unwrap();
        e.undo(marked::NOW).unwrap();
        e.apply(&[shape(&target, None, Some(0))], marked::NOW).unwrap();
        assert!(near(edges(&item(&mut e, &target)), edges(&was)));
    }
}

/// 오른쪽이나 가운데에 맞춘 그림: 맞춘 변에서 자리를 센다.
#[test]
fn aligned_pictures_move_as_seen() {
    // 종이 가운데에 놓인 그림은 가운데의 왼쪽이 0보다 작다.
    for (align, offset, paper) in [(HorzAlign::Center, 7_500, false), (HorzAlign::Right, 7_500, false), (HorzAlign::Center, 0, true)] {
        let mut core = DocumentCore::from_bytes(&e2e_pictures_fixture(false)).unwrap();
        let target = PicRef { section: 0, para: 1, cell: vec![], control: 0 };
        let pic = model_mut(&mut core, &target);
        (pic.common.horz_align, pic.common.horizontal_offset) = (align, offset);
        pic.common.attr = pic.common.attr & !(7 << 10) | (align as u32) << 10;
        if paper {
            pic.common.horz_rel_to = HorzRelTo::Paper;
            pic.common.attr &= !(3 << 8);
        }
        core.document_mut().sections[0].raw_stream = None;
        let mut e = DocEngine::open(&core.export_hwp_native().unwrap()).unwrap();
        let was = edges(&item(&mut e, &target));
        assert!(was[0] > 0.0, "{was:?}");
        let go = |e: &mut DocEngine, cmd: EditCmd, want: [f32; 4], what: &str| {
            e.apply(&[cmd], marked::NOW).unwrap();
            let got = edges(&item(e, &target));
            assert!(near(got, want), "{align:?} {what}: {got:?} 바란 것 {want:?}");
            saved_as_seen(e, &target).unwrap();
            e.undo(marked::NOW).unwrap();
        };
        let w = was[2] - was[0];
        go(&mut e, shape(&target, Some(cut(2_500, 0, 0, 0)), None), [was[0] + w * 0.25, was[1], was[2], was[3]], "왼쪽 자르기");
        go(&mut e, shape(&target, Some(cut(0, 0, 5_000, 0)), None), [was[0], was[1], was[0] + w * 0.5, was[3]], "오른쪽 자르기");
        let shift = |dx: i32, width: Option<u32>| EditCmd::SetPicture { target: target.clone(), width, height: width.map(|_| 4_500), natural: false, dx, dy: 0, placement: None };
        go(&mut e, shift(-1_500, None), [was[0] - 20.0, was[1], was[2] - 20.0, was[3]], "왼쪽으로 옮기기");
        go(&mut e, shift(0, Some(7_500)), [was[0], was[1], was[0] + 100.0, was[3]], "오른쪽 손잡이로 키우기");
    }
}

/// 글자처럼 놓인 그림에 쓰이지 않는 맞춤이 적혀 있어도, 떼어 놓으면 보던 자리에 그대로 있다.
#[test]
fn a_picture_let_go_of_its_line_stays_where_it_was() {
    let mut wrong = Vec::new();
    for hwpx in [false, true] {
        for spot in [body(7, 1), in_cell(0)] {
            let (e, target) = with_new(&picture_fixture(hwpx), spot, Placement::Inline, (6_000, 3_000));
            let mut core = DocumentCore::from_bytes(&marked::save(&mut { e }).unwrap()).unwrap();
            let c = &mut model_mut(&mut core, &target).common;
            (c.horz_align, c.vert_align) = (HorzAlign::Center, VertAlign::Center);
            c.attr = c.attr & !(7 << 10 | 7 << 5) | 1 << 10 | 1 << 5;
            core.document_mut().sections[0].raw_stream = None;
            let bytes = if hwpx { core.export_hwpx_native() } else { core.export_hwp_native() }.unwrap();
            let mut e = DocEngine::open(&bytes).unwrap();
            assert_eq!(model_mut(&mut DocumentCore::from_bytes(&bytes).unwrap(), &target).common.horz_align, HorzAlign::Center);
            let was = edges(&item(&mut e, &target));
            for to in [Placement::Wrap, Placement::Front] {
                e.apply(&[set(&target, None, false, Some(to))], marked::NOW).unwrap();
                let now = edges(&item(&mut e, &target));
                if !near(now, was) && target.cell.is_empty() {
                    wrong.push(format!("hwpx {hwpx} {to:?} 본문: {was:?} -> {now:?}"));
                }
                if let Err(x) = saved_as_seen(&mut e, &target) {
                    wrong.push(format!("hwpx {hwpx} {to:?} {target:?}: {x}"));
                }
                e.undo(marked::NOW).unwrap();
            }
            assert_eq!(marked::save(&mut e).unwrap(), bytes, "되돌린 저장본");
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// 바뀌는 것이 없으면 적지 않고, 틀린 값과 너무 작아지는 자르기는 거절한다.
#[test]
fn nothing_to_do_and_wrong_values() {
    let mut e = DocEngine::open(&picture_fixture(false)).unwrap();
    let target = PicRef { section: 0, para: 1, cell: vec![], control: 0 };
    let rev = e.revision();
    for (crop, angle) in [(None, None), (Some(NONE), None), (None, Some(0)), (Some(NONE), Some(0))] {
        let r = e.apply(&[shape(&target, crop, angle)], marked::NOW).unwrap();
        assert_eq!((r.revision, e.revision()), (rev, rev));
    }
    for (crop, angle) in [(Some(cut(5_000, 0, 5_000, 0)), None), (Some(cut(0, u32::MAX, 0, 1)), None), (None, Some(360)), (Some(cut(9_999, 0, 0, 0)), None)] {
        assert_eq!(e.apply(&[shape(&target, crop, angle)], marked::NOW).unwrap_err().code, ErrorCode::BadArgs, "{crop:?} {angle:?}");
    }
    let word = PicRef { control: 9, ..target };
    assert_eq!(e.apply(&[shape(&word, None, Some(90))], marked::NOW).unwrap_err().code, ErrorCode::BadPosition);
    assert_eq!(e.revision(), rev);
}

/// 원본 전체의 크기가 안 적힌 옛 hwp의 그림도 자르고, 다시 열면 같은 데가 보인다. 효과가 있는 꼬리에는 적을 데를 몰라 자르지 않는다.
#[test]
fn pictures_without_a_noted_size_are_cropped() {
    let target = PicRef { section: 0, para: 1, cell: vec![], control: 0 };
    let old = |crop: [i32; 4], tail: &[u8]| {
        let mut core = DocumentCore::from_bytes(&e2e_pictures_fixture(false)).unwrap();
        let pic = model_mut(&mut core, &target);
        pic.raw_picture_extra = tail.to_vec();
        pic.img_dim = (0, 0);
        (pic.crop.left, pic.crop.top, pic.crop.right, pic.crop.bottom) = (crop[0], crop[1], crop[2], crop[3]);
        core.document_mut().sections[0].raw_stream = None;
        let e = DocEngine::open(&core.export_hwp_native().unwrap()).unwrap();
        let Control::Picture(p) = &e.core_for_test().document().sections[0].paragraphs[1].controls[0] else { panic!() };
        assert_eq!((p.img_dim, p.raw_picture_extra.len()), ((0, 0), tail.len()), "크기가 안 적힌 그림");
        e
    };
    // 80×60px. 1픽셀을 100으로 적은 그림의 오른쪽 4분의 1이 이미 잘렸다: 아래 끝이 전체이므로 전체는 8000×6000이다.
    for (crop, tail, now) in [
        ([0, 0, 0, 0], &[0u8; 9][..], NONE),
        ([0, 0, 6_000, 6_000], &[0u8; 9][..], cut(0, 0, 2_500, 0)),
        ([0, 0, 6_000, 6_000], &[0u8; 5][..], cut(0, 0, 2_500, 0)),
        ([1_500, 0, 6_000, 4_500], &[0u8; 9][..], cut(2_500, 0, 0, 0)),
    ] {
        let mut e = old(crop, tail);
        assert_eq!(item(&mut e, &target).shape.unwrap().crop, Some(now), "{crop:?}");
        let more = PicCrop { bottom: 4_000, ..now };
        e.apply(&[shape(&target, Some(more), None)], marked::NOW).unwrap();
        let again = saved_as_seen(&mut e, &target).unwrap_or_else(|x| panic!("{crop:?} {}: {x}", tail.len()));
        drop(again);
        e.apply(&[shape(&target, Some(NONE), None)], marked::NOW).unwrap();
        saved_as_seen(&mut e, &target).unwrap();
    }
    let mut e = old([0, 0, 6_000, 6_000], &[0, 0, 0, 0, 0, 0x40, 0, 0, 0]);
    assert_eq!(item(&mut e, &target).shape, Some(PicShape { crop: None, angle: 0, flip: PicFlip::default() }));
    assert_eq!(e.apply(&[shape(&target, Some(cut(1_000, 0, 0, 0)), None)], marked::NOW).unwrap_err().code, ErrorCode::BadArgs);
    e.apply(&[shape(&target, None, Some(180))], marked::NOW).unwrap();
    saved_as_seen(&mut e, &target).unwrap();
}

/// 뒤집힌 그림은 보이는 대로 자른다.
#[test]
fn flipped_pictures_are_cropped_as_seen() {
    for hwpx in [false, true] {
        let mut core = DocumentCore::from_bytes(&e2e_pictures_fixture(false)).unwrap();
        core.set_picture_properties_native(0, 1, 0, r#"{"horzFlip":true}"#).unwrap();
        let bytes = if hwpx { core.export_hwpx_native() } else { core.export_hwp_native() }.unwrap();
        let mut e = DocEngine::open(&bytes).unwrap();
        let target = PicRef { section: 0, para: 1, cell: vec![], control: 0 };
        let [l, t, r, b] = edges(&item(&mut e, &target));
        e.apply(&[shape(&target, Some(cut(2_500, 0, 0, 0)), None)], marked::NOW).unwrap();
        let got = edges(&item(&mut e, &target));
        assert!(near(got, [l + (r - l) * 0.25, t, r, b]), "{got:?}");
        let Control::Picture(p) = &e.core_for_test().document().sections[0].paragraphs[1].controls[0] else { panic!() };
        assert_eq!((p.crop.left, p.crop.right), (0, 4_500), "원본에서는 오른쪽이 잘린다");
        saved_as_seen(&mut e, &target).unwrap();
    }
}

/// 칸의 글자처럼 놓인 그림을 눕혔다 바로 세우면 표도 처음 높이로 돌아온다(크기를 바꿨다 되돌려도 같다).
#[test]
fn the_table_shrinks_back_with_its_picture() {
    for hwpx in [false, true] {
        let (mut e, target) = with_new(&picture_fixture(hwpx), in_cell(0), Placement::Inline, (9_000, 4_500));
        let height = |e: &DocEngine| {
            let Control::Table(t) = &e.core_for_test().document().sections[0].paragraphs[PICTURE_FIXTURE_TABLE_PARA as usize].controls[0] else { panic!("표 아님") };
            (t.common.height, t.cells[0].height)
        };
        let was = height(&e);
        for (there, back) in [(shape(&target, None, Some(90)), shape(&target, None, Some(0))), (set(&target, Some((4_500, 9_000)), false, None), set(&target, Some((9_000, 4_500)), false, None))] {
            e.apply(&[there], marked::NOW).unwrap();
            assert_eq!(height(&e), (was.0 + 4_500, was.1 + 4_500), "hwpx {hwpx}");
            e.apply(&[back], marked::NOW).unwrap();
            assert_eq!(height(&e), was, "hwpx {hwpx}");
        }
    }
}

/// 뒤집으면 자리와 크기는 그대로고, 저장해 다시 열어도 그 모습이며, 되돌리면 처음으로 돌아온다. 돌아가고 잘린 그림도 된다.
#[test]
fn flipped_pictures_stay_in_place_and_are_saved() {
    let flip = |target: &PicRef, horz, vert| EditCmd::ShapePicture { target: target.clone(), crop: None, angle: None, flip: Some(PicFlip { horz, vert }) };
    for hwpx in [false, true] {
        for angle in [0, 90, 30] {
            let mut e = DocEngine::open(&e2e_pictures_fixture(hwpx)).unwrap();
            let target = PicRef { section: 0, para: 1, cell: vec![], control: 0 };
            e.apply(&[shape(&target, Some(cut(1_000, 0, 0, 500)), None)], marked::NOW).unwrap();
            e.apply(&[shape(&target, None, Some(angle))], marked::NOW).unwrap();
            let before = item(&mut e, &target);
            let drawn = svgs(&mut e);
            e.apply(&[flip(&target, true, false)], marked::NOW).unwrap();
            let now = item(&mut e, &target);
            assert!(near(edges(&now), edges(&before)), "hwpx {hwpx} {angle}: 자리");
            let shape_now = now.shape.unwrap();
            assert_eq!((shape_now.angle, shape_now.flip), (angle, PicFlip { horz: true, vert: false }));
            // 잘라 낸 변은 보이는 대로 말한다.
            let (was, crop) = (before.shape.unwrap().crop.unwrap(), shape_now.crop.unwrap());
            assert_eq!((crop.left, crop.right, crop.top, crop.bottom), (was.right, was.left, was.top, was.bottom));
            assert_ne!(svgs(&mut e), drawn, "그림이 달라졌다");
            saved_as_seen(&mut e, &target).unwrap();
            e.apply(&[flip(&target, true, true)], marked::NOW).unwrap();
            saved_as_seen(&mut e, &target).unwrap();
            // 같은 것을 다시 시키면 아무 일도 없다.
            let rev = e.revision();
            e.apply(&[flip(&target, true, true)], marked::NOW).unwrap();
            assert_eq!(e.revision(), rev);
            e.undo(marked::NOW).unwrap();
            e.undo(marked::NOW).unwrap();
            assert_eq!(svgs(&mut e), drawn, "되돌린 모습");
        }
    }
}
