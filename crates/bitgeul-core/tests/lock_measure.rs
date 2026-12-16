//! 잠김 측정(T10b): 제품 함수(`DocEngine`의 첫 고침 기준 = `PreserveBase::capture`)로 표본의 잠긴 단위 비율과
//! 첫 고침 지연을 잰다. 통과·실패를 가르지 않고 숫자만 낸다.
//!
//! `BITGEUL_CORPUS_DIR=<폴더> cargo test --release -p bitgeul-core --all-features --test lock_measure -- --ignored --nocapture`
//!
//! - `lock_ratios`: 형식(hwp·hwpx)마다, 종류(표·개체·글만)마다 문단 단위 중 잠긴 비율. 문서마다 (가) 모두 고칠 수 있음,
//!   (나) 일부 잠김, (다) 보기만으로 바뀜. `BITGEUL_CORPUS_SHARD`(`i/n`)로 나눠 돌리고 `BITGEUL_LOCK_OUT`에 합칠 수 있는
//!   집계(탭 구분)를 쓴다. 문서마다 표 수도 적는다(지연 측정 대상 고르기).
//! - `first_edit_latency`: testkit 120쪽 hwp·hwpx와 `BITGEUL_LATENCY_PICK`(`hwp:12,hwpx:40`처럼 형식:순번)의 표본에서
//!   첫 고침(`apply`) 시간과 그 안의 기준 만들기(`PreserveBase::capture`) 시간을 5번 재어 가운데 값을 낸다.
//!   "전"(기준 만들기가 없던 판)은 첫 고침 − 기준 만들기로 셈한다.
//!
//! 남의 문서이므로 이름·경로·내용을 찍지 않는다. 순번과 숫자만 찍는다.
#![cfg(feature = "testkit")]

use std::io::{Cursor, Read};
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use bitgeul_core::engine::DocEngine;
use bitgeul_core::preserve::hwpx::{section_paths, section_prefix, top_units};
use bitgeul_core::preserve::records::{cfb_streams, compressed, parse_recs, plain, section_names, units, Rec};
use bitgeul_core::preserve::{BaseFormat, PreserveBase};
use bitgeul_core::protocol::{DocFormat, EditCmd, TextPos};
use rhwp::model::control::Control;

const KINDS: [&str; 3] = ["표", "개체", "글만"];
const OBJECTS: &[&str] = &[
    "pic", "rect", "line", "ellipse", "arc", "polygon", "curve", "connectLine", "container", "equation", "ole",
    "chart", "textart", "video",
];

fn env_usize(name: &str) -> Option<usize> {
    std::env::var(name).ok().and_then(|v| v.parse().ok())
}

fn collect(dir: &Path, ext: &str, out: &mut Vec<PathBuf>) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    for entry in rd.flatten() {
        let p = entry.path();
        if p.is_dir() {
            collect(&p, ext, out);
        } else if p.extension().is_some_and(|e| e.eq_ignore_ascii_case(ext)) {
            out.push(p);
        }
    }
}

fn corpus(ext: &str) -> Vec<(usize, PathBuf)> {
    let Some(dir) = std::env::var_os("BITGEUL_CORPUS_DIR") else { return Vec::new() };
    let mut files = Vec::new();
    collect(Path::new(&dir), ext, &mut files);
    files.sort();
    let shard = std::env::var("BITGEUL_CORPUS_SHARD").ok().and_then(|v| {
        let (i, n) = v.split_once('/')?;
        Some((i.parse::<usize>().ok()?, n.parse::<usize>().ok()?)).filter(|(i, n)| *n > 0 && i < n)
    });
    files.into_iter().enumerate().filter(|(i, _)| shard.is_none_or(|(k, n)| i % n == k)).collect()
}

/// hwp 단위 종류(충실도 측정과 같은 규칙): 표(TABLE 77) > 개체(그리기·수식 등) > 글만.
fn hwp_kind(recs: &[Rec]) -> usize {
    if recs.iter().any(|r| r.tag == 77) {
        0
    } else if recs.iter().any(|r| matches!(r.tag, 76 | 78..=86 | 88 | 90 | 91 | 95 | 98 | 99)) {
        1
    } else {
        2
    }
}

/// hwpx 단위 종류: 요소 이름(접두어 뗌)에 `tbl`이 있으면 표, 개체 요소가 있으면 개체, 아니면 글만.
fn hwpx_kind(u: &str) -> usize {
    let mut names = Vec::new();
    for part in u.split('<').skip(1) {
        if part.starts_with('/') || part.starts_with('!') || part.starts_with('?') {
            continue;
        }
        let name: String = part.chars().take_while(|c| !c.is_whitespace() && *c != '>' && *c != '/').collect();
        names.push(name.rsplit(':').next().unwrap_or("").to_string());
    }
    if names.iter().any(|n| n == "tbl") {
        0
    } else if names.iter().any(|n| OBJECTS.contains(&n.as_str())) {
        1
    } else {
        2
    }
}

/// 구역마다 O 문단 단위의 종류.
fn unit_kinds(o: &[u8], hwpx: bool) -> Option<Vec<Vec<usize>>> {
    if hwpx {
        let mut z = zip::ZipArchive::new(Cursor::new(o)).ok()?;
        let mut out = Vec::new();
        for p in section_paths(o).ok()? {
            let mut x = String::new();
            z.by_name(p.trim_start_matches('/')).ok()?.read_to_string(&mut x).ok()?;
            let pfx = section_prefix(&x).ok()?;
            out.push(top_units(&x, &pfx).ok()?.into_iter().map(|r| hwpx_kind(&x[r])).collect());
        }
        Some(out)
    } else {
        let s = cfb_streams(o).ok()?;
        let c = compressed(&s).ok()?;
        let mut out = Vec::new();
        for name in section_names(&s).ok()? {
            let b = plain(&s, &name, c).ok()?;
            let recs = parse_recs(&b).ok()?;
            let kinds = units(&recs)
                .into_iter()
                .map(|u| hwp_kind(&recs.iter().filter(|r| r.start >= u.start && r.end <= u.end).copied().collect::<Vec<_>>()))
                .collect();
            out.push(kinds);
        }
        Some(out)
    }
}

#[derive(Default)]
struct DocLocks {
    /// 종류마다 (문단 단위 수, 잠긴 수).
    count: [(usize, usize); 3],
    tables: usize,
}

enum DocOutcome {
    Skip(&'static str),
    ViewOnly,
    Done(DocLocks),
}

fn measure_doc(o: Vec<u8>, hwpx: bool) -> DocOutcome {
    let mut e = match DocEngine::open(&o) {
        Ok(e) => e,
        Err(_) => return DocOutcome::Skip("열기 실패(배포용 포함)"),
    };
    if !e.editability().editable {
        return DocOutcome::Skip("고칠 수 없음(옛 형식·열 때 거름 등)");
    }
    let tables = e
        .core_for_test()
        .document()
        .sections
        .iter()
        .flat_map(|s| s.paragraphs.iter())
        .flat_map(|p| p.controls.iter())
        .filter(|c| matches!(c, Control::Table(_)))
        .count();
    let Ok(base) = e.ensure_base_for_test() else { return DocOutcome::ViewOnly };
    let Some(kinds) = unit_kinds(&o, hwpx) else { return DocOutcome::Skip("단위 종류를 못 읽음") };
    let mut d = DocLocks { tables, ..DocLocks::default() };
    for (k, ks) in kinds.iter().enumerate() {
        let n = base.paras.get(k).copied().unwrap_or(0);
        for (i, kind) in ks.iter().take(n).enumerate() {
            d.count[*kind].0 += 1;
            if !base.unit_open(k as u32, i as u32) {
                d.count[*kind].1 += 1;
            }
        }
    }
    DocOutcome::Done(d)
}

fn pct(a: usize, b: usize) -> String {
    if b == 0 {
        "-".into()
    } else {
        format!("{:.1}%", a as f64 * 100.0 / b as f64)
    }
}

#[test]
#[ignore = "잠김 측정: BITGEUL_CORPUS_DIR가 있을 때 --ignored로 돌린다"]
fn lock_ratios() {
    let doc_secs = env_usize("BITGEUL_CORPUS_DOC_SECS").unwrap_or(300) as u64;
    let mut out_lines: Vec<String> = Vec::new();
    for (ext, hwpx) in [("hwp", false), ("hwpx", true)] {
        let files = corpus(ext);
        let mut total = [(0usize, 0usize); 3];
        let (mut full, mut partial, mut view_only, mut timeouts, mut panics) = (0, 0, 0, 0, 0);
        let mut skipped: std::collections::BTreeMap<&str, usize> = Default::default();
        for (i, p) in files {
            let Ok(bytes) = std::fs::read(&p) else { continue };
            let (tx, rx) = mpsc::channel();
            std::thread::spawn(move || {
                let _ = tx.send(std::panic::catch_unwind(move || measure_doc(bytes, hwpx)));
            });
            match rx.recv_timeout(Duration::from_secs(doc_secs)) {
                Err(_) => timeouts += 1,
                Ok(Err(_)) => panics += 1,
                Ok(Ok(DocOutcome::Skip(why))) => *skipped.entry(why).or_default() += 1,
                Ok(Ok(DocOutcome::ViewOnly)) => {
                    view_only += 1;
                    out_lines.push(format!("doc\t{ext}\t{i}\tview_only"));
                }
                Ok(Ok(DocOutcome::Done(d))) => {
                    let locked: usize = d.count.iter().map(|c| c.1).sum();
                    if locked == 0 {
                        full += 1;
                    } else {
                        partial += 1;
                    }
                    for (t, c) in total.iter_mut().zip(d.count) {
                        t.0 += c.0;
                        t.1 += c.1;
                    }
                    let c = d.count;
                    out_lines.push(format!(
                        "doc\t{ext}\t{i}\t{}\t{}\t{}\t{}\t{}\t{}\t{}",
                        c[0].0, c[0].1, c[1].0, c[1].1, c[2].0, c[2].1, d.tables
                    ));
                }
            }
        }
        eprintln!("==== {ext} 잠김 ====");
        for (k, name) in KINDS.iter().enumerate() {
            eprintln!("  {name}: 단위 {} 잠김 {} ({})", total[k].0, total[k].1, pct(total[k].1, total[k].0));
        }
        let all: (usize, usize) = total.iter().fold((0, 0), |a, c| (a.0 + c.0, a.1 + c.1));
        eprintln!("  전체: 단위 {} 잠김 {} ({})", all.0, all.1, pct(all.1, all.0));
        eprintln!("  문서: (가) 모두 고칠 수 있음 {full}, (나) 일부 잠김 {partial}, (다) 보기만으로 바뀜 {view_only}");
        eprintln!("  건너뜀 {skipped:?}, 시간 초과 {timeouts}, 패닉 {panics}");
        out_lines.push(format!(
            "sum\t{ext}\t{full}\t{partial}\t{view_only}\t{timeouts}\t{panics}\t{}",
            skipped.values().sum::<usize>()
        ));
    }
    if let Some(path) = std::env::var_os("BITGEUL_LOCK_OUT") {
        std::fs::write(path, out_lines.join("\n") + "\n").expect("집계 쓰기");
    }
}

fn median(mut v: Vec<f64>) -> f64 {
    v.sort_by(|a, b| a.total_cmp(b));
    v[v.len() / 2]
}

/// 첫 고침 지연 한 문서: (첫 고침 ms, 기준 만들기 ms) 가운데 값. 잠기지 않은 첫 문단 처음에 넣는다.
fn latency(o: &[u8]) -> Option<(f64, f64, u32)> {
    let mut probe = DocEngine::open(o).ok()?;
    let base = probe.ensure_base_for_test().ok()?;
    let pages = probe.page_count();
    let at = (0..base.paras.len() as u32)
        .flat_map(|s| (0..base.paras[s as usize] as u32).map(move |p| (s, p)))
        .find(|(s, p)| base.unit_open(*s, *p))?;
    drop(probe);
    let fmt = match DocEngine::open(o).ok()?.format() {
        DocFormat::Hwpx => BaseFormat::Hwpx,
        _ => BaseFormat::Hwp,
    };
    let (mut first, mut capture) = (Vec::new(), Vec::new());
    for _ in 0..5 {
        let mut e = DocEngine::open(o).ok()?;
        e.keep_r0_for_test();
        let cmd = EditCmd::InsertText { at: TextPos { section: at.0, para: at.1, offset: 0, cell: vec![] }, text: "가".into() };
        let t = Instant::now();
        e.apply(&[cmd], 0).ok()?;
        first.push(t.elapsed().as_secs_f64() * 1000.0);
        let r0 = e.r0_for_test()?.to_vec();
        let orig = e.original().clone();
        let t = Instant::now();
        PreserveBase::capture(fmt, orig, &r0).ok()?;
        capture.push(t.elapsed().as_secs_f64() * 1000.0);
    }
    Some((median(first), median(capture), pages))
}

#[test]
#[ignore = "첫 고침 지연 측정: release로 --ignored"]
fn first_edit_latency() {
    use bitgeul_core::testkit::{hwp_fixture, hwpx_fixture};
    let mut docs: Vec<(String, Vec<u8>)> =
        vec![("testkit hwp 120쪽".into(), hwp_fixture(120)), ("testkit hwpx 120쪽".into(), hwpx_fixture(120))];
    if let Ok(pick) = std::env::var("BITGEUL_LATENCY_PICK") {
        for item in pick.split(',') {
            let Some((ext, idx)) = item.split_once(':') else { continue };
            let Ok(idx) = idx.parse::<usize>() else { continue };
            if let Some((_, p)) = corpus(ext).into_iter().find(|(i, _)| *i == idx) {
                if let Ok(b) = std::fs::read(p) {
                    docs.push((format!("{ext} #{idx}"), b));
                }
            }
        }
    }
    for (label, bytes) in docs {
        match latency(&bytes) {
            Some((first, cap, pages)) => eprintln!(
                "{label} {pages}쪽: 첫 고침 {first:.1}ms(후), 기준 만들기 {cap:.1}ms, 전(첫 고침 − 기준 만들기) {:.1}ms",
                first - cap
            ),
            None => eprintln!("{label}: 잴 수 없음"),
        }
    }
}
