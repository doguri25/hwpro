//! 그림 표·올리기(M3c T2). `cargo test -p bitgeul-core --all-features --test picture_store`
#![cfg(feature = "testkit")]

use std::time::Duration;

use base64::engine::general_purpose::STANDARD;
use base64::Engine as _;
use bitgeul_core::commands::{dispatch, Core};
use bitgeul_core::engine::picture_store::sniff;
use bitgeul_core::engine::DocEngine;
use bitgeul_core::fsio::read_picture;
use bitgeul_core::protocol::{
    EditCmd, ErrorCode, PicFormat, PicInfo, Placement, TextPos, PICTURE_MAX_BYTES, PICTURE_SOURCE_MAX_BYTES, PICTURE_STORE_SPARE,
};
use bitgeul_core::session::DocManager;
use bitgeul_core::testkit::{
    all_locked_hwpx_fixture, bmp_bytes, gif_bytes, hwp_fixture, jpeg_bytes, png_bytes, webp_header_bytes,
};
use serde_json::json;

const LONG: Duration = Duration::from_secs(30);

fn open(m: &DocManager) -> String {
    let id = m.open_bytes("a.hwp", hwp_fixture(1)).doc_id;
    m.wait_settled(&id, LONG).expect("열기");
    id
}

#[test]
fn sniff_reads_header_only() {
    assert_eq!(sniff(&png_bytes(640, 480)).unwrap(), (PicFormat::Png, 640, 480));
    assert_eq!(sniff(&jpeg_bytes(40, 30, false, false)).unwrap(), (PicFormat::Jpeg, 40, 30));
    assert_eq!(sniff(&gif_bytes(3, 2)).unwrap(), (PicFormat::Gif, 3, 2));
    assert_eq!(sniff(&bmp_bytes(5, 4)).unwrap(), (PicFormat::Bmp, 5, 4));
}

#[test]
fn sniff_rejects() {
    assert_eq!(sniff(&webp_header_bytes()).unwrap_err(), ErrorCode::PictureFormat);
    assert_eq!(sniff(b"not a picture").unwrap_err(), ErrorCode::PictureFormat);
    assert_eq!(sniff(&[]).unwrap_err(), ErrorCode::PictureFormat);
    assert_eq!(sniff(&png_bytes(640, 480)[..20]).unwrap_err(), ErrorCode::PictureFormat, "잘린 머리");
    assert_eq!(sniff(&vec![0u8; PICTURE_MAX_BYTES + 1]).unwrap_err(), ErrorCode::PictureTooLarge);
    // IHDR 폭을 40000으로 고친 PNG(CRC도 맞춰 다시 쓴다) → 한 변 한도 넘음.
    let mut big = png_bytes(4, 4);
    big[16..20].copy_from_slice(&40_000u32.to_be_bytes());
    let crc = crc32(&big[12..29]);
    big[29..33].copy_from_slice(&crc.to_be_bytes());
    assert_eq!(sniff(&big).unwrap_err(), ErrorCode::PictureFormat);
    // 폭 0
    let mut zero = png_bytes(4, 4);
    zero[16..20].copy_from_slice(&0u32.to_be_bytes());
    let crc = crc32(&zero[12..29]);
    zero[29..33].copy_from_slice(&crc.to_be_bytes());
    assert_eq!(sniff(&zero).unwrap_err(), ErrorCode::PictureFormat);
}

fn crc32(data: &[u8]) -> u32 {
    let mut crc = 0xffff_ffffu32;
    for &b in data {
        crc ^= u32::from(b);
        for _ in 0..8 {
            crc = if crc & 1 != 0 { (crc >> 1) ^ 0xedb8_8320 } else { crc >> 1 };
        }
    }
    !crc
}

#[test]
fn put_same_bytes_twice_same_name() {
    let mut e = DocEngine::open(&hwp_fixture(1)).unwrap();
    let png = png_bytes(8, 8);
    let a = e.put_picture(png.clone()).unwrap();
    let b = e.put_picture(png).unwrap();
    assert_eq!(a, b);
    assert_eq!(a.name.len(), 64);
    assert!(a.name.bytes().all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c)));
    assert_eq!(e.picture_store_names_for_test(), vec![a.name.clone()]);
    assert_eq!((a.width_px, a.height_px, a.format), (8, 8, PicFormat::Png));
}

#[test]
fn store_keeps_spare_and_history_names() {
    let mut e = DocEngine::open(&hwp_fixture(1)).unwrap();
    let mut names = Vec::new();
    for i in 1..=10u32 {
        names.push(e.put_picture(png_bytes(i, 1)).unwrap().name);
    }
    let kept = e.picture_store_names_for_test();
    assert_eq!(kept.len(), PICTURE_STORE_SPARE);
    for n in &names[2..] {
        assert!(kept.contains(n), "최근 8개는 남는다");
    }
    assert!(!kept.contains(&names[0]) && !kept.contains(&names[1]));
    // 같은 그림을 다시 올리면 가장 최근으로 친다.
    e.put_picture(png_bytes(3, 1)).unwrap();
    e.put_picture(png_bytes(11, 1)).unwrap();
    let kept = e.picture_store_names_for_test();
    assert_eq!(kept.len(), PICTURE_STORE_SPARE);
    assert!(kept.contains(&names[2]), "다시 올린 그림은 가장 최근이라 남는다");
    assert!(!kept.contains(&names[3]), "그 대신 가장 오래된 것이 빠진다");

    // 기록이 가리키는 이름은 9번째 이후에도 남는다(M3c T3).
    let mut e = DocEngine::open(&hwp_fixture(1)).unwrap();
    let a = e.put_picture(png_bytes(40, 30)).unwrap().name;
    let at = TextPos { section: 0, para: 0, offset: 0, cell: Vec::new() };
    let ins = EditCmd::InsertPicture { at: at.clone(), name: a.clone(), width: None, height: None, placement: Placement::Inline };
    e.apply(&[ins], 0).unwrap();
    for i in 1..=PICTURE_STORE_SPARE as u32 + 1 {
        e.put_picture(png_bytes(i, 2)).unwrap();
    }
    let kept = e.picture_store_names_for_test();
    assert!(kept.contains(&a), "되돌리기 기록이 가리키는 이름");
    assert_eq!(kept.len(), PICTURE_STORE_SPARE + 1);
    // 되돌린 뒤에도 다시 하기 기록이 가리키므로 남는다.
    e.undo(1000).unwrap().expect("되돌리기");
    assert!(e.picture_store_names_for_test().contains(&a), "다시 하기 기록이 가리키는 이름");
    // 새 고침이 다시 하기를 버리면 그 이름도 여유분 밖이라 빠진다.
    e.apply(&[EditCmd::InsertText { at, text: "가".into() }], 2000).unwrap();
    let kept = e.picture_store_names_for_test();
    assert!(!kept.contains(&a), "기록에서 사라진 이름은 여유분 규칙을 따른다");
    assert_eq!(kept.len(), PICTURE_STORE_SPARE);
}

#[test]
fn view_only_put_is_not_editable() {
    let mut e = DocEngine::open(&all_locked_hwpx_fixture()).unwrap();
    // 문단이 모두 잠긴 문서는 첫 고침에서 보기만으로 바뀐다.
    let cmd = EditCmd::InsertText {
        at: TextPos { section: 0, para: 0, offset: 0, cell: Vec::new() },
        text: "가".into(),
    };
    assert_eq!(e.apply(&[cmd], 0).unwrap_err().code, ErrorCode::NotEditable);
    assert_eq!(e.put_picture(png_bytes(4, 4)).unwrap_err().code, ErrorCode::NotEditable);
}

#[test]
fn put_by_bytes_and_read_by_path() {
    let m = DocManager::new();
    let id = open(&m);
    let info = m.put_picture_bytes(&id, png_bytes(640, 480)).unwrap();
    assert_eq!((info.width_px, info.height_px), (640, 480));
    let dir = tempfile::tempdir().unwrap();
    // 확장자가 jpg인 PNG 내용 → PNG로 받는다. WebP는 핵심부가 받지 않는다(화면이 바꿔 올린다).
    let p = dir.path().join("x.jpg");
    std::fs::write(&p, png_bytes(5, 6)).unwrap();
    assert_eq!(m.put_picture_bytes(&id, read_picture(&p, None).unwrap()).unwrap().format, PicFormat::Png);
    assert_eq!(m.put_picture_bytes(&id, webp_header_bytes()).unwrap_err(), ErrorCode::PictureFormat);
    // 머리만 읽기: 파일보다 길게 물으면 파일만큼.
    assert_eq!(read_picture(&p, Some(8)).unwrap(), png_bytes(5, 6)[..8]);
    assert_eq!(read_picture(&p, Some(u64::MAX)).unwrap(), png_bytes(5, 6));
    assert_eq!(read_picture(dir.path(), None).unwrap_err(), ErrorCode::UnsupportedFormat);
    assert_eq!(read_picture(&dir.path().join("none.png"), None).unwrap_err(), ErrorCode::NotFound);
    // 넣는 한도는 넘어도 바꾸면 작아질 수 있어 읽어 준다. 읽는 한도를 넘으면 머리도 읽지 않는다.
    let big = std::fs::File::create(dir.path().join("big.tif")).unwrap();
    big.set_len(PICTURE_MAX_BYTES as u64 + 1).unwrap();
    assert_eq!(read_picture(&dir.path().join("big.tif"), None).unwrap().len(), PICTURE_MAX_BYTES + 1);
    big.set_len(PICTURE_SOURCE_MAX_BYTES + 1).unwrap();
    for head in [None, Some(16)] {
        assert_eq!(read_picture(&dir.path().join("big.tif"), head).unwrap_err(), ErrorCode::PictureTooLarge);
    }
}

#[test]
fn pic_put_dispatch_and_bad_base64() {
    let c = Core::new();
    let id = c.docs.open_bytes("a.hwp", hwp_fixture(1)).doc_id;
    c.docs.wait_settled(&id, LONG).unwrap();
    let v = dispatch(&c, "pic_put", json!({ "docId": id, "dataB64": STANDARD.encode(png_bytes(640, 480)) })).unwrap();
    let info: PicInfo = serde_json::from_value(v).unwrap();
    assert_eq!((info.width_px, info.height_px, info.format), (640, 480, PicFormat::Png));
    let e = dispatch(&c, "pic_put", json!({ "docId": id, "dataB64": "!!!not base64" })).unwrap_err();
    assert_eq!(e.code, ErrorCode::BadArgs);
    let e = dispatch(&c, "pic_put", json!({ "docId": id, "dataB64": STANDARD.encode(b"hello") })).unwrap_err();
    assert_eq!(e.code, ErrorCode::PictureFormat);
    let e = dispatch(&c, "pic_put", json!({ "docId": "nope", "dataB64": "" })).unwrap_err();
    assert_eq!(e.code, ErrorCode::UnknownDoc);
}

#[test]
fn two_docs_same_picture_independent() {
    let m = DocManager::new();
    let a = open(&m);
    let b = open(&m);
    let png = png_bytes(9, 9);
    let ia = m.put_picture_bytes(&a, png.clone()).unwrap();
    let ib = m.put_picture_bytes(&b, png).unwrap();
    assert_eq!(ia.name, ib.name);
    for (id, name) in [(&a, ia.name.clone()), (&b, ib.name.clone())] {
        let (tx, rx) = std::sync::mpsc::channel();
        m.engine_for_test(id, move |e| {
            let _ = tx.send(e.picture_store_names_for_test());
        })
        .unwrap();
        assert_eq!(rx.recv().unwrap(), vec![name]);
    }
}

#[test]
fn close_drops_store() {
    let m = DocManager::new();
    let id = open(&m);
    m.put_picture_bytes(&id, png_bytes(2, 2)).unwrap();
    m.close(&id).unwrap();
    assert_eq!(m.put_picture_bytes(&id, png_bytes(2, 2)).unwrap_err(), ErrorCode::UnknownDoc);
}
