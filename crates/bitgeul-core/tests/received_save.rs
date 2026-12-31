//! 다른 프로그램이 만든 문서의 저장: 머리(DocInfo)의 레코드 차례가 rhwp와 다른 hwp, 그림 채우기가 뒤 묶음을 가리키는 hwp, 지운 그림의 바이트.
//! `cargo test -p bitgeul-core --all-features --test received_save`
#![cfg(feature = "testkit")]

use std::io::{Cursor, Write};

use bitgeul_core::engine::{DocEngine, SaveSnapshot};
use bitgeul_core::preserve::records::{cfb_streams, compressed, deflate, parse_recs, plain, unit_slices};
use bitgeul_core::preserve::{look_walk, verify_units, VerifyFailure};
use bitgeul_core::protocol::{CharProps, EditCmd, ParaProps, PicRef, Placement, TextPos};
use bitgeul_core::testkit::{format_fixture_with, locked_picture_fixture, picture_fixture, png_bytes, svgs};
use rhwp::model::control::Control;
use rhwp::model::shape::{HorzRelTo, VertRelTo};
use rhwp::DocumentCore;

const IDM: u16 = 17;
const BIN: u16 = 18;
const BORDER: u16 = 20;
const CHAR: u16 = 21;
const BULLET: u16 = 24;
const STYLE: u16 = 26;
const SECTION: &str = "/BodyText/Section0";

type Recs = Vec<(u16, Vec<u8>)>;

/// 레코드 하나(level 1).
fn rec(tag: u16, body: &[u8]) -> (u16, Vec<u8>) {
    let head = u32::from(tag) | 1 << 10 | (body.len() as u32) << 20;
    (tag, [&head.to_le_bytes()[..], body].concat())
}

/// DocInfo의 (태그, 레코드 바이트)들.
fn info(b: &[u8]) -> Recs {
    let s = cfb_streams(b).unwrap();
    let di = plain(&s, "/DocInfo", compressed(&s).unwrap()).unwrap();
    parse_recs(&di).unwrap().iter().map(|r| (r.tag, di[r.start..r.end].to_vec())).collect()
}

fn with_info(b: &[u8], recs: &Recs) -> Vec<u8> {
    let di = recs.iter().flat_map(|r| r.1.clone()).collect::<Vec<u8>>();
    let comp = compressed(&cfb_streams(b).unwrap()).unwrap();
    repacked(b, |c| c.create_stream("/DocInfo").unwrap().write_all(&if comp { deflate(&di) } else { di }).unwrap())
}

fn repacked(b: &[u8], change: impl FnOnce(&mut cfb::CompoundFile<Cursor<Vec<u8>>>)) -> Vec<u8> {
    let mut c = cfb::CompoundFile::open(Cursor::new(b.to_vec())).unwrap();
    change(&mut c);
    c.flush().unwrap();
    c.into_inner().into_inner()
}

fn at(recs: &Recs, tag: u16) -> usize {
    recs.iter().position(|r| r.0 == tag).unwrap()
}

/// ID_MAPPINGS의 `i`번째 수를 `delta`만큼.
fn count(recs: &mut Recs, i: usize, delta: i32) {
    let k = at(recs, IDM);
    let v = &mut recs[k].1[4 + i * 4..8 + i * 4];
    let n = u32::from_le_bytes(v.try_into().unwrap()).checked_add_signed(delta).unwrap();
    v.copy_from_slice(&n.to_le_bytes());
}

/// 제품의 저장: 병합, 단위 검사, 다시 연 검증.
fn save(e: &mut DocEngine) -> Result<(SaveSnapshot, Vec<u8>), String> {
    let snap = e.export_for_save().map_err(|x| format!("{x:?}"))?;
    let out = snap.merged().map_err(|x| x.to_string())?;
    snap.check(&out).map_err(|x| x.to_string())?;
    Ok((snap, out))
}

fn body(para: u32, offset: u32) -> TextPos {
    TextPos { section: 0, para, offset, cell: vec![] }
}

/// 저장본을 다시 열면 화면과 같고, 되돌려 저장하면 받은 바이트다.
fn reopens_and_undoes(e: &mut DocEngine, out: &[u8], o: &[u8]) {
    assert_eq!(svgs(&mut DocEngine::open(out).unwrap()), svgs(e), "다시 연 화면");
    e.undo(0).unwrap().expect("되돌릴 것");
    assert!(save(e).unwrap().1 == o, "되돌려 저장하면 받은 바이트");
}

/// 글머리표가 스타일 뒤에 있고 그 수는 0으로 적힌 옛 판(ID_MAPPINGS 60바이트)의 문서. rhwp는 글머리표를 앞으로 모아 다시 쓴다.
fn moved_bullet() -> Vec<u8> {
    let o = format_fixture_with(false, true);
    let mut recs = info(&o);
    let bullet = recs.remove(at(&recs, BULLET));
    let last = recs.iter().rposition(|r| r.0 == STYLE).unwrap();
    recs.insert(last + 1, bullet);
    count(&mut recs, 12, -1);
    let k = at(&recs, IDM);
    let head = u32::from(IDM) | 60 << 20;
    recs[k].1 = [&head.to_le_bytes()[..], &recs[k].1[4..64]].concat();
    with_info(&o, &recs)
}

/// 레코드 차례가 rhwp와 다른 머리도 글자 모양을 바꾸면 저장된다. 받은 레코드는 그 차례와 바이트 그대로고 글자 모양 하나만 는다.
#[test]
fn a_head_in_another_order_is_saved_in_that_order() {
    let o = moved_bullet();
    let mut e = DocEngine::open(&o).unwrap();
    let props = CharProps { size: Some(1600), ..CharProps::default() };
    e.apply(&[EditCmd::FormatChars { start: body(1, 0), end: body(1, 3), props }], 0).unwrap();
    let (snap, out) = save(&mut e).expect("저장");
    let (was, mut now) = (info(&o), info(&out));
    let new = now.iter().rposition(|r| r.0 == CHAR).unwrap();
    assert_eq!(now[new + 1].0, was[new].0, "글자 모양 무리의 끝");
    now.remove(new);
    count(&mut now, 9, -1);
    assert!(now == was, "받은 레코드는 그대로");

    // 검사는 병합과 따로 본다.
    let refused = |what: &str, change: &dyn Fn(&mut Recs)| {
        let mut recs = info(&out);
        change(&mut recs);
        let bad = with_info(&out, &recs);
        assert_eq!(verify_units(&snap.base, &bad, &snap.r1, &snap.journal), Err(VerifyFailure::Header), "{what}");
    };
    verify_units(&snap.base, &out, &snap.r1, &snap.journal).unwrap();
    refused("받은 레코드가 바뀜", &|r| *r.iter_mut().rfind(|r| r.0 == STYLE).unwrap().1.last_mut().unwrap() ^= 1);
    refused("받은 레코드가 빠짐", &|r| drop(r.remove(at(r, BULLET))));
    refused("받은 차례가 바뀜", &|r| {
        let b = r.remove(at(r, BULLET));
        r.insert(at(r, STYLE), b);
    });
    refused("수가 맞지 않음", &|r| count(r, 9, 1));
    refused("받은 수가 바뀜", &|r| count(r, 12, 1));
    refused("R1에 없는 모양", &|r| r[new].1[10] ^= 1);
    refused("늘 수 없는 태그", &|r| {
        let b = r[at(r, BULLET)].clone();
        r.push(b);
    });
    refused("무리 앞에 낌", &|r| {
        let c = r.remove(new);
        r.insert(at(r, CHAR), c);
    });

    reopens_and_undoes(&mut e, &out, &o);
}

/// `picture_fixture`에, 마지막 묶음(칸의 그림)을 배경으로 쓰는 테두리·배경(단색도 함께)과 그림 글머리표를 더한 문서.
fn painted() -> Vec<u8> {
    let o = picture_fixture(false);
    let mut recs = info(&o);
    let bins = recs.iter().filter(|r| r.0 == BIN).count() as u8;
    let mut fill = vec![0u8; 32];
    fill.extend(3u32.to_le_bytes());
    fill.extend([0xff, 0xff, 0xff, 0, 0, 0, 0, 0, 0xff, 0xff, 0xff, 0xff]);
    fill.extend([5, 0, 0, 0, bins, 0, 0, 0, 0, 0, 0, 0]);
    let last = recs.iter().rposition(|r| r.0 == BORDER).unwrap();
    recs.insert(last + 1, rec(BORDER, &fill));
    count(&mut recs, 8, 1);
    let mut bullet = vec![0u8; 12];
    bullet.extend([0x22, 0x20, 1, 0, 0, 0, 0, 0, 0, bins, 0, 0]);
    let para = at(&recs, 25);
    recs.insert(para, rec(BULLET, &bullet));
    count(&mut recs, 12, 1);
    with_info(&o, &recs)
}

/// 앞 그림을 지워도 뒤 그림의 번호는 그대로다: 그 그림을 쓰는 배경과 글머리표까지, 머리는 받은 바이트다.
#[test]
fn a_background_keeps_its_picture() {
    let o = painted();
    let mut e = DocEngine::open(&o).unwrap();
    let target = PicRef { section: 0, para: 1, cell: vec![], control: 0 };
    e.apply(&[EditCmd::DeletePicture { target }], 0).expect("그림 지우기");
    let (snap, out) = save(&mut e).expect("저장");
    let now = info(&out);
    assert!(now == info(&o), "머리는 받은 그대로");

    let fill = now.iter().rposition(|r| r.0 == BORDER).unwrap();
    let refused = |what: &str, change: &dyn Fn(&mut Recs)| {
        let mut recs = now.clone();
        change(&mut recs);
        let bad = with_info(&out, &recs);
        assert_eq!(verify_units(&snap.base, &bad, &snap.r1, &snap.journal), Err(VerifyFailure::Header), "{what}");
    };
    refused("배경이 다른 그림", &|r| r[fill].1[4 + 52] -= 1);
    refused("글머리표가 다른 그림", &|r| {
        let k = at(r, BULLET);
        r[k].1[4 + 21] -= 1;
    });
    refused("배경의 다른 바이트", &|r| r[fill].1[4 + 37] ^= 1);
    refused("쓰는 묶음 기록이 빠짐", &|r| {
        let k = r.iter().rposition(|r| r.0 == BIN).unwrap();
        r.remove(k);
        count(r, 0, -1);
    });
    refused("지운 그림의 자리가 빠짐", &|r| {
        let k = at(r, BIN);
        r.remove(k);
        count(r, 0, -1);
    });
    refused("없던 묶음 기록", &|r| {
        let k = at(r, BIN);
        r.insert(k, r[k + 1].clone());
        count(r, 0, 1);
    });

    reopens_and_undoes(&mut e, &out, &o);
}

/// 구역 0의 최상위 문단 단위들.
fn paras(b: &[u8]) -> Vec<Vec<u8>> {
    let s = cfb_streams(b).unwrap();
    unit_slices(&plain(&s, SECTION, compressed(&s).unwrap()).unwrap()).unwrap().into_iter().map(<[u8]>::to_vec).collect()
}

/// 통째로 다시 쓸 수 없는 문단(문단 2)의 그림보다 앞 번호의 그림을 지워도 저장된다. 손대지 않은 문단은 그림 번호까지 받은 바이트다. 이어서 새 그림을
/// 넣고 마지막 번호의 그림을 지워도 그렇다.
#[test]
fn a_picture_that_cannot_be_rewritten_keeps_its_number() {
    let o = locked_picture_fixture(false);
    let mut e = DocEngine::open(&o).unwrap();
    let pic = |para| PicRef { section: 0, para, cell: vec![], control: 0 };
    e.apply(&[EditCmd::DeletePicture { target: pic(1) }], 0).expect("앞 그림 지우기");
    let (snap, out) = save(&mut e).expect("저장");
    let (was, now) = (paras(&o), paras(&out));
    assert!(was[2..] == now[2..], "손대지 않은 문단");
    reopens_and_undoes(&mut e, &out, &o);

    // 검사는 병합과 따로 본다: 받은 문단이 다른 번호를 적으면 거절한다.
    let mut moved = now.clone();
    let k = 4 + moved[3].windows(4).position(|w| (u32::from_le_bytes(w.try_into().unwrap()) & 0x3ff) == 85).unwrap() + 71;
    assert_eq!(moved[3][k], 3, "문단 3의 그림 번호");
    moved[3][k] = 2;
    let bad = with_section(&out, &moved.concat());
    assert!(matches!(verify_units(&snap.base, &bad, &snap.r1, &snap.journal), Err(VerifyFailure::Outside { section: 0, unit: 3 } | VerifyFailure::Structure { section: 0, unit: 3 })));

    e.apply(&[EditCmd::DeletePicture { target: pic(1) }], 0).unwrap();
    let name = e.put_picture(png_bytes(50, 70)).unwrap().name;
    e.apply(&[EditCmd::InsertPicture { at: body(5, 0), name, width: Some(4_000), height: Some(3_000), placement: Placement::Inline }], 5_000).unwrap();
    e.apply(&[EditCmd::DeletePicture { target: pic(4) }], 10_000).expect("뒤 그림 지우기");
    let (_, out) = save(&mut e).expect("넣고 지운 뒤 저장");
    assert!(was[2..4] == paras(&out)[2..4], "손대지 않은 문단");
    assert_eq!(svgs(&mut DocEngine::open(&out).unwrap()), svgs(&mut e), "다시 연 화면");
}

fn with_section(b: &[u8], body: &[u8]) -> Vec<u8> {
    let comp = compressed(&cfb_streams(b).unwrap()).unwrap();
    repacked(b, |c| c.create_stream(SECTION).unwrap().write_all(&if comp { deflate(body) } else { body.to_vec() }).unwrap())
}

/// 첫 문단에 위아래로 뜬 표(6줄), 그 아래 글 네 문단, 폭을 거의 채운 둘러싸기 그림, 그 아래 글. 그림 때문에 여백을 바꾸면 다시 연 저장본의 줄을
/// 화면으로 옮긴다.
fn floating_table() -> Vec<u8> {
    let mut doc = DocumentCore::new_empty();
    doc.create_blank_document_native().unwrap();
    doc.create_table_native(0, 0, 0, 6, 2).unwrap();
    for (i, text) in ["표 아래 첫 문단", "표 아래 둘째 문단", "표 아래 셋째 문단", "끝 문단"].into_iter().enumerate() {
        if i > 0 {
            doc.insert_paragraph_native(0, i + 1).unwrap();
        }
        doc.insert_text_native(0, i + 1, 0, text).unwrap();
    }
    doc.insert_paragraph_native(0, 5).unwrap();
    doc.insert_paragraph_native(0, 6).unwrap();
    doc.insert_text_native(0, 6, 0, "그림 아래 글").unwrap();
    doc.insert_picture_native(0, 5, 0, &[], &png_bytes(80, 60), 42000, 15000, 80, 60, "png", "", Some(0), Some(0)).unwrap();
    for c in doc.document_mut().sections[0].paragraphs.iter_mut().flat_map(|p| &mut p.controls) {
        if let Control::Picture(p) = c {
            (p.common.vert_rel_to, p.common.horz_rel_to) = (VertRelTo::Para, HorzRelTo::Para);
        }
    }
    without_entry(&doc.export_hwpx_native().unwrap(), "META-INF/rhwp-hwp5-origin")
}

/// 묶음에서 `name`으로 시작하는 파일을 뺀다(한컴이 만든 hwpx에는 rhwp의 표지가 없다).
fn without_entry(b: &[u8], name: &str) -> Vec<u8> {
    let mut from = zip::ZipArchive::new(Cursor::new(b)).unwrap();
    let mut to = zip::ZipWriter::new(Cursor::new(Vec::new()));
    for i in 0..from.len() {
        let f = from.by_index_raw(i).unwrap();
        if !f.name().unwrap().starts_with(name) {
            to.raw_copy_file(f).unwrap();
        }
    }
    to.finish().unwrap().into_inner()
}

/// 받은 hwpx `o`의 왼쪽 여백을 5mm, 아래 여백을 `bottom`만큼 늘린 뒤 `edits`를 하나씩 해 본다. 모두 저장되고, 저장본을 다시 연 화면은 지금 화면이며,
/// 되돌리면 앞의 화면과 받은 바이트로 돌아온다.
fn edits_in_new_margins_are_saved(o: &[u8], bottom: i32, edits: Vec<(&str, EditCmd)>) {
    for (what, cmd) in edits {
        let mut e = DocEngine::open(o).unwrap();
        let mut p = e.page_setup(0).unwrap();
        p.margins.left += 1417;
        p.margins.bottom += bottom;
        let page = EditCmd::SetPage { section: 0, width: p.width, height: p.height, landscape: p.landscape, margins: p.margins };
        e.apply(&[page], 0).expect("여백");
        let before = look_walk(e.core_mut_for_test(), &[0]);
        e.apply(&[cmd], 0).unwrap_or_else(|x| panic!("{what}: {x:?}"));
        let (_, out) = save(&mut e).unwrap_or_else(|x| panic!("{what}: {x}"));
        let again = look_walk(DocEngine::open(&out).unwrap().core_mut_for_test(), &[0]);
        assert_eq!(look_walk(e.core_mut_for_test(), &[0]), again, "{what}: 다시 연 화면");
        e.undo(0).unwrap().expect("되돌릴 것");
        assert_eq!(look_walk(e.core_mut_for_test(), &[0]), before, "{what}: 되돌린 화면");
        e.undo(0).unwrap().expect("되돌릴 것");
        assert!(save(&mut e).unwrap().1 == o, "{what}: 받은 바이트");
    }
}

/// 본문 폭을 바꾼 hwpx에서 뜬 표 바로 아래 문단을 고쳐도 표 높이만큼 내려온 자리에 남는다. 다시 연 저장본도 그 자리다.
#[test]
fn an_edit_below_a_floating_table_keeps_its_place() {
    let whole = |para: u32| (body(para, 0), body(para, 3));
    let ((start, end), (from, to)) = (whole(1), whole(2));
    let chars = CharProps { size: Some(1600), ..Default::default() };
    let paras = ParaProps { space_before: Some(4000), ..Default::default() };
    let edits = vec![
        ("글자", EditCmd::InsertText { at: body(1, 2), text: "가".into() }),
        ("나누기", EditCmd::SplitParagraph { at: body(1, 0) }),
        ("끝에서 나누기", EditCmd::SplitParagraph { at: body(1, 9) }),
        ("크기", EditCmd::FormatChars { start: start.clone(), end: end.clone(), props: chars }),
        ("문단 위 간격", EditCmd::FormatParas { start, end, props: paras }),
        ("합치기", EditCmd::JoinWithPrevious { at: body(2, 0) }),
        ("다음 문단", EditCmd::DeleteRange { from, to }),
    ];
    edits_in_new_margins_are_saved(&floating_table(), 0, edits);
}

/// 글 서른두 문단, 글자처럼 놓인 표 둘을 두 줄에 품은 문단, 글 여섯 문단. 아래 여백을 늘리면 표 둘째 줄이 쪽 끝에 걸친다.
fn two_tables_at_the_page_end() -> Vec<u8> {
    const FILL: usize = 32;
    let mut doc = DocumentCore::new_empty();
    doc.create_blank_document_native().unwrap();
    for i in 0..FILL {
        doc.insert_text_native(0, i, 0, &format!("채우는 문단 {i}")).unwrap();
        doc.insert_paragraph_native(0, i + 1).unwrap();
    }
    doc.create_table_native(0, FILL, 0, 3, 2).unwrap();
    doc.create_table_native(0, FILL, 0, 3, 2).unwrap();
    let paras = &mut doc.document_mut().sections[0].paragraphs;
    let below = paras.remove(FILL + 1);
    paras[FILL].char_count += 8;
    paras[FILL].controls.extend(below.controls);
    paras[FILL].ctrl_data_records.extend(below.ctrl_data_records);
    for c in paras.iter_mut().flat_map(|p| &mut p.controls) {
        if let Control::Table(t) = c {
            t.common.treat_as_char = true;
            t.common.attr |= 1;
        }
    }
    let n = paras.len();
    for i in n..n + 6 {
        doc.insert_paragraph_native(0, i).unwrap();
        doc.insert_text_native(0, i, 0, "표 아래 글").unwrap();
    }
    without_entry(&doc.export_hwpx_native().unwrap(), "META-INF/rhwp-hwp5-origin")
}

/// 본문 폭을 바꾼 hwpx에서 문단을 고치면 쪽이 저장본과 같은 자리에서 나뉜다.
#[test]
fn an_edit_in_new_margins_breaks_pages_as_saved() {
    let edits = vec![
        ("위에서 나누기", EditCmd::SplitParagraph { at: body(1, 0) }),
        ("가운데서 나누기", EditCmd::SplitParagraph { at: body(6, 2) }),
        ("글자", EditCmd::InsertText { at: body(3, 0), text: "가".into() }),
        ("합치기", EditCmd::JoinWithPrevious { at: body(9, 0) }),
    ];
    edits_in_new_margins_are_saved(&two_tables_at_the_page_end(), 5400, edits);
}
