//! 저장 검증의 그림 지문(M3c T6)과 그림을 넣은 문서의 저장 끝까지.
//! `cargo test -p bitgeul-core --all-features --test picture_verify`
#![cfg(feature = "testkit")]

use std::sync::Arc;
use std::time::Duration;

use bitgeul_core::clock::ManualClock;
use bitgeul_core::config::CoreConfig;
use bitgeul_core::engine::DocEngine;
use bitgeul_core::preserve::{merge, picture_walk, verify, PictureHash, PreserveOptions, VerifyFailure};
use bitgeul_core::protocol::{DocStatus, EditCmd, Placement, SaveState, TextPos};
use bitgeul_core::session::DocManager;
use bitgeul_core::testkit::{object_fixture, picture_fixture, png_bytes, ObjectKind};
use rhwp::DocumentCore;
use sha2::{Digest, Sha256};

const LONG: Duration = Duration::from_secs(30);

fn hash(bytes: &[u8]) -> PictureHash {
    Some(Sha256::digest(bytes).into())
}

fn walk(bytes: &[u8]) -> Vec<PictureHash> {
    picture_walk(&DocumentCore::from_bytes(bytes).expect("열기"))
}

/// 본문 문단 `para` 글 자리 `offset`에 그림을 넣는 명령.
fn insert(para: u32, offset: u32, name: &str, placement: Placement) -> EditCmd {
    EditCmd::InsertPicture {
        at: TextPos { section: 0, para, offset, cell: Vec::new() },
        name: name.to_string(),
        width: None,
        height: None,
        placement,
    }
}

#[test]
fn picture_walk_counts_body_and_cells_in_text_order() {
    // 문단 1~4 본문 그림 넷(묶음 1~4), 문단 6 표 칸 1의 그림(묶음 5).
    let bytes = picture_fixture(false);
    let core = DocumentCore::from_bytes(&bytes).unwrap();
    let got = picture_walk(&core);
    assert_eq!(got.len(), 5);
    let expected: Vec<PictureHash> =
        core.document().bin_data_content.iter().take(5).map(|b| hash(&b.data.load())).collect();
    assert_eq!(got, expected, "본문 → 칸 순서, 묶음 번호 순");
    assert!(got.iter().all(Option::is_some));
    // hwpx로 내보낸 같은 문서도 같은 열이다.
    assert_eq!(walk(&picture_fixture(true)).len(), 5);
}

#[test]
fn same_bytes_give_same_hash_twice() {
    let mut e = DocEngine::open(&picture_fixture(false)).unwrap();
    let name = e.put_picture(png_bytes(30, 20)).unwrap().name;
    for t in [0u64, 2000] {
        e.apply(&[insert(5, 1, &name, Placement::Front)], t).unwrap();
    }
    let got = picture_walk(e.core_for_test());
    assert_eq!(got.len(), 7);
    let want = hash(&png_bytes(30, 20));
    assert_eq!(got.iter().filter(|h| **h == want).count(), 2, "같은 바이트 둘은 같은 해시 둘");
}

#[test]
fn verify_catches_wrong_picture_bytes() {
    let mut e = DocEngine::open(&picture_fixture(false)).unwrap();
    let name = e.put_picture(png_bytes(30, 20)).unwrap().name;
    e.apply(&[insert(5, 1, &name, Placement::Front)], 0).unwrap();
    let snap = e.export_for_save().unwrap();
    let (out, _) = merge(&snap.base, &snap.r1, &snap.journal, &PreserveOptions::default()).expect("병합");
    verify(&out, &snap.r1, &snap.text, &snap.pictures, &snap.shapes).expect("검증");
    // 다른 바이트: 하나의 지문을 바꾼다.
    let mut wrong = snap.pictures.clone();
    let last = wrong.len() - 1;
    wrong[last] = hash(&png_bytes(7, 7));
    assert_eq!(
        verify(&out, &snap.r1, &snap.text, &wrong, &snap.shapes).unwrap_err(),
        VerifyFailure::Pictures { index: last }
    );
    // 기대보다 그림이 하나 많음 / 적음.
    let mut short = snap.pictures.clone();
    short.pop();
    assert_eq!(
        verify(&out, &snap.r1, &snap.text, &short, &snap.shapes).unwrap_err(),
        VerifyFailure::Pictures { index: short.len() }
    );
    let mut long = snap.pictures.clone();
    long.push(hash(b"x"));
    assert_eq!(
        verify(&out, &snap.r1, &snap.text, &long, &snap.shapes).unwrap_err(),
        VerifyFailure::Pictures { index: snap.pictures.len() }
    );
}

#[test]
fn orphan_stream_in_original_is_not_counted() {
    // 그림 하나를 지운 R1: 참조된 그림만 센다(O에 남은 고아 스트림은 세지 않는다).
    let o = object_fixture(ObjectKind::Picture);
    let mut e = DocEngine::open(&o).unwrap();
    let before = picture_walk(e.core_for_test());
    e.core_mut_for_test().delete_picture_control_native(0, 3, 0).unwrap();
    let after = picture_walk(e.core_for_test());
    assert_eq!(after.len(), before.len() - 1);
    let reopened = walk(&e.core_for_test().export_hwp_native().unwrap());
    assert_eq!(reopened, after, "내보낸 뒤 다시 열어도 참조된 그림만");
}

// ---- 끝까지 가는 시험: 열기 → 그림 올리기 → 넣기 → 저장 → 다시 열기 ----

fn manager(dir: &std::path::Path) -> DocManager {
    let mut cfg = CoreConfig::new(dir.to_path_buf());
    cfg.clock = Arc::new(ManualClock::new(1_000_000));
    DocManager::with_config(Arc::new(cfg))
}

fn save_with_picture(hwpx: bool) {
    let dir = tempfile::tempdir().unwrap();
    let data = tempfile::tempdir().unwrap();
    let path = dir.path().join(if hwpx { "doc.hwpx" } else { "doc.hwp" });
    std::fs::write(&path, picture_fixture(hwpx)).unwrap();
    let before = walk(&std::fs::read(&path).unwrap());
    let m = manager(data.path());
    let id = m.open_path(&path).doc_id;
    let s = m.wait_settled(&id, LONG).unwrap();
    assert!(matches!(s.status, DocStatus::Ready { .. }), "Ready여야 한다: {s:?}");
    let png = png_bytes(40, 30);
    let name = m.put_picture_bytes(&id, png.clone()).unwrap().name;
    m.edit(&id, vec![insert(5, 1, &name, Placement::Wrap)]).expect("그림 넣기");
    assert_eq!(m.save_now(&id).unwrap(), SaveState::Saved);
    let after = walk(&std::fs::read(&path).unwrap());
    assert_eq!(after.len(), before.len() + 1, "저장한 파일의 그림이 하나 늘었다");
    assert_eq!(after.iter().filter(|h| **h == hash(&png)).count(), 1, "올린 그림의 해시가 하나 있다");
    assert_eq!(after.iter().filter(|h| before.contains(h)).count(), before.len(), "원래 그림은 그대로");
}

#[test]
fn hwpx_insert_picture_saves_end_to_end() {
    save_with_picture(true);
}

#[test]
fn hwp_insert_picture_saves_end_to_end() {
    save_with_picture(false);
}

/// hwp `o`에 고른 일을 하고 다시 묶은 것.
fn repacked(o: Vec<u8>, change: impl FnOnce(&mut cfb::CompoundFile<std::io::Cursor<Vec<u8>>>)) -> Vec<u8> {
    let mut c = cfb::CompoundFile::open(std::io::Cursor::new(o)).unwrap();
    change(&mut c);
    c.flush().unwrap();
    c.into_inner().into_inner()
}

/// hwp 원본에 레코드 없는 고아 묶음 스트림이 있고, 새 그림이 그 이름을 받는다. 그림을 지우고 저장한 파일이 이런 꼴이다. 새 그림의 바이트로 갈아 쓰므로
/// 저장되고, 저장본에는 받은 그림이 모두 그대로 있고 올린 그림이 하나 는다.
#[test]
fn a_new_picture_takes_over_an_orphan_stream() {
    use bitgeul_core::preserve::records::cfb_streams;
    use std::io::Write;
    let o = picture_fixture(false);
    let names: Vec<String> = cfb_streams(&o).unwrap().into_keys().filter(|n| n.starts_with("/BinData/")).collect();
    let ext = names[0].rsplit('.').next().unwrap();
    let orphan = format!("/BinData/BIN{:04X}.{ext}", names.len() + 1);
    let o = repacked(o, |c| c.create_stream(&orphan).unwrap().write_all(&png_bytes(70, 20)).unwrap());

    let dir = tempfile::tempdir().unwrap();
    let data = tempfile::tempdir().unwrap();
    let path = dir.path().join("doc.hwp");
    std::fs::write(&path, &o).unwrap();
    let m = manager(data.path());
    let id = m.open_path(&path).doc_id;
    m.wait_settled(&id, LONG).unwrap();
    let png = png_bytes(40, 30);
    let name = m.put_picture_bytes(&id, png.clone()).unwrap().name;
    m.edit(&id, vec![insert(5, 1, &name, Placement::Inline)]).expect("그림 넣기");
    assert_eq!(m.save_now(&id).unwrap(), SaveState::Saved);
    let saved = std::fs::read(&path).unwrap();
    let mut left = walk(&saved);
    let new = left.iter().position(|h| *h == hash(&png)).expect("올린 그림이 있다");
    left.remove(new);
    assert_eq!(left, walk(&o), "나머지 그림은 받은 그대로");
    let (was, now) = (cfb_streams(&o).unwrap(), cfb_streams(&saved).unwrap());
    assert!(names.iter().all(|n| was[n] == now[n]), "받은 그림의 스트림은 받은 그대로");
    assert_ne!(was[&orphan], now[&orphan], "새 그림이 고아의 이름을 받았다");
}

/// 받은 hwp의 마지막 그림이 가장 큰 번호(`BINFFFF`)를 쓰면 rhwp는 새 그림에도 그 번호를 준다. 병합은 쓰이는 스트림을 받은 그대로 두므로 저장본의 새 그림은
/// 받은 그림의 바이트를 가리킨다. 저장 검증이 그림 다름으로 막아 `VERIFY_FAILED`를 알리고 받은 파일은 그대로다(병합이 다른 그림을 받으면 검증이
/// 마지막으로 막는다).
#[test]
fn save_session_reports_verify_failed_for_picture_mismatch() {
    use bitgeul_core::preserve::records::{cfb_streams, compressed, deflate, parse_recs, plain};
    use bitgeul_core::protocol::SaveReason;
    use std::io::Write;
    let o = picture_fixture(false);
    let streams = cfb_streams(&o).unwrap();
    let last = streams.keys().rfind(|n| n.starts_with("/BinData/")).unwrap().clone();
    let taken = format!("/BinData/BINFFFF.{}", last.rsplit('.').next().unwrap());
    let comp = compressed(&streams).unwrap();
    let mut info = plain(&streams, "/DocInfo", comp).unwrap();
    // 그림 묶음 기록(태그 18): 속성 2바이트 뒤가 번호다.
    let at = parse_recs(&info).unwrap().iter().rfind(|r| r.tag == 18).unwrap().body + 2;
    info[at..at + 2].copy_from_slice(&[0xff, 0xff]);
    let o = repacked(o, |c| {
        c.remove_stream(&last).unwrap();
        c.create_stream(&taken).unwrap().write_all(&streams[&last]).unwrap();
        c.create_stream("/DocInfo").unwrap().write_all(&if comp { deflate(&info) } else { info }).unwrap();
    });
    assert_eq!(walk(&o), walk(&picture_fixture(false)), "번호만 바뀐 같은 그림들");

    let dir = tempfile::tempdir().unwrap();
    let data = tempfile::tempdir().unwrap();
    let path = dir.path().join("doc.hwp");
    std::fs::write(&path, &o).unwrap();
    let m = manager(data.path());
    let id = m.open_path(&path).doc_id;
    let s = m.wait_settled(&id, LONG).unwrap();
    assert!(matches!(s.status, DocStatus::Ready { .. }), "Ready여야 한다: {s:?}");
    let name = m.put_picture_bytes(&id, png_bytes(40, 30)).unwrap().name;
    m.edit(&id, vec![insert(5, 1, &name, Placement::Inline)]).expect("그림 넣기");
    let state = m.save_now(&id).unwrap();
    assert!(
        matches!(state, SaveState::Problem { reason: SaveReason::VerifyFailed }),
        "그림 다름은 VERIFY_FAILED: {state:?} ({taken})"
    );
    assert_eq!(std::fs::read(&path).unwrap(), o, "받은 파일 그대로");
}
