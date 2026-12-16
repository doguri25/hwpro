//! HWPX 단위 충실도 측정(T10 후속): rhwp가 고치지 않은 문서를 다시 쓴 R0'의 최상위 문단 단위가
//! 원본(O) 단위의 구조를 얼마나 지키는지 잰다. 고친 단위는 통째로 R1 것이 되므로, 그 단위의 서식 충실도는
//! rhwp의 HWPX 쓰기가 O 단위를 얼마나 그대로 되쓰는지에 달려 있다. 통과·실패를 가르지 않고 숫자만 낸다.
//!
//! `BITGEUL_CORPUS_DIR=<폴더> cargo test --release -p bitgeul-core --all-features --test hwpx_fidelity -- --ignored --nocapture`
//!
//! 환경 변수는 관문과 같다: `BITGEUL_CORPUS_SKIP`, `BITGEUL_CORPUS_LIMIT`, `BITGEUL_CORPUS_SHARD`(`i/n`),
//! `BITGEUL_CORPUS_DOC_SECS`(기본 300). `BITGEUL_FIDELITY_OUT`이 있으면 조각끼리 합칠 수 있는 집계를 그 파일에 쓴다
//! (한 줄에 하나, 탭 구분).
//!
//! 단위 한 쌍(같은 번호)을 네 층으로 견준다. 이름은 접두어를 뗀 이름, `linesegarray`와 그 안은 1~3층에서 빼고 따로 본다.
//! - 1층 요소 차례: 여는·빈 태그 이름의 열.
//! - 2층 속성 이름: 요소마다 속성 이름 집합(`xmlns*` 뺌).
//! - 3층 속성 값: 요소마다 (이름, 값). 문단 `p`의 `id`는 뺌.
//! - 4층 글: 태그 밖 글자 데이터(빈칸뿐인 조각은 빼고, 조각마다 앞뒤 빈칸을 뗌).
//! - 줄 배치: `linesegarray` 안 태그(이름·속성)의 열.
//!
//! `hwp_unit_fidelity`는 같은 일을 HWP 표본에 한다: 최상위 문단 단위(`records::unit_slices`)를 (1) 바이트 통째로 같음
//! (2) 줄 배치(PARA_LINE_SEG, PARA_HEADER 줄 수)만 다름 (3) 다름으로 나누고, (3)은 레코드 차례로 견줘 차이를 모은다.
//!
//! 남의 문서이므로 이름·경로·본문을 찍지 않는다. 순번과 숫자, 요소·속성 이름, 짧은 기호 같은 값만 찍는다.
#![cfg(feature = "testkit")]

use std::collections::{BTreeMap, BTreeSet};
use std::io::{Cursor, Read};
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::Duration;

use bitgeul_core::engine::DocEngine;
use bitgeul_core::preserve::hwpx::{section_paths, section_prefix, top_units};
use bitgeul_core::preserve::records::{
    cfb_streams, compressed, parse_recs, plain, section_names, unit_hash, unit_slices, Rec, TAG_PARA_HEADER,
    TAG_PARA_LINE_SEG,
};

const OBJECTS: &[&str] = &[
    "pic", "container", "rect", "ellipse", "line", "arc", "polygon", "curve", "connectLine", "equation", "ole",
    "textart", "video", "chart",
];
const KINDS: [&str; 3] = ["표", "개체", "글만"];
const LAYERS: [&str; 11] = [
    "1층 요소 차례",
    "1+2층 속성 이름",
    "1+2+3층 속성 값",
    "4층 글",
    "줄 배치",
    "1~4층 모두",
    "정규화 1층",
    "정규화 1+2층",
    "정규화 1+2+3층",
    "정규화 4층",
    "정규화 1~4층 모두",
];
const NL: usize = LAYERS.len();
const ND: usize = 6;

fn env_usize(name: &str) -> Option<usize> {
    std::env::var(name).ok().and_then(|v| v.parse().ok())
}

fn collect(dir: &Path, ext: &str, out: &mut Vec<PathBuf>) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    for e in rd.flatten() {
        let p = e.path();
        if p.is_dir() {
            collect(&p, ext, out);
        } else if p.extension().is_some_and(|x| x.eq_ignore_ascii_case(ext)) {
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

// ---- XML 낱말 ----

#[derive(Debug, Clone, PartialEq, Eq)]
enum Tok {
    /// 여는·빈 태그: 이름, (속성 이름, 값) — 이름은 접두어를 뗀 것.
    Start(String, Vec<(String, String)>, bool),
    End(String),
    Text(String),
}

fn local(n: &str) -> &str {
    n.rsplit(':').next().unwrap_or(n)
}

fn tokens(x: &str) -> Option<Vec<Tok>> {
    let b = x.as_bytes();
    let mut out = Vec::new();
    let mut i = 0usize;
    while i < b.len() {
        if b[i] != b'<' {
            let e = x[i..].find('<').map_or(b.len(), |p| i + p);
            out.push(Tok::Text(x[i..e].to_string()));
            i = e;
            continue;
        }
        let rest = &x[i..];
        let skip = |open: &str, close: &str| rest.find(close).filter(|_| rest.starts_with(open)).map(|p| i + p + close.len());
        if let Some(e) = skip("<!--", "-->").or_else(|| skip("<![CDATA[", "]]>")).or_else(|| skip("<?", "?>")) {
            i = e;
            continue;
        }
        if rest.starts_with("<!") {
            i += rest.find('>')? + 1;
            continue;
        }
        // 태그 끝(따옴표 안 `>`는 넘김).
        let mut j = i + 1;
        let mut q: Option<u8> = None;
        while j < b.len() {
            match (q, b[j]) {
                (None, b'"' | b'\'') => q = Some(b[j]),
                (Some(c), d) if c == d => q = None,
                (None, b'>') => break,
                _ => {}
            }
            j += 1;
        }
        if j >= b.len() {
            return None;
        }
        let inner = &x[i + 1..j];
        i = j + 1;
        if let Some(n) = inner.strip_prefix('/') {
            out.push(Tok::End(local(n.trim()).to_string()));
            continue;
        }
        let empty = inner.ends_with('/');
        let inner = inner.strip_suffix('/').unwrap_or(inner);
        let ne = inner.find(|c: char| c.is_ascii_whitespace()).unwrap_or(inner.len());
        let name = local(&inner[..ne]).to_string();
        let mut attrs = Vec::new();
        let s = &inner[ne..];
        let a = s.as_bytes();
        let mut k = 0usize;
        while k < a.len() {
            while k < a.len() && a[k].is_ascii_whitespace() {
                k += 1;
            }
            let ns = k;
            while k < a.len() && a[k] != b'=' && !a[k].is_ascii_whitespace() {
                k += 1;
            }
            if ns == k {
                break;
            }
            let an = s[ns..k].to_string();
            while k < a.len() && (a[k].is_ascii_whitespace() || a[k] == b'=') {
                k += 1;
            }
            if k >= a.len() || (a[k] != b'"' && a[k] != b'\'') {
                attrs.push((an, String::new()));
                continue;
            }
            let qc = a[k];
            let vs = k + 1;
            let ve = vs + s[vs..].find(qc as char)?;
            attrs.push((an, s[vs..ve].to_string()));
            k = ve + 1;
        }
        let attrs = attrs
            .into_iter()
            .filter(|(n, _)| n != "xmlns" && !n.starts_with("xmlns:"))
            .map(|(n, v)| (local(&n).to_string(), v))
            .collect();
        out.push(Tok::Start(name, attrs, empty));
    }
    Some(out)
}

/// 단위 하나를 견줄 꼴로: (요소 (이름, 속성들) 열, 글 조각들, 줄 배치 낱말들, 이름 집합).
struct Unit {
    elems: Vec<(String, Vec<(String, String)>)>,
    text: Vec<String>,
    seg: Vec<Tok>,
    names: BTreeSet<String>,
}

fn unit(x: &str) -> Option<Unit> {
    let mut u = Unit { elems: Vec::new(), text: Vec::new(), seg: Vec::new(), names: BTreeSet::new() };
    let mut in_seg = 0usize;
    for t in tokens(x)? {
        let is_seg = matches!(&t, Tok::Start(n, _, _) | Tok::End(n) if n == "linesegarray");
        if in_seg > 0 || is_seg {
            if let Tok::Start(_, _, empty) = &t {
                if is_seg && !empty {
                    in_seg += 1;
                }
            }
            if let (Tok::End(_), true) = (&t, is_seg) {
                in_seg = in_seg.saturating_sub(1);
            }
            if !matches!(t, Tok::Text(_)) {
                u.seg.push(t);
            }
            continue;
        }
        match t {
            Tok::Start(n, a, _) => {
                u.names.insert(n.clone());
                u.elems.push((n, a));
            }
            Tok::End(_) => {}
            Tok::Text(s) => {
                let s = s.trim();
                if !s.is_empty() {
                    u.text.push(s.to_string());
                }
            }
        }
    }
    Some(u)
}

fn unescape(s: &str) -> String {
    let mut out = String::new();
    let mut rest = s;
    while let Some(a) = rest.find('&') {
        out.push_str(&rest[..a]);
        rest = &rest[a..];
        let Some(e) = rest.find(';') else { break };
        let ent = &rest[1..e];
        let c = match ent {
            "amp" => Some('&'),
            "lt" => Some('<'),
            "gt" => Some('>'),
            "quot" => Some('"'),
            "apos" => Some('\''),
            _ => ent
                .strip_prefix("#x")
                .and_then(|h| u32::from_str_radix(h, 16).ok())
                .or_else(|| ent.strip_prefix('#').and_then(|d| d.parse().ok()))
                .and_then(char::from_u32),
        };
        match c {
            Some(c) => {
                out.push(c);
                rest = &rest[e + 1..];
            }
            None => {
                out.push('&');
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

fn kind(u: &Unit) -> usize {
    if u.names.contains("tbl") {
        0
    } else if OBJECTS.iter().any(|o| u.names.contains(*o)) {
        1
    } else {
        2
    }
}

fn sorted_attrs(el: &str, a: &[(String, String)]) -> Vec<(String, String)> {
    let mut v: Vec<(String, String)> = a.iter().filter(|(n, _)| !(el == "p" && n == "id")).cloned().collect();
    v.sort();
    v
}

/// 같은 값이거나, 둘 다 수로 읽혀 상대 1e-4 안에서 같음(`0`과 `0.0`, 소수 자리 수만 다른 것).
fn near(v: &str, w: &str) -> bool {
    if v == w {
        return true;
    }
    match (v.trim().parse::<f64>(), w.trim().parse::<f64>()) {
        (Ok(x), Ok(y)) => (x - y).abs() <= 1e-4 * x.abs().max(y.abs()).max(1.0),
        _ => false,
    }
}

fn show(v: &str) -> bool {
    v.len() <= 24 && v.chars().all(|c| c.is_ascii_alphanumeric() || ".-_#,% ".contains(c))
}

// ---- 집계 ----

/// 차이 항목: 단위 수, 문서 순번들, 값 본보기.
#[derive(Default)]
struct Diff {
    units: usize,
    docs: BTreeSet<usize>,
    samples: Vec<(String, String)>,
}

/// (O 값, R0' 값).
type Pair = (String, String);
type Attrs = Vec<(String, String)>;

#[derive(Default)]
struct DocStat {
    compared: usize,
    mismatched_sections: usize,
    /// 갈래 × 층 → 같은 단위 수, 갈래 → 단위 수.
    same: [[usize; NL]; 3],
    count: [usize; 3],
    entity_only: usize,
    all_same: bool,
    text_units_same: bool,
    table_differs: bool,
    /// (가)(나)(다)(라)(마): 열쇠 → 이 문서에서 그런 단위 수, (마) 본보기.
    diffs: [BTreeMap<String, (usize, Vec<Pair>)>; ND],
}

fn measure(o: &[u8], r0: &[u8], st: &mut DocStat) -> Result<(), &'static str> {
    let read = |b: &[u8]| -> Result<Vec<String>, &'static str> {
        let paths = section_paths(b).map_err(|_| "구역 목록")?;
        let mut z = zip::ZipArchive::new(Cursor::new(b)).map_err(|_| "zip")?;
        let mut v = Vec::new();
        for p in paths {
            let mut s = String::new();
            z.by_name(p.trim_start_matches("./")).map_err(|_| "구역 항목")?.read_to_string(&mut s).map_err(|_| "UTF-8")?;
            v.push(s);
        }
        Ok(v)
    };
    let (os, rs) = (read(o)?, read(r0)?);
    st.all_same = true;
    st.text_units_same = true;
    for (k, rx) in rs.iter().enumerate() {
        let Some(ox) = os.get(k) else {
            st.mismatched_sections += 1;
            continue;
        };
        let (Ok(op), Ok(rp)) = (section_prefix(ox), section_prefix(rx)) else {
            st.mismatched_sections += 1;
            continue;
        };
        let (Ok(uo), Ok(ur)) = (top_units(ox, &op), top_units(rx, &rp)) else {
            st.mismatched_sections += 1;
            continue;
        };
        if uo.len() != ur.len() {
            st.mismatched_sections += 1;
            continue;
        }
        for (a, b) in uo.iter().zip(&ur) {
            let (Some(ua), Some(ub)) = (unit(&ox[a.clone()]), unit(&rx[b.clone()])) else {
                return Err("단위 낱말");
            };
            compare(&ua, &ub, st);
        }
    }
    if os.len() != rs.len() {
        st.mismatched_sections += os.len().abs_diff(rs.len());
    }
    Ok(())
}

fn compare(a: &Unit, b: &Unit, st: &mut DocStat) {
    st.compared += 1;
    let g = kind(a);
    st.count[g] += 1;
    let l1 = a.elems.iter().map(|e| &e.0).eq(b.elems.iter().map(|e| &e.0));
    let l2 = l1
        && a.elems.iter().zip(&b.elems).all(|(x, y)| {
            let n = |v: &[(String, String)]| v.iter().map(|p| p.0.clone()).collect::<BTreeSet<_>>();
            n(&x.1) == n(&y.1)
        });
    let l3 = l2 && a.elems.iter().zip(&b.elems).all(|(x, y)| sorted_attrs(&x.0, &x.1) == sorted_attrs(&y.0, &y.1));
    let l4 = a.text == b.text;
    if !l4 && a.text.iter().map(|s| unescape(s)).eq(b.text.iter().map(|s| unescape(s))) {
        st.entity_only += 1;
    }
    let seg = a.seg == b.seg;
    let all = l3 && l4;
    // 정규화: 글 조각 요소 `t`(rhwp가 나누거나 합침)를 빼고, 글은 이어서, 수는 근사로 견준다.
    let ea: Vec<&(String, Attrs)> = a.elems.iter().filter(|e| e.0 != "t").collect();
    let eb: Vec<&(String, Attrs)> = b.elems.iter().filter(|e| e.0 != "t").collect();
    let n1 = ea.iter().map(|e| &e.0).eq(eb.iter().map(|e| &e.0));
    let n2 = n1
        && ea.iter().zip(&eb).all(|(x, y)| {
            let n = |v: &[(String, String)]| v.iter().map(|p| p.0.clone()).collect::<BTreeSet<_>>();
            n(&x.1) == n(&y.1)
        });
    let n3 = n2
        && ea.iter().zip(&eb).all(|(x, y)| {
            let (sx, sy) = (sorted_attrs(&x.0, &x.1), sorted_attrs(&y.0, &y.1));
            sx.iter().zip(&sy).all(|(p, q)| p.0 == q.0 && near(&p.1, &q.1))
        });
    let n4 = unescape(&a.text.concat()) == unescape(&b.text.concat());
    let nall = n3 && n4;
    for (i, ok) in [l1, l2, l3, l4, seg, all, n1, n2, n3, n4, nall].into_iter().enumerate() {
        if ok {
            st.same[g][i] += 1;
        }
    }
    if !all {
        st.all_same = false;
        if g == 0 {
            st.table_differs = true;
        }
        if g == 2 {
            st.text_units_same = false;
        }
    }

    // 차이 모으기(이 단위에서 한 번씩).
    let mut keys: [BTreeSet<String>; ND] = Default::default();
    let mut samples: BTreeMap<String, Vec<(String, String)>> = BTreeMap::new();
    fn ms(u: &Unit) -> BTreeMap<&str, usize> {
        let mut m: BTreeMap<&str, usize> = BTreeMap::new();
        for e in &u.elems {
            *m.entry(e.0.as_str()).or_default() += 1;
        }
        m
    }
    let (ma, mb) = (ms(a), ms(b));
    for (n, c) in &ma {
        if mb.get(n).copied().unwrap_or(0) < *c {
            keys[0].insert(n.to_string());
        }
    }
    for (n, c) in &mb {
        if ma.get(n).copied().unwrap_or(0) < *c {
            keys[1].insert(n.to_string());
        }
    }
    // 같은 이름 요소끼리 차례로 짝짓는다.
    let mut by_name: BTreeMap<&str, (Vec<&Attrs>, Vec<&Attrs>)> = BTreeMap::new();
    for e in &a.elems {
        by_name.entry(e.0.as_str()).or_default().0.push(&e.1);
    }
    for e in &b.elems {
        by_name.entry(e.0.as_str()).or_default().1.push(&e.1);
    }
    for (el, (xs, ys)) in &by_name {
        for (x, y) in xs.iter().zip(ys) {
            let mx: BTreeMap<&str, &str> = x.iter().map(|(n, v)| (n.as_str(), v.as_str())).collect();
            let my: BTreeMap<&str, &str> = y.iter().map(|(n, v)| (n.as_str(), v.as_str())).collect();
            for (n, v) in &mx {
                match my.get(n) {
                    None => {
                        keys[2].insert(format!("{el}@{n}"));
                    }
                    Some(w) if w != v && !(*el == "p" && *n == "id") => {
                        let k = format!("{el}@{n}");
                        keys[if near(v, w) { 5 } else { 4 }].insert(k.clone());
                        let s = samples.entry(k).or_default();
                        if s.len() < 3 {
                            s.push(if show(v) && show(w) {
                                (v.to_string(), w.to_string())
                            } else {
                                ("(값 숨김)".into(), "(값 숨김)".into())
                            });
                        }
                    }
                    _ => {}
                }
            }
            for n in my.keys() {
                if !mx.contains_key(n) {
                    keys[3].insert(format!("{el}@{n}"));
                }
            }
        }
    }
    // 글만 든 단위의 차이는 `글만│` 붙인 열쇠로 한 번 더 센다(갈래별로 보려고).
    for (i, ks) in keys.iter().enumerate() {
        let tagged: Vec<String> = if g == 2 { ks.iter().map(|k| format!("글만│{k}")).collect() } else { Vec::new() };
        for k in ks.iter().chain(&tagged) {
            let base = k.strip_prefix("글만│").unwrap_or(k);
            let e = st.diffs[i].entry(k.clone()).or_default();
            e.0 += 1;
            if i >= 4 {
                for s in samples.get(base).into_iter().flatten() {
                    if e.1.len() < 3 && !e.1.contains(s) {
                        e.1.push(s.clone());
                    }
                }
            }
        }
    }
}

enum Outcome {
    Done(Box<DocStat>),
    OpenFailed,
    Measure(&'static str),
}

fn run_doc(bytes: Vec<u8>) -> Outcome {
    let Ok(e) = DocEngine::open(&bytes) else { return Outcome::OpenFailed };
    let r0 = match e.core_for_test().export_hwpx_native() {
        Ok(r) => r,
        Err(_) => return Outcome::Measure("R0' 내보내기"),
    };
    drop(e);
    let mut st = DocStat::default();
    match measure(&bytes, &r0, &mut st) {
        Ok(()) => Outcome::Done(Box::new(st)),
        Err(w) => Outcome::Measure(w),
    }
}

fn pct(a: usize, b: usize) -> String {
    if b == 0 {
        "-".into()
    } else {
        format!("{:.1}%", a as f64 * 100.0 / b as f64)
    }
}

#[test]
#[ignore = "HWPX 충실도 측정: --ignored로 돌린다(표본은 BITGEUL_CORPUS_DIR)"]
fn hwpx_unit_fidelity() {
    let Some(dir) = std::env::var_os("BITGEUL_CORPUS_DIR") else {
        eprintln!("BITGEUL_CORPUS_DIR 없음: 건너뜀");
        return;
    };
    let mut files = Vec::new();
    collect(Path::new(&dir), "hwpx", &mut files);
    files.sort();
    let total = files.len();
    let skip = env_usize("BITGEUL_CORPUS_SKIP").unwrap_or(0).min(total);
    let sh = shard();
    let files: Vec<(usize, PathBuf)> = files
        .into_iter()
        .enumerate()
        .skip(skip)
        .take(env_usize("BITGEUL_CORPUS_LIMIT").unwrap_or(usize::MAX))
        .filter(|(i, _)| sh.is_none_or(|(k, n)| i % n == k))
        .collect();
    eprintln!("hwpx {total}개 중 {}개를 잰다(나눔 {sh:?})", files.len());
    let doc_secs = env_usize("BITGEUL_CORPUS_DOC_SECS").unwrap_or(300) as u64;

    let mut c: BTreeMap<String, usize> = BTreeMap::new();
    let add = |c: &mut BTreeMap<String, usize>, k: &str, n: usize| *c.entry(k.to_string()).or_default() += n;
    let mut same = [[0usize; NL]; 3];
    let mut count = [0usize; 3];
    let mut diffs: [BTreeMap<String, Diff>; ND] = Default::default();
    for (i, p) in files {
        add(&mut c, "문서", 1);
        let Ok(bytes) = std::fs::read(&p) else {
            add(&mut c, "읽기 실패", 1);
            continue;
        };
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let r = std::panic::catch_unwind(move || run_doc(bytes));
            let _ = tx.send(r);
        });
        let st = match rx.recv_timeout(Duration::from_secs(doc_secs)) {
            Err(_) => {
                add(&mut c, "시간 초과", 1);
                eprintln!("#{i}: 시간 초과");
                continue;
            }
            Ok(Err(_)) => {
                add(&mut c, "패닉", 1);
                eprintln!("#{i}: 패닉");
                continue;
            }
            Ok(Ok(Outcome::OpenFailed)) => {
                add(&mut c, "열기 실패", 1);
                continue;
            }
            Ok(Ok(Outcome::Measure(w))) => {
                add(&mut c, &format!("잴 수 없음({w})"), 1);
                continue;
            }
            Ok(Ok(Outcome::Done(st))) => st,
        };
        add(&mut c, "잰 문서", 1);
        add(&mut c, "견준 단위", st.compared);
        add(&mut c, "단위 수가 달라 못 견준 구역", st.mismatched_sections);
        add(&mut c, "단위 수가 달라 못 견준 구역이 있는 문서", (st.mismatched_sections > 0) as usize);
        add(&mut c, "엔티티만 달라 4층이 갈린 단위", st.entity_only);
        if st.compared > 0 {
            add(&mut c, "문서: 모든 단위 1~4층 같음", st.all_same as usize);
            add(&mut c, "문서: 글만 든 단위는 모두 같음", st.text_units_same as usize);
            add(&mut c, "문서: 표 단위가 하나라도 다름", st.table_differs as usize);
        }
        for g in 0..3 {
            count[g] += st.count[g];
            for (x, y) in same[g].iter_mut().zip(st.same[g]) {
                *x += y;
            }
        }
        for (k, m) in st.diffs.iter().enumerate() {
            for (key, (n, s)) in m {
                let d = diffs[k].entry(key.clone()).or_default();
                d.units += n;
                d.docs.insert(i);
                for x in s {
                    if d.samples.len() < 3 && !d.samples.contains(x) {
                        d.samples.push(x.clone());
                    }
                }
            }
        }
        eprintln!("#{i}: 단위 {} 모두같음 {} 못견준구역 {}", st.compared, st.all_same, st.mismatched_sections);
    }

    eprintln!("==== HWPX 단위 충실도 ====");
    for (k, v) in &c {
        eprintln!("{k}: {v}");
    }
    for g in 0..3 {
        let row: Vec<String> = (0..NL).map(|l| format!("{} {} ({})", LAYERS[l], same[g][l], pct(same[g][l], count[g]))).collect();
        eprintln!("{} 단위 {}: {}", KINDS[g], count[g], row.join(", "));
    }
    const TITLES: [&str; ND] = [
        "(가) O에만 있는 요소",
        "(나) R0'에만 있는 요소",
        "(다) O에만 있는 요소@속성",
        "(라) R0'에만 있는 요소@속성",
        "(마) 값이 다른 요소@속성(수로 읽어 근사 같은 것은 뺌)",
        "(바) 표기만 다른 요소@속성(수로 읽으면 근사 같음)",
    ];
    for (k, m) in diffs.iter().enumerate() {
        eprintln!("{}", TITLES[k]);
        let mut v: Vec<(&String, &Diff)> = m.iter().collect();
        v.sort_by(|a, b| b.1.units.cmp(&a.1.units).then(a.0.cmp(b.0)));
        for (key, d) in v.iter().take(25) {
            eprintln!("  {key}: 단위 {}, 문서 {} {:?}", d.units, d.docs.len(), d.samples);
        }
    }

    // 조각끼리 합칠 집계(탭 구분).
    if let Some(path) = std::env::var_os("BITGEUL_FIDELITY_OUT") {
        let mut s = String::new();
        for (k, v) in &c {
            s.push_str(&format!("C\t{k}\t{v}\n"));
        }
        for g in 0..3 {
            s.push_str(&format!("N\t{}\t{}\n", KINDS[g], count[g]));
            for (l, n) in LAYERS.iter().zip(same[g]) {
                s.push_str(&format!("S\t{}\t{l}\t{n}\n", KINDS[g]));
            }
        }
        for (k, m) in diffs.iter().enumerate() {
            for (key, d) in m {
                let docs: Vec<String> = d.docs.iter().map(|x| x.to_string()).collect();
                let smp: Vec<String> = d.samples.iter().map(|(a, b)| format!("{a}→{b}")).collect();
                s.push_str(&format!("D\t{k}\t{key}\t{}\t{}\t{}\n", d.units, docs.join(","), smp.join(" | ")));
            }
        }
        std::fs::write(path, s).expect("집계 쓰기");
    }
}

#[test]
fn tokens_and_units() {
    let x = r#"<hp:p id="5" a="1"><hp:run charPrIDRef="0"><hp:t>가 &amp; 나</hp:t></hp:run><!-- c --><hp:linesegarray><hp:lineseg x="1"/></hp:linesegarray></hp:p>"#;
    let u = unit(x).unwrap();
    assert_eq!(u.elems.iter().map(|e| e.0.as_str()).collect::<Vec<_>>(), ["p", "run", "t"]);
    assert_eq!(u.text, ["가 &amp; 나"]);
    assert_eq!(u.seg.len(), 3);
    let y = x.replace("hp:", "ns1:").replace("id=\"5\"", "id=\"9\"");
    let v = unit(&y).unwrap();
    let mut st = DocStat::default();
    compare(&u, &v, &mut st);
    assert_eq!(st.same[2], [1; NL], "접두어·문단 id만 다르면 모두 같다");
    let z = x.replace(" a=\"1\"", " a=\"2\" b=\"3\"").replace("&amp;", "&#38;");
    let w = unit(&z).unwrap();
    let mut st = DocStat::default();
    compare(&u, &w, &mut st);
    assert_eq!(st.same[2], [1, 0, 0, 0, 1, 0, 1, 0, 0, 1, 0]);
    assert_eq!(st.entity_only, 1);
    assert!(st.diffs[3].contains_key("p@b"));
    assert_eq!(st.diffs[4]["p@a"].1, vec![("1".to_string(), "2".to_string())]);
    // 수 표기만 다름, `t` 나뉨.
    let a = unit(r#"<hp:p><hp:sz w="0" h="1.5"/><hp:t>가나</hp:t></hp:p>"#).unwrap();
    let b = unit(r#"<hp:p><hp:sz w="0.0" h="1.50000"/><hp:t>가</hp:t><hp:t>나</hp:t></hp:p>"#).unwrap();
    let mut st = DocStat::default();
    compare(&a, &b, &mut st);
    assert_eq!(st.same[2], [0, 0, 0, 0, 1, 0, 1, 1, 1, 1, 1]);
    assert!(st.diffs[5].contains_key("sz@w") && !st.diffs[4].contains_key("sz@w"));
    assert!(st.diffs[5].contains_key("글만│sz@w"));
    assert_eq!(kind(&unit("<hp:p><hp:tbl/></hp:p>").unwrap()), 0);
    assert_eq!(kind(&unit("<hp:p><hp:pic/></hp:p>").unwrap()), 1);
}

// ---- HWP ----

/// HWP 레코드 태그 이름(HWPTAG_BEGIN = 16).
fn tag_name(t: u16) -> String {
    let n = match t {
        66 => "PARA_HEADER",
        67 => "PARA_TEXT",
        68 => "PARA_CHAR_SHAPE",
        69 => "PARA_LINE_SEG",
        70 => "PARA_RANGE_TAG",
        71 => "CTRL_HEADER",
        72 => "LIST_HEADER",
        73 => "PAGE_DEF",
        74 => "FOOTNOTE_SHAPE",
        75 => "PAGE_BORDER_FILL",
        76 => "SHAPE_COMPONENT",
        77 => "TABLE",
        78 => "SHAPE_COMPONENT_LINE",
        79 => "SHAPE_COMPONENT_RECTANGLE",
        80 => "SHAPE_COMPONENT_ELLIPSE",
        81 => "SHAPE_COMPONENT_ARC",
        82 => "SHAPE_COMPONENT_POLYGON",
        83 => "SHAPE_COMPONENT_CURVE",
        84 => "SHAPE_COMPONENT_OLE",
        85 => "SHAPE_COMPONENT_PICTURE",
        86 => "SHAPE_COMPONENT_CONTAINER",
        87 => "CTRL_DATA",
        88 => "EQEDIT",
        90 => "SHAPE_COMPONENT_TEXTART",
        91 => "FORM_OBJECT",
        92 => "MEMO_SHAPE",
        93 => "MEMO_LIST",
        95 => "CHART_DATA",
        96 => "TRACK_CHANGE",
        97 => "TRACK_CHANGE_AUTHOR",
        98 => "VIDEO_DATA",
        99 => "SHAPE_COMPONENT_UNKNOWN",
        _ => return format!("TAG_{t}"),
    };
    n.to_string()
}

/// 표 0, 다른 개체 1, 글만 2.
fn hwp_kind(recs: &[Rec]) -> usize {
    if recs.iter().any(|r| r.tag == 77) {
        0
    } else if recs.iter().any(|r| matches!(r.tag, 76 | 78..=86 | 88 | 90 | 91 | 95 | 98 | 99)) {
        1
    } else {
        2
    }
}

/// HWP 레코드 몸 견주기에서 뺄 자리: PARA_HEADER의 줄 수(16..18).
fn body_cmp(tag: u16, a: &[u8], b: &[u8]) -> bool {
    if tag == TAG_PARA_HEADER && a.len() >= 18 && a.len() == b.len() {
        a[..16] == b[..16] && a[18..] == b[18..]
    } else {
        a == b
    }
}

/// PARA_HEADER 몸의 칸 이름(문서 5.0 4.2.1).
fn para_header_field(at: usize) -> &'static str {
    match at {
        0..=3 => "글자 수",
        4..=7 => "컨트롤 마스크",
        8..=9 => "문단 모양 id",
        10 => "스타일 id",
        11 => "단 나누기 종류",
        12..=13 => "글자 모양 수",
        14..=15 => "범위 태그 수",
        16..=17 => "줄 수",
        18..=21 => "문단 instance id",
        22..=23 => "변경 추적 병합",
        _ => "그 뒤",
    }
}

#[derive(Default)]
struct HwpDoc {
    compared: usize,
    mismatched_sections: usize,
    count: [usize; 3],
    /// 갈래 × (1)(2)(3).
    class: [[usize; 3]; 3],
    /// 0 O에만 있는 태그, 1 R0'에만 있는 태그, 2 내용 다른 태그, 3 내용 다른 태그(길이 같음),
    /// 4 내용 다른 태그(길이 다름), 5 내용 다른 태그의 첫 다른 자리, 6 PARA_HEADER 칸.
    diffs: [BTreeMap<String, usize>; 7],
}

fn hwp_compare(a: &[u8], b: &[u8], st: &mut HwpDoc) -> Result<(), &'static str> {
    let (ra, rb) = (parse_recs(a).map_err(|_| "레코드")?, parse_recs(b).map_err(|_| "레코드")?);
    st.compared += 1;
    let g = hwp_kind(&ra);
    st.count[g] += 1;
    let c = if a == b {
        0
    } else if unit_hash(a).map_err(|_| "해시")?.masked == unit_hash(b).map_err(|_| "해시")?.masked {
        1
    } else {
        2
    };
    st.class[g][c] += 1;
    if c < 2 {
        return Ok(());
    }
    let mut keys: [BTreeSet<String>; 7] = Default::default();
    let body = |u: &[u8], r: &Rec| u[r.body..r.end].to_vec();
    let fa: Vec<&Rec> = ra.iter().filter(|r| r.tag != TAG_PARA_LINE_SEG).collect();
    let fb: Vec<&Rec> = rb.iter().filter(|r| r.tag != TAG_PARA_LINE_SEG).collect();
    let mut ma: BTreeMap<u16, usize> = BTreeMap::new();
    let mut mb: BTreeMap<u16, usize> = BTreeMap::new();
    for r in &fa {
        *ma.entry(r.tag).or_default() += 1;
    }
    for r in &fb {
        *mb.entry(r.tag).or_default() += 1;
    }
    for (t, n) in &ma {
        if mb.get(t).copied().unwrap_or(0) < *n {
            keys[0].insert(tag_name(*t));
        }
    }
    for (t, n) in &mb {
        if ma.get(t).copied().unwrap_or(0) < *n {
            keys[1].insert(tag_name(*t));
        }
    }
    // 같은 태그끼리 차례로 짝짓는다(차례가 같으면 그대로 짝).
    let mut by_tag: BTreeMap<u16, (Vec<&Rec>, Vec<&Rec>)> = BTreeMap::new();
    for r in &fa {
        by_tag.entry(r.tag).or_default().0.push(r);
    }
    for r in &fb {
        by_tag.entry(r.tag).or_default().1.push(r);
    }
    for (t, (xs, ys)) in &by_tag {
        for (x, y) in xs.iter().zip(ys) {
            let (bx, by) = (body(a, x), body(b, y));
            if body_cmp(*t, &bx, &by) && x.level == y.level {
                continue;
            }
            let name = tag_name(*t);
            keys[2].insert(name.clone());
            keys[if bx.len() == by.len() { 3 } else { 4 }].insert(name.clone());
            let at = bx.iter().zip(&by).enumerate().position(|(i, (p, q))| {
                p != q && !(*t == TAG_PARA_HEADER && (16..18).contains(&i))
            });
            let at_s = at.map_or("길이만".to_string(), |i| i.to_string());
            keys[5].insert(format!("{name} @{at_s}"));
            if *t == TAG_PARA_HEADER {
                for i in 0..bx.len().min(by.len()) {
                    if bx[i] != by[i] && !(16..18).contains(&i) {
                        keys[6].insert(para_header_field(i).to_string());
                    }
                }
                if bx.len() != by.len() {
                    keys[6].insert(format!("길이 {}→{}", bx.len(), by.len()));
                }
            }
        }
    }
    // 글만 든 단위의 차이는 `글만│` 붙인 열쇠로 한 번 더 센다.
    for (i, ks) in keys.iter().enumerate() {
        for k in ks {
            *st.diffs[i].entry(k.clone()).or_default() += 1;
            if g == 2 {
                *st.diffs[i].entry(format!("글만│{k}")).or_default() += 1;
            }
        }
    }
    Ok(())
}

/// 엔진이 R0'를 만드는 방법(`engine/base.rs`) 그대로: DocInfo·구역 raw 스트림을 떼고 `export_hwp_native`.
fn hwp_r0(o: &[u8]) -> Result<Vec<u8>, &'static str> {
    let mut core = rhwp::DocumentCore::from_bytes(o).map_err(|_| "rhwp 열기")?;
    let doc = core.document_mut();
    doc.doc_info.raw_stream = None;
    for s in doc.sections.iter_mut() {
        s.raw_stream = None;
    }
    core.export_hwp_native().map_err(|_| "R0' 내보내기")
}

enum HwpOutcome {
    Done(Box<HwpDoc>),
    Skip(&'static str),
}

fn hwp_doc(o: Vec<u8>) -> HwpOutcome {
    let e = match DocEngine::open(&o) {
        Ok(e) => e,
        Err(_) => return HwpOutcome::Skip("열기 실패(배포용 포함)"),
    };
    let editable = e.editability().editable;
    drop(e);
    if !editable {
        return HwpOutcome::Skip("고칠 수 없음(옛 형식·열 때 거름 등)");
    }
    let r0 = match hwp_r0(&o) {
        Ok(r) => r,
        Err(w) => return HwpOutcome::Skip(w),
    };
    let run = || -> Result<HwpDoc, &'static str> {
        let (so, sr) = (cfb_streams(&o).map_err(|_| "cfb")?, cfb_streams(&r0).map_err(|_| "cfb")?);
        let (co, cr) = (compressed(&so).map_err(|_| "머리")?, compressed(&sr).map_err(|_| "머리")?);
        let (no, nr) = (section_names(&so).map_err(|_| "구역")?, section_names(&sr).map_err(|_| "구역")?);
        let mut st = HwpDoc { mismatched_sections: no.len().abs_diff(nr.len()), ..HwpDoc::default() };
        for name in no.iter().filter(|n| nr.contains(n)) {
            let (bo, br) = (plain(&so, name, co).map_err(|_| "풀기")?, plain(&sr, name, cr).map_err(|_| "풀기")?);
            let (uo, ur) = (unit_slices(&bo).map_err(|_| "단위")?, unit_slices(&br).map_err(|_| "단위")?);
            if uo.len() != ur.len() {
                st.mismatched_sections += 1;
                continue;
            }
            for (a, b) in uo.iter().zip(&ur) {
                hwp_compare(a, b, &mut st)?;
            }
        }
        Ok(st)
    };
    match run() {
        Ok(st) => HwpOutcome::Done(Box::new(st)),
        Err(w) => HwpOutcome::Skip(w),
    }
}

#[test]
#[ignore = "HWP 충실도 측정: --ignored로 돌린다(표본은 BITGEUL_CORPUS_DIR)"]
fn hwp_unit_fidelity() {
    let Some(dir) = std::env::var_os("BITGEUL_CORPUS_DIR") else {
        eprintln!("BITGEUL_CORPUS_DIR 없음: 건너뜀");
        return;
    };
    let mut files = Vec::new();
    collect(Path::new(&dir), "hwp", &mut files);
    files.sort();
    let total = files.len();
    let skip = env_usize("BITGEUL_CORPUS_SKIP").unwrap_or(0).min(total);
    let sh = shard();
    let files: Vec<(usize, PathBuf)> = files
        .into_iter()
        .enumerate()
        .skip(skip)
        .take(env_usize("BITGEUL_CORPUS_LIMIT").unwrap_or(usize::MAX))
        .filter(|(i, _)| sh.is_none_or(|(k, n)| i % n == k))
        .collect();
    eprintln!("hwp {total}개 중 {}개를 잰다(나눔 {sh:?})", files.len());
    let doc_secs = env_usize("BITGEUL_CORPUS_DOC_SECS").unwrap_or(300) as u64;

    let mut c: BTreeMap<String, usize> = BTreeMap::new();
    let add = |c: &mut BTreeMap<String, usize>, k: &str, n: usize| *c.entry(k.to_string()).or_default() += n;
    let mut count = [0usize; 3];
    let mut class = [[0usize; 3]; 3];
    // 열쇠 → (단위 수, 문서 수).
    let mut diffs: [BTreeMap<String, (usize, usize)>; 7] = Default::default();
    for (i, p) in files {
        add(&mut c, "문서", 1);
        let Ok(bytes) = std::fs::read(&p) else {
            add(&mut c, "읽기 실패", 1);
            continue;
        };
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let r = std::panic::catch_unwind(move || hwp_doc(bytes));
            let _ = tx.send(r);
        });
        let st = match rx.recv_timeout(Duration::from_secs(doc_secs)) {
            Err(_) => {
                add(&mut c, "시간 초과", 1);
                eprintln!("#{i}: 시간 초과");
                continue;
            }
            Ok(Err(_)) => {
                add(&mut c, "패닉", 1);
                eprintln!("#{i}: 패닉");
                continue;
            }
            Ok(Ok(HwpOutcome::Skip(w))) => {
                add(&mut c, &format!("건너뜀({w})"), 1);
                continue;
            }
            Ok(Ok(HwpOutcome::Done(st))) => st,
        };
        add(&mut c, "잰 문서", 1);
        add(&mut c, "견준 단위", st.compared);
        add(&mut c, "단위 수가 달라 못 견준 구역", st.mismatched_sections);
        add(&mut c, "단위 수가 달라 못 견준 구역이 있는 문서", (st.mismatched_sections > 0) as usize);
        let bad: usize = st.class.iter().map(|r| r[2]).sum();
        if st.compared > 0 {
            add(&mut c, "문서: 모든 단위가 (1)이나 (2)", (bad == 0) as usize);
            add(&mut c, "문서: 모든 단위가 (1)", (st.class.iter().map(|r| r[0]).sum::<usize>() == st.compared) as usize);
            add(&mut c, "문서: 글만 든 단위는 모두 (1)이나 (2)", (st.class[2][2] == 0) as usize);
            add(&mut c, "문서: 표 단위가 하나라도 (3)", (st.class[0][2] > 0) as usize);
        }
        for g in 0..3 {
            count[g] += st.count[g];
            for (x, y) in class[g].iter_mut().zip(st.class[g]) {
                *x += y;
            }
        }
        for (k, m) in st.diffs.iter().enumerate() {
            for (key, n) in m {
                let d = diffs[k].entry(key.clone()).or_default();
                d.0 += n;
                d.1 += 1;
            }
        }
        eprintln!("#{i}: 단위 {} (3) {bad} 못견준구역 {}", st.compared, st.mismatched_sections);
    }

    eprintln!("==== HWP 단위 충실도 ====");
    for (k, v) in &c {
        eprintln!("{k}: {v}");
    }
    for g in 0..3 {
        eprintln!(
            "{} 단위 {}: (1) {} ({}), (2) {} ({}), (3) {} ({})",
            KINDS[g],
            count[g],
            class[g][0],
            pct(class[g][0], count[g]),
            class[g][1],
            pct(class[g][1], count[g]),
            class[g][2],
            pct(class[g][2], count[g])
        );
    }
    const TITLES: [&str; 7] = [
        "O에만 있는 레코드 태그",
        "R0'에만 있는 레코드 태그",
        "내용이 다른 레코드 태그",
        "내용이 다른 레코드(길이 같음)",
        "내용이 다른 레코드(길이 다름)",
        "내용이 다른 레코드의 첫 다른 바이트 자리",
        "PARA_HEADER에서 다른 칸",
    ];
    for (k, m) in diffs.iter().enumerate() {
        eprintln!("{}", TITLES[k]);
        let mut v: Vec<(&String, &(usize, usize))> = m.iter().collect();
        v.sort_by(|a, b| b.1 .0.cmp(&a.1 .0).then(a.0.cmp(b.0)));
        for (key, (u, d)) in v.iter().take(25) {
            eprintln!("  {key}: 단위 {u}, 문서 {d}");
        }
    }
    if let Some(path) = std::env::var_os("BITGEUL_FIDELITY_OUT") {
        let mut s = String::new();
        for (k, v) in &c {
            s.push_str(&format!("C\t{k}\t{v}\n"));
        }
        for g in 0..3 {
            s.push_str(&format!("N\t{}\t{}\n", KINDS[g], count[g]));
            for (l, n) in ["(1)", "(2)", "(3)"].iter().zip(class[g]) {
                s.push_str(&format!("S\t{}\t{l}\t{n}\n", KINDS[g]));
            }
        }
        for (k, m) in diffs.iter().enumerate() {
            for (key, (u, d)) in m {
                s.push_str(&format!("D\t{k}\t{key}\t{u}\t{d}\n"));
            }
        }
        std::fs::write(path, s).expect("집계 쓰기");
    }
}

#[test]
fn hwp_compare_classes() {
    use bitgeul_core::testkit::hwp_fixture;
    let o = hwp_fixture(2);
    let r0 = hwp_r0(&o).unwrap();
    let so = cfb_streams(&r0).unwrap();
    let b = plain(&so, "/BodyText/Section0", compressed(&so).unwrap()).unwrap();
    let us = unit_slices(&b).unwrap();
    let mut st = HwpDoc::default();
    hwp_compare(us[1], us[1], &mut st).unwrap();
    assert_eq!(st.class[2], [1, 0, 0]);
    // 줄 수만 바꾸면 (2), 문단 모양 id를 바꾸면 (3)이고 PARA_HEADER 칸으로 잡힌다.
    let r = parse_recs(us[1]).unwrap();
    let h = r.iter().find(|r| r.tag == TAG_PARA_HEADER).unwrap();
    let mut x = us[1].to_vec();
    x[h.body + 16] ^= 1;
    hwp_compare(us[1], &x, &mut st).unwrap();
    assert_eq!(st.class[2], [1, 1, 0]);
    let mut y = us[1].to_vec();
    y[h.body + 8] ^= 1;
    hwp_compare(us[1], &y, &mut st).unwrap();
    assert_eq!(st.class[2], [1, 1, 1]);
    assert_eq!(st.diffs[6].get("문단 모양 id"), Some(&1));
    assert_eq!(st.diffs[5].get("PARA_HEADER @8"), Some(&1));
}
