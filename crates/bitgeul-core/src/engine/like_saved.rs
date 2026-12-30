//! 쪽 수가 달라진 명령 뒤에, 화면을 저장해 다시 연 것과 같은 쪽으로 맞춘다.
//!
//! rhwp는 스스로 잰 줄(비트 31)과 받은 줄을 놓고 쪽을 다르게 나눈다. 받은 줄이면 쪽 끝을 조금 넘어도 그 쪽에 두고, 잰 줄이면 다음 쪽으로
//! 보낸다. 한/글이 쓴 hwp에는 그 표지를 적을 데가 없어, 저장본의 줄은 모두 받은 줄이고 그림이나 도형을 넣은 문단에는 줄이 없다
//! (`preserve/hwp.rs`). 그래서 꽉 찬 쪽에서 개체나 표를 놓거나 지우면 화면과 저장본의 쪽 수가 갈려 저장이 거절될 수 있다.
//!
//! 개체나 표, 주를 다루는 명령이거나 명령이 쪽 수를 바꾸었을 때만, 저장본에서 달라질 줄을 저장본처럼 바꾸어 쪽을 나누어 본다. 쪽 수가 그대로면 도로 놓고, 다르면 바꾼 채로 둔다.
//! rhwp가 만든 hwp(표지가 저장된다)와 hwpx(잰 줄을 적지 않는다)는 하지 않는다.

use rhwp::model::control::Control;
use rhwp::model::paragraph::{tab_ext_is_placeholder, Paragraph};
use rhwp::DocumentCore;

use super::edit::rhwp_err;
use super::error::EngineError;
use super::format::Frame;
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

/// 줄이 있어도 rhwp가 저장본에 적지 않는 문단인가: 새로 잰 줄에 너비를 셈하지 않은 탭이 있다(rhwp `can_serialize_line_partition`).
pub(super) fn omitted(p: &Paragraph) -> bool {
    let tabs = p.text.chars().filter(|c| *c == '\t').count();
    p.stored_text_partition_is_dirty() || !p.layout_space_metrics.is_empty() && (0..tabs).any(|i| p.tab_extended.get(i).is_none_or(tab_ext_is_placeholder))
}

/// 저장본에 rhwp가 잰 줄의 표지가 남지 않는 hwp 구역인가.
fn loses_marks(journal: &EditJournal, section: u32) -> bool {
    !journal.hwpx && !journal.signed.contains(&section)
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
        let pages = core.page_count();
        if pages == self.count && !self.always {
            return Ok(());
        }
        for s in self.sections.iter().map(|l| l.section).filter(|s| loses_marks(journal, *s) && !journal.refolded(*s)) {
            let Some(lines) = Lines::of(core, s, true).filter(|l| !l.made.is_empty()) else { continue };
            let again = |core: &mut DocumentCore, f: &dyn Fn(&mut DocumentCore) -> Result<(), EngineError>| {
                core.begin_batch_native().map_err(rhwp_err("저장본의 쪽: 배치"))?;
                let done = f(core);
                core.end_batch_native().map_err(rhwp_err("저장본의 쪽: 쪽 나누기"))?;
                done
            };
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
