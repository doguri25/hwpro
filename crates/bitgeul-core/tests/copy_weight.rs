//! 문서 사본 하나의 메모리 어림(`engine/weigh.rs`)이 잰 값과 맞는가. `cargo test -p bitgeul-core --all-features --test copy_weight`
//!
//! 이 시험 파일에만 할당한 바이트를 세는 할당기를 단다. 표본은 `BITGEUL_CORPUS_DIR`을 주고 `--ignored`로 잰다(순번과 숫자만 적는다).
#![cfg(feature = "testkit")]

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;

use bitgeul_core::engine::DocEngine;
use bitgeul_core::testkit::{cell_note_fixture, edit_fixture, object_fixture, table_fixture2, EditFixture, ObjectKind};

struct Counting;

thread_local! {
    /// 이 스레드가 할당하고 아직 놓지 않은 바이트(할당마다 16을 더한다: 할당기가 덧붙이는 것).
    static LIVE: Cell<isize> = const { Cell::new(0) };
}

fn count(n: isize) {
    let _ = LIVE.try_with(|l| l.set(l.get() + n));
}

// SAFETY: 모두 `System`에 맡기고 셈만 더한다.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        count(l.size() as isize + 16);
        unsafe { System.alloc(l) }
    }

    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        count(-(l.size() as isize) - 16);
        unsafe { System.dealloc(p, l) }
    }
}

#[global_allocator]
static ALLOC: Counting = Counting;

/// (어림, 잰 값).
fn weigh(bytes: &[u8]) -> Option<(usize, usize)> {
    let mut e = DocEngine::open(bytes).ok()?;
    let guess = e.copy_weight_for_test();
    let before = LIVE.with(Cell::get);
    e.core_mut_for_test().save_snapshot_native();
    Some((guess, (LIVE.with(Cell::get) - before).max(1) as usize))
}

#[test]
fn the_guess_covers_the_copy() {
    let docs = [
        ("글", edit_fixture(EditFixture::Plain { pages: 30 })),
        ("표", edit_fixture(EditFixture::Table)),
        ("큰 표", table_fixture2(false)),
        ("큰 표 hwpx", table_fixture2(true)),
        ("칸 각주", cell_note_fixture(false, false)),
        ("그림", object_fixture(ObjectKind::Picture)),
    ];
    let mut ok = true;
    for (name, bytes) in docs {
        let (guess, real) = weigh(&bytes).expect("열기");
        let ratio = guess as f64 / real as f64;
        println!("{name}: 어림 {guess} / 잰 값 {real} = {ratio:.2}");
        ok &= (0.9..=2.0).contains(&ratio);
    }
    assert!(ok);
}

#[test]
#[ignore = "표본 폴더가 있을 때만"]
fn corpus() {
    let Some(dir) = std::env::var_os("BITGEUL_CORPUS_DIR") else { return };
    let stride: usize = std::env::var("BITGEUL_STRIDE").ok().and_then(|v| v.parse().ok()).unwrap_or(20);
    for ext in ["hwp", "hwpx"] {
        let mut files = Vec::new();
        let mut dirs = vec![std::path::PathBuf::from(&dir)];
        while let Some(d) = dirs.pop() {
            for f in std::fs::read_dir(d).into_iter().flatten().flatten().map(|f| f.path()) {
                if f.is_dir() {
                    dirs.push(f);
                } else if f.extension().is_some_and(|e| e.eq_ignore_ascii_case(ext)) {
                    files.push(f);
                }
            }
        }
        files.sort();
        // 간격마다 하나와 가장 큰 것 넷.
        let mut picks: Vec<usize> = (0..files.len()).step_by(stride).collect();
        let mut big: Vec<usize> = (0..files.len()).collect();
        big.sort_by_key(|&i| std::cmp::Reverse(std::fs::metadata(&files[i]).map_or(0, |m| m.len())));
        picks.extend(big.into_iter().take(4));
        for i in picks {
            let bytes = std::fs::read(&files[i]).expect("읽기");
            let Some((guess, real)) = weigh(&bytes) else { continue };
            println!("WEIGH\t{ext}#{i}\t파일 {}\t어림 {guess}\t잰 값 {real}\t어림÷잰 값 {:.2}\t잰 값÷파일 {:.2}", bytes.len(), guess as f64 / real as f64, real as f64 / bytes.len() as f64);
        }
    }
}
