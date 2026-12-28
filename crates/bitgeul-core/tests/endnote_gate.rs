//! 미주 재기: 이미 있는 미주의 글을 고치는 길(M5 18절)을 표본에서 숫자로만 뽑는다. 통과·실패를 가르지 않는다.
//!
//! `BITGEUL_CORPUS_DIR=<폴더> cargo test -p bitgeul-core --all-features --test endnote_gate -- --ignored --nocapture <이름>`
//!
//! 고치기·저장·되돌리기는 제품의 명령이다(`DocEngine::apply`·`export_for_save`·`undo`).
//!
//! - `endnote_shape`: 미주가 있는 문서의 갈래(놓이는 곳, 구역 수, 그려지는 단 수, 원래 구역과 그리는 곳의 폭), 개체 없는 문단, 잠긴 본문
//!   문단, 칸·글상자 안의 미주, 원본 번호와 우리 셈.
//! - `endnote_columns`: 줄을 접을 때 쓰는 단의 폭이 미주가 그려진 단의 폭과 같은가, 단들의 너비가 달라 닫은 문서가 있는가.
//! - `endnote_edits`: 미주 문단에 글자 하나, 줄이 느는 긴 글, 문단 나누기와 합치기, 두 문단에 걸친 지우기를 하고 움직인 글자와 저장, 다시 연 화면, 되돌린 것을 본다.
//! - `note_restyled`: hwp의 각주·미주·머리말·꼬리말·글상자에서 스타일이 다른 두 문단을 합쳤다 나눈 뒤 본문 문단의 줄 배치가 받은 그대로 저장되는가.
//! - `endnote_makes`: 첫째·가운데·마지막 미주의 바로 앞에 넣기, 그 번호 뒤에 글자 하나, 그 미주 지우기(M5 19절). 먼저 말한 까닭과 명령의 답, 저장본의
//!   번호, 다른 문단의 바이트(미주 번호 말고), 다시 연 화면, 되돌린 바이트를 본다. `endnote_makes_new`는 미주가 없던 문서에 하나를 넣는다.
//! - `note_cuts`: 각주나 미주가 든 본문 문단을 앞뒤 문단에 걸쳐 지우고, 그것이 든 표와 그 표의 줄을 지운다. 그대로 한 것과 먼저 하나를 넣고 한 것마다
//!   명령의 답과 저장, 저장본을 다시 열었을 때 번호가 우리 셈과 같은가, 되돌린 바이트를 본다(M5 20절). 한 줄에 하나씩(`CASE`) 찍어 두 판을 견준다.
//!   `note_restart_cuts`는 각주나 미주의 새 번호만 든 본문 문단으로 같은 일을 한다.
//! - `note_cell_cuts`: 주가 둘 넘게 든 표에서 마지막이 아닌 주마다 그 칸 문단을 걸쳐 지운다. 표의 잠금(통째로, 안쪽만)과 답, 되돌린 바이트를 본다.
//! - `endnote_times`(release로): 글자 하나에 걸리는 시간. 본문에 글자를 넣는 시간과 견준다.
//!
//! 환경 변수: `BITGEUL_CORPUS_DIR`(없으면 통과), `BITGEUL_CORPUS_PICK`(`hwp:3,hwpx:*`), `BITGEUL_CORPUS_SHARD`(`k/n`),
//! `BITGEUL_CORPUS_DOC_SECS`(기본 600), `BITGEUL_ENDNOTE_SPOTS`(문서마다 고칠 문단 수, 기본 3. `note_cuts`는 1이면 가운데 것만), `BITGEUL_ENDNOTE_OPS`(`글자,긴 글,나누기`),
//! `BITGEUL_ENDNOTE_HEADS=1`(미주의 첫 문단만 고친다).
//! 남의 문서이므로 형식과 순번, 숫자만 찍는다.
#![cfg(feature = "testkit")]

use std::collections::BTreeMap;
use std::io::{Cursor, Read};
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use bitgeul_core::engine::{DocEngine, NoteKind};
use bitgeul_core::preserve::hwpx::{section_paths, section_prefix, top_units};
use bitgeul_core::preserve::records::{
    cfb_streams, compressed, parse_recs, plain, section_names, unit_slices, TAG_CTRL_HEADER, TAG_PARA_HEADER, TAG_PARA_LINE_SEG,
};
use bitgeul_core::preserve::locks::Need;
use bitgeul_core::preserve::{merge, verify, verify_units, PreserveOptions, UnitLock};
use bitgeul_core::protocol::{CellStep, DocFormat, EditCmd, NoEndnote, NoNote, TableRef, TextPos};
use bitgeul_core::session::WORKER_STACK_BYTES;
use rhwp::model::control::{AutoNumberType, Control};
use rhwp::model::document::Section;
use rhwp::model::footnote::{Endnote, FootnoteNumbering, FootnotePlacement};
use rhwp::model::paragraph::Paragraph;
use rhwp::renderer::render_tree::{BoundingBox, RenderNode, RenderNodeType};
use rhwp::DocumentCore;
use serde_json::Value;

/// rhwp가 스스로 잰 줄의 표지.
const MADE: u32 = 0x8000_0000;
/// 그림의 레코드(HWPTAG_SHAPE_COMPONENT_PICTURE). 몸 71..73이 묶음 번호다.
const TAG_PICTURE: u16 = 85;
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

/// 미주가 있는 표본마다 `f`를 돌린다(`each_with`).
fn each(f: fn(&[u8], &str) -> Counts) {
    each_with(|b| written(b).is_none_or(|v| !v.is_empty()), f);
}

/// 어느 구역의 본문이든 `has`인 표본마다 `f`를 따로 난 실에서 돌리고 센 것을 더해 찍는다. `f`는 (바이트, `hwp#3` 꼴의 이름)을 받는다.
fn each_with(has: fn(&[u8]) -> bool, f: fn(&[u8], &str) -> Counts) {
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
            if !bodies.iter().any(|b| has(b)) {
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

/// `scene`과 같되 쪽마다 rhwp의 묵은 셈을 버린다(엔진의 길과 같다. `src/redraw.rs`): 미주와 표가 함께 든 문서는 쪽을 이어 지으면 칸 글이 밀릴 수 있다.
fn fresh(e: &mut DocEngine) -> Scene {
    let (pages, mut lines) = (e.core_for_test().page_count(), BTreeMap::new());
    for page in 0..pages {
        e.trim_caches();
        let mut look = Look { core: e.core_for_test(), page, lines };
        if let Ok(t) = look.core.build_page_render_tree(page) {
            look.walk(&t.root, None, (0.0, 0.0, 0.0));
        }
        lines = look.lines;
    }
    Scene { pages, lines }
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

// ---- 단의 폭 ----

fn columns_doc(o: &[u8], name: &str) -> Counts {
    let mut n = Counts::new();
    let Ok(e) = DocEngine::open(o) else {
        add(&mut n, "열지 못함(문서)", 1);
        return n;
    };
    let core = e.core_for_test();
    let now = scene(core);
    let (mut same, mut other, mut worst) = (0, 0, 0f64);
    for (s, v) in sources(core).keys() {
        let (used, _) = e.endnote_columns_for_test(*s);
        for l in now.lines.get(&Owner::Note(*s, *v)).into_iter().flatten().filter(|l| !l.object) {
            let far = used.iter().map(|w| (w - l.col.1).abs()).fold(f64::MAX, f64::min);
            worst = worst.max(far);
            *(if far < 0.1 { &mut same } else { &mut other }) += 1;
        }
    }
    add(&mut n, "미주 줄: 접는 폭이 그린 단의 폭", same);
    add(&mut n, "미주 줄: 접는 폭이 그린 단과 다름", other);
    add(&mut n, "접는 폭이 다른 줄이 있음(문서)", usize::from(other > 0));
    let defs = |s: &Section| s.paragraphs.iter().flat_map(|p| &p.controls).filter(|c| matches!(c, Control::ColumnDef(_))).count();
    let sections = &core.document().sections;
    add(&mut n, "단 정의가 여럿(문서)", usize::from(sections.iter().any(|s| defs(s) > 1)));
    let (used, open) = e.endnote_columns_for_test(sections.len() - 1);
    let uneven = used.windows(2).any(|w| (w[0] - w[1]).abs() >= 0.1);
    add(&mut n, "미주가 놓이는 단들의 너비가 다름(문서)", usize::from(uneven));
    add(&mut n, if open { "여는 문서(문서)" } else { "닫은 문서(문서)" }, 1);
    // 쪽 정보의 단은 그 쪽이 시작할 때의 것이다.
    let page: Option<Value> = core.get_page_info_native(core.page_count() - 1).ok().and_then(|v| serde_json::from_str(&v).ok());
    let first = page.as_ref().and_then(|v| v["columns"][0]["width"].as_f64()).unwrap_or(0.0);
    add(&mut n, "마지막 쪽이 시작할 때의 단과 다름(문서)", usize::from((first - used[0]).abs() >= 1.0));
    add(&mut n, "가로로 놓은 용지(문서)", usize::from(sections.iter().any(|s| s.section_def.page_def.landscape)));
    if other > 0 || uneven || !open {
        eprintln!("{name}\t다른 줄 {other}/{}\t가장 먼 차이 {worst:.1}\t단 {used:.1?}\t연 문서 {open}\t구역 {}", same + other, sections.len());
    }
    n
}

#[test]
#[ignore = "미주 재기: BITGEUL_CORPUS_DIR가 있을 때 --ignored로 돌린다"]
fn endnote_columns() {
    each(columns_doc);
}

// ---- 고쳐 보기 ----

const LETTER: &str = "글자";
const LONG: &str = "긴 글";
const SPLIT: &str = "나누기";
const JOIN: &str = "합치기";
const WIPE: &str = "지우기";
const OPS: [&str; 5] = [LETTER, LONG, SPLIT, JOIN, WIPE];
const SENTENCE: &str = "미주가 길어지면 줄이 늘고 뒤가 밀린다 ";

fn pos_in(at: &At, para: usize, offset: usize) -> TextPos {
    let step = CellStep { control: at.c as u32, cell: 0, para: para as u32 };
    TextPos { section: at.s as u32, para: at.p as u32, offset: offset as u32, cell: vec![step] }
}

/// 미주 문단 하나에 하는 일: 명령, 늘어난 문단 수, 그려진 글자가 줄어들지 않아야 하는 수(빈칸을 뺀 글자의 늘고 줆). 할 수 없는 문단이면 None.
fn command(paras: &[Paragraph], at: &At, op: &str) -> Option<(EditCmd, isize, isize)> {
    let p = &paras[at.np];
    let (start, end) = (if at.np == 0 { after_number(p) } else { 0 }, chars(p));
    let shown = |p: &Paragraph| p.text.chars().filter(|c| !c.is_whitespace()).count() as isize;
    let next = || paras.get(at.np + 1).filter(|p| !p.controls.iter().any(is_object));
    Some(match op {
        LETTER => (EditCmd::InsertText { at: pos_in(at, at.np, end), text: "가".into() }, 0, 1),
        LONG => {
            let text = SENTENCE.repeat(12);
            let put = text.chars().filter(|c| !c.is_whitespace()).count() as isize;
            (EditCmd::InsertText { at: pos_in(at, at.np, start), text }, 0, put)
        }
        // 나눈 한쪽이 비면 그 문단은 그려지지 않아 사이를 견줄 수 없다.
        SPLIT if end >= start + 2 => (EditCmd::SplitParagraph { at: pos_in(at, at.np, start.max(end / 2)) }, 1, 0),
        JOIN => (EditCmd::JoinWithPrevious { at: pos_in(at, at.np + 1, 0) }, -1, shown(next()?)),
        // 이 문단의 가운데부터 다음 문단의 끝까지.
        WIPE => {
            let gone: isize = p.text.chars().skip(end / 2).filter(|c| !c.is_whitespace()).count() as isize;
            (EditCmd::DeleteRange { from: pos_in(at, at.np, start.max(end / 2)), to: pos_in(at, at.np + 1, chars(next()?)) }, -1, -gone)
        }
        _ => return None,
    })
}

/// 오류의 이름만(값에는 글이 들 수 있다).
fn short(x: &impl std::fmt::Debug) -> String {
    format!("{x:?}").split([' ', '(', '{']).next().unwrap_or("").to_string()
}

/// 제품의 저장 길.
fn save(e: &mut DocEngine) -> Result<Vec<u8>, String> {
    save_report(e).map(|(out, _)| out)
}

/// 저장본과, 스타일이 바뀌어 줄 배치를 뺀 단위 수(`MergeReport::restyled`).
fn save_report(e: &mut DocEngine) -> Result<(Vec<u8>, u32), String> {
    let snap = e.export_for_save().map_err(|x| format!("내보내기 {:?}", x.code))?;
    let (out, report) = merge(&snap.base, &snap.r1, &snap.journal, &PreserveOptions::default()).map_err(|x| short(&x))?;
    verify_units(&snap.base, &out, &snap.r1, &snap.journal).map_err(|x| short(&x))?;
    verify(&out, &snap.r1, &snap.text, &snap.pictures, &snap.shapes).map_err(|x| short(&x))?;
    Ok((out, report.restyled))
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
    /// 그 첫째: 고친 문단에서 몇째 뒤, 앞 문단과의 사이(px)의 앞과 뒤.
    gap: Option<(usize, i32, i32)>,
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

/// `at`은 고친 가상 문단. `grown`은 고친 뒤 늘어난 문단 수, `put`은 그 문단에 늘어난 글자 수(빈칸 빼고).
fn moved(a: &Scene, b: &Scene, at: (usize, usize), grown: isize, put: isize) -> Moved {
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
    let (was, now) = (texts(a, at), (0..=grown.max(0) as usize).flat_map(|i| texts(b, (at.0, at.1 + i))).collect::<Vec<_>>());
    out.lines = (was.len(), now.len());
    out.lost = (letters(&now) as isize) < letters(&was) as isize + put;
    // 줄 끝의 빈칸은 단 밖에 놓여도 된다.
    let space = |l: &Line| if l.text.ends_with(' ') { l.height / 2.0 } else { 0.0 };
    let past = |v: &[&Line]| v.iter().map(|l| l.right - space(l) - l.col.0 - l.col.1).fold(0.0, f64::max);
    out.wide = past(&now) - past(&was);

    let last = a.lines.keys().filter_map(|k| if let Owner::Note(s, v) = k { (*s == at.0).then_some(*v) } else { None }).max().unwrap_or(0);
    // 합치거나 지우면 다음 문단이 없어진다. 그것이 빈 문단이면 한 줄이 줄어드는 것이 맞으므로 그 뒤 첫 사이는 견주지 않는다.
    let gone = (-grown).max(0) as usize;
    let tail = texts(a, (at.0, at.1 + gone)).last().copied();
    let (mut up_a, mut up_b) = (if gone > 0 { tail } else { was.last().copied() }, now.last().copied());
    for v in at.1 + 1 + gone..=last {
        let to = v.saturating_add_signed(grown);
        let (x, y) = (a.lines.get(&Owner::Note(at.0, v)), b.lines.get(&Owner::Note(at.0, to)));
        out.after += usize::from(!same_lines(x, y));
        let (x, y) = (texts(a, (at.0, v)), texts(b, (at.0, to)));
        let broken = x.len() != y.len() || x.iter().zip(&y).any(|(a, b)| !a.same_shape(b));
        out.broken += usize::from(broken);
        // 사이는 앞뒤 모두 같은 단에 놓인 이웃 줄에서만 견준다.
        let gap = |a: Option<&Line>, b: Option<&Line>| a.zip(b).filter(|(a, b)| a.beside(b)).map(|(a, b)| b.y - a.y);
        let differs = |a: Option<f64>, b: Option<f64>| a.zip(b).is_some_and(|(a, b)| (a - b).abs() > NEAR);
        let (wide, now) = (gap(up_a, x.first().copied()), gap(up_b, y.first().copied()));
        let head = differs(wide, now);
        let inner = !broken && x.windows(2).zip(y.windows(2)).any(|(a, b)| differs(gap(Some(a[0]), Some(a[1])), gap(Some(b[0]), Some(b[1]))));
        out.gaps += usize::from(head || inner);
        out.gap = out.gap.or(wide.zip(now).filter(|_| head).map(|(a, b)| (v - at.1, a.round() as i32, b.round() as i32)));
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

/// 고칠 수 있는 문단(본문 문단에 바로 달리고, 저장 지도가 그 글을 열었고, 개체가 없고 그려졌다)을 그려진 차례로.
fn ready(e: &DocEngine, now: &Scene) -> Vec<Spot> {
    let (core, base) = (e.core_for_test(), e.base_for_test());
    let heads = env("BITGEUL_ENDNOTE_HEADS").is_some();
    let one = |(k, from): (&(usize, usize), &At)| {
        let step = CellStep { control: from.c as u32, cell: 0, para: from.np as u32 };
        let open = base.as_ref().is_some_and(|b| !b.lock_at(from.s as u32, from.p as u32, &[step], Need::Text));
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
    e.apply(&[EditCmd::InsertText { at: pos, text: "가".into() }], 0).is_err() || save(&mut e).is_err()
}

fn edit_doc(o: &[u8], name: &str) -> Counts {
    let mut n = Counts::new();
    let Ok(mut e) = DocEngine::open(o) else { return n };
    if !matches!(e.format(), DocFormat::Hwp | DocFormat::Hwpx) || !e.editability().editable || e.ensure_base_for_test().is_err() {
        add(&mut n, "보기만(문서)", 1);
        return n;
    }
    let opened = scene(e.core_for_test());
    let ops = env("BITGEUL_ENDNOTE_OPS").unwrap_or_else(|| OPS.join(","));
    let mut all = ready(&e, &opened);
    // 이웃 문단이 있어야 하는 일만 하는 재기에서는 그런 문단에서 고른다.
    all.retain(|s| ops.split(',').any(|op| command(paras_of(e.core_for_test(), &s.from), &s.from, op).is_some()));
    let spots = choose(&all, env("BITGEUL_ENDNOTE_SPOTS").and_then(|v| v.parse().ok()).unwrap_or(3));
    if spots.is_empty() {
        add(&mut n, "고칠 수 있는 문단 없음(문서)", 1);
        return n;
    }

    // 견줌: 고쳤다가 되돌려 다시 조판만 한 화면.
    let first = command(paras_of(e.core_for_test(), &spots[0].from), &spots[0].from, LETTER).expect("글자").0;
    if let Err(why) = e.apply(&[first], 0) {
        add(&mut n, format!("고치기 거절 {:?}(문서)", why.code), 1);
        eprintln!("{name} 거절 {:?}", why.code);
        return n;
    }
    e.undo(0).expect("되돌리기");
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
            let Some((cmd, grown, put)) = command(&kept, at, op) else {
                add(&mut n, key("할 수 없는 문단"), 1);
                continue;
            };
            if let Err(why) = e.apply(&[cmd], 0) {
                add(&mut n, key(&format!("거절 {:?}", why.code)), 1);
                continue;
            }
            let after = scene(e.core_for_test());
            let folded = lines_of(&paras_of(e.core_for_test(), at)[at.np]);
            let m = moved(&before, &after, spot.at, grown, put);
            let saved = save(&mut e);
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
            e.undo(0).expect("되돌리기").expect("되돌릴 것");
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
    let restored = save(&mut e);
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

// ---- 스타일이 다른 문단을 합쳤다 나누기 ----

/// 본문 문단의 줄 배치 레코드(hwp). 안쪽 문단의 것은 뺀다.
fn host_lines(o: &[u8], s: usize, p: usize) -> Option<Vec<Vec<u8>>> {
    let paras = top_paras(o)?;
    let unit = paras.get(s)?.get(p)?;
    let recs = parse_recs(unit).ok()?;
    Some(recs.iter().filter(|r| r.tag == TAG_PARA_LINE_SEG && r.level == 1).map(|r| unit[r.body..r.end].to_vec()).collect())
}

/// 스타일이 다른 이웃 문단이 있는 각주·미주·머리말·꼬리말·글상자마다 한 쌍씩: (뒤 문단의 처음, 앞 문단의 글자 수).
fn unlike_pairs(core: &DocumentCore) -> BTreeMap<&'static str, Vec<(TextPos, usize)>> {
    let plain = |p: &Paragraph| !p.controls.iter().any(is_object);
    let mut out: BTreeMap<&str, Vec<(TextPos, usize)>> = BTreeMap::new();
    for (s, section) in core.document().sections.iter().enumerate() {
        for (p, host) in section.paragraphs.iter().enumerate() {
            for (c, x) in host.controls.iter().enumerate() {
                let (kind, paras) = match x {
                    Control::Footnote(x) => ("각주", &x.paragraphs),
                    Control::Endnote(x) => ("미주", &x.paragraphs),
                    Control::Header(x) => ("머리말", &x.paragraphs),
                    Control::Footer(x) => ("꼬리말", &x.paragraphs),
                    Control::Shape(x) => match x.drawing().and_then(|d| d.text_box.as_ref()) {
                        Some(x) => ("글상자", &x.paragraphs),
                        None => continue,
                    },
                    _ => continue,
                };
                if let Some(i) = paras.windows(2).position(|w| w[0].style_id != w[1].style_id && w.iter().all(plain)) {
                    let at = At { s, p, path: Vec::new(), c, np: 0 };
                    out.entry(kind).or_default().push((pos_in(&at, i + 1, 0), chars(&paras[i])));
                }
            }
        }
    }
    out
}

/// 갈래마다 세 곳씩, 스타일이 다른 이웃 문단을 합쳤다 도로 나누고 저장한다(hwp).
fn restyled_doc(o: &[u8], name: &str) -> Counts {
    let mut n = Counts::new();
    let Ok(mut e) = DocEngine::open(o) else { return n };
    if e.format() != DocFormat::Hwp || !e.editability().editable || e.ensure_base_for_test().is_err() {
        return n;
    }
    let pairs = unlike_pairs(e.core_for_test());
    for (kind, v) in &pairs {
        let mut count = |what: &str, k: usize| add(&mut n, format!("[{kind}] {what}"), k);
        count("스타일이 다른 이웃 문단이 있는 것", v.len());
        let mut done = 0;
        for (at, len) in v {
            if done == 3 {
                break;
            }
            if e.apply(&[EditCmd::JoinWithPrevious { at: at.clone() }], 0).is_err() {
                count("합치기 거절", 1);
                continue;
            }
            done += 1;
            let mut mid = at.clone();
            (mid.cell[0].para, mid.offset) = (at.cell[0].para - 1, *len as u32);
            e.apply(&[EditCmd::SplitParagraph { at: mid }], 60_000).expect("나누기");
            count("해 봄", 1);
            let saved = save_report(&mut e);
            match &saved {
                Ok((b, restyled)) => {
                    let (was, now) = (host_lines(o, at.section as usize, at.para as usize), host_lines(b, at.section as usize, at.para as usize));
                    let empty = |v: &Option<Vec<Vec<u8>>>| v.as_ref().is_some_and(Vec::is_empty);
                    count("저장됨", 1);
                    count("본문 문단의 스타일이 바뀐 것으로 셈", usize::from(*restyled > 0));
                    count("본문 문단의 줄 배치가 빠짐", usize::from(!empty(&was) && empty(&now)));
                    count("본문 문단의 줄 배치가 받은 그대로", usize::from(was == now));
                    let again = DocEngine::open(b).map(|x| unlike(&scene(e.core_for_test()), &scene(x.core_for_test())));
                    count("다시 연 화면이 같음", usize::from(again.is_ok_and(|x| x == (0, 0, 0, false))));
                }
                Err(why) => count(&format!("저장 거절 {why}"), 1),
            }
            eprintln!("{name} [{kind}] {:?}", saved.map(|(b, r)| (b.len(), r)));
            while e.undo(0).expect("되돌리기").is_some() {}
        }
        count("해 본 문서(문서)", usize::from(done > 0));
    }
    add(&mut n, "되돌린 저장본이 받은 바이트와 다름(문서)", usize::from(!pairs.is_empty() && save(&mut e).is_ok_and(|b| b != o)));
    n
}

#[test]
#[ignore = "각주·미주 재기: BITGEUL_CORPUS_DIR가 있을 때 --ignored로 돌린다"]
fn note_restyled() {
    let has = |b: &[u8]| b.windows(4).any(|w| [b"  nf", b"  ne", b"daeh", b"toof", b" osg"].iter().any(|id| w == *id));
    each_with(has, restyled_doc);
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
            let cmd = command(paras_of(e.core_for_test(), &s.from), &s.from, LETTER).expect("글자").0;
            typed.push(timed(|| drop(e.apply(&[cmd], 0).expect("글자"))));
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
        let n = columns_doc(&o, "시험");
        assert_eq!((n.get("미주 줄: 접는 폭이 그린 단의 폭"), n.get("여는 문서(문서)")), (Some(&3), Some(&1)), "hwpx={hwpx}: {n:?}");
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

// ---- 안쪽만 열린 까닭 ----

type Attrs = Vec<(String, String)>;

/// 줄 배치와 문단 id를 뺀 요소마다 (이름, 이름순 속성, 뒤따르는 글).
fn elems(x: &str) -> Vec<(String, Attrs, String)> {
    let (mut out, mut lines) = (Vec::new(), false);
    for t in x.split('<').skip(1) {
        let (tag, text) = t.split_once('>').unwrap_or((t, ""));
        let (close, empty) = (tag.starts_with('/'), tag.ends_with('/'));
        let tag = tag.trim_start_matches('/').trim_end_matches('/');
        let name = tag.split(' ').next().unwrap_or("").rsplit(':').next().unwrap_or("").to_string();
        if name == "linesegarray" {
            lines = !close && !empty;
            continue;
        }
        if lines {
            continue;
        }
        let mut attrs = Attrs::new();
        let mut rest = tag.split_once(' ').map_or("", |r| r.1);
        while let Some((k, v)) = rest.split_once("=\"") {
            let Some((v, r)) = v.split_once('"') else { break };
            let k = k.trim().to_string();
            if !(name == "p" && k == "id") && !k.starts_with("xmlns") {
                attrs.push((k, v.to_string()));
            }
            rest = r;
        }
        attrs.sort();
        out.push((if close { format!("/{name}") } else { name }, attrs, text.to_string()));
    }
    out
}

/// 두 조각이 다른 까닭: 요소마다 한쪽에만 있는 속성, 값이 다른 속성, 요소 수, 글, 차례.
fn why(a: &str, b: &str) -> Vec<String> {
    let group = |x: &str| {
        let mut m: BTreeMap<String, Vec<(Attrs, String)>> = BTreeMap::new();
        elems(x).into_iter().for_each(|(n, a, t)| m.entry(n).or_default().push((a, t)));
        m
    };
    let (p, q) = (group(a), group(b));
    let mut out = std::collections::BTreeSet::new();
    let names: std::collections::BTreeSet<&String> = p.keys().chain(q.keys()).collect();
    for n in names.into_iter().filter(|n| !n.starts_with('/')) {
        let (x, y) = (p.get(n).map_or(&[][..], |v| v), q.get(n).map_or(&[][..], |v| v));
        if x.len() != y.len() {
            out.insert(format!("{n} 수"));
            continue;
        }
        for ((a, t), (b, u)) in x.iter().zip(y) {
            let keys = |v: &[(String, String)]| v.iter().map(|(k, _)| k.clone()).collect::<Vec<_>>();
            for k in keys(a).iter().filter(|k| !keys(b).contains(k)) {
                out.insert(format!("{n}@{k} 없어짐"));
            }
            for k in keys(b).iter().filter(|k| !keys(a).contains(k)) {
                out.insert(format!("{n}@{k} 생김"));
            }
            for (k, v) in a {
                if b.iter().any(|(j, w)| j == k && w != v && w.parse::<f64>().ok().zip(v.parse::<f64>().ok()).is_none_or(|(x, y)| x != y)) {
                    out.insert(format!("{n}@{k} 값"));
                }
            }
            if t.trim() != u.trim() {
                out.insert(format!("{n} 글"));
            }
        }
    }
    if out.is_empty() && elems(a).iter().map(|e| &e.0).ne(elems(b).iter().map(|e| &e.0)) {
        out.insert("차례".into());
    }
    out.into_iter().collect()
}

fn hosts_doc(o: &[u8], name: &str) -> Counts {
    let mut n = Counts::new();
    let Ok(mut e) = DocEngine::open(o) else { return n };
    let Ok(base) = e.ensure_base_for_test() else { return n };
    let units = top_paras(o).unwrap_or_default();
    let doc = e.core_for_test().document();
    let mut locked = 0;
    for (s, sec) in doc.sections.iter().enumerate() {
        for (p, para) in sec.paragraphs.iter().enumerate() {
            let ends = para.controls.iter().filter(|c| matches!(c, Control::Endnote(_))).count();
            let foots = para.controls.iter().filter(|c| matches!(c, Control::Footnote(_))).count();
            if ends + foots == 0 {
                continue;
            }
            let lock = base.unit_lock(s as u32, p as u32);
            let state = match lock {
                UnitLock::Open => "열림",
                UnitLock::Locked => "잠김",
                UnitLock::Inner(_) => "안쪽",
            };
            add(&mut n, format!("미주 {state}"), ends);
            add(&mut n, format!("각주 {state}"), foots);
            locked += usize::from(ends > 0 && state == "잠김");
            let UnitLock::Inner(u) = lock else { continue };
            add(&mut n, format!("안쪽 문단: 자기 글 {}", if u.root.text { "같음" } else { "다름" }), 1);
            let unit = &units[s][p];
            let kids: Vec<(String, bool, Vec<String>)> = if unit.first() == Some(&b'<') {
                let (a, b) = (std::str::from_utf8(unit).unwrap(), std::str::from_utf8(&u.r0).unwrap());
                let (x, y) = (bitgeul_core::preserve::tree::hwpx_tree(a).unwrap(), bitgeul_core::preserve::tree::hwpx_tree(b).unwrap());
                x.children()
                    .zip(y.children())
                    .map(|(c, d)| {
                        let (a, b) = (&a[c.span()], &b[d.span()]);
                        let label = if c.label == "ctrl" { format!("ctrl/{}", elems(a)[1].0) } else { c.label.clone() };
                        let w = why(a, b);
                        (label, w.is_empty(), w)
                    })
                    .collect()
            } else {
                Vec::new()
            };
            let differ: std::collections::BTreeSet<String> = kids.iter().filter(|k| !k.1).map(|k| k.0.clone()).collect();
            let all: Vec<String> = differ.into_iter().collect();
            add(&mut n, format!("안쪽 문단: 다른 컨트롤 [{}]", all.join(" ")), 1);
            for (l, _, w) in kids.iter().filter(|k| !k.1) {
                for x in w {
                    add(&mut n, format!("다름 {l}: {x}"), 1);
                }
            }
            for (l, same, _) in &kids {
                if l == "ctrl/endNote" || l == "ctrl/footNote" {
                    add(&mut n, format!("안쪽 {l} {}", if *same { "같음" } else { "다름" }), 1);
                }
            }
        }
    }
    add(&mut n, "잠긴 문단에 미주(문서)", usize::from(locked > 0));
    eprintln!("{name} {n:?}");
    n
}

#[test]
#[ignore = "미주 재기: BITGEUL_CORPUS_DIR가 있을 때 --ignored로 돌린다"]
fn endnote_hosts() {
    let has: fn(&[u8]) -> bool = |b| {
        let x = String::from_utf8_lossy(b);
        x.contains("endNote ") || x.contains("footNote ") || b.first() != Some(&b'<')
    };
    each_with(has, hosts_doc);
}

// ---- 넣기와 지우기(M5 19절) ----

/// 단위 바이트에서 미주의 번호 값만 지운 것.
fn unnumbered(unit: &[u8]) -> Vec<u8> {
    if unit.first() == Some(&b'<') {
        let x = std::str::from_utf8(unit).expect("UTF-8");
        let one = |t: &str| {
            let key = match t.split(' ').next().and_then(|n| n.rsplit(':').next()) {
                Some("endNote") => " number=\"",
                Some("autoNum") if t.contains("\"ENDNOTE\"") => " num=\"",
                _ => return t.to_string(),
            };
            t.split_once(key).map_or(t.to_string(), |(a, b)| format!("{a}{key}{}", b.trim_start_matches(|c: char| c.is_ascii_digit())))
        };
        return x.split('<').map(one).collect::<Vec<_>>().join("<").into_bytes();
    }
    let mut out = unit.to_vec();
    for r in parse_recs(unit).expect("레코드").iter().filter(|r| r.tag == TAG_CTRL_HEADER) {
        let b = &unit[r.body..r.end];
        let at = if b.starts_with(b"  ne") {
            4
        } else if b.starts_with(b"onta") && b[4] & 15 == 2 {
            8
        } else {
            continue;
        };
        out[r.body + at..r.body + at + 2].fill(0);
    }
    out
}

/// 단위 바이트에서 줄 배치(와 줄 수)를 뺀 것.
fn unlined(unit: &[u8]) -> Vec<u8> {
    if unit.first() == Some(&b'<') {
        let x = std::str::from_utf8(unit).expect("UTF-8");
        let end = "linesegarray>";
        let mut parts = x.split("<hp:linesegarray");
        let first = parts.next().unwrap_or("").to_string();
        return parts.fold(first, |out, t| out + t.split_once(end).map_or(t, |v| v.1)).into_bytes();
    }
    let mut out = Vec::new();
    for r in parse_recs(unit).expect("레코드").iter().filter(|r| r.tag != TAG_PARA_LINE_SEG) {
        let mut body = unit[r.body..r.end].to_vec();
        if r.tag == TAG_PARA_HEADER {
            body[16..18].fill(0);
        }
        out.extend([r.tag as u8, r.level as u8]);
        out.extend(body);
    }
    out
}

/// hwp 단위에서 그림의 묶음 번호만 지운 것. 그림이 든 미주를 지우면 뒤 묶음의 번호가 당겨진다(M3c의 그림 지우기와 같다).
fn unbinned(unit: &[u8]) -> Vec<u8> {
    let mut out = unit.to_vec();
    if unit.first() != Some(&b'<') {
        for r in parse_recs(unit).expect("레코드").iter().filter(|r| r.tag == TAG_PICTURE && r.end - r.body >= 73) {
            out[r.body + 71..r.body + 73].fill(0);
        }
    }
    out
}

/// 문서 차례로 본 각주의 번호.
fn foot_numbers(core: &DocumentCore) -> Vec<u16> {
    let paras = core.document().sections.iter().flat_map(|s| &s.paragraphs);
    paras.flat_map(|p| &p.controls).filter_map(|c| if let Control::Footnote(n) = c { Some(n.number) } else { None }).collect()
}

/// 두 화면에서 처음 다른 곳 셋: 임자, 줄 수, 처음 다른 줄의 순번과 자리의 차이(px), 글이 같은가.
fn apart(a: &Scene, b: &Scene) -> String {
    let mut keys: Vec<&Owner> = a.lines.keys().chain(b.lines.keys()).filter(|k| !same_lines(a.lines.get(k), b.lines.get(k))).collect();
    keys.sort();
    keys.dedup();
    let one = |k: &&Owner| {
        let (x, y) = (a.lines.get(k).map_or(&[][..], Vec::as_slice), b.lines.get(k).map_or(&[][..], Vec::as_slice));
        let first = x.iter().zip(y).enumerate().find(|(_, (x, y))| !x.same(y)).map(|(i, (x, y))| {
            let text = if x.text == y.text { "글 같음" } else { "글 다름" };
            format!("{i}번째 줄 쪽 {}→{} ({:.1}, {:.1}) {text} 개체 {}", x.page, y.page, y.x - x.x, y.y - x.y, x.object)
        });
        format!("{k:?} 줄 {}→{} {}", x.len(), y.len(), first.unwrap_or_default())
    };
    keys.iter().take(3).map(one).collect::<Vec<_>>().join("; ")
}

/// 넣거나 지운 문서를 저장해 다시 연 것과 견준다. 까닭이 없으면 빈 목록이다.
fn made_flaws(e: &mut DocEngine, o: &[u8], host: (usize, usize), was: &Scene) -> Vec<String> {
    let foot = foot_numbers(DocEngine::open(o).expect("열기").core_for_test());
    let saved = match save(e) {
        Ok(x) => x,
        Err(why) => return vec![format!("저장 막힘 {why}")],
    };
    let mut out = Vec::new();
    let mut again = DocEngine::open(&saved).expect("저장본 열기");
    let (now, reopened) = (fresh(e), fresh(&mut again));
    let seen = unlike(&now, &reopened);
    if seen != (0, 0, 0, false) {
        out.push(format!("막 연 화면과 다름 {seen:?} {}", apart(&now, &reopened)));
    }
    let (p, q) = (crowded(was), crowded(&now));
    if q.0 > p.0 || q.1 > p.1 {
        out.push(format!("줄이 새로 겹치거나 넘침 {p:?} {q:?}"));
    }
    let file: Vec<_> = bodies(&saved).expect("구역").iter().map(|b| written(b).expect("번호")).collect();
    let numbers: Vec<Vec<u32>> = file.iter().map(|v| v.iter().map(|x| x.0).collect()).collect();
    if numbers != counted(again.core_for_test()) || file.iter().flatten().any(|(n, inner)| inner.iter().any(|x| x != n)) {
        out.push("번호가 셈과 다름".into());
    }
    if foot_numbers(again.core_for_test()) != foot {
        out.push("각주 번호가 바뀜".into());
    }
    let (a, b) = (top_paras(o).expect("문단"), top_paras(&saved).expect("문단"));
    let others = a.iter().zip(&b).enumerate().flat_map(|(s, (x, y))| x.iter().zip(y).enumerate().map(move |(p, v)| ((s, p), v)));
    let changed = others.filter(|(k, (x, y))| *k != host && x != y).map(|(_, (x, y))| (unnumbered(x), unnumbered(y))).filter(|(x, y)| x != y);
    let (spoiled, moved): (Vec<_>, Vec<_>) = changed.partition(|(x, y)| unlined(x) != unlined(y));
    let (spoiled, bins): (Vec<_>, Vec<_>) = spoiled.into_iter().partition(|(x, y)| unlined(&unbinned(x)) != unlined(&unbinned(y)));
    if !bins.is_empty() {
        out.push(format!("다른 문단의 그림 묶음 번호만 바뀜 {}", bins.len()));
    }
    if !spoiled.is_empty() || a.iter().map(Vec::len).ne(b.iter().map(Vec::len)) {
        out.push(format!("다른 문단의 바이트가 바뀜 {}", spoiled.len()));
    }
    if !moved.is_empty() {
        out.push(format!("다른 문단의 줄 배치만 바뀜 {}", moved.len()));
    }
    out
}

/// `at`에서 `op`를 해 보고 센 뒤 되돌린다.
fn make_once(e: &mut DocEngine, o: &[u8], name: &str, op: &str, at: &TextPos, cmd: EditCmd, n: &mut Counts) {
    let told = e.format_state(at, at).ok().and_then(|f| f.no_endnote);
    let was = fresh(e);
    let (making, asked) = (matches!(cmd, EditCmd::MakeEndnote { .. }), !matches!(cmd, EditCmd::InsertTextAfter { .. }));
    add(n, format!("{op}: 해 봄"), 1);
    let t = Instant::now();
    let r = e.apply(&[cmd], 0);
    let ms = t.elapsed().as_secs_f64() * 1000.0;
    let r = match r {
        Ok(r) => r,
        Err(why) => {
            add(n, format!("{op}: 거절 {:?}(먼저 말한 까닭 {told:?})", why.code), 1);
            return;
        }
    };
    if asked && told.is_some() {
        add(n, format!("{op}: 까닭을 말했는데 됨"), 1);
    }
    if making {
        e.apply(&[EditCmd::InsertText { at: r.caret.pos, text: "가".into() }], 0).expect("새 미주에 글자");
    }
    let host = (at.section as usize, at.para as usize);
    let mut flaws = made_flaws(e, o, host, &was);
    for _ in 0..1 + usize::from(making) {
        e.undo(0).expect("되돌리기").expect("되돌릴 것");
    }
    if !flaws.is_empty() {
        // 본문에 글자 하나만 넣어도 그런가.
        let plain = e.apply(&[EditCmd::InsertText { at: at.clone(), text: "가".into() }], 0).map(|_| {
            let v = made_flaws(e, o, host, &was);
            e.undo(0).expect("되돌리기").expect("되돌릴 것");
            v
        });
        let mut plain = plain.unwrap_or_default();
        // 각주를 넣어도 그런가(12-5의 문서들).
        let foot = e.apply(&[EditCmd::MakeNote { at: at.clone(), after: None }], 0).map(|_| {
            let v = made_flaws(e, o, host, &was);
            e.undo(0).expect("되돌리기").expect("되돌릴 것");
            v
        });
        let kind = |x: &String| x.split(['(', '0', '1', '2', '3', '4', '5', '6', '7', '8', '9', '[']).next().unwrap_or("").trim().to_string();
        eprintln!("{name} {op} {host:?}: {flaws:?} 글자 하나만 넣으면 {plain:?} 각주를 넣으면 {foot:?}");
        let had: Vec<_> = plain.drain(..).map(|x| kind(&x)).collect();
        let noted: Vec<_> = foot.iter().flatten().map(kind).collect();
        let also = |k: &String| if had.contains(k) { "(글자 하나만 넣어도)" } else if noted.contains(k) { "(각주를 넣어도)" } else { "" };
        flaws.iter().map(kind).for_each(|k| add(n, format!("{op}: {k}{}", also(&k)), 1));
        flaws.retain(|f| !had.contains(&kind(f)));
    }
    add(n, format!("{op}: 됨"), 1);
    add(n, format!("{op}: 흠 없음"), usize::from(flaws.is_empty()));
    eprintln!("{name} {op} {host:?} {ms:.1}ms");
}

fn openable(o: &[u8]) -> Option<DocEngine> {
    let mut e = DocEngine::open(o).ok()?;
    let good = matches!(e.format(), DocFormat::Hwp | DocFormat::Hwpx) && e.editability().editable && e.ensure_base_for_test().is_ok();
    good.then_some(e)
}

fn undone(e: &mut DocEngine, o: &[u8], n: &mut Counts) {
    let same = save(e).is_ok_and(|b| b == o);
    add(n, if same { "되돌린 저장본이 받은 바이트와 같음(문서)" } else { "되돌린 저장본이 받은 바이트와 다름(문서)" }, 1);
}

fn make_doc(o: &[u8], name: &str) -> Counts {
    let mut n = Counts::new();
    let Some(mut e) = openable(o) else {
        add(&mut n, "보기만(문서)", 1);
        return n;
    };
    let hosts: Vec<At> = notes(e.core_for_test()).into_iter().map(|(at, _)| at).filter(|at| at.path.is_empty()).collect();
    let mut spots = vec![0, hosts.len() / 2, hosts.len().saturating_sub(1)];
    spots.dedup();
    let place = |e: &DocEngine, at: &At| {
        let p = &e.core_for_test().document().sections[at.s].paragraphs[at.p];
        let offset = p.control_text_positions()[at.c].min(chars(p)) as u32;
        TextPos { section: at.s as u32, para: at.p as u32, offset, cell: vec![] }
    };
    // 통째로 열린 문단이 있으면 그 가운데서도 본다.
    let open: Vec<usize> = (0..hosts.len()).filter(|k| e.format_state(&place(&e, &hosts[*k]), &place(&e, &hosts[*k])).is_ok_and(|f| f.no_endnote.is_none())).collect();
    spots.extend([open.first(), open.get(open.len() / 2), open.last()].into_iter().flatten());
    spots.sort_unstable();
    spots.dedup();
    for at in spots.into_iter().filter_map(|k| hosts.get(k)) {
        let (pos, control) = (place(&e, at), at.c as u32);
        let inside = TextPos { offset: 0, cell: vec![CellStep { control, cell: 0, para: 0 }], ..pos.clone() };
        make_once(&mut e, o, name, "앞에 넣기", &pos, EditCmd::MakeEndnote { at: pos.clone(), after: None }, &mut n);
        make_once(&mut e, o, name, "번호 뒤 글자", &pos, EditCmd::InsertTextAfter { at: pos.clone(), control, text: "가".into() }, &mut n);
        make_once(&mut e, o, name, "지우기", &pos, EditCmd::DropEndnote { at: inside, control: None }, &mut n);
    }
    add(&mut n, "해 본 문서(문서)", 1);
    add(&mut n, "넣을 수 있는 문단이 있음(문서)", usize::from(!open.is_empty()));
    undone(&mut e, o, &mut n);
    n
}

#[test]
#[ignore = "미주 재기: BITGEUL_CORPUS_DIR가 있을 때 release로 --ignored"]
fn endnote_makes() {
    each(make_doc);
}

/// 미주가 없던 문서의 넣을 수 있는 첫 본문 문단(앞 50개)에 하나를 넣는다.
fn new_doc(o: &[u8], name: &str) -> Counts {
    let mut n = Counts::new();
    let Some(mut e) = openable(o).filter(|e| notes(e.core_for_test()).is_empty()) else { return n };
    let last = e.core_for_test().document().sections[0].paragraphs.len().min(50) as u32;
    let at = |para| TextPos { section: 0, para, offset: 0, cell: vec![] };
    let open = (0..last).find(|p| e.format_state(&at(*p), &at(*p)).is_ok_and(|f| f.no_endnote.is_none())).unwrap_or(0);
    make_once(&mut e, o, name, "없던 문서에 넣기", &at(open), EditCmd::MakeEndnote { at: at(open), after: None }, &mut n);
    add(&mut n, "해 본 문서(문서)", 1);
    undone(&mut e, o, &mut n);
    n
}

#[test]
#[ignore = "미주 재기: BITGEUL_CORPUS_DIR가 있을 때 release로 --ignored"]
fn endnote_makes_new() {
    each_with(|b| written(b).is_some_and(|v| v.is_empty()), new_doc);
}

// ---- 걸쳐 지우기 ----

/// 컨트롤이나 그것이 품은 것(표 칸, 글상자)에 `f`인 것이 있는가.
fn within(c: &Control, f: &dyn Fn(&Control) -> bool) -> bool {
    let any = |v: &[Paragraph]| v.iter().flat_map(|p| &p.controls).any(|c| within(c, f));
    match c {
        c if f(c) => true,
        Control::Table(t) => t.cells.iter().any(|c| any(&c.paragraphs)),
        Control::Shape(s) => s.drawing().and_then(|d| d.text_box.as_ref()).is_some_and(|t| any(&t.paragraphs)),
        _ => false,
    }
}

/// 컨트롤이 각주(`end`면 미주)이거나 표 칸·글상자에 품었는가.
fn holds(c: &Control, end: bool) -> bool {
    within(c, &|c| matches!((c, end), (Control::Footnote(_), false) | (Control::Endnote(_), true)))
}

/// 컨트롤이 각주(`end`면 미주)의 새 번호이거나 표 칸·글상자에 품었는가.
fn restarts(c: &Control, end: bool) -> bool {
    let kind = if end { AutoNumberType::Endnote } else { AutoNumberType::Footnote };
    within(c, &|c| matches!(c, Control::NewNumber(n) if n.number_type == kind))
}

/// 본문에 각주나 미주가 있는가.
fn has_notes(body: &[u8]) -> bool {
    if let Ok(x) = std::str::from_utf8(body) {
        return x.contains("footNote") || x.contains("endNote");
    }
    parse_recs(body).is_ok_and(|v| v.iter().any(|r| r.tag == TAG_CTRL_HEADER && [b"  nf", b"  ne"].iter().any(|k| body[r.body..r.end].starts_with(*k))))
}

/// 본문에 각주나 미주의 새 번호가 있는가.
fn has_restarts(body: &[u8]) -> bool {
    if let Ok(x) = std::str::from_utf8(body) {
        return x.split("newNum ").skip(1).any(|t| t.split('>').next().is_some_and(|t| t.contains("\"FOOTNOTE\"") || t.contains("\"ENDNOTE\"")));
    }
    // 종류는 속성의 아래 네 비트(1 각주, 2 미주).
    let is = |b: &[u8]| b.starts_with(b"onwn") && b.get(4).is_some_and(|k| matches!(k & 15, 1 | 2));
    parse_recs(body).is_ok_and(|v| v.iter().any(|r| r.tag == TAG_CTRL_HEADER && is(&body[r.body..r.end])))
}

/// 이 문단에 각주(미주)를 넣을 수 없는 까닭: 없으면 `None`, 번호가 우리 셈과 다르면 `Some(true)`.
fn shut_for(e: &mut DocEngine, at: &TextPos, end: bool) -> Option<bool> {
    let f = e.format_state(at, at).ok();
    let Some(f) = f else { return Some(false) };
    if end { f.no_endnote.map(|w| w == NoEndnote::Numbers) } else { f.no_note.map(|w| w == NoNote::Numbers) }
}

fn cut_doc(o: &[u8], name: &str) -> Counts {
    cuts_of(o, name, "", |p, end| p.controls.iter().any(|c| holds(c, end)), holds)
}

/// 새 번호가 주 없는 문단에 있는 것.
fn restart_doc(o: &[u8], name: &str) -> Counts {
    let alone = |p: &Paragraph, end| p.controls.iter().any(|c| restarts(c, end)) && !p.controls.iter().any(|c| holds(c, end));
    cuts_of(o, name, "의 새 번호", alone, restarts)
}

/// `host`인 본문 문단과 거기 든, `inner`를 품은 표를 지워 본다.
fn cuts_of(o: &[u8], name: &str, of: &str, host: fn(&Paragraph, bool) -> bool, inner: fn(&Control, bool) -> bool) -> Counts {
    let mut n = Counts::new();
    let Some(mut e) = openable(o) else {
        add(&mut n, "보기만(문서)", 1);
        return n;
    };
    let at = |s: usize, p: usize, offset: usize| TextPos { section: s as u32, para: p as u32, offset: offset as u32, cell: vec![] };
    let one = env("BITGEUL_ENDNOTE_SPOTS").as_deref() == Some("1");
    for (kind, end) in [("각주", false), ("미주", true)] {
        // (구역, 문단, 앞뒤 문단의 글자 수). 앞뒤에 문단이 있는 것만.
        let mut hosts: Vec<(usize, usize, usize, usize)> = Vec::new();
        // (구역, 문단, 컨트롤, 그것이 든 첫 칸의 줄, 줄 수)
        let mut tables: Vec<(usize, usize, usize, u16, u16)> = Vec::new();
        for (s, sec) in e.core_for_test().document().sections.iter().enumerate() {
            for (p, para) in sec.paragraphs.iter().enumerate().filter(|(_, p)| host(p, end)) {
                if p > 0 && p + 1 < sec.paragraphs.len() {
                    hosts.push((s, p, chars(&sec.paragraphs[p - 1]), chars(&sec.paragraphs[p + 1])));
                }
                for (i, c) in para.controls.iter().enumerate() {
                    let Control::Table(t) = c else { continue };
                    let row = t.cells.iter().find(|c| c.paragraphs.iter().flat_map(|p| &p.controls).any(|c| inner(c, end))).map(|c| c.row);
                    tables.extend(row.map(|r| (s, p, i, r, t.row_count)));
                }
            }
        }
        add(&mut n, format!("{kind}{of}가 든 본문 문단이 있음(문서)"), usize::from(!hosts.is_empty()));
        let some = |len: usize| {
            let mut v = if one { vec![len / 2] } else { vec![0, len / 2, len.saturating_sub(1)] };
            v.dedup();
            v.into_iter().filter(move |k| *k < len)
        };
        let mut cases: Vec<(&str, usize, usize, EditCmd)> = Vec::new();
        for (s, p, before, after) in some(hosts.len()).map(|k| hosts[k]) {
            cases.push(("걸쳐 지우기", s, p, EditCmd::DeleteRange { from: at(s, p - 1, before.min(1)), to: at(s, p + 1, after.min(1)) }));
        }
        for (s, p, i, row, rows) in some(tables.len()).map(|k| tables[k]) {
            let table = TableRef { section: s as u32, para: p as u32, cell: vec![], control: i as u32 };
            cases.push(("표 지우기", s, p, EditCmd::TableDelete { table: table.clone() }));
            if rows > 1 {
                cases.push(("줄 지우기", s, p, EditCmd::TableDeleteRows { table, top: row, bottom: row }));
            }
        }
        for (op, s, p, cmd) in cases {
            // 이 구역에서 넣을 수 있는 첫 문단(앞 50개). 그래야 앞 번호가 달라진다.
            let last = e.core_for_test().document().sections[s].paragraphs.len().min(50);
            let open = (0..last).find(|q| q.abs_diff(p) > 1 && shut_for(&mut e, &at(s, *q, 0), end).is_none());
            let ours = shut_for(&mut e, &at(s, p, 0), end) != Some(true);
            for first in [false, true] {
                let what = format!("{kind}{of} {op}{}", if first { "(먼저 하나 넣고)" } else { "" });
                let mut steps = 0;
                if first {
                    let Some(q) = open else {
                        add(&mut n, format!("{what}: 넣을 곳 없음"), 1);
                        continue;
                    };
                    let spot = at(s, q, 0);
                    let make = if end { EditCmd::MakeEndnote { at: spot, after: None } } else { EditCmd::MakeNote { at: spot, after: None } };
                    if e.apply(&[make], 0).is_err() {
                        add(&mut n, format!("{what}: 넣기부터 거절"), 1);
                        continue;
                    }
                    steps += 1;
                }
                let t = Instant::now();
                let done = e.apply(std::slice::from_ref(&cmd), 0);
                let ms = t.elapsed().as_secs_f64() * 1000.0;
                let told = match done {
                    Err(why) => format!("거절 {:?}", why.code),
                    Ok(_) => {
                        steps += 1;
                        match save(&mut e) {
                            Err(why) => format!("저장 막힘 {}", why.split(['{', '(']).next().unwrap_or("").trim()),
                            Ok(saved) => {
                                let mut back = DocEngine::open(&saved).expect("저장본 열기");
                                let good = back.ensure_base_for_test().is_ok() && shut_for(&mut back, &at(s, p - usize::from(op == "걸쳐 지우기"), 0), end) != Some(true);
                                format!("저장됨, 번호 {}", if !ours { "받은 때부터 다름" } else if good { "이어짐" } else { "빈 곳" })
                            }
                        }
                    }
                };
                for _ in 0..steps {
                    e.undo(0).expect("되돌리기").expect("되돌릴 것");
                }
                let same = save(&mut e).is_ok_and(|b| b == o);
                eprintln!("CASE\t{name}\t{what}\t{s}:{p}\t{told}\t{}\t{ms:.0}", if same { "되돌리면 같음" } else { "되돌리면 다름" });
                add(&mut n, format!("{what}: {told}"), 1);
                add(&mut n, format!("{what}: 되돌린 바이트가 다름"), usize::from(!same));
            }
        }
    }
    add(&mut n, "해 본 문서(문서)", 1);
    n
}

#[test]
#[ignore = "각주·미주 재기: BITGEUL_CORPUS_DIR가 있을 때 release로 --ignored"]
fn note_cuts() {
    each_with(has_notes, cut_doc);
}

#[test]
#[ignore = "각주·미주 재기: BITGEUL_CORPUS_DIR가 있을 때 release로 --ignored"]
fn note_restart_cuts() {
    each_with(has_restarts, restart_doc);
}

/// 본문 표의 칸에 바로 달린 각주(미주) 가운데 같은 표의 뒤에 또 있는 것마다, 그 문단을 앞뒤로 나누고 걸쳐 지운다.
fn cell_cut_doc(o: &[u8], name: &str) -> Counts {
    let mut n = Counts::new();
    let Some(mut e) = openable(o) else {
        add(&mut n, "보기만(문서)", 1);
        return n;
    };
    for (kind, end) in [("각주", false), ("미주", true)] {
        // (구역, 문단, 컨트롤, 칸, 칸 문단, 글자 수, 그 표의 주의 수)
        let mut spots = Vec::new();
        for (s, sec) in e.core_for_test().document().sections.iter().enumerate() {
            for (p, para) in sec.paragraphs.iter().enumerate() {
                for (c, x) in para.controls.iter().enumerate() {
                    let Control::Table(t) = x else { continue };
                    let of_cell = |(k, cell): (usize, &rhwp::model::table::Cell)| {
                        let own = |p: &Paragraph| p.controls.iter().any(|c| matches!((c, end), (Control::Footnote(_), false) | (Control::Endnote(_), true)));
                        cell.paragraphs.iter().enumerate().filter(|(_, p)| own(p)).map(|(q, p)| (k, q, chars(p))).collect::<Vec<_>>()
                    };
                    let all: Vec<_> = t.cells.iter().enumerate().flat_map(of_cell).collect();
                    let several = all.len();
                    spots.extend(all.into_iter().take(several.saturating_sub(1)).map(|(k, q, len)| (s, p, c, k, q, len, several)));
                }
            }
        }
        add(&mut n, format!("{kind}가 둘 이상 든 표가 있음(문서)"), usize::from(!spots.is_empty()));
        for (s, p, c, k, q, len, several) in spots {
            let at = |para: usize, offset: usize| TextPos {
                section: s as u32,
                para: p as u32,
                offset: offset as u32,
                cell: vec![CellStep { control: c as u32, cell: k as u32, para: para as u32 }],
            };
            let lock = match e.ensure_base_for_test().expect("기준").unit_lock(s as u32, p as u32) {
                UnitLock::Open => "통째로 열림",
                UnitLock::Inner(_) => "안쪽만 열림",
                UnitLock::Locked => "잠김",
            };
            let cmds = [
                EditCmd::SplitParagraph { at: at(q, 0) },
                EditCmd::SplitParagraph { at: at(q + 1, len) },
                EditCmd::DeleteRange { from: at(q, 0), to: at(q + 2, 0) },
            ];
            let mut steps = 0;
            let told = match e.apply(&cmds, 0) {
                Err(why) => format!("거절 {:?}", why.code),
                Ok(_) => {
                    steps = 1;
                    save(&mut e).map_or_else(|why| format!("저장 막힘 {}", why.split(['{', '(']).next().unwrap_or("").trim()), |_| "저장됨".into())
                }
            };
            for _ in 0..steps {
                e.undo(0).expect("되돌리기").expect("되돌릴 것");
            }
            let same = save(&mut e).is_ok_and(|b| b == o);
            eprintln!("CASE\t{name}\t{kind}\t{s}:{p}:{c}:{k}:{q}\t{lock}\t주 {several}\t{told}\t{}", if same { "되돌리면 같음" } else { "되돌리면 다름" });
            add(&mut n, format!("{kind} {lock}: {told}"), 1);
            add(&mut n, format!("{kind}: 되돌린 바이트가 다름"), usize::from(!same));
        }
    }
    add(&mut n, "해 본 문서(문서)", 1);
    n
}

#[test]
#[ignore = "각주·미주 재기: BITGEUL_CORPUS_DIR가 있을 때 release로 --ignored"]
fn note_cell_cuts() {
    each_with(has_notes, cell_cut_doc);
}

/// 본문 표의 칸에 바로 단 각주(미주)가 둘 이상일 때, 그 표 앞에 하나를 넣는 데 걸리는 시간과 병합을 해 본 수. 그대로인 표에서와, 마지막 주를 걸쳐
/// 지운 뒤에 잰다.
fn table_front_doc(o: &[u8], name: &str) -> Counts {
    let mut n = Counts::new();
    let Some(mut e) = openable(o) else { return n };
    for (kind, end) in [("각주", false), ("미주", true)] {
        // (구역, 문단, 컨트롤, 칸, 칸 문단, 글자 수): 표마다 마지막 주.
        let mut tables = Vec::new();
        for (s, sec) in e.core_for_test().document().sections.iter().enumerate() {
            for (p, para) in sec.paragraphs.iter().enumerate() {
                for (c, x) in para.controls.iter().enumerate() {
                    let Control::Table(t) = x else { continue };
                    let own = |p: &Paragraph| p.controls.iter().any(|c| matches!((c, end), (Control::Footnote(_), false) | (Control::Endnote(_), true)));
                    let cells = t.cells.iter().enumerate().flat_map(|(k, cell)| cell.paragraphs.iter().enumerate().map(move |(q, p)| (k, q, p)));
                    let all: Vec<_> = cells.filter(|(_, _, p)| own(p)).map(|(k, q, p)| (k, q, chars(p))).collect();
                    if let (true, Some((k, q, len))) = (all.len() > 1, all.last().copied()) {
                        tables.push((s, p, c, k, q, len));
                    }
                }
            }
        }
        for (s, p, c, k, q, len) in tables {
            let body = |para: usize| TextPos { section: s as u32, para: para as u32, offset: 0, cell: vec![] };
            let at = |para: usize, offset: usize| TextPos {
                offset: offset as u32,
                cell: vec![CellStep { control: c as u32, cell: k as u32, para: para as u32 }],
                ..body(p)
            };
            let lock = match e.ensure_base_for_test().expect("기준").unit_lock(s as u32, p as u32) {
                UnitLock::Open => "통째로 열림",
                UnitLock::Inner(_) => "안쪽만 열림",
                UnitLock::Locked => "잠김",
            };
            let Some(front) = (0..p.min(50)).find(|x| shut_for(&mut e, &body(*x), end).is_none()) else {
                add(&mut n, format!("{kind} {lock}: 표 앞에 넣을 곳 없음"), 1);
                continue;
            };
            let make = if end { EditCmd::MakeEndnote { at: body(front), after: None } } else { EditCmd::MakeNote { at: body(front), after: None } };
            let cut = [
                EditCmd::SplitParagraph { at: at(q, 0) },
                EditCmd::SplitParagraph { at: at(q + 1, len) },
                EditCmd::DeleteRange { from: at(q, 0), to: at(q + 2, 0) },
            ];
            for first in ["그대로", "마지막 주를 지우고"] {
                if first != "그대로" && e.apply(&cut, 0).is_err() {
                    add(&mut n, format!("{kind} {lock}: 마지막 주를 못 지움"), 1);
                    continue;
                }
                let (tried, t) = (e.side_effect_stats_for_test().0, Instant::now());
                let done = e.apply(std::slice::from_ref(&make), 0);
                let ms = t.elapsed().as_secs_f64() * 1000.0;
                let (now, us) = e.side_effect_stats_for_test();
                let tries = now - tried;
                let told = match done {
                    Err(why) => format!("거절 {:?}", why.code),
                    Ok(_) => save(&mut e).map_or_else(|why| format!("저장 막힘 {}", why.split(['{', '(']).next().unwrap_or("").trim()), |_| "저장됨".into()),
                };
                while e.undo(0).expect("되돌리기").is_some() {}
                eprintln!("CASE\t{name}\t{kind}\t{s}:{p}:{c}\t{lock}\t{first}\t{told}\t넣기 {ms:.0}ms\t병합 {tries}번 {:.0}ms", if tries > 0 { us as f64 / 1000.0 } else { 0.0 });
                add(&mut n, format!("{kind} {lock} {first}: {told}"), 1);
                add(&mut n, format!("{kind} {lock} {first}: 병합을 해 봄"), usize::from(tries > 0));
            }
        }
    }
    n
}

#[test]
#[ignore = "각주·미주 재기: BITGEUL_CORPUS_DIR가 있을 때 release로 --ignored"]
fn note_table_fronts() {
    each_with(has_notes, table_front_doc);
}

/// 우리가 번호를 세지 못하는 구역 뒤에, 거기서 이어 세는 셀 수 있는 구역이 있는 문서. 뒤 구역의 첫 주를 걸쳐 지운 뒤 앞 구역의 주를 뒤에서부터
/// 둘까지 걸쳐 지워 본다. 뒤 구역을 그대로 두고도 한다.
fn led_doc(o: &[u8], name: &str) -> Counts {
    let mut n = Counts::new();
    let Some(mut e) = openable(o) else { return n };
    let base = e.ensure_base_for_test().expect("기준");
    let held = bodies(o).expect("구역");
    add(&mut n, "주가 든 구역이 둘 이상(문서)", usize::from(held.iter().filter(|b| has_notes(b)).count() > 1));
    for (kind, end, k) in [("각주", false, NoteKind::Foot), ("미주", true, NoteKind::End)] {
        let sections = &e.core_for_test().document().sections;
        let goes_on = |s: usize| {
            let d = &sections[s].section_def;
            (if end { &d.endnote_shape } else { &d.footnote_shape }).numbering == FootnoteNumbering::Continue
        };
        // (구역, 문단, 앞뒤 문단의 글자 수): 본문에서 주를 품은 문단.
        let hosts = |s: usize| {
            let v = &sections[s].paragraphs;
            let inside = (1..v.len().saturating_sub(1)).filter(|p| v[*p].controls.iter().any(|c| holds(c, end)));
            inside.map(|p| (s, p, chars(&v[p - 1]), chars(&v[p + 1]))).collect::<Vec<_>>()
        };
        let reach = |s: usize| std::iter::once(s).chain((s + 1..sections.len()).take_while(|t| goes_on(*t))).collect::<Vec<_>>();
        let ours = |s: usize| reach(s).iter().all(|s| base.notes_open(*s as u32, k));
        let any = |s: usize| sections[s].paragraphs.iter().flat_map(|p| &p.controls).any(|c| holds(c, end));
        let mut pairs = Vec::new();
        for s in (0..sections.len()).filter(|s| any(*s) && !ours(*s)) {
            add(&mut n, format!("{kind}를 세지 못하는 구역"), 1);
            let Some(t) = (s + 1..sections.len()).find(|t| any(*t)) else { continue };
            if goes_on(t) && ours(t) {
                pairs.push((hosts(s), hosts(t)));
            }
        }
        add(&mut n, format!("{kind}: 뒤 구역이 이어받음(문서)"), usize::from(!pairs.is_empty()));
        for (own, next) in pairs {
            let cut = |(s, p, before, after): (usize, usize, usize, usize)| {
                let at = |p: usize, offset: usize| TextPos { section: s as u32, para: p as u32, offset: offset.min(1) as u32, cell: vec![] };
                EditCmd::DeleteRange { from: at(p - 1, before), to: at(p + 1, after) }
            };
            for first in [false, true] {
                for host in own.iter().rev().take(2) {
                    if first && !next.iter().any(|x| e.apply(&[cut(*x)], 0).is_ok()) {
                        add(&mut n, format!("{kind}: 뒤 구역을 못 고침"), 1);
                        break;
                    }
                    let told = match e.apply(&[cut(*host)], 0) {
                        Err(why) => format!("거절 {:?}", why.code),
                        Ok(_) => save(&mut e).map_or_else(|why| format!("저장 막힘 {}", why.split(['{', '(']).next().unwrap_or("").trim()), |_| "저장됨".into()),
                    };
                    while e.undo(0).expect("되돌리기").is_some() {}
                    eprintln!("CASE\t{name}\t{kind}\t{}:{}\t뒤 구역 먼저={first}\t{told}", host.0, host.1);
                    add(&mut n, format!("{kind} 뒤 구역 먼저={first}: {told}"), 1);
                }
            }
        }
    }
    n
}

#[test]
#[ignore = "각주·미주 재기: BITGEUL_CORPUS_DIR가 있을 때 release로 --ignored"]
fn note_led_cuts() {
    each_with(has_notes, led_doc);
}
