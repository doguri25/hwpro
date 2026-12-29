//! 문서의 메모 목록. 메모는 글의 한 범위에 걸린 필드이고, 그 내용은 필드에 딸린 문단들이다(hwp는 구역 끝의 메모 목록,
//! hwpx는 `<hp:fieldBegin type="MEMO">` 안. 둘 다 rhwp가 필드에 달아 준다). 새로 다는 것은 `memo_make.rs`가, 고치고 지우는 것은 `memo_change.rs`가 한다.

use std::collections::BTreeSet;

use rhwp::model::control::{Control, Field, FieldType};
use rhwp::model::paragraph::Paragraph;
use rhwp::DocumentCore;

use super::caret::has_text_at;
use super::edit::{positions_of, range_text};
use super::memo_change::number;
use super::{DocEngine, EngineError};
use crate::protocol::{CellStep, DocFormat, DocMemos, Memo, MemoFixed, TextPos};

/// 한 번에 주는 메모 수. 넘으면 `total`이 더 크다.
const MEMO_MAX: usize = 500;
/// 메모와 메모가 걸린 글을 이만큼까지만 준다(글자).
const TEXT_MAX: usize = 4_000;
const QUOTE_MAX: usize = 200;
/// 칸 안의 칸, 글상자 안의 글상자를 이보다 깊이 들어가지 않는다.
const DEPTH_MAX: usize = 32;

pub(super) fn is_memo(f: &Field) -> bool {
    f.field_type == FieldType::Memo || f.command.starts_with("MEMO/")
}

/// `MEMO/<모양>/<번호>/<id>/<id>/<작성자>/\;;`의 작성자. 없으면 빈 글.
fn author(command: &str) -> String {
    let name = command.strip_prefix("MEMO/").and_then(|c| c.split('/').nth(4)).unwrap_or("");
    // 끝맺는 표지(`\;;`)만 남은 자리는 이름이 아니다.
    if name.starts_with("\\;") { String::new() } else { name.trim().to_string() }
}

fn cut(s: String, max: usize) -> String {
    match s.char_indices().nth(max) {
        Some((i, _)) => format!("{}…", &s[..i]),
        None => s,
    }
}

/// 문단들의 글을 줄바꿈으로 잇는다. 메모 안의 표는 칸의 글을 잇는다.
fn text_of(paras: &[Paragraph], depth: usize, out: &mut String) {
    for p in paras {
        if !out.is_empty() {
            out.push('\n');
        }
        out.extend(p.text.chars().filter(|c| !c.is_control() || matches!(c, '\n' | '\t')));
        for c in &p.controls {
            if let (Control::Table(t), true) = (c, depth < DEPTH_MAX) {
                t.cells.iter().for_each(|cell| text_of(&cell.paragraphs, depth + 1, out));
            }
        }
    }
}

struct Found<'a> {
    field: &'a Field,
    quote: String,
    start: TextPos,
    end: TextPos,
}

/// 문단의 컨트롤마다 `see`(문단, 순번, 문단의 처음 자리)를 부르고, 그 안(칸, 머리말·꼬리말, 각주·미주, 글상자)도 훑는다. 메모의 글은 훑지 않는다.
fn walk<'a>(paras: &'a [Paragraph], at: &TextPos, see: &mut impl FnMut(&'a Paragraph, usize, &TextPos)) {
    for (i, p) in paras.iter().enumerate() {
        let mut here = TextPos { offset: 0, ..at.clone() };
        match here.cell.last_mut() {
            Some(step) => step.para = i as u32,
            None => here.para = i as u32,
        }
        for (c, control) in p.controls.iter().enumerate() {
            let inside = |cell: usize| {
                let mut cells = here.cell.clone();
                cells.push(CellStep { control: c as u32, cell: cell as u32, para: 0 });
                TextPos { cell: cells, ..here.clone() }
            };
            see(p, c, &here);
            match control {
                _ if here.cell.len() >= DEPTH_MAX => {}
                Control::Table(t) => t.cells.iter().enumerate().for_each(|(k, cell)| walk(&cell.paragraphs, &inside(k), see)),
                Control::Header(h) => walk(&h.paragraphs, &inside(0), see),
                Control::Footer(h) => walk(&h.paragraphs, &inside(0), see),
                Control::Footnote(n) => walk(&n.paragraphs, &inside(0), see),
                Control::Endnote(n) => walk(&n.paragraphs, &inside(0), see),
                Control::Shape(s) => {
                    for k in 0.. {
                        let Some(shape) = s.textbox_shape_at(k) else { break };
                        if let Some(text) = shape.drawing().and_then(|d| d.text_box.as_ref()) {
                            walk(&text.paragraphs, &inside(k), see);
                        }
                    }
                }
                _ => {}
            }
        }
    }
}

/// 문서의 컨트롤을 문서 차례로 본다([`walk`]).
pub(super) fn each_control<'a>(core: &'a DocumentCore, see: &mut impl FnMut(&'a Paragraph, usize, &TextPos)) {
    for (s, section) in core.document().sections.iter().enumerate() {
        walk(&section.paragraphs, &TextPos { section: s as u32, para: 0, offset: 0, cell: vec![] }, see);
    }
}

/// 문서의 메모를 문서 차례로.
fn found_in(core: &DocumentCore) -> Vec<Found<'_>> {
    let mut found = Vec::new();
    each_control(core, &mut |p, c, here| {
        let Control::Field(field) = &p.controls[c] else { return };
        if !is_memo(field) {
            return;
        }
        let (a, b) = match p.field_ranges.iter().find(|r| r.control_idx == c) {
            Some(r) => (r.start_char_idx, r.end_char_idx.max(r.start_char_idx)),
            // 다른 문단에서 끝나는 메모: 시작한 문단의 끝까지.
            None => (positions_of(p)[c], p.text.chars().count()),
        };
        let (a, b) = (a as u32, b as u32);
        found.push(Found {
            field,
            quote: range_text(p, a, b),
            start: TextPos { offset: a, ..here.clone() },
            end: TextPos { offset: b, ..here.clone() },
        });
    });
    found
}

impl DocEngine {
    /// 둘 넘는 메모가 함께 쓰는 번호. hwp는 메모의 글을 번호로만 찾으므로 이런 메모는 고치지도 지우지도 못한다. hwpx는 글이 필드 안에 있어 비어
    /// 있다.
    pub(super) fn shared_numbers(&self) -> BTreeSet<u32> {
        let mut seen = BTreeSet::new();
        let twice = |n: &u32| !seen.insert(*n);
        if self.format == DocFormat::Hwpx { BTreeSet::new() } else { found_in(&self.core).iter().map(|f| number(f.field)).filter(twice).collect() }
    }

    /// 메모가 걸린 글이 그려진 쪽. 문단이 한 쪽에만 있으면 길잡이로 알고, 쪽의 맨 위에 있거나 여러 쪽에 걸쳤으면 그 자리를 잰다.
    /// 재지 못하면 None. 들어온 머리말의 쪽은 그대로 둔다. 다른 문단을 재면 앞에서 지은 쪽의 셈을 버린다(`redraw`). `on`은 앞에 잰 문단이다.
    pub(super) fn memo_page(&mut self, at: &TextPos, on: &mut Option<(u32, u32)>) -> Option<u32> {
        let key = (at.section, at.para);
        match self.page_index.hint(key) {
            (Some(a), Some(b)) if a == b => Some(a),
            (Some(_), Some(_)) => {
                if on.replace(key) != Some(key) {
                    self.settle();
                }
                self.rect_of(at).ok().flatten().map(|r| r.page)
            }
            _ => None,
        }
    }

    /// 문서의 메모를 문서 차례로. 문서를 바꾸지 않는다. 결과의 `doc_id`는 비워 둔다.
    pub fn memos(&mut self) -> Result<DocMemos, EngineError> {
        let found = found_in(&self.core);
        let shared = self.shared_numbers();
        let total = found.len() as u32;
        let base = self.save_slot.base();
        let mut memos: Vec<Memo> = found
            .into_iter()
            .take(MEMO_MAX)
            .map(|f| {
                let mut text = String::new();
                text_of(&f.field.memo_paragraphs, 0, &mut text);
                // 커서가 갈 수 없는 자리(칸에 달린 미주, 묶은 개체 따위)의 메모는 글만 준다.
                let there = has_text_at(&self.core, &f.start);
                let fixed = |drop| if there { self.memo_fixed(base.as_deref(), &f.start, f.field, drop, &shared) } else { Some(MemoFixed::Place) };
                Memo {
                    number: number(f.field),
                    no_edit: fixed(false),
                    no_drop: fixed(true),
                    author: author(&f.field.command),
                    text: cut(text.trim_matches('\n').to_string(), TEXT_MAX),
                    quote: cut(f.quote, QUOTE_MAX),
                    page: None,
                    start: there.then(|| f.start.clone()),
                    end: there.then_some(f.end),
                }
            })
            .collect();
        if !memos.is_empty() {
            self.ensure_page_index();
            let mut on = None;
            for m in &mut memos {
                m.page = m.start.as_ref().and_then(|at| self.memo_page(at, &mut on));
            }
        }
        Ok(DocMemos { doc_id: String::new(), revision: self.revision, total, memos })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_author_is_read_from_the_command() {
        assert_eq!(author("MEMO/65535/2/1650281184/31247371/홍길동/\\;;"), "홍길동");
        assert_eq!(author("MEMO/65535/2/1650281184/31247371/\\;;"), "");
        for c in ["", "MEMO/", "MEMO/1/2", "Clickhere:set:1"] {
            assert_eq!(author(c), "", "{c}");
        }
    }

    #[test]
    fn long_text_is_cut_at_a_character() {
        assert_eq!(cut("가나다".into(), 3), "가나다");
        assert_eq!(cut("가나다라".into(), 3), "가나다…");
    }
}
