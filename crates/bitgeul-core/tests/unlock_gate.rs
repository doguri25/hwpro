//! 잠긴 표 풀기 관문(M3a T11): hwp·hwpx 표본에서 단위 안 병합(①)·개체를 품은 최상위 문단 글(②)·확장 컨트롤
//! 덧붙은 값(③, 지금 상수)으로 열린 칸 문단을 고쳐 제품 길(apply → export_for_save → merge → verify_units → verify →
//! 다시 열기)로 저장해 본다. 잠금 검사는 켠 채다.
//!
//! `BITGEUL_CORPUS_DIR=<폴더> cargo test --release -p bitgeul-core --all-features --test unlock_gate -- --ignored --nocapture`
//!
//! 환경 변수: `BITGEUL_CORPUS_DIR`(없으면 바로 통과), `BITGEUL_CORPUS_SKIP`(형식마다 앞에서 N개 건너뜀),
//! `BITGEUL_CORPUS_LIMIT`(형식마다 N개만), `BITGEUL_CORPUS_SHARD`(`i/n`: 순번 % n == i만),
//! `BITGEUL_CORPUS_DOC_SECS`(문서 하나 시간 한도, 기본 300초), `BITGEUL_GATE_FORMATS`(`hwp`, `hwpx`, 기본 둘 다),
//! `BITGEUL_GATE_ONLY`(`hwp:222,hwpx:5`처럼 그 순번만).
//!
//! 남의 문서이므로 이름·경로·내용을 찍지 않는다. 형식과 순번(형식마다 정렬한 경로 순), 숫자, 레코드 태그·요소 이름만 찍는다.
//!
//! 고르기: 기준의 `Inner` 단위에서 `lock_at(.., Text)`이 거짓인 칸 문단(모든 깊이)을 문서마다 3개까지, 서로 다른 단위
//! 먼저, 칸 길 2 이상이 있으면 그것을 하나 넣는다. ②는 `top_text`로 글이 열린 뿌리 하나.
//! 시나리오(시도마다 새 엔진): 짧게(끝에 "가나"), 길게(끝에 80자), 나누기(가운데), 지우기(컨트롤 자리가 걸리지 않는
//! 첫 두 글자), 합치기(칸 문단 번호 1 이상이면 앞과, 0이면 뒤 문단을 이 문단에), 바꾸기(지우기와 같은 두 글자 → "검사"), 최상위(뿌리 [0]에 "가").
//! 기준(하나라도 어기면 실패): 안 열림·글 다름·그림 다름(`VerifyFailure::Pictures`)·Structure·Outside·다른 스트림 다름·패닉 0, 짧게·길게·바꾸기·최상위의
//! "고칠 때 막음" 0. 병합 거절(why별)·PageCount는 세고 막지 않는다. 병합 거절은 어느 마디의 자기 부분이 다른지
//! (마디 길·레코드 태그/요소 이름·몸 안 바이트 범위)를 찍는다.
#![cfg(feature = "testkit")]

use std::collections::BTreeMap;
use std::io::{Cursor, Read};
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use bitgeul_core::engine::{DocEngine, INNER_EXT_PAYLOAD};
use bitgeul_core::preserve::hwpx::{section_paths, section_prefix, top_units};
use bitgeul_core::preserve::records::{cfb_streams, compressed, parse_recs, plain, section_names, unit_slices};
use bitgeul_core::preserve::tree::{hwp_tree, hwpx_tree, Kind, Node};
use bitgeul_core::preserve::{
    merge, text_walk, verify, verify_units, BaseFormat, CaptureOptions, Need, ParaLock, PreserveBase, PreserveError,
    PreserveOptions, UnitLock, VerifyFailure,
};
use bitgeul_core::protocol::{CellStep, DocFormat, EditCmd, ErrorCode, NotEditableReason, TextPos};
use rhwp::model::control::Control;
use rhwp::model::paragraph::Paragraph;

const SCENARIOS: [&str; 7] = ["짧게", "길게", "나누기", "지우기", "합치기", "바꾸기", "최상위"];
/// "고칠 때 막음"이 기준 위반인 시나리오(골랐으면 글이 열려 있어야 한다).
const MUST_OPEN: [&str; 4] = ["짧게", "길게", "바꾸기", "최상위"];
/// 문서마다 고르는 칸 문단 수.
const PICK: usize = 3;
/// 80자.
const LONG: &str = "가나다라마바사아자차카타파하가나다라마바사아자차카타파하가나다라마바사아자차카타파하가나다라마바사아자차카타파하가나다라마바사아자차카타파하가나다라마바사아자차카타";

/// 관문 선택지: ①·②를 켜고 ③은 지금 상수.
const OPT: CaptureOptions = CaptureOptions { inner: true, top_text: true, ext_payload: INNER_EXT_PAYLOAD };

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

/// 시도 하나의 결과.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
enum Outcome {
    Pass,
    /// 쪽 수 검사(`PageCount`)만 다름(기준 밖).
    PageCount,
    /// 고칠 때 `PART_LOCKED`.
    Blocked,
    /// 대상 아님(지우기·바꾸기에 쓸 두 글자가 없음, 합치기에 앞 문단이 없음, 최상위 대상 없음).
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
    OtherStream,
    /// 검증의 그림 다름(`VerifyFailure::Pictures`): 글만 고쳤는데 그림 바이트가 달라짐.
    Pictures,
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
            Outcome::OtherStream => Some("다른 스트림 다름"),
            Outcome::Pictures => Some("그림 다름"),
            Outcome::Panic => Some("패닉"),
            _ => None,
        }
    }

    fn key(&self) -> String {
        match self {
            Outcome::Pass => "통과".into(),
            Outcome::PageCount => "쪽 수 다름".into(),
            Outcome::Blocked => "고칠 때 막음".into(),
            Outcome::NoTarget => "대상 아님".into(),
            Outcome::EditRejected(c) => format!("편집 거절({c})"),
            Outcome::MergeFailed(w) => format!("병합 거절({w})"),
            Outcome::Other(w) => format!("그 밖({w})"),
            c => c.criterion().unwrap_or("?").to_string(),
        }
    }
}

/// 시도 하나: 결과, (병합 ms, 단위 검사 ms, verify ms), 병합 거절 진단.
struct Attempt {
    outcome: Outcome,
    times: Option<(f64, f64, f64)>,
    diag: Option<String>,
}

#[derive(Default)]
struct DocResult {
    skipped: Option<&'static str>,
    hwpx: bool,
    /// 열린 칸 문단 수(고르기 전), 그 가운데 단순 순번(모형 순번 = 나무 순번)으로는 짝이 안 맞는 것.
    candidates: usize,
    mismatched: usize,
    /// 모든 깊이의 칸 문단 수(Inner 단위 안).
    inner_cells: usize,
    /// ②로 글이 열린 뿌리 수.
    top_open: usize,
    /// 고른 대상마다 (칸 길 깊이(최상위는 0), 단순 순번 어긋남, 시나리오 결과).
    picked: Vec<(usize, bool, Vec<Attempt>)>,
}

/// 고칠 자리: 구역, 최상위 문단, 칸 길(빈 길이면 최상위 문단).
#[derive(Clone, Debug)]
struct Target {
    sec: u32,
    para: u32,
    cell: Vec<CellStep>,
    /// 단순 순번으로는 짝이 안 맞는가(길 어딘가에서 모형 컨트롤·칸 순번 ≠ 나무 순번).
    mismatch: bool,
}

/// `p` 아래 칸 문단마다(모든 깊이) 칸 길, 지도, 단순 순번 어긋남.
fn walk_cells<'a>(
    p: &'a ParaLock,
    path: &mut Vec<CellStep>,
    mism: bool,
    out: &mut Vec<(Vec<CellStep>, &'a ParaLock, bool)>,
) {
    for (c, t) in p.controls.iter().enumerate() {
        let Some(t) = t else { continue };
        for (k, cell) in t.cells.iter().enumerate() {
            let m = mism || t.tree as usize != c || cell.tree as usize != k;
            for (i, q) in cell.paras.iter().enumerate() {
                path.push(CellStep { control: c as u32, cell: k as u32, para: i as u32 });
                out.push((path.clone(), q, m));
                walk_cells(q, path, m, out);
                path.pop();
            }
        }
    }
}

/// 열린 칸 문단들, 모든 칸 문단 수, ②로 열린 뿌리들.
fn candidates(base: &PreserveBase) -> (Vec<Target>, usize, Vec<Target>) {
    let mut out = Vec::new();
    let mut all = 0usize;
    let mut tops = Vec::new();
    for (s, units) in base.locks.iter().enumerate() {
        for (i, l) in units.iter().enumerate() {
            let UnitLock::Inner(u) = l else { continue };
            let (s, i) = (s as u32, i as u32);
            if !base.lock_at(s, i, &[], Need::Text) {
                tops.push(Target { sec: s, para: i, cell: Vec::new(), mismatch: false });
            }
            let mut cells = Vec::new();
            walk_cells(&u.root, &mut Vec::new(), false, &mut cells);
            all += cells.len();
            for (path, _, m) in cells {
                if !base.lock_at(s, i, &path, Need::Text) {
                    out.push(Target { sec: s, para: i, cell: path, mismatch: m });
                }
            }
        }
    }
    (out, all, tops)
}

/// 문서마다 `PICK`개까지: 칸 길 2 이상이 있으면 하나는 그것, 그다음 서로 다른 단위, 그다음 아무것.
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

/// 대상 칸 문단이 든 칸 목록의 문단 수(최상위면 0).
fn list_len(e: &DocEngine, t: &Target) -> usize {
    let Some((last, outer)) = t.cell.split_last() else { return 0 };
    let up = Target { cell: outer.to_vec(), ..t.clone() };
    let Some(p) = para_of(e, &up) else { return 0 };
    match p.controls.get(last.control as usize) {
        Some(Control::Table(tb)) => tb.cells.get(last.cell as usize).map_or(0, |c| c.paragraphs.len()),
        _ => 0,
    }
}

/// 시나리오의 명령. 지우기·바꾸기는 컨트롤 자리가 `[a, a + 2]`에 없는 첫 두 글자. 최상위는 칸 길이 빈 대상만.
/// 합치기는 칸 문단 번호 1 이상이면 앞 문단과, 0이면 (목록에 문단이 둘 이상일 때) 뒤 문단을 이 문단에 합친다.
fn command(p: &Paragraph, t: &Target, scenario: &str, list_len: usize) -> Option<EditCmd> {
    let chars: Vec<char> = p.text.chars().collect();
    let len = chars.len() as u32;
    let ctrl: Vec<usize> = p.control_text_positions();
    let window = || (0..chars.len().saturating_sub(1)).find(|a| !ctrl.iter().any(|c| *a <= *c && *c <= a + 2));
    let top = t.cell.is_empty();
    match scenario {
        "최상위" if top => Some(EditCmd::InsertText { at: at(t, 0), text: "가".into() }),
        _ if top => None,
        "짧게" => Some(EditCmd::InsertText { at: at(t, len), text: "가나".into() }),
        "길게" => Some(EditCmd::InsertText { at: at(t, len), text: LONG.into() }),
        "나누기" => Some(EditCmd::SplitParagraph { at: at(t, len / 2) }),
        "지우기" => {
            let a = window()? as u32;
            Some(EditCmd::DeleteRange { from: at(t, a), to: at(t, a + 2) })
        }
        "합치기" => {
            // 칸 문단 번호 1 이상이면 앞과, 0이면 뒤 문단을 이 문단에 합친다.
            let last = t.cell.last()?;
            if last.para > 0 {
                return Some(EditCmd::JoinWithPrevious { at: at(t, 0) });
            }
            if list_len < 2 {
                return None;
            }
            let mut next = t.clone();
            next.cell.last_mut()?.para = 1;
            Some(EditCmd::JoinWithPrevious { at: at(&next, 0) })
        }
        "바꾸기" => {
            let a = window()?;
            let expect: String = chars[a..a + 2].iter().collect();
            let a = a as u32;
            Some(EditCmd::ReplaceRange { start: at(t, a), end: at(t, a + 2), text: "검사".into(), expect })
        }
        _ => None,
    }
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

// ---- 다른 스트림·항목 ----

/// rhwp 줄 배치 표지 스트림(rhwp 0.9.2 `model/line_seg_tags.rs`: 머리 `RHWPLT01` 뒤에 구역 다이제스트(SHA-256)
/// 32바이트씩). 보존 병합은 O에 이 스트림이 있으면 갈아 쓴 구역의 다이제스트를 O 바이트 뒤에 덧붙인다.
const LINE_SEG_TAGS: &str = "/RhwpLineSegTags";
const LINE_SEG_TAG_LEN: usize = 32;

/// hwp 레코드 아닌 스트림(`/DocInfo`·`/BodyText/Section*` 말고): 새 스트림·빠진 스트림이 없고 모두 O와 바이트까지
/// 같다. 예외 하나: O에 있던 `/RhwpLineSegTags`는 O 바이트로 시작하고, 늘어난 길이가 항목(32바이트)의 배수이며,
/// 늘어난 항목 수가 갈아 쓴 구역 수(`rewritten`) 이하면 같다고 본다. 덧붙은 항목 수를 돌려준다.
/// (`tests/corpus_save.rs`의 `other_streams_same`과 같은 규칙.)
fn record_free_streams_same(
    so: &BTreeMap<String, Vec<u8>>,
    sx: &BTreeMap<String, Vec<u8>>,
    rewritten: usize,
) -> Option<usize> {
    if so.keys().ne(sx.keys()) {
        return None;
    }
    let mut added = 0;
    for (n, v) in so {
        if n == "/DocInfo" || n.starts_with("/BodyText/Section") || &sx[n] == v {
            continue;
        }
        let tail = if n == LINE_SEG_TAGS { sx[n].strip_prefix(v.as_slice()) } else { None }?;
        if tail.len() % LINE_SEG_TAG_LEN != 0 || tail.len() / LINE_SEG_TAG_LEN > rewritten {
            return None;
        }
        added += tail.len() / LINE_SEG_TAG_LEN;
    }
    Some(added)
}

/// 병합본의 단위 밖 부분이 O와 같은가: hwp는 새·빠진 스트림 없음, 레코드 아닌 스트림 같음(표지 덧붙임만 예외), DocInfo(풀린 것) 같음.
/// hwpx는 항목 이름·순서·압축 방식 같음, 구역 XML 말고 항목 바이트 같음.
fn other_streams_same(o: &[u8], out: &[u8], hwpx: bool) -> bool {
    if hwpx {
        let raw = |b: &[u8]| -> Option<Vec<(String, zip::CompressionMethod, Vec<u8>)>> {
            let mut z = zip::ZipArchive::new(Cursor::new(b)).ok()?;
            (0..z.len())
                .map(|i| {
                    let mut f = z.by_index_raw(i).ok()?;
                    let mut v = Vec::new();
                    f.read_to_end(&mut v).ok()?;
                    Some((f.name().ok()?.into_owned(), f.compression(), v))
                })
                .collect()
        };
        let (Some(eo), Some(ex), Ok(sections)) = (raw(o), raw(out), section_paths(o)) else { return false };
        if eo.iter().map(|e| (&e.0, e.1)).ne(ex.iter().map(|e| (&e.0, e.1))) {
            return false;
        }
        eo.iter().zip(&ex).all(|(a, b)| a.2 == b.2 || sections.contains(&a.0))
    } else {
        let (Ok(so), Ok(sx)) = (cfb_streams(o), cfb_streams(out)) else { return false };
        let rewritten = so.iter().filter(|(n, v)| n.starts_with("/BodyText/Section") && sx.get(*n) != Some(v)).count();
        if record_free_streams_same(&so, &sx, rewritten).is_none() {
            return false;
        }
        let (co, cx) = (compressed(&so).unwrap_or(false), compressed(&sx).unwrap_or(false));
        matches!((plain(&so, "/DocInfo", co), plain(&sx, "/DocInfo", cx)), (Ok(a), Ok(b)) if a == b)
    }
}

// ---- 병합 거절 진단(내용은 찍지 않는다) ----

/// hwp 구역 `s`의 단위 바이트들.
fn hwp_units(file: &[u8], s: u32) -> Option<Vec<Vec<u8>>> {
    let st = cfb_streams(file).ok()?;
    let c = compressed(&st).ok()?;
    let name = section_names(&st).ok()?.into_iter().nth(s as usize)?;
    let b = plain(&st, &name, c).ok()?;
    Some(unit_slices(&b).ok()?.into_iter().map(<[u8]>::to_vec).collect())
}

/// hwpx 구역 `s`의 단위 XML들.
fn hwpx_units(file: &[u8], s: u32) -> Option<Vec<String>> {
    let path = section_paths(file).ok()?.into_iter().nth(s as usize)?;
    let mut z = zip::ZipArchive::new(Cursor::new(file)).ok()?;
    let mut x = String::new();
    z.by_name(path.trim_start_matches('/')).ok()?.read_to_string(&mut x).ok()?;
    let pfx = section_prefix(&x).ok()?;
    Some(top_units(&x, &pfx).ok()?.into_iter().map(|r| x[r].to_string()).collect())
}

/// 마디 이름(내용 없음): 종류와 라벨.
fn node_name(n: &Node) -> String {
    let k = match n.kind {
        Kind::Para => "문단",
        Kind::Ctrl => "컨트롤",
        Kind::List => {
            if n.caption {
                "캡션목록"
            } else {
                "목록"
            }
        }
    };
    if n.label.is_empty() {
        k.to_string()
    } else {
        format!("{k}({})", n.label.trim())
    }
}

/// 자기 조각을 이은 바이트.
fn own_bytes(buf: &[u8], n: &Node) -> Vec<u8> {
    let mut v = Vec::new();
    for r in n.own() {
        if let Some(x) = buf.get(r.clone()) {
            v.extend_from_slice(x);
        }
    }
    v
}

/// 다른 바이트 자리를 이은 범위들(앞 4개).
fn diff_ranges(a: &[u8], b: &[u8]) -> String {
    let mut out: Vec<(usize, usize)> = Vec::new();
    for i in 0..a.len().max(b.len()) {
        if a.get(i) != b.get(i) {
            match out.last_mut() {
                Some(l) if l.1 == i => l.1 = i + 1,
                _ => out.push((i, i + 1)),
            }
        }
    }
    let n = out.len();
    let mut s: Vec<String> = out.iter().take(4).map(|(x, y)| format!("{x}..{y}")).collect();
    if n > 4 {
        s.push(format!("…{n}곳"));
    }
    s.join(",")
}

/// hwp 자기 부분 두 개의 차이(줄 배치 가림): 레코드마다 태그와 몸 안 다른 바이트 범위.
fn hwp_own_diff(a: &[u8], b: &[u8]) -> Option<String> {
    let (Ok(ra), Ok(rb)) = (parse_recs(a), parse_recs(b)) else { return Some("레코드 못 읽음".into()) };
    let keep = |r: &&bitgeul_core::preserve::records::Rec| r.tag != 69;
    let ra: Vec<_> = ra.iter().filter(keep).collect();
    let rb: Vec<_> = rb.iter().filter(keep).collect();
    if ra.len() != rb.len() {
        let tags = |v: &[&bitgeul_core::preserve::records::Rec]| v.iter().map(|r| r.tag.to_string()).collect::<Vec<_>>().join("/");
        return Some(format!("레코드 열 다름 [{}] vs [{}]", tags(&ra), tags(&rb)));
    }
    let mut parts = Vec::new();
    for (x, y) in ra.iter().zip(&rb) {
        let mut bx = a.get(x.body..x.end).unwrap_or(&[]).to_vec();
        let mut by = b.get(y.body..y.end).unwrap_or(&[]).to_vec();
        if x.tag == 66 {
            for v in [&mut bx, &mut by] {
                if let Some(lc) = v.get_mut(16..18) {
                    lc.fill(0);
                }
            }
        }
        if x.tag != y.tag || x.level != y.level {
            parts.push(format!("태그 {}≠{}", x.tag, y.tag));
        } else if bx != by {
            parts.push(format!("태그 {} 몸 {}/{}바이트 다른 곳 {}", x.tag, bx.len(), by.len(), diff_ranges(&bx, &by)));
        }
    }
    (!parts.is_empty()).then(|| parts.join("; "))
}

/// hwpx 자기 부분의 시작 태그들: (지역 이름, 속성 (이름, 값)). `linesegarray` 안과 문단 `id`는 뺀다. 글 조각은 `#글`.
fn xml_tokens(x: &str) -> Vec<(String, Vec<(String, String)>)> {
    let mut out = Vec::new();
    let mut skip = 0usize;
    for (k, part) in x.split('<').enumerate() {
        if k == 0 {
            if !part.trim().is_empty() {
                out.push(("#글".into(), vec![("값".into(), part.to_string())]));
            }
            continue;
        }
        let (tag, rest) = part.split_once('>').unwrap_or((part, ""));
        let closing = tag.starts_with('/');
        let name: String = tag.trim_start_matches('/').chars().take_while(|c| !c.is_whitespace() && *c != '/').collect();
        let local = name.rsplit(':').next().unwrap_or("").to_string();
        if local == "linesegarray" {
            if closing {
                skip = skip.saturating_sub(1);
            } else if !tag.ends_with('/') {
                skip += 1;
            }
            continue;
        }
        if skip > 0 {
            continue;
        }
        if !closing && !tag.starts_with('!') && !tag.starts_with('?') {
            let mut attrs = Vec::new();
            let body = &tag[name.len().min(tag.len())..];
            for seg in body.split('"').collect::<Vec<_>>().chunks(2) {
                if let [k, v] = seg {
                    let k = k.trim().trim_end_matches('=').trim();
                    let k = k.rsplit(':').next().unwrap_or(k).to_string();
                    if !(local == "p" && k == "id") {
                        attrs.push((k, v.to_string()));
                    }
                }
            }
            out.push((local, attrs));
        }
        if !rest.trim().is_empty() {
            out.push(("#글".into(), vec![("값".into(), rest.to_string())]));
        }
    }
    out
}

/// hwpx 자기 부분 두 개의 차이: 요소 이름과 값이 다른 속성 이름(값은 찍지 않는다).
fn hwpx_own_diff(a: &[u8], b: &[u8]) -> Option<String> {
    let (ta, tb) = (xml_tokens(&String::from_utf8_lossy(a)), xml_tokens(&String::from_utf8_lossy(b)));
    if ta.len() != tb.len() || ta.iter().zip(&tb).any(|(x, y)| x.0 != y.0) {
        let names = |v: &[(String, Vec<(String, String)>)]| v.iter().map(|t| t.0.clone()).collect::<Vec<_>>().join("/");
        return Some(format!("요소 열 다름 [{}] vs [{}]", names(&ta), names(&tb)));
    }
    let mut parts = Vec::new();
    for (x, y) in ta.iter().zip(&tb) {
        if x.1 == y.1 {
            continue;
        }
        let mut keys: Vec<String> = Vec::new();
        for (k, v) in &x.1 {
            if y.1.iter().find(|(q, _)| q == k).map(|(_, w)| w) != Some(v) {
                keys.push(k.clone());
            }
        }
        for (k, _) in &y.1 {
            if !x.1.iter().any(|(q, _)| q == k) {
                keys.push(format!("+{k}"));
            }
        }
        parts.push(format!("{} 속성 [{}]", x.0, keys.join(",")));
    }
    (!parts.is_empty()).then(|| parts.join("; "))
}

/// O·B(R0')·R(R1) 나무를 함께 내려가며 자기 부분이 O ≠ B인 마디를 찾아, R ≠ B 여부와 차이를 적는다(앞 6개).
fn diag_walk(
    bufs: (&[u8], &[u8], Option<&[u8]>),
    nodes: (&Node, &Node, Option<&Node>),
    hwpx: bool,
    path: &str,
    out: &mut Vec<String>,
) {
    if out.len() >= 6 {
        return;
    }
    let (o, b, r) = nodes;
    let (ob, bb, rb) = bufs;
    let name = format!("{path}/{}", node_name(o));
    let own_diff = |x: &[u8], y: &[u8]| if hwpx { hwpx_own_diff(x, y) } else { hwp_own_diff(x, y) };
    let ob_diff = own_diff(&own_bytes(ob, o), &own_bytes(bb, b));
    let rb_diff = match (r, rb) {
        (Some(r), Some(rb)) => {
            let same_span = rb.get(r.span()) == bb.get(b.span());
            if same_span {
                Some("R=B(하위 나무째)".to_string())
            } else {
                Some(match own_diff(&own_bytes(rb, r), &own_bytes(bb, b)) {
                    Some(d) => format!("R≠B: {d}"),
                    None => "R=B(자기 부분)".into(),
                })
            }
        }
        _ => None,
    };
    if let Some(d) = ob_diff {
        out.push(format!("{name}: O≠B: {d}; {}", rb_diff.unwrap_or_else(|| "R 마디 없음".into())));
    }
    let (oc, bc): (Vec<&Node>, Vec<&Node>) = (o.children().collect(), b.children().collect());
    let rc: Option<Vec<&Node>> = r.map(|r| r.children().collect());
    let names = |v: &[&Node]| v.iter().map(|n| node_name(n)).collect::<Vec<_>>().join(",");
    if let Some(v) = rc.as_ref().filter(|v| names(v) != names(&bc)) {
        out.push(format!("{name}: 자식 모양 B {} [{}] / R {} [{}]", bc.len(), names(&bc), v.len(), names(v)));
    }
    for (i, (x, y)) in oc.iter().zip(&bc).enumerate() {
        let z = rc.as_ref().and_then(|v| if v.len() == oc.len() { v.get(i).copied() } else { None });
        diag_walk((ob, bb, rb), (x, y, z), hwpx, &format!("{name}#{i}"), out);
    }
}

/// 병합 거절 진단: 단위(구역 s, 원본 o)의 O·B·R1 나무에서 자기 부분이 다른 마디들.
fn diag(base: &PreserveBase, r1: &[u8], map: Option<&[Option<u32>]>, s: u32, para: u32) -> String {
    let UnitLock::Inner(inner) = base.unit_lock(s, para) else { return "Inner 아님".into() };
    let hwpx = base.format == BaseFormat::Hwpx;
    let ri = match map {
        Some(m) => m.iter().position(|x| *x == Some(para)),
        None => Some(para as usize),
    };
    let (o, r): (Option<Vec<u8>>, Option<Vec<u8>>) = if hwpx {
        let ou = hwpx_units(&base.orig, s).and_then(|v| v.into_iter().nth(para as usize)).map(String::into_bytes);
        let ru = ri.and_then(|i| hwpx_units(r1, s).and_then(|v| v.into_iter().nth(i))).map(String::into_bytes);
        (ou, ru)
    } else {
        let ou = hwp_units(&base.orig, s).and_then(|v| v.into_iter().nth(para as usize));
        let ru = ri.and_then(|i| hwp_units(r1, s).and_then(|v| v.into_iter().nth(i)));
        (ou, ru)
    };
    let Some(o) = o else { return "O 단위 없음".into() };
    let b: &[u8] = &inner.r0;
    let tree = |x: &[u8]| if hwpx { std::str::from_utf8(x).ok().and_then(hwpx_tree) } else { hwp_tree(x) };
    let (Some(ot), Some(bt)) = (tree(&o), tree(b)) else { return "나무 못 세움".into() };
    let rt = r.as_deref().and_then(tree);
    let mut out = Vec::new();
    diag_walk((&o, b, r.as_deref()), (&ot, &bt, rt.as_ref()), hwpx, "", &mut out);
    if out.is_empty() {
        "O=B 자기 부분 모두 같음".into()
    } else {
        out.join(" | ")
    }
}

// ---- 시도 ----

/// 시도 하나(새 엔진, 관문 선택지, 잠금 검사 켬).
fn attempt(o: &[u8], t: &Target, scenario: &str) -> Attempt {
    let done = |outcome| Attempt { outcome, times: None, diag: None };
    let mut e = match DocEngine::open(o) {
        Ok(e) => e,
        Err(err) => return done(Outcome::Other(format!("열기 {:?}", err.code))),
    };
    if e.editability().reason == Some(NotEditableReason::HwpxNotReady) {
        e.force_editable_for_test();
    }
    e.set_capture_options_for_test(OPT);
    let Some(p) = para_of(&e, t) else { return done(Outcome::Other("모형 문단 없음".into())) };
    let n = list_len(&e, t);
    let Some(cmd) = command(p, t, scenario, n) else { return done(Outcome::NoTarget) };
    match e.apply(&[cmd], 0) {
        Ok(_) => {}
        Err(err) if err.code == ErrorCode::PartLocked => return done(Outcome::Blocked),
        Err(err) => return done(Outcome::EditRejected(format!("{:?}", err.code))),
    }
    let snap = match e.export_for_save() {
        Ok(s) => s,
        Err(err) => return done(Outcome::Other(format!("내보내기 {:?}", err.code))),
    };
    let hwpx = snap.base.format == BaseFormat::Hwpx;
    let t0 = Instant::now();
    let out = match merge(&snap.base, &snap.r1, &snap.journal, &PreserveOptions::default()) {
        Ok((out, _)) => out,
        Err(err) => {
            let why = merge_why(&err);
            let d = diag(&snap.base, &snap.r1, snap.journal.section(t.sec), t.sec, t.para);
            return Attempt { outcome: Outcome::MergeFailed(why), times: None, diag: Some(d) };
        }
    };
    let t_merge = t0.elapsed().as_secs_f64() * 1000.0;
    let t1 = Instant::now();
    let units = verify_units(&snap.base, &out, &snap.r1, &snap.journal);
    let t_units = t1.elapsed().as_secs_f64() * 1000.0;
    match units {
        Ok(()) => {}
        Err(VerifyFailure::Structure { .. }) => return done(Outcome::Structure),
        Err(VerifyFailure::Outside { .. }) => return done(Outcome::Outside),
        Err(other) => return done(Outcome::Other(format!("단위 검사 {other:?}"))),
    }
    let t2 = Instant::now();
    let checked = verify(&out, &snap.r1, &snap.text, &snap.pictures, &snap.shapes);
    let t_verify = t2.elapsed().as_secs_f64() * 1000.0;
    let times = Some((t_merge, t_units, t_verify));
    let with = |outcome| Attempt { outcome, times, diag: None };
    let page = match checked {
        Ok(_) => false,
        Err(VerifyFailure::PageCount { .. }) => true,
        Err(VerifyFailure::DoesNotOpen) => return with(Outcome::DoesNotOpen),
        Err(VerifyFailure::Text { .. }) => return with(Outcome::TextDiff),
        Err(VerifyFailure::Pictures { .. }) => return with(Outcome::Pictures),
        Err(other) => return with(Outcome::Other(format!("검증 {other:?}"))),
    };
    let reopened = match DocEngine::open(&out) {
        Ok(r) => r,
        Err(_) => return with(Outcome::DoesNotOpen),
    };
    if text_walk(reopened.core_for_test()) != snap.text {
        return with(Outcome::TextDiff);
    }
    if !other_streams_same(o, &out, hwpx) {
        return with(Outcome::OtherStream);
    }
    with(if page { Outcome::PageCount } else { Outcome::Pass })
}

fn run_doc(o: Vec<u8>) -> DocResult {
    let mut r = DocResult::default();
    let mut e = match DocEngine::open(&o) {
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
        e.force_editable_for_test();
    }
    if !e.editability().editable {
        r.skipped = Some("고칠 수 없음");
        return r;
    }
    e.set_capture_options_for_test(OPT);
    let Ok(base) = e.ensure_base_for_test() else {
        r.skipped = Some("기준 없음(보기만)");
        return r;
    };
    drop(e);
    let (cands, all, tops) = candidates(&base);
    r.candidates = cands.len();
    r.mismatched = cands.iter().filter(|t| t.mismatch).count();
    r.inner_cells = all;
    r.top_open = tops.len();
    let mut targets = pick(&cands);
    if let Some(top) = tops.first() {
        targets.push(top.clone());
    }
    for t in targets {
        let scen: Vec<&str> = if t.cell.is_empty() { vec!["최상위"] } else { SCENARIOS[..6].to_vec() };
        let outs = scen
            .iter()
            .map(|s| {
                std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| attempt(&o, &t, s)))
                    .unwrap_or(Attempt { outcome: Outcome::Panic, times: None, diag: None })
            })
            .collect();
        r.picked.push((t.cell.len(), t.mismatch, outs));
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
    with_target: usize,
    cand_total: usize,
    mismatched: usize,
    inner_cells: usize,
    top_docs: usize,
    picked: usize,
    deep: usize,
    /// 시나리오 → 결과 → 수.
    per: BTreeMap<&'static str, BTreeMap<String, usize>>,
    merge_why: BTreeMap<String, usize>,
    page_count: usize,
    /// 병합+단위 검사 ms, verify ms.
    merge_check: Vec<f64>,
    verify_ms: Vec<f64>,
}

#[test]
#[ignore = "잠긴 표 풀기 관문: BITGEUL_CORPUS_DIR가 있을 때 --ignored로 돌린다"]
fn unlock_gate() {
    let Some(dir) = std::env::var_os("BITGEUL_CORPUS_DIR") else {
        eprintln!("BITGEUL_CORPUS_DIR 없음: 건너뜀");
        return;
    };
    // 패닉 글에는 문서 내용이 섞일 수 있으므로 자리만 찍는다.
    std::panic::set_hook(Box::new(|info| {
        let at = info.location().map(|l| format!("{}:{}", l.file(), l.line())).unwrap_or_default();
        eprintln!("패닉 자리 {at}");
    }));
    let formats = std::env::var("BITGEUL_GATE_FORMATS").unwrap_or_else(|_| "hwp,hwpx".into());
    let only: Option<Vec<(String, usize)>> = std::env::var("BITGEUL_GATE_ONLY").ok().map(|v| {
        v.split(',')
            .filter_map(|x| x.split_once(':').and_then(|(f, i)| Some((f.to_string(), i.parse().ok()?))))
            .collect()
    });
    let doc_secs = env_usize("BITGEUL_CORPUS_DOC_SECS").unwrap_or(300) as u64;
    let sh = shard();
    let skip = env_usize("BITGEUL_CORPUS_SKIP").unwrap_or(0);
    let started = Instant::now();
    let mut sums: BTreeMap<&str, Summary> = BTreeMap::new();
    let mut failures: Vec<String> = Vec::new();

    for ext in ["hwp", "hwpx"] {
        if !formats.split(',').any(|f| f == ext) {
            continue;
        }
        let mut files = Vec::new();
        collect(Path::new(&dir), ext, &mut files);
        files.sort();
        let found = files.len();
        let files: Vec<(usize, PathBuf)> = files
            .into_iter()
            .enumerate()
            .skip(skip)
            .take(env_usize("BITGEUL_CORPUS_LIMIT").unwrap_or(usize::MAX))
            .filter(|(i, _)| sh.is_none_or(|(k, n)| i % n == k))
            .filter(|(i, _)| only.as_ref().is_none_or(|v| v.iter().any(|(f, j)| f == ext && j == i)))
            .collect();
        eprintln!("{ext} {found}개 중 {}개를 돌림(앞 {skip}개 건너뜀, 나눔 {sh:?})", files.len());
        for (i, path) in files {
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
                    eprintln!("{label}: 문서 패닉");
                    *sums.entry(ext).or_default().per.entry("(문서)").or_default().entry("패닉".into()).or_default() +=
                        1;
                    continue;
                }
                Err(_) => {
                    eprintln!("{label}: 시간 초과({doc_secs}초)");
                    sums.entry(ext).or_default().timeouts.push(label);
                    continue;
                }
            };
            // 확장자와 실제 형식이 다를 수 있다. 실제 형식으로 센다.
            let fmt = if r.hwpx { "hwpx" } else { "hwp" };
            let sum = sums.entry(fmt).or_default();
            if let Some(why) = r.skipped {
                *sum.skipped.entry(why).or_default() += 1;
                continue;
            }
            sum.seen += 1;
            sum.cand_total += r.candidates;
            sum.mismatched += r.mismatched;
            sum.inner_cells += r.inner_cells;
            if r.top_open > 0 {
                sum.top_docs += 1;
            }
            if r.picked.is_empty() {
                continue;
            }
            if r.candidates > 0 {
                sum.with_target += 1;
            }
            let mut line = format!(
                "{label}({fmt}) {}ms 열린 칸 {}/{}(단순 순번 어긋남 {}) 뿌리 {}:",
                t.elapsed().as_millis(),
                r.candidates,
                r.inner_cells,
                r.mismatched,
                r.top_open
            );
            for (k, (depth, mism, outs)) in r.picked.iter().enumerate() {
                let scen: Vec<&'static str> = if *depth == 0 { vec!["최상위"] } else { SCENARIOS[..6].to_vec() };
                if *depth > 0 {
                    sum.picked += 1;
                    if *depth >= 2 {
                        sum.deep += 1;
                    }
                }
                line.push_str(&format!(" [{k} 깊이 {depth}{}", if *mism { " 어긋남" } else { "" }));
                for (s, a) in scen.iter().zip(outs) {
                    let o = &a.outcome;
                    let key = o.key();
                    if let Outcome::MergeFailed(w) = o {
                        *sum.merge_why.entry(w.clone()).or_default() += 1;
                        eprintln!("  진단 {label} 대상 {k} {s} why={w}: {}", a.diag.as_deref().unwrap_or("-"));
                    }
                    if *o == Outcome::PageCount {
                        sum.page_count += 1;
                    }
                    if let Some((m, u, v)) = a.times {
                        sum.merge_check.push(m + u);
                        sum.verify_ms.push(v);
                    }
                    if let Some(c) = o.criterion() {
                        failures.push(format!("{label} 대상 {k} {s}: {c}"));
                    }
                    if *o == Outcome::Blocked && MUST_OPEN.contains(s) {
                        failures.push(format!("{label} 대상 {k} {s}: 고칠 때 막음"));
                    }
                    line.push_str(&format!(" {s}={key}"));
                    *sum.per.entry(s).or_default().entry(key).or_default() += 1;
                }
                line.push(']');
            }
            eprintln!("{line}");
        }
    }

    eprintln!("==== 잠긴 표 풀기 관문 요약 ({}초) ====", started.elapsed().as_secs());
    for (fmt, s) in &sums {
        eprintln!("[{fmt}] 본 문서 {}, 건너뜀 {:?}, 시간 초과 {} {:?}", s.seen, s.skipped, s.timeouts.len(), s.timeouts);
        eprintln!(
            "[{fmt}] Inner 단위 칸 문단 {}, 열린 칸 문단 {}(단순 순번 어긋남 {}), 열린 칸이 있는 문서 {}, ②로 열린 뿌리가 있는 문서 {}",
            s.inner_cells, s.cand_total, s.mismatched, s.with_target, s.top_docs
        );
        eprintln!("[{fmt}] 고른 칸 문단 {}(칸 길 2 이상 {})", s.picked, s.deep);
        for sc in SCENARIOS {
            let m = s.per.get(sc).cloned().unwrap_or_default();
            let tried: usize = m.iter().filter(|(k, _)| k.as_str() != "대상 아님").map(|(_, v)| v).sum();
            eprintln!("[{fmt}]   {sc}: 시도 {tried} {m:?}");
        }
        eprintln!("[{fmt}] 병합 거절(why별) {:?}", s.merge_why);
        eprintln!("[{fmt}] 쪽 수 다름 {}", s.page_count);
        let mx = |v: &[f64]| v.iter().copied().fold(0.0f64, f64::max);
        eprintln!(
            "[{fmt}] 저장 한 번 병합+단위 검사 ms: 가운데 {:.2}, 최대 {:.2}(n={}); verify ms: 가운데 {:.1}, 최대 {:.1}",
            median(s.merge_check.clone()),
            mx(&s.merge_check),
            s.merge_check.len(),
            median(s.verify_ms.clone()),
            mx(&s.verify_ms)
        );
        // 조각을 합치기 위한 기계용 줄.
        for v in &s.merge_check {
            eprintln!("T\t{fmt}\tmc\t{v:.3}");
        }
        for v in &s.verify_ms {
            eprintln!("T\t{fmt}\tvf\t{v:.3}");
        }
    }
    for f in &failures {
        eprintln!("실패 {f}");
    }
    assert!(failures.is_empty(), "기준 실패 {}건", failures.len());
}
