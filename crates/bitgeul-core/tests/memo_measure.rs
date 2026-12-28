//! 메모 달기 앞에 재는 것(메모 일감 조각 0). 제품 코드는 아직 메모를 달지 않으므로 rhwp의 메모 넣기를 바로 부르고, 줄을 되살리는 방법도
//! 여기에 시험으로 짠다. 표본의 이름과 내용은 찍지 않고 순번과 숫자만 찍는다.
//!
//! `BITGEUL_CORPUS_DIR=<폴더> cargo test --release -p bitgeul-core --all-features --test memo_measure -- --ignored --nocapture`
//!
//! 환경 변수: `BITGEUL_PICK`(형식마다 고르게 뽑는 문서 수, 기본 100), `BITGEUL_BIG`(형식마다 더 재는 큰 파일 수, 기본 10. 시간과 사본 크기만),
//! `BITGEUL_CORPUS_DOC_SECS`(문서 하나 시간 한도, 기본 300), `BITGEUL_GATE_ONLY`(쉼표로 나눈 순번. 있으면 그 문서만).
//!
//! 재는 것: ① 메모를 달 수 있는 문단의 비율 ② 넣은 뒤 줄 배치가 달라진 문단 수(그대로, 되살린 뒤)와 내보낸 파일(R1)에서 달라진 단위
//! ③ 넣고 되돌린 저장본 = 받은 바이트 ④ 넣기 한 번의 시간과 사본 크기 ⑤ hwp 마지막 단위의 잠금 ⑥ DocInfo·header.xml이 그대로인가.
#![cfg(feature = "testkit")]

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use bitgeul_core::engine::DocEngine;
use bitgeul_core::preserve::hwpx::{section_paths, section_prefix, top_units, unit_hash as xml_hash, HEADER_XML};
use bitgeul_core::preserve::locks::UnitLock;
use bitgeul_core::preserve::records::{cfb_streams, compressed, parse_recs, plain, section_names, unit_slices, TAG_PARA_LINE_SEG};
use bitgeul_core::preserve::{look_walk, merge, Need, PageLook, PreserveBase, PreserveOptions};
use bitgeul_core::protocol::{CellStep, DocFormat};
use rhwp::model::control::{Control, Field};
use rhwp::model::paragraph::{CharShapeRef, LineSeg, Paragraph};
use rhwp::DocumentCore;

/// 한컴 저장본의 메모가 모두 쓰는 fieldid.
const FIELD_ID: u32 = 623_209_829;
/// 명령에 적을 시각(2026-01-01 00:00 UTC의 FILETIME).
const TIME: u64 = (1_767_225_600_000 + 11_644_473_600_000) * 10_000;
/// 문서마다 줄 배치를 재는 본문 자리 수.
const SPOTS: usize = 3;
/// 쪽 모습까지 견주는 문서의 쪽 수.
const LOOK_PAGES: u32 = 150;
/// 이만큼(0.1px) 넘게 움직이면 쪽 모습이 달라진 것으로 센다.
const LOOK: u32 = 10;

type Sum = BTreeMap<String, u64>;

fn add(s: &mut Sum, k: impl Into<String>, n: usize) {
    *s.entry(k.into()).or_default() += n as u64;
}

fn env(name: &str, or: usize) -> usize {
    std::env::var(name).ok().and_then(|v| v.parse().ok()).unwrap_or(or)
}

fn is_memo(c: &Control) -> bool {
    matches!(c, Control::Field(f) if f.command.starts_with("MEMO/"))
}

// ---- 자리 ----

/// 문단 하나: 구역, 최상위 문단, 최상위 표의 칸이면 (컨트롤, 칸, 칸 문단).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Spot {
    sec: usize,
    para: usize,
    cell: Option<(usize, usize, usize)>,
}

impl Spot {
    fn get<'a>(&self, paras: &'a [Paragraph]) -> &'a Paragraph {
        let host = &paras[self.para];
        match self.cell {
            None => host,
            Some((c, k, q)) => match &host.controls[c] {
                Control::Table(t) => &t.cells[k].paragraphs[q],
                _ => panic!("표가 아님"),
            },
        }
    }

    fn get_mut<'a>(&self, paras: &'a mut [Paragraph]) -> &'a mut Paragraph {
        let host = &mut paras[self.para];
        match self.cell {
            None => host,
            Some((c, k, q)) => match &mut host.controls[c] {
                Control::Table(t) => &mut t.cells[k].paragraphs[q],
                _ => panic!("표가 아님"),
            },
        }
    }

    fn steps(&self) -> Vec<CellStep> {
        self.cell.iter().map(|&(c, k, q)| CellStep { control: c as u32, cell: k as u32, para: q as u32 }).collect()
    }
}

fn paras(core: &DocumentCore, sec: usize) -> &[Paragraph] {
    &core.document().sections[sec].paragraphs
}

/// rhwp의 메모 넣기. 새 메모의 번호를 준다.
fn insert(core: &mut DocumentCore, at: Spot, start: usize, end: usize) -> Option<u32> {
    let json = match at.cell {
        None => core.insert_memo_at(at.sec, at.para, start, end, "검토", "근거 확인\n둘째 줄"),
        Some(path) => core.insert_memo_by_path(at.sec, at.para, &[path], start, end, "검토", "근거 확인\n둘째 줄"),
    };
    let v: serde_json::Value = serde_json::from_str(&json.ok()?).ok()?;
    v.get("index")?.as_u64().map(|n| n as u32)
}

// ---- 되살리기(조각 2의 방법) ----

/// 줄 배치와 그에 딸린 칸들. `Paragraph::invalidate_layout_inputs`와 줄 접기가 바꾸는 것 모두다.
fn put_layout(p: &mut Paragraph, was: &Paragraph) {
    p.line_segs = was.line_segs.clone();
    p.stored_text_partition_dirty = was.stored_text_partition_dirty;
    p.hwpx_axis_shift = was.hwpx_axis_shift;
    p.layout_space_metrics = was.layout_space_metrics.clone();
    p.layout_float_band = was.layout_float_band;
    p.hwp3_saved_space_corrections = was.hwp3_saved_space_corrections.clone();
    p.layout_object_projection = was.layout_object_projection;
    p.layout_only_fill_lines = was.layout_only_fill_lines;
    p.source_line_seg_vertical_pos = was.source_line_seg_vertical_pos.clone();
    p.rebuilt_source_line_frame = was.rebuilt_source_line_frame;
    p.layout_stored_first_origin = was.layout_stored_first_origin;
    p.layout_rebased_body_axis = was.layout_rebased_body_axis;
    p.layout_field_values = was.layout_field_values.clone();
    p.stored_flow_shifted = was.stored_flow_shifted;
    p.cell_format_vpos_dirty = was.cell_format_vpos_dirty;
    p.cell_vpos_reset = was.cell_vpos_reset;
    p.cell_lines_edited = was.cell_lines_edited;
}

/// 메모를 끼운 문단에서 옛 줄 시작 `x`가 갈 자리. `begin`·`end`는 옛 글 흐름의 칸이다(`zone_make.rs`의 `push`와 같은 경계 규칙).
fn moved(was: &Paragraph, x: u32, begin: u32, end: u32) -> u32 {
    let real = was.line_seg_text_start_of(x);
    let after = |at: u32| real > at || (real == at && real > 0);
    x + 8 * (u32::from(after(begin)) + u32::from(after(end)))
}

/// 넣은 글 자리가 옛 글 흐름에서 놓인 칸. `now`는 넣은 뒤의 문단이다.
fn slots(now: &Paragraph, was: &Paragraph, start: usize, end: usize) -> (u32, u32) {
    let tail = now.char_count - 17;
    let of = |i: usize| was.char_offsets.get(i).copied().unwrap_or(tail);
    (of(start), of(end))
}

/// 넣은 메모의 다섯 칸을 한컴 저장본에 맞추고, 메모 글에 '메모' 스타일(없으면 첫 스타일)을 준다.
fn dress(p: &mut Paragraph, number: u32, style: (u8, u16, u32)) {
    let i = p.controls.iter().position(|c| matches!(c, Control::Field(f) if f.memo_index == number && is_memo(c))).expect("새 메모");
    let Control::Field(Field { command, instance_id, memo_paragraphs, .. }) = &mut p.controls[i] else { unreachable!() };
    let mut parts: Vec<String> = command.split('/').map(str::to_string).collect();
    (parts[1], parts[3], parts[4]) = ("65535".into(), (TIME as u32).to_string(), (TIME >> 32).to_string());
    *command = parts.join("/");
    *instance_id = Some(FIELD_ID);
    for q in memo_paragraphs {
        (q.style_id, q.para_shape_id) = (style.0, style.1);
        q.char_shapes = vec![CharShapeRef { start_pos: 0, char_shape_id: style.2 }];
    }
    p.field_ranges.iter_mut().filter(|r| r.control_idx == i).for_each(|r| r.end_field_id = FIELD_ID);
}

fn memo_style(core: &DocumentCore) -> (u8, u16, u32) {
    let styles = &core.document().doc_info.styles;
    let i = styles.iter().position(|s| s.local_name == "메모" || s.english_name == "Memo").unwrap_or(0);
    styles.get(i).map_or((0, 0, 0), |s| (i as u8, s.para_shape_id, u32::from(s.char_shape_id)))
}

/// 넣은 뒤의 문서를 되살린다: 걸린 문단은 줄 시작만 밀고, 뒤 문단은 떠 둔 그대로. 칸이면 품은 문단(표의 크기까지)을 떠 둔 것으로 놓고 메모만
/// 옮겨 심는다. `was`는 걸린 최상위 문단부터 구역 끝까지다.
fn restore(core: &mut DocumentCore, at: Spot, was: &[Paragraph], start: usize, end: usize, number: u32) {
    let style = memo_style(core);
    let list = &mut core.document_mut().sections[at.sec].paragraphs;
    let old = Spot { para: 0, ..at }.get(was);
    {
        let p = at.get_mut(list);
        dress(p, number, style);
        let (b, e) = slots(p, old, start, end);
        put_layout(p, old);
        p.line_segs.iter_mut().for_each(|l| l.text_start = moved(old, l.text_start, b, e));
        p.layout_space_metrics.iter_mut().for_each(|m| m.0 = moved(old, m.0, b, e));
        p.hwp3_saved_space_corrections.iter_mut().for_each(|m| m.0 = moved(old, m.0, b, e));
    }
    if at.cell.is_some() {
        let fixed = at.get(list).clone();
        list[at.para] = was[0].clone();
        *at.get_mut(list) = fixed;
    }
    list[at.para..].iter_mut().zip(was).skip(1).for_each(|(p, w)| put_layout(p, w));
}

// ---- 견주기 ----

struct Hasher(std::collections::hash_map::DefaultHasher);

impl std::fmt::Write for Hasher {
    fn write_str(&mut self, s: &str) -> std::fmt::Result {
        std::hash::Hasher::write(&mut self.0, s.as_bytes());
        Ok(())
    }
}

/// 문단의 모든 것(칸, 컨트롤까지)의 지문.
fn print_of(p: &Paragraph) -> u64 {
    let mut h = Hasher(Default::default());
    let _ = write!(h, "{p:?}");
    std::hash::Hasher::finish(&h.0)
}

/// 문단과 그 안 칸 문단의 줄들(재귀).
fn lines_of(p: &Paragraph, out: &mut Vec<(Vec<LineSeg>, bool)>) {
    out.push((p.line_segs.clone(), p.stored_text_partition_dirty));
    for c in &p.controls {
        if let Control::Table(t) = c {
            t.cells.iter().flat_map(|c| &c.paragraphs).for_each(|q| lines_of(q, out));
        }
    }
}

/// 줄 배치가 달라진 문단 수(칸 문단도 하나씩). 걸린 문단은 줄 시작이 밀린 것만 받는다.
fn lines_changed(now: &[Paragraph], was: &[Paragraph], at: Spot, start: usize, end: usize) -> usize {
    let mut want = was.to_vec();
    let here = Spot { para: 0, ..at };
    let (b, e) = slots(at.get(now), here.get(was), start, end);
    let old = here.get(was);
    here.get_mut(&mut want).line_segs.iter_mut().for_each(|l| l.text_start = moved(old, l.text_start, b, e));
    let flat = |list: &[Paragraph]| {
        let mut out = Vec::new();
        list.iter().for_each(|p| lines_of(p, &mut out));
        out
    };
    let (a, b) = (flat(&now[at.para..]), flat(&want));
    a.iter().zip(&b).filter(|(x, y)| x != y).count() + a.len().abs_diff(b.len())
}

/// 구역 `k`의 단위들. hwp는 풀린 레코드, hwpx는 XML 조각.
fn units_of(file: &[u8], hwpx: bool, k: usize) -> Option<Vec<Vec<u8>>> {
    if !hwpx {
        let s = cfb_streams(file).ok()?;
        let body = plain(&s, section_names(&s).ok()?.get(k)?, compressed(&s).ok()?).ok()?;
        return Some(unit_slices(&body).ok()?.into_iter().map(<[u8]>::to_vec).collect());
    }
    let xml = String::from_utf8(part(file, section_paths(file).ok()?.get(k)?)?).ok()?;
    let pfx = section_prefix(&xml).ok()?;
    Some(top_units(&xml, &pfx).ok()?.into_iter().map(|r| xml[r].as_bytes().to_vec()).collect())
}

fn part(zip: &[u8], name: &str) -> Option<Vec<u8>> {
    let mut z = zip::ZipArchive::new(std::io::Cursor::new(zip)).ok()?;
    let mut out = Vec::new();
    std::io::Read::read_to_end(&mut z.by_name(name).ok()?, &mut out).ok()?;
    Some(out)
}

/// 머리 정보: hwp는 풀린 DocInfo, hwpx는 header.xml.
fn head_of(file: &[u8], hwpx: bool) -> Option<Vec<u8>> {
    if hwpx {
        return part(file, HEADER_XML);
    }
    let s = cfb_streams(file).ok()?;
    plain(&s, "/DocInfo", compressed(&s).ok()?).ok()
}

/// 쪽 모습이 얼마나 달라졌나: 자리가 달라진 글자 수와 가장 많이 움직인 가로·세로(0.1px). 글자의 차례가 다르면 `None`.
fn look_change(a: &[PageLook], b: &[PageLook]) -> Option<(usize, u32, u32)> {
    let order = |l: &[PageLook]| l.iter().flat_map(|p| p.glyphs.iter().map(|g| (p.page, g.0))).collect::<Vec<_>>();
    if order(a) != order(b) {
        return None;
    }
    let pairs = a.iter().flat_map(|p| &p.glyphs).zip(b.iter().flat_map(|p| &p.glyphs));
    let steps = pairs.map(|(x, y)| (x.1.abs_diff(y.1), x.2.abs_diff(y.2))).filter(|d| *d != (0, 0));
    Some(steps.fold((0, 0, 0), |m, d| (m.0 + 1, m.1.max(d.0), m.2.max(d.1))))
}

/// 최상위 문단의 줄마다 값(첫 값이 글 시작). hwpx는 메모의 글을 뺀 단위의 마지막 `linesegarray`, hwp는 첫 PARA_LINE_SEG다.
fn unit_lines(unit: &[u8], hwpx: bool) -> Option<Vec<Vec<i64>>> {
    if !hwpx {
        let r = parse_recs(unit).ok()?.into_iter().find(|r| r.tag == TAG_PARA_LINE_SEG && r.level == 1)?;
        let line = |c: &[u8; 36]| c.as_chunks::<4>().0.iter().map(|x| i64::from(i32::from_le_bytes(*x))).collect();
        return Some(unit[r.body..r.end].as_chunks::<36>().0.iter().map(line).collect());
    }
    let mut x = std::str::from_utf8(unit).ok()?.to_string();
    while let Some(a) = x.find("fieldBegin ").filter(|a| x[*a..].split('>').next().is_some_and(|t| t.contains("\"MEMO\""))) {
        let b = x[a..].find("fieldBegin>").map(|b| a + b + 11)?;
        x.replace_range(a..b, "");
    }
    let end = x.rfind("linesegarray>")?;
    let x = &x[x[..end].rfind("linesegarray>")?..end];
    let value = |s: &str| s.split('"').skip(1).step_by(2).map(|v| v.parse::<i64>().unwrap_or(-1)).collect();
    Some(x.split("lineseg ").skip(1).map(value).collect())
}

// ---- 문서 하나 ----

#[derive(Default)]
struct Doc {
    sum: Sum,
    pages: u32,
    /// (사본, 넣기, 되살리기, 다시 짜기) ms와 사본 크기.
    times: Vec<([f64; 4], usize)>,
    note: String,
}

fn ms(t: Instant) -> f64 {
    t.elapsed().as_secs_f64() * 1000.0
}

/// ① 잠금과 rhwp가 받는가. 받는 본문 자리와 칸 자리를 준다.
fn count_open(bytes: &[u8], e: &DocEngine, base: &PreserveBase, s: &mut Sum) -> (Vec<Spot>, Vec<Spot>) {
    let mut core = bitgeul_core::preserve::open_core(bytes).expect("한 번 열린 문서");
    core.begin_batch_native().expect("묶음");
    let (mut body, mut cells) = (Vec::new(), Vec::new());
    for (sec, section) in e.core_for_test().document().sections.iter().enumerate() {
        for (para, p) in section.paragraphs.iter().enumerate() {
            let open = base.unit_open(sec as u32, para as u32);
            let len = p.text.chars().count();
            let at = Spot { sec, para, cell: None };
            add(s, "① 본문 문단", 1);
            add(s, "① 본문: 글 있음", usize::from(len > 0));
            add(s, "① 본문: 통째로 열림", usize::from(open));
            if len > 0 {
                let ok = insert(&mut core, at, 0, len).is_some();
                add(s, "① 본문: 글 있고 rhwp가 받음", usize::from(ok));
                add(s, "① 본문: 글 있고 통째로 열림", usize::from(open));
                add(s, "① 본문: 글 있고 통째로 열리고 rhwp도 받음", usize::from(ok && open));
                if ok && open {
                    body.push(at);
                }
            }
            for (c, control) in p.controls.iter().enumerate() {
                let Control::Table(t) = control else { continue };
                for (k, cell) in t.cells.iter().enumerate() {
                    for (q, cp) in cell.paragraphs.iter().enumerate() {
                        let len = cp.text.chars().count();
                        if len == 0 {
                            continue;
                        }
                        let at = Spot { sec, para, cell: Some((c, k, q)) };
                        let ok = insert(&mut core, at, 0, len).is_some();
                        let lock = |need| base.lock_at(sec as u32, para as u32, &at.steps(), need);
                        add(s, "① 칸: 글 있음", 1);
                        add(s, "① 칸 (가) 품은 단위가 통째로 열림", usize::from(open));
                        add(s, "① 칸 (가)이고 rhwp도 받음", usize::from(open && ok));
                        add(s, "① 칸 (나) 안쪽만 열림: 글", usize::from(!open && !lock(Need::Text)));
                        add(s, "① 칸 (나) 안쪽만 열림: 통째", usize::from(!open && !lock(Need::Whole)));
                        add(s, "① 칸 (나) 통째이고 rhwp도 받음", usize::from(!open && !lock(Need::Whole) && ok));
                        if open && ok {
                            cells.push(at);
                        }
                    }
                }
            }
        }
    }
    (body, cells)
}

/// 줄 첫머리에 걸린 필드의 시작 표지가 어느 줄에 드는가(받은 파일의 줄만).
fn count_line_heads(core: &DocumentCore, s: &mut Sum) {
    for p in core.document().sections.iter().flat_map(|x| &x.paragraphs) {
        for r in p.field_ranges.iter().filter(|r| r.start_char_idx > 0 && r.start_char_idx < r.end_char_idx) {
            let Some(&at) = p.char_offsets.get(r.start_char_idx) else { continue };
            for l in p.line_segs.iter().filter(|l| l.text_start > 0 && l.tag >> 31 == 0) {
                let x = p.line_seg_text_start_of(l.text_start);
                if x == at {
                    add(s, "줄 첫 글자에 걸린 필드: 시작 표지가 앞 줄에 듦", 1);
                } else if x + 8 == at {
                    add(s, "줄 첫 글자에 걸린 필드: 시작 표지가 그 줄에 듦", 1);
                }
            }
        }
    }
}

/// 문단 하나에서 재 볼 범위: 여러 줄이면 둘째 줄 첫 글자부터 셋째 줄(없으면 끝) 안까지, 아니면 `kind`에 따라 앞이나 끝.
fn range(p: &Paragraph, kind: usize) -> (usize, usize) {
    let n = p.text.chars().count();
    let line = |i: usize| p.line_segs.get(i).map(|_| p.char_offsets.partition_point(|&o| o < p.line_seg_text_start(i)));
    match (kind, line(1).filter(|&a| a > 0 && a < n)) {
        (0, _) => (0, n.min(3)),
        (1, Some(a)) => (a, line(2).map_or(n, |b| (b + 1).min(n)).max(a + 1)),
        (_, Some(a)) => (a - 1, n),
        _ => (n - 1, n),
    }
}

struct Before<'a> {
    o: &'a [u8],
    r0: &'a [u8],
    hwpx: bool,
}

/// ②③④⑥ 한 자리에 넣어 본다. `light`면 시간만 잰다.
fn try_one(e: &mut DocEngine, b: &Before, base: &PreserveBase, at: Spot, kind: usize, light: bool, d: &mut Doc) {
    let s = &mut d.sum;
    let tag = if at.cell.is_some() { "칸" } else { "본문" };
    let core = e.core_mut_for_test();
    // 다시 짜기만 해도 달라지는 것은 메모 탓이 아니다. 먼저 한 번 다시 짠 화면을 기준으로 삼는다.
    core.refresh_section_native(at.sec).expect("다시 짜기");
    let looks = !light && core.page_count() <= LOOK_PAGES;
    let look = looks.then(|| look_walk(core, &[at.sec as u32]));
    let was: Vec<Paragraph> = paras(core, at.sec)[at.para..].to_vec();
    let prints: Vec<u64> = if light { vec![] } else { paras(core, at.sec).iter().map(print_of).collect() };
    let (start, end) = range(at.get(paras(core, at.sec)), kind);
    let pages = core.page_count();

    let t = Instant::now();
    let id = core.save_snapshot_native();
    let t0 = ms(t);
    let t = Instant::now();
    let Some(number) = insert(core, at, start, end) else {
        add(s, format!("② {tag}: 넣기가 거절됨"), 1);
        core.discard_snapshot_native(id);
        return;
    };
    let t1 = ms(t);
    let raw = if light { 0 } else { lines_changed(paras(core, at.sec), &was, at, start, end) };
    let t = Instant::now();
    restore(core, at, &was, start, end, number);
    let t2 = ms(t);
    let t = Instant::now();
    core.refresh_section_native(at.sec).expect("다시 짜기");
    let t3 = ms(t);
    let kept = core.page_count() == pages;
    let shown = look.map(|l| look_change(&l, &look_walk(core, &[at.sec as u32])));
    let same_look = !matches!(shown, Some(None | Some((_, LOOK.., _) | (_, _, LOOK..))));
    let left = lines_changed(paras(core, at.sec), &was, at, start, end);
    let other = |i: usize| !light && i != at.para && prints[i] != print_of(&paras(core, at.sec)[i]);
    let others = (0..prints.len()).filter(|&i| other(i)).count();
    let _ = core;
    d.times.push(([t0, t1, t2, t3], e.copy_weight_for_test()));
    let s = &mut d.sum;
    if !light {
        add(s, format!("② {tag}: 넣어 본 자리"), 1);
        add(s, format!("② {tag}: 그대로 넣음 → 줄이 달라진 문단"), raw);
        add(s, format!("② {tag}: 그대로 넣음 → 줄이 달라진 자리"), usize::from(raw > 0));
        add(s, format!("② {tag}: 되살림 → 줄이 달라진 문단"), left);
        add(s, format!("② {tag}: 되살림 → 줄 말고 무엇이든 달라진 다른 문단"), others);
        add(s, format!("② {tag}: 되살림 → 쪽 수가 달라진 자리"), usize::from(!kept));
        add(s, format!("② {tag}: 쪽 모습을 본 자리"), usize::from(looks));
        add(s, format!("② {tag}: 되살림 → 쪽 모습이 달라진 자리(글자의 차례나 1px 이상)"), usize::from(!same_look));
        add(s, format!("② {tag}: 되살림 → 글자가 조금이라도 움직인 자리"), usize::from(!matches!(shown, None | Some(Some((0, _, _))))));
        if left + others > 0 || !kept || !same_look {
            let _ = write!(d.note, " [{at:?} {start}..{end}: 줄 {left}, 다른 문단 {others}, 쪽 수 {kept}, 모습 {shown:?}]");
        }
        let s = &mut d.sum;
        match e.export_for_save() {
            Err(_) => add(s, "② 내보내기 실패", 1),
            Ok(snap) => {
                files(b, base, &snap.r1, at, (start, end), tag, s, &mut d.note);
                match bitgeul_core::preserve::open_core(&snap.r1) {
                    Err(_) => add(s, "② 메모가 든 R1이 열리지 않음", 1),
                    Ok(again) => {
                        let p = at.get(paras(&again, at.sec));
                        let r = p.field_ranges.iter().find(|r| {
                            matches!(&p.controls[r.control_idx], c @ Control::Field(f) if is_memo(c) && f.memo_index == number)
                        });
                        let got = r.map(|r| {
                            let Control::Field(f) = &p.controls[r.control_idx] else { unreachable!() };
                            let text: Vec<&str> = f.memo_paragraphs.iter().map(|q| q.text.as_str()).collect();
                            (r.start_char_idx, r.end_char_idx, text.join("\n"))
                        });
                        let ok = got == Some((start, end, "근거 확인\n둘째 줄".to_string()));
                        add(s, "② 다시 연 R1에서 메모의 자리와 글이 같음", usize::from(ok));
                        add(s, "② 다시 연 R1", 1);
                        if !ok {
                            let _ = write!(d.note, " [{at:?} {start}..{end}: 다시 연 메모 {:?}]", got.map(|g| (g.0, g.1, g.2.len())));
                        }
                    }
                }
            }
        }
    }
    let core = e.core_mut_for_test();
    core.restore_snapshot_native(id).expect("되돌리기");
    core.discard_snapshot_native(id);
    if light {
        return;
    }
    let s = &mut d.sum;
    add(s, "③ 넣고 되돌려 저장해 봄", 1);
    match e.export_for_save() {
        Err(_) => add(s, "③ 내보내기 실패", 1),
        Ok(snap) => match merge(&snap.base, &snap.r1, &snap.journal, &PreserveOptions::default()) {
            Ok((out, _)) if out == b.o => add(s, "③ 받은 바이트와 같음", 1),
            Ok(_) => add(s, "③ 받은 바이트와 다름", 1),
            Err(x) => add(s, format!("③ 병합 거절 {}", format!("{x:?}").split([' ', '(']).next().unwrap_or("")), 1),
        },
    }
}

/// 내보낸 파일(R1)을 메모 없이 내보낸 것(R0')과 견준다: 걸린 문단 말고 달라진 단위, 걸린 문단의 줄, 머리 정보.
#[allow(clippy::too_many_arguments)]
fn files(b: &Before, base: &PreserveBase, r1: &[u8], at: Spot, (start, end): (usize, usize), tag: &str, s: &mut Sum, note: &mut String) {
    let (head, head0) = (head_of(r1, b.hwpx), head_of(b.r0, b.hwpx));
    let same = head.is_some() && (head == head0 || head == head_of(b.o, b.hwpx));
    add(s, "⑥ 머리 정보를 견줌", 1);
    add(s, "⑥ 머리 정보가 다름", usize::from(!same));
    if !same {
        let _ = write!(note, " [{at:?}: 머리 {:?} {:?}]", head.map(|h| h.len()), head0.map(|h| h.len()));
    }
    let last_sec = base.sections.len() - 1;
    for k in if b.hwpx || at.sec == last_sec { vec![at.sec] } else { vec![at.sec, last_sec] } {
        let (Some(new), Some(old)) = (units_of(r1, b.hwpx, k), units_of(b.r0, b.hwpx, k)) else {
            add(s, "② 단위를 나누지 못함", 1);
            continue;
        };
        if new.len() != old.len() {
            add(s, "② 단위 수가 달라짐", 1);
            continue;
        }
        let hash = |u: &[u8]| -> Vec<u8> {
            let Ok(x) = std::str::from_utf8(u) else { return u.to_vec() };
            let pfx = x.trim_start_matches('<').split([':', ' ']).next().unwrap_or("hp");
            xml_hash(x, pfx).map_or_else(|_| u.to_vec(), |h| h.full.to_vec())
        };
        for (i, (x, y)) in new.iter().zip(&old).enumerate() {
            let last = !b.hwpx && k == last_sec && i + 1 == old.len();
            if k == at.sec && i == at.para {
                continue;
            }
            let same = if b.hwpx { hash(x) == hash(y) } else if last { x.starts_with(y) } else { x == y };
            add(s, format!("② {tag}: 파일에서 견준 다른 단위"), 1);
            add(s, format!("② {tag}: 파일에서 달라진 다른 단위{}", if last { "(마지막 단위의 꼬리 앞)" } else { "" }), usize::from(!same));
            if !same {
                let _ = write!(note, " [{at:?}: 구역 {k} 단위 {i}/{} 다름]", old.len());
            }
        }
        if k == at.sec && at.cell.is_none() {
            let (x, y) = (unit_lines(&new[at.para], b.hwpx), unit_lines(&old[at.para], b.hwpx));
            let drop = |v: &Option<Vec<Vec<i64>>>| v.as_ref().map(|v| v.iter().map(|l| l[1..].to_vec()).collect::<Vec<_>>());
            let steps: Vec<i64> = x.iter().flatten().zip(y.iter().flatten()).map(|(a, b)| a[0] - b[0]).collect();
            let fine = drop(&x) == drop(&y) && steps.iter().all(|d| [0, 8, 16].contains(d)) && steps.is_sorted();
            add(s, "② 본문: 파일에서 걸린 문단의 줄을 견줌", 1);
            add(s, "② 본문: 파일에서 걸린 문단의 줄이 달라짐", usize::from(!fine));
            if !fine {
                let n = |v: &Option<Vec<Vec<i64>>>| v.as_ref().map(Vec::len);
                let _ = write!(note, " [{at:?} {start}..{end}: 파일의 줄 {:?} → {:?}, 밀린 칸 {steps:?}]", n(&y), n(&x));
            }
        }
    }
}

fn run_doc(bytes: &[u8], light: bool) -> Doc {
    let mut d = Doc::default();
    let mut e = match DocEngine::open(bytes) {
        Ok(e) => e,
        Err(x) => {
            add(&mut d.sum, format!("열리지 않음 {:?}", x.code), 1);
            return d;
        }
    };
    d.pages = e.page_count();
    if !e.editability().editable {
        add(&mut d.sum, "보기만", 1);
        return d;
    }
    e.keep_r0_for_test();
    let Ok(base) = e.ensure_base_for_test() else {
        add(&mut d.sum, "보기만(첫 고침에서)", 1);
        return d;
    };
    let r0 = e.r0_for_test().expect("R0'").to_vec();
    let hwpx = e.format() == DocFormat::Hwpx;
    add(&mut d.sum, "고칠 수 있는 문서", 1);
    if !hwpx {
        let sec = base.paras.len() - 1;
        let what = match base.unit_lock(sec as u32, base.paras[sec].saturating_sub(1) as u32) {
            UnitLock::Open => "통째로 열림",
            UnitLock::Inner(_) => "안쪽만",
            UnitLock::Locked => "잠김",
        };
        add(&mut d.sum, format!("⑤ 마지막 단위 {what}"), 1);
    }
    count_line_heads(e.core_for_test(), &mut d.sum);
    let (body, cells) = if light {
        let long = |s: &Spot| s.get(paras(e.core_for_test(), s.sec)).line_segs.len() > 1;
        let mut all = Vec::new();
        for (sec, x) in e.core_for_test().document().sections.iter().enumerate() {
            let spots = (0..x.paragraphs.len()).map(|para| Spot { sec, para, cell: None });
            all.extend(spots.filter(|a| base.unit_open(a.sec as u32, a.para as u32) && !x.paragraphs[a.para].text.is_empty()));
        }
        let first = all.iter().copied().find(long).or(all.first().copied());
        (first.into_iter().collect::<Vec<_>>(), vec![])
    } else {
        count_open(bytes, &e, &base, &mut d.sum)
    };
    let b = Before { o: bytes, r0: &r0, hwpx };
    let long: Vec<Spot> = body.iter().copied().filter(|s| s.get(paras(e.core_for_test(), s.sec)).line_segs.len() > 2).collect();
    let mut picks: Vec<Spot> = Vec::new();
    for x in [body.first(), long.get(long.len() / 2), body.last(), body.get(body.len() / 2)].into_iter().flatten() {
        if picks.len() < SPOTS && !picks.contains(x) {
            picks.push(*x);
        }
    }
    if light {
        picks.truncate(1);
    }
    for (kind, at) in picks.into_iter().enumerate() {
        let kind = if light { 1 } else { kind };
        try_one(&mut e, &b, &base, at, kind, light, &mut d);
    }
    let tall = |s: &&Spot| s.get(paras(e.core_for_test(), s.sec)).line_segs.len() > 1;
    if let Some(at) = cells.iter().find(tall).or(cells.first()).copied() {
        try_one(&mut e, &b, &base, at, 1, light, &mut d);
    }
    d
}

fn collect(dir: &Path, ext: &str, out: &mut Vec<PathBuf>) {
    for p in std::fs::read_dir(dir).into_iter().flatten().flatten().map(|f| f.path()) {
        if p.is_dir() {
            collect(&p, ext, out);
        } else if p.extension().is_some_and(|e| e.eq_ignore_ascii_case(ext)) {
            out.push(p);
        }
    }
}

fn middle(mut v: Vec<f64>) -> (f64, f64) {
    v.sort_by(f64::total_cmp);
    (v.get(v.len() / 2).copied().unwrap_or(0.0), v.last().copied().unwrap_or(0.0))
}

#[test]
#[ignore = "메모 달기 재기: BITGEUL_CORPUS_DIR가 있을 때 --ignored로 돌린다"]
fn memo_measure() {
    let Some(dir) = std::env::var_os("BITGEUL_CORPUS_DIR") else { return eprintln!("BITGEUL_CORPUS_DIR 없음: 건너뜀") };
    let secs = env("BITGEUL_CORPUS_DOC_SECS", 300) as u64;
    let only: Vec<usize> = std::env::var("BITGEUL_GATE_ONLY").unwrap_or_default().split(',').filter_map(|v| v.trim().parse().ok()).collect();
    let mut bad = 0;
    for ext in ["hwpx", "hwp"] {
        let mut files = Vec::new();
        collect(Path::new(&dir), ext, &mut files);
        files.sort();
        let n = env("BITGEUL_PICK", 100).min(files.len());
        let mut picks: Vec<(usize, bool)> = (0..n).map(|i| (i * files.len() / n, false)).collect();
        let mut big: Vec<usize> = (0..files.len()).collect();
        big.sort_by_key(|&i| std::cmp::Reverse(std::fs::metadata(&files[i]).map_or(0, |m| m.len())));
        big.retain(|i| !picks.iter().any(|p| p.0 == *i));
        picks.extend(big.into_iter().take(env("BITGEUL_BIG", 10)).map(|i| (i, true)));
        if !only.is_empty() {
            picks = only.iter().filter(|i| **i < files.len()).map(|&i| (i, false)).collect();
        }
        let (mut sum, mut late, mut panics) = (Sum::new(), 0, 0);
        let mut large: Vec<(u32, [f64; 4], usize)> = Vec::new();
        for (i, light) in picks {
            let bytes = std::fs::read(&files[i]).expect("읽기");
            let (tx, rx) = std::sync::mpsc::channel();
            let work = std::thread::Builder::new().stack_size(bitgeul_core::session::WORKER_STACK_BYTES).spawn(move || {
                let _ = tx.send(run_doc(&bytes, light));
            });
            let work = work.expect("스레드");
            let t = Instant::now();
            match rx.recv_timeout(Duration::from_secs(secs)) {
                Ok(d) => {
                    eprintln!("{ext} {i}{} {}쪽 {:.0}ms{}", if light { " 큰 파일" } else { "" }, d.pages, ms(t), d.note);
                    if d.pages > 100 {
                        large.extend(d.times.iter().map(|x| (d.pages, x.0, x.1)));
                    }
                    if !light {
                        d.sum.into_iter().for_each(|(k, n)| *sum.entry(k).or_default() += n);
                    }
                }
                Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {
                    late += 1;
                    eprintln!("{ext} {i} 시간 초과");
                }
                Err(_) => {
                    panics += 1;
                    eprintln!("{ext} {i} 패닉 {}", work.join().is_err());
                }
            }
        }
        println!("==== {ext}: 시간 초과 {late}, 패닉 {panics} ====");
        sum.iter().for_each(|(k, n)| println!("  {k}: {n}"));
        println!("  ④ 100쪽 넘는 문서의 넣기 {}번(ms: 가운데 값 / 가장 큰 값)", large.len());
        for (k, name) in ["사본 뜨기", "rhwp 넣기", "되살리기", "다시 짜기"].into_iter().enumerate() {
            let (m, x) = middle(large.iter().map(|l| l.1[k]).collect());
            println!("    {name}: {m:.0} / {x:.0}");
        }
        let (m, x) = middle(large.iter().map(|l| l.1.iter().sum()).collect());
        println!("    모두: {m:.0} / {x:.0}");
        let (m, x) = middle(large.iter().map(|l| l.2 as f64 / 1e6).collect());
        println!("    사본 크기(MB): {m:.1} / {x:.1}, 쪽 수 가장 많은 것 {}", large.iter().map(|l| l.0).max().unwrap_or(0));
        bad += sum.iter().filter(|(k, _)| k.contains("되살림 → 줄이 달라진") || k.contains("⑥ 머리 정보가 다름")).map(|x| x.1).sum::<u64>();
    }
    assert_eq!(bad, 0, "되살려도 줄이 달라진 문단이나 머리 정보가 달라진 문서");
}
