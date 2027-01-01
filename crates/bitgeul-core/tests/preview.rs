//! 고친 문서의 미리보기 글과 그림(hwp `PrvText`·`PrvImage`, hwpx `Preview/`)에 지운 것이 남지 않는다. 고치지 않았거나 모두 되돌린 저장은 받은 바이트 그대로다.
//! `cargo test -p bitgeul-core --all-features --test preview`
#![cfg(feature = "testkit")]

use std::io::{Cursor, Read, Write};

use bitgeul_core::blank::blank_bytes;
use bitgeul_core::convert::convert_to;
use bitgeul_core::engine::{DocEngine, SaveSnapshot};
use bitgeul_core::preserve::records::{cfb_streams, compressed, deflate, plain};
use bitgeul_core::preserve::{verify_preview, BaseFormat, VerifyFailure};
use bitgeul_core::protocol::{CellStep, DocFormat, EditCmd, PicRef, Placement, TextPos};
use bitgeul_core::testkit::{form_fixture, gif_bytes, hwp_fixture, hwpx_fixture, jpeg_bytes, png_bytes};
use image::GenericImageView;
use rhwp::model::control::Control;

/// 지울 글. 문서 어디에도 없던 숫자다.
const SECRET: &str = "900101-1234567";
const NAMES: [[&str; 2]; 2] = [["/PrvText", "/PrvImage"], ["Preview/PrvText.txt", "Preview/PrvImage.png"]];

fn is_hwpx(b: &[u8]) -> bool {
    b.starts_with(b"PK")
}

fn entries(b: &[u8]) -> Vec<(String, Vec<u8>)> {
    if !is_hwpx(b) {
        return cfb_streams(b).unwrap().into_iter().collect();
    }
    let mut z = zip::ZipArchive::new(Cursor::new(b)).unwrap();
    (0..z.len())
        .map(|i| {
            let mut f = z.by_index(i).unwrap();
            let mut v = Vec::new();
            f.read_to_end(&mut v).unwrap();
            (f.name().unwrap().into_owned(), v)
        })
        .collect()
}

fn part(b: &[u8], which: usize) -> Option<Vec<u8>> {
    let name = NAMES[usize::from(is_hwpx(b))][which];
    entries(b).into_iter().find(|(n, _)| n == name).map(|(_, v)| v)
}

fn text(b: &[u8]) -> Option<String> {
    let v = part(b, 0)?;
    if is_hwpx(b) {
        return Some(String::from_utf8(v).unwrap());
    }
    Some(String::from_utf16(&v.chunks(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect::<Vec<_>>()).unwrap())
}

/// 미리보기 하나를 갈거나(`Some`) 뺀 파일.
fn put(b: &[u8], which: usize, bytes: Option<&[u8]>) -> Vec<u8> {
    swap(b, NAMES[usize::from(is_hwpx(b))][which], bytes)
}

fn swap(b: &[u8], name: &str, bytes: Option<&[u8]>) -> Vec<u8> {
    if !is_hwpx(b) {
        let mut c = cfb::CompoundFile::open(Cursor::new(b.to_vec())).unwrap();
        match bytes {
            Some(v) => c.create_stream(name).unwrap().write_all(v).unwrap(),
            None => c.remove_stream(name).unwrap(),
        }
        c.flush().unwrap();
        return c.into_inner().into_inner();
    }
    let mut from = zip::ZipArchive::new(Cursor::new(b)).unwrap();
    let mut to = zip::ZipWriter::new(Cursor::new(Vec::new()));
    for i in 0..from.len() {
        let f = from.by_index_raw(i).unwrap();
        if f.name().unwrap() != name {
            to.raw_copy_file(f).unwrap();
        } else if let Some(v) = bytes {
            drop(f);
            to.start_file(name, zip::write::SimpleFileOptions::default()).unwrap();
            to.write_all(v).unwrap();
        }
    }
    to.finish().unwrap().into_inner()
}

fn put_text(b: &[u8], t: &str) -> Vec<u8> {
    let v = if is_hwpx(b) { t.as_bytes().to_vec() } else { t.encode_utf16().flat_map(u16::to_le_bytes).collect() };
    put(b, 0, Some(&v))
}

/// 첫 문단에 `SECRET`이 든 두 쪽 문서. 미리보기의 글에도 그것이 있고 그림은 `picture`다.
fn received(hwpx: bool, picture: &[u8]) -> Vec<u8> {
    received_of(hwpx, 2, picture)
}

fn received_of(hwpx: bool, pages: u32, picture: &[u8]) -> Vec<u8> {
    let b = if hwpx { hwpx_fixture(pages) } else { hwp_fixture(pages) };
    let mut e = DocEngine::open(&b).unwrap();
    typed(&mut e, 0, &format!("{SECRET} "));
    let b = save(&mut e).1;
    put(&put_text(&b, &format!("{SECRET} 옛 글\r\n")), 1, Some(picture))
}

fn at(para: u32, offset: u32) -> TextPos {
    TextPos { section: 0, para, offset, cell: vec![] }
}

fn apply(e: &mut DocEngine, cmd: EditCmd) {
    e.apply(&[cmd], u64::MAX / 2).unwrap();
}

fn typed(e: &mut DocEngine, para: u32, text: &str) {
    apply(e, EditCmd::InsertText { at: at(para, 0), text: text.into() });
}

fn wipe(e: &mut DocEngine) {
    apply(e, EditCmd::DeleteRange { from: at(0, 0), to: at(0, SECRET.len() as u32) });
}

fn save(e: &mut DocEngine) -> (SaveSnapshot, Vec<u8>) {
    let snap = e.export_for_save().unwrap();
    let out = snap.merged().unwrap_or_else(|x| panic!("{x}"));
    snap.check(&out).unwrap_or_else(|x| panic!("{x}"));
    (snap, out)
}

fn holds(file: &[u8], part: &[u8]) -> bool {
    file.windows(part.len()).any(|w| w == part)
}

/// 마지막 쪽의 마지막 문단.
fn last(e: &DocEngine) -> u32 {
    e.core_for_test().document().sections[0].paragraphs.len() as u32 - 1
}

#[test]
fn deleted_text_leaves_the_preview() {
    for hwpx in [false, true] {
        let o = received(hwpx, &png_bytes(72, 102));
        let mut e = DocEngine::open(&o).unwrap();
        assert!(text(&o).unwrap().contains(SECRET));
        wipe(&mut e);
        let out = save(&mut e).1;
        let now = text(&out).unwrap();
        assert!(!now.contains(SECRET), "hwpx={hwpx}: 지운 글이 남음");
        assert!(!now.contains("옛 글"), "hwpx={hwpx}: 지금 문서의 글이 아님");
        let first = e.core_for_test().document().sections[0].paragraphs[0].text.clone();
        assert!(now.starts_with(&format!("{first}\r\n")), "hwpx={hwpx}: {now:?}");
        for (name, v) in entries(&out) {
            assert!(!holds(&v, SECRET.as_bytes()), "hwpx={hwpx}: {name}");
        }
        let wide: Vec<u8> = SECRET.encode_utf16().flat_map(u16::to_le_bytes).collect();
        assert!(!holds(&out, &wide), "hwpx={hwpx}: 파일의 빈 자리에 남음");
    }
}

#[test]
fn untouched_and_undone_saves_are_the_received_bytes() {
    for hwpx in [false, true] {
        let o = received(hwpx, &png_bytes(72, 102));
        let mut e = DocEngine::open(&o).unwrap();
        assert!(save(&mut e).1 == o, "hwpx={hwpx}: 고치지 않음");
        wipe(&mut e);
        let once = save(&mut e).1;
        assert!(part(&once, 0) != part(&o, 0) && part(&once, 1) != part(&o, 1), "hwpx={hwpx}: 미리보기를 바꾼 저장");
        e.undo(0).unwrap();
        assert!(save(&mut e).1 == o, "hwpx={hwpx}: 바꾼 저장 뒤에 모두 되돌림");
    }
}

/// 그리지 않은 저장은 1·2쪽이 받은 때와 같을 때만 받은 그림을 둔다. 바꾸면 받은 형식과 크기를 지킨다.
#[test]
fn a_picture_not_drawn_is_kept_only_while_two_pages_are_as_received() {
    for hwpx in [false, true] {
        for (kind, p) in [("png", png_bytes(72, 102)), ("gif", gif_bytes(44, 62)), ("jpeg", jpeg_bytes(72, 102, false, true))] {
            let o = received_of(hwpx, 3, &p);
            let was = image::guess_format(&p).unwrap();
            let size = |b: &[u8]| image::load_from_memory(b).unwrap().dimensions();
            let mut e = DocEngine::open(&o).unwrap();
            let end = last(&e);
            typed(&mut e, end, "끝");
            let out = save(&mut e).1;
            assert!(part(&out, 1).unwrap() == p, "hwpx={hwpx} {kind}: 1·2쪽은 그대로");
            assert!(text(&out) != text(&o), "hwpx={hwpx} {kind}: 글은 지금 글");
            let second = (0..end).find(|k| e.caret_rect(&at(*k, 0)).unwrap().is_some_and(|r| r.page == 1)).unwrap();
            for (page, para) in [(2, second), (1, 0)] {
                let mut e = DocEngine::open(&o).unwrap();
                typed(&mut e, para, "새 글");
                let out = part(&save(&mut e).1, 1).unwrap();
                assert!(out != p, "hwpx={hwpx} {kind}: {page}쪽이 달라짐");
                assert_eq!(image::guess_format(&out).unwrap(), was, "hwpx={hwpx}");
                assert_eq!(size(&out), size(&p), "hwpx={hwpx} {kind}");
            }
        }
    }
}

/// 받은 그림이 낡았을 수 있으므로(예전 판이 고친 파일, 쪽 나누기가 한/글과 다른 문서) 첫 쪽이 그대로여도 고친 저장은 그림을 다시 그린다.
#[test]
fn any_edit_redraws_the_picture() {
    for hwpx in [false, true] {
        let pic = png_bytes(724, 1024);
        let mut e = DocEngine::open(&received(hwpx, &pic)).unwrap();
        // 한글 글꼴이 없는 기계에서는 한글이 그려지지 않는다.
        typed(&mut e, 0, &"HWPX ".repeat(12));
        let end = last(&e);
        let name = e.put_picture(png_bytes(60, 40)).unwrap().name;
        apply(&mut e, EditCmd::InsertPicture { at: at(end, 0), name, width: Some(6_000), height: Some(4_000), placement: Placement::Inline });
        let o = put(&save(&mut e).1, 1, Some(&pic));
        let drawn = |e: &mut DocEngine| {
            let snap = e.export_for_save().unwrap();
            let out = snap.merged_and_drawn().unwrap_or_else(|x| panic!("{x}"));
            snap.check(&out).unwrap_or_else(|x| panic!("{x}"));
            out
        };
        let mut e = DocEngine::open(&o).unwrap();
        assert!(drawn(&mut e) == o, "hwpx={hwpx}: 고치지 않음");
        let first = e.render_svg(0).unwrap();
        let control = e.core_for_test().document().sections[0].paragraphs[end as usize].controls.iter().position(|c| matches!(c, Control::Picture(_))).unwrap() as u32;
        apply(&mut e, EditCmd::DeletePicture { target: PicRef { section: 0, para: end, cell: vec![], control } });
        assert!(e.render_svg(0).unwrap() == first, "hwpx={hwpx}: 첫 쪽은 그대로");
        let out = drawn(&mut e);
        let page = image::load_from_memory(&part(&out, 1).unwrap()).unwrap().to_luma8();
        let (light, dark) = page.pixels().fold((0, 0), |(l, d), p| if p.0[0] > 250 { (l + 1, d) } else { (l, d + usize::from(p.0[0] < 128)) });
        assert!(page.dimensions() == (724, 1024) && light > 600_000 && dark > 500, "hwpx={hwpx}: 첫 쪽을 그린 것이 아님 {light} {dark}");
        e.undo(0).unwrap();
        assert!(drawn(&mut e) == o, "hwpx={hwpx}: 모두 되돌림");
    }
}

/// 미리보기의 묶음 이름 `name`의 머리를 `how`로 망친 파일.
fn spoil(b: &[u8], which: usize, how: &str) -> Vec<u8> {
    let name = NAMES[usize::from(is_hwpx(b))][which];
    let find = |b: &[u8], part: &[u8]| (0..b.len() - part.len()).filter(|&i| b[i..].starts_with(part)).collect::<Vec<_>>();
    let mut b = b.to_vec();
    if !is_hwpx(&b) {
        // 디렉터리 항목: 이름, 116째부터 첫 섹터(u32)와 길이(u64).
        let wide: Vec<u8> = format!("{}\0", &name[1..]).encode_utf16().flat_map(u16::to_le_bytes).collect();
        let [at] = find(&b, &wide)[..] else { panic!("{name}") };
        match how {
            "없는 섹터" => b[at + 116..at + 120].copy_from_slice(&0xffff_u32.to_le_bytes()),
            _ => b[at + 120..at + 124].copy_from_slice(&4000_u32.to_le_bytes()),
        }
        return b;
    }
    if how == "같은 이름 둘" {
        // 길이가 같은 다른 이름으로 넣고 머리의 이름만 고친다.
        let (data, other) = (part(&b, which).unwrap(), name.replace("Prv", "Prw"));
        let mut z = zip::ZipWriter::new_append(Cursor::new(b)).unwrap();
        z.start_file(&*other, zip::write::SimpleFileOptions::default()).unwrap();
        z.write_all(&data).unwrap();
        b = z.finish().unwrap().into_inner();
        for at in find(&b, other.as_bytes()) {
            b[at..at + name.len()].copy_from_slice(name.as_bytes());
        }
        return b;
    }
    for at in find(&b, name.as_bytes()) {
        // 파일 앞의 머리(30바이트)와 목록의 머리(46바이트): 압축법과 CRC의 자리.
        let head = if b[at - 30..].starts_with(b"PK\x03\x04") { at - 30 + 8 } else { at - 46 + 10 };
        match how {
            "틀린 CRC" => b[head + 6] ^= 0xff,
            _ => b[head] = 12,
        }
        assert!(b[head - 8..].starts_with(b"PK\x03\x04") || b[head - 10..].starts_with(b"PK\x01\x02"));
    }
    b
}

/// 묶음의 파일마다 저장된 바이트. 읽을 수 없으면 `None`.
fn stored(b: &[u8]) -> Vec<(String, Option<Vec<u8>>)> {
    let read = |mut f: Box<dyn Read + '_>| {
        let mut v = Vec::new();
        f.read_to_end(&mut v).ok().map(|_| v)
    };
    if is_hwpx(b) {
        let mut z = zip::ZipArchive::new(Cursor::new(b)).unwrap();
        let mut one = |i| {
            let f = z.by_index_raw(i).unwrap();
            (f.name().unwrap().into_owned(), read(Box::new(f)))
        };
        return (0..zip::ZipArchive::new(Cursor::new(b)).unwrap().len()).map(&mut one).collect();
    }
    let mut c = cfb::CompoundFile::open(Cursor::new(b)).unwrap();
    let names: Vec<_> = c.walk().filter(|e| e.is_stream()).map(|e| e.path().to_path_buf()).collect();
    names.iter().map(|n| (n.display().to_string(), c.open_stream(n).ok().and_then(|s| read(Box::new(s))))).collect()
}

/// 읽을 수 없는 미리보기는 그대로 두고 저장한다. 읽히는 다른 하나는 지금 것으로 간다.
#[test]
fn a_damaged_preview_never_blocks_the_save() {
    for hwpx in [false, true] {
        let hows: &[&str] = if hwpx { &["틀린 CRC", "모르는 압축법", "같은 이름 둘"] } else { &["없는 섹터", "모자란 사슬"] };
        for (which, how) in [0, 1].into_iter().flat_map(|w| hows.iter().map(move |h| (w, *h))) {
            let what = format!("{} {how}", NAMES[usize::from(hwpx)][which]);
            let pic = png_bytes(72, 102);
            let o = spoil(&received(hwpx, &pic), which, how);
            let mut e = DocEngine::open(&o).unwrap_or_else(|x| panic!("{what}: {x:?}"));
            assert!(save(&mut e).1 == o, "{what}: 고치지 않음");
            typed(&mut e, 0, "새 글 ");
            let out = save(&mut e).1;
            let (was, now) = (stored(&o), stored(&out));
            assert_eq!(was.len(), now.len(), "{what}");
            for ((n, a), (m, b)) in was.iter().zip(&now) {
                assert_eq!(n, m, "{what}");
                // 이름이 겹친 것은 병합이 하나만 남기고, 그것은 읽힌다.
                let damaged = n.contains(NAMES[usize::from(hwpx)][which]) && how != "같은 이름 둘";
                let changed = n.contains("ection0") || n == "/RhwpLineSegTags" || n.contains("Prv") && !damaged;
                assert_eq!(a != b, changed, "{what}: {n}");
            }
            let again = DocEngine::open(&out).unwrap();
            assert!(again.core_for_test().document().sections[0].paragraphs[0].text.starts_with("새 글 "), "{what}");
        }
    }
}

/// 갈기가 끝내 확인을 지나지 못하면(여기서는 그림이 둘이라 하나가 갈리지 않는다) 미리보기만 받은 그대로 두고 저장한다.
#[test]
fn a_preview_that_cannot_be_renewed_is_saved_as_received() {
    let mut z = zip::ZipWriter::new_append(Cursor::new(received(true, &png_bytes(72, 102)))).unwrap();
    z.start_file("Preview/PrvImage.gif", zip::write::SimpleFileOptions::default()).unwrap();
    z.write_all(&gif_bytes(72, 102)).unwrap();
    let o = z.finish().unwrap().into_inner();
    let mut e = DocEngine::open(&o).unwrap();
    typed(&mut e, 0, "새 글 ");
    let out = save(&mut e).1;
    for ((n, a), (_, b)) in stored(&o).iter().zip(&stored(&out)) {
        assert_eq!(a != b, n.contains("ection0"), "{n}");
    }
}

#[test]
fn a_missing_preview_is_not_made() {
    for hwpx in [false, true] {
        for gone in [vec![0], vec![1], vec![0, 1]] {
            let o = gone.iter().fold(received(hwpx, &png_bytes(72, 102)), |b, w| put(&b, *w, None));
            let mut e = DocEngine::open(&o).unwrap();
            wipe(&mut e);
            let out = save(&mut e).1;
            for w in 0..2 {
                assert_eq!(part(&out, w).is_some(), !gone.contains(&w), "hwpx={hwpx} {gone:?} {w}");
            }
        }
    }
}

/// 갈아 쓴 것이 틀렸으면 거절한다: 지운 글이 남음, 한도를 넘음, 다른 크기나 형식의 그림, 풀리지 않는 그림, 받은 그림 그대로, 없어진 것, 다른 파일이 바뀐 것.
#[test]
fn a_spoiled_preview_is_refused() {
    for hwpx in [false, true] {
        let format = if hwpx { BaseFormat::Hwpx } else { BaseFormat::Hwp };
        let pic = png_bytes(72, 102);
        let o = received(hwpx, &pic);
        let mut e = DocEngine::open(&o).unwrap();
        wipe(&mut e);
        let out = save(&mut e).1;
        // 갈아 쓰기 앞의 병합본: 미리보기만 받은 것이다.
        let before = put(&put(&out, 0, part(&o, 0).as_deref()), 1, Some(&pic));
        let check = |after: &[u8]| verify_preview(format, &before, after, false);
        let ends = |what: &'static str| Err(VerifyFailure::Preview { what });
        assert_eq!(check(&out), Ok(()), "hwpx={hwpx}");
        assert_eq!(check(&put(&out, 0, part(&o, 0).as_deref())), ends("글"), "hwpx={hwpx}: 받은 글");
        let now = text(&out).unwrap();
        assert_eq!(check(&put_text(&out, &format!("{now}{SECRET}\r\n"))), ends("글"), "hwpx={hwpx}: 지운 글");
        assert_eq!(check(&put_text(&out, &"\r\n".repeat(512))), ends("글"), "hwpx={hwpx}: 한도");
        assert_eq!(check(&put_text(&out, "\r\n")), Ok(()), "hwpx={hwpx}: 빈 글");
        let half = &pic[..pic.len() / 2];
        for (why, p) in [("받은 그림", &pic[..]), ("다른 크기", &png_bytes(72, 103)), ("다른 형식", &gif_bytes(72, 102)), ("잘린 그림", half), ("빈 것", b"")] {
            assert_eq!(check(&put(&out, 1, Some(p))), ends("그림"), "hwpx={hwpx}: {why}");
        }
        assert_eq!(verify_preview(format, &before, &out, true), ends("그림"), "hwpx={hwpx}: 첫 쪽이 그대로인데 바꾼 그림");
        for which in 0..2 {
            assert_eq!(check(&put(&out, which, None)), ends("다른 파일"), "hwpx={hwpx}: 없어짐 {which}");
        }
        let other = if hwpx { "settings.xml" } else { "/DocOptions/_LinkDoc" };
        assert_eq!(check(&swap(&out, other, Some(b"x"))), ends("다른 파일"), "hwpx={hwpx}: 다른 파일");
    }
}

/// 글이 한도에 닿으면 1022자에서 자르고, 칸 안에서 잘렸으면 닫는다. 표의 칸과 글상자는 `<글>`이다.
#[test]
fn the_text_is_written_the_way_hancom_writes_it() {
    for hwpx in [false, true] {
        let o = received(hwpx, &png_bytes(72, 102));
        let mut e = DocEngine::open(&o).unwrap();
        wipe(&mut e);
        let end = e_len(&e, 0);
        apply(&mut e, EditCmd::DeleteRange { from: at(0, 0), to: at(0, end) });
        let table = serde_json::json!({"kind": "TableCreate", "at": at(0, 0), "rows": 2, "cols": 2});
        apply(&mut e, serde_json::from_value(table).unwrap());
        let control = e.core_for_test().document().sections[0].paragraphs[0].controls.iter().position(|c| matches!(c, Control::Table(_))).unwrap() as u32;
        let cell = |cell: u32| TextPos { cell: vec![CellStep { control, cell, para: 0 }], ..at(0, 0) };
        for (k, t) in ["가\t나", "다", "라", "마"].iter().enumerate() {
            apply(&mut e, EditCmd::InsertText { at: cell(k as u32), text: (*t).into() });
        }
        let now = text(&save(&mut e).1).unwrap();
        assert!(now.starts_with("<가 나><다>\r\n<라><마>\r\n"), "hwpx={hwpx}: {:?}", &now[..60.min(now.len())]);
        apply(&mut e, EditCmd::InsertText { at: cell(3), text: "긴".repeat(1500) });
        let now = text(&save(&mut e).1).unwrap();
        assert_eq!(now.encode_utf16().count(), 1023, "hwpx={hwpx}");
        assert!(now.ends_with("긴긴>"), "hwpx={hwpx}");
    }
}

fn e_len(e: &DocEngine, para: usize) -> u32 {
    e.core_for_test().document().sections[0].paragraphs[para].text.chars().count() as u32
}

/// 다른 형식으로 바꾼 파일과 새 문서에도 지금 글이 든다. 받은 미리보기의 옛 글과 옛 그림은 따라가지 않는다.
#[test]
fn converted_and_new_files_carry_the_text_of_now() {
    for hwpx in [false, true] {
        let pic = png_bytes(72, 102);
        let o = put_text(&received(hwpx, &pic), "옛 글\r\n");
        let to = if hwpx { DocFormat::Hwp } else { DocFormat::Hwpx };
        let made = convert_to(&o, to).unwrap().bytes;
        let now = text(&made).unwrap();
        assert!(now.starts_with(SECRET) && !now.contains("옛 글"), "{to:?}: {now:?}");
        assert!(part(&made, 1).unwrap() != pic, "{to:?}");
        let format = if hwpx { DocFormat::Hwpx } else { DocFormat::Hwp };
        let mut e = DocEngine::open(&blank_bytes(format).unwrap()).unwrap();
        typed(&mut e, 0, "첫 줄");
        assert_eq!(text(&save(&mut e).1).unwrap(), "첫 줄\r\n", "{format:?}");
    }
}

/// 달라진 첫 쪽을 그린 그림에는 지금 글이 있고 지운 글은 없다.
#[test]
fn the_first_page_is_drawn() {
    for hwpx in [false, true] {
        let o = received(hwpx, &png_bytes(724, 1024));
        let mut e = DocEngine::open(&o).unwrap();
        let ink = |b: &[u8]| {
            let p = image::load_from_memory(&part(b, 1).unwrap()).unwrap().to_luma8();
            assert_eq!(p.dimensions(), (724, 1024));
            p.pixels().filter(|p| p.0[0] < 128).count()
        };
        let drawn = |e: &mut DocEngine| {
            let snap = e.export_for_save().unwrap();
            let out = snap.merged_and_drawn().unwrap_or_else(|x| panic!("{x}"));
            snap.check(&out).unwrap_or_else(|x| panic!("{x}"));
            (ink(&out), ink(&snap.merged().unwrap()))
        };
        wipe(&mut e);
        // 한글 글꼴이 없는 기계에서는 한글이 그려지지 않는다.
        typed(&mut e, 0, &"HWPX ".repeat(12));
        let (some, none) = drawn(&mut e);
        typed(&mut e, 0, &"HWPX ".repeat(12));
        let (more, _) = drawn(&mut e);
        assert!(some > 500 && none == 0 && more > some + 200, "hwpx={hwpx}: {some} {none} {more}");
    }
}

/// 첫 쪽을 그릴 수 없으면 흰 그림을 넣고, 1·2쪽이 그대로면 받은 그림을 둔다. 그린 것이 받은 그림과 같아도(보이지 않는 것만 고침) 받은 그림을 둔다.
/// 어느 쪽도 저장을 막지 않는다.
#[test]
fn a_picture_never_holds_back_the_save() {
    for hwpx in [false, true] {
        let mut e = DocEngine::open(&received(hwpx, &png_bytes(72, 102))).unwrap();
        wipe(&mut e);
        let o = e.export_for_save().unwrap().merged_and_drawn().unwrap();
        let mut e = DocEngine::open(&o).unwrap();
        let end = last(&e);
        typed(&mut e, end, "끝");
        let page = e.render_svg(0).unwrap();
        let with = |e: &mut DocEngine, svg: String| {
            let mut snap = e.export_for_save().unwrap();
            snap.first.svg = Some(svg.into());
            part(&snap.merged_and_drawn().unwrap_or_else(|x| panic!("hwpx={hwpx}: {x}")), 1).unwrap()
        };
        assert!(with(&mut e, format!("{page}<!-- -->")) == part(&o, 1).unwrap(), "hwpx={hwpx}: 같은 그림");
        let pic = png_bytes(72, 102);
        let mut calm = DocEngine::open(&received_of(hwpx, 3, &pic)).unwrap();
        let end = last(&calm);
        typed(&mut calm, end, "끝");
        let deep = format!("<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"9\" height=\"9\">{}{}</svg>", "<g>".repeat(100_000), "</g>".repeat(100_000));
        for bad in ["", "<svg", "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"0\" height=\"0\"/>", &deep] {
            assert!(with(&mut calm, bad.to_owned()) == pic, "hwpx={hwpx}: 1·2쪽은 그대로");
            let p = image::load_from_memory(&with(&mut e, bad.to_owned())).unwrap().to_luma8();
            assert!(p.dimensions() == (72, 102) && p.pixels().all(|p| p.0[0] == 255), "hwpx={hwpx}: {}", &bad[..20.min(bad.len())]);
        }
    }
}

/// 빈 누름틀은 한/글처럼 안내문을 적는다.
#[test]
fn an_empty_slot_shows_its_guide() {
    for hwpx in [false, true] {
        let mut e = DocEngine::open(&put_text(&form_fixture(hwpx), "옛 글\r\n")).unwrap();
        typed(&mut e, 0, "새 ");
        let now = text(&save(&mut e).1).unwrap();
        assert!(now.starts_with("새 신청서\r\n<이름><이름을 적으세요>\r\n"), "hwpx={hwpx}: {now:?}");
    }
}

/// 한/글이 `□`로 보이는 반쪽 글자(짝 없는 서로게이트)가 든 hwp도 글을 비우지 않는다.
#[test]
fn half_a_letter_does_not_blank_the_text() {
    let mut e = DocEngine::open(&received(false, &png_bytes(72, 102))).unwrap();
    typed(&mut e, 1, "홀 ");
    let b = save(&mut e).1;
    let s = cfb_streams(&b).unwrap();
    let packed = compressed(&s).unwrap();
    let mut body = plain(&s, "/BodyText/Section0", packed).unwrap();
    let hole = "홀".encode_utf16().next().unwrap().to_le_bytes();
    let i = body.windows(2).position(|w| w == hole).unwrap();
    body[i..i + 2].copy_from_slice(&0xdbbf_u16.to_le_bytes());
    let o = swap(&b, "/BodyText/Section0", Some(&if packed { deflate(&body) } else { body }));
    let mut e = DocEngine::open(&o).unwrap();
    wipe(&mut e);
    let now = text(&save(&mut e).1).unwrap();
    assert!(now.contains("\r\n□ ") && !now.contains(SECRET), "{now:?}");
}
