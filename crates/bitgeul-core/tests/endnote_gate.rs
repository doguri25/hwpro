//! 미주 재기(미주 조각 0): 이미 있는 미주의 글을 고치는 길을 열기 전에 표본에서 숫자만 뽑는다. 통과·실패를 가르지 않는다.
//!
//! `BITGEUL_CORPUS_DIR=<폴더> cargo test -p bitgeul-core --all-features --test endnote_gate -- --ignored --nocapture <이름>`
//!
//! 엔진은 아직 미주 자리를 거절하므로(`zone::locate`) 고치는 것은 rhwp의 각주 글 함수를 바로 불러 해 본다. 그 앞뒤로 하는 일은 각주의 길과
//! 같다: 묶음 동안 봉인을 떼고(`DocEngine::begin_batch`), 저장본에 남지 않을 줄을 비우고(`zone_edit::as_saved`), 저장할 때 구역의 편집
//! 지도를 적고, 되돌릴 때는 고치기 전 문단 목록을 도로 놓는다.
//!
//! - `endnote_shape`: 미주가 있는 문서의 갈래(놓이는 곳, 구역 수, 그려지는 단 수, 원래 구역과 그리는 곳의 폭), 개체 없는 문단, 잠긴 본문
//!   문단, 칸·글상자 안의 미주, 원본 번호와 우리 셈.
//! - `endnote_edits`: 미주 문단에 글자 하나, 줄이 느는 긴 글, 문단 나누기를 하고 움직인 글자와 저장, 다시 연 화면, 되돌린 것을 본다.
//! - `endnote_times`(release로): 글자 하나에 걸리는 시간. 본문에 글자를 넣는 시간과 견준다.
//!
//! 환경 변수: `BITGEUL_CORPUS_DIR`(없으면 통과), `BITGEUL_CORPUS_PICK`(`hwp:3,hwpx:*`), `BITGEUL_CORPUS_SHARD`(`k/n`),
//! `BITGEUL_CORPUS_DOC_SECS`(기본 600), `BITGEUL_ENDNOTE_SPOTS`(문서마다 고칠 문단 수, 기본 3), `BITGEUL_ENDNOTE_OPS`(`글자,긴 글,나누기`),
//! `BITGEUL_ENDNOTE_SHIFT=1`(고친 문단의 높이가 달라진 만큼 같은 미주의 뒤 문단을 민다),
//! `BITGEUL_ENDNOTE_FOLD=1`(rhwp가 미주의 줄을 원래 구역의 본문 폭으로 접으므로, 고치는 동안 그 폭을 그려지는 단의 폭에 맞춘다),
//! `BITGEUL_ENDNOTE_CLEAR=1`(고친 문단의 줄 배치를 비운다. 그릴 때마다 단 폭으로 접고, 저장본에도 줄이 없다),
//! `BITGEUL_ENDNOTE_FIRST=clear|number`(미주 첫 문단만: 줄을 비운다 / 번호를 글로 바꾼 사본을 접어 그 줄을 쓴다),
//! `BITGEUL_ENDNOTE_HEADS=1`(미주의 첫 문단만 고친다),
//! `BITGEUL_ENDNOTE_INNER=1`(안쪽만 열린 본문 문단의 미주도 고쳐 본다. 지금 규칙으로는 저장이 거절되고, 화면만 본다).
//! 남의 문서이므로 형식과 순번, 숫자만 찍는다.
#![cfg(feature = "testkit")]

use std::collections::BTreeMap;
use std::io::{Cursor, Read};
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use bitgeul_core::engine::DocEngine;
use bitgeul_core::preserve::hwpx::{section_paths, section_prefix, top_units};
use bitgeul_core::preserve::records::{
    cfb_streams, compressed, parse_recs, plain, section_names, unit_slices, TAG_CTRL_HEADER, TAG_PARA_HEADER, TAG_PARA_LINE_SEG,
};
use bitgeul_core::preserve::{merge, verify, verify_units, PreserveOptions, UnitLock};
use bitgeul_core::protocol::{DocFormat, EditCmd, TextPos};
use bitgeul_core::session::WORKER_STACK_BYTES;
use rhwp::model::control::{AutoNumberType, Control};
use rhwp::model::footnote::{Endnote, FootnoteNumbering, FootnotePlacement};
use rhwp::model::paragraph::Paragraph;
use rhwp::renderer::render_tree::{BoundingBox, RenderNode, RenderNodeType};
use rhwp::renderer::{format_number, NumberFormat};
use rhwp::DocumentCore;
use serde_json::Value;

/// rhwp가 스스로 잰 줄의 표지(`page_fit::MADE`).
const MADE: u32 = 0x8000_0000;
/// 같은 자리로 보는 거리(px).
const NEAR: f64 = 0.5;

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

fn env(name: &str) -> Option<String> {
    std::env::var(name).ok()
}

/// 구역마다 풀린 본문 바이트(hwp는 레코드, hwpx는 XML).
fn bodies(o: &[u8]) -> Option<Vec<Vec<u8>>> {
    if o.starts_with(b"PK") {
        let mut z = zip::ZipArchive::new(Cursor::new(o)).ok()?;
        let mut read = |p: &String| {
            let mut x = Vec::new();
            z.by_name(p.trim_start_matches('/')).ok()?.read_to_end(&mut x).ok()?;
            Some(x)
        };
        return section_paths(o).ok()?.iter().map(&mut read).collect();
    }
    let s = cfb_streams(o).ok()?;
    let comp = compressed(&s).ok()?;
    section_names(&s).ok()?.iter().map(|n| plain(&s, n, comp).ok()).collect()
}

/// 받은 파일에 적힌 미주 번호: 미주마다 (머리의 번호, 그 글 안 미주 번호 필드들의 번호).
fn written(body: &[u8]) -> Option<Vec<(u32, Vec<u32>)>> {
    let mut out: Vec<(u32, Vec<u32>)> = Vec::new();
    if body.first() == Some(&b'<') || body.starts_with(b"\xef\xbb\xbf") {
        let x = std::str::from_utf8(body).ok()?;
        let mut inside = false;
        for tag in x.split('<').skip(1).filter_map(|t| t.split('>').next()) {
            let name = tag.split([' ', '/']).find(|n| !n.is_empty()).unwrap_or("");
            let name = name.rsplit(':').next().unwrap_or("");
            let value = |k: &str| tag.split_once(k).and_then(|(_, v)| v.split('"').next()?.parse().ok());
            match (name, tag.starts_with('/')) {
                ("endNote", true) => inside = false,
                ("endNote", false) => {
                    inside = !tag.ends_with('/');
                    out.push((value(" number=\"")?, Vec::new()));
                }
                ("autoNum", false) if inside && tag.contains("\"ENDNOTE\"") => out.last_mut()?.1.push(value(" num=\"")?),
                _ => {}
            }
        }
        return Some(out);
    }
    let mut level = None;
    for r in parse_recs(body).ok()? {
        if level.is_some_and(|n| r.level <= n) {
            level = None;
        }
        let b = body.get(r.body..r.end)?;
        let num = |at: usize| Some(u32::from(u16::from_le_bytes([*b.get(at)?, *b.get(at + 1)?])));
        if r.tag == TAG_CTRL_HEADER && b.starts_with(b"  ne") {
            level = Some(r.level);
            out.push((num(4)?, Vec::new()));
        } else if r.tag == TAG_CTRL_HEADER && level.is_some() && b.starts_with(b"onta") && b.get(4)? & 15 == 2 {
            out.last_mut()?.1.push(num(8)?);
        }
    }
    Some(out)
}

// ---- 안쪽만 열린 본문 문단의 미주 ----

/// 단위 바이트에서 미주마다 (줄 배치를 뺀 것, 거기서 개체까지 도려낸 것). 원본과 rhwp가 다시 쓴 것(`InnerUnit::r0`)이 같은 미주는
/// 머리말·꼬리말처럼(`locks::open_heads`) 하위 나무째 받는 규칙을 두면 열 수 있다.
fn trees(unit: &[u8]) -> Option<Vec<(Vec<u8>, Vec<u8>)>> {
    if unit.first() == Some(&b'<') {
        return xml_trees(std::str::from_utf8(unit).ok()?);
    }
    let recs = parse_recs(unit).ok()?;
    let mut out = Vec::new();
    for (i, r) in recs.iter().enumerate() {
        if r.tag != TAG_CTRL_HEADER || !unit[r.body..r.end].starts_with(b"  ne") {
            continue;
        }
        let (mut whole, mut holed, mut object) = (Vec::new(), Vec::new(), None);
        for x in recs[i + 1..].iter().take_while(|x| x.level > r.level) {
            let b = &unit[x.body..x.end];
            if x.tag == TAG_PARA_LINE_SEG {
                continue;
            }
            let mut rec = [&x.tag.to_le_bytes()[..], &x.level.to_le_bytes(), &(b.len() as u32).to_le_bytes(), b].concat();
            if let (TAG_PARA_HEADER, Some(n)) = (x.tag, rec.get_mut(24..26)) {
                n.fill(0);
            }
            whole.extend_from_slice(&rec);
            object = object.filter(|n| x.level > *n);
            if object.is_none() {
                if x.tag == TAG_CTRL_HEADER && (b.starts_with(b" osg") || b.starts_with(b"deqe")) {
                    object = Some(x.level);
                    rec = b[..4].to_vec();
                }
                holed.extend_from_slice(&rec);
            }
        }
        out.push((whole, holed));
    }
    Some(out)
}

fn xml_trees(x: &str) -> Option<Vec<(Vec<u8>, Vec<u8>)>> {
    const OBJECTS: [&str; 12] =
        ["equation", "pic", "rect", "line", "ellipse", "arc", "polygon", "curve", "connectLine", "container", "ole", "textart"];
    let mut out: Vec<(Vec<u8>, Vec<u8>)> = Vec::new();
    // 지금 빠져 있는 요소와 그 깊이: 줄 배치와 개체.
    let (mut inside, mut lines, mut object) = (false, false, 0usize);
    let mut what = "";
    for t in x.split('<').skip(1) {
        let (tag, text) = t.split_once('>')?;
        let (close, empty) = (tag.starts_with('/'), tag.ends_with('/'));
        let name = tag.trim_start_matches('/').split([' ', '/']).next()?;
        let name = name.rsplit(':').next()?;
        if name == "endNote" {
            inside = !close && !empty;
            if !close {
                out.push((Vec::new(), Vec::new()));
            }
            continue;
        }
        let Some((whole, holed)) = out.last_mut().filter(|_| inside) else { continue };
        if name == "linesegarray" {
            lines = !close && !empty;
            continue;
        }
        if lines {
            continue;
        }
        // 저장이 견주는 꼴(`hwpx::norm_tokens`)처럼: 문단 id, 속성 없는 글 요소, 빈 요소를 적는 두 가지를 가리지 않는다.
        let kept = match (name, tag.split_once(" id=\"")) {
            ("t", _) if !tag.contains('=') => text.to_string(),
            ("p", Some((a, b))) => format!("<{a}{}>{text}", b.split_once('"')?.1),
            _ if empty => format!("<{}></{name}>{text}", tag.trim_end_matches('/')),
            _ if close => format!("</{name}>{text}"),
            _ => format!("<{tag}>{text}"),
        };
        whole.extend_from_slice(kept.as_bytes());
        if object == 0 && !close && OBJECTS.contains(&name) {
            what = name;
            holed.extend_from_slice(b"<object>");
        }
        if object > 0 || OBJECTS.contains(&name) {
            if name == what {
                object = if close { object - 1 } else { object + usize::from(!empty) };
            }
            continue;
        }
        holed.extend_from_slice(kept.as_bytes());
    }
    Some(out)
}

/// 구역마다 최상위 문단의 원본 바이트.
fn top_paras(o: &[u8]) -> Option<Vec<Vec<Vec<u8>>>> {
    let one = |b: &Vec<u8>| -> Option<Vec<Vec<u8>>> {
        if !o.starts_with(b"PK") {
            return Some(unit_slices(b).ok()?.iter().map(|u| u.to_vec()).collect());
        }
        let x = std::str::from_utf8(b).ok()?;
        Some(top_units(x, &section_prefix(x).ok()?).ok()?.into_iter().map(|r| x[r].as_bytes().to_vec()).collect())
    };
    bodies(o)?.iter().map(one).collect()
}

/// 이름마다의 수. `(문서)`로 끝나는 것은 문서를 세고, 나머지는 문단이나 고침을 센다.
type Counts = BTreeMap<String, usize>;

fn add(c: &mut Counts, k: impl Into<String>, n: usize) {
    if n > 0 {
        *c.entry(k.into()).or_default() += n;
    }
}

/// 미주가 있는 표본마다 `f`를 따로 난 실에서 돌리고 센 것을 더해 찍는다. `f`는 (바이트, `hwp#3` 꼴의 이름)을 받는다.
fn each(f: fn(&[u8], &str) -> Counts) {
    let Some(dir) = std::env::var_os("BITGEUL_CORPUS_DIR") else { return };
    let secs = env("BITGEUL_CORPUS_DOC_SECS").and_then(|v| v.parse().ok()).unwrap_or(600);
    let pick = env("BITGEUL_CORPUS_PICK");
    let shard = env("BITGEUL_CORPUS_SHARD").and_then(|v| {
        let (k, n) = v.split_once('/')?;
        Some((k.parse::<usize>().ok()?, n.parse::<usize>().ok()?)).filter(|(k, n)| k < n)
    });
    let mut total = Counts::new();
    for ext in ["hwp", "hwpx"] {
        let mut files = Vec::new();
        collect(Path::new(&dir), ext, &mut files);
        files.sort();
        add(&mut total, format!("{ext} 표본(문서)"), files.len());
        let picked = |i: usize| {
            pick.as_ref()
                .is_none_or(|v| v.split(',').filter_map(|x| x.split_once(':')).any(|(e, n)| e == ext && (n == "*" || n.parse() == Ok(i))))
        };
        let mut seen = 0;
        for (i, p) in files.into_iter().enumerate().filter(|(i, _)| picked(*i)) {
            let Ok(o) = std::fs::read(&p) else { continue };
            let Some(bodies) = bodies(&o) else {
                add(&mut total, format!("{ext} 구역을 읽지 못함(문서)"), 1);
                continue;
            };
            if !bodies.iter().any(|b| written(b).is_none_or(|v| !v.is_empty())) {
                continue;
            }
            seen += 1;
            if shard.is_some_and(|(k, n)| (seen - 1) % n != k) {
                continue;
            }
            let name = format!("{ext}#{i}");
            let (tx, rx) = mpsc::channel();
            let id = name.clone();
            let work = move || {
                let _ = tx.send(std::panic::catch_unwind(|| f(&o, &id)));
            };
            std::thread::Builder::new().stack_size(WORKER_STACK_BYTES).spawn(work).expect("실");
            match rx.recv_timeout(Duration::from_secs(secs)) {
                Ok(Ok(c)) => c.into_iter().for_each(|(k, n)| add(&mut total, format!("{ext} {k}"), n)),
                Ok(Err(_)) => {
                    eprintln!("{name} 패닉");
                    add(&mut total, format!("{ext} 패닉(문서)"), 1);
                }
                Err(_) => {
                    eprintln!("{name} 시간 넘김");
                    add(&mut total, format!("{ext} 시간 넘김(문서)"), 1);
                }
            }
        }
    }
    for (k, n) in &total {
        eprintln!("SUM\t{k}\t{n}");
    }
}

// ---- 모형 ----

/// 미주 문단 하나의 자리: 구역, 품은 최상위 문단, 칸·글상자의 길, 미주 컨트롤, 미주 안 문단.
#[derive(Debug, Clone, PartialEq, Eq)]
struct At {
    s: usize,
    p: usize,
    path: Vec<(usize, usize, usize)>,
    c: usize,
    np: usize,
}

enum Seen<'a> {
    Note(At, &'a Endnote),
    Restart(u16),
}

/// 구역의 미주와 새 번호를 문서 차례로 만난다(표 칸과 글상자 속까지).
fn walk<'a>(s: usize, paras: &'a [Paragraph], top: Option<usize>, path: &[(usize, usize, usize)], f: &mut dyn FnMut(Seen<'a>)) {
    for (p, para) in paras.iter().enumerate() {
        let mut here = path.to_vec();
        if let Some(last) = here.last_mut() {
            last.2 = p;
        }
        let top = top.unwrap_or(p);
        for (c, x) in para.controls.iter().enumerate() {
            let mut inner = |cell: usize, paras: &'a [Paragraph]| {
                let path: Vec<_> = here.iter().copied().chain([(c, cell, 0)]).collect();
                walk(s, paras, Some(top), &path, f);
            };
            match x {
                Control::Table(t) => t.cells.iter().enumerate().for_each(|(k, cell)| inner(k, &cell.paragraphs)),
                Control::Shape(x) => {
                    if let Some(t) = x.drawing().and_then(|d| d.text_box.as_ref()) {
                        inner(0, &t.paragraphs);
                    }
                }
                Control::Endnote(n) => f(Seen::Note(At { s, p: top, path: here.clone(), c, np: 0 }, n)),
                Control::NewNumber(n) if n.number_type == AutoNumberType::Endnote => f(Seen::Restart(n.number)),
                _ => {}
            }
        }
    }
}

fn each_note<'a>(core: &'a DocumentCore, s: usize, f: &mut dyn FnMut(Seen<'a>)) {
    walk(s, &core.document().sections[s].paragraphs, None, &[], f);
}

fn notes(core: &DocumentCore) -> Vec<(At, &Endnote)> {
    let mut out = Vec::new();
    for s in 0..core.document().sections.len() {
        each_note(core, s, &mut |x| {
            if let Seen::Note(at, n) = x {
                out.push((at, n));
            }
        });
    }
    out
}

fn is_object(c: &Control) -> bool {
    matches!(c, Control::Table(_) | Control::Picture(_) | Control::Shape(_) | Control::Equation(_) | Control::Form(_))
}

fn chars(p: &Paragraph) -> usize {
    p.text.chars().count()
}

/// 미주 첫 문단에서 번호와 빈칸이 끝나는 글자(`zone::after_number`).
fn after_number(p: &Paragraph) -> usize {
    let number = |c: &Control| matches!(c, Control::AutoNumber(n) if n.number_type == AutoNumberType::Endnote);
    let Some(i) = p.controls.iter().position(number) else { return 0 };
    let after = (p.control_text_positions()[i] + 1).min(chars(p));
    after + usize::from(p.text.chars().nth(after) == Some(' '))
}

/// 본문 문단에 바로 달린 미주의 문단들.
fn paras_of<'a>(core: &'a DocumentCore, at: &At) -> &'a [Paragraph] {
    match &core.document().sections[at.s].paragraphs[at.p].controls[at.c] {
        Control::Endnote(n) => &n.paragraphs,
        _ => &[],
    }
}

fn paras_mut<'a>(core: &'a mut DocumentCore, at: &At) -> &'a mut Vec<Paragraph> {
    match &mut core.document_mut().sections[at.s].paragraphs[at.p].controls[at.c] {
        Control::Endnote(n) => &mut n.paragraphs,
        _ => panic!("미주"),
    }
}

/// 구역마다 우리가 세는 미주 번호(문서 차례): 이어 세기, 구역마다 새로 세기, 시작 번호, 새 번호 컨트롤.
fn counted(core: &DocumentCore) -> Vec<Vec<u32>> {
    let doc = core.document();
    let mut next = doc.doc_properties.endnote_start_num.max(1);
    let mut one = |s: usize| {
        let shape = &doc.sections[s].section_def.endnote_shape;
        if shape.numbering != FootnoteNumbering::Continue {
            next = shape.start_number.max(1);
        }
        let mut out = Vec::new();
        each_note(core, s, &mut |x| match x {
            Seen::Restart(n) => next = n.max(1),
            Seen::Note(..) => {
                out.push(u32::from(next));
                next = next.saturating_add(1);
            }
        });
        out
    };
    (0..doc.sections.len()).map(&mut one).collect()
}

/// 그리는 구역의 가상 문단마다 원래 자리. 가상 문단 번호는 그 구역의 문단 수부터 센다.
fn sources(core: &DocumentCore) -> BTreeMap<(usize, usize), At> {
    let mut out = BTreeMap::new();
    for (s, sec) in core.document().sections.iter().enumerate() {
        for v in sec.paragraphs.len().. {
            let Ok(json) = core.get_endnote_source_at_native(s, v) else { break };
            let x: Value = serde_json::from_str(&json).expect("자리");
            if x["ok"] != true {
                break;
            }
            let n = |x: &Value| x.as_u64().expect("수") as usize;
            let step = |x: &Value| (n(&x["controlIndex"]), n(&x["cellIndex"]), n(&x["cellParaIndex"]));
            let path = x["notePath"].as_array().expect("길").iter().map(step).collect();
            let at = At { s: n(&x["sectionIdx"]), p: n(&x["paraIdx"]), path, c: n(&x["noteControlIdx"]), np: n(&x["noteParaIdx"]) };
            out.insert((s, v), at);
        }
    }
    out
}

// ---- 화면 ----

/// 그려진 것의 임자.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Owner {
    /// 본문 최상위 문단(그 안의 표와 글상자까지): (구역, 문단).
    Body(usize, usize),
    /// 미주의 가상 문단: (그리는 구역, 가상 문단).
    Note(usize, usize),
    /// 머리말·꼬리말·각주·바탕쪽과 임자를 모르는 것: 쪽.
    Other(u32),
}

/// 그려진 줄 하나(`object`면 개체 하나).
#[derive(Debug, Clone)]
struct Line {
    page: u32,
    /// 놓인 단의 왼쪽, 폭, 아래 끝.
    col: (f64, f64, f64),
    x: f64,
    y: f64,
    right: f64,
    height: f64,
    text: String,
    object: bool,
}

impl Line {
    fn same(&self, o: &Line) -> bool {
        let near = |a: f64, b: f64| (a - b).abs() <= NEAR;
        self.page == o.page && near(self.x, o.x) && near(self.y, o.y) && near(self.right, o.right) && self.text == o.text
    }

    /// 자리의 높이만 다를 수 있다.
    fn same_shape(&self, o: &Line) -> bool {
        let near = |a: f64, b: f64| (a - b).abs() <= NEAR;
        near(self.x - self.col.0, o.x - o.col.0) && near(self.right - self.col.0, o.right - o.col.0) && self.text == o.text
    }

    fn beside(&self, o: &Line) -> bool {
        self.page == o.page && (self.col.0 - o.col.0).abs() <= NEAR
    }
}

struct Scene {
    pages: u32,
    lines: BTreeMap<Owner, Vec<Line>>,
}

struct Look<'a> {
    core: &'a DocumentCore,
    page: u32,
    lines: BTreeMap<Owner, Vec<Line>>,
}

impl Look<'_> {
    fn owner(&self, s: Option<usize>, p: Option<usize>) -> Option<Owner> {
        let (s, p) = (s?, p?);
        let n = self.core.document().sections.get(s)?.paragraphs.len();
        match p {
            p if p < n => Some(Owner::Body(s, p)),
            // 머리말·각주의 글은 아주 큰 번호를 쓴다.
            p if p < n + 1_000_000 => Some(Owner::Note(s, p)),
            _ => None,
        }
    }

    fn put(&mut self, owner: Option<Owner>, col: (f64, f64, f64), b: &BoundingBox, right: f64, text: String, object: bool) {
        let line = Line { page: self.page, col, x: b.x, y: b.y, right, height: b.height, text, object };
        self.lines.entry(owner.unwrap_or(Owner::Other(self.page))).or_default().push(line);
    }

    /// `held`는 이미 정해진 임자(표 안이면 표의 임자, 머리말이면 그 쪽).
    fn walk(&mut self, n: &RenderNode, held: Option<Owner>, col: (f64, f64, f64)) {
        let (mut held, mut col) = (held, col);
        match &n.node_type {
            RenderNodeType::Header | RenderNodeType::Footer | RenderNodeType::FootnoteArea | RenderNodeType::MasterPage => {
                held = Some(Owner::Other(self.page));
            }
            RenderNodeType::Column(_) if held.is_none() => col = (n.bbox.x, n.bbox.width, n.bbox.y + n.bbox.height),
            RenderNodeType::Table(t) => {
                let p = t.cell_context.as_ref().map(|c| c.parent_para_index).or(t.para_index);
                held = held.or_else(|| self.owner(t.section_index, p));
                self.put(held, col, &n.bbox, n.bbox.x + n.bbox.width, "표".into(), true);
            }
            // 묶음 안의 그림은 제 문단을 모른다.
            RenderNodeType::Group(g) => held = held.or_else(|| self.owner(g.section_index, g.para_index)),
            RenderNodeType::Image(i) => {
                let p = i.cell_context.as_ref().map(|c| c.parent_para_index).or(i.para_index);
                let owner = held.or_else(|| self.owner(i.section_index, p));
                self.put(owner, col, &n.bbox, n.bbox.x + n.bbox.width, "그림".into(), true);
            }
            RenderNodeType::Equation(q) => {
                let owner = held.or_else(|| self.owner(q.section_index, q.para_index));
                self.put(owner, col, &n.bbox, n.bbox.x + n.bbox.width, "수식".into(), true);
            }
            RenderNodeType::TextLine(t) => {
                let mut owner = held;
                let (mut text, mut from, mut to) = (String::new(), f64::MAX, n.bbox.x);
                for c in &n.children {
                    let RenderNodeType::TextRun(r) = &c.node_type else { continue };
                    let p = r.cell_context.as_ref().map(|c| c.parent_para_index).or(r.para_index);
                    owner = owner.or_else(|| self.owner(r.section_index, p));
                    let shown = r.display_text.as_ref().unwrap_or(&r.text);
                    if !shown.trim().is_empty() {
                        (from, to) = (from.min(c.bbox.x), to.max(c.bbox.x + c.bbox.width));
                    }
                    text.push_str(shown);
                }
                if !text.trim().is_empty() {
                    let owner = owner.or_else(|| self.owner(t.section_index, t.para_index));
                    self.put(owner, col, &BoundingBox { x: from, ..n.bbox }, to, text, false);
                }
            }
            _ => {}
        }
        n.children.iter().for_each(|c| self.walk(c, held, col));
    }
}

fn scene(core: &DocumentCore) -> Scene {
    let mut look = Look { core, page: 0, lines: BTreeMap::new() };
    for page in 0..core.page_count() {
        look.page = page;
        if let Ok(t) = core.build_page_render_tree(page) {
            look.walk(&t.root, None, (0.0, 0.0, 0.0));
        }
    }
    Scene { pages: core.page_count(), lines: look.lines }
}

/// 쪽에서 단이 차지하는 폭 전체와 단 수.
fn columns(core: &DocumentCore, page: u32) -> Option<(f64, usize)> {
    let v: Value = serde_json::from_str(&core.get_page_info_native(page).ok()?).ok()?;
    let c: Vec<(f64, f64)> = v["columns"].as_array()?.iter().filter_map(|c| Some((c["x"].as_f64()?, c["width"].as_f64()?))).collect();
    let (left, right) = c.iter().fold((f64::MAX, 0f64), |(l, r), (x, w)| (l.min(*x), r.max(x + w)));
    Some((right - left, c.len()))
}

/// 미주가 그려지는 곳의 갈래.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Class {
    /// 한 단이고 원래 구역의 본문 폭과 같다.
    Same,
    /// 한 단이지만 폭이 다르다.
    Other,
    /// 여러 단(단 수).
    Many(usize),
}

impl Class {
    fn name(self) -> String {
        match self {
            Class::Same => "한 단 같은 폭".into(),
            Class::Other => "한 단 다른 폭".into(),
            Class::Many(n) => format!("{n}단"),
        }
    }
}

/// 원래 구역에서 rhwp가 미주의 줄을 접는 폭(px). `reflow_footnote_paragraph`와 같은 셈이다.
fn fold_width(core: &DocumentCore, s: usize) -> f64 {
    let d = &core.document().sections[s].section_def.page_def;
    f64::from(d.width as i32 - d.margin_left as i32 - d.margin_right as i32) / 75.0
}

fn class_of(core: &DocumentCore, line: &Line, s: usize) -> Class {
    let (all, n) = columns(core, line.page).unwrap_or((line.col.1, 1));
    if line.col.1 < all * 0.97 {
        Class::Many(n.max(2))
    } else if (line.col.1 - fold_width(core, s)).abs() <= 1.0 {
        Class::Same
    } else {
        Class::Other
    }
}

// ---- 갈래와 번호 ----

fn shape_doc(o: &[u8], name: &str) -> Counts {
    let mut n = Counts::new();
    let mut e = match DocEngine::open(o) {
        Ok(e) => e,
        Err(x) => {
            eprintln!("{name} 열지 못함 {:?}", x.code);
            add(&mut n, "열지 못함(문서)", 1);
            return n;
        }
    };
    add(&mut n, "미주가 있는 문서(문서)", 1);
    let editable = e.editability().editable && e.ensure_base_for_test().is_ok();
    if !editable {
        add(&mut n, "보기만(문서)", 1);
    }
    let base = e.base_for_test();
    let core = e.core_for_test();
    let doc = core.document();
    let all = notes(core);
    let from = sources(core);
    let now = scene(core);

    // 놓이는 곳.
    let homes: Vec<usize> = (0..doc.sections.len()).filter(|s| all.iter().any(|(at, _)| at.s == *s)).collect();
    let at_end = |s: &usize| matches!(doc.sections[*s].section_def.endnote_shape.placement, FootnotePlacement::EachColumn);
    let place = match (homes.iter().all(at_end), homes.iter().any(at_end)) {
        (true, _) => "문서 끝",
        (false, true) => "섞임",
        _ => "구역 끝",
    };
    add(&mut n, format!("놓이는 곳 {place}(문서)"), 1);
    let sections = doc.sections.len();
    add(&mut n, if sections == 1 { "구역 하나(문서)" } else { "구역 여럿(문서)" }, 1);
    let moved = from.iter().filter(|((s, _), at)| at.s != *s).count();
    add(&mut n, "다른 구역에 그려지는 미주가 있음(문서)", usize::from(moved > 0));
    let paper = |s: usize| {
        let d = &doc.sections[s].section_def.page_def;
        (d.width, d.height, d.margin_left, d.margin_right, d.landscape)
    };
    let differ = from.iter().any(|((s, _), at)| paper(*s) != paper(at.s));
    add(&mut n, "원래 구역과 그리는 구역의 용지가 다름(문서)", usize::from(differ));

    // 그려지는 곳의 단과 폭. 미주마다 첫 줄로 본다.
    let mut classes: BTreeMap<Class, usize> = BTreeMap::new();
    let (mut undrawn, mut spread) = (0, 0);
    for ((s, v), at) in &from {
        let lines = now.lines.get(&Owner::Note(*s, *v)).map_or(&[][..], Vec::as_slice);
        match lines.first() {
            Some(l) => *classes.entry(class_of(core, l, at.s)).or_default() += 1,
            None => undrawn += 1,
        }
        spread += usize::from(lines.windows(2).any(|w| w[0].page != w[1].page));
    }
    let class = match classes.keys().collect::<Vec<_>>()[..] {
        [] => "그려지지 않음".to_string(),
        [one] => one.name(),
        _ => "갈래가 섞임".into(),
    };
    add(&mut n, format!("갈래 {class}(문서)"), 1);
    let one_same = class == Class::Same.name();

    // 문단과 개체, 잠김.
    let (mut paras, mut plain, mut texted, mut letters, mut plain_letters) = (0, 0, 0, 0, 0);
    let (mut cells, mut boxes, mut hosts, mut open, mut inner) = (0, 0, 0, 0, 0);
    let (mut ready, mut could, mut whole, mut holed) = (0, 0, 0, 0);
    let mut last_host = None;
    let units = top_paras(o).unwrap_or_default();
    for (i, (at, note)) in all.iter().enumerate() {
        let unit_open = base.as_ref().is_some_and(|b| b.unit_open(at.s as u32, at.p as u32));
        // 안쪽만 열린 본문 문단에 바로 달린 미주: rhwp가 같은 하위 나무를 쓰는가.
        let mut free_note = unit_open;
        if let (true, Some(UnitLock::Inner(u))) = (at.path.is_empty(), base.as_ref().map(|b| b.unit_lock(at.s as u32, at.p as u32))) {
            let host = |x: &At| (x.s, x.p) == (at.s, at.p);
            let nth = all[..i].iter().filter(|(x, _)| host(x)).count();
            let total = all.iter().filter(|(x, _)| host(x)).count();
            let same = units.get(at.s).and_then(|v| v.get(at.p)).and_then(|v| trees(v)).zip(trees(&u.r0));
            if let Some((a, b)) = same.filter(|(a, b)| a.len() == total && b.len() == total) {
                whole += usize::from(a[nth].0 == b[nth].0);
                holed += usize::from(a[nth].0 != b[nth].0 && a[nth].1 == b[nth].1);
                free_note = a[nth].1 == b[nth].1;
            }
        }
        match at.path.first() {
            None => {
                if last_host != Some((at.s, at.p)) {
                    last_host = Some((at.s, at.p));
                    hosts += 1;
                    let lock = base.as_ref().map(|b| b.unit_lock(at.s as u32, at.p as u32));
                    open += usize::from(matches!(lock, Some(UnitLock::Open)));
                    inner += usize::from(matches!(lock, Some(UnitLock::Inner(_))));
                }
            }
            Some((c, ..)) => match &doc.sections[at.s].paragraphs[at.p].controls[*c] {
                Control::Table(_) => cells += 1,
                _ => boxes += 1,
            },
        }
        for p in &note.paragraphs {
            let free = !p.controls.iter().any(is_object);
            paras += 1;
            letters += chars(p);
            if free {
                plain += 1;
                plain_letters += chars(p);
                texted += usize::from(!p.text.trim().is_empty());
                ready += usize::from(unit_open && at.path.is_empty() && editable);
                could += usize::from(free_note && at.path.is_empty() && editable);
            }
        }
    }
    add(&mut n, "미주", all.len());
    add(&mut n, "미주 문단", paras);
    add(&mut n, "미주 문단 가운데 개체 없음", plain);
    add(&mut n, "미주 문단 가운데 개체 없고 글 있음", texted);
    add(&mut n, "미주 글자", letters);
    add(&mut n, "미주 글자 가운데 개체 없는 문단", plain_letters);
    add(&mut n, "표 칸의 미주", cells);
    add(&mut n, "글상자의 미주", boxes);
    add(&mut n, "표 칸·글상자에 미주가 있음(문서)", usize::from(cells + boxes > 0));
    add(&mut n, "미주가 달린 본문 문단", hosts);
    add(&mut n, "미주가 달린 본문 문단 가운데 통째로 열림", open);
    add(&mut n, "미주가 달린 본문 문단 가운데 안쪽만 열림", inner);
    add(&mut n, "미주가 달린 본문 문단 가운데 잠김", hosts - open - inner);
    add(&mut n, "그려지지 않은 미주 문단", undrawn);
    add(&mut n, "두 쪽에 걸친 미주 문단", spread);
    add(&mut n, "고칠 수 있는 문단(본문 문단이 열리고 개체 없음)", ready);
    add(&mut n, "고칠 수 있는 문단이 있음(문서)", usize::from(ready > 0));
    add(&mut n, "안쪽만 열린 문단의 미주 가운데 통째로 같음", whole);
    add(&mut n, "안쪽만 열린 문단의 미주 가운데 개체만 빼면 같음", holed);
    add(&mut n, "안쪽만 열린 문단의 미주까지 열면 고칠 수 있는 문단", could);
    add(&mut n, "안쪽만 열린 문단의 미주까지 열면 고칠 수 있는 문단이 있음(문서)", usize::from(could > 0));
    if one_same {
        add(&mut n, "한 단 같은 폭 문서의 미주 문단", paras);
        add(&mut n, "한 단 같은 폭 문서의 고칠 수 있는 문단", ready);
        add(&mut n, "한 단 같은 폭이고 고칠 수 있는 문단이 있음(문서)", usize::from(ready > 0));
        add(&mut n, "한 단 같은 폭 문서의 안쪽까지 열면 고칠 수 있는 문단", could);
        add(&mut n, "한 단 같은 폭이고 안쪽까지 열면 고칠 수 있는 문단이 있음(문서)", usize::from(could > 0));
    }

    // 번호.
    let file: Option<Vec<_>> = bodies(o).and_then(|b| b.iter().map(|b| written(b)).collect());
    let count = counted(core);
    let mut mark = "읽지 못함".to_string();
    if let Some(file) = &file {
        let elsewhere = file.iter().map(Vec::len).sum::<usize>() != all.len();
        let zip = || file.iter().zip(&count).flat_map(|(f, c)| f.iter().zip(c));
        let heads = file.len() == count.len() && zip().all(|((h, _), c)| h == c);
        let inside = file.iter().flatten().all(|(h, v)| v.iter().all(|x| x == h));
        let bare = file.iter().flatten().filter(|(_, v)| v.is_empty()).count();
        let model = file.iter().flatten().zip(&all).all(|((h, _), (_, n))| *h == u32::from(n.number));
        add(&mut n, "번호: 우리가 세지 않는 곳에 미주가 있음(문서)", usize::from(elsewhere));
        add(&mut n, "번호: 머리 번호가 셈과 다름(문서)", usize::from(!heads));
        add(&mut n, "번호: 안의 번호가 머리와 다름(문서)", usize::from(!inside));
        add(&mut n, "번호: 연 모형의 번호가 파일과 다름(문서)", usize::from(!model));
        add(&mut n, "번호: 번호 필드가 없는 미주가 있음(문서)", usize::from(bare > 0));
        add(&mut n, "번호: 모두 맞음(문서)", usize::from(!elsewhere && heads && inside));
        mark = format!("셈 {heads} 안 {inside} 모형 {model} 다른 곳 {elsewhere} 필드 없음 {bare}");
    }
    let restarts = homes.iter().any(|s| doc.sections[*s].section_def.endnote_shape.numbering != FootnoteNumbering::Continue);
    add(&mut n, "번호: 구역마다 새로 셈(문서)", usize::from(restarts));

    let shares: Vec<String> = classes.iter().map(|(c, k)| format!("{} {k}", c.name())).collect();
    eprintln!(
        "{name} 구역 {sections} {place} 다른 구역에 그림 {moved} 용지 다름 {differ} | {} | 쪽 {} 미주 {} 문단 {paras} 개체 없음 {plain} \
         본문 문단 {hosts}(열림 {open}, 안쪽 {inner}) 칸 {cells} 글상자 {boxes} 고칠 수 있음 {ready}/안쪽까지 {could}(통째 {whole}, 개체 빼고 {holed}) 걸침 {spread} 안 그려짐 {undrawn} | 번호 {mark}",
        shares.join(", "),
        now.pages,
        all.len(),
    );
    n
}

#[test]
#[ignore = "미주 재기: BITGEUL_CORPUS_DIR가 있을 때 --ignored로 돌린다"]
fn endnote_shape() {
    each(shape_doc);
}

// ---- 고쳐 보기 ----

/// 제품의 묶음처럼 봉인을 떼고 `f`를 한다. 봉인은 원본 바이트가 남은 구역에만 돌려놓는다.
fn batch<T>(e: &mut DocEngine, f: impl FnOnce(&mut DocumentCore) -> T) -> T {
    let core = e.core_mut_for_test();
    let seals: Vec<_> = core.document_mut().sections.iter_mut().map(|s| s.raw_provenance.take()).collect();
    core.begin_batch_native().expect("묶음 시작");
    let out = f(core);
    for (s, seal) in core.document_mut().sections.iter_mut().zip(seals) {
        s.raw_provenance = seal.filter(|_| s.raw_stream.is_some());
    }
    core.end_batch_native().expect("묶음 끝");
    e.after_change_for_test();
    out
}

/// 고친 모형을 저장본을 다시 연 모형과 같게 둔다(`zone_edit::as_saved`).
fn as_saved(core: &mut DocumentCore, at: &At) {
    let doc = core.document();
    let unsaved = doc.layout_profile().hwpx_container() || doc.hwpx_origin_keeps_source_lines();
    for p in paras_mut(core, at) {
        let made = !p.line_segs.is_empty() && p.line_segs.iter().all(|l| l.tag & MADE != 0);
        if p.stored_text_partition_dirty || (unsaved && made) {
            p.layout_space_metrics.clear();
            p.layout_object_projection = false;
            p.layout_float_band = false;
            p.layout_only_fill_lines = 0;
            p.line_segs.clear();
            p.stored_text_partition_dirty = false;
        }
    }
}

/// 문단의 아래 끝(HWPUNIT, 줄 간격까지).
fn bottom(p: &Paragraph) -> Option<i32> {
    p.line_segs.last().map(|l| l.vertical_pos + l.line_height + l.line_spacing)
}

/// `from`부터의 문단을 `by`만큼 민다. 세로 자리가 앞으로 되감기면(원본의 단·쪽 넘김) 거기서 멈춘다.
fn push(paras: &mut [Paragraph], from: usize, by: i32) {
    let mut last = i32::MIN;
    for l in paras.iter_mut().skip(from).flat_map(|p| &mut p.line_segs) {
        if l.vertical_pos < last {
            return;
        }
        last = l.vertical_pos;
        l.vertical_pos += by;
    }
}

const LETTER: &str = "글자";
const LONG: &str = "긴 글";
const SPLIT: &str = "나누기";
const SENTENCE: &str = "미주가 길어지면 줄이 늘고 뒤가 밀린다 ";

/// 고칠 때 rhwp가 하지 않는 일을 거드는가.
#[derive(Debug, Clone, Copy, Default)]
struct Help {
    shift: bool,
    fold: bool,
    clear: bool,
    first: First,
}

/// 번호가 붙어 그려지는 미주 첫 문단의 줄. rhwp는 접을 때 번호의 폭을 세지 않는다.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
enum First {
    /// 다른 문단과 같이 다룬다.
    #[default]
    Same,
    /// 줄을 비운다.
    Clear,
    /// 번호를 글로 바꾼 사본을 접어 그 줄을 옮긴다.
    Number,
}

impl Help {
    fn from_env() -> Help {
        let on = |name: &str| env(&format!("BITGEUL_ENDNOTE_{name}")).is_some();
        let first = match env("BITGEUL_ENDNOTE_FIRST").as_deref() {
            Some("clear") => First::Clear,
            Some("number") => First::Number,
            _ => First::Same,
        };
        Help { shift: on("SHIFT"), fold: on("FOLD"), clear: on("CLEAR"), first }
    }
}

/// 미주 문단 하나를 고친다. rhwp의 각주 글 함수는 미주도 받는다.
fn change(core: &mut DocumentCore, spot: &Spot, op: &str, help: Help) -> Result<(), String> {
    let at = &spot.from;
    let right = core.document().sections[at.s].section_def.page_def.margin_right;
    if help.fold {
        let d = &mut core.document_mut().sections[at.s].section_def.page_def;
        d.margin_right = d.width.saturating_sub(d.margin_left).saturating_sub((spot.width * 75.0).round() as u32);
    }
    let done = write(core, at, op);
    if help.first == First::Number && at.np == 0 && done.is_ok() {
        fold_numbered(core, at)?;
    }
    core.document_mut().sections[at.s].section_def.page_def.margin_right = right;
    let old = done?;
    if help.shift {
        settle(paras_mut(core, at), at.np, op, old);
    }
    if help.clear {
        let end = at.np + usize::from(op == SPLIT);
        paras_mut(core, at)[at.np..=end].iter_mut().for_each(|p| p.stored_text_partition_dirty = true);
    }
    if help.first == First::Clear && at.np == 0 {
        paras_mut(core, at)[0].stored_text_partition_dirty = true;
    }
    as_saved(core, at);
    Ok(())
}

/// 미주 첫 문단에 붙어 그려지는 번호의 글과, 그 대신 지워지는 앞 글자 수(rhwp의 `prepend_endnote_marker_text`).
fn number_text(n: &Endnote) -> (String, usize) {
    let p = &n.paragraphs[0];
    let field = p.controls.iter().zip(p.control_text_positions()).find_map(|(c, at)| match c {
        Control::AutoNumber(a) if at == 0 && a.number_type == AutoNumberType::Endnote => Some(a),
        _ => None,
    });
    let decimal = |f: u8| format_number(n.number, NumberFormat::from_hwp_format(f));
    let letter = |c: u16| char::from_u32(u32::from(c)).filter(|c| *c != '\0');
    let some = |c: char| Some(c).filter(|c| *c != '\0');
    let (before, number, after, lead) = match field {
        Some(a) => (some(a.prefix_char), decimal(a.format), some(a.suffix_char), usize::from(p.text.starts_with(' '))),
        None => {
            let blank = p.text.chars().take_while(|c| matches!(c, ' ' | '\u{a0}' | '\u{2007}')).count();
            let after = letter(n.after_decoration_letter).unwrap_or(')');
            (letter(n.before_decoration_letter), decimal(n.number_shape as u8), Some(after), blank)
        }
    };
    let blank = field.is_none().then_some(' ');
    (before.into_iter().chain(number.chars()).chain(after).chain(blank).collect(), lead)
}

/// 미주 첫 문단의 줄을, 번호가 글로 들어 있는 사본을 접어 얻는다.
fn fold_numbered(core: &mut DocumentCore, at: &At) -> Result<(), String> {
    let Control::Endnote(n) = &core.document().sections[at.s].paragraphs[at.p].controls[at.c] else { return Err("미주".into()) };
    let ((number, lead), mut kept) = (number_text(n), n.paragraphs[0].clone());
    let len = number.chars().count();
    let mut made = kept.clone();
    let shape = made.char_shape_id_at(0);
    made.delete_text_at(0, lead);
    made.insert_text_at(0, &number);
    if let Some(id) = shape {
        made.apply_char_shape_range(0, len, id);
    }
    let by = kept.char_offsets.get(lead).zip(made.char_offsets.get(len)).map_or(0, |(a, b)| i64::from(*b) - i64::from(*a));
    paras_mut(core, at)[0] = made;
    core.insert_text_in_footnote_native(at.s, at.p, at.c, 0, len, "").map_err(|x| short(&x))?;
    kept.line_segs = std::mem::take(&mut paras_mut(core, at)[0].line_segs);
    for l in kept.line_segs.iter_mut().skip(1) {
        l.text_start = (i64::from(l.text_start) - by).max(0) as u32;
    }
    paras_mut(core, at)[0] = kept;
    Ok(())
}

/// 고치고, 고치기 전 문단의 아래 끝을 답한다.
fn write(core: &mut DocumentCore, at: &At, op: &str) -> Result<Option<i32>, String> {
    let p = &paras_of(core, at)[at.np];
    let (start, end, old) = (if at.np == 0 { after_number(p) } else { 0 }, chars(p), bottom(p));
    let (s, para, c, np) = (at.s, at.p, at.c, at.np);
    match op {
        LETTER => core.insert_text_in_footnote_native(s, para, c, np, end, "가"),
        LONG => core.insert_text_in_footnote_native(s, para, c, np, start, &SENTENCE.repeat(12)),
        _ => core.split_paragraph_in_footnote_native(s, para, c, np, start.max(end / 2), None),
    }
    .map_err(|x| short(&x))?;
    Ok(old)
}

/// 고친 문단 `np`의 아래 끝이 `old`에서 달라진 만큼 같은 미주의 뒤 문단을 민다.
fn settle(paras: &mut [Paragraph], np: usize, op: &str, old: Option<i32>) {
    let mut next = np + 1;
    let mut now = bottom(&paras[np]);
    if let (SPLIT, Some(top)) = (op, now) {
        // 나눈 뒤 문단은 앞 문단의 아래에서 시작한다.
        let first = paras[next].line_segs.first().map_or(0, |l| l.vertical_pos);
        paras[next].line_segs.iter_mut().for_each(|l| l.vertical_pos += top - first);
        now = bottom(&paras[next]);
        next += 1;
    }
    if let (Some(old), Some(now)) = (old, now) {
        push(paras, next, now - old);
    }
}

/// 오류의 이름만(값에는 글이 들 수 있다).
fn short(x: &impl std::fmt::Debug) -> String {
    format!("{x:?}").split([' ', '(', '{']).next().unwrap_or("").to_string()
}

/// 제품의 저장 길. `touched`는 고친 구역.
fn save(e: &mut DocEngine, touched: Option<usize>) -> Result<Vec<u8>, String> {
    let mut snap = e.export_for_save().map_err(|x| format!("내보내기 {:?}", x.code))?;
    if let Some(s) = touched {
        snap.journal.touch(s as u32, e.core_for_test().document().sections[s].paragraphs.len() as u32);
    }
    let (out, _) = merge(&snap.base, &snap.r1, &snap.journal, &PreserveOptions::default()).map_err(|x| short(&x))?;
    verify_units(&snap.base, &out, &snap.r1, &snap.journal).map_err(|x| short(&x))?;
    verify(&out, &snap.r1, &snap.text, &snap.pictures, &snap.shapes).map_err(|x| short(&x))?;
    Ok(out)
}

/// 문단에 남은 줄 배치: 줄 수, 가장 넓은 줄의 오른쪽 끝(px), rhwp가 스스로 잰 줄인가. 줄이 없으면 그릴 때마다 단 폭으로 접는다.
#[derive(Debug, Clone, Copy)]
struct Lines {
    count: usize,
    width: f64,
    made: bool,
}

impl std::fmt::Display for Lines {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}줄 {:.0}px{}", self.count, self.width, if self.made { "(잼)" } else { "" })
    }
}

fn lines_of(p: &Paragraph) -> Lines {
    let right = p.line_segs.iter().map(|l| l.column_start + l.segment_width).max().unwrap_or(0);
    Lines { count: p.line_segs.len(), width: f64::from(right) / 75.0, made: p.line_segs.iter().any(|l| l.tag & MADE != 0) }
}

/// 줄 배치의 세로 자리로 볼 때 앞 문단의 글 안에서 시작하는 문단의 수. 앞 문단의 처음보다 위면 단이나 쪽이 바뀐 것이라 세지 않는다.
fn stacks(paras: &[Paragraph]) -> usize {
    let inside = |a: &Paragraph, b: &Paragraph| -> Option<bool> {
        let (first, last, next) = (a.line_segs.first()?, a.line_segs.last()?, b.line_segs.first()?);
        Some((first.vertical_pos..last.vertical_pos + last.line_height).contains(&next.vertical_pos))
    };
    paras.windows(2).filter(|w| inside(&w[0], &w[1]) == Some(true)).count()
}

/// 두 화면에서 자리나 글이 달라진 문단 수(본문, 미주, 그 밖). 쪽 수가 다르면 넷째가 참이다.
fn unlike(a: &Scene, b: &Scene) -> (usize, usize, usize, bool) {
    let mut out = (0, 0, 0, a.pages != b.pages);
    let mut keys: Vec<&Owner> = a.lines.keys().chain(b.lines.keys()).collect();
    keys.sort();
    keys.dedup();
    for k in keys {
        if !same_lines(a.lines.get(k), b.lines.get(k)) {
            match k {
                Owner::Body(..) => out.0 += 1,
                Owner::Note(..) => out.1 += 1,
                Owner::Other(_) => out.2 += 1,
            }
        }
    }
    out
}

fn same_lines(a: Option<&Vec<Line>>, b: Option<&Vec<Line>>) -> bool {
    let (a, b) = (a.map_or(&[][..], Vec::as_slice), b.map_or(&[][..], Vec::as_slice));
    a.len() == b.len() && a.iter().zip(b).all(|(x, y)| x.same(y))
}

/// 고치기 앞뒤의 화면을 견준 것. 움직인 것은 문단으로 센다.
#[derive(Debug, Default)]
struct Moved {
    body: usize,
    other: usize,
    /// 고친 문단보다 앞에 그려지는 미주 문단.
    before: usize,
    /// 뒤에 그려지는 미주 문단 가운데 자리가 움직인 것.
    after: usize,
    /// 뒤의 미주 문단 가운데 글이나 줄 나눔, 가로 자리가 달라진 것.
    broken: usize,
    /// 뒤의 미주 문단 가운데 같은 쪽에서 줄 사이나 앞 문단과의 사이가 달라진 것.
    gaps: usize,
    /// 새로 겹친 줄, 단 아래로 넘친 줄.
    piled: usize,
    over: usize,
    /// 고친 문단의 줄이 단의 오른쪽 끝을 새로 넘은 거리(px).
    wide: f64,
    /// 고친 문단의 줄 수.
    lines: (usize, usize),
    /// 고친 문단에 그려진 글자가 모자란다.
    lost: bool,
}

/// 문단의 글 줄(개체는 뺀다).
fn texts(s: &Scene, k: (usize, usize)) -> Vec<&Line> {
    s.lines.get(&Owner::Note(k.0, k.1)).into_iter().flatten().filter(|l| !l.object).collect()
}

fn letters(v: &[&Line]) -> usize {
    v.iter().flat_map(|l| l.text.chars()).filter(|c| !c.is_whitespace()).count()
}

/// 미주 글 줄을 그려진 차례로 볼 때 (앞 줄의 아래로 파고든 줄, 단 아래로 넘친 줄).
fn crowded(s: &Scene) -> (usize, usize) {
    let mut lines: Vec<&Line> =
        s.lines.iter().filter(|(k, _)| matches!(k, Owner::Note(..))).flat_map(|(_, v)| v).filter(|l| !l.object).collect();
    lines.sort_by(|a, b| (a.page, a.col.0).partial_cmp(&(b.page, b.col.0)).expect("수").then(a.y.total_cmp(&b.y)));
    let piled = lines.windows(2).filter(|w| w[0].beside(w[1]) && w[1].y - w[0].y > NEAR && w[1].y < w[0].y + w[0].height * 0.6).count();
    let same = lines.windows(2).filter(|w| w[0].beside(w[1]) && (w[1].y - w[0].y).abs() <= NEAR && w[1].x < w[0].right - 1.0).count();
    (piled + same, lines.iter().filter(|l| l.y + l.height > l.col.2 + 2.0).count())
}

/// `at`은 고친 가상 문단. `grown`은 고친 뒤 늘어난 문단 수, `put`은 넣은 글자 수(빈칸 빼고).
fn moved(a: &Scene, b: &Scene, at: (usize, usize), grown: usize, put: usize) -> Moved {
    let mut out = Moved::default();
    let mut keys: Vec<Owner> = a.lines.keys().chain(b.lines.keys()).copied().collect();
    keys.sort();
    keys.dedup();
    for k in keys {
        let changed = !same_lines(a.lines.get(&k), b.lines.get(&k));
        match k {
            Owner::Body(..) => out.body += usize::from(changed),
            // 새로 생긴 쪽의 머리말 따위는 움직인 것이 아니다.
            Owner::Other(p) => out.other += usize::from(changed && p < a.pages.min(b.pages)),
            Owner::Note(s, v) if (s, v) < at => out.before += usize::from(changed),
            Owner::Note(..) => {}
        }
    }
    let (was, now) = (texts(a, at), (0..=grown).flat_map(|i| texts(b, (at.0, at.1 + i))).collect::<Vec<_>>());
    out.lines = (was.len(), now.len());
    out.lost = letters(&now) < letters(&was) + put;
    // 줄 끝의 빈칸은 단 밖에 놓여도 된다.
    let space = |l: &Line| if l.text.ends_with(' ') { l.height / 2.0 } else { 0.0 };
    let past = |v: &[&Line]| v.iter().map(|l| l.right - space(l) - l.col.0 - l.col.1).fold(0.0, f64::max);
    out.wide = past(&now) - past(&was);

    let last = a.lines.keys().filter_map(|k| if let Owner::Note(s, v) = k { (*s == at.0).then_some(*v) } else { None }).max().unwrap_or(0);
    let (mut up_a, mut up_b) = (was.last().copied(), now.last().copied());
    for v in at.1 + 1..=last {
        let (x, y) = (a.lines.get(&Owner::Note(at.0, v)), b.lines.get(&Owner::Note(at.0, v + grown)));
        out.after += usize::from(!same_lines(x, y));
        let (x, y) = (texts(a, (at.0, v)), texts(b, (at.0, v + grown)));
        let broken = x.len() != y.len() || x.iter().zip(&y).any(|(a, b)| !a.same_shape(b));
        out.broken += usize::from(broken);
        // 사이는 앞뒤 모두 같은 단에 놓인 이웃 줄에서만 견준다.
        let gap = |a: Option<&Line>, b: Option<&Line>| a.zip(b).filter(|(a, b)| a.beside(b)).map(|(a, b)| b.y - a.y);
        let differs = |a: Option<f64>, b: Option<f64>| a.zip(b).is_some_and(|(a, b)| (a - b).abs() > NEAR);
        let head = differs(gap(up_a, x.first().copied()), gap(up_b, y.first().copied()));
        let inner = !broken && x.windows(2).zip(y.windows(2)).any(|(a, b)| differs(gap(Some(a[0]), Some(a[1])), gap(Some(b[0]), Some(b[1]))));
        out.gaps += usize::from(head || inner);
        (up_a, up_b) = (x.last().copied().or(up_a), y.last().copied().or(up_b));
    }
    let (p, q) = (crowded(a), crowded(b));
    (out.piled, out.over) = (q.0.saturating_sub(p.0), q.1.saturating_sub(p.1));
    out
}

/// 고쳐 볼 문단.
#[derive(Clone)]
struct Spot {
    /// (그리는 구역, 가상 문단).
    at: (usize, usize),
    from: At,
    class: Class,
    /// 그려지는 단의 폭(px).
    width: f64,
    page: u32,
    /// 같은 미주에 뒤 문단이 있다.
    followed: bool,
}

/// 고칠 수 있는 문단(본문 문단에 바로 달리고, 그 문단이 통째로 열리고, 개체가 없고 그려졌다)을 그려진 차례로.
fn ready(e: &DocEngine, now: &Scene) -> Vec<Spot> {
    let (core, base) = (e.core_for_test(), e.base_for_test());
    let inner = env("BITGEUL_ENDNOTE_INNER").is_some();
    let heads = env("BITGEUL_ENDNOTE_HEADS").is_some();
    let one = |(k, from): (&(usize, usize), &At)| {
        let open = base.as_ref().is_some_and(|b| match b.unit_lock(from.s as u32, from.p as u32) {
            UnitLock::Inner(_) => inner,
            lock => *lock == UnitLock::Open,
        });
        if !from.path.is_empty() || !open || (heads && from.np > 0) {
            return None;
        }
        let paras = paras_of(core, from);
        let p = paras.get(from.np)?;
        let line = texts(now, *k).first().copied()?;
        let good = !p.controls.iter().any(is_object);
        let class = class_of(core, line, from.s);
        good.then(|| Spot { at: *k, from: from.clone(), class, width: line.col.1, page: line.page, followed: from.np + 1 < paras.len() })
    };
    sources(core).iter().filter_map(one).collect()
}

/// 처음 것, 같은 미주에 뒤 문단이 있는 것, 여러 문단 미주의 끝 문단, 끝 것, 그리고 고르게 띄운 것을 차례로 `n`개까지.
fn choose(all: &[Spot], n: usize) -> Vec<Spot> {
    let tail = all.iter().position(|s| s.from.np > 0 && !s.followed);
    let order = [Some(0), all.iter().position(|s| s.followed), tail, all.len().checked_sub(1)].into_iter().flatten();
    let mut out: Vec<Spot> = Vec::new();
    for s in order.chain((1..=n).map(|i| i * all.len() / (n + 1))).filter_map(|i| all.get(i)) {
        if out.len() < n && !out.iter().any(|x| x.at == s.at) {
            out.push(s.clone());
        }
    }
    out
}

/// 저장이 거절됐을 때, 같은 본문 문단에 제품의 명령으로 글자 하나를 넣은 것도 거절되는가.
fn body_refused(o: &[u8], at: &At) -> bool {
    let Ok(mut e) = DocEngine::open(o) else { return true };
    let end = chars(&e.core_for_test().document().sections[at.s].paragraphs[at.p]) as u32;
    let pos = TextPos { section: at.s as u32, para: at.p as u32, offset: end, cell: vec![] };
    e.apply(&[EditCmd::InsertText { at: pos, text: "가".into() }], 0).is_err() || save(&mut e, None).is_err()
}

fn edit_doc(o: &[u8], name: &str) -> Counts {
    let mut n = Counts::new();
    let Ok(mut e) = DocEngine::open(o) else { return n };
    if !matches!(e.format(), DocFormat::Hwp | DocFormat::Hwpx) || !e.editability().editable || e.ensure_base_for_test().is_err() {
        add(&mut n, "보기만(문서)", 1);
        return n;
    }
    let opened = scene(e.core_for_test());
    let all = ready(&e, &opened);
    let spots = choose(&all, env("BITGEUL_ENDNOTE_SPOTS").and_then(|v| v.parse().ok()).unwrap_or(3));
    if spots.is_empty() {
        add(&mut n, "고칠 수 있는 문단 없음(문서)", 1);
        return n;
    }
    let help = Help::from_env();
    let ops = env("BITGEUL_ENDNOTE_OPS").unwrap_or_else(|| [LETTER, LONG, SPLIT].join(","));

    // 견줌: 아무것도 고치지 않고 미주가 있는 구역만 다시 조판한 화면.
    batch(&mut e, |core| {
        core.document_mut().sections[spots[0].from.s].raw_stream = None;
        core.refresh_section_native(spots[0].from.s).expect("다시 조판");
    });
    let mut before = scene(e.core_for_test());
    let still = unlike(&opened, &before);
    if still != (0, 0, 0, false) {
        eprintln!("{name} 고치지 않고 다시 조판만 해도 움직임(본문, 미주, 그 밖, 쪽 수) {still:?}");
        add(&mut n, "고치지 않고 다시 조판만 해도 움직임(문서)", 1);
    }

    let mut kinds: BTreeMap<String, bool> = BTreeMap::new();
    for spot in &spots {
        for op in ops.split(',') {
            let (at, kind) = (&spot.from, spot.class.name());
            let kept = paras_of(e.core_for_test(), at).to_vec();
            let (got, stacked) = (lines_of(&kept[at.np]), stacks(&kept));
            let key = |what: &str| format!("[{kind}] {op}: {what}");
            // 나눈 한쪽이 비면 그 문단은 그려지지 않아 사이를 견줄 수 없다.
            if op == SPLIT && chars(&kept[at.np]) < after_number(&kept[at.np]) + 2 {
                add(&mut n, key("나눌 글이 없음"), 1);
                continue;
            }
            if let Err(why) = batch(&mut e, |core| change(core, spot, op, help)) {
                add(&mut n, key(&format!("rhwp가 거절 {why}")), 1);
                continue;
            }
            let after = scene(e.core_for_test());
            let folded = lines_of(&paras_of(e.core_for_test(), at)[at.np]);
            let put = match op {
                LETTER => 1,
                LONG => 12 * SENTENCE.chars().filter(|c| *c != ' ').count(),
                _ => 0,
            };
            let m = moved(&before, &after, spot.at, usize::from(op == SPLIT), put);
            let saved = save(&mut e, Some(at.s));
            let opened = saved.as_ref().ok().map(|b| DocEngine::open(b));
            let again = opened.as_ref().map(|x| match x {
                Ok(x) => unlike(&after, &scene(x.core_for_test())),
                Err(_) => (usize::MAX, 0, 0, true),
            });
            let note = opened.as_ref().and_then(|x| Some(paras_of(x.as_ref().ok()?.core_for_test(), at)));
            let stored = note.map(|v| lines_of(&v[at.np]));
            let deeper = note.is_some_and(|v| stacks(v) > stacked);
            let grew = m.lines.0 != m.lines.1;
            let stray = m.body + m.other + m.before > 0 || (!grew && op == LETTER && m.after > 0);
            let harm = stray || m.broken + m.gaps + m.piled + m.over > 0 || m.lost || m.wide > 1.0;
            let clean = !harm && again == Some((0, 0, 0, false));
            add(&mut n, key("해 봄"), 1);
            add(&mut n, key("줄 수가 달라짐"), usize::from(grew));
            add(&mut n, key("본문이 움직임"), usize::from(m.body > 0));
            add(&mut n, key("머리말·각주 따위가 움직임"), usize::from(m.other > 0));
            add(&mut n, key("앞 미주가 움직임"), usize::from(m.before > 0));
            add(&mut n, key("줄이 늘지 않았는데 뒤 미주가 움직임"), usize::from(!grew && op == LETTER && m.after > 0));
            add(&mut n, key("뒤 미주의 줄 나눔이 달라짐"), usize::from(m.broken > 0));
            add(&mut n, key("뒤 미주의 사이가 달라짐"), usize::from(m.gaps > 0));
            add(&mut n, key("줄이 새로 겹침"), usize::from(m.piled > 0));
            add(&mut n, key("단 아래로 넘침"), usize::from(m.over > 0));
            add(&mut n, key("고친 줄이 단의 오른쪽을 넘음"), usize::from(m.wide > 1.0));
            add(&mut n, key("고친 글이 다 그려지지 않음"), usize::from(m.lost));
            add(&mut n, key("쪽 수가 달라짐"), usize::from(before.pages != after.pages));
            add(&mut n, key("저장됨"), usize::from(saved.is_ok()));
            // rhwp는 단보다 넓은 줄을 그릴 때 다시 접지만, 한/글은 저장된 줄을 믿는다.
            add(&mut n, key("저장본의 줄이 단보다 넓음"), usize::from(stored.is_some_and(|x| x.width > spot.width + 1.0)));
            add(&mut n, key("저장본에서 같은 미주의 문단이 겹친 자리로 적힘"), usize::from(deeper));
            add(&mut n, key("저장본에 줄이 없음"), usize::from(stored.is_some_and(|x| x.count == 0)));
            add(&mut n, key("다시 연 화면이 다름"), usize::from(again.is_some_and(|x| x != (0, 0, 0, false))));
            add(&mut n, key("화면이 깨끗함"), usize::from(!harm));
            add(&mut n, key("모두 깨끗함"), usize::from(clean));
            *kinds.entry(kind.clone()).or_insert(true) &= clean;
            if let Err(why) = &saved {
                let body = if body_refused(o, at) { "본문 글자도 거절" } else { "본문 글자는 저장" };
                add(&mut n, key(&format!("저장 거절 {why}({body})")), 1);
            }
            // 되돌리기: 고치기 전 문단 목록을 도로 놓는다.
            batch(&mut e, |core| {
                *paras_mut(core, at) = kept;
                core.document_mut().sections[at.s].raw_stream = None;
                core.refresh_section_native(at.s).expect("다시 조판");
            });
            let back = scene(e.core_for_test());
            let same = unlike(&before, &back) == (0, 0, 0, false);
            add(&mut n, key("되돌린 화면이 다름"), usize::from(!same));
            eprintln!(
                "{name} {}#{} 뒤 문단 {} [{kind}] {op}: {m:?} 쪽 {}→{} 저장 {:?} 다시 연 것과 다름 {again:?} 되돌림 {same} 단 폭 {:.0} 줄 배치 받은 것 {} 모형 {folded} \
                 저장본 {}{}{}",
                spot.at.0,
                spot.at.1,
                spot.followed,
                before.pages,
                after.pages,
                saved.as_ref().map(Vec::len),
                spot.width,
                got,
                stored.map_or("없음".into(), |x| x.to_string()),
                if deeper { " 겹쳐 적힘" } else { "" },
                if clean && same { "" } else { " !" },
            );
            before = back;
        }
    }
    let restored = save(&mut e, None);
    add(&mut n, "되돌린 저장본이 받은 바이트와 같음(문서)", usize::from(restored.as_ref().is_ok_and(|b| b == o)));
    add(&mut n, "되돌린 저장본이 받은 바이트와 다름(문서)", usize::from(restored.as_ref().is_ok_and(|b| b != o)));
    if let Err(why) = &restored {
        add(&mut n, format!("되돌린 저장 거절 {why}(문서)"), 1);
    }
    add(&mut n, "고쳐 본 문서(문서)", 1);
    for (kind, clean) in &kinds {
        add(&mut n, format!("[{kind}] 고쳐 봄(문서)"), 1);
        add(&mut n, format!("[{kind}] 모든 고침이 깨끗함(문서)"), usize::from(*clean));
    }
    let same = restored.map(|b| b == o);
    eprintln!("{name} 고칠 수 있는 문단 {} 본 것 {} 갈래 {kinds:?} 되돌린 바이트 {same:?}", all.len(), spots.len());
    n
}

#[test]
#[ignore = "미주 재기: BITGEUL_CORPUS_DIR가 있을 때 --ignored로 돌린다"]
fn endnote_edits() {
    each(edit_doc);
}

// ---- 걸리는 시간 ----

/// `f`에 걸린 시간(ms): (이 실이 CPU를 쓴 시간, 벽시계). 다른 일로 바쁜 컴퓨터에서는 벽시계가 훨씬 길다. CPU 시간을 못 읽으면 벽시계를
/// 답한다.
fn timed(f: impl FnOnce()) -> (f64, f64) {
    let cpu = || std::fs::read_to_string("/proc/thread-self/schedstat").ok()?.split(' ').next()?.parse::<f64>().ok();
    let (t, from) = (Instant::now(), cpu());
    f();
    let wall = t.elapsed().as_secs_f64() * 1000.0;
    (from.zip(cpu()).map_or(wall, |(a, b)| (b - a) / 1e6), wall)
}

/// CPU 시간의 가운데 값과 가장 큰 값, 벽시계의 가운데 값.
fn mid_max(v: &[(f64, f64)]) -> (f64, f64, f64) {
    let sorted = |f: fn(&(f64, f64)) -> f64| {
        let mut v: Vec<f64> = v.iter().map(f).collect();
        v.sort_by(f64::total_cmp);
        v
    };
    let (cpu, wall) = (sorted(|t| t.0), sorted(|t| t.1));
    let mid = |v: &[f64]| v.get(v.len() / 2).copied().unwrap_or(0.0);
    (mid(&cpu), cpu.last().copied().unwrap_or(0.0), mid(&wall))
}

/// 문서마다 고칠 문단 셋에 글자를 셋씩 친다.
fn time_doc(o: &[u8], name: &str) -> Counts {
    let mut n = Counts::new();
    let Ok(mut e) = DocEngine::open(o) else { return n };
    if !e.editability().editable || e.ensure_base_for_test().is_err() {
        return n;
    }
    let spots = choose(&ready(&e, &scene(e.core_for_test())), 3);
    let Some(first) = spots.first() else { return n };
    let (mut typed, mut drawn, mut table) = (Vec::new(), Vec::new(), Vec::new());
    for s in &spots {
        for _ in 0..3 {
            typed.push(timed(|| batch(&mut e, |core| change(core, s, LETTER, Help::default())).expect("글자")));
            let page = s.page.min(e.page_count() - 1);
            drawn.push(timed(|| drop(e.render_svg(page))));
            table.push(timed(|| drop(sources(e.core_for_test()))));
        }
    }
    // 견줌: 미주가 달린 본문 문단에 제품의 명령으로 글자를 친다.
    let mut body = Vec::new();
    if let Ok(mut e) = DocEngine::open(o) {
        let pos = TextPos { section: first.from.s as u32, para: first.from.p as u32, offset: 0, cell: vec![] };
        for i in 0..3 {
            let mut done = false;
            let t = timed(|| done = e.apply(&[EditCmd::InsertText { at: pos.clone(), text: "가".into() }], i * 10_000).is_ok());
            body.extend(done.then_some(t));
        }
    }
    let ((mid, max, wall), kind) = (mid_max(&typed), first.class.name());
    let slot = match mid {
        t if t > 1000.0 => "1초 넘음",
        t if t > 300.0 => "0.3초에서 1초",
        t if t > 100.0 => "0.1초에서 0.3초",
        _ => "0.1초까지",
    };
    add(&mut n, format!("[{kind}] 글자 하나 가운데 값 {slot}(문서)"), 1);
    add(&mut n, format!("글자 하나 가운데 값 {slot}(문서)"), 1);
    add(&mut n, "잰 문서(문서)", 1);
    let (d, t, b) = (mid_max(&drawn), mid_max(&table), mid_max(&body));
    eprintln!(
        "{name} [{kind}] 쪽 {} CPU ms(가운데/가장 큼, 벽시계): 글자 하나 {mid:.0}/{max:.0}, {wall:.0} | 쪽 그리기 {:.0}/{:.0}, {:.0} \
         | 자리 표 {:.1}/{:.1}, {:.1} | 본문 글자 {:.0}/{:.0}, {:.0}",
        e.page_count(),
        d.0,
        d.1,
        d.2,
        t.0,
        t.1,
        t.2,
        b.0,
        b.1,
        b.2,
    );
    n
}

#[test]
#[ignore = "미주 재기: BITGEUL_CORPUS_DIR가 있을 때 release로 --ignored"]
fn endnote_times() {
    each(time_doc);
}

// ---- 표본 없이 ----

/// 본문 문단 셋에 미주가 하나씩 있는 한 단 문서.
fn made(hwpx: bool) -> Vec<u8> {
    use bitgeul_core::testkit::{edit_fixture, EditFixture};

    let mut d = DocumentCore::from_bytes(&edit_fixture(EditFixture::Plain { pages: 2 })).expect("열기");
    for p in [2, 4, 6] {
        d.insert_endnote_native(0, p, 2).expect("미주");
        let c = d.document().sections[0].paragraphs[p].controls.iter().position(|c| matches!(c, Control::Endnote(_))).expect("미주");
        d.insert_text_in_footnote_native(0, p, c, 0, 2, "미주의 글이다").expect("글");
    }
    d.document_mut().sections[0].raw_stream = None;
    if hwpx { d.export_hwpx_native() } else { d.export_hwp_native() }.expect("내보내기")
}

/// 표본 없이도 몸통이 돈다.
#[test]
fn endnote_gate_body_on_testkit() {
    for hwpx in [false, true] {
        let o = made(hwpx);
        let n = shape_doc(&o, "시험");
        for (k, v) in [
            ("미주", 3),
            ("미주 문단", 3),
            ("갈래 한 단 같은 폭(문서)", 1),
            ("고칠 수 있는 문단(본문 문단이 열리고 개체 없음)", 3),
            ("번호: 모두 맞음(문서)", 1),
        ] {
            assert_eq!(n.get(k), Some(&v), "hwpx={hwpx} {k}: {n:?}");
        }
        let n = edit_doc(&o, "시험");
        for op in [LETTER, LONG, SPLIT] {
            for (what, v) in [("해 봄", Some(&3)), ("저장됨", Some(&3)), ("본문이 움직임", None), ("앞 미주가 움직임", None)] {
                assert_eq!(n.get(&format!("[한 단 같은 폭] {op}: {what}")), v, "hwpx={hwpx} {op} {what}: {n:?}");
            }
        }
        assert_eq!(n.get("되돌린 저장본이 받은 바이트와 같음(문서)"), Some(&1), "hwpx={hwpx}: {n:?}");
        assert_eq!(time_doc(&o, "시험").get("잰 문서(문서)"), Some(&1));
    }
}
