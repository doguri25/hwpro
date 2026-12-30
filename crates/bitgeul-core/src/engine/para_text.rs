//! 견주기의 문단 글(M3g T6, 계획서 "견주는 글"). 구역마다 최상위 문단 하나가 한 줄이다: 그 문단 글 뒤에
//! 그 문단 표 칸 문단 글들을 `preserve::text_walk`와 같은 차례(칸 안 표는 재귀)로 `\u{1F}`를 앞에 붙여 잇는다. 그 문단과 그 칸들에 붙은
//! 글상자의 글도 컨트롤 차례로 그렇게 잇는다(고칠 수 있는 글상자만. `zone::box_of`).
//! 칸과 글상자의 문단은 따로 줄이 없다(표 칸을 고치면 표가 든 문단이 바뀐다).
//!
//! - 글 안의 `\u{1E}`·`\u{1F}`는 `\u{FFFD}`로 바꾼다. 그래서 글 줄은 구역 경계 줄(`\u{1E}` 하나)이나 칸 구분과
//!   같아질 수 없다(지난 모습 바이트는 믿지 않는 입력이다).
//! - 그림·머리말 같은 다른 개체의 글은 넣지 않는다(문단 글에 없는 개체는 견주지 못한다 — 알려진 한계).

use rhwp::model::control::Control;
use rhwp::model::paragraph::{ColumnBreakType, Paragraph};

use super::{zone, DocEngine};

/// 칸 글 구분.
pub(crate) const CELL_SEP: char = '\u{1F}';
/// 구역 경계 줄의 글자(`history::diff::SECTION_BREAK`).
pub(crate) const SECTION_SEP: char = '\u{1E}';

/// 최상위 문단 한 줄과 자리.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ParaRow {
    pub section: u32,
    pub para: u32,
    /// 최상위 문단 자기 글의 길이(유니코드 스칼라 수 = 문단 끝 `TextPos.offset`).
    pub own_len: u32,
    pub text: String,
}

impl DocEngine {
    /// 구역·최상위 문단마다 (구역, 문단, 견주는 글). 문서 차례.
    pub fn para_texts(&self) -> Vec<(u32, u32, String)> {
        self.para_rows().into_iter().map(|r| (r.section, r.para, r.text)).collect()
    }

    /// `para_texts`와 같고 문단 자기 글 길이도 준다(견주기 자리 재기).
    pub(crate) fn para_rows(&self) -> Vec<ParaRow> {
        let mut out = Vec::new();
        for (si, section) in self.core.document().sections.iter().enumerate() {
            for (pi, para) in section.paragraphs.iter().enumerate() {
                out.push(ParaRow {
                    section: u32::try_from(si).unwrap_or(u32::MAX),
                    para: u32::try_from(pi).unwrap_or(u32::MAX),
                    own_len: u32::try_from(para.text.chars().count()).unwrap_or(u32::MAX),
                    text: row_text(para),
                });
            }
        }
        out
    }

    /// 구역 0의 최상위 문단 수.
    pub(crate) fn top_count(&self) -> usize {
        self.core.document().sections.first().map_or(0, |s| s.paragraphs.len())
    }

    /// 구역 0의 문단 줄기: 본문(`None`)이나 표 칸(최상위 문단, 컨트롤, 칸).
    pub(super) fn flow(&self, cell: Option<(u32, u32, u32)>) -> Option<&[Paragraph]> {
        let top = &self.core.document().sections.first()?.paragraphs;
        let Some((para, control, cell)) = cell else { return Some(top) };
        match top.get(para as usize)?.controls.get(control as usize)? {
            Control::Table(t) => Some(&t.cells.get(cell as usize)?.paragraphs),
            _ => None,
        }
    }

    /// `flow`의 문단 수. 그런 칸이 없으면 `None`.
    pub(crate) fn flow_len(&self, cell: Option<(u32, u32, u32)>) -> Option<usize> {
        self.flow(cell).map(<[_]>::len)
    }

    /// `flow`의 문단 하나의 제 글(품은 표 칸의 글은 빼고, 구분 글자는 `para_texts`처럼 바꾼다). 글자를 칠 때 문서 전체를 읽지 않으려고 쓴다.
    pub(crate) fn flow_text(&self, cell: Option<(u32, u32, u32)>, at: usize) -> Option<String> {
        self.flow(cell)?.get(at).map(own_text)
    }

    /// `flow`의 문단 하나의 문단 모양 번호와, 새 쪽에서 시작하는가. 받은 모양이 같은 문단은 번호가 같다.
    pub(crate) fn flow_shape(&self, cell: Option<(u32, u32, u32)>, at: usize) -> Option<(u16, bool)> {
        self.flow(cell)?.get(at).map(|p| (p.para_shape_id, p.column_type == ColumnBreakType::Page))
    }

    /// 구역 0의 최상위 문단마다 (제 글, 첫 표의 칸마다 그 문단 글들). 표가 없으면 빈 목록.
    pub fn para_grids(&self) -> Vec<(String, Vec<Vec<String>>)> {
        let cells = |p: &Paragraph| {
            let table = p.controls.iter().find_map(|c| if let Control::Table(t) = c { Some(t) } else { None });
            let cells = table.map(|t| t.cells.iter().map(|c| c.paragraphs.iter().map(own_text).collect()).collect());
            cells.unwrap_or_default()
        };
        self.flow(None).unwrap_or_default().iter().map(|p| (own_text(p), cells(p))).collect()
    }
}

fn own_text(para: &Paragraph) -> String {
    let mut text = String::with_capacity(para.text.len());
    push_clean(&mut text, &para.text);
    text
}

fn row_text(para: &Paragraph) -> String {
    let mut text = own_text(para);
    fold(para, true, &mut text);
    text
}

/// 문단의 표 칸 문단 글을 `text_walk` 차례로 잇는다(칸 안 표는 재귀). `open`이면(글상자 안이 아니면) 거기 붙은 글상자의 글도.
fn fold(para: &Paragraph, open: bool, out: &mut String) {
    let mut list = |paras: &[Paragraph], open| {
        for p in paras {
            out.push(CELL_SEP);
            push_clean(out, &p.text);
            fold(p, open, out);
        }
    };
    for control in &para.controls {
        match control {
            Control::Table(table) => table.cells.iter().for_each(|c| list(&c.paragraphs, open)),
            Control::Shape(shape) if open => {
                (0..shape.textbox_shape_count()).filter_map(|i| zone::box_of(shape, i as u32)).for_each(|b| list(&b.paragraphs, false));
            }
            _ => {}
        }
    }
}

/// 구분 글자를 바꿔 넣는다.
fn push_clean(out: &mut String, text: &str) {
    out.extend(text.chars().map(|c| if c == CELL_SEP || c == SECTION_SEP { '\u{FFFD}' } else { c }));
}

#[cfg(all(test, feature = "testkit"))]
mod tests {
    use super::*;
    use crate::testkit::{box_fixture, hwp_fixture, long_table_fixture, LONG_TABLE_ROWS};

    #[test]
    fn table_cells_fold_into_their_paragraph() {
        let e = DocEngine::open(&long_table_fixture(false)).unwrap();
        let rows = e.para_texts();
        // 최상위 문단 셋뿐: 칸 문단은 따로 줄이 없다.
        assert_eq!(rows.len(), 3, "{rows:?}");
        assert_eq!((rows[0].0, rows[0].1, rows[0].2.as_str()), (0, 0, "표 앞 문단"));
        assert_eq!((rows[2].0, rows[2].1, rows[2].2.as_str()), (0, 2, "표 뒤 문단"));
        let (s, p, text) = &rows[1];
        assert_eq!((*s, *p), (0, 1));
        let cells: Vec<&str> = text.split(CELL_SEP).skip(1).collect();
        assert_eq!(cells.len(), usize::from(LONG_TABLE_ROWS) * 2);
        assert_eq!(&cells[..3], &["행1-1", "행1-2", "행2-1"]);
        let rows2 = e.para_rows();
        assert_eq!(rows2[0].own_len, 6, "표 앞 문단");
    }

    /// 본문 문단과 표 칸에 붙은 글상자의 글은 그 문단의 줄에 이어진다(그 안의 표도). 고칠 수 없는 세로쓰기 글상자는 뺀다.
    #[test]
    fn boxes_fold_into_their_paragraph() {
        let e = DocEngine::open(&box_fixture(true, false)).unwrap();
        let rows: Vec<Vec<String>> = e.para_texts().iter().map(|r| r.2.split(CELL_SEP).map(str::to_string).collect()).collect();
        assert_eq!(rows[0], ["첫째 문단", "상자 첫째", "상자 둘째", "상자 셋째"]);
        assert_eq!(rows[1], ["둘째 문단", "묶음 하나", "묶음 둘"]);
        assert_eq!(rows[2], ["셋째 문단", "표 앞", "", "왼칸", "오른칸"]);
        assert_eq!(rows[4], ["다섯째 문단"]);
        assert_eq!(rows[5].iter().filter(|t| t.contains("칸 안 상자")).count(), 1, "{:?}", rows[5]);
    }

    #[test]
    fn plain_paragraphs_are_one_row_each() {
        let e = DocEngine::open(&hwp_fixture(2)).unwrap();
        let rows = e.para_texts();
        assert_eq!(rows.len(), 20);
        assert_eq!(rows[0].2, "빛글 시험 1-1");
        assert_eq!(rows[19].2, "빛글 시험 2-10");
        assert!(rows.iter().all(|r| r.0 == 0));
    }

    #[test]
    fn separators_in_text_are_replaced() {
        let mut s = String::new();
        push_clean(&mut s, "가\u{1E}나\u{1F}다");
        assert_eq!(s, "가\u{FFFD}나\u{FFFD}다");
    }
}
