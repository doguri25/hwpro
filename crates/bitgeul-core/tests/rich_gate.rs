//! 서식까지 붙이기 관문: hwp·hwpx 표본에서 첫 열린 문단의 글을 복사해 같은 문서의 다른 열린 문단(끝, 가운데, 빈 문단, 칸, 고른 글 위)에
//! 모양까지 붙이고, 앞 문서에서 복사한 것도 붙여, 제품 저장 길로 저장해 다시 연 뒤 견주고, 되돌려 받은 바이트와 견준다.
//!
//! `BITGEUL_CORPUS_DIR=<폴더> cargo test --release -p bitgeul-core --all-features --test rich_gate -- --ignored --nocapture`
//!
//! 환경 변수는 `brush_gate`와 같다. 남의 문서이므로 형식과 순번, 숫자만 찍는다. 저장본은 메모리에서만 다룬다.
//!
//! 기준(어기면 실패): ① 같은 문서에서는 붙인 글자마다 모양 번호가 복사한 것과 같고 모양 표가 늘지 않는다. 빈 문단에 붙인 것은 문단
//! 모양 번호도 같고, 글이 있던 문단은 제 모양 그대로다. ② 저장본을 다시 열면 붙인 글의 값이 화면과 같다. ③ 붙이기나 저장이 거절되면
//! 같은 자리에 글만 붙이고 서식을 옮긴 것도 거절된다. ④ 되돌리기 한 번씩이면 저장본이 받은 바이트와 같다(글만 붙였다 되돌려도 다른
//! 문서는 따로 센다). ⑤ 패닉이 없다.
#![cfg(feature = "testkit")]

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use bitgeul_core::engine::{Brush, DocEngine, Rich};
use bitgeul_core::preserve::{merge, verify, verify_units, PreserveOptions};
use bitgeul_core::protocol::{Align, CellStep, CharProps, DocFormat, EditCmd, HeadSet, ParaProps, TextPos};
use bitgeul_core::session::WORKER_STACK_BYTES;
use rhwp::model::control::Control;
use rhwp::model::paragraph::Paragraph;
use rhwp::DocumentCore;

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

fn save(e: &mut DocEngine) -> Result<Vec<u8>, String> {
    let snap = e.export_for_save().map_err(|x| format!("내보내기 {:?}", x.code))?;
    let (out, _) = merge(&snap.base, &snap.r1, &snap.journal, &PreserveOptions::default()).map_err(|x| short(&x))?;
    verify_units(&snap.base, &out, &snap.r1, &snap.journal).map_err(|x| short(&x))?;
    verify(&out, &snap.r1, &snap.text, &snap.pictures, &snap.shapes).map_err(|x| short(&x))?;
    Ok(out)
}

/// 오류의 이름만(값에는 글이 들 수 있다).
fn short(x: &impl std::fmt::Debug) -> String {
    let s = format!("{x:?}");
    s.split([' ', '(', '{']).next().unwrap_or("").to_string()
}

fn leaf<'a>(core: &'a DocumentCore, at: &TextPos) -> &'a Paragraph {
    let mut p = &core.document().sections[at.section as usize].paragraphs[at.para as usize];
    for s in &at.cell {
        let Control::Table(t) = &p.controls[s.control as usize] else { unreachable!() };
        p = &t.cells[s.cell as usize].paragraphs[s.para as usize];
    }
    p
}

/// 글자마다 모양 번호.
fn char_ids(p: &Paragraph) -> Vec<u32> {
    let runs = &p.char_shapes;
    p.char_offsets.iter().map(|pos| runs.iter().rev().find(|r| r.start_pos <= *pos).or(runs.first()).map_or(0, |r| r.char_shape_id)).collect()
}

fn sizes(core: &DocumentCore) -> (usize, usize) {
    (core.document().doc_info.char_shapes.len(), core.document().doc_info.para_shapes.len())
}

/// 잠기지 않은 문단의 머리 자리(문서 차례로 `cap`개까지): 글 있는 본문, 글 있는 칸, 빈 본문, 빈 칸.
fn spots(e: &mut DocEngine, cap: usize) -> [Vec<TextPos>; 4] {
    let mut all: [Vec<TextPos>; 4] = Default::default();
    for (s, sec) in e.core_for_test().document().sections.iter().enumerate() {
        for (p, para) in sec.paragraphs.iter().enumerate() {
            let at = |cell| TextPos { section: s as u32, para: p as u32, offset: 0, cell };
            if !para.text.is_empty() {
                all[0].push(at(vec![]));
            } else if para.controls.is_empty() {
                all[2].push(at(vec![]));
            }
            for (ci, c) in para.controls.iter().enumerate() {
                let Control::Table(t) = c else { continue };
                for (cj, cell) in t.cells.iter().enumerate() {
                    for (k, cp) in cell.paragraphs.iter().enumerate() {
                        let which = if !cp.text.is_empty() { 1 } else if cp.controls.is_empty() { 3 } else { continue };
                        all[which].push(at(vec![CellStep { control: ci as u32, cell: cj as u32, para: k as u32 }]));
                    }
                }
            }
        }
    }
    all.map(|v| {
        let mut out = Vec::new();
        for at in v.into_iter().take(400) {
            if out.len() == cap {
                break;
            }
            if !e.pos_locked_for_test(&at).unwrap_or(true) {
                out.push(at);
            }
        }
        out
    })
}

fn moved(at: &TextPos, offset: usize) -> TextPos {
    TextPos { offset: offset as u32, ..at.clone() }
}

fn len(core: &DocumentCore, at: &TextPos) -> usize {
    leaf(core, at).text.chars().count()
}

#[derive(Default)]
struct Out {
    counts: BTreeMap<String, usize>,
    bad: Vec<String>,
}

impl Out {
    fn add(&mut self, k: impl Into<String>) {
        *self.counts.entry(k.into()).or_default() += 1;
    }
}

/// 복사한 것 하나와 견줄 값.
#[derive(Clone)]
struct Kept {
    rich: Rich,
    text: String,
    /// 첫 글자의 서식.
    brush: Brush,
    /// 첫 문단의 글자 모양 번호들과 문단 모양 번호. 넣지 못하는 글자가 끼어 자리가 다르면 없다.
    first: Option<(Vec<u32>, u16)>,
}

fn copy(e: &mut DocEngine, from: &TextPos, to: &TextPos, out: &mut Out) -> Option<Kept> {
    let (rich, text, dropped) = match e.copy_rich(from, to) {
        Ok(Some(got)) => got,
        Ok(None) => {
            out.add("기억하지 않음");
            return None;
        }
        Err(x) => {
            out.bad.push(format!("복사 거절 {:?}", x.code));
            return None;
        }
    };
    if dropped != Default::default() {
        out.add("빼고 복사한 것이 있음");
    }
    let p = leaf(e.core_for_test(), from);
    let clean = p.text.chars().all(|c| (!c.is_control() || c == '\t' || c == '\n') && c != '\u{FFFC}');
    let ids = char_ids(p).split_off(from.offset as usize);
    Some(Kept { rich, text, brush: e.copy_format(from, to).expect("서식"), first: clean.then_some((ids, p.para_shape_id)) })
}

/// 붙일 곳 하나.
struct Goal {
    kind: &'static str,
    at: TextPos,
    /// 여기까지 고른 채 붙인다.
    to: Option<TextPos>,
}

/// 같은 자리에 글만 붙이는 명령들과 붙인 끝.
fn typed(g: &Goal, text: &str) -> (Vec<EditCmd>, TextPos) {
    let mut cmds = Vec::new();
    cmds.extend(g.to.clone().map(|to| EditCmd::DeleteRange { from: g.at.clone(), to }));
    let mut at = g.at.clone();
    for (i, line) in text.split('\n').enumerate() {
        if i > 0 {
            cmds.push(EditCmd::SplitParagraph { at: at.clone() });
            at.offset = 0;
            *at.cell.last_mut().map_or(&mut at.para, |s| &mut s.para) += 1;
        }
        let line: String = line.chars().filter(|c| (!c.is_control() || *c == '\t') && *c != '\u{FFFC}').collect();
        if !line.is_empty() {
            cmds.push(EditCmd::InsertText { at: at.clone(), text: line.clone() });
            at.offset += line.chars().count() as u32;
        }
    }
    (cmds, at)
}

/// 같은 자리에 글만 붙이고 서식 옮기기(Alt+C)를 하여 저장해 본다. 됐으면 `None`, 아니면 까닭.
fn plain(o: &[u8], g: &Goal, kept: &Kept, here: bool) -> Option<String> {
    let mut e = DocEngine::open(o).expect("다시 열기");
    let (cmds, end) = typed(g, &kept.text);
    let brush = if here { kept.brush.clone() } else { kept.brush.away() };
    for cmds in [cmds, vec![EditCmd::PasteFormat { start: g.at.clone(), end, brush: Some(brush) }]] {
        if let Err(x) = e.apply(&cmds, 0) {
            return Some(format!("{:?}", x.code));
        }
    }
    save(&mut e).err()
}

/// 방금 한 것을 되돌린 저장본이 받은 바이트와 같은가. 아니면 까닭.
fn undone(e: &mut DocEngine, o: &[u8]) -> Result<(), String> {
    match e.undo(0) {
        Ok(Some(_)) => {}
        Ok(None) => return Err("되돌릴 것이 없음".into()),
        Err(x) => return Err(format!("되돌리기 실패 {:?}", x.code)),
    }
    match save(e) {
        Ok(b) if b == o => Ok(()),
        Ok(_) => Err("되돌린 저장본이 다름".into()),
        Err(w) => Err(format!("되돌린 저장 거절 {w}")),
    }
}

/// 같은 자리에 글만 붙였다 되돌려도 받은 바이트가 되지 않는 까닭.
fn plain_undone(o: &[u8], g: &Goal, kept: &Kept) -> Option<String> {
    let mut e = DocEngine::open(o).expect("다시 열기");
    e.apply(&typed(g, &kept.text).0, 0).ok()?;
    undone(&mut e, o).err()
}

/// 범위의 글자·문단 값과 스타일.
fn values(e: &mut DocEngine, from: &TextPos, to: &TextPos) -> impl PartialEq {
    let v = e.format_state(from, to).expect("값");
    (v.chars, v.chars_first, v.paras, v.paras_first, v.style)
}

/// 새로 연 문서에 붙여서 견주고, 저장본을 다시 열어 견주고, 되돌려 견준다.
fn paste(o: &[u8], g: &Goal, kept: &Kept, here: bool, out: &mut Out) {
    let what = format!("{} {}", if here { "같은 문서" } else { "다른 문서" }, g.kind);
    let refuse = |why: String, out: &mut Out| match plain(o, g, kept, here) {
        Some(w) => out.add(format!("{what} 거절 {why}(글과 서식을 따로 붙여도 {w})")),
        None => {
            out.add(format!("{what} 새 거절 {why}"));
            out.bad.push(format!("{what} 거절 {why}: 글과 서식을 따로 붙이면 저장된다"));
        }
    };
    let mut e = DocEngine::open(o).expect("다시 열기");
    let core = e.core_for_test();
    let (size, own, floor) = (sizes(core), leaf(core, &g.at).para_shape_id, g.at.offset as usize);
    let rich = if here { kept.rich.clone() } else { kept.rich.away() };
    let mut cmds = Vec::new();
    cmds.extend(g.to.clone().map(|to| EditCmd::DeleteRange { from: g.at.clone(), to }));
    cmds.push(EditCmd::PasteRich { at: g.at.clone(), after: None, clip: 0, rich: Some(rich) });
    let r = match e.apply(&cmds, 0) {
        Ok(r) => r,
        Err(x) => return refuse(format!("{:?}", x.code), out),
    };
    out.add(format!("{what} 붙임"));
    let end = r.caret.pos.clone();
    let core = e.core_for_test();
    if here {
        if sizes(core) != size || !r.left_out.is_empty() || r.skipped != 0 {
            out.bad.push(format!("{what}: 모양이 늘거나 빠지거나 건너뜀"));
        }
        if let Some((ids, para)) = &kept.first {
            let p = leaf(core, &g.at);
            if char_ids(p).get(floor..floor + ids.len()) != Some(ids) {
                out.bad.push(format!("{what}: 글자 모양이 복사한 것과 다름"));
            }
            // 앞에 옛 글이 없고 뒤의 옛 글이 다른 문단으로 갈 때만 첫 문단의 모양이 온다(고른 글을 모두 지운 문단은 따로 센다).
            // 한 글자 문단의 "글 가운데"는 맨 앞이다.
            let alone = g.kind.starts_with('빈') || floor == 0 && kept.text.contains('\n');
            let want = if alone { *para } else { own };
            if g.to.is_none() && p.para_shape_id != want {
                out.bad.push(format!("{what}: 첫 문단의 문단 모양"));
            }
        }
    } else {
        out.add(if r.left_out.is_empty() { "다른 문서 모두 옮김" } else { "다른 문서 일부 뺌" });
    }
    match save(&mut e) {
        Ok(b) => {
            out.add(format!("{what} 저장"));
            let mut again = DocEngine::open(&b).expect("저장본 열기");
            if again.ensure_base_for_test().is_err() || again.text(&g.at, &end).ok() != e.text(&g.at, &end).ok() {
                out.bad.push(format!("{what}: 저장본의 글"));
            } else if values(&mut again, &g.at, &end) != values(&mut e, &g.at, &end) {
                out.bad.push(format!("{what}: 저장본의 값"));
            }
        }
        Err(why) => refuse(why, out),
    }
    if let Err(why) = undone(&mut e, o) {
        match plain_undone(o, g, kept) {
            Some(w) => out.add(format!("{what} {why}(글만도 {w})")),
            None => out.bad.push(format!("{what}: {why}")),
        }
    } else {
        out.add("되돌림 같음");
    }
}

fn run_doc(o: &[u8], before: Option<&Kept>, max_pages: usize) -> (Out, Option<Kept>) {
    let mut out = Out::default();
    let Ok(mut e) = DocEngine::open(o) else {
        out.add("열지 못함");
        return (out, None);
    };
    if !matches!(e.format(), DocFormat::Hwp | DocFormat::Hwpx) || !e.editability().editable || e.ensure_base_for_test().is_err() {
        out.add("보기만");
        return (out, None);
    }
    if max_pages > 0 && e.page_count() as usize > max_pages {
        out.add("큰 문서");
        return (out, None);
    }
    out.add("문서");
    let [body, cells, blank, blank_cells] = spots(&mut e, 40);
    let Some(from) = body.first().or(cells.first()).cloned() else {
        out.add("글 없음");
        return (out, None);
    };
    let end_of = |e: &DocEngine, at: &TextPos| moved(at, len(e.core_for_test(), at));
    let end = end_of(&e, &from);
    let Some(whole) = copy(&mut e, &from, &end, &mut out) else { return (out, None) };
    let mut goals = Vec::new();
    let mut add = |kind, at: Option<&TextPos>, f: &dyn Fn(usize) -> usize, all: bool| {
        if let Some(at) = at {
            let n = len(e.core_for_test(), at);
            goals.push(Goal { kind, at: moved(at, f(n)), to: all.then(|| moved(at, n)) });
        }
    };
    let next = body.iter().find(|a| **a != from);
    add("문단 끝", next, &|n| n, false);
    add("글 가운데", next, &|n| n / 2, false);
    add("고른 글 위", next, &|_| 0, true);
    add("칸 끝", cells.iter().find(|a| **a != from), &|n| n, false);
    add("빈 문단", blank.first(), &|_| 0, false);
    add("빈 칸", blank_cells.first(), &|_| 0, false);
    for g in &goals {
        paste(o, g, &whole, true, &mut out);
    }
    // 이어진 두 문단을 글 가운데와 빈 문단에. 뒤에 붙이므로 복사한 곳은 밀리지 않는다.
    let pair = body.windows(2).find(|w| w[0].section == w[1].section && w[0].para + 1 == w[1].para).map(|w| (w[0].clone(), end_of(&e, &w[1])));
    if let Some(two) = pair.and_then(|(a, b)| copy(&mut e, &a, &b, &mut out)) {
        for (g, kind) in goals.iter().filter_map(|g| Some((g, match g.kind { "글 가운데" => "두 문단을 글 가운데", "빈 문단" => "빈 문단에 두 문단", _ => return None }))) {
            paste(o, &Goal { kind, at: g.at.clone(), to: None }, &two, true, &mut out);
        }
    }
    if let (Some(old), Some(g)) = (before, goals.first()) {
        paste(o, g, old, false, &mut out);
    }
    (out, Some(whole))
}

fn run(dir: &Path, ext: &str, total: &mut Out) {
    let stride = env_usize("BITGEUL_FORMAT_STRIDE").unwrap_or(10).max(1);
    let secs = env_usize("BITGEUL_CORPUS_DOC_SECS").unwrap_or(120) as u64;
    let max_pages = env_usize("BITGEUL_FORMAT_MAX_PAGES").unwrap_or(0);
    let shard = std::env::var("BITGEUL_CORPUS_SHARD").ok().and_then(|v| {
        let (k, n) = v.split_once('/')?;
        Some((k.parse::<usize>().ok()?, n.parse::<usize>().ok()?)).filter(|(k, n)| k < n)
    });
    let mut files = Vec::new();
    collect(dir, ext, &mut files);
    files.sort();
    let mut before: Option<Kept> = None;
    for (n, (i, path)) in files.into_iter().enumerate().step_by(stride).enumerate() {
        if shard.is_some_and(|(k, m)| n % m != k) {
            continue;
        }
        let Ok(bytes) = std::fs::read(&path) else { continue };
        let (tx, rx) = mpsc::channel();
        let prev = before.clone();
        std::thread::Builder::new()
            .stack_size(WORKER_STACK_BYTES)
            .spawn(move || {
                let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| run_doc(&bytes, prev.as_ref(), max_pages)));
                let _ = tx.send(r);
            })
            .expect("스레드");
        match rx.recv_timeout(Duration::from_secs(secs)) {
            Ok(Ok((r, kept))) => {
                for (k, n) in r.counts {
                    *total.counts.entry(format!("{ext} {k}")).or_default() += n;
                }
                for b in r.bad {
                    eprintln!("BAD {ext}#{i} {b}");
                    total.bad.push(format!("{ext}#{i} {b}"));
                }
                before = kept.or(before);
            }
            Ok(Err(_)) => {
                eprintln!("BAD {ext}#{i} 패닉");
                total.bad.push(format!("{ext}#{i} 패닉"));
            }
            Err(_) => {
                eprintln!("시간 넘김 {ext}#{i}");
                total.add(format!("{ext} 시간 넘김"));
            }
        }
    }
}

#[test]
#[ignore = "서식까지 붙이기 관문: BITGEUL_CORPUS_DIR가 있을 때 --ignored로 돌린다"]
fn rich_gate() {
    let Some(dir) = std::env::var_os("BITGEUL_CORPUS_DIR") else { return };
    let formats = std::env::var("BITGEUL_GATE_FORMATS").unwrap_or_else(|_| "hwp,hwpx".into());
    let mut total = Out::default();
    for ext in formats.split(',') {
        run(Path::new(&dir), ext.trim(), &mut total);
    }
    for (k, n) in &total.counts {
        eprintln!("SUM\t{k}\t{n}");
    }
    assert!(total.bad.is_empty(), "기준 어김 {}건", total.bad.len());
}

/// 표본 없이도 몸통이 돈다.
#[test]
fn rich_gate_body_on_testkit() {
    let mut before = None;
    for hwpx in [false, true] {
        let o = bitgeul_core::testkit::format_fixture_with(hwpx, true);
        let (r, kept) = run_doc(&o, before.as_ref(), 0);
        assert!(r.bad.is_empty(), "{:?}", r.bad);
        eprintln!("{:?}", r.counts);
        before = kept;
    }
}

/// 모양이 섞인 긴 글을 복사하고 붙이고 되돌리는 시간. 한 문단 걸러 크기까지 바꾼 것, 문단마다 앞 낱말만 굵은 것, 문단 모양이 번갈아 나오는 것,
/// 수준 셋이 번갈아 나오는 번호 문단(붙이는 자리도 번호 문단이다. 문단마다 구역을 다시 짜는 길이라 수를 열로 나눈다).
/// `BITGEUL_RICH_PARAS`(기본 1000).
#[test]
#[ignore = "시간 재기: --ignored --nocapture로 돌린다"]
fn a_long_paste_is_timed() {
    let n = env_usize("BITGEUL_RICH_PARAS").unwrap_or(1000);
    let at = |para: usize, offset| TextPos { section: 0, para: para as u32, offset, cell: vec![] };
    let bold = |size| CharProps { bold: Some(true), size, ..Default::default() };
    for (hwpx, kind) in [false, true].into_iter().flat_map(|x| ["굵고 크게", "앞 낱말만 굵게", "문단 모양 번갈아", "번호 셋 번갈아"].map(|k| (x, k))) {
        let numbered = kind == "번호 셋 번갈아";
        let n = if numbered { n.div_ceil(10).max(3) } else { n };
        let o = bitgeul_core::testkit::format_fixture_with(hwpx, true);
        let mut e = DocEngine::open(&o).expect("열기");
        let line = "본문 글자가 서른 자쯤 이어지는 여느 문단 하나입니다.";
        let k = line.chars().count() as u32;
        let mut cmds = Vec::new();
        for i in 0..n {
            cmds.push(EditCmd::InsertText { at: at(2 + i, 0), text: line.into() });
            cmds.push(EditCmd::SplitParagraph { at: at(2 + i, k) });
        }
        e.apply(&cmds, 0).expect("글 넣기");
        // 번호 문단 셋(수준 1, 2, 3)을 만들어 본보기로 뜬다. 앞 문단 1도 번호 문단으로 둔다.
        let levels: Vec<Brush> = if numbered {
            let head = |i: usize, h| EditCmd::FormatParas { start: at(i, 0), end: at(i, 0), props: ParaProps { head: Some(h), ..Default::default() } };
            e.apply(&[1, 2, 3, 4].map(|i| head(i, HeadSet::Number(1))), 0).expect("번호");
            e.apply(&[head(3, HeadSet::Level(1)), head(4, HeadSet::Level(2))], 0).expect("수준");
            (2..5).map(|i| e.copy_format(&at(i, 0), &at(i, 0)).expect("뜨기")).collect()
        } else {
            Vec::new()
        };
        let dress = (0..n).filter(|i| i % 2 == 0 || numbered || kind == "앞 낱말만 굵게").map(|i| match kind {
            "번호 셋 번갈아" => {
                let props = ParaProps { brush: Some(levels[i % 3].clone()), ..Default::default() };
                EditCmd::FormatParas { start: at(2 + i, 0), end: at(2 + i, 0), props }
            }
            "굵고 크게" => EditCmd::FormatChars { start: at(2 + i, 3), end: at(2 + i, 9), props: bold(Some(1500)) },
            "앞 낱말만 굵게" => EditCmd::FormatChars { start: at(2 + i, 0), end: at(2 + i, 2), props: bold(None) },
            _ => {
                let props = ParaProps { align: Some(Align::Center), margin_left: Some(1000), ..Default::default() };
                EditCmd::FormatParas { start: at(2 + i, 0), end: at(2 + i, 0), props }
            }
        });
        e.apply(&dress.collect::<Vec<_>>(), 0).expect("꾸미기");
        let mut last = Instant::now();
        // 살아 있는 기억(리눅스). 얻지 못하면 0.
        let rss = || std::fs::read_to_string("/proc/self/statm").ok().and_then(|s| s.split(' ').nth(1)?.parse::<u64>().ok()).unwrap_or(0) * 4;
        // 이 프로세스가 쓴 CPU 시간(ms, 리눅스): 다른 일이 도는 기계에서도 견줄 수 있다.
        let cpu = || -> u64 {
            let stat = std::fs::read_to_string("/proc/self/stat").unwrap_or_default();
            let ticks = stat.rsplit(')').next().unwrap_or("").split_whitespace().skip(11).take(2);
            ticks.filter_map(|t| t.parse::<u64>().ok()).sum::<u64>() * 10
        };
        let mut used = cpu();
        let mut lap = |what: &str| {
            let (ms, now) = (last.elapsed().as_secs_f64() * 1000.0, cpu());
            eprintln!("TIME\thwpx={hwpx}\t{kind}\t{what}\t{ms:.0} ms\tCPU {} ms\t{} KB", now - used, rss());
            (last, used) = (Instant::now(), now);
        };
        lap("준비");
        let (rich, text, _) = e.copy_rich(&at(2, 0), &at(1 + n, k)).expect("복사").expect("기억");
        lap(&format!("복사({n} 문단, {} 바이트)", text.len()));
        let was = e.text(&at(0, 0), &at(3, 0)).expect("글");
        e.apply(&[EditCmd::PasteRich { at: at(1, 2), after: None, clip: 0, rich: Some(rich) }], 0).expect("붙이기");
        lap("붙이기");
        let shapes = |e: &DocEngine| -> Vec<u16> { e.core_for_test().document().sections[0].paragraphs[2..=n].iter().map(|p| p.para_shape_id).collect() };
        if numbered {
            assert!(shapes(&e).windows(3).all(|w| w[0] != w[1] && w[1] != w[2] && w[0] != w[2]), "수준 셋이 번갈아 나온다");
        }
        e.undo(0).expect("되돌리기").expect("되돌릴 것");
        lap("되돌리기");
        assert_eq!(e.text(&at(0, 0), &at(3, 0)).expect("글"), was);
        e.redo(0).expect("다시 하기").expect("다시 할 것");
        lap("다시 하기");
        // 견줄 것: 화면이 Ctrl+V에 보내는 명령(글만).
        e.undo(0).expect("되돌리기").expect("되돌릴 것");
        lap("둘째 되돌리기");
        // 다음 글 모양을 정하고 붙이면 화면은 첫 줄 뒤와 끝에 그 모양을 덧붙인다.
        let (mut cmds, mut dressed) = (Vec::new(), Vec::new());
        for (i, line) in text.split('\n').enumerate() {
            let from = if i == 0 { at(1, 2) } else { at(1 + i, 0) };
            let end = TextPos { offset: from.offset + line.chars().count() as u32, ..from.clone() };
            let put = EditCmd::InsertText { at: from.clone(), text: line.into() };
            dressed.push(put.clone());
            cmds.push(put);
            if i == 0 || i + 1 == n {
                let start = if i == 0 { from } else { at(2, 0) };
                dressed.push(EditCmd::FormatChars { start, end: end.clone(), props: bold(Some(1500)) });
            }
            if i + 1 < n {
                let split = EditCmd::SplitParagraph { at: end };
                dressed.push(split.clone());
                cmds.push(split);
            }
        }
        e.apply(&cmds, 0).expect("글만 붙이기");
        lap("글만 붙이기");
        e.undo(0).expect("되돌리기").expect("되돌릴 것");
        lap("글만 붙인 것 되돌리기");
        e.apply(&dressed, 0).expect("모양을 정하고 붙이기");
        lap("모양을 정하고 글만 붙이기");
        e.undo(0).expect("되돌리기").expect("되돌릴 것");
        lap("모양을 정하고 붙인 것 되돌리기");
    }
}
