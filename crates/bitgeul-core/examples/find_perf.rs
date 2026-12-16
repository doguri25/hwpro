//! 찾기·바꾸기 재기(M3b T10): `cargo run --release -p bitgeul-core --features testkit --example find_perf`
//!
//! testkit 120쪽 문서(`hwp_fixture(120)`·`hwpx_fixture(120)`, 1,200문단 "빛글 시험 {쪽}-{줄}")를 앱과 같은 큰 스택
//! 작업 스레드에서 열어(`DocEngine` 직접) 다음을 각 5번 재고 가운뎃값(ms)을 JSON 한 줄씩 낸다. 끝에 마크다운 표를 낸다.
//! - `find_ms`: `find("시험")`(1,200곳). 처음 한 번(기준 `ensure_base`·쪽 길잡이 표 만들기 포함)은 `first_find_ms`로 따로 둔다.
//! - `rects_ms`: 앞 64곳의 `find_rects`.
//! - `replace_ms`: 앞 500곳을 `ReplaceRange` 500개(문서 뒤쪽부터)로 `apply` 한 번.
//! - `undo_ms`·`redo_ms`: 그 묶음 되돌리기·다시 하기(되돌리기 한 번에 500곳이 모두 돌아온다).
//!
//! 바꾸기 → 되돌리기(잼) → 다시 하기(잼) → 되돌리기(재지 않음)를 5번 되풀이해 매번 원래 글에서 바꾼다.

use std::process::ExitCode;
use std::time::Instant;

use bitgeul_core::engine::DocEngine;
use bitgeul_core::protocol::{EditCmd, FindRange};
use bitgeul_core::session::WORKER_STACK_BYTES;
use bitgeul_core::testkit::{hwp_fixture, hwpx_fixture};
use serde_json::{json, Value};

const REPEAT: usize = 5;
const PAGES: u32 = 120;
const QUERY: &str = "시험";
const RECTS: usize = 64;
const REPLACES: usize = 500;

fn ms(t: Instant) -> f64 {
    t.elapsed().as_secs_f64() * 1000.0
}

fn r1(v: f64) -> f64 {
    (v * 10.0).round() / 10.0
}

fn median(mut v: Vec<f64>) -> f64 {
    v.sort_by(|a, b| a.total_cmp(b));
    if v.is_empty() {
        return f64::NAN;
    }
    v[v.len() / 2]
}

/// 문서 하나를 잰다. `Err`는 건너뛴 까닭.
fn measure(label: &str, bytes: &[u8]) -> Result<Value, String> {
    let t = Instant::now();
    let mut e = DocEngine::open(bytes).map_err(|e| format!("열기 {:?}", e.code))?;
    let open_ms = ms(t);
    if !e.editability().editable {
        return Err(format!("보기만 {:?}", e.editability().reason));
    }
    // now_ms를 넉넉히 벌려 되돌리기 묶음이 합쳐지지 않게 한다.
    let mut clock = 0u64;
    let mut tick = || {
        clock += 10_000;
        clock
    };

    let t = Instant::now();
    let first = e.find(QUERY).map_err(|x| format!("찾기 {:?} {}", x.code, x.detail))?;
    let first_find_ms = ms(t);
    let total = first.total;
    let open_matches = first.matches.iter().filter(|m| !m.locked).count();
    if first.matches.len() < REPLACES.max(RECTS) {
        return Err(format!("찾은 곳이 모자람({}곳)", first.matches.len()));
    }

    let (mut t_find, mut t_rects, mut t_replace, mut t_undo, mut t_redo) = (vec![], vec![], vec![], vec![], vec![]);
    for _ in 0..REPEAT {
        let t = Instant::now();
        let found = e.find(QUERY).map_err(|x| format!("찾기 {:?} {}", x.code, x.detail))?;
        t_find.push(ms(t));

        let ranges: Vec<FindRange> =
            found.matches.iter().take(RECTS).map(|m| FindRange { start: m.start.clone(), end: m.end.clone() }).collect();
        let t = Instant::now();
        let rects = e.find_rects(&ranges).map_err(|x| format!("네모 {:?} {}", x.code, x.detail))?;
        t_rects.push(ms(t));
        if rects.rects.iter().any(Vec::is_empty) {
            return Err("네모가 빈 찾은 곳이 있음".into());
        }

        // 화면과 같이 문서 뒤쪽부터(한 문단 안 앞 자리 번호가 그대로이게).
        let cmds: Vec<EditCmd> = found
            .matches
            .iter()
            .take(REPLACES)
            .rev()
            .map(|m| EditCmd::ReplaceRange {
                start: m.start.clone(),
                end: m.end.clone(),
                text: "검사".into(),
                expect: m.text.clone(),
            })
            .collect();
        let t = Instant::now();
        e.apply(&cmds, tick()).map_err(|x| format!("바꾸기 {:?} {}", x.code, x.detail))?;
        t_replace.push(ms(t));

        let t = Instant::now();
        e.undo(tick()).map_err(|x| format!("되돌리기 {:?}", x.code))?.ok_or("되돌릴 것 없음")?;
        t_undo.push(ms(t));

        let t = Instant::now();
        e.redo(tick()).map_err(|x| format!("다시 하기 {:?}", x.code))?.ok_or("다시 할 것 없음")?;
        t_redo.push(ms(t));

        // 다음 되풀이는 원래 글에서.
        e.undo(tick()).map_err(|x| format!("되돌리기 {:?}", x.code))?.ok_or("되돌릴 것 없음")?;
    }

    Ok(json!({
        "doc": label,
        "pages": e.page_count(),
        "bytes": bytes.len(),
        "open_ms": r1(open_ms),
        "total": total,
        "replaceable": open_matches,
        "first_find_ms": r1(first_find_ms),
        "find_ms": r1(median(t_find)),
        "rects_ms": r1(median(t_rects)),
        "replace_ms": r1(median(t_replace)),
        "undo_ms": r1(median(t_undo)),
        "redo_ms": r1(median(t_redo)),
    }))
}

/// `docs/dev/M3-측정.md` 표와 같은 꼴.
fn summary(rows: &[Value]) {
    println!("\n| 문서 | 찾기 1,200곳 | 네모 {RECTS}곳 | {REPLACES}곳 바꾸기(apply 1회) | 되돌리기 | 다시 하기 | 메모 |");
    println!("|---|---|---|---|---|---|---|");
    for r in rows {
        if let Some(why) = r.get("skip") {
            println!("| {} | | | | | | 건너뜀: {} |", r["doc"].as_str().unwrap_or("?"), why);
            continue;
        }
        println!(
            "| {} | {} | {} | {} | {} | {} | 첫 찾기(기준 만들기 포함) {}ms, 열기 {}ms |",
            r["doc"].as_str().unwrap_or("?"),
            r["find_ms"],
            r["rects_ms"],
            r["replace_ms"],
            r["undo_ms"],
            r["redo_ms"],
            r["first_find_ms"],
            r["open_ms"],
        );
    }
}

fn main() -> ExitCode {
    bitgeul_core::env::scrub_rhwp_env();
    let worker = std::thread::Builder::new().name("find-perf".into()).stack_size(WORKER_STACK_BYTES).spawn(|| {
        let docs = [
            (format!("testkit hwp {PAGES}쪽"), hwp_fixture(PAGES)),
            (format!("testkit hwpx {PAGES}쪽"), hwpx_fixture(PAGES)),
        ];
        let mut rows = Vec::new();
        for (label, bytes) in &docs {
            let v = measure(label, bytes).unwrap_or_else(|why| json!({ "doc": label, "skip": why }));
            println!("{v}");
            rows.push(v);
        }
        summary(&rows);
        rows.iter().all(|r| r.get("skip").is_none())
    });
    match worker.map(|h| h.join()) {
        Ok(Ok(true)) => ExitCode::SUCCESS,
        Ok(Ok(false)) => ExitCode::FAILURE,
        _ => {
            eprintln!("재기 스레드가 패닉했습니다");
            ExitCode::FAILURE
        }
    }
}
