//! 찾기·바꾸기 재기(M3b T10): `cargo run --release -p bitgeul-core --features testkit --example find_perf`
//!
//! testkit 120쪽 문서(`hwp_fixture(120)`·`hwpx_fixture(120)`, 1,200문단 "빛글 시험 {쪽}-{줄}")를 앱과 같은 큰 스택
//! 작업 스레드에서 열어(`DocEngine` 직접) 다음을 각 5번 재고 가운뎃값(ms)을 JSON 한 줄씩 낸다. 끝에 마크다운 표를 낸다.
//! - `find_ms`: `find("시험")`(1,200곳). 처음 한 번(기준 `ensure_base`·쪽 길잡이 표 만들기 포함)은 `first_find_ms`로 따로 둔다.
//! - `rects_ms`: 앞 64곳의 `find_rects`.
//! - `replace_ms`: 앞 500곳을 `ReplaceRange` 500개(문서 뒤쪽부터)로 `apply` 한 번.
//! - `undo_ms`·`redo_ms`: 그 묶음 되돌리기·다시 하기(되돌리기 한 번에 500곳이 모두 돌아온다).
//!
//! 이어서 머리말·각주가 많은 40쪽 문서(`many_zones`: 구역 열 개의 머리말과 꼬리말, 각주 120개)에서 그 140곳과 본문 60곳을 같은 식으로
//! 잰다. 네모는 앞 64곳을 앞 네 쪽을 보고 있는 것으로 하고 묻는다.
//!
//! 끝으로 한 문단에 열일곱 곳씩 든 120쪽 문서(`dense`)의 20,400곳을 화면처럼 나머지를 이어 받아 한 번에 바꾼다. 이때 `find_ms`는 모두 이어 받는
//! 시간이다.
//!
//! 바꾸기 → 되돌리기(잼) → 다시 하기(잼) → 되돌리기(재지 않음)를 5번 되풀이해 매번 원래 글에서 바꾼다.

use std::process::ExitCode;
use std::time::Instant;

use bitgeul_core::engine::DocEngine;
use bitgeul_core::protocol::{EditCmd, FindMatch, FindOptions, FindRange, FindResult};
use bitgeul_core::session::WORKER_STACK_BYTES;
use bitgeul_core::testkit::{hwp_fixture, hwpx_fixture, put_margin, put_note, wide_fixture};
use serde_json::{json, Value};

const REPEAT: usize = 5;
const PAGES: u32 = 120;
const QUERY: &str = "시험";
const RECTS: usize = 64;
const REPLACES: usize = 500;
const ZONED: usize = 200;
const DENSE: usize = 20_400;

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

/// 머리말·각주가 많은 40쪽 문서.
fn many_zones(hwpx: bool) -> Vec<u8> {
    wide_fixture(hwpx, 40, |d| {
        (5..123).for_each(|para| put_note(d, para, "시험 각주"));
        for s in 0..9 {
            d.split_section_native(s, 40, 0).expect("구역 나누기");
            [true, false].into_iter().for_each(|header| put_margin(d, s + 1, header, 0, "시험 여백"));
        }
    })
}

/// 문단마다 열일곱 곳이 든 120쪽 문서.
fn dense(hwpx: bool) -> Vec<u8> {
    wide_fixture(hwpx, PAGES, |d| {
        for para in 0..1200 {
            d.insert_text_native(0, para, 0, &"시험 글 ".repeat(16)).expect("글 넣기");
        }
    })
}

/// 찾은 것 모두(한 번에 다 오지 않으면 이어 받는다).
fn all(e: &mut DocEngine, n: usize) -> Result<FindResult, String> {
    let err = |x: bitgeul_core::engine::EngineError| format!("찾기 {:?} {}", x.code, x.detail);
    let mut found = e.find(QUERY).map_err(err)?;
    while found.matches.len() < n && (found.matches.len() as u32) < found.total {
        let next = e.find_with(QUERY, &FindOptions::default(), found.matches.len() as u32).map_err(err)?;
        found.matches.extend(next.matches);
    }
    Ok(found)
}

/// 바꿀 곳: 본문 밖의 것 모두와 앞의 본문을 `n`곳까지(문서 차례 그대로).
fn picked(found: &[FindMatch], n: usize) -> Vec<&FindMatch> {
    let mut body = n.saturating_sub(found.iter().filter(|m| m.zone.is_some() && !m.locked).count());
    let mut take = |m: &&FindMatch| {
        let more = m.zone.is_some() || body > 0;
        body -= usize::from(more && m.zone.is_none());
        more
    };
    found.iter().filter(|m| !m.locked).filter(|m| take(m)).take(n).collect()
}

/// 문서 하나에서 `replaces`곳을 바꾸며 잰다. `Err`는 건너뛴 까닭.
fn measure(label: &str, bytes: &[u8], replaces: usize) -> Result<Value, String> {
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
    let first = all(&mut e, replaces)?;
    let first_find_ms = ms(t);
    let total = first.total;
    let open_matches = first.matches.iter().filter(|m| !m.locked).count();
    if first.matches.len() < replaces.max(RECTS) {
        return Err(format!("찾은 곳이 모자람({}곳)", first.matches.len()));
    }

    let (mut t_find, mut t_rects, mut t_replace, mut t_undo, mut t_redo) = (vec![], vec![], vec![], vec![], vec![]);
    for _ in 0..REPEAT {
        let t = Instant::now();
        let found = all(&mut e, replaces)?;
        t_find.push(ms(t));

        let ranges: Vec<FindRange> =
            found.matches.iter().take(RECTS).map(|m| FindRange { start: m.start.clone(), end: m.end.clone() }).collect();
        let t = Instant::now();
        let rects = e.find_rects_on(&ranges, Some((0, 3))).map_err(|x| format!("네모 {:?} {}", x.code, x.detail))?;
        t_rects.push(ms(t));
        if rects.rects.iter().any(Vec::is_empty) {
            return Err("네모가 빈 찾은 곳이 있음".into());
        }

        // 화면과 같이 문서 뒤쪽부터(한 문단 안 앞 자리 번호가 그대로이게).
        let cmds: Vec<EditCmd> = picked(&found.matches, replaces)
            .into_iter()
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
        "replaced": replaces,
        "outside_body": first.matches.iter().filter(|m| m.zone.is_some()).count(),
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
    println!("\n| 문서 | 찾기 | 네모 {RECTS}곳 | 바꾸기(apply 1회) | 되돌리기 | 다시 하기 | 메모 |");
    println!("|---|---|---|---|---|---|---|");
    for r in rows {
        if let Some(why) = r.get("skip") {
            println!("| {} | | | | | | 건너뜀: {} |", r["doc"].as_str().unwrap_or("?"), why);
            continue;
        }
        println!(
            "| {} | {}({}곳) | {} | {}({}곳) | {} | {} | 첫 찾기(기준 만들기 포함) {}ms, 열기 {}ms |",
            r["doc"].as_str().unwrap_or("?"),
            r["find_ms"],
            r["total"],
            r["rects_ms"],
            r["replace_ms"],
            r["replaced"],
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
            (format!("testkit hwp {PAGES}쪽"), hwp_fixture(PAGES), REPLACES),
            (format!("testkit hwpx {PAGES}쪽"), hwpx_fixture(PAGES), REPLACES),
            ("머리말·각주 hwp".into(), many_zones(false), ZONED),
            ("머리말·각주 hwpx".into(), many_zones(true), ZONED),
            ("한 번에 20,400곳 hwp".into(), dense(false), DENSE),
            ("한 번에 20,400곳 hwpx".into(), dense(true), DENSE),
        ];
        let mut rows = Vec::new();
        for (label, bytes, replaces) in &docs {
            let v = measure(label, bytes, *replaces).unwrap_or_else(|why| json!({ "doc": label, "skip": why }));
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
