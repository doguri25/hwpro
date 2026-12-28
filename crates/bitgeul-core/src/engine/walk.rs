//! 본문과 표 칸(겹친 표 포함)의 문단을 문서 차례로 걷는다: 문단 글 → 그 문단의 표 칸 문단. 표기 검사(`check.rs`)와 기한 찾기
//! (`dues.rs`)가 함께 쓴다. 머리말·각주·글상자의 글은 보지 않는다.

use rhwp::model::control::Control;
use rhwp::model::document::Document;
use rhwp::model::paragraph::Paragraph;
use rhwp::model::style::{HeadType, ParaShape};

use crate::brief::Cell;
use crate::check::Para;
use crate::protocol::{CellStep, TextPos};

/// 걷기에서 모은 문단. `paras[i]`의 문서 자리가 `at[i]`, 문단이 `src[i]`.
pub(crate) struct Walk<'d> {
    shapes: &'d [ParaShape],
    pub(crate) paras: Vec<Para<'d>>,
    pub(crate) at: Vec<TextPos>,
    pub(crate) src: Vec<&'d Paragraph>,
    /// 표 칸 문단이면 그 칸의 자리(이웃 칸을 찾는 데 쓴다). 본문 문단은 `None`.
    pub(crate) spots: Vec<Option<Cell>>,
    cells: u32,
    tables: u32,
}

impl<'d> Walk<'d> {
    pub(crate) fn new(doc: &'d Document) -> Self {
        let mut w =
            Walk {
            shapes: &doc.doc_info.para_shapes,
            paras: Vec::new(),
            at: Vec::new(),
            src: Vec::new(),
            spots: Vec::new(),
            cells: 0,
            tables: 0,
        };
        for (si, section) in doc.sections.iter().enumerate() {
            for (pi, p) in section.paragraphs.iter().enumerate() {
                w.para(si as u32, pi as u32, &mut Vec::new(), (0, None), p);
            }
        }
        w
    }

    fn para(&mut self, section: u32, top: u32, path: &mut Vec<CellStep>, (place, spot): (u32, Option<Cell>), p: &'d Paragraph) {
        // 글머리표(`Bullet`)는 번호가 아니므로 자동 번호로 치지 않는다.
        let auto = self
            .shapes
            .get(usize::from(p.para_shape_id))
            .is_some_and(|s| matches!(s.head_type, HeadType::Number | HeadType::Outline));
        let table = p.controls.iter().any(|c| matches!(c, Control::Table(_)));
        self.paras.push(Para { text: &p.text, place, auto, table, shape: u32::from(p.para_shape_id) });
        self.at.push(TextPos { section, para: top, offset: 0, cell: path.clone() });
        self.src.push(p);
        self.spots.push(spot);
        for (ci, control) in p.controls.iter().enumerate() {
            let Control::Table(table) = control else { continue };
            self.tables += 1;
            let id = self.tables;
            for (cell_i, cell) in table.cells.iter().enumerate() {
                self.cells += 1;
                let spot = Cell {
                    table: id,
                    row: cell.row.into(),
                    col: cell.col.into(),
                    rows: cell.row_span.max(1).into(),
                    cols: cell.col_span.max(1).into(),
                };
                let place = (self.cells, Some(spot));
                for (pi, cp) in cell.paragraphs.iter().enumerate() {
                    path.push(CellStep { control: ci as u32, cell: cell_i as u32, para: pi as u32 });
                    self.para(section, top, path, place, cp);
                    path.pop();
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use rhwp::model::document::Section;
    use rhwp::model::table::{Cell as TableCell, Table};

    use super::*;

    fn para(text: &str, controls: Vec<Control>) -> Paragraph {
        Paragraph { text: text.to_string(), controls, ..Paragraph::default() }
    }

    fn table(cells: Vec<(u16, u16, Vec<Paragraph>)>) -> Control {
        let cells = cells
            .into_iter()
            .map(|(row, col, paragraphs)| TableCell { row, col, row_span: 1, col_span: 1, paragraphs, ..TableCell::default() })
            .collect();
        Control::Table(Box::new(Table { cells, ..Table::default() }))
    }

    /// 본문, 표 칸, 겹친 표의 문단 차례와 `TextPos`.
    #[test]
    fn paragraphs_come_in_document_order_with_their_places() {
        let inner = table(vec![(0, 0, vec![para("속", vec![])])]);
        let outer = table(vec![(0, 0, vec![para("칸1", vec![]), para("칸1-2", vec![inner])]), (0, 1, vec![para("칸2", vec![])])]);
        let paragraphs = vec![para("앞", vec![]), para("표", vec![outer]), para("뒤", vec![])];
        let doc = Document { sections: vec![Section { paragraphs, ..Section::default() }], ..Document::default() };
        let w = Walk::new(&doc);
        let step = |control, cell, para| CellStep { control, cell, para };
        let at = |para, cell: Vec<CellStep>| TextPos { section: 0, para, offset: 0, cell };
        let got: Vec<_> = w.paras.iter().map(|p| p.text).zip(w.at.iter().cloned()).collect();
        assert_eq!(
            got,
            [
                ("앞", at(0, vec![])),
                ("표", at(1, vec![])),
                ("칸1", at(1, vec![step(0, 0, 0)])),
                ("칸1-2", at(1, vec![step(0, 0, 1)])),
                ("속", at(1, vec![step(0, 0, 1), step(0, 0, 0)])),
                ("칸2", at(1, vec![step(0, 1, 0)])),
                ("뒤", at(2, vec![])),
            ]
        );
        let spots: Vec<_> = w.spots.iter().map(|s| s.map(|c| (c.table, c.row, c.col))).collect();
        assert_eq!(spots, [None, None, Some((1, 0, 0)), Some((1, 0, 0)), Some((2, 0, 0)), Some((1, 0, 1)), None]);
    }
}
