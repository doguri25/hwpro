//! 그림 옆 관문(`beside_gate.rs`)에 줄 문서를 만든다. 표본이 없는 컴퓨터에서 두 판을 견줄 때 쓴다. 둘러싸기 그림이나 글상자 하나나 둘이 여러
//! 자리와 크기로 놓이고, 때로 표가 있는 1~2쪽 문서 70가지를 hwp와 hwpx로 쓴다. 셋 가운데 둘쯤은 rhwp가 잰 줄이라는 표지를 떼어 받은 문서처럼
//! 만든다. 같은 판이면 늘 같은 문서다.
//!
//! `BITGEUL_SYNTH_DIR=<폴더> cargo test -p bitgeul-core --all-features --test beside_docs -- --ignored`
#![cfg(feature = "testkit")]

use bitgeul_core::engine::DocEngine;
use bitgeul_core::protocol::{EditCmd, PicRef, Placement, TextPos};
use bitgeul_core::testkit::{clear_synth_lines, edit_fixture, png_bytes, EditFixture};
use rhwp::model::paragraph::LineSeg;

const KINDS: u64 = 70;

/// 차례가 정해진 수.
struct Dice(u64);

impl Dice {
    fn roll(&mut self, sides: u64) -> u64 {
        self.0 = self.0.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
        (self.0 >> 33) % sides
    }
}

fn at(para: u32, offset: u32) -> TextPos {
    TextPos { section: 0, para, offset, cell: vec![] }
}

fn paras(e: &DocEngine) -> u64 {
    e.core_for_test().document().sections[0].paragraphs.len() as u64
}

/// 그림이나 글상자 하나를 둘러싸기로 넣는다.
fn hang(e: &mut DocEngine, d: &mut Dice) {
    let p = d.roll(paras(e) - 2) as u32;
    let (width, height) = (4_000 + d.roll(16) as u32 * 1_000, 3_000 + d.roll(18) as u32 * 1_000);
    let boxed = d.roll(3) == 0;
    let cmd = if boxed {
        EditCmd::InsertBox { at: at(p, 0), width, height, placement: Placement::Wrap }
    } else {
        let name = e.put_picture(png_bytes(30, 30)).unwrap().name;
        EditCmd::InsertPicture { at: at(p, 0), name, width: Some(width), height: Some(height), placement: Placement::Wrap }
    };
    let Ok(done) = e.apply(&[cmd], 0) else { return };
    let target = done.picture.unwrap();
    // 문단이나 쪽에서 센 자리로 바꾸거나, 앱이 하듯 옮긴다.
    let seat = match d.roll(3) {
        0 => {
            if d.roll(2) == 0 {
                let (dx, dy) = (d.roll(12) as i32 * 1_000, d.roll(5) as i32 * 1_000);
                let _ = e.apply(&[EditCmd::SetPicture { target, width: None, height: None, natural: false, dx, dy, placement: None }], 0);
            }
            return;
        }
        1 => serde_json::json!({ "vertRelTo": "Para", "horzRelTo": "Para", "vertOffset": d.roll(4) * 500, "horzOffset": d.roll(2) * 20_000 }),
        _ => serde_json::json!({ "vertRelTo": "Page", "horzRelTo": "Column", "vertOffset": d.roll(20) * 1_500, "horzOffset": d.roll(2) * 22_000 }),
    };
    seat_at(e, &target, boxed, &seat.to_string());
}

fn seat_at(e: &mut DocEngine, r: &PicRef, boxed: bool, seat: &str) {
    let (core, p, k) = (e.core_mut_for_test(), r.para as usize, r.control as usize);
    let done = if boxed { core.set_shape_properties_native(0, p, k, seat).map(drop) } else { core.set_picture_properties_native(0, p, k, seat).map(drop) };
    done.expect("개체의 자리");
}

fn make(seed: u64) -> DocEngine {
    let mut d = Dice(seed * 7_919 + 13);
    (0..5).for_each(|_| { d.roll(2); });
    let mut e = DocEngine::open(&edit_fixture(EditFixture::Plain { pages: 1 + (seed % 2) as u32 })).unwrap();
    for p in 0..paras(&e) as u32 {
        let k = d.roll(9) as usize;
        if k > 2 {
            let _ = e.apply(&[EditCmd::InsertText { at: at(p, 2), text: " 낱말이 이어지는 글".repeat(k * 2) }], 0);
        }
    }
    (0..1 + d.roll(2)).for_each(|_| hang(&mut e, &mut d));
    if d.roll(3) == 0 {
        let p = d.roll(paras(&e) - 2) as u32;
        let _ = e.apply(&[EditCmd::TableCreate { at: at(p, 0), rows: 2, cols: 2 }], 0);
    }
    if d.roll(4) != 0 {
        for p in &mut e.core_mut_for_test().document_mut().sections[0].paragraphs {
            p.line_segs.iter_mut().for_each(|l| l.tag &= !LineSeg::TAG_IMPLEMENTATION_PROPERTY);
            p.layout_float_band = false;
        }
        clear_synth_lines(e.core_mut_for_test());
    }
    e
}

#[test]
#[ignore = "그림 옆 관문에 줄 문서 만들기: BITGEUL_SYNTH_DIR가 있을 때 --ignored로 돌린다"]
fn beside_docs() {
    let Some(dir) = std::env::var_os("BITGEUL_SYNTH_DIR").map(std::path::PathBuf::from) else { return };
    std::fs::create_dir_all(&dir).unwrap();
    for seed in 0..KINDS {
        for ext in ["hwp", "hwpx"] {
            let e = make(seed);
            let core = e.core_for_test();
            let bytes = if ext == "hwp" { core.export_hwp_native() } else { core.export_hwpx_native() }.unwrap();
            std::fs::write(dir.join(format!("{seed:03}.{ext}")), bytes).unwrap();
        }
    }
}
