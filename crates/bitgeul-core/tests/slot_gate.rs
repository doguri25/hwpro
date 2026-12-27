//! 누름틀 관문: 표본에서 한 문단 안의 누름틀이 얼마나 열려 있는지 세고, 열린 틀에 글을 치고 지우고 되돌려 저장해 본다.
//!
//! `BITGEUL_CORPUS_DIR=<폴더> cargo test -p bitgeul-core --all-features --test slot_gate -- --ignored --nocapture`
//!
//! 환경 변수: `BITGEUL_CORPUS_DIR`(없으면 바로 통과), `BITGEUL_CORPUS_SKIP`(앞에서 N개 건너뜀), `BITGEUL_CORPUS_LIMIT`
//! (N개만), `BITGEUL_CORPUS_SHARD`(`i/n`: 순번 % n == i만), `BITGEUL_CORPUS_ONLY`(쉼표로 이은 순번만),
//! `BITGEUL_CORPUS_DOC_SECS`(문서 하나 시간 한도, 기본 300초), `BITGEUL_SLOT_PICK`(문서마다 해 볼 틀의 수, 기본 8),
//! `BITGEUL_SLOT_COUNT_ONLY`(있으면 세기만 한다), `BITGEUL_SLOT_EMPTY_ONLY`(있으면 비우기만 한다). 시간을 넘긴 문서는 그때까지 해 본 것만 센다.
//!
//! 남의 문서이므로 이름·경로·내용을 찍지 않는다. 순번(정렬한 경로 순)과 숫자만 찍는다.
//!
//! 문서마다 먼저 고치지 않은 채 저장해 본다(받은 파일과 같아야 한다). 시나리오마다 새 엔진이고 잠금 검사는 켠 채다. 틀마다:
//! - 이어 치기: "가"와 "나"를 따로 넣으면 둘 다 틀 안에 있는가, 저장되는가, 저장본에서도 그런가, 모두 되돌린 저장본이 받은 파일과 같은가.
//!   비어 있던 틀이면 그 틀의 "고쳤음" 비트만 서고 문서의 다른 누름틀 컨트롤은 바이트가 그대로인가.
//! - 안내문과 같은 값: 빈 틀을 안내문과 똑같은 글로 채우면 저장되고, 다시 열어도 값인가.
//! - 조합 취소: 조합하다 비운 저장본이 받은 파일과 같은가.
//! - 지우기: 틀의 글을 모두 지울 수 있는가(빈 틀이면 한 글자 넣고), 저장되는가(빈 틀이었으면 받은 모습인가), 되돌리면 받은 파일과 같은가.
//! - 앞글만: 틀 밖의 앞글만 고친 저장본에서 안내문의 글자 모양이 그대로인가.
//! - 비우기: 값이 들어 있던 틀을 비운 저장본이 한/글의 미기입 꼴인가(안내문이 글로 있고 "고쳤음" 비트가 0). 그 문서의 다른 틀은 필드
//!   컨트롤도 든 글도 바이트가 그대로인가(비운 틀과 글이 겹치는 틀은 뺀다). 하나씩, 그리고 문서의 찬 틀을 모두 한 번에(`BITGEUL_SLOT_PICK`과 상관없이 모두) 비워 본다.
//!   탭이 든 값은 따로 모아 비운다. 표 칸의 틀이면 그 표와 바깥 표의 높이(표와 칸마다)가 받은 것과 같은가도 본다. 단위 안 병합을 하는 표는 비운
//!   문단의 줄 수가 화면에서 그대로면 같아야 한다. 줄 수가 바뀌었거나 통째로 열린 표는 rhwp가 잰 높이를 쓰므로 세기만 한다.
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
const SCENARIOS: [&str; 8] = ["이어 치기", "조합 취소", "지우기", "앞글만", "비우기", "모두 비우기", "탭이 든 값 모두 비우기", "안내문과 같은 값"];
/// 틀 하나를 골라 해 보는 시나리오의 수(나머지는 문서마다 한 번).
const PER_SLOT: usize = 5;
const LIKE_GUIDE: usize = 7;
/// 채운 틀의 저장본.
const RAISED: &str = "비트 0→1";
const WAS_HIGH: &str = "비트는 받을 때부터 1";
/// 비운 틀의 저장본. 이 넷은 바른 꼴이다.
const LOWERED: &str = "미기입 꼴, 비트 1→0";
const WAS_LOW: &str = "미기입 꼴, 비트는 받을 때부터 0";
const NO_GUIDE: &str = "비트도 안내문도 받은 그대로 빈 채로 둠";
const HOLDS: &str = "안에 다른 틀이나 개체가 있어 글만 비움(비트는 그대로)";
/// 높이를 다시 재도 되는 표의 저장본.
const AS_WAS: &str = "받은 그대로";
const MEASURED: &str = "잰 값";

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
    /// 틀의 글에 탭이 있는가.
    tabbed: bool,
    len: usize,
}

impl Slot {
    /// 같은 문단에서 글이 겹치는가. 틀 안에 틀이 든 문서가 있다: 하나를 비우면 다른 것의 글도 달라진다.
    fn meets(&self, other: &Slot) -> bool {
        let home = |s: &Slot| TextPos { offset: 0, ..s.pos.clone() };
        home(self) == home(other) && self.span.0.max(other.span.0) < self.span.1.min(other.span.1)
    }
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
                let tabbed = p.text.chars().take(span.1).skip(span.0).any(|c| c == '\t');
                out.push(Slot { pos, control: k, state, place, span, tabbed, len: p.text.chars().count() });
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

/// 그 자리를 품은 표마다(바깥 것부터) 그 표를 가리키는 자리와, 표와 칸들의 높이.
fn heights(core: &DocumentCore, pos: &TextPos) -> Vec<(TextPos, Vec<u32>)> {
    let mut out = Vec::new();
    for (k, step) in pos.cell.iter().enumerate() {
        let host = TextPos { offset: step.control, cell: pos.cell[..k].to_vec(), ..pos.clone() };
        if let Some(Control::Table(t)) = para_at(core, &host).and_then(|p| p.controls.get(step.control as usize)) {
            out.push((host, std::iter::once(t.common.height).chain(t.cells.iter().map(|c| c.height)).collect()));
        }
    }
    out
}

/// 틀을 비운 표들의 저장본: 화면의 줄 수가 그대로면 표와 칸의 높이가 받은 것과 같아야 한다.
fn kept_heights(was: &DocumentCore, live: &mut DocEngine, now: &DocumentCore, able: &[&Slot]) -> Vec<Row> {
    let mut tables: Vec<(TextPos, bool, bool, bool)> = Vec::new();
    for s in able {
        let lines = |c: &DocumentCore| para_at(c, &s.pos).map(|p| p.line_segs.len());
        let still = lines(was) == lines(live.core_for_test());
        let top = TextPos { offset: 0, cell: Vec::new(), ..s.pos.clone() };
        let whole = !live.pos_need_locked_for_test(&top, Need::Whole).unwrap_or(true);
        for ((at, a), (_, b)) in heights(was, &s.pos).into_iter().zip(heights(now, &s.pos)) {
            match tables.iter_mut().find(|t| t.0 == at) {
                Some(t) => t.1 &= still,
                None => tables.push((at, still, whole, a == b)),
            }
        }
    }
    let row = |(_, still, whole, same): (TextPos, bool, bool, bool)| match (whole, still) {
        (true, _) => ("표 높이(통째로 열림)", if same { AS_WAS } else { MEASURED }.to_string()),
        (_, true) => ("표 높이(줄 그대로)", if same { DONE } else { "받은 것과 다름" }.to_string()),
        _ => ("표 높이(줄 바뀜)", if same { AS_WAS } else { MEASURED }.to_string()),
    };
    tables.into_iter().map(row).collect()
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

/// 파일에 적힌 누름틀들의 바이트: 필드 컨트롤들과, 시작 표지와 끝 표지 사이의 글들. 저장 코드를 부르지 않고 읽는다.
#[derive(Debug, Default, PartialEq)]
struct RawSlots {
    controls: Vec<Vec<u8>>,
    insides: Vec<Vec<u8>>,
    /// 글마다 (파일, 자리). 한 문단 안의 글만 보는 hwp에서는 비어 있다.
    spots: Vec<(usize, std::ops::Range<usize>)>,
}

fn raw_slots(o: &[u8]) -> Option<RawSlots> {
    let mut out = RawSlots::default();
    if let Ok(mut zip) = zip::ZipArchive::new(std::io::Cursor::new(o)) {
        let mut names: Vec<String> = (0..zip.len()).filter_map(|i| Some(zip.by_index(i).ok()?.name().ok()?.to_string())).collect();
        names.retain(|n| n.ends_with(".xml") && !n.contains("META-INF"));
        names.sort();
        for (file, n) in names.into_iter().enumerate() {
            let mut x = String::new();
            zip.by_name(&n).ok()?.read_to_string(&mut x).ok()?;
            raw_hwpx(&x, file, &mut out)?;
        }
        return Some(out);
    }
    let mut file = cfb::CompoundFile::open(std::io::Cursor::new(o)).ok()?;
    let mut paths: Vec<PathBuf> = file.walk().filter(|e| e.is_stream()).map(|e| e.path().to_path_buf()).collect();
    paths.retain(|p| p.starts_with("/BodyText"));
    paths.sort();
    for p in paths {
        let mut raw = Vec::new();
        file.open_stream(p).ok()?.read_to_end(&mut raw).ok()?;
        let mut body = Vec::new();
        if flate2::read::DeflateDecoder::new(&raw[..]).read_to_end(&mut body).is_err() {
            body = raw;
        }
        raw_hwp(&body, &mut out)?;
    }
    Some(out)
}

fn raw_hwp(b: &[u8], out: &mut RawSlots) -> Option<()> {
    let u16_at = |b: &[u8], i: usize| Some(u16::from_le_bytes([*b.get(i)?, *b.get(i + 1)?]));
    let mut at = 0;
    while at < b.len() {
        let head = u32::from_le_bytes(b.get(at..at + 4)?.try_into().ok()?);
        at += 4;
        let mut size = (head >> 20) as usize;
        if size == 0xfff {
            size = u32::from_le_bytes(b.get(at..at + 4)?.try_into().ok()?) as usize;
            at += 4;
        }
        let body = b.get(at..at + size)?;
        at += size;
        match head & 0x3ff {
            71 if body.starts_with(b"klc%") => out.controls.push(body.to_vec()),
            67 => {
                // 열린 필드들: 누름틀이면 글이 시작하는 자리.
                let (mut open, mut i) = (Vec::new(), 0);
                while i < body.len() {
                    let code = u16_at(body, i)?;
                    let wide = code < 32 && !matches!(code, 0 | 10 | 13 | 24..=31);
                    match code {
                        3 => open.push((body.get(i + 2..i + 6)? == b"klc%").then_some(i + 16)),
                        4 => {
                            if let Some(Some(from)) = open.pop() {
                                out.insides.push(body[from..i].to_vec());
                            }
                        }
                        _ => {}
                    }
                    i += if wide { 16 } else { 2 };
                }
            }
            _ => {}
        }
    }
    Some(())
}

fn raw_hwpx(x: &str, file: usize, out: &mut RawSlots) -> Option<()> {
    let mut at = 0;
    while let Some(i) = x[at..].find("fieldBegin ").map(|i| at + i) {
        let head = i + x[i..].find('>')?;
        at = head;
        if !x[i..head].contains("type=\"CLICK_HERE\"") {
            continue;
        }
        let end = if x[..head].ends_with('/') { head } else { head + x[head..].find("fieldBegin>")? };
        out.controls.push(x.as_bytes()[i..end].to_vec());
        let id = x[i..head].split(" id=\"").nth(1)?.split('"').next()?;
        // 끝 표지가 없는 것(여러 문단에 걸친 틀)은 다음 문단 전까지 본다.
        let close = x[end..].find(&format!("beginIDRef=\"{id}\"")).or_else(|| x[end..].find("</hp:p>")).unwrap_or(0);
        out.insides.push(x.as_bytes()[end..end + close].to_vec());
        out.spots.push((file, end..end + close));
    }
    Some(())
}

/// 필드 컨트롤 `was`에서 "고쳤음" 비트만 내린 것이 `now`인가.
fn only_lowered(was: &[u8], now: &[u8]) -> bool {
    if was.starts_with(b"klc%") {
        let mut v = was.to_vec();
        v[5] &= !0x80;
        return v != was && v == now;
    }
    let text = |b: &[u8]| String::from_utf8_lossy(b).into_owned();
    was != now && text(was).replacen("dirty=\"1\"", "dirty=\"0\"", 1) == text(now)
}

/// 틀 `s` 하나를 채운 저장본에서 누름틀 컨트롤의 바이트가 어떻게 달라졌는가.
fn marked(o: &[u8], out: &[u8], s: &Slot) -> &'static str {
    let (Some(was), Some(now)) = (raw_slots(o), raw_slots(out)) else { return "바이트를 읽지 못함" };
    let dirty = |b: &[u8]| DocEngine::open(b).ok().and_then(|e| Some(click_here(para_at(e.core_for_test(), &s.pos)?.controls.get(s.control)?)?.is_dirty()));
    let changed: Vec<_> = was.controls.iter().zip(&now.controls).filter(|(a, b)| a != b).collect();
    match changed[..] {
        _ if was.controls.len() != now.controls.len() => "틀의 수가 다름",
        [] if s.state == State::Filled => DONE,
        [] if dirty(o) == Some(true) => WAS_HIGH,
        [] => "비트를 세우지 않음",
        [(a, b)] if s.state != State::Filled && only_lowered(b, a) && dirty(out) == Some(true) => RAISED,
        _ => "다른 컨트롤이 바뀜",
    }
}

/// 해 본 것 하나: (무엇, 답).
type Row = (&'static str, String);

/// 고치지 않은 틀을 바이트로 견준 수: (견준 틀, 컨트롤이나 글이 다른 틀).
#[derive(Debug, Default, Clone, Copy)]
struct Others(usize, usize);

/// `emptied`개(비운 틀과 그것에 글이 겹치는 틀)를 뺀 나머지 틀. 컨트롤은 `lowered`개가 비트만, 글은 `emptied`개까지만 다를 수 있다.
fn others(o: &[u8], out: &[u8], emptied: usize, lowered: usize) -> Result<Others, String> {
    let (was, now) = (raw_slots(o).ok_or("바이트를 읽지 못함")?, raw_slots(out).ok_or("저장본의 바이트를 읽지 못함")?);
    if (was.controls.len(), was.insides.len()) != (now.controls.len(), now.insides.len()) {
        return Err("틀의 수가 다름".into());
    }
    let changed: Vec<_> = was.controls.iter().zip(&now.controls).filter(|(a, b)| a != b).collect();
    let lone = changed.iter().filter(|(a, b)| only_lowered(a, b)).count();
    // 여러 문단에 걸친 틀이 비운 틀을 감싸면 그 글도 달라져 보인다. 안의 것은 따로 견주므로 감싼 것은 세지 않는다.
    let other: Vec<usize> = (0..was.insides.len()).filter(|&i| was.insides[i] != now.insides[i]).collect();
    let wraps = |i: usize, j: usize| match (was.spots.get(i), was.spots.get(j)) {
        (Some((f, a)), Some((g, b))) => i != j && f == g && a.start < b.start && b.end < a.end,
        _ => false,
    };
    let texts = other.iter().filter(|&&i| !other.iter().any(|&j| wraps(i, j))).count();
    let odd = (changed.len() - lone) + lone.abs_diff(lowered) + texts.saturating_sub(emptied);
    Ok(Others(was.controls.len().saturating_sub(emptied), odd))
}

/// 비운 틀 하나가 저장본에서 어떤 꼴인가.
fn unfilled(o: &DocumentCore, out: &DocumentCore, s: &Slot) -> &'static str {
    let field = |c: &DocumentCore| click_here(para_at(c, &s.pos)?.controls.get(s.control)?).cloned();
    let (Some(was), Some(now), Some(slot)) = (field(o), field(out), again(out, s)) else { return "틀이 없어짐" };
    let same_field = (&was.command, was.field_id, was.properties | 1 << 15) == (&now.command, now.field_id, now.properties | 1 << 15);
    let guide = now.guide_residue.as_ref().map(|g| g.text.as_str()).unwrap_or_default();
    match slot.state {
        _ if !same_field => "필드가 달라짐",
        State::Guide if was.guide_text() != Some(guide) => "안내문이 명령과 다름",
        State::Guide if was.is_dirty() => LOWERED,
        State::Guide => WAS_LOW,
        State::Bare if was.properties == now.properties => NO_GUIDE,
        State::Bare => "안내문 없이 비트만 달라짐",
        State::Filled => "값이 남음",
        State::Holds if was.properties == now.properties => HOLDS,
        State::Holds => "안내문 없이 비트만 달라짐",
    }
}

/// 찬 틀들을 한 번에 비워 저장하고 되돌린다. 막히면 하나씩 지워 보아 잠긴 것을 뺀다. 다른 틀 안에 든 것은 바깥 것과 함께 비워진다.
/// 답은 틀마다 하나와 저장본마다 하나다.
fn empty_them(o: &[u8], full: &[Slot], bytes: &mut Others) -> Vec<Row> {
    let open = || DocEngine::open(o).map_err(|_| vec![("열기", "못 엶".to_string())]);
    let cut = |s: &Slot| EditCmd::DeleteRange {
        from: TextPos { offset: s.span.0 as u32, ..s.pos.clone() },
        to: TextPos { offset: s.span.1 as u32, ..s.pos.clone() },
    };
    let mut run = || -> Result<Vec<Row>, Vec<Row>> {
        let mut rows = Vec::new();
        // 뒤의 것부터 지워야 앞의 자리가 그대로다.
        let within = |(i, a): (usize, &Slot)| {
            let size = |s: &Slot| s.span.1 - s.span.0;
            full.iter().enumerate().any(|(j, b)| i != j && a.meets(b) && (size(a), i) < (size(b), j))
        };
        let mut able: Vec<&Slot> = full.iter().enumerate().filter(|&x| !within(x)).map(|x| x.1).rev().collect();
        let at_once = |able: &[&Slot]| able.iter().map(|s| cut(s)).collect::<Vec<EditCmd>>();
        let mut e = open()?;
        if e.apply(&at_once(&able), 0).is_err() {
            let mut trial = open()?;
            able.retain(|s| match trial.apply(&[cut(s)], 0) {
                Ok(_) => true,
                Err(e) => {
                    rows.push(("지우기", if e.code == ErrorCode::PartLocked { "잠김".into() } else { format!("고침 거절 {:?}", e.code) }));
                    false
                }
            });
            if able.is_empty() {
                return Ok(rows);
            }
            e = open()?;
            if let Err(err) = e.apply(&at_once(&able), 0) {
                rows.push(("지우기", format!("한 번에 비우기 거절 {:?}", err.code)));
                return Ok(rows);
            }
        }
        let out = match save(&mut e) {
            Ok(out) => out,
            Err(why) => {
                rows.push(("저장", why));
                return Ok(rows);
            }
        };
        rows.push(("저장", DONE.into()));
        let (was, now) = (open()?, DocEngine::open(&out).map_err(|_| vec![("저장", "못 엶".to_string())])?);
        let looks: Vec<&str> = able.iter().map(|s| unfilled(was.core_for_test(), now.core_for_test(), s)).collect();
        let near: Vec<Slot> = slots(was.core_for_test()).0.into_iter().filter(|s| able.iter().any(|a| a.meets(s))).collect();
        let lowered = near.iter().filter(|s| unfilled(was.core_for_test(), now.core_for_test(), s) == LOWERED).count();
        rows.extend(looks.iter().map(|l| ("틀", l.to_string())));
        rows.extend(kept_heights(was.core_for_test(), &mut e, now.core_for_test(), &able));
        match others(o, &out, near.len(), lowered) {
            Ok(n) => {
                *bytes = Others(bytes.0 + n.0, bytes.1 + n.1);
                rows.push(("다른 틀의 바이트", if n.1 == 0 { DONE.into() } else { "다름".into() }));
            }
            Err(why) => rows.push(("다른 틀의 바이트", why)),
        }
        rows.push(("되돌림", undone(&mut e, o).map_or_else(|why| why, |()| DONE.to_string())));
        Ok(rows)
    };
    run().unwrap_or_else(|rows| rows)
}

fn is_good(answer: &str) -> bool {
    [DONE, LOWERED, WAS_LOW, NO_GUIDE, HOLDS, AS_WAS, MEASURED, RAISED, WAS_HIGH].contains(&answer)
}

/// 시나리오 하나. 첫 답은 고친 저장본까지, 둘째 답은 되돌린(비운) 저장본.
fn attempt(o: &[u8], s: &Slot, scenario: usize) -> Vec<Row> {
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
            let mut mark = None;
            let saved = save(&mut e).and_then(|out| {
                mark = Some(("표지", marked(o, &out, s).to_string()));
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
            .into_iter()
            .chain(mark)
            .collect()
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
        LIKE_GUIDE => {
            let guide = click_here(&para_at(e.core_for_test(), &s.pos).expect("문단").controls[s.control]).and_then(|f| Some(f.guide_residue.as_ref()?.text.clone()));
            let guide = guide.expect("안내문");
            if let Err(why) = run(&mut e, 0, put(s.span.0, &guide)) {
                return vec![("치기", why)];
            }
            let saved = save(&mut e).and_then(|out| {
                let again = DocEngine::open(&out).map_err(|_| "못 엶".to_string())?;
                match value(again.core_for_test(), s) == Some(guide) {
                    true => Ok(()),
                    false => Err("저장본에 값이 없음".into()),
                }
            });
            vec![("저장", word(saved)), ("되돌림", word(undone(&mut e, o)))]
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
    /// 비우기에서 고치지 않은 틀의 바이트(하나씩, 모두).
    bytes: [Others; 2],
}

/// 문서마다 해 볼 틀: 꼴과 자리와 앞뒤 글이 다른 것부터. 남은 수는 `rest`인 틀로 채운다.
fn pick(open: Vec<Slot>, rest: State) -> Vec<Slot> {
    let most = env_usize("BITGEUL_SLOT_PICK").unwrap_or(8);
    let kind = |s: &Slot| (s.state, s.place, s.span.0 > 0, s.span.1 < s.len);
    let mut out: Vec<Slot> = Vec::new();
    for s in &open {
        if out.len() < most.div_ceil(4) * 3 && !out.iter().any(|x| kind(x) == kind(s)) {
            out.push(s.clone());
        }
    }
    for s in open.iter().filter(|s| s.state == rest) {
        if out.len() < most && !out.iter().any(|x| x.pos == s.pos && x.control == s.control) {
            out.push(s.clone());
        }
    }
    out.truncate(most);
    out
}

/// `until`이 지나면 새 시나리오를 시작하지 않는다.
fn run_doc(o: Vec<u8>, count_only: bool, until: Instant) -> DocResult {
    let only_empty = std::env::var_os("BITGEUL_SLOT_EMPTY_ONLY").is_some();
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
    let tried = |f: &mut dyn FnMut() -> Vec<Row>| {
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(f)).unwrap_or_else(|_| vec![("패닉", "패닉".to_string())])
    };
    // hwp의 병합은 탭을 지운 문단을 거절하기도 한다(`inner_hwp`의 ③). 그런 틀은 따로 비워 나머지를 가리지 않게 한다.
    let (tabbed, plain): (Vec<Slot>, Vec<Slot>) = open.iter().filter(|s| s.state == State::Filled).cloned().partition(|s| s.tabbed);
    for (k, full) in [(PER_SLOT, plain), (PER_SLOT + 1, tabbed)].into_iter().filter(|(_, full)| !full.is_empty()) {
        let got = tried(&mut || empty_them(&o, &full, &mut r.bytes[1]));
        r.tries.extend(got.into_iter().map(|(what, answer)| (State::Filled, k, what, answer)));
    }
    for s in pick(open, if only_empty { State::Filled } else { State::Guide }) {
        let own = |k: &usize| match *k {
            4 => s.state == State::Filled,
            LIKE_GUIDE => !only_empty && s.state == State::Guide,
            _ => !only_empty,
        };
        for k in (0..PER_SLOT).chain([LIKE_GUIDE]).filter(own) {
            if Instant::now() > until {
                r.cut = true;
                return r;
            }
            let got = tried(&mut || match k {
                4 => empty_them(&o, std::slice::from_ref(&s), &mut r.bytes[0]),
                _ => attempt(&o, &s, k),
            });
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
    let mut kept = [Others::default(); 2];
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
        kept.iter_mut().zip(r.bytes).for_each(|(all, n)| *all = Others(all.0 + n.0, all.1 + n.1));
        let mut bad: BTreeMap<String, usize> = BTreeMap::new();
        for (state, k, what, answer) in r.tries {
            if !is_good(&answer) {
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
    for (what, n) in ["하나씩", "모두"].iter().zip(kept) {
        eprintln!("{what} 비울 때 고치지 않은 틀 {}개 가운데 바이트가 다른 것 {}", n.0, n.1);
    }
}
