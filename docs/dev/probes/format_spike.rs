//! 조사 C(M3 스파이크): 글자 모양·문단 모양·스타일 바꾸기와 원본 보존 저장.
//!
//! `BITGEUL_CORPUS_DIR=<폴더> cargo test --release -j2 -p bitgeul-core --all-features --test format_spike -- --ignored --nocapture <시험>`
//!
//! - `c1_testkit`: testkit hwp·hwpx에 항목마다 입혀 보고, R1과 보존 저장본을 다시 열어 값이 남는지, 제품 병합·검증 결과.
//! - `c1_cost`: 한 문단 범위·문서 전체에 굵게를 입히는 시간(testkit 120쪽, 큰 표본).
//! - `c2_undo`: 굵게·가운데·스타일을 입혔다 되돌리고(구간 열·문단 모양 번호 복원) R0'와 견준다.
//! - `c3_corpus_hwp`·`c3_corpus_hwpx`: 표본(stride `BITGEUL_SPIKE_STRIDE`, 기본 10)에서 고침 (가)~(사)마다 제품 병합·검증,
//!   머리 정보(DocInfo·header.xml) R0'→R1 변화 갈래, hwpx는 "새 항목만 O 끝에 덧붙이기" 스파이크 규칙.
//!
//! 남의 문서이므로 이름·경로·내용을 찍지 않는다. 순번과 숫자만 찍는다.
#![cfg(feature = "testkit")]

use std::collections::BTreeMap;
use std::io::{Cursor, Read, Write};
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use bitgeul_core::engine::{DocEngine, EditJournal};
use bitgeul_core::preserve::hwpx::{section_paths, section_prefix, top_units, unit_hash as xml_unit_hash, HEADER_XML};
use bitgeul_core::preserve::records::{
    align, cfb_streams, compressed, parse_recs, plain, section_names, unit_hash, unit_slices,
};
use bitgeul_core::preserve::{merge, text_walk, verify, BaseFormat, PreserveBase, PreserveError, PreserveOptions};
use bitgeul_core::testkit;
use rhwp::DocumentCore;

// ---------- 표본 돌기(unlock_spike.rs와 같은 방식) ----------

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

/// 확장자별 정렬 순번. stride(`BITGEUL_SPIKE_STRIDE`)와 shard(`BITGEUL_CORPUS_SHARD` = i/n, 순번 % n == i).
fn corpus(ext: &str) -> Vec<(usize, PathBuf)> {
    let Some(dir) = std::env::var_os("BITGEUL_CORPUS_DIR") else { return Vec::new() };
    let mut files = Vec::new();
    collect(Path::new(&dir), ext, &mut files);
    files.sort();
    let stride = env_usize("BITGEUL_SPIKE_STRIDE").unwrap_or(10).max(1);
    let shard = std::env::var("BITGEUL_CORPUS_SHARD").ok().and_then(|v| {
        let (i, n) = v.split_once('/')?;
        Some((i.parse::<usize>().ok()?, n.parse::<usize>().ok()?)).filter(|(i, n)| *n > 0 && i < n)
    });
    files
        .into_iter()
        .enumerate()
        .filter(|(i, _)| i % stride == 0)
        .filter(|(i, _)| shard.is_none_or(|(k, n)| (i / stride) % n == k))
        .collect()
}

/// 알려진 느린 표본(규칙 파일): hwp #222, hwpx #791.
fn known_slow(ext: &str, i: usize) -> bool {
    (ext == "hwp" && i == 222) || (ext == "hwpx" && i == 791)
}

fn with_timeout<T: Send + 'static>(secs: u64, f: impl FnOnce() -> T + Send + 'static) -> Result<T, &'static str> {
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let _ = tx.send(std::panic::catch_unwind(std::panic::AssertUnwindSafe(f)));
    });
    match rx.recv_timeout(Duration::from_secs(secs)) {
        Err(_) => Err("시간초과"),
        Ok(Err(_)) => Err("패닉"),
        Ok(Ok(v)) => Ok(v),
    }
}

fn out_dir() -> PathBuf {
    let d = std::env::var_os("BITGEUL_SPIKE_OUT")
        .map(PathBuf::from)
        .unwrap_or_else(|| std::env::temp_dir().join("format_spike_out"));
    std::fs::create_dir_all(&d).ok();
    d
}

fn out_file(name: &str) -> PathBuf {
    let shard = std::env::var("BITGEUL_CORPUS_SHARD").unwrap_or_else(|_| "all".into()).replace('/', "of");
    out_dir().join(format!("{name}-{shard}.tsv"))
}

// ---------- 고침 ----------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Bold,
    Size,
    Color,
    FontHave,
    FontNew,
    Center,
    LineSpacing,
    Style,
    // testkit 표에만 쓰는 항목
    Italic,
    Underline,
    Spacing,
    Ratio,
    MarginLeft,
    MarginRight,
    Indent,
    SpaceBefore,
    SpaceAfter,
    LineFixed,
    Bullet,
    Number,
    /// 글머리표 정의를 새로 만들고(`create_bullet_native`) 입힌다.
    BulletNew,
}

const C3_KINDS: [Kind; 8] =
    [Kind::Bold, Kind::Size, Kind::Color, Kind::FontHave, Kind::FontNew, Kind::Center, Kind::LineSpacing, Kind::Style];

fn kind_name(k: Kind) -> &'static str {
    match k {
        Kind::Bold => "가굵게",
        Kind::Size => "나크기",
        Kind::Color => "다색",
        Kind::FontHave => "라글꼴있음",
        Kind::FontNew => "라글꼴없음",
        Kind::Center => "마가운데",
        Kind::LineSpacing => "바줄간격",
        Kind::Style => "사스타일",
        Kind::Italic => "기울임",
        Kind::Underline => "밑줄",
        Kind::Spacing => "자간",
        Kind::Ratio => "장평",
        Kind::MarginLeft => "왼여백",
        Kind::MarginRight => "오른여백",
        Kind::Indent => "첫줄들여",
        Kind::SpaceBefore => "문단위",
        Kind::SpaceAfter => "문단아래",
        Kind::LineFixed => "줄간격고정",
        Kind::Bullet => "글머리표",
        Kind::Number => "번호",
        Kind::BulletNew => "새글머리표",
    }
}

/// 문서에 없는 글꼴 이름.
const NEW_FONT: &str = "빛글시험체";

/// 고칠 곳: 구역·최상위 문단·글 범위.
#[derive(Debug, Clone, Copy)]
struct Target {
    sec: usize,
    para: usize,
    a: usize,
    b: usize,
}

/// 값 하나(되여는 문서와 견줄 수 있게 글로).
fn probe(core: &DocumentCore, t: &Target, k: Kind) -> String {
    let doc = core.document();
    let p = &doc.sections[t.sec].paragraphs[t.para];
    let cid = p.char_shape_id_at(t.a).unwrap_or(0) as usize;
    let cs = doc.doc_info.char_shapes.get(cid);
    let ps = doc.doc_info.para_shapes.get(p.para_shape_id as usize);
    let c = |f: &dyn Fn(&rhwp::model::style::CharShape) -> String| cs.map(f).unwrap_or_else(|| "없음".into());
    let q = |f: &dyn Fn(&rhwp::model::style::ParaShape) -> String| ps.map(f).unwrap_or_else(|| "없음".into());
    match k {
        Kind::Bold => c(&|s| s.bold.to_string()),
        Kind::Italic => c(&|s| s.italic.to_string()),
        Kind::Underline => c(&|s| format!("{:?}", s.underline_type)),
        Kind::Size => c(&|s| s.base_size.to_string()),
        Kind::Color => c(&|s| format!("{:06x}", s.text_color)),
        Kind::Spacing => c(&|s| format!("{:?}", s.spacings)),
        Kind::Ratio => c(&|s| format!("{:?}", s.ratios)),
        Kind::FontHave | Kind::FontNew => c(&|s| {
            let id = s.font_ids[0] as usize;
            doc.doc_info.font_faces.first().and_then(|f| f.get(id)).map(|f| f.name.clone()).unwrap_or_default()
        }),
        Kind::Center => q(&|s| format!("{:?}", s.alignment)),
        Kind::LineSpacing | Kind::LineFixed => q(&|s| format!("{:?}/{}", s.line_spacing_type, s.line_spacing)),
        Kind::MarginLeft => q(&|s| s.margin_left.to_string()),
        Kind::MarginRight => q(&|s| s.margin_right.to_string()),
        Kind::Indent => q(&|s| s.indent.to_string()),
        Kind::SpaceBefore => q(&|s| s.spacing_before.to_string()),
        Kind::SpaceAfter => q(&|s| s.spacing_after.to_string()),
        Kind::Bullet | Kind::Number | Kind::BulletNew => q(&|s| format!("{:?}/{}", s.head_type, s.numbering_id)),
        Kind::Style => p.style_id.to_string(),
    }
}

/// 고침의 rhwp 입력. `None`이면 이 문서에선 할 수 없음(대상 없음).
enum Op {
    Char(String),
    Para(String),
    Style(usize),
    BulletNew,
}

fn op_for(core: &DocumentCore, t: &Target, k: Kind) -> Option<Op> {
    let doc = core.document();
    let p = &doc.sections[t.sec].paragraphs[t.para];
    let cid = p.char_shape_id_at(t.a).unwrap_or(0) as usize;
    let cs = doc.doc_info.char_shapes.get(cid)?;
    let ps = doc.doc_info.para_shapes.get(p.para_shape_id as usize)?;
    Some(match k {
        Kind::Bold => Op::Char(format!("{{\"bold\":{}}}", !cs.bold)),
        Kind::Italic => Op::Char(format!("{{\"italic\":{}}}", !cs.italic)),
        Kind::Underline => Op::Char("{\"underline\":true,\"underlineType\":\"Bottom\"}".into()),
        Kind::Size => Op::Char(format!("{{\"fontSize\":{}}}", if cs.base_size == 1500 { 1600 } else { 1500 })),
        Kind::Color => {
            Op::Char(format!("{{\"textColor\":\"{}\"}}", if cs.text_color == 0x0000ff { "#0000ff" } else { "#ff0000" }))
        }
        Kind::Spacing => {
            let v = if cs.spacings[0] == 10 { 20 } else { 10 };
            Op::Char(format!("{{\"spacings\":[{v},{v},{v},{v},{v},{v},{v}]}}"))
        }
        Kind::Ratio => {
            let v = if cs.ratios[0] == 80 { 90 } else { 80 };
            Op::Char(format!("{{\"ratios\":[{v},{v},{v},{v},{v},{v},{v}]}}"))
        }
        Kind::FontHave => {
            let faces = doc.doc_info.font_faces.first()?;
            let cur = faces.get(cs.font_ids[0] as usize).map(|f| f.name.clone()).unwrap_or_default();
            let other = faces.iter().find(|f| f.name != cur && !f.name.is_empty() && !f.name.contains('"'))?;
            Op::Char(format!("{{\"fontName\":\"{}\"}}", other.name))
        }
        Kind::FontNew => Op::Char(format!("{{\"fontName\":\"{NEW_FONT}\"}}")),
        Kind::Center => Op::Para(format!(
            "{{\"alignment\":\"{}\"}}",
            if format!("{:?}", ps.alignment) == "Center" { "right" } else { "center" }
        )),
        Kind::LineSpacing => Op::Para(format!(
            "{{\"lineSpacingType\":\"Percent\",\"lineSpacing\":{}}}",
            if ps.line_spacing == 250 { 300 } else { 250 }
        )),
        Kind::LineFixed => Op::Para("{\"lineSpacingType\":\"Fixed\",\"lineSpacing\":2400}".into()),
        Kind::MarginLeft => Op::Para(format!("{{\"marginLeft\":{}}}", ps.margin_left + 2000)),
        Kind::MarginRight => Op::Para(format!("{{\"marginRight\":{}}}", ps.margin_right + 2000)),
        Kind::Indent => Op::Para(format!("{{\"indent\":{}}}", ps.indent + 2000)),
        Kind::SpaceBefore => Op::Para(format!("{{\"spacingBefore\":{}}}", ps.spacing_before + 1000)),
        Kind::SpaceAfter => Op::Para(format!("{{\"spacingAfter\":{}}}", ps.spacing_after + 1000)),
        Kind::Bullet => {
            if doc.doc_info.bullets.is_empty() {
                return None;
            }
            Op::Para("{\"headType\":\"Bullet\",\"numberingId\":1}".into())
        }
        Kind::Number => {
            if doc.doc_info.numberings.is_empty() {
                return None;
            }
            Op::Para("{\"headType\":\"Number\",\"numberingId\":1}".into())
        }
        Kind::BulletNew => Op::BulletNew,
        Kind::Style => {
            let cur = p.style_id as usize;
            let sid = doc.doc_info.styles.iter().enumerate().find(|(i, s)| *i != cur && s.style_type == 0)?.0;
            Op::Style(sid)
        }
    })
}

fn run_op(core: &mut DocumentCore, t: &Target, op: &Op) -> Result<(), String> {
    match op {
        Op::Char(j) => core.apply_char_format_native(t.sec, t.para, t.a, t.b, j).map(drop),
        Op::Para(j) => core.apply_para_format_native(t.sec, t.para, j).map(drop),
        Op::Style(s) => core.apply_style_native(t.sec, t.para, *s).map(drop),
        Op::BulletNew => core.create_bullet_native("{\"char\":\"●\"}", None).and_then(|id| {
            core.apply_para_format_native(t.sec, t.para, &format!("{{\"headType\":\"Bullet\",\"numberingId\":{id}}}"))
                .map(drop)
        }),
    }
    .map_err(|e| format!("{e}"))
}

// ---------- 머리 정보 비교 ----------

const TAG_ID_MAPPINGS: u16 = 17;

fn tag_name(t: u16) -> &'static str {
    match t {
        16 => "DOC_PROPS",
        17 => "ID_MAPPINGS",
        18 => "BIN_DATA",
        19 => "FACE_NAME",
        20 => "BORDER_FILL",
        21 => "CHAR_SHAPE",
        22 => "TAB_DEF",
        23 => "NUMBERING",
        24 => "BULLET",
        25 => "PARA_SHAPE",
        26 => "STYLE",
        27 => "DOC_DATA",
        _ => "기타",
    }
}

/// DocInfo 레코드 열 a→b: (b에만 있는 레코드 태그별 수, a에만 있는 레코드 태그별 수, 덧붙기만인가).
/// 덧붙기만 = a에만 있는 것이 ID_MAPPINGS·문서 속성뿐이고, b에만 있는 새 레코드가 같은 태그 무리의 끝에 들어갔다.
fn docinfo_delta(a: &[u8], b: &[u8]) -> Option<(BTreeMap<&'static str, usize>, BTreeMap<&'static str, usize>, bool)> {
    let ra = parse_recs(a).ok()?;
    let rb = parse_recs(b).ok()?;
    let sa: Vec<&[u8]> = ra.iter().map(|x| &a[x.start..x.end]).collect();
    let sb: Vec<&[u8]> = rb.iter().map(|x| &b[x.start..x.end]).collect();
    let al = align(&sa, &sb, 8_000_000)?;
    let mut used = vec![false; sa.len()];
    let mut added: BTreeMap<&'static str, usize> = BTreeMap::new();
    let mut append_only = true;
    for (k, m) in al.iter().enumerate() {
        match m {
            Some(j) => used[*j] = true,
            None => {
                *added.entry(tag_name(rb[k].tag)).or_default() += 1;
                let t = rb[k].tag;
                if t != TAG_ID_MAPPINGS && t != 16 {
                    // 새 레코드: 다음 레코드가 같은 태그가 아니어야 한다(무리 끝).
                    // 단 FACE_NAME은 언어마다 무리가 나뉘므로 다음 레코드가 FACE_NAME이어도 앞이 같은 언어 무리 끝인지 모른다 → 통과로 본다.
                    // 뒤따르는 첫 "있던" 레코드(새 레코드 건너뜀)가 같은 태그면 무리 가운데에 끼운 것이다.
                    let next_old = (k + 1..rb.len()).find(|j| al[*j].is_some());
                    if t != 19 && next_old.is_some_and(|j| rb[j].tag == t && rb[j].level == rb[k].level) {
                        append_only = false;
                    }
                }
            }
        }
    }
    let mut removed: BTreeMap<&'static str, usize> = BTreeMap::new();
    for (j, u) in used.iter().enumerate() {
        if !u {
            *removed.entry(tag_name(ra[j].tag)).or_default() += 1;
            if ra[j].tag != TAG_ID_MAPPINGS && ra[j].tag != 16 {
                append_only = false;
            }
        }
    }
    Some((added, removed, append_only))
}

fn fmt_map(m: &BTreeMap<&'static str, usize>) -> String {
    if m.is_empty() {
        return "-".into();
    }
    m.iter().map(|(k, v)| format!("{k}:{v}")).collect::<Vec<_>>().join(",")
}

/// hwp DocInfo(풀린 것).
fn hwp_docinfo(bytes: &[u8]) -> Option<Vec<u8>> {
    let s = cfb_streams(bytes).ok()?;
    let c = compressed(&s).ok()?;
    plain(&s, "/DocInfo", c).ok()
}

/// hwp 구역마다 단위 바이트 열.
fn hwp_units(bytes: &[u8]) -> Option<Vec<Vec<Vec<u8>>>> {
    let s = cfb_streams(bytes).ok()?;
    let c = compressed(&s).ok()?;
    let mut out = Vec::new();
    for n in section_names(&s).ok()? {
        let b = plain(&s, &n, c).ok()?;
        out.push(unit_slices(&b).ok()?.into_iter().map(|u| u.to_vec()).collect());
    }
    Some(out)
}

/// 두 단위 열에서 바이트가 다른 단위 수(길이가 다르면 None).
fn diff_units(a: &[Vec<Vec<u8>>], b: &[Vec<Vec<u8>>]) -> Option<usize> {
    if a.len() != b.len() {
        return None;
    }
    let mut n = 0;
    for (x, y) in a.iter().zip(b) {
        if x.len() != y.len() {
            return None;
        }
        n += x.iter().zip(y).filter(|(p, q)| p != q).count();
    }
    Some(n)
}

/// hwp 저장본의 스트림 이름 중 O와 바이트가 다른 것(레코드 스트림은 풀어서).
fn hwp_changed_streams(o: &[u8], x: &[u8]) -> Vec<String> {
    let (Ok(so), Ok(sx)) = (cfb_streams(o), cfb_streams(x)) else { return vec!["?".into()] };
    let (co, cx) = (compressed(&so).unwrap_or(false), compressed(&sx).unwrap_or(false));
    let mut out = Vec::new();
    for (n, v) in &sx {
        match so.get(n) {
            None => out.push(format!("+{n}")),
            Some(w) => {
                let rec = n == "/DocInfo" || n.starts_with("/BodyText/");
                let same = if rec {
                    plain(&so, n, co).ok() == plain(&sx, n, cx).ok()
                } else {
                    v == w
                };
                if !same {
                    out.push(n.clone());
                }
            }
        }
    }
    for n in so.keys() {
        if !sx.contains_key(n) {
            out.push(format!("-{n}"));
        }
    }
    out
}

/// hwp 구역마다 단위의 줄 배치 뺀 해시.
fn hwp_masked(bytes: &[u8]) -> Option<Vec<Vec<[u8; 32]>>> {
    let us = hwp_units(bytes)?;
    us.iter().map(|s| s.iter().map(|u| unit_hash(u).ok().map(|h| h.masked)).collect::<Option<Vec<_>>>()).collect()
}

// ---- hwpx ----

fn zip_entry(bytes: &[u8], name: &str) -> Option<Vec<u8>> {
    let mut z = zip::ZipArchive::new(Cursor::new(bytes)).ok()?;
    let mut f = z.by_name(name).ok()?;
    let mut v = Vec::new();
    f.read_to_end(&mut v).ok()?;
    Some(v)
}

fn zip_names(bytes: &[u8]) -> Vec<String> {
    let Ok(z) = zip::ZipArchive::new(Cursor::new(bytes)) else { return Vec::new() };
    z.file_names().filter_map(|s| s.ok().map(|c| c.into_owned())).collect()
}

/// hwpx 구역마다 최상위 단위 해시(full, 문단 id 뺌).
fn hwpx_units(bytes: &[u8]) -> Option<Vec<Vec<[u8; 32]>>> {
    hwpx_units_by(bytes, false)
}

/// hwpx 구역마다 최상위 단위 해시(`masked`면 줄 배치도 뺌).
fn hwpx_units_by(bytes: &[u8], masked: bool) -> Option<Vec<Vec<[u8; 32]>>> {
    let mut out = Vec::new();
    for p in section_paths(bytes).ok()? {
        let x = String::from_utf8(zip_entry(bytes, &p)?).ok()?;
        let pfx = section_prefix(&x).ok()?;
        let us = top_units(&x, &pfx).ok()?;
        out.push(us.iter().map(|r| xml_unit_hash(&x[r.clone()], &pfx).map(|h| if masked { h.masked } else { h.full })).collect::<Result<Vec<_>, _>>().ok()?);
    }
    Some(out)
}

fn diff_hashes(a: &[Vec<[u8; 32]>], b: &[Vec<[u8; 32]>]) -> Option<usize> {
    if a.len() != b.len() {
        return None;
    }
    let mut n = 0;
    for (x, y) in a.iter().zip(b) {
        if x.len() != y.len() {
            return None;
        }
        n += x.iter().zip(y).filter(|(p, q)| p != q).count();
    }
    Some(n)
}

/// hwpx: O와 바이트가 다른 zip 항목(풀어서 견줌).
fn hwpx_changed_entries(o: &[u8], x: &[u8]) -> Vec<String> {
    let mut out = Vec::new();
    let on = zip_names(o);
    let xn = zip_names(x);
    for n in &xn {
        if !on.contains(n) {
            out.push(format!("+{n}"));
        } else if zip_entry(o, n) != zip_entry(x, n) {
            out.push(n.clone());
        }
    }
    for n in &on {
        if !xn.contains(n) {
            out.push(format!("-{n}"));
        }
    }
    out
}

/// 머리 정보 표(접두어 없는 요소 이름) — 이 차례로 본다. 글꼴은 `fontface`마다 따로.
const HX_TABLES: &[&str] = &["borderFill", "charPr", "tabPr", "numbering", "bullet", "paraPr", "style", "memoPr"];

/// 여는 태그 끝 '>'의 자리(따옴표 안 무시).
fn tag_end(x: &str, from: usize) -> Option<usize> {
    let b = x.as_bytes();
    let mut q: Option<u8> = None;
    let mut i = from;
    while i < b.len() {
        let c = b[i];
        match q {
            Some(z) if c == z => q = None,
            Some(_) => {}
            None if c == b'"' || c == b'\'' => q = Some(c),
            None if c == b'>' => return Some(i),
            None => {}
        }
        i += 1;
    }
    None
}

/// `x[within]` 안에서 이름(접두어 뺀)이 `local`인 요소들의 범위(겹치지 않게 바깥 것만).
fn elems(x: &str, within: Range<usize>, local: &str) -> Vec<Range<usize>> {
    let mut out = Vec::new();
    let mut i = within.start;
    while i < within.end {
        let Some(k) = x[i..within.end].find('<') else { break };
        let s = i + k;
        let ns = s + 1;
        let c = x.as_bytes().get(ns).copied().unwrap_or(b'/');
        if c == b'/' || c == b'?' || c == b'!' {
            i = ns;
            continue;
        }
        let ne = ns + x[ns..].find(|c: char| c.is_whitespace() || c == '>' || c == '/').unwrap_or(0);
        let name = &x[ns..ne];
        if name.rsplit(':').next() != Some(local) {
            i = ne.max(ns + 1);
            continue;
        }
        let Some(te) = tag_end(x, ne) else { break };
        if x.as_bytes()[te - 1] == b'/' {
            out.push(s..te + 1);
            i = te + 1;
            continue;
        }
        let close = format!("</{name}>");
        let Some(ce) = x[te..].find(&close).map(|k| te + k + close.len()) else { break };
        out.push(s..ce);
        i = ce;
    }
    out
}

fn attr(x: &str, el: &Range<usize>, name: &str) -> Option<String> {
    let te = tag_end(x, el.start)?;
    let head = &x[el.start..te];
    let pat = format!(" {name}=\"");
    let p = head.find(&pat)? + pat.len();
    let e = head[p..].find('"')? + p;
    Some(head[p..e].to_string())
}

/// 머리 정보를 표로 나눈 것: 표 이름(글꼴은 `font#k`) → (담는 요소 범위, 요소 범위들).
struct HxTables {
    tables: BTreeMap<String, (Option<Range<usize>>, Vec<Range<usize>>)>,
}

fn container_of(local: &str) -> &'static str {
    match local {
        "borderFill" => "borderFills",
        "charPr" => "charProperties",
        "tabPr" => "tabProperties",
        "numbering" => "numberings",
        "bullet" => "bullets",
        "paraPr" => "paraProperties",
        "style" => "styles",
        "memoPr" => "memoProperties",
        _ => "",
    }
}

fn hx_tables(x: &str) -> HxTables {
    let mut tables = BTreeMap::new();
    for (k, ff) in elems(x, 0..x.len(), "fontface").into_iter().enumerate() {
        let inner = tag_end(x, ff.start).map_or(ff.start, |e| e + 1)..ff.end;
        tables.insert(format!("font#{k}"), (Some(ff.clone()), elems(x, inner, "font")));
    }
    for t in HX_TABLES {
        let cont = elems(x, 0..x.len(), container_of(t)).into_iter().next();
        let items = match &cont {
            Some(c) => {
                let inner = tag_end(x, c.start).map_or(c.start, |e| e + 1)..c.end;
                elems(x, inner, t)
            }
            None => Vec::new(),
        };
        tables.insert(t.to_string(), (cont, items));
    }
    HxTables { tables }
}

/// 요소들을 빼고 수 속성(itemCnt·fontCnt)을 가린 나머지.
fn hx_rest(x: &str, t: &HxTables) -> String {
    let mut cut: Vec<Range<usize>> = t.tables.values().flat_map(|(_, v)| v.iter().cloned()).collect();
    cut.sort_by_key(|r| r.start);
    let mut s = String::with_capacity(x.len());
    let mut at = 0;
    for r in cut {
        if r.start < at {
            continue;
        }
        s.push_str(&x[at..r.start]);
        at = r.end;
    }
    s.push_str(&x[at..]);
    mask_counts(&s)
}

fn mask_counts(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    loop {
        let a = rest.find(" itemCnt=\"");
        let b = rest.find(" fontCnt=\"");
        let p = match (a, b) {
            (Some(a), Some(b)) => a.min(b),
            (Some(a), None) => a,
            (None, Some(b)) => b,
            (None, None) => break,
        };
        let q = p + 10;
        out.push_str(&rest[..q]);
        let e = rest[q..].find('"').map_or(rest.len(), |k| q + k);
        out.push('#');
        rest = &rest[e..];
    }
    out.push_str(rest);
    out
}

/// R0'→R1 머리 정보 갈래.
#[derive(Debug, Clone)]
enum HxDelta {
    Same,
    /// 표마다 새로 붙은 요소(R1 글).
    Appended(BTreeMap<String, Vec<String>>),
    /// 덧붙기만이 아님(까닭).
    Other(String),
}

fn hx_delta(r0: &str, r1: &str) -> HxDelta {
    if r0 == r1 {
        return HxDelta::Same;
    }
    let (t0, t1) = (hx_tables(r0), hx_tables(r1));
    if t0.tables.keys().ne(t1.tables.keys()) {
        return HxDelta::Other("표 구성 다름".into());
    }
    let mut added = BTreeMap::new();
    for (name, (_, e0)) in &t0.tables {
        let e1 = &t1.tables[name].1;
        if e1.len() < e0.len() {
            return HxDelta::Other(format!("{name} 줄어듦"));
        }
        for (a, b) in e0.iter().zip(e1) {
            if r0[a.clone()] != r1[b.clone()] {
                return HxDelta::Other(format!("{name} 있던 요소 바뀜"));
            }
        }
        if e1.len() > e0.len() {
            added.insert(name.clone(), e1[e0.len()..].iter().map(|r| r1[r.clone()].to_string()).collect());
        }
    }
    if hx_rest(r0, &t0) != hx_rest(r1, &t1) {
        return HxDelta::Other("표 밖 다름".into());
    }
    if added.is_empty() {
        HxDelta::Other("수 속성만 다름".into())
    } else {
        HxDelta::Appended(added)
    }
}

/// 스파이크 규칙: O header에 R1의 새 요소만 표 끝에 덧붙이고 수 속성을 늘린다.
/// 조건: 모든 표에서 O와 R0'의 `id` 열(글꼴은 수)이 같다. 담는 요소가 O에 있다.
/// 뿌리 요소의 이름공간 선언(접두어 → URI).
fn root_ns(x: &str) -> BTreeMap<String, String> {
    let mut m = BTreeMap::new();
    let mut i = 0;
    while let Some(k) = x[i..].find('<') {
        let s = i + k;
        let c = x.as_bytes().get(s + 1).copied().unwrap_or(b'?');
        if c == b'?' || c == b'!' {
            i = s + 1;
            continue;
        }
        let Some(te) = tag_end(x, s) else { break };
        let head = &x[s..te];
        let mut rest = head;
        while let Some(p) = rest.find("xmlns:") {
            let after = &rest[p + 6..];
            let Some(eq) = after.find("=\"") else { break };
            let name = after[..eq].to_string();
            let v = &after[eq + 2..];
            let Some(e) = v.find('"') else { break };
            m.insert(name, v[..e].to_string());
            rest = &v[e..];
        }
        break;
    }
    m
}

/// R1 조각의 접두어를 O 머리 정보에서 같은 URI의 접두어로 바꾼다. 없으면 거절.
fn fix_prefixes(frag: &str, r1_ns: &BTreeMap<String, String>, o_ns: &BTreeMap<String, String>) -> Result<String, String> {
    let mut used = std::collections::BTreeSet::new();
    let b = frag.as_bytes();
    for (i, w) in frag.char_indices() {
        if w != ':' {
            continue;
        }
        let mut j = i;
        while j > 0 && (b[j - 1].is_ascii_alphanumeric() || b[j - 1] == b'_' || b[j - 1] == b'-' || b[j - 1] == b'.') {
            j -= 1;
        }
        if j < i && j > 0 && matches!(b[j - 1], b'<' | b'/' | b' ' | b'\t' | b'\n' | b'\r') {
            used.insert(frag[j..i].to_string());
        }
    }
    let mut out = frag.to_string();
    for p in used {
        if p == "xml" {
            continue;
        }
        let uri = r1_ns.get(&p).ok_or(format!("R1 접두어 {p} 선언 없음"))?;
        let q = if o_ns.get(&p) == Some(uri) {
            p.clone()
        } else {
            o_ns.iter().find(|(_, u)| *u == uri).map(|(q, _)| q.clone()).ok_or("O에 같은 이름공간 없음".to_string())?
        };
        if q != p {
            for (a, z) in [("<", "<"), ("</", "</"), (" ", " ")] {
                out = out.replace(&format!("{a}{p}:"), &format!("{z}{q}:"));
            }
        }
    }
    Ok(out)
}

fn hx_augment(o: &str, r0: &str, r1: &str, added: &BTreeMap<String, Vec<String>>) -> Result<String, String> {
    let (o_ns, r1_ns) = (root_ns(o), root_ns(r1));
    let (to, t0) = (hx_tables(o), hx_tables(r0));
    if to.tables.keys().ne(t0.tables.keys()) {
        return Err("O·R0' 표 구성 다름".into());
    }
    for (name, (_, eo)) in &to.tables {
        let e0 = &t0.tables[name].1;
        let ids = |x: &str, v: &[Range<usize>]| v.iter().map(|r| attr(x, r, "id")).collect::<Vec<_>>();
        if eo.len() != e0.len() || ids(o, eo) != ids(r0, e0) {
            return Err(format!("O·R0' 번호 다름({})", name.split('#').next().unwrap_or("")));
        }
    }
    // (자리, 넣을 글) — 뒤에서부터 넣는다.
    let mut edits: Vec<(Range<usize>, String)> = Vec::new();
    for (name, news) in added {
        let (cont, eo) = &to.tables[name];
        let Some(cont) = cont else { return Err(format!("O에 {name} 담는 요소 없음")) };
        let at = match eo.last() {
            Some(l) => l.end,
            None => match tag_end(o, cont.start) {
                Some(e) if o.as_bytes()[e - 1] != b'/' => e + 1,
                _ => return Err(format!("O {name} 담는 요소가 빈 꼴")),
            },
        };
        let fixed = news.iter().map(|n| fix_prefixes(n, &r1_ns, &o_ns)).collect::<Result<Vec<_>, _>>()?;
        edits.push((at..at, fixed.concat()));
        let cnt_attr = if name.starts_with("font#") { "fontCnt" } else { "itemCnt" };
        let te = tag_end(o, cont.start).ok_or("태그 끝")?;
        let head = &o[cont.start..te];
        let pat = format!(" {cnt_attr}=\"");
        if let Some(p) = head.find(&pat) {
            let vs = cont.start + p + pat.len();
            let ve = vs + o[vs..].find('"').ok_or("수 속성")?;
            let old: usize = o[vs..ve].parse().map_err(|_| "수 속성 값")?;
            if old != eo.len() {
                return Err(format!("{name} 수 속성이 요소 수와 다름"));
            }
            edits.push((vs..ve, (old + news.len()).to_string()));
        }
    }
    edits.sort_by_key(|(r, _)| std::cmp::Reverse(r.start));
    let mut s = o.to_string();
    for (r, t) in edits {
        s.replace_range(r, &t);
    }
    Ok(s)
}

/// O zip에서 header.xml만 바꾼 바이트(다른 항목은 raw 복사).
fn zip_replace_header(o: &[u8], header: &str) -> Result<Vec<u8>, String> {
    let e = |x: zip::result::ZipError| format!("{x}");
    let mut oz = zip::ZipArchive::new(Cursor::new(o)).map_err(e)?;
    let mut zw = zip::ZipWriter::new(Cursor::new(Vec::new()));
    for i in 0..oz.len() {
        let f = oz.by_index_raw(i).map_err(e)?;
        let name = f.name().map_err(e)?.into_owned();
        if name == HEADER_XML || name == format!("./{HEADER_XML}") {
            let mut opts = zip::write::SimpleFileOptions::default().compression_method(f.compression());
            if let Some(t) = f.last_modified() {
                opts = opts.last_modified_time(t);
            }
            drop(f);
            zw.start_file(name, opts).map_err(e)?;
            zw.write_all(header.as_bytes()).map_err(|x| x.to_string())?;
        } else {
            zw.raw_copy_file(f).map_err(e)?;
        }
    }
    Ok(zw.finish().map_err(e)?.into_inner())
}

// ---------- 한 번 고쳐 저장해 보기 ----------

#[derive(Debug, Default, Clone)]
struct Trial {
    /// "ok" / "na" / "edit:…" / 병합 거절 까닭 / "verify:…"
    product: String,
    /// R1을 다시 열어 값이 남는가.
    r1_value: Option<bool>,
    /// 보존 저장본을 다시 열어 값이 남는가.
    saved_value: Option<bool>,
    /// 머리 정보 R0'→R1 갈래(hwp: 더한/뺀 레코드, 덧붙기만; hwpx: Same/Appended/Other).
    header: String,
    /// 저장본 vs O: 바뀐 스트림·항목.
    changed: String,
    /// 저장본 vs O: 다른 단위 수.
    units: String,
    /// 저장본 DocInfo vs O(hwp): 더한·뺀 레코드.
    out_header: String,
    /// hwpx 스파이크 규칙 결과.
    spike: String,
    spike_saved_value: Option<bool>,
    spike_units: String,
    ms_edit: u128,
    /// 새로 생긴 모양 레코드·요소가 원래(O) 모양과 어디가 다른가.
    shape_diff: String,
}

fn open_core(bytes: &[u8]) -> Option<DocumentCore> {
    std::panic::catch_unwind(|| DocumentCore::from_bytes(bytes)).ok()?.ok()
}

fn err_name(e: &PreserveError) -> String {
    match e {
        PreserveError::Parse(_) => "Parse".into(),
        PreserveError::NewSection => "NewSection".into(),
        PreserveError::UnitCount { .. } => "UnitCount".into(),
        PreserveError::HeaderChanged => "HeaderChanged".into(),
        PreserveError::Unsupported => "Unsupported".into(),
        PreserveError::Locked { .. } => "Locked".into(),
    }
}

/// `orig`(O)를 새로 열어 고침 하나를 하고 R1 → 제품 병합·검증 → 다시 열어 값 확인. hwpx면 스파이크 규칙도.
fn trial(fmt: BaseFormat, base: &PreserveBase, r0: &[u8], t: &Target, k: Kind) -> Trial {
    let mut tr = Trial::default();
    let Some(mut core) = open_core(&base.orig) else {
        tr.product = "열기실패".into();
        return tr;
    };
    let Some(op) = op_for(&core, t, k) else {
        tr.product = "na".into();
        return tr;
    };
    let before = probe(&core, t, k);
    let ids = |c: &DocumentCore| {
        let p = &c.document().sections[t.sec].paragraphs[t.para];
        (p.char_shape_id_at(t.a).unwrap_or(0) as usize, p.para_shape_id as usize)
    };
    let (cid0, pid0) = ids(&core);
    let (ncs0, nps0) = (core.document().doc_info.char_shapes.len(), core.document().doc_info.para_shapes.len());
    let te = Instant::now();
    if let Err(e) = run_op(&mut core, t, &op) {
        tr.product = format!("edit:{}", e.chars().take(40).collect::<String>().replace(['\t', '\n'], " "));
        return tr;
    }
    tr.ms_edit = te.elapsed().as_millis();
    let after = probe(&core, t, k);
    if after == before {
        tr.product = "값안바뀜".into();
        return tr;
    }
    let r1 = match fmt {
        BaseFormat::Hwp => core.export_hwp_native(),
        BaseFormat::Hwpx => core.export_hwpx_native(),
    };
    let Ok(r1) = r1 else {
        tr.product = "R1내보내기실패".into();
        return tr;
    };
    let text = text_walk(&core);
    let sec_n = core.document().sections.len();
    let (cid1, pid1) = ids(&core);
    drop(core);
    tr.shape_diff = if cid1 >= ncs0 {
        shape_diff(fmt, &base.orig, &r1, true, cid0, cid1)
    } else if pid1 >= nps0 {
        shape_diff(fmt, &base.orig, &r1, false, pid0, pid1)
    } else {
        "새모양없음".into()
    };
    tr.r1_value = open_core(&r1).map(|c| probe(&c, t, k) == after);

    // 머리 정보 R0'→R1.
    match fmt {
        BaseFormat::Hwp => {
            tr.header = match (hwp_docinfo(r0), hwp_docinfo(&r1)) {
                (Some(a), Some(b)) if a == b => "같음".into(),
                (Some(a), Some(b)) => match docinfo_delta(&a, &b) {
                    Some((add, rem, ao)) => format!("+{} -{} 덧붙기만={}", fmt_map(&add), fmt_map(&rem), ao),
                    None => "맞추기실패".into(),
                },
                _ => "?".into(),
            }
        }
        BaseFormat::Hwpx => {
            let h0 = String::from_utf8(base.docinfo_r0.clone()).unwrap_or_default();
            let h1 = zip_entry(&r1, HEADER_XML).and_then(|v| String::from_utf8(v).ok()).unwrap_or_default();
            tr.header = match hx_delta(&h0, &h1) {
                HxDelta::Same => "같음".into(),
                HxDelta::Appended(m) => {
                    format!("덧붙기:{}", m.iter().map(|(k, v)| format!("{k}+{}", v.len())).collect::<Vec<_>>().join(","))
                }
                HxDelta::Other(w) => format!("다름:{w}"),
            };
        }
    }

    let journal = EditJournal::new(sec_n);
    let opt = PreserveOptions::default();
    match merge(base, &r1, &journal, &opt) {
        Err(e) => tr.product = err_name(&e),
        Ok((out, _rep)) => {
            match verify(&out, &r1, &text) {
                Err(v) => tr.product = format!("verify:{v:?}"),
                Ok(_) => tr.product = "ok".into(),
            }
            tr.saved_value = open_core(&out).map(|c| probe(&c, t, k) == after);
            describe_out(fmt, &base.orig, &out, &mut tr.changed, &mut tr.units, &mut tr.out_header);
        }
    }

    // hwpx 스파이크: 머리 정보 덧붙이기 + 제품 병합.
    if fmt == BaseFormat::Hwpx && tr.product == "HeaderChanged" {
        let h0 = String::from_utf8(base.docinfo_r0.clone()).unwrap_or_default();
        let h1 = zip_entry(&r1, HEADER_XML).and_then(|v| String::from_utf8(v).ok()).unwrap_or_default();
        let ho = zip_entry(&base.orig, HEADER_XML).and_then(|v| String::from_utf8(v).ok()).unwrap_or_default();
        tr.spike = match hx_delta(&h0, &h1) {
            HxDelta::Appended(added) => match hx_augment(&ho, &h0, &h1, &added) {
                Err(w) => format!("거절:{w}"),
                Ok(hnew) => match zip_replace_header(&base.orig, &hnew) {
                    Err(w) => format!("zip:{w}"),
                    Ok(o2) => {
                        let mut b2 = base.clone();
                        b2.orig = Arc::from(o2.clone());
                        b2.docinfo_r0 = h1.as_bytes().to_vec();
                        match merge(&b2, &r1, &journal, &opt) {
                            Err(e) => format!("병합:{}", err_name(&e)),
                            Ok((out, _)) => {
                                tr.spike_saved_value = open_core(&out).map(|c| probe(&c, t, k) == after);
                                let mut ch = String::new();
                                let mut un = String::new();
                                let mut oh = String::new();
                                describe_out(fmt, &base.orig, &out, &mut ch, &mut un, &mut oh);
                                tr.spike_units = format!("{ch}|{un}");
                                match verify(&out, &r1, &text) {
                                    Err(v) => format!("verify:{v:?}"),
                                    Ok(_) => "ok".into(),
                                }
                            }
                        }
                    }
                },
            },
            HxDelta::Same => "머리같음".into(),
            HxDelta::Other(w) => format!("거절:{w}"),
        };
    }
    tr
}

/// O의 원래 모양(`old`번)과 R1의 새 모양(`new`번)을 견준다. hwp: 레코드 몸 길이와 다른 바이트 자리,
/// hwpx: `id`를 뺀 속성·자식 토큰 중 O에만 있는 것 / 새 것에만 있는 것.
fn shape_diff(fmt: BaseFormat, o: &[u8], r1: &[u8], is_char: bool, old: usize, new: usize) -> String {
    match fmt {
        BaseFormat::Hwp => {
            let tag = if is_char { 21 } else { 25 };
            let (Some(a), Some(b)) = (hwp_docinfo(o), hwp_docinfo(r1)) else { return "?".into() };
            let (Ok(ra), Ok(rb)) = (parse_recs(&a), parse_recs(&b)) else { return "?".into() };
            let la: Vec<_> = ra.iter().filter(|r| r.tag == tag).collect();
            let lb: Vec<_> = rb.iter().filter(|r| r.tag == tag).collect();
            let (Some(x), Some(y)) = (la.get(old), lb.get(new)) else { return "번호밖".into() };
            let (bx, by) = (&a[x.body..x.end], &b[y.body..y.end]);
            let diffs: Vec<usize> = (0..bx.len().min(by.len())).filter(|i| bx[*i] != by[*i]).collect();
            format!(
                "길이{}→{} 다른자리{:?}",
                bx.len(),
                by.len(),
                diffs.iter().take(6).collect::<Vec<_>>()
            )
        }
        BaseFormat::Hwpx => {
            let local = if is_char { "charPr" } else { "paraPr" };
            let (Some(ho), Some(h1)) = (zip_entry(o, HEADER_XML), zip_entry(r1, HEADER_XML)) else { return "?".into() };
            let (ho, h1) = (String::from_utf8_lossy(&ho).into_owned(), String::from_utf8_lossy(&h1).into_owned());
            let (to, t1) = (hx_tables(&ho), hx_tables(&h1));
            let (Some(eo), Some(e1)) = (to.tables.get(local), t1.tables.get(local)) else { return "?".into() };
            // O 번호(id)로 찾는다.
            let find = |x: &str, v: &[Range<usize>], id: usize| {
                v.iter().find(|r| attr(x, r, "id").as_deref() == Some(&id.to_string())).cloned()
            };
            let (Some(a), Some(b)) = (find(&ho, &eo.1, old), find(&h1, &e1.1, new)) else { return "번호밖".into() };
            let toks = |s: &str| -> std::collections::BTreeSet<String> {
                let s = s.replace('>', " > ").replace('<', " < ");
                let mut v = std::collections::BTreeSet::new();
                for w in s.split_whitespace() {
                    if w.starts_with("id=") {
                        continue;
                    }
                    v.insert(w.to_string());
                }
                v
            };
            let (sa, sb) = (toks(&ho[a]), toks(&h1[b]));
            let only_o: Vec<_> = sa.difference(&sb).take(8).cloned().collect();
            let only_n: Vec<_> = sb.difference(&sa).take(8).cloned().collect();
            format!("O만{:?} 새만{:?}", only_o, only_n)
        }
    }
}

fn describe_out(fmt: BaseFormat, o: &[u8], out: &[u8], changed: &mut String, units: &mut String, oh: &mut String) {
    match fmt {
        BaseFormat::Hwp => {
            *changed = hwp_changed_streams(o, out).join(",");
            *units = match (hwp_units(o), hwp_units(out), hwp_masked(o), hwp_masked(out)) {
                (Some(a), Some(b), Some(c), Some(d)) => format!(
                    "{}/내용{}",
                    diff_units(&a, &b).map_or("수다름".into(), |n| n.to_string()),
                    diff_hashes(&c, &d).map_or("수다름".into(), |n| n.to_string())
                ),
                _ => "?".into(),
            };
            *oh = match (hwp_docinfo(o), hwp_docinfo(out)) {
                (Some(a), Some(b)) if a == b => "같음".into(),
                (Some(a), Some(b)) => match docinfo_delta(&a, &b) {
                    Some((add, rem, ao)) => format!("+{} -{} 덧붙기만={}", fmt_map(&add), fmt_map(&rem), ao),
                    None => "맞추기실패".into(),
                },
                _ => "?".into(),
            };
        }
        BaseFormat::Hwpx => {
            *changed = hwpx_changed_entries(o, out).join(",");
            *units = match (hwpx_units(o), hwpx_units(out), hwpx_units_by(o, true), hwpx_units_by(out, true)) {
                (Some(a), Some(b), Some(c), Some(d)) => format!(
                    "{}/내용{}",
                    diff_hashes(&a, &b).map_or("수다름".into(), |n| n.to_string()),
                    diff_hashes(&c, &d).map_or("수다름".into(), |n| n.to_string())
                ),
                _ => "?".into(),
            };
        }
    }
}

/// 문서 하나를 열어 기준(R0' 포함)을 만들고 고칠 곳을 고른다.
struct Prepared {
    base: Arc<PreserveBase>,
    r0: Vec<u8>,
    open_ok: Target,
    locked: Option<Target>,
    pages: u32,
}

fn prepare(bytes: &[u8]) -> Result<Prepared, String> {
    let mut eng = DocEngine::open(bytes).map_err(|e| format!("열기:{:?}", e.code))?;
    eng.force_editable_for_test();
    eng.keep_r0_for_test();
    let base = eng.ensure_base_for_test().map_err(|_| "기준없음".to_string())?;
    let r0 = eng.r0_for_test().ok_or("R0'없음")?.to_vec();
    let core = eng.core_for_test();
    let mut open_ok = None;
    let mut locked = None;
    let (mut n_text, mut n_noshape, mut n_locked) = (0, 0, 0);
    for (s, sec) in core.document().sections.iter().enumerate() {
        for (p, para) in sec.paragraphs.iter().enumerate() {
            let n = para.text.chars().count();
            if n == 0 {
                continue;
            }
            n_text += 1;
            if para.char_shapes.is_empty() {
                n_noshape += 1;
                continue;
            }
            if base.is_locked(s as u32, p as u32) {
                n_locked += 1;
            }
            let t = Target { sec: s, para: p, a: 0, b: n.min(4) };
            if base.is_locked(s as u32, p as u32) {
                if locked.is_none() {
                    locked = Some(t);
                }
            } else if open_ok.is_none() {
                open_ok = Some(t);
            }
        }
    }
    let open_ok = open_ok.ok_or(format!("열린문단없음(글문단 {n_text}, 구간없음 {n_noshape}, 잠김 {n_locked})"))?;
    Ok(Prepared { base, r0, open_ok, locked, pages: eng.page_count() })
}

fn row(fmt: &str, idx: usize, kind: &str, tr: &Trial) -> String {
    let b = |v: Option<bool>| v.map_or("-".to_string(), |x| (x as u8).to_string());
    format!(
        "{fmt}\t{idx}\t{kind}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}",
        tr.product,
        b(tr.r1_value),
        b(tr.saved_value),
        tr.header,
        if tr.changed.is_empty() { "-" } else { &tr.changed },
        if tr.units.is_empty() { "-" } else { &tr.units },
        if tr.out_header.is_empty() { "-" } else { &tr.out_header },
        if tr.spike.is_empty() { "-" } else { &tr.spike },
        b(tr.spike_saved_value),
        if tr.spike_units.is_empty() { "-" } else { &tr.spike_units },
        tr.ms_edit,
        if tr.shape_diff.is_empty() { "-" } else { &tr.shape_diff }
    )
}

// ---------- C1: testkit 표 ----------

const ALL_KINDS: [Kind; 21] = [
    Kind::BulletNew,
    Kind::Bold,
    Kind::Italic,
    Kind::Underline,
    Kind::Size,
    Kind::Color,
    Kind::Spacing,
    Kind::Ratio,
    Kind::FontHave,
    Kind::FontNew,
    Kind::Center,
    Kind::LineSpacing,
    Kind::LineFixed,
    Kind::MarginLeft,
    Kind::MarginRight,
    Kind::Indent,
    Kind::SpaceBefore,
    Kind::SpaceAfter,
    Kind::Bullet,
    Kind::Number,
    Kind::Style,
];

#[test]
#[ignore = "C1·C3: testkit 문서"]
fn c1_testkit() {
    let mut lines = vec![
        "형식\t문서\t고침\t제품\tR1값\t저장본값\t머리R0'→R1\t바뀐항목\t다른단위\t저장본DocInfo-O\t스파이크\t스파이크값\t스파이크단위\tms\t새모양차이".to_string(),
    ];
    for (fmt, name, bytes) in [
        (BaseFormat::Hwp, "testkit3", testkit::hwp_fixture(3)),
        (BaseFormat::Hwpx, "testkit3", testkit::hwpx_fixture(3)),
    ] {
        let pr = prepare(&bytes).expect("준비");
        let core = open_core(&bytes).unwrap();
        let d = &core.document().doc_info;
        eprintln!(
            "{fmt:?} {name}: 글자모양 {} 문단모양 {} 스타일 {} 글꼴(한글) {} 글머리표 {} 번호 {}",
            d.char_shapes.len(),
            d.para_shapes.len(),
            d.styles.len(),
            d.font_faces.first().map_or(0, Vec::len),
            d.bullets.len(),
            d.numberings.len()
        );
        for (i, s) in d.styles.iter().enumerate() {
            eprintln!("  스타일 {i}: {} type {} ps {} cs {}", s.local_name, s.style_type, s.para_shape_id, s.char_shape_id);
        }
        for f in d.font_faces.first().into_iter().flatten() {
            eprintln!("  글꼴: {}", f.name);
        }
        let f = if fmt == BaseFormat::Hwp { "hwp" } else { "hwpx" };
        for k in ALL_KINDS {
            let tr = trial(fmt, &pr.base, &pr.r0, &pr.open_ok, k);
            let l = row(f, 0, kind_name(k), &tr);
            eprintln!("{l}");
            lines.push(l);
        }
    }
    // 칸 안: Table 편집 문서의 칸 0 문단 0("칸1")에 굵게·가운데.
    for (fmt, bytes) in [
        (BaseFormat::Hwp, testkit::edit_fixture(testkit::EditFixture::Table)),
        (BaseFormat::Hwpx, testkit::edit_fixture_hwpx(testkit::EditFixture::Table)),
    ] {
        let pr = prepare(&bytes).expect("준비");
        let mut core = open_core(&bytes).unwrap();
        let r = core.apply_char_format_in_cell_native(0, 1, 0, 0, 0, 0, 2, "{\"bold\":true}");
        let r2 = core.apply_para_format_in_cell_native(0, 1, 0, 0, 0, "{\"alignment\":\"center\"}");
        let r1 = match fmt {
            BaseFormat::Hwp => core.export_hwp_native().unwrap(),
            BaseFormat::Hwpx => core.export_hwpx_native().unwrap(),
        };
        let text = text_walk(&core);
        let cell_bold = |c: &DocumentCore| -> String {
            let p = c.get_cell_char_properties_at_native(0, 1, 0, 0, 0, 0).unwrap_or_default();
            let q = c.get_cell_para_properties_at_native(0, 1, 0, 0, 0).unwrap_or_default();
            format!(
                "bold={} center={}",
                p.contains("\"bold\":true"),
                q.contains("\"alignment\":\"center\"")
            )
        };
        let mem = cell_bold(&core);
        let r1v = open_core(&r1).map(|c| cell_bold(&c));
        let m = merge(&pr.base, &r1, &EditJournal::new(core.document().sections.len()), &PreserveOptions::default());
        let (st, sv) = match m {
            Err(e) => (err_name(&e), None),
            Ok((out, _)) => (
                match verify(&out, &r1, &text) {
                    Ok(_) => "ok".into(),
                    Err(v) => format!("verify:{v:?}"),
                },
                open_core(&out).map(|c| cell_bold(&c)),
            ),
        };
        // hwpx: 스파이크 규칙(머리 정보 덧붙이기 + 제품 병합).
        let mut spike = String::from("-");
        if fmt == BaseFormat::Hwpx && st == "HeaderChanged" {
            let h0 = String::from_utf8(pr.base.docinfo_r0.clone()).unwrap();
            let h1 = String::from_utf8(zip_entry(&r1, HEADER_XML).unwrap()).unwrap();
            let ho = String::from_utf8(zip_entry(&pr.base.orig, HEADER_XML).unwrap()).unwrap();
            spike = match hx_delta(&h0, &h1) {
                HxDelta::Appended(added) => {
                    let hnew = hx_augment(&ho, &h0, &h1, &added).unwrap();
                    let mut b2 = (*pr.base).clone();
                    b2.orig = Arc::from(zip_replace_header(&pr.base.orig, &hnew).unwrap());
                    b2.docinfo_r0 = h1.into_bytes();
                    match merge(&b2, &r1, &EditJournal::new(1), &PreserveOptions::default()) {
                        Err(e) => err_name(&e),
                        Ok((out, _)) => format!(
                            "{} 저장본:{:?}",
                            verify(&out, &r1, &text).map_or_else(|v| format!("verify:{v:?}"), |_| "ok".into()),
                            open_core(&out).map(|c| cell_bold(&c))
                        ),
                    }
                }
                d => format!("{d:?}").chars().take(60).collect(),
            };
        }
        let l = format!(
            "{fmt:?}\t칸\t굵게+가운데\tapply={:?}/{:?}\t메모리:{mem}\tR1:{r1v:?}\t제품:{st}\t저장본:{sv:?}\t스파이크:{spike}",
            r.is_ok(),
            r2.is_ok()
        );
        eprintln!("{l}");
        lines.push(l);
    }
    std::fs::write(out_dir().join("c1_testkit.tsv"), lines.join("\n") + "\n").unwrap();
}

// ---------- C1: 지금 값 읽기 ----------

#[test]
#[ignore = "C1: 지금 값 읽기 JSON 모양"]
fn c1_read_props() {
    let bytes = testkit::hwp_fixture(1);
    let mut core = open_core(&bytes).unwrap();
    core.apply_char_format_native(0, 0, 0, 2, "{\"bold\":true}").unwrap();
    let mut out = Vec::new();
    out.push(format!("char@0 {}", core.get_char_properties_at_native(0, 0, 0).unwrap()));
    out.push(format!("char@3 {}", core.get_char_properties_at_native(0, 0, 3).unwrap()));
    out.push(format!("runs[0,5) {}", core.get_char_shape_runs_native(0, 0, 0, 5).unwrap()));
    out.push(format!("para {}", core.get_para_properties_at_native(0, 0).unwrap()));
    for l in &out {
        eprintln!("{l}");
    }
    std::fs::write(out_dir().join("c1_read_props.txt"), out.join("\n") + "\n").unwrap();
}

// ---------- C1: 비용 ----------

fn cost_one(label: &str, bytes: Vec<u8>, lines: &mut Vec<String>) {
    let t0 = Instant::now();
    let Ok(mut eng) = DocEngine::open(&bytes) else {
        lines.push(format!("{label}\t열기실패"));
        return;
    };
    let open_ms = t0.elapsed().as_millis();
    let pages = eng.page_count();
    // 한 문단 범위: 글이 있는 첫 문단 처음 4글자.
    let tgt = {
        let core = eng.core_for_test();
        core.document().sections.iter().enumerate().find_map(|(s, sec)| {
            sec.paragraphs.iter().enumerate().find_map(|(p, para)| {
                let n = para.text.chars().count();
                (n > 0 && !para.char_shapes.is_empty()).then_some((s, p, n))
            })
        })
    };
    let Some((s, p, n)) = tgt else {
        lines.push(format!("{label}\t글없음"));
        return;
    };
    let t1 = Instant::now();
    let r = eng.core_mut_for_test().apply_char_format_native(s, p, 0, n.min(4), "{\"bold\":true}");
    let one_apply = t1.elapsed().as_millis();
    let t2 = Instant::now();
    eng.after_change_for_test();
    let one_after = t2.elapsed().as_millis();
    let t2b = Instant::now();
    let r2 = eng.core_mut_for_test().apply_char_format_native(s, p, 0, n, "{\"fontSize\":1500}");
    let one_size = t2b.elapsed().as_millis();
    // 전체: 묶음 안에서 모든 최상위 문단 전체 범위에 굵게.
    let t3 = Instant::now();
    let core = eng.core_mut_for_test();
    let _ = core.begin_batch_native();
    let mut cnt = 0usize;
    let secs = core.document().sections.len();
    for si in 0..secs {
        let np = core.document().sections[si].paragraphs.len();
        for pi in 0..np {
            let para = &core.document().sections[si].paragraphs[pi];
            let len = para.text.chars().count();
            if len == 0 || para.char_shapes.is_empty() {
                continue;
            }
            if core.apply_char_format_native(si, pi, 0, len, "{\"bold\":true}").is_ok() {
                cnt += 1;
            }
        }
    }
    let all_apply = t3.elapsed().as_millis();
    let t4 = Instant::now();
    let _ = core.end_batch_native();
    let all_end = t4.elapsed().as_millis();
    let t5 = Instant::now();
    eng.after_change_for_test();
    let all_after = t5.elapsed().as_millis();
    let l = format!(
        "{label}\t쪽 {pages}\t열기 {open_ms}ms\t한문단굵게 {one_apply}ms(ok={})\t쪽정보 {one_after}ms\t한문단전체크기 {one_size}ms(ok={})\t전체굵게 {cnt}문단 적용 {all_apply}ms + 묶음끝 {all_end}ms + 쪽정보 {all_after}ms\t쪽 후 {}",
        r.is_ok(),
        r2.is_ok(),
        eng.page_count()
    );
    eprintln!("{l}");
    lines.push(l);
}

#[test]
#[ignore = "C1 비용: testkit 120쪽과 큰 표본(BITGEUL_SPIKE_BIG = hwp:순번,hwpx:순번 …)"]
fn c1_cost() {
    let mut lines = Vec::new();
    cost_one("testkit hwp 120쪽", testkit::hwp_fixture(120), &mut lines);
    cost_one("testkit hwpx 120쪽", testkit::hwpx_fixture(120), &mut lines);
    if let Ok(v) = std::env::var("BITGEUL_SPIKE_BIG") {
        for item in v.split(',') {
            let Some((ext, idx)) = item.split_once(':') else { continue };
            let Ok(idx) = idx.parse::<usize>() else { continue };
            let Some(dir) = std::env::var_os("BITGEUL_CORPUS_DIR") else { continue };
            let mut files = Vec::new();
            collect(Path::new(&dir), ext, &mut files);
            files.sort();
            let Some(p) = files.get(idx) else { continue };
            let bytes = std::fs::read(p).unwrap();
            let label = format!("{ext} #{idx}");
            let mut sub = Vec::new();
            let r = with_timeout(600, move || {
                cost_one(&label, bytes, &mut sub);
                sub
            });
            match r {
                Ok(s) => lines.extend(s),
                Err(w) => lines.push(format!("{ext} #{idx}\t{w}")),
            }
        }
    }
    std::fs::write(out_dir().join("c1_cost.tsv"), lines.join("\n") + "\n").unwrap();
}

/// 큰 표본 고르기: 표본 쪽 수(stride 안 둠, 크기 순 상위만 연다).
#[test]
#[ignore = "C1 비용: 큰 표본 찾기(파일 크기 상위 N개의 쪽 수)"]
fn c1_find_big() {
    let n = env_usize("BITGEUL_SPIKE_TOPN").unwrap_or(8);
    let mut lines = Vec::new();
    for ext in ["hwp", "hwpx"] {
        let Some(dir) = std::env::var_os("BITGEUL_CORPUS_DIR") else { return };
        let mut files = Vec::new();
        collect(Path::new(&dir), ext, &mut files);
        files.sort();
        let mut sized: Vec<(u64, usize)> = files
            .iter()
            .enumerate()
            .filter(|(i, _)| !known_slow(ext, *i))
            .map(|(i, p)| (std::fs::metadata(p).map_or(0, |m| m.len()), i))
            .collect();
        sized.sort_by(|a, b| b.cmp(a));
        for (sz, i) in sized.into_iter().take(n) {
            let bytes = std::fs::read(&files[i]).unwrap();
            let r = with_timeout(120, move || {
                let t = Instant::now();
                let c = DocumentCore::from_bytes(&bytes).ok()?;
                Some((c.page_count(), t.elapsed().as_millis()))
            });
            let l = format!("{ext}\t{i}\t{}KB\t{:?}", sz / 1024, r);
            eprintln!("{l}");
            lines.push(l);
        }
    }
    std::fs::write(out_dir().join("c1_find_big.tsv"), lines.join("\n") + "\n").unwrap();
}

// ---------- C2: 되돌리기 ----------

/// 한 문단의 단위 바이트(hwp)나 단위 해시(hwpx).
fn unit_of(fmt: BaseFormat, bytes: &[u8], sec: usize, para: usize) -> Option<Vec<u8>> {
    match fmt {
        BaseFormat::Hwp => hwp_units(bytes)?.get(sec)?.get(para).cloned(),
        BaseFormat::Hwpx => hwpx_units(bytes)?.get(sec)?.get(para).map(|h| h.to_vec()),
    }
}

#[test]
#[ignore = "C2: 되돌리기"]
fn c2_undo() {
    let mut lines = Vec::new();
    for (fmt, bytes) in [(BaseFormat::Hwp, testkit::hwp_fixture(3)), (BaseFormat::Hwpx, testkit::hwpx_fixture(3))] {
        let pr = prepare(&bytes).unwrap();
        let t = Target { sec: 0, para: 3, a: 0, b: 4 };
        let r0_unit = unit_of(fmt, &pr.r0, 0, 3);
        for k in [Kind::Bold, Kind::FontNew, Kind::Center, Kind::Style] {
            let mut core = open_core(&bytes).unwrap();
            let len = core.document().sections[0].paragraphs[3].text.chars().count();
            let cs_n0 = core.document().doc_info.char_shapes.len();
            let ps_n0 = core.document().doc_info.para_shapes.len();
            let ff_n0 = core.document().doc_info.font_faces.first().map_or(0, Vec::len);
            // 보관: 문단 전체 글자 모양 구간, 문단 모양 번호, 스타일 번호.
            let runs0 = core.get_char_shape_runs_native(0, 3, 0, len).unwrap();
            let psid0 = core.document().sections[0].paragraphs[3].para_shape_id;
            let style0 = core.document().sections[0].paragraphs[3].style_id;
            let before = probe(&core, &t, k);
            let op = op_for(&core, &t, k).unwrap();
            run_op(&mut core, &t, &op).unwrap();
            let after = probe(&core, &t, k);
            let runs1 = core.get_char_shape_runs_native(0, 3, 0, len).unwrap();
            let psid1 = core.document().sections[0].paragraphs[3].para_shape_id;
            let style1 = core.document().sections[0].paragraphs[3].style_id;
            // 되돌리기.
            let u1 = core.set_char_shape_runs_native(0, 3, 0, len, &runs0).map(drop);
            let u2 = core.set_para_shape_id_native(0, 3, psid0).map(drop);
            // 스타일 번호는 공개 함수가 없어 모형을 직접 고친다.
            if style1 != style0 {
                let doc = core.document_mut();
                doc.sections[0].paragraphs[3].style_id = style0;
                doc.sections[0].raw_stream = None;
            }
            let undone = probe(&core, &t, k);
            let cs_n1 = core.document().doc_info.char_shapes.len();
            let ps_n1 = core.document().doc_info.para_shapes.len();
            let ff_n1 = core.document().doc_info.font_faces.first().map_or(0, Vec::len);
            let r1u = match fmt {
                BaseFormat::Hwp => core.export_hwp_native().unwrap(),
                BaseFormat::Hwpx => core.export_hwpx_native().unwrap(),
            };
            let text = text_walk(&core);
            let unit_same = unit_of(fmt, &r1u, 0, 3) == r0_unit;
            let masked_same = match fmt {
                BaseFormat::Hwp => hwp_masked(&r1u).map(|v| v[0][3]) == hwp_masked(&pr.r0).map(|v| v[0][3]),
                BaseFormat::Hwpx => {
                    hwpx_units_by(&r1u, true).map(|v| v[0][3]) == hwpx_units_by(&pr.r0, true).map(|v| v[0][3])
                }
            };
            // 되돌린 뒤 머리 정보와 저장.
            let hdr = match fmt {
                BaseFormat::Hwp => match (hwp_docinfo(&pr.r0), hwp_docinfo(&r1u)) {
                    (Some(a), Some(b)) if a == b => "같음".into(),
                    (Some(a), Some(b)) => docinfo_delta(&a, &b)
                        .map(|(x, y, z)| format!("+{} -{} {z}", fmt_map(&x), fmt_map(&y)))
                        .unwrap_or_default(),
                    _ => "?".into(),
                },
                BaseFormat::Hwpx => {
                    let h0 = String::from_utf8(pr.base.docinfo_r0.clone()).unwrap();
                    let h1 = String::from_utf8(zip_entry(&r1u, HEADER_XML).unwrap()).unwrap();
                    format!("{:?}", hx_delta(&h0, &h1)).chars().take(80).collect()
                }
            };
            let m = merge(&pr.base, &r1u, &EditJournal::new(1), &PreserveOptions::default());
            let saved = match &m {
                Err(e) => err_name(e),
                Ok((out, rep)) => format!(
                    "ok(O와같음={} docinfo_original={} verify={:?})",
                    out.as_slice() == &pr.base.orig[..],
                    rep.docinfo_original,
                    verify(out, &r1u, &text).is_ok()
                ),
            };
            // 다시 하기.
            let r1 = core.set_char_shape_runs_native(0, 3, 0, len, &runs1).map(drop);
            let r2 = core.set_para_shape_id_native(0, 3, psid1).map(drop);
            if style1 != style0 {
                core.document_mut().sections[0].paragraphs[3].style_id = style1;
            }
            let redone = probe(&core, &t, k);
            let l = format!(
                "{fmt:?}\t{}\t전 {before} → 후 {after} → 되돌림 {undone} → 다시 {redone}\t되돌림호출 {:?}/{:?} 다시호출 {:?}/{:?}\t단위=R0' {unit_same}(줄배치뺌 {masked_same})\t글자모양 {cs_n0}→{cs_n1} 문단모양 {ps_n0}→{ps_n1} 글꼴 {ff_n0}→{ff_n1}\t머리R0'→R1u {hdr}\t저장 {saved}",
                kind_name(k),
                u1.is_ok(),
                u2.is_ok(),
                r1.is_ok(),
                r2.is_ok(),
            );
            eprintln!("{l}");
            lines.push(l);
        }
    }
    std::fs::write(out_dir().join("c2_undo.tsv"), lines.join("\n") + "\n").unwrap();
}

// ---------- C3: 표본 ----------

fn corpus_run(ext: &str, fmt: BaseFormat) {
    let secs = env_usize("BITGEUL_CORPUS_DOC_SECS").unwrap_or(240) as u64;
    let path = out_file(&format!("c3_{ext}"));
    let mut f = std::fs::File::create(&path).unwrap();
    writeln!(
        f,
        "형식\t순번\t고침\t제품\tR1값\t저장본값\t머리R0'→R1\t바뀐항목\t다른단위\t저장본DocInfo-O\t스파이크\t스파이크값\t스파이크단위\tms\t새모양차이"
    )
    .unwrap();
    for (i, p) in corpus(ext) {
        if known_slow(ext, i) {
            writeln!(f, "{ext}\t{i}\tdoc\t건너뜀:느림").unwrap();
            continue;
        }
        let Ok(bytes) = std::fs::read(&p) else { continue };
        let t0 = Instant::now();
        let e = ext.to_string();
        let r = with_timeout(secs, move || {
            let pr = match prepare(&bytes) {
                Ok(pr) => pr,
                Err(w) => return vec![format!("{e}\t{i}\tdoc\t건너뜀:{w}")],
            };
            let mut out = vec![format!("{e}\t{i}\tdoc\t준비\t쪽 {}", pr.pages)];
            for k in C3_KINDS {
                let tr = trial(fmt, &pr.base, &pr.r0, &pr.open_ok, k);
                out.push(row(&e, i, kind_name(k), &tr));
            }
            match pr.locked {
                Some(lt) => {
                    let tr = trial(fmt, &pr.base, &pr.r0, &lt, Kind::Bold);
                    out.push(row(&e, i, "잠긴단위굵게", &tr));
                }
                None => out.push(format!("{e}\t{i}\t잠긴단위굵게\t잠긴문단없음")),
            }
            out
        });
        match r {
            Ok(rows) => {
                for l in rows {
                    writeln!(f, "{l}").unwrap();
                }
            }
            Err(w) => writeln!(f, "{ext}\t{i}\tdoc\t건너뜀:{w}").unwrap(),
        }
        writeln!(f, "{ext}\t{i}\tdoc\t시간\t{}", t0.elapsed().as_millis()).unwrap();
        f.flush().unwrap();
    }
    writeln!(f, "끝").unwrap();
}

#[test]
#[ignore = "C3 hwp 표본"]
fn c3_corpus_hwp() {
    corpus_run("hwp", BaseFormat::Hwp);
}

#[test]
#[ignore = "C3 hwpx 표본"]
fn c3_corpus_hwpx() {
    corpus_run("hwpx", BaseFormat::Hwpx);
}

/// 스타일 적용 뒤 verify 쪽 수 불일치 살피기: 순번(`BITGEUL_SPIKE_IDX`, 쉼표)마다 O·메모리·R1·저장본 쪽 수.
#[test]
#[ignore = "C3: 스타일 쪽 수 불일치 살피기(hwp)"]
fn c3_style_pages() {
    let Some(dir) = std::env::var_os("BITGEUL_CORPUS_DIR") else { return };
    let mut files = Vec::new();
    collect(Path::new(&dir), "hwp", &mut files);
    files.sort();
    let mut lines = Vec::new();
    for idx in std::env::var("BITGEUL_SPIKE_IDX").unwrap_or_default().split(',').filter_map(|v| v.parse::<usize>().ok()) {
        let bytes = std::fs::read(&files[idx]).unwrap();
        let pr = prepare(&bytes).unwrap();
        let t = pr.open_ok;
        let mut core = open_core(&bytes).unwrap();
        let o_pages = core.page_count();
        let Some(op) = op_for(&core, &t, Kind::Style) else { continue };
        let Op::Style(sid) = op else { continue };
        let st = &core.document().doc_info.styles[sid];
        let desc = format!("스타일 type {} ps {} cs {}", st.style_type, st.para_shape_id, st.char_shape_id);
        let p = &core.document().sections[t.sec].paragraphs[t.para];
        let (ps0, cs_n0) = (p.para_shape_id, p.char_shapes.len());
        let vp = |c: &DocumentCore| {
            c.document().sections[t.sec].paragraphs[t.para].line_segs.iter().map(|l| (l.vertical_pos, l.tag)).take(2).collect::<Vec<_>>()
        };
        let vpos0 = vp(&core);
        run_op(&mut core, &t, &op).unwrap();
        let vpos1 = vp(&core);
        let p = &core.document().sections[t.sec].paragraphs[t.para];
        let (ps1, cs_n1) = (p.para_shape_id, p.char_shapes.len());
        let mem_pages = core.page_count();
        let r1 = core.export_hwp_native().unwrap();
        let text = text_walk(&core);
        let r1_pages = open_core(&r1).map(|c| c.page_count());
        let (out, rep) = merge(&pr.base, &r1, &EditJournal::new(core.document().sections.len()), &PreserveOptions::default()).unwrap();
        let saved_pages = open_core(&out).map(|c| c.page_count());
        let strip = PreserveOptions { edited_lineseg: bitgeul_core::preserve::EditedLineSeg::Strip, ..PreserveOptions::default() };
        let strip_pages = merge(&pr.base, &r1, &EditJournal::new(core.document().sections.len()), &strip)
            .ok()
            .and_then(|(o, _)| open_core(&o).map(|c| c.page_count()));
        let r0_pages = open_core(&pr.r0).map(|c| c.page_count());
        let l = format!(
            "hwp #{idx}\t문단 {}\t{desc}\t문단모양 {ps0}→{ps1} 구간 {cs_n0}→{cs_n1}\tO {o_pages} R0' {r0_pages:?} 메모리 {mem_pages} R1 {r1_pages:?} 저장본 {saved_pages:?} 줄배치뺀저장본 {strip_pages:?}\t줄배치(vpos,tag) {vpos0:?}→{vpos1:?}\tkept {} grafted {} rewritten {}\tverify {:?}",
            t.para, rep.kept, rep.grafted, rep.rewritten, verify(&out, &r1, &text).err()
        );
        eprintln!("{l}");
        lines.push(l);
    }
    std::fs::write(out_dir().join("c3_style_pages.tsv"), lines.join("\n") + "\n").unwrap();
}
