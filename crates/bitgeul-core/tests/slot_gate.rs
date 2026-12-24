//! 누름틀 관문: 표본에서 한 문단 안의 누름틀이 얼마나 열려 있는지 세고, 열린 틀에 글을 치고 지우고 되돌려 저장해 본다.
//!
//! `BITGEUL_CORPUS_DIR=<폴더> cargo test -p bitgeul-core --all-features --test slot_gate -- --ignored --nocapture`
//!
//! 환경 변수: `BITGEUL_CORPUS_DIR`(없으면 바로 통과), `BITGEUL_CORPUS_SKIP`(앞에서 N개 건너뜀), `BITGEUL_CORPUS_LIMIT`
//! (N개만), `BITGEUL_CORPUS_SHARD`(`i/n`: 순번 % n == i만), `BITGEUL_CORPUS_ONLY`(쉼표로 이은 순번만),
//! `BITGEUL_CORPUS_DOC_SECS`(문서 하나 시간 한도, 기본 300초), `BITGEUL_SLOT_PICK`(문서마다 해 볼 틀의 수, 기본 8),
//! `BITGEUL_SLOT_COUNT_ONLY`(있으면 세기만 한다). 시간을 넘긴 문서는 그때까지 해 본 것만 센다.
//!
//! 남의 문서이므로 이름·경로·내용을 찍지 않는다. 순번(정렬한 경로 순)과 숫자만 찍는다.
//!
//! 문서마다 먼저 고치지 않은 채 저장해 본다(받은 파일과 같아야 한다). 시나리오마다 새 엔진이고 잠금 검사는 켠 채다. 틀마다:
//! - 이어 치기: "가"와 "나"를 따로 넣으면 둘 다 틀 안에 있는가, 저장되는가, 저장본에서도 그런가, 모두 되돌린 저장본이 받은 파일과 같은가.
//! - 조합 취소: 조합하다 비운 저장본이 받은 파일과 같은가.
//! - 지우기: 틀의 글을 모두 지울 수 있는가(빈 틀이면 한 글자 넣고), 저장되는가(빈 틀이었으면 받은 모습인가), 되돌리면 받은 파일과 같은가.
//! - 앞글만: 틀 밖의 앞글만 고친 저장본에서 안내문의 글자 모양이 그대로인가.
#![cfg(feature = "testkit")]

use std::collections::BTreeMap;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use bitgeul_core::engine::save::Refusal;
use bitgeul_core::engine::DocEngine;
use bitgeul_core::preserve::{Need, PreserveError};
use bitgeul_core::protocol::{CellStep, EditCmd, ErrorCode, TextPos};
use rhwp::model::control::{Control, Field, FieldType};
use rhwp::model::paragraph::Paragraph;
use rhwp::DocumentCore;

const DONE: &str = "됨";
const SCENARIOS: [&str; 4] = ["이어 치기", "조합 취소", "지우기", "앞글만"];

fn env_usize(name: &str) -> Option<usize> {
    std::env::var(name).ok().and_then(|v| v.parse().ok())
}

fn collect(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    for p in rd.flatten().map(|e| e.path()) {
        if p.is_dir() {
            collect(&p, out);
        } else if p.extension().is_some_and(|e| e.eq_ignore_ascii_case("hwp") || e.eq_ignore_ascii_case("hwpx")) {
            out.push(p);
        }
    }
}

/// 파일을 열지 않고 누름틀이 있을 만한지 본다(없는 문서가 대부분이라 여는 시간을 아낀다). 모르면 참이다.
fn may_have_slots(o: &[u8]) -> bool {
    let has = |b: &[u8], what: &[u8]| b.windows(what.len()).any(|w| w == what);
    if let Ok(mut zip) = zip::ZipArchive::new(std::io::Cursor::new(o)) {
        return (0..zip.len()).any(|i| {
            let mut b = Vec::new();
            zip.by_index(i).is_ok_and(|mut f| f.name().is_ok_and(|n| n.ends_with(".xml")) && f.read_to_end(&mut b).is_ok()) && has(&b, b"CLICK_HERE")
        });
    }
    let Ok(mut file) = cfb::CompoundFile::open(std::io::Cursor::new(o)) else { return true };
    let paths: Vec<PathBuf> = file.walk().filter(|e| e.is_stream()).map(|e| e.path().to_path_buf()).collect();
    paths.iter().filter(|p| p.starts_with("/BodyText")).any(|p| {
        let mut raw = Vec::new();
        if !file.open_stream(p).is_ok_and(|mut s| s.read_to_end(&mut raw).is_ok()) {
            return true;
        }
        let mut out = Vec::new();
        let ok = flate2::read::DeflateDecoder::new(&raw[..]).read_to_end(&mut out).is_ok();
        has(&raw, b"klc%") || !ok || has(&out, b"klc%")
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum State {
    /// 채우지 않았고 안내문이 보인다.
    Guide,
    Filled,
    /// 비었고 안내문도 없다.
    Bare,
    /// 비었고 표 따위만 들었다.
    Holds,
}

#[derive(Debug, Clone)]
struct Slot {
    pos: TextPos,
    control: usize,
    state: State,
    place: &'static str,
    /// 틀의 글 `[a, b)`와 문단 글자 수.
    span: (usize, usize),
    len: usize,
}

fn click_here(c: &Control) -> Option<&Field> {
    match c {
        Control::Field(f) if f.field_type == FieldType::ClickHere => Some(f),
        _ => None,
    }
}

/// 문단들 안의 누름틀을 문서 차례로. `spread`는 한 문단에서 끝나지 않는 것의 수.
fn walk(paras: &[Paragraph], at: &TextPos, place: &'static str, out: &mut Vec<Slot>, spread: &mut usize) {
    for (i, p) in paras.iter().enumerate() {
        let mut pos = at.clone();
        match pos.cell.last_mut() {
            Some(s) => s.para = i as u32,
            None => pos.para = i as u32,
        }
        for (k, c) in p.controls.iter().enumerate() {
            if let Some(f) = click_here(c) {
                let Some(r) = p.field_ranges.iter().find(|r| r.control_idx == k) else {
                    *spread += 1;
                    continue;
                };
                let state = match (r.start_char_idx < r.end_char_idx, r.inner_slot_count > 0, &f.guide_residue) {
                    (true, ..) => State::Filled,
                    (_, true, _) => State::Holds,
                    (_, _, Some(g)) if !f.is_dirty() && !g.text.is_empty() => State::Guide,
                    _ => State::Bare,
                };
                let span = (r.start_char_idx, r.end_char_idx);
                let pos = TextPos { offset: span.0 as u32, ..pos.clone() };
                out.push(Slot { pos, control: k, state, place, span, len: p.text.chars().count() });
            }
            let mut inside = |cell: usize, inner: &[Paragraph], place: &'static str| {
                let mut pos = pos.clone();
                pos.cell.push(CellStep { control: k as u32, cell: cell as u32, para: 0 });
                walk(inner, &pos, place, out, spread);
            };
            match c {
                Control::Table(t) => {
                    let place = match place {
                        "본문" => "칸",
                        "글상자" | "글상자 칸" => "글상자 칸",
                        "칸" | "겹친 칸" => "겹친 칸",
                        other => other,
                    };
                    t.cells.iter().enumerate().for_each(|(i, c)| inside(i, &c.paragraphs, place));
                }
                Control::Shape(s) => {
                    for b in 0..s.textbox_shape_count() {
                        if let Some(t) = s.textbox_shape_at(b).and_then(|s| s.drawing()?.text_box.as_ref()) {
                            inside(b, &t.paragraphs, if place == "본문" { "글상자" } else { "깊은 글상자" });
                        }
                    }
                }
                Control::Header(h) => inside(0, &h.paragraphs, "머리말"),
                Control::Footer(h) => inside(0, &h.paragraphs, "꼬리말"),
                Control::Footnote(n) => inside(0, &n.paragraphs, "각주"),
                Control::Endnote(n) => inside(0, &n.paragraphs, "미주"),
                _ => {}
            }
        }
    }
}

fn slots(core: &DocumentCore) -> (Vec<Slot>, usize) {
    let (mut out, mut spread) = (Vec::new(), 0);
    for (s, sec) in core.document().sections.iter().enumerate() {
        let at = TextPos { section: s as u32, para: 0, offset: 0, cell: Vec::new() };
        walk(&sec.paragraphs, &at, "본문", &mut out, &mut spread);
    }
    (out, spread)
}

/// 그 자리의 누름틀.
fn again(core: &DocumentCore, s: &Slot) -> Option<Slot> {
    let same = |x: &Slot| x.control == s.control && TextPos { offset: 0, ..x.pos.clone() } == TextPos { offset: 0, ..s.pos.clone() };
    slots(core).0.into_iter().find(same)
}

fn para_at<'a>(core: &'a DocumentCore, pos: &TextPos) -> Option<&'a Paragraph> {
    let mut p = core.document().sections.get(pos.section as usize)?.paragraphs.get(pos.para as usize)?;
    for s in &pos.cell {
        let inner = match p.controls.get(s.control as usize)? {
            Control::Table(t) => &t.cells.get(s.cell as usize)?.paragraphs,
            Control::Shape(b) => &b.textbox_shape_at(s.cell as usize)?.drawing()?.text_box.as_ref()?.paragraphs,
            Control::Header(h) => &h.paragraphs,
            Control::Footer(h) => &h.paragraphs,
            Control::Footnote(n) => &n.paragraphs,
            Control::Endnote(n) => &n.paragraphs,
            _ => return None,
        };
        p = inner.get(s.para as usize)?;
    }
    Some(p)
}

/// 틀의 지금 글.
fn value(core: &DocumentCore, s: &Slot) -> Option<String> {
    let (now, p) = (again(core, s)?, para_at(core, &s.pos)?);
    Some(p.text.chars().skip(now.span.0).take(now.span.1 - now.span.0).collect())
}

/// 안내문의 글자 모양 값(번호가 아니라 풀어 낸 것).
fn guide_look(core: &DocumentCore, s: &Slot) -> Option<String> {
    let g = click_here(para_at(core, &s.pos)?.controls.get(s.control)?)?.guide_residue.as_ref()?;
    let c = core.document().doc_info.char_shapes.get(g.char_shape_id as usize)?;
    Some(format!("{} {} {} {:?}", c.base_size, c.bold, c.italic, c.text_color))
}

fn refused(r: &Refusal) -> String {
    match r {
        Refusal::Merge(PreserveError::InnerConflict { why, .. }) => format!("병합 {why}"),
        Refusal::Merge(e) => format!("병합 {}", format!("{e:?}").split([' ', '(', '{']).next().unwrap_or("")),
        Refusal::Units(e) => format!("단위 {}", format!("{e:?}").split([' ', '{']).next().unwrap_or("")),
        Refusal::Saved(e) => format!("검증 {}", format!("{e:?}").split([' ', '{']).next().unwrap_or("")),
    }
}

/// 제품과 같은 길로 저장한다. 거절되면 까닭.
fn save(e: &mut DocEngine) -> Result<Vec<u8>, String> {
    let snap = e.export_for_save().map_err(|e| format!("내보내기 {:?}", e.code))?;
    let out = snap.merged().map_err(|r| refused(&r))?;
    snap.check(&out).map_err(|r| refused(&r))?;
    Ok(out)
}

fn run(e: &mut DocEngine, at: usize, cmd: EditCmd) -> Result<(), String> {
    match e.apply(&[cmd], at as u64 * 10) {
        Ok(_) => Ok(()),
        Err(err) if err.code == ErrorCode::PartLocked => Err("잠김".into()),
        Err(err) => Err(format!("고침 거절 {:?}", err.code)),
    }
}

fn undone(e: &mut DocEngine, o: &[u8]) -> Result<(), String> {
    for _ in 0..8 {
        if e.undo(1_000_000).map_err(|e| format!("되돌리기 {:?}", e.code))?.is_none() {
            break;
        }
    }
    same(e, o, "되돌린 저장본이 다름")
}

fn same(e: &mut DocEngine, o: &[u8], why: &str) -> Result<(), String> {
    match save(e) {
        Ok(out) if out == o => Ok(()),
        Ok(_) => Err(why.into()),
        Err(r) => Err(format!("{why}: {r}")),
    }
}

/// 비운 저장본: 글자 모양 구간과 안내문이 받은 문서와 같은가(줄 배치는 고친 문단이라 새로 잰 값이다).
fn emptied(e: &mut DocEngine, o: &[u8], s: &Slot) -> Result<(), String> {
    let look = |b: &[u8]| {
        let e = DocEngine::open(b).map_err(|_| "못 엶".to_string())?;
        let runs: Option<Vec<_>> = para_at(e.core_for_test(), &s.pos).map(|p| p.char_shapes.iter().map(|c| (c.start_pos, c.char_shape_id)).collect());
        Ok::<_, String>((value(e.core_for_test(), s), guide_look(e.core_for_test(), s), runs))
    };
    match look(&save(e)?)? == look(o)? {
        true => Ok(()),
        false => Err("비운 저장본이 다름".into()),
    }
}

/// 시나리오 하나. 첫 답은 고친 저장본까지, 둘째 답은 되돌린(비운) 저장본.
fn attempt(o: &[u8], s: &Slot, scenario: usize) -> Vec<(&'static str, String)> {
    let mut e = match DocEngine::open(o) {
        Ok(e) => e,
        Err(_) => return vec![("열기", "못 엶".into())],
    };
    let at = |offset: usize| TextPos { offset: offset as u32, ..s.pos.clone() };
    let put = |offset: usize, text: &str| EditCmd::InsertText { at: at(offset), text: text.into() };
    let word = |r: Result<(), String>| r.map_or_else(|why| why, |()| DONE.to_string());
    let old = value(e.core_for_test(), s).unwrap_or_default();
    match scenario {
        0 => {
            let end = s.span.1;
            for (i, t) in ["가", "나"].into_iter().enumerate() {
                if let Err(why) = run(&mut e, i, put(end + i, t)) {
                    return vec![("치기", why)];
                }
            }
            let want = format!("{old}가나");
            let inside = value(e.core_for_test(), s) == Some(want.clone());
            let saved = save(&mut e).and_then(|out| {
                let again = DocEngine::open(&out).map_err(|_| "못 엶".to_string())?;
                match value(again.core_for_test(), s) == Some(want) {
                    true => Ok(()),
                    false => Err("저장본의 틀 밖".into()),
                }
            });
            vec![
                ("틀 안", if inside { DONE.into() } else { "틀 밖".into() }),
                ("저장", word(saved)),
                ("되돌림", word(undone(&mut e, o))),
            ]
        }
        1 => {
            for t in ["ㄱ", "가", ""] {
                if let Err(err) = e.compose(&at(s.span.1), t) {
                    return vec![("조합", format!("거절 {:?}", err.code))];
                }
            }
            vec![("취소", word(same(&mut e, o, "취소한 저장본이 다름")))]
        }
        2 => {
            let mut span = s.span;
            if span.0 == span.1 {
                if let Err(why) = run(&mut e, 0, put(span.0, "가")) {
                    return vec![("치기", why)];
                }
                span.1 += 1;
            }
            if let Err(why) = run(&mut e, 1_000, EditCmd::DeleteRange { from: at(span.0), to: at(span.1) }) {
                return vec![("지우기", why)];
            }
            let mut out = vec![("지우기", DONE.to_string())];
            out.push(match s.span.0 == s.span.1 {
                true => ("저장", word(emptied(&mut e, o, s))),
                false => ("저장", word(save(&mut e).map(drop))),
            });
            out.push(("되돌림", word(undone(&mut e, o))));
            out
        }
        _ => {
            if s.span.0 == 0 || s.state != State::Guide {
                return Vec::new();
            }
            let look = guide_look(e.core_for_test(), s);
            if let Err(why) = run(&mut e, 0, put(0, "가")) {
                return vec![("치기", why)];
            }
            let kept = save(&mut e).and_then(|out| {
                let again = DocEngine::open(&out).map_err(|_| "못 엶".to_string())?;
                match guide_look(again.core_for_test(), s) == look {
                    true => Ok(()),
                    false => Err("안내문 모양이 다름".into()),
                }
            });
            vec![("안내문", word(kept)), ("되돌림", word(undone(&mut e, o)))]
        }
    }
}

#[derive(Debug, Default)]
struct DocResult {
    skipped: Option<&'static str>,
    hwpx: bool,
    spread: usize,
    /// 연 그대로의 문서에서 안내문 자리가 빈 틀, 그 자리를 세지 못한 틀, 저장할 때 고칠 문단(고친 것이 없으니 0이어야 한다).
    guides: [usize; 3],
    /// 고치지 않은 저장본.
    untouched: String,
    /// 시간이 모자라 틀을 다 해 보지 못했다.
    cut: bool,
    /// 틀마다 (꼴, 자리, 글이 잠김, 통째로 잠김).
    locks: Vec<(State, &'static str, bool, bool)>,
    /// 해 본 것: (꼴, 시나리오, 무엇, 답).
    tries: Vec<(State, usize, &'static str, String)>,
}

/// 문서마다 해 볼 틀: 꼴과 자리와 앞뒤 글이 다른 것부터.
fn pick(open: Vec<Slot>) -> Vec<Slot> {
    let most = env_usize("BITGEUL_SLOT_PICK").unwrap_or(8);
    let kind = |s: &Slot| (s.state, s.place, s.span.0 > 0, s.span.1 < s.len);
    let mut out: Vec<Slot> = Vec::new();
    for s in &open {
        if out.len() < most.div_ceil(4) * 3 && !out.iter().any(|x| kind(x) == kind(s)) {
            out.push(s.clone());
        }
    }
    let guides = open.iter().filter(|s| s.state == State::Guide);
    for s in guides {
        if out.len() < most && !out.iter().any(|x| x.pos == s.pos && x.control == s.control) {
            out.push(s.clone());
        }
    }
    out.truncate(most);
    out
}

/// `until`이 지나면 새 시나리오를 시작하지 않는다.
fn run_doc(o: Vec<u8>, count_only: bool, until: Instant) -> DocResult {
    let mut r = DocResult::default();
    if !may_have_slots(&o) {
        r.skipped = Some("누름틀 없음");
        return r;
    }
    r.hwpx = o.starts_with(b"PK");
    let Ok(mut e) = DocEngine::open(&o) else {
        r.skipped = Some("열기 실패");
        return r;
    };
    let (all, spread) = slots(e.core_for_test());
    r.spread = spread;
    r.guides = e.guides_for_test();
    if e.ensure_base_for_test().is_err() {
        r.skipped = Some("보기만");
        return r;
    }
    let mut open = Vec::new();
    for s in all {
        let locked = |e: &mut DocEngine, need| e.pos_need_locked_for_test(&s.pos, need).unwrap_or(true);
        let (text, whole) = (locked(&mut e, Need::Text), locked(&mut e, Need::Whole));
        r.locks.push((s.state, s.place, text, whole));
        if !text {
            open.push(s);
        }
    }
    r.untouched = same(&mut e, &o, "받은 파일과 다름").map_or_else(|why| why, |()| DONE.to_string());
    drop(e);
    if count_only {
        return r;
    }
    for s in pick(open) {
        for k in 0..SCENARIOS.len() {
            if Instant::now() > until {
                r.cut = true;
                return r;
            }
            let got = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| attempt(&o, &s, k)))
                .unwrap_or_else(|_| vec![("패닉", "패닉".to_string())]);
            r.tries.extend(got.into_iter().map(|(what, answer)| (s.state, k, what, answer)));
        }
    }
    r
}

#[test]
#[ignore = "누름틀 관문: BITGEUL_CORPUS_DIR가 있을 때 --ignored로 돌린다"]
fn slot_gate() {
    let Some(dir) = std::env::var_os("BITGEUL_CORPUS_DIR") else {
        eprintln!("BITGEUL_CORPUS_DIR 없음: 건너뜀");
        return;
    };
    let mut files = Vec::new();
    collect(Path::new(&dir), &mut files);
    files.sort();
    let found = files.len();
    let shard = std::env::var("BITGEUL_CORPUS_SHARD").ok().and_then(|v| {
        let (i, n) = v.split_once('/')?;
        Some((i.parse::<usize>().ok()?, n.parse::<usize>().ok()?)).filter(|(i, n)| i < n)
    });
    let only: Option<Vec<usize>> = std::env::var("BITGEUL_CORPUS_ONLY").ok().map(|v| v.split(',').filter_map(|x| x.trim().parse().ok()).collect());
    let count_only = std::env::var_os("BITGEUL_SLOT_COUNT_ONLY").is_some();
    let files: Vec<(usize, PathBuf)> = files
        .into_iter()
        .enumerate()
        .skip(env_usize("BITGEUL_CORPUS_SKIP").unwrap_or(0))
        .take(env_usize("BITGEUL_CORPUS_LIMIT").unwrap_or(usize::MAX))
        .filter(|(i, _)| shard.is_none_or(|(k, n)| i % n == k) && only.as_ref().is_none_or(|v| v.contains(i)))
        .collect();
    eprintln!("hwp·hwpx {found}개 중 {}개를 봄(나눔 {shard:?})", files.len());
    let doc_secs = env_usize("BITGEUL_CORPUS_DOC_SECS").unwrap_or(300) as u64;
    let started = Instant::now();

    let mut skipped: BTreeMap<&str, usize> = BTreeMap::new();
    let mut docs: BTreeMap<bool, (usize, usize)> = BTreeMap::new();
    let mut locks: BTreeMap<(bool, State, &str), [usize; 3]> = BTreeMap::new();
    let mut tries: BTreeMap<(usize, bool, State, &str), BTreeMap<String, usize>> = BTreeMap::new();
    let mut guides = [0; 3];
    let mut untouched: BTreeMap<String, usize> = BTreeMap::new();
    let mut seen = Vec::new();
    for (i, path) in files {
        let Ok(bytes) = std::fs::read(&path) else { continue };
        let (tx, rx) = mpsc::channel();
        let until = Instant::now() + Duration::from_secs(doc_secs);
        std::thread::spawn(move || {
            let _ = tx.send(std::panic::catch_unwind(move || run_doc(bytes, count_only, until)));
        });
        let r = match rx.recv_timeout(Duration::from_secs(doc_secs * 2)) {
            Ok(Ok(r)) => r,
            Ok(Err(_)) => DocResult { skipped: Some("패닉"), ..DocResult::default() },
            Err(_) => DocResult { skipped: Some("시간 초과"), ..DocResult::default() },
        };
        if let Some(why) = r.skipped {
            *skipped.entry(why).or_default() += 1;
            if why != "누름틀 없음" {
                eprintln!("#{i}: {why}");
            }
            continue;
        }
        if r.locks.is_empty() && r.spread == 0 {
            *skipped.entry("누름틀 없음").or_default() += 1;
            continue;
        }
        seen.push(i.to_string());
        if r.guides[1] + r.guides[2] > 0 {
            eprintln!("#{i} 안내문 자리 {:?}", r.guides);
        }
        if r.untouched != DONE {
            eprintln!("#{i} 고치지 않은 저장: {}", r.untouched);
        }
        *untouched.entry(r.untouched).or_default() += 1;
        guides.iter_mut().zip(r.guides).for_each(|(all, n)| *all += n);
        let d = docs.entry(r.hwpx).or_default();
        *d = (d.0 + 1, d.1 + r.spread);
        for (state, place, text, whole) in &r.locks {
            let n = locks.entry((r.hwpx, *state, place)).or_default();
            *n = [n[0] + 1, n[1] + usize::from(*text), n[2] + usize::from(*whole)];
        }
        let mut bad: BTreeMap<String, usize> = BTreeMap::new();
        for (state, k, what, answer) in r.tries {
            if answer != DONE {
                *bad.entry(format!("{state:?} {} {what}: {answer}", SCENARIOS[k])).or_default() += 1;
            }
            *tries.entry((k, r.hwpx, state, what)).or_default().entry(answer).or_default() += 1;
        }
        let cut = if r.cut { " (시간이 모자람)" } else { "" };
        eprintln!("#{i} {} 틀 {}{cut} {bad:?}", if r.hwpx { "hwpx" } else { "hwp" }, r.locks.len());
    }

    let kind = |x: bool| if x { "hwpx" } else { "hwp" };
    eprintln!("==== 누름틀 관문 ({}초) ====", started.elapsed().as_secs());
    eprintln!("본 문서 {}", seen.join(","));
    eprintln!("건너뜀 {skipped:?}");
    for (x, (n, spread)) in &docs {
        eprintln!("{}: 누름틀 든 문서 {n}, 여러 문단에 걸친 틀 {spread}", kind(*x));
    }
    eprintln!("고치지 않은 저장 {untouched:?}");
    eprintln!("안내문 자리가 빈 틀 {}, 자리를 세지 못한 틀 {}, 고친 것 없이 고칠 문단 {}", guides[0], guides[1], guides[2]);
    eprintln!("잠금(전체 / 글 잠김 / 통째 잠김)");
    let mut sums: BTreeMap<(bool, State), [usize; 3]> = BTreeMap::new();
    for ((x, state, place), n) in &locks {
        eprintln!("  {} {state:?} {place}: {} / {} / {}", kind(*x), n[0], n[1], n[2]);
        let s = sums.entry((*x, *state)).or_default();
        *s = [s[0] + n[0], s[1] + n[1], s[2] + n[2]];
    }
    for ((x, state), n) in &sums {
        eprintln!("  합 {} {state:?}: {} / {} / {}", kind(*x), n[0], n[1], n[2]);
    }
    for ((k, x, state, what), n) in &tries {
        eprintln!("  {} [{}] {} {state:?}: {n:?}", SCENARIOS[*k], what, kind(*x));
    }
}
