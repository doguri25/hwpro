//! 쪽 수가 달라진 명령 뒤에, 화면을 저장해 다시 연 것과 같은 쪽으로 맞춘다.
//!
//! rhwp는 스스로 잰 줄(비트 31)과 받은 줄을 놓고 쪽을 다르게 나눈다. 받은 줄이면 쪽 끝을 조금 넘어도 그 쪽에 두고, 잰 줄이면 다음 쪽으로
//! 보낸다. 한/글이 쓴 hwp에는 그 표지를 적을 데가 없어, 저장본의 줄은 모두 받은 줄이고 그림이나 도형을 넣은 문단에는 줄이 없다
//! (`preserve/hwp.rs`). 그래서 꽉 찬 쪽에서 개체나 표를 놓거나 지우면 화면과 저장본의 쪽 수가 갈려 저장이 거절될 수 있다.
//!
//! 개체나 표, 주를 다루는 명령이거나 명령이 쪽 수를 바꾸었을 때만, 저장본에서 달라질 줄을 저장본처럼 바꾸어 쪽을 나누어 본다. 쪽 수가 그대로면 도로 놓고, 다르면 바꾼 채로 둔다.
//! rhwp가 만든 hwp(표지가 저장된다)는 하지 않는다. hwpx에는 표지가 달린 줄이 적히지 않으므로 쪽을 견주지 않고, 줄이 적힌 채 온 구역이면 새로 잰 줄도
//! 적히게 한다(`write_lines`).

use std::collections::{BTreeMap, BTreeSet};
use std::hash::{DefaultHasher, Hash, Hasher};

use rhwp::model::control::Control;
use rhwp::model::document::{Document, Section};
use rhwp::model::paragraph::{tab_ext_is_placeholder, ColumnBreakType, LineSeg, Paragraph};
use rhwp::DocumentCore;

use super::band;
use super::edit::rhwp_err;
use super::error::EngineError;
use super::format::{seg_advance, seg_end, Frame};
use super::journal::{EditJournal, Origin};
use super::note_make::is_note_cmd;
use super::page_fit::{clear_lines, MADE};
use super::page_lines::{page_starts, rewinds, PerPage};
use super::picture::is_picture_cmd;
use super::place::page_start;
use super::table::is_table_cmd;
use crate::preserve::{open_core, split_row};
use crate::protocol::{EditCmd, TextPos};

/// 배치를 시작하기 전의 쪽 수와, 명령이 고칠 구역마다 되돌릴 때 도로 놓을 줄.
#[derive(Debug, Clone, Default, PartialEq)]
pub(super) struct Pages {
    count: u32,
    /// 쪽 수가 그대로여도 견주어 본다: 있던 쪽 수에 우연히 맞았을 수 있다.
    always: bool,
    sections: Vec<Lines>,
}

#[derive(Debug, Clone, PartialEq)]
struct Lines {
    section: u32,
    /// 구역의 문단 수.
    paras: usize,
    /// 표지가 달린 문단들.
    made: Vec<(usize, Frame)>,
    /// 줄이 없던 문단들. 나눈 것을 되돌리면(합치면) rhwp가 줄을 재어 남긴다.
    bare: Vec<usize>,
}

impl Lines {
    /// `ours`가 거짓이면 표지가 달린 줄은 적지 않는다(모든 줄에 달려 있을 수 있다).
    fn of(core: &DocumentCore, section: u32, ours: bool) -> Option<Lines> {
        let paras = &core.document().sections.get(section as usize)?.paragraphs;
        let made = paras.iter().enumerate().filter(|(_, p)| ours && p.line_segs.iter().any(|l| l.tag & MADE != 0));
        let bare = paras.iter().enumerate().filter(|(_, p)| p.line_segs.is_empty());
        Some(Lines { section, paras: paras.len(), made: made.map(|(i, p)| (i, Frame::of(p))).collect(), bare: bare.map(|(i, _)| i).collect() })
    }

    /// 적어 둔 줄을 도로 놓는다. 바꾼 것이 있으면 참.
    fn put(&self, core: &mut DocumentCore) -> Result<bool, EngineError> {
        let Some(section) = core.document().sections.get(self.section as usize).filter(|s| s.paragraphs.len() == self.paras) else { return Ok(false) };
        if self.made.iter().all(|(i, f)| f.same(&section.paragraphs[*i])) && self.bare.iter().all(|i| section.paragraphs[*i].line_segs.is_empty()) {
            return Ok(false);
        }
        let paras = &mut core.document_mut().sections[self.section as usize].paragraphs;
        self.made.iter().for_each(|(i, f)| f.put(&mut paras[*i]));
        self.bare.iter().for_each(|i| {
            clear_lines(&mut paras[*i]);
        });
        core.refresh_section_native(self.section as usize).map_err(rhwp_err("저장본의 쪽: 줄 되돌리기"))?;
        Ok(true)
    }
}

/// 문단의 어디에든 그림이나 도형이 있는가. 저장은 그런 문단을 고치면 줄을 뺀다.
fn holds_gso(p: &Paragraph) -> bool {
    let any = |list: &[Paragraph]| list.iter().any(holds_gso);
    p.controls.iter().any(|c| match c {
        Control::Picture(_) | Control::Shape(_) => true,
        Control::Table(t) => t.cells.iter().any(|c| any(&c.paragraphs)),
        Control::Footnote(n) => any(&n.paragraphs),
        Control::Endnote(n) => any(&n.paragraphs),
        Control::Header(n) => any(&n.paragraphs),
        Control::Footer(n) => any(&n.paragraphs),
        _ => false,
    })
}

/// rhwp가 줄을 모두 재어, hwpx에는 줄이 적히지 않는 문단인가.
fn unwritten(p: &Paragraph) -> bool {
    p.line_segs.iter().all(|l| l.tag & MADE != 0)
}

/// 줄이 있어도 rhwp가 저장본에 적지 않는 문단인가: 새로 잰 줄에 너비를 셈하지 않은 탭이 있다(rhwp `can_serialize_line_partition`).
pub(super) fn omitted(p: &Paragraph) -> bool {
    let tabs = p.text.chars().filter(|c| *c == '\t').count();
    p.stored_text_partition_is_dirty() || !p.layout_space_metrics.is_empty() && (0..tabs).any(|i| p.tab_extended.get(i).is_none_or(tab_ext_is_placeholder))
}

/// 줄이 적힌 본문 문단이 있는 구역마다, 줄이 없이 온 문단들([`EditJournal::lined`]).
pub(super) fn lined(doc: &Document) -> BTreeMap<u32, BTreeSet<u32>> {
    let bare = |s: &Section| (0u32..).zip(&s.paragraphs).filter(|(_, p)| unwritten(p)).map(|(i, _)| i).collect::<BTreeSet<_>>();
    (0u32..).zip(&doc.sections).map(|(s, sec)| (s, bare(sec), sec)).filter(|(_, bare, sec)| bare.len() < sec.paragraphs.len()).map(|(s, bare, _)| (s, bare)).collect()
}

/// 구역마다, 받은 본문 문단의 글과 모양과 개체를 줄인 지문과 그 줄, 줄의 자리에 더하면 받은 자리가 되는 값([`EditJournal::came`]). 마지막 것은 받은
/// 자리를 따로 지닌 문단에만 있다(`band::on_axis`).
pub(super) type Came = BTreeMap<u32, Vec<(u64, Vec<LineSeg>, Option<i32>)>>;

/// 줄이 적힌 구역의 [`Came`]. 다시 재어진 것이 줄뿐인 문단에는 저장이 받은 줄을 그대로 둔다. 그런 문단을 가리고 저장본의 모습을 어림하는 데 쓴다.
pub(super) fn came(doc: &Document, lined: &BTreeMap<u32, BTreeSet<u32>>) -> Came {
    let of = |p: &Paragraph| (print(p), p.line_segs.clone(), band::offset(p));
    lined.keys().filter_map(|s| Some((*s, doc.sections.get(*s as usize)?.paragraphs.iter().map(of).collect()))).collect()
}

/// 본문 문단의 글과 모양과 개체를 줄인 지문. 앞과 같은 글자 모양이 되풀이되어 적힌 것은 세지 않는다(문단을 나누었다 이으면 생긴다).
pub(super) fn print(p: &Paragraph) -> u64 {
    let mut h = DefaultHasher::new();
    (&p.text, &p.char_offsets, p.para_shape_id, p.controls.len()).hash(&mut h);
    p.char_shapes.chunk_by(|a, b| a.char_shape_id == b.char_shape_id).for_each(|r| (r[0].start_pos, r[0].char_shape_id).hash(&mut h));
    p.controls.iter().for_each(|c| format!("{:?}", band::common(c)).hash(&mut h));
    h.finish()
}

/// 저장본에 rhwp가 잰 줄의 표지가 남지 않는 hwp 구역인가.
pub(super) fn loses_marks(journal: &EditJournal, section: u32) -> bool {
    !journal.hwpx && !journal.signed.contains(&section)
}

/// 줄을 바꾸는 일 `f`를 하고 쪽을 다시 나눈다.
fn again(core: &mut DocumentCore, f: &dyn Fn(&mut DocumentCore) -> Result<(), EngineError>) -> Result<(), EngineError> {
    core.begin_batch_native().map_err(rhwp_err("저장본의 쪽: 배치"))?;
    let done = f(core);
    core.end_batch_native().map_err(rhwp_err("저장본의 쪽: 쪽 나누기"))?;
    done
}

/// hwpx에서 새 문단의 줄도 적어야 하는 구역인가.
/// - 줄이 적힌 본문 문단이 있으면 그렇다. 자리를 새로 매긴 구역(`band::on_axis`)은 뺀다: 다시 열 때도 새로 매기므로 새 문단에 줄이 없어도 화면과 같고,
///   적으면 받은 자리와 어긋나 도리어 달라진다.
/// - 자리가 모두 0으로 적힌 구역([`EditJournal::flat`])은 rhwp가 줄을 버리고 새로 재므로 적지 않는다. 다만 쪽이나 단을 나눈 문단이 있으면 버리지 않아 글이
///   한자리에 겹치므로 적는다.
pub(super) fn writes_lines(journal: &EditJournal, section: u32, sec: &Section) -> bool {
    if journal.flat.contains(&section) {
        return sec.paragraphs.iter().skip(1).any(|p| p.column_type != ColumnBreakType::None);
    }
    journal.hwpx && journal.lined.contains_key(&section) && !band::on_axis(sec)
}

/// 줄이 있지만 rhwp가 hwpx에 적지 않을 문단들. 줄 없이 받은 문단은 뺀다.
fn fresh(journal: &EditJournal, section: u32, sec: &Section) -> Vec<usize> {
    let none = BTreeSet::new();
    let bare = journal.lined.get(&section).unwrap_or(&none);
    let map = journal.section(section);
    let came_bare = |i: usize| map.map_or(Some(i as u32), |m| m.get(i).copied().flatten()).is_some_and(|o| bare.contains(&o));
    sec.paragraphs.iter().enumerate().filter(|(i, p)| !p.line_segs.is_empty() && unwritten(p) && !omitted(p) && !came_bare(*i)).map(|(i, _)| i).collect()
}

/// hwpx로 저장해 다시 연 모습. 줄만 다시 재어진 문단에는 저장이 받은 줄을 그대로 두므로(`preserve/hwpx.rs`의 `graft`), 구역 `section`의 그런 문단은 받은
/// 줄로 내보낸다.
pub(super) fn reopened(core: &mut DocumentCore, journal: &EditJournal, section: u32) -> Option<DocumentCore> {
    let sec = core.document_mut().sections.get_mut(section as usize)?;
    let mut was = Vec::new();
    for i in fresh(journal, section, sec) {
        let p = &mut sec.paragraphs[i];
        let Some((lines, by)) = kept(journal, section, i as u32, p) else { continue };
        was.push((i, Frame::of(p)));
        p.source_line_seg_vertical_pos = by.map(|by| lines.iter().map(|l| l.vertical_pos.saturating_add(by)).collect());
        p.line_segs = lines.to_vec();
    }
    let bytes = core.export_hwpx_native();
    let paras = &mut core.document_mut().sections[section as usize].paragraphs;
    was.iter().for_each(|(i, f)| f.put(&mut paras[*i]));
    open_core(&bytes.ok()?).ok()
}

/// 새 문단의 줄도 적어야 하는 구역([`writes_lines`])에서, 명령이 만들거나 다시 잰 문단의 줄이 저장본에 적히게 표지를 뗀다. rhwp는 줄이 없는 본문
/// 문단이 하나라도 새로 생기면 다시 열 때 구역 전체의 세로 자리를 새로 매겨, 고치지 않은 문단까지 화면과 다른 자리에 놓는다. 처음부터 줄이 없던 문단은
/// 그대로 둔다.
///
/// 표지가 있는 줄은 rhwp가 그릴 때마다 개체 옆으로 다시 재고, 뗀 줄은 적힌 값대로 그린다. 그 값으로는 둘러싸기 개체와 더 겹치면 물린다
/// ([`band::keep_beside`]와 같다): 글이 그림 밑에 깔리는 것이 다시 열 때 몇 px 옮겨지는 것보다 나쁘다. 다만 물려서 쪽 수가 달라지거나, 다시 연 문서에서는
/// 그대로 겹치면 적는다: 화면과 저장본이 말없이 다른 것이 더 나쁘고, 쪽 수가 다르면 저장이 거절되기도 한다. 다시 연 모습은 내보내 보아야 안다. 그림을 다른
/// 그림 옆에 놓을 때나 있는 일이라 글을 칠 때는 하지 않는다.
fn write_lines(core: &mut DocumentCore, journal: &EditJournal, section: u32) -> Result<(), EngineError> {
    let s = section as usize;
    let Some(sec) = core.document().sections.get(s).filter(|sec| writes_lines(journal, section, sec)) else { return Ok(()) };
    let fresh = fresh(journal, section, sec);
    let (Some(&from), Some(&to)) = (fresh.first(), fresh.last()) else { return Ok(()) };
    // 줄을 버리지 않는 `flat` 구역에서는 적지 않으면 글이 한자리에 겹치므로 늘 적는다.
    let before = if journal.flat.contains(&section) { None } else { band::clash_near(core, section, from, to) };
    let was: Vec<Frame> = if before.is_some() { sec.paragraphs.iter().map(Frame::of).collect() } else { Vec::new() };
    let write = |core: &mut DocumentCore| {
        again(core, &|core| {
            let paras = &mut core.document_mut().sections[s].paragraphs;
            for i in &fresh {
                let p = &mut paras[*i];
                p.line_segs.iter_mut().for_each(|l| l.tag &= !MADE);
                p.layout_float_band = split_row(&p.line_segs);
            }
            // 받은 줄이 없던 구역에서 줄 없던 문단은 자리 0에서 재어 둔다(`edit.rs`의 `Below`). 이제 적힌 줄이 있으니 0은 쪽의 처음으로 읽힌다. 앞 문단에 잇는다.
            let (mut end, mut blind) = (0, 0);
            for p in paras.iter_mut() {
                let Some(first) = p.line_segs.first() else {
                    blind += 1;
                    continue;
                };
                if first.tag & MADE != 0 && first.vertical_pos == 0 && end > 0 && p.column_type == ColumnBreakType::None {
                    let top = seg_advance(first).saturating_mul(blind).saturating_add(end);
                    band::slide(p, top);
                }
                (end, blind) = (seg_end(p).unwrap_or(0), 0);
            }
            core.refresh_section_native(s).map(drop).map_err(rhwp_err("저장본의 쪽: 줄 적기"))
        })
    };
    write(core)?;
    let after = before.and_then(|_| band::clash_near(core, section, from, to));
    let Some((before, after)) = before.zip(after).filter(|(before, after)| band::worse(before, after)) else { return Ok(()) };
    let pages = core.page_count();
    again(core, &|core| {
        was.iter().zip(&mut core.document_mut().sections[s].paragraphs).for_each(|(f, p)| f.put(p));
        core.refresh_section_native(s).map(drop).map_err(rhwp_err("저장본의 쪽: 줄 물리기"))
    })?;
    // 저장본에서도 겹치지 않아야 물린다. 아니면 화면만 멀쩡하고 다시 열면 글이 깔린다.
    // 적으면 겹칠 넓이에 견주어 얼마 안 되면 겹치지 않는 것으로 본다.
    let more = |v: &[f64; 3]| v.iter().zip(&before).map(|(v, b)| (v - b).max(0.0)).sum::<f64>();
    let holds = |r: DocumentCore| r.page_count() == pages && band::clash_near(&r, section, from, to).is_some_and(|there| more(&there) * 4.0 < more(&after));
    if core.page_count() == pages && reopened(core, journal, section).is_some_and(holds) {
        return Ok(());
    }
    write(core)
}

/// 표를 만들거나 바꾼 뒤, 그 표(`tables`: 구역, 본문 문단, 컨트롤. 컨트롤이 `None`이면 그 문단의 표 모두)의 칸에 새로 생긴 줄에서 표지를 뗀다. 한/글이 쓴
/// hwp에는 표지 없이 적히는데, rhwp는 표지가 있는 칸의 높이를 몇 px 다르게 세어 표 뒤의 글이 화면과 저장본에서 다른 자리에 놓인다. 새 표와 같은 문단에
/// 있던 표는 받은 바이트로 저장되므로 두어야 한다.
pub(super) fn unmark_cells(core: &mut DocumentCore, journal: &EditJournal, tables: &[(u32, u32, Option<u32>)]) -> Result<(), EngineError> {
    fn off(p: &mut Paragraph, only: Option<u32>) -> bool {
        let tables = (0u32..).zip(&mut p.controls).filter(|(k, _)| only.is_none_or(|o| o == *k)).filter_map(|(_, c)| if let Control::Table(t) = c { Some(&mut t.cells) } else { None });
        tables.flatten().flat_map(|c| &mut c.paragraphs).fold(false, |any, p| {
            let made = p.line_segs.iter_mut().filter(|l| l.tag & MADE != 0).map(|l| l.tag &= !MADE).count() > 0;
            off(p, None) || made || any
        })
    }
    for &(section, para, control) in tables.iter().filter(|(s, ..)| loses_marks(journal, *s) && !journal.refolded(*s)) {
        let s = section as usize;
        let host = core.document_mut().sections.get_mut(s).and_then(|sec| sec.paragraphs.get_mut(para as usize));
        if host.is_some_and(|p| off(p, control)) {
            again(core, &|core| core.refresh_section_native(s).map(drop).map_err(rhwp_err("저장본의 쪽: 칸의 줄")))?;
        }
    }
    Ok(())
}

/// 개체를 놓은 본문 문단(`own`)이나 그 둘레가 있는 구역(`near`)에서, 새로 잰 줄을 받은 줄로 읽으면 쪽이 달리 갈리는지 본다. 저장본에 적힌 줄은 다시 열 때
/// 받은 줄이 되고, rhwp는 새로 잰 줄(`layout_space_metrics`가 있다)과 달리 쪽 끝에서 쪽을 달리 가를 수 있다. 저장할 때처럼 쪽마다 되감아 놓고 보고
/// ([`PerPage`]), 그래도 달라지면 받은 줄로 둔다.
pub(super) fn count_as_saved(core: &mut DocumentCore, journal: &EditJournal, own: &[TextPos], near: &[u32]) -> Result<(), EngineError> {
    let held: BTreeSet<u32> = own.iter().filter(|at| at.cell.is_empty()).map(|at| at.section).chain(near.iter().copied()).filter(|s| !journal.refolded(*s)).collect();
    let starts = |core: &DocumentCore| ((0..core.page_count()).map(|page| page_start(core, page)).collect::<Vec<_>>(), page_starts(core));
    for section in held {
        let s = section as usize;
        let Some(sec) = core.document().sections.get(s) else { continue };
        // rhwp가 만든 hwp에는 표지도 저장된다.
        let signed = !journal.hwpx && journal.signed.contains(&section);
        let fresh = |p: &Paragraph| !p.layout_space_metrics.is_empty() && (signed || p.line_segs.iter().all(|l| l.tag & MADE == 0)) && !omitted(p);
        let was: Vec<(usize, Frame)> = sec.paragraphs.iter().enumerate().filter(|(_, p)| fresh(p)).map(|(i, p)| (i, Frame::of(p))).collect();
        if was.is_empty() {
            continue;
        }
        let pages = starts(core);
        let turn = |core: &mut DocumentCore, back: bool| {
            again(core, &|core| {
                let paras = &mut core.document_mut().sections[s].paragraphs;
                for (i, was) in &was {
                    if back {
                        was.put(&mut paras[*i]);
                    } else {
                        paras[*i].layout_space_metrics.clear();
                        paras[*i].rebuilt_source_line_frame = false;
                    }
                }
                core.refresh_section_native(s).map(drop).map_err(rhwp_err("저장본의 쪽: 개체를 놓은 줄"))
            })
        };
        let same = {
            let mut saved = PerPage::new(core, |k, sec| k == section && rewinds(journal, k, sec));
            turn(&mut saved, false)?;
            starts(&saved) == pages
        };
        turn(core, same)?;
    }
    Ok(())
}

/// 본문 문단 `i`가 줄 없이 온 문단인가. 글을 고치지 않는 한 저장본에도 줄이 적히지 않는다.
pub(super) fn came_bare(journal: &EditJournal, section: u32, i: u32) -> bool {
    matches!(journal.origin(section, i, &[]), Origin::Orig { para, .. } if journal.lined.get(&section).is_none_or(|bare| bare.contains(&para)))
}

/// 본문 문단 `i`의 줄의 자리에 더하면 받은 자리가 되던 값([`Came`]).
pub(super) fn came_offset(journal: &EditJournal, section: u32, i: u32) -> Option<i32> {
    let Origin::Orig { para, .. } = journal.origin(section, i, &[]) else { return None };
    journal.came.get(&section)?.get(para as usize)?.2
}

/// 본문 문단 `i`가 받은 것과 줄만 달라 저장이 그대로 둘(`preserve/hwpx.rs`의 `graft`) 받은 줄과, 줄의 자리에 더하면 받은 자리가 되는 값.
pub(super) fn kept<'a>(journal: &'a EditJournal, section: u32, i: u32, p: &Paragraph) -> Option<(&'a [LineSeg], Option<i32>)> {
    let Origin::Orig { para, .. } = journal.origin(section, i, &[]) else { return None };
    let (was, lines, by) = journal.came.get(&section)?.get(para as usize)?;
    (*was == print(p)).then_some((lines, *by))
}

/// 본문 문단 `i`가 받을 때 지녔던 줄. 줄이 적힌 hwpx 구역에서만 안다([`EditJournal::came`]).
pub(super) fn came_lines(journal: &EditJournal, section: u32, i: u32) -> &[LineSeg] {
    let Origin::Orig { para, .. } = journal.origin(section, i, &[]) else { return &[] };
    journal.came.get(&section).and_then(|v| v.get(para as usize)).map_or(&[], |(_, lines, _)| lines)
}

impl Pages {
    pub(super) fn of<'a>(core: &DocumentCore, journal: &EditJournal, sections: &[u32], cmds: impl IntoIterator<Item = &'a EditCmd>) -> Pages {
        let always = cmds.into_iter().any(|c| {
            is_table_cmd(c) || is_picture_cmd(c) || is_note_cmd(c) || matches!(c, EditCmd::PageBreak { .. })
        });
        Pages { count: core.page_count(), always, sections: sections.iter().filter_map(|s| Lines::of(core, *s, loses_marks(journal, *s))).collect() }
    }

    /// 배치를 끝낸 뒤에 부른다.
    pub(super) fn settle(&self, core: &mut DocumentCore, journal: &EditJournal) -> Result<(), EngineError> {
        for l in self.sections.iter().filter(|l| !journal.refolded(l.section)) {
            write_lines(core, journal, l.section)?;
        }
        let pages = core.page_count();
        if pages == self.count && !self.always {
            return Ok(());
        }
        for s in self.sections.iter().map(|l| l.section).filter(|s| loses_marks(journal, *s) && !journal.refolded(*s)) {
            let Some(lines) = Lines::of(core, s, true).filter(|l| !l.made.is_empty()) else { continue };
            again(core, &|core| {
                let paras = &mut core.document_mut().sections[s as usize].paragraphs;
                for (i, _) in &lines.made {
                    let p = &mut paras[*i];
                    if holds_gso(p) || omitted(p) {
                        clear_lines(p);
                    } else {
                        p.line_segs.iter_mut().for_each(|l| l.tag &= !MADE);
                    }
                }
                core.refresh_section_native(s as usize).map(drop).map_err(rhwp_err("저장본의 쪽: 줄"))
            })?;
            if core.page_count() == pages {
                again(core, &|core| lines.put(core).map(drop))?;
            }
        }
        Ok(())
    }

    /// 되돌린 문서에 배치 전의 줄을 놓는다.
    pub(super) fn put(&self, core: &mut DocumentCore) -> Result<(), EngineError> {
        self.sections.iter().try_for_each(|l| l.put(core).map(drop))
    }
}
