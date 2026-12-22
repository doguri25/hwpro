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
//!   "전"(기준 만들기가 없던 판)은 첫 고침 − 기준 만들기로 셈한다. M3a: 같은 R0'로 단위 안 지도까지 만드는 기준
//!   (`ModelShape::of` + `PreserveBase::capture_with`, ①·②·지금 ③)도 재서 `capture`(끔)와 견준다.
//! - `inner_ratios`(M3a T11): 문서마다 같은 R0'로 기준을 끔(`CaptureOptions::OFF`)과 켬(①·②·지금 ③) 두 번 만들어,
//!   칸 글자(모든 깊이) 가운데 고칠 수 없는 것(`lock_at(.., Text)`), 문단(최상위 + 모든 깊이 칸 문단) 가운데 잠긴 것,
//!   문서 모두/일부/보기만(`all_locked`), `inner_r0_bytes` 최댓값을 형식마다 낸다(조사 A 2-2 표와 같은 꼴).
//! - `first_para_ratios`(두 번째 바퀴 N2): 구역 첫 문단과 각주가 든 문단이 열림/안쪽만 열림/잠김 가운데 무엇인지, 쪽 번호를 넣을 수
//!   있는 문서의 비율, 열리지 않은 까닭 갈래. 결과 표는 `docs/dev/M4-조사.md` 끝.
//!
//! 남의 문서이므로 이름·경로·내용을 찍지 않는다. 순번과 숫자만 찍는다.
#![cfg(feature = "testkit")]

use std::collections::{BTreeMap, BTreeSet};
use std::io::{Cursor, Read};
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use bitgeul_core::engine::{DocEngine, INNER_EXT_PAYLOAD};
use bitgeul_core::preserve::hwpx::{section_paths, section_prefix, top_units};
use bitgeul_core::preserve::records::{cfb_streams, compressed, ext_payloads, parse_recs, plain, section_names, units, Rec};
use bitgeul_core::preserve::tree::{hwp_tree, hwpx_tree, same_shape, Item, Node};
use bitgeul_core::preserve::{BaseFormat, CaptureOptions, ModelShape, Need, PreserveBase, UnitLock};
use bitgeul_core::protocol::{CellStep, DocFormat, EditCmd, TextPos};
use rhwp::model::paragraph::Paragraph;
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

/// 단위 안 병합 기준 선택지(①·②를 켜고 ③은 지금 상수).
const ON: CaptureOptions = CaptureOptions { inner: true, top_text: true, ext_payload: INNER_EXT_PAYLOAD };

/// 첫 고침 지연 한 문서: (첫 고침 ms, 기준 만들기 ms, 단위 안 지도까지 만든 기준 ms, 쪽 수) 가운데 값.
/// 잠기지 않은 첫 문단 처음에 넣는다.
fn latency(o: &[u8]) -> Option<(f64, f64, f64, u32)> {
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
    let (mut first, mut capture, mut inner) = (Vec::new(), Vec::new(), Vec::new());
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
        PreserveBase::capture(fmt, orig.clone(), &r0).ok()?;
        capture.push(t.elapsed().as_secs_f64() * 1000.0);
        // 제품 길과 같이 모형 모양을 센 뒤 단위 안 지도까지 만든다.
        let t = Instant::now();
        let model = ModelShape::of(e.core_for_test());
        PreserveBase::capture_with(fmt, orig, &r0, Some(&model), ON).ok()?;
        inner.push(t.elapsed().as_secs_f64() * 1000.0);
    }
    Some((median(first), median(capture), median(inner), pages))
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
            Some((first, cap, inner, pages)) => eprintln!(
                "{label} {pages}쪽: 첫 고침 {first:.1}ms(후), 기준 만들기 {cap:.1}ms, 전(첫 고침 − 기준 만들기) {:.1}ms, \
                 capture(끔) {cap:.2}ms, capture_with(켬) {inner:.2}ms, 늘어난 비율 {:+.0}%",
                first - cap,
                if cap > 0.0 { (inner - cap) / cap * 100.0 } else { 0.0 }
            ),
            None => eprintln!("{label}: 잴 수 없음"),
        }
    }
}

/// 문서 하나의 단위 안 지도 측정(끔·켬 두 기준).
#[derive(Default, Clone, Copy)]
struct InnerCounts {
    /// 칸 글자(모든 깊이), 그 가운데 고칠 수 없는 것.
    cell_chars: usize,
    locked_chars: usize,
    /// 문단(최상위 + 모든 깊이 칸 문단), 그 가운데 잠긴 것.
    paras: usize,
    locked_paras: usize,
    /// 기준이 보기만인가(`all_locked`).
    view_only: bool,
    r0_bytes: usize,
}

/// 칸 문단마다(모든 깊이) 칸 길과 글자 수.
fn walk_model(p: &Paragraph, path: &mut Vec<CellStep>, out: &mut Vec<(Vec<CellStep>, usize)>) {
    for (c, ctrl) in p.controls.iter().enumerate() {
        let Control::Table(t) = ctrl else { continue };
        for (k, cell) in t.cells.iter().enumerate() {
            for (i, q) in cell.paragraphs.iter().enumerate() {
                path.push(CellStep { control: c as u32, cell: k as u32, para: i as u32 });
                out.push((path.clone(), q.text.chars().count()));
                walk_model(q, path, out);
                path.pop();
            }
        }
    }
}

fn inner_counts(e: &DocEngine, base: &PreserveBase) -> InnerCounts {
    let mut n = InnerCounts { view_only: base.all_locked(), r0_bytes: base.inner_r0_bytes(), ..Default::default() };
    for (s, sec) in e.core_for_test().document().sections.iter().enumerate() {
        for (pi, p) in sec.paragraphs.iter().enumerate() {
            let (s, pi) = (s as u32, pi as u32);
            n.paras += 1;
            if base.lock_at(s, pi, &[], Need::Text) {
                n.locked_paras += 1;
            }
            let mut cells = Vec::new();
            walk_model(p, &mut Vec::new(), &mut cells);
            for (path, chars) in cells {
                let locked = base.lock_at(s, pi, &path, Need::Text);
                n.paras += 1;
                n.cell_chars += chars;
                if locked {
                    n.locked_paras += 1;
                    n.locked_chars += chars;
                }
            }
        }
    }
    n
}

enum InnerOutcome {
    Skip(&'static str),
    Done(InnerCounts, InnerCounts),
}

/// 같은 R0'로 끔·켬 두 기준을 만들어 잰다.
fn measure_inner(o: Vec<u8>) -> InnerOutcome {
    let mut e = match DocEngine::open(&o) {
        Ok(e) => e,
        Err(_) => return InnerOutcome::Skip("열기 실패(배포용 포함)"),
    };
    if !e.editability().editable {
        return InnerOutcome::Skip("고칠 수 없음(옛 형식·열 때 거름 등)");
    }
    let fmt = match e.format() {
        DocFormat::Hwpx => BaseFormat::Hwpx,
        _ => BaseFormat::Hwp,
    };
    // 기준을 한 번 만들어 R0'를 남긴다(모두 잠겨 보기만으로 바뀌어도 R0'는 남는다).
    e.keep_r0_for_test();
    let _ = e.ensure_base_for_test();
    let Some(r0) = e.r0_for_test().map(<[u8]>::to_vec) else { return InnerOutcome::Skip("기준 못 만듦(R0')") };
    let orig = e.original().clone();
    let model = ModelShape::of(e.core_for_test());
    let (Ok(off), Ok(on)) = (
        PreserveBase::capture_with(fmt, orig.clone(), &r0, None, CaptureOptions::OFF),
        PreserveBase::capture_with(fmt, orig, &r0, Some(&model), ON),
    ) else {
        return InnerOutcome::Skip("기준 못 만듦");
    };
    InnerOutcome::Done(inner_counts(&e, &off), inner_counts(&e, &on))
}

#[test]
#[ignore = "단위 안 지도 측정: BITGEUL_CORPUS_DIR가 있을 때 --ignored로 돌린다"]
fn inner_ratios() {
    let doc_secs = env_usize("BITGEUL_CORPUS_DOC_SECS").unwrap_or(300) as u64;
    for (ext, _hwpx) in [("hwp", false), ("hwpx", true)] {
        let files = corpus(ext);
        // [끔, 켬]
        let mut sum = [InnerCounts::default(); 2];
        let mut docs = [[0usize; 3]; 2];
        let mut max_r0 = (0usize, 0usize);
        let (mut timeouts, mut panics) = (Vec::new(), 0usize);
        let mut skipped: std::collections::BTreeMap<&str, usize> = Default::default();
        for (i, p) in files {
            let Ok(bytes) = std::fs::read(&p) else { continue };
            let (tx, rx) = mpsc::channel();
            std::thread::spawn(move || {
                let _ = tx.send(std::panic::catch_unwind(move || measure_inner(bytes)));
            });
            match rx.recv_timeout(Duration::from_secs(doc_secs)) {
                Err(_) => {
                    eprintln!("{ext}#{i}: 시간 초과({doc_secs}초)");
                    timeouts.push(i);
                }
                Ok(Err(_)) => panics += 1,
                Ok(Ok(InnerOutcome::Skip(why))) => *skipped.entry(why).or_default() += 1,
                Ok(Ok(InnerOutcome::Done(off, on))) => {
                    for (k, c) in [off, on].into_iter().enumerate() {
                        let s = &mut sum[k];
                        s.cell_chars += c.cell_chars;
                        s.locked_chars += c.locked_chars;
                        s.paras += c.paras;
                        s.locked_paras += c.locked_paras;
                        let d = if c.view_only {
                            2
                        } else if c.locked_paras == 0 {
                            0
                        } else {
                            1
                        };
                        docs[k][d] += 1;
                    }
                    if on.r0_bytes > max_r0.0 {
                        max_r0 = (on.r0_bytes, i);
                    }
                    eprintln!(
                        "R\t{ext}\t{i}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}",
                        off.cell_chars,
                        off.locked_chars,
                        on.locked_chars,
                        off.paras,
                        off.locked_paras,
                        on.paras,
                        on.locked_paras,
                        u8::from(off.view_only),
                        u8::from(on.view_only),
                        on.r0_bytes,
                        u8::from(off.locked_paras == 0) + 2 * u8::from(on.locked_paras == 0)
                    );
                }
            }
        }
        eprintln!("==== {ext} 단위 안 지도(끔 → 켬) ====");
        eprintln!(
            "  칸 글자 {}: 고칠 수 없음 {} ({}) → {} ({})",
            sum[0].cell_chars,
            sum[0].locked_chars,
            pct(sum[0].locked_chars, sum[0].cell_chars),
            sum[1].locked_chars,
            pct(sum[1].locked_chars, sum[1].cell_chars)
        );
        eprintln!(
            "  문단(모든 깊이) {}: 잠김 {} ({}) → {} ({})",
            sum[0].paras,
            sum[0].locked_paras,
            pct(sum[0].locked_paras, sum[0].paras),
            sum[1].locked_paras,
            pct(sum[1].locked_paras, sum[1].paras)
        );
        eprintln!(
            "  문서 모두/일부/보기만: {}/{}/{} → {}/{}/{}",
            docs[0][0], docs[0][1], docs[0][2], docs[1][0], docs[1][1], docs[1][2]
        );
        eprintln!("  R0' 보관 최댓값 {}바이트({ext}#{})", max_r0.0, max_r0.1);
        eprintln!("  건너뜀 {skipped:?}, 시간 초과 {} {timeouts:?}, 패닉 {panics}", timeouts.len());
    }
}

// ---- 구역 첫 문단·각주 문단이 열린 비율(두 번째 바퀴 N2) ----

/// 단위 하나의 상태. 판정은 앱과 같은 기준(`ensure_base` → `PreserveBase::unit_lock`)이 한다.
const STATES: [&str; 3] = ["열림", "안쪽만 열림", "잠김"];

fn unit_state(base: &PreserveBase, s: u32, p: u32) -> usize {
    match base.unit_lock(s, p) {
        UnitLock::Open => 0,
        UnitLock::Inner(_) => 1,
        UnitLock::Locked => 2,
    }
}

/// 열리지 않은 단위를 푸는 길로 가른 갈래(나무 모양과 최상위 문단 자기 부분만 본다).
const WAYS: [&str; 4] = [
    "자기 글은 같고 안의 컨트롤만 다름",
    "최상위 문단 자기 글이 다름",
    "자식 모양이 다름",
    "차이를 못 찾음(참조·변경 추적 따위)",
];

/// 단위 하나에서 찾은 다름: 갈래와 까닭 이름들(레코드·요소 이름뿐이고 문서 내용은 담지 않는다).
struct Diff {
    way: usize,
    why: BTreeSet<String>,
}

/// hwp 레코드: (태그, level, 든 컨트롤, 몸).
type HwpRec = (u16, u16, String, Vec<u8>);

/// 줄 배치를 가린 레코드들.
fn hwp_recs(u: &[u8]) -> Option<Vec<HwpRec>> {
    let mut open: Vec<(u16, String)> = Vec::new();
    let mut out = Vec::new();
    for r in parse_recs(u).ok()? {
        open.retain(|(l, _)| *l < r.level);
        let mut body = u.get(r.body..r.end)?.to_vec();
        if r.tag == 71 {
            let id: String = body.get(..4)?.iter().rev().map(|c| char::from(*c)).collect();
            let id = if id.chars().all(|c| c.is_ascii_graphic() || c == ' ') { id.trim().to_string() } else { "?".into() };
            open.push((r.level, id));
        }
        if r.tag == 66 {
            if let Some(n) = body.get_mut(16..18) {
                n.fill(0);
            }
        }
        if r.tag != 69 {
            let ctx = match open.as_slice() {
                [] => "최상위 문단".to_string(),
                [one] => one.1.clone(),
                [first, .., last] => format!("{}>{}", first.1, last.1),
            };
            out.push((r.tag, r.level, ctx, body));
        }
    }
    Some(out)
}

fn hwp_diff(o: &[u8], r: &[u8]) -> Option<Diff> {
    let (a, b) = (hwp_recs(o)?, hwp_recs(r)?);
    let mut why = BTreeSet::new();
    if a.len() == b.len() && a.iter().zip(&b).all(|(x, y)| (x.0, x.1) == (y.0, y.1)) {
        for (x, y) in a.iter().zip(&b).filter(|(x, y)| x.3 != y.3) {
            let masked = |v: &[u8]| {
                let mut v = v.to_vec();
                for (_, r) in ext_payloads(&v)? {
                    v.get_mut(r)?.fill(0);
                }
                Some(v)
            };
            let kind = if x.0 == 67 && masked(&x.3).is_some() && masked(&x.3) == masked(&y.3) {
                "컨트롤 글자의 덧붙은 값"
            } else if x.3.len() != y.3.len() {
                "길이"
            } else {
                "값"
            };
            why.insert(format!("{} 태그 {} {kind}", x.2, x.0));
        }
    } else {
        let at = a.iter().zip(&b).position(|(x, y)| (x.0, x.1) != (y.0, y.1)).unwrap_or(a.len().min(b.len()));
        let (tag, ctx) = a.get(at).or(b.get(at)).map(|x| (x.0, x.2.clone())).unwrap_or_default();
        why.insert(format!("{ctx} 레코드 구성(태그 {tag} 자리부터)"));
    }
    let (to, tb) = (hwp_tree(o)?, hwp_tree(r)?);
    let own = |n: &Node, u: &[u8]| -> Vec<(u16, Vec<u8>)> {
        let bytes: Vec<u8> = n.own().filter_map(|g| u.get(g.clone())).flatten().copied().collect();
        hwp_recs(&bytes).unwrap_or_default().into_iter().map(|x| (x.0, x.3)).collect()
    };
    Some(Diff { way: way(same_shape(&to, &tb), own(&to, o) == own(&tb, r), why.is_empty()), why })
}

fn way(shape: bool, own: bool, nothing: bool) -> usize {
    match (shape, own, nothing) {
        (_, _, true) => 3,
        (false, _, _) => 2,
        (true, false, _) => 1,
        (true, true, _) => 0,
    }
}

/// hwpx 조각의 토큰: 요소(지역 이름, 속성들)이거나 글. 줄 배치 요소, 문단 id, 이름공간 선언은 뺀다.
#[derive(PartialEq, Clone)]
enum XTok {
    Open(String, BTreeMap<String, String>),
    Close,
    Text(String),
}

fn xml_toks(x: &str) -> Vec<XTok> {
    let mut out: Vec<XTok> = Vec::new();
    let mut skip = false;
    let mut in_t = 0i32;
    for (i, part) in x.split('<').enumerate() {
        let (tag, text) = if i == 0 { ("", part) } else { part.split_once('>').unwrap_or((part, "")) };
        let close = tag.starts_with('/');
        let empty = tag.ends_with('/');
        let body = tag.trim_start_matches('/').trim_end_matches('/');
        let name = body.split_whitespace().next().unwrap_or("").rsplit(':').next().unwrap_or("").to_string();
        if name == "linesegarray" {
            skip = !close && !empty;
        } else if !skip && !name.is_empty() {
            let mut attrs = BTreeMap::new();
            let mut rest = body;
            while let Some((k, v)) = rest.split_once("=\"") {
                let Some((v, tail)) = v.split_once('"') else { break };
                let k = k.split_whitespace().last().unwrap_or("");
                if !k.starts_with("xmlns") && !(name == "p" && k == "id") {
                    attrs.insert(k.rsplit(':').next().unwrap_or("").to_string(), v.to_string());
                }
                rest = tail;
            }
            if name == "t" {
                in_t += if close { -1 } else { i32::from(!empty) };
            }
            if name != "t" || !attrs.is_empty() {
                if !close {
                    out.push(XTok::Open(name.clone(), attrs));
                }
                if close || empty {
                    out.push(XTok::Close);
                }
            }
        }
        if !skip && !text.is_empty() && (in_t > 0 || !text.trim().is_empty()) {
            match out.last_mut() {
                Some(XTok::Text(t)) => t.push_str(text),
                _ => out.push(XTok::Text(text.to_string())),
            }
        }
    }
    out
}

fn value_eq(a: &str, b: &str) -> bool {
    a == b || matches!((a.parse::<f32>(), b.parse::<f32>()), (Ok(x), Ok(y)) if x == y)
}

fn xml_why(a: &[XTok], b: &[XTok]) -> BTreeSet<String> {
    let mut why = BTreeSet::new();
    let same_elems = a.len() == b.len()
        && a.iter().zip(b).all(|(x, y)| match (x, y) {
            (XTok::Open(n, _), XTok::Open(m, _)) => n == m,
            (XTok::Close, XTok::Close) | (XTok::Text(_), XTok::Text(_)) => true,
            _ => false,
        });
    if same_elems {
        for (x, y) in a.iter().zip(b) {
            match (x, y) {
                (XTok::Open(n, p), XTok::Open(_, q)) => {
                    for k in p.keys().chain(q.keys()) {
                        match (p.get(k), q.get(k)) {
                            (Some(v), Some(w)) if !value_eq(v, w) => why.insert(format!("{n}@{k} 값")),
                            (Some(_), None) => why.insert(format!("{n}@{k} 빠짐")),
                            (None, Some(_)) => why.insert(format!("{n}@{k} 더해짐")),
                            _ => false,
                        };
                    }
                }
                (XTok::Text(v), XTok::Text(w)) if v != w => {
                    why.insert("글 다름".into());
                }
                _ => {}
            }
        }
        return why;
    }
    let count = |t: &[XTok]| {
        let mut m: BTreeMap<String, i64> = BTreeMap::new();
        for x in t {
            match x {
                XTok::Open(n, _) => *m.entry(n.clone()).or_default() += 1,
                XTok::Text(_) => *m.entry("(글)".into()).or_default() += 1,
                XTok::Close => {}
            }
        }
        m
    };
    let (m, n) = (count(a), count(b));
    for k in m.keys().chain(n.keys()) {
        match m.get(k).unwrap_or(&0).cmp(n.get(k).unwrap_or(&0)) {
            std::cmp::Ordering::Greater => why.insert(format!("요소 {k} 빠짐")),
            std::cmp::Ordering::Less => why.insert(format!("요소 {k} 더해짐")),
            std::cmp::Ordering::Equal => false,
        };
    }
    if why.is_empty() {
        why.insert("요소 차례만 다름".into());
    }
    why
}

fn hwpx_diff(o: &str, r: &str) -> Option<Diff> {
    let why = xml_why(&xml_toks(o), &xml_toks(r));
    let (to, tb) = (hwpx_tree(o)?, hwpx_tree(r)?);
    let own = |n: &Node, x: &str| -> Vec<XTok> {
        let s: String = n
            .items
            .iter()
            .map(|i| match i {
                Item::Own(g) => x.get(g.clone()).unwrap_or("").to_string(),
                Item::Child(_) => "<_hole/>".into(),
            })
            .collect();
        xml_toks(&s)
    };
    Some(Diff { way: way(same_shape(&to, &tb), xml_why(&own(&to, o), &own(&tb, r)).is_empty(), why.is_empty()), why })
}

/// 구역마다 단위의 바이트(hwp는 풀린 레코드, hwpx는 XML).
fn unit_bytes(x: &[u8], hwpx: bool) -> Option<Vec<Vec<Vec<u8>>>> {
    if hwpx {
        let mut z = zip::ZipArchive::new(Cursor::new(x)).ok()?;
        section_paths(x)
            .ok()?
            .iter()
            .map(|p| {
                let mut s = String::new();
                z.by_name(p.trim_start_matches('/')).ok()?.read_to_string(&mut s).ok()?;
                let pfx = section_prefix(&s).ok()?;
                Some(top_units(&s, &pfx).ok()?.into_iter().map(|r| s[r].as_bytes().to_vec()).collect())
            })
            .collect()
    } else {
        let s = cfb_streams(x).ok()?;
        let c = compressed(&s).ok()?;
        section_names(&s)
            .ok()?
            .iter()
            .map(|n| {
                let b = plain(&s, n, c).ok()?;
                Some(units(&parse_recs(&b).ok()?).into_iter().map(|u| b[u.start..u.end].to_vec()).collect())
            })
            .collect()
    }
}

/// 구역 하나.
struct SectionLocks {
    state: usize,
    diff: Option<Diff>,
    /// 구역 첫 쪽에서 시작하는 열린 문단이 있다(첫 문단 포함).
    open_on_first_page: bool,
    /// 이미 있는 쪽 번호 위치: 첫 문단, 다른 최상위 문단(첫 쪽·뒤쪽), 표 칸 안. 열리지 않은 단위에 든 수.
    first: usize,
    later: [usize; 2],
    nested: usize,
    stuck: usize,
}

struct FirstPara {
    sections: Vec<SectionLocks>,
    /// 각주가 든 단위(최상위 문단이나 그 표 칸)의 상태와 다름.
    notes: Vec<(usize, Option<Diff>)>,
    /// 열린 첫 문단에서 이 시험의 견줌이 찾은 다름(견줌이 앱보다 좁은 자리. 까닭 이름을 읽을 때 뺀다).
    noise: Vec<Diff>,
}

fn nested_has(p: &Paragraph, f: &dyn Fn(&Control) -> bool) -> usize {
    p.controls
        .iter()
        .map(|c| match c {
            Control::Table(t) => t
                .cells
                .iter()
                .flat_map(|c| &c.paragraphs)
                .map(|q| q.controls.iter().filter(|c| f(c)).count() + nested_has(q, f))
                .sum(),
            _ => 0,
        })
        .sum()
}

enum FirstOutcome {
    Skip(&'static str),
    ViewOnly,
    Done(FirstPara),
}

fn measure_first(o: Vec<u8>, hwpx: bool) -> FirstOutcome {
    let Ok(mut e) = DocEngine::open(&o) else { return FirstOutcome::Skip("열기 실패(배포용 포함)") };
    if !e.editability().editable {
        return FirstOutcome::Skip("고칠 수 없음(옛 형식·열 때 거름 등)");
    }
    e.keep_r0_for_test();
    let Ok(base) = e.ensure_base_for_test() else { return FirstOutcome::ViewOnly };
    let Some(r0) = e.r0_for_test().map(<[u8]>::to_vec) else { return FirstOutcome::Skip("R0'가 없음") };
    // 까닭을 가를 때만 쓴다. 못 읽어도 상태는 센다.
    let (ou, ru) = (unit_bytes(&o, hwpx), unit_bytes(&r0, hwpx));
    let diff = |s: usize, p: usize| -> Option<Diff> {
        let (a, b) = (ou.as_ref()?.get(s)?.get(p)?, ru.as_ref()?.get(s)?.get(p)?);
        // `Inner`는 앱이 O 꼴로 고친 R0' 단위를 들고 있다.
        let b = match base.unit_lock(s as u32, p as u32) {
            UnitLock::Inner(u) => &u.r0[..],
            _ => &b[..],
        };
        if hwpx {
            hwpx_diff(std::str::from_utf8(a).ok()?, std::str::from_utf8(b).ok()?)
        } else {
            hwp_diff(a, b)
        }
    };
    let core = e.core_for_test();
    let page = |s: usize, p: usize| -> Option<u64> {
        let v: serde_json::Value = serde_json::from_str(&core.get_page_of_position_native(s, p).ok()?).ok()?;
        v["page"].as_u64()
    };
    let is_pgnp = |c: &Control| matches!(c, Control::PageNumberPos(_));
    let is_note = |c: &Control| matches!(c, Control::Footnote(_));
    let mut out = FirstPara { sections: Vec::new(), notes: Vec::new(), noise: Vec::new() };
    for (s, sec) in core.document().sections.iter().enumerate() {
        let open = |p: usize| base.unit_open(s as u32, p as u32);
        let state = unit_state(&base, s as u32, 0);
        let first_page = page(s, 0);
        let on_first = |p: usize| first_page.is_some() && page(s, p) == first_page;
        // 쪽은 뒤로만 가므로 첫 쪽을 벗어나면 그친다.
        let open_on_first_page = (0..sec.paragraphs.len()).take_while(|p| *p == 0 || on_first(*p)).any(open);
        let mut x = SectionLocks { state, diff: None, open_on_first_page, first: 0, later: [0; 2], nested: 0, stuck: 0 };
        for (p, para) in sec.paragraphs.iter().enumerate() {
            let own = para.controls.iter().filter(|c| is_pgnp(c)).count();
            let deep = nested_has(para, &is_pgnp);
            if p == 0 {
                x.first += own;
            } else if own > 0 {
                x.later[usize::from(!on_first(p))] += own;
            }
            x.nested += deep;
            if !open(p) {
                x.stuck += own + deep;
            }
            if para.controls.iter().any(is_note) || nested_has(para, &is_note) > 0 {
                let st = unit_state(&base, s as u32, p as u32);
                out.notes.push((st, (st != 0).then(|| diff(s, p)).flatten()));
            }
        }
        let d = diff(s, 0);
        if state == 0 {
            out.noise.extend(d.filter(|d| !d.why.is_empty()));
        } else {
            x.diff = d;
        }
        out.sections.push(x);
    }
    FirstOutcome::Done(out)
}

/// 까닭마다 (든 수, 그것 하나뿐인 수).
type Whys = BTreeMap<String, (usize, usize)>;

fn add_why(m: &mut Whys, d: Option<&Diff>) {
    let Some(d) = d else {
        m.entry("(견주지 못함)".into()).or_default().0 += 1;
        return;
    };
    for w in &d.why {
        let x = m.entry(w.clone()).or_default();
        x.0 += 1;
        x.1 += usize::from(d.why.len() == 1);
    }
}

fn print_whys(m: &Whys, top: usize) {
    let mut v: Vec<_> = m.iter().collect();
    v.sort_by_key(|(k, (n, _))| (std::cmp::Reverse(*n), (*k).clone()));
    for (k, (n, only)) in v.into_iter().take(top) {
        eprintln!("    {n}\t(그것뿐 {only})\t{k}");
    }
}

#[test]
#[ignore = "구역 첫 문단 측정: BITGEUL_CORPUS_DIR가 있을 때 --ignored로 돌린다"]
fn first_para_ratios() {
    let doc_secs = env_usize("BITGEUL_CORPUS_DOC_SECS").unwrap_or(120) as u64;
    for (ext, hwpx) in [("hwp", false), ("hwpx", true)] {
        let (mut docs, mut view_only, mut lost) = (0usize, 0usize, 0usize);
        let mut skipped: BTreeMap<&str, usize> = BTreeMap::new();
        // [첫 구역, 모든 구역] 문서 상태.
        let (mut first, mut worst) = ([0usize; 3], [0usize; 3]);
        // 쪽 번호를 넣을 수 있는 문서: [첫 문단, 첫 쪽의 열린 문단까지] × [첫 구역, 모든 구역].
        let mut can = [[0usize; 2]; 2];
        // 첫 구역이 막힌 문서의 갈래, 그 갈래를 풀면 넣을 수 있게 되는 문서.
        let (mut ways, mut fixes) = ([0usize; 4], [0usize; 4]);
        let (mut why, mut note_why, mut noise) = (Whys::new(), Whys::new(), Whys::new());
        let mut sections = [0usize; 3];
        // 이미 있는 쪽 번호: [첫 문단, 첫 쪽의 다른 문단, 뒤쪽 문단, 표 칸], 열리지 않은 단위에 든 구역.
        let (mut has, mut stuck) = ([0usize; 4], 0usize);
        let (mut notes, mut note_ways, mut note_docs) = ([0usize; 3], [0usize; 4], [0usize; 2]);
        for (_, p) in corpus(ext) {
            let Ok(bytes) = std::fs::read(&p) else { continue };
            let (tx, rx) = mpsc::channel();
            std::thread::spawn(move || {
                let _ = tx.send(std::panic::catch_unwind(move || measure_first(bytes, hwpx)));
            });
            let d = match rx.recv_timeout(Duration::from_secs(doc_secs)) {
                Err(_) | Ok(Err(_)) => {
                    lost += 1;
                    continue;
                }
                Ok(Ok(FirstOutcome::Skip(w))) => {
                    *skipped.entry(w).or_default() += 1;
                    continue;
                }
                Ok(Ok(FirstOutcome::ViewOnly)) => {
                    view_only += 1;
                    continue;
                }
                Ok(Ok(FirstOutcome::Done(d))) => d,
            };
            docs += 1;
            d.noise.iter().for_each(|x| add_why(&mut noise, Some(x)));
            let Some(s0) = d.sections.first() else { continue };
            first[s0.state] += 1;
            worst[d.sections.iter().map(|s| s.state).max().unwrap_or(2)] += 1;
            let by_first = |s: &SectionLocks| s.state == 0 && s.stuck == 0;
            let by_page = |s: &SectionLocks| s.open_on_first_page && s.stuck == 0;
            can[0][0] += usize::from(by_first(s0));
            can[0][1] += usize::from(d.sections.iter().all(by_first));
            can[1][0] += usize::from(by_page(s0));
            can[1][1] += usize::from(d.sections.iter().all(by_page));
            if s0.state != 0 {
                let w = s0.diff.as_ref().map_or(3, |x| x.way);
                ways[w] += 1;
                fixes[w] += usize::from(s0.stuck == 0 || (s0.stuck == s0.first && w == 0));
                add_why(&mut why, s0.diff.as_ref());
            }
            for s in &d.sections {
                sections[s.state] += 1;
                for (h, n) in has.iter_mut().zip([s.first, s.later[0], s.later[1], s.nested]) {
                    *h += usize::from(n > 0);
                }
                stuck += usize::from(s.stuck > 0);
            }
            if !d.notes.is_empty() {
                note_docs[usize::from(d.notes.iter().any(|(st, _)| *st != 0))] += 1;
            }
            for (st, x) in &d.notes {
                notes[*st] += 1;
                if *st != 0 {
                    note_ways[x.as_ref().map_or(3, |x| x.way)] += 1;
                    add_why(&mut note_why, x.as_ref());
                }
            }
        }
        let all = docs + view_only;
        let show = |v: [usize; 3], n: usize| {
            STATES.iter().zip(v).map(|(s, c)| format!("{s} {c} ({})", pct(c, n))).collect::<Vec<_>>().join(", ")
        };
        eprintln!("==== {ext} 구역 첫 문단 ====");
        eprintln!("  잰 문서 {docs}, 보기만으로 바뀜 {view_only}, 건너뜀 {skipped:?}, 시간 초과·패닉 {lost}");
        eprintln!("  첫 구역(문서): {}", show(first, docs));
        eprintln!("  모든 구역 가운데 가장 나쁜 것(문서): {}", show(worst, docs));
        eprintln!("  구역: {}", show(sections, sections.iter().sum()));
        for (name, c) in ["구역 첫 문단에만 놓음", "구역 첫 쪽의 열린 문단까지"].iter().zip(can) {
            eprintln!(
                "  넣을 수 있는 문서({name}): 첫 구역 {} ({}; 보기만 포함 {}), 모든 구역 {} ({}; 보기만 포함 {})",
                c[0], pct(c[0], docs), pct(c[0], all), c[1], pct(c[1], docs), pct(c[1], all)
            );
        }
        eprintln!("  이미 있는 쪽 번호(구역): 첫 문단 {}, 첫 쪽의 다른 문단 {}, 뒤쪽 문단 {}, 표 칸 {}, 열리지 않은 단위에 듦 {stuck}", has[0], has[1], has[2], has[3]);
        eprintln!("  첫 구역이 열리지 않은 까닭 갈래(문서):");
        for (k, w) in WAYS.iter().enumerate() {
            eprintln!("    {w}: {} (풀면 넣을 수 있게 됨 {}, +{})", ways[k], fixes[k], pct(fixes[k], docs));
        }
        eprintln!("  첫 구역 첫 문단의 다른 자리(문서):");
        print_whys(&why, 20);
        eprintln!("  열린 첫 문단에서 이 시험의 견줌이 찾은 다름(구역):");
        print_whys(&noise, 5);
        eprintln!("  각주가 든 단위: {} / 문서: 모두 열림 {}, 아닌 것이 있음 {}", show(notes, notes.iter().sum()), note_docs[0], note_docs[1]);
        for (k, w) in WAYS.iter().enumerate() {
            eprintln!("    {w}: {}", note_ways[k]);
        }
        print_whys(&note_why, 12);
    }
}
