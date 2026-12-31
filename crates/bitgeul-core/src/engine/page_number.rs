//! 쪽 번호(`EditCmd::SetPageNumber`, 두 번째 바퀴 N2).
//!
//! 쪽 번호 위치는 문단에 든 컨트롤이다. 놓인 **쪽부터** 구역 끝까지 보이고, 뒤 구역은 제 것이 나올 때까지 앞 구역 것을
//! 잇는다(docs/dev/M4-조사.md "덧붙임"). 그래서 할 일을 이렇게 가른다.
//!
//! - 고치기: 보이는 쪽 번호가 구역에 있으면 **그 자리에서** 자리·모양·줄표만 바꾼다. 문단은 옮기지 않는다(표지 다음 쪽부터
//!   번호가 나오는 문서는 그대로 그 쪽부터다). 앞뒤 글자와 사용자 기호는 지킨다.
//! - 넣기: 없으면 구역 첫 문단에 넣고, 그 문단을 지켜야 하면 구역 첫 쪽에서 시작하는 다른 열린 문단에 넣는다. 놓을 문단은
//!   엔진이 고른다(`DocEngine::exec_page_number`).
//! - 지우기(자리 0): 컨트롤까지 지운다. 앞 구역의 번호가 이어지는 구역이면 "없음"(자리 0)을 하나 넣어 잇지 않게 한다.
//! - 이미 그런 것은 할 일이 없다: 기록·수정 번호를 남기지 않는다. 되돌리기는 명령 전 문서 사본이다.
use rhwp::model::control::{Control, PageNumberPos};
use rhwp::model::paragraph::{CharShapeRef, Paragraph};
use rhwp::DocumentCore;

use super::edit::{start_pos, touch, Applied};
use super::error::EngineError;
use super::journal::EditJournal;
use super::page_break::with_snapshot;
use crate::protocol::{EditCmd, ErrorCode};

/// rhwp 조판 부호 이름(지울 때 고른다).
const CODE_NAME: &str = "쪽 번호 위치";
/// 자리(HWP 표 150: 0 없음, 1~3 위, 4~6 아래, 7~10 바깥·안쪽)와 번호 모양(표 134)의 끝.
const POS_MAX: u8 = 10;
const STYLE_MAX: u8 = 16;
/// 네 기호 되풀이·사용자 기호. 화면이 새로 고르지는 않지만, 이 모양인 것의 자리만 옮길 때 그대로 돌아온다.
const STYLE_SYMBOLS: [u8; 2] = [0x80, 0x81];

/// 구역에 든 쪽 번호 위치 하나. `path`는 표 칸 길(컨트롤, 칸, 칸 문단)이고 본문이면 비었다.
struct Spot {
    para: usize,
    path: Vec<(usize, usize, usize)>,
    control: usize,
    value: PageNumberPos,
}

/// 조판이 구역의 쪽 번호로 읽는 것과 같은 자리(본문 문단과 표 칸)를 문서 차례로.
fn spots(paras: &[Paragraph]) -> Vec<Spot> {
    fn walk(p: &Paragraph, top: usize, path: &mut Vec<(usize, usize, usize)>, out: &mut Vec<Spot>) {
        for (ci, c) in p.controls.iter().enumerate() {
            match c {
                Control::PageNumberPos(v) => out.push(Spot { para: top, path: path.clone(), control: ci, value: v.clone() }),
                Control::Table(t) => {
                    for (cell, q) in t.cells.iter().enumerate().flat_map(|(i, c)| c.paragraphs.iter().enumerate().map(move |q| (i, q))) {
                        path.push((ci, cell, q.0));
                        walk(q.1, top, path, out);
                        path.pop();
                    }
                }
                _ => {}
            }
        }
    }
    let mut out = Vec::new();
    for (i, p) in paras.iter().enumerate() {
        walk(p, i, &mut Vec::new(), &mut out);
    }
    out
}

/// 쪽 번호가 든 문단(표 칸 길을 따라간다).
fn owner<'a>(paras: &'a [Paragraph], s: &Spot) -> Option<&'a Paragraph> {
    s.path.iter().try_fold(paras.get(s.para)?, |p, &(ci, cell, para)| match p.controls.get(ci)? {
        Control::Table(t) => t.cells.get(cell)?.paragraphs.get(para),
        _ => None,
    })
}

fn owner_mut<'a>(paras: &'a mut [Paragraph], s: &Spot) -> Option<&'a mut Paragraph> {
    let mut p = paras.get_mut(s.para)?;
    for &(ci, cell, para) in &s.path {
        let Control::Table(t) = p.controls.get_mut(ci)? else { return None };
        p = t.cells.get_mut(cell)?.paragraphs.get_mut(para)?;
    }
    Some(p)
}

fn spot_mut<'a>(paras: &'a mut [Paragraph], s: &Spot) -> Option<&'a mut PageNumberPos> {
    match owner_mut(paras, s)?.controls.get_mut(s.control)? {
        Control::PageNumberPos(v) => Some(v),
        _ => None,
    }
}

fn section(core: &DocumentCore, s: u32) -> Result<&[Paragraph], EngineError> {
    core.document().sections.get(s as usize).map(|s| s.paragraphs.as_slice()).ok_or_else(EngineError::bad_position)
}

/// 앞 구역들에서 이어 오는 쪽 번호(자리 0이면 없음과 같아 `None`).
fn inherited(core: &DocumentCore, s: u32) -> Option<PageNumberPos> {
    let before = core.document().sections.get(..s as usize)?;
    let last = before.iter().rev().find_map(|x| spots(&x.paragraphs).pop())?;
    (last.value.position != 0).then_some(last.value)
}

/// 구역에 지금 보이는 쪽 번호. 없으면 `None`.
pub(crate) fn current(core: &DocumentCore, s: u32) -> Result<Option<PageNumberPos>, EngineError> {
    let own = spots(section(core, s)?);
    if own.is_empty() {
        return Ok(inherited(core, s));
    }
    Ok(own.into_iter().rev().map(|x| x.value).find(|v| v.position != 0))
}

/// 자리·모양·줄표만 바꾼 값. 나머지(앞뒤 글자, 사용자 기호, 줄표로 쓰던 글자)는 `old`의 것이다.
fn changed(old: &PageNumberPos, pos: u8, style: u8, dash: bool) -> PageNumberPos {
    let dash_char = match (dash, old.dash_char) {
        (false, _) => '\0',
        (true, '\0') => '-',
        (true, c) => c,
    };
    PageNumberPos { position: pos, format: style, dash_char, ..old.clone() }
}

/// 구역에 쪽 번호가 여럿이면(앞은 ⅰ, 뒤는 1 따위) 지금 값(`shown`)에서 **달라진 것만** 모두에 바꾼다. 자리만 옮기면 저마다의 모양이 남는다.
fn follow(old: &PageNumberPos, shown: &PageNumberPos, pos: u8, style: u8, dash: bool) -> PageNumberPos {
    changed(
        old,
        if pos == shown.position { old.position } else { pos },
        if style == shown.format { old.format } else { style },
        if dash == (shown.dash_char != '\0') { old.dash_char != '\0' } else { dash },
    )
}

fn same(a: &PageNumberPos, b: &PageNumberPos) -> bool {
    (a.position, a.format, a.dash_char) == (b.position, b.format, b.dash_char)
}

/// 명령이 지금 문서에서 할 일.
enum Act {
    /// 보이는 쪽 번호들을 그 자리에서 고친다(지금 값과 견줘 달라진 것만).
    Rewrite(PageNumberPos),
    /// 구역의 것을 모두 지운다.
    Erase,
    /// 구역의 것을 모두 지우고 고른 문단에 하나 넣는다.
    Put(PageNumberPos),
}

/// 할 일과 고칠 최상위 문단들(이 문단들이 통째로 열려 있어야 한다. 새로 놓을 문단은 따로 고른다).
pub(crate) struct Plan {
    act: Act,
    pub(crate) paras: Vec<u32>,
}

impl Plan {
    /// 놓을 문단이 있어야 하나.
    pub(crate) fn puts(&self) -> bool {
        matches!(self.act, Act::Put(_))
    }
}

/// 문서를 보지 않는 검사: 자리와 모양의 범위.
pub(crate) fn precheck(pos: u8, style: u8) -> Result<(), EngineError> {
    if pos > POS_MAX || (style > STYLE_MAX && !STYLE_SYMBOLS.contains(&style)) {
        return Err(EngineError::new(ErrorCode::BadArgs, "쪽 번호의 자리나 모양 값이 범위 밖"));
    }
    Ok(())
}

/// 할 일. 이미 그런 상태면 `None`.
pub(crate) fn plan(core: &DocumentCore, cmd: &EditCmd) -> Result<Option<Plan>, EngineError> {
    let EditCmd::SetPageNumber { section: s, pos, style, dash, .. } = cmd else {
        return Err(EngineError::bad_position());
    };
    let own = spots(section(core, *s)?);
    let from = inherited(core, *s);
    let shown: Vec<&Spot> = own.iter().filter(|x| x.value.position != 0).collect();
    let (act, touched): (Act, Vec<&Spot>) = if *pos == 0 {
        match from {
            // 앞 구역 것이 이어지지 않게 "없음"을 넣는다. 이미 "없음"만 있으면 할 일이 없다.
            Some(_) if !own.is_empty() && shown.is_empty() => return Ok(None),
            Some(v) => (Act::Put(PageNumberPos { position: 0, ..own.last().map_or(v, |x| x.value.clone()) }), own.iter().collect()),
            None if shown.is_empty() => return Ok(None),
            None => (Act::Erase, own.iter().collect()),
        }
    } else if let Some(now) = shown.last() {
        if same(&now.value, &changed(&now.value, *pos, *style, *dash)) {
            return Ok(None);
        }
        (Act::Rewrite(now.value.clone()), shown)
    } else {
        // 제 것이 없고 앞 구역 것이 이미 그 모양으로 이어지면 할 일이 없다.
        if own.is_empty() && from.as_ref().is_some_and(|v| same(v, &changed(v, *pos, *style, *dash))) {
            return Ok(None);
        }
        let old = own.last().map(|x| x.value.clone()).or(from).unwrap_or_default();
        (Act::Put(changed(&old, *pos, *style, *dash)), own.iter().collect())
    };
    let mut paras: Vec<u32> = touched.iter().map(|x| x.para as u32).collect();
    paras.dedup();
    Ok(Some(Plan { act, paras }))
}

/// 놓을 문단을 구역 처음부터 훑는다: 첫 문단, 아니면 구역 첫 쪽에서 시작하는 문단 가운데 `open`인 첫 문단.
pub(crate) fn place(core: &DocumentCore, s: u32, open: impl Fn(u32) -> bool) -> Result<Option<u32>, EngineError> {
    let paras = section(core, s)?;
    if open(0) {
        return Ok(Some(0));
    }
    let page = |p: usize| -> Option<u64> {
        let v: serde_json::Value = serde_json::from_str(&core.get_page_of_position_native(s as usize, p).ok()?).ok()?;
        v["page"].as_u64()
    };
    let Some(first) = page(0) else { return Ok(None) };
    // 문단 맨 앞에 8칸짜리 자리를 끼운다. 맨 앞에서 시작하는 누름틀·제목 차례 표시와 앞 문단에서 이어지는 필드의 끝은
    // 그 자리와 차례가 얽히므로 그런 문단은 건너뛴다.
    let simple = |p: &Paragraph| {
        p.field_ranges.iter().all(|r| r.start_char_idx > 0) && p.title_marks.is_empty() && p.orphan_field_ends.is_empty()
    };
    Ok((1..paras.len())
        .take_while(|p| page(*p) == Some(first))
        .find(|p| simple(&paras[*p]) && open(*p as u32))
        .map(|p| p as u32))
}

/// 문단 안(표 칸)에 엔진이 만들어 낸 줄(tag bit 31)이 있는가. 줄 배치 없이 저장된 문서의 표가 그렇다. 이런 문단을 통째로 다시
/// 적으면 받은 파일에 없던 줄이 저장본에서 받은 줄로 읽혀 쪽 수가 달라질 수 있다.
pub(crate) fn has_made_lines(core: &DocumentCore, s: u32, para: u32) -> bool {
    fn made(p: &Paragraph) -> bool {
        p.controls.iter().any(|c| match c {
            Control::Table(t) => t
                .cells
                .iter()
                .flat_map(|c| &c.paragraphs)
                .any(|q| q.line_segs.iter().any(|l| l.tag & 0x8000_0000 != 0) || made(q)),
            _ => false,
        })
    }
    section(core, s).ok().and_then(|v| v.get(para as usize)).is_some_and(made)
}

fn failed(what: &'static str) -> impl Fn(rhwp::HwpError) -> EngineError {
    move |e| EngineError::edit_failed(format!("쪽 번호 {what}: {e}"))
}

/// 구역 `s`의 쪽 번호 위치를 모두(표 칸 것까지) 지운다. 머리말 따위의 안에 든 것은 조판이 읽지 않으므로 두고 간다.
fn erase(core: &mut DocumentCore, s: usize, count: usize) -> Result<(), EngineError> {
    if count == 0 {
        return Ok(());
    }
    let kinds = [CODE_NAME.to_string()];
    let index: Vec<usize> = core
        .control_codes_native(&kinds)
        .iter()
        .enumerate()
        .filter(|(_, c)| c.section == s && c.path.iter().all(|x| x.area == "cell"))
        .map(|(i, _)| i)
        .collect();
    if index.len() != count || core.erase_control_codes_native(&kinds, Some(&index)).map_err(failed("지우기"))? != count {
        return Err(EngineError::edit_failed("쪽 번호 지우기: 지운 수가 다름"));
    }
    Ok(())
}

/// 문단 `p` 맨 앞(첫 문단이면 구역·단 정의 바로 뒤)에 넣는다.
fn put(core: &mut DocumentCore, s: usize, p: usize, value: PageNumberPos) -> Result<(), EngineError> {
    let mask = core.document().sections[s].paragraphs[p].control_mask;
    let json = if p == 0 {
        core.set_page_number_position_native(s, value.position, value.format, value.dash_char != '\0')
    } else {
        // rhwp의 쪽 번호 넣기는 구역 첫 문단에만 넣는다. 같은 크기(8칸)의 쪽 컨트롤인 "새 번호"를 넣는 길로 자리를 만들고
        // 그 컨트롤을 쪽 번호 위치로 바꾼다.
        core.insert_new_number_native(s, p, 0, 1)
    }
    .map_err(failed("넣기"))?;
    let at = serde_json::from_str::<serde_json::Value>(&json).ok().and_then(|v| v["controlIdx"].as_u64());
    let para = &mut core.document_mut().sections[s].paragraphs[p];
    para.control_mask = mask;
    match at.and_then(|i| para.controls.get_mut(i as usize)) {
        Some(c @ (Control::NewNumber(_) | Control::PageNumberPos(_))) => {
            *c = Control::PageNumberPos(value);
            Ok(())
        }
        _ => Err(EngineError::edit_failed("쪽 번호 넣기: 넣은 자리를 찾지 못함")),
    }
}

/// 문단 `p`의 자리 `at`(줄이나 글자 모양이 시작하는 곳)이 `p`에서 `now`로 가며 옮긴 칸 수. 글자에서 시작하면 그 글자가, 글 없이
/// 컨트롤만 든 문단이면 그 컨트롤이 옮긴 만큼이다. 어느 쪽인지 가릴 수 없으면 `None`.
fn moved(p: &Paragraph, now: &Paragraph, at: u32) -> Option<i64> {
    if at == 0 {
        return Some(0);
    }
    if p.text.is_empty() {
        // 컨트롤마다 8칸: 쪽 번호가 아닌 컨트롤은 차례가 그대로이므로 몇째인지로 새 자리를 찾는다.
        let bare = |q: &Paragraph| q.char_count as usize == q.controls.len() * 8 + 1;
        let other = |c: &Control| !matches!(c, Control::PageNumberPos(_));
        let k = (bare(p) && bare(now) && at.is_multiple_of(8)).then_some(at as usize / 8)?;
        let nth = p.controls.get(k).filter(|c| other(c)).map(|_| p.controls[..k].iter().filter(|c| other(c)).count())?;
        let (new, _) = now.controls.iter().enumerate().filter(|(_, c)| other(c)).nth(nth)?;
        return Some((new as i64 - k as i64) * 8);
    }
    let by = |i: usize| i64::from(now.char_offsets[i]) - i64::from(p.char_offsets[i]);
    let i = p.char_offsets.partition_point(|x| *x < at);
    let before = i.checked_sub(1).map_or(0, by);
    let after = if i < p.char_offsets.len() { by(i) } else { i64::from(now.char_count) - i64::from(p.char_count) };
    (before == after || p.char_offsets.get(i) == Some(&at)).then_some(after)
}

/// 쪽 번호는 너비가 없어 넣거나 지워도 줄이 그대로인데, 엔진은 건드린 문단의 줄을 다시 짠다(그림 곁을 도는 줄의 너비 따위를
/// 잃는다). 고치기 전 문단(`old`)의 줄 배치와 머리 값을 돌려놓고 줄 시작만 옮긴다. 줄 시작을 가릴 수 없으면 엔진이 짠 줄을 둔다.
fn keep_lines(mut old: Paragraph, now: &mut Paragraph) {
    if old.text != now.text || old.char_offsets.len() != now.char_offsets.len() {
        return;
    }
    let to = |start: u32, at: u32| u32::try_from(i64::from(start) + moved(&old, now, at)?).ok();
    let shift = |start: u32| to(start, old.line_seg_text_start_of(start));
    let lines: Option<Vec<u32>> = old.line_segs.iter().map(|l| shift(l.text_start)).collect();
    let metrics: Option<Vec<u32>> = old.layout_space_metrics.iter().map(|m| shift(m.0)).collect();
    let saved: Option<Vec<u32>> = old.hwp3_saved_space_corrections.iter().map(|m| shift(m.0)).collect();
    let (Some(lines), Some(metrics), Some(saved)) = (lines, metrics, saved) else { return };
    // 엔진은 앞과 같은 모양이 이어지는 자리를 지운다. 뜻이 같으면 원본의 자리들을 둔다.
    let runs = |v: &[CharShapeRef]| {
        let mut v: Vec<(u32, u32)> = v.iter().map(|x| (x.start_pos, x.char_shape_id)).collect();
        v.dedup_by_key(|x| x.1);
        v
    };
    let shapes: Option<Vec<CharShapeRef>> =
        old.char_shapes.iter().map(|x| Some(CharShapeRef { start_pos: to(x.start_pos, x.start_pos)?, ..x.clone() })).collect();
    let shapes = shapes.filter(|v| runs(v) == runs(&now.char_shapes)).unwrap_or_else(|| std::mem::take(&mut now.char_shapes));
    old.line_segs.iter_mut().zip(lines).for_each(|(l, at)| l.text_start = at);
    old.layout_space_metrics.iter_mut().zip(metrics).for_each(|(m, at)| m.0 = at);
    old.hwp3_saved_space_corrections.iter_mut().zip(saved).for_each(|(m, at)| m.0 = at);
    // 컨트롤을 넣고 빼며 정말로 바뀌는 것만 새 문단에서 가져온다.
    old.controls = std::mem::take(&mut now.controls);
    old.ctrl_data_records = std::mem::take(&mut now.ctrl_data_records);
    old.char_count = now.char_count;
    old.char_offsets = std::mem::take(&mut now.char_offsets);
    old.char_shapes = shapes;
    old.range_tags = std::mem::take(&mut now.range_tags);
    old.field_ranges = std::mem::take(&mut now.field_ranges);
    old.markpen_marks = std::mem::take(&mut now.markpen_marks);
    old.has_para_text = now.has_para_text;
    *now = old;
}

/// 글이 그대로인 구역 `s`를 다시 조판하게 한다. 들고 있던 원본 스트림을 돌려놓는다.
pub(super) fn again(core: &mut DocumentCore, s: usize) -> Result<(), EngineError> {
    let raw = core.document_mut().sections[s].raw_stream.take();
    let done = core.refresh_section_native(s);
    core.document_mut().sections[s].raw_stream = raw;
    done.map_err(failed("다시 조판"))
}

/// 이 구역과 뒤 구역들을 다시 조판하게 한다. 뒤 구역은 이 구역의 쪽 번호를 이어 받는다.
pub(crate) fn refresh(core: &mut DocumentCore, s: usize) -> Result<(), EngineError> {
    core.refresh_section_native(s).map_err(failed("다시 조판"))?;
    (s + 1..core.document().sections.len()).try_for_each(|next| again(core, next))
}

/// 명령을 실행한다. 할 일이 없었으면 `None`. 놓을 문단(`para`)은 엔진이 채워 보낸다(다시 하기는 기록에 남은 것을 쓴다).
/// 실패하면 사본으로 되돌리고 그 오류로 답한다.
pub(crate) fn exec(core: &mut DocumentCore, journal: &mut EditJournal, cmd: &EditCmd) -> Result<Option<Applied>, EngineError> {
    let EditCmd::SetPageNumber { section: sec, pos, style, dash, para } = cmd else {
        return Err(EngineError::bad_position());
    };
    let Some(plan) = plan(core, cmd)? else { return Ok(None) };
    let s = *sec as usize;
    let ((), undo) = with_snapshot(core, journal, *sec, |core, journal| {
        touch(core, journal, *sec)?;
        let own = spots(section(core, *sec)?);
        let old = section(core, *sec)?.to_vec();
        match plan.act {
            Act::Rewrite(shown) => {
                let paras = &mut core.document_mut().sections[s].paragraphs;
                for spot in own.iter().filter(|x| x.value.position != 0) {
                    let v = spot_mut(paras, spot).ok_or_else(EngineError::bad_position)?;
                    *v = follow(v, &shown, *pos, *style, *dash);
                }
            }
            Act::Erase => erase(core, s, own.len())?,
            Act::Put(value) => {
                let p = para.ok_or_else(EngineError::not_editable)? as usize;
                erase(core, s, own.len())?;
                put(core, s, p, value)?;
            }
        }
        let paras = &mut core.document_mut().sections[s].paragraphs;
        // 표 칸 문단. 그 표 앞에서 컨트롤이 빠지거나 들어가 길이 밀렸으면 찾지 않는다.
        let slid = |x: &Spot| {
            *para == Some(x.para as u32)
                || own.iter().any(|y| y.para == x.para && y.path.len() < x.path.len() && x.path.starts_with(&y.path))
        };
        for spot in own.iter().filter(|x| !x.path.is_empty() && !slid(x)) {
            if let (Some(was), Some(now)) = (owner(&old, spot), owner_mut(paras, spot)) {
                keep_lines(was.clone(), now);
            }
        }
        old.into_iter().zip(paras.iter_mut()).for_each(|(was, now)| keep_lines(was, now));
        refresh(core, s)
    })?;
    Ok(Some(Applied { forward: cmd.clone(), undo, caret: start_pos(cmd) }))
}
