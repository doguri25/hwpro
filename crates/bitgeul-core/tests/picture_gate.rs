//! 그림 관문(M3c T7): hwp·hwpx 표본에 그림을 넣고·바꾸고·지운 뒤 제품 길(apply → export_for_save → merge →
//! verify_units → verify → 다시 열기)로 저장해 본다. 기준 선택지와 잠금 검사는 제품 그대로다.
//!
//! `BITGEUL_CORPUS_DIR=<폴더> cargo test --release -p bitgeul-core --all-features --test picture_gate -- --ignored --nocapture picture_gate`
//!
//! 고르기(조사 P3 방식): 확장자마다 정렬한 경로 순번 가운데 `BITGEUL_PICTURE_STRIDE`(기본 10)의 배수만, 3MB 이하만.
//! 환경 변수: `BITGEUL_CORPUS_DIR`(없으면 바로 통과), `BITGEUL_CORPUS_SHARD`(`i/n`: 고른 문서의 순번 % n == i만),
//! `BITGEUL_CORPUS_DOC_SECS`(문서 하나 시간 한도, 기본 300초), `BITGEUL_GATE_FORMATS`(`hwp`, `hwpx`, 기본 둘 다),
//! `BITGEUL_GATE_ONLY`(`hwp:220,hwpx:30`처럼 그 순번만, 고르기 규칙과 상관없이).
//!
//! 남의 문서이므로 이름·경로·내용을 찍지 않는다. 형식과 순번, 숫자만 찍는다.
//!
//! 시나리오(시도마다 새 엔진):
//! - 넣기: 그림 명령 잠금 질문이 열린 첫 최상위 문단(구역 정의 문단은 건너뜀) 글 처음에 40×30 PNG 글자처럼. 그런 문단이
//!   없으면 열린 구역 정의 문단의 글 끝(문단 하나뿐인 문서가 표본에 흔하다).
//!   다시 열어 그림 +1, 그 PNG 해시가 하나 늘었는가.
//! - 크기·옮기기: 열린 단위의 첫 떠 있는 그림(둘러싸기·글 위에)을 절반 크기, dx·dy 750HU. 다시 열어 그 그림의 크기·
//!   오프셋이 편집 뒤 엔진과 같은가.
//! - 지우기: 열린 단위의 첫 그림 지우기. 다시 열어 그림 −1.
//!
//! 기준(하나라도 어기면 실패): 다시 연 그림 다름, `VerifyFailure::Pictures`, `Structure`, `Outside`, 원본 바깥 바이트
//! 달라짐(hwp: 새 스트림은 넣기의 `/BinData/*` 하나까지, 레코드 아닌 스트림은 O 그대로 — 줄 배치 표지 덧붙임만 예외 —,
//! 크기·옮기기는 DocInfo도 O 그대로. hwpx: 새 항목은 넣기의 `BinData/*` 하나까지, 구역 XML 말고 O 항목 바이트 그대로,
//! `content.hpf`는 `item` 줄 끼움만), 패닉 0. hwp 넣기 통과 ≥ 94(조사 값). 병합 거절·그 밖의 검증 실패는 세고 막지 않는다.
//! 쪽 수 다름은 그 그림이 둘러싸기면 알려진 한계("둘러싸기 쪽 수", `hancom_like_wrap_insert_verifies`)로 따로 센다.
//!
//! 측정용 시험 둘(관문과 따로 돌린다):
//! - `picture_page_stats`: 표본 전체(고르기 규칙 같음, `BITGEUL_PICTURE_STRIDE=1`이면 전부)의 쪽마다 쪽 그림 목록 수의
//!   최댓값, `pictures` 한 번 부르는 시간, 그 가운데 그림 원래 크기 읽기(묶음 바이트 읽기 + 머리 읽기)에 드는 시간.
//! - `untagged_picture_unit_text_edit`: 표지 없는 hwp에서 그림을 품은 단위의 최상위 글을 고쳐 저장한 결과를 다시 연
//!   쪽 수·SVG가 편집 뒤 엔진과 같은가(단위 안 병합 길과 통째 단위 길을 따로 센다).
#![cfg(feature = "testkit")]

use std::collections::BTreeMap;
use std::io::{Cursor, Read};
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use bitgeul_core::engine::DocEngine;
use bitgeul_core::preserve::hwpx::section_paths;
use bitgeul_core::preserve::records::{cfb_streams, compressed, plain, section_names};
use bitgeul_core::preserve::{
    merge, picture_walk, text_walk, verify, verify_units, Need, PreserveError, PreserveOptions, UnitLock,
    VerifyFailure,
};
use bitgeul_core::protocol::{CellStep, DocFormat, EditCmd, ErrorCode, NotEditableReason, PicRef, Placement, TextPos, PICTURE_MIN_HU};
use bitgeul_core::testkit::png_bytes;
use rhwp::model::control::Control;
use rhwp::model::image::Picture;
use rhwp::model::paragraph::Paragraph;
use rhwp::model::shape::TextWrap;
use sha2::{Digest, Sha256};

const SCENARIOS: [&str; 3] = ["넣기", "크기·옮기기", "지우기"];
/// 조사 P3 값: hwp 표본 102개 가운데 넣고 다시 열어 그림 +1을 확인한 수.
const HWP_INSERT_MIN: usize = 94;
const MAX_BYTES: u64 = 3 * 1024 * 1024;
const MOVE_HU: i32 = 750;
/// 쪽 그림 목록의 쪽당 상한(`engine::pictures::PICTURES_PER_PAGE_MAX`와 같은 값).
const PICTURES_PER_PAGE_MAX: usize = 200;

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

fn shard() -> Option<(usize, usize)> {
    std::env::var("BITGEUL_CORPUS_SHARD").ok().and_then(|v| {
        let (i, n) = v.split_once('/')?;
        Some((i.parse().ok()?, n.parse().ok()?)).filter(|(i, n)| *n > 0 && i < n)
    })
}

/// 고른 표본: (형식 확장자, 순번, 경로). 확장자마다 경로순 순번이 stride의 배수이고 3MB 이하인 것(ONLY가 있으면 그것만).
fn sampled(dir: &Path) -> Vec<(&'static str, usize, PathBuf)> {
    let formats = std::env::var("BITGEUL_GATE_FORMATS").unwrap_or_else(|_| "hwp,hwpx".into());
    let only: Option<Vec<(String, usize)>> = std::env::var("BITGEUL_GATE_ONLY").ok().map(|v| {
        v.split(',')
            .filter_map(|x| x.split_once(':').and_then(|(f, i)| Some((f.to_string(), i.parse().ok()?))))
            .collect()
    });
    let stride = env_usize("BITGEUL_PICTURE_STRIDE").unwrap_or(10).max(1);
    let sh = shard();
    let mut out = Vec::new();
    for ext in ["hwp", "hwpx"] {
        if !formats.split(',').any(|f| f == ext) {
            continue;
        }
        let mut files = Vec::new();
        collect(dir, ext, &mut files);
        files.sort();
        let found = files.len();
        let picked: Vec<(usize, PathBuf)> = files
            .into_iter()
            .enumerate()
            .filter(|(i, p)| match &only {
                Some(v) => v.iter().any(|(f, j)| f == ext && j == i),
                None => i % stride == 0 && std::fs::metadata(p).is_ok_and(|m| m.len() <= MAX_BYTES),
            })
            .collect();
        let n = picked.len();
        let picked: Vec<(usize, PathBuf)> =
            picked.into_iter().enumerate().filter(|(k, _)| sh.is_none_or(|(i, n)| k % n == i)).map(|(_, x)| x).collect();
        eprintln!("{ext} {found}개 중 고른 {n}개, 이 조각 {}개(나눔 {sh:?}, 간격 {stride})", picked.len());
        out.extend(picked.into_iter().map(|(i, p)| (ext, i, p)));
    }
    out
}

// ---- 그림 찾기 ----

/// 문단 `p`(최상위 문단 `para`, 칸 길 `cell`) 아래 그림마다(표 칸 재귀) 자리와 그림, 글 순서로.
fn pictures_in<'a>(p: &'a Paragraph, sec: u32, para: u32, cell: &mut Vec<CellStep>, out: &mut Vec<(PicRef, &'a Picture)>) {
    for (c, ctrl) in p.controls.iter().enumerate() {
        match ctrl {
            Control::Picture(pic) => {
                out.push((PicRef { section: sec, para, cell: cell.clone(), control: c as u32 }, pic));
            }
            Control::Table(t) => {
                for (k, tc) in t.cells.iter().enumerate() {
                    for (i, q) in tc.paragraphs.iter().enumerate() {
                        cell.push(CellStep { control: c as u32, cell: k as u32, para: i as u32 });
                        pictures_in(q, sec, para, cell, out);
                        cell.pop();
                    }
                }
            }
            _ => {}
        }
    }
}

/// 문서의 그림(본문·표 칸) 자리와 그림.
fn all_pictures(e: &DocEngine) -> Vec<(PicRef, Picture)> {
    let mut out = Vec::new();
    for (s, sec) in e.core_for_test().document().sections.iter().enumerate() {
        for (i, p) in sec.paragraphs.iter().enumerate() {
            let mut v = Vec::new();
            pictures_in(p, s as u32, i as u32, &mut Vec::new(), &mut v);
            out.extend(v.into_iter().map(|(r, pic)| (r, pic.clone())));
        }
    }
    out
}

fn pic_at<'a>(e: &'a DocEngine, r: &PicRef) -> Option<&'a Picture> {
    let mut p = e.core_for_test().document().sections.get(r.section as usize)?.paragraphs.get(r.para as usize)?;
    for s in &r.cell {
        let Control::Table(t) = p.controls.get(s.control as usize)? else { return None };
        p = t.cells.get(s.cell as usize)?.paragraphs.get(s.para as usize)?;
    }
    match p.controls.get(r.control as usize)? {
        Control::Picture(pic) => Some(pic),
        _ => None,
    }
}

fn floating(pic: &Picture) -> bool {
    !pic.common.treat_as_char && pic.common.text_wrap != TextWrap::BehindText
}

fn wrap(pic: &Picture) -> bool {
    !pic.common.treat_as_char
        && matches!(pic.common.text_wrap, TextWrap::Square | TextWrap::Tight | TextWrap::Through | TextWrap::TopAndBottom)
}

/// 그림 하나의 (크기, 오프셋).
fn geom(pic: &Picture) -> [i64; 4] {
    [
        i64::from(pic.common.width),
        i64::from(pic.common.height),
        i64::from(pic.common.horizontal_offset),
        i64::from(pic.common.vertical_offset),
    ]
}

// ---- 결과 ----

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
enum Outcome {
    Pass,
    /// 보기 전용(고칠 수 없음, 기준을 못 만듦).
    ViewOnly,
    /// 열린 문단(넣기)·열린 단위의 그림(바꾸기·지우기)이 없음.
    NoTarget,
    /// 고칠 때 `PART_LOCKED`(그림 단위 잠김).
    Blocked,
    /// 지우기의 번호 밀림 `PART_LOCKED`.
    Renumber,
    /// `PICTURE_UNRENDERABLE`.
    Unrenderable,
    EditRejected(String),
    MergeFailed(String),
    /// 기준 밖 검증 실패(종류).
    VerifyFailed(String),
    /// 알려진 한계: 둘러싸기 그림의 쪽 수 다름.
    LimitWrapPages,
    /// 편집 뒤 엔진의 그림이 명령과 다름(기준 밖, 엔진 동작).
    EngineMismatch,
    // 기준 항목.
    PicturesVerify,
    PictureDiff,
    Structure,
    Outside,
    OtherStream,
    Panic,
    Other(String),
}

impl Outcome {
    fn criterion(&self) -> Option<&'static str> {
        match self {
            Outcome::PicturesVerify => Some("검증 Pictures"),
            Outcome::PictureDiff => Some("다시 연 그림 다름"),
            Outcome::Structure => Some("Structure"),
            Outcome::Outside => Some("Outside"),
            Outcome::OtherStream => Some("원본 바깥 바이트 다름"),
            Outcome::Panic => Some("패닉"),
            _ => None,
        }
    }

    fn key(&self) -> String {
        match self {
            Outcome::Pass => "통과".into(),
            Outcome::ViewOnly => "보기 전용".into(),
            Outcome::NoTarget => "대상 없음".into(),
            Outcome::Blocked => "고칠 때 막음".into(),
            Outcome::Renumber => "번호 밀림 막음".into(),
            Outcome::Unrenderable => "그릴 수 없음".into(),
            Outcome::EditRejected(c) => format!("편집 거절({c})"),
            Outcome::MergeFailed(w) => format!("병합 거절({w})"),
            Outcome::VerifyFailed(w) => format!("검증 실패({w})"),
            Outcome::LimitWrapPages => "한계(둘러싸기 쪽 수)".into(),
            Outcome::EngineMismatch => "엔진 결과 다름".into(),
            Outcome::Other(w) => format!("그 밖({w})"),
            c => c.criterion().unwrap_or("?").to_string(),
        }
    }
}

/// 시도 하나의 시간(ms)과 크기.
#[derive(Debug, Clone, Copy, Default)]
struct Times {
    export: f64,
    merge: f64,
    units: f64,
    verify: f64,
    /// 다시 연 문서의 `picture_walk` 한 번(그림 바이트 해시: 저장 한 번에 스냅숏과 검증에서 두 번 한다).
    walk: f64,
}

struct Attempt {
    outcome: Outcome,
    times: Option<Times>,
    /// hwp: (O에 표지 스트림이 있음, 표지 스트림이 늘어난 바이트, 갈아 쓴 구역 수).
    tags: Option<(bool, usize, usize)>,
}

#[derive(Default)]
struct DocResult {
    skipped: Option<&'static str>,
    hwpx: bool,
    /// 문서의 그림 수, 묶음 바이트 합.
    pictures: usize,
    bin_bytes: u64,
    attempts: Vec<Attempt>,
}

fn merge_why(e: &PreserveError) -> String {
    match e {
        PreserveError::InnerConflict { why, .. } => format!("InnerConflict:{why}"),
        PreserveError::Parse(_) => "Parse".into(),
        PreserveError::NewSection => "NewSection".into(),
        PreserveError::UnitCount { .. } => "UnitCount".into(),
        PreserveError::HeaderChanged => "HeaderChanged".into(),
        PreserveError::Unsupported => "Unsupported".into(),
        PreserveError::Locked { .. } => "Locked".into(),
    }
}

// ---- 원본 바깥 바이트 ----

/// rhwp 줄 배치 표지 스트림(rhwp 0.9.2 `model/line_seg_tags.rs`). `tests/corpus_save.rs`의 `other_streams_same`과
/// 같은 규칙: O에 있던 이 스트림은 O 바이트로 시작하고 32바이트 항목 배수만큼, 갈아 쓴 구역 수 이하로 늘어날 수 있다.
const LINE_SEG_TAGS: &str = "/RhwpLineSegTags";
const LINE_SEG_TAG_LEN: usize = 32;

/// hwp: 새 스트림은 `/BinData/*`만 `new_bin`개까지, 빠진 스트림 없음, 레코드 아닌 스트림은 O 그대로(표지 덧붙임 예외),
/// `docinfo`면 풀린 DocInfo도 O 그대로. 같으면 표지 스트림이 늘어난 바이트.
fn hwp_outside_same(o: &[u8], out: &[u8], new_bin: usize, docinfo: bool) -> Option<usize> {
    let (so, sx) = (cfb_streams(o).ok()?, cfb_streams(out).ok()?);
    if so.keys().any(|k| !sx.contains_key(k)) {
        return None;
    }
    let extra: Vec<&String> = sx.keys().filter(|k| !so.contains_key(*k)).collect();
    if extra.len() > new_bin || extra.iter().any(|k| !k.starts_with("/BinData/")) {
        return None;
    }
    let rewritten = so.iter().filter(|(n, v)| n.starts_with("/BodyText/Section") && sx.get(*n) != Some(v)).count();
    let mut grown = 0;
    for (n, v) in &so {
        if n == "/DocInfo" || n.starts_with("/BodyText/Section") || &sx[n] == v {
            continue;
        }
        let tail = if n == LINE_SEG_TAGS { sx[n].strip_prefix(v.as_slice()) } else { None }?;
        if tail.len() % LINE_SEG_TAG_LEN != 0 || tail.len() / LINE_SEG_TAG_LEN > rewritten {
            return None;
        }
        grown += tail.len();
    }
    if docinfo {
        let (co, cx) = (compressed(&so).ok()?, compressed(&sx).ok()?);
        if plain(&so, "/DocInfo", co).ok()? != plain(&sx, "/DocInfo", cx).ok()? {
            return None;
        }
    }
    Some(grown)
}

type ZipEntries = Vec<(String, zip::CompressionMethod, Vec<u8>)>;

fn zip_raw(b: &[u8]) -> Option<ZipEntries> {
    let mut z = zip::ZipArchive::new(Cursor::new(b)).ok()?;
    (0..z.len())
        .map(|i| {
            let mut f = z.by_index_raw(i).ok()?;
            let mut v = Vec::new();
            f.read_to_end(&mut v).ok()?;
            Some((f.name().ok()?.into_owned(), f.compression(), v))
        })
        .collect()
}

fn zip_text(b: &[u8], name: &str) -> Option<String> {
    let mut z = zip::ZipArchive::new(Cursor::new(b)).ok()?;
    let mut s = String::new();
    z.by_name(name).ok()?.read_to_string(&mut s).ok()?;
    Some(s)
}

/// `x`가 `o`의 한 자리에 `item` 요소들(사이 공백 포함)만 끼운 글인가. 끼운 자리는 같은 글자가 이어지면 여러 곳으로
/// 볼 수 있으므로(`<…/>` 앞뒤의 `<`) 같은 앞부분 끝에서 앞으로 조금씩 옮겨 가며 본다.
fn only_items_inserted(o: &str, x: &str) -> bool {
    if o == x {
        return true;
    }
    let (ob, xb) = (o.as_bytes(), x.as_bytes());
    if xb.len() <= ob.len() {
        return false;
    }
    let len = xb.len() - ob.len();
    let pre = ob.iter().zip(xb).take_while(|(a, b)| a == b).count();
    (0..=pre.min(256)).map(|d| pre - d).any(|at| {
        xb[..at] == ob[..at] && xb[at + len..] == ob[at..] && x.get(at..at + len).is_some_and(items_only)
    })
}

/// 글이 `…item …/>` 요소들과 공백뿐인가.
fn items_only(ins: &str) -> bool {
    let mut parts = ins.split('<');
    parts.next().is_some_and(|s| s.trim().is_empty())
        && parts.all(|p| {
            let (tag, rest) = p.split_once("/>").unwrap_or(("", "x"));
            let name = tag.split_whitespace().next().unwrap_or("");
            name.rsplit(':').next() == Some("item") && rest.trim().is_empty()
        })
}

/// hwpx: O 항목은 이름·순서·압축 방식 그대로 앞에 있고, 새 항목은 `BinData/*`만 `new_bin`개까지, 구역 XML·content.hpf
/// 말고 항목 바이트 그대로, content.hpf는 `item` 줄 끼움만. 다르면 까닭(항목 이름 없이).
fn hwpx_outside_same(o: &[u8], out: &[u8], new_bin: usize) -> Result<(), String> {
    let (Some(eo), Some(ex), Ok(sections)) = (zip_raw(o), zip_raw(out), section_paths(o)) else {
        return Err("zip 못 읽음".into());
    };
    if ex.len() < eo.len() || ex.len() - eo.len() > new_bin {
        return Err(format!("항목 수 O {} 병합본 {}", eo.len(), ex.len()));
    }
    if let Some(k) = eo.iter().zip(&ex).position(|(a, b)| a.0 != b.0 || a.1 != b.1) {
        return Err(format!("{k}번 항목 이름·압축 다름"));
    }
    if ex[eo.len()..].iter().any(|e| !e.0.starts_with("BinData/")) {
        return Err("새 항목이 BinData 밖".into());
    }
    let is_section = |n: &str| sections.iter().any(|s| s.trim_start_matches('/') == n);
    for (k, (a, b)) in eo.iter().zip(&ex).enumerate() {
        if a.2 == b.2 || is_section(&a.0) {
            continue;
        }
        if a.0.ends_with("content.hpf") {
            if matches!((zip_text(o, &a.0), zip_text(out, &b.0)), (Some(x), Some(y)) if only_items_inserted(&x, &y)) {
                continue;
            }
            return Err("content.hpf가 item 끼움만이 아님".into());
        }
        return Err(format!("{k}번 항목 바이트 다름({})", if a.0.ends_with(".xml") { "xml" } else { "그 밖" }));
    }
    Ok(())
}

// ---- 시도 ----

fn open_editable(o: &[u8]) -> Result<DocEngine, Outcome> {
    let mut e = DocEngine::open(o).map_err(|err| Outcome::Other(format!("열기 {:?}", err.code)))?;
    if !e.editability().editable {
        return Err(Outcome::ViewOnly);
    }
    if e.ensure_base_for_test().is_err() {
        return Err(Outcome::ViewOnly);
    }
    Ok(e)
}

/// 넣기 자리: 그림 명령 잠금 질문(최상위 문단 통째)이 열린 첫 최상위 문단의 글 처음, 구역 정의 문단은 건너뜀.
/// 그런 문단이 없으면(구역 정의 문단 하나뿐인 문서가 흔하다) 열린 구역 정의 문단의 글 끝(정의 컨트롤 뒤).
fn insert_target(e: &mut DocEngine) -> Option<TextPos> {
    let doc = e.core_for_test().document();
    let cands: Vec<(TextPos, bool)> = doc
        .sections
        .iter()
        .enumerate()
        .flat_map(|(s, sec)| {
            sec.paragraphs.iter().enumerate().map(move |(i, p)| {
                let secd = p.controls.iter().any(|c| matches!(c, Control::SectionDef(_)));
                let offset = if secd { p.text.chars().count() as u32 } else { 0 };
                (TextPos { section: s as u32, para: i as u32, offset, cell: vec![] }, secd)
            })
        })
        .collect();
    let mut open = cands.into_iter().filter(|(at, _)| !e.pos_need_locked_for_test(at, Need::Whole).unwrap_or(true));
    let mut first_secd = None;
    for (at, secd) in open.by_ref() {
        if !secd {
            return Some(at);
        }
        first_secd.get_or_insert(at);
    }
    first_secd
}

/// 최상위 문단 단위 종류 셈(진단): 문단 수, 구역 정의 문단, 통째 열림·단위 안·잠김.
fn unit_kinds(e: &mut DocEngine) -> String {
    let Ok(base) = e.ensure_base_for_test() else { return "기준 없음".into() };
    let (mut n, mut secd, mut open, mut inner, mut locked) = (0, 0, 0, 0, 0);
    for (s, sec) in e.core_for_test().document().sections.iter().enumerate() {
        for (i, p) in sec.paragraphs.iter().enumerate() {
            n += 1;
            if p.controls.iter().any(|c| matches!(c, Control::SectionDef(_))) {
                secd += 1;
            }
            match base.unit_lock(s as u32, i as u32) {
                UnitLock::Open => open += 1,
                UnitLock::Inner(_) => inner += 1,
                UnitLock::Locked => locked += 1,
            }
        }
    }
    format!("문단 {n}, 구역 정의 {secd}, 열림 {open}, 단위 안 {inner}, 잠김 {locked}")
}

/// 열린 단위의 첫 그림(`float`면 떠 있는 것만). 열린 단위의 그림이 하나도 없으면(잠긴 것만) Err(true), 그림이 없으면 Err(false).
fn picture_target(e: &mut DocEngine, float: bool) -> Result<(PicRef, Picture), bool> {
    let pics: Vec<(PicRef, Picture)> = all_pictures(e).into_iter().filter(|(_, p)| !float || floating(p)).collect();
    if pics.is_empty() {
        return Err(false);
    }
    for (r, p) in pics {
        if !e.picture_locked_for_test(&r).unwrap_or(true) {
            return Ok((r, p));
        }
    }
    Err(true)
}

fn attempt(o: &[u8], scenario: &str) -> Attempt {
    let done = |outcome| Attempt { outcome, times: None, tags: None };
    let mut e = match open_editable(o) {
        Ok(e) => e,
        Err(out) => return done(out),
    };
    let hwpx = e.format() == DocFormat::Hwpx;
    let png = png_bytes(40, 30);
    let png_hash: [u8; 32] = Sha256::digest(&png).into();
    let before = picture_walk(e.core_for_test());
    let (cmd, target_wrap) = match scenario {
        "넣기" => {
            let Some(at) = insert_target(&mut e) else {
                eprintln!("  넣기 대상 없음: {}", unit_kinds(&mut e));
                return done(Outcome::NoTarget);
            };
            let name = match e.put_picture(png.clone()) {
                Ok(i) => i.name,
                Err(err) => return done(Outcome::EditRejected(format!("올리기 {:?}", err.code))),
            };
            (EditCmd::InsertPicture { at, name, width: None, height: None, placement: Placement::Inline }, false)
        }
        "크기·옮기기" => {
            let (r, pic) = match picture_target(&mut e, true) {
                Ok(x) => x,
                Err(true) => return done(Outcome::Blocked),
                Err(false) => return done(Outcome::NoTarget),
            };
            let (w, h) = (pic.common.width / 2, pic.common.height / 2);
            if w < PICTURE_MIN_HU || h < PICTURE_MIN_HU {
                return done(Outcome::NoTarget);
            }
            let cmd = EditCmd::SetPicture {
                target: r,
                width: Some(w),
                height: Some(h),
                natural: false,
                dx: MOVE_HU,
                dy: MOVE_HU,
                placement: None,
            };
            (cmd, wrap(&pic))
        }
        _ => {
            let (r, pic) = match picture_target(&mut e, false) {
                Ok(x) => x,
                Err(true) => return done(Outcome::Blocked),
                Err(false) => return done(Outcome::NoTarget),
            };
            (EditCmd::DeletePicture { target: r }, wrap(&pic))
        }
    };
    match e.apply(std::slice::from_ref(&cmd), 0) {
        Ok(_) => {}
        Err(err) if err.code == ErrorCode::PartLocked => {
            return done(if scenario == "지우기" { Outcome::Renumber } else { Outcome::Blocked })
        }
        Err(err) if err.code == ErrorCode::PictureUnrenderable => return done(Outcome::Unrenderable),
        Err(err) if err.code == ErrorCode::NotEditable => return done(Outcome::ViewOnly),
        Err(err) => return done(Outcome::EditRejected(format!("{:?}", err.code))),
    }
    // 편집 뒤 엔진의 그림(크기·옮기기만 본다).
    let mut engine_mismatch = false;
    let after_geom = match &cmd {
        EditCmd::SetPicture { target, width, height, .. } => {
            let Some(p) = pic_at(&e, target) else { return done(Outcome::Other("편집 뒤 그림 없음".into())) };
            engine_mismatch = Some(p.common.width) != *width || Some(p.common.height) != *height;
            Some((target.clone(), geom(p)))
        }
        _ => None,
    };
    let t0 = Instant::now();
    let snap = match e.export_for_save() {
        Ok(s) => s,
        Err(err) => return done(Outcome::Other(format!("내보내기 {:?}", err.code))),
    };
    let t_export = t0.elapsed().as_secs_f64() * 1000.0;
    let t1 = Instant::now();
    let out = match merge(&snap.base, &snap.r1, &snap.journal, &PreserveOptions::default()) {
        Ok((out, _)) => out,
        Err(err) => return done(Outcome::MergeFailed(merge_why(&err))),
    };
    let t_merge = t1.elapsed().as_secs_f64() * 1000.0;
    let t2 = Instant::now();
    let units = verify_units(&snap.base, &out, &snap.r1, &snap.journal);
    let t_units = t2.elapsed().as_secs_f64() * 1000.0;
    match units {
        Ok(()) => {}
        Err(VerifyFailure::Structure { .. }) => return done(Outcome::Structure),
        Err(VerifyFailure::Outside { .. }) => return done(Outcome::Outside),
        Err(other) => return done(Outcome::Other(format!("단위 검사 {other:?}"))),
    }
    let t3 = Instant::now();
    let checked = verify(&out, &snap.r1, &snap.text, &snap.pictures, &snap.shapes);
    let t_verify = t3.elapsed().as_secs_f64() * 1000.0;
    let mut times = Some(Times { export: t_export, merge: t_merge, units: t_units, verify: t_verify, walk: 0.0 });
    // 원본 바깥 바이트(검증 결과와 상관없이 본다: 병합이 잘못 쓴 것을 놓치지 않게).
    let new_bin = usize::from(scenario == "넣기");
    let tags = if hwpx {
        if let Err(why) = hwpx_outside_same(o, &out, new_bin) {
            eprintln!("  원본 바깥 {scenario}: {why}");
            return Attempt { outcome: Outcome::OtherStream, times, tags: None };
        }
        None
    } else {
        match hwp_outside_same(o, &out, new_bin, scenario == "크기·옮기기") {
            None => return Attempt { outcome: Outcome::OtherStream, times, tags: None },
            Some(grown) => {
                let has = cfb_streams(o).is_ok_and(|s| s.contains_key(LINE_SEG_TAGS));
                let rewritten = match (cfb_streams(o), cfb_streams(&out)) {
                    (Ok(so), Ok(sx)) => section_names(&so)
                        .unwrap_or_default()
                        .iter()
                        .filter(|n| so.get(*n) != sx.get(*n))
                        .count(),
                    _ => 0,
                };
                Some((has, grown, rewritten))
            }
        }
    };
    let with = |outcome| Attempt { outcome, times, tags };
    match checked {
        Ok(_) => {}
        Err(VerifyFailure::Pictures { .. }) => return with(Outcome::PicturesVerify),
        Err(VerifyFailure::PageCount { .. }) if target_wrap => return with(Outcome::LimitWrapPages),
        Err(VerifyFailure::PageCount { .. }) => return with(Outcome::VerifyFailed("PageCount".into())),
        Err(VerifyFailure::Text { .. }) => return with(Outcome::VerifyFailed("Text".into())),
        Err(VerifyFailure::DoesNotOpen) => return with(Outcome::VerifyFailed("DoesNotOpen".into())),
        Err(other) => return with(Outcome::Other(format!("검증 {other:?}"))),
    }
    let reopened = match DocEngine::open(&out) {
        Ok(r) => r,
        Err(_) => return with(Outcome::VerifyFailed("DoesNotOpen".into())),
    };
    let t4 = Instant::now();
    let got = picture_walk(reopened.core_for_test());
    if let Some(t) = times.as_mut() {
        t.walk = t4.elapsed().as_secs_f64() * 1000.0;
    }
    let with = |outcome| Attempt { outcome, times, tags };
    if got != snap.pictures || text_walk(reopened.core_for_test()) != snap.text {
        return with(Outcome::PictureDiff);
    }
    let count = |v: &[Option<[u8; 32]>], h: &[u8; 32]| v.iter().filter(|x| x.as_ref() == Some(h)).count();
    let ok = match scenario {
        "넣기" => got.len() == before.len() + 1 && count(&got, &png_hash) == count(&before, &png_hash) + 1,
        "지우기" => got.len() + 1 == before.len(),
        _ => {
            got.len() == before.len()
                && after_geom.as_ref().is_some_and(|(r, g)| pic_at(&reopened, r).map(geom).as_ref() == Some(g))
        }
    };
    if !ok {
        return with(Outcome::PictureDiff);
    }
    with(if engine_mismatch { Outcome::EngineMismatch } else { Outcome::Pass })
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
    r.hwpx = e.format() == DocFormat::Hwpx;
    if !matches!(e.format(), DocFormat::Hwp | DocFormat::Hwpx) {
        r.skipped = Some("hwp·hwpx 아님");
        return r;
    }
    if e.editability().reason == Some(NotEditableReason::HwpxNotReady) {
        r.skipped = Some("hwpx 꺼짐");
        return r;
    }
    let pics = picture_walk(e.core_for_test());
    r.pictures = pics.len();
    r.bin_bytes = e.core_for_test().document().bin_data_content.iter().map(|c| c.data.load().len() as u64).sum();
    drop(e);
    for s in SCENARIOS {
        let a = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| attempt(&o, s)))
            .unwrap_or(Attempt { outcome: Outcome::Panic, times: None, tags: None });
        r.attempts.push(a);
    }
    r
}

fn median(mut v: Vec<f64>) -> f64 {
    if v.is_empty() {
        return 0.0;
    }
    v.sort_by(|a, b| a.total_cmp(b));
    v[v.len() / 2]
}

#[derive(Default)]
struct Summary {
    seen: usize,
    skipped: BTreeMap<&'static str, usize>,
    timeouts: Vec<String>,
    per: BTreeMap<&'static str, BTreeMap<String, usize>>,
    merge_ms: BTreeMap<&'static str, Vec<f64>>,
}

#[test]
#[ignore = "그림 관문: BITGEUL_CORPUS_DIR가 있을 때 --ignored로 돌린다"]
fn picture_gate() {
    let Some(dir) = std::env::var_os("BITGEUL_CORPUS_DIR") else {
        eprintln!("BITGEUL_CORPUS_DIR 없음: 건너뜀");
        return;
    };
    std::panic::set_hook(Box::new(|info| {
        let at = info.location().map(|l| format!("{}:{}", l.file(), l.line())).unwrap_or_default();
        eprintln!("패닉 자리 {at}");
    }));
    let doc_secs = env_usize("BITGEUL_CORPUS_DOC_SECS").unwrap_or(300) as u64;
    let started = Instant::now();
    let mut sums: BTreeMap<&str, Summary> = BTreeMap::new();
    let mut failures: Vec<String> = Vec::new();
    for (ext, i, path) in sampled(Path::new(&dir)) {
        let label = format!("{ext}#{i}");
        let Ok(bytes) = std::fs::read(&path) else {
            *sums.entry(ext).or_default().skipped.entry("읽기 실패").or_default() += 1;
            continue;
        };
        let (tx, rx) = mpsc::channel();
        let t = Instant::now();
        std::thread::spawn(move || {
            let r = std::panic::catch_unwind(move || run_doc(bytes));
            let _ = tx.send(r);
        });
        let r = match rx.recv_timeout(Duration::from_secs(doc_secs)) {
            Ok(Ok(r)) => r,
            Ok(Err(_)) => {
                failures.push(format!("{label}: 문서 패닉"));
                *sums.entry(ext).or_default().per.entry("(문서)").or_default().entry("패닉".into()).or_default() += 1;
                continue;
            }
            Err(_) => {
                eprintln!("{label}: 시간 초과({doc_secs}초)");
                sums.entry(ext).or_default().timeouts.push(label);
                continue;
            }
        };
        let fmt = if r.hwpx { "hwpx" } else { "hwp" };
        let sum = sums.entry(fmt).or_default();
        if let Some(why) = r.skipped {
            *sum.skipped.entry(why).or_default() += 1;
            eprintln!("{label}({fmt}) 건너뜀 {why}");
            continue;
        }
        sum.seen += 1;
        let mut line =
            format!("{label}({fmt}) {}ms 그림 {} 묶음 {}B:", t.elapsed().as_millis(), r.pictures, r.bin_bytes);
        for (s, a) in SCENARIOS.iter().zip(&r.attempts) {
            let key = a.outcome.key();
            if let Some(c) = a.outcome.criterion() {
                failures.push(format!("{label} {s}: {c}"));
            }
            if let Some(t) = a.times {
                sum.merge_ms.entry(s).or_default().push(t.merge);
                // 기계용 줄: 형식, 시나리오, 그림 수, 묶음 바이트, 내보내기·병합·단위 검사·verify·그림 해시 ms, 순번.
                eprintln!(
                    "T\t{fmt}\t{s}\t{}\t{}\t{:.3}\t{:.3}\t{:.3}\t{:.3}\t{:.3}\t{label}",
                    r.pictures, r.bin_bytes, t.export, t.merge, t.units, t.verify, t.walk
                );
            }
            if let Some((has, grown, rewritten)) = a.tags {
                // 기계용 줄: 표지 스트림 있음, 늘어난 바이트, 갈아 쓴 구역 수.
                eprintln!("G\t{fmt}\t{s}\t{label}\t{has}\t{grown}\t{rewritten}");
            }
            line.push_str(&format!(" {s}={key}"));
            *sum.per.entry(s).or_default().entry(key).or_default() += 1;
        }
        eprintln!("{line}");
    }
    eprintln!("==== 그림 관문 요약 ({}초) ====", started.elapsed().as_secs());
    for (fmt, s) in &sums {
        eprintln!("[{fmt}] 본 문서 {}, 건너뜀 {:?}, 시간 초과 {} {:?}", s.seen, s.skipped, s.timeouts.len(), s.timeouts);
        for sc in SCENARIOS {
            let m = s.per.get(sc).cloned().unwrap_or_default();
            let ms = s.merge_ms.get(sc).cloned().unwrap_or_default();
            eprintln!("[{fmt}]   {sc}: {m:?} 병합 가운데 {:.2}ms(n={})", median(ms.clone()), ms.len());
        }
    }
    let hwp_insert_pass = sums.get("hwp").and_then(|s| s.per.get("넣기")).and_then(|m| m.get("통과")).copied().unwrap_or(0);
    for f in &failures {
        eprintln!("실패 {f}");
    }
    assert!(failures.is_empty(), "기준 실패 {}건", failures.len());
    // 넣기 통과 하한은 조각 없이 hwp 전체를 돌릴 때만 본다.
    if shard().is_none() && std::env::var("BITGEUL_GATE_ONLY").is_err() && sums.contains_key("hwp") {
        assert!(hwp_insert_pass >= HWP_INSERT_MIN, "hwp 넣기 통과 {hwp_insert_pass} < {HWP_INSERT_MIN}");
    }
}

// ---- 측정: 쪽 그림 목록 ----

/// 한 문서의 쪽 그림 목록 잼: (쪽당 최대, 부름 ms, 크기 읽기 ms, 쪽 수, 그림 수 합).
type PageStats = (usize, Vec<f64>, Vec<f64>, u32, usize);

#[test]
#[ignore = "측정: 쪽마다 그림 수의 최댓값과 쪽 그림 목록 비용"]
fn picture_page_stats() {
    let Some(dir) = std::env::var_os("BITGEUL_CORPUS_DIR") else { return };
    let doc_secs = env_usize("BITGEUL_CORPUS_DOC_SECS").unwrap_or(300) as u64;
    let mut max_per_page: Vec<(usize, String)> = Vec::new();
    let mut call_ms: Vec<f64> = Vec::new();
    let mut natural_ms: Vec<f64> = Vec::new();
    for (ext, i, path) in sampled(Path::new(&dir)) {
        let label = format!("{ext}#{i}");
        let Ok(bytes) = std::fs::read(&path) else { continue };
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let r = std::panic::catch_unwind(move || -> Option<PageStats> {
                let mut e = DocEngine::open(&bytes).ok()?;
                let pages = e.page_count();
                let mut best = 0usize;
                let mut calls = Vec::new();
                let mut nat = Vec::new();
                let mut total = 0usize;
                for p in 0..pages {
                    let t = Instant::now();
                    let got = e.pictures(&[p]).ok()?;
                    let ms = t.elapsed().as_secs_f64() * 1000.0;
                    let mut n = got.pages.first().map_or(0, |x| x.pictures.len());
                    if n >= PICTURES_PER_PAGE_MAX {
                        // 상한에 걸린 쪽: rhwp 쪽 개체 목록의 그림 항목을 그대로 센다(머리말·칸 따지지 않음).
                        let raw = e.core_for_test().get_page_control_layout_native(p).ok().unwrap_or_default();
                        n = raw.matches("\"image\"").count().max(n);
                    }
                    total += n;
                    best = best.max(n);
                    if n > 0 {
                        calls.push(ms);
                        // 같은 쪽 그림들의 원래 크기 읽기(묶음 바이트 읽기 + 머리 읽기, 묶음 번호마다 한 번)만 따로 잰다.
                        let mut ids: Vec<u16> = Vec::new();
                        for it in &got.pages[0].pictures {
                            if let Some(pic) = pic_at(&e, &it.at) {
                                if !ids.contains(&pic.image_attr.bin_data_id) {
                                    ids.push(pic.image_attr.bin_data_id);
                                }
                            }
                        }
                        let t = Instant::now();
                        for id in ids {
                            let doc = e.core_for_test().document();
                            if let Some(c) = usize::from(id).checked_sub(1).and_then(|k| doc.bin_data_content.get(k)) {
                                let b = c.data.load();
                                let _ = image::ImageReader::new(Cursor::new(b)).with_guessed_format().ok().and_then(|r| r.into_dimensions().ok());
                            }
                        }
                        nat.push(t.elapsed().as_secs_f64() * 1000.0);
                    }
                }
                Some((best, calls, nat, pages, total))
            });
            let _ = tx.send(r);
        });
        match rx.recv_timeout(Duration::from_secs(doc_secs)) {
            Ok(Ok(Some((best, calls, nat, pages, total)))) => {
                eprintln!(
                    "{label} 쪽 {pages} 그림 {total} 쪽당 최대 {best} 부름 가운데 {:.2}ms 최대 {:.2}ms 크기 읽기 가운데 {:.2}ms",
                    median(calls.clone()),
                    calls.iter().copied().fold(0.0, f64::max),
                    median(nat.clone())
                );
                max_per_page.push((best, label));
                call_ms.extend(calls);
                natural_ms.extend(nat);
            }
            Ok(_) => eprintln!("{label} 못 엶·패닉"),
            Err(_) => eprintln!("{label} 시간 초과"),
        }
    }
    max_per_page.sort();
    let top: Vec<_> = max_per_page.iter().rev().take(5).collect();
    eprintln!("==== 쪽 그림 목록 ====");
    eprintln!("문서 {}, 쪽당 그림 최대 위 5 {top:?}", max_per_page.len());
    let mx = |v: &[f64]| v.iter().copied().fold(0.0f64, f64::max);
    eprintln!(
        "그림 있는 쪽 부름 {}번: 가운데 {:.2}ms, 최대 {:.2}ms / 그 가운데 크기 읽기: 가운데 {:.2}ms, 최대 {:.2}ms",
        call_ms.len(),
        median(call_ms.clone()),
        mx(&call_ms),
        median(natural_ms.clone()),
        mx(&natural_ms)
    );
}

// ---- 측정: 표지 없는 hwp, 그림을 품은 단위의 최상위 글 고침 ----

fn svgs(e: &mut DocEngine, max: u32) -> Vec<String> {
    (0..e.page_count().min(max)).map(|p| e.render_svg(p).map(|s| clip_ids(&s)).unwrap_or_default()).collect()
}

/// 자르기 경로 id(`…-clip-N`)를 처음 나온 차례 번호로 바꾼다(`tests/picture_save_hwp.rs`와 같다).
fn clip_ids(svg: &str) -> String {
    let mut seen: Vec<String> = Vec::new();
    let mut out = String::with_capacity(svg.len());
    let mut rest = svg;
    while let Some(i) = rest.find("-clip-") {
        let head = &rest[..i];
        let kind_start = head.rfind(|c: char| !c.is_ascii_alphanumeric()).map_or(0, |k| k + 1);
        let digits = rest[i + 6..].find(|c: char| !c.is_ascii_digit()).unwrap_or(rest.len() - i - 6);
        let key = rest[kind_start..i + 6 + digits].to_string();
        let n = seen.iter().position(|k| *k == key).unwrap_or_else(|| {
            seen.push(key.clone());
            seen.len() - 1
        });
        out.push_str(&rest[..i + 6]);
        out.push_str(&n.to_string());
        rest = &rest[i + 6 + digits..];
    }
    out.push_str(rest);
    out
}

/// 쪽 비교 상한(큰 문서에서 시간을 줄인다).
const SVG_PAGES_MAX: u32 = 60;

/// 그림을 품은 최상위 문단 하나(단위 종류: "Inner"·"Open")에 글 "가"를 넣어 저장 → 결과 글.
fn untagged_case(o: &[u8], sec: u32, para: u32) -> String {
    let mut e = match DocEngine::open(o) {
        Ok(e) => e,
        Err(_) => return "열기 실패".into(),
    };
    let at = TextPos { section: sec, para, offset: 0, cell: vec![] };
    if let Err(err) = e.apply(&[EditCmd::InsertText { at, text: "가".into() }], 0) {
        return format!("편집 거절({:?})", err.code);
    }
    let pages = e.page_count();
    let before = svgs(&mut e, SVG_PAGES_MAX);
    let Ok(snap) = e.export_for_save() else { return "내보내기 실패".into() };
    let out = match merge(&snap.base, &snap.r1, &snap.journal, &PreserveOptions::default()) {
        Ok((out, _)) => out,
        Err(err) => return format!("병합 거절({})", merge_why(&err)),
    };
    if let Err(f) = verify_units(&snap.base, &out, &snap.r1, &snap.journal) {
        return format!("단위 검사({f:?})");
    }
    if let Err(f) = verify(&out, &snap.r1, &snap.text, &snap.pictures, &snap.shapes) {
        return match f {
            VerifyFailure::PageCount { .. } => "검증 쪽 수".into(),
            other => format!("검증({other:?})"),
        };
    }
    let Ok(mut re) = DocEngine::open(&out) else { return "다시 열기 실패".into() };
    if re.page_count() == pages && svgs(&mut re, SVG_PAGES_MAX) == before {
        return "같음".into();
    }
    // 엔진과 다르면 R1 자신을 다시 연 것과 견준다: 같으면 rhwp 왕복 차이(병합과 무관), 다르면 병합이 만든 차이.
    let merged = (re.page_count(), svgs(&mut re, SVG_PAGES_MAX));
    let Ok(mut r1) = DocEngine::open(&snap.r1) else { return "R1 다시 열기 실패".into() };
    let what = if merged.0 != pages { "쪽 수 다름" } else { "SVG 다름" };
    if (r1.page_count(), svgs(&mut r1, SVG_PAGES_MAX)) == merged {
        format!("{what}(= 다시 연 R1)")
    } else {
        format!("{what}(≠ 다시 연 R1)")
    }
}

#[test]
#[ignore = "측정: 표지 없는 hwp에서 그림을 품은 단위의 최상위 글 고침"]
fn untagged_picture_unit_text_edit() {
    let Some(dir) = std::env::var_os("BITGEUL_CORPUS_DIR") else { return };
    let doc_secs = env_usize("BITGEUL_CORPUS_DOC_SECS").unwrap_or(300) as u64;
    let mut tally: BTreeMap<String, usize> = BTreeMap::new();
    let mut docs: BTreeMap<&'static str, usize> = BTreeMap::new();
    let mut files = Vec::new();
    collect(Path::new(&dir), "hwp", &mut files);
    files.sort();
    let sh = shard();
    for (i, path) in files.into_iter().enumerate().filter(|(i, _)| sh.is_none_or(|(k, n)| i % n == k)) {
        let label = format!("hwp#{i}");
        let Ok(bytes) = std::fs::read(&path) else { continue };
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let r = std::panic::catch_unwind(move || -> Option<Vec<(&'static str, String)>> {
                let o = bytes;
                let st = cfb_streams(&o).ok()?;
                if st.contains_key(LINE_SEG_TAGS) {
                    return None;
                }
                let mut e = DocEngine::open(&o).ok()?;
                if e.format() != DocFormat::Hwp || !e.editability().editable {
                    return None;
                }
                let base = e.ensure_base_for_test().ok()?;
                // 단위 종류별 첫 대상: 최상위 문단(구역 정의 문단 말고)이 그림을 품고(칸 안 포함) 최상위 글이 열림.
                let mut picks: Vec<(&'static str, u32, u32)> = Vec::new();
                for (s, sec) in e.core_for_test().document().sections.iter().enumerate() {
                    for (k, p) in sec.paragraphs.iter().enumerate() {
                        if p.controls.iter().any(|c| matches!(c, Control::SectionDef(_))) {
                            continue;
                        }
                        let mut v = Vec::new();
                        pictures_in(p, s as u32, k as u32, &mut Vec::new(), &mut v);
                        if v.is_empty() {
                            continue;
                        }
                        // 편집 전이라 모형 문단 번호 = 원본 단위 번호.
                        let (s, k) = (s as u32, k as u32);
                        let kind = match base.unit_lock(s, k) {
                            UnitLock::Inner(_) => "Inner",
                            UnitLock::Open => "Open",
                            UnitLock::Locked => continue,
                        };
                        if base.lock_at(s, k, &[], Need::Text) || picks.iter().any(|x| x.0 == kind) {
                            continue;
                        }
                        picks.push((kind, s, k));
                    }
                }
                drop(e);
                Some(picks.into_iter().map(|(kind, s, k)| (kind, untagged_case(&o, s, k))).collect())
            });
            let _ = tx.send(r);
        });
        match rx.recv_timeout(Duration::from_secs(doc_secs)) {
            Ok(Ok(Some(v))) => {
                if !v.is_empty() {
                    eprintln!("{label}: {v:?}");
                }
                for (kind, out) in v {
                    *docs.entry(kind).or_default() += 1;
                    *tally.entry(format!("{kind}: {out}")).or_default() += 1;
                }
            }
            Ok(Ok(None)) => {}
            Ok(Err(_)) => eprintln!("{label}: 패닉"),
            Err(_) => eprintln!("{label}: 시간 초과"),
        }
    }
    eprintln!("==== 표지 없는 hwp, 그림 단위 최상위 글 고침 ====");
    eprintln!("문서 수(단위 종류별) {docs:?}");
    eprintln!("결과 {tally:?}");
}

// ---- 측정: 줄 배치 표지 스트림 ----

/// 표지 스트림이 인증하는 구역 해시들.
fn tag_digests(s: &BTreeMap<String, Vec<u8>>) -> Vec<[u8; 32]> {
    let Some(body) = s.get(LINE_SEG_TAGS).and_then(|b| b.strip_prefix(b"RHWPLT01".as_slice())) else { return Vec::new() };
    if body.len() % 32 != 0 {
        return Vec::new();
    }
    body.chunks(32).filter_map(|c| c.try_into().ok()).collect()
}

/// 표지 있는 hwp 표본에서 첫 열린 최상위 문단 처음에 "가"를 넣어 저장하고, 표지 스트림이 늘었는지와 늘지 않은 까닭을
/// 갈아 쓴 구역마다 가른다: O 구역이 인증되지 않음, R1 구역이 인증되지 않음, 병합 구역 해시가 이미 있음, 상한 넘음.
#[test]
#[ignore = "측정: 줄 배치 표지 스트림이 저장마다 자라는 양과 덧붙지 않은 까닭"]
fn line_seg_tag_growth() {
    let Some(dir) = std::env::var_os("BITGEUL_CORPUS_DIR") else { return };
    let doc_secs = env_usize("BITGEUL_CORPUS_DOC_SECS").unwrap_or(300) as u64;
    let mut files = Vec::new();
    collect(Path::new(&dir), "hwp", &mut files);
    files.sort();
    let sh = shard();
    let mut tally: BTreeMap<String, usize> = BTreeMap::new();
    for (i, path) in files.into_iter().enumerate().filter(|(i, _)| sh.is_none_or(|(k, n)| i % n == k)) {
        let label = format!("hwp#{i}");
        let Ok(bytes) = std::fs::read(&path) else { continue };
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let r = std::panic::catch_unwind(move || -> Option<String> {
                let o = bytes;
                let so = cfb_streams(&o).ok()?;
                let otags = so.get(LINE_SEG_TAGS)?.clone();
                let mut e = match DocEngine::open(&o) {
                    Ok(e) => e,
                    Err(_) => return Some("열기 실패".into()),
                };
                if !e.editability().editable {
                    return Some("고칠 수 없음".into());
                }
                let Ok(base) = e.ensure_base_for_test() else { return Some("기준 없음".into()) };
                // `tests/corpus_save.rs`가 고르는 대상이 있는가(본문: 글 6자 이상·문단 1 이상·자기와 앞 문단 통째 열림,
                // 표: 통째 열린 문단의 첫 표). 없으면 그 관문은 이 문서를 저장하지 않아 표지가 덧붙을 일이 없다.
                let doc = e.core_for_test().document();
                let mut body = "없음";
                let mut table = "없음";
                for (s, sec) in doc.sections.iter().enumerate() {
                    for (k, p) in sec.paragraphs.iter().enumerate() {
                        let (s, k) = (s as u32, k as u32);
                        if p.text.chars().count() > 5 && k > 0 {
                            if base.unit_open(s, k) && base.unit_open(s, k - 1) {
                                body = "있음";
                            } else if body == "없음" {
                                body = "모두 잠김";
                            }
                        }
                        let has_table = p.controls.iter().any(|c| matches!(c, Control::Table(t) if t.cells.first().is_some_and(|c| !c.paragraphs.is_empty())));
                        if has_table {
                            if base.unit_open(s, k) {
                                table = "있음";
                            } else if table == "없음" {
                                table = "모두 잠김";
                            }
                        }
                    }
                }
                let picks = format!("[corpus_save 대상: 본문 {body}, 표 {table}]");
                let Some(at) = insert_target(&mut e) else { return Some(format!("열린 문단 없음 {picks}")) };
                if e.apply(&[EditCmd::InsertText { at, text: "가".into() }], 0).is_err() {
                    return Some("편집 거절".into());
                }
                let snap = e.export_for_save().ok()?;
                let out = match merge(&snap.base, &snap.r1, &snap.journal, &PreserveOptions::default()) {
                    Ok((out, _)) => out,
                    Err(err) => return Some(format!("병합 거절({})", merge_why(&err))),
                };
                let (sr, sx) = (cfb_streams(&snap.r1).ok()?, cfb_streams(&out).ok()?);
                let grown = sx.get(LINE_SEG_TAGS).map_or(0, |x| x.len().saturating_sub(otags.len()));
                let (co, cr) = (compressed(&so).ok()?, compressed(&sr).ok()?);
                let (ot, rt) = (tag_digests(&so), tag_digests(&sr));
                let mut why: Vec<&str> = Vec::new();
                for name in section_names(&so).ok()? {
                    let (ob, rb) = (plain(&so, &name, co).ok()?, plain(&sr, &name, cr).ok()?);
                    if ob == rb || so.get(&name) == sx.get(&name) {
                        continue;
                    }
                    let d = |b: &[u8]| -> [u8; 32] { Sha256::digest(b).into() };
                    let merged = plain(&sx, &name, co).ok()?;
                    why.push(match (ot.contains(&d(&ob)), rt.contains(&d(&rb))) {
                        (false, _) => "O 구역 인증 안 됨",
                        (true, false) => "R1 구역 인증 안 됨",
                        (true, true) if ot.contains(&d(&merged)) => "병합 구역 해시 이미 있음",
                        (true, true) if grown == 0 => "상한 넘음·그 밖",
                        (true, true) => "덧붙음",
                    });
                }
                if why.is_empty() {
                    return Some(format!("갈아 쓴 구역 없음 {picks}"));
                }
                why.sort();
                why.dedup();
                Some(format!("{} (+{grown}B) {picks}", why.join("+")))
            });
            let _ = tx.send(r);
        });
        match rx.recv_timeout(Duration::from_secs(doc_secs)) {
            Ok(Ok(Some(v))) => {
                eprintln!("{label}: {v}");
                let key = v.split(" (+").next().unwrap_or(&v).to_string();
                *tally.entry(key).or_default() += 1;
            }
            Ok(Ok(None)) => {}
            Ok(Err(_)) => eprintln!("{label}: 패닉"),
            Err(_) => eprintln!("{label}: 시간 초과"),
        }
    }
    eprintln!("==== 줄 배치 표지 ====");
    eprintln!("{tally:?}");
}

#[test]
fn only_items_inserted_rules() {
    let o = "<a>\n  <opf:item id=\"x\"/>\n</opf:manifest>";
    let x = "<a>\n  <opf:item id=\"x\"/>\n  <opf:item id=\"y\" href=\"BinData/y.png\"/>\n</opf:manifest>";
    assert!(only_items_inserted(o, x));
    assert!(only_items_inserted(o, o));
    assert!(!only_items_inserted(o, &x.replace("<a>", "<b>")));
    assert!(!only_items_inserted(o, &x.replace("opf:item id=\"y\"", "opf:spine id=\"y\"")));
    // 매니페스트 끝 바로 앞에 끼움: 같은 앞부분이 끼운 `<`까지 먹는다.
    let o = "<opf:manifest></opf:manifest>";
    assert!(only_items_inserted(o, "<opf:manifest><opf:item id=\"y\"/></opf:manifest>"));
}

// ---- 측정: 넣기 → 그려 보기 시간(testkit) ----

/// 4000×3000 회색 잡음 JPEG(rhwp가 PNG로 바꿔 쪽 SVG 한도를 넘긴다, 조사 P4).
fn gray_noise_jpeg(w: u32, h: u32) -> Vec<u8> {
    let mut seed = 0x9e37_79b9_u32;
    let img = image::GrayImage::from_fn(w, h, |_, _| {
        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        image::Luma([(seed >> 24) as u8])
    });
    let mut out = Cursor::new(Vec::new());
    image::DynamicImage::ImageLuma8(img).write_to(&mut out, image::ImageFormat::Jpeg).expect("JPEG");
    out.into_inner()
}

/// testkit 문서에 큰 색 JPEG(1800×1350 잡음, 약 3MB)을 글자처럼 넣는 시간(그려 보기 포함), 그 뒤 쪽 그리기·내보내기 시간,
/// 회색 잡음 JPEG을 넣어 `PICTURE_UNRENDERABLE`로 거두기까지의 시간.
#[test]
#[ignore = "측정: 넣기 → 그려 보기 시간(release로 돌린다)"]
fn insert_render_timing() {
    use bitgeul_core::testkit::{jpeg_bytes, picture_fixture};
    let color = jpeg_bytes(1800, 1350, false, true);
    let gray = gray_noise_jpeg(4000, 3000);
    eprintln!("색 JPEG {}B, 회색 잡음 JPEG {}B", color.len(), gray.len());
    for hwpx in [false, true] {
        let mut e = DocEngine::open(&picture_fixture(hwpx)).unwrap();
        e.render_svg(0).unwrap();
        let t = Instant::now();
        let name = e.put_picture(color.clone()).unwrap().name;
        let put = t.elapsed().as_secs_f64() * 1000.0;
        let at = TextPos { section: 0, para: 5, offset: 1, cell: vec![] };
        let t = Instant::now();
        let r = e.apply(&[EditCmd::InsertPicture { at: at.clone(), name, width: None, height: None, placement: Placement::Inline }], 0);
        let apply = t.elapsed().as_secs_f64() * 1000.0;
        assert!(r.is_ok(), "{r:?}");
        let t = Instant::now();
        let svg = e.render_svg(0).unwrap().len(); // 넣기의 그려 보기가 채운 캐시
        let render = t.elapsed().as_secs_f64() * 1000.0;
        let t = Instant::now();
        e.export_for_save().unwrap();
        let export = t.elapsed().as_secs_f64() * 1000.0;
        let gname = e.put_picture(gray.clone()).unwrap().name;
        let t = Instant::now();
        let g = e.apply(&[EditCmd::InsertPicture { at, name: gname, width: None, height: None, placement: Placement::Inline }], 1);
        let refuse = t.elapsed().as_secs_f64() * 1000.0;
        let code = g.err().map(|err| err.code);
        eprintln!(
            "hwpx={hwpx}: 올리기 {put:.1}ms, 넣기(그려 보기 포함) {apply:.1}ms, 다시 그리기 {render:.1}ms(SVG {svg}B), 내보내기 {export:.1}ms, 회색 잡음 넣기 {code:?} {refuse:.1}ms"
        );
        assert_eq!(code, Some(ErrorCode::PictureUnrenderable));
    }
}
