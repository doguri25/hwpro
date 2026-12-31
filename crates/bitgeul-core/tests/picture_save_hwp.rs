//! 그림 넣기 뒤 저장(M3c T3b): hwp·hwpx 문서에 그림을 넣고 문서 관리자로 저장하면 성공하고, 저장한 파일을
//! 다시 열면 쪽 수·글·모든 쪽 SVG가 R1(편집 뒤 엔진)과 같다. 배치 셋 × 본문·표 칸 × 쪽 끝·쪽 가운데.
//! `cargo test -p bitgeul-core --all-features --test picture_save_hwp`
#![cfg(feature = "testkit")]

use std::io::Write;
use std::path::Path;
use std::sync::mpsc::sync_channel;
use std::sync::Arc;
use std::time::Duration;

use bitgeul_core::config::CoreConfig;
use bitgeul_core::engine::DocEngine;
use bitgeul_core::preserve::records::{cfb_streams, compressed, plain};
use bitgeul_core::preserve::{merge, text_walk, verify, verify_units, CaptureOptions, PreserveOptions, VerifyFailure};
use bitgeul_core::protocol::{CellStep, DocStatus, EditCmd, PicRef, Placement, SaveState, TextPos};
use bitgeul_core::session::DocManager;
use bitgeul_core::testkit::{picture_fixture, png_bytes, PICTURE_FIXTURE_TABLE_PARA};
use sha2::{Digest, Sha256};

const LONG: Duration = Duration::from_secs(60);
const T: u32 = PICTURE_FIXTURE_TABLE_PARA;

/// 넣을 자리.
#[derive(Debug, Clone, Copy)]
enum Spot {
    /// 본문 쪽 가운데(문단 5 "파하"의 글자 1).
    BodyMiddle,
    /// 본문 쪽 끝(마지막 문단의 처음).
    BodyEnd,
    /// 표 칸 1의 글자 1(표는 쪽 가운데).
    CellMiddle,
    /// 표 칸 3의 글 끝에 키 큰 그림: 표가 자라 쪽 끝의 문단들이 다음 쪽으로 밀린다.
    CellEnd,
}

const SPOTS: [Spot; 4] = [Spot::BodyMiddle, Spot::BodyEnd, Spot::CellMiddle, Spot::CellEnd];
const PLACEMENTS: [Placement; 3] = [Placement::Inline, Placement::Wrap, Placement::Front];

fn at(spot: Spot, last: u32) -> TextPos {
    let cell = |c: u32, offset: u32| TextPos { section: 0, para: T, offset, cell: vec![CellStep { control: 0, cell: c, para: 0 }] };
    match spot {
        Spot::BodyMiddle => TextPos { section: 0, para: 5, offset: 1, cell: vec![] },
        Spot::BodyEnd => TextPos { section: 0, para: last, offset: 0, cell: vec![] },
        Spot::CellMiddle => cell(1, 1),
        Spot::CellEnd => cell(3, 2),
    }
}

/// 넣을 그림 크기(HU). 쪽 끝은 쪽을 넘기게 키를 키운다.
fn size(spot: Spot) -> (u32, u32) {
    match spot {
        Spot::BodyEnd | Spot::CellEnd => (6000, 100 * 75),
        _ => (64 * 75, 48 * 75),
    }
}

fn manager(data: &Path) -> DocManager {
    DocManager::with_config(Arc::new(CoreConfig::new(data.to_path_buf())))
}

/// 엔진의 (쪽 수, 글, 모든 쪽 SVG) — R1(편집 뒤 엔진)의 값.
fn engine_state(m: &DocManager, id: &str) -> (u32, Vec<String>, Vec<String>) {
    let (tx, rx) = sync_channel(1);
    m.engine_for_test(id, move |e: &mut DocEngine| {
        tx.send((e.page_count(), text_walk(e.core_for_test()), svgs(e))).unwrap();
    })
    .unwrap();
    rx.recv().unwrap()
}

/// 문서 관리자로 열고 그림을 넣고 저장한 뒤, 저장한 파일을 다시 연 쪽 수·글·모든 쪽 SVG가 엔진과 같은지 본다.
/// 실패하면 무엇이 달랐는지 글로 돌려준다.
fn save_case(hwpx: bool, spot: Spot, placement: Placement) -> Result<(), String> {
    let dir = tempfile::tempdir().unwrap();
    let data = tempfile::tempdir().unwrap();
    let path = dir.path().join(if hwpx { "그림.hwpx" } else { "그림.hwp" });
    std::fs::write(&path, picture_fixture(hwpx)).unwrap();
    let m = manager(data.path());
    let id = m.open_path(&path).doc_id;
    let s = m.wait_settled(&id, LONG).unwrap();
    assert!(matches!(s.status, DocStatus::Ready { .. }), "{s:?}");
    let name = m.put_picture_bytes(&id, png_bytes(64, 48)).unwrap().name;
    let (tx, rx) = sync_channel(1);
    m.engine_for_test(&id, move |e: &mut DocEngine| {
        tx.send(e.core_for_test().document().sections[0].paragraphs.len() as u32 - 1).unwrap();
    })
    .unwrap();
    let last = rx.recv().unwrap();
    let (w, h) = size(spot);
    let cmd = EditCmd::InsertPicture { at: at(spot, last), name, width: Some(w), height: Some(h), placement };
    m.edit(&id, vec![cmd]).map_err(|c| format!("넣기 실패: {c:?}"))?;
    let (pages, text, before) = engine_state(&m, &id);
    let state = m.save_now(&id).unwrap();
    if state != SaveState::Saved {
        return Err(format!("저장 상태 {state:?} (R1 {pages}쪽)"));
    }
    let mut saved = DocEngine::open(&std::fs::read(&path).unwrap()).map_err(|e| format!("다시 열기: {e:?}"))?;
    if saved.page_count() != pages {
        return Err(format!("쪽 수: 저장본 {}, R1 {pages}", saved.page_count()));
    }
    if text_walk(saved.core_for_test()) != text {
        return Err("글이 다름".into());
    }
    let after = svgs(&mut saved);
    if let Some(p) = (0..after.len()).find(|&p| after[p] != before[p]) {
        return Err(format!("{p}쪽 SVG가 다름"));
    }
    Ok(())
}

/// rhwp가 R1 자체를 다시 읽어도 엔진과 다르게 그리는 경우(병합과 무관): hwpx 쪽 가운데 둘러싸기 그림의 어울림 띠
/// 줄(문단 10~12)이 다시 연 R1에서 그림을 비켜 가지 않는다. 그림을 놓는 명령은 둘레의 줄을 맞추지 않아 남은 한계다(`band.rs`의 `span`). 따로 `hwpx_wrap_middle_reopens_same_svg`(ignore)로 둔다.
fn r1_itself_differs(hwpx: bool, spot: Spot, placement: Placement) -> bool {
    hwpx && matches!(spot, Spot::BodyMiddle) && placement == Placement::Wrap
}

fn run_all(hwpx: bool) {
    let mut failed = Vec::new();
    for spot in SPOTS {
        for placement in PLACEMENTS {
            if r1_itself_differs(hwpx, spot, placement) {
                continue;
            }
            if let Err(why) = save_case(hwpx, spot, placement) {
                failed.push(format!("{spot:?}/{placement:?}: {why}"));
            }
        }
    }
    assert!(failed.is_empty(), "hwpx={hwpx} 실패:\n{}", failed.join("\n"));
}

#[test]
fn hwp_insert_picture_then_save() {
    run_all(false);
}

#[test]
fn hwpx_insert_picture_then_save() {
    run_all(true);
}

#[test]
#[ignore = "T3b: rhwp가 hwpx R1을 다시 읽으면 둘러싸기 그림 옆 어울림 띠 줄이 그림을 비켜 가지 않는다(병합본 = 다시 읽은 R1, 보고 참고)"]
fn hwpx_wrap_middle_reopens_same_svg() {
    save_case(true, Spot::BodyMiddle, Placement::Wrap).unwrap();
}

/// 엔진 길(병합 → 단위 검사 → 검증)로 같은 것을 본다.
fn merge_case(o: &[u8], spot: Spot, placement: Placement) -> (Vec<u8>, bitgeul_core::engine::SaveSnapshot, u32) {
    merge_case_with(o, spot, placement, OFF)
}

const OFF: CaptureOptions = CaptureOptions { inner: false, top_text: false, ext_payload: false };
const INNER: CaptureOptions = CaptureOptions { inner: true, top_text: true, ext_payload: true };

fn merge_case_with(
    o: &[u8],
    spot: Spot,
    placement: Placement,
    opt: CaptureOptions,
) -> (Vec<u8>, bitgeul_core::engine::SaveSnapshot, u32) {
    let mut e = DocEngine::open(o).unwrap();
    e.set_capture_options_for_test(opt);
    let name = e.put_picture(png_bytes(64, 48)).unwrap().name;
    let last = e.core_for_test().document().sections[0].paragraphs.len() as u32 - 1;
    let (w, h) = size(spot);
    let cmd = EditCmd::InsertPicture { at: at(spot, last), name, width: Some(w), height: Some(h), placement };
    e.apply(&[cmd], 0).unwrap();
    let snap = e.export_for_save().unwrap();
    let (out, _) = merge(&snap.base, &snap.r1, &snap.journal, &PreserveOptions::default()).expect("병합");
    verify_units(&snap.base, &out, &snap.r1, &snap.journal).expect("단위 검사");
    (out, snap, e.page_count())
}

#[test]
fn merge_verifies_every_spot_and_placement() {
    for opt in [OFF, INNER] {
        for hwpx in [false, true] {
            for spot in SPOTS {
                for placement in PLACEMENTS {
                    let (out, snap, pages) = merge_case_with(&picture_fixture(hwpx), spot, placement, opt);
                    let r = verify(&out, &snap.r1, &snap.text, &snap.pictures, &snap.shapes);
                    let what = format!("hwpx={hwpx} {spot:?}/{placement:?} inner={}", opt.inner);
                    assert!(r.is_ok(), "{what}: {r:?} (엔진 {pages}쪽)");
                    assert_eq!(r.unwrap().page_count, pages, "{what}");
                }
            }
        }
    }
}

const TAGS: &str = "/RhwpLineSegTags";

/// rhwp 표지 스트림이 인증하는 구역 해시들.
fn tag_digests(b: &[u8]) -> Option<Vec<u8>> {
    cfb_streams(b).unwrap().get(TAGS).cloned()
}

/// 갈아 쓴 구역의 해시는 O 표지 스트림 끝에 덧붙고(O 바이트는 앞에 그대로), 다른 스트림은 O 그대로다.
#[test]
fn hwp_merge_extends_rhwp_line_seg_tags() {
    let o = picture_fixture(false);
    let (out, _snap, _) = merge_case(&o, Spot::BodyMiddle, Placement::Wrap);
    let (ot, xt) = (tag_digests(&o).expect("O 표지"), tag_digests(&out).expect("병합본 표지"));
    assert!(xt.starts_with(&ot) && xt.len() == ot.len() + 32, "O 표지 뒤에 해시 하나");
    let s = cfb_streams(&out).unwrap();
    let sec = plain(&s, "/BodyText/Section0", compressed(&s).unwrap()).unwrap();
    assert_eq!(&xt[ot.len()..], Sha256::digest(&sec).as_slice(), "병합 구역의 해시");
    let so = cfb_streams(&o).unwrap();
    for (name, data) in &so {
        if name == "/DocInfo" || name.starts_with("/BodyText/") || name == TAGS {
            continue;
        }
        assert_eq!(&s[name], data, "{name}은 바이트까지 같다");
    }
}

/// 표지 없는 원본(한/글이 만든 문서처럼)에 넣기: 병합본을 다시 연 쪽 수·모든 쪽 SVG가 엔진과 같다. 갈아 쓴 단위의
/// rhwp 합성 줄은 빼서 rhwp가 다시 잰다(`preserve/hwp.rs` `Base::strip_synth`).
fn hancom_like_case(spot: Spot, placement: Placement) -> Result<(), String> {
    let mut e = DocEngine::open(&untagged()).unwrap();
    let name = e.put_picture(png_bytes(64, 48)).unwrap().name;
    let last = e.core_for_test().document().sections[0].paragraphs.len() as u32 - 1;
    let (w, h) = size(spot);
    let cmd = EditCmd::InsertPicture { at: at(spot, last), name, width: Some(w), height: Some(h), placement };
    e.apply(&[cmd], 0).unwrap();
    let before = svgs(&mut e);
    let snap = e.export_for_save().unwrap();
    let (out, _) = merge(&snap.base, &snap.r1, &snap.journal, &PreserveOptions::default()).expect("병합");
    verify_units(&snap.base, &out, &snap.r1, &snap.journal).expect("단위 검사");
    assert!(tag_digests(&out).is_none(), "표지 스트림을 새로 만들지 않는다");
    verify(&out, &snap.r1, &snap.text, &snap.pictures, &snap.shapes).map_err(|f| format!("검증 {f:?}"))?;
    let after = svgs(&mut DocEngine::open(&out).unwrap());
    if after.len() != before.len() {
        return Err(format!("쪽 수: 병합본 {}, 엔진 {}", after.len(), before.len()));
    }
    match (0..after.len()).find(|&p| after[p] != before[p]) {
        Some(p) => Err(format!("{p}쪽 SVG가 다름")),
        None => Ok(()),
    }
}

#[test]
fn hancom_like_insert_matches_engine() {
    let mut failed = Vec::new();
    for spot in SPOTS {
        for placement in PLACEMENTS {
            if matches!(spot, Spot::BodyMiddle) && placement == Placement::Wrap {
                continue; // `hancom_like_wrap_insert_verifies`
            }
            if let Err(why) = hancom_like_case(spot, placement) {
                failed.push(format!("{spot:?}/{placement:?}: {why}"));
            }
        }
    }
    assert!(failed.is_empty(), "실패:\n{}", failed.join("\n"));
}

/// 둘러싸기 그림이 쪽 가운데: 이식한 표 문단(문단 6)의 rhwp 줄이 한/글 저장 줄로 읽혀 쪽 수가 R1과 다르다. 그림을 놓는 명령은 둘레의 줄을
/// 맞추지 않아 남은 한계다(`band.rs`의 `span`).
#[test]
#[ignore = "T3b: 표지 없는 원본에서 R1 줄 배치를 이식한 표 문단이 한/글 저장 줄로 읽혀 쪽 수가 R1과 다르다(보고 참고)"]
fn hancom_like_wrap_insert_verifies() {
    hancom_like_case(Spot::BodyMiddle, Placement::Wrap).unwrap();
}

#[test]
fn hancom_like_original_gets_no_tag_stream() {
    let mut c = cfb::CompoundFile::open(std::io::Cursor::new(picture_fixture(false))).unwrap();
    c.remove_stream(TAGS).unwrap();
    c.flush().unwrap();
    let o = c.into_inner().into_inner();
    for placement in PLACEMENTS {
        let (out, _, _) = merge_case(&o, Spot::BodyMiddle, placement);
        assert!(tag_digests(&out).is_none(), "{placement:?}: 표지 스트림을 새로 만들지 않는다");
    }
}

fn svgs(e: &mut DocEngine) -> Vec<String> {
    (0..e.page_count()).map(|p| clip_ids(&e.render_svg(p).unwrap())).collect()
}

/// 그리기 마디 번호에서 나온 자르기 경로 id(`body-clip-N`, `cell-clip-N`)를 처음 나온 차례 번호로 바꾼다.
/// 같은 쪽이라도 다시 연 문서는 마디 번호가 달라 id만 다르다.
fn clip_ids(svg: &str) -> String {
    let mut seen: Vec<String> = Vec::new();
    let mut out = String::with_capacity(svg.len());
    let mut rest = svg;
    while let Some(i) = rest.find("-clip-") {
        let head = &rest[..i];
        let kind_start = head.rfind(|c: char| !c.is_ascii_alphanumeric()).map_or(0, |k| k + 1);
        let digits = rest[i + 6..].find(|c: char| !c.is_ascii_digit()).unwrap_or(rest.len() - i - 6);
        let key = rest[kind_start..i + 6 + digits].to_string();
        let n = seen.iter().position(|k| *k == key).unwrap_or_else(|| {
            seen.push(key.clone());
            seen.len() - 1
        });
        out.push_str(&rest[..i + 6]);
        out.push_str(&n.to_string());
        rest = &rest[i + 6 + digits..];
    }
    out.push_str(rest);
    out
}

fn untagged() -> Vec<u8> {
    let mut c = cfb::CompoundFile::open(std::io::Cursor::new(picture_fixture(false))).unwrap();
    c.remove_stream(TAGS).unwrap();
    c.flush().unwrap();
    c.into_inner().into_inner()
}

/// 표지 없는 원본에서 개체 없는 문단의 글만 고치면 그 단위는 R1 단위 그대로다(줄 배치 PARA_LINE_SEG를 빼지 않는다).
/// 줄 배치 빼기는 그림(개체)을 품은 단위만 한다(한/글 확인 전이라 좁게 둔다).
#[test]
fn hancom_like_text_edit_keeps_line_seg() {
    use bitgeul_core::preserve::records::{parse_recs, unit_slices, TAG_PARA_LINE_SEG};
    for para in [5u32, 8] {
        let mut e = DocEngine::open(&untagged()).unwrap();
        let cmd = EditCmd::InsertText { at: TextPos { section: 0, para, offset: 1, cell: vec![] }, text: "가나다".into() };
        e.apply(&[cmd], 0).unwrap();
        let snap = e.export_for_save().unwrap();
        let (out, rep) = merge(&snap.base, &snap.r1, &snap.journal, &PreserveOptions::default()).expect("병합");
        assert_eq!(rep.rewritten, 1, "문단 {para}");
        let sec = |b: &[u8]| {
            let s = cfb_streams(b).unwrap();
            plain(&s, "/BodyText/Section0", compressed(&s).unwrap()).unwrap()
        };
        let (xs, rs) = (sec(&out), sec(&snap.r1));
        let (xu, ru) = (unit_slices(&xs).unwrap()[para as usize], unit_slices(&rs).unwrap()[para as usize]);
        assert!(parse_recs(xu).unwrap().iter().any(|r| r.tag == TAG_PARA_LINE_SEG && r.level == 1), "문단 {para} 줄 배치가 남는다");
        assert_eq!(xu, ru, "문단 {para}: 고친 단위 = R1 단위(바이트)");
    }
}

// ---- 그림이 이미 있는 문단의 글 고침, 그림 지우기·바꾸기 되돌리기 (M3c T7) ----

/// 원본 세 가지: 표지 있는 hwp, 표지 없는 hwp(한/글이 만든 문서처럼), hwpx.
fn originals() -> [(&'static str, Vec<u8>); 3] {
    [("hwp 표지", picture_fixture(false)), ("hwp 표지 없음", untagged()), ("hwpx", picture_fixture(true))]
}

/// 엔진(제품 기준 선택지)으로 저장: 병합 → 단위 검사 → 검증. 병합본과 편집 뒤 엔진.
fn product_save(e: &mut DocEngine) -> Result<Vec<u8>, String> {
    let snap = e.export_for_save().map_err(|err| format!("내보내기 {:?}", err.code))?;
    let (out, _) = merge(&snap.base, &snap.r1, &snap.journal, &PreserveOptions::default()).map_err(|err| format!("병합 {err:?}"))?;
    verify_units(&snap.base, &out, &snap.r1, &snap.journal).map_err(|f| format!("단위 검사 {f:?}"))?;
    verify(&out, &snap.r1, &snap.text, &snap.pictures, &snap.shapes).map_err(|f| format!("검증 {f:?}"))?;
    Ok(out)
}

/// 그림이 있는 문단(본문 그림 문단 1~4, 칸에 그림을 품은 표 문단)의 최상위 글 끝에 글자만 넣고 저장 → 다시 연 쪽 수·
/// 모든 쪽 SVG가 편집 뒤 엔진(R1)과 같다.
#[test]
fn text_edit_in_picture_para_reopens_same_svg() {
    let mut failed = Vec::new();
    for (what, o) in originals() {
        for para in [1u32, 2, 3, 4, T] {
            let mut e = DocEngine::open(&o).unwrap();
            let len = e.core_for_test().document().sections[0].paragraphs[para as usize].text.chars().count() as u32;
            let cmd = EditCmd::InsertText { at: TextPos { section: 0, para, offset: len, cell: vec![] }, text: "가나".into() };
            e.apply(&[cmd], 0).unwrap();
            let before = svgs(&mut e);
            let out = match product_save(&mut e) {
                Ok(out) => out,
                Err(why) => {
                    failed.push(format!("{what} 문단 {para}: {why}"));
                    continue;
                }
            };
            let after = svgs(&mut DocEngine::open(&out).unwrap());
            if after.len() != before.len() {
                failed.push(format!("{what} 문단 {para}: 쪽 수 병합본 {}, 엔진 {}", after.len(), before.len()));
            } else if let Some(p) = (0..after.len()).find(|&p| after[p] != before[p]) {
                failed.push(format!("{what} 문단 {para}: {p}쪽 SVG가 다름"));
            }
        }
    }
    assert!(failed.is_empty(), "실패:\n{}", failed.join("\n"));
}

/// 문서의 그림 자리들(본문·표 칸 한 단계).
fn picture_refs(e: &DocEngine) -> Vec<PicRef> {
    use rhwp::model::control::Control;
    let mut out = Vec::new();
    for (i, p) in e.core_for_test().document().sections[0].paragraphs.iter().enumerate() {
        for (c, ctrl) in p.controls.iter().enumerate() {
            match ctrl {
                Control::Picture(_) => out.push(PicRef { section: 0, para: i as u32, cell: vec![], control: c as u32 }),
                Control::Table(t) => {
                    for (k, cell) in t.cells.iter().enumerate() {
                        for (j, q) in cell.paragraphs.iter().enumerate() {
                            for (d, x) in q.controls.iter().enumerate() {
                                if matches!(x, Control::Picture(_)) {
                                    let step = CellStep { control: c as u32, cell: k as u32, para: j as u32 };
                                    out.push(PicRef { section: 0, para: i as u32, cell: vec![step], control: d as u32 });
                                }
                            }
                        }
                    }
                }
                _ => {}
            }
        }
    }
    out
}

/// 그림 명령 하나를 하고 되돌린 뒤 저장한 병합본이 원본과 바이트까지 같다.
fn undo_case(o: &[u8], cmd: impl Fn(&PicRef) -> EditCmd) -> Vec<String> {
    let mut failed = Vec::new();
    let refs = picture_refs(&DocEngine::open(o).unwrap());
    assert!(refs.len() >= 5, "본문 그림 넷과 칸 그림 하나");
    for r in refs {
        let mut e = DocEngine::open(o).unwrap();
        let c = cmd(&r);
        if let Err(err) = e.apply(std::slice::from_ref(&c), 0) {
            failed.push(format!("{r:?}: 명령 {:?}", err.code));
            continue;
        }
        e.undo(0).unwrap().expect("되돌릴 것");
        match product_save(&mut e) {
            Ok(out) if out == o => {}
            Ok(_) => failed.push(format!("{r:?}: 병합본 ≠ 원본")),
            Err(why) => failed.push(format!("{r:?}: {why}")),
        }
    }
    failed
}

#[test]
fn delete_undo_save_equals_original() {
    let mut failed = Vec::new();
    for (what, o) in originals() {
        for f in undo_case(&o, |r| EditCmd::DeletePicture { target: r.clone() }) {
            failed.push(format!("{what} {f}"));
        }
    }
    assert!(failed.is_empty(), "실패:\n{}", failed.join("\n"));
}

/// 그림 자리에서 고침 명령을 만드는 함수.
type SetCmd = fn(&PicRef) -> EditCmd;

#[test]
fn set_undo_save_equals_original() {
    let sets: [(&str, SetCmd); 3] = [
        ("크기·옮기기", |r| EditCmd::SetPicture {
            target: r.clone(),
            width: Some(1500),
            height: Some(1200),
            natural: false,
            dx: 750,
            dy: 750,
            placement: None,
        }),
        ("글자처럼", |r| EditCmd::SetPicture {
            target: r.clone(),
            width: None,
            height: None,
            natural: false,
            dx: 0,
            dy: 0,
            placement: Some(Placement::Inline),
        }),
        ("글 위에", |r| EditCmd::SetPicture {
            target: r.clone(),
            width: None,
            height: None,
            natural: false,
            dx: 0,
            dy: 0,
            placement: Some(Placement::Front),
        }),
    ];
    let mut failed = Vec::new();
    for (what, o) in originals() {
        for (name, cmd) in sets {
            for f in undo_case(&o, cmd) {
                failed.push(format!("{what} {name} {f}"));
            }
        }
    }
    assert!(failed.is_empty(), "실패:\n{}", failed.join("\n"));
}

/// 그림 하나를 지우고 저장: 병합본을 다시 연 그림 열이 편집 뒤 엔진과 같다(hwp는 뒤 묶음 번호가 당겨진다).
#[test]
fn delete_each_picture_then_save() {
    let mut failed = Vec::new();
    for (what, o) in originals() {
        for r in picture_refs(&DocEngine::open(&o).unwrap()) {
            let mut e = DocEngine::open(&o).unwrap();
            if let Err(err) = e.apply(&[EditCmd::DeletePicture { target: r.clone() }], 0) {
                failed.push(format!("{what} {r:?}: 명령 {:?}", err.code));
                continue;
            }
            if let Err(why) = product_save(&mut e) {
                failed.push(format!("{what} {r:?}: {why}"));
            }
        }
    }
    assert!(failed.is_empty(), "실패:\n{}", failed.join("\n"));
}

/// 저장한 파일에서 그림을 지우고 저장한 뒤 다시 열어 다른 그림을 넣어도 저장된다. 앞선 판은 hwp에서 지운 그림의 바이트를 주인 없는 스트림
/// (`/BinData/BIN0001.png`)으로 남겼고, rhwp가 새 그림에 같은 이름을 다시 쓰면 병합이 있던 바이트를 두어 저장이 거절되었다.
#[test]
fn another_picture_after_a_deleted_one_is_saved() {
    let mut failed = Vec::new();
    for (what, o) in originals() {
        // 표 칸의 그림이 마지막 묶음이다.
        let mut e = DocEngine::open(&o).unwrap();
        let last = picture_refs(&e).pop().unwrap();
        e.apply(&[EditCmd::DeletePicture { target: last }], 0).unwrap();
        for reopen in [true, false] {
            let what = format!("{what} 다시 엶={reopen}");
            let mut e = if reopen { DocEngine::open(&product_save(&mut e).unwrap()).unwrap() } else { std::mem::replace(&mut e, DocEngine::open(&o).unwrap()) };
            let name = e.put_picture(png_bytes(50, 70)).unwrap().name;
            let cmd = EditCmd::InsertPicture { at: at(Spot::BodyMiddle, 0), name, width: Some(4_000), height: Some(3_000), placement: Placement::Inline };
            e.apply(&[cmd], 0).unwrap();
            let before = svgs(&mut e);
            match product_save(&mut e) {
                Ok(out) if svgs(&mut DocEngine::open(&out).unwrap()) == before => {}
                Ok(_) => failed.push(format!("{what}: SVG가 다름")),
                Err(why) => failed.push(format!("{what}: {why}")),
            }
        }
    }
    assert!(failed.is_empty(), "실패:\n{}", failed.join("\n"));
}

/// 받은 파일의 기록이 가리키는 그림 스트림은 이름이 같은 새 바이트가 있어도 받은 그대로다. 병합본에서 바꾸거나 빼면 단위 검사가 거절한다. 가리키는 기록이 없던
/// 스트림도 R1의 바이트가 아니면 거절한다.
#[test]
fn a_picture_stream_in_use_is_never_replaced() {
    let swapped = |file: &[u8], name: &str, bytes: Option<&[u8]>| {
        let mut c = cfb::CompoundFile::open(std::io::Cursor::new(file.to_vec())).unwrap();
        match bytes {
            Some(b) => c.create_stream(name).unwrap().write_all(b).unwrap(),
            None => c.remove_stream(name).unwrap(),
        }
        c.flush().unwrap();
        c.into_inner().into_inner()
    };
    let insert = |o: &[u8]| {
        let mut e = DocEngine::open(o).unwrap();
        let name = e.put_picture(png_bytes(50, 70)).unwrap().name;
        let cmd = EditCmd::InsertPicture { at: at(Spot::BodyMiddle, 0), name, width: Some(4_000), height: Some(3_000), placement: Placement::Inline };
        e.apply(&[cmd], 0).unwrap();
        e.export_for_save().unwrap()
    };
    let merged = |snap: &bitgeul_core::engine::SaveSnapshot, r1: &[u8]| merge(&snap.base, r1, &snap.journal, &PreserveOptions::default()).unwrap().0;
    let o = picture_fixture(false);
    let snap = insert(&o);
    let r1 = swapped(&snap.r1, "/BinData/BIN0002.png", Some(b"other"));
    let out = merged(&snap, &r1);
    assert_eq!(cfb_streams(&out).unwrap()["/BinData/BIN0002.png"], cfb_streams(&o).unwrap()["/BinData/BIN0002.png"], "쓰이는 스트림은 받은 그대로");
    verify_units(&snap.base, &out, &snap.r1, &snap.journal).expect("단위 검사");
    for bytes in [Some(&b"other"[..]), None] {
        let bad = swapped(&out, "/BinData/BIN0002.png", bytes);
        assert_eq!(verify_units(&snap.base, &bad, &r1, &snap.journal), Err(VerifyFailure::Pictures { index: 1 }), "{bytes:?}");
    }

    let mut e = DocEngine::open(&o).unwrap();
    let last = picture_refs(&e).pop().unwrap();
    e.apply(&[EditCmd::DeletePicture { target: last }], 0).unwrap();
    // 마지막 그림의 기록과 스트림이 함께 빠진 자리에 주인 없는 스트림을 둔다.
    let gone = product_save(&mut e).unwrap();
    assert!(!cfb_streams(&gone).unwrap().contains_key("/BinData/BIN0005.png"));
    let snap = insert(&swapped(&gone, "/BinData/BIN0005.png", Some(b"left")));
    let out = merged(&snap, &snap.r1);
    verify_units(&snap.base, &out, &snap.r1, &snap.journal).expect("주인 없던 스트림");
    let bad = swapped(&out, "/BinData/BIN0005.png", Some(b"other"));
    assert_eq!(verify_units(&snap.base, &bad, &snap.r1, &snap.journal), Err(VerifyFailure::Pictures { index: 4 }));
}
