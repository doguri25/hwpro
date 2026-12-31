//! 지운 그림의 바이트는 저장본에 남지 않는다. 아직 쓰는 그림과 받을 때부터 아무도 쓰지 않던 그림은 그대로다.
//! `cargo test -p bitgeul-core --all-features --test deleted_picture`
#![cfg(feature = "testkit")]

use std::io::{Cursor, Read, Write};

use bitgeul_core::blank::blank_bytes;
use bitgeul_core::engine::{DocEngine, SaveSnapshot};
use bitgeul_core::preserve::records::{cfb_streams, compressed, deflate, plain};
use bitgeul_core::preserve::{verify_units, VerifyFailure};
use bitgeul_core::protocol::{CellStep, DocFormat, EditCmd, PicRef, Placement, TextPos};
use bitgeul_core::testkit::{jpeg_bytes, png_bytes, svgs};
use rhwp::model::control::Control;

type Files = Vec<(String, Vec<u8>)>;

/// 제품의 저장: 병합, 단위 검사, 다시 연 검증.
fn save(e: &mut DocEngine) -> (SaveSnapshot, Vec<u8>) {
    let snap = e.export_for_save().unwrap();
    let out = snap.merged().unwrap_or_else(|x| panic!("{x}"));
    snap.check(&out).unwrap_or_else(|x| panic!("{x}"));
    (snap, out)
}

fn body(para: u32) -> TextPos {
    TextPos { section: 0, para, offset: 0, cell: vec![] }
}

fn in_cell(para: u32) -> TextPos {
    TextPos { cell: vec![CellStep { control: 0, cell: 1, para: 0 }], ..body(para) }
}

fn insert(e: &mut DocEngine, at: TextPos, bytes: Vec<u8>) {
    let name = e.put_picture(bytes).unwrap().name;
    let cmd = EditCmd::InsertPicture { at, name, width: Some(6_000), height: Some(4_000), placement: Placement::Inline };
    e.apply(&[cmd], u64::MAX / 2).unwrap();
}

/// 그림 하나의 자리.
fn picture(e: &DocEngine, at: &TextPos) -> PicRef {
    let mut p = &e.core_for_test().document().sections[0].paragraphs[at.para as usize];
    if let Some(s) = at.cell.first() {
        let Control::Table(t) = &p.controls[s.control as usize] else { panic!("표") };
        p = &t.cells[s.cell as usize].paragraphs[0];
    }
    let control = p.controls.iter().position(|c| matches!(c, Control::Picture(_))).unwrap() as u32;
    PicRef { section: 0, para: at.para, cell: at.cell.clone(), control }
}

fn delete(e: &mut DocEngine, at: &TextPos) {
    let target = picture(e, at);
    e.apply(&[EditCmd::DeletePicture { target }], u64::MAX / 2).unwrap();
}

/// 그림 넷(본문의 작은 것과 큰 것, 칸, 본문 끝)과 그 자리.
fn four(format: DocFormat) -> (Vec<u8>, [(TextPos, Vec<u8>); 4]) {
    let pics = [(body(0), png_bytes(31, 20)), (body(1), jpeg_bytes(300, 200, false, true)), (in_cell(2), png_bytes(33, 20)), (body(3), png_bytes(34, 20))];
    let mut e = DocEngine::open(&blank_bytes(format).unwrap()).unwrap();
    for _ in 0..3 {
        e.apply(&[EditCmd::SplitParagraph { at: body(0) }], 0).unwrap();
    }
    let table = serde_json::json!({"kind": "TableCreate", "at": body(2), "rows": 2, "cols": 2});
    e.apply(&[serde_json::from_value(table).unwrap()], 0).unwrap();
    for (at, bytes) in &pics {
        insert(&mut e, at.clone(), bytes.clone());
    }
    let out = save(&mut e).1;
    (out, pics)
}

/// 묶음의 그림 파일들(풀린 내용).
fn stored(b: &[u8]) -> Files {
    if b.starts_with(b"PK") {
        return entries(b).into_iter().filter(|(n, _)| n.starts_with("BinData/")).collect();
    }
    let s = cfb_streams(b).unwrap();
    let comp = compressed(&s).unwrap();
    let names = s.keys().filter(|n| n.starts_with("/BinData/")).cloned().collect::<Vec<_>>();
    names.into_iter().map(|n| (n.clone(), plain(&s, &n, comp).unwrap_or_else(|_| s[&n].clone()))).collect()
}

fn entries(b: &[u8]) -> Files {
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

/// 저장 형식 그대로의 그림 바이트(hwp의 스트림, hwpx의 압축된 파일).
fn raw(b: &[u8], name: &str) -> Vec<u8> {
    if b.starts_with(b"PK") {
        let mut z = zip::ZipArchive::new(Cursor::new(b)).unwrap();
        let i = z.index_for_name(name).unwrap();
        let mut v = Vec::new();
        z.by_index_raw(i).unwrap().read_to_end(&mut v).unwrap();
        return v;
    }
    cfb_streams(b).unwrap()[name].clone()
}

fn holds(file: &[u8], part: &[u8]) -> bool {
    file.windows(part.len()).any(|w| w == part)
}

/// 파일 하나를 갈거나(`Some`) 뺀 묶음. hwpx는 `also`로 다른 파일의 글도 고친다.
fn swapped(b: &[u8], name: &str, bytes: Option<&[u8]>, also: &dyn Fn(&str, String) -> String) -> Vec<u8> {
    if !b.starts_with(b"PK") {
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
    let files = entries(b);
    for (i, (n, was)) in files.into_iter().enumerate() {
        let opts = zip::write::SimpleFileOptions::default();
        if n == name {
            if let Some(v) = bytes {
                to.start_file(n, opts).unwrap();
                to.write_all(v).unwrap();
            }
            continue;
        }
        let new = String::from_utf8(was.clone()).map(|t| also(&n, t).into_bytes()).unwrap_or_else(|_| was.clone());
        if new == was {
            to.raw_copy_file(from.by_index_raw(i).unwrap()).unwrap();
        } else {
            to.start_file(n, opts).unwrap();
            to.write_all(&new).unwrap();
        }
    }
    to.finish().unwrap().into_inner()
}

fn untouched(_: &str, x: String) -> String {
    x
}

/// `content.hpf`에서 파일 `name`의 항목을 뺀다.
fn unlisted(name: &str, file: &str, x: String) -> String {
    if !file.ends_with("content.hpf") {
        return x;
    }
    let at = x.find(&format!("href=\"{name}\"")).unwrap();
    let (from, to) = (x[..at].rfind('<').unwrap(), at + x[at..].find('>').unwrap() + 1);
    format!("{}{}", &x[..from], &x[to..])
}

fn hpf(b: &[u8]) -> String {
    String::from_utf8(entries(b).into_iter().find(|(n, _)| n.ends_with("content.hpf")).unwrap().1).unwrap()
}

/// 그림 하나를 지우고 저장하면 파일 어디에도 그 바이트가 없다. 나머지 그림은 그대로고, 되돌리면 받은 바이트다.
#[test]
fn a_deleted_picture_leaves_no_bytes() {
    for format in [DocFormat::Hwp, DocFormat::Hwpx] {
        let (o, pics) = four(format);
        let had = stored(&o);
        assert_eq!(had.len(), 4);
        for (at, bytes) in &pics {
            let name = &had.iter().find(|(_, b)| b == bytes).unwrap().0;
            let mut e = DocEngine::open(&o).unwrap();
            delete(&mut e, at);
            let (_, out) = save(&mut e);
            assert!(!holds(&out, &raw(&o, name)) && !holds(&out, bytes), "{format:?} {at:?}: 지운 그림이 남음");
            let left = stored(&out);
            for (n, b) in had.iter().filter(|(n, _)| n != name) {
                assert!(left.iter().any(|(m, c)| m == n && c == b), "{format:?} {at:?}: 남은 그림 {n}");
            }
            if format == DocFormat::Hwpx {
                assert!(left.len() == 3 && !hpf(&out).contains(name.as_str()), "{at:?}: 파일과 목록에서 함께 빠짐");
            }
            assert_eq!(svgs(&mut DocEngine::open(&out).unwrap()), svgs(&mut e), "{format:?} {at:?}: 다시 연 화면");
            e.undo(u64::MAX / 2).unwrap().unwrap();
            assert!(save(&mut e).1 == o, "{format:?} {at:?}: 되돌린 저장본");
        }
    }
}

/// 저장하고 다시 열어 그림을 바꾸기를 되풀이해도 파일에는 지금 그림뿐이다.
#[test]
fn a_picture_replaced_again_and_again_is_stored_once() {
    for format in [DocFormat::Hwp, DocFormat::Hwpx] {
        for spot in [0, 2, 3] {
            let (mut file, pics) = four(format);
            let mut old = vec![pics[spot].1.clone()];
            for n in 0..5 {
                let mut e = DocEngine::open(&file).unwrap();
                delete(&mut e, &pics[spot].0);
                let new = png_bytes(50 + n, 20);
                insert(&mut e, pics[spot].0.clone(), new.clone());
                file = save(&mut e).1;
                let now = stored(&file);
                assert!(now.iter().any(|(_, b)| *b == new), "{format:?} {spot} {n}: 새 그림");
                assert!(!now.iter().any(|(_, b)| old.contains(b)), "{format:?} {spot} {n}: 옛 그림");
                old.push(new);
            }
            let big = stored(&file).iter().filter(|(_, b)| b.len() > 70).count();
            assert_eq!(big, 4, "{format:?} {spot}: 지금 그림 넷뿐");
        }
    }
}

/// 받을 때부터 아무도 쓰지 않던 그림은 다른 그림을 지워도 그대로다. 아직 쓰는 그림이나 그런 그림이 빠지거나 비면 단위 검사가 거절한다.
#[test]
fn only_a_deleted_picture_may_go() {
    for format in [DocFormat::Hwp, DocFormat::Hwpx] {
        let (o, pics) = four(format);
        let had = stored(&o);
        let name = |k: usize| had.iter().find(|(_, b)| *b == pics[k].1).unwrap().0.clone();
        // 칸의 그림을 지우고 저장한 것에 옛 그림을 도로 넣는다: 주인 없는 그림.
        let mut e = DocEngine::open(&o).unwrap();
        delete(&mut e, &pics[2].0);
        let saved = save(&mut e).1;
        let orphan = name(2);
        let o = match format {
            DocFormat::Hwp => swapped(&saved, &orphan, Some(&raw(&o, &orphan)), &untouched),
            _ => {
                let item = format!(r#"<opf:item id="lone" href="{orphan}" media-type="image/png" isEmbeded="1"/></opf:manifest>"#);
                let listed = swapped(&saved, "", None, &|n, x| if n.ends_with("content.hpf") { x.replace("</opf:manifest>", &item) } else { x });
                let mut z = zip::ZipWriter::new_append(Cursor::new(listed)).unwrap();
                z.start_file(orphan.as_str(), zip::write::SimpleFileOptions::default()).unwrap();
                z.write_all(&pics[2].1).unwrap();
                z.finish().unwrap().into_inner()
            }
        };
        let mut e = DocEngine::open(&o).unwrap();
        delete(&mut e, &pics[0].0);
        let (snap, out) = save(&mut e);
        assert_eq!(raw(&out, &orphan), raw(&o, &orphan), "{format:?}: 주인 없던 그림");

        let gone = name(0);
        let small = png_bytes(1, 1);
        let blank = if format == DocFormat::Hwp { raw(&out, &gone) } else { small.clone() };
        let refused = |what: &str, bad: &[u8]| {
            let got = verify_units(&snap.base, bad, &snap.r1, &snap.journal);
            assert!(matches!(got, Err(VerifyFailure::Pictures { .. })), "{format:?} {what}: {got:?}");
        };
        verify_units(&snap.base, &out, &snap.r1, &snap.journal).unwrap();
        for (what, n) in [("쓰는 그림", name(1)), ("주인 없던 그림", orphan.clone())] {
            refused(&format!("{what}이 빠짐"), &swapped(&out, &n, None, &untouched));
            refused(&format!("{what}이 빔"), &swapped(&out, &n, Some(&blank), &untouched));
            if format == DocFormat::Hwpx {
                refused(&format!("{what}이 목록에서도 빠짐"), &swapped(&out, &n, None, &|f, x| unlisted(&n, f, x)));
                refused(&format!("{what}이 목록에서만 빠짐"), &swapped(&out, "", None, &|f, x| unlisted(&n, f, x)));
            }
        }
        if format == DocFormat::Hwp {
            refused("지운 그림이 다른 것이 됨", &swapped(&out, &gone, Some(&deflate(&small)), &untouched));
            refused("지운 그림의 기록만 남음", &swapped(&out, &gone, None, &untouched));
        } else {
            let id = hpf(&snap.base.orig).split("<opf:item ").find(|t| t.contains(&gone)).unwrap().split('"').nth(1).unwrap().to_string();
            let back = format!(r#"<opf:item id="{id}" href="{gone}" media-type="image/png" isEmbeded="1"/></opf:manifest>"#);
            refused("지운 그림의 항목만 남음", &swapped(&out, "", None, &|n, x| if n.ends_with("content.hpf") { x.replace("</opf:manifest>", &back) } else { x }));
        }
    }
}

/// 받은 파일의 그림 하나를 두 곳에서 쓰면, 한 곳을 지워도 그림은 남고 두 곳을 다 지우면 빠진다.
#[test]
fn a_shared_picture_goes_with_its_last_user() {
    for format in [DocFormat::Hwp, DocFormat::Hwpx] {
        let (o, pics) = four(format);
        let had = stored(&o);
        let mut e = DocEngine::open(&o).unwrap();
        let mut doc = rhwp::DocumentCore::from_bytes(&o).unwrap();
        let find = |doc: &rhwp::DocumentCore, p: usize| doc.document().sections[0].paragraphs[p].controls.iter().find_map(|c| if let Control::Picture(p) = c { Some(p.image_attr.bin_data_id) } else { None }).unwrap();
        let id = find(&doc, 0);
        let section = &mut doc.document_mut().sections[0];
        section.raw_stream = None;
        for c in &mut section.paragraphs[3].controls {
            if let Control::Picture(p) = c {
                p.image_attr.bin_data_id = id;
            }
        }
        drop(e);
        let o = if format == DocFormat::Hwp { doc.export_hwp_native() } else { doc.export_hwpx_native() }.unwrap();
        e = DocEngine::open(&o).unwrap();
        assert_eq!(find(e.core_for_test(), 3), find(e.core_for_test(), 0), "같은 그림");
        delete(&mut e, &pics[0].0);
        let has = |b: &[u8]| stored(b).iter().any(|(_, b)| *b == pics[0].1);
        assert!(has(&save(&mut e).1), "{format:?}: 아직 쓰는 그림");
        delete(&mut e, &pics[3].0);
        assert!(!has(&save(&mut e).1), "{format:?}: 아무도 쓰지 않는 그림");
        assert_eq!(had.len(), 4);
    }
}
