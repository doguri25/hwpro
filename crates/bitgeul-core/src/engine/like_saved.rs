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

use rhwp::model::control::Control;
use rhwp::model::document::{Document, Section};
use rhwp::model::paragraph::{tab_ext_is_placeholder, ColumnBreakType, Paragraph};
use rhwp::DocumentCore;

use super::band;
use super::edit::rhwp_err;
use super::error::EngineError;
use super::format::{seg_advance, seg_end, Frame};
use super::journal::EditJournal;
use super::note_make::is_note_cmd;
use super::page_fit::{clear_lines, MADE};
use super::picture::is_picture_cmd;
use super::table::is_table_cmd;
use crate::protocol::EditCmd;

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

/// 저장본에 rhwp가 잰 줄의 표지가 남지 않는 hwp 구역인가.
fn loses_marks(journal: &EditJournal, section: u32) -> bool {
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
    journal.lined.contains_key(&section) && !band::on_axis(sec)
}

/// 새 문단의 줄도 적어야 하는 구역([`writes_lines`])에서, 명령이 만들거나 다시 잰 문단의 줄이 저장본에 적히게 표지를 뗀다. rhwp는 줄이 없는 본문
/// 문단이 하나라도 새로 생기면 다시 열 때 구역 전체의 세로 자리를 새로 매겨, 고치지 않은 문단까지 화면과 다른 자리에 놓는다. 처음부터 줄이 없던 문단은
/// 그대로 둔다.
fn write_lines(core: &mut DocumentCore, journal: &EditJournal, section: u32) -> Result<(), EngineError> {
    let s = section as usize;
    let Some(sec) = core.document().sections.get(s).filter(|sec| writes_lines(journal, section, sec)) else { return Ok(()) };
    let none = BTreeSet::new();
    let bare = journal.lined.get(&section).unwrap_or(&none);
    let map = journal.section(section);
    let came_bare = |i: usize| map.map_or(Some(i as u32), |m| m.get(i).copied().flatten()).is_some_and(|o| bare.contains(&o));
    let fresh: Vec<usize> = sec.paragraphs.iter().enumerate().filter(|(i, p)| !p.line_segs.is_empty() && unwritten(p) && !omitted(p) && !came_bare(*i)).map(|(i, _)| i).collect();
    if fresh.is_empty() {
        return Ok(());
    }
    again(core, &|core| {
        let paras = &mut core.document_mut().sections[s].paragraphs;
        fresh.iter().for_each(|i| paras[*i].line_segs.iter_mut().for_each(|l| l.tag &= !MADE));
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
                    if holds_gso(p) {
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
