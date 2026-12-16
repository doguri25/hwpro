//! 편집·저장 재기(M2 T18): `cargo run --release -p bitgeul-core --all-features --example edit_perf -- [폴더|파일]...`
//!
//! 문서마다 새 프로세스에서(자기 자신을 `--one`으로 다시 띄운다) 앱과 같은 큰 스택 작업 스레드로 열어
//! (`DocEngine` 직접) 다음을 잰다. JSON 한 줄씩 내고 끝에 쪽 수 구간별 표를 낸다.
//! 문서 하나가 `EDIT_PERF_TIMEOUT_S`(기본 180)초를 넘으면 그 프로세스를 끝내고 `skip: 시간 초과`로 적는다.
//! - 편집: 넣기(한 글자)·지우기(한 글자)·나누기·합치기·조합 갱신·되돌리기를 각 5번, 중앙값(ms).
//!   처음 한 번 고칠 때 드는 일(R0' 내보내기 등)은 `first_edit_ms`로 따로 둔다.
//! - 저장 단계: 내보내기(`export_for_save`, 처음 저장이면 병합 기준 만들기 포함), 병합(`preserve::merge`),
//!   검증(`preserve::verify`), 쓰기(같은 폴더 임시 파일 바꿔 넣기 `fsio::write_atomic`, 끝나면 지운다).
//!   두 번 저장해 처음(`save1_*`)과 다음(`save2_*`)을 따로 둔다.
//! - RSS(KB): 열기 전, 열기 뒤, 편집 뒤, 저장 뒤(리눅스 `/proc/self/status`. 그 밖은 null).
//!
//! 인자가 없으면 testkit 문서(4·40·120쪽 hwp)만 잰다. 폴더를 주면 그 아래 hwp를 이름 순서로 모아
//! `EDIT_PERF_EVERY=<n>`(기본 1)번째마다 하나씩 잰다. 표본 문서의 이름은 내지 않는다(순번만).
//! 고칠 자리: 첫 문단이 아니고 글이 6자 이상인 본문 문단들의 가운데 문단, 글자 자리는 그 문단 길이의 절반.
//! 없거나 고칠 수 없는 문서는 `skip`으로 적고 넘어간다.
//!
//! `--cell-undo`: 표 칸을 고쳤다 되돌린 뒤 저장하면 그 표가 든 문단 단위가 원본 바이트로 나가는지 본다
//! (testkit `EditFixture::Table`, 본문 문단 2에 넣은 글은 남긴다). 병합 셈(`MergeReport`)을 낸다.

use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode, Stdio};
use std::time::{Duration, Instant};

use bitgeul_core::engine::DocEngine;
use bitgeul_core::preserve::{merge, verify, PreserveOptions};
use bitgeul_core::protocol::{CellStep, EditCmd, TextPos};
use bitgeul_core::session::WORKER_STACK_BYTES;
use bitgeul_core::testkit::{edit_fixture, hwp_fixture, EditFixture};
use serde_json::{json, Value};

const REPEAT: usize = 5;

/// 현재 RSS(KB). 리눅스만.
fn rss_kb() -> Option<u64> {
    #[cfg(target_os = "linux")]
    {
        let status = std::fs::read_to_string("/proc/self/status").ok()?;
        status
            .lines()
            .find(|l| l.starts_with("VmRSS:"))
            .and_then(|l| l.split_whitespace().nth(1))
            .and_then(|v| v.parse().ok())
    }
    #[cfg(not(target_os = "linux"))]
    {
        None
    }
}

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

fn body(section: u32, para: u32, offset: u32) -> TextPos {
    TextPos { section, para, offset, cell: Vec::new() }
}

/// 고칠 자리(구역, 문단, 글자).
fn target(e: &DocEngine) -> Option<(u32, u32, u32)> {
    let mut cands = Vec::new();
    for (s, sec) in e.core_for_test().document().sections.iter().enumerate() {
        for (p, para) in sec.paragraphs.iter().enumerate() {
            let n = para.text.chars().count();
            if n > 5 && p > 0 {
                cands.push((s as u32, p as u32, (n / 2) as u32));
            }
        }
    }
    cands.get(cands.len() / 2).copied()
}

/// 문서 하나를 잰다. `Err`는 건너뛴 까닭.
fn measure(label: &str, bytes: &[u8]) -> Result<Value, String> {
    let rss0 = rss_kb();
    let t = Instant::now();
    let mut e = DocEngine::open(bytes).map_err(|e| format!("열기 {:?}", e.code))?;
    let open_ms = ms(t);
    let rss_open = rss_kb();
    if !e.editability().editable {
        return Err(format!("보기만 {:?}", e.editability().reason));
    }
    let (s, p, off) = target(&e).ok_or("고칠 문단 없음")?;
    let pages = e.page_count();
    let at = body(s, p, off);
    // now_ms를 넉넉히 벌려 되돌리기 묶음이 합쳐지지 않게 한다.
    let mut clock = 0u64;
    let mut tick = || {
        clock += 10_000;
        clock
    };
    let run = |e: &mut DocEngine, cmds: &[EditCmd], now: u64| -> Result<f64, String> {
        let t = Instant::now();
        e.apply(cmds, now).map_err(|x| format!("{:?} {}", x.code, x.detail))?;
        Ok(ms(t))
    };
    let ins = |text: &str| EditCmd::InsertText { at: at.clone(), text: text.into() };

    let first_edit_ms = run(&mut e, &[ins("가")], tick())?;
    let (mut t_ins, mut t_del, mut t_split, mut t_join, mut t_compose, mut t_undo) =
        (vec![], vec![], vec![], vec![], vec![], vec![]);
    for _ in 0..REPEAT {
        t_ins.push(run(&mut e, &[ins("나")], tick())?);
        let after = body(s, p, off + 1);
        t_del.push(run(&mut e, &[EditCmd::DeleteRange { from: at.clone(), to: after }], tick())?);
        t_split.push(run(&mut e, &[EditCmd::SplitParagraph { at: at.clone() }], tick())?);
        t_join.push(run(&mut e, &[EditCmd::JoinWithPrevious { at: body(s, p + 1, 0) }], tick())?);
        e.compose(&at, "ㅎ").map_err(|x| format!("조합 {:?}", x.code))?;
        let t = Instant::now();
        e.compose(&at, "하").map_err(|x| format!("조합 {:?}", x.code))?;
        t_compose.push(ms(t));
        e.compose(&at, "").map_err(|x| format!("조합 비우기 {:?}", x.code))?;
        run(&mut e, &[ins("다")], tick())?;
        let t = Instant::now();
        e.undo(tick()).map_err(|x| format!("되돌리기 {:?}", x.code))?;
        t_undo.push(ms(t));
    }
    let rss_edit = rss_kb();

    let mut saves = Vec::new();
    for _ in 0..2 {
        let t = Instant::now();
        let snap = e.export_for_save().map_err(|x| format!("내보내기 {:?} {}", x.code, x.detail))?;
        let export_ms = ms(t);
        let t = Instant::now();
        let (out, _) = merge(&snap.base, &snap.r1, &snap.journal, &PreserveOptions::default()).map_err(|x| format!("병합 {x}"))?;
        let merge_ms = ms(t);
        let t = Instant::now();
        verify(&out, &snap.r1, &snap.text, &snap.pictures, &snap.shapes).map_err(|f| format!("검증 {f:?}"))?;
        let verify_ms = ms(t);
        let tmp = std::env::temp_dir().join(format!("edit-perf-{}.hwp", std::process::id()));
        let t = Instant::now();
        bitgeul_core::fsio::write_atomic(&tmp, &out).map_err(|c| format!("쓰기 {c:?}"))?;
        let write_ms = ms(t);
        let _ = std::fs::remove_file(&tmp);
        saves.push((export_ms, merge_ms, verify_ms, write_ms));
        // 다음 저장 전에 하나 더 고친다.
        run(&mut e, &[ins("라")], tick())?;
    }
    let rss_save = rss_kb();
    let (a, b) = (saves[0], saves[1]);
    Ok(json!({
        "doc": label,
        "pages": pages,
        "bytes": bytes.len(),
        "open_ms": r1(open_ms),
        "first_edit_ms": r1(first_edit_ms),
        "insert_ms": r1(median(t_ins)),
        "delete_ms": r1(median(t_del)),
        "split_ms": r1(median(t_split)),
        "join_ms": r1(median(t_join)),
        "compose_ms": r1(median(t_compose)),
        "undo_ms": r1(median(t_undo)),
        "save1_export_ms": r1(a.0), "save1_merge_ms": r1(a.1), "save1_verify_ms": r1(a.2), "save1_write_ms": r1(a.3),
        "save2_export_ms": r1(b.0), "save2_merge_ms": r1(b.1), "save2_verify_ms": r1(b.2), "save2_write_ms": r1(b.3),
        "rss_before_kb": rss0,
        "rss_open_kb": rss_open,
        "rss_edit_kb": rss_edit,
        "rss_save_kb": rss_save,
    }))
}

/// 쪽 수 구간 이름.
fn bucket(pages: u64) -> &'static str {
    match pages {
        0..=4 => "1~4쪽",
        5..=20 => "5~20쪽",
        21..=100 => "21~100쪽",
        _ => "101쪽 이상",
    }
}

const COLS: [&str; 12] = [
    "open_ms", "insert_ms", "delete_ms", "split_ms", "join_ms", "compose_ms", "undo_ms",
    "save2_export_ms", "save2_merge_ms", "save2_verify_ms", "save2_write_ms", "save1_export_ms",
];

/// 구간별 중앙값 표(마크다운).
fn summary(rows: &[Value]) {
    println!("\n| 구간 | 문서 수 | {} |", COLS.join(" | "));
    println!("|---|---|{}", "---|".repeat(COLS.len()));
    for b in ["1~4쪽", "5~20쪽", "21~100쪽", "101쪽 이상"] {
        let mine: Vec<&Value> = rows.iter().filter(|r| bucket(r["pages"].as_u64().unwrap_or(0)) == b).collect();
        if mine.is_empty() {
            continue;
        }
        let cells: Vec<String> = COLS
            .iter()
            .map(|c| format!("{}", r1(median(mine.iter().filter_map(|r| r[*c].as_f64()).collect()))))
            .collect();
        println!("| {b} | {} | {} |", mine.len(), cells.join(" | "));
    }
}

/// `--cell-undo`: 표 칸을 고쳤다 되돌리고(본문 문단 2의 고침은 남김) 병합한 결과.
fn cell_undo() -> Result<(), String> {
    let bytes = edit_fixture(EditFixture::Table);
    let cell = |offset: u32| TextPos {
        section: 0,
        para: 1,
        offset,
        cell: vec![CellStep { control: 0, cell: 1, para: 0 }],
    };
    let cases: [(&str, Vec<Vec<EditCmd>>, usize); 3] = [
        ("칸 넣기 → 되돌리기", vec![vec![EditCmd::InsertText { at: cell(1), text: "가".into() }]], 1),
        (
            "칸 나누기 → 칸 합치기",
            vec![
                vec![EditCmd::SplitParagraph { at: cell(1) }],
                vec![EditCmd::JoinWithPrevious {
                    at: TextPos { cell: vec![CellStep { control: 0, cell: 1, para: 1 }], offset: 0, ..cell(0) },
                }],
            ],
            0,
        ),
        (
            "칸 나누기 → 되돌리기",
            vec![vec![EditCmd::SplitParagraph { at: cell(1) }]],
            1,
        ),
    ];
    for (name, steps, undos) in cases {
        for keep_body in [true, false] {
            let mut e = DocEngine::open(&bytes).map_err(|x| format!("열기 {:?}", x.code))?;
            let mut now = 0u64;
            if keep_body {
                now += 10_000;
                e.apply(&[EditCmd::InsertText { at: body(0, 2, 1), text: "본".into() }], now)
                    .map_err(|x| format!("본문 넣기 {:?}", x.code))?;
            }
            for s in &steps {
                now += 10_000;
                e.apply(s, now).map_err(|x| format!("{name}: {:?} {}", x.code, x.detail))?;
            }
            for _ in 0..undos {
                now += 10_000;
                e.undo(now).map_err(|x| format!("되돌리기 {:?}", x.code))?;
            }
            let touched = e.journal().is_touched();
            let snap = e.export_for_save().map_err(|x| format!("내보내기 {:?}", x.code))?;
            let (out, rep) =
                merge(&snap.base, &snap.r1, &snap.journal, &PreserveOptions::default()).map_err(|x| format!("병합 {x}"))?;
            println!(
                "{}",
                json!({
                    "case": name,
                    "body_edit_kept": keep_body,
                    "journal_touched": touched,
                    "same_as_original_file": out == bytes,
                    "kept": rep.kept,
                    "grafted": rep.grafted,
                    "rewritten": rep.rewritten,
                    "docinfo_original": rep.docinfo_original,
                })
            );
        }
    }
    Ok(())
}

/// 문서 하나를 새 프로세스에서 잰다(`--one <파일|testkit-N> <이름>`). 시간을 넘기면 끝낸다.
fn measure_in_child(src: &str, label: &str, limit: Duration) -> Value {
    let skip = |why: String| json!({ "doc": label, "skip": why });
    let exe = match std::env::current_exe() {
        Ok(e) => e,
        Err(e) => return skip(format!("실행 파일: {e}")),
    };
    let mut child = match Command::new(exe).args(["--one", src, label]).stdout(Stdio::piped()).spawn() {
        Ok(c) => c,
        Err(e) => return skip(format!("띄우기: {e}")),
    };
    let start = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) if start.elapsed() > limit => {
                let _ = child.kill();
                let _ = child.wait();
                return skip(format!("시간 초과({}초)", limit.as_secs()));
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(100)),
            Err(e) => return skip(format!("기다리기: {e}")),
        }
    }
    let mut out = String::new();
    if let Some(mut o) = child.stdout.take() {
        use std::io::Read;
        let _ = o.read_to_string(&mut out);
    }
    out.lines().last().and_then(|l| serde_json::from_str(l).ok()).unwrap_or_else(|| skip("결과 없음(패닉?)".into()))
}

/// `--one`: 한 문서를 이 프로세스에서 재고 JSON 한 줄을 낸다.
fn one(src: &str, label: &str) -> Value {
    let bytes = match src.strip_prefix("testkit-").and_then(|n| n.parse::<u32>().ok()) {
        Some(n) => hwp_fixture(n),
        None => match std::fs::read(src) {
            Ok(b) => b,
            Err(e) => return json!({ "doc": label, "skip": format!("읽기 실패: {e}") }),
        },
    };
    measure(label, &bytes).unwrap_or_else(|e| json!({ "doc": label, "skip": e }))
}

/// 폴더면 그 아래 hwp(이름 순), 파일이면 그것.
fn collect(path: &Path, out: &mut Vec<PathBuf>) {
    if path.is_dir() {
        let mut items: Vec<PathBuf> = std::fs::read_dir(path).into_iter().flatten().flatten().map(|d| d.path()).collect();
        items.sort();
        for p in items {
            collect(&p, out);
        }
    } else if path.extension().is_some_and(|x| x.eq_ignore_ascii_case("hwp")) {
        out.push(path.to_path_buf());
    }
}

fn main() -> ExitCode {
    bitgeul_core::env::scrub_rhwp_env();
    let args: Vec<String> = std::env::args().skip(1).collect();
    let worker = std::thread::Builder::new().name("edit-perf".into()).stack_size(WORKER_STACK_BYTES).spawn(move || {
        if args.first().map(String::as_str) == Some("--one") && args.len() == 3 {
            println!("{}", one(&args[1], &args[2]));
            return true;
        }
        if args.iter().any(|a| a == "--cell-undo") {
            return cell_undo().map_err(|e| eprintln!("{e}")).is_ok();
        }
        let limit = Duration::from_secs(
            std::env::var("EDIT_PERF_TIMEOUT_S").ok().and_then(|v| v.parse().ok()).filter(|&n| n > 0).unwrap_or(180),
        );
        let run = |src: &str, label: &str, rows: &mut Vec<Value>| {
            let v = measure_in_child(src, label, limit);
            println!("{v}");
            if v.get("skip").is_none() {
                rows.push(v);
            }
        };
        let mut rows = Vec::new();
        for n in [4u32, 40, 120] {
            run(&format!("testkit-{n}"), &format!("testkit-{n}"), &mut rows);
        }
        let mut files = Vec::new();
        for a in &args {
            collect(Path::new(a), &mut files);
        }
        let every: usize = std::env::var("EDIT_PERF_EVERY").ok().and_then(|v| v.parse().ok()).filter(|&n| n > 0).unwrap_or(1);
        let mut samples = Vec::new();
        for (i, f) in files.iter().enumerate().filter(|(i, _)| i % every == 0) {
            run(&f.to_string_lossy(), &format!("표본#{i}"), &mut samples);
        }
        println!("\ntestkit:");
        summary(&rows);
        if !samples.is_empty() {
            println!("\n표본:");
            summary(&samples);
        }
        true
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
