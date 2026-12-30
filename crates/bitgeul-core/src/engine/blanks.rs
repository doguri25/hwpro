//! 양식의 빈칸 찾기(`form_read`): 본문과 표 칸에서 이름이 있는 빈 칸, 빈 누름틀, 쌍점으로 끝난 글을 문서 차례로 모은다. 문서를 바꾸지 않는다.
//! 무엇을 이름으로 보는지는 `crate::form`이 정한다.

use rhwp::model::control::Control;
use rhwp::model::document::Document;
use rhwp::model::paragraph::Paragraph;
use rhwp::model::style::FillType;
use rhwp::model::table::{Cell, Table};

use super::{slot, DocEngine};
use crate::ai::ParaRef;
use crate::form::{names, tail, BlankKind, FormBlank, GridCell, MAX_BLANKS};
use crate::protocol::{CellStep, TextPos};

/// 칸 안의 칸을 이보다 깊이 들어가지 않는다.
const DEPTH_MAX: usize = 8;
/// 이보다 좁은 칸은 꾸밈이다(HU, 3.5mm).
const NARROW: u32 = 1_000;

/// 빈칸과, 그 이름이 적힌 문단들. 누름틀의 안내문에서 온 이름이면 문단이 없다.
pub(crate) struct Named {
    pub blank: FormBlank,
    pub from: Vec<ParaRef>,
}

/// 칸의 이름표들과 그것이 적힌 문단들.
#[derive(Clone, Default)]
struct Labels {
    names: Vec<String>,
    from: Vec<ParaRef>,
}

impl DocEngine {
    /// 문서의 빈칸들(문서 차례, [`MAX_BLANKS`]개까지).
    pub fn blanks(&self) -> Vec<FormBlank> {
        self.named_blanks().into_iter().map(|n| n.blank).collect()
    }

    /// [`Self::blanks`]와, 저마다의 이름이 적힌 곳.
    pub(crate) fn named_blanks(&self) -> Vec<Named> {
        let doc = self.core.document();
        let mut out = Vec::new();
        for (section, s) in (0u32..).zip(&doc.sections) {
            let at = TextPos { section, para: 0, offset: 0, cell: Vec::new() };
            walk(doc, &s.paragraphs, &at, &Labels::default(), &mut out);
        }
        out.truncate(MAX_BLANKS);
        out
    }
}

/// `named`: 이 문단들이 든 칸의 이름표들.
fn walk(doc: &Document, paras: &[Paragraph], at: &TextPos, named: &Labels, out: &mut Vec<Named>) {
    for (i, p) in (0u32..).zip(paras) {
        if out.len() >= MAX_BLANKS {
            return;
        }
        let mut here = TextPos { offset: 0, ..at.clone() };
        match here.cell.last_mut() {
            Some(step) => step.para = i,
            None => here.para = i,
        }
        let before = out.len();
        slots(p, &here, named, out);
        // "성명: 〔누름틀〕"의 빈칸은 누름틀 하나다.
        let slotted = |offset: u32| out[before..].iter().any(|b| b.blank.at.offset >= offset);
        if let Some((name, offset, spaced)) = tail(&p.text).filter(|t| !slotted(t.1)) {
            // 칸의 이름이 있으면 함께 적는다("신청인 | 성명:").
            let more = named.names.first().filter(|n| **n != name).cloned();
            let mut from = vec![ParaRef::of(&here)];
            from.extend(more.iter().flat_map(|_| named.from.iter().cloned()));
            let names = std::iter::once(name).chain(more).collect();
            out.push(Named { blank: FormBlank { at: TextPos { offset, ..here.clone() }, kind: BlankKind::Tail, names, pad: !spaced }, from });
        }
        for (control, c) in (0u32..).zip(&p.controls) {
            if let Control::Table(t) = c {
                if here.cell.len() < DEPTH_MAX {
                    table(doc, t, &here, control, out);
                }
            }
        }
    }
}

/// 이 문단의 빈 누름틀. 이름은 바로 앞의 글, 없으면 칸의 이름, 그것도 없으면 안내문이다.
fn slots(p: &Paragraph, here: &TextPos, named: &Labels, out: &mut Vec<Named>) {
    for (k, _) in p.controls.iter().enumerate().filter(|(_, c)| matches!(c, Control::Field(_))) {
        let Some(b) = slot::blank(p, k) else { continue };
        if b.start != b.end || slot::slot_at(p, b.start as u32) != Some(k) {
            continue;
        }
        let before: String = p.text.chars().take(b.start).collect();
        let word = before.rsplit(['\t', ',', '/']).next().unwrap_or("").trim().trim_end_matches([':', '：']).trim();
        // "기간은 〔〕까지"의 이름은 "기간"이다.
        let word = word.strip_suffix(['은', '는']).filter(|w| w.chars().count() >= 2).unwrap_or(word);
        let short = |s: &str| (1..=20).contains(&s.chars().count()) && s.chars().any(char::is_alphabetic);
        let Labels { mut names, from } = if short(word) { Labels { names: vec![word.to_owned()], from: vec![ParaRef::of(here)] } } else { named.clone() };
        if names.is_empty() && !b.guide.is_empty() {
            names.push(b.guide.chars().take(40).collect());
        }
        if !names.is_empty() {
            out.push(Named { blank: FormBlank { at: TextPos { offset: b.start as u32, ..here.clone() }, kind: BlankKind::Slot, names, pad: false }, from });
        }
    }
}

fn table(doc: &Document, t: &Table, host: &TextPos, control: u32, out: &mut Vec<Named>) {
    let grid: Vec<GridCell> = t.cells.iter().map(|c| grid_cell(doc, c)).collect();
    // 칸은 줄, 열 차례로 본다. 받은 파일의 칸 차례와 다를 수 있다.
    let mut order: Vec<usize> = (0..t.cells.len()).collect();
    order.sort_by_key(|&k| (t.cells[k].row, t.cells[k].col));
    for k in order {
        let c = &t.cells[k];
        let inside = |cell: usize, para: usize| {
            let mut at = host.clone();
            at.cell.push(CellStep { control, cell: cell as u32, para: para as u32 });
            at
        };
        let at = inside(k, 0);
        let mut named = Labels::default();
        for l in names(&grid, k) {
            named.names.push(grid[l].name());
            named.from.extend((0..t.cells[l].paragraphs.len()).map(|p| ParaRef::of(&inside(l, p))));
        }
        let empty = c.paragraphs.iter().all(|p| p.controls.is_empty() && p.text.chars().all(char::is_whitespace));
        if !empty {
            walk(doc, &c.paragraphs, &at, &named, out);
        } else if !named.names.is_empty() && !c.paragraphs.is_empty() && c.width >= NARROW && out.len() < MAX_BLANKS {
            out.push(Named { blank: FormBlank { at, kind: BlankKind::Cell, names: named.names, pad: false }, from: named.from });
        }
    }
}

fn grid_cell(doc: &Document, c: &Cell) -> GridCell {
    let text = c.paragraphs.iter().map(|p| p.text.trim()).filter(|t| !t.is_empty()).collect::<Vec<_>>().join(" ");
    GridCell { row: c.row.into(), col: c.col.into(), rows: c.row_span.max(1).into(), cols: c.col_span.max(1).into(), text, shade: shade(doc, c.border_fill_id) }
}

/// 칸 바탕색을 견줄 수. 칠하지 않았거나 흰색이면 0.
pub(crate) fn shade(doc: &Document, id: u16) -> u32 {
    const WHITE: u32 = 0x00ff_ffff;
    let Some(fill) = usize::from(id).checked_sub(1).and_then(|i| doc.doc_info.border_fills.get(i)).map(|b| &b.fill) else { return 0 };
    match (&fill.fill_type, &fill.solid) {
        (FillType::None, _) => 0,
        (FillType::Solid, Some(s)) if matches!(s.background_color, WHITE | u32::MAX) => 0,
        (FillType::Solid, Some(s)) => (s.background_color & WHITE) + 1,
        _ => u32::MAX - u32::from(id),
    }
}
