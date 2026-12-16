//! 표본 관문: 남의 hwp 표본마다 시나리오 7개로 고친 뒤 보존 저장(T7).
//!
//! `BITGEUL_CORPUS_DIR=<폴더> cargo test --release -p bitgeul-core --all-features --test corpus_save -- --ignored --nocapture`
//!
//! 환경 변수: `BITGEUL_CORPUS_DIR`(없으면 바로 통과), `BITGEUL_CORPUS_SKIP`(앞에서 N개 건너뜀),
//! `BITGEUL_CORPUS_LIMIT`(N개만), `BITGEUL_CORPUS_SHARD`(`i/n`: 순번 % n == i만), `BITGEUL_CORPUS_DOC_SECS`(문서 하나 시간 한도, 기본 300초).
//! `hwp5proc`(pyhwp)가 `PATH`에 있으면 "명령 10개 뒤 저장" 결과를 `hwp5proc xml`로 열어 본다(60초 한도).
//!
//! 남의 문서이므로 이름·경로·내용을 찍지 않는다. 순번(정렬한 경로 순)과 숫자만 찍는다.
//!
//! 시나리오 통과 기준: (1*) 고치지 않은 단위 보존(줄 배치만 다른 것 허용), DocInfo = O, 새 스트림 없음,
//! 레코드 아닌 스트림 같음, `verify` 통과. R1 자신을 다시 연 쪽 수가 메모리 쪽 수와 다르면 "rhwp 왕복 차이"로
//! 따로 세고 실패로 치지 않는다. 배포용·HWP 3.0·열기 실패는 건너뜀. 엔진이 아직 못 하는 시나리오
//! (칸 넣기·되돌리기가 합쳐지기 전)는 "아직 안 됨"으로 따로 센다.
#![cfg(feature = "testkit")]

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use bitgeul_core::engine::{DocEngine, EngineError};
use bitgeul_core::preserve::records::{cfb_streams, compressed, plain, section_names, unit_hash, unit_slices};
use bitgeul_core::preserve::{merge, verify, PreserveError, PreserveOptions, VerifyFailure};
use bitgeul_core::protocol::{CellStep, EditCmd, ErrorCode, TextPos};
use rhwp::model::control::Control;

const SCENARIOS: [&str; 7] = ["넣기", "범위 지우기", "나누기", "합치기", "칸 넣기", "명령 10개", "넣기3·undo1"];
const PYHWP_SECS: u64 = 60;

fn env_usize(name: &str) -> Option<usize> {
    std::env::var(name).ok().and_then(|v| v.parse().ok())
}

fn collect(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    for entry in rd.flatten() {
        let p = entry.path();
        if p.is_dir() {
            collect(&p, out);
        } else if p.extension().is_some_and(|e| e.eq_ignore_ascii_case("hwp")) {
            out.push(p);
        }
    }
}

/// 시나리오 하나의 결과.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Outcome {
    Pass,
    /// 엔진이 아직 못 하는 동작(unsupported·되돌릴 것 없음).
    NotYet,
    /// 대상 문단·표가 없음.
    NoTarget,
    /// 보존 병합 대상이 아닌 문서(`PreserveError::Unsupported`: 본문이 `/ViewText`에 있음 등). 저장은 거절된다.
    NotPreservable,
    /// 편집 명령이 거절됨(보존 층 밖).
    EditRejected(String),
    Fail(String),
}

#[derive(Debug, Default)]
struct DocResult {
    pages: u32,
    skipped: Option<&'static str>,
    scenarios: Vec<Outcome>,
    roundtrip_diff: bool,
    pyhwp: Option<&'static str>,
}

/// 고칠 자리.
#[derive(Clone, Copy)]
struct Target {
    sec: u32,
    para: u32,
    len: u32,
}

fn pos(sec: u32, para: u32, offset: u32) -> TextPos {
    TextPos { section: sec, para, offset, cell: Vec::new() }
}

fn ins(sec: u32, para: u32, offset: u32, t: &str) -> EditCmd {
    EditCmd::InsertText { at: pos(sec, para, offset), text: t.to_string() }
}

fn is_unsupported(e: &EngineError) -> bool {
    let u = EngineError::unsupported();
    e.code == u.code && e.detail == u.detail
}

/// 본문 대상: 첫 문단이 아니고 글이 6자 이상인 문단들의 가운데(스파이크 m2a와 같은 규칙), 그 앞의 다른 문단 하나.
fn body_targets(e: &DocEngine) -> Option<(Target, Option<Target>)> {
    let mut cands = Vec::new();
    for (s, sec) in e.core_for_test().document().sections.iter().enumerate() {
        for (p, para) in sec.paragraphs.iter().enumerate() {
            let n = para.text.chars().count();
            if n > 5 && p > 0 {
                cands.push(Target { sec: s as u32, para: p as u32, len: n as u32 });
            }
        }
    }
    let main = *cands.get(cands.len() / 2)?;
    let other = cands[..cands.len() / 2].iter().rev().find(|t| t.sec == main.sec && t.para + 1 < main.para).copied();
    Some((main, other))
}

/// 표 대상: 첫 표의 칸 0 문단 0.
fn table_target(e: &DocEngine) -> Option<(u32, u32, u32)> {
    for (s, sec) in e.core_for_test().document().sections.iter().enumerate() {
        for (p, para) in sec.paragraphs.iter().enumerate() {
            for (ci, c) in para.controls.iter().enumerate() {
                if let Control::Table(t) = c {
                    if t.cells.first().is_some_and(|c| !c.paragraphs.is_empty()) {
                        return Some((s as u32, p as u32, ci as u32));
                    }
                }
            }
        }
    }
    None
}

struct Saved {
    out: Vec<u8>,
    r1: Vec<u8>,
    /// 구역마다 지도(None이면 항등).
    maps: Vec<Option<Vec<Option<u32>>>>,
    text: Vec<String>,
    mem_pages: u32,
}

/// 한 시나리오: 새로 열고 → `edit` → 저장 한 벌 → 병합. 원본 문단 중 고친 것은 `edited`(구역, 원본 번호).
fn run_scenario(
    bytes: &[u8],
    edit: impl FnOnce(&mut DocEngine) -> Result<Option<()>, EngineError>,
) -> Result<Saved, Outcome> {
    let mut e = DocEngine::open(bytes).map_err(|err| Outcome::Fail(format!("다시 열기 {:?}", err.code)))?;
    match edit(&mut e) {
        Ok(Some(())) => {}
        Ok(None) => return Err(Outcome::NotYet),
        Err(err) if is_unsupported(&err) => return Err(Outcome::NotYet),
        Err(err) => return Err(Outcome::EditRejected(format!("{:?}", err.code))),
    }
    let snap = e.export_for_save().map_err(|err| Outcome::Fail(format!("내보내기 {:?}", err.code)))?;
    let (out, _) = match merge(&snap.base, &snap.r1, &snap.journal, &PreserveOptions::default()) {
        Ok(x) => x,
        Err(PreserveError::Unsupported) => return Err(Outcome::NotPreservable),
        Err(err) => return Err(Outcome::Fail(format!("병합 {err:?}").chars().take(80).collect())),
    };
    let n = e.core_for_test().document().sections.len() as u32;
    let maps = (0..n).map(|s| snap.journal.section(s).map(<[Option<u32>]>::to_vec)).collect();
    Ok(Saved { out, r1: snap.r1, maps, text: snap.text, mem_pages: e.page_count() })
}

/// 통과 기준 검사. `edited` 원본 문단(구역, 번호)은 단위 보존 검사에서 뺀다. 왕복 차이면 `Ok(true)`.
fn check(o: &[u8], saved: &Saved, edited: &BTreeSet<(u32, u32)>) -> Result<bool, String> {
    let so = cfb_streams(o).map_err(|e| format!("O {e}"))?;
    let sx = cfb_streams(&saved.out).map_err(|e| format!("출력 {e}"))?;
    let (co, cx) = (compressed(&so).unwrap_or(false), compressed(&sx).unwrap_or(false));
    // 새 스트림 없음, 레코드 아닌 스트림 같음.
    if let Some(n) = sx.keys().find(|n| !so.contains_key(*n)) {
        return Err(format!("새 스트림({})", n.len()));
    }
    if so.keys().any(|n| !sx.contains_key(n)) {
        return Err("스트림이 빠짐".into());
    }
    for (n, v) in &so {
        if n != "/DocInfo" && !n.starts_with("/BodyText/Section") && &sx[n] != v {
            return Err("레코드 아닌 스트림이 다름".into());
        }
    }
    let di = |s, c| plain(s, "/DocInfo", c).map_err(|e| e.to_string());
    if di(&so, co)? != di(&sx, cx)? {
        return Err("DocInfo ≠ O".into());
    }
    // (1*) 고치지 않은 단위 보존.
    for (k, name) in section_names(&so).map_err(|e| e.to_string())?.iter().enumerate() {
        let ob = plain(&so, name, co).map_err(|e| e.to_string())?;
        let xb = plain(&sx, name, cx).map_err(|e| e.to_string())?;
        let ou = unit_slices(&ob).map_err(|e| e.to_string())?;
        let xu = unit_slices(&xb).map_err(|e| e.to_string())?;
        let ident: Vec<Option<u32>>;
        let map = match saved.maps.get(k).and_then(|m| m.as_deref()) {
            Some(m) => m,
            None => {
                ident = (0..ou.len() as u32).map(Some).collect();
                &ident
            }
        };
        for (i, m) in map.iter().enumerate() {
            let Some(oi) = m else { continue };
            if edited.contains(&(k as u32, *oi)) {
                continue;
            }
            let (Some(a), Some(b)) = (ou.get(*oi as usize), xu.get(i)) else {
                return Err(format!("구역 {k} 단위 번호 밖"));
            };
            if a != b && unit_hash(a).map(|h| h.masked) != unit_hash(b).map(|h| h.masked) {
                return Err(format!("구역 {k} 고치지 않은 원본 단위 {oi}가 다름"));
            }
        }
    }
    match verify(&saved.out, &saved.r1, &saved.text) {
        Ok(r) => Ok(r.r1_page_count != saved.mem_pages),
        Err(VerifyFailure::PageCount { r1, .. }) if r1 != saved.mem_pages => Ok(true),
        Err(f) => Err(format!("검증 {f:?}")),
    }
}

fn scenario(o: &[u8], name: &str, t: Target, other: Option<Target>, table: Option<(u32, u32, u32)>) -> (Outcome, Option<Vec<u8>>, bool) {
    let s = t.sec;
    let p = t.para;
    let mut edited: BTreeSet<(u32, u32)> = [(s, p)].into();
    let result = match name {
        "넣기" => run_scenario(o, |e| e.apply(&[ins(s, p, t.len / 2, "가")], 0).map(|_| Some(()))),
        "범위 지우기" => run_scenario(o, |e| {
            let cmd = EditCmd::DeleteRange { from: pos(s, p, 1), to: pos(s, p, t.len.min(4)) };
            e.apply(&[cmd], 0).map(|_| Some(()))
        }),
        "나누기" => run_scenario(o, |e| e.apply(&[EditCmd::SplitParagraph { at: pos(s, p, t.len / 2) }], 0).map(|_| Some(()))),
        "합치기" => {
            edited.insert((s, p - 1));
            run_scenario(o, |e| e.apply(&[EditCmd::JoinWithPrevious { at: pos(s, p, 0) }], 0).map(|_| Some(())))
        }
        "칸 넣기" => {
            let Some((ts, tp, ci)) = table else { return (Outcome::NoTarget, None, false) };
            edited = [(ts, tp)].into();
            let at = TextPos { section: ts, para: tp, offset: 0, cell: vec![CellStep { control: ci, cell: 0, para: 0 }] };
            run_scenario(o, |e| e.apply(&[EditCmd::InsertText { at, text: "가".into() }], 0).map(|_| Some(())))
        }
        "명령 10개" => {
            if let Some(q) = other {
                edited.insert((q.sec, q.para));
            }
            run_scenario(o, |e| {
                let mut reqs: Vec<Vec<EditCmd>> = vec![
                    vec![ins(s, p, 0, "가")],
                    vec![ins(s, p, 1, "나")],
                    vec![EditCmd::SplitParagraph { at: pos(s, p, 2) }],
                    vec![ins(s, p + 1, 0, "다")],
                    vec![EditCmd::DeleteRange { from: pos(s, p, 0), to: pos(s, p, 1) }],
                    vec![EditCmd::JoinWithPrevious { at: pos(s, p + 1, 0) }],
                    vec![ins(s, p, 0, "라마")],
                    vec![EditCmd::SplitParagraph { at: pos(s, p, 1) }],
                    vec![EditCmd::DeleteRange { from: pos(s, p, 0), to: pos(s, p + 1, 1) }],
                ];
                reqs.push(match other {
                    Some(q) => vec![ins(q.sec, q.para, 0, "앞")],
                    None => vec![ins(s, p, 0, "끝")],
                });
                for (i, r) in reqs.iter().enumerate() {
                    e.apply(r, i as u64 * 5000)?;
                }
                Ok(Some(()))
            })
        }
        "넣기3·undo1" => run_scenario(o, |e| {
            for i in 0..3u32 {
                e.apply(&[ins(s, p, i * 2, "가")], u64::from(i) * 5000)?;
            }
            Ok(e.undo(20_000)?.map(|_| ()))
        }),
        _ => unreachable!(),
    };
    match result {
        Err(outcome) => (outcome, None, false),
        Ok(saved) => match check(o, &saved, &edited) {
            Ok(roundtrip) => (Outcome::Pass, Some(saved.out), roundtrip),
            Err(why) => (Outcome::Fail(why), None, false),
        },
    }
}

/// `hwp5proc xml <파일>`이 종료 코드 0으로 끝나는가. 시간 초과면 None.
fn pyhwp_opens(file: &Path) -> Option<bool> {
    let mut child = Command::new("hwp5proc")
        .arg("xml")
        .arg(file)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let t = Instant::now();
    loop {
        if let Ok(Some(status)) = child.try_wait() {
            return Some(status.success());
        }
        if t.elapsed() > Duration::from_secs(PYHWP_SECS) {
            let _ = child.kill();
            let _ = child.wait();
            return None;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}

fn pyhwp_available() -> bool {
    Command::new("hwp5proc").arg("--help").stdout(Stdio::null()).stderr(Stdio::null()).status().is_ok()
}

fn run_doc(bytes: Vec<u8>, tmp: PathBuf, use_pyhwp: bool) -> DocResult {
    let mut r = DocResult::default();
    let e = match DocEngine::open(&bytes) {
        Ok(e) => e,
        Err(err) if err.code == ErrorCode::Distribution => {
            r.skipped = Some("배포용");
            return r;
        }
        Err(_) => {
            r.skipped = Some("열기 실패");
            return r;
        }
    };
    r.pages = e.page_count();
    if !e.editability().editable {
        r.skipped = Some("고칠 수 없음(옛 형식 등)");
        return r;
    }
    let targets = body_targets(&e);
    let table = table_target(&e);
    drop(e);
    let mut ten_out = None;
    for name in SCENARIOS {
        let (outcome, out, roundtrip) = match (name, targets) {
            ("칸 넣기", _) => match targets {
                Some((t, o)) => scenario(&bytes, name, t, o, table),
                None => scenario(&bytes, name, Target { sec: 0, para: 1, len: 0 }, None, table),
            },
            (_, Some((t, o))) => scenario(&bytes, name, t, o, table),
            (_, None) => (Outcome::NoTarget, None, false),
        };
        r.roundtrip_diff |= roundtrip;
        if name == "명령 10개" {
            ten_out = out;
        }
        r.scenarios.push(outcome);
    }
    if use_pyhwp {
        r.pyhwp = Some(match ten_out {
            None => "대상 없음",
            Some(out) => {
                let (orig, saved) = (tmp.join("o.hwp"), tmp.join("x.hwp"));
                let ok = std::fs::write(&orig, &bytes).is_ok() && std::fs::write(&saved, &out).is_ok();
                if !ok {
                    "쓰기 실패"
                } else {
                    match pyhwp_opens(&orig) {
                        None => "시간 초과",
                        Some(false) => "기준 없음",
                        Some(true) => match pyhwp_opens(&saved) {
                            None => "시간 초과",
                            Some(true) => "열림",
                            Some(false) => "못 엶",
                        },
                    }
                }
            }
        });
    }
    r
}

#[test]
#[ignore = "표본 관문: BITGEUL_CORPUS_DIR가 있을 때 --ignored로 돌린다"]
fn corpus_save_scenarios() {
    let Some(dir) = std::env::var_os("BITGEUL_CORPUS_DIR") else {
        eprintln!("BITGEUL_CORPUS_DIR 없음: 건너뜀");
        return;
    };
    let mut files = Vec::new();
    collect(Path::new(&dir), &mut files);
    files.sort();
    let total_found = files.len();
    let skip = env_usize("BITGEUL_CORPUS_SKIP").unwrap_or(0).min(files.len());
    // BITGEUL_CORPUS_SHARD="i/n": 순번 % n == i인 문서만(여러 프로세스로 나눠 돌릴 때).
    let shard: Option<(usize, usize)> = std::env::var("BITGEUL_CORPUS_SHARD").ok().and_then(|v| {
        let (i, n) = v.split_once('/')?;
        Some((i.parse().ok()?, n.parse().ok()?)).filter(|(i, n)| *n > 0 && i < n)
    });
    let files: Vec<(usize, PathBuf)> = files
        .into_iter()
        .enumerate()
        .skip(skip)
        .take(env_usize("BITGEUL_CORPUS_LIMIT").unwrap_or(usize::MAX))
        .filter(|(i, _)| shard.is_none_or(|(k, n)| i % n == k))
        .collect();
    let range_end = files.last().map_or(skip, |(i, _)| i + 1);
    let doc_secs = env_usize("BITGEUL_CORPUS_DOC_SECS").unwrap_or(300) as u64;
    let use_pyhwp = pyhwp_available();
    eprintln!(
        "hwp {total_found}개 중 순번 {skip}..{range_end}(나눔 {shard:?}) {}개를 돌림. pyhwp {}",
        files.len(),
        if use_pyhwp { "있음" } else { "없음: pyhwp 확인 건너뜀" }
    );
    let tmp = tempfile::tempdir().expect("임시 폴더");

    let started = Instant::now();
    let mut docs = 0usize;
    let mut skipped: BTreeMap<&str, usize> = BTreeMap::new();
    let mut doc_timeouts = 0usize;
    let mut doc_panics = 0usize;
    let mut doc_pass = 0usize;
    let mut doc_fail = 0usize;
    let mut roundtrip_docs = 0usize;
    let mut per: BTreeMap<&str, BTreeMap<&str, usize>> = BTreeMap::new();
    let mut pyhwp: BTreeMap<&str, usize> = BTreeMap::new();
    let mut failures: Vec<String> = Vec::new();

    for (idx, path) in &files {
        let idx = *idx;
        let Ok(bytes) = std::fs::read(path) else {
            *skipped.entry("읽기 실패").or_default() += 1;
            continue;
        };
        docs += 1;
        let (tx, rx) = mpsc::channel();
        let doc_tmp = tmp.path().join(idx.to_string());
        let _ = std::fs::create_dir_all(&doc_tmp);
        let t = Instant::now();
        std::thread::spawn(move || {
            let r = std::panic::catch_unwind(move || run_doc(bytes, doc_tmp, use_pyhwp));
            let _ = tx.send(r);
        });
        let r = match rx.recv_timeout(Duration::from_secs(doc_secs)) {
            Ok(Ok(r)) => r,
            Ok(Err(_)) => {
                doc_panics += 1;
                failures.push(format!("#{idx}: 패닉"));
                eprintln!("#{idx}: 패닉");
                continue;
            }
            Err(_) => {
                // 그 스레드는 버린다(끝까지 돌지만 결과는 보지 않는다).
                doc_timeouts += 1;
                eprintln!("#{idx}: 시간 초과({doc_secs}초)");
                continue;
            }
        };
        if let Some(why) = r.skipped {
            *skipped.entry(why).or_default() += 1;
            eprintln!("#{idx}: 건너뜀({why})");
            continue;
        }
        let mut line = format!("#{idx} {}쪽 {}ms:", r.pages, t.elapsed().as_millis());
        let mut doc_failed = false;
        for (name, o) in SCENARIOS.iter().zip(&r.scenarios) {
            let key = match o {
                Outcome::Pass => "통과",
                Outcome::NotYet => "아직 안 됨",
                Outcome::NoTarget => "대상 없음",
                Outcome::NotPreservable => "보존 대상 아님",
                Outcome::EditRejected(_) => "편집 거절",
                Outcome::Fail(_) => "실패",
            };
            *per.entry(name).or_default().entry(key).or_default() += 1;
            match o {
                Outcome::Fail(why) => {
                    doc_failed = true;
                    failures.push(format!("#{idx} {name}: {why}"));
                    line.push_str(&format!(" {name}=실패({why})"));
                }
                Outcome::EditRejected(why) => line.push_str(&format!(" {name}=거절({why})")),
                Outcome::Pass => line.push_str(" ✓"),
                Outcome::NotYet => line.push_str(" ·"),
                Outcome::NoTarget => line.push_str(" -"),
                Outcome::NotPreservable => line.push_str(" ×"),
            }
        }
        if r.roundtrip_diff {
            roundtrip_docs += 1;
            line.push_str(" [rhwp 왕복 차이]");
        }
        if let Some(p) = r.pyhwp {
            *pyhwp.entry(p).or_default() += 1;
            line.push_str(&format!(" pyhwp={p}"));
        }
        eprintln!("{line}");
        if doc_failed {
            doc_fail += 1;
        } else {
            doc_pass += 1;
        }
    }

    eprintln!("==== 표본 관문 요약 ({}초) ====", started.elapsed().as_secs());
    eprintln!("돌린 문서 {docs} (찾은 hwp {total_found}, 순번 {skip}..{range_end}, 나눔 {shard:?})");
    eprintln!("문서 통과 {doc_pass}, 문서 실패 {doc_fail}, 시간 초과 {doc_timeouts}, 패닉 {doc_panics}");
    eprintln!("건너뜀 {:?}", skipped);
    eprintln!("rhwp 왕복 차이 문서 {roundtrip_docs}");
    for (name, m) in &per {
        eprintln!("  {name}: {m:?}");
    }
    if use_pyhwp {
        eprintln!("pyhwp(명령 10개 뒤 저장) {pyhwp:?}");
    } else {
        eprintln!("pyhwp: 건너뜀(hwp5proc 없음)");
    }
    for f in &failures {
        eprintln!("실패 {f}");
    }
    assert!(failures.is_empty(), "실패 {}건", failures.len());
}
