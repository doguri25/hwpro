//! ③ 자기 관문(M3a T10): hwp 표본에서 "단위 안 병합(①)만이면 잠기고 ③(덧붙은 값)을 켜면 열리는" 문단을 고쳐
//! 제품 길(apply → export_for_save → merge → verify_units → verify → 다시 열기)로 저장해 본다.
//!
//! `BITGEUL_CORPUS_DIR=<폴더> cargo test --release -p bitgeul-core --all-features --test ext_payload_gate -- --ignored --nocapture`
//!
//! 환경 변수: `BITGEUL_CORPUS_DIR`(없으면 바로 통과), `BITGEUL_CORPUS_SKIP`(앞에서 N개 건너뜀), `BITGEUL_CORPUS_LIMIT`
//! (N개만), `BITGEUL_CORPUS_SHARD`(`i/n`: 순번 % n == i만), `BITGEUL_CORPUS_DOC_SECS`(문서 하나 시간 한도, 기본 300초).
//!
//! 남의 문서이므로 이름·경로·내용을 찍지 않는다. 순번(정렬한 경로 순)과 숫자만 찍는다.
//!
//! 고르기: 기준(③ 켬)의 `Inner` 단위에서 `lock_at(.., Text)`이 거짓이고 ③을 끈 기준에서는 참인 문단(본문과 모든 깊이의 칸)을
//! 문서마다 3개까지, 서로 다른 단위 먼저, 칸 길 2 이상이 있으면 그것을 하나 넣는다.
//! 시나리오(칸 문단마다 새 엔진, 잠금 검사는 켠 채): 짧게(끝에 "가나"), 길게(끝에 80자), 지우기·바꾸기(컨트롤 자리가
//! 걸리지 않는 첫 두 글자, 바꾸기는 "검사"로. 그런 두 글자가 없으면 "대상 아님"), 탭 끝(끝에 "가<탭>나"), 탭 안(한가운데에 탭 하나),
//! 탭 지우기(받은 탭 하나. 없으면 "대상 아님"), 처음과 끝(끝에 "나", 처음에 "가").
//! 저장본의 덧붙은 값도 본다: 탭 아닌 컨트롤의 것은 모두 받은 파일의 것 그대로이고, 탭은 받은 값이 차례대로 남고 새 탭만 빈 값이어야
//! 한다(아니면 "값 다름". 글을 넣은 문단의 오른쪽 탭은 너비만 비어도 받은 값으로 본다). 탭 시나리오는 되돌린 저장본이 받은 파일과 바이트까지 같은지도 본다(탭 대신 글자를 쳤을 때는 같은데 탭이면
//! 다를 때만 "되돌림 다름". 글자여도 다른 문서는 rhwp가 필드 끝 표지의 글자 모양을 되돌리지 못하는 것이라 탭과 무관하다).
//! 기준(하나라도 어기면 실패): 안 열림·글 다름·Structure·Outside·값 다름·되돌림 다름·패닉 0. 병합 거절(why별)·PageCount·고칠 때 막음은
//! 센다.
#![cfg(feature = "testkit")]

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use bitgeul_core::engine::{DocEngine, INNER_TOP_TEXT};
use bitgeul_core::preserve::records::{cfb_streams, compressed, ext_payloads, parse_recs, plain, section_names, TAG_PARA_TEXT};
use bitgeul_core::preserve::{
    merge, text_walk, verify, verify_units, CaptureOptions, Need, ParaLock, PreserveBase, PreserveError,
    PreserveOptions, UnitLock, VerifyFailure,
};
use bitgeul_core::protocol::{CellStep, DocFormat, EditCmd, ErrorCode, TextPos};
use rhwp::model::control::Control;
use rhwp::model::paragraph::Paragraph;

const SCENARIOS: [&str; 8] = ["짧게", "길게", "지우기", "바꾸기", "탭 끝", "탭 안", "탭 지우기", "처음과 끝"];
/// 문서마다 고르는 칸 문단 수.
const PICK: usize = 3;
/// 80자.
const LONG: &str = "가나다라마바사아자차카타파하가나다라마바사아자차카타파하가나다라마바사아자차카타파하가나다라마바사아자차카타파하가나다라마바사아자차카타";

const INNER: CaptureOptions = CaptureOptions { inner: true, top_text: INNER_TOP_TEXT, ext_payload: false };
const EXT: CaptureOptions = CaptureOptions { inner: true, top_text: INNER_TOP_TEXT, ext_payload: true };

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

fn shard() -> Option<(usize, usize)> {
    std::env::var("BITGEUL_CORPUS_SHARD").ok().and_then(|v| {
        let (i, n) = v.split_once('/')?;
        Some((i.parse().ok()?, n.parse().ok()?)).filter(|(i, n)| *n > 0 && i < n)
    })
}

/// 시도 하나의 결과.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
enum Outcome {
    Pass,
    /// 쪽 수 검사(`PageCount`)만 다름(통과로 치지 않고 따로 센다. 기준 밖).
    PageCount,
    /// 고칠 때 `PART_LOCKED`.
    Blocked,
    /// 대상 아님(지우기·바꾸기에 쓸 두 글자가 없음).
    NoTarget,
    /// 편집 명령이 다른 까닭으로 거절됨.
    EditRejected(String),
    /// 병합 거절(`InnerConflict`의 why, 아니면 오류 이름).
    MergeFailed(String),
    /// 기준 항목.
    DoesNotOpen,
    TextDiff,
    Structure,
    Outside,
    /// 덧붙은 값이 받은 파일의 것이 아님(`kept`).
    Payload,
    /// 되돌린 저장본이 받은 파일과 다름.
    Undone,
    Panic,
    /// 그 밖의 실패(내보내기 실패 등).
    Other(String),
}

impl Outcome {
    fn criterion(&self) -> Option<&'static str> {
        match self {
            Outcome::DoesNotOpen => Some("안 열림"),
            Outcome::TextDiff => Some("글 다름"),
            Outcome::Structure => Some("Structure"),
            Outcome::Outside => Some("Outside"),
            Outcome::Payload => Some("값 다름"),
            Outcome::Undone => Some("되돌림 다름"),
            Outcome::Panic => Some("패닉"),
            _ => None,
        }
    }
}

#[derive(Debug, Default)]
struct DocResult {
    skipped: Option<&'static str>,
    /// 대상 칸 문단 수(고르기 전).
    candidates: usize,
    /// 고른 칸 문단마다 (칸 길 깊이, 시나리오 결과).
    picked: Vec<(usize, Vec<Outcome>)>,
}

/// 고를 칸 문단: 구역, 최상위 문단, 칸 길.
#[derive(Clone, Debug)]
struct Target {
    sec: u32,
    para: u32,
    cell: Vec<CellStep>,
}

/// `p` 아래 칸 문단마다(모든 깊이) 칸 길과 지도.
fn walk_cells<'a>(p: &'a ParaLock, path: &mut Vec<CellStep>, out: &mut Vec<(Vec<CellStep>, &'a ParaLock)>) {
    for (c, t) in p.controls.iter().enumerate() {
        let Some(t) = t else { continue };
        for (k, cell) in t.cells.iter().enumerate() {
            for (i, q) in cell.paras.iter().enumerate() {
                path.push(CellStep { control: c as u32, cell: k as u32, para: i as u32 });
                out.push((path.clone(), q));
                walk_cells(q, path, out);
                path.pop();
            }
        }
    }
}

/// ③을 켠 기준에서 열리고 끈 기준에서 잠긴 칸 문단들.
fn candidates(ext: &PreserveBase, inner: &PreserveBase) -> Vec<Target> {
    let mut out = Vec::new();
    for (s, units) in ext.locks.iter().enumerate() {
        for (i, l) in units.iter().enumerate() {
            let UnitLock::Inner(u) = l else { continue };
            let mut cells = vec![(Vec::new(), &u.root)];
            walk_cells(&u.root, &mut Vec::new(), &mut cells);
            for (path, _) in cells {
                let (s, i) = (s as u32, i as u32);
                if !ext.lock_at(s, i, &path, Need::Text) && inner.lock_at(s, i, &path, Need::Text) {
                    out.push(Target { sec: s, para: i, cell: path });
                }
            }
        }
    }
    out
}

/// 문서마다 `PICK`개까지: 서로 다른 단위 먼저, 칸 길 2 이상이 있으면 하나는 그것.
fn pick(cands: &[Target]) -> Vec<Target> {
    let mut out: Vec<Target> = Vec::new();
    if let Some(deep) = cands.iter().find(|t| t.cell.len() >= 2) {
        out.push(deep.clone());
    }
    for t in cands {
        if out.len() >= PICK {
            break;
        }
        if !out.iter().any(|x| x.sec == t.sec && x.para == t.para) {
            out.push(t.clone());
        }
    }
    for t in cands {
        if out.len() >= PICK {
            break;
        }
        if !out.iter().any(|x| x.sec == t.sec && x.para == t.para && x.cell == t.cell) {
            out.push(t.clone());
        }
    }
    out
}

/// 모형에서 칸 길이 가리키는 문단.
fn para_of<'a>(e: &'a DocEngine, t: &Target) -> Option<&'a Paragraph> {
    let mut p = e.core_for_test().document().sections.get(t.sec as usize)?.paragraphs.get(t.para as usize)?;
    for s in &t.cell {
        let Control::Table(tb) = p.controls.get(s.control as usize)? else { return None };
        p = tb.cells.get(s.cell as usize)?.paragraphs.get(s.para as usize)?;
    }
    Some(p)
}

fn at(t: &Target, offset: u32) -> TextPos {
    TextPos { section: t.sec, para: t.para, offset, cell: t.cell.clone() }
}

/// 시나리오의 명령들. 지우기·바꾸기는 컨트롤 자리가 `[a, a + 2]`에 없는 첫 두 글자.
fn commands(p: &Paragraph, t: &Target, scenario: usize) -> Option<Vec<EditCmd>> {
    let chars: Vec<char> = p.text.chars().collect();
    let len = chars.len() as u32;
    let ctrl: Vec<usize> = p.control_text_positions();
    let window = || (0..chars.len().saturating_sub(1)).find(|a| !ctrl.iter().any(|c| *a <= *c && *c <= a + 2));
    let ins = |offset: u32, text: &str| EditCmd::InsertText { at: at(t, offset), text: text.into() };
    Some(match scenario {
        0 => vec![ins(len, "가나")],
        1 => vec![ins(len, LONG)],
        2 => {
            let a = window()? as u32;
            vec![EditCmd::DeleteRange { from: at(t, a), to: at(t, a + 2) }]
        }
        4 => vec![ins(len, "가\t나")],
        5 if len > 0 => vec![ins(len / 2, "\t")],
        5 => return None,
        6 => {
            let a = chars.iter().position(|c| *c == '\t')? as u32;
            vec![EditCmd::DeleteRange { from: at(t, a), to: at(t, a + 1) }]
        }
        7 => vec![ins(len, "나"), ins(0, "가")],
        _ => {
            let a = window()?;
            let expect: String = chars[a..a + 2].iter().collect();
            let a = a as u32;
            vec![EditCmd::ReplaceRange { start: at(t, a), end: at(t, a + 2), text: "검사".into(), expect }]
        }
    })
}

/// 모든 구역의 덧붙은 값: 탭 것과, 나머지 컨트롤 글자의 (코드, 값).
type Payloads = (Vec<Vec<u8>>, Vec<(u16, Vec<u8>)>);

fn payloads(b: &[u8]) -> Option<Payloads> {
    let streams = cfb_streams(b).ok()?;
    let zipped = compressed(&streams).ok()?;
    let mut out = Payloads::default();
    for name in section_names(&streams).ok()? {
        let sec = plain(&streams, &name, zipped).ok()?;
        for r in parse_recs(&sec).ok()?.iter().filter(|r| r.tag == TAG_PARA_TEXT) {
            let body = &sec[r.body..r.end];
            for (c, at) in ext_payloads(body)? {
                match c {
                    9 => out.0.push(body[at].to_vec()),
                    _ => out.1.push((c, body[at].to_vec())),
                }
            }
        }
    }
    Some(out)
}

/// 저장본의 덧붙은 값이 받은 파일의 것인가(머리 주석).
fn kept(o: &[u8], x: &[u8], scenario: usize) -> bool {
    let (Some(o), Some(x)) = (payloads(o), payloads(x)) else { return false };
    // 받은 값 `o` 그대로이거나, 오른쪽 탭(종류 2)의 너비만 빈 것.
    let is = |o: &Vec<u8>, x: &Vec<u8>| o == x || (x[..4] == [0; 4] && x[5] == 2 && o[4..] == x[4..]);
    let all = |o: &[Vec<u8>], x: &[Vec<u8>]| o.len() == x.len() && o.iter().zip(x).all(|(o, x)| is(o, x));
    // `a`에서 하나를 뺀 것이 `b`인 자리.
    let without = |a: &[Vec<u8>], i: usize| [&a[..i], &a[i + 1..]].concat();
    let tabs = match scenario {
        0 | 1 | 7 => all(&o.0, &x.0),
        4 | 5 => (0..x.0.len()).any(|i| x.0[i].iter().all(|b| *b == 0) && all(&o.0, &without(&x.0, i))),
        6 => (0..o.0.len()).any(|i| all(&without(&o.0, i), &x.0)),
        _ => {
            let mut had = o.0.iter();
            x.0.iter().all(|v| had.any(|h| is(h, v)))
        }
    };
    tabs && o.1 == x.1
}

fn merge_why(e: &PreserveError) -> String {
    match e {
        PreserveError::InnerConflict { why, .. } => (*why).to_string(),
        PreserveError::Parse(_) => "Parse".into(),
        PreserveError::NewSection => "NewSection".into(),
        PreserveError::UnitCount { .. } => "UnitCount".into(),
        PreserveError::HeaderChanged => "HeaderChanged".into(),
        PreserveError::Unsupported => "Unsupported".into(),
        PreserveError::Locked { .. } => "Locked".into(),
    }
}

/// 시도 하나(새 엔진, ③ 켬, 잠금 검사 켬).
fn attempt(o: &[u8], t: &Target, scenario: usize) -> Outcome {
    let mut e = match DocEngine::open(o) {
        Ok(e) => e,
        Err(err) => return Outcome::Other(format!("열기 {:?}", err.code)),
    };
    e.set_capture_options_for_test(EXT);
    let Some(p) = para_of(&e, t) else { return Outcome::Other("모형 문단 없음".into()) };
    let Some(cmds) = commands(p, t, scenario) else { return Outcome::NoTarget };
    match e.apply(&cmds, 0) {
        Ok(_) => {}
        Err(err) if err.code == ErrorCode::PartLocked => return Outcome::Blocked,
        Err(err) => return Outcome::EditRejected(format!("{:?}", err.code)),
    }
    let snap = match e.export_for_save() {
        Ok(s) => s,
        Err(err) => return Outcome::Other(format!("내보내기 {:?}", err.code)),
    };
    let out = match merge(&snap.base, &snap.r1, &snap.journal, &PreserveOptions::default()) {
        Ok((out, _)) => out,
        Err(err) => return Outcome::MergeFailed(merge_why(&err)),
    };
    match verify_units(&snap.base, &out, &snap.r1, &snap.journal) {
        Ok(()) => {}
        Err(VerifyFailure::Structure { .. }) => return Outcome::Structure,
        Err(VerifyFailure::Outside { .. }) => return Outcome::Outside,
        Err(other) => return Outcome::Other(format!("단위 검사 {other:?}")),
    }
    let page = match verify(&out, &snap.r1, &snap.text, &snap.pictures, &snap.shapes) {
        Ok(_) => false,
        Err(VerifyFailure::PageCount { .. }) => true,
        Err(VerifyFailure::DoesNotOpen) => return Outcome::DoesNotOpen,
        Err(VerifyFailure::Text { .. }) => return Outcome::TextDiff,
        Err(other) => return Outcome::Other(format!("검증 {other:?}")),
    };
    let reopened = match DocEngine::open(&out) {
        Ok(r) => r,
        Err(_) => return Outcome::DoesNotOpen,
    };
    if text_walk(reopened.core_for_test()) != snap.text {
        return Outcome::TextDiff;
    }
    if !kept(o, &out, scenario) {
        return Outcome::Payload;
    }
    let undone = |e: &mut DocEngine| {
        e.undo(1_000).is_ok() && e.export_for_save().ok().and_then(|s| s.merged().ok()).is_some_and(|x| x == o)
    };
    if (4..7).contains(&scenario) && !undone(&mut e) {
        let Some(EditCmd::InsertText { at, text }) = cmds.into_iter().next() else { return Outcome::Undone };
        let plain = EditCmd::InsertText { at, text: text.replace('\t', "다") };
        if DocEngine::open(o).is_ok_and(|mut e| e.apply(&[plain], 0).is_ok() && undone(&mut e)) {
            return Outcome::Undone;
        }
    }
    if page {
        Outcome::PageCount
    } else {
        Outcome::Pass
    }
}

fn base_with(o: &[u8], opt: CaptureOptions) -> Option<std::sync::Arc<PreserveBase>> {
    let mut e = DocEngine::open(o).ok()?;
    e.set_capture_options_for_test(opt);
    e.ensure_base_for_test().ok()
}

fn run_doc(o: Vec<u8>) -> DocResult {
    let mut r = DocResult::default();
    let e = match DocEngine::open(&o) {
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
    if e.format() != DocFormat::Hwp {
        r.skipped = Some("hwp 아님");
        return r;
    }
    drop(e);
    let (Some(ext), Some(inner)) = (base_with(&o, EXT), base_with(&o, INNER)) else {
        r.skipped = Some("기준 없음(보기만)");
        return r;
    };
    let cands = candidates(&ext, &inner);
    r.candidates = cands.len();
    for t in pick(&cands) {
        let outs = (0..SCENARIOS.len())
            .map(|s| {
                std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| attempt(&o, &t, s))).unwrap_or(Outcome::Panic)
            })
            .collect();
        r.picked.push((t.cell.len(), outs));
    }
    r
}

#[test]
#[ignore = "③ 자기 관문: BITGEUL_CORPUS_DIR가 있을 때 --ignored로 돌린다"]
fn ext_payload_gate() {
    let Some(dir) = std::env::var_os("BITGEUL_CORPUS_DIR") else {
        eprintln!("BITGEUL_CORPUS_DIR 없음: 건너뜀");
        return;
    };
    let mut files = Vec::new();
    collect(Path::new(&dir), &mut files);
    files.sort();
    let found = files.len();
    let sh = shard();
    let skip = env_usize("BITGEUL_CORPUS_SKIP").unwrap_or(0);
    let files: Vec<(usize, PathBuf)> = files
        .into_iter()
        .enumerate()
        .skip(skip)
        .take(env_usize("BITGEUL_CORPUS_LIMIT").unwrap_or(usize::MAX))
        .filter(|(i, _)| sh.is_none_or(|(k, n)| i % n == k))
        .collect();
    eprintln!("hwp {found}개 중 {}개를 돌림(앞 {skip}개 건너뜀, 나눔 {sh:?})", files.len());
    let doc_secs = env_usize("BITGEUL_CORPUS_DOC_SECS").unwrap_or(300) as u64;
    let started = Instant::now();

    let mut seen = 0usize;
    let mut skipped: BTreeMap<&str, usize> = BTreeMap::new();
    let mut doc_timeouts = 0usize;
    let mut with_target = 0usize;
    let mut cand_total = 0usize;
    let mut picked = 0usize;
    let mut deep = 0usize;
    let mut per: BTreeMap<&str, BTreeMap<String, usize>> = BTreeMap::new();
    let mut merge_why: BTreeMap<String, usize> = BTreeMap::new();
    let mut page_count = 0usize;
    let mut crit: BTreeMap<&str, usize> =
        ["안 열림", "글 다름", "Structure", "Outside", "값 다름", "되돌림 다름", "패닉"].into_iter().map(|k| (k, 0)).collect();
    let mut failures: Vec<String> = Vec::new();

    for (i, path) in files {
        let label = format!("#{i}");
        let Ok(bytes) = std::fs::read(&path) else {
            *skipped.entry("읽기 실패").or_default() += 1;
            continue;
        };
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let r = std::panic::catch_unwind(move || run_doc(bytes));
            let _ = tx.send(r);
        });
        let r = match rx.recv_timeout(Duration::from_secs(doc_secs)) {
            Ok(Ok(r)) => r,
            Ok(Err(_)) => {
                *crit.entry("패닉").or_default() += 1;
                failures.push(format!("{label}: 문서 패닉"));
                continue;
            }
            Err(_) => {
                doc_timeouts += 1;
                eprintln!("{label}: 시간 초과({doc_secs}초)");
                continue;
            }
        };
        if let Some(why) = r.skipped {
            *skipped.entry(why).or_default() += 1;
            continue;
        }
        seen += 1;
        cand_total += r.candidates;
        if r.candidates == 0 {
            continue;
        }
        with_target += 1;
        let mut line = format!("{label} 대상 {}:", r.candidates);
        for (k, (depth, outs)) in r.picked.iter().enumerate() {
            picked += 1;
            if *depth >= 2 {
                deep += 1;
            }
            line.push_str(&format!(" [{k} 깊이 {depth}"));
            for (s, o) in SCENARIOS.iter().zip(outs) {
                let key = match o {
                    Outcome::Pass => "통과".to_string(),
                    Outcome::PageCount => "PageCount".to_string(),
                    Outcome::Blocked => "고칠 때 막음".to_string(),
                    Outcome::NoTarget => "대상 아님".to_string(),
                    Outcome::EditRejected(c) => format!("편집 거절({c})"),
                    Outcome::MergeFailed(w) => format!("병합 거절({w})"),
                    Outcome::Other(w) => format!("그 밖({w})"),
                    c => c.criterion().unwrap_or("?").to_string(),
                };
                if let Outcome::MergeFailed(w) = o {
                    *merge_why.entry(w.clone()).or_default() += 1;
                }
                if *o == Outcome::PageCount {
                    page_count += 1;
                }
                if let Some(c) = o.criterion() {
                    *crit.entry(c).or_default() += 1;
                    failures.push(format!("{label} 단위 {k} {s}: {c}"));
                }
                line.push_str(&format!(" {s}={key}"));
                *per.entry(s).or_default().entry(key).or_default() += 1;
            }
            line.push(']');
        }
        eprintln!("{line}");
    }

    eprintln!("==== ③ 자기 관문 요약 ({}초) ====", started.elapsed().as_secs());
    eprintln!("본 hwp 문서 {seen}, 건너뜀 {skipped:?}, 시간 초과 {doc_timeouts}");
    eprintln!("대상 문단이 있는 문서 {with_target}, 대상 칸 문단(고르기 전) {cand_total}");
    eprintln!("고른 문단 {picked}(칸 길 2 이상 {deep})");
    for s in SCENARIOS {
        let m = per.get(s).cloned().unwrap_or_default();
        eprintln!("  {s}: 통과 {} / {m:?}", m.get("통과").copied().unwrap_or(0));
    }
    eprintln!("병합 거절(why별) {merge_why:?}");
    eprintln!("PageCount 다름 {page_count}");
    eprintln!("기준 항목 {crit:?}");
    for f in &failures {
        eprintln!("실패 {f}");
    }
    assert!(failures.is_empty(), "기준 실패 {}건", failures.len());
}
