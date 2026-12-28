//! 문서의 글과 표에서 찾기. 표는 이름표가 윗줄에 있는지(명단, 예산표) 왼쪽에 있는지(양식) 먼저 가리고 읽는다: 가리지 않으면 명단에서 다른
//! 사람의 칸을 고른다.

use std::cell::OnceCell;
use std::collections::{BTreeSet, HashMap};

use super::ask::ATTACHED;
use super::sort::{self, Moment, Sort};
use super::{blank, key, CellAt, Place, Spot, LABEL_EXTRA};

/// 이름표로 흔히 쓰는 말. 끝이 [`TAILED`]와 같아도 이름표다(`제출 기한`, `산출 근거`).
const NAMES: [&str; 74] = [
    "휴대폰", "이메일", "메일", "생년월일", "학년", "반", "학급", "연번", "순번", "순", "직위", "직급", "직책", "담당", "담당업무", "책임자", "업무", "요일",
    "비고", "수량", "단가", "예산", "비용", "항목", "구분", "분류", "내역", "대상", "행사", "행사명", "제목", "품명", "규격", "단위", "과목", "교과",
    "단원", "주제", "준비물", "역할", "맡은일", "부서", "학교", "학교명", "기관", "기관명", "사업명", "과제명", "활동", "활동명", "점수", "결과", "상태",
    "확인", "서명", "계좌", "은행", "성별", "나이", "관계", "보호자", "신청인", "신청자", "참가자", "대표자", "작성자", "작성일", "제출일", "시작일",
    "종료일", "시작", "종료", "끝", "사유",
];
const TAILED: [&str; 21] = [
    "성명", "이름", "소속", "연락처", "전화", "전화번호", "번호", "주소", "담당자", "장소", "일시", "일자", "날짜", "기간", "기한", "시간", "시각", "인원",
    "금액", "근거", "방법",
];

/// 이름표가 놓인 쪽.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Axis {
    /// 윗줄이 이름표이고 줄마다 한 사람, 한 행사다.
    Top,
    /// 왼쪽이 이름표다.
    Side,
    Unknown,
}

struct Cell {
    at: CellAt,
    paras: Vec<usize>,
}

struct Grid {
    cells: Vec<Cell>,
    axis: Axis,
    /// 이름표 줄이 될 수 있는 첫 줄. 표 이름만 든 한 칸짜리 줄은 건너뛴다.
    top: u32,
    /// 바탕색으로 이름표를 가른 표인가.
    shaded: bool,
}

pub(super) fn rows_meet(a: &CellAt, b: &CellAt) -> bool {
    a.row < b.row + b.rows && b.row < a.row + a.rows
}

pub(super) fn cols_meet(a: &CellAt, b: &CellAt) -> bool {
    a.col < b.col + b.cols && b.col < a.col + a.cols
}

/// 이름표에서 읽은 값.
pub(super) enum Read {
    Here(Place),
    /// 값이 여럿이라 어느 것인지 모른다. 모두라고 했으면 `place`를 다 쓴다.
    Several { count: usize, place: Place },
    /// 값이 들 칸이 비었다. 빈 칸은 채울 수 없다.
    Blank,
    /// 이름표가 아니거나 맞는 값이 없다.
    Nothing,
}

pub(super) struct Map<'a> {
    pub spots: &'a [Spot<'a>],
    keys: OnceCell<Vec<String>>,
    tables: OnceCell<HashMap<u32, Grid>>,
    /// 표 안에서만 찾는다.
    pub tables_only: bool,
}

impl<'a> Map<'a> {
    pub fn new(spots: &'a [Spot<'a>]) -> Self {
        Map { spots, keys: OnceCell::new(), tables: OnceCell::new(), tables_only: false }
    }

    pub fn keys(&self) -> &[String] {
        self.keys.get_or_init(|| self.spots.iter().map(|s| key(s.text)).collect())
    }

    /// 찾을 수 있는 문단의 차례.
    pub fn open(&self) -> impl Iterator<Item = usize> + '_ {
        (0..self.spots.len()).filter(|&i| !self.tables_only || self.spots[i].cell.is_some())
    }

    /// `word`가 든 문단. 한 글자는 다른 낱말에 섞여 있기 쉬워 이름표일 때만.
    pub fn hits(&self, word: &str) -> Vec<usize> {
        let short = word.chars().count() < 2;
        let ok = |k: &String| if short { is_label(k, word) } else { k.contains(word) };
        self.open().filter(|&i| !word.is_empty() && ok(&self.keys()[i])).collect()
    }

    pub fn has(&self, i: usize, sorts: &[Sort]) -> bool {
        sorts.iter().any(|s| s.has(self.spots[i].text))
    }

    /// 같은 날짜나 시각이 적힌 문단.
    pub fn same(&self, moment: Moment) -> Vec<usize> {
        self.open().filter(|&i| moment.is_in(self.spots[i].text)).collect()
    }

    /// 글머리 번호가 `mark`인 문단(`3. 운영 대상`). `붙임2`는 붙임 줄부터 이어지는 번호에서 본다.
    pub fn numbered(&self, mark: &str) -> Vec<usize> {
        if let Some(n) = mark.strip_prefix(ATTACHED) {
            return self.open().filter_map(|i| self.attached(i, n)).collect();
        }
        let starts = |i: usize| {
            let body = self.keys()[i].trim_start_matches(['(', '제']);
            body.strip_prefix(mark).is_some_and(|rest| rest.starts_with(['.', ')', '．'])) && !sort::starts_with_day(self.spots[i].text)
        };
        self.open().filter(|&i| starts(i)).collect()
    }

    /// `i`가 붙임 줄이면 그 `n`번째. 번호 없이 하나만 적었으면 그것이 1번이다.
    fn attached(&self, i: usize, n: &str) -> Option<usize> {
        let rest = self.spots[i].text.trim_start().strip_prefix(ATTACHED).filter(|r| !r.starts_with(char::is_alphabetic))?;
        let mark = |text: &str| text.trim_start_matches([' ', '\u{3000}', ':', '：']).split_once(['.', ')']).map(|(n, _)| n.trim().to_owned());
        let number = |text: &str| mark(text).filter(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()));
        let after = || (i + 1..self.spots.len()).filter(|&k| self.spots[k].list == self.spots[i].list).map_while(|k| Some((k, number(self.spots[k].text)?)));
        let first = number(rest).or_else(|| (!blank(rest) || after().next().is_none()).then(|| "1".to_owned()));
        first.map(|n| (i, n)).into_iter().chain(after()).find(|(_, m)| m == n).map(|(k, _)| k)
    }

    fn filled(&self, i: usize) -> bool {
        !blank(self.spots[i].text)
    }

    fn is_blank(&self, c: &Cell) -> bool {
        !c.paras.iter().any(|&i| self.filled(i))
    }

    /// 이름표로 흔히 쓰는 말만 든 칸인가.
    fn is_name(&self, c: &Cell) -> bool {
        let text: String = c.paras.iter().map(|&i| self.keys()[i].as_str()).collect();
        let text = text.trim_matches(|c: char| !c.is_alphanumeric());
        let extra = text.chars().count();
        NAMES.contains(&text) || TAILED.iter().any(|n| text.ends_with(n) && extra <= n.chars().count() + LABEL_EXTRA)
    }

    fn grid(&self, table: u32) -> &Grid {
        let tables = self.tables.get_or_init(|| {
            let mut m: HashMap<u32, Vec<Cell>> = HashMap::new();
            for (i, s) in self.spots.iter().enumerate() {
                let Some(at) = s.cell else { continue };
                let cells = m.entry(at.table).or_default();
                match cells.iter_mut().rev().find(|c| c.at == at) {
                    Some(c) => c.paras.push(i),
                    None => cells.push(Cell { at, paras: vec![i] }),
                }
            }
            m.into_iter().map(|(t, cells)| (t, self.grid_of(cells))).collect()
        });
        &tables[&table]
    }

    fn grid_of(&self, cells: Vec<Cell>) -> Grid {
        let rows = cells.iter().map(|c| c.at.row + c.at.rows).max().unwrap_or(0);
        let cols = cells.iter().map(|c| c.at.col + c.at.cols).max().unwrap_or(0);
        let top = (0..rows).find(|&r| cells.iter().filter(|c| c.at.row == r).count() > 1).unwrap_or(0);
        let first: Vec<&Cell> = cells.iter().filter(|c| c.at.row == top).collect();
        let left: Vec<&Cell> = cells.iter().filter(|c| c.at.col == 0 && c.at.row >= top).collect();
        let dark = |v: &[&Cell]| v.first().is_some_and(|f| f.at.shade != 0 && v.iter().all(|c| c.at.shade == f.at.shade));
        let (dark_top, dark_left) = (dark(&first), dark(&left));
        let shaded = cells.iter().any(|c| c.at.shade != 0) && cells.iter().any(|c| c.at.shade == 0);
        // 값이나 빈 칸이 끼었으면 이름표 줄이 아니다.
        let valued = |v: &[&Cell]| v.iter().skip(1).any(|c| self.is_blank(c) || c.paras.iter().any(|&i| self.has(i, &Sort::ALL)));
        let names = |v: &[&Cell]| v.iter().filter(|c| self.is_name(c)).count();
        // 이름표와 값이 번갈아 온다(`담당자 | 김하나 | 부서 | 교무부`).
        let paired = first.len() > 3 && first.len().is_multiple_of(2) && first.iter().enumerate().all(|(i, c)| self.is_name(c) == (i % 2 == 0));
        let (across, down) = (names(&first), names(&left));
        // 둘째 줄부터 모두 숫자가 든 열이 있고 그 이름표에는 없다.
        let counted = || {
            first.iter().any(|h| {
                let under: Vec<&Cell> = cells.iter().filter(|c| c.at.row > top && cols_meet(&c.at, &h.at) && !self.is_blank(c)).collect();
                under.len() > 1 && !self.digits(h) && under.iter().all(|c| self.digits(c))
            })
        };
        let axis = if rows < top + 2 || cols < 2 {
            Axis::Unknown
        } else if shaded && dark_top && !(dark_left && down > across) {
            Axis::Top
        } else if (shaded && dark_left) || paired {
            Axis::Side
        } else if !valued(&first) && across > 1 && across > down && across * 2 > first.len() {
            Axis::Top
        } else if down > 1 && down > across {
            Axis::Side
        } else if valued(&first) {
            if valued(&left) { Axis::Unknown } else { Axis::Side }
        } else if cols % 2 == 1 || (down < 2 && counted()) {
            Axis::Top
        } else {
            Axis::Unknown
        };
        Grid { cells, axis, top, shaded }
    }

    /// `i`가 이름표일 수 있는 짧은 칸이면 그 칸.
    fn label_cell(&self, i: usize, word: &str) -> Option<(&Grid, &Cell)> {
        let at = self.spots[i].cell?;
        let short = self.keys()[i].chars().count() <= word.chars().count() + LABEL_EXTRA;
        let grid = short.then(|| self.grid(at.table))?;
        Some((grid, grid.cells.iter().find(|c| c.at == at)?))
    }

    fn is_head(&self, g: &Grid, c: &Cell) -> bool {
        let row = || g.cells.iter().filter(|o| o.at.row == c.at.row);
        g.axis != Axis::Side
            && (c.at.row <= g.top
                || (c.at.row < g.top + 3
                    && ((g.shaded && c.at.shade != 0 && row().all(|o| o.at.shade == c.at.shade)) || row().all(|o| self.is_name(o)))))
    }

    /// 왼쪽 이름표인 표에서 이름표 칸인가.
    fn is_side_label(&self, g: &Grid, c: &Cell) -> bool {
        if g.shaded {
            return c.at.shade != 0;
        }
        // 두 줄에 걸친 이름표(`여비`) 옆의 윗줄이 글뿐이고 아랫줄이 모두 숫자면 윗줄은 이름표다(`운임 | 일비` 아래 `12,000 | 20,000`).
        let digits = |o: &Cell| self.digits(o);
        let tall = g.cells.iter().any(|l| l.at.col == 0 && l.at.row == c.at.row && l.at.rows > 1);
        let mut row = g.cells.iter().filter(|o| o.at.row == c.at.row && o.at.col > 0);
        let under = |o: &Cell| g.cells.iter().find(|u| u.at.row == o.at.row + o.at.rows && u.at.col == o.at.col).is_some_and(digits);
        c.at.col == 0 || self.is_name(c) || (tall && row.all(|o| !digits(o) && under(o)))
    }

    fn digits(&self, c: &Cell) -> bool {
        c.paras.iter().any(|&i| self.spots[i].text.bytes().any(|b| b.is_ascii_digit()))
    }

    /// 갈래의 꼴이 든 곳(갈래를 모르면 글이 있는 곳)을 이름표 `i`에서 찾는다.
    pub fn read(&self, i: usize, word: &str, sorts: &[Sort]) -> Read {
        let Some((g, c)) = self.label_cell(i, word) else { return Read::Nothing };
        let keep = |o: &Cell| -> Vec<usize> {
            o.paras.iter().copied().filter(|&k| if sorts.is_empty() { self.filled(k) } else { self.has(k, sorts) }).collect()
        };
        let here = |target: Vec<usize>, label: Vec<usize>| Read::Here(Place { target, label, row: Some((c.at.table, c.at.row)) });
        let mut row: Vec<&Cell> = g.cells.iter().filter(|o| rows_meet(&o.at, &c.at) && !cols_meet(&o.at, &c.at)).collect();
        row.sort_by_key(|o| (o.at.col, o.at.row));
        // 줄의 이름이나 값 칸에서 찾은 것. 여러 줄이나 열에 있으면(`행정실`이 걸친 세 사람, 단가와 금액) 어느 것인지 모른다.
        let in_row = || {
            let found: Vec<&Cell> = row.iter().copied().filter(|o| !sorts.is_empty() && !keep(o).is_empty()).collect();
            let count = |f: fn(&Cell) -> u32| found.iter().map(|o| f(o)).collect::<BTreeSet<_>>().len();
            let target = found.iter().flat_map(|o| keep(o)).collect();
            match (here(target, vec![i]), count(|o| o.at.row).max(count(|o| o.at.col))) {
                (Read::Here(place), count) if count > 1 => Read::Several { count, place },
                (_, 0) => Read::Nothing,
                (one, _) => one,
            }
        };
        match g.axis {
            _ if self.is_head(g, c) && g.axis == Axis::Top => self.down(g, c, i, &keep, !sorts.is_empty()),
            Axis::Top => match in_row() {
                Read::Nothing if !sorts.is_empty() && row.iter().any(|o| self.is_blank(o)) => Read::Blank,
                found => found,
            },
            Axis::Side if !self.is_side_label(g, c) => in_row(),
            Axis::Side => self.across(g, c, i, &row, &keep, !sorts.is_empty()),
            Axis::Unknown => self.either(g, c, i, &row, &keep, !sorts.is_empty()),
        }
    }

    /// 윗줄 이름표의 아래 칸들.
    fn down(&self, g: &Grid, c: &Cell, i: usize, keep: &dyn Fn(&Cell) -> Vec<usize>, sorted: bool) -> Read {
        let under: Vec<&Cell> = g.cells.iter().filter(|o| o.at.row >= c.at.row + c.at.rows && cols_meet(&o.at, &c.at) && !self.is_head(g, o)).collect();
        let found: Vec<&&Cell> = under.iter().filter(|o| !keep(o).is_empty()).collect();
        let rows: BTreeSet<u32> = found.iter().map(|o| o.at.row).collect();
        let place = Place { target: found.iter().flat_map(|o| keep(o)).collect(), label: vec![i], row: rows.first().map(|r| (c.at.table, *r)) };
        match rows.len() {
            0 if sorted && !under.is_empty() && under.iter().all(|o| self.is_blank(o)) => Read::Blank,
            0 => Read::Nothing,
            1 => Read::Here(place),
            count => Read::Several { count, place },
        }
    }

    /// 왼쪽 이름표의 오른쪽 칸들. 다음 이름표가 나오기 전까지가 이 이름표의 값이다.
    fn across(&self, g: &Grid, c: &Cell, i: usize, row: &[&Cell], keep: &dyn Fn(&Cell) -> Vec<usize>, sorted: bool) -> Read {
        let (mut label, mut firsts, mut every) = (BTreeSet::from([i]), Vec::new(), Vec::new());
        // 값 칸이 있기는 한가, 그리고 모두 비었는가.
        let (mut any, mut empty) = (false, true);
        for r in c.at.row..c.at.row + c.at.rows {
            let mut right = row.iter().filter(|o| o.at.col > c.at.col && o.at.row <= r && r < o.at.row + o.at.rows).peekable();
            // 두 겹 이름표(`신청인 | 성명 | …`)의 안쪽 이름표.
            let mut inner = Vec::new();
            while let Some(o) = right.next_if(|o| self.is_side_label(g, o)) {
                inner.extend(o.paras.iter().copied().filter(|&k| self.filled(k)));
            }
            let values: Vec<&&Cell> = right.take_while(|o| !self.is_side_label(g, o)).collect();
            any |= !values.is_empty();
            empty &= values.iter().all(|o| self.is_blank(o));
            let kept: Vec<&&Cell> = values.into_iter().filter(|o| !keep(o).is_empty()).collect();
            if let Some(first) = kept.first() {
                label.extend(inner);
                firsts.push(**first);
                every.extend(kept.into_iter().copied());
            }
        }
        let place = |cells: &[&Cell]| Place {
            target: cells.iter().flat_map(|o| keep(o)).collect::<BTreeSet<_>>().into_iter().collect(),
            label: label.iter().copied().collect(),
            row: Some((c.at.table, c.at.row)),
        };
        if !any {
            // 옆이 모두 이름표다(`운임 | 일비 | 식비`): 값은 바로 아래 줄에 있다.
            let under = |o: &&Cell| o.at.row == c.at.row + c.at.rows && cols_meet(&o.at, &c.at) && !self.is_side_label(g, o) && !keep(o).is_empty();
            let found: Vec<&Cell> = g.cells.iter().filter(under).collect();
            return if found.is_empty() { Read::Nothing } else { Read::Here(place(&found)) };
        }
        if firsts.is_empty() {
            let rest: Vec<&Cell> = row.iter().copied().filter(|o| sorted && !empty && !keep(o).is_empty()).collect();
            return match (rest.is_empty(), sorted && empty) {
                (false, _) => Read::Here(place(&rest)),
                (true, true) => Read::Blank,
                (true, false) => Read::Nothing,
            };
        }
        // 윗줄에도 이름표가 있으면(`구분 | 1학년 | 2학년`) 열마다 다른 값이다.
        let cols: BTreeSet<u32> = every.iter().map(|o| o.at.col).collect();
        let topped = |o: &Cell| {
            let head = g.cells.iter().find(|h| h.at.row == g.top && cols_meet(&h.at, &o.at));
            head.is_some_and(|h| !self.is_blank(h) && !h.paras.iter().any(|&k| self.has(k, &Sort::ALL)))
        };
        if c.at.row > g.top && cols.len() > 1 && every.iter().all(|o| topped(o)) {
            return Read::Several { count: cols.len(), place: place(&every) };
        }
        Read::Here(place(&firsts))
    }

    /// 이름표가 어느 쪽인지 모르는 표: 오른쪽 칸과 아래 칸을 견준다.
    fn either(&self, g: &Grid, c: &Cell, i: usize, row: &[&Cell], keep: &dyn Fn(&Cell) -> Vec<usize>, sorted: bool) -> Read {
        let right: Vec<&Cell> = row.iter().copied().filter(|o| o.at.col == c.at.col + c.at.cols).collect();
        let below: Vec<&Cell> = g.cells.iter().filter(|o| o.at.row == c.at.row + c.at.rows && cols_meet(&o.at, &c.at)).collect();
        let kept = |v: &[&Cell]| v.iter().flat_map(|o| keep(o)).collect::<Vec<_>>();
        let (r, b) = (kept(&right), kept(&below));
        let here = |target: Vec<usize>| Read::Here(Place { target, label: vec![i], row: Some((c.at.table, c.at.row)) });
        let down = || self.down(g, c, i, keep, sorted);
        let all_blank = |v: &[&Cell]| !v.is_empty() && v.iter().all(|o| self.is_blank(o));
        if sorted {
            if !b.is_empty() {
                return match down() {
                    Read::Here(p) => here([r, p.target].concat()),
                    Read::Several { count, mut place } => {
                        place.target.extend(&r);
                        Read::Several { count: count + usize::from(!r.is_empty()), place }
                    }
                    other => other,
                };
            }
            let rest = if r.is_empty() { kept(row) } else { r };
            if !rest.is_empty() {
                return here(rest);
            }
            return if all_blank(&right) || (right.is_empty() && all_blank(&below)) { Read::Blank } else { Read::Nothing };
        }
        // 이름표와 바탕색이 같으면 그것도 이름표다.
        let same = |v: &[&Cell]| c.at.shade != 0 && v.iter().any(|o| o.at.shade == c.at.shade);
        let named = |v: &[&Cell]| !v.is_empty() && v.iter().all(|o| self.is_name(o));
        let left_label = row.iter().rev().find(|o| o.at.col + o.at.cols == c.at.col).is_some_and(|o| self.is_name(o));
        if !self.is_name(c) && left_label {
            return Read::Nothing;
        }
        if right.is_empty() {
            return if c.at.row == g.top && self.is_name(c) { down() } else { Read::Nothing };
        }
        if r.is_empty() {
            return Read::Nothing;
        }
        if b.is_empty() || (same(&below) && !same(&right)) || named(&below) && !named(&right) {
            here(r)
        } else if (same(&right) && !same(&below)) || (c.at.row == g.top && named(&right) && !named(&below)) {
            down()
        } else if c.at.row == g.top {
            // 첫 줄의 이름표는 옆이 값인지 아래가 값인지 알 수 없다.
            here([r, b].concat())
        } else {
            here(r)
        }
    }

    /// 앞말과 이름표가 함께 가리키는 칸(`김하나 연락처`): 앞말이 든 줄과 이름표의 열이 만나는 곳, 또는 앞말에 딸린 이름표의 값.
    /// 앞말이 이름표와 같은 표에 없으면 `None`.
    pub fn cross(&self, word: &str, (before, day): (&[String], Option<Moment>)) -> Option<Read> {
        let labels: Vec<(usize, &Grid, &Cell)> =
            self.hits(word).into_iter().filter_map(|i| self.label_cell(i, word).map(|(g, c)| (i, g, c))).collect();
        let tables: BTreeSet<u32> = labels.iter().map(|(_, _, c)| c.at.table).collect();
        let mut found: Vec<Read> = Vec::new();
        for t in tables {
            // `연락처`와 `비상 연락처`가 다 있으면 똑같은 것만 본다.
            let mine = |same: bool| labels.iter().filter(|(i, _, c)| c.at.table == t && (!same || self.keys()[*i] == word)).collect::<Vec<_>>();
            let labels = Some(mine(true)).filter(|v| !v.is_empty()).unwrap_or_else(|| mine(false));
            found.extend(self.cross_in(self.grid(t), &labels, word, before, day));
        }
        self.join(found)
    }

    fn cross_in(&self, g: &Grid, labels: &[&(usize, &Grid, &Cell)], word: &str, before: &[String], day: Option<Moment>) -> Option<Read> {
        let holds = |c: &Cell, w: &str, exact: bool| {
            c.paras.iter().any(|&i| {
                let k = self.keys()[i].as_str();
                if exact { k == w || ["번", "호", "요일"].iter().any(|e| w.strip_suffix(e).is_some_and(|n| k == n)) } else { w.chars().count() > 1 && k.contains(w) }
            })
        };
        let mine = |c: &Cell| labels.iter().any(|(_, _, l)| l.at == c.at);
        let mut owners: Vec<Vec<&Cell>> = Vec::new();
        for w in before {
            let of = |w: &str, exact| g.cells.iter().filter(|c| !mine(c) && holds(c, w, exact)).collect::<Vec<_>>();
            // 똑같은 칸이 있으면 그것만(`1학년`은 `11학년`이 아니다).
            let cells = Some(of(w, true)).filter(|v| !v.is_empty()).unwrap_or_else(|| of(w, false));
            if !cells.is_empty() {
                owners.push(cells);
            } else if w.chars().any(|c| c.is_ascii_digit()) {
                return None;
            }
        }
        if let Some(day) = day {
            let at = |c: &&Cell| !mine(c) && c.paras.iter().any(|&i| day.is_in(self.spots[i].text));
            owners.push(Some(g.cells.iter().filter(at).collect::<Vec<_>>()).filter(|v| !v.is_empty())?);
        }
        if g.axis == Axis::Top {
            let heads = |ms: &Vec<&Cell>| ms.iter().all(|m| self.is_head(g, m));
            if labels.iter().all(|(_, _, c)| !self.is_head(g, c)) {
                // 줄마다 한 사람인 표에서 줄의 이름은 이름표가 아니다(`소속 김하나를`). 시간표는 두 쪽이 다 이름표다(`화요일 2교시`).
                let names = |ms: &Vec<&Cell>| heads(ms) && ms.iter().any(|m| self.is_name(m));
                if owners.iter().any(names) {
                    return None;
                }
            } else {
                // 윗줄의 이름표는 어느 줄인지 말해 주지 않는다(`2번 행사 장소`의 행사).
                owners.retain(|ms| !heads(ms));
            }
        }
        if owners.is_empty() {
            return None;
        }
        let text = |cells: &[&Cell]| cells.iter().flat_map(|c| c.paras.iter().copied().filter(|&i| self.filled(i))).collect::<Vec<_>>();
        let mut out: Vec<Read> = Vec::new();
        // 이름표가 앞말에 딸렸다(두 겹 이름표, 앞말 바로 아래 줄, 앞말과 같은 줄의 값).
        let leads = |m: &Cell, c: &Cell| {
            if rows_meet(&m.at, &c.at) {
                return m.at.col < c.at.col;
            }
            let nearest = || labels.iter().filter(|(_, _, l)| cols_meet(&l.at, &m.at) && l.at.row > m.at.row).map(|(_, _, l)| l.at.row).min();
            cols_meet(&m.at, &c.at) && m.at.row < c.at.row && nearest() == Some(c.at.row)
        };
        for (i, _, c) in labels {
            let by: Vec<Vec<&Cell>> = owners.iter().map(|ms| ms.iter().copied().filter(|m| leads(m, c)).collect()).collect();
            if by.iter().any(Vec::is_empty) {
                continue;
            }
            let extra: Vec<usize> = by.iter().flat_map(|ms| text(ms)).collect();
            let add = |mut p: Place| {
                p.label.extend(&extra);
                p
            };
            out.push(match self.read(*i, word, &[]) {
                Read::Here(p) => Read::Here(add(p)),
                Read::Several { count, place } => Read::Several { count, place: add(place) },
                Read::Blank => Read::Blank,
                Read::Nothing if self.is_label_here(g, c) => Read::Blank,
                Read::Nothing => Read::Here(Place { target: vec![*i], label: extra, row: Some((c.at.table, c.at.row)) }),
            });
        }
        if !out.is_empty() {
            return self.join(out);
        }
        for (i, _, c) in labels {
            let across = if g.axis == Axis::Side { c.at.row > g.top } else { !self.is_head(g, c) };
            // 앞말마다 걸치는 줄(또는 열)을 모아 겹치는 것만 남긴다.
            let line = |m: &Cell| if across { m.at.col..m.at.col + m.at.cols } else { m.at.row..m.at.row + m.at.rows };
            let fits = |m: &&Cell| {
                if across { m.at.row < c.at.row && m.at.col > c.at.col } else { m.at.row > c.at.row && !cols_meet(&m.at, &c.at) }
            };
            let sets: Vec<BTreeSet<u32>> = owners.iter().map(|ms| ms.iter().copied().filter(fits).flat_map(line).collect()).collect();
            let lines = sets.into_iter().reduce(|a, b| a.intersection(&b).copied().collect()).unwrap_or_default();
            let on = |o: &Cell| line(o).any(|n| lines.contains(&n));
            let values: Vec<&Cell> = g
                .cells
                .iter()
                .filter(|o| on(o) && if across { rows_meet(&o.at, &c.at) && o.at.col > c.at.col } else { cols_meet(&o.at, &c.at) && o.at.row > c.at.row })
                .filter(|o| g.axis != Axis::Side || !self.is_side_label(g, o))
                .collect();
            if values.is_empty() {
                continue;
            }
            // 같은 이름이 둘이면 한쪽이 비었어도 누구인지 모른다.
            let count = values.iter().map(|o| if across { o.at.col } else { o.at.row }).collect::<BTreeSet<_>>().len();
            let full: Vec<&Cell> = values.into_iter().filter(|o| !self.is_blank(o)).collect();
            let names: Vec<&Cell> = owners.iter().flatten().copied().filter(|m| fits(m) && on(m)).collect();
            let label = [vec![*i], text(&names)].concat();
            let place = Place { target: text(&full), label, row: full.first().map(|o| (o.at.table, o.at.row)) };
            out.push(match count {
                _ if full.is_empty() => Read::Blank,
                1 => Read::Here(place),
                count => Read::Several { count, place },
            });
        }
        self.join(out)
    }

    /// 여러 사람(행사, 비목)의 표에서 한 사람 것만 있는 값인가. 앞말이 그 표에 없으면 그 사람의 것이라 할 수 없다.
    pub fn one_of_many(&self, place: &Place) -> bool {
        let Some(g) = place.row.map(|(t, _)| self.grid(t)).filter(|g| g.axis == Axis::Top) else { return false };
        let head = place.label.iter().any(|i| self.spots[*i].cell.is_some_and(|at| g.cells.iter().any(|c| c.at == at && self.is_head(g, c))));
        let rows: BTreeSet<u32> = g.cells.iter().filter(|c| !self.is_head(g, c) && !self.is_blank(c)).map(|c| c.at.row).collect();
        head && rows.len() > 1
    }

    fn is_label_here(&self, g: &Grid, c: &Cell) -> bool {
        g.axis == Axis::Side && self.is_side_label(g, c)
    }

    /// 이름표 여럿이 저마다 값을 냈으면 어느 것인지 모른다. 다른 표의 같은 이름은 다른 사람일 수 있다.
    fn join(&self, mut reads: Vec<Read>) -> Option<Read> {
        if reads.len() < 2 {
            return reads.pop();
        }
        let mut all = Place { target: Vec::new(), label: Vec::new(), row: None };
        let (mut count, mut blank) = (0, 0);
        for r in reads {
            let (n, p) = match r {
                Read::Here(p) => (1, p),
                Read::Several { count, place } => (count, place),
                Read::Blank => {
                    blank += 1;
                    continue;
                }
                Read::Nothing => continue,
            };
            count += n;
            all.target.extend(p.target);
            all.label.extend(p.label);
            all.row = p.row;
        }
        Some(match count {
            0 if blank > 0 => Read::Blank,
            0 => Read::Nothing,
            1 if blank == 0 => Read::Here(all),
            count => Read::Several { count: count + blank, place: all },
        })
    }

    /// `i` 곁에서 갈래의 꼴이 든 곳: 같은 문단 → 표의 값 칸 → 바로 다음 문단.
    pub fn near(&self, i: usize, word: &str, sorts: &[Sort]) -> Read {
        if self.has(i, sorts) {
            return Read::Here(Place::one(i));
        }
        match self.read(i, word, sorts) {
            Read::Nothing => {}
            found => return found,
        }
        // 제목 줄 바로 다음 문단. 그 문단에도 같은 말이 있으면 그것은 제 몫으로 찾는다.
        let short = self.keys()[i].chars().count() <= word.chars().count() + LABEL_EXTRA;
        let next = (i + 1..self.spots.len()).find(|&k| self.spots[k].list == self.spots[i].list).filter(|_| short);
        match next.filter(|&n| self.has(n, sorts) && !self.keys()[n].contains(word)) {
            Some(next) => Read::Here(Place { target: vec![i, next], label: Vec::new(), row: None }),
            None => Read::Nothing,
        }
    }
}

/// `text`(견줄 글)가 `word`의 이름표인가: 그 말뿐이거나(`3. 날짜`), 그 말 뒤에 쌍점이 온다(`날짜: …`).
pub(super) fn is_label(text: &str, word: &str) -> bool {
    heads(text, word).any(|rest| rest.is_empty() || rest.starts_with([':', '：']))
}

/// `text`가 `word`로 시작하면(글머리 번호는 건너뛴다) 그 뒤의 글.
pub(super) fn heads<'t>(text: &'t str, word: &'t str) -> impl Iterator<Item = &'t str> {
    let trim = |b: &'t str| b.trim_start_matches(|c: char| !c.is_alphanumeric());
    let body = trim(text);
    let numbered = body.find(['.', ')']).filter(|&i| body[..i].chars().count() <= 2).map_or("", |i| trim(&body[i + 1..]));
    [body, numbered].into_iter().filter_map(move |b| b.strip_prefix(word))
}
