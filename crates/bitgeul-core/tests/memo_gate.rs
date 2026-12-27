//! 표본 전수 관문: hwpx 표본마다 열린 본문 문단에 메모를 달고(`EditCmd::AddMemo`), 제품의 저장 길로 저장하고, 다시 열고, 되돌린다.
//! 평소에는 건너뛴다.
//!
//! `BITGEUL_CORPUS_DIR=... cargo test -p bitgeul-core --all-features --test memo_gate -- --ignored --nocapture`
//!
//! - 조용히 어긋난 것이 하나라도 있으면 떨어진다: 빠진 메모, 줄 배치가 달라진 문단, 걸린 문단 말고 원본과 다른 단위, 되돌린 저장본이 받은
//!   바이트와 다름, 거절하고도 바뀐 문서. 저장이 메모 탓에 거절되는 것(`VerifyFailure::Memos`)도 그렇다.
//! - 거절은 까닭마다 센다. rhwp가 받는 문단인지 먼저 묻는 답(`FormatState.no_memo`)이 rhwp와 어긋난 수도 센다.
//! - `BITGEUL_SPOTS`(문서마다 다는 자리, 기본 1. 2부터는 표의 칸 하나도), `BITGEUL_ASK`(rhwp와 견주는 문단 수, 문서마다 20쯤), `BITGEUL_SHARD`(`몇째/몇`), `BITGEUL_GATE_ONLY`(순번, 쉼표).
//!   이름과 내용은 적지 않는다.
#![cfg(feature = "testkit")]

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use bitgeul_core::engine::DocEngine;
use bitgeul_core::preserve::hwpx::{section_paths, section_prefix, top_units};
use bitgeul_core::preserve::verify::{look_pages, look_walk, PageLook};
use bitgeul_core::preserve::{memo_walk, open_core};
use bitgeul_core::protocol::{CellStep, DocFormat, EditCmd, ErrorCode, NoMemo, TextPos};
use rhwp::model::control::{Control, Field};
use rhwp::model::paragraph::{LineSeg, Paragraph};
use rhwp::DocumentCore;

const TEXT: &str = "근거 확인 <부탁>\n둘째 줄";
const AUTHOR: &str = "검토";

type Sum = BTreeMap<String, u64>;

fn add(s: &mut Sum, k: impl Into<String>, n: usize) {
    *s.entry(k.into()).or_default() += n as u64;
}

fn para<'a>(core: &'a DocumentCore, at: &TextPos) -> &'a Paragraph {
    let mut p = &core.document().sections[at.section as usize].paragraphs[at.para as usize];
    for s in &at.cell {
        let Control::Table(t) = &p.controls[s.control as usize] else { panic!("표가 아님") };
        p = &t.cells[s.cell as usize].paragraphs[s.para as usize];
    }
    p
}

fn len(p: &Paragraph) -> usize {
    p.text.chars().count()
}

fn memos(p: &Paragraph) -> impl Iterator<Item = &Field> {
    p.controls.iter().filter_map(|c| if let Control::Field(f) = c { Some(f) } else { None }).filter(|f| f.command.starts_with("MEMO/"))
}

/// 줄마다 (그 줄이 시작하는 글자, 자리와 크기). 시작하는 칸은 메모의 표지만큼 밀리므로 글자 순번으로 본다.
fn lines(p: &Paragraph) -> Vec<(usize, LineSeg)> {
    let first = |l: &LineSeg| {
        let at = p.line_seg_text_start_of(l.text_start);
        p.char_offsets.iter().filter(|o| **o < at).count()
    };
    p.line_segs.iter().map(|l| (first(l), LineSeg { text_start: 0, ..l.clone() })).collect()
}

fn section_lines(core: &DocumentCore, section: u32) -> Vec<Vec<(usize, LineSeg)>> {
    fn go(list: &[Paragraph], out: &mut Vec<Vec<(usize, LineSeg)>>) {
        for p in list {
            out.push(lines(p));
            for c in &p.controls {
                if let Control::Table(t) = c {
                    t.cells.iter().for_each(|c| go(&c.paragraphs, out));
                }
            }
        }
    }
    let mut out = Vec::new();
    go(&core.document().sections[section as usize].paragraphs, &mut out);
    out
}

fn changed<T: PartialEq>(a: &[T], b: &[T]) -> usize {
    a.iter().zip(b).filter(|(x, y)| x != y).count() + a.len().abs_diff(b.len())
}

fn part(zip: &[u8], name: &str) -> Option<String> {
    let mut z = zip::ZipArchive::new(std::io::Cursor::new(zip)).ok()?;
    let mut out = String::new();
    std::io::Read::read_to_string(&mut z.by_name(name.trim_start_matches('/')).ok()?, &mut out).ok()?;
    Some(out)
}

/// 구역들의 단위.
fn units(file: &[u8]) -> Option<Vec<Vec<String>>> {
    let of = |path: &String| {
        let x = part(file, path)?;
        Some(top_units(&x, &section_prefix(&x).ok()?).ok()?.into_iter().map(|r| x[r].to_string()).collect())
    };
    section_paths(file).ok()?.iter().map(of).collect()
}

/// 까닭의 이름만(안의 값은 적지 않는다): `Merge(InnerConflict("…"))`이면 `Merge InnerConflict`.
fn name(x: &impl std::fmt::Debug) -> String {
    let x = format!("{x:?}");
    x.split(|c: char| !c.is_alphanumeric()).filter(|w| w.starts_with(|c: char| c.is_ascii_uppercase())).take(2).collect::<Vec<_>>().join(" ")
}

fn print_of(core: &DocumentCore) -> u64 {
    struct Hasher(std::collections::hash_map::DefaultHasher);
    impl std::fmt::Write for Hasher {
        fn write_str(&mut self, s: &str) -> std::fmt::Result {
            std::hash::Hasher::write(&mut self.0, s.as_bytes());
            Ok(())
        }
    }
    let mut h = Hasher(Default::default());
    for s in &core.document().sections {
        write!(h, "{:?}", s.paragraphs).expect("적기");
    }
    std::hash::Hasher::finish(&h.0)
}

fn ms(t: Instant) -> f64 {
    t.elapsed().as_secs_f64() * 1000.0
}

/// 고를 범위(`memo_measure.rs`와 같다): 여러 줄이면 둘째 줄 첫 글자부터 셋째 줄 안까지, 아니면 `kind`에 따라 앞이나 끝.
fn range(p: &Paragraph, kind: usize) -> (usize, usize) {
    let n = len(p);
    let line = |i: usize| p.line_segs.get(i).map(|_| p.char_offsets.partition_point(|&o| o < p.line_seg_text_start(i)));
    match (kind, line(1).filter(|&a| a > 0 && a < n)) {
        (0, _) => (0, n.min(3)),
        (1, Some(a)) => (a, line(2).map_or(n, |b| (b + 1).min(n)).max(a + 1)),
        (_, Some(a)) => (a - 1, n),
        _ => (n - 1, n),
    }
}

#[derive(Default)]
struct Doc {
    sum: Sum,
    note: String,
    pages: u32,
    /// ms: 넣기 전체, 그 가운데 앞뒤 글자 견줌(엔진이 보는 쪽들을 다시 재 본 것), 구역을 모두 보면 드는 견줌.
    times: Vec<[f64; 3]>,
}

/// 달기 전의 줄 배치와 글자 자리.
struct Was {
    lines: Vec<Vec<(usize, LineSeg)>>,
    look: Vec<PageLook>,
}

struct Case {
    o: Vec<u8>,
    units: Option<Vec<Vec<String>>>,
    memos: u32,
}

fn try_one(e: &mut DocEngine, c: &Case, at: &TextPos, kind: usize, d: &mut Doc) {
    let tag = if at.cell.is_empty() { "본문" } else { "칸" };
    let s = &mut d.sum;
    let (a, b) = range(para(e.core_for_test(), at), kind);
    let (start, end) = (TextPos { offset: a as u32, ..at.clone() }, TextPos { offset: b as u32, ..at.clone() });
    let quote: String = para(e.core_for_test(), at).text.chars().skip(a).take(b - a).collect();
    if e.format_state(&start, &end).expect("서식").no_memo == Some(NoMemo::Taken) {
        return add(s, format!("{tag}: 이미 메모가 있는 글"), 1);
    }
    add(s, format!("{tag}: 달아 본 자리"), 1);
    let lines = section_lines(e.core_for_test(), at.section);
    let (print, revision) = (print_of(e.core_for_test()), e.revision());
    let pages = e.memo_pages_for_test(at);
    let near = |e: &mut DocEngine| {
        let t = Instant::now();
        look_pages(e.core_mut_for_test(), &pages);
        ms(t)
    };
    let mut nearby = near(e);
    let t = Instant::now();
    let look = look_walk(e.core_mut_for_test(), &[at.section]);
    let mut looked = ms(t);
    let was = Was { lines, look };
    let cmd = EditCmd::AddMemo { start: start.clone(), end: end.clone(), text: TEXT.into(), author: AUTHOR.into(), time: None };
    let t = Instant::now();
    let done = e.apply(&[cmd], 1_800_000_000_000);
    let whole = ms(t);
    let undone_right = |e: &mut DocEngine, s: &mut Sum, note: &mut String, what: &str| {
        let out = e.export_for_save().ok().and_then(|x| x.merged().ok());
        let same = out.as_ref() == Some(&c.o);
        add(s, format!("!! {what} 저장본이 받은 바이트와 다름"), usize::from(!same));
        if !same {
            let _ = write!(note, " [{at:?} {a}~{b}: {what} 바이트 다름]");
        }
    };
    if let Err(x) = done {
        // 달 수 있다고 답한 자리의 거절은 둘뿐이다: 글자가 움직이거나, 파일에 줄이 없는 문단의 줄이 다시 열 때 달라진다.
        let own = para(e.core_for_test(), at).line_segs.iter().any(|l| l.tag & LineSeg::TAG_IMPLEMENTATION_PROPERTY != 0);
        let why = match x.code {
            ErrorCode::PartLocked if own => "글자가 움직임(파일에 줄이 없는 문단)".to_string(),
            ErrorCode::PartLocked => "글자가 움직임".to_string(),
            code => format!("{code:?}"),
        };
        add(s, format!("{tag}: 거절 {why}"), 1);
        let _ = write!(d.note, " [{at:?} {a}~{b}: 거절 {why}]");
        add(s, "!! 거절하고도 바뀐 문서", usize::from(print != print_of(e.core_for_test()) || revision != e.revision()));
        let again = look_walk(e.core_mut_for_test(), &[at.section]);
        add(s, "!! 거절한 뒤 글자 자리가 다름", usize::from(again != was.look));
        // 파일에 줄이 없는 문단의 거절은 엔진과 따로 잰다: rhwp로 넣은 것도, 그것을 저장해 다시 연 것도 그대로면 지나친 거절이다.
        if own {
            let mut raw = open_core(&c.o).expect("한 번 열린 문서");
            let (p, x) = (at.para as usize, at.section as usize);
            let path: Vec<_> = at.cell.iter().map(|s| (s.control as usize, s.cell as usize, s.para as usize)).collect();
            let put = if path.is_empty() { raw.insert_memo_at(x, p, a, b, "", TEXT) } else { raw.insert_memo_by_path(x, p, &path, a, b, "", TEXT) };
            put.expect("rhwp 넣기");
            let still = look_walk(&mut raw, &[at.section]) == was.look;
            let kept = raw.export_hwpx_native().ok().and_then(|x| open_core(&x).ok()).is_some_and(|mut x| look_walk(&mut x, &[at.section]) == was.look);
            add(s, "!! 움직이지 않는데 거절함", usize::from(still && kept));
        }
        // 메모 없이 다시 짜기만 해도 움직이는 자리인가(그렇다면 메모 탓이 아니다).
        e.core_mut_for_test().refresh_section_native(at.section as usize).expect("다시 짜기");
        let refreshed = look_walk(e.core_mut_for_test(), &[at.section]);
        add(s, format!("{tag}: 거절한 자리 가운데 다시 짜기만 해도 움직임"), usize::from(refreshed != was.look));
        return undone_right(e, s, &mut d.note, "거절한 뒤");
    }
    nearby += near(e);
    let t = Instant::now();
    let now = look_walk(e.core_mut_for_test(), &[at.section]);
    looked += ms(t);
    d.times.push([whole, nearby, looked]);
    // 엔진은 걸린 쪽 둘레만 본다. 구역 전체도 그대로여야 한다.
    add(s, "!! 단 뒤 글자 자리가 다름", usize::from(now != was.look));
    add(s, "!! 줄 배치가 달라진 문단", changed(&section_lines(e.core_for_test(), at.section), &was.lines));
    let refused = match keep(e) {
        Err(why) => {
            add(s, format!("{tag}: 저장 거절 {why}"), 1);
            add(s, "!! 메모 탓에 거절된 저장(Memos)", usize::from(why.contains("Memos")));
            let _ = write!(d.note, " [{at:?} {a}~{b}: {why}]");
            Some(why)
        }
        Ok(out) => {
            add(s, format!("{tag}: 달고 저장함"), 1);
            saved(&out, c, at, (&start, &end), &quote, &was, s, &mut d.note);
            None
        }
    };
    e.undo(0).expect("되돌리기");
    add(s, "!! 되돌린 뒤 줄 배치가 다른 문단", changed(&section_lines(e.core_for_test(), at.section), &was.lines));
    undone_right(e, s, &mut d.note, "되돌린 뒤");
    // 저장이 거절된 자리는 글 한 자를 넣어도 같은 까닭으로 거절되는가(그렇다면 메모 탓이 아니다).
    if let Some(why) = refused {
        let same = e.apply(&[EditCmd::InsertText { at: start, text: "가".into() }], 0).is_ok() && keep(e) == Err(why);
        add(s, format!("{tag}: 저장이 거절된 자리 가운데 글을 넣어도 같은 거절"), usize::from(same));
        add(s, "!! 메모를 달 때만 거절되는 저장", usize::from(!same));
    }
}

/// 제품의 저장 길로 만든 저장본, 또는 거절 까닭의 이름.
fn keep(e: &mut DocEngine) -> Result<Vec<u8>, String> {
    let snap = e.export_for_save().map_err(|x| format!("내보내기 {:?}", x.code))?;
    let out = snap.merged().map_err(|x| name(&x))?;
    snap.check(&out).map_err(|x| name(&x))?;
    Ok(out)
}

/// 저장본: 메모가 글·이름·걸린 글까지 그대로 있고, 줄이 그대로이고, 걸린 단위 말고는 원본이다.
#[allow(clippy::too_many_arguments)]
fn saved(out: &[u8], c: &Case, at: &TextPos, (start, end): (&TextPos, &TextPos), quote: &str, was: &Was, s: &mut Sum, note: &mut String) {
    let before: Sum = s.clone();
    let mut again = DocEngine::open(out).expect("저장본 다시 열기");
    let list = again.memos().expect("메모");
    let field = memos(para(again.core_for_test(), at)).find(|f| {
        let text: Vec<&str> = f.memo_paragraphs.iter().map(|q| q.text.as_str()).collect();
        text.join("\n") == TEXT && f.command.ends_with(&format!("/{AUTHOR}/\\;;"))
    });
    add(s, "!! 조용히 빠진 메모", usize::from(field.is_none() || list.total != c.memos + 1));
    if list.total <= 500 {
        let cut: String = quote.chars().take(200).collect();
        let here = |m: &bitgeul_core::protocol::Memo| {
            m.start.as_ref() == Some(start) && m.end.as_ref() == Some(end) && m.text == TEXT && m.author == AUTHOR && m.quote.starts_with(&cut)
        };
        add(s, "!! 목록에 자리나 글이 다른 메모", usize::from(!list.memos.iter().any(here)));
    }
    // 파일에 줄이 없는 칸의 폭 값은 rhwp가 여는 차례에 따라 다르게 잰다. 메모 없이 내보내 다시 연 것도 똑같이 달라진 문단은 따로 센다.
    let now = section_lines(again.core_for_test(), at.section);
    let far = changed(&now, &was.lines);
    let resaved = (far > 0).then(|| open_core(&open_core(&c.o).ok()?.export_hwpx_native().ok()?).ok()).flatten();
    let resaved = resaved.map(|r| section_lines(&r, at.section));
    let own = resaved.filter(|r| r.len() == now.len() && now.len() == was.lines.len()).map_or(far, |r| {
        now.iter().zip(&was.lines).zip(&r).filter(|((now, was), r)| now != was && now != r).count()
    });
    add(s, "!! 다시 연 저장본에서 줄 배치가 달라진 문단", own);
    add(s, "메모 없이 다시 저장해도 줄 배치가 똑같이 달라지는 문단", far - own);
    add(s, "!! 다시 연 저장본에서 글자 자리가 다름", usize::from(look_walk(again.core_mut_for_test(), &[at.section]) != was.look));
    match (&c.units, units(out)) {
        (Some(o), Some(x)) => {
            for (k, (o, x)) in o.iter().zip(&x).enumerate() {
                add(s, "!! 단위 수가 다름", usize::from(o.len() != x.len()));
                let other = |i: usize| (k, i) != (at.section as usize, at.para as usize);
                let n = o.iter().zip(x).enumerate().filter(|(i, (a, b))| other(*i) && a != b).count();
                add(s, "!! 걸린 문단 말고 원본과 다른 단위", n);
            }
        }
        _ => add(s, "단위로 나누지 못한 문서", 1),
    }
    let head = |b: &[u8]| part(b, "Contents/header.xml");
    add(s, "!! 머리 정보가 다름", usize::from(head(out) != head(&c.o)));
    for (k, n) in s.iter().filter(|(k, n)| k.starts_with("!!") && before.get(*k).copied().unwrap_or(0) < **n) {
        let _ = write!(note, " [{at:?}: {k} {n}]");
    }
}

fn run_doc(bytes: Vec<u8>, spots: usize) -> Doc {
    let mut d = Doc::default();
    let mut e = match DocEngine::open(&bytes) {
        Ok(e) => e,
        Err(x) => {
            add(&mut d.sum, format!("문서: 열리지 않음 {:?}", x.code), 1);
            return d;
        }
    };
    d.pages = e.page_count();
    if e.format() != DocFormat::Hwpx {
        add(&mut d.sum, "문서: hwpx가 아님", 1);
        return d;
    }
    if !e.editability().editable || e.ensure_base_for_test().is_err() {
        add(&mut d.sum, "문서: 보기만", 1);
        return d;
    }
    add(&mut d.sum, "문서: 고칠 수 있음", 1);
    // 먼저 묻는 답과 rhwp의 답. 큰 구역을 문단마다 다시 짜지 않게, 물을 최상위 문단 하나만 남긴 문서에 넣어 본다.
    let mut asked = open_core(&bytes).expect("한 번 열린 문서");
    asked.document_mut().sections.truncate(1);
    asked.begin_batch_native().expect("묶음");
    let (mut body, mut cells) = (Vec::new(), Vec::new());
    let mut all: Vec<TextPos> = Vec::new();
    for (section, x) in e.core_for_test().document().sections.iter().enumerate() {
        for (p, host) in x.paragraphs.iter().enumerate() {
            let at = TextPos { section: section as u32, para: p as u32, offset: 0, cell: vec![] };
            for (control, c) in host.controls.iter().enumerate() {
                let Control::Table(t) = c else { continue };
                for (cell, k) in t.cells.iter().enumerate() {
                    for (q, _) in k.paragraphs.iter().enumerate().filter(|(_, q)| len(q) > 0) {
                        let step = CellStep { control: control as u32, cell: cell as u32, para: q as u32 };
                        all.push(TextPos { cell: vec![step], ..at.clone() });
                    }
                }
            }
            if len(host) > 0 {
                all.push(at);
            }
        }
    }
    let every = all.len().div_ceil(env("BITGEUL_ASK", 20)).max(1);
    for (i, at) in all.iter().enumerate() {
        if i % every != 0 && !at.cell.is_empty() && spots < 2 {
            continue;
        }
        let end = TextPos { offset: len(para(e.core_for_test(), at)) as u32, ..at.clone() };
        let why = e.format_state(at, &end).expect("서식").no_memo;
        let tag = if at.cell.is_empty() { "본문" } else { "칸" };
        add(&mut d.sum, format!("물음 {tag}: {}", why.map_or("됨".to_string(), |w| format!("{w:?}"))), 1);
        if why.is_none() {
            (if at.cell.is_empty() { &mut body } else { &mut cells }).push(at.clone());
        }
        if i % every == 0 && why != Some(NoMemo::Place) {
            let n = end.offset as usize;
            let top = e.core_for_test().document().sections[at.section as usize].paragraphs[at.para as usize].clone();
            asked.document_mut().sections[0].paragraphs = vec![top];
            let path: Vec<_> = at.cell.iter().map(|c| (c.control as usize, c.cell as usize, c.para as usize)).collect();
            let put = if path.is_empty() { asked.insert_memo_at(0, 0, 0, n, "", "글") } else { asked.insert_memo_by_path(0, 0, &path, 0, n, "", "글") };
            let open = {
                let base = e.base_for_test().expect("기준");
                base.unit_open(at.section, at.para)
            };
            // 형광펜 표지가 든 문단은 rhwp가 넣기는 하지만 저장본에서 자리를 잘못 읽는다. 그래서 막은 것이 맞다.
            let pens = why == Some(NoMemo::Locked) && !para(e.core_for_test(), at).markpen_marks.is_empty();
            add(&mut d.sum, "물음: 형광펜 표지가 있어 막은 문단", usize::from(open && put.is_ok() && pens));
            // 겹친 글은 rhwp가 겹침을 먼저 본다. 잠긴 문단은 rhwp의 답과 상관없다.
            let wrong = match why {
                None | Some(NoMemo::Taken) => put.is_ok() != why.is_none(),
                _ => open && put.is_ok() && !pens,
            };
            add(&mut d.sum, "물음: rhwp와 견줌", 1);
            add(&mut d.sum, "!! 먼저 묻는 답이 rhwp와 어긋남", usize::from(wrong));
            // 된다고 답한 문단은 저장본에서도 rhwp가 메모의 자리와 글을 그대로 읽어야 한다. 아니면 달고 나서 저장이 막힌다.
            if why.is_none() && put.is_ok() {
                let back = asked.export_hwpx_native().ok().and_then(|x| open_core(&x).ok()).map(|c| memo_walk(&c));
                let far = back.as_ref() != Some(&memo_walk(&asked));
                add(&mut d.sum, "물음: 한 문단 문서로 다시 열어 봄", 1);
                add(&mut d.sum, "!! 다시 열면 메모가 달라지는 문단", usize::from(far));
                if far {
                    let _ = write!(d.note, " [{at:?}: 다시 열면 메모가 달라짐]");
                }
            }
        }
    }
    drop(asked);
    if body.is_empty() {
        add(&mut d.sum, "문서: 달 수 있는 본문 문단이 없음", 1);
    }
    let c = Case { units: units(&bytes), memos: e.memos().expect("메모").total, o: bytes };
    let long: Vec<&TextPos> = body.iter().filter(|a| para(e.core_for_test(), a).line_segs.len() > 2).collect();
    let picks = [body.first(), long.get(long.len() / 2).copied(), body.last(), body.get(body.len() / 2)];
    let mut chosen: Vec<TextPos> = Vec::new();
    for x in picks.into_iter().flatten() {
        if !chosen.contains(x) {
            chosen.push(x.clone());
        }
    }
    // 하나만 달면 가운데 문단에, 여럿이면 `memo_measure.rs`와 같은 차례로 단다.
    if spots == 1 {
        chosen = body.get(body.len() / 2).into_iter().cloned().collect();
    }
    chosen.truncate(spots);
    let kinds: Vec<usize> = if spots == 1 { vec![1] } else { (0..chosen.len()).collect() };
    for (at, kind) in chosen.iter().zip(kinds) {
        try_one(&mut e, &c, at, kind, &mut d);
    }
    if spots > 1 {
        let tall = cells.iter().find(|a| para(e.core_for_test(), a).line_segs.len() > 1).or(cells.first()).cloned();
        if let Some(at) = tall {
            try_one(&mut e, &c, &at, 1, &mut d);
        }
    }
    d
}

fn collect(dir: &Path, out: &mut Vec<PathBuf>) {
    for p in std::fs::read_dir(dir).into_iter().flatten().flatten().map(|f| f.path()) {
        if p.is_dir() {
            collect(&p, out);
        } else if p.extension().is_some_and(|e| e.eq_ignore_ascii_case("hwpx")) {
            out.push(p);
        }
    }
}

fn env(key: &str, other: usize) -> usize {
    std::env::var(key).ok().and_then(|v| v.parse().ok()).unwrap_or(other)
}

#[test]
#[ignore = "표본: BITGEUL_CORPUS_DIR가 있을 때 --ignored로 돌린다"]
fn every_hwpx_sample_takes_a_memo() {
    let Some(dir) = std::env::var_os("BITGEUL_CORPUS_DIR") else { return eprintln!("BITGEUL_CORPUS_DIR 없음: 건너뜀") };
    let (secs, spots) = (env("BITGEUL_CORPUS_DOC_SECS", 600) as u64, env("BITGEUL_SPOTS", 1));
    let mut files = Vec::new();
    collect(Path::new(&dir), &mut files);
    files.sort();
    let only: Vec<usize> = std::env::var("BITGEUL_GATE_ONLY").unwrap_or_default().split(',').filter_map(|v| v.trim().parse().ok()).collect();
    let shard = std::env::var("BITGEUL_SHARD").ok().and_then(|v| v.split_once('/').and_then(|(a, b)| Some((a.parse().ok()?, b.parse().ok()?))));
    let (k, n): (usize, usize) = shard.unwrap_or((0, 1));
    let mut sum = Sum::new();
    for (i, f) in files.iter().enumerate().filter(|(i, _)| if only.is_empty() { i % n == k } else { only.contains(i) }) {
        let bytes = std::fs::read(f).expect("읽기");
        let (tx, rx) = std::sync::mpsc::channel();
        let work = std::thread::Builder::new().stack_size(bitgeul_core::session::WORKER_STACK_BYTES).spawn(move || {
            let _ = tx.send(run_doc(bytes, spots));
        });
        let work = work.expect("스레드");
        let t = Instant::now();
        match rx.recv_timeout(Duration::from_secs(secs)) {
            Ok(d) => {
                let times: Vec<String> = d.times.iter().map(|t| format!("{:.0}/{:.0}/{:.0}", t[0], t[1], t[2])).collect();
                eprintln!("hwpx {i} {}쪽 {:.0}ms 시간 {}{}", d.pages, ms(t), times.join(" "), d.note);
                d.sum.into_iter().for_each(|(k, n)| *sum.entry(k).or_default() += n);
            }
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {
                add(&mut sum, "문서: 시간 초과", 1);
                eprintln!("hwpx {i} 시간 초과");
            }
            Err(_) => {
                add(&mut sum, "!! 패닉", 1);
                eprintln!("hwpx {i} 패닉 {}", work.join().is_err());
            }
        }
    }
    sum.iter().for_each(|(k, n)| println!("==== {k}: {n}"));
    let bad: Vec<_> = sum.iter().filter(|(k, n)| k.starts_with("!!") && **n > 0).collect();
    assert!(bad.is_empty(), "{bad:?}");
}
