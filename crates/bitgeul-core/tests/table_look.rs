//! 표의 모양 값(칸 글의 세로 맞춤, 안 여백, 제목 줄, 쪽 나눔)이 저장본까지 그대로 가는가.
//!
//! 표본: `BITGEUL_CORPUS_DIR=<폴더> cargo test --release -p bitgeul-core --all-features --test table_look -- --ignored --nocapture`
//! 환경 변수: `BITGEUL_CORPUS_SHARD`(`k/n`), `BITGEUL_CORPUS_DOC_SECS`(기본 120). 남의 문서이므로 이름·내용을 찍지 않는다.
#![cfg(feature = "testkit")]

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::Duration;

use bitgeul_core::engine::DocEngine;
use bitgeul_core::preserve::Need;
use bitgeul_core::protocol::{CellStep, EditCmd, TextPos};
use bitgeul_core::session::WORKER_STACK_BYTES;
use rhwp::model::control::Control;
use rhwp::model::paragraph::Paragraph;
use rhwp::model::table::Table;
use rhwp::DocumentCore;

/// 제품 저장 길. 거절되면 그 갈래 이름.
fn save(e: &mut DocEngine) -> Result<Vec<u8>, String> {
    let s = e.export_for_save().map_err(|x| format!("내보내기 {:?}", x.code))?;
    let kind = |r: bitgeul_core::engine::save::Refusal| format!("{r:?}").chars().filter(|c| !c.is_ascii_digit()).take(70).collect::<String>();
    let x = s.merged().map_err(kind)?;
    s.check(&x).map_err(kind)?;
    Ok(x)
}

fn tables<'a>(p: &'a Paragraph, out: &mut Vec<&'a Table>) {
    for c in &p.controls {
        if let Control::Table(t) = c {
            out.push(t);
            t.cells.iter().flat_map(|c| &c.paragraphs).for_each(|p| tables(p, out));
        }
    }
}

/// 표마다 (쪽 나눔, 되풀이)와 칸마다 (세로 맞춤, 실제 안 여백, 제목 칸)을 글로.
fn looks(core: &DocumentCore) -> Vec<(String, Vec<String>)> {
    let mut all = Vec::new();
    core.document().sections.iter().flat_map(|s| &s.paragraphs).for_each(|p| tables(p, &mut all));
    all.iter()
        .map(|t| {
            let pad = |c: i16, t: i16, own: bool| if own && c >= 0 { c } else { t };
            let cells = t.cells.iter().map(|c| {
                let (o, p, q) = (c.apply_inner_margin, &c.padding, &t.padding);
                let sides = [pad(p.left, q.left, o), pad(p.right, q.right, o), pad(p.top, q.top, o), pad(p.bottom, q.bottom, o)];
                format!("{:?} {sides:?} {}", c.vertical_align, c.is_header)
            });
            (format!("{:?} {}", t.page_break, t.repeat_header), cells.collect())
        })
        .collect()
}

// ---- 표본 ----

fn collect(dir: &Path, ext: &str, out: &mut Vec<PathBuf>) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    for p in rd.flatten().map(|x| x.path()) {
        if p.is_dir() {
            collect(&p, ext, out);
        } else if p.extension().is_some_and(|e| e.eq_ignore_ascii_case(ext)) {
            out.push(p);
        }
    }
}

fn insert_at(at: TextPos) -> EditCmd {
    EditCmd::InsertText { at, text: "가".into() }
}

/// 문서 하나: 할 일마다 결과 글.
fn run(o: Vec<u8>) -> Vec<(&'static str, String)> {
    let mut out = Vec::new();
    let Ok(mut e) = DocEngine::open(&o) else { return vec![("열기", "안 됨".into())] };
    if !e.editability().editable {
        return vec![("열기", "보기만".into())];
    }
    let mut note = |what: &'static str, e: &mut DocEngine| match save(e) {
        Err(why) => out.push((what, why)),
        Ok(b) => {
            let same = DocumentCore::from_bytes(&b).is_ok_and(|c| looks(&c) == looks(e.core_for_test()));
            out.push((what, if same { "통과, 값 같음" } else { "통과, 값 다름" }.into()));
        }
    };
    note("그대로 저장", &mut e);
    let Ok(base) = e.ensure_base_for_test() else { return vec![("열기", "기준 없음".into())] };
    let (mut cell, mut body) = (None, None);
    for (s, sec) in e.core_for_test().document().sections.iter().enumerate() {
        for (p, para) in sec.paragraphs.iter().enumerate() {
            let at = |cell: Vec<CellStep>| TextPos { section: s as u32, para: p as u32, offset: 0, cell };
            if !base.unit_open(s as u32, p as u32) || base.lock_at(s as u32, p as u32, &[], Need::Whole) {
                continue;
            }
            if body.is_none() && para.controls.is_empty() && para.text.chars().count() > 5 {
                body = Some(at(Vec::new()));
            }
            let t = para.controls.iter().position(|c| matches!(c, Control::Table(t) if t.cells.first().is_some_and(|c| !c.paragraphs.is_empty())));
            if let (None, Some(control)) = (&cell, t) {
                cell = Some(at(vec![CellStep { control: control as u32, cell: 0, para: 0 }]));
            }
        }
    }
    for (what, at) in [("본문 한 자", body), ("칸 한 자", cell)] {
        let Some(at) = at else { continue };
        let Ok(mut e) = DocEngine::open(&o) else { continue };
        if e.apply(&[insert_at(at)], 0).is_ok() {
            note(what, &mut e);
        }
    }
    out
}

#[test]
#[ignore = "표본: BITGEUL_CORPUS_DIR"]
fn corpus_keeps_table_looks() {
    let Some(dir) = std::env::var_os("BITGEUL_CORPUS_DIR") else { return };
    let var = |k: &str| std::env::var(k).ok();
    let shard = var("BITGEUL_CORPUS_SHARD").and_then(|v| v.split_once('/').map(|(a, b)| (a.parse().unwrap(), b.parse().unwrap()))).unwrap_or((0usize, 1usize));
    let secs = var("BITGEUL_CORPUS_DOC_SECS").and_then(|v| v.parse().ok()).unwrap_or(120);
    for ext in ["hwp", "hwpx"] {
        let mut files = Vec::new();
        collect(Path::new(&dir), ext, &mut files);
        files.sort();
        let mut sum: BTreeMap<(&str, String), Vec<usize>> = BTreeMap::new();
        for (i, f) in files.iter().enumerate().filter(|(i, _)| i % shard.1 == shard.0) {
            let o = std::fs::read(f).unwrap();
            let (tx, rx) = std::sync::mpsc::channel();
            std::thread::Builder::new().stack_size(WORKER_STACK_BYTES).spawn(move || drop(tx.send(run(o)))).unwrap();
            for (what, why) in rx.recv_timeout(Duration::from_secs(secs)).unwrap_or_else(|_| vec![("열기", "멈춤이나 패닉".into())]) {
                sum.entry((what, why)).or_default().push(i);
            }
        }
        for ((what, why), v) in &sum {
            let which = if why.starts_with("통과, 값 같음") || what == &"열기" { String::new() } else { format!(" {:?}", &v[..v.len().min(40)]) };
            println!("LOOK {ext} | {what} | {why} | {}{which}", v.len());
        }
    }
}
