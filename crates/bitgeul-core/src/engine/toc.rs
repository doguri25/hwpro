//! 차례 만들기와 새로 고치기(`EditCmd::MakeToc`).
//!
//! 차례는 여느 글이다: 줄마다 `번호 제목 탭 쪽`이고, 문단 모양에 오른쪽 끝의 점선 탭이 있다. 한/글이 쓰는 차례의 모습과 같고, 만든 뒤에는
//! 보통 글처럼 고칠 수 있다. 그래서 글 넣기·문단 나누기·스타일·문단 모양 명령으로 풀어 한 묶음으로 넣는다(되돌리기 한 번).
//!
//! - **제목**은 "개요 N" 스타일이나 개요 번호가 붙은 문단이다(한/글의 "개요 문단으로 모으기"와 같다). 본문과 표 칸의 문단을 문서 차례로
//!   본다. 글이 없는 문단과 차례 자신의 줄은 뺀다.
//! - **쪽**은 문서가 매긴 쪽 번호다. 차례가 들어가면 뒤 쪽이 밀리므로, 넣고 나서 다시 세어 다르면 되돌리고 새 번호로 다시 넣는다.
//! - **있던 차례**는 글로 알아본다: 오른쪽 점선 탭이 있고 `글 탭 숫자`로 끝나는 문단이 이어진 것이며, 그 절반 이상이 지금 제목이나
//!   다른 문단의 글과 같아야 한다. 개요가 아닌 줄(손으로 꾸민 "부록" 따위)도 같은 글의 문단이 문서에 있으면 제목으로 친다. 줄과 제목이 하나씩 맞으면 쪽 번호의 글자만 바꾼다: 받은 차례의 서식이 그대로 남는다.
//! - 넣은 뒤에는 저장을 해 보고, 받은 파일을 지키며 저장할 수 없으면 되돌린다.

use std::collections::HashSet;
use std::ops::RangeInclusive;

use rhwp::model::document::DocInfo;
use rhwp::model::paragraph::Paragraph;
use rhwp::model::style::{HeadType, TabDef, TabItem};

use super::error::EngineError;
use super::walk::Walk;
use super::{brush, place, zone_edit, DocEngine};
use crate::convert::level_of;
use crate::protocol::{CaretSpot, EditCmd, EditResult, ErrorCode, ParaProps, TextPos};

/// 묻지 않았을 때 모으는 수준.
const DEPTH: u8 = 3;
/// 제목으로 볼 가장 긴 글(글자). 넘으면 개요 번호를 단 본문이다.
const TITLE_MAX: usize = 120;
/// 차례 한 줄이 수준마다 더 들어가는 너비(문단 모양의 단위, 10pt).
const STEP: i32 = 2000;
/// 오른쪽 탭(`TabItem.tab_type`)과 점선 채움(`fill_type`).
const RIGHT: u8 = 1;
const DOTS: u8 = 3;
/// 쪽을 다시 세어 보는 횟수. 차례가 길어져 쪽이 하나 더 밀리는 일은 거듭되지 않는다.
const TRIES: usize = 4;

/// 문서의 제목 하나.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Heading {
    at: TextPos,
    level: u8,
    /// 차례에 적을 글(번호까지, 탭 앞).
    text: String,
    /// 번호를 뺀 글.
    bare: String,
}

/// 있던 차례를 새로 고칠 때는 커서가 칸이나 머리말에 있어도 된다.
pub(crate) fn precheck(at: &TextPos, depth: Option<u8>, refresh: bool) -> Result<(), EngineError> {
    if !at.cell.is_empty() && !refresh {
        return Err(EngineError::not_editable());
    }
    match depth {
        Some(d) if !(1..=7).contains(&d) => Err(EngineError::new(ErrorCode::BadArgs, "차례의 수준은 1~7")),
        _ => Ok(()),
    }
}

/// 문단이 제목이면 그 수준. "제목" 스타일은 문서의 이름이라 차례에 넣지 않는다.
fn level(info: &DocInfo, p: &Paragraph) -> Option<u8> {
    let named = info.styles.get(usize::from(p.style_id)).and_then(|s| {
        let of = |name: &str| level_of(name).filter(|_| !matches!(name.trim(), "제목" | "Title"));
        of(&s.local_name).or_else(|| of(&s.english_name))
    });
    let shape = info.para_shapes.get(usize::from(p.para_shape_id))?;
    named.or_else(|| (shape.head_type == HeadType::Outline).then(|| shape.para_level + 1))
}

/// 한 줄의 글: 이어진 빈칸·탭·줄 나눔은 빈칸 하나로.
fn one_line(text: &str) -> String {
    text.split(|c: char| c.is_whitespace() || c.is_control()).filter(|w| !w.is_empty()).collect::<Vec<_>>().join(" ")
}

/// 견줄 때의 글: 빈칸을 모두 뺀다.
fn squeezed(text: &str) -> String {
    text.chars().filter(|c| !c.is_whitespace()).collect()
}

/// 오른쪽 점선 탭이 있는 문단인가(문단 모양의 탭이나 탭 글자에 적힌 값).
fn has_leader(info: &DocInfo, p: &Paragraph) -> bool {
    let shape = info.para_shapes.get(usize::from(p.para_shape_id));
    let tabs = shape.and_then(|s| info.tab_defs.get(usize::from(s.tab_def_id)));
    tabs.is_some_and(|t| t.tabs.iter().any(|t| t.tab_type == RIGHT && t.fill_type != 0))
        || p.tab_extended.last().is_some_and(|t| t[2] >> 8 == u16::from(RIGHT) + 1 && t[2] & 0xff != 0)
}

/// 차례의 줄이면 (제목 글, 쪽 번호의 글자 자리).
fn entry<'p>(info: &DocInfo, p: &'p Paragraph) -> Option<(&'p str, RangeInclusive<u32>)> {
    let (title, page) = p.text.rsplit_once('\t')?;
    let digits = page.trim();
    if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) || title.trim().is_empty() || !has_leader(info, p) {
        return None;
    }
    let lead = page.len() - page.trim_start().len();
    let from = (title.chars().count() + 1 + lead) as u32;
    Some((title, from..=from + digits.len() as u32))
}

/// 차례에 적힌, 개요가 아닌 제목들: 견줄 글([`names`])과 그 수준.
type Typed = Vec<([String; 2], u8)>;

/// 차례 줄의 제목을 문단과 견줄 글: 그대로와, 앞에 붙은 번호(`2.`, `(가)`)를 뺀 것.
fn names(title: &str) -> [String; 2] {
    let rest = title.trim_start().split_once(char::is_whitespace).filter(|(n, _)| n.ends_with(['.', ')']) && n.chars().count() <= 8);
    [squeezed(title), squeezed(rest.map_or(title, |(_, t)| t))]
}

/// 본문에서 이어진 차례의 줄들.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Old {
    section: u32,
    paras: RangeInclusive<u32>,
}

impl Old {
    fn holds(&self, at: &TextPos) -> bool {
        at.cell.is_empty() && self.section == at.section && self.paras.contains(&at.para)
    }
}

impl DocEngine {
    /// 문서의 제목들(모든 수준, 문서 차례). `typed`는 있던 차례에 적힌, 개요가 아닌 제목들이다: 같은 글의 첫 문단을 넣는다.
    fn headings(&self, typed: &Typed) -> Vec<Heading> {
        let doc = self.core.document();
        let info = &doc.doc_info;
        let w = Walk::new(doc);
        let mut typed = typed.clone();
        let of = |(p, at): (&&Paragraph, &TextPos)| {
            let level = level(info, p).or_else(|| (!typed.is_empty()).then_some(0))?;
            let bare = one_line(&p.text);
            if bare.is_empty() || bare.chars().count() > TITLE_MAX || entry(info, p).is_some() {
                return None;
            }
            let number = p.numbering_marker.text().map(one_line).filter(|n| !n.is_empty());
            let text = number.map_or_else(|| bare.clone(), |n| format!("{n} {bare}"));
            let level = match level {
                0 => {
                    let own = [squeezed(&text), squeezed(&bare)];
                    typed.remove(typed.iter().position(|(names, _)| own.iter().any(|t| names.contains(t)))?).1
                }
                level => level,
            };
            Some(Heading { at: at.clone(), level, text, bare })
        };
        w.src.iter().zip(&w.at).filter_map(of).collect()
    }

    /// 문서에 있는 차례들. 줄의 절반 이상이 지금 제목이나 다른 문단과 같고, 제목과 같은 줄이 있는 것만이다.
    fn old_tocs(&self, heads: &[Heading]) -> Vec<Old> {
        let doc = self.core.document();
        let known: HashSet<String> = heads.iter().flat_map(|h| [squeezed(&h.text), squeezed(&h.bare)]).collect();
        // 손으로 꾸민 제목을 담은 차례도 알아본다: 줄의 글이 문서의 다른 문단과 같은가.
        let w = Walk::new(doc);
        let plain = |p: &&&Paragraph| p.text.chars().count() <= TITLE_MAX && entry(&doc.doc_info, p).is_none();
        let typed: HashSet<String> = w.src.iter().filter(plain).map(|p| squeezed(&p.text)).collect();
        let mut out = Vec::new();
        for (section, s) in doc.sections.iter().enumerate() {
            let mut from = 0;
            while from < s.paragraphs.len() {
                let run = s.paragraphs[from..].iter().map_while(|p| entry(&doc.doc_info, p)).map(|(t, _)| (known.contains(&squeezed(t)), names(t).iter().any(|t| typed.contains(t))));
                let hits: Vec<(bool, bool)> = run.collect();
                if hits.iter().any(|h| h.0) && hits.iter().filter(|h| h.0 || h.1).count() * 2 >= hits.len() {
                    out.push(Old { section: section as u32, paras: from as u32..=(from + hits.len() - 1) as u32 });
                }
                from += hits.len().max(1);
            }
        }
        out
    }

    /// 제목이 놓인 쪽의 번호. 그려지지 않는 자리면 `None`.
    fn page_of(&mut self, at: &TextPos) -> Option<u32> {
        let page = self.caret_rect(at).ok().flatten()?.page;
        self.pages().get(page as usize).map(|p| p.page_number)
    }

    /// 제목마다의 쪽 번호. 못 찾은 것은 앞 제목의 것을 쓴다.
    fn heading_pages(&mut self, heads: &[Heading]) -> Vec<u32> {
        let mut last = 1;
        heads.iter().map(|h| *self.page_of(&h.at).inspect(|p| last = *p).get_or_insert(last)).collect()
    }

    pub(super) fn make_toc(&mut self, at: &TextPos, depth: Option<u8>, refresh: bool, now_ms: u64) -> Result<EditResult, EngineError> {
        precheck(at, depth, refresh)?;
        if self.has_blocks() {
            return Err(EngineError::not_editable());
        }
        if !at.cell.is_empty() {
            zone_edit::walk(&self.core, at.section, at.para, &at.cell).ok_or_else(EngineError::bad_position)?;
        }
        self.clear_composition()?;
        let all = self.headings(&Typed::new());
        let olds = self.old_tocs(&all);
        let old = match olds.iter().find(|o| o.holds(at)) {
            None if refresh => Some(olds.first().ok_or_else(|| EngineError::new(ErrorCode::NoToc, "차례로 보이는 문단이 없음"))?),
            old => old,
        };
        if let Some(old) = old {
            let typed = self.typed_in(old, &all);
            let all = self.headings(&typed);
            let had = self.depth_of(old, &all);
            let heads: Vec<Heading> = all.iter().filter(|h| h.level <= depth.unwrap_or(had)).cloned().collect();
            if let Some(r) = self.toc_pages(at, old, &heads, now_ms)? {
                return Ok(r);
            }
            return self.lay(at, Some(old.clone()), &heads, &typed, now_ms);
        }
        let heads: Vec<Heading> = all.into_iter().filter(|h| h.level <= depth.unwrap_or(DEPTH)).collect();
        self.lay(at, None, &heads, &Typed::new(), now_ms)
    }

    /// 있던 차례의 줄 가운데 개요인 제목이 아닌 것. 수준은 바로 앞(없으면 바로 뒤)의 개요인 줄을 따른다.
    fn typed_in(&self, old: &Old, heads: &[Heading]) -> Typed {
        let doc = self.core.document();
        let paras = &doc.sections[old.section as usize].paragraphs[*old.paras.start() as usize..=*old.paras.end() as usize];
        let titles: Vec<[String; 2]> = paras.iter().filter_map(|p| entry(&doc.doc_info, p)).map(|(t, _)| names(t)).collect();
        let level = |[t, _]: &[String; 2]| heads.iter().find(|h| squeezed(&h.text) == *t || squeezed(&h.bare) == *t).map(|h| h.level);
        let levels: Vec<Option<u8>> = titles.iter().map(level).collect();
        let near = |i: usize| levels[..i].iter().rev().chain(&levels[i..]).find_map(|l| *l).unwrap_or(1);
        titles.iter().enumerate().filter(|(i, _)| levels[*i].is_none()).map(|(i, t)| (t.clone(), near(i))).collect()
    }

    /// 있던 차례가 담은 가장 깊은 수준. 알 수 없으면 기본값.
    fn depth_of(&self, old: &Old, heads: &[Heading]) -> u8 {
        let doc = self.core.document();
        let titles = doc.sections[old.section as usize].paragraphs[*old.paras.start() as usize..=*old.paras.end() as usize]
            .iter()
            .filter_map(|p| entry(&doc.doc_info, p))
            .map(|(t, _)| squeezed(t));
        let level = |t: String| heads.iter().filter(|h| squeezed(&h.text) == t || squeezed(&h.bare) == t).map(|h| h.level).min();
        titles.filter_map(level).max().unwrap_or(DEPTH)
    }

    /// 줄과 제목이 하나씩 맞으면 쪽 번호만 바꾼다. 맞지 않으면 `None`.
    fn toc_pages(&mut self, at: &TextPos, old: &Old, heads: &[Heading], now_ms: u64) -> Result<Option<EditResult>, EngineError> {
        let doc = self.core.document();
        let paras = &doc.sections[old.section as usize].paragraphs;
        let lines: Vec<_> = old.paras.clone().filter_map(|i| Some((i, entry(&doc.doc_info, paras.get(i as usize)?)?))).collect();
        let same = |((_, (t, _)), h): (&(u32, (&str, _)), &Heading)| {
            let t = squeezed(t);
            t == squeezed(&h.text) || t == squeezed(&h.bare)
        };
        if lines.len() != heads.len() || !lines.iter().zip(heads).all(same) {
            return Ok(None);
        }
        let spans: Vec<(u32, u32, String)> = lines
            .iter()
            .map(|(i, (_, r))| (*i, *r.start(), paras[*i as usize].text.chars().skip(*r.start() as usize).take((r.end() - r.start()) as usize).collect()))
            .collect();
        let pages = self.heading_pages(heads);
        // 커서를 지키는 묶음은 뒤에서부터 온다(`held.rs`).
        let cmds: Vec<EditCmd> = spans
            .into_iter()
            .zip(pages)
            .rev()
            .filter(|((.., now), page)| *now != page.to_string())
            .map(|((para, from, now), page)| {
                let start = TextPos { section: old.section, para, offset: from, cell: Vec::new() };
                let end = TextPos { offset: from + now.chars().count() as u32, ..start.clone() };
                EditCmd::ReplaceRange { start, end, text: page.to_string(), expect: now }
            })
            .collect();
        if cmds.is_empty() {
            return Ok(Some(EditResult { keep_caret: true, ..self.edit_result(at.clone()) }));
        }
        let spot = CaretSpot { pos: at.clone(), after: None };
        self.apply_held(&cmds, Some(&spot), now_ms).map(Some)
    }

    /// 차례를 넣는다. `old`가 있으면 그 자리에 갈아 넣는다.
    fn lay(&mut self, at: &TextPos, old: Option<Old>, heads: &[Heading], typed: &Typed, now_ms: u64) -> Result<EditResult, EngineError> {
        if heads.is_empty() {
            return Err(EngineError::new(ErrorCode::NoHeadings, "개요 문단이 없음"));
        }
        let from = old.as_ref().map_or_else(|| at.clone(), |o| TextPos { section: o.section, para: *o.paras.start(), offset: 0, cell: Vec::new() });
        let page = self.caret_rect(&from)?.map_or(0, |r| r.page);
        let width = place::column_width_hu(&self.core, page).ok_or_else(|| EngineError::edit_failed("단 너비를 읽지 못함"))?;
        let lines = self.line_looks(width, heads);
        let mut pages = self.heading_pages(heads);
        let mut tries = 0;
        loop {
            tries += 1;
            let (cmds, after) = self.toc_cmds(&from, old.as_ref(), heads, &pages, &lines)?;
            let done = self.apply(&cmds, now_ms)?;
            // 넣은 만큼 제목의 자리가 밀렸다. 다시 모으면 차례의 줄은 빠지므로 같은 제목이 같은 차례로 나온다.
            let moved: Vec<Heading> = self.headings(typed).into_iter().filter(|h| heads.iter().any(|w| w.level == h.level)).collect();
            let now = if moved.len() == heads.len() { self.heading_pages(&moved) } else { pages.clone() };
            let settled = now == pages || tries == TRIES;
            let fits = if settled { self.toc_saves() } else { Ok(()) };
            if settled && fits.is_ok() {
                let caret = match &old {
                    // 새로 고친 차례 뒤에 있던 커서는 늘거나 준 줄만큼 옮긴다.
                    Some(o) if o.section == at.section && at.para > *o.paras.end() => {
                        TextPos { para: at.para + heads.len() as u32 - (o.paras.end() - o.paras.start() + 1), ..at.clone() }
                    }
                    Some(o) if !o.holds(at) => at.clone(),
                    Some(_) => from.clone(),
                    None => after,
                };
                return Ok(EditResult { skipped: done.skipped, left_out: done.left_out, shifts: done.shifts, ..self.edit_result(caret) });
            }
            self.history_step(false, None, now_ms)?;
            self.history.drop_redo_top(&mut self.core);
            fits?;
            pages = now;
        }
    }

    /// 지금 모습을 저장할 수 있는가.
    fn toc_saves(&mut self) -> Result<(), EngineError> {
        self.ensure_base()?;
        match self.trial_save()? {
            None => Ok(()),
            Some(refused) => Err(EngineError::new(ErrorCode::SideEffectLocked, format!("차례를 넣으면 저장할 수 없음: {}", refused.why))),
        }
    }

    /// 수준마다 (스타일, 문단 모양). 문서에 "차례 N" 스타일이 있으면 그것을, 없으면 "바탕글"을 바탕으로 한다. 가장 얕은 수준이 왼쪽
    /// 끝이다.
    fn line_looks(&self, width: u32, heads: &[Heading]) -> Vec<(u8, u32, super::Brush)> {
        let info = &self.core.document().doc_info;
        let named = |name: &str| info.styles.iter().position(|s| s.style_type == 0 && squeezed(&s.local_name) == name);
        let shallow = heads.iter().map(|h| h.level).min().unwrap_or(1);
        let mut levels: Vec<u8> = heads.iter().map(|h| h.level).collect();
        levels.sort_unstable();
        levels.dedup();
        let stop = || TabDef {
            tabs: vec![TabItem { position: width.saturating_mul(2), tab_type: RIGHT, fill_type: DOTS }],
            ..TabDef::default()
        };
        levels
            .into_iter()
            .filter_map(|level| {
                let depth = level - shallow;
                let own = named(&format!("차례{}", depth + 1));
                let style = own.or_else(|| named("바탕글")).unwrap_or(0);
                let s = info.styles.get(style)?;
                let inset = if own.is_some() { 0 } else { i32::from(depth) * STEP };
                Some((level, style as u32, brush::toc_line(info, u32::from(s.char_shape_id), s.para_shape_id, inset, stop())?))
            })
            .collect()
    }

    /// 차례를 넣는 명령들과 넣은 뒤의 커서.
    fn toc_cmds(
        &self,
        from: &TextPos,
        old: Option<&Old>,
        heads: &[Heading],
        pages: &[u32],
        looks: &[(u8, u32, super::Brush)],
    ) -> Result<(Vec<EditCmd>, TextPos), EngineError> {
        let pos = |para: u32, offset: u32| TextPos { section: from.section, para, offset, cell: Vec::new() };
        let mut cmds = Vec::new();
        let mut para = from.para;
        if let Some(o) = old {
            let last = *o.paras.end();
            let len = self.core.document().sections[o.section as usize].paragraphs[last as usize].text.chars().count() as u32;
            cmds.push(EditCmd::DeleteRange { from: pos(para, 0), to: pos(last, len) });
        } else if from.offset > 0 {
            cmds.push(EditCmd::SplitParagraph { at: from.clone() });
            para += 1;
        }
        let first = para;
        for (i, (h, page)) in heads.iter().zip(pages).enumerate() {
            let text = format!("{}\t{page}", h.text);
            let end = text.chars().count() as u32;
            cmds.push(EditCmd::InsertText { at: pos(para, 0), text });
            // 있던 차례를 갈아 넣을 때는 끝 줄 뒤에 남는 문단이 없다.
            if old.is_none() || i + 1 < heads.len() {
                cmds.push(EditCmd::SplitParagraph { at: pos(para, end) });
                para += 1;
            }
        }
        let lens: Vec<u32> = heads.iter().zip(pages).map(|(h, p)| format!("{}\t{p}", h.text).chars().count() as u32).collect();
        // 같은 스타일과 모양이 이어진 줄은 한 명령으로.
        for (i, h) in heads.iter().enumerate() {
            let (_, style, _) = looks.iter().find(|l| l.0 == h.level).ok_or_else(EngineError::bad_position)?;
            cmds.push(EditCmd::ApplyStyle { start: pos(first + i as u32, 0), end: pos(first + i as u32, lens[i]), style: *style });
        }
        for (i, h) in heads.iter().enumerate() {
            let (.., brush) = looks.iter().find(|l| l.0 == h.level).ok_or_else(EngineError::bad_position)?;
            let props = ParaProps { brush: Some(brush.clone()), ..ParaProps::default() };
            cmds.push(EditCmd::FormatParas { start: pos(first + i as u32, 0), end: pos(first + i as u32, lens[i]), props });
        }
        Ok((cmds, pos(first + heads.len() as u32, 0)))
    }
}
