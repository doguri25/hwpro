//! 찾기(M3b T3, 계획서 "찾기·바꾸기 모형"). 본문·표 칸·글상자 문단을 문서 순서로 걷고
//! 문단 하나 안에서 대소문자를 가리지 않는 부분 문자열을 찾는다. 찾은 자리(`start`·`end`)는 그대로
//! `ReplaceRange`에 넣을 수 있는 `TextPos`다(칸은 바깥부터의 `cell` 경로, 깊이 제한 없음).
//!
//! - 접기(`fold`): 소문자가 글자 하나면 그것, 아니면 그대로. 길이가 변하지 않아 접은 열 번호 = 스칼라 번호.
//! - 글자 묶음(확장 묶음)을 가르는 자리는 버린다(세지도 않는다). 버리면 그 시작 다음 글자부터 다시 찾는다.
//! - 2,000곳(`FIND_MAX_MATCHES`)까지만 자리를 만들고 그 뒤로는 수만 센다.
//! - 쪽 길잡이: 쪽마다 첫 최상위 문단 표(`PageIndex`)를 수정 번호마다 한 번 만들어 이분 탐색한다.
//!   길잡이일 뿐이고 참 네모는 `find_rects`(범위마다 `select`)가 준다.

use rhwp::model::control::Control;
use rhwp::model::paragraph::Paragraph;
use rhwp::DocumentCore;
use unicode_segmentation::UnicodeSegmentation;

use super::edit::{control_inside, range_text};
use super::{zone, DocEngine, EngineError};
use crate::preserve::Need;
use crate::protocol::{CellStep, ErrorCode, FindMatch, FindRange, FindRects, FindResult, TextPos, FIND_MAX_MATCHES};
use crate::redraw;

/// 대소문자 접기. 소문자가 글자 하나면 그것, 아니면 `c` 그대로(접은 열의 번호가 원래 스칼라 번호와 같다).
pub(crate) fn fold(c: char) -> char {
    let mut low = c.to_lowercase();
    match (low.next(), low.next()) {
        (Some(l), None) => l,
        _ => c,
    }
}

/// 접은 찾을 말이 `text`에 나오는 겹치지 않는 [시작, 끝) 스칼라 범위. 글자 묶음을 가르는 것은 뺀다.
/// 뺀 곳은 그 시작 다음 글자부터 다시 찾고, 받은 곳은 끝부터 다시 찾는다.
pub(crate) fn matches_in(text: &str, folded_query: &[char]) -> Vec<(u32, u32)> {
    let q = folded_query.len();
    let mut out = Vec::new();
    if q == 0 {
        return out;
    }
    let hay: Vec<char> = text.chars().map(fold).collect();
    if hay.len() < q {
        return out;
    }
    // 글자 묶음 경계(스칼라 번호). 맞은 것이 처음 나올 때 한 번만 모은다.
    let mut bounds: Option<Vec<bool>> = None;
    let mut i = 0;
    while i + q <= hay.len() {
        if hay[i..i + q] != *folded_query {
            i += 1;
            continue;
        }
        let b = bounds.get_or_insert_with(|| grapheme_bounds(text, hay.len()));
        if b[i] && b[i + q] {
            out.push((i as u32, (i + q) as u32));
            i += q;
        } else {
            i += 1;
        }
    }
    out
}

/// `b[k]` = 스칼라 번호 k가 확장 글자 묶음 경계인가(0과 끝 포함).
fn grapheme_bounds(text: &str, len: usize) -> Vec<bool> {
    let mut b = vec![false; len + 1];
    let mut k = 0;
    b[0] = true;
    for g in text.graphemes(true) {
        k += g.chars().count();
        b[k] = true;
    }
    b
}

/// 쪽마다 첫 최상위 문단(구역, 문단). 못 만들었으면 `None`.
type PageStarts = Option<Vec<(u32, u32)>>;

/// 쪽 길잡이 표. 만든 때의 수정 번호와 그때의 `PageStarts`.
#[derive(Debug, Default)]
pub(crate) struct PageIndex {
    built: Option<(u64, PageStarts)>,
}

/// 걷기에서 모은 찾은 곳(잠김·쪽은 뒤에 채운다).
struct Found {
    start: TextPos,
    end: TextPos,
    text: String,
    over_control: bool,
}

/// 걷기 상태: 찾을 말, 모은 곳(상한까지), 전체 수.
struct Walk<'q> {
    query: &'q [char],
    found: Vec<Found>,
    total: u64,
}

impl Walk<'_> {
    /// 문단 글 → 그 문단의 표 칸 문단(재귀)과, 본문 문단이면 거기 붙은 글상자의 문단. 커서가 설 수 있는 글상자만 본다
    /// (`zone::box_of`). 표 칸만 보면 `text_walk`(preserve/verify.rs)와 같은 순서다.
    fn para(&mut self, section: u32, top: u32, path: &mut Vec<CellStep>, p: &Paragraph) {
        for (a, b) in matches_in(&p.text, self.query) {
            self.total += 1;
            if self.found.len() < FIND_MAX_MATCHES {
                let at = |offset| TextPos { section, para: top, offset, cell: path.clone() };
                self.found.push(Found {
                    start: at(a),
                    end: at(b),
                    text: range_text(p, a, b),
                    over_control: control_inside(p, a, b),
                });
            }
        }
        for (ci, control) in p.controls.iter().enumerate() {
            match control {
                Control::Table(table) => {
                    for (cell_i, cell) in table.cells.iter().enumerate() {
                        self.list(section, top, path, (ci, cell_i), &cell.paragraphs);
                    }
                }
                Control::Shape(shape) if path.is_empty() => {
                    for i in 0..shape.textbox_shape_count() {
                        let Some(b) = zone::box_of(shape, i as u32) else { continue };
                        self.list(section, top, path, (ci, i), &b.paragraphs);
                    }
                }
                _ => {}
            }
        }
    }

    /// 칸이나 글상자 하나의 문단들.
    fn list(&mut self, section: u32, top: u32, path: &mut Vec<CellStep>, (control, cell): (usize, usize), paras: &[Paragraph]) {
        for (pi, p) in paras.iter().enumerate() {
            path.push(CellStep { control: control as u32, cell: cell as u32, para: pi as u32 });
            self.para(section, top, path, p);
            path.pop();
        }
    }
}

/// 쪽마다 첫 최상위 문단. 한 쪽이라도 못 읽으면 `None`.
fn page_starts(core: &DocumentCore, page_count: u32) -> PageStarts {
    let mut starts = Vec::with_capacity(page_count as usize);
    for i in 0..page_count {
        let json = core.get_position_of_page_native(i as usize).ok()?;
        let v: serde_json::Value = serde_json::from_str(&json).ok()?;
        let sec = u32::try_from(v.get("sec")?.as_u64()?).ok()?;
        let para = u32::try_from(v.get("para")?.as_u64()?).ok()?;
        starts.push((sec, para));
    }
    Some(starts)
}

/// 최상위 문단 `key`의 (첫 쪽 길잡이, 끝 쪽 길잡이). `lastPage` = `starts[i] <= key`인 가장 큰 i,
/// `page` = `starts[i] < key`인 가장 큰 i(없으면 `starts[i] == key`인 가장 작은 i).
fn page_hint(starts: &[(u32, u32)], key: (u32, u32)) -> (Option<u32>, Option<u32>) {
    let le = starts.partition_point(|s| *s <= key);
    if le == 0 {
        return (None, None);
    }
    let lt = starts.partition_point(|s| *s < key);
    let page = if lt > 0 { lt - 1 } else { 0 };
    (Some(page as u32), Some((le - 1) as u32))
}

impl PageIndex {
    /// 최상위 문단 `key`의 (첫 쪽 길잡이, 끝 쪽 길잡이). 표를 못 만들었으면 둘 다 없다.
    pub(super) fn hint(&self, key: (u32, u32)) -> (Option<u32>, Option<u32>) {
        let starts = self.built.as_ref().and_then(|(_, s)| s.as_deref());
        starts.map_or((None, None), |s| page_hint(s, key))
    }
}

impl DocEngine {
    /// 찾기. 순서: (빈 말·줄바꿈이 든 말은 곧바로 0곳) → 조합 칸 비우기 → (고칠 수 있으면) 기준 확보
    /// (`ensure_base`, 못 만들면 보기만으로 바뀌고 계속) → 쪽 길잡이 표(수정 번호가 같으면 다시 씀) → 걷기.
    /// 찾을 말 길이(`FIND_QUERY_MAX_CHARS`)는 명령 층이 본다. 결과의 `doc_id`는 비워 둔다.
    pub fn find(&mut self, query: &str) -> Result<FindResult, EngineError> {
        if query.is_empty() || query.contains(['\n', '\r']) {
            return Ok(FindResult {
                doc_id: String::new(),
                revision: self.revision,
                total: 0,
                truncated: false,
                matches: Vec::new(),
            });
        }
        self.clear_composition()?;
        let base = if self.editability.editable {
            // 실패하면 `ensure_base`가 이 문서를 보기만으로 바꿨다. 찾기는 계속한다(모두 잠김).
            self.ensure_base().ok()
        } else {
            None
        };
        self.ensure_page_index();

        let folded: Vec<char> = query.chars().map(fold).collect();
        let mut w = Walk { query: &folded, found: Vec::new(), total: 0 };
        for (si, section) in self.core.document().sections.iter().enumerate() {
            for (pi, p) in section.paragraphs.iter().enumerate() {
                w.para(si as u32, pi as u32, &mut Vec::new(), p);
            }
        }
        let Walk { found, total, .. } = w;

        let matches = found
            .into_iter()
            .map(|f| {
                let locked = match &base {
                    None => true,
                    Some(b) => f.over_control || (!self.skips_locks() && self.pos_locked(b, &f.start, Need::Text)),
                };
                let (page, last_page) = self.page_index.hint((f.start.section, f.start.para));
                FindMatch { start: f.start, end: f.end, text: f.text, page, last_page, locked }
            })
            .collect();
        Ok(FindResult {
            doc_id: String::new(),
            revision: self.revision,
            total: u32::try_from(total).unwrap_or(u32::MAX),
            truncated: total > FIND_MAX_MATCHES as u64,
            matches,
        })
    }

    /// 찾은 곳 네모. 범위마다 `select`. 맞지 않는 범위(`BAD_POSITION`)는 `[]`, 다른 오류는 그대로 올린다.
    /// 범위 수(`FIND_RECTS_MAX`)는 명령 층이 본다. 결과의 `doc_id`는 비워 둔다.
    pub fn find_rects(&mut self, ranges: &[FindRange]) -> Result<FindRects, EngineError> {
        let mut rects = Vec::with_capacity(ranges.len());
        redraw::settle(&mut self.core);
        for r in ranges {
            match self.selection_of(&r.start, &r.end) {
                Ok(sel) => rects.push(sel.rects),
                Err(e) if e.code == ErrorCode::BadPosition => rects.push(Vec::new()),
                Err(e) => return Err(e),
            }
        }
        Ok(FindRects { doc_id: String::new(), revision: self.revision, rects })
    }

    /// 쪽 길잡이 표가 지금 수정 번호의 것이 아니면 다시 만든다.
    pub(super) fn ensure_page_index(&mut self) {
        if matches!(&self.page_index.built, Some((rev, _)) if *rev == self.revision) {
            return;
        }
        let starts = page_starts(&self.core, self.page_count());
        self.page_index.built = Some((self.revision, starts));
    }

    #[cfg(feature = "testkit")]
    pub(super) fn skips_locks(&self) -> bool {
        self.skip_locks
    }

    #[cfg(not(feature = "testkit"))]
    pub(super) fn skips_locks(&self) -> bool {
        false
    }

    /// 시험용: 쪽 길잡이 표를 새로 만들어 돌려준다(만드는 시간 재기). 만들지 못하면 빈 열.
    #[cfg(feature = "testkit")]
    #[doc(hidden)]
    pub fn page_starts_for_test(&mut self) -> Vec<(u32, u32)> {
        self.page_index.built = None;
        self.ensure_page_index();
        self.page_index.built.as_ref().and_then(|(_, s)| s.clone()).unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn q(s: &str) -> Vec<char> {
        s.chars().map(fold).collect()
    }

    #[test]
    fn fold_keeps_length() {
        assert_eq!(fold('A'), 'a');
        assert_eq!(fold('İ'), 'İ');
        assert_eq!(fold('가'), '가');
    }

    #[test]
    fn matches_skip_split_graphemes_and_resume_next_char() {
        assert_eq!(matches_in("e\u{301}e", &q("e")), vec![(2, 3)]);
        assert_eq!(matches_in("aaaa", &q("aa")), vec![(0, 2), (2, 4)]);
        assert_eq!(matches_in("ABab", &q("ab")), vec![(0, 2), (2, 4)]);
        assert!(matches_in("", &q("a")).is_empty());
    }

    #[test]
    fn page_hint_rules() {
        let s = [(0, 0), (0, 9), (0, 10), (1, 0)];
        assert_eq!(page_hint(&s, (0, 0)), (Some(0), Some(0)));
        assert_eq!(page_hint(&s, (0, 5)), (Some(0), Some(0)));
        assert_eq!(page_hint(&s, (0, 9)), (Some(0), Some(1)));
        assert_eq!(page_hint(&s, (0, 12)), (Some(2), Some(2)));
        assert_eq!(page_hint(&s, (1, 0)), (Some(2), Some(3)));
        assert_eq!(page_hint(&[(0, 3)], (0, 1)), (None, None));
    }
}
