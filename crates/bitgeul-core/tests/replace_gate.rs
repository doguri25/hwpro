//! 바꾸기 관문: hwp·hwpx 표본에서 개체나 필드 바로 뒤의 한 글자를 바꿔 본다. 개체와 필드가 제자리에 남는지, 저장이 되는지, 되돌린
//! 저장본이 받은 바이트인지 센다.
//!
//! `BITGEUL_CORPUS_DIR=<폴더> cargo test --release -p bitgeul-core --all-features --test replace_gate -- --ignored --nocapture`
//!
//! 환경 변수는 `break_gate`와 같다: `BITGEUL_CORPUS_DIR`(없으면 통과), `BITGEUL_CORPUS_SHARD`(`k/n`), `BITGEUL_FORMAT_STRIDE`(기본 10),
//! `BITGEUL_CORPUS_DOC_SECS`(기본 120), `BITGEUL_GATE_FORMATS`(기본 `hwp,hwpx`). 남의 문서이므로 형식과 순번, 숫자만 찍는다.
//!
//! 기준(어기면 실패): ① 바꾼 뒤 컨트롤의 글자 자리, 필드의 범위, 메모의 내용이 그대로다. ② 저장이 되고 다시 연 글이 같다. 저장이
//! 거절되면 같은 문단에 글자 하나를 넣은 것도 거절된다. ③ 되돌린 저장본은 받은 바이트와 같다(하나씩, 그리고 모두 한 요청으로). 저장이
//! 거절되면 글자 하나를 넣고 되돌린 것도 거절된다. ④ 패닉이 없다.
#![cfg(feature = "testkit")]

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::Duration;

use bitgeul_core::engine::DocEngine;
use bitgeul_core::preserve::{merge, text_walk, verify, verify_units, PreserveOptions};
use bitgeul_core::protocol::{CellStep, DocFormat, EditCmd, TextPos};
use bitgeul_core::session::WORKER_STACK_BYTES;
use rhwp::model::control::{Control, FieldType};
use rhwp::model::paragraph::Paragraph;
use rhwp::DocumentCore;

/// 한 문서에서 종류마다 바꿔 보는 자리 수(본문과 칸 따로).
const EACH: usize = 2;

fn env_usize(name: &str) -> Option<usize> {
    std::env::var(name).ok().and_then(|v| v.parse().ok())
}

fn collect(dir: &Path, ext: &str, out: &mut Vec<PathBuf>) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    for p in rd.flatten().map(|e| e.path()) {
        if p.is_dir() {
            collect(&p, ext, out);
        } else if p.extension().is_some_and(|e| e.eq_ignore_ascii_case(ext)) {
            out.push(p);
        }
    }
}

/// 오류의 이름만(값에는 글이 들 수 있다).
fn short(x: &impl std::fmt::Debug) -> String {
    let s = format!("{x:?}");
    s.split([' ', '(', '{']).next().unwrap_or("").to_string()
}

fn save(e: &mut DocEngine) -> Result<Vec<u8>, String> {
    let snap = e.export_for_save().map_err(|x| format!("내보내기 {:?}", x.code))?;
    let (out, _) = merge(&snap.base, &snap.r1, &snap.journal, &PreserveOptions::default()).map_err(|x| short(&x))?;
    verify_units(&snap.base, &out, &snap.r1, &snap.journal).map_err(|x| short(&x))?;
    verify(&out, &snap.r1, &snap.text, &snap.pictures, &snap.shapes).map_err(|x| short(&x))?;
    Ok(out)
}

#[derive(Default)]
struct Out {
    counts: BTreeMap<String, usize>,
    bad: BTreeMap<String, usize>,
}

impl Out {
    fn add(&mut self, k: impl Into<String>) {
        *self.counts.entry(k.into()).or_default() += 1;
    }

    fn bad(&mut self, k: impl Into<String>) {
        *self.bad.entry(k.into()).or_default() += 1;
    }
}

const OTHER: &str = "그 밖";

fn kind(c: &Control) -> &'static str {
    match c {
        Control::Table(_) => "표",
        Control::Picture(_) => "그림",
        Control::Shape(_) => "도형",
        Control::Equation(_) => "수식",
        Control::Footnote(_) | Control::Endnote(_) => "각주·미주",
        Control::Bookmark(_) => "책갈피",
        Control::Field(f) => match f.field_type {
            FieldType::Hyperlink => "링크",
            FieldType::Memo => "메모",
            FieldType::ClickHere => "누름틀",
            _ => "다른 필드",
        },
        _ => OTHER,
    }
}

/// 개체나 필드의 시작 바로 뒤에 글자가 있는 자리와 그 종류. 자동 번호의 빈칸은 번호의 자리라 뺀다.
/// 한 자리에 겹치면(문서 첫머리의 구역 설정과 메모) 종류를 아는 것으로 센다.
fn spots(core: &DocumentCore) -> Vec<(TextPos, &'static str)> {
    let mut out = Vec::new();
    let mut taken: BTreeMap<(bool, &str), usize> = BTreeMap::new();
    let mut look = |p: &Paragraph, at: TextPos| {
        let mut order: Vec<_> = p.controls.iter().zip(p.control_text_positions()).collect();
        order.sort_by_key(|(c, x)| (*x, kind(c) == OTHER));
        for (c, x) in order {
            let Some(next) = p.text.chars().nth(x) else { continue };
            let own = matches!(c, Control::AutoNumber(_) | Control::NewNumber(_)) || next == '\u{FFFC}' || next.is_control();
            let n = taken.entry((at.cell.is_empty(), kind(c))).or_default();
            if own || *n == EACH || out.iter().any(|(q, _)| *q == TextPos { offset: x as u32, ..at.clone() }) {
                continue;
            }
            *n += 1;
            out.push((TextPos { offset: x as u32, ..at.clone() }, kind(c)));
        }
    };
    for (s, sec) in core.document().sections.iter().enumerate() {
        for (i, p) in sec.paragraphs.iter().enumerate() {
            let at = TextPos { section: s as u32, para: i as u32, offset: 0, cell: vec![] };
            look(p, at.clone());
            for (c, control) in p.controls.iter().enumerate() {
                let Control::Table(t) = control else { continue };
                for (k, cell) in t.cells.iter().enumerate() {
                    for (q, p) in cell.paragraphs.iter().enumerate() {
                        look(p, TextPos { cell: vec![CellStep { control: c as u32, cell: k as u32, para: q as u32 }], ..at.clone() });
                    }
                }
            }
        }
    }
    out
}

fn para<'a>(core: &'a DocumentCore, at: &TextPos) -> &'a Paragraph {
    let host = &core.document().sections[at.section as usize].paragraphs[at.para as usize];
    let Some(step) = at.cell.first() else { return host };
    let Control::Table(t) = &host.controls[step.control as usize] else { panic!("표") };
    &t.cells[step.cell as usize].paragraphs[step.para as usize]
}

/// 컨트롤의 글자 자리, 필드의 범위, 메모의 글.
type State = (Vec<usize>, Vec<(usize, usize, usize)>, Vec<String>);

fn state(p: &Paragraph) -> State {
    let memo = |c: &Control| match c {
        Control::Field(f) if !f.memo_paragraphs.is_empty() => Some(f.memo_paragraphs.iter().map(|p| p.text.as_str()).collect()),
        _ => None,
    };
    let fields = p.field_ranges.iter().map(|r| (r.control_idx, r.start_char_idx, r.end_char_idx)).collect();
    (p.control_text_positions(), fields, p.controls.iter().filter_map(memo).collect())
}

fn swap_one(core: &DocumentCore, at: &TextPos) -> EditCmd {
    let old = para(core, at).text.chars().nth(at.offset as usize).expect("글자");
    let end = TextPos { offset: at.offset + 1, ..at.clone() };
    EditCmd::ReplaceRange { start: at.clone(), end, text: if old == '가' { "나" } else { "가" }.into(), expect: old.to_string() }
}

/// 바꾼 문서를 저장해 다시 연다. 저장이 거절되면 같은 문단들에 글자 하나를 넣은 것도 거절되는지 본다.
fn reopen(o: &[u8], e: &mut DocEngine, spots: &[&TextPos], out: &mut Out) {
    match save(e) {
        Ok(b) => match DocEngine::open(&b) {
            Ok(again) if text_walk(again.core_for_test()) == text_walk(e.core_for_test()) => {
                out.add("저장");
                if again.page_count() != e.page_count() {
                    out.add("저장본의 쪽 수가 화면과 다름");
                }
            }
            _ => out.bad("다시 연 글이 다름"),
        },
        Err(why) => {
            let mut plain = DocEngine::open(o).expect("다시 열기");
            for at in spots {
                let end = para(plain.core_for_test(), at).text.chars().count() as u32;
                let _ = plain.apply(&[EditCmd::InsertText { at: TextPos { offset: end, ..(*at).clone() }, text: "가".into() }], 0);
            }
            match save(&mut plain) {
                Err(w) => out.add(format!("저장 거절 {why}(글자도 {w})")),
                Ok(_) => out.bad(format!("저장 거절 {why}: 글자는 저장된다")),
            }
        }
    }
}

/// 되돌린 뒤 저장이 거절됐다. 같은 문단들에 글자 하나를 넣고 되돌린 것도 거절되지 않으면 기준을 어긴 것이다.
fn refused_after_undo(o: &[u8], what: &str, why: &str, spots: &[&TextPos], out: &mut Out) {
    let mut plain = DocEngine::open(o).expect("다시 열기");
    let _ = plain.ensure_base_for_test();
    let typed: Vec<EditCmd> = spots
        .iter()
        .map(|at| {
            let end = para(plain.core_for_test(), at).text.chars().count() as u32;
            EditCmd::InsertText { at: TextPos { offset: end, ..(*at).clone() }, text: "가".into() }
        })
        .collect();
    let undone = plain.apply(&typed, 0).is_ok() && matches!(plain.undo(0), Ok(Some(_)));
    match save(&mut plain) {
        Err(w) if undone => out.add(format!("{what} 저장 거절 {why}(글자를 넣고 되돌려도 {w})")),
        _ => out.bad(format!("{what} 저장 거절 {why}: 글자를 넣고 되돌리면 저장된다({undone})")),
    }
}

fn run_doc(o: &[u8]) -> Out {
    let mut out = Out::default();
    let Ok(mut e) = DocEngine::open(o) else {
        out.add("열지 못함");
        return out;
    };
    if !matches!(e.format(), DocFormat::Hwp | DocFormat::Hwpx) || !e.editability().editable || e.ensure_base_for_test().is_err() {
        out.add("보기만");
        return out;
    }
    out.add("문서");
    let mut done = Vec::new();
    for (at, kind) in spots(e.core_for_test()) {
        let place = if at.cell.is_empty() { "본문" } else { "칸" };
        if e.pos_locked_for_test(&at).unwrap_or(true) {
            out.add(format!("잠김 {place}"));
            continue;
        }
        let was = state(para(e.core_for_test(), &at));
        let cmd = swap_one(e.core_for_test(), &at);
        if let Err(x) = e.apply(std::slice::from_ref(&cmd), 0) {
            out.add(format!("거절 {place} {kind} {:?}", x.code));
            continue;
        }
        out.add(format!("바꿈 {place} {kind}"));
        if state(para(e.core_for_test(), &at)) != was {
            out.bad(format!("제자리 아님 {place} {kind}"));
        }
        if !matches!(e.undo(0), Ok(Some(_))) {
            out.bad("되돌리기 안 됨");
            return out;
        }
        match save(&mut e) {
            Ok(b) if b == o => out.add(format!("되돌림 같음 {place} {kind}")),
            Ok(_) => {
                out.bad(format!("되돌린 저장본이 다름 {place} {kind}"));
                e = DocEngine::open(o).expect("다시 열기");
                if e.ensure_base_for_test().is_err() {
                    return out;
                }
            }
            Err(w) => refused_after_undo(o, "되돌린", &w, &[&at], &mut out),
        }
        done.push(at);
    }
    if done.is_empty() {
        return out;
    }
    // 모두 한 요청으로. 뒤에서부터라 앞의 자리가 밀리지 않는다.
    let cmds: Vec<EditCmd> = done.iter().rev().map(|at| swap_one(e.core_for_test(), at)).collect();
    if let Err(x) = e.apply(&cmds, 0) {
        out.add(format!("한꺼번에 거절 {:?}", x.code));
        return out;
    }
    out.add("한꺼번에");
    reopen(o, &mut e, &done.iter().collect::<Vec<_>>(), &mut out);
    if !matches!(e.undo(0), Ok(Some(_))) {
        out.bad("한꺼번에 되돌리기 안 됨");
        return out;
    }
    match save(&mut e) {
        Ok(b) if b == o => out.add("한꺼번에 되돌림 같음"),
        Ok(_) => out.bad("한꺼번에 되돌린 저장본이 다름"),
        Err(w) => refused_after_undo(o, "한꺼번에 되돌린", &w, &done.iter().collect::<Vec<_>>(), &mut out),
    }
    out
}

fn run(dir: &Path, ext: &str, total: &mut Out) {
    let stride = env_usize("BITGEUL_FORMAT_STRIDE").unwrap_or(10).max(1);
    let secs = env_usize("BITGEUL_CORPUS_DOC_SECS").unwrap_or(120) as u64;
    let shard = std::env::var("BITGEUL_CORPUS_SHARD").ok().and_then(|v| {
        let (k, n) = v.split_once('/')?;
        Some((k.parse::<usize>().ok()?, n.parse::<usize>().ok()?)).filter(|(k, n)| k < n)
    });
    let mut files = Vec::new();
    collect(dir, ext, &mut files);
    files.sort();
    for (n, (i, path)) in files.into_iter().enumerate().step_by(stride).enumerate() {
        if shard.is_some_and(|(k, m)| n % m != k) {
            continue;
        }
        let Ok(bytes) = std::fs::read(&path) else { continue };
        let (tx, rx) = mpsc::channel();
        std::thread::Builder::new()
            .stack_size(WORKER_STACK_BYTES)
            .spawn(move || {
                let _ = tx.send(std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| run_doc(&bytes))));
            })
            .expect("스레드");
        match rx.recv_timeout(Duration::from_secs(secs)) {
            Ok(Ok(r)) => {
                for (k, n) in r.counts {
                    *total.counts.entry(format!("{ext} {k}")).or_default() += n;
                }
                for (k, n) in r.bad {
                    eprintln!("BAD {ext}#{i} {k} {n}");
                    *total.bad.entry(format!("{ext} {k}")).or_default() += n;
                }
            }
            Ok(Err(_)) => {
                eprintln!("BAD {ext}#{i} 패닉");
                total.bad(format!("{ext} 패닉"));
            }
            Err(_) => total.add(format!("{ext} 시간 넘김")),
        }
    }
}

#[test]
#[ignore = "바꾸기 관문: BITGEUL_CORPUS_DIR가 있을 때 --ignored로 돌린다"]
fn replace_gate() {
    let Some(dir) = std::env::var_os("BITGEUL_CORPUS_DIR") else { return };
    let formats = std::env::var("BITGEUL_GATE_FORMATS").unwrap_or_else(|_| "hwp,hwpx".into());
    let mut total = Out::default();
    for ext in formats.split(',') {
        run(Path::new(&dir), ext.trim(), &mut total);
    }
    for (k, n) in &total.counts {
        eprintln!("SUM\t{k}\t{n}");
    }
    for (k, n) in &total.bad {
        eprintln!("BADSUM\t{k}\t{n}");
    }
    assert!(total.bad.is_empty(), "기준 어김 {}건", total.bad.values().sum::<usize>());
}

/// 표본 없이도 몸통이 돈다.
#[test]
fn replace_gate_body_on_testkit() {
    for hwpx in [false, true] {
        let r = run_doc(&bitgeul_core::testkit::memo_link_fixture(hwpx));
        assert!(r.bad.is_empty(), "{:?}", r.bad);
        for k in ["바꿈 본문 메모", "바꿈 칸 메모", "바꿈 본문 링크", "바꿈 칸 링크", "저장", "한꺼번에 되돌림 같음"] {
            assert!(r.counts.contains_key(k), "hwpx={hwpx} {k}: {:?}", r.counts);
        }
    }
}
