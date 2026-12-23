//! 서식 옮기기 관문: hwp·hwpx 표본에서 본문·칸·빈 문단에 다른 자리의 서식을 입혀 제품 저장 길로 저장해 보고, 되돌려 받은 바이트와
//! 견준다. 앞 문서에서 뜬 서식과, 밑줄·취소선·외곽선·그림자를 모두 켠 서식도 입혀 보고, 밑줄도 켜 본다(hwpx 머리에 없는 요소가
//! 새로 생기는 경우).
//!
//! `BITGEUL_CORPUS_DIR=<폴더> cargo test --release -p bitgeul-core --all-features --test brush_gate -- --ignored --nocapture`
//!
//! 환경 변수는 `format_gate`와 같다: `BITGEUL_CORPUS_DIR`(없으면 통과), `BITGEUL_CORPUS_SHARD`(`k/n`), `BITGEUL_FORMAT_STRIDE`(기본 10),
//! `BITGEUL_CORPUS_DOC_SECS`(기본 120), `BITGEUL_FORMAT_MAX_PAGES`(기본 0 = 없음), `BITGEUL_GATE_FORMATS`(기본 `hwp,hwpx`).
//! 남의 문서이므로 형식과 순번, 숫자만 찍는다. 저장본은 메모리에서만 다룬다.
//!
//! 기준(어기면 실패, 거절은 값 명령도 저장되지 않는 문서만 받는다): ① 같은 문서에서는 대상의 글자·문단 모양 번호가 본보기와 같고 모양 표가 늘지 않는다. ② 다른 문서에서는 언어마다
//! 그 문서에 있는 글꼴이면 본보기의 이름, 없으면 대상의 이름이다. ③ 저장이 거절되면 같은 자리의 `FormatChars`·`FormatParas`도 거절된다
//! (본디 저장하지 못하는 문서). ④ 되돌린 저장본은 받은 바이트와 같다. ⑤ 패닉이 없다.
#![cfg(feature = "testkit")]

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{mpsc, OnceLock};
use std::time::Duration;

use bitgeul_core::engine::{Brush, DocEngine};
use bitgeul_core::preserve::{merge, verify, verify_units, PreserveOptions};
use bitgeul_core::protocol::{Align, CellStep, CharProps, DocFormat, EditCmd, ParaProps, TextPos};
use bitgeul_core::session::WORKER_STACK_BYTES;
use rhwp::model::control::Control;
use rhwp::model::paragraph::Paragraph;
use rhwp::model::style::UnderlineType;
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

/// 글자 `i`의 모양 번호(글이 없으면 문단 끝 모양).
fn char_id(p: &Paragraph, i: usize) -> u32 {
    let pos = p.char_offsets.get(i).copied().unwrap_or(0);
    let runs = &p.char_shapes;
    runs.iter().rev().find(|r| r.start_pos <= pos).or(runs.first()).map_or(0, |r| r.char_shape_id)
}

fn ids(core: &DocumentCore, at: &TextPos) -> (u32, u16) {
    let p = leaf(core, at);
    (char_id(p, at.offset as usize), p.para_shape_id)
}

fn fonts(core: &DocumentCore, id: u32) -> [Option<String>; 7] {
    let info = &core.document().doc_info;
    let s = &info.char_shapes[id as usize];
    std::array::from_fn(|l| info.font_faces.get(l)?.get(usize::from(s.font_ids[l])).map(|f| f.name.clone()))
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

fn to_end(core: &DocumentCore, at: &TextPos) -> TextPos {
    TextPos { offset: leaf(core, at).text.chars().count() as u32, ..at.clone() }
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

/// 저장하고, 안 되면 같은 자리에 값 명령을 준 것도 안 되는지 본다. 되돌린 저장본도 견준다. `steps`는 되돌릴 수.
fn check_save(e: &mut DocEngine, o: &[u8], what: &str, at: &[TextPos], steps: usize, out: &mut Out) {
    try_save(e, o, what, at, out);
    for _ in 0..steps {
        if !matches!(e.undo(0), Ok(Some(_))) {
            return out.bad.push(format!("{what} 되돌리기 안 됨"));
        }
    }
    match save(e) {
        Ok(b) if b == o => out.add(format!("{what} 되돌림 같음")),
        Ok(_) => out.bad.push(format!("{what} 되돌린 저장본이 다름")),
        Err(w) => out.add(format!("{what} 되돌린 저장 거절 {w}")),
    }
}

fn try_save(e: &mut DocEngine, o: &[u8], what: &str, at: &[TextPos], out: &mut Out) {
    match save(e) {
        Ok(_) => out.add(format!("{what} 저장")),
        Err(why) => {
            let mut plain = DocEngine::open(o).expect("다시 열기");
            for at in at {
                let end = to_end(plain.core_for_test(), at);
                let bold = CharProps { bold: Some(true), size: Some(1700), ..Default::default() };
                let align = ParaProps { align: Some(Align::Distribute), space_after: Some(333), ..Default::default() };
                let _ = plain.apply(&[EditCmd::FormatChars { start: at.clone(), end: end.clone(), props: bold }], 0);
                let _ = plain.apply(&[EditCmd::FormatParas { start: at.clone(), end, props: align }], 0);
            }
            match save(&mut plain) {
                Err(w) => out.add(format!("{what} 거절 {why}(값 명령도 {w})")),
                Ok(_) => {
                    out.add(format!("{what} 새 거절 {why}"));
                    out.bad.push(format!("{what} 거절 {why}: 값 명령은 저장된다"));
                }
            }
        }
    }
}

/// 밑줄·취소선·외곽선·그림자를 모두 켠 본보기(시험 문서에서 뜬다).
fn decorated() -> &'static Brush {
    static ONE: OnceLock<Brush> = OnceLock::new();
    ONE.get_or_init(|| {
        let mut core = DocumentCore::from_bytes(&bitgeul_core::testkit::format_fixture_with(true, true)).expect("열기");
        let doc = core.document_mut();
        let mut c = doc.doc_info.char_shapes[0].clone();
        c.raw_data = None;
        (c.underline_type, c.underline_shape, c.underline_color) = (UnderlineType::Bottom, 1, 0x0000_00FF);
        (c.strikethrough, c.strike_shape, c.strike_color) = (true, 0, 0x00FF_0000);
        (c.outline_type, c.shadow_type, c.shadow_color) = (1, 1, 0x00C0_C0C0);
        (c.shadow_offset_x, c.shadow_offset_y) = (10, 10);
        doc.doc_info.char_shapes.push(c);
        let id = doc.doc_info.char_shapes.len() as u32 - 1;
        let p = &mut doc.sections[0].paragraphs[1];
        p.apply_char_shape_range(0, p.text.chars().count(), id);
        let e = DocEngine::open(&core.export_hwpx_native().expect("내보내기")).expect("열기");
        let at = TextPos { section: 0, para: 1, offset: 0, cell: vec![] };
        e.copy_format(&at, &at).expect("뜨기").away()
    })
}

type Kept = (Brush, [Option<String>; 7]);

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
    let all = spots(&mut e, 40);
    let core = e.core_for_test();
    let text: Vec<TextPos> = all[0].iter().chain(&all[1]).cloned().collect();
    // 본보기: 한글과 영문 글꼴이 다른 것을 먼저, 없으면 첫 글.
    let mixed = text.iter().find(|a| {
        let f = fonts(core, ids(core, a).0);
        f[0] != f[1]
    });
    if mixed.is_some() {
        out.add("한글·영문 글꼴이 다른 본보기");
    }
    let Some(from) = mixed.or(text.first()).cloned() else {
        out.add("글 없음");
        return (out, None);
    };
    let want = ids(core, &from);
    let size = sizes(core);
    let kept = (e.copy_format(&from, &from).expect("뜨기"), fonts(core, want.0));
    // 종류마다 본보기와 모양이 다른 첫 자리.
    let goals: Vec<TextPos> = all.iter().filter_map(|v| v.iter().find(|a| ids(core, a) != want).cloned()).collect();
    let mut steps = 0;
    for at in &goals {
        let end = to_end(e.core_for_test(), at);
        let empty = at.offset == end.offset;
        let kind = format!("{}{}", if empty { "빈 " } else { "" }, if at.cell.is_empty() { "문단" } else { "칸" });
        match e.apply(&[EditCmd::PasteFormat { start: at.clone(), end: end.clone(), brush: Some(kept.0.clone()) }], 0) {
            Ok(r) => {
                steps += 1;
                out.add(format!("입힘 {kind}"));
                let core = e.core_for_test();
                let last = TextPos { offset: end.offset.saturating_sub(1), ..at.clone() };
                if ids(core, at) != want || ids(core, &last) != want {
                    out.bad.push(format!("{kind}: 모양이 본보기와 다름"));
                }
                if sizes(core) != size || !r.left_out.is_empty() || r.skipped != 0 {
                    out.bad.push(format!("{kind}: 모양이 늘거나 빠지거나 건너뜀"));
                }
            }
            Err(x) => out.bad.push(format!("{kind}: 거절 {:?}", x.code)),
        }
    }
    if steps > 0 {
        check_save(&mut e, o, "같은 문서", &goals, steps, &mut out);
    }
    // 앞 문서에서 뜬 것.
    if let (Some((brush, names)), Some(at)) = (before, text.first()) {
        let end = to_end(e.core_for_test(), at);
        let old = fonts(e.core_for_test(), ids(e.core_for_test(), at).0);
        let rev = e.revision();
        match e.apply(&[EditCmd::PasteFormat { start: at.clone(), end, brush: Some(brush.away()) }], 0) {
            Ok(r) => {
                out.add(if r.left_out.is_empty() { "다른 문서 모두 옮김" } else { "다른 문서 일부 뺌" });
                let core = e.core_for_test();
                let now = fonts(core, ids(core, at).0);
                for l in 0..7 {
                    let has = names[l].as_ref().is_some_and(|n| core.document().doc_info.font_faces.get(l).is_some_and(|f| f.iter().any(|f| f.name == *n)));
                    if now[l] != if has { names[l].clone() } else { old[l].clone() } {
                        out.bad.push(format!("다른 문서: 언어 {l}의 글꼴"));
                    }
                }
                if now != old {
                    out.add("다른 문서 글꼴 바뀜");
                }
                let steps = usize::from(r.revision != rev);
                check_save(&mut e, o, "다른 문서", std::slice::from_ref(at), steps, &mut out);
            }
            Err(x) => out.bad.push(format!("다른 문서: 거절 {:?}", x.code)),
        }
    }
    // hwpx 머리의 글자 모양에 없는 요소(밑줄, 취소선, 외곽선, 그림자)가 생기는 것.
    if let Some(at) = text.first() {
        let end = to_end(e.core_for_test(), at);
        let on = CharProps { underline: Some(true), ..Default::default() };
        let under = EditCmd::FormatChars { start: at.clone(), end: end.clone(), props: on };
        let whole = EditCmd::PasteFormat { start: at.clone(), end, brush: Some(decorated().clone()) };
        for (what, cmd) in [("밑줄 켜기", under), ("꾸민 서식", whole)] {
            let rev = e.revision();
            match e.apply(&[cmd], 0) {
                Ok(r) if r.revision == rev => out.add(format!("{what} 이미 그렇다")),
                Ok(_) if what == "꾸민 서식" => check_save(&mut e, o, what, std::slice::from_ref(at), 1, &mut out),
                Ok(_) => {
                    try_save(&mut e, o, what, std::slice::from_ref(at), &mut out);
                    if !matches!(e.undo(0), Ok(Some(_))) {
                        out.bad.push(format!("{what} 되돌리기 안 됨"));
                    }
                }
                Err(x) => out.bad.push(format!("{what}: 거절 {:?}", x.code)),
            }
        }
    }
    (out, Some(kept))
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
            Err(_) => total.add(format!("{ext} 시간 넘김")),
        }
    }
}

#[test]
#[ignore = "서식 옮기기 관문: BITGEUL_CORPUS_DIR가 있을 때 --ignored로 돌린다"]
fn brush_gate() {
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
fn brush_gate_body_on_testkit() {
    let mut before = None;
    for hwpx in [false, true] {
        let o = bitgeul_core::testkit::format_fixture_with(hwpx, true);
        let (r, kept) = run_doc(&o, before.as_ref(), 0);
        assert!(r.bad.is_empty(), "{:?}", r.bad);
        eprintln!("{:?}", r.counts);
        before = kept;
    }
}
