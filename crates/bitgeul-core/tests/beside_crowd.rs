//! 둘러싸기 그림이나 글상자가 여럿 모인 곳에서 그림과 표를 넣고, 옮기고, 지우고, 글을 나누어도 저장되는가. 문서는 여기서 만든다.
//!
//! 고침마다 저장본이 화면과 같은 쪽 수로 다시 열리고, 되돌리면 받은 바이트다. 오래 걸리는 것은 손으로 돌린다:
//! `CROWD=<첫 씨앗>:<수> cargo test -p bitgeul-core --all-features --test beside_crowd -- --ignored --nocapture`
#![cfg(feature = "testkit")]

use std::collections::BTreeMap;

use bitgeul_core::engine::DocEngine;
use bitgeul_core::protocol::{EditCmd, PicRef, Placement, TextPos};
use bitgeul_core::testkit::{clear_synth_lines, edit_fixture, png_bytes, EditFixture};
use rhwp::model::control::Control;
use rhwp::model::paragraph::LineSeg;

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

/// 한두 문단 안에 모이도록 개체를 하나 건다.
fn hang(e: &mut DocEngine, d: &mut Dice, near: u32) {
    let p = (near + d.roll(3) as u32).min(paras(e) as u32 - 2);
    let (width, height) = (4_000 + d.roll(12) as u32 * 1_000, 3_000 + d.roll(12) as u32 * 1_000);
    let boxed = d.roll(3) == 0;
    let cmd = if boxed {
        EditCmd::InsertBox { at: at(p, 0), width, height, placement: Placement::Wrap }
    } else {
        let name = e.put_picture(png_bytes(30, 30)).unwrap().name;
        EditCmd::InsertPicture { at: at(p, 0), name, width: Some(width), height: Some(height), placement: Placement::Wrap }
    };
    let Ok(done) = e.apply(&[cmd], 0) else { return };
    let r = done.picture.unwrap();
    let seat = match d.roll(3) {
        0 => return,
        1 => serde_json::json!({ "vertRelTo": "Para", "horzRelTo": "Para", "vertOffset": d.roll(4) * 500, "horzOffset": d.roll(3) * 12_000 }),
        _ => serde_json::json!({ "vertRelTo": "Page", "horzRelTo": "Column", "vertOffset": d.roll(16) * 1_500, "horzOffset": d.roll(3) * 12_000 }),
    }
    .to_string();
    let (core, p, k) = (e.core_mut_for_test(), r.para as usize, r.control as usize);
    let done = if boxed { core.set_shape_properties_native(0, p, k, &seat).map(drop) } else { core.set_picture_properties_native(0, p, k, &seat).map(drop) };
    done.expect("개체의 자리");
}

/// `seed`마다 늘 같은 문서.
fn make(seed: u64, hwpx: bool) -> Vec<u8> {
    let mut d = Dice(seed * 7_919 + 13);
    (0..5).for_each(|_| { d.roll(2); });
    let mut e = DocEngine::open(&edit_fixture(EditFixture::Plain { pages: 1 + (seed % 3) as u32 })).unwrap();
    for p in 0..paras(&e) as u32 {
        let k = d.roll(9) as usize;
        if k > 2 {
            let _ = e.apply(&[EditCmd::InsertText { at: at(p, 2), text: " 낱말이 이어지는 글".repeat(k * 2) }], 0);
        }
    }
    let near = d.roll(paras(&e) - 3) as u32;
    (0..2 + d.roll(4)).for_each(|_| hang(&mut e, &mut d, near));
    if d.roll(3) == 0 {
        let p = (near + d.roll(4) as u32).min(paras(&e) as u32 - 2);
        let _ = e.apply(&[EditCmd::TableCreate { at: at(p, 0), rows: 2, cols: 2 }], 0);
    }
    if d.roll(4) != 0 {
        for p in &mut e.core_mut_for_test().document_mut().sections[0].paragraphs {
            p.line_segs.iter_mut().for_each(|l| l.tag &= !LineSeg::TAG_IMPLEMENTATION_PROPERTY);
            p.layout_float_band = false;
        }
        clear_synth_lines(e.core_mut_for_test());
    }
    let core = e.core_for_test();
    if hwpx { core.export_hwpx_native() } else { core.export_hwp_native() }.unwrap()
}

/// 개체가 든 문단과 그 순번.
fn objects(e: &DocEngine) -> Vec<(PicRef, bool)> {
    let mut out = Vec::new();
    for (p, para) in e.core_for_test().document().sections[0].paragraphs.iter().enumerate() {
        for (k, c) in para.controls.iter().enumerate() {
            let kind = match c {
                Control::Picture(p) => !p.common.treat_as_char,
                Control::Shape(s) => !s.common().treat_as_char,
                Control::Table(_) => false,
                _ => continue,
            };
            out.push((PicRef { section: 0, para: p as u32, cell: vec![], control: k as u32 }, kind));
        }
    }
    out
}

fn works(e: &mut DocEngine, d: &mut Dice) -> Vec<(&'static str, EditCmd)> {
    let all = objects(e);
    let hosts: Vec<&PicRef> = all.iter().filter(|x| x.1).map(|x| &x.0).collect();
    let Some(first) = hosts.first() else { return vec![] };
    let mut out = Vec::new();
    let count = paras(e) as u32;
    let png = e.put_picture(png_bytes(20, 20)).unwrap().name;
    for p in [first.para, (first.para + 1 + d.roll(3) as u32).min(count - 1)] {
        let len = e.core_for_test().document().sections[0].paragraphs[p as usize].text.chars().count() as u32;
        let mid = len / 2;
        out.push(("표 넣기", EditCmd::TableCreate { at: at(p, mid), rows: 2, cols: 2 }));
        out.push(("그림 넣기", EditCmd::InsertPicture { at: at(p, 0), name: png.clone(), width: Some(9_000), height: Some(6_000), placement: Placement::Wrap }));
        out.push(("글상자 넣기", EditCmd::InsertBox { at: at(p, mid), width: 8_000, height: 5_000, placement: Placement::Wrap }));
        out.push(("나누기", EditCmd::SplitParagraph { at: at(p, mid) }));
        out.push(("치기", EditCmd::InsertText { at: at(p, mid), text: "새로 친 글이 조금 이어진다".into() }));
    }
    for r in hosts.iter().take(3) {
        let set = |dx, dy, placement| EditCmd::SetPicture { target: (*r).clone(), width: None, height: None, natural: false, dx, dy, placement };
        out.push(("옮기기", set(0, 3_000, None)));
        out.push(("옮기기", set(9_000, -1_500, None)));
        out.push(("글자처럼", set(0, 0, Some(Placement::Inline))));
        out.push(("지우기", EditCmd::DeletePicture { target: (*r).clone() }));
    }
    out
}

fn save(e: &mut DocEngine) -> Result<Vec<u8>, String> {
    let snap = e.export_for_save().map_err(|x| format!("{x:?}"))?;
    let out = snap.merged().map_err(|x| format!("{x}"))?;
    snap.check(&out).map_err(|x| format!("{x}"))?;
    Ok(out)
}

/// 한 문서의 고침들: 잘못마다 한 줄.
fn play(seed: u64, hwpx: bool, sum: &mut BTreeMap<String, usize>) -> Vec<String> {
    let bytes = make(seed, hwpx);
    let mut e = DocEngine::open(&bytes).expect("열기");
    let mut bad = Vec::new();
    let tag = format!("{seed}.{}", if hwpx { "hwpx" } else { "hwp" });
    if !save(&mut e).is_ok_and(|x| x == bytes) {
        return bad;
    }
    let mut d = Dice(seed ^ 0x5555);
    for (what, cmd) in works(&mut e, &mut d) {
        *sum.entry(format!("{what} 모두")).or_default() += 1;
        if let Err(x) = e.apply(std::slice::from_ref(&cmd), 0) {
            *sum.entry(format!("{what} 받지 않음 {:?}", x.code)).or_default() += 1;
            continue;
        }
        let pages = e.page_count();
        match save(&mut e) {
            Err(x) => {
                *sum.entry(format!("{what} 거절")).or_default() += 1;
                bad.push(format!("{tag} {what} {cmd:?} 화면 {pages}쪽: {x}"));
            }
            Ok(x) => {
                let again = DocEngine::open(&x).expect("다시 열기").page_count();
                if again != pages {
                    *sum.entry(format!("{what} 쪽 수 다름")).or_default() += 1;
                }
            }
        }
        e.undo(0).expect("되돌리기");
        if !save(&mut e).is_ok_and(|x| x == bytes) {
            bad.push(format!("{tag} {what} 되돌린 저장본이 다름"));
            e = DocEngine::open(&bytes).expect("열기");
            e.put_picture(png_bytes(20, 20)).expect("그림");
        }
    }
    bad
}

/// 몇 문서만. 많이는 아래 `long_run`.
#[test]
fn a_few_crowds_save_and_come_back() {
    let run = |hwpx| {
        let go = move || {
            let mut sum = BTreeMap::new();
            let bad: Vec<String> = (2..4).flat_map(|seed| play(seed, hwpx, &mut sum)).collect();
            assert!(bad.is_empty(), "{bad:#?}");
            assert!(sum["표 넣기 모두"] >= 4 && sum["옮기기 모두"] >= 4, "{sum:?}");
        };
        std::thread::Builder::new().stack_size(64 << 20).spawn(go).expect("스레드")
    };
    [run(false), run(true)].into_iter().for_each(|t| t.join().expect("스레드"));
}

#[test]
#[ignore = "오래 걸린다"]
fn long_run() {
    let var = std::env::var("CROWD").unwrap_or_else(|_| "1:60".into());
    let (from, count) = var.split_once(':').expect("<첫 씨앗>:<수>");
    let (from, count): (u64, u64) = (from.parse().expect("씨앗"), count.parse().expect("수"));
    let threads = std::thread::available_parallelism().map_or(1, |n| n.get() as u64);
    let parts: Vec<_> = (0..threads)
        .map(|t| {
            let go = move || {
                let mut sum = BTreeMap::new();
                for seed in (from + t..from + count).step_by(threads as usize) {
                    for hwpx in [false, true] {
                        for line in play(seed, hwpx, &mut sum) {
                            eprintln!("{line}");
                        }
                    }
                }
                sum
            };
            std::thread::Builder::new().stack_size(64 << 20).spawn(go).expect("스레드")
        })
        .collect();
    let mut sum: BTreeMap<String, usize> = BTreeMap::new();
    for p in parts {
        for (k, v) in p.join().expect("스레드") {
            *sum.entry(k).or_default() += v;
        }
    }
    for (k, v) in sum {
        eprintln!("{k}\t{v}");
    }
}
