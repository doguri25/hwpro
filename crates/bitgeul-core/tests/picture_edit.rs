//! 그림 명령(M3c T3): 넣기·바꾸기·지우기, 되돌리기, 잠금, 그려 보기.
//! `cargo test -p bitgeul-core --all-features --test picture_edit`
#![cfg(feature = "testkit")]

use bitgeul_core::engine::DocEngine;
use bitgeul_core::preserve::{merge, verify, CaptureOptions, Need, PreserveOptions};
use bitgeul_core::protocol::{CellStep, EditCmd, ErrorCode, PicRef, Placement, TextPos};
use bitgeul_core::testkit::{
    cell_object_fixture, e2e_pictures_fixture, inner_hwp_fixture, inner_hwpx_fixture, locked_picture_fixture, object_fixture, picture_fixture,
    png_bytes, ObjectKind, PICTURE_FIXTURE_TABLE_PARA,
};
use rhwp::model::control::Control;
use rhwp::model::image::Picture;
use rhwp::DocumentCore;
use sha2::{Digest, Sha256};

// ---- 도우미 ----

fn body(para: u32, offset: u32) -> TextPos {
    TextPos { section: 0, para, offset, cell: Vec::new() }
}

fn body_pic(core: &DocumentCore, para: usize, control: usize) -> &Picture {
    match &core.document().sections[0].paragraphs[para].controls[control] {
        Control::Picture(p) => p,
        other => panic!("그림 아님: {other:?}"),
    }
}

fn cell_pic(core: &DocumentCore, cell: usize, control: usize) -> &Picture {
    let Control::Table(t) = &core.document().sections[0].paragraphs[1].controls[0] else { panic!("표 아님") };
    match &t.cells[cell].paragraphs[0].controls[control] {
        Control::Picture(p) => p,
        other => panic!("그림 아님: {other:?}"),
    }
}

/// 그림의 바이트 해시(모형의 묶음 데이터, 1부터의 순번).
fn pic_hash(core: &DocumentCore, pic: &Picture) -> [u8; 32] {
    let i = usize::from(pic.image_attr.bin_data_id) - 1;
    Sha256::digest(core.document().bin_data_content[i].data.load()).into()
}

/// 그림 지문: 배치·크기·오프셋·묶음 번호.
fn pic_shape(p: &Picture) -> (bool, String, u32, u32, u32, u32, u16) {
    let c = &p.common;
    (
        c.treat_as_char,
        format!("{:?}", c.text_wrap),
        c.width,
        c.height,
        c.horizontal_offset,
        c.vertical_offset,
        p.image_attr.bin_data_id,
    )
}

/// hwp로 내보내 다시 연 모형.
fn reopen(core: &DocumentCore) -> DocumentCore {
    DocumentCore::from_bytes(&core.export_hwp_native().expect("내보내기")).expect("다시 열기")
}

// ---- Step 1: 길 찾기(rhwp가 되는지 본다) ----

#[test]
fn probe_fragment_restores_deleted_body_picture() {
    let mut e = DocEngine::open(&object_fixture(ObjectKind::Picture)).unwrap();
    let core = e.core_mut_for_test();
    let before = pic_shape(body_pic(core, 3, 0));
    let hash = pic_hash(core, body_pic(core, 3, 0));
    let n = core.document().sections[0].paragraphs[3].controls.len();
    let frag = core.capture_delete_range_native(0, 3, 3).unwrap();
    core.delete_picture_control_native(0, 3, 0).unwrap();
    assert_eq!(core.document().sections[0].paragraphs[3].controls.len(), n - 1);
    core.restore_delete_fragment_native(frag).unwrap();
    assert_eq!(core.document().sections[0].paragraphs[3].controls.len(), n);
    assert_eq!(pic_shape(body_pic(core, 3, 0)), before);
    let again = reopen(core);
    assert_eq!(pic_hash(&again, body_pic(&again, 3, 0)), hash);
}

#[test]
fn probe_fragment_restores_deleted_cell_picture() {
    let mut e = DocEngine::open(&cell_object_fixture()).unwrap();
    let core = e.core_mut_for_test();
    let before = pic_shape(cell_pic(core, 1, 0));
    let hash = pic_hash(core, cell_pic(core, 1, 0));
    let frag = core.capture_delete_range_native(0, 1, 1).unwrap();
    core.delete_cell_picture_control_by_path_native(
        0,
        1,
        r#"[{"controlIndex":0,"cellIndex":1,"cellParaIndex":0}]"#,
        0,
    )
    .unwrap();
    let Control::Table(t) = &core.document().sections[0].paragraphs[1].controls[0] else { panic!() };
    assert!(t.cells[1].paragraphs[0].controls.is_empty(), "칸 그림이 지워짐");
    core.restore_delete_fragment_native(frag).unwrap();
    assert_eq!(pic_shape(cell_pic(core, 1, 0)), before);
    let again = reopen(core);
    assert_eq!(pic_hash(&again, cell_pic(&again, 1, 0)), hash);
}

#[test]
fn probe_fragment_restores_placement_change() {
    let mut e = DocEngine::open(&object_fixture(ObjectKind::Picture)).unwrap();
    let core = e.core_mut_for_test();
    core.set_picture_properties_native(0, 3, 0, r#"{"treatAsChar":true}"#).unwrap();
    let para = core.document().sections[0].paragraphs[3].clone();
    let before = pic_shape(body_pic(core, 3, 0));
    let frag = core.capture_delete_range_native(0, 3, 3).unwrap();
    core.set_picture_properties_native(0, 3, 0, r#"{"treatAsChar":false,"textWrap":"Square"}"#).unwrap();
    assert!(!body_pic(core, 3, 0).common.treat_as_char);
    core.restore_delete_fragment_native(frag).unwrap();
    assert_eq!(pic_shape(body_pic(core, 3, 0)), before);
    assert_eq!(core.document().sections[0].paragraphs[3].line_segs, para.line_segs, "줄 배치까지 같다");
}

#[test]
fn probe_swap_restores_size_and_offset() {
    let mut e = DocEngine::open(&object_fixture(ObjectKind::Picture)).unwrap();
    let core = e.core_mut_for_test();
    let set = |core: &mut DocumentCore, w: u32, h: u32, x: i32, y: i32| {
        let json = format!(r#"{{"width":{w},"height":{h},"horzOffset":{x},"vertOffset":{y}}}"#);
        core.set_picture_properties_native(0, 4, 0, &json).unwrap();
    };
    set(core, 12000, 9000, 1000, 1000);
    let a = pic_shape(body_pic(core, 4, 0));
    let id = core.capture_picture_transform_native(r#"{"sec":0,"ppi":4,"ci":0}"#).unwrap();
    set(core, 6000, 4500, 9000, 4000);
    let b = pic_shape(body_pic(core, 4, 0));
    assert_eq!((b.2, b.3, b.4, b.5), (6000, 4500, 9000, 4000));
    core.swap_picture_transform_native(id).unwrap();
    assert_eq!(pic_shape(body_pic(core, 4, 0)), a);
    core.swap_picture_transform_native(id).unwrap();
    assert_eq!(pic_shape(body_pic(core, 4, 0)), b);
    core.discard_picture_transform_native(id);
    assert!(core.swap_picture_transform_native(id).is_err());
}

/// 쪽 개체 목록에서 칸 그림 네모(x, y, w, h)와 그 표의 네모.
fn layout(core: &DocumentCore) -> (Vec<[f64; 4]>, Vec<[f64; 4]>) {
    let v: serde_json::Value = serde_json::from_str(&core.get_page_control_layout_native(0).unwrap()).unwrap();
    let rect = |c: &serde_json::Value| {
        ["x", "y", "w", "h"].map(|k| c.get(k).and_then(serde_json::Value::as_f64).unwrap_or(0.0))
    };
    let controls = v["controls"].as_array().unwrap();
    let images = controls.iter().filter(|c| c["type"] == "image" && c.get("cellPath").is_some()).map(rect).collect();
    let tables = controls.iter().filter(|c| c["type"] == "table").map(rect).collect();
    (images, tables)
}

#[test]
fn probe_cell_picture_inline_lays_out() {
    let mut e = DocEngine::open(&bitgeul_core::testkit::edit_fixture(bitgeul_core::testkit::EditFixture::Table)).unwrap();
    let core = e.core_mut_for_test();
    let png = bitgeul_core::testkit::png_bytes(20, 10);
    let r = core
        .insert_picture_in_cell_native(0, 1, 2, &[(0, 1, 0)], &png, 1500, 750, 20, 10, "png", "", None, None)
        .unwrap();
    let v: serde_json::Value = serde_json::from_str(&r).unwrap();
    let ci = v["controlIdx"].as_u64().unwrap();
    core.set_cell_picture_properties_by_path_native(
        0,
        1,
        r#"[{"controlIndex":0,"cellIndex":1,"cellParaIndex":0}]"#,
        ci as usize,
        r#"{"treatAsChar":true}"#,
    )
    .unwrap();
    let Control::Table(t) = &core.document().sections[0].paragraphs[1].controls[0] else { panic!() };
    let Control::Picture(p) = &t.cells[1].paragraphs[0].controls[ci as usize] else { panic!() };
    assert!(p.common.treat_as_char);
    let (images, tables) = layout(core);
    assert_eq!(images.len(), 1, "칸 그림 하나: {images:?}");
    let [x, y, w, h] = images[0];
    let [tx, ty, tw, th] = tables[0];
    assert!(x >= tx && y >= ty && x + w <= tx + tw + 0.5 && y + h <= ty + th + 0.5, "그림 {images:?}이 표 {tables:?} 안");
    assert!((w - 20.0).abs() < 0.6 && (h - 10.0).abs() < 0.6, "크기 그대로");
}

// ---- Step 2: 동작 ----

const OFF: CaptureOptions = CaptureOptions { inner: false, top_text: false, ext_payload: false };
const INNER: CaptureOptions = CaptureOptions { inner: true, top_text: true, ext_payload: true };
const T: u32 = PICTURE_FIXTURE_TABLE_PARA;

fn st(control: u32, cell: u32, para: u32) -> CellStep {
    CellStep { control, cell, para }
}

fn open(o: &[u8]) -> DocEngine {
    DocEngine::open(o).expect("열기")
}

/// 단위 안 병합 선택지를 정해 연다(엔진 상수에 기대지 않는다).
fn open_with(o: &[u8], opt: CaptureOptions) -> DocEngine {
    let mut e = open(o);
    e.set_capture_options_for_test(opt);
    e
}

fn pr(para: u32, cell: Vec<CellStep>, control: u32) -> PicRef {
    PicRef { section: 0, para, cell, control }
}

fn ins(at: TextPos, name: &str, size: Option<(u32, u32)>, placement: Placement) -> EditCmd {
    EditCmd::InsertPicture {
        at,
        name: name.to_string(),
        width: size.map(|s| s.0),
        height: size.map(|s| s.1),
        placement,
    }
}

fn set(target: PicRef) -> EditCmd {
    EditCmd::SetPicture { target, width: None, height: None, natural: false, dx: 0, dy: 0, placement: None }
}

fn with(cmd: EditCmd, f: impl FnOnce(&mut Option<u32>, &mut Option<u32>, &mut bool, &mut i32, &mut i32, &mut Option<Placement>)) -> EditCmd {
    let mut cmd = cmd;
    if let EditCmd::SetPicture { width, height, natural, dx, dy, placement, .. } = &mut cmd {
        f(width, height, natural, dx, dy, placement);
    }
    cmd
}

fn del(target: PicRef) -> EditCmd {
    EditCmd::DeletePicture { target }
}

/// `r`이 가리키는 모형 그림.
fn pic<'a>(e: &'a DocEngine, r: &PicRef) -> &'a Picture {
    let mut p = &e.core_for_test().document().sections[r.section as usize].paragraphs[r.para as usize];
    for s in &r.cell {
        let Control::Table(t) = &p.controls[s.control as usize] else { panic!("표 아님") };
        p = &t.cells[s.cell as usize].paragraphs[s.para as usize];
    }
    match &p.controls[r.control as usize] {
        Control::Picture(pic) => pic,
        other => panic!("그림 아님: {other:?}"),
    }
}

fn controls(e: &DocEngine, para: usize) -> usize {
    e.core_for_test().document().sections[0].paragraphs[para].controls.len()
}

fn texts(e: &DocEngine) -> Vec<String> {
    e.core_for_test().document().sections[0].paragraphs.iter().map(|p| p.text.clone()).collect()
}

/// 문서 전체 그림 수(본문·표 칸, 재귀).
fn picture_count(e: &DocEngine) -> usize {
    fn walk(ps: &[rhwp::model::paragraph::Paragraph]) -> usize {
        ps.iter()
            .flat_map(|p| &p.controls)
            .map(|c| match c {
                Control::Picture(_) => 1,
                Control::Table(t) => t.cells.iter().map(|c| walk(&c.paragraphs)).sum(),
                _ => 0,
            })
            .sum()
    }
    walk(&e.core_for_test().document().sections[0].paragraphs)
}

/// 쪽 0의 가장 좁은 단 너비(HU).
fn column_hu(e: &DocEngine) -> u32 {
    let v: serde_json::Value = serde_json::from_str(&e.core_for_test().get_page_info_native(0).unwrap()).unwrap();
    let w = v["columns"].as_array().unwrap().iter().map(|c| c["width"].as_f64().unwrap()).fold(f64::INFINITY, f64::min);
    (w * 75.0).round() as u32
}

fn last_para(e: &DocEngine) -> u32 {
    e.core_for_test().document().sections[0].paragraphs.len() as u32 - 1
}

#[test]
fn insert_inline_in_body_selects_picture() {
    let mut e = open(&picture_fixture(false));
    let name = e.put_picture(png_bytes(320, 240)).unwrap().name;
    assert!(320 * 75 < column_hu(&e));
    let r = e.apply(&[ins(body(5, 1), &name, None, Placement::Inline)], 0).unwrap();
    let at = r.picture.clone().expect("넣은 그림이 골라짐");
    assert_eq!(at, pr(5, vec![], 0));
    let p = pic(&e, &at);
    assert!(p.common.treat_as_char);
    assert_eq!((p.common.width, p.common.height), (320 * 75, 240 * 75));
    assert_eq!(r.caret.pos, body(5, 1));
    assert_eq!(e.picture_store_names_for_test(), vec![name]);
    // 글 명령의 결과에는 그림이 없다.
    let r = e.apply(&[EditCmd::InsertText { at: body(0, 0), text: "가".into() }], 5000).unwrap();
    assert_eq!(r.picture, None);
}

#[test]
fn insert_wrap_and_front_place_at_text_position() {
    let mut e = open(&picture_fixture(false));
    let name = e.put_picture(png_bytes(64, 48)).unwrap().name;
    let r = e.apply(&[ins(body(5, 1), &name, None, Placement::Wrap)], 0).unwrap();
    let p = pic(&e, r.picture.as_ref().unwrap());
    assert!(!p.common.treat_as_char);
    assert_eq!(format!("{:?}", p.common.text_wrap), "Square");
    assert!(p.common.vertical_offset > 0, "글 자리의 쪽 위 자리로 떠 있다(쪽 맨 위가 아니다)");
    let r = e.apply(&[ins(body(5, 0), &name, None, Placement::Front)], 2000).unwrap();
    let p = pic(&e, r.picture.as_ref().unwrap());
    assert_eq!(format!("{:?}", p.common.text_wrap), "InFrontOfText");
    // 칸: 둘러싸기는 rhwp 칸 넣기 그대로, 글 위에는 배치만.
    let at = TextPos { section: 0, para: T, offset: 0, cell: vec![st(0, 2, 0)] };
    let r = e.apply(&[ins(at.clone(), &name, None, Placement::Wrap)], 4000).unwrap();
    assert_eq!(format!("{:?}", pic(&e, r.picture.as_ref().unwrap()).common.text_wrap), "Square");
    let r = e.apply(&[ins(at, &name, None, Placement::Front)], 6000).unwrap();
    assert_eq!(format!("{:?}", pic(&e, r.picture.as_ref().unwrap()).common.text_wrap), "InFrontOfText");
}

#[test]
fn default_size_shrinks_to_column_and_cell_width() {
    let mut e = open(&picture_fixture(false));
    let wide = e.put_picture(png_bytes(4000, 100)).unwrap().name;
    let small = e.put_picture(png_bytes(40, 30)).unwrap().name;
    let col = column_hu(&e);
    let r = e.apply(&[ins(body(5, 0), &wide, None, Placement::Inline)], 0).unwrap();
    let p = pic(&e, r.picture.as_ref().unwrap());
    assert_eq!(p.common.width, col, "본문 단 너비로 줄인다");
    assert_eq!(p.common.height, ((100u64 * 75 * u64::from(col) + 150_000) / 300_000) as u32, "비율");
    // 칸 0: 칸 너비 − 안 여백.
    let cell_inner = {
        let Control::Table(t) = &e.core_for_test().document().sections[0].paragraphs[T as usize].controls[0] else {
            panic!()
        };
        let c = &t.cells[0];
        let pad = if c.apply_inner_margin { &c.padding } else { &t.padding };
        (i64::from(c.width) - i64::from(pad.left) - i64::from(pad.right)) as u32
    };
    let at = TextPos { section: 0, para: T, offset: 2, cell: vec![st(0, 0, 0)] };
    let r = e.apply(&[ins(at.clone(), &wide, None, Placement::Inline)], 2000).unwrap();
    assert_eq!(pic(&e, r.picture.as_ref().unwrap()).common.width, cell_inner);
    // 작은 그림은 키우지 않는다.
    let r = e.apply(&[ins(at, &small, None, Placement::Inline)], 4000).unwrap();
    let p = pic(&e, r.picture.as_ref().unwrap());
    assert_eq!((p.common.width, p.common.height), (40 * 75, 30 * 75));
}

#[test]
fn insert_in_cell_goes_into_cell_paragraph() {
    let mut e = open(&picture_fixture(false));
    let name = e.put_picture(png_bytes(20, 10)).unwrap().name;
    let top = controls(&e, T as usize);
    let at = TextPos { section: 0, para: T, offset: 2, cell: vec![st(0, 1, 0)] };
    let r = e.apply(&[ins(at, &name, None, Placement::Inline)], 0).unwrap();
    let r = r.picture.unwrap();
    assert_eq!(r.cell, vec![st(0, 1, 0)]);
    assert_eq!(r.control, 1, "칸 1의 원래 그림(글 처음) 뒤");
    assert!(pic(&e, &r).common.treat_as_char);
    assert_eq!(controls(&e, T as usize), top, "표를 품은 문단의 컨트롤 수는 그대로");
    e.undo(1000).unwrap().unwrap();
    let Control::Table(t) = &e.core_for_test().document().sections[0].paragraphs[T as usize].controls[0] else { panic!() };
    assert_eq!(t.cells[1].paragraphs[0].controls.len(), 1);
}

#[test]
fn set_picture_size_move_placement_in_one_command() {
    let mut e = open(&picture_fixture(false));
    // 떠 있는 그림(문단 4): 크기와 옮기기를 한 번에.
    let r4 = pr(4, vec![], 0);
    let start = pic_shape(pic(&e, &r4));
    let cmd = with(set(r4.clone()), |w, h, _, dx, dy, _| {
        *w = Some(9000);
        *h = Some(6750);
        *dx = 750;
        *dy = 1500;
    });
    let r = e.apply(&[cmd], 0).unwrap();
    assert_eq!(r.picture, Some(r4.clone()));
    let moved = pic_shape(pic(&e, &r4));
    assert_eq!((moved.2, moved.3), (9000, 6750));
    assert_eq!((moved.4, moved.5), (start.4 + 750, start.5 + 1500));
    e.undo(1000).unwrap().unwrap();
    assert_eq!(pic_shape(pic(&e, &r4)), start, "되돌리기 한 번에 원래대로");
    e.redo(2000).unwrap().unwrap();
    assert_eq!(pic_shape(pic(&e, &r4)), moved, "다시 하기 한 번에 다시");
    e.undo(3000).unwrap().unwrap();
    e.redo(4000).unwrap().unwrap();
    assert_eq!(pic_shape(pic(&e, &r4)), moved);

    // 글자처럼 둔 그림: dx는 무시(기록도 없다).
    let name = e.put_picture(png_bytes(40, 30)).unwrap().name;
    let ri = e.apply(&[ins(body(5, 1), &name, None, Placement::Inline)], 5000).unwrap().picture.unwrap();
    e.undo(5100).unwrap().unwrap();
    e.redo(5200).unwrap().unwrap();
    // 다시 넣기는 묶음을 새로 올린다(번호가 바뀔 수 있다; 쓰지 않는 묶음은 저장 때 정리된다).
    let inline = pic_shape(pic(&e, &ri));
    let rev = e.revision();
    e.apply(&[with(set(ri.clone()), |_, _, _, dx, _, _| *dx = 750)], 6000).unwrap();
    assert_eq!(pic_shape(pic(&e, &ri)), inline);
    assert!(e.revision() >= rev);

    // 글자처럼 → 글 위에 → 글자처럼: 되돌리기·다시 하기가 줄 배치까지 맞다.
    let para = |e: &DocEngine| e.core_for_test().document().sections[0].paragraphs[5].clone();
    let p0 = para(&e);
    e.apply(&[with(set(ri.clone()), |_, _, _, _, _, p| *p = Some(Placement::Front))], 7000).unwrap();
    assert_eq!(format!("{:?}", pic(&e, &ri).common.text_wrap), "InFrontOfText");
    assert!(!pic(&e, &ri).common.treat_as_char);
    let p1 = para(&e);
    e.apply(&[with(set(ri.clone()), |_, _, _, _, _, p| *p = Some(Placement::Inline))], 8000).unwrap();
    assert!(pic(&e, &ri).common.treat_as_char);
    let p2 = para(&e);
    e.undo(9000).unwrap().unwrap();
    assert_eq!(para(&e).line_segs, p1.line_segs);
    assert_eq!(pic_shape(pic(&e, &ri)), pic_shape(match &p1.controls[0] { Control::Picture(p) => p, _ => panic!() }));
    e.undo(9100).unwrap().unwrap();
    assert_eq!(para(&e).line_segs, p0.line_segs);
    assert_eq!(pic_shape(pic(&e, &ri)), inline);
    e.redo(9200).unwrap().unwrap();
    e.redo(9300).unwrap().unwrap();
    assert_eq!(para(&e).line_segs, p2.line_segs);
    assert!(pic(&e, &ri).common.treat_as_char);
}

#[test]
fn natural_size_command() {
    let mut e = open(&picture_fixture(false));
    let name = e.put_picture(png_bytes(320, 240)).unwrap().name;
    let r = e.apply(&[ins(body(5, 1), &name, Some((6000, 4500)), Placement::Wrap)], 0).unwrap().picture.unwrap();
    assert_eq!((pic(&e, &r).common.width, pic(&e, &r).common.height), (6000, 4500));
    e.apply(&[with(set(r.clone()), |_, _, n, _, _, _| *n = true)], 1000).unwrap();
    assert_eq!((pic(&e, &r).common.width, pic(&e, &r).common.height), (320 * 75, 240 * 75));
    // 이미 원래 크기면 할 일이 없다(기록 없음).
    let (undo_before, _) = (e.undo(2000).unwrap().is_some(), e.redo(2100).unwrap());
    assert!(undo_before);
    e.apply(&[with(set(r.clone()), |_, _, n, _, _, _| *n = true)], 3000).unwrap();
    e.undo(4000).unwrap().unwrap();
    assert_eq!(pic(&e, &r).common.width, 6000, "할 일 없는 원래 크기는 기록되지 않아 되돌리기가 앞 명령을 되돌린다");
}

#[test]
fn delete_and_undo_restores_same_place_props_bytes() {
    let mut e = open(&picture_fixture(false));
    for r in [pr(3, vec![], 0), pr(T, vec![st(0, 1, 0)], 0)] {
        let shape = pic_shape(pic(&e, &r));
        let hash = pic_hash(e.core_for_test(), pic(&e, &r));
        let n = picture_count(&e);
        let res = e.apply(&[del(r.clone())], 0).unwrap();
        assert_eq!(res.picture, None);
        assert_eq!(picture_count(&e), n - 1);
        e.undo(1000).unwrap().unwrap();
        assert_eq!(picture_count(&e), n);
        assert_eq!(pic_shape(pic(&e, &r)), shape);
        let again = reopen(e.core_for_test());
        let back = match r.cell.is_empty() {
            true => body_pic(&again, 3, 0),
            false => {
                let Control::Table(t) = &again.document().sections[0].paragraphs[T as usize].controls[0] else { panic!() };
                match &t.cells[1].paragraphs[0].controls[0] {
                    Control::Picture(p) => p,
                    _ => panic!(),
                }
            }
        };
        assert_eq!(pic_hash(&again, back), hash, "바이트도 같다");
        // 다시 하기는 다시 지운다.
        e.redo(2000).unwrap().unwrap();
        assert_eq!(picture_count(&e), n - 1);
        e.undo(3000).unwrap().unwrap();
    }
}

/// 줄 배치(rhwp가 다시 잰 값과 그 표지)를 칸 문단까지 지운다.
fn strip_layout(ps: &mut [rhwp::model::paragraph::Paragraph]) {
    for p in ps {
        p.line_segs.clear();
        p.layout_space_metrics.clear();
        for c in &mut p.controls {
            if let Control::Table(t) = c {
                for cell in &mut t.cells {
                    strip_layout(&mut cell.paragraphs);
                }
            }
        }
    }
}

#[test]
fn insert_undo_leaves_document_unchanged() {
    for hwpx in [false, true] {
        let o = picture_fixture(hwpx);
        let mut e = open(&o);
        let name = e.put_picture(png_bytes(64, 48)).unwrap().name;
        let before_text = texts(&e);
        e.ensure_base_for_test().unwrap();
        let journal = e.journal().clone();
        let n = picture_count(&e);
        e.apply(&[ins(body(5, 1), &name, None, Placement::Inline)], 0).unwrap();
        e.undo(1000).unwrap().unwrap();
        assert_eq!(texts(&e), before_text);
        assert_eq!(picture_count(&e), n);
        assert!(e.picture_store_names_for_test().contains(&name), "다시 할 것이 가리키는 이름은 둔다");
        assert_eq!(e.journal(), &journal, "지도도 처음");
        // 저장(병합)한 결과가 원본과 같다. rhwp는 되돌린 뒤에도 다시 잰 줄 배치를 들고 있어
        // (inner_hwpx.rs `edit_then_undo_saves_original`과 같은 사정) 줄 배치만 빼고 비교한다.
        let snap = e.export_for_save().unwrap();
        let (out, _) = merge(&snap.base, &snap.r1, &snap.journal, &PreserveOptions::default()).expect("병합");
        let strip = |b: &[u8]| {
            let c = DocumentCore::from_bytes(b).unwrap();
            let d = c.document();
            let mut paras = d.sections[0].paragraphs.clone();
            strip_layout(&mut paras);
            (paras.iter().map(|p| format!("{p:?}")).collect::<Vec<_>>(), d.bin_data_content.len())
        };
        let (x, y) = (strip(&out), strip(&o));
        assert!(x == y, "넣고 되돌린 저장본 = 원본(줄 배치 빼고, hwpx={hwpx})");
    }
}

#[test]
fn insert_same_picture_twice() {
    let mut e = open(&picture_fixture(false));
    let name = e.put_picture(png_bytes(30, 20)).unwrap().name;
    let bins = e.core_for_test().document().bin_data_content.len();
    // 글 위에 두어 줄 배치를 바꾸지 않는다(이 문서는 1쪽 끝까지 차 있다).
    let a = e.apply(&[ins(body(5, 1), &name, None, Placement::Front)], 0).unwrap().picture.unwrap();
    let b = e.apply(&[ins(body(5, 1), &name, None, Placement::Front)], 2000).unwrap().picture.unwrap();
    assert_eq!((a.control, b.control), (0, 1), "같은 글 자리에서는 앞 그림 뒤에 들어간다");
    assert_eq!(controls(&e, 5), 2);
    assert_eq!(e.core_for_test().document().bin_data_content.len(), bins + 2, "문서에는 묶음이 둘");
    assert_eq!(e.picture_store_names_for_test(), vec![name.clone()], "그림 표는 이름 하나");
    e.undo(3000).unwrap().unwrap();
    assert_eq!(controls(&e, 5), 1);
    e.undo(3100).unwrap().unwrap();
    assert_eq!(controls(&e, 5), 0);
    // 저장도 통과한다.
    e.redo(4000).unwrap().unwrap();
    e.redo(4100).unwrap().unwrap();
    let snap = e.export_for_save().unwrap();
    let (out, _) = merge(&snap.base, &snap.r1, &snap.journal, &PreserveOptions::default()).expect("병합");
    verify(&out, &snap.r1, &snap.text, &snap.pictures, &snap.shapes).expect("검증");
}

#[test]
fn picture_cmd_must_be_alone() {
    let mut e = open(&picture_fixture(false));
    let name = e.put_picture(png_bytes(30, 20)).unwrap().name;
    let rev = e.revision();
    let text = EditCmd::InsertText { at: body(0, 0), text: "가".into() };
    let err = e.apply(&[text.clone(), ins(body(5, 1), &name, None, Placement::Inline)], 0).unwrap_err();
    assert_eq!(err.code, ErrorCode::BadPosition);
    let err = e.apply(&[del(pr(3, vec![], 0)), del(pr(4, vec![], 0))], 0).unwrap_err();
    assert_eq!(err.code, ErrorCode::BadPosition);
    assert_eq!(e.revision(), rev);
    assert_eq!(texts(&e)[0], "첫 문단");
    assert!(e.undo(10).unwrap().is_none());
}

#[test]
fn unknown_name_is_bad_args() {
    let mut e = open(&picture_fixture(false));
    let err = e.apply(&[ins(body(5, 1), &"0".repeat(64), None, Placement::Inline)], 0).unwrap_err();
    assert_eq!(err.code, ErrorCode::BadArgs);
    assert_eq!(e.revision(), 0);
}

#[test]
fn set_picture_on_non_picture_is_bad_position() {
    let mut e = open(&picture_fixture(false));
    for r in [
        pr(T, vec![], 0),                // 표
        pr(3, vec![], 9),                // 범위 밖 컨트롤
        pr(99, vec![], 0),               // 없는 문단
        pr(T, vec![st(0, 0, 0)], 0),     // 그림 없는 칸 문단
        pr(T, vec![st(0, 9, 0)], 0),     // 없는 칸
        pr(0, vec![], 0),                // 구역 정의
    ] {
        let cmd = with(set(r.clone()), |_, _, _, dx, _, _| *dx = 75);
        assert_eq!(e.apply(&[cmd], 0).unwrap_err().code, ErrorCode::BadPosition, "{r:?}");
        assert_eq!(e.apply(&[del(r.clone())], 0).unwrap_err().code, ErrorCode::BadPosition, "{r:?}");
    }
    assert_eq!(e.revision(), 0);
}

#[test]
fn too_small_is_bad_position() {
    let mut e = open(&picture_fixture(false));
    let name = e.put_picture(png_bytes(30, 20)).unwrap().name;
    let small = with(set(pr(3, vec![], 0)), |w, h, _, _, _, _| {
        *w = Some(599);
        *h = Some(600);
    });
    assert_eq!(e.apply(&[small], 0).unwrap_err().code, ErrorCode::BadPosition);
    let half = with(set(pr(3, vec![], 0)), |w, _, _, _, _, _| *w = Some(6000));
    assert_eq!(e.apply(&[half], 0).unwrap_err().code, ErrorCode::BadPosition, "크기는 둘 다");
    let both = with(set(pr(3, vec![], 0)), |w, h, n, _, _, _| {
        *w = Some(6000);
        *h = Some(6000);
        *n = true;
    });
    assert_eq!(e.apply(&[both], 0).unwrap_err().code, ErrorCode::BadPosition, "natural과 크기를 함께");
    let tiny = ins(body(5, 1), &name, Some((600, 599)), Placement::Inline);
    assert_eq!(e.apply(&[tiny], 0).unwrap_err().code, ErrorCode::BadPosition);
    assert_eq!(e.revision(), 0);
}

#[test]
fn split_and_join_after_insert_then_undo_all() {
    let mut e = open(&picture_fixture(false));
    let name = e.put_picture(png_bytes(30, 20)).unwrap().name;
    let start = texts(&e);
    e.ensure_base_for_test().unwrap();
    let journal = e.journal().clone();
    let pics = picture_count(&e);
    e.apply(&[ins(body(5, 1), &name, None, Placement::Inline)], 0).unwrap();
    e.apply(&[EditCmd::SplitParagraph { at: body(5, 1) }], 2000).unwrap();
    assert_eq!(texts(&e).len(), start.len() + 1);
    e.apply(&[EditCmd::JoinWithPrevious { at: body(6, 0) }], 4000).unwrap();
    assert_eq!(texts(&e).len(), start.len());
    assert_eq!(picture_count(&e), pics + 1);
    for t in 0..3 {
        e.undo(5000 + t).unwrap().unwrap();
    }
    assert_eq!(texts(&e), start);
    assert_eq!(picture_count(&e), pics);
    assert_eq!(e.journal(), &journal, "지도도 처음");
    assert!(e.undo(6000).unwrap().is_none());
}

#[test]
fn delete_text_range_over_inserted_picture() {
    let mut e = open(&picture_fixture(false));
    let name = e.put_picture(png_bytes(30, 20)).unwrap().name;
    e.apply(&[ins(body(5, 1), &name, None, Placement::Inline)], 0).unwrap();
    assert_eq!(controls(&e, 5), 1);
    // 그림이 범위 안쪽(0 < 1 < 2)이라 글과 함께 지운다(M2 개체 지키기 규칙: 경계가 아닌 개체).
    e.apply(&[EditCmd::DeleteRange { from: body(5, 0), to: body(5, 2) }], 2000).unwrap();
    assert_eq!((texts(&e)[5].as_str(), controls(&e, 5)), ("", 0));
    e.undo(3000).unwrap().unwrap();
    assert_eq!((texts(&e)[5].as_str(), controls(&e, 5)), ("파하", 1));
    // 경계(글 처음)에 붙은 그림은 지우지 않는다.
    e.apply(&[EditCmd::DeleteRange { from: body(5, 1), to: body(5, 2) }], 4000).unwrap();
    assert_eq!((texts(&e)[5].as_str(), controls(&e, 5)), ("파", 1));
    e.undo(5000).unwrap().unwrap();
    e.undo(5100).unwrap().unwrap();
    assert_eq!((texts(&e)[5].as_str(), controls(&e, 5)), ("파하", 0));
}

#[test]
fn tall_picture_at_page_end_adds_page() {
    let mut e = open(&picture_fixture(false));
    assert_eq!(e.page_count(), 1);
    let name = e.put_picture(png_bytes(40, 30)).unwrap().name;
    let last = last_para(&e);
    let r = e.apply(&[ins(body(last, 0), &name, Some((6000, 300 * 75)), Placement::Inline)], 0).unwrap();
    assert_eq!(r.page_count, 2, "쪽이 는다");
    assert_eq!(e.page_count(), 2);
    let r = e.undo(1000).unwrap().unwrap();
    assert_eq!(r.page_count, 1, "되돌리면 줄어든다");
}

#[test]
fn unrenderable_insert_is_rolled_back() {
    let mut e = open(&picture_fixture(false));
    let name = e.put_picture(png_bytes(64, 48)).unwrap().name;
    let svg0 = e.render_svg(0).unwrap().to_string();
    let page0 = svg0.len();
    e.set_svg_cap_for_test(page0 + 16);
    let n = picture_count(&e);
    // 글 위에 두어 다른 글이 쪽 밖으로 밀리지 않게 한다(쪽 0의 SVG는 그림만큼만 커진다).
    let err = e.apply(&[ins(body(5, 1), &name, None, Placement::Front)], 0).unwrap_err();
    assert_eq!(err.code, ErrorCode::PictureUnrenderable);
    assert_eq!(picture_count(&e), n);
    assert!(e.undo(1000).unwrap().is_none(), "기록 없음");
    assert!(e.redo(1100).unwrap().is_none(), "다시 하기 목록에도 없다");
    // 넣기 전 조각으로 거두므로 쪽 0의 SVG가 처음과 바이트까지 같다(T3b).
    e.set_svg_cap_for_test(usize::MAX);
    assert_eq!(e.render_svg(0).unwrap().to_string(), svg0, "거둔 쪽은 넣기 전과 같다");
}

/// 그림 명령 하나가 잠김으로 거절되는가(문서는 그대로).
fn refused(e: &mut DocEngine, cmd: EditCmd) -> bool {
    let rev = e.revision();
    match e.apply(&[cmd], 0) {
        Err(err) if err.code == ErrorCode::PartLocked => {
            assert_eq!(e.revision(), rev);
            true
        }
        Err(err) => panic!("다른 오류: {err}"),
        Ok(_) => {
            e.undo(1).unwrap().unwrap();
            false
        }
    }
}

#[test]
fn picture_lock_equals_unit_open() {
    for hwpx in [false, true] {
        for opt in [OFF, INNER] {
            let mut e = open_with(&locked_picture_fixture(hwpx), opt);
            let base = e.ensure_base_for_test().unwrap();
            let n = e.core_for_test().document().sections[0].paragraphs.len() as u32;
            for o in 0..n {
                let top = body(o, 0);
                let locked = e.pos_need_locked_for_test(&top, Need::Whole).unwrap();
                assert_eq!(locked, !base.unit_open(0, o), "단위 {o} (hwpx={hwpx}, {opt:?})");
                assert_eq!(e.picture_locked_for_test(&pr(o, vec![], 0)).unwrap(), locked);
            }
            assert!(!base.unit_open(0, 2) && base.unit_open(0, 1) && base.unit_open(0, 3));
            // 그림 명령의 잠금도 같다.
            for o in 1..=4u32 {
                let cmd = with(set(pr(o, vec![], 0)), |_, _, _, dx, _, _| *dx = 750);
                assert_eq!(refused(&mut e, cmd), !base.unit_open(0, o), "단위 {o}");
            }
            // 새 문단(나눈 뒤)은 열림.
            e.apply(&[EditCmd::SplitParagraph { at: body(5, 2) }], 0).unwrap();
            assert!(!e.pos_need_locked_for_test(&body(6, 0), Need::Whole).unwrap());
        }
    }
}

#[test]
fn locked_unit_refuses_picture_ops() {
    for hwpx in [false, true] {
        for opt in [OFF, INNER] {
            let mut e = open_with(&locked_picture_fixture(hwpx), opt);
            let name = e.put_picture(png_bytes(30, 20)).unwrap().name;
            let r = pr(2, vec![], 0);
            let set = with(set(r.clone()), |w, h, _, _, _, _| {
                *w = Some(6000);
                *h = Some(6000);
            });
            for cmd in [set, del(r.clone()), ins(body(2, 0), &name, None, Placement::Inline)] {
                let err = e.apply(&[cmd], 0).unwrap_err();
                assert_eq!(err.code, ErrorCode::PartLocked);
                assert!(err.detail.ends_with("원본 문단 2"), "{}", err.detail);
            }
            assert_eq!(e.revision(), 0);
            // 열린 단위는 된다.
            e.apply(&[ins(body(1, 0), &name, None, Placement::Inline)], 0).unwrap();
        }
    }
}

#[test]
fn inner_unit_refuses_picture_ops() {
    for o in [inner_hwp_fixture(), inner_hwpx_fixture()] {
        let mut e = open_with(&o, INNER);
        let name = e.put_picture(png_bytes(30, 20)).unwrap().name;
        let at = TextPos { section: 0, para: 1, offset: 0, cell: vec![st(0, 1, 0)] };
        // 칸 글은 고칠 수 있다(단위 안 병합).
        e.apply(&[EditCmd::InsertText { at: at.clone(), text: "가".into() }], 0).unwrap();
        let rev = e.revision();
        let err = e.apply(&[ins(at, &name, None, Placement::Inline)], 1000).unwrap_err();
        assert_eq!(err.code, ErrorCode::PartLocked, "Inner 단위의 열린 칸이어도 그림은 안 된다");
        assert_eq!(e.revision(), rev);
    }
}

#[test]
fn delete_refused_when_renumber_hits_locked_unit() {
    for opt in [OFF, INNER] {
        let o = locked_picture_fixture(false);
        let mut e = open_with(&o, opt);
        // 번호 1 그림(열린 단위 1)을 지우면 번호 2 그림(잠긴 단위 2)이 당겨진다.
        assert_eq!(pic(&e, &pr(1, vec![], 0)).image_attr.bin_data_id, 1);
        assert_eq!(pic(&e, &pr(2, vec![], 0)).image_attr.bin_data_id, 2);
        let err = e.apply(&[del(pr(1, vec![], 0))], 0).unwrap_err();
        assert_eq!(err.code, ErrorCode::PartLocked);
        assert!(err.detail.ends_with("원본 문단 2"), "{}", err.detail);
        assert_eq!(e.revision(), 0);
        // 번호 3 그림(단위 3): 그보다 큰 번호 4는 열린 단위 4에 있다 → 된다.
        e.apply(&[del(pr(3, vec![], 0))], 0).unwrap();
        let snap = e.export_for_save().unwrap();
        let (out, _) = merge(&snap.base, &snap.r1, &snap.journal, &PreserveOptions::default()).expect("병합");
        verify(&out, &snap.r1, &snap.text, &snap.pictures, &snap.shapes).expect("검증");
        let again = DocumentCore::from_bytes(&out).unwrap();
        assert!(matches!(again.document().sections[0].paragraphs[3].controls.first(), None | Some(Control::SectionDef(_)) | Some(Control::ColumnDef(_))) || !again.document().sections[0].paragraphs[3].controls.iter().any(|c| matches!(c, Control::Picture(_))));
        // 같은 바이트의 그림이 번호를 함께 쓰면 정리되지 않으므로 막지 않는다(새로 넣은 그림 둘은 묶음이 따로라 해당 없음).
    }
    // hwpx는 묶음을 바이트로 다시 짝지으므로 번호 밀림 검사가 없다.
    let mut e = open_with(&locked_picture_fixture(true), OFF);
    e.apply(&[del(pr(1, vec![], 0))], 0).unwrap();
}

#[test]
fn picture_in_open_unit_keeps_cell_edits_open() {
    let mut e = open_with(&picture_fixture(false), INNER);
    e.ensure_base_for_test().unwrap();
    let journal = e.journal().clone();
    let name = e.put_picture(png_bytes(30, 20)).unwrap().name;
    let cell = |para: u32, offset: u32| TextPos { section: 0, para: T, offset, cell: vec![st(0, 0, para)] };
    e.apply(&[EditCmd::SplitParagraph { at: cell(0, 1) }], 0).unwrap();
    let r = e.apply(&[ins(body(T, 0), &name, None, Placement::Inline)], 2000).unwrap().picture.unwrap();
    let table_at = e.core_for_test().document().sections[0].paragraphs[T as usize]
        .controls
        .iter()
        .position(|c| matches!(c, Control::Table(_)))
        .unwrap() as u32;
    e.apply(&[del(r)], 4000).unwrap();
    assert!(table_at <= 1, "표와 새 그림이 문단 컨트롤 0·1에 있다");
    e.apply(&[EditCmd::InsertText { at: cell(1, 0), text: "새".into() }], 6000).expect("칸 글은 그대로 열림");
    let cell0 = |e: &DocEngine| {
        let Control::Table(t) = &e.core_for_test().document().sections[0].paragraphs[T as usize].controls[0] else { panic!() };
        t.cells[0].paragraphs.iter().map(|p| p.text.clone()).collect::<Vec<_>>()
    };
    assert_eq!(cell0(&e), vec!["칸".to_string(), "새1".to_string()]);
    while e.undo(9000).unwrap().is_some() {}
    assert_eq!(cell0(&e), vec!["칸1".to_string()]);
    assert_eq!(e.journal(), &journal, "지도 처음");
    // 저장도 통과한다(다시 해서).
    while e.redo(10_000).unwrap().is_some() {}
    let snap = e.export_for_save().unwrap();
    let (out, _) = merge(&snap.base, &snap.r1, &snap.journal, &PreserveOptions::default()).expect("병합");
    verify(&out, &snap.r1, &snap.text, &snap.pictures, &snap.shapes).expect("검증");
}


// ---- T3b: 되돌린 뒤 화면·저장이 처음과 같다 ----

/// 모든 쪽의 SVG.
fn all_svgs(e: &mut DocEngine) -> Vec<String> {
    (0..e.page_count()).map(|p| e.render_svg(p).expect("그리기").to_string()).collect()
}

/// 넣을 자리 셋: 본문 쪽 가운데, 본문 쪽 끝(마지막 문단), 표 칸.
fn insert_spots(e: &DocEngine) -> Vec<TextPos> {
    vec![body(5, 1), body(last_para(e), 0), TextPos { section: 0, para: T, offset: 1, cell: vec![st(0, 1, 0)] }]
}

const PLACEMENTS: [Placement; 3] = [Placement::Inline, Placement::Wrap, Placement::Front];

#[test]
fn insert_undo_restores_every_page_svg() {
    for hwpx in [false, true] {
        let mut failed = Vec::new();
        for (k, _) in insert_spots(&open(&picture_fixture(hwpx))).iter().enumerate() {
            for placement in PLACEMENTS {
                let mut e = open(&picture_fixture(hwpx));
                let name = e.put_picture(png_bytes(64, 48)).unwrap().name;
                let at = insert_spots(&e)[k].clone();
                let before = all_svgs(&mut e);
                e.apply(&[ins(at.clone(), &name, None, placement)], 0).unwrap();
                e.undo(1000).unwrap().unwrap();
                if all_svgs(&mut e) != before {
                    failed.push(format!("{at:?}/{placement:?}"));
                }
                // 다시 하기 → 되돌리기도 처음과 같다.
                e.redo(2000).unwrap().unwrap();
                e.undo(3000).unwrap().unwrap();
                if all_svgs(&mut e) != before {
                    failed.push(format!("{at:?}/{placement:?} (다시 하기 뒤)"));
                }
            }
        }
        assert!(failed.is_empty(), "hwpx={hwpx}: 되돌린 뒤 SVG가 다름:\n{}", failed.join("\n"));
    }
}

#[test]
fn insert_undo_save_equals_original() {
    for hwpx in [false, true] {
        for placement in PLACEMENTS {
            let o = picture_fixture(hwpx);
            let mut e = open(&o);
            let name = e.put_picture(png_bytes(64, 48)).unwrap().name;
            e.apply(&[ins(body(5, 1), &name, None, placement)], 0).unwrap();
            e.undo(1000).unwrap().unwrap();
            let snap = e.export_for_save().unwrap();
            let (out, _) = merge(&snap.base, &snap.r1, &snap.journal, &PreserveOptions::default()).expect("병합");
            assert!(out == o, "넣고 되돌린 저장본 = 받은 원본 바이트(hwpx={hwpx}, {placement:?})");
        }
    }
}

#[test]
fn other_picture_commands_undo_restores_every_page_svg() {
    for hwpx in [false, true] {
        let cmds: Vec<(&str, EditCmd)> = vec![
            ("본문 지우기", del(pr(3, vec![], 0))),
            ("칸 지우기", del(pr(T, vec![st(0, 1, 0)], 0))),
            ("본문 글자처럼", with(set(pr(4, vec![], 0)), |_, _, _, _, _, p| *p = Some(Placement::Inline))),
            ("본문 글 위에", with(set(pr(4, vec![], 0)), |_, _, _, _, _, p| *p = Some(Placement::Front))),
            ("칸 글자처럼", with(set(pr(T, vec![st(0, 1, 0)], 0)), |_, _, _, _, _, p| *p = Some(Placement::Inline))),
            (
                "본문 크기·옮기기",
                with(set(pr(4, vec![], 0)), |w, h, _, dx, dy, _| {
                    *w = Some(9000);
                    *h = Some(6750);
                    *dx = 750;
                    *dy = 1500;
                }),
            ),
            (
                "칸 크기",
                with(set(pr(T, vec![st(0, 1, 0)], 0)), |w, h, _, _, _, _| {
                    *w = Some(1500);
                    *h = Some(1500);
                }),
            ),
        ];
        let mut failed = Vec::new();
        for (what, cmd) in cmds {
            let mut e = open(&picture_fixture(hwpx));
            let before = all_svgs(&mut e);
            e.apply(&[cmd], 0).unwrap();
            e.undo(1000).unwrap().unwrap();
            if all_svgs(&mut e) != before {
                failed.push(what);
            }
        }
        // 넣은 글자처럼 그림을 둘러싸기·글 위에로 바꾸고 되돌린다(떠 있게 바꾸면 둘레 문단에 배치 표지가 생긴다).
        for to in [Placement::Wrap, Placement::Front] {
            let mut e = open(&picture_fixture(hwpx));
            let name = e.put_picture(png_bytes(64, 48)).unwrap().name;
            let r = e.apply(&[ins(body(5, 1), &name, None, Placement::Inline)], 0).unwrap().picture.unwrap();
            let before = all_svgs(&mut e);
            e.apply(&[with(set(r.clone()), |_, _, _, _, _, p| *p = Some(to))], 2000).unwrap();
            e.undo(3000).unwrap().unwrap();
            if all_svgs(&mut e) != before {
                failed.push(if to == Placement::Wrap { "글자처럼 → 둘러싸기" } else { "글자처럼 → 글 위에" });
            }
        }
        assert!(failed.is_empty(), "hwpx={hwpx}: 되돌린 뒤 SVG가 다름: {failed:?}");
    }
}

#[test]
fn set_picture_same_size_is_not_recorded() {
    let mut e = open(&picture_fixture(false));
    let r = pr(4, vec![], 0);
    let (w, h) = (pic(&e, &r).common.width, pic(&e, &r).common.height);
    let rev = e.revision();
    let res = e.apply(&[with(set(r.clone()), |ww, hh, _, _, _, _| {
        *ww = Some(w);
        *hh = Some(h);
    })], 0).unwrap();
    assert_eq!(res.picture, Some(r));
    assert!(e.undo(1000).unwrap().is_none(), "기록에 남지 않는다");
    assert_eq!(e.revision(), rev, "문서가 바뀌지 않았다");
}

/// 최상위 문단마다 줄 세로 자리.
fn vpos(e: &DocEngine) -> Vec<Vec<i32>> {
    e.core_for_test().document().sections[0].paragraphs.iter().map(|p| p.line_segs.iter().map(|l| l.vertical_pos).collect()).collect()
}

/// 제품 결함(M3c): hwpx에서 새 그림을 넣고 (되돌리기가 아니라) 지우면 문서가 받은 파일과 같아지는데,
/// 보존 저장의 검증이 쪽 수(preserved 2, r1 1)로 거절됐다. hwp에서는 통과했다. 두 형식 모두 저장이 통과하고,
/// 저장본을 다시 열면 그림 수·쪽 수가 받은 문서와 같아야 한다.
#[test]
fn insert_then_delete_new_picture_saves_like_original() {
    for hwpx in [false, true] {
        let o = e2e_pictures_fixture(hwpx);
        let o_pages = DocumentCore::from_bytes(&o).unwrap().page_count();
        let o_pics = picture_count(&open(&o));
        let mut e = open(&o);
        let name = e.put_picture(png_bytes(120, 90)).unwrap().name;
        let r = e.apply(&[ins(body(0, 6), &name, None, Placement::Inline)], 0).unwrap();
        let at = r.picture.expect("넣은 그림");
        let inserted = vpos(&e);
        assert_eq!(picture_count(&e), o_pics + 1);
        e.apply(&[del(at)], 1000).unwrap();
        assert_eq!(picture_count(&e), o_pics);
        // 지운 뒤 뒤 문단들의 줄 세로 자리는 받은 문서로 돌아온다(rhwp 지우기는 뒤 문단을 다시 밀지 않았다).
        let deleted = vpos(&e);
        assert_eq!(deleted, vpos(&open(&o)), "지운 뒤 줄 세로 자리 = 받은 문서(hwpx={hwpx})");
        // 지우기 되돌리기·다시 하기도 줄 세로 자리가 그때 그대로다.
        e.undo(2000).unwrap().unwrap();
        assert_eq!(vpos(&e), inserted, "되돌리면 넣은 때 자리(hwpx={hwpx})");
        e.redo(3000).unwrap().unwrap();
        assert_eq!(vpos(&e), deleted, "다시 하면 지운 때 자리(hwpx={hwpx})");
        assert_eq!(e.core_for_test().page_count(), o_pages, "지운 뒤 엔진 쪽 수 = 받은 문서(hwpx={hwpx})");
        let snap = e.export_for_save().unwrap();
        let (out, _) = merge(&snap.base, &snap.r1, &snap.journal, &PreserveOptions::default()).expect("병합");
        verify(&out, &snap.r1, &snap.text, &snap.pictures, &snap.shapes).unwrap_or_else(|f| panic!("검증(hwpx={hwpx}): {f:?}"));
        let again = DocumentCore::from_bytes(&out).unwrap();
        assert_eq!(again.page_count(), o_pages, "저장본 쪽 수 = 받은 문서(hwpx={hwpx})");
        assert_eq!(picture_count(&open(&out)), o_pics, "저장본 그림 수 = 받은 문서(hwpx={hwpx})");
    }
}
