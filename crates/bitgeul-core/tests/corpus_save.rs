//! 표본 관문: 남의 hwp 표본마다 시나리오 7개로 고친 뒤 보존 저장(T7), hwpx는 testkit hwpx + 표본 hwpx(T10).
//!
//! `BITGEUL_CORPUS_DIR=<폴더> cargo test --release -p bitgeul-core --all-features --test corpus_save -- --ignored --nocapture`
//! (hwp만: `corpus_save_scenarios`, hwpx만: `corpus_hwpx_gate`, 용지 바꾸기: `corpus_page_setup`, 저장이 거절되는 문서 재기:
//! `corpus_save_refused`)
//!
//! 환경 변수: `BITGEUL_CORPUS_DIR`(없으면 바로 통과), `BITGEUL_CORPUS_SKIP`(앞에서 N개 건너뜀),
//! `BITGEUL_CORPUS_LIMIT`(N개만), `BITGEUL_CORPUS_SHARD`(`i/n`: 순번 % n == i만), `BITGEUL_CORPUS_DOC_SECS`(문서 하나 시간 한도, 기본 300초),
//! `BITGEUL_GATE_ONLY`(쉼표로 나눈 순번 목록: 있으면 SKIP·LIMIT·SHARD보다 앞서 그 순번의 문서만 돈다).
//! `corpus_save_refused`만 보는 것: `BITGEUL_GATE_FORMATS`(기본 `hwp,hwpx`), `BITGEUL_GATE_SCENES`(쉼표로 나눈 장면 이름, 기본 전부),
//! `BITGEUL_GATE_SPOTS`(본문과 표 칸에서 저마다 고쳐 보는 자리 수, 기본 1 = 관문의 자리만).
//! `hwp5proc`(pyhwp)가 `PATH`에 있으면 "명령 10개 뒤 저장" 결과를 `hwp5proc xml`로 열어 본다(60초 한도).
//!
//! 남의 문서이므로 이름·경로·내용을 찍지 않는다. 순번(정렬한 경로 순)과 숫자만 찍는다.
//!
//! T10b: 시나리오 대상은 잠기지 않은 문단에서만 고른다(`PreserveBase::unit_open`). 글 조건에 맞는 문단은 있는데 모두
//! 잠겼으면 "모두 잠김"으로 "대상 없음"과 따로 센다. 기준을 만들 수 없거나 문단이 모두 잠겨 첫 고침에서 보기만으로
//! 바뀌는 문서는 "건너뜀(보기만으로 바뀜)". 시나리오 "잠긴 단위"는 잠긴 문단에 넣기를 해 `PART_LOCKED`를 받고,
//! 그 뒤 저장한 바이트가 원본과 같아야 통과다.
//!
//! 시나리오 통과 기준: (1*) 고치지 않은 단위 보존(줄 배치만 다른 것 허용), DocInfo = O, 새 스트림 없음,
//! 레코드 아닌 스트림 같음, `verify` 통과. R1 자신을 다시 연 쪽 수가 메모리 쪽 수와 다르면 "rhwp 왕복 차이"로
//! 따로 세고 실패로 치지 않는다. 배포용·HWP 3.0·열기 실패는 건너뜀. 엔진이 아직 못 하는 시나리오
//! (칸 넣기·되돌리기가 합쳐지기 전)는 "아직 안 됨"으로 따로 센다.
//! 검증의 그림 다름(`VerifyFailure::Pictures`: 글만 고쳤는데 그림 바이트가 달라짐)은 실패 글에 "기준 위반: 그림 다름"을
//! 달고 요약에서 따로 센다(M3c T7).
#![cfg(feature = "testkit")]

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use bitgeul_core::engine::{DocEngine, EngineError};
use bitgeul_core::preserve::{Need, PreserveBase};
use bitgeul_core::preserve::records::{cfb_streams, compressed, plain, section_names, unit_hash, unit_slices};
use bitgeul_core::preserve::hwpx::{section_paths, section_prefix, top_units, unit_hash as xml_unit_hash};
use bitgeul_core::preserve::{merge, precheck, verify, BaseFormat, PreserveError, PreserveOptions, VerifyFailure};
use bitgeul_core::protocol::{CellStep, DocFormat, EditCmd, ErrorCode, NotEditableReason, TextPos};
use rhwp::model::control::Control;
use rhwp::model::paragraph::Paragraph;

const SCENARIOS: [&str; 8] =
    ["넣기", "범위 지우기", "나누기", "합치기", "칸 넣기", "명령 10개", "넣기3·undo1", "잠긴 단위"];
const PYHWP_SECS: u64 = 60;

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

/// 시나리오 하나의 결과.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Outcome {
    Pass,
    /// 엔진이 아직 못 하는 동작(unsupported·되돌릴 것 없음).
    NotYet,
    /// 대상 문단·표가 없음.
    NoTarget,
    /// 글 조건에 맞는 대상은 있는데 모두 잠김(T10b).
    AllLocked,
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
    /// O에 `/RhwpLineSegTags`가 있음, 저장한 시나리오 가운데 그 스트림에 덧붙음이 있던 수.
    tags_stream: bool,
    tags_extended: usize,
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

/// 대상 찾기 결과.
#[derive(Clone, Copy)]
enum Pick<T> {
    Found(T),
    /// 조건에 맞는 것이 없음.
    None,
    /// 조건에 맞는 것은 있는데 모두 잠김.
    AllLocked,
}

/// 본문 대상: 첫 문단이 아니고 글이 6자 이상이며 그 문단과 앞 문단이 잠기지 않은 문단들의 가운데(스파이크 m2a와
/// 같은 규칙에 잠김 조건을 더함), 그 앞의 다른 (잠기지 않은) 문단 하나.
fn body_targets(e: &DocEngine, base: &PreserveBase) -> Pick<(Target, Option<Target>)> {
    let mut cands = Vec::new();
    let mut any = false;
    for (s, sec) in e.core_for_test().document().sections.iter().enumerate() {
        for (p, para) in sec.paragraphs.iter().enumerate() {
            let n = para.text.chars().count();
            if n > 5 && p > 0 {
                any = true;
                let (s, p) = (s as u32, p as u32);
                if base.unit_open(s, p) && base.unit_open(s, p - 1) {
                    cands.push(Target { sec: s, para: p, len: n as u32 });
                }
            }
        }
    }
    let Some(main) = cands.get(cands.len() / 2).copied() else {
        return if any { Pick::AllLocked } else { Pick::None };
    };
    let other = cands[..cands.len() / 2].iter().rev().find(|t| t.sec == main.sec && t.para + 1 < main.para).copied();
    Pick::Found((main, other))
}

/// 표 대상: 잠기지 않은 문단에 든 첫 표의 칸 0 문단 0.
fn table_target(e: &DocEngine, base: &PreserveBase) -> Pick<(u32, u32, u32)> {
    let mut any = false;
    for (s, sec) in e.core_for_test().document().sections.iter().enumerate() {
        for (p, para) in sec.paragraphs.iter().enumerate() {
            for (ci, c) in para.controls.iter().enumerate() {
                if let Control::Table(t) = c {
                    if t.cells.first().is_some_and(|c| !c.paragraphs.is_empty()) {
                        any = true;
                        if base.unit_open(s as u32, p as u32) {
                            return Pick::Found((s as u32, p as u32, ci as u32));
                        }
                    }
                }
            }
        }
    }
    if any {
        Pick::AllLocked
    } else {
        Pick::None
    }
}

/// 잠긴 문단 하나(구역, 문단): 자기 글이 잠긴 첫 최상위 문단. M3a부터 통째로 열리지 않은 단위(`Inner`)도 최상위
/// 문단 글은 열릴 수 있으므로(②) `unit_open`이 아니라 `lock_at(.., Text)`로 고른다.
fn locked_target(e: &DocEngine, base: &PreserveBase) -> Option<(u32, u32)> {
    for (s, sec) in e.core_for_test().document().sections.iter().enumerate() {
        for p in 0..sec.paragraphs.len() {
            let (s, p) = (s as u32, p as u32);
            if base.paras.get(s as usize).is_some_and(|n| (p as usize) < *n) && base.lock_at(s, p, &[], Need::Text) {
                return Some((s, p));
            }
        }
    }
    None
}

/// "잠긴 단위" 시나리오: 잠긴 문단에 넣기 → `PART_LOCKED`, 문서 그대로, 그 뒤 저장한 바이트 = O.
fn locked_scenario(o: &[u8], at: Option<(u32, u32)>) -> Outcome {
    let Some((s, p)) = at else { return Outcome::NoTarget };
    let mut e = match DocEngine::open(o) {
        Ok(e) => e,
        Err(err) => return Outcome::Fail(format!("다시 열기 {:?}", err.code)),
    };
    match e.apply(&[ins(s, p, 0, "가")], 0) {
        Ok(_) => return Outcome::Fail("잠긴 문단이 고쳐짐".into()),
        Err(err) if err.code == ErrorCode::PartLocked => {}
        Err(err) => return Outcome::Fail(format!("잠긴 문단 거절 코드 {:?}", err.code)),
    }
    if e.revision() != 0 {
        return Outcome::Fail("거절 뒤 수정 번호가 바뀜".into());
    }
    let snap = match e.export_for_save() {
        Ok(x) => x,
        Err(err) => return Outcome::Fail(format!("내보내기 {:?}", err.code)),
    };
    match merge(&snap.base, &snap.r1, &snap.journal, &PreserveOptions::default()) {
        Ok((out, _)) if out == o => Outcome::Pass,
        Ok(_) => Outcome::Fail("거절 뒤 저장 ≠ O".into()),
        Err(err) => Outcome::Fail(format!("병합 {err:?}").chars().take(80).collect()),
    }
}

struct Saved {
    out: Vec<u8>,
    r1: Vec<u8>,
    /// 구역마다 지도(None이면 항등).
    maps: Vec<Option<Vec<Option<u32>>>>,
    text: Vec<String>,
    pictures: Vec<bitgeul_core::preserve::PictureHash>,
    shapes: bitgeul_core::preserve::FormatExpect,
    mem_pages: u32,
}

/// 한 시나리오: 새로 열고 → `edit` → 저장 한 벌 → 병합. 원본 문단 중 고친 것은 `edited`(구역, 원본 번호).
fn run_scenario(
    bytes: &[u8],
    hwpx: bool,
    edit: impl FnOnce(&mut DocEngine) -> Result<Option<()>, EngineError>,
) -> Result<Saved, Outcome> {
    let mut e = DocEngine::open(bytes).map_err(|err| Outcome::Fail(format!("다시 열기 {:?}", err.code)))?;
    if hwpx && e.editability().reason == Some(NotEditableReason::HwpxNotReady) {
        // HWPX_EDITABLE이 꺼져 있어도 관문은 편집해 본다(열 때 검사는 run_doc이 먼저 했다).
        e.force_editable_for_test();
    }
    match edit(&mut e) {
        Ok(Some(())) => {}
        Ok(None) => return Err(Outcome::NotYet),
        Err(err) if is_unsupported(&err) => return Err(Outcome::NotYet),
        Err(err) => return Err(Outcome::EditRejected(format!("{:?}", err.code))),
    }
    let snap = e.export_for_save().map_err(|err| Outcome::Fail(format!("내보내기 {:?}", err.code)))?;
    let (out, _) = match merge(&snap.base, &snap.r1, &snap.journal, &PreserveOptions::default()) {
        Ok(x) => x,
        // hwpx는 열 때 검사를 통과한 문서만 고치므로 병합 거절도 실패다.
        Err(err) if hwpx => return Err(Outcome::Fail(format!("병합 거절 {err:?}").chars().take(80).collect())),
        Err(PreserveError::Unsupported) => return Err(Outcome::NotPreservable),
        Err(err) => return Err(Outcome::Fail(format!("병합 {err:?}").chars().take(80).collect())),
    };
    let n = e.core_for_test().document().sections.len() as u32;
    let maps = (0..n).map(|s| snap.journal.section(s).map(<[Option<u32>]>::to_vec)).collect();
    Ok(Saved { out, r1: snap.r1, maps, text: snap.text, pictures: snap.pictures, shapes: snap.shapes, mem_pages: e.page_count() })
}

/// rhwp 줄 배치 표지 스트림(rhwp 0.9.2 `model/line_seg_tags.rs`: 머리 `RHWPLT01` 뒤에 구역 다이제스트(SHA-256)
/// 32바이트씩). 보존 병합은 O에 이 스트림이 있으면 갈아 쓴 구역의 다이제스트를 O 바이트 뒤에 덧붙인다
/// (`preserve/hwp.rs` `merge`).
const LINE_SEG_TAGS: &str = "/RhwpLineSegTags";
const LINE_SEG_TAG_LEN: usize = 32;

/// 레코드 아닌 스트림(`/DocInfo`·`/BodyText/Section*` 말고): 새 스트림·빠진 스트림이 없고 모두 O와 바이트까지 같다.
/// 예외 하나: O에 있던 `/RhwpLineSegTags`는 O 바이트로 시작하고, 늘어난 길이가 항목(32바이트)의 배수이며, 늘어난
/// 항목 수가 갈아 쓴 구역 수(`rewritten`) 이하면 같다고 본다. 덧붙은 항목 수를 돌려준다.
fn other_streams_same(
    so: &BTreeMap<String, Vec<u8>>,
    sx: &BTreeMap<String, Vec<u8>>,
    rewritten: usize,
) -> Result<usize, String> {
    if let Some(n) = sx.keys().find(|n| !so.contains_key(*n)) {
        return Err(format!("새 스트림({})", n.len()));
    }
    if so.keys().any(|n| !sx.contains_key(n)) {
        return Err("스트림이 빠짐".into());
    }
    let mut added = 0;
    for (n, v) in so {
        if n == "/DocInfo" || n.starts_with("/BodyText/Section") || &sx[n] == v {
            continue;
        }
        let tail = if n == LINE_SEG_TAGS { sx[n].strip_prefix(v.as_slice()) } else { None };
        match tail.map(|t| (t.len() % LINE_SEG_TAG_LEN, t.len() / LINE_SEG_TAG_LEN)) {
            Some((0, k)) if k <= rewritten => added += k,
            _ => return Err("레코드 아닌 스트림이 다름".into()),
        }
    }
    Ok(added)
}

/// 검증의 그림 다름(`VerifyFailure::Pictures`): 글만 고쳤는데 그림 바이트가 달라진 것. 다른 실패와 따로 센다(기준 위반).
const PICTURES_CRITERION: &str = "기준 위반: 그림 다름";

/// 통과 기준 검사 결과: rhwp 왕복 차이, 표지 스트림에 덧붙은 항목 수.
#[derive(Debug, Default, Clone, Copy)]
struct Checked {
    roundtrip: bool,
    tags_added: usize,
}

/// 통과 기준 검사. `edited` 원본 문단(구역, 번호)은 단위 보존 검사에서 뺀다.
fn check(o: &[u8], saved: &Saved, edited: &BTreeSet<(u32, u32)>) -> Result<Checked, String> {
    let so = cfb_streams(o).map_err(|e| format!("O {e}"))?;
    let sx = cfb_streams(&saved.out).map_err(|e| format!("출력 {e}"))?;
    let (co, cx) = (compressed(&so).unwrap_or(false), compressed(&sx).unwrap_or(false));
    // 새 스트림 없음, 레코드 아닌 스트림 같음(표지 덧붙임만 예외).
    let rewritten = so.iter().filter(|(n, v)| n.starts_with("/BodyText/Section") && sx.get(*n) != Some(v)).count();
    let tags_added = other_streams_same(&so, &sx, rewritten)?;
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
    let roundtrip = match verify(&saved.out, &saved.r1, &saved.text, &saved.pictures, &saved.shapes) {
        Ok(r) => r.r1_page_count != saved.mem_pages,
        Err(VerifyFailure::PageCount { r1, .. }) if r1 != saved.mem_pages => true,
        Err(VerifyFailure::Pictures { index }) => return Err(format!("{PICTURES_CRITERION} {index}")),
        Err(f) => return Err(format!("검증 {f:?}")),
    };
    Ok(Checked { roundtrip, tags_added })
}

#[allow(clippy::too_many_arguments)]
fn scenario(
    o: &[u8],
    hwpx: bool,
    name: &str,
    t: Target,
    other: Option<Target>,
    table: Option<(u32, u32, u32)>,
) -> (Outcome, Option<Vec<u8>>, Checked) {
    let s = t.sec;
    let p = t.para;
    let mut edited: BTreeSet<(u32, u32)> = [(s, p)].into();
    let result = match name {
        "넣기" => run_scenario(o, hwpx, |e| e.apply(&[ins(s, p, t.len / 2, "가")], 0).map(|_| Some(()))),
        "범위 지우기" => run_scenario(o, hwpx, |e| {
            let cmd = EditCmd::DeleteRange { from: pos(s, p, 1), to: pos(s, p, t.len.min(4)) };
            e.apply(&[cmd], 0).map(|_| Some(()))
        }),
        "나누기" => run_scenario(o, hwpx, |e| e.apply(&[EditCmd::SplitParagraph { at: pos(s, p, t.len / 2) }], 0).map(|_| Some(()))),
        "합치기" => {
            edited.insert((s, p - 1));
            run_scenario(o, hwpx, |e| e.apply(&[EditCmd::JoinWithPrevious { at: pos(s, p, 0) }], 0).map(|_| Some(())))
        }
        "칸 넣기" => {
            let Some((ts, tp, ci)) = table else { return (Outcome::NoTarget, None, Checked::default()) };
            edited = [(ts, tp)].into();
            let at = TextPos { section: ts, para: tp, offset: 0, cell: vec![CellStep { control: ci, cell: 0, para: 0 }] };
            run_scenario(o, hwpx, |e| e.apply(&[EditCmd::InsertText { at, text: "가".into() }], 0).map(|_| Some(())))
        }
        "명령 10개" => {
            if let Some(q) = other {
                edited.insert((q.sec, q.para));
            }
            run_scenario(o, hwpx, |e| {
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
        "넣기3·undo1" => run_scenario(o, hwpx, |e| {
            for i in 0..3u32 {
                e.apply(&[ins(s, p, i * 2, "가")], u64::from(i) * 5000)?;
            }
            Ok(e.undo(20_000)?.map(|_| ()))
        }),
        _ => unreachable!(),
    };
    let checked = |saved: &Saved| {
        if hwpx {
            check_hwpx(o, saved, &edited).map(|roundtrip| Checked { roundtrip, tags_added: 0 })
        } else {
            check(o, saved, &edited)
        }
    };
    match result {
        Err(outcome) => (outcome, None, Checked::default()),
        Ok(saved) => match checked(&saved) {
            Ok(c) => (Outcome::Pass, Some(saved.out), c),
            Err(why) => (Outcome::Fail(why), None, Checked::default()),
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
    r.tags_stream = cfb_streams(&bytes).is_ok_and(|s| s.contains_key(LINE_SEG_TAGS));
    // 확장자와 실제 형식이 다를 수 있다(`.hwp` 이름의 hwpx). 검사는 실제 형식으로 한다.
    let hwpx = e.format() == DocFormat::Hwpx;
    if hwpx {
        // 열 때 검사(HWPX_EDITABLE이 켜져 있으면 엔진이 이미 한 것과 같다)에 걸린 문서는 보기만 열린다.
        if let Err(err) = precheck(BaseFormat::Hwpx, &bytes) {
            r.skipped = Some(match err {
                PreserveError::Parse(_) => "열 때 거름(구조)",
                _ => "열 때 거름(기타)",
            });
            return r;
        }
    }
    let ready = e.editability().reason == Some(NotEditableReason::HwpxNotReady) && hwpx;
    if !e.editability().editable && !ready {
        r.skipped = Some("고칠 수 없음(옛 형식 등)");
        return r;
    }
    // 첫 고침 때와 같이 병합 기준을 만든다. 못 만들거나 문단이 모두 잠기면 보기만으로 바뀐다.
    let mut e = e;
    if ready {
        e.force_editable_for_test();
    }
    let base = match e.ensure_base_for_test() {
        Ok(b) => b,
        Err(_) => {
            r.skipped = Some("보기만으로 바뀜(기준 없음·모두 잠김)");
            return r;
        }
    };
    let targets = body_targets(&e, &base);
    let table = table_target(&e, &base);
    let locked = locked_target(&e, &base);
    drop(e);
    let mut ten_out = None;
    for name in SCENARIOS {
        let none = Checked::default();
        let (outcome, out, c) = match (name, targets) {
            ("잠긴 단위", _) => (locked_scenario(&bytes, locked), None, none),
            ("칸 넣기", _) => match (table, targets) {
                (Pick::Found(tb), Pick::Found((t, o))) => scenario(&bytes, hwpx, name, t, o, Some(tb)),
                (Pick::Found(tb), _) => scenario(&bytes, hwpx, name, Target { sec: 0, para: 1, len: 0 }, None, Some(tb)),
                (Pick::AllLocked, _) => (Outcome::AllLocked, None, none),
                (Pick::None, _) => (Outcome::NoTarget, None, none),
            },
            (_, Pick::Found((t, o))) => scenario(&bytes, hwpx, name, t, o, None),
            (_, Pick::AllLocked) => (Outcome::AllLocked, None, none),
            (_, Pick::None) => (Outcome::NoTarget, None, none),
        };
        r.roundtrip_diff |= c.roundtrip;
        r.tags_extended += usize::from(c.tags_added > 0);
        if name == "명령 10개" {
            ten_out = out;
        }
        r.scenarios.push(outcome);
    }
    if use_pyhwp && !hwpx {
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

/// hwpx 통과 기준 검사: 항목 이름·순서·압축 방식 = O, 구역 XML 말고 모든 항목이 압축된 바이트까지 O와 같음
/// (머리 정보 포함), 고치지 않은 최상위 문단 단위 보존(줄 배치만 다른 것 허용), `verify` 통과.
/// R1 자신을 다시 연 쪽 수가 메모리 쪽 수와 다르면 왕복 차이(`Ok(true)`).
fn check_hwpx(o: &[u8], saved: &Saved, edited: &BTreeSet<(u32, u32)>) -> Result<bool, String> {
    use std::io::{Cursor, Read};
    let raw = |b: &[u8]| -> Result<Vec<(String, zip::CompressionMethod, Vec<u8>)>, String> {
        let mut z = zip::ZipArchive::new(Cursor::new(b)).map_err(|e| format!("zip {e}"))?;
        (0..z.len())
            .map(|i| {
                let mut f = z.by_index_raw(i).map_err(|e| format!("zip {e}"))?;
                let mut v = Vec::new();
                f.read_to_end(&mut v).map_err(|e| format!("zip {e}"))?;
                Ok((f.name().map_err(|e| e.to_string())?.into_owned(), f.compression(), v))
            })
            .collect()
    };
    let text = |b: &[u8], name: &str| -> Result<String, String> {
        let mut z = zip::ZipArchive::new(Cursor::new(b)).map_err(|e| format!("zip {e}"))?;
        let mut v = String::new();
        z.by_name(name).map_err(|e| format!("{e}"))?.read_to_string(&mut v).map_err(|e| format!("{e}"))?;
        Ok(v)
    };
    let (eo, ex) = (raw(o)?, raw(&saved.out)?);
    if eo.iter().map(|e| (&e.0, e.1)).ne(ex.iter().map(|e| (&e.0, e.1))) {
        return Err("항목 이름·순서·압축 방식이 다름".into());
    }
    let sections = section_paths(o).map_err(|e| format!("O {e}"))?;
    for (a, b) in eo.iter().zip(&ex) {
        if a.2 != b.2 && !sections.contains(&a.0) {
            return Err(if a.0 == "Contents/header.xml" { "header ≠ O".into() } else { "구역 밖 항목이 다름".into() });
        }
    }
    for (k, path) in sections.iter().enumerate() {
        let (xo, xx) = (text(o, path)?, text(&saved.out, path)?);
        if xo == xx {
            continue;
        }
        let pfx = section_prefix(&xo).map_err(|e| e.to_string())?;
        let ou = top_units(&xo, &pfx).map_err(|e| e.to_string())?;
        let xu = top_units(&xx, &pfx).map_err(|e| e.to_string())?;
        if xo[..ou[0].start] != xx[..xu[0].start] || xo[ou[ou.len() - 1].end..] != xx[xu[xu.len() - 1].end..] {
            return Err(format!("구역 {k} 첫 문단 앞·끝 문단 뒤가 다름"));
        }
        let ident: Vec<Option<u32>>;
        let map = match saved.maps.get(k).and_then(|m| m.as_deref()) {
            Some(m) => m,
            None => {
                ident = (0..ou.len() as u32).map(Some).collect();
                &ident
            }
        };
        if map.len() != xu.len() {
            return Err(format!("구역 {k} 출력 단위 수 ≠ 지도 길이"));
        }
        for (i, m) in map.iter().enumerate() {
            let Some(oi) = m else { continue };
            if edited.contains(&(k as u32, *oi)) {
                continue;
            }
            let (Some(a), Some(b)) = (ou.get(*oi as usize), xu.get(i)) else {
                return Err(format!("구역 {k} 단위 번호 밖"));
            };
            let (a, b) = (&xo[a.clone()], &xx[b.clone()]);
            let masked = |u: &str| xml_unit_hash(u, &pfx).map(|h| h.masked).map_err(|e| e.to_string());
            if a != b && masked(a)? != masked(b)? {
                return Err(format!("구역 {k} 고치지 않은 원본 단위 {oi}가 다름"));
            }
        }
    }
    match verify(&saved.out, &saved.r1, &saved.text, &saved.pictures, &saved.shapes) {
        Ok(r) => Ok(r.r1_page_count != saved.mem_pages),
        Err(VerifyFailure::PageCount { r1, .. }) if r1 != saved.mem_pages => Ok(true),
        Err(VerifyFailure::Pictures { index }) => Err(format!("{PICTURES_CRITERION} {index}")),
        Err(f) => Err(format!("검증 {f:?}")),
    }
}

fn shard() -> Option<(usize, usize)> {
    // BITGEUL_CORPUS_SHARD="i/n": 순번 % n == i만(여러 프로세스로 나눠 돌릴 때).
    std::env::var("BITGEUL_CORPUS_SHARD").ok().and_then(|v| {
        let (i, n) = v.split_once('/')?;
        Some((i.parse().ok()?, n.parse().ok()?)).filter(|(i, n)| *n > 0 && i < n)
    })
}

/// 표본 폴더에서 `ext` 파일을 모아 정렬하고 SKIP·LIMIT·SHARD를 적용한다: (순번, 경로), 찾은 수, 범위 끝.
fn corpus_files(dir: &Path, ext: &str) -> (Vec<(usize, PathBuf)>, usize, usize, usize) {
    let mut files = Vec::new();
    collect(dir, ext, &mut files);
    files.sort();
    let total_found = files.len();
    if let Some(v) = std::env::var("BITGEUL_GATE_ONLY").ok().filter(|v| v.split(',').any(|x| x.trim().parse::<usize>().is_ok())) {
        let list: Vec<usize> = v.split(',').filter_map(|x| x.trim().parse().ok()).collect();
        let mut files: Vec<Option<PathBuf>> = files.into_iter().map(Some).collect();
        let picked: Vec<(usize, PathBuf)> = list.into_iter().filter_map(|i| files.get_mut(i)?.take().map(|p| (i, p))).collect();
        let range_end = picked.last().map_or(0, |(i, _)| i + 1);
        return (picked, total_found, 0, range_end);
    }
    let skip = env_usize("BITGEUL_CORPUS_SKIP").unwrap_or(0).min(files.len());
    let shard = shard();
    let files: Vec<(usize, PathBuf)> = files
        .into_iter()
        .enumerate()
        .skip(skip)
        .take(env_usize("BITGEUL_CORPUS_LIMIT").unwrap_or(usize::MAX))
        .filter(|(i, _)| shard.is_none_or(|(k, n)| i % n == k))
        .collect();
    let range_end = files.last().map_or(skip, |(i, _)| i + 1);
    (files, total_found, skip, range_end)
}

/// 문서 하나를 돌릴 거리: 찍을 이름(순번), 바이트.
struct GateDoc {
    label: String,
    bytes: Vec<u8>,
}

/// 문서마다 따로 스레드에서 시나리오를 돌리고 요약을 찍는다. 실패 목록을 돌려준다.
fn run_gate(title: &str, docs: Vec<GateDoc>, hwpx: bool, use_pyhwp: bool) -> Vec<String> {
    let doc_secs = env_usize("BITGEUL_CORPUS_DOC_SECS").unwrap_or(300) as u64;
    let tmp = tempfile::tempdir().expect("임시 폴더");
    let started = Instant::now();
    let mut count = 0usize;
    let mut skipped: BTreeMap<&str, usize> = BTreeMap::new();
    let mut doc_timeouts = 0usize;
    let mut doc_panics = 0usize;
    let mut doc_pass = 0usize;
    let mut doc_fail = 0usize;
    let mut roundtrip_docs = 0usize;
    // 표지 스트림이 있는 (건너뛰지 않은) 문서, 그 가운데 덧붙음이 있던 문서, 덧붙음이 있던 시나리오.
    let (mut tags_docs, mut tags_ext_docs, mut tags_ext_scen) = (0usize, 0usize, 0usize);
    let mut per: BTreeMap<&str, BTreeMap<&str, usize>> = BTreeMap::new();
    let mut pyhwp: BTreeMap<&str, usize> = BTreeMap::new();
    let mut failures: Vec<String> = Vec::new();

    for (n, doc) in docs.into_iter().enumerate() {
        let label = doc.label;
        let bytes = doc.bytes;
        count += 1;
        let (tx, rx) = mpsc::channel();
        let doc_tmp = tmp.path().join(n.to_string());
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
                failures.push(format!("{label}: 패닉"));
                eprintln!("{label}: 패닉");
                continue;
            }
            Err(_) => {
                // 그 스레드는 버린다(끝까지 돌지만 결과는 보지 않는다).
                doc_timeouts += 1;
                eprintln!("{label}: 시간 초과({doc_secs}초)");
                continue;
            }
        };
        if let Some(why) = r.skipped {
            *skipped.entry(why).or_default() += 1;
            eprintln!("{label}: 건너뜀({why})");
            continue;
        }
        let mut line = format!("{label} {}쪽 {}ms:", r.pages, t.elapsed().as_millis());
        let mut doc_failed = false;
        for (name, o) in SCENARIOS.iter().zip(&r.scenarios) {
            let key = match o {
                Outcome::Pass => "통과",
                Outcome::NotYet => "아직 안 됨",
                Outcome::NoTarget => "대상 없음",
                Outcome::AllLocked => "모두 잠김",
                Outcome::NotPreservable => "보존 대상 아님",
                Outcome::EditRejected(_) => "편집 거절",
                Outcome::Fail(_) => "실패",
            };
            *per.entry(name).or_default().entry(key).or_default() += 1;
            match o {
                Outcome::Fail(why) => {
                    doc_failed = true;
                    failures.push(format!("{label} {}쪽 {name}: {why}", r.pages));
                    line.push_str(&format!(" {name}=실패({why})"));
                }
                Outcome::EditRejected(why) => line.push_str(&format!(" {name}=거절({why})")),
                Outcome::Pass => line.push_str(" ✓"),
                Outcome::NotYet => line.push_str(" ·"),
                Outcome::NoTarget => line.push_str(" -"),
                Outcome::AllLocked => line.push_str(" L"),
                Outcome::NotPreservable => line.push_str(" ×"),
            }
        }
        if r.roundtrip_diff {
            roundtrip_docs += 1;
            line.push_str(" [rhwp 왕복 차이]");
        }
        tags_docs += usize::from(r.tags_stream);
        if r.tags_extended > 0 {
            tags_ext_docs += 1;
            tags_ext_scen += r.tags_extended;
            line.push_str(&format!(" [표지 덧붙음 {}]", r.tags_extended));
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

    eprintln!("==== {title} 요약 ({}초) ====", started.elapsed().as_secs());
    eprintln!("돌린 문서 {count}");
    eprintln!("문서 통과 {doc_pass}, 문서 실패 {doc_fail}, 시간 초과 {doc_timeouts}, 패닉 {doc_panics}");
    eprintln!("건너뜀 {:?}", skipped);
    eprintln!("rhwp 왕복 차이 문서 {roundtrip_docs}");
    eprintln!("표지 스트림 문서 {tags_docs}, tags_extended 문서 {tags_ext_docs}(시나리오 {tags_ext_scen})");
    for (name, m) in &per {
        eprintln!("  {name}: {m:?}");
    }
    if !hwpx {
        if use_pyhwp {
            eprintln!("pyhwp(명령 10개 뒤 저장) {pyhwp:?}");
        } else {
            eprintln!("pyhwp: 건너뜀(hwp5proc 없음)");
        }
    }
    let pictures = failures.iter().filter(|f| f.contains(PICTURES_CRITERION)).count();
    eprintln!("기준 위반(그림 다름) {pictures}");
    for f in &failures {
        eprintln!("실패 {f}");
    }
    failures
}

fn corpus_docs(dir: &Path, ext: &str) -> Vec<GateDoc> {
    let (files, total_found, skip, range_end) = corpus_files(dir, ext);
    eprintln!("{ext} {total_found}개 중 순번 {skip}..{range_end}(나눔 {:?}) {}개를 돌림", shard(), files.len());
    files
        .into_iter()
        .filter_map(|(i, p)| std::fs::read(p).ok().map(|bytes| GateDoc { label: format!("#{i}"), bytes }))
        .collect()
}

#[test]
#[ignore = "표본 관문: BITGEUL_CORPUS_DIR가 있을 때 --ignored로 돌린다"]
fn corpus_save_scenarios() {
    let Some(dir) = std::env::var_os("BITGEUL_CORPUS_DIR") else {
        eprintln!("BITGEUL_CORPUS_DIR 없음: 건너뜀");
        return;
    };
    let use_pyhwp = pyhwp_available();
    eprintln!("pyhwp {}", if use_pyhwp { "있음" } else { "없음: pyhwp 확인 건너뜀" });
    let failures = run_gate("표본 관문(hwp)", corpus_docs(Path::new(&dir), "hwp"), false, use_pyhwp);
    assert!(failures.is_empty(), "실패 {}건", failures.len());
}

/// testkit이 만드는 hwpx 전부(픽스처 폴더의 hwpx, 편집 시험 문서, 개체 문서를 hwpx로 내보낸 것, 잠긴 문단 문서).
fn testkit_hwpx_docs() -> Vec<GateDoc> {
    use bitgeul_core::testkit::{
        cell_object_fixture, edit_fixture_hwpx, object_fixture, write_fixture_dir, EditFixture, ObjectKind,
    };
    let dir = tempfile::tempdir().expect("임시 폴더");
    let mut docs: Vec<Vec<u8>> = write_fixture_dir(dir.path())
        .expect("픽스처 폴더")
        .into_iter()
        .filter(|p| p.extension().is_some_and(|e| e == "hwpx"))
        .filter_map(|p| std::fs::read(p).ok())
        .collect();
    for k in [
        EditFixture::Plain { pages: 3 },
        EditFixture::LongParagraph,
        EditFixture::Table,
        EditFixture::Footnote,
        EditFixture::HeaderFooter,
        EditFixture::TwoSections,
    ] {
        docs.push(edit_fixture_hwpx(k));
    }
    let to_hwpx = |b: Vec<u8>| rhwp::DocumentCore::from_bytes(&b).ok()?.export_hwpx_native().ok();
    docs.extend([ObjectKind::Table, ObjectKind::Picture].into_iter().filter_map(|k| to_hwpx(object_fixture(k))));
    docs.extend(to_hwpx(cell_object_fixture()));
    // 잠긴 문단이 든 문서(T10b): 하나만 잠긴 것, 모두 잠긴 것(보기만으로 바뀜).
    docs.push(bitgeul_core::testkit::locked_hwpx_fixture());
    docs.push(bitgeul_core::testkit::all_locked_hwpx_fixture());
    docs.into_iter().enumerate().map(|(i, bytes)| GateDoc { label: format!("k{i}"), bytes }).collect()
}

/// HWPX 보존 저장 관문(T10): testkit hwpx 전부 + 표본 hwpx 전부를 hwp와 같은 시나리오 7개로 고쳐 저장한다.
/// 계획의 관문 시나리오는 넣기·나누기·칸 넣기이고, 나머지 넷도 같은 기준으로 본다.
/// 열 때 검사(`precheck`)에 걸리는 문서는 보기만 열리므로 "건너뜀(열 때 거름)"으로 센다.
/// `BITGEUL_CORPUS_DIR`가 없으면 testkit 문서만 돌린다. 나눠 돌릴 때(SHARD) testkit 문서는 0번 조각만 돌린다.
#[test]
#[ignore = "HWPX 관문: --ignored로 돌린다(표본은 BITGEUL_CORPUS_DIR)"]
fn corpus_hwpx_gate() {
    let mut docs = Vec::new();
    if shard().is_none_or(|(i, _)| i == 0) && env_usize("BITGEUL_CORPUS_SKIP").unwrap_or(0) == 0 {
        docs.extend(testkit_hwpx_docs());
    }
    match std::env::var_os("BITGEUL_CORPUS_DIR") {
        Some(dir) => docs.extend(corpus_docs(Path::new(&dir), "hwpx")),
        None => eprintln!("BITGEUL_CORPUS_DIR 없음: testkit hwpx만 돌림"),
    }
    let failures = run_gate("HWPX 관문", docs, true, false);
    assert!(failures.is_empty(), "실패 {}건", failures.len());
}

// ---- 용지 바꾸기(두 번째 바퀴 N3·N4) ----

/// 왼쪽·오른쪽 여백에서 뺄 만큼(5mm).
const NARROWER_HU: i32 = 1417;
/// 쪽 그림을 화면과 견줄 쪽 수의 한도(문서마다 앞에서부터).
const DRAWN_PAGES: u32 = 40;

/// 글자가 세로로 이보다 많이(px, 약 한 줄) 움직이면 화면과 다르다고 본다.
const LINE_PX: f64 = 20.0;

/// 문서 하나에서 모든 구역의 왼쪽·오른쪽 여백을 5mm씩 좁게 바꿔 저장한 결과.
#[derive(Debug, Default)]
struct PageRun {
    /// 저장까지 가지 못한 까닭(갈래). 통과면 `None`.
    refused: Option<String>,
    /// 잠겨서 바꾸지 못한 구역, 바꾼 구역.
    locked: u32,
    changed: u32,
    pages: u32,
    /// 다시 연 저장본이 화면과 다른 것(갈래마다 한 줄).
    differs: Vec<String>,
    /// 화면과 글자의 세로 자리가 가장 많이 어긋난 만큼(px).
    drift: f64,
    /// 저장까지 된 뒤에 이어서 해 본 일 가운데 어긋난 것(되돌리기, 다시 하기, 글 고치기).
    later: Vec<String>,
    /// 폭은 두고 위·아래 여백과 머리말·꼬리말만 바꿨을 때: 통과면 `None`.
    tall: Option<String>,
    /// 용지 명령 하나에 걸린 시간들(ms).
    ms: Vec<u64>,
}

/// 지금 문서를 저장과 똑같이 병합·검증한 것(파일은 쓰지 않는다). 거절이면 그 갈래.
fn saved(e: &mut DocEngine) -> Result<Vec<u8>, String> {
    let s = e.export_for_save().map_err(|x| format!("내보내기 {:?}", x.code))?;
    let kind = |r: bitgeul_core::engine::save::Refusal| {
        let t = format!("{r:?}");
        t.split([' ', '{']).next().unwrap_or_default().to_string()
    };
    let x = s.merged().map_err(kind)?;
    s.check(&x).map_err(kind)?;
    Ok(x)
}

/// 화면의 모든 쪽 모습.
fn screen(e: &mut DocEngine) -> Vec<bitgeul_core::preserve::PageLook> {
    let all: Vec<u32> = (0..e.core_for_test().document().sections.len() as u32).collect();
    bitgeul_core::preserve::look_walk(e.core_mut_for_test(), &all)
}

/// 구역마다 첫 쪽에서 물은 지금 용지(값은 다른 구역을 바꿔도 그대로다).
fn section_pages(e: &mut DocEngine) -> Result<Vec<bitgeul_core::protocol::PageSetup>, ErrorCode> {
    let mut out: Vec<bitgeul_core::protocol::PageSetup> = Vec::new();
    for page in 0..e.page_count() {
        let p = e.page_setup(page).map_err(|x| x.code)?;
        if out.last().is_none_or(|q| q.section != p.section) {
            out.push(p);
        }
    }
    Ok(out)
}

/// `p`의 구역을 `f`가 고친 여백으로 바꾼다. 걸린 시간도 돌려준다.
fn set_margins(
    e: &mut DocEngine,
    p: &bitgeul_core::protocol::PageSetup,
    f: impl Fn(bitgeul_core::protocol::PageMargins) -> bitgeul_core::protocol::PageMargins,
) -> (Result<(), ErrorCode>, u64) {
    let cmd = EditCmd::SetPage {
        section: p.section,
        width: p.width,
        height: p.height,
        landscape: p.landscape,
        margins: f(p.margins),
    };
    let t = std::time::Instant::now();
    let r = e.apply(&[cmd], 0).map(drop).map_err(|x| x.code);
    (r, t.elapsed().as_millis() as u64)
}

/// 폭은 두고 구역마다 위·아래 여백을 5mm, 머리말·꼬리말을 2mm씩 늘려 저장해 본다. 통과면 `None`.
fn run_tall(bytes: &[u8]) -> Option<String> {
    let mut e = DocEngine::open(bytes).ok()?;
    let mut n = 0;
    for p in section_pages(&mut e).ok()? {
        let more = |m: bitgeul_core::protocol::PageMargins| bitgeul_core::protocol::PageMargins {
            top: m.top + NARROWER_HU,
            bottom: m.bottom + NARROWER_HU,
            header: m.header + 567,
            footer: m.footer + 567,
            ..m
        };
        match set_margins(&mut e, &p, more).0 {
            Ok(()) => n += 1,
            Err(ErrorCode::PartLocked) => {}
            Err(c) => return Some(format!("명령 {c:?}")),
        }
    }
    if n == 0 {
        return Some("잠김".into());
    }
    saved(&mut e).err()
}

/// 용지를 바꾼 `e`(저장본 `x`)에서 모두 되돌리고, 다시 하고, 본문과 칸에 글을 치고, 그것도 되돌려 본다. `o`는 받은
/// 바이트, `was`는 바꾸기 전 화면.
fn run_later(
    e: &mut DocEngine,
    o: &[u8],
    x: &[u8],
    was: &[bitgeul_core::preserve::PageLook],
    changed: usize,
) -> Vec<String> {
    let mut out = Vec::new();
    let now = screen(e);
    let mut same = |what: &str, got: Result<Vec<u8>, String>, want: &[u8], look: bool| match got {
        Err(k) => out.push(format!("{what} 저장 {k}")),
        Ok(b) if b != want => out.push(format!("{what} 바이트 다름")),
        Ok(_) if !look => out.push(format!("{what} 화면 다름")),
        Ok(_) => {}
    };
    let n = e.snapshot_ids_for_test().len();
    for _ in 0..n {
        let _ = e.undo(0);
    }
    // 사본 한도(`UNDO_SNAPSHOT_BUDGET`)에 걸려 앞의 바꾸기를 되돌릴 수 없는 문서는 원본과 견주지 않는다.
    if n == changed {
        let look = screen(e) == was;
        same("되돌린 뒤", saved(e), o, look);
    }
    for _ in 0..n {
        let _ = e.redo(0);
    }
    let look = screen(e) == now;
    same("다시 한 뒤", saved(e), x, look);
    // 구역마다 글이 있는 본문 문단 셋과 표 칸 하나.
    let mut spots = Vec::new();
    for (section, s) in (0u32..).zip(&e.core_for_test().document().sections) {
        let paras: Vec<u32> = (0u32..).zip(&s.paragraphs).filter(|(_, p)| p.text.chars().count() > 1).map(|(i, _)| i).collect();
        let picks = [paras.first(), paras.get(paras.len() / 2), paras.last()];
        spots.extend(picks.into_iter().flatten().map(|p| TextPos { section, para: *p, offset: 1, cell: vec![] }));
        let cell = (0u32..).zip(&s.paragraphs).find_map(|(para, p)| {
            let at = (0u32..).zip(&p.controls).find(|(_, c)| matches!(c, rhwp::model::control::Control::Table(_)))?.0;
            Some(TextPos { section, para, offset: 0, cell: vec![CellStep { control: at, cell: 0, para: 0 }] })
        });
        spots.extend(cell);
    }
    let mut typed = 0;
    for at in spots.into_iter().take(12) {
        let text = "가나다 라마바사 ".into();
        typed += u32::from(e.apply(&[EditCmd::InsertText { at, text }], u64::from(typed) * 100_000).is_ok());
    }
    if let Err(k) = saved(e) {
        out.push(format!("글 {typed}곳 뒤 저장 {k}"));
    }
    for _ in 0..typed {
        let _ = e.undo(0);
    }
    if typed > 0 {
        match saved(e) {
            Err(k) => out.push(format!("글을 되돌린 뒤 저장 {k}")),
            Ok(b) if b != x => out.push("글을 되돌린 뒤 바이트 다름".into()),
            Ok(_) if screen(e) != now => out.push("글을 되돌린 뒤 화면 다름".into()),
            Ok(_) => {}
        }
    }
    out
}

/// 쪽 그림의 글자마다 (글자, x, y).
fn glyphs(svg: &str) -> Vec<(&str, f64, f64)> {
    let num = |t: &str, k: &str| -> Option<f64> { t.split_once(k)?.1.split('"').next()?.parse().ok() };
    svg.split("<text ")
        .skip(1)
        .filter_map(|t| {
            let text = t.split_once('>')?.1.split('<').next()?;
            Some((text, num(t, "x=\"").unwrap_or(0.0), num(t, "y=\"").unwrap_or(0.0)))
        })
        .collect()
}

fn run_page(bytes: Vec<u8>) -> PageRun {
    use bitgeul_core::preserve::{note_walk, page_walk, verify_units};
    use bitgeul_core::protocol::PageMargins;

    let mut out = PageRun::default();
    let refuse = |mut out: PageRun, why: String| {
        out.refused = Some(why);
        out
    };
    let mut e = match DocEngine::open(&bytes) {
        Ok(e) => e,
        Err(_) => return refuse(out, "열리지 않음".into()),
    };
    if !e.editability().editable || e.ensure_base_for_test().is_err() {
        return refuse(out, "보기만".into());
    }
    out.pages = e.page_count();
    out.tall = run_tall(&bytes);
    let was = screen(&mut e);
    let Ok(now) = section_pages(&mut e) else { return refuse(out, "용지 값을 못 읽음".into()) };
    for p in now {
        let less = |v: i32| (v - NARROWER_HU).max(0);
        let (state, look) = ((e.snapshot_ids_for_test(), e.revision()), screen(&mut e));
        let (r, ms) = set_margins(&mut e, &p, |m| PageMargins { left: less(m.left), right: less(m.right), ..m });
        out.ms.push(ms);
        match r {
            Ok(()) => out.changed += 1,
            Err(ErrorCode::PartLocked) => out.locked += 1,
            Err(c) => {
                // 막힌 명령은 문서를 그대로 둔다: 화면, 기록, 저장 바이트.
                if screen(&mut e) != look || (e.snapshot_ids_for_test(), e.revision()) != state {
                    out.later.push("막힌 뒤 화면이나 기록이 다름".into());
                }
                if out.changed == 0 && saved(&mut e).as_deref() != Ok(&bytes[..]) {
                    out.later.push("막힌 뒤 바이트 다름".into());
                }
                return refuse(out, format!("명령 {c:?}"));
            }
        }
    }
    if out.changed == 0 {
        return refuse(out, "모든 구역이 잠김".into());
    }
    let snap = match e.export_for_save() {
        Ok(s) => s,
        Err(x) => return refuse(out, format!("내보내기 {:?}", x.code)),
    };
    let x = match merge(&snap.base, &snap.r1, &snap.journal, &PreserveOptions::default()) {
        Ok((x, _)) => x,
        Err(PreserveError::InnerConflict { why, .. }) => return refuse(out, format!("병합 InnerConflict {why}")),
        Err(PreserveError::Locked { .. }) => return refuse(out, "병합 Locked".into()),
        Err(_) => return refuse(out, "병합 그 밖".into()),
    };
    let kind = |v: VerifyFailure| format!("{v:?}").split([' ', '(', '{']).next().unwrap_or_default().to_string();
    if let Err(v) = verify_units(&snap.base, &x, &snap.r1, &snap.journal) {
        return refuse(out, format!("단위 검사 {}", kind(v)));
    }
    if let Err(v) = verify(&x, &snap.r1, &snap.text, &snap.pictures, &snap.shapes) {
        return refuse(out, format!("검증 {}", kind(v)));
    }
    let Ok(mut re) = DocEngine::open(&x) else { return refuse(out, "저장본이 열리지 않음".into()) };
    if page_walk(re.core_for_test()) != page_walk(e.core_for_test()) {
        out.differs.push("용지".into());
    }
    if note_walk(re.core_for_test()) != note_walk(e.core_for_test()) {
        out.differs.push("머리말·각주".into());
    }
    let mut r1 = DocEngine::open(&snap.r1).ok();
    let (diff, drift) = unlike(&mut e, &mut re);
    out.drift = drift;
    if let Some(d) = diff {
        // rhwp가 내보낸 것(R1)을 다시 열어도 화면과 다른가: 다르면 병합이 아니라 rhwp의 왕복 차이다.
        let r1 = match r1.as_mut().map(|r| unlike(&mut e, r).0) {
            None => "R1이 열리지 않음",
            Some(None) => "R1은 화면과 같음",
            Some(Some(_)) => "R1도 화면과 다름",
        };
        out.differs.push(format!("{d}({r1})"));
    }
    out.later = run_later(&mut e, &bytes, &x, &was, out.changed as usize);
    out
}

/// 저장본을 다시 연 `b`가 화면 `a`와 어디서 처음 달라지는가(쪽 수, 쪽마다 글자 차례와 자리), 그 전까지 글자의 세로 자리가
/// 가장 많이 어긋난 만큼(px).
fn unlike(a: &mut DocEngine, b: &mut DocEngine) -> (Option<String>, f64) {
    let mut drift = 0.0;
    if a.page_count() != b.page_count() {
        return (Some(format!("쪽 수 {} 대 {}", a.page_count(), b.page_count())), drift);
    }
    for p in 0..a.page_count().min(DRAWN_PAGES) {
        let (Ok(x), Ok(y)) = (a.render_svg(p), b.render_svg(p)) else { continue };
        let (x, y) = (glyphs(&x), glyphs(&y));
        if x.len() != y.len() || x.iter().zip(&y).any(|(m, n)| m.0 != n.0) {
            return (Some(format!("{p}쪽의 글(글자 {} 대 {})", x.len(), y.len())), drift);
        }
        if x.iter().zip(&y).any(|(m, n)| (m.1 - n.1).abs() > 0.5) {
            return (Some(format!("{p}쪽의 가로 자리")), drift);
        }
        drift = x.iter().zip(&y).map(|(m, n)| (m.2 - n.2).abs()).fold(drift, f64::max);
        if drift > LINE_PX {
            return (Some(format!("{p}쪽의 세로 자리")), drift);
        }
    }
    (None, drift)
}

/// 표본마다 모든 구역의 왼쪽·오른쪽 여백을 5mm씩 좁게 바꿔 저장하고, 통과한 저장본을 다시 열어 화면과 견준다. 거절은 갈래마다
/// 세기만 한다.
#[test]
#[ignore = "용지 바꾸기 표본: BITGEUL_CORPUS_DIR가 있을 때 --ignored로 돌린다"]
fn corpus_page_setup() {
    let Some(dir) = std::env::var_os("BITGEUL_CORPUS_DIR") else {
        eprintln!("BITGEUL_CORPUS_DIR 없음: 건너뜀");
        return;
    };
    let secs = env_usize("BITGEUL_CORPUS_DOC_SECS").unwrap_or(300) as u64;
    let mut differs = 0usize;
    for ext in ["hwp", "hwpx"] {
        let (mut pass, mut partly, mut drifted) = (0usize, 0usize, 0usize);
        let mut why: BTreeMap<String, usize> = BTreeMap::new();
        let (mut later, mut tall): (BTreeMap<String, usize>, BTreeMap<String, usize>) = Default::default();
        let mut ms: Vec<u64> = Vec::new();
        let mut slow = 0usize;
        for doc in corpus_docs(Path::new(&dir), ext) {
            let (tx, rx) = mpsc::channel();
            let bytes = doc.bytes;
            std::thread::Builder::new()
                .stack_size(64 << 20)
                .spawn(move || {
                    let _ = tx.send(std::panic::catch_unwind(move || run_page(bytes)));
                })
                .expect("스레드");
            let r = match rx.recv_timeout(Duration::from_secs(secs)) {
                Ok(Ok(r)) => r,
                Ok(Err(_)) => PageRun { refused: Some("패닉".into()), ..PageRun::default() },
                Err(_) => PageRun { refused: Some("시간 초과".into()), ..PageRun::default() },
            };
            eprintln!(
                "{} {}쪽 바꾼 구역 {} 잠긴 구역 {}: {} 어긋남 {:.2}px, 이어서 {:?}, 위·아래만 {}, {:?}ms",
                doc.label,
                r.pages,
                r.changed,
                r.locked,
                r.refused.clone().unwrap_or_else(|| if r.differs.is_empty() { "통과".into() } else { r.differs.join(", ") }),
                r.drift,
                r.later,
                r.tall.as_deref().unwrap_or("통과"),
                r.ms
            );
            slow += usize::from(r.ms.iter().any(|m| *m > 1000));
            ms.extend(&r.ms);
            for l in &r.later {
                *later.entry(l.split_once("곳 ").map_or(l.as_str(), |(_, k)| k).to_string()).or_default() += 1;
            }
            *tall.entry(r.tall.clone().unwrap_or_else(|| "통과".into())).or_default() += 1;
            match r.refused {
                Some(w) => *why.entry(w).or_default() += 1,
                None => {
                    pass += 1;
                    partly += usize::from(r.locked > 0);
                    drifted += usize::from(r.drift > 1.0);
                    differs += usize::from(!r.differs.is_empty());
                    if !r.differs.is_empty() {
                        *why.entry("통과했지만 화면과 다름".into()).or_default() += 1;
                    }
                }
            }
        }
        eprintln!("==== 용지 바꾸기({ext}) 요약 ====");
        eprintln!("통과 {pass}(일부 구역만 {partly}, 글자가 세로로 1px 넘게 움직임 {drifted}), 나머지 {why:?}");
        eprintln!("이어서 어긋남 {later:?}, 폭이 그대로인 바꾸기 {tall:?}");
        ms.sort_unstable();
        let mid = ms.get(ms.len() / 2).copied().unwrap_or(0);
        let max = ms.last().copied().unwrap_or(0);
        eprintln!("용지 명령 {}번: 가운데 {mid}ms, 가장 김 {max}ms, 1초를 넘은 문서 {slow}", ms.len());
    }
    assert_eq!(differs, 0, "통과했는데 화면과 다른 문서");
}

// ---- 저장이 거절되는 문서 ----

/// 흔한 고침 다섯(되돌리기는 본문과 칸 따로). 맨 앞은 견줄 바탕이다: 고치지 않고 저장해도 거절되는 문서는 고침 탓이 아니다.
const COMMON: [&str; 7] = ["고치지 않음", "넣기", "넣고 되돌리기", "칸 넣기", "칸 넣고 되돌리기", "굵게", "나누기"];

/// 흔한 고침 하나를 하고 제품과 같은 길(병합, 단위 검사, 다시 열어 견주기)로 저장한 결과.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Common {
    Saved,
    /// 칠 자리가 없다.
    NoTarget,
    /// 고치는 것부터 막혔다(잃을 글이 없다).
    Blocked(String),
    /// 고쳤는데 저장이 거절됐다: 갈래, 쪽 수가 갈린 것이면 그 수들.
    Refused(String, String),
}

/// 고칠 본문 자리들, 많아야 `most`곳. 맨 앞은 관문의 자리(`body_targets`)이고, 없으면 글을 고칠 수 있는 문단들의 가운데다. 그다음은
/// 거절이 갈리는 문단들이다: 컨트롤의 종류마다 그것을 품은 첫 문단, 글을 고칠 수 있는 첫 문단과 끝 문단(글 있는 문단 먼저).
fn common_bodies(e: &DocEngine, base: &PreserveBase, most: usize) -> Vec<Target> {
    let mut open: Vec<Target> = Vec::new();
    let mut hosts: BTreeMap<String, Target> = BTreeMap::new();
    for (sec, s) in (0u32..).zip(&e.core_for_test().document().sections) {
        for (para, p) in (0u32..).zip(&s.paragraphs) {
            if !base.lock_at(sec, para, &[], Need::Text) {
                let t = Target { sec, para, len: p.text.chars().count() as u32 };
                open.push(t);
                for c in &p.controls {
                    hosts.entry(control_kind(c)).or_insert(t);
                }
            }
        }
    }
    let full: Vec<Target> = open.iter().filter(|t| t.len > 0).copied().collect();
    let from = if full.is_empty() { open } else { full };
    let gate = match body_targets(e, base) {
        Pick::Found((t, _)) => Some(t),
        _ => from.get(from.len() / 2).copied(),
    };
    let mut out: Vec<Target> = Vec::new();
    for t in gate.into_iter().chain(hosts.into_values()).chain(from.first().copied()).chain(from.last().copied()) {
        if out.len() < most && !out.iter().any(|x| (x.sec, x.para) == (t.sec, t.para)) {
            out.push(t);
        }
    }
    out
}

/// 컨트롤의 종류 이름(문서의 글은 담지 않는다).
fn control_kind(c: &Control) -> String {
    let field = |f: &rhwp::model::control::Field| format!("Field:{:?}", f.field_type);
    match c {
        Control::Field(f) => field(f),
        c => format!("{c:?}").split(['(', ' ', '{']).next().unwrap_or_default().to_string(),
    }
}

/// 고칠 표 칸들, 많아야 `most`곳. 맨 앞은 관문의 자리(`table_target`)이고, 없으면 글을 고칠 수 있는 첫 칸이다. 그다음은 컨트롤의
/// 종류마다 그것을 품은 첫 칸 문단, 칸 안 표의 첫 칸, 글을 고칠 수 있는 끝 칸이다.
fn common_cells(e: &DocEngine, base: &PreserveBase, most: usize) -> Vec<TextPos> {
    fn visit(p: &Paragraph, at: &TextPos, open: &dyn Fn(&TextPos) -> bool, out: &mut Vec<(TextPos, Vec<String>)>) {
        for (control, c) in (0u32..).zip(&p.controls) {
            let Control::Table(t) = c else { continue };
            for (cell, k) in (0u32..).zip(&t.cells) {
                for (para, q) in (0u32..).zip(&k.paragraphs) {
                    let mut at = at.clone();
                    at.cell.push(CellStep { control, cell, para });
                    if open(&at) {
                        let mut kinds: Vec<String> = q.controls.iter().map(control_kind).collect();
                        if at.cell.len() > 1 {
                            kinds.push("칸 안 표".into());
                        }
                        out.push((at.clone(), kinds));
                    }
                    visit(q, &at, open, out);
                }
            }
        }
    }
    let mut all: Vec<(TextPos, Vec<String>)> = Vec::new();
    for (section, s) in (0u32..).zip(&e.core_for_test().document().sections) {
        for (para, p) in (0u32..).zip(&s.paragraphs) {
            let open = |at: &TextPos| !base.lock_at(at.section, at.para, &at.cell, Need::Text);
            visit(p, &TextPos { section, para, offset: 0, cell: vec![] }, &open, &mut all);
        }
    }
    let gate = match table_target(e, base) {
        Pick::Found((section, para, control)) => {
            Some(TextPos { section, para, offset: 0, cell: vec![CellStep { control, cell: 0, para: 0 }] })
        }
        _ => all.first().map(|x| x.0.clone()),
    };
    let mut hosts: BTreeMap<&str, &TextPos> = BTreeMap::new();
    for (at, kinds) in &all {
        for k in kinds {
            hosts.entry(k).or_insert(at);
        }
    }
    let mut out: Vec<TextPos> = Vec::new();
    for at in gate.iter().chain(hosts.into_values()).chain(all.last().map(|x| &x.0)) {
        if out.len() < most && !out.contains(at) {
            out.push(at.clone());
        }
    }
    out
}

/// 거절의 갈래 이름(문서의 글은 담지 않는다).
fn refusal_kind(r: &bitgeul_core::engine::save::Refusal) -> String {
    use bitgeul_core::engine::save::Refusal;
    let head = |t: String| t.split([' ', '(', '{']).next().unwrap_or_default().to_string();
    match r {
        Refusal::Merge(PreserveError::InnerConflict { why, .. }) => format!("병합 InnerConflict:{why}"),
        Refusal::Merge(e) => format!("병합 {}", head(format!("{e:?}"))),
        Refusal::Units(v) => format!("단위 검사 {}", head(format!("{v:?}"))),
        Refusal::Saved(VerifyFailure::Tables { what, .. }) => format!("검증 Tables:{what}"),
        Refusal::Saved(v) => format!("검증 {}", head(format!("{v:?}"))),
    }
}

/// 장면 하나: 새로 열고, 고치고, 저장한다.
fn common_scene(bytes: &[u8], name: &str, body: Option<Target>, cell: Option<&TextPos>) -> Common {
    use bitgeul_core::engine::save::Refusal;
    use bitgeul_core::protocol::CharProps;
    let mut e = match DocEngine::open(bytes) {
        Ok(e) => e,
        Err(x) => return Common::Blocked(format!("열기 {:?}", x.code)),
    };
    let was = e.page_count();
    let done = match (name, body, cell) {
        ("고치지 않음", ..) => Ok(()),
        ("넣기", Some(t), _) => e.apply(&[ins(t.sec, t.para, t.len / 2, "가")], 0).map(drop),
        ("넣고 되돌리기", Some(t), _) => {
            e.apply(&[ins(t.sec, t.para, t.len / 2, "가")], 0).and_then(|_| e.undo(5_000)).map(drop)
        }
        ("나누기", Some(t), _) => e.apply(&[EditCmd::SplitParagraph { at: pos(t.sec, t.para, t.len / 2) }], 0).map(drop),
        ("굵게", Some(t), _) if t.len > 0 => {
            let bold = |on| EditCmd::FormatChars {
                start: pos(t.sec, t.para, 0),
                end: pos(t.sec, t.para, t.len.min(4)),
                props: CharProps { bold: Some(on), ..CharProps::default() },
            };
            // 처음부터 굵은 글이면 끈다(아무것도 바뀌지 않은 저장을 재지 않게).
            let on = e.apply(&[bold(true)], 0).map(drop);
            if on.is_ok() && e.revision() == 0 { e.apply(&[bold(false)], 5_000).map(drop) } else { on }
        }
        ("칸 넣기" | "칸 넣고 되돌리기", _, Some(at)) => {
            let done = e.apply(&[EditCmd::InsertText { at: at.clone(), text: "가".into() }], 0).map(drop);
            if name == "칸 넣기" { done } else { done.and_then(|_| e.undo(5_000)).map(drop) }
        }
        _ => return Common::NoTarget,
    };
    if let Err(x) = done {
        return Common::Blocked(format!("{:?}", x.code));
    }
    let now = e.page_count();
    let snap = match e.export_for_save() {
        Ok(s) => s,
        Err(x) => return Common::Refused(format!("내보내기 {:?}", x.code), String::new()),
    };
    match snap.merged().and_then(|x| snap.check(&x)) {
        Ok(()) => Common::Saved,
        Err(r) => {
            let pages = match &r {
                Refusal::Saved(VerifyFailure::PageCount { preserved, r1 }) => {
                    format!("처음 {was}쪽, 지금 {now}쪽, 저장본 {preserved}쪽, R1 {r1}쪽")
                }
                _ => String::new(),
            };
            Common::Refused(refusal_kind(&r), pages)
        }
    }
}

/// 표본마다 흔한 고침 다섯을 하나씩(장면과 자리마다 새로 열어) 하고 제품과 같은 길로 저장해 본다. 거절을 갈래마다 세기만 한다:
/// 떨어지는 것은 고치지 않은 문서의 저장이 거절될 때와 패닉뿐이다. 문서는 그 장면에서 한 자리라도 거절되면 거절로 센다.
#[test]
#[ignore = "저장이 거절되는 문서 재기: BITGEUL_CORPUS_DIR가 있을 때 --ignored로 돌린다"]
fn corpus_save_refused() {
    use std::sync::atomic::{AtomicBool, Ordering};
    let Some(dir) = std::env::var_os("BITGEUL_CORPUS_DIR") else {
        eprintln!("BITGEUL_CORPUS_DIR 없음: 건너뜀");
        return;
    };
    let secs = env_usize("BITGEUL_CORPUS_DOC_SECS").unwrap_or(300) as u64;
    let most = env_usize("BITGEUL_GATE_SPOTS").unwrap_or(1).max(1);
    let formats = std::env::var("BITGEUL_GATE_FORMATS").unwrap_or_else(|_| "hwp,hwpx".into());
    let only = std::env::var("BITGEUL_GATE_SCENES").unwrap_or_default();
    let scenes: Vec<&'static str> =
        COMMON.into_iter().filter(|n| only.is_empty() || only.split(',').any(|o| o.trim() == *n)).collect();
    let (mut panics, mut bare) = (0usize, 0usize);
    for ext in formats.split(',') {
        let (mut docs, mut shut) = (0usize, BTreeMap::<String, usize>::new());
        let (mut editable, mut refused_docs, mut late) = (0usize, 0usize, 0usize);
        // 장면 → 결과 → 문서 수, 장면 → (거절된 자리, 고친 자리), 까닭 → 장면 → (문서, 자리).
        let mut per: BTreeMap<&str, BTreeMap<&str, usize>> = BTreeMap::new();
        let mut spots: BTreeMap<&str, (usize, usize)> = BTreeMap::new();
        let mut why: BTreeMap<String, BTreeMap<&str, (usize, usize)>> = BTreeMap::new();
        for doc in corpus_docs(Path::new(&dir), ext) {
            docs += 1;
            let (tx, rx) = mpsc::channel::<Result<(&'static str, usize, Common), String>>();
            let (bytes, todo, t) = (doc.bytes, scenes.clone(), Instant::now());
            // 시간을 넘긴 문서의 스레드가 뒤 문서를 느리게 하지 않게, 하던 장면까지만 하고 멈춘다.
            let stop = std::sync::Arc::new(AtomicBool::new(false));
            let stopped = stop.clone();
            let work = std::thread::Builder::new().stack_size(bitgeul_core::session::WORKER_STACK_BYTES).spawn(move || {
                let (bodies, cells) = {
                    let mut e = match DocEngine::open(&bytes) {
                        Ok(e) => e,
                        Err(x) => return drop(tx.send(Err(format!("열리지 않음 {:?}", x.code)))),
                    };
                    if !e.editability().editable {
                        return drop(tx.send(Err(format!("보기만 {:?}", e.editability().reason))));
                    }
                    let Ok(base) = e.ensure_base_for_test() else { return drop(tx.send(Err("보기만 (첫 고침에서)".into()))) };
                    (common_bodies(&e, &base, most), common_cells(&e, &base, most))
                };
                // 자리 하나씩 모든 장면을 먼저 한다: 시간이 모자라도 관문의 자리는 다 잰다.
                for i in 0..bodies.len().max(cells.len()).max(1) {
                    for name in &todo {
                        let n = match *name {
                            "고치지 않음" => 1,
                            "칸 넣기" | "칸 넣고 되돌리기" => cells.len().max(1),
                            _ => bodies.len().max(1),
                        };
                        if stopped.load(Ordering::Relaxed) {
                            return;
                        }
                        if i < n {
                            let _ = tx.send(Ok((*name, i, common_scene(&bytes, name, bodies.get(i).copied(), cells.get(i)))));
                        }
                    }
                }
            });
            let work = work.expect("스레드");
            let until = Instant::now() + Duration::from_secs(secs);
            let (mut line, mut open) = (String::new(), true);
            let mut got: BTreeMap<&str, Vec<Common>> = BTreeMap::new();
            loop {
                match rx.recv_timeout(until.saturating_duration_since(Instant::now())) {
                    Ok(Err(w)) => {
                        line.push_str(&format!(" {w}"));
                        *shut.entry(w).or_default() += 1;
                        open = false;
                    }
                    Ok(Ok((name, _, r))) => got.entry(name).or_default().push(r),
                    Err(mpsc::RecvTimeoutError::Timeout) => {
                        stop.store(true, Ordering::Relaxed);
                        late += 1;
                        line.push_str(" 시간 초과");
                        break;
                    }
                    Err(mpsc::RecvTimeoutError::Disconnected) => {
                        if work.join().is_err() {
                            panics += 1;
                            line.push_str(" 패닉");
                        }
                        break;
                    }
                }
            }
            let mut refused = false;
            for name in &scenes {
                let Some(all) = got.get(name) else { continue };
                let count = |f: &dyn Fn(&Common) -> bool| all.iter().filter(|r| f(r)).count();
                let bad = count(&|r| matches!(r, Common::Refused(..)));
                let ok = count(&|r| *r == Common::Saved);
                let key = match (bad, ok) {
                    (1.., _) => "거절",
                    (0, 1..) => "저장",
                    _ if all.contains(&Common::NoTarget) => "자리 없음",
                    _ => "고침이 막힘",
                };
                *per.entry(name).or_default().entry(key).or_default() += 1;
                let sum = spots.entry(name).or_default();
                (sum.0, sum.1) = (sum.0 + bad, sum.1 + bad + ok);
                refused |= bad > 0;
                bare += usize::from(bad > 0 && *name == COMMON[0]);
                line.push_str(&format!(" {name}={}", if key == "거절" { format!("거절 {bad}/{}", bad + ok) } else { key.into() }));
                let mut seen: BTreeSet<&str> = BTreeSet::new();
                for (i, r) in all.iter().enumerate() {
                    match r {
                        Common::Refused(w, pages) => {
                            line.push_str(&format!(" [{i}: {w}{}{pages}]", if pages.is_empty() { "" } else { ": " }));
                            let n = why.entry(w.clone()).or_default().entry(name).or_default();
                            (n.0, n.1) = (n.0 + usize::from(seen.insert(w)), n.1 + 1);
                        }
                        Common::Blocked(w) => line.push_str(&format!(" [{i}: 막힘 {w}]")),
                        _ => {}
                    }
                }
            }
            editable += usize::from(open);
            refused_docs += usize::from(refused);
            eprintln!("{ext} {} {}ms:{line}", doc.label, t.elapsed().as_millis());
        }
        eprintln!("==== 저장이 거절되는 문서({ext}) ====");
        eprintln!("표본 {docs}, 고칠 수 있음 {editable}, 하나라도 거절된 문서 {refused_docs}, 시간 초과 {late}, 고칠 수 없음 {shut:?}");
        for name in &scenes {
            let (bad, all) = spots.get(name).copied().unwrap_or_default();
            eprintln!("  {name}: 문서 {:?}, 거절된 자리 {bad}/{all}", per.get(name).cloned().unwrap_or_default());
        }
        for (w, m) in &why {
            eprintln!("  거절 {w}(문서, 자리): {m:?}");
        }
    }
    assert_eq!((panics, bare), (0, 0), "패닉, 고치지 않았는데 저장이 거절된 문서");
}

/// 레코드 아닌 스트림 비교의 표지 예외(가짜 바이트).
#[test]
fn other_streams_line_seg_tags_exception() {
    let tags = |n: u8| -> Vec<u8> {
        let mut v = b"RHWPLT01".to_vec();
        for k in 0..n {
            v.extend([k; LINE_SEG_TAG_LEN]);
        }
        v
    };
    let o: BTreeMap<String, Vec<u8>> = [
        ("/DocInfo".to_string(), vec![1]),
        ("/BodyText/Section0".to_string(), vec![2]),
        ("/FileHeader".to_string(), vec![3; 8]),
        (LINE_SEG_TAGS.to_string(), tags(1)),
    ]
    .into();
    let with = |name: &str, v: Vec<u8>| {
        let mut x = o.clone();
        x.insert(name.to_string(), v);
        x
    };
    // 같음, 접두 + 항목 배수(갈아 쓴 구역 수 안).
    assert_eq!(other_streams_same(&o, &o, 0), Ok(0));
    assert_eq!(other_streams_same(&o, &with(LINE_SEG_TAGS, tags(2)), 1), Ok(1));
    // 갈아 쓴 구역 수보다 많이 늘어남.
    assert!(other_streams_same(&o, &with(LINE_SEG_TAGS, tags(3)), 1).is_err());
    // 가운데 바이트가 바뀜.
    let mut mid = tags(2);
    mid[9] ^= 0xff;
    assert!(other_streams_same(&o, &with(LINE_SEG_TAGS, mid), 1).is_err());
    // 배수가 아닌 길이.
    let mut odd = tags(2);
    odd.pop();
    assert!(other_streams_same(&o, &with(LINE_SEG_TAGS, odd), 1).is_err());
    // 짧아짐.
    assert!(other_streams_same(&o, &with(LINE_SEG_TAGS, tags(0)), 1).is_err());
    // 다른 이름의 스트림이 길어짐(항목 배수라도).
    let mut header = vec![3; 8];
    header.extend([0; LINE_SEG_TAG_LEN]);
    assert!(other_streams_same(&o, &with("/FileHeader", header), 1).is_err());
    // 원본에 없던 표지 스트림이 생김.
    let mut no_tags = o.clone();
    no_tags.remove(LINE_SEG_TAGS);
    assert!(other_streams_same(&no_tags, &o, 1).is_err());
    // 표지 스트림이 빠짐.
    assert!(other_streams_same(&o, &no_tags, 1).is_err());
}
