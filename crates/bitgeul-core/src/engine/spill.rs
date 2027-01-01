//! 둘러싸기 개체 옆의 글이 쪽의 끝을 넘으면, 넘어간 줄부터 한/글처럼 전폭으로 접는다.
//!
//! `band.rs`는 문단들만 담은 작은 문서에서 개체 옆의 줄을 재므로 쪽의 끝을 모른다. 다음 쪽에는 개체가 없는데도 넘어간 줄이 좁게 남는다. rhwp는 그런 줄을
//! 그릴 때 문단을 전폭으로 다시 접으면서도 쪽을 나눌 때 정한 줄 번호로 그려, 접은 뒤의 줄 수를 넘은 글이 화면에서 사라졌다.
//!
//! 쪽이 어디서 나뉘는지는 각주와 외톨이줄 규칙에 따라 다르므로, 배치 끝에서 나뉜 쪽을 보고 고친다([`settle`]).
//! - 개체와 다른 쪽에 놓인 줄이 좁으면 그 줄부터 전폭으로 다시 접는다. 앞의 줄은 그대로다.
//! - 앞의 글이 줄어 넘어갔던 줄이 개체 옆으로 돌아왔으면 그 문단을 다시 좁게 잰다. 다음 쪽에 남은 줄은 다시 전폭이 된다.
//!
//! 고치기 전부터 있던 자리는 그대로면 두고([`Crossed`]), rhwp가 잰 줄이라는 표지가 있는 문단은 저장본에 줄이 적히지 않으므로 두고, 여러 단 구역은 다루지 않는다.
//! 위쪽의 글을 고쳐도 뒤의 개체가 쪽 끝에 닿을 수 있어, 바꾼 줄은 되돌릴 수 있게 따로 적는다([`Spilt`]).

use std::collections::BTreeMap;
use std::hash::{DefaultHasher, Hash, Hasher};

use rhwp::model::document::Section;
use rhwp::model::paragraph::{LineSeg, Paragraph};
use rhwp::DocumentCore;

use super::band::{body_rows, body_width, bottom, common, floats, flow_end, follow, hosts, lift, marked, on_axis, reach_down, slide, top, trimmed, Bench, Side, Watched, CARVED, FAR};
use super::clash;
use super::edit::{rhwp_err, LINE_BREAK};
use super::error::EngineError;
use super::format::{seg_advance, seg_end, Frame};
use super::host_row::line_of;
use super::journal::EditJournal;
use super::page_lines::{Start, Starts};
use super::place::first_page;
use super::zone::has_columns;

/// 외톨이줄 규칙으로 쪽이 한 줄씩 당겨질 수 있어 몇 번 되풀이한다.
const ROUNDS: usize = 8;

/// 고치기 전, 구역에서 개체와 다른 쪽으로 넘어가 있던 문단들.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Crossed {
    section: u32,
    /// 고칠 첫 문단. 그 앞은 보지 않는다.
    from: usize,
    /// 문단의 지문([`print`])과 구역의 끝에서 센 자리마다, 넘어간 첫 줄과 그 문단이 [`Turn`]에 들었는가. 들지 않은 것은 그 뒤에 이어져 다음 쪽에 있던
    /// 문단으로, 위의 글이 줄면 개체 옆으로 올라올 수 있다.
    lines: BTreeMap<(u64, usize), (usize, bool)>,
}

/// 줄을 바꾼 문단 하나의 바꾸기 전 줄. 고친 문단보다 뒤에 있으므로 구역의 끝에서부터 센다.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Spilt {
    section: u32,
    from_end: usize,
    text: u64,
    frame: Frame,
}

/// 개체 옆에서 쪽이 넘어가는 자리.
struct Turn {
    /// 개체의 문단.
    host: usize,
    /// 다음 쪽의 첫 줄.
    start: Start,
    /// 쪽이 나뉘지 않았다면 개체의 아래 끝보다 위에 놓일 마지막 문단. 위의 글이 밀려 내려와 개체보다 아래에 놓인 줄도 좁은 채일 수 있어, 좁은 줄이 이어지는
    /// 문단까지 본다.
    last: usize,
    /// 넘어간 줄이 개체 때문에 좁을 수 있는가. 아니어도 위의 글이 줄면 개체 옆으로 돌아올 수 있으므로 고치기 전의 자리는 적어 둔다([`Crossed`]).
    near: bool,
}

fn hash(value: impl Hash) -> u64 {
    let mut h = DefaultHasher::new();
    value.hash(&mut h);
    h.finish()
}

/// 글과 줄 나눔의 지문.
fn print(p: &Paragraph) -> u64 {
    hash((&p.text, p.line_segs.iter().map(|l| (l.text_start, l.column_start, l.segment_width)).collect::<Vec<_>>()))
}

/// 줄을 고쳐도 되는 문단인가: 저장본에 적힐 줄이 있다.
fn open(p: &Paragraph, axis: bool) -> bool {
    !p.line_segs.is_empty() && !marked(p) && !(axis && p.source_line_seg_vertical_pos.is_none())
}

/// `host`번 문단의 처음에서 줄 `to`까지의 높이. 쪽이 바뀌어 자리를 다시 세는 데는 앞 줄에 이어진 것으로 센다.
fn span(paras: &[Paragraph], host: usize, to: Start) -> i64 {
    let lines = paras[host..=to.0].iter().zip(host..).flat_map(|(p, i)| p.line_segs.iter().enumerate().map(move |(l, s)| ((i, l), s)));
    let mut far = 0;
    let mut prev: Option<&LineSeg> = None;
    for (at, line) in lines {
        far += prev.map_or(0, |a| i64::from(if line.vertical_pos >= a.vertical_pos { line.vertical_pos - a.vertical_pos } else { seg_advance(a) }));
        if at >= to {
            return far;
        }
        prev = Some(line);
    }
    far
}

/// 문단 `i`에 달린 둘러싸기 개체가 놓인 첫 줄.
fn anchor(p: &Paragraph) -> Option<usize> {
    let at = p.controls.iter().position(floats)?;
    Some(line_of(p, at).unwrap_or(0))
}

/// `page`에서 시작하는 쪽에 놓인 `host`번 문단의 자리와 그 개체의 아래 끝.
fn seat(section: &Section, page: Start, host: usize) -> Option<(i32, i32)> {
    let paras = &section.paragraphs;
    let home = paras[page.0].line_segs.get(page.1)?.vertical_pos;
    let here = top(&paras[host]).unwrap_or(home).saturating_sub(home);
    let above = body_rows(section).0;
    let low = paras[host].controls.iter().filter(|c| floats(c)).filter_map(common).map(|c| bottom(c, here, above)).max()?;
    Some((here, low))
}

/// 고칠 문단 `from..=to`가 앞 쪽의 개체 옆에서 이어진 것이면, 개체 문단부터 이어지는 문단들의 끝까지. rhwp는 그런 문단을 고쳐도 개체 문단부터 다시 잰다.
pub(super) fn carried(core: &DocumentCore, s: u32, from: usize, to: usize) -> Option<(usize, usize)> {
    let section = core.document().sections.get(s as usize).filter(|sec| !has_columns(sec))?;
    let paras = &section.paragraphs;
    let host = (0..from).rev().take(FAR).find(|i| hosts(&paras[*i])).filter(|_| !paras[from..=to].iter().any(hosts))?;
    // 값싼 셈으로 먼저 거른다.
    span(paras, host, (from, 0)).checked_sub(reach_down(&paras[host])?).filter(|d| *d < 0)?;
    let pages = Starts::default().of(core, s);
    let page = |at: Start| pages.starts.iter().skip(1).flatten().rfind(|start| **start <= at).copied();
    let home = page((host, anchor(&paras[host])?));
    if page((from, 0)) == home {
        return None;
    }
    let (here, low) = seat(section, home.unwrap_or((0, 0)), host)?;
    // rhwp는 쪽 끝에 걸려 위로 올라간 개체도 개체 문단의 자리에서부터 그 높이만큼 비킨다.
    let tall = paras[host].controls.iter().filter(|c| floats(c)).filter_map(common).map(|c| c.height as i32 + i32::from(c.margin.top) + i32::from(c.margin.bottom)).max()?;
    let far = i64::from(low.saturating_sub(here).max(tall));
    let near = |k: usize| span(paras, host, (k, 0)) < far;
    near(from).then(|| (host, (to + 1..paras.len()).find(|k| hosts(&paras[*k]) || !near(*k)).unwrap_or(paras.len())))
}

/// 구역의 `page`번째 쪽에 `host`번 문단의 둘러싸기 개체가 그려졌는가.
fn drawn(core: &DocumentCore, s: u32, page: usize, host: usize) -> bool {
    let list = &core.document().sections[s as usize].paragraphs[host].controls;
    let first = first_page(core, (s, 0)).unwrap_or(0);
    clash::controls(core, s as usize, first + page as u32).keys().any(|(p, k)| *p == host && list.get(*k).is_some_and(floats))
}

/// 구역 `s`에서 개체의 뒤에 이어진 글이 쪽을 넘어가는 자리들.
fn turns(core: &DocumentCore, s: u32, starts: &[Option<Start>]) -> Vec<Turn> {
    let doc = core.document();
    let section = &doc.sections[s as usize];
    let paras = &section.paragraphs;
    let body = body_width(section);
    // 정말 좁은지는 접어 보고 안다. 여기서는 문단의 여백과 들여쓰기를 뺀 너비로 어림한다.
    let slim = |(k, line): Start| {
        let (side, indent) = doc.doc_info.para_shapes.get(usize::from(paras[k].para_shape_id)).map_or((0, 0), |x| (x.margin_left.saturating_add(x.margin_right) / 2, x.indent / 2));
        let full = |l: usize| body - side - if l == 0 { indent.max(0) } else { (-indent).max(0) };
        paras[k].line_segs.iter().enumerate().skip(line).any(|(l, x)| x.segment_width + CARVED < full(l))
    };
    let mut out = Vec::new();
    for (i, w) in starts.windows(2).enumerate() {
        let (from, Some(start)) = (w[0].unwrap_or((0, 0)), w[1]) else { continue };
        let Some((host, line)) = (from.0..=start.0).rev().find_map(|i| Some((i, anchor(paras.get(i)?)?))) else { continue };
        // 개체가 다음 쪽에 있거나 앞 쪽에서 이어진 문단에 있다.
        if (host, line) >= start || (host, line) < from {
            continue;
        }
        // rhwp는 쪽을 넘는 문단에 달린 글상자와, 앞 쪽에 다 들어가지 않는 그림을 다음 쪽에 그린다. 넘어간 줄을 펴면 그 밑에 깔린다.
        if host == start.0 && drawn(core, s, i + 1, host) {
            continue;
        }
        let Some((here, low)) = seat(section, from, host) else { continue };
        let beside = |to: Start| i64::from(here) + span(paras, host, to) < i64::from(low);
        let more = (start.0 + 1..paras.len()).take(FAR).take_while(|k| !hosts(&paras[*k]) && (slim((*k, 0)) || beside((*k, 0))));
        let last = more.last();
        out.push(Turn { host, start, last: last.unwrap_or(start.0), near: last.is_some() || beside(start) || slim(start) });
    }
    out
}

impl Turn {
    /// 넘어간 문단과 그 첫 줄.
    fn paras(&self) -> impl Iterator<Item = Start> + use<> {
        let (para, line) = self.start;
        (para..=self.last).map(move |k| (k, if k == para { line } else { 0 }))
    }
}

/// 다루는 구역과 그 쪽의 첫 줄들.
fn section<'a>(core: &'a DocumentCore, journal: &EditJournal, s: u32, starts: &Starts) -> Option<(&'a Section, Vec<Option<Start>>)> {
    let sec = core.document().sections.get(s as usize).filter(|sec| !has_columns(sec) && sec.paragraphs.iter().any(hosts))?;
    if journal.refolded(s) || journal.flat.contains(&s) {
        return None;
    }
    Some((sec, starts.of(core, s).starts.clone())).filter(|(_, starts)| starts.len() > 1)
}

impl Crossed {
    /// `from`번 문단부터 고치기 전에 부른다.
    pub(super) fn of(core: &DocumentCore, journal: &EditJournal, s: u32, from: usize) -> Crossed {
        let mut lines = BTreeMap::new();
        if let Some((sec, starts)) = section(core, journal, s, &Starts::default()) {
            for turn in turns(core, s, &starts) {
                let paras = &sec.paragraphs;
                let later = (turn.last + 1..paras.len()).take(FAR).take_while(|k| !hosts(&paras[*k])).map(|k| (k, 0, false));
                let list = turn.paras().map(|(k, line)| (k, line, true)).chain(later);
                lines.extend(list.map(|(k, line, turned)| ((print(&paras[k]), paras.len() - k), (line, turned))));
            }
        }
        Crossed { section: s, from, lines }
    }

    fn held(&self, p: &Paragraph, line: usize) -> bool {
        let same = print(p);
        self.lines.range((same, 0)..=(same, usize::MAX)).any(|(_, was)| *was == (line, true))
    }
}

/// 배치 끝에서 쪽이 나뉜 뒤에 부른다. 줄을 바꾸었으면 `true`다. `bands`가 되돌릴 문단은 따로 적지 않는다. `starts`는 지금의 쪽들이다.
pub(super) fn settle(core: &mut DocumentCore, journal: &mut EditJournal, bands: &[Watched], crossed: &[Crossed], starts: &Starts) -> Result<bool, EngineError> {
    let mut any = false;
    for c in crossed {
        for _ in 0..ROUNDS {
            let mut new = narrowed(core, journal, c, starts);
            if new.is_empty() {
                new = widened(core, journal, c, starts);
            }
            if new.is_empty() {
                break;
            }
            note(core, journal, bands, c.section, &new);
            starts.forget();
            lay(core, c.section, new)?;
            any = true;
        }
    }
    Ok(any)
}

/// 바꿀 문단의 지금 줄을 적어 둔다.
fn note(core: &DocumentCore, journal: &mut EditJournal, bands: &[Watched], s: u32, new: &[(usize, Paragraph)]) {
    let paras = &core.document().sections[s as usize].paragraphs;
    for (i, _) in new {
        let from_end = paras.len() - i;
        let known = bands.iter().map(Watched::reach).any(|(section, range)| section == s && range.contains(i));
        if !known && !journal.spilt.iter().any(|x| (x.section, x.from_end) == (s, from_end)) {
            journal.spilt.push(Spilt { section: s, from_end, text: hash(&paras[*i].text), frame: Frame::of(&paras[*i]) });
        }
    }
}

/// 문단들의 줄을 바꾸고 뒤를 그만큼 민 다음 쪽을 다시 나눈다.
fn lay(core: &mut DocumentCore, s: u32, new: Vec<(usize, Paragraph)>) -> Result<(), EngineError> {
    core.begin_batch_native().map_err(rhwp_err("쪽을 넘은 줄: 배치"))?;
    let paras = &mut core.document_mut().sections[s as usize].paragraphs;
    new.iter().for_each(|(i, p)| place(paras, *i, &Frame::of(p)));
    let done = core.refresh_section_native(s as usize).map(drop).map_err(rhwp_err("쪽을 넘은 줄"));
    core.end_batch_native().map_err(rhwp_err("쪽을 넘은 줄: 쪽 나누기"))?;
    done
}

/// `i`번 문단에 줄 배치를 지금 자리에 놓고, 높이가 달라진 만큼 뒤 문단들을 민다.
fn place(paras: &mut [Paragraph], i: usize, frame: &Frame) {
    let Some((p, rest)) = paras[i..].split_first_mut() else { return };
    let (was, end) = (top(p), seg_end(p));
    frame.put(p);
    was.into_iter().for_each(|y| slide(p, y));
    follow(rest, end, seg_end(p));
}

/// `was`를 `line`번 줄부터 다시 잰 `p`에서 표지를 떼고, 받은 자리를 따로 지닌 문단이면 그 자리도 적는다.
fn written(mut p: Paragraph, was: &Paragraph, line: usize) -> Paragraph {
    Frame::of(&p).stamped(false).put(&mut p);
    p.source_line_seg_vertical_pos = was.source_line_seg_vertical_pos.as_ref().and_then(|held| {
        let by = held.get(line)?.saturating_sub(was.line_segs.get(line)?.vertical_pos);
        let rest = p.line_segs[line..].iter().map(|l| l.vertical_pos.saturating_add(by));
        Some(held[..line].iter().copied().chain(rest).collect())
    });
    p
}

/// 받은 줄이면, 개체 옆의 좁은 줄과 왼쪽이나 오른쪽 끝이 같은 줄이 있을 때만 그 개체 때문에 좁다고 본다. 다음 쪽의 다른 개체를 비킨 줄일 수 있다.
fn ours(paras: &[Paragraph], turn: &Turn, p: &Paragraph, line: usize, wide: &Paragraph) -> bool {
    if !p.layout_space_metrics.is_empty() {
        return true;
    }
    let ends = |l: &LineSeg| (l.column_start, l.column_start.saturating_add(l.segment_width));
    let before = paras[turn.host..=turn.start.0].iter().zip(turn.host..).flat_map(|(p, i)| p.line_segs.iter().enumerate().filter(move |(l, _)| (i, *l) < turn.start).map(|(_, l)| l));
    let near: Vec<(i32, i32)> = before.map(ends).collect();
    let (left, right) = wide.line_segs.iter().map(ends).fold((i32::MAX, 0), |(a, b), e| (a.min(e.0), b.max(e.1)));
    p.line_segs[line..].iter().map(ends).any(|(a, b)| near.iter().any(|e| a > left + CARVED && a == e.0 || b + CARVED < right && b == e.1))
}

/// 개체와 다른 쪽에 놓인 좁은 줄을 전폭으로 접은 문단들.
fn widened(core: &DocumentCore, journal: &EditJournal, c: &Crossed, starts: &Starts) -> Vec<(usize, Paragraph)> {
    let Some((sec, starts)) = section(core, journal, c.section, starts) else { return Vec::new() };
    let axis = journal.hwpx && on_axis(sec);
    let paras = &sec.paragraphs;
    let mut out = Vec::new();
    for turn in turns(core, c.section, &starts).into_iter().filter(|t| t.near && t.last >= c.from) {
        if turn.paras().all(|(k, line)| c.held(&paras[k], line)) {
            continue;
        }
        for (k, line) in turn.paras().filter(|(k, _)| open(&paras[*k], axis)) {
            let p = &paras[k];
            let Some(mut wide) = Bench::of(core, c.section as usize, k, &paras[k..=k]).and_then(|mut b| b.wide(0)) else { continue };
            // 첫 줄과 이어지는 줄은 들여쓰기만큼 너비가 다르다.
            let full = |i: usize| wide.line_segs.get(i.min(1)).or(wide.line_segs.first()).map_or(0, |l| l.segment_width);
            let narrow = (line..p.line_segs.len()).any(|i| p.line_segs[i].segment_width + CARVED < full(i));
            if !narrow || !ours(paras, &turn, p, line, &wide) {
                continue;
            }
            if line > 0 {
                let Some(rest) = refolded(core, c.section as usize, k, line) else { continue };
                wide = rest;
            }
            out.push((k, written(wide, p, line)));
        }
    }
    out
}

/// `k`번 문단의 `line`번 줄부터 전폭으로 다시 접은 문단. 그 자리에 줄 나눔을 넣고 접어, 첫 줄에만 드는 들여쓰기와 번호가 이어지는 줄에 들지 않게 한다.
fn refolded(core: &DocumentCore, s: usize, k: usize, line: usize) -> Option<Paragraph> {
    let p = &core.document().sections[s].paragraphs[k];
    let from = p.line_segs[line].text_start;
    let at = p.char_offsets.iter().position(|o| *o >= from).unwrap_or(p.char_offsets.len());
    let mut cut = p.clone();
    let put = cut.insert_text_at(at, LINE_BREAK);
    if cut.char_offsets.get(put) != Some(&from) {
        return None;
    }
    let wide = Bench::of(core, s, k, std::slice::from_ref(&cut))?.wide(0)?;
    let first = wide.line_segs.iter().position(|l| l.text_start == from + 1)?;
    let by = p.line_segs[line].vertical_pos.saturating_sub(wide.line_segs[first].vertical_pos);
    let rest = wide.line_segs[first..].iter().map(|l| LineSeg { text_start: l.text_start - 1, vertical_pos: l.vertical_pos.saturating_add(by), ..l.clone() });
    let mut out = p.clone();
    out.line_segs.truncate(line);
    out.line_segs.extend(rest);
    if !p.layout_space_metrics.is_empty() {
        out.layout_space_metrics.retain(|(at, _)| *at < from);
        out.layout_space_metrics.extend(wide.layout_space_metrics.iter().filter(|(at, _)| *at > from).map(|(at, m)| (at - 1, *m)));
    }
    Some(out)
}

/// 넘어갔던 줄이 개체 옆으로 돌아온 문단들을 다시 좁게 잰 것.
fn narrowed(core: &DocumentCore, journal: &EditJournal, c: &Crossed, starts: &Starts) -> Vec<(usize, Paragraph)> {
    if c.lines.is_empty() {
        return Vec::new();
    }
    // 쪽이 하나로 줄었을 수도 있다.
    let s = c.section as usize;
    let Some(sec) = core.document().sections.get(s).filter(|sec| !has_columns(sec) && !journal.refolded(c.section) && sec.paragraphs.iter().any(hosts)) else { return Vec::new() };
    let starts: Vec<Start> = starts.of(core, c.section).starts.iter().skip(1).flatten().copied().collect();
    let axis = journal.hwpx && on_axis(sec);
    let paras = &sec.paragraphs;
    let page = |at: Start| starts.partition_point(|start| *start <= at);
    // 개체 문단마다, 옆으로 돌아온 문단과 (넘어갔던 첫 줄, 개체와 같은 쪽에 놓인 줄의 수).
    let mut back: BTreeMap<usize, Vec<(usize, usize, usize)>> = BTreeMap::new();
    for (k, p) in paras.iter().enumerate().skip(c.from.saturating_sub(1)).filter(|(_, p)| open(p, axis)) {
        // 빈 문단처럼 글과 줄이 같은 문단이 여럿일 수 있어 자리도 본다. 고친 문단보다 뒤에 있으므로 끝에서 센 자리는 그대로다.
        let Some(&(was, _)) = c.lines.get(&(print(p), paras.len() - k)) else { continue };
        let Some((host, line)) = (0..=k).rev().take(FAR).find_map(|i| Some((i, anchor(&paras[i])?))) else { continue };
        // 쪽을 넘는 문단의 글상자처럼 다음 쪽에 그려지는 개체면 그 쪽의 글이 옆이다.
        let home = page((host, line));
        let home = home + usize::from(page((host, paras[host].line_segs.len())) > home && drawn(core, c.section, home + 1, host));
        let here = (0..p.line_segs.len()).take_while(|l| page((k, *l)) <= home).count();
        if here > was {
            back.entry(host).or_default().push((k, was, here));
        }
    }
    let mut out = Vec::new();
    for (host, list) in back {
        let last = list.last().map_or(host, |x| x.0);
        let end = flow_end(sec, host, last);
        let by = lift(core, sec, c.section, host);
        let Some(mut bench) = Bench::of(core, s, host, &paras[host..end]) else { continue };
        for (k, p) in paras.iter().enumerate().take(last + 1).skip(host) {
            // 쪽을 넘어 자리를 다시 센 문단은 개체 문단에 이어진 자리로 본다.
            let tops = top(&paras[host]).map(|t| t.saturating_add(i32::try_from(span(paras, host, (k, 0))).unwrap_or(i32::MAX)));
            let at = tops.map(|t| t.saturating_add(by)).filter(|y| !bench.unsure(k - host, Some(*y)));
            bench.measure(k - host, at);
            let Some((_, was, here)) = list.iter().find(|x| x.0 == k).filter(|_| bench.side(k - host) == Side::Beside) else { continue };
            let new = trimmed(bench.para(k - host));
            let over = |i: &usize| new.line_segs.get(*i).is_some_and(|l| l.segment_width + CARVED < p.line_segs[*i].segment_width);
            if (*was..*here).any(|i| over(&i)) {
                out.push((k, written(new, p, 0)));
            }
        }
    }
    out
}

/// 되돌린 문서에 적어 둔 줄을 놓는다.
pub(super) fn put(core: &mut DocumentCore, spilt: &[Spilt]) -> Result<(), EngineError> {
    let mut list: Vec<&Spilt> = spilt.iter().collect();
    list.sort_by_key(|x| (x.section, std::cmp::Reverse(x.from_end)));
    let mut sections = Vec::new();
    for x in list {
        let Some(sec) = core.document_mut().sections.get_mut(x.section as usize) else { continue };
        let Some(i) = sec.paragraphs.len().checked_sub(x.from_end).filter(|i| sec.paragraphs.get(*i).is_some_and(|p| hash(&p.text) == x.text)) else { continue };
        place(&mut sec.paragraphs, i, &x.frame);
        sections.push(x.section);
    }
    sections.dedup();
    sections.into_iter().try_for_each(|s| core.refresh_section_native(s as usize).map(drop).map_err(rhwp_err("되돌리기: 쪽을 넘은 줄")))
}

/// 이어 친 글을 한 묶음으로 되돌릴 때, 처음 바꾸기 전의 줄만 남긴다.
pub(super) fn absorb(first: &mut Vec<Spilt>, more: Vec<Spilt>) {
    for x in more {
        if !first.iter().any(|f| (f.section, f.from_end) == (x.section, x.from_end)) {
            first.push(x);
        }
    }
}
