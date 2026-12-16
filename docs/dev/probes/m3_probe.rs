//! M3 조사 B(그림 넣기·옮기기, 찾기·바꾸기) 조사용 시험. 제품 동작을 지키는 시험이 아니라 숫자와 모습을 찍는다.
//!
//! `cargo test -p bitgeul-core --features testkit --test m3_probe -- --nocapture --test-threads=1`
//! 큰 그림 시험: `M3_BIG_JPEG=<4000x3000 JPEG 경로> cargo test --release ... -- --ignored --nocapture`
//! 표본 시험(남의 문서이므로 순번과 숫자만 찍는다): `BITGEUL_CORPUS_DIR=<폴더> ... -- --ignored --nocapture`
#![cfg(feature = "testkit")]

use std::io::{Cursor, Read, Write};
use std::time::Instant;

use bitgeul_core::engine::journal::EditJournal;
use bitgeul_core::engine::DocEngine;
use bitgeul_core::preserve::records::{cfb_streams, compressed, parse_recs, plain};
use bitgeul_core::preserve::{merge, text_walk, verify, PreserveOptions};
use bitgeul_core::testkit::{edit_fixture, edit_fixture_hwpx, EditFixture};
use rhwp::model::control::Control;
use rhwp::model::paragraph::Paragraph;
use rhwp::DocumentCore;
use sha2::{Digest, Sha256};

// ---- 시험용 그림을 코드로 만든다 ----

fn crc32(data: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFFu32;
    for &b in data {
        crc ^= u32::from(b);
        for _ in 0..8 {
            crc = if crc & 1 != 0 { (crc >> 1) ^ 0xEDB8_8320 } else { crc >> 1 };
        }
    }
    !crc
}

fn chunk(out: &mut Vec<u8>, kind: &[u8; 4], body: &[u8]) {
    out.extend_from_slice(&(body.len() as u32).to_be_bytes());
    let mut c = kind.to_vec();
    c.extend_from_slice(body);
    out.extend_from_slice(&c);
    out.extend_from_slice(&crc32(&c).to_be_bytes());
}

/// 가로 w, 세로 h 픽셀 RGB PNG. seed가 다르면 바이트가 다르다.
fn png(w: u32, h: u32, seed: u8) -> Vec<u8> {
    let mut raw = Vec::new();
    for y in 0..h {
        raw.push(0); // 필터 없음
        for x in 0..w {
            raw.push((x as u8).wrapping_mul(3).wrapping_add(seed));
            raw.push((y as u8).wrapping_mul(5));
            raw.push(((x ^ y) as u8).wrapping_add(seed.wrapping_mul(7)));
        }
    }
    let mut z = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::default());
    z.write_all(&raw).unwrap();
    let z = z.finish().unwrap();
    let mut out = vec![0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];
    let mut ihdr = Vec::new();
    ihdr.extend_from_slice(&w.to_be_bytes());
    ihdr.extend_from_slice(&h.to_be_bytes());
    ihdr.extend_from_slice(&[8, 2, 0, 0, 0]);
    chunk(&mut out, b"IHDR", &ihdr);
    chunk(&mut out, b"IDAT", &z);
    chunk(&mut out, b"IEND", &[]);
    out
}

fn sha(b: &[u8]) -> String {
    Sha256::digest(b).iter().take(4).map(|x| format!("{x:02x}")).collect()
}

/// rhwp는 재귀가 깊으므로 큰 스택 스레드에서 돌린다.
fn big<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static) -> T {
    std::thread::Builder::new().stack_size(64 << 20).spawn(f).unwrap().join().unwrap()
}

// ---- 문서 읽기 도구 ----

fn open_core(bytes: &[u8]) -> DocumentCore {
    DocumentCore::from_bytes(bytes).expect("rhwp 열기")
}

fn export(core: &DocumentCore, hwpx: bool) -> Vec<u8> {
    if hwpx { core.export_hwpx_native() } else { core.export_hwp_native() }.expect("내보내기")
}

fn walk_pics(p: &Paragraph, out: &mut Vec<(u16, bool, String)>) {
    for c in &p.controls {
        match c {
            Control::Picture(pic) => {
                out.push((pic.image_attr.bin_data_id, pic.common.treat_as_char, format!("{:?}", pic.common.text_wrap)))
            }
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

/// (그림 컨트롤 목록[bin_data_id, 글자처럼, 둘러싸기], 묶음 바이트 해시 목록)
fn pictures(core: &DocumentCore) -> (Vec<(u16, bool, String)>, Vec<String>) {
    let mut pics = Vec::new();
    for s in &core.document().sections {
        for p in &s.paragraphs {
            walk_pics(p, &mut pics);
        }
    }
    let bins = core.document().bin_data_content.iter().map(|b| sha(&b.data.load())).collect();
    (pics, bins)
}

fn para_count(core: &DocumentCore, s: usize) -> usize {
    core.get_paragraph_count_native(s).expect("문단 수")
}

fn hwpx_entries(b: &[u8]) -> Vec<(String, usize)> {
    let mut z = zip::ZipArchive::new(Cursor::new(b)).unwrap();
    (0..z.len())
        .map(|i| {
            let f = z.by_index(i).unwrap();
            (f.name().map(|n| n.into_owned()).unwrap_or_default(), f.size() as usize)
        })
        .collect()
}

fn hwpx_entry(b: &[u8], name: &str) -> Option<Vec<u8>> {
    let mut z = zip::ZipArchive::new(Cursor::new(b)).unwrap();
    let mut f = z.by_name(name).ok()?;
    let mut v = Vec::new();
    f.read_to_end(&mut v).unwrap();
    Some(v)
}

/// hwp DocInfo의 (BIN_DATA 레코드 수, ID_MAPPINGS 첫 칸(= 묶음 항목 수), 레코드 총수).
fn hwp_docinfo(b: &[u8]) -> (usize, i64, usize) {
    let s = cfb_streams(b).unwrap();
    let comp = compressed(&s).unwrap();
    let di = plain(&s, "/DocInfo", comp).unwrap();
    let recs = parse_recs(&di).unwrap();
    let bins = recs.iter().filter(|r| r.tag == 18).count();
    let idm = recs.iter().find(|r| r.tag == 17).map_or(-1, |r| {
        i64::from(u32::from_le_bytes([di[r.body], di[r.body + 1], di[r.body + 2], di[r.body + 3]]))
    });
    (bins, idm, recs.len())
}

fn hwp_bin_streams(b: &[u8]) -> Vec<String> {
    cfb_streams(b).unwrap().into_iter().filter(|(n, _)| n.starts_with("/BinData/")).map(|(n, v)| format!("{n}({})", v.len())).collect()
}

fn describe_entries(b: &[u8], hwpx: bool) -> String {
    if hwpx {
        hwpx_entries(b)
            .into_iter()
            .filter(|(n, _)| n.starts_with("BinData/") || n.ends_with("content.hpf") || n.ends_with("header.xml"))
            .map(|(n, s)| format!("{n}({s})"))
            .collect::<Vec<_>>()
            .join(" ")
    } else {
        format!("{:?} docinfo(BIN_DATA, ID_MAPPINGS[0], 레코드)={:?}", hwp_bin_streams(b), hwp_docinfo(b))
    }
}

// ---- 한 경우를 끝까지: 넣기 → (가) rhwp 자체 저장 → (나) 보존 병합 → (다) 다시 열어 해시 ----

fn run_case(label: &str, orig: &[u8], hwpx: bool, edit: impl Fn(&mut DocumentCore)) {
    println!("\n=== {label} ({}) ===", if hwpx { "hwpx" } else { "hwp" });
    let o_core = open_core(orig);
    let (o_pics, o_bins) = pictures(&o_core);
    println!("O: 그림 {} 묶음 {} | {}", o_pics.len(), o_bins.len(), describe_entries(orig, hwpx));

    let mut core = open_core(orig);
    edit(&mut core);
    let (e_pics, e_bins) = pictures(&core);
    println!("편집 뒤(메모리): 그림 {:?} 묶음 {:?}", e_pics, e_bins);

    let t = Instant::now();
    let r1 = export(&core, hwpx);
    println!("(가) R1 내보내기 {}B {}ms | {}", r1.len(), t.elapsed().as_millis(), describe_entries(&r1, hwpx));
    match std::panic::catch_unwind(|| DocumentCore::from_bytes(&r1).map(|c| (pictures(&c), c.page_count()))) {
        Ok(Ok(((p, b), pages))) => {
            println!("(가) R1 다시 열기: 그림 {:?} 묶음 {:?} 쪽 {pages} | 바이트 보존 {}", p, b, e_bins == b)
        }
        Ok(Err(e)) => println!("(가) R1 다시 열기 실패: {e}"),
        Err(_) => println!("(가) R1 다시 열기 패닉"),
    }

    // (나) 보존 병합
    let mut eng = DocEngine::open(orig).expect("엔진 열기");
    let base = eng.ensure_base_for_test().expect("기준");
    let mut j = EditJournal::new(o_core.document().sections.len());
    for s in 0..o_core.document().sections.len() {
        j.touch(s as u32, para_count(&o_core, s) as u32);
    }
    let t = Instant::now();
    let res = merge(&base, &r1, &j, &PreserveOptions::default());
    let ms = t.elapsed().as_millis();
    match res {
        Err(e) => println!("(나) 병합 거절 {ms}ms: {e:?}  /  {e}"),
        Ok((merged, report)) => {
            println!("(나) 병합 받아들임 {ms}ms: {}B 보고={report:?}", merged.len());
            println!("    병합본 구성: {}", describe_entries(&merged, hwpx));
            // (다) 다시 열어 그림 바이트
            match std::panic::catch_unwind(|| DocumentCore::from_bytes(&merged).map(|c| (pictures(&c), c.page_count(), text_walk(&c)))) {
                Ok(Ok(((p, b), pages, _))) => {
                    println!("(다) 병합본 다시 열기: 그림 {:?} 묶음 {:?} 쪽 {pages} | 바이트 같음 {}", p, b, e_bins == b)
                }
                Ok(Err(e)) => println!("(다) 병합본 다시 열기 실패: {e}"),
                Err(_) => println!("(다) 병합본 다시 열기 패닉"),
            }
            let expect = text_walk(&core);
            println!("    verify: {:?}", verify(&merged, &r1, &expect));
        }
    }
}

const W: u32 = 12000;
const H: u32 = 9000;

fn plain1(hwpx: bool) -> Vec<u8> {
    if hwpx { edit_fixture_hwpx(EditFixture::Plain { pages: 1 }) } else { edit_fixture(EditFixture::Plain { pages: 1 }) }
}

fn table1(hwpx: bool) -> Vec<u8> {
    if hwpx { edit_fixture_hwpx(EditFixture::Table) } else { edit_fixture(EditFixture::Table) }
}

fn ins(core: &mut DocumentCore, para: usize, off: usize, img: &[u8], px: (u32, u32), at: Option<(i32, i32)>) -> String {
    core.insert_picture_native(0, para, off, &[], img, W, H, px.0, px.1, "png", "시험 그림", at.map(|a| a.0), at.map(|a| a.1))
        .expect("그림 넣기")
}

#[test]
fn p3_body_floating_default() {
    big(|| {
        for hwpx in [false, true] {
            let img = png(64, 48, 1);
            run_case("본문 그림 기본(띄움, 어울림)", &plain1(hwpx), hwpx, |c| {
                let r = ins(c, 3, 2, &img, (64, 48), Some((7500, 15000)));
                println!("넣기 결과 JSON: {r}");
            });
        }
    });
}

#[test]
fn p3_body_inline_tac() {
    big(|| {
        for hwpx in [false, true] {
            let img = png(64, 48, 2);
            run_case("본문 그림 글자처럼(treatAsChar)", &plain1(hwpx), hwpx, |c| {
                let r = ins(c, 3, 2, &img, (64, 48), None);
                println!("넣기 결과 JSON: {r}");
                let r = c.set_picture_properties_native(0, 3, 0, r#"{"treatAsChar":true}"#);
                println!("treatAsChar 결과: {r:?}");
            });
        }
    });
}

#[test]
fn p3_cell_picture() {
    big(|| {
        for hwpx in [false, true] {
            let img = png(32, 32, 3);
            run_case("표 칸 안 그림", &table1(hwpx), hwpx, |c| {
                let r = c
                    .insert_picture_in_cell_native(0, 1, 0, &[(0, 1, 0)], &img, 3000, 3000, 32, 32, "png", "", None, None)
                    .expect("칸 그림");
                println!("넣기 결과 JSON: {r}");
            });
        }
    });
}

/// 같은 그림 바이트를 두 번 넣으면 묶음이 둘로 늘어나는가(rhwp는 해시로 합치지 않는다고 읽었다).
#[test]
fn p3_two_pictures_same_bytes() {
    big(|| {
        for hwpx in [false, true] {
            let img = png(16, 16, 4);
            run_case("같은 그림 두 번", &plain1(hwpx), hwpx, |c| {
                ins(c, 2, 0, &img, (16, 16), Some((1000, 1000)));
                ins(c, 5, 0, &img, (16, 16), Some((20000, 1000)));
            });
        }
    });
}

/// O에 이미 든 그림과 같은 바이트를 한 번 더 넣기(hwpx 병합은 같은 바이트의 O 항목을 찾아 잇는다고 읽었다).
#[test]
fn p3_same_bytes_as_original() {
    big(|| {
        for hwpx in [false, true] {
            let img = png(8, 8, 9);
            let base_doc = {
                let mut c = open_core(&plain1(hwpx));
                ins(&mut c, 1, 0, &img, (8, 8), Some((1000, 1000)));
                export(&c, hwpx)
            };
            run_case("O에 든 그림과 같은 바이트를 다른 문단에 한 번 더", &base_doc, hwpx, |c| {
                ins(c, 6, 0, &img, (8, 8), Some((2000, 2000)));
            });
        }
    });
}

/// 그림이 이미 든 문서에 그림을 하나 더 넣기(hwp 묶음 번호·BIN_DATA 레코드가 늘어난 위에서).
#[test]
fn p3_second_picture_on_picture_doc() {
    big(|| {
        for hwpx in [false, true] {
            let base_doc = {
                let mut c = open_core(&plain1(hwpx));
                ins(&mut c, 1, 0, &png(8, 8, 5), (8, 8), Some((1000, 1000)));
                export(&c, hwpx)
            };
            let img = png(24, 24, 6);
            run_case("그림 든 문서에 한 장 더", &base_doc, hwpx, |c| {
                ins(c, 6, 0, &img, (24, 24), Some((2000, 2000)));
            });
        }
    });
}

/// 옮기기·크기 바꾸기·지우기: 이미 그림이 든 문서(O)에서.
#[test]
fn p3_move_resize_delete() {
    big(|| {
        for hwpx in [false, true] {
            let base_doc = {
                let mut c = open_core(&plain1(hwpx));
                ins(&mut c, 2, 0, &png(8, 8, 7), (8, 8), Some((1000, 1000)));
                ins(&mut c, 6, 0, &png(8, 8, 8), (8, 8), Some((3000, 3000)));
                export(&c, hwpx)
            };
            let o = open_core(&base_doc);
            let (p, _) = pictures(&o);
            println!("\n[준비] 그림이 든 문서의 그림 {p:?}");
            run_case("크기 바꾸기+옮기기(같은 문단, 오프셋만)", &base_doc, hwpx, |c| {
                let r = c.set_picture_properties_native(0, 2, 0, r#"{"width":6000,"height":4500,"horzOffset":9000,"vertOffset":4000}"#);
                println!("속성 결과: {r:?}");
            });
            run_case("다른 문단으로 옮기기(relocate)", &base_doc, hwpx, |c| {
                let r = c.relocate_floating_picture_native(0, 2, &[], 0, 0, 4, 0, &[], 500, 600);
                println!("옮기기 결과: {r:?}");
            });
            run_case("앞 그림 지우기(뒤 그림은 그대로)", &base_doc, hwpx, |c| {
                let r = c.delete_picture_control_native(0, 2, 0);
                println!("지우기 결과: {r:?}");
            });
            run_case("뒤 그림 지우기(앞 그림은 그대로)", &base_doc, hwpx, |c| {
                let r = c.delete_picture_control_native(0, 6, 0);
                println!("지우기 결과: {r:?}");
            });
        }
    });
}

/// P2: 쪽 위 개체 찾기. 쪽 개체 목록(get_page_control_layout_native)과 누름(hit_test_native)이 그림을 주는가.
#[test]
fn p2_page_objects_and_hit() {
    big(|| {
        let mut c = open_core(&plain1(false));
        ins(&mut c, 3, 2, &png(64, 48, 1), (64, 48), Some((7500, 15000)));
        let t = Instant::now();
        let layout = c.get_page_control_layout_native(0).expect("개체 배치");
        println!("\n[P2] 쪽 0 개체 배치({}ms): {layout}", t.elapsed().as_millis());
        let v: serde_json::Value = serde_json::from_str(&layout).unwrap();
        // 그림 네모의 가운데를 눌러 본다.
        if let Some(img) = v["controls"].as_array().and_then(|a| a.iter().find(|o| o["type"] == "image")) {
            let (x, y, w, h) = (img["x"].as_f64().unwrap(), img["y"].as_f64().unwrap(), img["w"].as_f64().unwrap(), img["h"].as_f64().unwrap());
            println!("[P2] 그림 네모 x={x} y={y} w={w} h={h} (쪽 px@96dpi 여부는 아래 쪽 정보로 확인)");
            let hit = c.hit_test_native(0, x + w / 2.0, y + h / 2.0).expect("누름");
            println!("[P2] 그림 한가운데 누름 → {hit}");
            let hit2 = c.native_hit_test(0, x + w / 2.0, y + h / 2.0);
            println!("[P2] native_hit_test → {hit2:?}");
        }
        println!("[P2] 쪽 정보: {}", c.get_page_info_native(0).unwrap());
        // 글자처럼 취급 그림
        let mut c2 = open_core(&plain1(false));
        ins(&mut c2, 3, 2, &png(64, 48, 1), (64, 48), None);
        c2.set_picture_properties_native(0, 3, 0, r#"{"treatAsChar":true}"#).unwrap();
        println!("[P2] 글자처럼 그림 개체 배치: {}", c2.get_page_control_layout_native(0).unwrap());
        // 표 칸 그림
        let mut c3 = open_core(&table1(false));
        c3.insert_picture_in_cell_native(0, 1, 0, &[(0, 1, 0)], &png(32, 32, 3), 3000, 3000, 32, 32, "png", "", None, None).unwrap();
        println!("[P2] 칸 그림 개체 배치: {}", c3.get_page_control_layout_native(0).unwrap());
        println!("[P2] 개체 속성(getter): {:?}", c.get_picture_properties_native(0, 3, 0));
    });
}

/// P4(작은 그림): 쪽 SVG에 어떻게 실리는가.
#[test]
fn p4_small_svg_shape() {
    big(|| {
        let img = png(64, 48, 1);
        let mut c = open_core(&plain1(false));
        let before = c.render_page_svg_native(0).unwrap();
        ins(&mut c, 3, 2, &img, (64, 48), Some((7500, 15000)));
        let after = c.render_page_svg_native(0).unwrap();
        println!("\n[P4] 그림 없음 SVG {}B, 그림 넣은 뒤 SVG {}B, PNG {}B", before.len(), after.len(), img.len());
        let at = after.find("<image").expect("<image");
        let head: String = after[at..].chars().take(160).collect();
        println!("[P4] <image 태그 머리: {head}");
        println!("[P4] data URI 개수 {}", after.matches("data:image/").count());
    });
}

/// P4(큰 그림): 4000x3000 JPEG. M3_BIG_JPEG 경로가 있어야 한다.
#[test]
#[ignore]
fn p4_big_jpeg() {
    let Some(path) = std::env::var_os("M3_BIG_JPEG") else { return };
    let jpg = std::fs::read(&path).expect("JPEG");
    big(move || {
        println!("\n[P4] 큰 JPEG {}B", jpg.len());
        for hwpx in [false, true] {
            let orig = if hwpx { edit_fixture_hwpx(EditFixture::Plain { pages: 1 }) } else { edit_fixture(EditFixture::Plain { pages: 1 }) };
            let mut c = open_core(&orig);
            let t = Instant::now();
            let _ = c.render_page_svg_native(0).unwrap();
            let t_before = t.elapsed().as_millis();
            let t = Instant::now();
            // 약 150mm x 112.5mm (HWPUNIT 1/7200인치)
            c.insert_picture_native(0, 3, 2, &[], &jpg, 42520, 31890, 4000, 3000, "jpg", "", Some(7500), Some(15000)).expect("넣기");
            let t_ins = t.elapsed().as_millis();
            let t = Instant::now();
            let svg = c.render_page_svg_native(0).unwrap();
            let t_svg = t.elapsed().as_millis();
            if let Some(at) = svg.find("<image") {
                let tag: String = svg[at..].chars().take(110).collect();
                let uri_start = svg[at..].find("href=\"data:").map(|i| at + i + 6);
                let uri_len = uri_start.and_then(|u| svg[u..].find('"')).unwrap_or(0);
                println!("[P4]   <image 머리: {tag} | data URI 길이 {uri_len}B");
            }
            let t = Instant::now();
            let svg2 = c.render_page_svg_native(0).unwrap();
            let t_svg2 = t.elapsed().as_millis();
            let t = Instant::now();
            let r1 = export(&c, hwpx);
            let t_exp = t.elapsed().as_millis();
            let mut eng = DocEngine::open(&r1).unwrap();
            let t = Instant::now();
            let via = eng.render_svg(0);
            println!("[P4]   DocEngine::render_svg(0) → {} ({}ms)", match &via { Ok(s) => format!("성공 {}B", s.len()), Err(e) => format!("{:?}: {}", e.code, e.detail) }, t.elapsed().as_millis());
            println!(
                "[P4] {}: 그림 없는 쪽 그리기 {t_before}ms | 넣기 {t_ins}ms | 그림 쪽 SVG {}B {t_svg}ms (두 번째 {}B {t_svg2}ms) | R1 내보내기 {}B {t_exp}ms",
                if hwpx { "hwpx" } else { "hwp" },
                svg.len(),
                svg2.len(),
                r1.len()
            );
            let t = Instant::now();
            let reopened = open_core(&r1);
            let t_open = t.elapsed().as_millis();
            let (p, b) = pictures(&reopened);
            println!("[P4]   R1 다시 열기 {t_open}ms 그림 {} 묶음 {:?} (원 해시 {})", p.len(), b, sha(&jpg));
            // 다른 쪽(그림 없는 쪽)이 있는 큰 문서도 영향이 있는지는 아래 120쪽 시험에서.
        }
        // 120쪽 문서에 그림 한 장: 다른 쪽 그리기가 느려지는가
        let orig = edit_fixture(EditFixture::Plain { pages: 120 });
        let mut c = open_core(&orig);
        let t = Instant::now();
        let _ = c.render_page_svg_native(60).unwrap();
        let t_p60 = t.elapsed().as_millis();
        let t = Instant::now();
        c.insert_picture_native(0, 3, 2, &[], &jpg, 42520, 31890, 4000, 3000, "jpg", "", Some(7500), Some(15000)).expect("넣기");
        let t_ins = t.elapsed().as_millis();
        let t = Instant::now();
        let _ = c.render_page_svg_native(60).unwrap();
        let t_p60b = t.elapsed().as_millis();
        let t = Instant::now();
        let svg = c.render_page_svg_native(0).unwrap();
        println!(
            "[P4] 120쪽: 60쪽 그리기 {t_p60}ms → 큰 그림 넣은 뒤 60쪽 {t_p60b}ms, 넣기 {t_ins}ms, 그림 있는 0쪽 SVG {}B {}ms",
            svg.len(),
            t.elapsed().as_millis()
        );
    });
}

/// 되돌리기 기초: rhwp 그림 변환 보관(capture/swap)이 속성을 되돌리는가.
#[test]
fn p5_picture_transform_journal() {
    big(|| {
        let mut c = open_core(&plain1(false));
        ins(&mut c, 3, 2, &png(8, 8, 1), (8, 8), Some((1000, 1000)));
        let before = c.get_picture_properties_native(0, 3, 0).unwrap();
        let id = c.capture_picture_transform_native(r#"{"sec":0,"ppi":3,"ci":0}"#).expect("capture");
        c.set_picture_properties_native(0, 3, 0, r#"{"width":6000,"height":4500,"horzOffset":9000,"vertOffset":4000}"#).unwrap();
        let moved = c.get_picture_properties_native(0, 3, 0).unwrap();
        c.swap_picture_transform_native(id).expect("swap1");
        let undone = c.get_picture_properties_native(0, 3, 0).unwrap();
        c.swap_picture_transform_native(id).expect("swap2");
        let redone = c.get_picture_properties_native(0, 3, 0).unwrap();
        let pick = |s: &str| {
            let v: serde_json::Value = serde_json::from_str(s).unwrap();
            format!("w={} h={} horz={} vert={}", v["width"], v["height"], v["horzOffset"], v["vertOffset"])
        };
        println!("\n[P5] 처음 {} | 옮긴 뒤 {} | swap(되돌리기) {} | swap(다시 하기) {}", pick(&before), pick(&moved), pick(&undone), pick(&redone));
        // 지우기는 보관 대상이 아니다: 되살리려면?
        let del = c.delete_picture_control_native(0, 3, 0);
        println!("[P5] 그림 지우기 {del:?}; 지운 뒤 그림 {:?}", pictures(&c).0);
    });
}

// ---- 찾기 ----

fn runs(c: &DocumentCore) -> String {
    let n = c.document().sections[0].paragraphs[0].text.chars().count();
    c.get_char_shape_runs_native(0, 0, 0, n).unwrap()
}

/// F1: rhwp 찾기의 모습. 본문·표 칸·칸 안 표·여러 문단·대소문자.
#[test]
fn f1_rhwp_search_shape() {
    big(|| {
        let c = open_core(&edit_fixture(EditFixture::Table));
        for (q, cs, cells) in [("칸", true, true), ("칸", true, false), ("표", true, true), ("안칸", true, true)] {
            let r = c.search_all_text_native(q, cs, cells).unwrap();
            println!("\n[F1] search_all_text_native({q:?}, case={cs}, cells={cells}) → {r}");
        }
        let r = c.search_text_native("칸", 0, 0, 0, true, true, true).unwrap();
        println!("[F1] search_text_native(첫 칸) → {r}");
        // 영문 대소문자와 여러 문단에 걸친 찾기
        let mut d = open_core(&edit_fixture(EditFixture::Plain { pages: 1 }));
        d.insert_text_native(0, 0, 0, "Hello World ").unwrap();
        for (q, cs) in [("hello", false), ("hello", true), ("Hello", true), ("월드", false)] {
            println!("[F1] 본문 {q:?} case={cs} → {}", d.search_all_text_native(q, cs, true).unwrap());
        }
        // 문단 경계를 넘는 찾기: 앞 문단 끝 + 뒤 문단 처음
        let t0 = d.document().sections[0].paragraphs[1].text.clone();
        let t1 = d.document().sections[0].paragraphs[2].text.clone();
        let q = format!("{}{}", t0.chars().last().unwrap(), t1.chars().next().unwrap());
        println!("[F1] 문단 경계 찾기({q:?}, 앞 문단 끝+뒤 문단 처음) → {}", d.search_all_text_native(&q, true, true).unwrap());
        let q2 = format!("{t0}\n{t1}");
        println!("[F1] 줄바꿈 낀 찾기 → {}", d.search_all_text_native(&q2, true, true).unwrap());
        // 띄어쓰기 무시 옵션은 없다: "빛글시험"이 "빛글 시험"에 걸리는가
        println!("[F1] 띄어쓰기 없이 \"빛글시험\" → {}", d.search_all_text_native("빛글시험", true, true).unwrap());
    });
}

/// F4: rhwp 바꾸기가 글자 모양을 잇는 모습. 한 문단 안에 글자 모양이 둘일 때 가운데를 바꾼다.
#[test]
fn f4_replace_char_shape() {
    big(|| {
        let mut c = open_core(&edit_fixture(EditFixture::Plain { pages: 1 }));
        c.insert_text_native(0, 0, 0, "가나다라마바").unwrap();
        // 앞 3글자에 굵게, 뒤 3글자는 그대로
        let runs0 = runs(&c);
        println!("\n[F4] 처음 글자 모양 구간: {runs0}");
        let bold = c.apply_char_format_native(0, 0, 0, 3, r#"{"bold":true}"#);
        println!("[F4] 굵게 적용 {bold:?}");
        let runs1 = runs(&c);
        println!("[F4] 굵게 뒤 구간: {runs1}");
        // "다라"(2..4: 굵은 쪽 1글자 + 보통 쪽 1글자에 걸침)를 "XYZ"로 바꾼다
        let r = c.replace_text_native(0, 0, 2, 2, "XYZ").unwrap();
        println!("[F4] replace_text_native(2,2,\"XYZ\") → {r}");
        println!("[F4] 바꾼 뒤 글 {:?} 구간: {}", c.document().sections[0].paragraphs[0].text, runs(&c));
        // 우리 방식: 지우고 넣기
        let mut d = open_core(&edit_fixture(EditFixture::Plain { pages: 1 }));
        d.insert_text_native(0, 0, 0, "가나다라마바").unwrap();
        d.apply_char_format_native(0, 0, 0, 3, r#"{"bold":true}"#).unwrap();
        d.delete_text_native(0, 0, 2, 2).unwrap();
        d.insert_text_native(0, 0, 2, "XYZ").unwrap();
        println!("[F4] 지우고 넣기 → 글 {:?} 구간: {}", d.document().sections[0].paragraphs[0].text, runs(&d));
    });
}

// ---- F2·F3: 우리가 글을 훑어 찾기, 찾은 곳의 네모 ----

use bitgeul_core::protocol::{CellStep, TextPos};

/// 문서의 문단을 문서 순서로 훑는다: 최상위 문단, 그 문단의 표 칸 문단(재귀). 글상자·머리말·각주는 훑지 않는다.
fn walk_texts<'a>(core: &'a DocumentCore, f: &mut impl FnMut(&TextPos, &'a str)) {
    for (s, sec) in core.document().sections.iter().enumerate() {
        for (p, para) in sec.paragraphs.iter().enumerate() {
            let pos = TextPos { section: s as u32, para: p as u32, offset: 0, cell: Vec::new() };
            f(&pos, &para.text);
            walk_cells(para, &pos, f);
        }
    }
}

fn walk_cells<'a>(para: &'a Paragraph, top: &TextPos, f: &mut impl FnMut(&TextPos, &'a str)) {
    walk_cells_in(para, top, &top.cell, f)
}

fn walk_cells_in<'a>(para: &'a Paragraph, top: &TextPos, path: &[CellStep], f: &mut impl FnMut(&TextPos, &'a str)) {
    for (ci, c) in para.controls.iter().enumerate() {
        if let Control::Table(t) = c {
            for (cell_i, cell) in t.cells.iter().enumerate() {
                for (pi, q) in cell.paragraphs.iter().enumerate() {
                    let mut p = path.to_vec();
                    p.push(CellStep { control: ci as u32, cell: cell_i as u32, para: pi as u32 });
                    let pos = TextPos { section: top.section, para: top.para, offset: 0, cell: p.clone() };
                    f(&pos, &q.text);
                    walk_cells_in(q, top, &p, f);
                }
            }
        }
    }
}

/// 문단 글에서 query의 겹치지 않는 자리(문자 순번, 문자 길이). 대소문자 구분.
fn find_in(text: &str, q: &str, out: &mut Vec<(u32, u32)>) {
    let ql = q.chars().count() as u32;
    let mut from = 0usize;
    let mut chars_before = 0u32;
    while let Some(i) = text[from..].find(q) {
        let b = from + i;
        chars_before += text[from..b].chars().count() as u32;
        out.push((chars_before, ql));
        chars_before += ql;
        from = b + q.len();
    }
}

fn hits_of(core: &DocumentCore, q: &str) -> Vec<(TextPos, u32)> {
    let mut hits = Vec::new();
    walk_texts(core, &mut |pos, text| {
        let mut v = Vec::new();
        find_in(text, q, &mut v);
        for (off, len) in v {
            let mut p = pos.clone();
            p.offset = off;
            hits.push((p, len));
        }
    });
    hits
}

#[test]
fn f2_testkit_120() {
    big(|| {
        let bytes = edit_fixture(EditFixture::Plain { pages: 120 });
        let core = open_core(&bytes);
        let t = Instant::now();
        let mut n_para = 0usize;
        let mut n_char = 0usize;
        walk_texts(&core, &mut |_, t| {
            n_para += 1;
            n_char += t.chars().count();
        });
        println!("\n[F2] testkit 120쪽 hwp: 문단 {n_para} 글자 {n_char} 훑기만 {}us", t.elapsed().as_micros());
        for q in ["시험", "빛글 시험 60-", "없는말"] {
            let t = Instant::now();
            let h = hits_of(&core, q);
            let ours = t.elapsed().as_micros();
            let t = Instant::now();
            let r = core.search_all_text_native(q, true, true).unwrap();
            let rh = t.elapsed().as_micros();
            let nr = r.matches("\"charOffset\"").count();
            let t = Instant::now();
            let r2 = core.search_all_text_native(q, false, true).unwrap();
            let rh2 = t.elapsed().as_micros();
            println!(
                "[F2] {q:?}: 우리 훑기 {ours}us 적중 {} | rhwp search_all(대소문자 구분) {rh}us 적중 {nr} JSON {}B | 구분 안 함 {rh2}us 적중 {}",
                h.len(),
                r.len(),
                r2.matches("\"charOffset\"").count()
            );
        }
    });
}

/// F3: 찾은 곳 500개의 네모를 `DocEngine::select`로 모두 얻는 시간.
#[test]
fn f3_select_rects_500() {
    big(|| {
        for hwpx in [false, true] {
            let bytes = if hwpx { edit_fixture_hwpx(EditFixture::Plain { pages: 120 }) } else { edit_fixture(EditFixture::Plain { pages: 120 }) };
            let mut eng = DocEngine::open(&bytes).unwrap();
            let hits = hits_of(eng.core_for_test(), "시험");
            let n = hits.len().min(500);
            let mut first = 0u128;
            let t = Instant::now();
            let mut rects = 0usize;
            for (i, (p, len)) in hits.iter().take(n).enumerate() {
                let mut to = p.clone();
                to.offset += len;
                let t1 = Instant::now();
                let s = eng.select(p, &to).unwrap();
                if i == 0 {
                    first = t1.elapsed().as_micros();
                }
                rects += s.rects.len();
            }
            let total = t.elapsed().as_millis();
            // 두 번째(쪽 나무 캐시가 데워진 뒤)
            let t = Instant::now();
            for (p, len) in hits.iter().take(n) {
                let mut to = p.clone();
                to.offset += len;
                eng.select(p, &to).unwrap();
            }
            println!(
                "\n[F3] testkit 120쪽 {}: 적중 {} 중 {n}개 select: 처음 {total}ms (첫 호출 {first}us) 사각형 {rects}개 | 두 번째 {}ms",
                if hwpx { "hwpx" } else { "hwp" },
                hits.len(),
                t.elapsed().as_millis()
            );
        }
    });
}

fn corpus_files(ext: &str) -> Vec<std::path::PathBuf> {
    fn collect(dir: &std::path::Path, ext: &str, out: &mut Vec<std::path::PathBuf>) {
        let Ok(rd) = std::fs::read_dir(dir) else { return };
        for e in rd.flatten() {
            let p = e.path();
            if p.is_dir() {
                collect(&p, ext, out);
            } else if p.extension().is_some_and(|x| x.eq_ignore_ascii_case(ext)) {
                out.push(p);
            }
        }
    }
    let Some(dir) = std::env::var_os("BITGEUL_CORPUS_DIR") else { return Vec::new() };
    let mut v = Vec::new();
    collect(std::path::Path::new(&dir), ext, &mut v);
    v.sort();
    v
}

/// 표본 몇 개에서 훑기와 찾기와 사각형. `M3_PICK=hwp:636,hwpx:194`(형식:순번). 남의 문서이므로 순번과 숫자만 찍는다.
#[test]
#[ignore]
fn f2_f3_corpus() {
    let Ok(pick) = std::env::var("M3_PICK") else { return };
    for item in pick.split(',') {
        let Some((ext, seq)) = item.split_once(':') else { continue };
        let seq: usize = seq.parse().unwrap();
        let files = corpus_files(ext);
        let Some(path) = files.get(seq).cloned() else { continue };
        let ext = ext.to_string();
        let ext2 = ext.clone();
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::Builder::new()
            .stack_size(64 << 20)
            .spawn(move || {
                let bytes = std::fs::read(&path).unwrap();
                let t = Instant::now();
                let mut eng = match DocEngine::open(&bytes) {
                    Ok(e) => e,
                    Err(e) => {
                        let _ = tx.send(format!("{ext}#{seq}: 열기 실패 {:?}", e.code));
                        return;
                    }
                };
                let open_ms = t.elapsed().as_millis();
                let mut out = format!("{ext}#{seq}: {}B 쪽 {} 열기 {open_ms}ms\n", bytes.len(), eng.page_count());
                let (mut n_para, mut n_char) = (0usize, 0usize);
                let t = Instant::now();
                walk_texts(eng.core_for_test(), &mut |_, t| {
                    n_para += 1;
                    n_char += t.chars().count();
                });
                out += &format!("   훑기: 문단 {n_para} 글자 {n_char} {}us\n", t.elapsed().as_micros());
                for q in ["다", "하는", "빛글없는말"] {
                    let t = Instant::now();
                    let h = hits_of(eng.core_for_test(), q);
                    let ours = t.elapsed().as_micros();
                    let t = Instant::now();
                    let r = eng.core_for_test().search_all_text_native(q, true, true).unwrap();
                    let rh = t.elapsed().as_micros();
                    let t = Instant::now();
                    let _ = eng.core_for_test().search_all_text_native(q, false, true).unwrap();
                    let rh2 = t.elapsed().as_micros();
                    out += &format!(
                        "   {q:?}: 우리 훑기 {ours}us 적중 {} | rhwp(대소문자 구분) {rh}us 적중 {} | rhwp(구분 안 함) {rh2}us\n",
                        h.len(),
                        r.matches("\"charOffset\"").count()
                    );
                    if q == "다" {
                        let n = h.len().min(500);
                        let t = Instant::now();
                        let (mut rects, mut fail) = (0usize, 0usize);
                        let mut pages = std::collections::BTreeSet::new();
                        for (p, len) in h.iter().take(n) {
                            let mut to = p.clone();
                            to.offset += len;
                            match eng.select(p, &to) {
                                Ok(s) => {
                                    rects += s.rects.len();
                                    pages.extend(s.rects.iter().map(|r| r.page));
                                }
                                Err(_) => fail += 1,
                            }
                        }
                        let first = t.elapsed().as_millis();
                        let t = Instant::now();
                        for (p, len) in h.iter().take(n) {
                            let mut to = p.clone();
                            to.offset += len;
                            let _ = eng.select(p, &to);
                        }
                        // 첫 쪽 하나에 든 적중만(보이는 쪽만 미리 보이는 경우)
                        let first_page = pages.iter().next().copied().unwrap_or(0);
                        let t3 = Instant::now();
                        let mut on_page = 0usize;
                        for (p, len) in h.iter().take(n) {
                            let mut to = p.clone();
                            to.offset += len;
                            if let Ok(s) = eng.select(p, &to) {
                                if s.rects.iter().any(|r| r.page == first_page) {
                                    on_page += 1;
                                }
                            }
                        }
                        let _ = t3;
                        out += &format!(
                            "   select {n}개: 처음 {first}ms, 두 번째 {}ms, 사각형 {rects} 실패 {fail}, 걸친 쪽 {}개, 첫 쪽({first_page})에 든 적중 {on_page}\n",
                            t.elapsed().as_millis() / 2,
                            pages.len()
                        );
                    }
                }
                let _ = tx.send(out);
            })
            .unwrap();
        match rx.recv_timeout(std::time::Duration::from_secs(240)) {
            Ok(s) => print!("{s}"),
            Err(_) => println!("{ext2}#{seq}: 240초 안에 끝나지 않아 건너뜀"),
        }
    }
}

/// 표본 중 크기가 큰 순으로 뽑는 데 쓰는 전수 조사: 문단 수가 많은 문서를 찾는다(열기 시간 한도 20초).
#[test]
#[ignore]
fn f2_census() {
    let ext = std::env::var("M3_CENSUS").unwrap_or_else(|_| "hwpx".into());
    let min: u64 = std::env::var("M3_MIN_BYTES").ok().and_then(|v| v.parse().ok()).unwrap_or(1_000_000);
    let skip: Vec<usize> = std::env::var("M3_SKIP").unwrap_or_default().split(',').filter_map(|v| v.parse().ok()).collect();
    for (seq, path) in corpus_files(&ext).into_iter().enumerate() {
        let size = std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
        if size < min || skip.contains(&seq) {
            continue;
        }
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::Builder::new()
            .stack_size(64 << 20)
            .spawn(move || {
                let bytes = std::fs::read(&path).unwrap();
                let t = Instant::now();
                let Ok(core) = DocumentCore::from_bytes(&bytes) else {
                    let _ = tx.send("열기 실패".to_string());
                    return;
                };
                let ms = t.elapsed().as_millis();
                let (mut n, mut c) = (0usize, 0usize);
                walk_texts(&core, &mut |_, t| {
                    n += 1;
                    c += t.chars().count();
                });
                let _ = tx.send(format!("쪽 {} 문단 {n} 글자 {c} 열기 {ms}ms", core.page_count()));
            })
            .unwrap();
        match rx.recv_timeout(std::time::Duration::from_secs(30)) {
            Ok(s) => println!("{ext}#{seq} {size}B {s}"),
            Err(_) => println!("{ext}#{seq} {size}B 30초 넘음"),
        }
    }
}

/// P4: JPEG가 쪽 SVG에 어떤 모양(mime·길이)으로 실리는가. `M3_JPEGS=경로,경로,...`
#[test]
#[ignore]
fn p4_jpeg_variants() {
    let Ok(list) = std::env::var("M3_JPEGS") else { return };
    big(move || {
        for path in list.split(',') {
            let jpg = std::fs::read(path).unwrap();
            // 픽셀 크기는 JPEG SOF에서 읽는다.
            let (mut w, mut h) = (0u32, 0u32);
            let mut i = 2;
            while i + 9 < jpg.len() {
                if jpg[i] != 0xFF {
                    i += 1;
                    continue;
                }
                let m = jpg[i + 1];
                if (0xC0..=0xCF).contains(&m) && m != 0xC4 && m != 0xC8 && m != 0xCC {
                    h = u32::from(u16::from_be_bytes([jpg[i + 5], jpg[i + 6]]));
                    w = u32::from(u16::from_be_bytes([jpg[i + 7], jpg[i + 8]]));
                    break;
                }
                i += 2 + usize::from(u16::from_be_bytes([jpg[i + 2], jpg[i + 3]]));
            }
            let mut c = open_core(&plain1(false));
            c.insert_picture_native(0, 3, 2, &[], &jpg, 12000, 9000, w, h, "jpg", "", Some(7500), Some(15000)).unwrap();
            let t = Instant::now();
            let svg = c.render_page_svg_native(0).unwrap();
            let at = svg.find("href=\"data:image/").unwrap() + 6;
            let mime: String = svg[at..].chars().take_while(|c| *c != ';').collect();
            let uri_len = svg[at..].find('"').unwrap();
            println!("[P4] JPEG {}x{} {}B → {mime} data URI {uri_len}B, SVG {}B {}ms", w, h, jpg.len(), svg.len(), t.elapsed().as_millis());
        }
    });
}

/// hwpx R1에서 그림이 어떻게 적히나: content.hpf 항목과 `<hp:pic>` 머리.
#[test]
fn p3_hwpx_xml_peek() {
    big(|| {
        let o = plain1(true);
        let mut c = open_core(&o);
        ins(&mut c, 3, 2, &png(64, 48, 1), (64, 48), Some((7500, 15000)));
        let r1 = export(&c, true);
        for (label, b) in [("O", &o), ("R1", &r1)] {
            let hpf = String::from_utf8(hwpx_entry(b, "Contents/content.hpf").unwrap()).unwrap();
            let items: Vec<&str> = hpf.split("<opf:item").skip(1).map(|s| s.split("/>").next().unwrap()).collect();
            println!("\n[P3] {label} content.hpf 항목 {}개: {:?}", items.len(), items);
        }
        let sec = String::from_utf8(hwpx_entry(&r1, "Contents/section0.xml").unwrap()).unwrap();
        let at = sec.find("<hp:pic").unwrap();
        println!("[P3] R1 section0 <hp:pic 머리: {}", sec[at..].chars().take(900).collect::<String>());
        let at = sec.find("binaryItemIDRef").unwrap();
        println!("[P3] binaryItemIDRef 주변: {}", sec[at.saturating_sub(40)..at + 60].to_string());
        let hdr_o = hwpx_entry(&o, "Contents/header.xml").unwrap();
        let hdr_r = hwpx_entry(&r1, "Contents/header.xml").unwrap();
        println!("[P3] header.xml O와 R1 같은가: {}", hdr_o == hdr_r);
    });
}

/// 큰 그림(3MB)을 넣고 저장 병합: 병합 시간.
#[test]
#[ignore]
fn p3_big_jpeg_merge() {
    let Some(path) = std::env::var_os("M3_BIG_JPEG") else { return };
    let jpg = std::fs::read(path).unwrap();
    big(move || {
        for hwpx in [false, true] {
            run_case("큰 JPEG(3MB) 넣기", &plain1(hwpx), hwpx, |c| {
                c.insert_picture_native(0, 3, 2, &[], &jpg, 42520, 31890, 4000, 3000, "jpg", "", Some(7500), Some(15000)).expect("넣기");
            });
        }
    });
}

/// P3(표본): 실제 문서에 작은 PNG를 넣고 보존 병합이 받아들이는가. 남의 문서이므로 순번과 숫자만 찍는다.
/// `M3_EXT=hwp|hwpx M3_STRIDE=k M3_MAX_BYTES=n BITGEUL_CORPUS_DIR=...`
#[test]
#[ignore]
fn p3_corpus_insert() {
    let ext = std::env::var("M3_EXT").unwrap_or_else(|_| "hwp".into());
    let stride: usize = std::env::var("M3_STRIDE").ok().and_then(|v| v.parse().ok()).unwrap_or(10);
    let max_bytes: u64 = std::env::var("M3_MAX_BYTES").ok().and_then(|v| v.parse().ok()).unwrap_or(3_000_000);
    let hwpx = ext == "hwpx";
    let img = png(40, 30, 11);
    let mut tally: std::collections::BTreeMap<String, usize> = Default::default();
    for (seq, path) in corpus_files(&ext).into_iter().enumerate() {
        if seq % stride != 0 || (hwpx && seq == 791) || (!hwpx && seq == 222) {
            continue;
        }
        let size = std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
        if size > max_bytes {
            continue;
        }
        let img = img.clone();
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::Builder::new()
            .stack_size(64 << 20)
            .spawn(move || {
                let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    let bytes = std::fs::read(&path).unwrap();
                    let Ok(mut eng) = DocEngine::open(&bytes) else { return ("열기 실패".to_string(), 0usize) };
                    let Ok(base) = eng.ensure_base_for_test() else { return ("보기만(기준 없음)".to_string(), 0) };
                    let mut core = open_core(&bytes);
                    let bins_before = core.document().bin_data_content.len();
                    let pics_before = pictures(&core).0.len();
                    // 잠기지 않은 최상위 문단을 찾는다(구역 0): 글이 있는 것 먼저, 없으면 표가 없는 것, 없으면 아무거나.
                    let paras = &core.document().sections[0].paragraphs;
                    let n = paras.len().min(base.paras.first().copied().unwrap_or(0));
                    let free = |p: &usize| !base.is_locked(0, *p as u32);
                    let has_table = |p: usize| paras[p].controls.iter().any(|c| matches!(c, Control::Table(_)));
                    let Some(p) = (0..n).filter(free).find(|&p| !paras[p].text.is_empty()).or_else(|| (0..n).filter(free).find(|&p| !has_table(p))).or_else(|| (0..n).find(free)) else {
                        return ("문단이 모두 잠김".to_string(), bins_before);
                    };
                    let hwpx = eng.format() == bitgeul_core::protocol::DocFormat::Hwpx;
                    if core.insert_picture_native(0, p, 0, &[], &img, 3000, 2250, 40, 30, "png", "", Some(1000), Some(1000)).is_err() {
                        return ("rhwp 넣기 실패".to_string(), bins_before);
                    }
                    let Ok(r1) = (if hwpx { core.export_hwpx_native() } else { core.export_hwp_native() }) else {
                        return ("R1 내보내기 실패".to_string(), bins_before);
                    };
                    let mut j = EditJournal::new(eng.core_for_test().document().sections.len());
                    j.touch(0, base.paras[0] as u32);
                    match merge(&base, &r1, &j, &PreserveOptions::default()) {
                        Err(e) => (format!("병합 거절 {e:?}"), bins_before),
                        Ok((merged, _)) => {
                            let Ok(m) = std::panic::catch_unwind(|| DocumentCore::from_bytes(&merged)) else {
                                return ("병합본 열다 패닉".to_string(), bins_before);
                            };
                            let Ok(m) = m else { return ("병합본 못 엶".to_string(), bins_before) };
                            let (mp, mb) = pictures(&m);
                            let want = sha(&img);
                            let ok = mp.len() == pics_before + 1 && mb.iter().any(|h| *h == want);
                            (if ok { "병합 받아들임, 그림 확인".to_string() } else { format!("병합 받아들였으나 그림 이상(그림 {}→{})", pics_before, mp.len()) }, bins_before)
                        }
                    }
                }));
                let _ = tx.send(r.unwrap_or(("패닉".to_string(), 0)));
            })
            .unwrap();
        match rx.recv_timeout(std::time::Duration::from_secs(90)) {
            Ok((res, bins)) => {
                println!("{ext}#{seq} {size}B 묶음 {bins} → {res}");
                *tally.entry(res).or_default() += 1;
            }
            Err(_) => {
                println!("{ext}#{seq} {size}B 90초 넘음");
                *tally.entry("시간 초과".into()).or_default() += 1;
            }
        }
    }
    println!("\n[집계] {ext} 간격 {stride}, {max_bytes}B 이하: {tally:#?}");
}

// ---- F4: 여러 곳 바꾸기를 한 번에 되돌리기 ----

use bitgeul_core::protocol::EditCmd;

fn at(p: &TextPos, off: u32) -> TextPos {
    let mut q = p.clone();
    q.offset = off;
    q
}

fn texts(eng: &DocEngine) -> Vec<String> {
    text_walk(eng.core_for_test())
}

/// `apply` 한 번에 여러 곳을 바꾸면 되돌리기 한 번으로 모두 돌아오는가. 500곳 바꾸는 시간.
#[test]
fn f4_batch_replace_one_undo() {
    big(|| {
        for hwpx in [false, true] {
            let bytes = if hwpx { edit_fixture_hwpx(EditFixture::Plain { pages: 120 }) } else { edit_fixture(EditFixture::Plain { pages: 120 }) };
            let mut eng = DocEngine::open(&bytes).unwrap();
            let before = texts(&eng);
            let hits = hits_of(eng.core_for_test(), "시험");
            // 뒤에서부터(앞 자리가 밀리지 않게) 500곳: 지우고 넣기.
            let mut cmds = Vec::new();
            for (p, len) in hits.iter().take(500).rev() {
                cmds.push(EditCmd::DeleteRange { from: p.clone(), to: at(p, p.offset + len) });
                cmds.push(EditCmd::InsertText { at: p.clone(), text: "바뀐말".to_string() });
            }
            let t = Instant::now();
            let r = eng.apply(&cmds, 1000);
            let ms = t.elapsed().as_millis();
            let after = texts(&eng);
            let changed = before.iter().zip(&after).filter(|(a, b)| a != b).count();
            println!(
                "\n[F4] {} 500곳 바꾸기(명령 {}개, apply 한 번): {:?} {ms}ms, 바뀐 문단 {changed}, 지도 손댐 {}",
                if hwpx { "hwpx" } else { "hwp" },
                cmds.len(),
                r.as_ref().map(|x| x.revision).map_err(|e| format!("{:?}", e.code)),
                eng.journal().is_touched()
            );
            let t = Instant::now();
            let u = eng.undo(2000).unwrap();
            let u_ms = t.elapsed().as_millis();
            let after_undo = texts(&eng);
            println!("[F4]   되돌리기 1번: {:?} {u_ms}ms, 원래와 같은가 {}", u.is_some(), after_undo == before);
            let t = Instant::now();
            let rd = eng.redo(3000).unwrap();
            println!("[F4]   다시 하기 1번: {:?} {}ms, 바꾼 상태와 같은가 {}", rd.is_some(), t.elapsed().as_millis(), texts(&eng) == after);
            let u2 = eng.undo(4000).unwrap();
            println!("[F4]   또 되돌리기 → 원래와 같은가 {} ({:?}), 더 되돌릴 것 {:?}", texts(&eng) == before, u2.is_some(), eng.undo(5000).unwrap().is_some());
        }
    });
}

/// 잠긴 단위가 낀 여러 곳 바꾸기: 앞 곳은 되돌리고 통째로 거절하는가.
#[test]
fn f4_batch_with_locked_unit() {
    big(|| {
        use bitgeul_core::testkit::{locked_hwp_fixture, locked_hwpx_fixture};
        for (label, bytes) in [("hwp", locked_hwp_fixture()), ("hwpx", locked_hwpx_fixture())] {
            let mut eng = DocEngine::open(&bytes).unwrap();
            let before = texts(&eng);
            let hits = hits_of(eng.core_for_test(), "시험");
            let mut cmds = Vec::new();
            for (p, len) in hits.iter().rev() {
                cmds.push(EditCmd::DeleteRange { from: p.clone(), to: at(p, p.offset + len) });
                cmds.push(EditCmd::InsertText { at: p.clone(), text: "바뀐말".to_string() });
            }
            let r = eng.apply(&cmds, 1000);
            println!(
                "\n[F4] 잠긴 문단 1개가 낀 {} 바꾸기 {}곳(문단 0~9): {:?} | 문서가 그대로인가 {} | 되돌릴 것 {:?}",
                label,
                hits.len(),
                r.as_ref().map(|x| x.revision).map_err(|e| (format!("{:?}", e.code), e.detail.clone())),
                texts(&eng) == before,
                eng.undo(2000).unwrap().is_some()
            );
        }
    });
}

/// P2(표본): 쪽 개체 목록을 얻는 시간과 개체 수. `M3_PICK=hwp:529,...`. 순번과 숫자만 찍는다.
#[test]
#[ignore]
fn p2_corpus_layout() {
    let Ok(pick) = std::env::var("M3_PICK") else { return };
    for item in pick.split(',') {
        let Some((ext, seq)) = item.split_once(':') else { continue };
        let seq: usize = seq.parse().unwrap();
        let Some(path) = corpus_files(ext).get(seq).cloned() else { continue };
        let tag = format!("{ext}#{seq}");
        let out = big(move || {
            let bytes = std::fs::read(&path).unwrap();
            let core = open_core(&bytes);
            let pages = core.page_count();
            let mut s = format!("{tag}: 쪽 {pages}");
            let mut total_ms = 0u128;
            let mut kinds: std::collections::BTreeMap<String, usize> = Default::default();
            let mut worst = 0u128;
            let n = pages.min(40);
            for pg in 0..n {
                let t = Instant::now();
                let j = core.get_page_control_layout_native(pg).unwrap();
                let ms = t.elapsed().as_micros();
                total_ms += ms;
                worst = worst.max(ms);
                let v: serde_json::Value = serde_json::from_str(&j).unwrap();
                for o in v["controls"].as_array().into_iter().flatten() {
                    *kinds.entry(o["type"].as_str().unwrap_or("?").to_string()).or_default() += 1;
                }
            }
            s += &format!(" | 앞 {n}쪽 개체 목록 평균 {}us 최대 {worst}us 종류별 {kinds:?}", total_ms / u128::from(n.max(1)));
            // 한 번 더(쪽 나무가 캐시에 있을 때)
            let t = Instant::now();
            for pg in 0..n {
                let _ = core.get_page_control_layout_native(pg).unwrap();
            }
            s += &format!(" | 두 번째 평균 {}us", t.elapsed().as_micros() / u128::from(n.max(1)));
            s
        });
        println!("{out}");
    }
}

/// hwp: O에 DocInfo가 가리키지 않는 `/BinData/BIN0001.png`(남는 스트림)가 있을 때, rhwp가 같은 이름으로 새 그림을 저장하면
/// 병합이 "O에 이미 있는 스트림"으로 보고 건너뛰어 그림 바이트가 바뀌는가.
#[test]
fn p3_hwp_orphan_stream_collision() {
    big(|| {
        let o = {
            let base = plain1(false);
            let mut c = cfb::CompoundFile::open(Cursor::new(base)).unwrap();
            if !c.exists("/BinData") {
                c.create_storage("/BinData").unwrap();
            }
            c.create_stream("/BinData/BIN0001.png").unwrap().write_all(&png(8, 8, 99)).unwrap();
            c.flush().unwrap();
            c.into_inner().into_inner()
        };
        let want = png(16, 16, 5);
        println!("\n[P3] 남는 스트림 BIN0001.png 해시 {} / 새 그림 해시 {}", sha(&png(8, 8, 99)), sha(&want));
        run_case("O에 남는 BIN0001.png가 있는 hwp에 새 그림", &o, false, |c| {
            ins(c, 3, 0, &want, (16, 16), Some((1000, 1000)));
        });
    });
}

/// 넣고 바로 지우면(되돌리기와 같은 상태) 저장 병합이 원본 그대로인가: 지운 그림의 묶음을 rhwp가 저장 때 뺀다고 읽었다.
#[test]
fn p5_insert_then_delete_merge() {
    big(|| {
        for hwpx in [false, true] {
            let img = png(16, 16, 12);
            run_case("그림 넣고 지움(되돌림과 같은 상태)", &plain1(hwpx), hwpx, |c| {
                ins(c, 3, 2, &img, (16, 16), Some((1000, 1000)));
                c.delete_picture_control_native(0, 3, 0).unwrap();
            });
        }
    });
}
