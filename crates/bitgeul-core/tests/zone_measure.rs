//! 두 번째 바퀴 N5 ①: 머리말·꼬리말·각주 글 자리를 열기 전에 재어 볼 것(docs/dev/M5-글자리-넓히기.md 8절).
//! 통과·실패를 가르지 않고 숫자만 낸다. 표본이 없으면 testkit 문서만 잰다.
//!
//! `BITGEUL_CORPUS_DIR=<폴더> cargo test --release -p bitgeul-core --all-features --test zone_measure -- --ignored --nocapture`
//!
//! - `zone_ratios`: 머리말·꼬리말이 있는 문서, 한 구역에 같은 것이 둘 이상인 문서, 안쪽만 열린 첫 문단에서 머리말이 원본과 같은
//!   비율, 첫 문단이 아닌 곳에 놓인 머리말을 rhwp가 어느 쪽부터 그리는지, 쪽 수가 많은 문서의 순번.
//! - `paras_undo`: 컨트롤의 문단 목록만 떠 두었다가 바꿔 끼우는 되돌리기 뒤의 바이트와 화면.
//! - `zone_formats`: `zone_edits`와 같되 글자를 넣는 대신 머리말·꼬리말마다 글이 있는 첫 문단을 굵게 하고, 따로 크고 가운데로
//!   한다(N5 ⑤).
//! - `zone_typed`: `zone_edits`와 같되 넣은 글자를 같은 묶음에서 굵고 크게 한다(N5 ⑤).
//! - `zone_edits`: 제품의 명령으로 머리말·꼬리말마다 글자 하나를 넣고 저장한 것과 화면, 되돌린 저장본과 받은 파일(N5 ②).
//! - `margin_cells`·`margin_cell_long`·`margin_cell_formats`: 머리말·꼬리말에 바로 놓인 표마다 글이 있는 첫 칸에 글자 하나를, 따로 줄이
//!   느는 긴 글과 새 문단 둘을 넣고, 따로 글을 크고 굵고 오른쪽으로 한다. `zone_edits`와 같은 것을 본다(14절).
//! - `cell_notes`·`cell_note_long`·`cell_note_formats`: 표 칸에 달린 각주마다(문서마다 앞 여덟) 글자 하나를, 따로 긴 글과 새 문단을 넣고,
//!   따로 크고 붉고 가운데로 한다. 누르면 그 각주로 가는지도 본다. `cell_note_makes`는 그 칸에 각주를 넣고 지운다(15절).
//! - `note_edits`: 문서마다 첫 각주에 글자 하나를, 따로 긴 글을 넣고 `zone_edits`와 같은 것을 본다. 고치기 전에 그 각주를 누르면 그
//!   자리로 가는지, 글자 하나를 넣은 뒤 그 쪽 각주들의 번호와 글이 제 모양으로 남는지도 본다(N6 ①).
//! - `note_formats`: 문서마다 첫 각주의 첫 문단을 굵게 하고, 따로 크고 붉고 가운데로 하고, 따로 글자 하나를 넣어 굵고 크게 한다(N6 ③).
//!   `zone_edits`와 같은 것을 보고, 번호가 제 모양으로 남는지도 본다.
//! - `note_makes`: 제품의 명령으로 첫 각주 바로 앞에 각주를 넣어 글자 하나를 치고, 따로 첫 각주를 지운다. 각주가 없는 문서는 다섯에
//!   하나꼴로(바이트 수로 고른다) 넣을 수 있는 첫 본문 문단에 넣는다. 저장본과 화면, 되돌린 저장본과 받은 파일, 고치기 앞뒤의 개체 수,
//!   번호의 차례를 본다(N6 ②).
//! - `note_shapes`: 문서를 그대로, 그리고 본문에 글자 하나를 넣고 저장해 거절된 까닭을 센다. 머리말·꼬리말·각주·미주 안의 모양은
//!   검증의 맨 끝에 보므로 그 까닭(`NoteRefs`·`NoteFormat`)으로 거절된 것이 그 견주기 때문에 새로 거절된 것이다(N5 ⑤). 견주는 데 든
//!   시간도 잰다.
//! - `make_elsewhere`: 구역 첫 쪽의 첫 문단이 아닌 문단에 새 머리말을 놓으면 첫 쪽부터 보이는지, 저장하고 다시 열어도 같은지.
//! - `zone_makes`: 제품의 명령으로 머리말·꼬리말이 없는 문서에 만들고 글자 하나를 넣어 저장한 것과 화면, 되돌린 저장본과 받은
//!   파일. 있는 문서에서는 지우기·홀짝·첫 쪽 감추기·쪽 번호를 같은 식으로 본다(N5 ④). `BITGEUL_ZONE_AFTER_BODY=1`이면 본문에 글자
//!   하나를 먼저 넣은 문서에서 본다. `BITGEUL_ZONE_TIMES=1`이면 견주지 않고 문서를 연 시간과 명령에 든 시간(ms)만 한 줄씩
//!   찍는다.
//! - `body_edits`: 본문 첫 문단에 글자 하나(또는 긴 글)를 넣은 화면과 저장본을 막 연 화면, 고친 문단 밖에서 움직인 글자, 겹친 글자.
//!   지금 제품의 길과, 고치기 직전에 구역의 봉인을 떼는 길을 나란히 본다.
//! - `box_ratios`: 본문에 붙은 글상자가 든 단위가 얼마나 열리는지, 글을 넣은 뒤 도형의 나머지 바이트가 그대로인지.
//! - `box_edits`: 제품의 명령으로 글상자(묶음 안의 것, 그 안 표의 칸은 따로. 문서마다 열두 자리까지) 첫 문단에 글자 하나를, 따로 긴 글과 Enter를, 따로 크고 굵은
//!   글자와 가운데 정렬을 넣고 `zone_edits`와 같은 것을 본다. 고치기 전에 커서 네모가 있는지, 그 네모를 누르면 그 자리로 가는지도 본다.
//!   `BITGEUL_BOX_ONLY=0/1`이면 종류(홑, 묶음, 칸)와 고침(글자, 긴 글, 모양) 가운데 그 하나만 한다.
//! - `replace_all`: 문서마다 흔한 글자 하나를 골라 찾아 고칠 수 있는 곳을 한 묶음으로 바꾼다. 묶음이 통째로 거절되는지, 바뀐 자리 말고
//!   글과 컨트롤·필드·형광펜 자리가 그대로인지, 저장본과 화면, 되돌린 저장본과 받은 파일, 되돌린 뒤 글자 하나를 더 친 저장본과 처음부터 친
//!   것, 고치기 앞뒤의 개체 수를 본다. 그릇마다 찾은 곳과 잠긴 곳, 잠긴 까닭도 센다.
//! - `zone_times`: 머리말 글자 하나 넣기, 각주가 든 문단의 `caret_rect`·`hit`. 표본은 `BITGEUL_LATENCY_PICK=hwp:3,hwpx:5`로 고른다.
//!
//! 표본을 나눠 돌릴 때는 `BITGEUL_CORPUS_SHARD=i/n`, 골라 돌릴 때는 `BITGEUL_CORPUS_PICK=hwp:3,hwpx:*`. `BITGEUL_ZONE_LIST=1`이면 잰 문서의
//! 번호를 찍는다(골라 다시 돌릴 때 쓴다). 남의 문서이므로 이름·경로·내용을 찍지 않는다. 순번과 숫자만 찍는다.
#![cfg(feature = "testkit")]

use std::collections::{BTreeMap, BTreeSet};
use std::io::{Cursor, Read};
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use bitgeul_core::engine::DocEngine;
use bitgeul_core::preserve::hwpx::{section_paths, section_prefix, top_units};
use bitgeul_core::preserve::records::{self, cfb_streams, compressed, parse_recs, plain, section_names, units};
use bitgeul_core::preserve::tree::{hwp_tree, hwpx_tree, Node};
use bitgeul_core::preserve::{
    box_walk, merge, note_bad_refs, note_format_walk, note_walk, verify, verify_units, PreserveOptions, UnitLock,
};
use bitgeul_core::protocol::{
    Align, ApplyPages, CellStep, CharProps, EditCmd, FindMatch, FirstHidden, MarginKind, Motion, ParaProps, TextPos, ZoneField, FIND_MAX_MATCHES,
};
use bitgeul_core::testkit::{edit_fixture, edit_fixture_hwpx, hwp_fixture, hwpx_fixture, EditFixture};
use rhwp::model::control::{Control, PageHide};
use rhwp::model::document::Section;
use rhwp::model::header_footer::{Header, HeaderFooterApply};
use rhwp::model::paragraph::Paragraph;
use rhwp::renderer::render_tree::{RenderNode, RenderNodeType};
use rhwp::DocumentCore;
use serde_json::Value;

const EXTS: [(&str, bool); 2] = [("hwp", false), ("hwpx", true)];

// ---- 표본 ----

fn collect(dir: &Path, ext: &str, out: &mut Vec<PathBuf>) {
    for p in std::fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.path()) {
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
        Some((i.parse::<usize>().ok()?, n.parse::<usize>().ok()?)).filter(|(i, n)| i < n)
    });
    let pick = std::env::var("BITGEUL_CORPUS_PICK").ok();
    let picked = |i: usize| {
        pick.as_ref().is_none_or(|v| v.split(',').filter_map(|x| x.split_once(':')).any(|(e, n)| e == ext && (n == "*" || n.parse() == Ok(i))))
    };
    files.into_iter().enumerate().filter(|(i, _)| shard.is_none_or(|(k, n)| i % n == k) && picked(*i)).collect()
}

/// 문서 하나에 쓸 시간(초).
fn doc_secs() -> u64 {
    std::env::var("BITGEUL_CORPUS_DOC_SECS").ok().and_then(|v| v.parse().ok()).unwrap_or(120)
}

/// 문서마다 따로 난 실에서 잰다. 돌려주는 것: (순번, 값)들. 시간 초과와 패닉은 순번만 찍는다.
fn each<T: Send + 'static>(ext: &str, hwpx: bool, f: fn(Vec<u8>, bool) -> T) -> Vec<(usize, T)> {
    each_of(ext, hwpx, |_| true, f)
}

/// `each`와 같되 `want`가 고른 순번만 잰다.
fn each_of<T: Send + 'static>(ext: &str, hwpx: bool, want: impl Fn(usize) -> bool, f: fn(Vec<u8>, bool) -> T) -> Vec<(usize, T)> {
    let secs = doc_secs();
    let (mut out, mut late, mut panics) = (Vec::new(), Vec::new(), Vec::new());
    for (i, p) in corpus(ext).into_iter().filter(|(i, _)| want(*i)) {
        let Ok(bytes) = std::fs::read(&p) else { continue };
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let _ = tx.send(std::panic::catch_unwind(move || f(bytes, hwpx)));
        });
        match rx.recv_timeout(Duration::from_secs(secs)) {
            Err(_) => late.push(i),
            Ok(Err(_)) => panics.push(i),
            Ok(Ok(v)) => out.push((i, v)),
        }
    }
    eprintln!("==== {ext}: 잰 문서 {}, 시간 초과 {late:?}, 패닉 {panics:?} ====", out.len());
    out
}

fn pct(a: usize, b: usize) -> String {
    if b == 0 { format!("{a}/0") } else { format!("{a}/{b} ({:.1}%)", a as f64 * 100.0 / b as f64) }
}

fn ms(t: Instant) -> f64 {
    t.elapsed().as_secs_f64() * 1000.0
}

/// 가운데 값과 가장 큰 값.
fn mid_max(mut v: Vec<f64>) -> String {
    v.sort_by(f64::total_cmp);
    match v.last() {
        Some(max) => format!("{:.2}/{max:.2}ms", v[v.len() / 2]),
        None => "-".into(),
    }
}

// ---- 모형 ----

/// (머리말인가, 적용 쪽 0·1·2, 안의 문단들).
type HeadFoot<'a> = (bool, u8, &'a [Paragraph]);

fn head_foot(c: &Control) -> Option<HeadFoot<'_>> {
    let (header, apply, paras) = match c {
        Control::Header(h) => (true, h.apply_to, &h.paragraphs),
        Control::Footer(f) => (false, f.apply_to, &f.paragraphs),
        _ => return None,
    };
    let apply = match apply {
        HeaderFooterApply::Both => 0,
        HeaderFooterApply::Even => 1,
        HeaderFooterApply::Odd => 2,
    };
    Some((header, apply, paras))
}

fn paras_mut(c: &mut Control) -> Option<&mut Vec<Paragraph>> {
    match c {
        Control::Header(h) => Some(&mut h.paragraphs),
        Control::Footer(f) => Some(&mut f.paragraphs),
        _ => None,
    }
}

fn cell_paras(p: &Paragraph) -> impl Iterator<Item = &Paragraph> {
    p.controls.iter().filter_map(|c| if let Control::Table(t) = c { Some(t) } else { None }).flat_map(|t| &t.cells).flat_map(|c| &c.paragraphs)
}

/// 표 칸(모든 깊이)에 머리말·꼬리말이 있는가.
fn in_cells(p: &Paragraph) -> bool {
    cell_paras(p).any(|q| q.controls.iter().any(|c| head_foot(c).is_some()) || in_cells(q))
}

/// 구역의 최상위 문단이나 그 표 칸에 이런 감추기가 있는가.
fn hides(s: &Section, f: fn(&PageHide) -> bool) -> bool {
    fn walk(p: &Paragraph, f: fn(&PageHide) -> bool) -> bool {
        p.controls.iter().any(|c| matches!(c, Control::PageHide(h) if f(h))) || cell_paras(p).any(|q| walk(q, f))
    }
    s.paragraphs.iter().any(|p| walk(p, f))
}

fn page_of(core: &DocumentCore, s: usize, p: usize) -> Option<u32> {
    let v: Value = serde_json::from_str(&core.get_page_of_position_native(s, p).ok()?).ok()?;
    v["page"].as_u64().map(|x| x as u32)
}

fn shows(core: &DocumentCore, page: u32, mark: char) -> bool {
    core.render_page_svg_native(page).is_ok_and(|s| s.contains(mark))
}

fn export(core: &mut DocumentCore, hwpx: bool) -> Option<Vec<u8>> {
    if hwpx { core.export_hwpx_native() } else { core.export_hwp_native() }.ok()
}

/// 고칠 수 있게 열린 문서만.
fn open(o: &[u8]) -> Option<DocEngine> {
    let e = DocEngine::open(o).ok()?;
    e.editability().editable.then_some(e)
}

// ---- 단위 바이트에서 머리말 마디 견주기 ----

/// 구역마다 최상위 문단 단위의 바이트(hwp는 풀린 레코드, hwpx는 XML).
fn unit_bytes(x: &[u8], hwpx: bool) -> Option<Vec<Vec<Vec<u8>>>> {
    if hwpx {
        let mut z = zip::ZipArchive::new(Cursor::new(x)).ok()?;
        let mut one = |p: &String| {
            let mut s = String::new();
            z.by_name(p.trim_start_matches('/')).ok()?.read_to_string(&mut s).ok()?;
            let pfx = section_prefix(&s).ok()?;
            Some(top_units(&s, &pfx).ok()?.into_iter().map(|r| s[r].as_bytes().to_vec()).collect())
        };
        section_paths(x).ok()?.iter().map(&mut one).collect()
    } else {
        let s = cfb_streams(x).ok()?;
        let c = compressed(&s).ok()?;
        let one = |n: &String| {
            let b = plain(&s, n, c).ok()?;
            Some(units(&parse_recs(&b).ok()?).into_iter().map(|u| b[u.start..u.end].to_vec()).collect())
        };
        section_names(&s).ok()?.iter().map(one).collect()
    }
}

/// XML 조각의 토막: 여는 태그(지역 이름, 이름순 속성), 닫는 태그, 글. 줄 배치, 문단 `id`, 이름공간, 속성 없는 `t` 태그는 뺀다.
#[derive(PartialEq, Clone)]
enum Tok {
    Open(String, BTreeMap<String, String>),
    Close,
    Text(String),
}

fn toks(x: &str) -> Vec<Tok> {
    let mut out: Vec<Tok> = Vec::new();
    let local = |s: &str| s.rsplit(':').next().unwrap_or("").to_string();
    let (mut skip, mut in_t) = (false, false);
    for part in x.split('<').skip(1) {
        let (tag, text) = part.split_once('>').unwrap_or((part, ""));
        let (close, empty) = (tag.starts_with('/'), tag.ends_with('/'));
        let body = tag.trim_matches('/');
        let name = local(body.split_whitespace().next().unwrap_or(""));
        if name == "linesegarray" {
            skip = !close && !empty;
            continue;
        }
        if skip {
            continue;
        }
        let mut attrs = BTreeMap::new();
        let mut rest = body;
        while let Some((k, (v, tail))) = rest.split_once("=\"").and_then(|(k, v)| Some((k, v.split_once('"')?))) {
            let k = k.split_whitespace().last().unwrap_or("");
            if !k.starts_with("xmlns") && !(name == "p" && k == "id") {
                attrs.insert(local(k), v.to_string());
            }
            rest = tail;
        }
        if name == "t" {
            in_t = !close && !empty;
        }
        if name != "t" || !attrs.is_empty() {
            // 같은 묶음이 이어지는 경계(`</run><run 같은 속성>`)는 뜻이 같다: 닫는 토막 바로 뒤에 같은 `run`이 열리면 지운다.
            if !close {
                out.push(Tok::Open(name.clone(), attrs));
            }
            if close || empty {
                out.push(Tok::Close);
            }
        }
        if !text.is_empty() && (in_t || !text.trim().is_empty()) {
            match out.last_mut() {
                Some(Tok::Text(t)) => t.push_str(text),
                _ => out.push(Tok::Text(text.into())),
            }
        }
    }
    join_runs(out)
}

/// 같은 속성으로 이어진 두 `run`을 하나로 본다(앱의 잠금 판정도 이 경계를 보지 않는다).
fn join_runs(v: Vec<Tok>) -> Vec<Tok> {
    let mut out: Vec<Tok> = Vec::new();
    let mut open: Vec<Option<BTreeMap<String, String>>> = Vec::new();
    let mut it = v.into_iter().peekable();
    while let Some(t) = it.next() {
        match &t {
            Tok::Open(n, a) => open.push((n == "run").then(|| a.clone())),
            Tok::Close => {
                let last = open.pop().flatten();
                if let (Some(a), Some(Tok::Open(n, b))) = (&last, it.peek()) {
                    if n == "run" && a == b {
                        open.push(last);
                        it.next();
                        continue;
                    }
                }
            }
            Tok::Text(_) => {}
        }
        match (out.last_mut(), &t) {
            (Some(Tok::Text(a)), Tok::Text(b)) => a.push_str(b),
            _ => out.push(t),
        }
    }
    out
}

fn same_value(a: &str, b: &str) -> bool {
    a == b || matches!((a.parse::<f64>(), b.parse::<f64>()), (Ok(x), Ok(y)) if x == y)
}

fn same_toks(a: &[Tok], b: &[Tok]) -> bool {
    a.len() == b.len()
        && a.iter().zip(b).all(|(x, y)| match (x, y) {
            (Tok::Open(n, p), Tok::Open(m, q)) => {
                n == m && p.len() == q.len() && p.iter().zip(q).all(|((k, v), (l, w))| k == l && same_value(v, w))
            }
            _ => x == y,
        })
}

/// 단위에 바로 달린 머리말·꼬리말 마디의 바이트들.
fn head_nodes(u: &[u8], hwpx: bool) -> Option<Vec<Vec<u8>>> {
    let tree = if hwpx { hwpx_tree(std::str::from_utf8(u).ok()?)? } else { hwp_tree(u)? };
    let bytes = |n: &Node| u.get(n.span()).map(<[u8]>::to_vec);
    let is_head = |n: &Node| match (hwpx, n.label.as_str()) {
        (false, l) => matches!(l, "head" | "foot"),
        (true, "ctrl") => {
            let x = bytes(n).unwrap_or_default();
            let x = String::from_utf8_lossy(&x).into_owned();
            let second = x.split('<').nth(2).and_then(|t| t.split([' ', '>', '/']).next()).unwrap_or("");
            matches!(second.rsplit(':').next(), Some("header" | "footer"))
        }
        _ => false,
    };
    tree.children().filter(|n| is_head(n)).map(bytes).collect()
}

/// 두 마디가 처음 달라지는 자리의 이름(레코드 태그, 요소와 속성 이름뿐이고 내용은 담지 않는다).
fn why_node(a: &[u8], b: &[u8], hwpx: bool) -> String {
    if hwpx {
        let (x, y) = (sorted(a), sorted(b));
        let Some((p, q)) = x.iter().zip(&y).find(|(p, q)| !same_toks(std::slice::from_ref(*p), std::slice::from_ref(*q))) else {
            return if x.len() == y.len() { "요소의 차례만".into() } else { "토막 수".into() };
        };
        return match (p, q) {
            (Tok::Open(n, v), Tok::Open(m, w)) if n == m => {
                let k = v.keys().chain(w.keys()).find(|k| !matches!((v.get(*k), w.get(*k)), (Some(c), Some(d)) if same_value(c, d)));
                let k = k.map_or("", String::as_str);
                let how = match (v.contains_key(k), w.contains_key(k)) {
                    (true, true) => "값",
                    (true, false) => "빠짐",
                    _ => "더해짐",
                };
                format!("{n}@{k} {how}")
            }
            (Tok::Text(c), Tok::Text(d)) => {
                let raw = String::from_utf8_lossy(a);
                let near = raw.find(c.as_str()).and_then(|k| raw[..k].rsplit('<').next()).unwrap_or("").split([' ', '>']).next().unwrap_or("");
                let bare = |t: &str| t.split_whitespace().collect::<String>();
                format!("{near}의 글{}", if bare(c) == bare(d) { "(빈칸과 줄바꿈만)" } else { "" })
            }
            _ => {
                let name = |t: &Tok| match t {
                    Tok::Open(n, _) => n.clone(),
                    Tok::Close => "닫음".into(),
                    Tok::Text(_) => "글".into(),
                };
                format!("요소 {}→{}", name(p), name(q))
            }
        };
    }
    let recs = |u: &[u8]| -> Vec<(u16, u16, Vec<u8>)> {
        let v = parse_recs(u).unwrap_or_default().into_iter().filter(|r| r.tag != 69);
        v.map(|r| (r.tag, r.level, u[r.body..r.end].to_vec())).collect()
    };
    // 문단 머리(태그 66)의 줄 수(16..18)는 줄 배치다.
    let body = |r: &(u16, u16, Vec<u8>)| {
        let mut v = r.2.clone();
        if r.0 == 66 && v.len() >= 18 {
            v[16..18].fill(0);
        }
        v
    };
    let (x, y) = (recs(a), recs(b));
    match x.iter().zip(&y).find(|(p, q)| (p.0, p.1) != (q.0, q.1) || body(p) != body(q)) {
        Some((p, q)) if (p.0, p.1) != (q.0, q.1) => format!("레코드 구성(태그 {} 자리)", p.0),
        Some((p, q)) if p.2.len() != q.2.len() => format!("태그 {} 길이 {}→{}", p.0, p.2.len(), q.2.len()),
        Some((p, q)) => {
            let (c, d) = (body(p), body(q));
            let diff: Vec<usize> = (0..c.len()).filter(|k| c[*k] != d[*k]).collect();
            // 컨트롤 머리면 종류 이름(네 글자, 거꾸로 적혀 있다)도 적는다.
            let name: String = if p.0 == 71 { c.iter().take(4).rev().map(|b| *b as char).collect() } else { String::new() };
            let zero = if diff.iter().all(|k| d[*k] == 0) { ", 다시 쓴 값은 0" } else { "" };
            format!("태그 {}{name} 값({}..={}번째 바이트, 길이 {}{zero})", p.0, diff[0], diff[diff.len() - 1], c.len())
        }
        None => "레코드 수".into(),
    }
}

/// 줄 배치를 가리면 같은가.
fn same_node(a: &[u8], b: &[u8], hwpx: bool) -> bool {
    if hwpx {
        same_toks(&toks(&String::from_utf8_lossy(a)), &toks(&String::from_utf8_lossy(b)))
    } else {
        matches!((records::unit_hash(a), records::unit_hash(b)), (Ok(x), Ok(y)) if x.masked == y.masked)
    }
}

/// 닫는 태그를 빼고 이름순으로 늘어놓은 토막(같은 이름끼리는 원래 차례).
fn sorted(u: &[u8]) -> Vec<Tok> {
    let mut v = toks(&String::from_utf8_lossy(u));
    v.retain(|t| *t != Tok::Close);
    v.sort_by_key(|t| match t {
        Tok::Open(n, _) => (0, n.clone()),
        Tok::Text(x) => (1, x.clone()),
        Tok::Close => (2, String::new()),
    });
    v
}

/// 더 느슨하게 견준다: hwp는 자동 번호에 저장돼 있던 번호 값을, hwpx는 요소의 차례를 보지 않는다.
fn loose_node(a: &[u8], b: &[u8], hwpx: bool) -> bool {
    if hwpx {
        return same_toks(&sorted(a), &sorted(b));
    }
    let cleared = |u: &[u8]| {
        let mut v = u.to_vec();
        for r in parse_recs(u).unwrap_or_default() {
            if r.tag == 71 && r.end - r.body >= 10 && u[r.body..].starts_with(b"onta") {
                v[r.body + 8..r.body + 10].fill(0);
            }
        }
        v
    };
    same_node(&cleared(a), &cleared(b), false)
}

// ---- 비율 ----

/// 첫 문단이 아닌 최상위 문단에 놓인 머리말·꼬리말 하나.
struct Later {
    on_first_page: bool,
    /// 구역 첫 쪽에 보인다 / 놓인 쪽에 보인다 / 놓인 쪽보다 앞에 보인다 / 놓인 쪽이나 그 다음 쪽에 보인다.
    first: bool,
    own: bool,
    before: bool,
    soon: bool,
    /// 양쪽 적용이고, 구역에 같은 종류가 이것뿐이고, 감추기가 없다.
    plain: bool,
}

/// 머리말·꼬리말이 든 최상위 문단 하나.
struct Unit {
    /// 구역 첫 문단인가.
    first: bool,
    /// 앱의 판정: 열림 0, 안쪽만 1, 잠김 2.
    state: usize,
    /// 든 머리말·꼬리말 수, 그 가운데 원본 = R0' 하위 나무째인 것. 견주지 못하면 `None`(잠긴 단위는 견주지 않는다).
    heads: usize,
    same: Option<usize>,
    /// `loose_node`로 견주어 같은 것.
    loose: usize,
    why: Vec<String>,
}

#[derive(Default)]
struct Ratios {
    pages: u32,
    any: bool,
    cells: bool,
    /// 한 구역에 같은 종류·같은 적용 쪽이 둘 이상: 최상위 문단만, 그 가운데 한 문단 안에 둘 이상.
    twice: bool,
    twice_in_one: bool,
    /// 머리말·꼬리말이 든 최상위 문단마다.
    units: Vec<Unit>,
    later: Vec<Later>,
}

/// 표본 글에 없을 드문 글자(확장 한자 A).
fn mark(i: usize) -> char {
    char::from_u32(0x3400 + i as u32).unwrap()
}

fn laters(o: &[u8]) -> Vec<Later> {
    let Ok(mut core) = DocumentCore::from_bytes(o) else { return Vec::new() };
    let mut found = Vec::new();
    for (s, sec) in core.document().sections.iter().enumerate() {
        let hidden = hides(sec, |h| h.hide_header || h.hide_footer) || sec.section_def.hide_header || sec.section_def.hide_footer;
        let all: Vec<bool> = sec.paragraphs.iter().flat_map(|p| &p.controls).filter_map(head_foot).map(|h| h.0).collect();
        for (p, para) in sec.paragraphs.iter().enumerate().skip(1) {
            for (c, ctrl) in para.controls.iter().enumerate() {
                let Some((header, apply, inner)) = head_foot(ctrl) else { continue };
                if inner.is_empty() || found.len() >= 40 {
                    continue;
                }
                let alone = all.iter().filter(|x| **x == header).count() == 1;
                let (Some(own), Some(first)) = (page_of(&core, s, p), page_of(&core, s, 0)) else { continue };
                found.push((s, p, c, own, first, apply == 0 && alone && !hidden && !in_cells(&sec.paragraphs[0])));
            }
        }
    }
    if found.is_empty() {
        return Vec::new();
    }
    for (i, (s, p, c, ..)) in found.iter().enumerate() {
        let paras = paras_mut(&mut core.document_mut().sections[*s].paragraphs[*p].controls[*c]).unwrap();
        paras[0].insert_text_at(0, &mark(i).to_string());
    }
    for s in 0..core.document().sections.len() {
        core.refresh_section_native(s).expect("다시 조판");
    }
    let mut svgs: BTreeMap<u32, String> = BTreeMap::new();
    let last = core.page_count().saturating_sub(1);
    let mut on = |page: u32, i: usize| {
        page <= last && svgs.entry(page).or_insert_with(|| core.render_page_svg_native(page).unwrap_or_default()).contains(mark(i))
    };
    found
        .iter()
        .enumerate()
        .map(|(i, &(_, _, _, own, first, plain))| Later {
            on_first_page: own == first,
            first: on(first, i),
            own: on(own, i),
            before: (first..own).rev().take(6).any(|p| on(p, i)),
            soon: on(own, i) || on(own + 1, i),
            plain,
        })
        .collect()
}

fn ratios(o: Vec<u8>, hwpx: bool) -> Option<Ratios> {
    let mut e = open(&o)?;
    e.keep_r0_for_test();
    let base = e.ensure_base_for_test().ok();
    let mut r = Ratios { pages: e.page_count(), ..Ratios::default() };
    let (ou, ru) = (unit_bytes(&o, hwpx), e.r0_for_test().and_then(|x| unit_bytes(x, hwpx)));
    for (s, sec) in e.core_for_test().document().sections.iter().enumerate() {
        let mut seen: BTreeMap<(bool, u8), usize> = BTreeMap::new();
        for p in &sec.paragraphs {
            let mut here: BTreeMap<(bool, u8), usize> = BTreeMap::new();
            for h in p.controls.iter().filter_map(head_foot) {
                *seen.entry((h.0, h.1)).or_default() += 1;
                *here.entry((h.0, h.1)).or_default() += 1;
            }
            r.twice_in_one |= here.values().any(|n| *n > 1);
            r.cells |= in_cells(p);
        }
        r.any |= !seen.is_empty();
        r.twice |= seen.values().any(|n| *n > 1);
        let Some(base) = &base else { continue };
        for (p, para) in sec.paragraphs.iter().enumerate() {
            let heads = para.controls.iter().filter(|c| head_foot(c).is_some()).count();
            if heads == 0 {
                continue;
            }
            let mut u = Unit { first: p == 0, state: 2, heads, same: None, loose: 0, why: Vec::new() };
            let ob = ou.as_ref().and_then(|x| x.get(s)?.get(p));
            let rb = ru.as_ref().and_then(|x| x.get(s)?.get(p)).map(Vec::as_slice);
            let r0 = match base.unit_lock(s as u32, p as u32) {
                UnitLock::Open => {
                    u.state = 0;
                    rb
                }
                UnitLock::Inner(x) => {
                    u.state = 1;
                    // 앱이 원본 꼴로 고쳐 들고 있는 R0' 단위.
                    Some(&x.r0[..])
                }
                UnitLock::Locked => None,
            };
            if let (Some(a), Some(b)) = (ob.and_then(|x| head_nodes(x, hwpx)), r0.and_then(|x| head_nodes(x, hwpx))) {
                if a.len() == b.len() && a.len() == heads {
                    let diff: Vec<_> = a.iter().zip(&b).filter(|(x, y)| !same_node(x, y, hwpx)).collect();
                    u.same = Some(heads - diff.len());
                    u.loose = a.iter().zip(&b).filter(|(x, y)| loose_node(x, y, hwpx)).count();
                    u.why = diff.into_iter().map(|(x, y)| why_node(x, y, hwpx)).collect();
                }
            }
            r.units.push(u);
        }
    }
    r.later = laters(&o);
    Some(r)
}

#[test]
#[ignore = "표본 측정: BITGEUL_CORPUS_DIR가 있을 때 release로 --ignored"]
fn zone_ratios() {
    for (ext, hwpx) in EXTS {
        let all = each(ext, hwpx, ratios);
        let docs: Vec<(usize, &Ratios)> = all.iter().filter_map(|(i, r)| Some((*i, r.as_ref()?))).collect();
        let n = docs.len();
        let count = |f: &dyn Fn(&Ratios) -> bool| pct(docs.iter().filter(|(_, r)| f(r)).count(), n);
        eprintln!("  고칠 수 있게 열린 문서 {n}");
        eprintln!("  머리말·꼬리말이 있음: {}, 표 칸 안에 있음: {}", count(&|r| r.any), count(&|r| r.cells));
        eprintln!("  한 구역에 같은 종류·같은 적용 쪽이 둘 이상: {} (한 문단 안에 둘 이상: {})", count(&|r| r.twice), count(&|r| r.twice_in_one));
        let units: Vec<&Unit> = docs.iter().flat_map(|(_, r)| &r.units).collect();
        for (name, first) in [("구역 첫 문단", true), ("그 밖의 문단", false)] {
            let of = |state: usize| units.iter().filter(move |u| (u.first, u.state) == (first, state));
            let heads = |state: usize| of(state).map(|u| u.heads).sum::<usize>();
            let same: usize = of(1).filter_map(|u| u.same).sum();
            let loose: usize = of(1).map(|u| u.loose).sum();
            eprintln!(
                "  머리말·꼬리말이 든 {name}: 열림 {}, 안쪽만 {}, 잠김 {} (컨트롤 {}·{}·{})",
                of(0).count(), of(1).count(), of(2).count(), heads(0), heads(1), heads(2)
            );
            eprintln!(
                "    안쪽만 열린 것에서 원본과 같음: 문단 {}, 컨트롤 {}, 견주지 못한 문단 {}; 열렸거나 같은 컨트롤 {}",
                pct(of(1).filter(|u| u.same == Some(u.heads)).count(), of(1).count()),
                pct(same, heads(1)),
                of(1).filter(|u| u.same.is_none()).count(),
                pct(heads(0) + same, heads(0) + heads(1) + heads(2))
            );
            eprintln!(
                "    자동 번호의 저장된 값(hwp)·요소의 차례(hwpx)를 보지 않으면: 문단 {}, 컨트롤 {}",
                pct(of(1).filter(|u| u.loose == u.heads).count(), of(1).count()),
                pct(loose, heads(1))
            );
            let mut why: BTreeMap<&str, usize> = BTreeMap::new();
            of(1).flat_map(|u| &u.why).for_each(|w| *why.entry(w).or_default() += 1);
            eprintln!("    다른 까닭(처음 달라지는 자리): {why:?}");
            let noise: usize = of(0).map(|u| u.heads - u.same.unwrap_or(u.heads)).sum();
            eprintln!("    열린 문단에서 이 견줌이 다르다고 한 컨트롤: {}", pct(noise, heads(0)));
        }
        eprintln!("  첫 문단이 아닌 곳에 머리말·꼬리말이 있는 문서: {}", count(&|r| !r.later.is_empty()));
        for (name, here) in [("첫 쪽의 다른 문단", true), ("뒤쪽 문단", false)] {
            for plain in [true, false] {
                let v: Vec<&Later> = docs.iter().flat_map(|(_, r)| &r.later).filter(|l| (l.on_first_page, l.plain) == (here, plain)).collect();
                let k = |f: &dyn Fn(&Later) -> bool| v.iter().filter(|l| f(l)).count();
                eprintln!(
                    "    {name}({}) {}개: 구역 첫 쪽에 보임 {}, 놓인 쪽에 보임 {}, 놓인 쪽이나 다음 쪽 {}, 놓인 쪽보다 앞에 보임 {}",
                    if plain { "양쪽 하나뿐, 감추기 없음" } else { "그 밖" },
                    v.len(), k(&|l| l.first), k(&|l| l.own), k(&|l| l.soon), k(&|l| l.before)
                );
            }
        }
        let mut long: Vec<(u32, usize, bool)> = docs.iter().map(|(i, r)| (r.pages, *i, r.any)).collect();
        long.sort_unstable_by(|a, b| b.cmp(a));
        eprintln!("  쪽 수가 많은 문서(쪽, 순번, 머리말 있음): {:?}", &long[..long.len().min(5)]);
    }
}

// ---- 문단 목록만 바꿔 끼우는 되돌리기 ----

const OPS: [&str; 4] = ["넣기", "지우기", "나누기", "합치기"];

/// 한 자리(머리말이나 꼬리말)에서 명령 넷을 하나씩 하고 되돌린 결과. `None`은 할 수 없는 명령.
#[derive(Default, Clone, Copy)]
struct Undone {
    /// 모형을 다시 쓴 바이트가 고치기 전과 같음(파일 전체).
    bytes: bool,
    /// 앞 쪽들의 그림과 쪽 수가 연 직후와 같음, 고치지 않고 다시 조판만 한 것과 같음.
    screen: bool,
    settled: bool,
    /// 되돌리기 앞에서 명령이 실제로 바이트를 바꾸었음, 화면을 바꾸었음.
    changed: bool,
    repainted: bool,
}

struct UndoDoc {
    /// 고치지 않고 다시 조판만 해도 연 직후와 화면이 달라진 자리, 그 가운데 쪽 수까지 달라진 것.
    moved: usize,
    repaged: usize,
    /// 달라진 자리마다 그림 속 수들이 움직인 가장 큰 폭(px). 수의 개수가 다르면(글자나 도형이 늘거나 줄면) `None`.
    shift: Vec<Option<f64>>,
    /// 견줌: 같은 문서의 맨 끝 열린 본문 문단에 글자를 넣고 앱의 되돌리기를 해도 앞 쪽들의 화면이 달라지는가.
    body: Option<bool>,
    ops: Vec<[Option<Undone>; 4]>,
    /// 제품 저장 길(병합·검증)을 지난 저장본이 받은 바이트와 같음. 저장 길이 막히면 `None`.
    saved: Option<bool>,
    /// 다르면 어디인가: 스트림·꾸러미 안 파일 이름과 처음 다른 자리.
    why: Vec<String>,
}

/// 파일 둘에서 다른 스트림(hwp)이나 꾸러미 파일(hwpx). 이름은 형식이 정한 것이라 문서 내용이 아니다.
fn parts_diff(a: &[u8], b: &[u8], hwpx: bool) -> Vec<String> {
    let parts = |x: &[u8]| -> BTreeMap<String, Vec<u8>> {
        if !hwpx {
            let s = cfb_streams(x).unwrap_or_default();
            let c = compressed(&s).unwrap_or(false);
            return s.keys().map(|k| (k.clone(), plain(&s, k, c).unwrap_or_else(|_| s[k].clone()))).collect();
        }
        let Ok(mut z) = zip::ZipArchive::new(Cursor::new(x)) else { return BTreeMap::new() };
        (0..z.len())
            .filter_map(|i| {
                let mut f = z.by_index(i).ok()?;
                let mut v = Vec::new();
                f.read_to_end(&mut v).ok()?;
                Some((f.name().ok()?.into_owned(), v))
            })
            .collect()
    };
    let (a, b) = (parts(a), parts(b));
    let mut out = Vec::new();
    for k in a.keys().chain(b.keys().filter(|k| !a.contains_key(*k))) {
        let (x, y) = (a.get(k), b.get(k));
        if x != y {
            let (x, y) = (x.map_or(&[][..], |v| v), y.map_or(&[][..], |v| v));
            let at = x.iter().zip(y).position(|(p, q)| p != q).unwrap_or(x.len().min(y.len()));
            let kind = if k.contains("BinData") { "BinData" } else { k };
            out.push(format!("{kind} 길이 {}→{} 처음 다른 자리 {at}", x.len(), y.len()));
        }
    }
    if out.is_empty() {
        out.push("안의 파일은 모두 같고 꾸러미만 다름".into());
    }
    out
}

fn run_op(core: &mut DocumentCore, s: usize, header: bool, apply: u8, op: usize, first: &str, paras: usize) -> Option<()> {
    let n = first.chars().count();
    match op {
        0 => core.insert_text_in_header_footer_native(s, header, apply, 0, 0, "가").ok().map(drop),
        1 if n > 0 => core.delete_text_in_header_footer_native(s, header, apply, 0, n / 2, 1).ok().map(drop),
        2 => core.split_paragraph_in_header_footer_native(s, header, apply, 0, n / 2, None).ok().map(drop),
        3 if paras > 1 => core.merge_paragraph_in_header_footer_native(s, header, apply, 1).ok().map(drop),
        _ => None,
    }
}

/// 쪽 수와 앞 세 쪽의 그림.
fn look(core: &DocumentCore) -> (u32, Vec<String>) {
    let n = core.page_count();
    (n, (0..n.min(3)).map(|p| core.render_page_svg_native(p).unwrap_or_default()).collect())
}

/// 두 그림에 적힌 수들이 가장 크게 움직인 폭. 수의 개수가 다르면 `None`.
fn shift(a: &[String], b: &[String]) -> Option<f64> {
    let nums = |v: &[String]| -> Vec<f64> {
        v.iter().flat_map(|s| s.split(|c: char| !c.is_ascii_digit() && c != '.' && c != '-')).filter_map(|x| x.parse().ok()).collect()
    };
    let (a, b) = (nums(a), nums(b));
    (a.len() == b.len()).then(|| a.iter().zip(&b).map(|(x, y)| (x - y).abs()).fold(0.0, f64::max))
}

fn body_undo(o: &[u8]) -> Option<bool> {
    let mut e = open(o)?;
    let base = e.ensure_base_for_test().ok()?;
    let before = look(e.core_for_test());
    let s = base.paras.len().checked_sub(1)?;
    let p = (0..base.paras[s]).rev().find(|p| base.unit_open(s as u32, *p as u32))?;
    let at = TextPos { section: s as u32, para: p as u32, offset: 0, cell: vec![] };
    e.apply(&[EditCmd::InsertText { at, text: "가".into() }], 0).ok()?;
    e.undo(0).ok()??;
    Some(look(e.core_for_test()) != before)
}

/// 제품 저장 길: 병합, 단위 검사, 검증. 막히면 막힌 단계의 이름.
fn save(e: &mut DocEngine) -> Result<Vec<u8>, &'static str> {
    let snap = e.export_for_save().map_err(|_| "내보내기")?;
    let (x, _) = merge(&snap.base, &snap.r1, &snap.journal, &PreserveOptions::default()).map_err(|_| "병합")?;
    verify_units(&snap.base, &x, &snap.r1, &snap.journal).map_err(|_| "단위 검사")?;
    verify(&x, &snap.r1, &snap.text, &snap.pictures, &snap.shapes).map_err(|_| "검증")?;
    Ok(x)
}

/// `save`와 같고, 막히면 검증이 본 까닭(번호와 정해진 말뿐이다)까지 준다.
fn save_or_why(e: &mut DocEngine) -> Result<Vec<u8>, String> {
    save(e).map_err(|at| {
        let mut why = || {
            let snap = e.export_for_save().ok()?;
            let (x, _) = match merge(&snap.base, &snap.r1, &snap.journal, &PreserveOptions::default()) {
                Ok(x) => x,
                Err(x) => return Some(format!("{x:?}")),
            };
            let unit = verify_units(&snap.base, &x, &snap.r1, &snap.journal).err();
            unit.or_else(|| verify(&x, &snap.r1, &snap.text, &snap.pictures, &snap.shapes).err()).map(|f| format!("{f:?}"))
        };
        format!("{at} {}", why().unwrap_or_default())
    })
}

/// 견줌: 손대지 않은 같은 문서도 저장이 막히는가.
fn untouched(o: &[u8]) -> Option<&'static str> {
    let mut e = open(o)?;
    let _ = e.ensure_base_for_test();
    Some(if save(&mut e).is_err() { "손대지 않아도 막힘" } else { "손대지 않으면 저장됨" })
}

fn undo_doc(o: Vec<u8>, hwpx: bool) -> Option<UndoDoc> {
    let mut e = open(&o)?;
    e.keep_r0_for_test();
    let _ = e.ensure_base_for_test();
    // rhwp가 (종류, 적용 쪽)으로 찾아 주는 것(구역마다 첫째)만 고칠 수 있다. 문서마다 넷까지.
    let mut spots: Vec<(usize, usize, usize, bool, u8)> = Vec::new();
    for (s, sec) in e.core_for_test().document().sections.iter().enumerate() {
        for (p, para) in sec.paragraphs.iter().enumerate() {
            for (c, ctrl) in para.controls.iter().enumerate() {
                if let Some((h, a, v)) = head_foot(ctrl) {
                    if !v.is_empty() && !spots.iter().any(|x| (x.0, x.3, x.4) == (s, h, a)) {
                        spots.push((s, p, c, h, a));
                    }
                }
            }
        }
    }
    if spots.is_empty() {
        return None;
    }
    spots.truncate(4);
    let mut out = UndoDoc { moved: 0, repaged: 0, shift: Vec::new(), body: body_undo(&o), ops: Vec::new(), saved: None, why: Vec::new() };
    let before = look(e.core_for_test());
    for (s, p, c, h, a) in spots {
        let core = e.core_mut_for_test();
        core.document_mut().sections[s].raw_stream = None;
        let want = export(core, hwpx)?;
        // 대조: 고치지 않고 그 구역을 다시 조판만 한다.
        core.refresh_section_native(s).ok()?;
        let still = look(core);
        out.moved += usize::from(still != before);
        out.repaged += usize::from(still.0 != before.0);
        if still != before {
            out.shift.push(shift(&before.1, &still.1));
        }
        if export(core, hwpx)? != want {
            out.why.push("다시 조판만 해도 바이트가 달라짐".into());
        }
        let old = head_foot(&core.document().sections[s].paragraphs[p].controls[c]).unwrap().2.to_vec();
        let mut row = [None; 4];
        for (op, cell) in row.iter_mut().enumerate() {
            if run_op(core, s, h, a, op, &old[0].text, old.len()).is_none() {
                continue;
            }
            let changed = export(core, hwpx).is_none_or(|x| x != want);
            let repainted = look(core) != still;
            let sec = &mut core.document_mut().sections[s];
            *paras_mut(&mut sec.paragraphs[p].controls[c]).unwrap() = old.clone();
            sec.raw_stream = None;
            core.refresh_section_native(s).ok()?;
            let got = export(core, hwpx)?;
            if got != want {
                out.why.extend(parts_diff(&want, &got, hwpx).into_iter().map(|w| format!("{}: {w}", OPS[op])));
            }
            let now = look(core);
            *cell = Some(Undone { bytes: got == want, screen: now == before, settled: now == still, changed, repainted });
        }
        out.ops.push(row);
    }
    e.after_change_for_test();
    match save(&mut e) {
        Ok(x) => {
            out.saved = Some(x == o);
            if x != o {
                out.why.extend(parts_diff(&o, &x, hwpx).into_iter().map(|w| format!("저장본: {w}")));
            }
        }
        Err(at) => {
            out.why.push(format!("저장이 {at}에서 막힘({})", untouched(&o)?));
        }
    }
    Some(out)
}

fn print_undo(docs: &[(String, UndoDoc)]) {
    for (k, name) in OPS.iter().enumerate() {
        let v: Vec<Undone> = docs.iter().flat_map(|(_, d)| &d.ops).filter_map(|r| r[k]).collect();
        let n = |f: fn(&Undone) -> bool| pct(v.iter().filter(|u| f(u)).count(), v.len());
        eprintln!(
            "  {name}: 고침이 바이트를 바꿈 {}, 화면을 바꿈 {}, 되돌린 바이트가 같음 {}, 되돌린 화면이 연 직후와 같음 {}, 다시 조판만 한 것과 같음 {}",
            n(|u| u.changed), n(|u| u.repainted), n(|u| u.bytes), n(|u| u.screen), n(|u| u.settled)
        );
    }
    let spots: usize = docs.iter().map(|(_, d)| d.ops.len()).sum();
    let sum = |f: fn(&UndoDoc) -> usize| pct(docs.iter().map(|(_, d)| f(d)).sum(), spots);
    eprintln!("  고치지 않고 다시 조판만 해도 화면이 달라진 자리 {}, 그 가운데 쪽 수까지 {}", sum(|d| d.moved), sum(|d| d.repaged));
    let mut px: Vec<f64> = docs.iter().flat_map(|(_, d)| d.shift.iter().flatten()).copied().collect();
    px.sort_by(f64::total_cmp);
    if let Some(max) = px.last() {
        let at = |k: usize| px[(px.len() - 1) * k / 100];
        eprintln!("    자리만 움직인 것 {}: 가운데 {:.1}px, 90% {:.1}px, 가장 큰 {max:.1}px. 나머지는 그린 것의 수가 다름", px.len(), at(50), at(90));
    }
    let body: Vec<bool> = docs.iter().filter_map(|(_, d)| d.body).collect();
    eprintln!("  견줌: 본문 끝에 넣고 되돌리기(앱의 지금 길)만 해도 화면이 달라진 문서 {}", pct(body.iter().filter(|x| **x).count(), body.len()));
    let saved: Vec<bool> = docs.iter().filter_map(|(_, d)| d.saved).collect();
    eprintln!("  저장본이 받은 바이트와 같은 문서 {}, 저장 길이 막힌 문서 {}", pct(saved.iter().filter(|x| **x).count(), saved.len()), docs.len() - saved.len());
    for (label, d) in docs.iter().filter(|(_, d)| !d.why.is_empty()).take(12) {
        eprintln!("    {label}: {:?}", &d.why[..d.why.len().min(6)]);
    }
    for (label, _) in docs.iter().filter(|(_, d)| d.ops.iter().flatten().flatten().any(|u| !u.settled)).take(12) {
        eprintln!("    {label}: 되돌린 화면이 다시 조판만 한 것과도 다름");
    }
}

#[test]
#[ignore = "되돌리기 측정: release로 --ignored"]
fn paras_undo() {
    for (ext, hwpx) in EXTS {
        // 머리말 "머리말 글" 뒤에 둘째 문단을 더한 testkit 문서(합치기까지 본다).
        let mut core = DocumentCore::from_bytes(&fixture(EditFixture::HeaderFooter, hwpx)).unwrap();
        core.split_paragraph_in_header_footer_native(0, true, 0, 0, 2, None).unwrap();
        core.create_header_footer_native(0, false, 0).unwrap();
        core.insert_text_in_header_footer_native(0, false, 0, 0, 0, "꼬리말").unwrap();
        let o = export(&mut core, hwpx).unwrap();
        eprintln!("==== {ext}: testkit ====");
        print_undo(&[("testkit".into(), undo_doc(o, hwpx).expect("재기"))]);
        let docs: Vec<(String, UndoDoc)> = each(ext, hwpx, undo_doc).into_iter().filter_map(|(i, d)| Some((format!("#{i}"), d?))).collect();
        if !docs.is_empty() {
            eprintln!("  머리말·꼬리말을 고쳐 본 문서 {}", docs.len());
            print_undo(&docs);
        }
    }
}

// ---- 제품의 명령으로 고치고 저장하기(N5 ②) ----

/// 쪽마다의 글자와 자리. 많아야 앞 40쪽이다.
type Drawn = Vec<Vec<(String, f64, f64)>>;

/// 모든 구역을 다시 조판한 뒤의 `shown`. 원본 바이트를 버린 구역의 봉인도 뗀다: 봉인이 남으면 rhwp가 "고친 문서"의 규칙으로 짜서,
/// 막 연 문서도 받은 화면과 달라진다.
fn drawn(e: &mut DocEngine) -> (u32, Drawn) {
    let core = e.core_mut_for_test();
    for s in 0..core.document().sections.len() {
        core.document_mut().sections[s].raw_provenance = None;
        core.refresh_section_native(s).expect("다시 조판");
    }
    shown(e)
}

/// `<text ` 뒤의 글자, 자리, 크기. 장평이 100%가 아닌 글자는 자리가 `transform="translate(x,y) …"`에 있다.
fn glyph(t: &str) -> Option<(String, f64, f64, f64)> {
    let num = |k: &str, end: char| t.split_once(k).and_then(|(_, v)| v.split(end).next()?.parse().ok());
    let (x, y) = match t.split_once("translate(").and_then(|(_, v)| v.split_once(')')?.0.split_once(',')) {
        Some((x, y)) => (x.trim().parse().ok(), y.trim().parse().ok()),
        None => (num("x=\"", '"'), num("y=\"", '"')),
    };
    let text = t.split_once('>')?.1.split('<').next()?.to_string();
    Some((text, x.unwrap_or(0.0), y.unwrap_or(0.0), num("font-size=\"", '"').unwrap_or(0.0)))
}

/// 지금 화면 그대로의 쪽 수와 글자들.
fn shown(e: &DocEngine) -> (u32, Drawn) {
    let core = e.core_for_test();
    let page = |p| {
        let svg = core.render_page_svg_native(p).unwrap_or_default();
        let text = |t: &str| glyph(t).map(|g| (g.0, g.1, g.2));
        svg.split("<text ").skip(1).filter_map(text).collect()
    };
    let n = core.page_count();
    (n, (0..n.min(40)).map(page).collect())
}

/// 앞 40쪽에 그려진 표·그림·글상자·수식·양식 개체의 수. 화면과 저장본이 똑같이 잃은 개체는 둘을 견주어도 드러나지 않으므로 고치기
/// 앞뒤를 견준다.
fn objects(e: &DocEngine) -> usize {
    fn walk(n: &RenderNode) -> usize {
        let own = matches!(
            n.node_type,
            RenderNodeType::Table(_) | RenderNodeType::Image(_) | RenderNodeType::TextBox | RenderNodeType::Equation(_) | RenderNodeType::FormObject(_)
        );
        usize::from(own) + n.children.iter().map(walk).sum::<usize>()
    }
    let core = e.core_for_test();
    (0..core.page_count().min(40)).filter_map(|p| core.build_page_render_tree(p).ok()).map(|t| walk(&t.root)).sum()
}

/// 두 화면이 처음 다른 곳. 자리는 0.5px까지 같다고 본다.
fn unlike(a: &(u32, Drawn), b: &(u32, Drawn)) -> Option<&'static str> {
    if a.0 != b.0 {
        return Some("쪽 수");
    }
    let near = |x: f64, y: f64| (x - y).abs() <= 0.5;
    a.1.iter().zip(&b.1).find_map(|(x, y)| {
        if x.len() != y.len() || x.iter().zip(y).any(|(m, n)| m.0 != n.0) {
            Some("글")
        } else if x.iter().zip(y).any(|(m, n)| !near(m.1, n.1) || !near(m.2, n.2)) {
            Some("자리")
        } else {
            None
        }
    })
}

#[derive(Default)]
struct Edited {
    /// 머리말·꼬리말의 수, 고친 것, 거절한 것의 까닭.
    spots: usize,
    done: usize,
    refused: Vec<String>,
    /// 고치기와 되돌리기 하나에 걸린 시간(ms).
    times: Vec<(f64, f64)>,
    /// 고친 문서의 저장이 막힌 단계(손대지 않은 같은 문서와의 견줌까지).
    blocked: Option<String>,
    /// 저장본의 화면이 고친 화면과 다름: 다른 곳, rhwp가 내보낸 것(R1)을 다시 연 화면도 같은 곳이 다른가.
    differs: Option<(&'static str, bool)>,
    /// 고친 화면 그대로와 저장본을 막 연 화면이 다름.
    as_opened: Option<&'static str>,
    /// 저장본의 머리말·꼬리말·각주의 글이나 모양이 고친 문서와 다름.
    text_differs: bool,
    /// 저장본에서 받은 파일과 다른 최상위 문단 단위의 수.
    units: usize,
    /// 모두 되돌린 저장본이 받은 파일과 같음.
    restored: Option<bool>,
    /// 고치기 전과 고친 뒤 화면의 개체 수(`objects`). 쪽 수가 달라지면 40쪽 밖으로 밀린 것도 줄어든 것으로 보인다.
    objects: (usize, usize),
    /// 고친 문단 가운데 표·그림·글상자 따위를 품은 것(앞 40쪽 밖일 수도 있다).
    hosts: usize,
    /// 고치기 전과 고친 뒤 앞 40쪽에 그려진 글자 수.
    glyphs: (usize, usize),
    /// 앞 40쪽의 개체나 글자가 줄었을 때 모든 쪽에서 다시 센 고치기 전과 고친 뒤의 (개체, 글자). 뒤로 밀린 것과 사라진 것을 가른다.
    whole: Option<[(usize, usize); 2]>,
    /// 저장본에서 자기 바이트가 받은 것과 달라진 마디(문단, 칸 머리, 표 머리)의 종류와 수. 고친 문단도 센다.
    nodes: BTreeMap<String, usize>,
}

/// 앞 40쪽에 그려진 글자 수.
fn glyphs(e: &DocEngine) -> usize {
    shown(e).1.iter().flatten().map(|g| g.0.chars().count()).sum()
}

/// 모든 쪽에 그려진 글자 수.
fn whole_glyphs(e: &DocEngine) -> usize {
    let core = e.core_for_test();
    let page = |p| core.render_page_svg_native(p).unwrap_or_default().split("<text ").skip(1).filter_map(glyph).map(|g| g.0.chars().count()).sum::<usize>();
    (0..core.page_count()).map(page).sum()
}

/// 두 단위의 나무를 나란히 걸으며 자기 바이트가 다른 마디를 센다. 자식 수가 다르면 하나로 세고 더 내려가지 않는다.
fn changed_nodes(o: &[u8], x: &[u8], hwpx: bool, out: &mut BTreeMap<String, usize>) {
    fn walk(o: &[u8], a: &Node, x: &[u8], b: &Node, hwpx: bool, out: &mut BTreeMap<String, usize>) {
        if o.get(a.span()) == x.get(b.span()) {
            return;
        }
        let own = |u: &[u8], n: &Node| n.own().flat_map(|r| u[r.clone()].iter().copied()).collect::<Vec<u8>>();
        let (p, q) = (own(o, a), own(x, b));
        let kind = format!("{:?} {}", a.kind, a.label);
        if p != q {
            // XML은 조각이 짝을 이루지 않으므로 줄 배치만 다른지는 하위 나무째로 본다.
            let layout = if hwpx { same_node(&o[a.span()], &x[b.span()], true) } else { same_node(&p, &q, false) };
            let why = match (layout, hwpx) {
                (true, _) => "줄 배치나 id만".to_string(),
                (false, true) => why_node(&p, &q, true),
                (false, false) => why_node(&p, &q, false),
            };
            *out.entry(format!("{kind}: {why}")).or_default() += 1;
        }
        if a.children().count() != b.children().count() {
            *out.entry(format!("{kind}: 자식 수")).or_default() += 1;
            return;
        }
        a.children().zip(b.children()).for_each(|(c, d)| walk(o, c, x, d, hwpx, out));
    }
    let tree = |u: &[u8]| if hwpx { hwpx_tree(std::str::from_utf8(u).ok()?) } else { hwp_tree(u) };
    match (tree(o), tree(x)) {
        (Some(a), Some(b)) => walk(o, &a, x, &b, hwpx, out),
        _ => *out.entry("나무를 세우지 못함".into()).or_default() += 1,
    }
}

/// 그 자리의 문단(머리말·꼬리말·각주 안)이 표·그림·글상자·수식·양식을 품었는가.
fn hosts_object(e: &DocEngine, at: &TextPos) -> bool {
    let c = &e.core_for_test().document().sections[at.section as usize].paragraphs[at.para as usize].controls[at.cell[0].control as usize];
    let inside = match c {
        Control::Footnote(n) => &n.paragraphs[..],
        Control::Shape(_) if at.cell.len() == 1 => boxes_of(c)[at.cell[0].cell as usize].0,
        c => head_foot(c).map_or(&[][..], |h| h.2),
    };
    let object = |c: &Control| {
        matches!(c, Control::Table(_) | Control::Picture(_) | Control::Shape(_) | Control::Equation(_) | Control::Form(_))
    };
    let mut host = inside.get(at.cell[0].para as usize);
    for (up, step) in at.cell.iter().zip(at.cell.iter().skip(1)) {
        let _ = up;
        host = host.and_then(|p| match p.controls.get(step.control as usize)? {
            Control::Table(t) => t.cells.get(step.cell as usize)?.paragraphs.get(step.para as usize),
            _ => None,
        });
    }
    host.is_some_and(|p| p.controls.iter().any(object))
}

/// 고칠 문단의 처음과 끝.
type Spot = (TextPos, TextPos);

/// 머리말·꼬리말마다 문단 하나. 첫 문단이고, `texted`면 글이 있는 첫 문단이다(없으면 첫 문단).
fn head_spots(e: &DocEngine, texted: bool) -> Vec<Spot> {
    let mut spots = Vec::new();
    for (s, sec) in e.core_for_test().document().sections.iter().enumerate() {
        for (p, para) in sec.paragraphs.iter().enumerate() {
            for (c, ctrl) in para.controls.iter().enumerate() {
                if let Some((_, _, inside @ [_, ..])) = head_foot(ctrl) {
                    let at = inside.iter().position(|q| texted && !q.text.is_empty()).unwrap_or(0);
                    let cell = vec![CellStep { control: c as u32, cell: 0, para: at as u32 }];
                    let start = TextPos { section: s as u32, para: p as u32, offset: 0, cell };
                    let end = TextPos { offset: inside[at].text.chars().count() as u32, ..start.clone() };
                    spots.push((start, end));
                }
            }
        }
    }
    spots
}

/// 머리말·꼬리말마다 `act`가 주는 명령을 한다.
fn edit_doc(o: Vec<u8>, texted: bool, act: fn(TextPos, TextPos) -> Vec<EditCmd>) -> Option<Edited> {
    edit_spots(&o, |e| head_spots(e, texted), act)
}

/// `spots`가 고른 문단마다 `act`가 주는 명령을 한다. `act`는 그 문단의 처음과 끝을 받는다.
fn edit_spots(o: &[u8], spots: impl Fn(&mut DocEngine) -> Vec<Spot>, act: fn(TextPos, TextPos) -> Vec<EditCmd>) -> Option<Edited> {
    let mut e = open(o)?;
    let _ = e.ensure_base_for_test();
    let spots = spots(&mut e);
    if spots.is_empty() {
        return None;
    }
    let (before, letters) = (objects(&e), glyphs(&e));
    let mut out = Edited { spots: spots.len(), objects: (before, before), glyphs: (letters, letters), ..Edited::default() };
    for (start, end) in spots {
        let (empty, host) = (start == end, hosts_object(&e, &start));
        let (t, rev) = (Instant::now(), e.revision());
        // 1초 안에 이어 넣은 글은 되돌리기 하나로 묶이므로 때를 벌린다.
        match e.apply(&act(start, end), out.done as u64 * 10_000) {
            Ok(_) if e.revision() == rev => out.refused.push(if empty { "글 없음" } else { "할 일 없음" }.into()),
            Ok(_) => {
                out.done += 1;
                out.hosts += usize::from(host);
                let put = ms(t);
                let t = Instant::now();
                e.undo(0).ok()??;
                out.times.push((put, ms(t)));
                e.redo(0).ok()??;
            }
            Err(x) => out.refused.push(format!("{:?}", x.code)),
        }
    }
    if out.done == 0 {
        return Some(out);
    }
    (out.objects.1, out.glyphs.1) = (objects(&e), glyphs(&e));
    if out.objects.1 < out.objects.0 || out.glyphs.1 < out.glyphs.0 {
        let all = |e: &DocEngine| (whole_objects(e), whole_glyphs(e));
        out.whole = Some([all(&open(o)?), all(&e)]);
    }
    let saved = match save(&mut e) {
        Ok(x) => x,
        Err(_) => {
            out.blocked = Some(format!("{}({})", save_or_why(&mut e).err()?, untouched(o)?));
            return Some(out);
        }
    };
    let r1 = e.export_for_save().ok()?.r1.to_vec();
    for _ in 0..out.done {
        e.undo(0).ok()??;
    }
    out.restored = Some(save(&mut e).is_ok_and(|x| x == o));
    for _ in 0..out.done {
        e.redo(0).ok()??;
    }
    let hwpx = o.starts_with(b"PK");
    let (a, b) = (unit_bytes(o, hwpx)?.concat(), unit_bytes(&saved, hwpx)?.concat());
    out.units = a.len().abs_diff(b.len()) + a.iter().zip(&b).filter(|(a, b)| a != b).count();
    a.iter().zip(&b).for_each(|(a, b)| changed_nodes(a, b, hwpx, &mut out.nodes));
    let mut again = DocEngine::open(&saved).ok()?;
    let walks = |e: &DocEngine| (note_walk(e.core_for_test()), note_format_walk(e.core_for_test()), box_walk(e.core_for_test()));
    out.text_differs = walks(&again) != walks(&e);
    out.as_opened = unlike(&shown(&e), &shown(&again));
    let now = drawn(&mut e);
    out.differs = unlike(&now, &drawn(&mut again)).map(|d| {
        let same = DocEngine::open(&r1).is_ok_and(|mut r| unlike(&now, &drawn(&mut r)) == Some(d));
        (d, same)
    });
    Some(out)
}

#[test]
#[ignore = "머리말 고치기 표본: release로 --ignored"]
fn zone_edits() {
    print_edits("글자 넣기", |o, _| {
        edit_doc(o, false, |start, end| {
            let at = TextPos { offset: end.offset.min(1), ..start };
            vec![EditCmd::InsertText { at, text: "가".into() }]
        })
    });
}

#[test]
#[ignore = "머리말 모양 표본: release로 --ignored"]
fn zone_formats() {
    print_edits("굵게", |o, _| {
        edit_doc(o, true, |start, end| {
            vec![EditCmd::FormatChars { start, end, props: CharProps { bold: Some(true), ..CharProps::default() } }]
        })
    });
    print_edits("크고 가운데", |o, _| {
        edit_doc(o, true, |start, end| {
            let center = ParaProps { align: Some(Align::Center), ..ParaProps::default() };
            let big = CharProps { size: Some(1730), ..CharProps::default() };
            vec![
                EditCmd::FormatParas { start: start.clone(), end: end.clone(), props: center },
                EditCmd::FormatChars { start, end, props: big },
            ]
        })
    });
}

/// 표본의 머리말은 거의 표나 글상자만 있고 바로 든 글이 없어 `zone_formats`의 굵게는 몇 자리에서만 된다. 글자를 넣고 그 글자에 모양을
/// 입히는 묶음(선택 없이 켠 모양이 이렇게 온다)은 모든 자리에서 된다.
#[test]
#[ignore = "머리말 모양 표본: release로 --ignored"]
fn zone_typed() {
    print_edits("굵고 크게 친 글자", |o, _| {
        edit_doc(o, false, |start, end| {
            let at = TextPos { offset: end.offset.min(1), ..start };
            let end = TextPos { offset: at.offset + 1, ..at.clone() };
            let props = CharProps { bold: Some(true), size: Some(1730), ..CharProps::default() };
            vec![EditCmd::InsertText { at: at.clone(), text: "가".into() }, EditCmd::FormatChars { start: at, end, props }]
        })
    });
}

// ---- 머리말·꼬리말 안 표의 칸 ----

/// 머리말·꼬리말에 바로 놓인 표마다 글이 있는 첫 칸 문단 하나(없으면 첫 칸의 첫 문단).
fn margin_cell_spots(e: &mut DocEngine) -> Vec<Spot> {
    let mut spots = Vec::new();
    for (s, sec) in e.core_for_test().document().sections.iter().enumerate() {
        for (p, para) in sec.paragraphs.iter().enumerate() {
            for (c, ctrl) in para.controls.iter().enumerate() {
                let Some((_, _, inside)) = head_foot(ctrl) else { continue };
                for (q, host) in inside.iter().enumerate() {
                    for (t, x) in host.controls.iter().enumerate() {
                        let Control::Table(table) = x else { continue };
                        let mut all = table.cells.iter().enumerate().flat_map(|(k, cell)| cell.paragraphs.iter().enumerate().map(move |(i, x)| (k, i, x)));
                        let Some((k, i, x)) = all.clone().find(|(_, _, x)| !x.text.trim().is_empty()).or_else(|| all.next()) else { continue };
                        let step = |control: usize, cell: usize, para: usize| CellStep { control: control as u32, cell: cell as u32, para: para as u32 };
                        let start = TextPos { section: s as u32, para: p as u32, offset: 0, cell: vec![step(c, 0, q), step(t, k, i)] };
                        let end = TextPos { offset: x.text.chars().count() as u32, ..start.clone() };
                        spots.push((start, end));
                    }
                }
            }
        }
    }
    spots
}

#[test]
#[ignore = "머리말 안 표 칸 표본: release로 --ignored"]
fn margin_cells() {
    print_edits("머리말 안 표 칸에 글자 넣기", |o, _| {
        edit_spots(&o, margin_cell_spots, |start, end| {
            let at = TextPos { offset: end.offset.min(1), ..start };
            vec![EditCmd::InsertText { at, text: "가".into() }]
        })
    });
}

#[test]
#[ignore = "머리말 안 표 칸 표본: release로 --ignored"]
fn margin_cell_long() {
    print_edits("머리말 안 표 칸에 긴 글과 새 문단", |o, _| {
        edit_spots(&o, margin_cell_spots, |start, end| {
            vec![
                EditCmd::InsertText { at: end.clone(), text: "머리말 칸의 글이 길어지면 줄이 늘고 칸이 커진다 ".repeat(4) },
                EditCmd::SplitParagraph { at: end },
                EditCmd::SplitParagraph { at: start },
            ]
        })
    });
}

#[test]
#[ignore = "머리말 안 표 칸 표본: release로 --ignored"]
fn margin_cell_formats() {
    print_edits("머리말 안 표 칸의 글을 크고 굵고 오른쪽으로", |o, _| {
        edit_spots(&o, margin_cell_spots, |start, end| {
            let right = ParaProps { align: Some(Align::Right), ..ParaProps::default() };
            let props = CharProps { bold: Some(true), size: Some(1730), ..CharProps::default() };
            vec![
                EditCmd::FormatParas { start: start.clone(), end: end.clone(), props: right },
                EditCmd::FormatChars { start, end, props },
            ]
        })
    });
}

fn print_edits(what: &str, doc: fn(Vec<u8>, bool) -> Option<Edited>) {
    for (ext, hwpx) in EXTS {
        eprintln!("== {what}");
        print_docs("머리말·꼬리말", &each(ext, hwpx, doc).into_iter().filter_map(|(i, d)| Some((i, d?))).collect::<Vec<_>>());
    }
}

fn print_docs(part: &str, docs: &[(usize, Edited)]) {
    let n = |f: fn(&Edited) -> bool| docs.iter().filter(|(_, d)| f(d)).count();
    let sum = |f: fn(&Edited) -> usize| docs.iter().map(|(_, d)| f(d)).sum::<usize>();
    let edited = n(|d| d.done > 0);
    eprintln!("  {part}: 있는 문서 {}, 고친 문서 {}", docs.len(), pct(edited, docs.len()));
    if std::env::var_os("BITGEUL_ZONE_LIST").is_some() {
        eprintln!("  있는 문서의 번호 {:?}", docs.iter().map(|(i, _)| i).collect::<Vec<_>>());
    }
    eprintln!("  {part} 수 {}, 고친 것 {}", sum(|d| d.spots), pct(sum(|d| d.done), sum(|d| d.spots)));
    let mut why: BTreeMap<&str, usize> = BTreeMap::new();
    docs.iter().flat_map(|(_, d)| &d.refused).for_each(|w| *why.entry(w).or_default() += 1);
    eprintln!("  고치기 전에 거절한 것 {why:?}");
    let passed = n(|d| d.restored.is_some());
    eprintln!("  저장됨 {}, 저장본의 글이나 모양이 다름 {}", pct(passed, edited), n(|d| d.text_differs));
    eprintln!(
        "  통과했는데 연 그대로 다름 {}, 다시 조판끼리 다름 {}, 되돌린 저장본이 받은 파일과 같음 {}",
        n(|d| d.as_opened.is_some()),
        n(|d| d.differs.is_some()),
        pct(n(|d| d.restored == Some(true)), passed)
    );
    let spread: Vec<_> = docs.iter().filter(|(_, d)| d.units > d.done).map(|(i, d)| (*i, d.done, d.units)).collect();
    eprintln!("  고친 것보다 많은 본문 단위가 달라진 문서(번호, 고친 것, 달라진 단위) {spread:?}");
    let fewer: Vec<_> = docs.iter().filter(|(_, d)| d.objects.1 < d.objects.0).map(|(i, d)| (*i, d.objects.0, d.objects.1)).collect();
    eprintln!("  표·그림을 품은 문단을 고친 것 {}, 고친 뒤 화면의 개체가 준 문서(번호, 앞, 뒤) {fewer:?}", sum(|d| d.hosts));
    let lost: Vec<_> = docs.iter().filter(|(_, d)| d.glyphs.1 < d.glyphs.0).map(|(i, d)| (*i, d.glyphs.0, d.glyphs.1)).collect();
    eprintln!("  고친 뒤 화면의 글자가 준 문서(번호, 앞, 뒤) {lost:?}");
    let whole: Vec<_> = docs.iter().filter_map(|(i, d)| d.whole.map(|w| (*i, w))).collect();
    eprintln!("  그 문서들을 모든 쪽에서 다시 센 것(번호, [앞, 뒤]의 (개체, 글자)) {whole:?}");
    let mut nodes: BTreeMap<&str, usize> = BTreeMap::new();
    docs.iter().flat_map(|(_, d)| &d.nodes).for_each(|(k, n)| *nodes.entry(k).or_default() += n);
    eprintln!("  저장본에서 달라진 마디:");
    nodes.iter().for_each(|(k, n)| eprintln!("    {n} {k}"));
    let times = |f: fn(&(f64, f64)) -> f64| mid_max(docs.iter().flat_map(|(_, d)| &d.times).map(f).collect());
    eprintln!("  고치기 {}, 되돌리기 {}", times(|t| t.0), times(|t| t.1));
    for (i, d) in docs {
        if d.blocked.is_some() || d.as_opened.is_some() || d.differs.is_some() || d.text_differs || d.restored == Some(false) {
            eprintln!(
                "    #{i}: 막힘 {:?}, 연 그대로 {:?}, 다시 조판끼리 {:?}, 글 다름 {}, 되돌림 {:?}",
                d.blocked, d.as_opened, d.differs, d.text_differs, d.restored
            );
        }
    }
}

// ---- 이미 있는 각주의 글 고치기(N6 ①) ----

#[derive(Default)]
struct Noted {
    /// 본문 최상위 문단에 달린 첫 각주를 고친 것. 각주가 표 칸이나 글상자에만 있으면 없다.
    edited: Option<Edited>,
    /// 첫 각주가 놓인 쪽(0부터). 커서를 놓을 수 없으면 없다.
    page: Option<u32>,
    /// 그 커서 자리를 누르면 같은 각주로 간다.
    pressed: bool,
    /// 고친 뒤 그 쪽 각주들의 번호(글, 왼쪽, 크기)가 달라졌다. 다음 쪽으로 밀린 각주는 보지 않는다.
    renumbered: bool,
    /// 글자 하나를 넣은 뒤 그 쪽의 각주 자리부터 아래에서 (글자, 왼쪽, 크기)가 없어진 글자 수: 고친 각주 안, 그 아래(다른 각주와 꼬리말).
    lost: (usize, usize),
    /// 그 각주 첫 문단의 줄이 늘었다.
    longer: bool,
}

/// 그 쪽 각주마다 그려진 번호: (글, 왼쪽, 크기). 각주의 첫 글 조각에서 첫 빈칸 앞까지다.
fn numbers(e: &DocEngine, page: u32) -> Vec<(String, f64, f64)> {
    fn walk(n: &RenderNode, inside: bool, seen: &mut Vec<usize>, out: &mut Vec<(String, f64, f64)>) {
        let inside = inside || matches!(n.node_type, RenderNodeType::FootnoteArea);
        if let (true, RenderNodeType::TextRun(r)) = (inside, &n.node_type) {
            if let Some(k) = r.section_index.filter(|k| !seen.contains(k)) {
                seen.push(k);
                let text = r.display_text.as_ref().unwrap_or(&r.text);
                out.push((text.split_whitespace().next().unwrap_or("").into(), n.bbox.x, r.style.font_size));
            }
        }
        n.children.iter().for_each(|c| walk(c, inside, seen, out));
    }
    let mut out = Vec::new();
    if let Ok(t) = e.core_for_test().build_page_render_tree(page) {
        walk(&t.root, false, &mut Vec::new(), &mut out);
    }
    out
}

/// 각주 첫 문단의 줄 수.
fn note_lines(e: &DocEngine, at: &TextPos) -> usize {
    match &e.core_for_test().document().sections[at.section as usize].paragraphs[at.para as usize].controls[at.cell[0].control as usize] {
        Control::Footnote(n) => n.paragraphs[0].line_segs.len(),
        _ => 0,
    }
}

/// 문서 어디에든 각주가 있는가(표 칸과 글상자 안까지).
fn has_note(core: &DocumentCore) -> bool {
    fn walk(p: &Paragraph) -> bool {
        p.controls.iter().any(|c| match c {
            Control::Footnote(_) => true,
            Control::Table(t) => t.cells.iter().flat_map(|c| &c.paragraphs).any(walk),
            Control::Shape(s) => s.drawing().and_then(|d| d.text_box.as_ref()).is_some_and(|b| b.paragraphs.iter().any(walk)),
            _ => false,
        })
    }
    core.document().sections.iter().flat_map(|s| &s.paragraphs).any(walk)
}

/// 본문 최상위 문단에 달린 첫 각주의 첫 문단. 처음은 번호 바로 뒤다.
fn first_note(e: &mut DocEngine) -> Vec<Spot> {
    let at = e.core_for_test().document().sections.iter().enumerate().find_map(|(s, sec)| {
        sec.paragraphs.iter().enumerate().find_map(|(p, para)| {
            para.controls.iter().enumerate().find_map(|(c, x)| match x {
                Control::Footnote(n) => {
                    let cell = vec![CellStep { control: c as u32, cell: 0, para: 0 }];
                    let end = n.paragraphs.first()?.text.chars().count() as u32;
                    Some(TextPos { section: s as u32, para: p as u32, offset: end, cell })
                }
                _ => None,
            })
        })
    });
    let Some(end) = at else { return Vec::new() };
    let start = e.move_caret(&end, Motion::DocStart, None).map(|m| m.pos).unwrap_or(end.clone());
    vec![(start, end)]
}

// ---- 표 칸의 각주 ----

/// 표 칸(안쪽 표의 칸까지)에 달린 각주마다 글이 있는 첫 문단(없으면 첫 문단), 문서마다 앞 여덟. 처음은 번호 바로 뒤다.
fn cell_note_spots(e: &mut DocEngine) -> Vec<Spot> {
    fn walk(paras: &[Paragraph], at: &TextPos, out: &mut Vec<TextPos>) {
        for (p, para) in paras.iter().enumerate() {
            let mut here = at.clone();
            match here.cell.last_mut() {
                Some(last) => last.para = p as u32,
                None => here.para = p as u32,
            }
            for (c, x) in para.controls.iter().enumerate() {
                let with = |cell: usize, para: usize, offset: usize| {
                    let mut to = TextPos { offset: offset as u32, ..here.clone() };
                    to.cell.push(CellStep { control: c as u32, cell: cell as u32, para: para as u32 });
                    to
                };
                match x {
                    Control::Table(t) => t.cells.iter().enumerate().for_each(|(k, cell)| walk(&cell.paragraphs, &with(k, 0, 0), out)),
                    Control::Footnote(n) if !here.cell.is_empty() => {
                        let i = n.paragraphs.iter().position(|q| !q.text.trim().is_empty()).unwrap_or(0);
                        out.extend(n.paragraphs.get(i).map(|q| with(0, i, q.text.chars().count())));
                    }
                    _ => {}
                }
            }
        }
    }
    let mut ends = Vec::new();
    for (s, sec) in e.core_for_test().document().sections.iter().enumerate() {
        walk(&sec.paragraphs, &TextPos { section: s as u32, para: 0, offset: 0, cell: vec![] }, &mut ends);
    }
    let first = |e: &mut DocEngine, end: &TextPos| {
        let top = e.move_caret(end, Motion::DocStart, None).map(|m| m.pos).ok()?;
        Some(if top.cell == end.cell { top } else { TextPos { offset: 0, ..end.clone() } })
    };
    ends.into_iter().take(8).map(|end| (first(e, &end).unwrap_or(end.clone()), end)).collect()
}

/// 칸에 달린 각주를 눌러 본 결과와 고친 결과.
struct CellNoted {
    edited: Edited,
    /// 커서 네모가 있는 각주, 그 가운데를 눌러 그 각주로 간 것, 본문 번호 뒤에 커서가 서는 것.
    pressed: (usize, usize, usize),
}

fn cell_note_doc(o: Vec<u8>, act: fn(TextPos, TextPos) -> Vec<EditCmd>) -> Option<CellNoted> {
    let mut e = open(&o)?;
    let mut pressed = (0, 0, 0);
    for (start, _) in cell_note_spots(&mut e) {
        let Ok(Some(r)) = e.caret_rect(&start) else { continue };
        pressed.0 += 1;
        let hit = e.hit(r.page, r.x + 1.0, r.y + r.height / 2.0);
        pressed.1 += usize::from(hit.is_ok_and(|h| h.is_some_and(|h| h.pos.para == start.para && h.pos.cell == start.cell)));
        let (control, host) = (start.cell.last().map(|s| s.control), TextPos { cell: start.cell[..1].to_vec(), ..start });
        let sec = &e.core_for_test().document().sections[host.section as usize];
        let Control::Table(t) = &sec.paragraphs[host.para as usize].controls[host.cell[0].control as usize] else { continue };
        let p = &t.cells[host.cell[0].cell as usize].paragraphs[host.cell[0].para as usize];
        let offset = p.control_text_positions().get(control? as usize).copied().unwrap_or(0).min(p.text.chars().count()) as u32;
        let host = TextPos { offset, ..host };
        let (front, back) = (e.caret_rect(&host).ok().flatten(), e.caret_beside(&host, control).ok().flatten());
        pressed.2 += usize::from(matches!((front, back), (Some(a), Some(b)) if b.page != a.page || b.x > a.x || b.y > a.y));
    }
    Some(CellNoted { edited: edit_spots(&o, cell_note_spots, act)?, pressed })
}

fn print_cell_notes(what: &str, doc: fn(Vec<u8>, bool) -> Option<CellNoted>) {
    for (ext, hwpx) in EXTS {
        eprintln!("== {what}");
        let docs: Vec<_> = each(ext, hwpx, doc).into_iter().filter_map(|(i, d)| Some((i, d?))).collect();
        let off: Vec<_> = docs.iter().filter(|(_, d)| d.pressed.0 != d.pressed.1 || d.pressed.0 != d.pressed.2).map(|(i, d)| (*i, d.pressed)).collect();
        eprintln!("  눌러서 못 가거나 번호 뒤에 커서가 없는 문서(번호, 네모, 눌러 감, 번호 뒤) {off:?}");
        print_docs(ext, &docs.into_iter().map(|(i, d)| (i, d.edited)).collect::<Vec<_>>());
    }
}

#[test]
#[ignore = "칸 각주 표본: release로 --ignored"]
fn cell_notes() {
    print_cell_notes("칸 각주에 글자 하나", |o, _| cell_note_doc(o, note_letter));
}

#[test]
#[ignore = "칸 각주 표본: release로 --ignored"]
fn cell_note_long() {
    print_cell_notes("칸 각주에 긴 글과 새 문단", |o, _| {
        cell_note_doc(o, |start, end| {
            let mut cmds = note_long(start, end.clone());
            cmds.insert(0, EditCmd::SplitParagraph { at: end });
            cmds
        })
    });
}

#[test]
#[ignore = "칸 각주 표본: release로 --ignored"]
fn cell_note_formats() {
    print_cell_notes("칸 각주를 크고 붉고 가운데로", |o, _| cell_note_doc(o, note_big));
}

/// 그 쪽에서 `top`부터 아래의 글자들: (글자, 왼쪽, 위쪽, 크기).
fn below(e: &DocEngine, page: u32, top: f64) -> Vec<(String, f64, f64, f64)> {
    let svg = e.core_for_test().render_page_svg_native(page).unwrap_or_default();
    svg.split("<text ").skip(1).filter_map(glyph).filter(|g| g.2 >= top).collect()
}

fn note_letter(_: TextPos, end: TextPos) -> Vec<EditCmd> {
    vec![EditCmd::InsertText { at: end, text: "가".into() }]
}

/// 번호 바로 뒤에 긴 글.
fn note_long(start: TextPos, _: TextPos) -> Vec<EditCmd> {
    vec![EditCmd::InsertText { at: start, text: "각주가 길어지면 줄이 늘고 본문이 밀린다 ".repeat(12) }]
}

fn note_doc(o: Vec<u8>, long: bool) -> Option<Noted> {
    let mut e = open(&o)?;
    if !has_note(e.core_for_test()) {
        return None;
    }
    let mut out = Noted::default();
    let Some((start, end)) = first_note(&mut e).pop() else { return Some(out) };
    if let Ok(Some(r)) = e.caret_rect(&start) {
        out.page = Some(r.page);
        let hit = e.hit(r.page, r.x + 1.0, r.y + r.height / 2.0);
        out.pressed = hit.is_ok_and(|h| h.is_some_and(|h| h.pos.para == start.para && h.pos.cell == start.cell));
        // 고친 각주의 끝. 다음 쪽으로 이어지면 이 쪽의 나머지가 모두 그 각주다.
        let last = e.move_caret(&end, Motion::DocEnd, None).ok().and_then(|m| m.rect);
        let bottom = last.filter(|x| x.page == r.page).map_or(f64::MAX, |x| f64::from(x.y + x.height));
        let (nums, before, lines) = (numbers(&e, r.page), below(&e, r.page, f64::from(r.y)), note_lines(&e, &start));
        let cmd = if long { note_long(start.clone(), end) } else { note_letter(start.clone(), end) };
        if e.apply(&cmd, 0).is_ok() {
            let now = numbers(&e, r.page);
            let same = |a: &(String, f64, f64), b: &(String, f64, f64)| (a.1 - b.1).abs() <= 0.5 && a.2 == b.2;
            let kept = |i: usize, a: &(String, f64, f64)| match now.iter().find(|b| b.0 == a.0) {
                Some(b) => same(a, b),
                None => i > 0,
            };
            out.renumbered = !nums.iter().enumerate().all(|(i, a)| kept(i, a));
            out.longer = note_lines(&e, &start) > lines;
            if !long {
                let mut after = below(&e, r.page, 0.0);
                for g in &before {
                    match after.iter().position(|x| x.0 == g.0 && (x.1 - g.1).abs() <= 0.5 && x.3 == g.3) {
                        Some(i) => drop(after.swap_remove(i)),
                        None if g.2 <= bottom => out.lost.0 += 1,
                        None => out.lost.1 += 1,
                    }
                }
            }
        }
    }
    out.edited = edit_spots(&o, first_note, if long { note_long } else { note_letter });
    Some(out)
}

#[test]
#[ignore = "각주 고치기 표본: release로 --ignored"]
fn note_edits() {
    type Doc = fn(Vec<u8>, bool) -> Option<Noted>;
    let runs: [(&str, Doc); 2] = [("각주에 글자 하나", |o, _| note_doc(o, false)), ("각주에 긴 글", |o, _| note_doc(o, true))];
    for (what, doc) in runs {
        for (ext, hwpx) in EXTS {
            eprintln!("== {what}");
            let docs: Vec<(usize, Noted)> = each(ext, hwpx, doc).into_iter().filter_map(|(i, d)| Some((i, d?))).collect();
            let of = |f: fn(&Noted) -> bool| docs.iter().filter(|(_, d)| f(d)).map(|(i, _)| *i).collect::<Vec<_>>();
            eprintln!("  각주가 있는 문서 {}, 표 칸·글상자에만 있는 문서 {}", docs.len(), of(|d| d.edited.is_none()).len());
            eprintln!(
                "  커서를 놓을 수 없음 {:?}, 눌러도 그 각주가 아님 {:?}, 앞 40쪽 밖 {:?}",
                of(|d| d.edited.is_some() && d.page.is_none()),
                of(|d| d.page.is_some() && !d.pressed),
                of(|d| d.page.is_some_and(|p| p >= 40))
            );
            let lost: Vec<_> = docs.iter().filter(|(_, d)| d.lost != (0, 0)).map(|(i, d)| (*i, d.lost.0, d.lost.1, d.longer)).collect();
            eprintln!("  번호가 달라진 문서 {:?}, 각주 줄이 늘어난 문서 {}", of(|d| d.renumbered), of(|d| d.longer).len());
            eprintln!("  옆으로 움직인 글자(문서, 고친 각주 안, 그 아래, 줄이 늘었나): {lost:?}");
            print_docs("각주", &docs.into_iter().filter_map(|(i, d)| Some((i, d.edited?))).collect::<Vec<_>>());
        }
    }
}

// ---- 각주의 모양(N6 ③) ----

fn note_bold(start: TextPos, end: TextPos) -> Vec<EditCmd> {
    vec![EditCmd::FormatChars { start, end, props: CharProps { bold: Some(true), ..CharProps::default() } }]
}

fn note_big(start: TextPos, end: TextPos) -> Vec<EditCmd> {
    let center = ParaProps { align: Some(Align::Center), ..ParaProps::default() };
    let big = CharProps { size: Some(1730), color: Some("#c00000".into()), ..CharProps::default() };
    vec![
        EditCmd::FormatParas { start: start.clone(), end: end.clone(), props: center },
        EditCmd::FormatChars { start, end, props: big },
    ]
}

fn note_typed(start: TextPos, _: TextPos) -> Vec<EditCmd> {
    let end = TextPos { offset: start.offset + 1, ..start.clone() };
    let props = CharProps { bold: Some(true), size: Some(1730), ..CharProps::default() };
    vec![EditCmd::InsertText { at: start.clone(), text: "가".into() }, EditCmd::FormatChars { start, end, props }]
}

struct Shaped {
    edited: Edited,
    /// 그 각주의 번호나 문단 스타일이 달라졌다.
    front: bool,
    /// 고치기 앞뒤에 그려진 개체 수(`whole_objects`). 글자를 키우면 쪽이 밀려 앞 40쪽만 세는 `objects`로는 모자란다.
    whole: (usize, usize),
}

fn note_format_doc(o: Vec<u8>, act: fn(TextPos, TextPos) -> Vec<EditCmd>) -> Option<Shaped> {
    let mut e = open(&o)?;
    let (start, end) = first_note(&mut e).pop()?;
    // 번호 자리의 글자 모양 구간, 번호 컨트롤, 스타일.
    let front = |e: &DocEngine| {
        let c = &e.core_for_test().document().sections[start.section as usize].paragraphs[start.para as usize].controls;
        let Control::Footnote(n) = &c[start.cell[0].control as usize] else { return None };
        let p = &n.paragraphs[0];
        let text = p.char_offsets.get(start.offset as usize).copied().unwrap_or(u32::MAX);
        let shapes: Vec<_> = p.char_shapes.iter().filter(|r| r.start_pos < text).map(|r| (r.start_pos, r.char_shape_id)).collect();
        Some((shapes, format!("{:?}", p.controls), p.style_id))
    };
    let (before, objects) = (front(&e), whole_objects(&e));
    let done = e.apply(&act(start.clone(), end), 0).is_ok();
    let whole = (objects, if done { whole_objects(&e) } else { objects });
    Some(Shaped { edited: edit_spots(&o, first_note, act)?, front: done && front(&e) != before, whole })
}

#[test]
#[ignore = "각주 모양 표본: release로 --ignored"]
fn note_formats() {
    type Doc = fn(Vec<u8>, bool) -> Option<Shaped>;
    let runs: [(&str, Doc); 3] = [
        ("각주를 굵게", |o, _| note_format_doc(o, note_bold)),
        ("각주를 크고 붉고 가운데로", |o, _| note_format_doc(o, note_big)),
        ("각주에 굵고 크게 친 글자", |o, _| note_format_doc(o, note_typed)),
    ];
    for (what, doc) in runs {
        for (ext, hwpx) in EXTS {
            eprintln!("== {what}");
            let docs: Vec<_> = each(ext, hwpx, doc).into_iter().filter_map(|(i, d)| Some((i, d?))).collect();
            let front: Vec<_> = docs.iter().filter(|(_, d)| d.front).map(|(i, _)| *i).collect();
            let whole: Vec<_> = docs.iter().filter(|(_, d)| d.whole.1 < d.whole.0).map(|(i, d)| (*i, d.whole)).collect();
            eprintln!("  번호나 스타일이 달라진 문서 {front:?}, 모든 쪽의 개체가 준 문서(번호, 앞뒤) {whole:?}");
            print_docs("각주", &docs.into_iter().map(|(i, d)| (i, d.edited)).collect::<Vec<_>>());
        }
    }
}

// ---- 각주 넣기와 지우기(N6 ②) ----

#[derive(Default)]
struct NoteOp {
    op: &'static str,
    /// 거절의 까닭. `no_note`가 먼저 말한 것과 명령이 말한 것이 다르면 둘 다.
    refused: Option<String>,
    ms: f64,
    blocked: Option<String>,
    /// 고친 화면 그대로와 저장본을 막 연 화면이 처음 다른 곳.
    as_opened: Option<&'static str>,
    /// 다시 조판한 것끼리도 다름.
    differs: Option<&'static str>,
    /// 다르거나 막힌 문서에서, 새로 연 그 문서의 같은 문단에 본문 글자 하나만 넣어도 그런가(각주 때문이 아닌가).
    plain: Option<bool>,
    restored: Option<bool>,
    /// 고치기 앞뒤에 그려진 개체 수(`whole_objects`).
    objects: (usize, usize),
    /// 저장본의 각주 번호가 1씩 늘지 않는 곳의 수(1로 돌아가는 것은 뺀다).
    jumps: usize,
    notes: (usize, usize),
}

/// 모든 쪽에 그려진 표·그림·수식·양식의 가짓수(쪽을 넘어 나뉜 표는 하나로 센다)와 글상자 수를 더한 것.
fn whole_objects(e: &DocEngine) -> usize {
    fn walk(n: &RenderNode, ids: &mut BTreeSet<String>) -> usize {
        let (own, id) = match &n.node_type {
            RenderNodeType::TextBox => (1, None),
            RenderNodeType::Table(t) => (0, Some(format!("표 {:?}", (t.section_index, t.para_index, t.control_index, &t.cell_context)))),
            RenderNodeType::Image(i) => (0, Some(format!("그림 {:?}", (i.section_index, i.para_index, i.control_index, &i.cell_context, i.bin_data_id)))),
            RenderNodeType::Equation(q) => (0, Some(format!("수식 {:?}", (q.section_index, q.para_index, q.control_index, q.cell_index)))),
            RenderNodeType::FormObject(f) => (0, Some(format!("양식 {:?}", (f.section_index, f.para_index, f.control_index)))),
            _ => (0, None),
        };
        ids.extend(id);
        own + n.children.iter().map(|c| walk(c, ids)).sum::<usize>()
    }
    let (core, mut ids) = (e.core_for_test(), BTreeSet::new());
    let boxes: usize = (0..core.page_count()).filter_map(|p| core.build_page_render_tree(p).ok()).map(|t| walk(&t.root, &mut ids)).sum();
    boxes + ids.len()
}

/// 문서 차례로 본 각주의 번호(표 칸과 글상자 안까지).
fn note_numbers(core: &DocumentCore) -> Vec<u16> {
    fn walk(p: &Paragraph, out: &mut Vec<u16>) {
        for c in &p.controls {
            match c {
                Control::Footnote(n) => out.push(n.number),
                Control::Table(t) => t.cells.iter().flat_map(|c| &c.paragraphs).for_each(|p| walk(p, out)),
                Control::Shape(s) => {
                    s.drawing().and_then(|d| d.text_box.as_ref()).iter().flat_map(|b| &b.paragraphs).for_each(|p| walk(p, out));
                }
                _ => {}
            }
        }
    }
    let mut out = Vec::new();
    core.document().sections.iter().flat_map(|s| &s.paragraphs).for_each(|p| walk(p, &mut out));
    out
}

/// 새로 연 문서에서 `cmds`를 차례로(앞 명령의 커서를 받아) 하고 저장하고, 모두 되돌려 다시 저장한다.
fn note_op(o: &[u8], op: &'static str, at: &TextPos, cmd: EditCmd, letter: bool) -> Option<NoteOp> {
    let mut e = open(o)?;
    let _ = e.ensure_base_for_test();
    let mut out = NoteOp { op, objects: (whole_objects(&e), 0), notes: (note_numbers(e.core_for_test()).len(), 0), ..NoteOp::default() };
    let host = TextPos { offset: 0, ..at.clone() };
    let told = e.format_state(&host, &host).ok().and_then(|f| f.no_note);
    let t = Instant::now();
    let done = one(&mut e, cmd);
    out.ms = ms(t);
    let done = done.and_then(|at| if letter { one(&mut e, EditCmd::InsertText { at, text: "가".into() }) } else { Ok(at) });
    if told.is_some() != done.is_err() || done.is_err() {
        out.refused = Some(format!("{told:?}/{}", done.err().unwrap_or("됨".into())));
        return Some(out);
    }
    let saved = match save_or_why(&mut e) {
        Ok(x) => x,
        Err(why) => {
            out.blocked = Some(format!("{why}({})", untouched(o)?));
            let mut e = open(o)?;
            let _ = e.ensure_base_for_test();
            out.plain = one(&mut e, EditCmd::InsertText { at: host, text: "가".into() }).ok().map(|_| save(&mut e).is_err());
            return Some(out);
        }
    };
    let mut again = DocEngine::open(&saved).ok()?;
    let numbers = note_numbers(again.core_for_test());
    out.jumps = numbers.windows(2).filter(|w| w[1] != w[0] + 1 && w[1] != 1).count();
    out.notes.1 = numbers.len();
    out.objects.1 = whole_objects(&e);
    out.as_opened = unlike(&shown(&e), &shown(&again));
    let steps = 1 + usize::from(letter);
    for _ in 0..steps {
        e.undo(0).ok()??;
    }
    out.restored = Some(save(&mut e).is_ok_and(|x| x == o));
    if out.as_opened.is_some() {
        for _ in 0..steps {
            e.redo(0).ok()??;
        }
        out.differs = unlike(&drawn(&mut e), &drawn(&mut again));
        let mut e = open(o)?;
        let _ = e.ensure_base_for_test();
        let typed = one(&mut e, EditCmd::InsertText { at: host, text: "가".into() }).ok().and_then(|_| save(&mut e).ok());
        out.plain = typed.and_then(|x| DocEngine::open(&x).ok()).map(|x| unlike(&shown(&e), &shown(&x)).is_some());
    }
    Some(out)
}

/// 첫 칸 각주(본문 최상위 표)의 바로 앞에 넣기와 그 각주 지우기. 없으면 스무 문서에 하나꼴로 넣을 수 있는 첫 칸(앞 200개)에 넣기.
fn cell_note_ops(o: Vec<u8>, _hwpx: bool) -> Option<Vec<NoteOp>> {
    let mut e = open(&o)?;
    let spot = cell_note_spots(&mut e).into_iter().find(|(a, _)| a.cell.len() == 2);
    if let Some((inside, _)) = spot {
        let sec = &e.core_for_test().document().sections[inside.section as usize];
        let host = inside.cell[0];
        let Control::Table(t) = &sec.paragraphs[inside.para as usize].controls[host.control as usize] else { return None };
        let p = &t.cells[host.cell as usize].paragraphs[host.para as usize];
        let offset = p.control_text_positions()[inside.cell[1].control as usize].min(p.text.chars().count()) as u32;
        let at = TextPos { offset, cell: vec![host], ..inside.clone() };
        let make = note_op(&o, "앞에 넣기", &at, EditCmd::MakeNote { at: at.clone(), after: None }, true);
        let drop = note_op(&o, "지우기", &at, EditCmd::DropNote { at: inside, control: None }, false);
        return Some(make.into_iter().chain(drop).collect());
    }
    if !o.len().is_multiple_of(20) {
        return None;
    }
    let _ = e.ensure_base_for_test();
    let mut cells = Vec::new();
    for (s, sec) in e.core_for_test().document().sections.iter().enumerate() {
        for (p, para) in sec.paragraphs.iter().enumerate() {
            for (c, x) in para.controls.iter().enumerate() {
                let Control::Table(t) = x else { continue };
                let step = |cell: usize| vec![CellStep { control: c as u32, cell: cell as u32, para: 0 }];
                cells.extend((0..t.cells.len()).map(|k| TextPos { section: s as u32, para: p as u32, offset: 0, cell: step(k) }));
            }
        }
    }
    let first = cells.first()?.clone();
    let at = cells.into_iter().take(200).find(|at| e.format_state(at, at).is_ok_and(|f| f.no_note.is_none())).unwrap_or(first);
    Some(note_op(&o, "없던 문서에 넣기", &at, EditCmd::MakeNote { at: at.clone(), after: None }, true).into_iter().collect())
}

#[test]
#[ignore = "칸 각주 넣기·지우기 표본: release로 --ignored"]
fn cell_note_makes() {
    print_ops(cell_note_ops);
}

/// 각주가 있으면 첫 각주 바로 앞에 넣기와 그 각주 지우기, 없으면 다섯 문서에 하나꼴로 넣을 수 있는 첫 본문 문단(앞 50개)에 넣기.
fn note_ops(o: Vec<u8>, _hwpx: bool) -> Option<Vec<NoteOp>> {
    let mut e = open(&o)?;
    let spot = first_note(&mut e).pop();
    if let Some((inside, _)) = spot {
        let p = &e.core_for_test().document().sections[inside.section as usize].paragraphs[inside.para as usize];
        let offset = p.control_text_positions()[inside.cell[0].control as usize].min(p.text.chars().count()) as u32;
        let at = TextPos { offset, cell: vec![], ..inside.clone() };
        let make = note_op(&o, "앞에 넣기", &at, EditCmd::MakeNote { at: at.clone(), after: None }, true);
        let drop = note_op(&o, "지우기", &at, EditCmd::DropNote { at: inside, control: None }, false);
        return Some(make.into_iter().chain(drop).collect());
    }
    if !o.len().is_multiple_of(5) {
        return None;
    }
    let _ = e.ensure_base_for_test();
    let n = e.core_for_test().document().sections[0].paragraphs.len() as u32;
    let at = |para| TextPos { section: 0, para, offset: 0, cell: vec![] };
    let open = (0..n.min(50)).find(|p| e.format_state(&at(*p), &at(*p)).is_ok_and(|f| f.no_note.is_none())).unwrap_or(0);
    let at = at(open);
    Some(note_op(&o, "없던 문서에 넣기", &at, EditCmd::MakeNote { at: at.clone(), after: None }, true).into_iter().collect())
}

#[test]
#[ignore = "각주 넣기·지우기 표본: release로 --ignored"]
fn note_makes() {
    print_ops(note_ops);
}

fn print_ops(ops: fn(Vec<u8>, bool) -> Option<Vec<NoteOp>>) {
    for (ext, hwpx) in EXTS {
        let docs: Vec<(usize, NoteOp)> = each(ext, hwpx, ops).into_iter().flat_map(|(i, v)| v.into_iter().flatten().map(move |t| (i, t))).collect();
        for op in ["앞에 넣기", "지우기", "없던 문서에 넣기"] {
            let v: Vec<&(usize, NoteOp)> = docs.iter().filter(|(_, t)| t.op == op).collect();
            let n = |f: &dyn Fn(&NoteOp) -> bool| v.iter().filter(|(_, t)| f(t)).count();
            let mut why: BTreeMap<String, usize> = BTreeMap::new();
            v.iter().filter_map(|(_, t)| t.refused.as_ref()).for_each(|w| *why.entry(w.clone()).or_default() += 1);
            let passed = n(&|t| t.restored.is_some());
            eprintln!(
                "  {op}: 해 본 것 {}, 됨 {}, 거절(먼저 말한 것/명령의 답) {why:?}, 저장 막힘 {}, 저장됨 {passed}, 막 연 화면과 다름 {}(글자 하나만 넣어도 다름 {}, 다시 조판끼리도 다름 {}), 되돌린 저장본이 받은 파일과 같음 {}, 개체 수가 달라짐 {}, 번호가 차례대로가 아님 {}, 명령에 든 시간 {}",
                v.len(), n(&|t| t.refused.is_none()), n(&|t| t.blocked.is_some()), n(&|t| t.as_opened.is_some()), n(&|t| t.plain == Some(true)),
                n(&|t| t.differs.is_some()), pct(n(&|t| t.restored == Some(true)), passed), n(&|t| t.restored.is_some() && t.objects.0 != t.objects.1), n(&|t| t.jumps > 0),
                mid_max(v.iter().filter(|(_, t)| t.refused.is_none()).map(|(_, t)| t.ms).collect())
            );
            for (i, t) in v.iter().filter(|(_, t)| t.refused.is_none()) {
                let off = t.blocked.is_some() || t.as_opened.is_some() || t.restored == Some(false) || t.objects.0 != t.objects.1 || t.jumps > 0;
                if off {
                    eprintln!("    #{i}: 막힘 {:?}, 막 연 화면 {:?}(글자 하나 {:?}, 다시 조판 {:?}), 되돌림 {:?}, 개체 {:?}, 각주 {:?}, 건너뛴 번호 {}", t.blocked, t.as_opened, t.plain, t.differs, t.restored, t.objects, t.notes, t.jumps);
                }
            }
            eprintln!("    거절된 문서 {:?}", v.iter().filter(|(_, t)| t.refused.is_some()).map(|(i, _)| *i).collect::<Vec<_>>());
        }
    }
}

// ---- 머리말·꼬리말·각주·미주 안의 모양 견주기(N5 ⑤) ----

#[derive(Default)]
struct Shapes {
    /// 머리말·꼬리말·각주·미주 안의 문단 수.
    inside: usize,
    /// 그대로 저장, 본문에 글자 하나를 넣고 저장한 결과(글자를 넣을 문단이 없으면 `None`).
    plain: Option<String>,
    typed: Option<Result<(), String>>,
    /// 글자를 넣은 저장에 든 시간과, 그 가운데 안쪽 모양을 견주는 데 든 시간(화면과 저장본을 한 번씩 걷는다).
    times: Option<(f64, f64)>,
}

fn shapes_doc(o: Vec<u8>, _hwpx: bool) -> Option<Shapes> {
    let mut e = open(&o)?;
    e.ensure_base_for_test().ok()?;
    let mut out = Shapes { inside: note_format_walk(e.core_for_test()).len(), ..Shapes::default() };
    out.plain = save_or_why(&mut e).err();
    let spots: Vec<TextPos> = (e.core_for_test().document().sections.iter().enumerate())
        .flat_map(|(s, sec)| (0..sec.paragraphs.len()).map(move |p| (s as u32, p as u32)))
        .map(|(section, para)| TextPos { section, para, offset: 0, cell: vec![] })
        .take(200)
        .collect();
    if spots.into_iter().any(|at| one(&mut e, EditCmd::InsertText { at, text: "가".into() }).is_ok()) {
        let t = Instant::now();
        let saved = save_or_why(&mut e);
        let whole = ms(t);
        if saved.is_ok() {
            let t = Instant::now();
            for _ in 0..2 {
                std::hint::black_box((note_format_walk(e.core_for_test()), note_bad_refs(e.core_for_test())));
            }
            out.times = Some((whole, ms(t)));
        }
        out.typed = Some(saved.map(drop));
    }
    Some(out)
}

#[test]
#[ignore = "저장 검증 표본: release로 --ignored"]
fn note_shapes() {
    for (ext, hwpx) in EXTS {
        let docs: Vec<(usize, Shapes)> = each(ext, hwpx, shapes_doc).into_iter().filter_map(|(i, d)| Some((i, d?))).collect();
        let with = docs.iter().filter(|(_, d)| d.inside > 0).count();
        eprintln!("  고칠 수 있는 문서 {}, 안쪽 문단이 있는 문서 {}, 안쪽 문단 {}", docs.len(), pct(with, docs.len()), docs.iter().map(|(_, d)| d.inside).sum::<usize>());
        let new = |w: &str| w.contains("NoteRefs") || w.contains("NoteFormat");
        let typed = |d: &Shapes| d.typed.clone().and_then(Result::err);
        for (what, tried, why) in [
            ("그대로 저장", docs.len(), docs.iter().filter_map(|(i, d)| Some((*i, d.plain.clone()?))).collect::<Vec<_>>()),
            ("본문 글자 하나", docs.iter().filter(|(_, d)| d.typed.is_some()).count(), docs.iter().filter_map(|(i, d)| Some((*i, typed(d)?))).collect()),
        ] {
            let more = why.iter().filter(|(_, w)| new(w)).count();
            eprintln!("  {what} {tried}: 거절 {} (안쪽 모양을 보기 전 {})", why.len(), why.len() - more);
            why.iter().for_each(|(i, w)| eprintln!("    #{i}: {w}"));
        }
        let times: Vec<(f64, f64)> = docs.iter().filter(|(_, d)| d.inside > 0).filter_map(|(_, d)| d.times).collect();
        let share = times.iter().map(|(a, b)| b * 100.0 / a).collect::<Vec<_>>();
        eprintln!(
            "  안쪽 문단이 있는 문서의 저장(가운데/최대) {}, 그 가운데 안쪽 모양 {}, 몫(%) {}",
            mid_max(times.iter().map(|t| t.0).collect()),
            mid_max(times.iter().map(|t| t.1).collect()),
            mid_max(share).replace("ms", "%")
        );
    }
}

// ---- 첫 문단이 아닌 곳에 새로 만들기 ----

fn fixture(kind: EditFixture, hwpx: bool) -> Vec<u8> {
    if hwpx { edit_fixture_hwpx(kind) } else { edit_fixture(kind) }
}

/// 구역 `s`의 문단 `p`(첫 문단이 아님) 맨 앞에 글자 `text`가 든 머리말을 놓는다. 자리는 쪽 번호와 같은 길로 만든다
/// (`engine/page_number.rs`의 `put`: 같은 크기의 "새 번호"를 넣고 컨트롤을 바꾼다).
fn put_header(core: &mut DocumentCore, s: usize, p: usize, text: char) -> Option<()> {
    let old = core.document().sections[s].paragraphs[p].clone();
    let v: Value = serde_json::from_str(&core.insert_new_number_native(s, p, 0, 1).ok()?).ok()?;
    let para = &mut core.document_mut().sections[s].paragraphs[p];
    para.control_mask = old.control_mask;
    // 머리말은 본문에서 너비가 없는데 엔진은 줄을 다시 짠다. 원래 줄을 두고 둘째 줄부터 시작만 8칸 옮긴다(`keep_lines`와 같은 뜻).
    para.line_segs = old.line_segs.clone();
    para.line_segs.iter_mut().filter(|l| l.text_start > 0).for_each(|l| l.text_start += 8);
    *para.controls.get_mut(v["controlIdx"].as_u64()? as usize)? =
        Control::Header(Box::new(Header { paragraphs: vec![Paragraph::default()], ..Header::default() }));
    core.insert_text_in_header_footer_native(s, true, 0, 0, 0, &text.to_string()).ok()?;
    // 뒤 구역은 앞 구역의 머리말을 이어받으므로 함께 다시 조판한다(`page_number::refresh`와 같다).
    (s..core.document().sections.len()).try_for_each(|k| core.refresh_section_native(k)).ok()
}

/// 몇째 쪽부터 끝까지 보이는가. 보이지 않거나 중간에 빠지면 `None`.
fn since(v: &[bool]) -> Option<usize> {
    let k = v.iter().position(|x| *x)?;
    v[k..].iter().all(|x| *x).then_some(k)
}

struct Made {
    /// 구역 첫 문단이 열려 있었나(그러면 제품은 첫 문단에 놓는다).
    first_open: bool,
    /// 머리말 감추기(쪽마다의 것, 구역 정의의 첫 쪽 것)가 문서에 있음.
    hidden: bool,
    /// 구역 첫 쪽부터 최대 다섯 쪽에 보이는가.
    screen: Vec<bool>,
    /// rhwp로 내보내 다시 연 것.
    reopened: Option<Vec<bool>>,
    /// 제품 저장 길(병합·단위 검사·검증)을 지나 다시 연 것이 화면과 같은가. 막히면 막힌 단계와 견줌.
    saved: Result<bool, String>,
    pages: (u32, u32),
    /// 놓은 문단이 첫 쪽에서 시작하는가: 고치지 않고 다시 조판만 한 뒤, 머리말을 넣은 뒤.
    stays: [bool; 2],
}

/// 구역마다: 첫 쪽에서 시작하는, 첫 문단이 아닌 첫 열린 문단에 머리말을 놓아 본다(머리말이 하나도 없는 문서만, 첫 구역).
fn make_doc(o: Vec<u8>, hwpx: bool) -> Option<Made> {
    let mut e = open(&o)?;
    let base = e.ensure_base_for_test().ok()?;
    let core = e.core_for_test();
    let secs = &core.document().sections;
    let has = |p: &Paragraph| p.controls.iter().any(|c| matches!(head_foot(c), Some((true, ..)))) || in_cells(p);
    if secs.iter().flat_map(|s| &s.paragraphs).any(has) {
        return None;
    }
    let hidden = secs.iter().any(|s| s.section_def.hide_header || hides(s, |h| h.hide_header));
    let first = page_of(core, 0, 0)?;
    // `page_number::place`와 같은 조건.
    let simple = |p: &Paragraph| p.field_ranges.iter().all(|r| r.start_char_idx > 0) && p.title_marks.is_empty() && p.orphan_field_ends.is_empty();
    let p = (1..secs[0].paragraphs.len())
        .take_while(|p| page_of(core, 0, *p) == Some(first))
        .find(|p| simple(&secs[0].paragraphs[*p]) && base.unit_open(0, *p as u32))?;
    let first_open = base.unit_open(0, 0);
    let m = mark(0);
    let see = |c: &DocumentCore| -> Vec<bool> {
        let end = c.document().sections.get(1).and_then(|_| page_of(c, 1, 0)).unwrap_or(c.page_count());
        (first..end.max(first + 1).min(first + 5)).map(|x| shows(c, x, m)).collect()
    };
    let stay = |c: &DocumentCore| page_of(c, 0, p) == Some(first);
    let core = e.core_mut_for_test();
    core.refresh_section_native(0).ok()?;
    let (pages, still) = (core.page_count(), stay(core));
    put_header(core, 0, p, m)?;
    let (screen, stays, after) = (see(core), [still, stay(core)], core.page_count());
    let reopened = export(core, hwpx).and_then(|b| DocumentCore::from_bytes(&b).ok()).map(|c| see(&c));
    // 제품 저장 길은 새로 연 문서로 본다. 고친 자리를 저장 길에 알리려고 그 문단에 글자 하나를 먼저 넣는다.
    let mut e = open(&o)?;
    let at = TextPos { section: 0, para: p as u32, offset: 0, cell: vec![] };
    e.apply(&[EditCmd::InsertText { at, text: "가".into() }], 0).ok()?;
    put_header(e.core_mut_for_test(), 0, p, m)?;
    e.after_change_for_test();
    let saved = match save_or_why(&mut e) {
        Ok(x) => Ok(DocumentCore::from_bytes(&x).is_ok_and(|c| since(&see(&c)) == since(&see(e.core_for_test())))),
        Err(at) => Err(format!("{at}에서 막힘({})", untouched(&o)?)),
    };
    Some(Made { first_open, hidden, screen, reopened, saved, pages: (pages, after), stays })
}

#[test]
#[ignore = "새로 만들기 측정: release로 --ignored"]
fn make_elsewhere() {
    for (ext, hwpx) in EXTS {
        for (name, kind) in [("세 쪽", EditFixture::Plain { pages: 3 }), ("두 구역", EditFixture::TwoSections)] {
            let m = make_doc(fixture(kind, hwpx), hwpx).expect("재기");
            eprintln!("==== {ext}: testkit {name}: 화면 {:?}, 다시 연 것 {:?}, 저장본 {:?}, 쪽 수 {:?} ====", m.screen, m.reopened, m.saved, m.pages);
        }
        let docs: Vec<(usize, Made)> = each(ext, hwpx, make_doc).into_iter().filter_map(|(i, m)| Some((i, m?))).collect();
        for (name, first_open) in [("첫 문단이 열림", true), ("첫 문단이 열리지 않음", false)] {
            for hidden in [false, true] {
                let v: Vec<&(usize, Made)> = docs.iter().filter(|(_, m)| (m.first_open, m.hidden) == (first_open, hidden)).collect();
                if v.is_empty() {
                    continue;
                }
                let n = |f: &dyn Fn(&Made) -> bool| pct(v.iter().filter(|(_, m)| f(m)).count(), v.len());
                eprintln!(
                    "  {name}, 감추기 {}: 첫 쪽에 보임 {} (놓은 문단이 첫 쪽에 남은 것 가운데 {}), 본 쪽 모두에 보임 {}, 다시 열어도 같음 {}, 저장본도 같음 {} (저장 막힘 {}), 쪽 수 그대로 {}",
                    if hidden { "있음" } else { "없음" },
                    n(&|m| m.screen[0]),
                    pct(v.iter().filter(|(_, m)| m.stays[1] && m.screen[0]).count(), v.iter().filter(|(_, m)| m.stays[1]).count()),
                    n(&|m| m.screen.iter().all(|x| *x)),
                    n(&|m| m.reopened.as_ref().is_some_and(|r| since(r) == since(&m.screen))), n(&|m| m.saved == Ok(true)),
                    n(&|m| m.saved.is_err()), n(&|m| m.pages.0 == m.pages.1)
                );
                let odd = v.iter().filter(|(_, m)| {
                    !hidden && (!m.screen.iter().all(|x| *x) || m.reopened.as_ref().is_none_or(|r| since(r) != since(&m.screen)) || m.saved != Ok(true))
                });
                for (i, m) in odd.take(20) {
                    eprintln!("    #{i}: 화면 {:?}, 다시 연 것 {:?}, 저장본 {:?}, 놓은 문단이 첫 쪽에 남음(다시 조판만, 넣은 뒤) {:?}", m.screen, m.reopened, m.saved, m.stays);
                }
            }
        }
    }
}

// ---- 제품의 명령으로 만들고 정리하기(N5 ④) ----

#[derive(Default)]
struct Tried {
    op: &'static str,
    /// `doc_zone`의 어림(만들기 `canMake`, 정리 `canArrange`, 필드 `!locked`).
    guess: bool,
    refused: Option<String>,
    /// 만든 것에 넣은 글자가 첫 쪽에 보임(만들기만).
    shown: bool,
    ms: f64,
    /// 저장이 막힌 단계와 까닭, 손대지 않은 같은 문서와의 견줌.
    blocked: Option<String>,
    /// 다시 조판한 것끼리 처음 다른 곳(`Edited`와 같다). `as_opened`가 다른 것만 본다.
    differs: Option<(&'static str, bool)>,
    /// 고친 화면 그대로와 저장본을 막 연 화면이 처음 다른 곳. 쓰는 사람이 보는 것은 이것이다.
    as_opened: Option<&'static str>,
    text_differs: bool,
    restored: Option<bool>,
}

/// 새로 연 문서에서 `act`를 하고 저장하고, 되돌리기 한 번 뒤에 다시 저장한다.
fn try_op(o: &[u8], op: &'static str, act: impl FnOnce(&mut DocEngine) -> (bool, Result<bool, String>)) -> Option<Tried> {
    let t = Instant::now();
    let mut e = open(o)?;
    let open_ms = ms(t);
    let _ = e.ensure_base_for_test();
    let body = std::env::var_os("BITGEUL_ZONE_AFTER_BODY").is_some();
    if body {
        // 고칠 수 있는 첫 본문 문단. 없으면 재지 않는다.
        let n = e.core_for_test().document().sections[0].paragraphs.len() as u32;
        let at = |para| TextPos { section: 0, para, offset: 0, cell: vec![] };
        (0..n.min(50)).find(|p| one(&mut e, EditCmd::InsertText { at: at(*p), text: "가".into() }).is_ok())?;
    }
    let t = Instant::now();
    let (guess, done) = act(&mut e);
    let mut out = Tried { op, guess, ms: ms(t), ..Tried::default() };
    if std::env::var_os("BITGEUL_ZONE_TIMES").is_some() {
        eprintln!("TIME {op}\t{open_ms:.1}\t{:.1}\t{}", out.ms, done.is_ok());
        return Some(out);
    }
    match done {
        Ok(shown) => out.shown = shown,
        Err(why) => {
            out.refused = Some(why);
            return Some(out);
        }
    }
    let saved = match save_or_why(&mut e) {
        Ok(x) => x,
        Err(why) => {
            out.blocked = Some(format!("{why}({})", untouched(o)?));
            return Some(out);
        }
    };
    let r1 = e.export_for_save().ok()?.r1.to_vec();
    let steps = 1 + usize::from(body);
    for _ in 0..steps {
        e.undo(0).ok()??;
    }
    out.restored = Some(save(&mut e).is_ok_and(|x| x == o));
    for _ in 0..steps {
        e.redo(0).ok()??;
    }
    let mut again = DocEngine::open(&saved).ok()?;
    out.text_differs = note_walk(again.core_for_test()) != note_walk(e.core_for_test());
    out.as_opened = unlike(&shown(&e), &shown(&again));
    if out.as_opened.is_some() {
        let now = drawn(&mut e);
        out.differs = unlike(&now, &drawn(&mut again)).map(|d| {
            let same = DocEngine::open(&r1).is_ok_and(|mut r| unlike(&now, &drawn(&mut r)) == Some(d));
            (d, same)
        });
    }
    Some(out)
}

fn one(e: &mut DocEngine, cmd: EditCmd) -> Result<TextPos, String> {
    let rev = e.revision();
    let r = e.apply(&[cmd], 0).map_err(|x| format!("{:?}", x.code))?;
    if e.revision() == rev { Err("할 일 없음".into()) } else { Ok(r.caret.pos) }
}

/// 문서 하나에 쓸 시간의 3분의 1이 지나면 남은 명령은 해 보지 않고 거절의 까닭에 "시간"으로 적는다.
fn try_doc(o: Vec<u8>, _hwpx: bool) -> Option<Vec<Tried>> {
    let began = Instant::now();
    let late = |op| (began.elapsed().as_secs() > doc_secs() / 3).then(|| Tried { op, refused: Some("시간".into()), ..Tried::default() });
    let e = open(&o)?;
    let secs = &e.core_for_test().document().sections;
    let mut out = Vec::new();
    for (which, make) in [(MarginKind::Header, "머리말 만들기"), (MarginKind::Footer, "꼬리말 만들기")] {
        let header = which == MarginKind::Header;
        let is = |c: &Control| head_foot(c).is_some_and(|h| h.0 == header);
        let first = secs.iter().enumerate().find_map(|(s, x)| {
            x.paragraphs.iter().enumerate().find_map(|(p, q)| q.controls.iter().position(is).map(|c| (s as u32, p as u32, c as u32)))
        });
        let Some((section, para, control)) = first else {
            if secs.iter().flat_map(|s| &s.paragraphs).any(in_cells) {
                continue;
            }
            out.extend(late(make).or_else(|| try_op(&o, make, |e| {
                let guess = e.zone_info(0, which, None).is_ok_and(|z| z.can_make);
                let made = one(e, EditCmd::MakeZone { page: 0, which, spot: None });
                let done = made.and_then(|at| one(e, EditCmd::InsertText { at, text: mark(0).to_string() }));
                (guess, done.map(|_| shows(e.core_for_test(), 0, mark(0))))
            })));
            continue;
        };
        let at = TextPos { section, para, offset: 0, cell: vec![CellStep { control, cell: 0, para: 0 }] };
        for op in ["지우기", "홀짝", "첫 쪽 감추기", "쪽 번호", "쪽 수"] {
            let at = at.clone();
            out.extend(late(op).or_else(|| try_op(&o, op, |e| {
                let page = page_of(e.core_for_test(), section as usize, para as usize).unwrap_or(0);
                let z = e.zone_info(page, which, None).ok();
                let cmd = match op {
                    "지우기" => EditCmd::DropZone { at },
                    "홀짝" => EditCmd::SplitOddEven { at, on: z.as_ref().is_none_or(|z| z.apply == Some(ApplyPages::Both)) },
                    "첫 쪽 감추기" => {
                        let on = z.as_ref().is_none_or(|z| z.first_hidden != FirstHidden::On);
                        EditCmd::HideOnFirst { section, which, on, para: None }
                    }
                    "쪽 번호" => EditCmd::InsertZoneField { at, kind: ZoneField::Page },
                    _ => EditCmd::InsertZoneField { at, kind: ZoneField::Pages },
                };
                let field = matches!(cmd, EditCmd::InsertZoneField { .. });
                (z.is_some_and(|z| if field { !z.locked } else { z.can_arrange }), one(e, cmd).map(|_| true))
            })));
        }
    }
    Some(out)
}

#[test]
#[ignore = "만들고 정리하기 표본: release로 --ignored"]
fn zone_makes() {
    for (ext, hwpx) in EXTS {
        let docs: Vec<(usize, Tried)> = each(ext, hwpx, try_doc).into_iter().flat_map(|(i, v)| v.into_iter().flatten().map(move |t| (i, t))).collect();
        for op in ["머리말 만들기", "꼬리말 만들기", "지우기", "홀짝", "첫 쪽 감추기", "쪽 번호", "쪽 수"] {
            let v: Vec<&(usize, Tried)> = docs.iter().filter(|(_, t)| t.op == op).collect();
            let n = |f: &dyn Fn(&Tried) -> bool| v.iter().filter(|(_, t)| f(t)).count();
            let done = n(&|t| t.refused.is_none());
            let mut why: BTreeMap<String, usize> = BTreeMap::new();
            v.iter().filter_map(|(_, t)| t.refused.as_ref()).for_each(|w| *why.entry(w.clone()).or_default() += 1);
            let passed = n(&|t| t.restored.is_some());
            eprintln!(
                "  {op}: 해 본 것 {}, 됨 {}, 거절 {why:?}, 저장 막힘 {}, 저장됨 {passed}, 통과했는데 연 그대로 다름 {}, 다시 조판끼리 다름 {}, 글이 다름 {}, 되돌린 저장본이 받은 파일과 같음 {}, 걸린 시간 {}",
                v.len(), pct(done, v.len()), n(&|t| t.blocked.is_some()), n(&|t| t.as_opened.is_some()), n(&|t| t.differs.is_some()), n(&|t| t.text_differs),
                pct(n(&|t| t.restored == Some(true)), passed), mid_max(v.iter().filter(|(_, t)| t.refused.is_none()).map(|(_, t)| t.ms).collect())
            );
            eprintln!("    어림이 됨인데 거절 {}, 어림이 안 됨인데 됨 {}, 1초 넘음 {}", n(&|t| t.guess && t.refused.is_some()), n(&|t| !t.guess && t.refused.is_none()), n(&|t| t.refused.is_none() && t.ms > 1000.0));
            for (i, t) in v {
                let off = t.blocked.is_some() || t.as_opened.is_some() || t.differs.is_some() || t.text_differs || t.restored == Some(false);
                if off || (t.refused.is_none() && !t.shown) {
                    eprintln!("    #{i}: 막힘 {:?}, 연 그대로 {:?}, 다시 조판끼리 {:?}, 글 다름 {}, 되돌림 {:?}, 보임 {}", t.blocked, t.as_opened, t.differs, t.text_differs, t.restored, t.shown);
                }
            }
        }
    }
}

// ---- 본문 글 고치기 ----

/// 같은 자리(4px 눈금)에 놓인 글자 수.
fn piled(d: &Drawn) -> usize {
    let mut n = 0;
    for page in d {
        let mut seen = std::collections::HashSet::new();
        n += page.iter().filter(|(t, x, y)| !t.trim().is_empty() && !seen.insert(((x / 4.0) as i64, (y / 4.0) as i64))).count();
    }
    n
}

/// 처음 화면에 있던 글자 가운데 같은 쪽 같은 높이(0.5px)에 더는 없는 것의 비율. 한 글자를 넣은 문단은 옆으로만 밀린다.
fn moved(before: &Drawn, after: &Drawn) -> f64 {
    let (mut gone, mut all) = (0, 0);
    for (p, page) in before.iter().enumerate() {
        let mut left: std::collections::HashMap<&str, Vec<f64>> = Default::default();
        after.get(p).into_iter().flatten().for_each(|(t, _, y)| left.entry(t).or_default().push(*y));
        for (t, _, y) in page.iter().filter(|g| !g.0.trim().is_empty()) {
            all += 1;
            let ys = left.entry(t).or_default();
            match ys.iter().position(|v| (v - y).abs() <= 0.5) {
                Some(i) => drop(ys.swap_remove(i)),
                None => gone += 1,
            }
        }
    }
    gone as f64 / f64::from(all.max(1))
}

/// (저장본을 연 화면과 다른 곳, 움직인 비율, 늘어난 겹친 글자, 저장본에서 늘어난 겹친 글자, 걸린 ms, 저장 바이트).
type BodyEdit = (Option<&'static str>, f64, i64, i64, f64, Vec<u8>);

/// 글을 넣어 볼 자리: 앞쪽 80문단의 본문(`cells`면 표 칸의 문단). 글이 네 글자 이상인 문단만.
fn spots(core: &DocumentCore, cells: bool) -> Vec<TextPos> {
    let long = |p: &Paragraph| p.text.chars().count() > 3;
    let paras = &core.document().sections[0].paragraphs;
    let top = |para: usize| TextPos { section: 0, para: para as u32, offset: 1, cell: vec![] };
    if !cells {
        return (0..paras.len().min(80)).filter(|p| long(&paras[*p])).map(top).collect();
    }
    let mut out = Vec::new();
    for (p, para) in paras.iter().enumerate().take(80) {
        for (k, c) in para.controls.iter().enumerate() {
            let Control::Table(t) = c else { continue };
            for (n, cell) in t.cells.iter().enumerate() {
                let hits = cell.paragraphs.iter().enumerate().filter(|(_, q)| long(q));
                out.extend(hits.map(|(q, _)| TextPos { cell: vec![CellStep { control: k as u32, cell: n as u32, para: q as u32 }], ..top(p) }));
            }
        }
    }
    out.truncate(200);
    out
}

fn body_edit(o: &[u8], text: &str, cells: bool, peel: bool) -> Option<BodyEdit> {
    let mut e = open(o)?;
    e.ensure_base_for_test().ok()?;
    let before = shown(&e);
    let full = spots(e.core_for_test(), cells);
    let (mut spent, mut done) = (0.0, false);
    for at in full {
        let kept = peel.then(|| {
            let s = &mut e.core_mut_for_test().document_mut().sections[0];
            (s.raw_stream.take(), s.raw_provenance.take())
        });
        let t = Instant::now();
        done = one(&mut e, EditCmd::InsertText { at, text: text.into() }).is_ok();
        spent = ms(t);
        if done {
            break;
        }
        if let Some((a, b)) = kept {
            let s = &mut e.core_mut_for_test().document_mut().sections[0];
            (s.raw_stream, s.raw_provenance) = (a, b);
        }
    }
    let saved = done.then(|| save(&mut e).ok())??;
    let (now, again) = (shown(&e), shown(&DocEngine::open(&saved).ok()?));
    let base = piled(&before.1) as i64;
    Some((unlike(&now, &again), moved(&before.1, &now.1), piled(&now.1) as i64 - base, piled(&again.1) as i64 - base, spent, saved))
}

/// 두 저장본에서 처음 다른 표·칸·문단: 받은 것 → 지금 / 봉인을 떼고. 표는 높이, 칸은 높이, 문단은 줄마다 (자리, 높이)를 견준다.
fn first_change(o: &[u8], a: &[u8], b: &[u8]) -> String {
    fn walk(paras: &[Paragraph], out: &mut Vec<(&'static str, Vec<i64>)>) {
        for p in paras {
            out.push(("문단", p.line_segs.iter().flat_map(|l| [l.vertical_pos as i64, l.line_height as i64]).collect()));
            for c in &p.controls {
                let Control::Table(t) = c else { continue };
                out.push(("표", vec![t.common.height as i64]));
                for c in &t.cells {
                    out.push(("칸", vec![c.height as i64]));
                    walk(&c.paragraphs, out);
                }
            }
        }
    }
    let of = |x: &[u8]| {
        let core = DocumentCore::from_bytes(x).unwrap();
        let mut out = Vec::new();
        core.document().sections.iter().for_each(|s| walk(&s.paragraphs, &mut out));
        out
    };
    let (w, x, y) = (of(o), of(a), of(b));
    let n = x.iter().zip(&y).filter(|(m, n)| m != n).count();
    match x.iter().zip(&y).position(|(m, n)| m != n) {
        Some(i) => format!("{n}곳, 첫 곳 {} {:?} → {:?} / {:?}", x[i].0, w.get(i).map(|w| &w.1), x[i].1, y[i].1),
        None => "높이와 줄은 같음".into(),
    }
}

#[test]
#[ignore = "본문 고치기 표본: release로 --ignored"]
fn body_edits() {
    for (ext, hwpx) in EXTS {
        type Pair = Option<(BodyEdit, BodyEdit, String)>;
        type Run = fn(Vec<u8>, bool) -> Pair;
        fn pair<const LONG: bool, const CELLS: bool>(o: Vec<u8>, _: bool) -> Pair {
            let text = if LONG { "가나다라 마바사 ".repeat(20) } else { "가".into() };
            let (a, b) = body_edit(&o, &text, CELLS, false).zip(body_edit(&o, &text, CELLS, true))?;
            let why = if a.5 == b.5 { String::new() } else { first_change(&o, &a.5, &b.5) };
            Some((a, b, why))
        }
        let runs: [(&str, Run); 4] =
            [("글자 하나", pair::<false, false>), ("긴 글", pair::<true, false>), ("칸에 글자 하나", pair::<false, true>), ("칸에 긴 글", pair::<true, true>)];
        for (name, run) in runs {
            let v: Vec<(usize, (BodyEdit, BodyEdit, String))> = each(ext, hwpx, run).into_iter().filter_map(|(i, x)| x.map(|x| (i, x))).collect();
            let one = |side: &str, pick: fn(&(BodyEdit, BodyEdit, String)) -> &BodyEdit| {
                let n = |f: &dyn Fn(&BodyEdit) -> bool| v.iter().filter(|(_, x)| f(pick(x))).count();
                let which: Vec<usize> = v.iter().filter(|(_, x)| pick(x).0.is_some()).map(|(i, _)| *i).take(40).collect();
                eprintln!(
                    "  {ext} {name} {side}: 저장본과 다름 {}, 1% 넘게 움직임 {}, 화면에 겹침 늘어남 {}, 저장본에 겹침 늘어남 {}, 시간 {}\n    다른 것 {which:?}",
                    pct(n(&|x| x.0.is_some()), v.len()), n(&|x| x.1 > 0.01), n(&|x| x.2 > 0), n(&|x| x.3 > 0),
                    mid_max(v.iter().map(|(_, x)| pick(x).4).collect())
                );
            };
            one("지금", |x| &x.0);
            one("봉인 떼고", |x| &x.1);
            let off: Vec<String> = v.iter().filter(|(_, x)| !x.2.is_empty()).map(|(i, x)| format!("#{i} {}", x.2)).collect();
            eprintln!("    저장 바이트가 다름 {}: {}", off.len(), off.join(", "));
        }
    }
}

// ---- 시간 ----

/// 글이 빽빽한 쪽: 긴 문단 여덟. `notes`면 그 가운데 넷에 각주를 단다.
fn dense(hwpx: bool, notes: bool) -> Vec<u8> {
    let mut core = DocumentCore::from_bytes(&edit_fixture(EditFixture::Plain { pages: 1 })).unwrap();
    for p in 0..8 {
        core.insert_text_native(0, p, 0, &"가나다라 마바사 아자차카 타파하 ".repeat(10)).unwrap();
        if notes && p % 2 == 0 {
            core.insert_footnote_native(0, p, 5).unwrap();
            let c = core.document().sections[0].paragraphs[p].controls.iter().position(|c| matches!(c, Control::Footnote(_))).unwrap();
            core.insert_text_in_footnote_native(0, p, c, 0, 2, &"각주 글이 한 줄을 채운다 ".repeat(4)).unwrap();
        }
    }
    export(&mut core, hwpx).unwrap()
}

fn letter_times(label: &str, o: &[u8]) {
    let Some(mut e) = open(o) else { return eprintln!("{label}: 고칠 수 없음") };
    let core = e.core_mut_for_test();
    let found = core.document().sections.iter().enumerate().find_map(|(s, sec)| {
        sec.paragraphs.iter().flat_map(|p| &p.controls).filter_map(head_foot).find(|h| !h.2.is_empty()).map(|h| (s, h.0, h.1))
    });
    let (s, h, a) = match found {
        Some(x) => x,
        None => {
            core.create_header_footer_native(0, true, 0).unwrap();
            (0, true, 0)
        }
    };
    let paras = core.document().sections[s].paragraphs.len();
    let (mut letter, mut laid, mut paged, mut body, mut undo) = (Vec::new(), Vec::new(), Vec::new(), Vec::new(), Vec::new());
    for _ in 0..15 {
        let t = Instant::now();
        core.insert_text_in_header_footer_native(s, h, a, 0, 0, "가").unwrap();
        letter.push(ms(t));
        // 쪽 나누기를 뺀 값과 쪽 나누기만의 값.
        core.begin_batch_native().unwrap();
        let t = Instant::now();
        core.insert_text_in_header_footer_native(s, h, a, 0, 0, "가").unwrap();
        laid.push(ms(t));
        let t = Instant::now();
        core.end_batch_native().unwrap();
        paged.push(ms(t));
        let t = Instant::now();
        core.insert_text_native(s, paras - 1, 0, "가").unwrap();
        body.push(ms(t));
        let t = Instant::now();
        core.refresh_section_native(s).unwrap();
        undo.push(ms(t));
    }
    eprintln!(
        "{label} {}쪽(그 구역 문단 {paras}, 머리말 {}): 머리말 글자 하나 {} = 쪽 나누기 뺀 것 {} + 쪽 나누기 {}; 본문 끝 문단 글자 하나 {}; 되돌리기의 다시 조판 {}",
        core.page_count(),
        if found.is_some() { "있던 것" } else { "만든 것" },
        mid_max(letter), mid_max(laid), mid_max(paged), mid_max(body), mid_max(undo)
    );
}

fn note_times(o: Vec<u8>, _hwpx: bool) -> Vec<[f64; 4]> {
    caret_times(&o, |p| p.controls.iter().any(|c| matches!(c, Control::Footnote(_))))
}

/// `want`인 문단 여덟까지의 (고친 바로 뒤 `caret_rect`, 다시 물은 `caret_rect`, 고친 바로 뒤 `hit`, 다시 물은 `hit`) 시간.
fn caret_times(o: &[u8], want: impl Fn(&Paragraph) -> bool) -> Vec<[f64; 4]> {
    let Some(mut e) = open(o) else { return Vec::new() };
    let mut at: Vec<TextPos> = Vec::new();
    for (s, sec) in e.core_for_test().document().sections.iter().enumerate() {
        for (p, para) in sec.paragraphs.iter().enumerate() {
            if want(para) {
                let offset = para.text.chars().count() as u32;
                at.push(TextPos { section: s as u32, para: p as u32, offset, cell: vec![] });
            }
        }
    }
    at.truncate(8);
    let mut out = Vec::new();
    for pos in at {
        // 쪽 그림 나무의 곳간을 비운다(고친 바로 뒤와 같은 상태).
        let clear = |e: &mut DocEngine| {
            let _ = e.core_mut_for_test().refresh_section_native(pos.section as usize);
            e.after_change_for_test();
        };
        clear(&mut e);
        let t = Instant::now();
        let Ok(Some(r)) = e.caret_rect(&pos) else { continue };
        let cold = ms(t);
        let t = Instant::now();
        let _ = e.caret_rect(&pos);
        let warm = ms(t);
        let (x, y) = (r.x, r.y + r.height / 2.0);
        clear(&mut e);
        let t = Instant::now();
        let _ = e.hit(r.page, x, y);
        let hit_cold = ms(t);
        let t = Instant::now();
        let _ = e.hit(r.page, x, y);
        out.push([cold, warm, hit_cold, ms(t)]);
    }
    out
}

fn print_notes(label: &str, v: &[[f64; 4]]) {
    let col = |k: usize| v.iter().map(|x| x[k]).collect::<Vec<_>>();
    let slow = |k: usize| pct(v.iter().filter(|x| x[k] > 5.0).count(), v.len());
    eprintln!("{label}: 문단 {}개(가운데 값/가장 큰 값)", v.len());
    for (k, name) in ["caret_rect 고친 바로 뒤", "caret_rect 다시", "hit 고친 바로 뒤", "hit 다시"].iter().enumerate() {
        eprintln!("  {name} {}, 5ms 넘음 {}", mid_max(col(k)), slow(k));
    }
}

#[test]
#[ignore = "시간 측정: release로 --ignored"]
fn zone_times() {
    letter_times("testkit hwp", &hwp_fixture(120));
    letter_times("testkit hwpx", &hwpx_fixture(120));
    for item in std::env::var("BITGEUL_LATENCY_PICK").unwrap_or_default().split(',') {
        let Some((ext, idx)) = item.split_once(':') else { continue };
        if let Some((_, p)) = corpus(ext).into_iter().find(|(i, _)| idx.parse() == Ok(*i)) {
            letter_times(&format!("{ext} #{idx}"), &std::fs::read(p).unwrap());
        }
    }
    for (ext, hwpx) in EXTS {
        print_notes(&format!("testkit 빽빽한 쪽, 각주 넷 {ext}"), &note_times(dense(hwpx, true), hwpx));
        print_notes(&format!("testkit 빽빽한 쪽, 각주 없음 {ext}"), &caret_times(&dense(hwpx, false), |_| true));
        let all: Vec<[f64; 4]> = each(ext, hwpx, note_times).into_iter().flat_map(|(_, v)| v).collect();
        print_notes(&format!("표본의 각주가 든 문단 {ext}"), &all);
    }
}

// ---- 글상자의 글을 열기 전에 재기 ----

/// 그리기 개체의 글상자들(묶음이면 rhwp의 순번 차례)의 문단 목록과 목록 속성.
fn boxes_of(c: &Control) -> Vec<(&[Paragraph], u32)> {
    let Control::Shape(s) = c else { return Vec::new() };
    (0..s.textbox_shape_count())
        .filter_map(|i| s.textbox_shape_at(i)?.drawing()?.text_box.as_ref())
        .map(|t| (&t.paragraphs[..], t.list_attr))
        .collect()
}

fn tree_of(u: &[u8], hwpx: bool) -> Option<Node> {
    if hwpx { hwpx_tree(std::str::from_utf8(u).ok()?) } else { hwp_tree(u) }
}

fn own_bytes(u: &[u8], n: &Node) -> Vec<u8> {
    n.own().flat_map(|r| u[r.clone()].iter().copied()).collect()
}

#[derive(Debug, Default)]
struct BoxState {
    group: bool,
    state: u8,
    vertical: bool,
    tables: bool,
    objects: bool,
    /// 나무와 모형의 그리기 개체 수가 같고 이 개체의 글상자 목록 수·문단 수도 같다.
    paired: bool,
    /// 원본과 R0'에서: 개체 자기 부분, 목록 머리, (자기 글이 같은 문단, 문단).
    own: bool,
    paras: (usize, usize),
    /// 첫 글상자 첫 문단에 글자를 넣은 R1과 R0': 개체 자기 부분, 목록 머리가 같다. 넣지 못하면 None.
    kept: Option<(bool, bool)>,
    other: bool,
}

fn box_states(o: Vec<u8>, hwpx: bool) -> Option<Vec<BoxState>> {
    let mut e = open(&o)?;
    e.keep_r0_for_test();
    let base = e.ensure_base_for_test().ok();
    let ou = unit_bytes(&o, hwpx)?;
    let r0 = e.r0_for_test().and_then(|x| unit_bytes(x, hwpx));
    let mut spots = Vec::new();
    let mut out = Vec::new();
    for (s, sec) in e.core_for_test().document().sections.iter().enumerate() {
        for (p, para) in sec.paragraphs.iter().enumerate() {
            let draws: Vec<usize> = (0..para.controls.len()).filter(|&c| matches!(para.controls[c], Control::Shape(_) | Control::Picture(_))).collect();
            for (nth, &c) in draws.iter().enumerate() {
                let boxes = boxes_of(&para.controls[c]);
                if boxes.is_empty() {
                    continue;
                }
                let all = || boxes.iter().flat_map(|b| b.0).flat_map(|q| &q.controls);
                let mut b = BoxState {
                    group: matches!(&para.controls[c], Control::Shape(s) if matches!(**s, rhwp::model::shape::ShapeObject::Group(_))),
                    state: 2,
                    vertical: boxes.iter().any(|x| x.1 & 7 != 0),
                    tables: all().any(|c| matches!(c, Control::Table(_))),
                    objects: all().any(|c| matches!(c, Control::Picture(_) | Control::Shape(_) | Control::Equation(_) | Control::Form(_))),
                    ..BoxState::default()
                };
                b.state = match base.as_ref().map(|x| x.unit_lock(s as u32, p as u32)) {
                    Some(UnitLock::Open) => 0,
                    Some(UnitLock::Inner(_)) => 1,
                    _ => 2,
                };
                let mut look = || {
                    let (x, y) = (ou.get(s)?.get(p)?, r0.as_ref()?.get(s)?.get(p)?);
                    let (ot, bt) = (tree_of(x, hwpx)?, tree_of(y, hwpx)?);
                    let find = |t: &Node| -> Option<Node> {
                        let v: Vec<&Node> = t.children().filter(|n| n.is_drawing()).collect();
                        (v.len() == draws.len()).then(|| v[nth].clone())
                    };
                    let (on, bn) = (find(&ot)?, find(&bt)?);
                    // hwp 개체의 캡션 목록은 앞에 온다: 글상자 목록은 뒤의 `boxes`개다.
                    let lists = |n: &Node| -> Option<Vec<Node>> {
                        let v: Vec<Node> = n.children().filter(|l| !l.caption).cloned().collect();
                        let v = v[v.len().checked_sub(boxes.len())?..].to_vec();
                        v.iter().zip(&boxes).all(|(l, b)| l.children().count() == b.0.len()).then_some(v)
                    };
                    let (ol, bl) = (lists(&on)?, lists(&bn)?);
                    b.paired = true;
                    b.own = same_node(&own_bytes(x, &on), &own_bytes(y, &bn), hwpx);
                    for (m, n) in ol.iter().flat_map(|l| l.children()).zip(bl.iter().flat_map(|l| l.children())) {
                        b.paras.1 += 1;
                        b.paras.0 += usize::from(same_node(&own_bytes(x, m), &own_bytes(y, n), hwpx));
                    }
                    Some(())
                };
                let _ = look();
                spots.push((s, p, c, nth, draws.len(), out.len()));
                out.push(b);
            }
        }
    }
    let r0 = r0?;
    for (s, p, c, nth, n, i) in spots {
        let core = e.core_mut_for_test();
        if core.insert_text_in_cell_by_path(s, p, &[(c, 0, 0)], 0, "가").is_err() {
            continue;
        }
        let r1 = e.export_for_save().ok().and_then(|x| unit_bytes(&x.r1, hwpx));
        let _ = e.core_mut_for_test().delete_text_in_cell_by_path(s, p, &[(c, 0, 0)], 0, 1);
        let look = || {
            let r1 = r1?;
            let (y, z) = (r0.get(s)?.get(p)?, r1.get(s)?.get(p)?);
            let (bt, rt) = (tree_of(y, hwpx)?, tree_of(z, hwpx)?);
            let find = |t: &Node| -> Option<Node> {
                let v: Vec<&Node> = t.children().filter(|x| x.is_drawing()).collect();
                (v.len() == n).then(|| v[nth].clone())
            };
            let (bn, rn) = (find(&bt)?, find(&rt)?);
            let own = own_bytes(y, &bn) == own_bytes(z, &rn);
            let heads = |u: &[u8], n: &Node| -> Vec<Vec<u8>> { n.children().map(|l| own_bytes(u, l)).collect() };
            out[i].other = r0.iter().flatten().zip(r1.iter().flatten()).filter(|(a, b)| a != b).count() > 1;
            out[i].kept = Some((own, heads(y, &bn) == heads(z, &rn)));
            Some(())
        };
        let _ = look();
    }
    Some(out)
}

#[test]
#[ignore = "글상자 측정: release로 --ignored"]
fn box_ratios() {
    for (ext, hwpx) in EXTS {
        let docs: Vec<(usize, Vec<BoxState>)> = each(ext, hwpx, box_states).into_iter().filter_map(|(i, d)| Some((i, d.filter(|v| !v.is_empty())?))).collect();
        for group in [false, true] {
            let all: Vec<(usize, &BoxState)> = docs.iter().flat_map(|(i, v)| v.iter().map(move |b| (*i, b))).filter(|(_, b)| b.group == group).collect();
            let n = |f: &dyn Fn(&BoxState) -> bool| {
                let v: Vec<usize> = all.iter().filter(|(_, b)| f(b)).map(|(i, _)| *i).collect();
                format!("{}개/{}문서", v.len(), v.iter().collect::<BTreeSet<_>>().len())
            };
            eprintln!("  {} 전체 {}", if group { "묶음" } else { "홑" }, n(&|_| true));
            for (k, name) in ["열림", "안쪽만", "잠김"].iter().enumerate() {
                let k = k as u8;
                eprintln!("    {name}: {} / 세로 {} / 표 {} / 개체 {}", n(&|b| b.state == k), n(&|b| b.state == k && b.vertical), n(&|b| b.state == k && b.tables), n(&|b| b.state == k && b.objects));
                eprintln!(
                    "      짝 {}, 자기 부분 같음 {}, 모든 문단 같음 {}, 어느 문단 같음 {}",
                    n(&|b| b.state == k && b.paired),
                    n(&|b| b.state == k && b.paired && b.own),
                    n(&|b| b.state == k && b.paired && b.paras.0 == b.paras.1),
                    n(&|b| b.state == k && b.paired && b.paras.0 > 0)
                );
                eprintln!(
                    "      글을 넣어 봄 {}, 개체 자기 부분 그대로 {}, 목록 머리 그대로 {}, 다른 단위도 달라짐 {}",
                    n(&|b| b.state == k && b.kept.is_some()),
                    n(&|b| b.state == k && b.kept.is_some_and(|x| x.0)),
                    n(&|b| b.state == k && b.kept.is_some_and(|x| x.1)),
                    n(&|b| b.state == k && b.other)
                );
            }
        }
        for (i, v) in &docs {
            for b in v.iter().filter(|b| b.kept.is_some_and(|k| !k.0 || !k.1) || (!b.paired && b.state < 2)) {
                eprintln!("    #{i}: {b:?}");
            }
        }
    }
}

// ---- 본문에 붙은 글상자의 글 고치기 ----

const BOX_KINDS: [&str; 3] = ["홑 글상자", "묶음 안 글상자", "글상자 안 표 칸"];
type BoxAct = fn(TextPos, TextPos) -> Vec<EditCmd>;
const BOX_ACTS: [(&str, BoxAct); 3] = [("글자", box_letter), ("긴 글", box_long), ("모양", box_shape)];

fn box_letter(start: TextPos, end: TextPos) -> Vec<EditCmd> {
    vec![EditCmd::InsertText { at: TextPos { offset: end.offset.min(1), ..start }, text: "가".into() }]
}

fn box_long(start: TextPos, end: TextPos) -> Vec<EditCmd> {
    let long = "상자가 좁으면 줄이 늘고 넘친다 ".repeat(6);
    let at = TextPos { offset: end.offset.min(1), ..start };
    let cut = TextPos { offset: at.offset + 5, ..at.clone() };
    vec![EditCmd::InsertText { at, text: long }, EditCmd::SplitParagraph { at: cut }]
}

fn box_shape(start: TextPos, end: TextPos) -> Vec<EditCmd> {
    let at = TextPos { offset: end.offset.min(1), ..start };
    let to = TextPos { offset: at.offset + 1, ..at.clone() };
    let props = CharProps { bold: Some(true), size: Some(1730), ..CharProps::default() };
    let center = ParaProps { align: Some(Align::Center), ..ParaProps::default() };
    vec![
        EditCmd::InsertText { at: at.clone(), text: "가".into() },
        EditCmd::FormatChars { start: at.clone(), end: to, props },
        EditCmd::FormatParas { start: at.clone(), end: at, props: center },
    ]
}

/// 문서 하나에서 종류마다 고쳐 볼 자리의 수. 더 많으면 처음부터 끝까지 고르게 고른다.
const BOX_MOST: usize = 12;

/// 그 종류의 글상자(칸)의 첫 문단. `BOX_MOST`개까지.
fn box_spots(core: &DocumentCore, kind: usize) -> Vec<Spot> {
    let mut out = Vec::new();
    let mut push = |at: (usize, usize), cell: Vec<CellStep>, p: &Paragraph| {
        let start = TextPos { section: at.0 as u32, para: at.1 as u32, offset: 0, cell };
        out.push((start.clone(), TextPos { offset: p.text.chars().count() as u32, ..start }));
    };
    let step = |control: usize, cell: usize, para: usize| CellStep { control: control as u32, cell: cell as u32, para: para as u32 };
    for (s, sec) in core.document().sections.iter().enumerate() {
        for (p, para) in sec.paragraphs.iter().enumerate() {
            for (c, ctrl) in para.controls.iter().enumerate() {
                let group = matches!(ctrl, Control::Shape(s) if matches!(**s, rhwp::model::shape::ShapeObject::Group(_)));
                for (b, (paras, _)) in boxes_of(ctrl).into_iter().enumerate() {
                    if kind < 2 && group == (kind == 1) && !paras.is_empty() {
                        push((s, p), vec![step(c, b, 0)], &paras[0]);
                    }
                    for (q, inner) in paras.iter().enumerate().filter(|_| kind == 2) {
                        for (t, x) in inner.controls.iter().enumerate() {
                            let Control::Table(table) = x else { continue };
                            for (k, cell) in table.cells.iter().enumerate().filter(|(_, c)| !c.paragraphs.is_empty()) {
                                push((s, p), vec![step(c, b, q), step(t, k, 0)], &cell.paragraphs[0]);
                            }
                        }
                    }
                }
            }
        }
    }
    let step = out.len().div_ceil(BOX_MOST).max(1);
    out.into_iter().step_by(step).collect()
}

/// 커서 네모가 있는 자리, 그 네모를 누르면 같은 문단으로 가는 자리.
fn box_presses(o: &[u8], kind: usize) -> Option<(usize, usize, usize)> {
    let mut e = open(o)?;
    let spots = box_spots(e.core_for_test(), kind);
    let (mut shown, mut pressed) = (0, 0);
    for (at, _) in &spots {
        let Ok(Some(r)) = e.caret_rect(at) else { continue };
        shown += 1;
        let hit = e.hit(r.page, r.x + 0.5, r.y + r.height / 2.0);
        pressed += usize::from(hit.is_ok_and(|h| h.is_some_and(|h| h.pos.para == at.para && h.pos.cell == at.cell)));
    }
    Some((spots.len(), shown, pressed))
}

/// 문서에 종류마다 글상자(칸)가 있는가.
fn box_kinds(o: Vec<u8>, _hwpx: bool) -> [bool; 3] {
    DocEngine::open(&o).map_or([false; 3], |e| [0, 1, 2].map(|k| !box_spots(e.core_for_test(), k).is_empty()))
}

fn box_doc<const K: usize, const A: usize>(o: Vec<u8>, _hwpx: bool) -> Option<(Edited, (usize, usize, usize))> {
    let done = edit_spots(&o, |e| box_spots(e.core_for_test(), K), BOX_ACTS[A].1)?;
    Some((done, if A == 0 { box_presses(&o, K)? } else { (0, 0, 0) }))
}

#[test]
#[ignore = "글상자 고치기 표본: release로 --ignored"]
fn box_edits() {
    type Doc = fn(Vec<u8>, bool) -> Option<(Edited, (usize, usize, usize))>;
    let all: [[Doc; 3]; 3] = [
        [box_doc::<0, 0>, box_doc::<0, 1>, box_doc::<0, 2>],
        [box_doc::<1, 0>, box_doc::<1, 1>, box_doc::<1, 2>],
        [box_doc::<2, 0>, box_doc::<2, 1>, box_doc::<2, 2>],
    ];
    let only = std::env::var("BITGEUL_BOX_ONLY").ok();
    // 종류마다 그런 글상자가 있는 문서만 돌린다. 시간을 넘긴 문서는 다음 고침에서 뺀다(그 실이 남아 다른 문서까지 느려진다).
    let mut left = EXTS.map(|(ext, hwpx)| each(ext, hwpx, box_kinds).into_iter().collect::<BTreeMap<_, _>>());
    for (k, row) in all.iter().enumerate() {
        for (a, doc) in row.iter().enumerate() {
            if only.as_ref().is_some_and(|x| *x != format!("{k}/{a}")) {
                continue;
            }
            for ((ext, hwpx), left) in EXTS.into_iter().zip(&mut left) {
                eprintln!("== {} {} {ext}", BOX_KINDS[k], BOX_ACTS[a].0);
                let docs = each_of(ext, hwpx, |i| left.get(&i).is_some_and(|has| has[k]), *doc);
                let done: BTreeSet<usize> = docs.iter().map(|d| d.0).collect();
                left.retain(|i, has| !has[k] || done.contains(i));
                let docs: Vec<_> = docs.into_iter().filter_map(|(i, d)| Some((i, d?))).collect();
                if a == 0 {
                    let sum = |f: fn(&(usize, usize, usize)) -> usize| docs.iter().map(|(_, (_, p))| f(p)).sum::<usize>();
                    eprintln!("  자리 {}, 커서 네모가 있음 {}, 그 네모를 누르면 그 자리 {}", sum(|p| p.0), sum(|p| p.1), sum(|p| p.2));
                }
                print_docs(BOX_KINDS[k], &docs.into_iter().map(|(i, (d, _))| (i, d)).collect::<Vec<_>>());
            }
        }
    }
}

// ---- 모두 바꾸기 ----

/// 문단 자리(글자 0), 글, [컨트롤마다의 글자 자리, `edges`].
type LaidPara = (TextPos, String, [Vec<usize>; 2]);
type Laid = Vec<LaidPara>;

/// 캡션을 뺀 모든 문단(표 칸, 머리말·꼬리말, 각주·미주, 글상자 안까지).
fn laid(core: &DocumentCore) -> Laid {
    fn walk(at: TextPos, p: &Paragraph, out: &mut Laid) {
        for (c, ctrl) in p.controls.iter().enumerate() {
            let lists: Vec<(&[Paragraph], u32)> = match ctrl {
                Control::Table(t) => t.cells.iter().zip(0..).map(|(c, i)| (&c.paragraphs[..], i)).collect(),
                Control::Footnote(n) => vec![(&n.paragraphs, 0)],
                Control::Endnote(n) => vec![(&n.paragraphs, 0)],
                Control::Shape(_) => boxes_of(ctrl).into_iter().zip(0..).map(|((p, _), i)| (p, i)).collect(),
                _ => head_foot(ctrl).map(|h| (h.2, 0)).into_iter().collect(),
            };
            for (paras, cell) in lists {
                for (q, para) in paras.iter().zip(0..) {
                    let mut inner = at.clone();
                    inner.cell.push(CellStep { control: c as u32, cell, para });
                    walk(inner, q, out);
                }
            }
        }
        out.push((at, p.text.clone(), [p.control_text_positions(), edges(p)]));
    }
    let mut out = Vec::new();
    for (sec, section) in core.document().sections.iter().zip(0..) {
        sec.paragraphs.iter().zip(0..).for_each(|(p, para)| walk(TextPos { section, para, offset: 0, cell: Vec::new() }, p, &mut out));
    }
    out
}

/// 필드 범위의 처음과 끝, 형광펜 표시의 자리.
fn edges(p: &Paragraph) -> Vec<usize> {
    let fields = p.field_ranges.iter().flat_map(|f| [f.start_char_idx, f.end_char_idx]);
    fields.chain(p.markpen_marks.iter().map(|m| m.char_idx)).collect()
}

/// 찾은 곳을 모두 `new`로 바꾸면 되어야 할 글과 자리들.
fn wanted(before: &Laid, found: &[FindMatch], new: &str) -> Laid {
    let mut spots: BTreeMap<String, Vec<(usize, usize)>> = BTreeMap::new();
    let key = |p: &TextPos| format!("{:?}", TextPos { offset: 0, ..p.clone() });
    found.iter().for_each(|m| spots.entry(key(&m.start)).or_default().push((m.start.offset as usize, m.end.offset as usize)));
    let n = new.chars().count();
    before
        .iter()
        .map(|(at, text, places)| {
            let (mut text, mut places) = (text.chars().collect::<Vec<_>>(), places.clone());
            for &(a, b) in spots.get(&key(at)).into_iter().flatten().rev() {
                text.splice(a..b, new.chars());
                places.iter_mut().flatten().filter(|x| **x > a).for_each(|x| *x = a + n + x.saturating_sub(b));
            }
            (at.clone(), text.into_iter().collect(), places)
        })
        .collect()
}

#[derive(Default)]
struct Replaced {
    /// 그릇마다 (찾은 곳, 잠긴 곳). 보기만 문서의 것은 넣지 않는다.
    zones: BTreeMap<String, (usize, usize)>,
    /// 잠긴 곳(그릇마다 앞 스물)을 하나씩 바꿔 본 답.
    whys: BTreeMap<String, usize>,
    /// 어느 쪽에도 안 보이는 머리말·꼬리말의 찾은 곳.
    hidden: usize,
    view_only: bool,
    done: usize,
    /// 묶음이 통째로 거절된 까닭.
    refused: Option<String>,
    /// 글이 뜻과 다른 문단, 컨트롤 자리가 뜻과 다른 문단, 필드와 형광펜의 자리가 뜻과 다른 문단.
    off: [usize; 3],
    /// 필드나 형광펜의 처음이나 끝에 닿은 바꾼 곳.
    beside: usize,
    objects: (usize, usize),
    blocked: Option<String>,
    as_opened: Option<&'static str>,
    differs: Option<&'static str>,
    restored: Option<bool>,
    /// 되돌린 뒤 바꿨던 문단에 한 글자를 더 친 저장본이, 새로 연 문서에 같은 글자를 친 것과 같은가.
    typed: Option<bool>,
    /// 되돌린 뒤 다시 찾은 것이 처음과 같은가.
    found_again: bool,
    /// 묶음 빈칸이나 고정폭 빈칸이 있는가.
    spaces: bool,
    /// 첫 찾기, 다시 찾기, 바꾸기, 되돌리기(ms).
    times: [f64; 4],
}

fn replace_doc(o: Vec<u8>, _hwpx: bool) -> Option<Replaced> {
    const NEW: &str = "빛글";
    let mut e = open(&o)?;
    let mut out = Replaced::default();
    let t = Instant::now();
    e.find("이").ok()?;
    out.times[0] = ms(t);
    if !e.editability().editable {
        return Some(Replaced { view_only: true, ..out });
    }
    let best = ["이", "의", "가", "1", "a", " "]
        .into_iter()
        .filter_map(|q| Some((q, e.find(q).ok()?)))
        .max_by_key(|(_, r)| (r.matches.iter().filter(|m| m.zone.is_some() && !m.locked).count(), r.total))?;
    let t = Instant::now();
    let r = e.find(best.0).ok()?;
    out.times[1] = ms(t);
    let before = laid(e.core_for_test());
    out.spaces = before.iter().any(|(_, t, _)| t.contains(['\u{a0}', '\u{2007}']));
    let cmd = |m: &FindMatch| EditCmd::ReplaceRange { start: m.start.clone(), end: m.end.clone(), text: NEW.into(), expect: m.text.clone() };
    for m in &r.matches {
        let name = m.zone.map_or("본문".to_string(), |z| format!("{z:?}"));
        let z = out.zones.entry(name.clone()).or_default();
        z.0 += 1;
        out.hidden += usize::from(m.hidden);
        if m.locked {
            z.1 += 1;
            if z.1 <= 20 {
                let why = match e.apply(&[cmd(m)], 0) {
                    Ok(_) => {
                        e.undo(0).ok()??;
                        "바뀜(잘못 잠갔음)".into()
                    }
                    Err(x) => format!("{:?}", x.code),
                };
                *out.whys.entry(format!("{name} {why}")).or_default() += 1;
            }
        }
    }
    let picked: Vec<FindMatch> = r.matches.iter().filter(|m| !m.locked).cloned().collect();
    if picked.is_empty() {
        return Some(out);
    }
    out.objects.0 = whole_objects(&e);
    let cmds: Vec<EditCmd> = picked.iter().rev().map(cmd).collect();
    let t = Instant::now();
    if let Err(x) = e.apply(&cmds, 100_000) {
        out.refused = Some(format!("{:?}", x.code));
        return Some(out);
    }
    out.times[2] = ms(t);
    out.done = picked.len();
    let after = laid(e.core_for_test());
    let want = wanted(&before, &picked, NEW);
    let differ = |f: fn(&LaidPara, &LaidPara) -> bool| after.iter().zip(&want).filter(|(a, b)| f(a, b)).count();
    out.off = [
        after.len().abs_diff(want.len()) + differ(|a, b| (&a.0, &a.1) != (&b.0, &b.1)),
        differ(|a, b| a.2[0] != b.2[0]),
        differ(|a, b| a.2[1] != b.2[1]),
    ];
    let edges: BTreeMap<String, &Vec<usize>> = before.iter().filter(|p| !p.2[1].is_empty()).map(|p| (format!("{:?}", p.0), &p.2[1])).collect();
    let para = |m: &FindMatch| TextPos { offset: 0, ..m.start.clone() };
    let touching = |m: &&FindMatch| edges.get(&format!("{:?}", para(m))).is_some_and(|e| e.iter().any(|&x| m.start.offset as usize <= x && x <= m.end.offset as usize));
    out.beside = picked.iter().filter(touching).count();
    out.objects.1 = whole_objects(&e);
    let saved = save_or_why(&mut e);
    let screen = shown(&e);
    let t = Instant::now();
    e.undo(0).ok()??;
    out.times[3] = ms(t);
    out.restored = Some(save(&mut e).is_ok_and(|x| x == o) && laid(e.core_for_test()) == before);
    let again = e.find(best.0).ok()?;
    out.found_again = (again.total, &again.matches) == (r.total, &r.matches);
    match saved {
        Err(why) => out.blocked = Some(format!("{why}({})", untouched(&o)?)),
        Ok(x) => {
            let mut saved = DocEngine::open(&x).ok()?;
            out.as_opened = unlike(&screen, &shown(&saved));
            if out.as_opened.is_some() {
                e.redo(0).ok()??;
                out.differs = unlike(&drawn(&mut e), &drawn(&mut saved));
                e.undo(0).ok()??;
            }
        }
    }
    let spot = picked.iter().find(touching).unwrap_or(&picked[0]).start.clone();
    let typed = |e: &mut DocEngine| {
        e.apply(&[EditCmd::InsertText { at: spot.clone(), text: "더".into() }], 200_000).map_err(|x| format!("{:?}", x.code))?;
        save_or_why(e)
    };
    out.typed = Some(typed(&mut e) == typed(&mut open(&o)?));
    Some(out)
}

#[test]
#[ignore = "모두 바꾸기 표본: release로 --ignored"]
fn replace_all() {
    for (ext, hwpx) in EXTS {
        let docs: Vec<(usize, Replaced)> = each(ext, hwpx, replace_doc).into_iter().filter_map(|(i, d)| Some((i, d?))).collect();
        let n = |f: fn(&Replaced) -> bool| docs.iter().filter(|(_, d)| f(d)).count();
        let list = |f: fn(&Replaced) -> bool| docs.iter().filter(|(_, d)| f(d)).map(|(i, _)| *i).collect::<Vec<_>>();
        let done = n(|d| d.done > 0);
        eprintln!("  열린 문서 {}, 보기만 {}, 바꾼 문서 {done}, 바꾼 곳 {}", docs.len(), n(|d| d.view_only), docs.iter().map(|(_, d)| d.done).sum::<usize>());
        let (mut zones, mut whys) = (BTreeMap::<&str, (usize, usize)>::new(), BTreeMap::<&str, usize>::new());
        for (_, d) in &docs {
            for (k, v) in &d.zones {
                let z = zones.entry(k).or_default();
                *z = (z.0 + v.0, z.1 + v.1);
            }
            d.whys.iter().for_each(|(k, v)| *whys.entry(k).or_default() += v);
        }
        eprintln!("  그릇마다 (찾은 곳, 잠긴 곳) {zones:?}\n  잠긴 까닭 {whys:?}");
        eprintln!("  안 보이는 머리말의 찾은 곳 {}, 있는 문서 {}", docs.iter().map(|(_, d)| d.hidden).sum::<usize>(), n(|d| d.hidden > 0));
        eprintln!("  묶음·고정폭 빈칸이 있는 문서 {}, 2,000곳을 넘긴 문서 {}", n(|d| d.spaces), n(|d| d.done >= FIND_MAX_MATCHES));
        let refused: Vec<_> = docs.iter().filter_map(|(i, d)| Some((*i, d.refused.as_ref()?))).collect();
        eprintln!("  묶음이 통째로 거절된 문서 {refused:?}");
        eprintln!("  뜻과 다른 글 {:?}, 뜻과 다른 컨트롤 자리 {:?}, 필드·형광펜 자리 {:?}", list(|d| d.off[0] > 0), list(|d| d.off[1] > 0), list(|d| d.off[2] > 0));
        eprintln!("  필드·형광펜 끝에 닿은 바꾼 곳 {}, 있는 문서 {}", docs.iter().map(|(_, d)| d.beside).sum::<usize>(), n(|d| d.beside > 0));
        let fewer: Vec<_> = docs.iter().filter(|(_, d)| d.objects.1 < d.objects.0 && d.done > 0).map(|(i, d)| (*i, d.objects)).collect();
        eprintln!("  그려진 개체가 준 문서 {fewer:?}");
        let blocked: Vec<_> = docs.iter().filter_map(|(i, d)| Some((*i, d.blocked.as_ref()?))).collect();
        eprintln!("  저장이 막힌 문서 {} {blocked:?}", blocked.len());
        eprintln!("  연 그대로 다름 {}, 다시 조판끼리도 다름 {:?}", n(|d| d.as_opened.is_some()), list(|d| d.differs.is_some()));
        eprintln!("  되돌린 저장본이 받은 파일과 같음 {}, 아닌 것 {:?}", pct(n(|d| d.restored == Some(true)), done), list(|d| d.restored == Some(false)));
        eprintln!("  되돌린 뒤 한 글자 더 친 저장본이 처음부터 친 것과 다름 {:?}", list(|d| d.typed == Some(false)));
        eprintln!("  되돌린 뒤 찾은 것이 처음과 다름 {:?}", list(|d| d.restored.is_some() && !d.found_again));
        let time = |k: usize| mid_max(docs.iter().filter(|(_, d)| d.done > 0).map(|(_, d)| d.times[k]).collect());
        eprintln!("  첫 찾기 {}, 찾기 {}, 바꾸기 {}, 되돌리기 {}", time(0), time(1), time(2), time(3));
    }
}
