//! 공문 표기 검사(두 번째 바퀴 K1)에 문서의 글을 건네고, 찾은 곳에 문서 자리·잠김·쪽을 붙인다.
//! 규칙은 모두 `crate::check`에 있다. 본문과 표 칸만 걷는다(문단 글 → 그 문단의
//! 표 칸 문단). 찾기(`find.rs`)와 달리 머리말·각주·글상자의 글은 보지 않는다.

use rhwp::model::control::Control;
use rhwp::model::document::Document;
use rhwp::model::paragraph::Paragraph;
use rhwp::model::style::{HeadType, ParaShape};

use super::edit::{control_inside, range_text};
use super::{DocEngine, EngineError};
use crate::check::{self, Para};
use crate::preserve::Need;
use crate::protocol::{CellStep, CheckFinding, CheckResult, TextPos, CHECK_MAX_FINDINGS};

/// 걷기에서 모은 문단. `paras[i]`의 문서 자리가 `at[i]`, 문단이 `src[i]`.
struct Walk<'d> {
    shapes: &'d [ParaShape],
    paras: Vec<Para<'d>>,
    at: Vec<TextPos>,
    src: Vec<&'d Paragraph>,
    cells: u32,
}

impl<'d> Walk<'d> {
    fn new(doc: &'d Document) -> Self {
        let mut w =
            Walk { shapes: &doc.doc_info.para_shapes, paras: Vec::new(), at: Vec::new(), src: Vec::new(), cells: 0 };
        for (si, section) in doc.sections.iter().enumerate() {
            for (pi, p) in section.paragraphs.iter().enumerate() {
                w.para(si as u32, pi as u32, &mut Vec::new(), 0, p);
            }
        }
        w
    }

    fn para(&mut self, section: u32, top: u32, path: &mut Vec<CellStep>, place: u32, p: &'d Paragraph) {
        // 글머리표(`Bullet`)는 번호가 아니므로 자동 번호로 치지 않는다.
        let auto = self
            .shapes
            .get(usize::from(p.para_shape_id))
            .is_some_and(|s| matches!(s.head_type, HeadType::Number | HeadType::Outline));
        let table = p.controls.iter().any(|c| matches!(c, Control::Table(_)));
        self.paras.push(Para { text: &p.text, place, auto, table, shape: u32::from(p.para_shape_id) });
        self.at.push(TextPos { section, para: top, offset: 0, cell: path.clone() });
        self.src.push(p);
        for (ci, control) in p.controls.iter().enumerate() {
            let Control::Table(table) = control else { continue };
            for (cell_i, cell) in table.cells.iter().enumerate() {
                self.cells += 1;
                let place = self.cells;
                for (pi, cp) in cell.paragraphs.iter().enumerate() {
                    path.push(CellStep { control: ci as u32, cell: cell_i as u32, para: pi as u32 });
                    self.para(section, top, path, place, cp);
                    path.pop();
                }
            }
        }
    }
}

impl DocEngine {
    /// 지금 문서를 살핀다. 찾기와 같은 차례로 조합 칸을 비우고, 고칠 수 있으면 병합 기준을 만든다(잠김을 알려고).
    /// 결과의 `doc_id`는 비워 둔다.
    pub fn check(&mut self) -> Result<CheckResult, EngineError> {
        self.clear_composition()?;
        let base = if self.editability.editable { self.ensure_base().ok() } else { None };
        self.ensure_page_index();

        let w = Walk::new(self.core.document());
        let found = check::run(&w.paras);
        let total = u32::try_from(found.len()).unwrap_or(u32::MAX);
        let findings = found
            .into_iter()
            .take(CHECK_MAX_FINDINGS)
            .map(|f| {
                let (p, at) = (w.src[f.para], &w.at[f.para]);
                let (a, b) = (f.range.start, f.range.end);
                let start = TextPos { offset: a, ..at.clone() };
                let locked = match &base {
                    None => true,
                    Some(base) => {
                        control_inside(p, a, b) || (!self.skips_locks() && self.pos_locked(base, &start, Need::Text))
                    }
                };
                let (page, last_page) = self.page_index.hint((at.section, at.para));
                CheckFinding {
                    id: f.id,
                    rule: f.rule,
                    end: TextPos { offset: b, ..at.clone() },
                    start,
                    text: range_text(p, a, b),
                    message: f.message,
                    fix: f.fix,
                    sure: f.sure,
                    page,
                    last_page,
                    locked,
                }
            })
            .collect();
        Ok(CheckResult { doc_id: String::new(), revision: self.revision, total, findings })
    }
}

/// 재기용: 조판 없이 읽은 문서 하나를 규칙으로 살핀다. (문단 글들, 찾은 곳, 규칙에 걸린 시간)
#[cfg(feature = "testkit")]
#[doc(hidden)]
pub fn check_document_for_test(doc: &Document) -> (Vec<String>, Vec<check::Finding>, std::time::Duration) {
    let w = Walk::new(doc);
    let t = std::time::Instant::now();
    let found = check::run(&w.paras);
    let took = t.elapsed();
    (w.paras.iter().map(|p| p.text.to_string()).collect(), found, took)
}
