//! hwpx 저장 넓히기: 새 그림 항목과 `content.hpf` 한 줄(M3c T5). `cargo test -p bitgeul-core --all-features --test hwpx_picture_save`
//!
//! 그림은 rhwp로 직접 넣고(엔진 그림 명령을 기다리지 않는다) 편집 지도는 `EditJournal::touch`로 만든다.
//! 병합본은 `verify`(다시 열어 글·쪽)와 `verify_units`(단위 검사)를 둘 다 통과해야 한다.
#![cfg(feature = "testkit")]

use std::io::{Cursor, Read, Write};
use std::sync::Arc;

use bitgeul_core::engine::journal::EditJournal;
use bitgeul_core::engine::DocEngine;
use bitgeul_core::preserve::{
    format_expect, merge, picture_walk, text_walk, verify, verify_units, MergeReport, PictureHash, PreserveBase, PreserveError, PreserveOptions,
};
use bitgeul_core::protocol::NotEditableReason;
use bitgeul_core::testkit::{edit_fixture, edit_fixture_hwpx, EditFixture};
use rhwp::model::control::Control;
use rhwp::model::paragraph::Paragraph;
use rhwp::DocumentCore;
use sha2::{Digest, Sha256};

// ---- 도구 ----

/// 가로 w, 세로 h 픽셀 PNG. `seed`가 다르면 바이트가 다르다.
fn png(w: u32, h: u32, seed: u8) -> Vec<u8> {
    let img = image::RgbImage::from_fn(w, h, |x, y| {
        image::Rgb([(x as u8).wrapping_mul(3).wrapping_add(seed), (y as u8).wrapping_mul(5), seed.wrapping_mul(7)])
    });
    let mut out = Cursor::new(Vec::new());
    img.write_to(&mut out, image::ImageFormat::Png).expect("PNG 만들기");
    out.into_inner()
}

fn sha(b: &[u8]) -> [u8; 32] {
    Sha256::digest(b).into()
}

fn is_hwpx(b: &[u8]) -> bool {
    b.starts_with(b"PK")
}

fn plain(hwpx: bool) -> Vec<u8> {
    let k = EditFixture::Plain { pages: 1 };
    if hwpx {
        edit_fixture_hwpx(k)
    } else {
        edit_fixture(k)
    }
}

fn table_hwpx() -> Vec<u8> {
    edit_fixture_hwpx(EditFixture::Table)
}

/// 본문 문단 `para`의 글자 `off`에 떠 있는 그림(종이 기준 오프셋)을 넣는다.
fn put(core: &mut DocumentCore, para: usize, off: usize, img: &[u8]) {
    core.insert_picture_native(0, para, off, &[], img, 12000, 9000, 40, 30, "png", "시험 그림", Some(7500), Some(15000))
        .expect("그림 넣기");
}

/// 문단 `para`의 마지막 그림 컨트롤 순번.
fn last_picture(core: &DocumentCore, para: usize) -> usize {
    core.document().sections[0].paragraphs[para]
        .controls
        .iter()
        .rposition(|c| matches!(c, Control::Picture(_)))
        .expect("그림 컨트롤")
}

fn walk_pics(p: &Paragraph, out: &mut Vec<u16>) {
    for c in &p.controls {
        match c {
            Control::Picture(pic) => out.push(pic.image_attr.bin_data_id),
            Control::Table(t) => {
                for cell in &t.cells {
                    for q in &cell.paragraphs {
                        walk_pics(q, out);
                    }
                }
            }
            _ => {}
        }
    }
}

/// 문서의 그림(본문·표 칸)마다 가리키는 바이트의 해시(글 차례).
fn picture_hashes(bytes: &[u8]) -> Vec<[u8; 32]> {
    let core = DocumentCore::from_bytes(bytes).expect("다시 열기");
    let mut ids = Vec::new();
    for s in &core.document().sections {
        for p in &s.paragraphs {
            walk_pics(p, &mut ids);
        }
    }
    let bins = &core.document().bin_data_content;
    ids.iter()
        .map(|id| {
            let i = usize::from(id.checked_sub(1).expect("묶음 번호"));
            let b = bins.get(i).or_else(|| bins.iter().find(|b| b.id == *id)).expect("묶음 바이트");
            sha(&b.data.load())
        })
        .collect()
}

/// 한 번의 저장: O를 열어 기준을 만든 뒤 `edit`로 rhwp 모형을 고치고 R1을 내보내 병합한다.
struct Saved {
    r1: Vec<u8>,
    base: Arc<PreserveBase>,
    journal: EditJournal,
    text: Vec<String>,
    pictures: Vec<PictureHash>,
    shapes: bitgeul_core::preserve::FormatExpect,
    merged: Result<(Vec<u8>, MergeReport), PreserveError>,
}

fn save(o: &[u8], edit: impl FnOnce(&mut DocumentCore)) -> Saved {
    save_r1(o, edit, |r1| r1)
}

/// `save`와 같고, 병합 전에 R1을 `tweak`으로 고친다.
fn save_r1(o: &[u8], edit: impl FnOnce(&mut DocumentCore), tweak: impl FnOnce(Vec<u8>) -> Vec<u8>) -> Saved {
    let mut e = DocEngine::open(o).expect("열기");
    if e.editability().reason == Some(NotEditableReason::HwpxNotReady) {
        e.force_editable_for_test();
    }
    let base = e.ensure_base_for_test().expect("기준");
    let core = e.core_mut_for_test();
    edit(core);
    let r1 = if is_hwpx(o) { core.export_hwpx_native() } else { core.export_hwp_native() }.expect("내보내기");
    let r1 = tweak(r1);
    let n = core.document().sections.len();
    let mut journal = EditJournal::new(n);
    for s in 0..n {
        journal.touch(s as u32, core.get_paragraph_count_native(s).expect("문단 수") as u32);
    }
    let text = text_walk(core);
    let pictures = picture_walk(core);
    let shapes = format_expect(core);
    let merged = merge(&base, &r1, &journal, &PreserveOptions::default());
    Saved { r1, base, journal, text, pictures, shapes, merged }
}

impl Saved {
    /// 병합을 받았고 `verify`·`verify_units`가 둘 다 통과한다.
    fn ok(&self) -> (&[u8], &MergeReport) {
        let (out, report) = self.merged.as_ref().expect("병합");
        verify(out, &self.r1, &self.text, &self.pictures, &self.shapes).expect("검증");
        verify_units(&self.base, out, &self.r1, &self.journal).expect("단위 검사");
        (out, report)
    }
}

/// zip 항목: (이름, 압축 방식, 압축된 그대로의 바이트, 푼 바이트).
type Entry = (String, zip::CompressionMethod, Vec<u8>, Vec<u8>);

fn entries(b: &[u8]) -> Vec<Entry> {
    let mut z = zip::ZipArchive::new(Cursor::new(b)).expect("zip");
    (0..z.len())
        .map(|i| {
            let mut raw = Vec::new();
            let (name, method) = {
                let mut f = z.by_index_raw(i).unwrap();
                f.read_to_end(&mut raw).unwrap();
                (f.name().unwrap().into_owned(), f.compression())
            };
            let mut data = Vec::new();
            z.by_index(i).unwrap().read_to_end(&mut data).unwrap();
            (name, method, raw, data)
        })
        .collect()
}

fn entry(b: &[u8], name: &str) -> Vec<u8> {
    entries(b).into_iter().find(|e| e.0 == name).unwrap_or_else(|| panic!("{name} 없음")).3
}

/// 매니페스트 `item`들의 (id, href).
fn manifest_items(b: &[u8]) -> Vec<(String, String)> {
    let hpf = String::from_utf8(entry(b, "Contents/content.hpf")).unwrap();
    let attr = |tag: &str, k: &str| {
        let pat = format!(" {k}=\"");
        tag.find(&pat).map(|p| {
            let s = &tag[p + pat.len()..];
            s[..s.find('"').unwrap()].to_string()
        })
    };
    hpf.split('<')
        .filter(|t| t.split([' ', '/', '>']).next().is_some_and(|n| n == "item" || n.ends_with(":item")))
        .filter_map(|t| Some((attr(t, "id")?, attr(t, "href")?)))
        .collect()
}

/// 새 그림 하나를 넣은 저장의 출력 zip 모양: O 항목은 순서·압축 그대로이고 구역 0·content.hpf 말고는 압축된
/// 바이트까지 같다, 새 BinData 항목 하나가 끝에 있다, content.hpf는 끼운 한 줄 밖 바이트가 O와 같다.
fn assert_one_item_added(o: &[u8], out: &[u8], img: &[u8]) {
    let (eo, ex) = (entries(o), entries(out));
    assert_eq!(ex.len(), eo.len() + 1, "항목 하나가 늘어야 한다");
    let changed = ["Contents/section0.xml", "Contents/content.hpf"];
    for (a, b) in eo.iter().zip(&ex) {
        assert_eq!((&a.0, a.1), (&b.0, b.1), "항목 이름·순서·압축 방식 = O");
        if !changed.contains(&a.0.as_str()) {
            assert_eq!(a.2, b.2, "{}: 압축된 바이트까지 같아야 한다", a.0);
        }
    }
    let new = ex.last().unwrap();
    assert!(new.0.starts_with("BinData/"), "{}", new.0);
    assert_eq!(new.3, img, "새 항목 바이트 = 넣은 그림");
    // content.hpf: O 글 + 한 줄.
    let (ho, hx) = (entry(o, "Contents/content.hpf"), entry(out, "Contents/content.hpf"));
    let p = ho.iter().zip(&hx).position(|(a, b)| a != b).expect("content.hpf가 달라야 한다");
    let added = hx.len() - ho.len();
    assert_eq!(hx[..p], ho[..p]);
    assert_eq!(hx[p + added..], ho[p..], "끼운 줄 밖은 O 그대로");
    let line = String::from_utf8(hx[p..p + added].to_vec()).unwrap();
    assert_eq!(line.matches("<").count(), 1, "한 줄(요소 하나): {line:?}");
    assert!(line.contains(&format!("href=\"{}\"", new.0)), "{line:?}");
    assert!(line.contains("media-type=\"image/png\""), "{line:?}");
}

// ---- 시험 ----

/// 모형 고치기 하나.
type Edit<'a> = Box<dyn FnOnce(&mut DocumentCore) + 'a>;

#[test]
fn new_picture_in_hwpx_saves() {
    let img = png(40, 30, 1);
    let cases: Vec<(&str, Vec<u8>, Edit<'_>)> = vec![
        ("본문 떠 있음", plain(true), Box::new(|c: &mut DocumentCore| put(c, 3, 2, &img))),
        (
            "글자처럼",
            plain(true),
            Box::new(|c: &mut DocumentCore| {
                put(c, 3, 2, &img);
                let ci = last_picture(c, 3);
                c.set_picture_properties_native(0, 3, ci, r#"{"treatAsChar":true}"#).expect("글자처럼");
            }),
        ),
        (
            "칸 안",
            table_hwpx(),
            Box::new(|c: &mut DocumentCore| {
                c.insert_picture_in_cell_native(0, 1, 0, &[(0, 1, 0)], &img, 3000, 3000, 40, 30, "png", "", None, None)
                    .expect("칸 안 그림");
            }),
        ),
    ];
    for (label, o, edit) in cases {
        let before = picture_hashes(&o);
        let s = save(&o, edit);
        let (out, report) = s.ok();
        let after = picture_hashes(out);
        assert_eq!(after.len(), before.len() + 1, "{label}: 그림 +1");
        assert!(after.contains(&sha(&img)), "{label}: 넣은 그림 바이트");
        assert_eq!(report.added_items.len(), 1, "{label}: {report:?}");
        assert!(report.dropped_streams.iter().all(|n| !n.starts_with("BinData/")), "{label}: {report:?}");
        assert_one_item_added(&o, out, &img);
        assert_eq!(after, picture_hashes(&s.r1), "{label}: 그림 차례·바이트 = R1");
    }
}

/// O 묶음의 그림 항목 `image1`(id·경로)을 `image2`로 바꾼 문서(한컴 문서처럼 rhwp와 다른 이름). rhwp는 R1에서
/// 그 그림을 다시 `image1`로, 새 그림을 `image2`로 매기므로 새 항목의 id·경로가 O 것과 겹친다.
fn rename_image1_to_image2(o: &[u8]) -> Vec<u8> {
    let mut w = zip::ZipWriter::new(Cursor::new(Vec::new()));
    for (name, method, _, data) in entries(o) {
        let (name, data) = match name.as_str() {
            "BinData/image1.png" => ("BinData/image2.png".to_string(), data),
            "Contents/content.hpf" | "Contents/section0.xml" => {
                let x = String::from_utf8(data).unwrap();
                let x = x
                    .replace(r#"id="image1""#, r#"id="image2""#)
                    .replace("BinData/image1.png", "BinData/image2.png")
                    .replace(r#"binaryItemIDRef="image1""#, r#"binaryItemIDRef="image2""#);
                (name, x.into_bytes())
            }
            _ => (name, data),
        };
        w.start_file(name, zip::write::SimpleFileOptions::default().compression_method(method)).unwrap();
        w.write_all(&data).unwrap();
    }
    w.finish().unwrap().into_inner()
}

/// O에 그림(바이트 A)이 있는 문서에 새 바이트 B를 넣는다. 새 항목 id·경로는 O 것과 겹치지 않는다.
#[test]
fn picture_in_doc_that_has_pictures() {
    let a = png(40, 30, 1);
    let mut c = DocumentCore::from_bytes(&plain(true)).unwrap();
    put(&mut c, 3, 2, &a);
    let rhwp_o = c.export_hwpx_native().unwrap();
    let renamed = rename_image1_to_image2(&rhwp_o);
    assert!(manifest_items(&renamed).iter().any(|(id, h)| id == "image2" && h == "BinData/image2.png"));
    for (label, o, want) in [("rhwp 이름", rhwp_o, None), ("겹치는 이름", renamed, Some(("bitgeul1", "BinData/bitgeul1.png")))] {
        let o_items = manifest_items(&o);
        let b = png(20, 20, 9);
        // 앞 문단에 넣는다(그림 차례가 바뀐다).
        let s = save(&o, |c| put(c, 1, 0, &b));
        let (out, report) = s.ok();
        assert_eq!(report.added_items.len(), 1, "{label}: {report:?}");
        let x_items = manifest_items(out);
        assert_eq!(x_items.len(), o_items.len() + 1, "{label}");
        assert_eq!(x_items[..o_items.len()], o_items[..], "{label}: O 항목 그대로");
        let (new_id, new_href) = x_items.last().unwrap();
        assert!(o_items.iter().all(|(id, href)| id != new_id && href != new_href), "{label}: {new_id} {new_href} / {o_items:?}");
        if let Some((id, href)) = want {
            assert_eq!((new_id.as_str(), new_href.as_str()), (id, href), "{label}");
        }
        let hs = picture_hashes(out);
        assert_eq!(hs, vec![sha(&b), sha(&a)], "{label}: 글 차례로 B, A");
        assert_eq!(hs, picture_hashes(&s.r1), "{label}");
        assert_one_item_added(&o, out, &b);
    }
}

/// 원본에 이미 든 바이트와 같은 그림(조사 P3): 새 항목 없음.
#[test]
fn same_bytes_as_original_reuses_item() {
    let a = png(40, 30, 1);
    let mut c = DocumentCore::from_bytes(&plain(true)).unwrap();
    put(&mut c, 3, 2, &a);
    let o = c.export_hwpx_native().unwrap();
    let s = save(&o, |c| put(c, 1, 0, &a));
    let (out, report) = s.ok();
    assert!(report.added_items.is_empty(), "{report:?}");
    assert_eq!(manifest_items(out), manifest_items(&o));
    assert_eq!(entry(out, "Contents/content.hpf"), entry(&o, "Contents/content.hpf"));
    assert_eq!(entries(out).len(), entries(&o).len());
    assert_eq!(picture_hashes(out), vec![sha(&a), sha(&a)]);
}

#[test]
fn two_new_pictures_same_bytes_add_one_item() {
    let img = png(40, 30, 3);
    let o = plain(true);
    let s = save(&o, |c| {
        put(c, 1, 0, &img);
        put(c, 3, 2, &img);
    });
    let (out, report) = s.ok();
    assert_eq!(report.added_items.len(), 1, "{report:?}");
    assert_one_item_added(&o, out, &img);
    assert_eq!(picture_hashes(out), vec![sha(&img), sha(&img)]);
}

/// 넣고 바로 지운 R1 → 병합본 = O 바이트(hwp·hwpx).
#[test]
fn insert_undo_save_equals_original() {
    for hwpx in [false, true] {
        let o = plain(hwpx);
        let s = save(&o, |c| {
            put(c, 3, 2, &png(40, 30, 5));
            let ci = last_picture(c, 3);
            c.delete_picture_control_native(0, 3, ci).expect("지우기");
        });
        let (out, report) = s.ok();
        assert!(out == &o[..], "hwpx {hwpx}: 병합본 = O");
        assert!(report.added_items.is_empty(), "{report:?}");
    }
}

/// 머리 정보가 달라진 R1은 그림이 있어도 `HeaderChanged`.
#[test]
fn header_change_still_refused() {
    let s = save_r1(
        &plain(true),
        |c| put(c, 3, 2, &png(40, 30, 1)),
        |r1| {
            let mut w = zip::ZipWriter::new(Cursor::new(Vec::new()));
            for (name, method, _, mut data) in entries(&r1) {
                if name == "Contents/header.xml" {
                    data.extend_from_slice(b"<!-- x -->");
                }
                w.start_file(name, zip::write::SimpleFileOptions::default().compression_method(method)).unwrap();
                w.write_all(&data).unwrap();
            }
            w.finish().unwrap().into_inner()
        },
    );
    assert_eq!(s.merged.unwrap_err(), PreserveError::HeaderChanged);
}

/// 회귀: hwp는 지금처럼 받는다.
#[test]
fn hwp_insert_still_saves() {
    let img = png(40, 30, 1);
    let o = plain(false);
    let s = save(&o, |c| put(c, 3, 2, &img));
    let (out, report) = s.ok();
    assert_eq!(picture_hashes(out), vec![sha(&img)]);
    assert_eq!(report.added_items.len(), 1, "hwp도 더한 묶음 스트림을 적는다: {report:?}");
    assert!(report.added_items[0].starts_with("/BinData/"), "{report:?}");
}
