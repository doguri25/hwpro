//! 줄 배치 없이 받은 문단(빛글이 스타일을 바꿔 저장한 문단이 그렇다) 위에서 문단을 나누고 합치고 지워도 뒤 문단이 벌어지거나 겹치지 않는지:
//! 화면이 저장해 다시 연 것과 같고, 되돌리면 처음과 같다.
//! `cargo test -p bitgeul-core --all-features --test below` (판 수 `BELOW_ROUNDS`)
#![cfg(feature = "testkit")]

use bitgeul_core::engine::DocEngine;
use bitgeul_core::protocol::{EditCmd, TextPos};
use bitgeul_core::testkit::{hwp_fixture, hwpx_fixture, marked, svgs};

fn at(para: u32, offset: u32) -> TextPos {
    TextPos { section: 0, para, offset, cell: vec![] }
}

fn received(hwpx: bool) -> Vec<u8> {
    let mut e = DocEngine::open(&if hwpx { hwpx_fixture(2) } else { hwp_fixture(2) }).unwrap();
    let id = e.catalog().unwrap().styles.iter().find(|s| s.name == "개요 1").unwrap().id;
    for p in [2, 3, 6] {
        e.apply(&[EditCmd::ApplyStyle { start: at(p, 0), end: at(p, 1), style: id }], marked::NOW).unwrap();
    }
    marked::save(&mut e).unwrap()
}

/// 첫 쪽의 줄마다 (y, 글).
fn rows(svg: &str) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = Vec::new();
    for part in svg.split("<text ").skip(1) {
        let y = part.split(" y=\"").nth(1).and_then(|r| r.split('"').next()).unwrap_or("").to_owned();
        let text = part.split('>').nth(1).and_then(|r| r.split('<').next()).unwrap_or("").to_owned();
        match out.last_mut() {
            Some((at, line)) if *at == y => line.push_str(&text),
            _ => out.push((y, text)),
        }
    }
    out
}

fn len(e: &DocEngine, para: u32) -> u32 {
    e.core_for_test().document().sections[0].paragraphs[para as usize].text.chars().count() as u32
}

#[test]
fn paragraphs_below_keep_their_place() {
    let rounds: u32 = std::env::var("BELOW_ROUNDS").ok().and_then(|v| v.parse().ok()).unwrap_or(12);
    for hwpx in [false, true] {
        let bytes = received(hwpx);
        for seed in 0..rounds {
            let mut mix = u64::from(seed).wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1;
            let mut next = |n: u32| {
                mix ^= mix << 13;
                mix ^= mix >> 7;
                mix ^= mix << 17;
                (mix % u64::from(n.max(1))) as u32
            };
            let mut e = DocEngine::open(&bytes).unwrap();
            let start = svgs(&mut e);
            let mut log = Vec::new();
            for _ in 0..6 {
                let para = next(8);
                let cmd = match next(8) {
                    0 | 1 => EditCmd::SplitParagraph { at: at(para, next(len(&e, para) + 1)) },
                    2 => EditCmd::JoinWithPrevious { at: at(para.max(1), 0) },
                    3 => EditCmd::InsertText { at: at(para, next(len(&e, para) + 1)), text: ["가", "나다라"][next(2) as usize].into() },
                    4 if len(&e, para) > 0 => {
                        let from = next(len(&e, para));
                        EditCmd::DeleteRange { from: at(para, from), to: at(para, from + 1) }
                    }
                    5 => EditCmd::ApplyStyle { start: at(para, 0), end: at(para, len(&e, para)), style: next(4) },
                    _ => {
                        let end = para + 1 + next(2);
                        EditCmd::DeleteRange { from: at(para, next(len(&e, para) + 1)), to: at(end, next(len(&e, end) + 1)) }
                    }
                };
                log.push(format!("{cmd:?}"));
                let mut composed = None;
                // 한글은 늘 조합을 거쳐 들어온다: 조합하는 동안에도 자리가 맞고, 끝나면 조합하지 않은 것과 같다.
                if let EditCmd::InsertText { at, text } = &cmd {
                    e.compose(at, "ㄱ").unwrap();
                    e.compose(at, text).unwrap();
                    composed = Some(svgs(&mut e));
                }
                e.apply(&[cmd], marked::NOW).unwrap_or_else(|x| panic!("hwpx {hwpx} {seed} {log:#?}: {x:?}"));
                let live = svgs(&mut e);
                for (p, (a, b)) in composed.iter().flatten().zip(&live).enumerate() {
                    assert_eq!(rows(a), rows(b), "hwpx {hwpx} {seed} 조합 중인 {p}쪽 {log:#?}");
                }
                let saved = marked::save(&mut e).unwrap_or_else(|x| panic!("hwpx {hwpx} {seed} {log:#?}: {x}"));
                let again = svgs(&mut DocEngine::open(&saved).unwrap());
                // 줄 없는 문단들의 자리는 앞뒤 줄 사이를 나누어 짐작하므로 한글 단위(1/75px) 하나쯤 다를 수 있다.
                let near = |a: &[(String, String)], b: &[(String, String)]| {
                    let y = |s: &str| s.parse::<f64>().unwrap_or(f64::NAN);
                    a.len() == b.len() && a.iter().zip(b).all(|(x, z)| x.1 == z.1 && (y(&x.0) - y(&z.0)).abs() < 0.03)
                };
                for (p, (a, b)) in live.iter().zip(&again).enumerate() {
                    let (a, b) = (rows(a), rows(b));
                    assert!(near(&a, &b), "hwpx {hwpx} {seed} {p}쪽 {log:#?}\n{a:?}\n{b:?}");
                }
                assert_eq!(live.len(), again.len(), "hwpx {hwpx} {seed} {log:#?}");
            }
            while e.undo(marked::NOW).unwrap().is_some() {}
            let back = svgs(&mut e);
            for (p, (a, b)) in back.iter().zip(&start).enumerate() {
                assert_eq!(rows(a), rows(b), "hwpx {hwpx} {seed} 되돌린 {p}쪽 {log:#?}");
            }
            assert_eq!(back, start, "hwpx {hwpx} {seed} 되돌린 화면 {log:#?}");
            assert!(marked::save(&mut e).unwrap() == bytes, "hwpx {hwpx} {seed} 되돌린 바이트 {log:#?}");
        }
    }
}

/// 줄 없이 받은 문단에 스타일을 입힌 뒤 그 위에서 문단을 나누어도 아래가 한 줄만 밀린다. 새로 잰 줄이 세로 자리 0에 남아 세 줄이 밀렸다.
#[test]
fn styling_a_bare_paragraph_keeps_the_gap_below() {
    for hwpx in [false, true] {
        let mut e = DocEngine::open(&received(hwpx)).unwrap();
        e.apply(&[EditCmd::ApplyStyle { start: at(2, 0), end: at(2, 9), style: 0 }], marked::NOW).unwrap();
        let was = rows(&svgs(&mut e)[0]);
        e.apply(&[EditCmd::SplitParagraph { at: at(1, 0) }], marked::NOW).unwrap();
        let now = rows(&svgs(&mut e)[0]);
        let y = |r: &(String, String)| r.0.parse::<f64>().unwrap();
        for (a, b) in was.iter().zip(&now).skip(1) {
            assert!(a.1 == b.1 && (y(b) - y(a) - 21.333).abs() < 0.1, "hwpx {hwpx}: {a:?} → {b:?}");
        }
    }
}
