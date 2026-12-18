//! 지난 모습 남기기 재기(M3g T3): `cargo run --release -p bitgeul-core --features testkit --example history_perf`
//!
//! testkit 문서(4쪽 hwp·hwpx)에 잡음 JPEG 그림 하나를 넣어 약 1MB·약 10MB로 키운 뒤:
//! 1. 실제 저장 길(`DocManager::save_now`)로 한 글자 고침 저장을 21번 해 저장본 바이트 B0(그림 넣은 첫 저장)~B20을 모은다.
//!    저장 한 번의 전체 시간(남기기 포함) 중앙값도 낸다.
//! 2. 새 데이터 폴더에서 B0을 받은 원본으로 보관하고 `HistoryStore::append`로 B1..B20을 차례로 남기며 잰다:
//!    처음(원본 줄 나누기 포함)과 그다음(한 글자 고친 뒤) 중앙값. 이것이 저장 하나에 남기기가 더하는 시간이다.
//! 3. 20번 남긴 뒤 `packs/` 전체 크기 ÷ 저장본 20개 합.
//!
//! 표본 문서는 쓰지 않는다. 파일은 임시 폴더에만 쓰고 끝나면 지운다.

use std::path::Path;
use std::sync::Arc;
use std::time::Instant;

use bitgeul_core::archive::{archive_id, Archive};
use bitgeul_core::config::CoreConfig;
use bitgeul_core::history::doc_guard;
use bitgeul_core::history::store::HistoryStore;
use bitgeul_core::protocol::{DocStatus, EditCmd, HistorySource, Placement, SaveState, TextPos};
use bitgeul_core::session::DocManager;
use bitgeul_core::testkit::{hwp_fixture, hwpx_fixture, jpeg_bytes};
use sha2::{Digest, Sha256};

const EDITS: usize = 20;

fn sha(b: &[u8]) -> [u8; 32] {
    Sha256::digest(b).into()
}

fn pos(para: u32, offset: u32) -> TextPos {
    TextPos { section: 0, para, offset, cell: vec![] }
}

fn median(mut v: Vec<f64>) -> f64 {
    v.sort_by(|a, b| a.total_cmp(b));
    v.get(v.len() / 2).copied().unwrap_or(0.0)
}

fn ms(t: Instant) -> f64 {
    t.elapsed().as_secs_f64() * 1000.0
}

/// 대략 `target` 바이트의 잡음 JPEG.
fn picture(target: usize) -> Vec<u8> {
    let mut side = 800f64;
    let mut bytes = jpeg_bytes(side as u32, side as u32, false, true);
    for _ in 0..2 {
        side = (side * (target as f64 / bytes.len() as f64).sqrt()).clamp(64.0, 20_000.0);
        bytes = jpeg_bytes(side as u32, side as u32, false, true);
    }
    bytes
}

/// 저장본 B0..B20과 저장 한 번의 전체 시간(ms, B1..B20).
fn produce(work: &Path, hwpx: bool, pic: Vec<u8>) -> (Vec<Vec<u8>>, Vec<f64>) {
    let data = work.join("data-a");
    std::fs::create_dir_all(&data).unwrap();
    let mut cfg = CoreConfig::new(data);
    cfg.temp_roots = Vec::new();
    let m = DocManager::with_config(Arc::new(cfg));
    let path = work.join(if hwpx { "doc.hwpx" } else { "doc.hwp" });
    std::fs::write(&path, if hwpx { hwpx_fixture(4) } else { hwp_fixture(4) }).unwrap();
    let id = m.open_path(&path).doc_id;
    let s = m.wait_settled(&id, std::time::Duration::from_secs(60)).unwrap();
    assert!(matches!(s.status, DocStatus::Ready { .. }), "{s:?}");
    let name = m.put_picture_bytes(&id, pic).unwrap().name;
    let cmd = EditCmd::InsertPicture { at: pos(0, 0), name, width: None, height: None, placement: Placement::Inline };
    m.edit(&id, vec![cmd]).unwrap();
    assert_eq!(m.save_now(&id).unwrap(), SaveState::Saved);
    let mut out = vec![std::fs::read(&path).unwrap()];
    let mut times = Vec::new();
    for i in 0..EDITS {
        m.edit(&id, vec![EditCmd::InsertText { at: pos(1, 0), text: if i % 2 == 0 { "가" } else { "나" }.into() }])
            .unwrap();
        let t = Instant::now();
        assert_eq!(m.save_now(&id).unwrap(), SaveState::Saved);
        times.push(ms(t));
        out.push(std::fs::read(&path).unwrap());
    }
    m.close(&id).unwrap();
    (out, times)
}

fn main() {
    println!("| 문서 | 저장본 크기 | 저장 한 번 전체(중앙값) | 처음 남기기 | 그다음 남기기(중앙값) | 묶음 ÷ 저장본 {EDITS}개 합 |");
    println!("|---|---|---|---|---|---|");
    for (label, target) in [("약 1MB", 1usize << 20), ("약 10MB", 10usize << 20)] {
        let pic = picture(target);
        for hwpx in [false, true] {
            let work = tempfile::tempdir().unwrap();
            let (files, save_times) = produce(work.path(), hwpx, pic.clone());

            // 새 데이터 폴더에서 남기기만 잰다.
            let data = work.path().join("data-b");
            let id = archive_id(&sha(&files[0]));
            Archive::new(data.clone()).keep_original(&id, &files[0]).unwrap();
            let store = HistoryStore::new(&data);
            let mut first = 0.0;
            let mut next = Vec::new();
            for (i, f) in files.iter().skip(1).enumerate() {
                let s = sha(f);
                let t = Instant::now();
                {
                    let _g = doc_guard(&id);
                    store.append(&id, f, &s, i as u64, &[HistorySource::Typed]).unwrap();
                }
                let took = ms(t);
                if i == 0 {
                    first = took;
                } else {
                    next.push(took);
                }
            }
            let packs: u64 = std::fs::read_dir(data.join("history").join(&id).join("packs"))
                .map(|rd| rd.filter_map(|e| e.ok()?.metadata().ok()).map(|m| m.len()).sum())
                .unwrap_or(0);
            let total: u64 = files.iter().skip(1).map(|f| f.len() as u64).sum();
            let size = files.last().map_or(0, |f| f.len());
            println!(
                "| {label} {} | {:.2}MB | {:.1}ms | {:.1}ms | {:.1}ms | {:.3} ({:.1}KB / {:.1}MB) |",
                if hwpx { "hwpx" } else { "hwp" },
                size as f64 / 1_048_576.0,
                median(save_times),
                first,
                median(next),
                packs as f64 / total as f64,
                packs as f64 / 1024.0,
                total as f64 / 1_048_576.0,
            );
        }
    }
}
