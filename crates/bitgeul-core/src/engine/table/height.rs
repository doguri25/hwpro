//! 줄 높이: 정한 값으로(`TableRowHeight`), 고른 줄을 같게(`TableEqualize`).
//! 고른 줄의 칸에 같은 높이를 적고, 그 줄에 걸친 합친 칸은 달라진 만큼 늘리거나 줄인다. 고르지 않은 줄은 그려지던 높이 그대로다.
//!
//! 칸에 적은 높이는 '적어도 이만큼'이다. 글이 더 높으면 줄은 글에 맞춰 자란다. 그래서 두 가지를 그려 보고 맞춘다.
//! - 표에 적힌 높이(`common.height`)가 줄의 합보다 크면 rhwp가 줄을 늘여 채운다. 고친 뒤에는 그려진 줄의 합을 적는다.
//! - 고치기 전에 그렇게 늘어나 있던 줄은 여분이 없어지면 줄어든다. 그런 줄은 칸에 그 높이를 적어 붙든다.

use std::collections::BTreeMap;

use rhwp::model::table::Table;
use rhwp::DocumentCore;

use super::grid::Grid;
use super::paint::unchanged;
use super::{bad_args, model, model_mut, resolve, rhwp_refused, run, TableAt};
use crate::engine::edit::{remeasure, Applied};
use crate::engine::error::EngineError;
use crate::engine::host_row::Watch;
use crate::engine::journal::EditJournal;
use crate::engine::table_query::drawn_cells;
use crate::protocol::{CellRange, CellSel, EditCmd, TableRef, TextPos, HU_PER_PX, ROW_HEIGHT_HU};

/// 이만큼(HU, 0.5px 남짓)보다 가까운 두 높이는 같다. 그려진 높이는 0.1px로 반올림돼 온다.
const SAME_HU: i64 = 40;
/// 두 줄이 고르다고 볼 차이(1px).
const EVEN_HU: i64 = 75;

/// 칸의 끝이 닿는 금으로 나눈 줄 덩이. 거의 모두 한 줄이고, 통째로 합쳐져 어느 칸도 시작하지 않는 줄만 앞줄과 한 덩이다.
struct Bands {
    /// 덩이마다 첫 줄, 그리고 맨 끝에 줄 수.
    starts: Vec<u16>,
    /// 덩이마다 그려진 높이(HU).
    heights: Vec<i64>,
    /// 칸 사이 간격(HU).
    gap: i64,
}

impl Bands {
    fn rows(&self, band: usize) -> std::ops::Range<u16> {
        self.starts[band]..self.starts[band + 1]
    }

    /// 덩이마다 `top..=bottom`에 든 줄 수.
    fn chosen(&self, top: u16, bottom: u16) -> Vec<i64> {
        (0..self.heights.len()).map(|b| self.rows(b).filter(|r| (top..=bottom).contains(r)).count() as i64).collect()
    }

    /// 줄 `top`부터 `end` 앞까지를 덮는 칸의 높이. 덩이 높이는 `heights`의 것이다.
    fn span(&self, heights: &[i64], top: u16, end: u16) -> i64 {
        let inside = (0..heights.len()).filter(|b| top <= self.starts[*b] && self.starts[*b] < end);
        let (n, sum) = inside.fold((0, 0), |(n, sum), b| (n + 1, sum + heights[b]));
        sum + self.gap * (n - 1).max(0)
    }
}

/// 지금 그려진 줄 높이. 칸의 높이를 위에서부터 이어 금의 자리를 얻으므로 합친 칸만 지나가는 줄도 잰다.
fn bands(core: &mut DocumentCore, at: &TableAt, table: &TableRef) -> Result<Bands, EngineError> {
    let drawn = drawn_cells(core, table);
    let tbl = model(core, table)?;
    let gap = i64::from(tbl.cell_spacing);
    let mut cells: Vec<_> = at.grid.cells.iter().map(|g| (g.row.saturating_add(g.row_span), g)).collect();
    // 같은 금에서 끝나는 칸은 짧은 것으로 잰다(반올림이 덜 쌓인다).
    cells.sort_by_key(|(end, g)| (*end, std::cmp::Reverse(g.row)));
    let mut lines = BTreeMap::from([(0, 0)]);
    for (end, g) in cells {
        let (Some(y), Some(px)) = (lines.get(&g.row), drawn.get(&(g.row, g.col))) else { continue };
        let stored = tbl.cells.get(g.idx).map_or(0, |c| c.height);
        let exact = (stored as f32 / HU_PER_PX as f32 - px).abs() <= 0.06;
        let height = if exact { i64::from(stored) } else { (f64::from(*px) * f64::from(HU_PER_PX)).round() as i64 };
        let y = y + height + gap;
        lines.entry(end).or_insert(y);
    }
    if lines.len() < 2 || lines.last_key_value().is_none_or(|(end, _)| *end != at.grid.rows) {
        return Err(bad_args("높이를 잴 수 없는 표"));
    }
    let ys: Vec<i64> = lines.values().copied().collect();
    Ok(Bands { starts: lines.into_keys().collect(), heights: ys.windows(2).map(|y| y[1] - y[0] - gap).collect(), gap })
}

/// 쪽 배정은 묶음이 끝나야 새로 난다. 묶음 안에서 재는 동안만 묶음을 닫는다. 칸 안의 표는 닫을 때마다 바깥 표가 놓인 줄도 맞춘다.
/// 본문의 표는 높이를 다 정한 뒤 묶음 끝에서 한 번 맞춘다(그 사이에 rhwp가 표 높이를 고쳐 적으면 어림한 값이 흐트러진다).
fn measured(core: &mut DocumentCore, watch: &mut Watch, at: &TableAt, table: &TableRef) -> Result<Bands, EngineError> {
    if at.in_body() {
        return measured_in_body(core, at, table);
    }
    watch.lose();
    watch.end(core)?;
    let now = bands(core, at, table);
    core.begin_batch_native().map_err(rhwp_refused("줄 높이 재기"))?;
    now
}

fn measured_in_body(core: &mut DocumentCore, at: &TableAt, table: &TableRef) -> Result<Bands, EngineError> {
    core.end_batch_native().map_err(rhwp_refused("줄 높이 재기"))?;
    let now = bands(core, at, table);
    core.begin_batch_native().map_err(rhwp_refused("줄 높이 재기"))?;
    now
}

/// 칸을 나눈 뒤: 표의 높이를 정한다. 묶음 안에서 부른다. rhwp는 칸에 적힌 높이의 합을 적는데, 글 때문에 자란 표는 그보다 높다. `was`는
/// 나누기 전의 (줄 수, 표의 높이)다.
/// - 줄이 늘지 않았으면 나누기 전의 높이 그대로다(rhwp의 열 넣기와 같다). 글이 접혀 자란 몫은 묶음 끝에서 rhwp가 더한다.
/// - 글자처럼 놓인 표에 줄이 늘었으면 그려진 줄의 합이다.
pub(super) fn after_split(core: &mut DocumentCore, table: &TableRef, was: (u16, u32)) -> Result<(), EngineError> {
    let (rows, high) = (was.0, i64::from(was.1));
    let at = resolve(core, table)?;
    let tbl = model_mut(core, table)?;
    if tbl.row_count == rows {
        set_total(tbl, high);
    } else if tbl.common.treat_as_char && at.in_body() {
        let least = i64::from(tbl.common.height).max(high);
        // 여러 쪽에 걸친 표처럼 잴 수 없으면 줄이지만 않는다.
        let total = measured_in_body(core, &at, table).map_or(least, |now| now.heights.iter().sum::<i64>() + now.gap * (now.heights.len() as i64 + 1));
        set_total(model_mut(core, table)?, total);
    }
    Ok(())
}

/// 칸 안에 새로 놓은 표에 그려진 높이를 적는다. 묶음 안에서 부른다. rhwp는 글이 넘친 표의 높이를 저장할 때 이렇게 키워 적는다(`grown_table_heights`).
/// 칸에 적힌 높이의 합으로 두면 다시 연 표가 화면과 다른 자리에 놓인다. 여러 쪽에 걸친 표처럼 잴 수 없으면 그대로 둔다.
pub(super) fn grow(core: &mut DocumentCore, watch: &mut Watch, table: &TableRef) -> Result<(), EngineError> {
    let at = resolve(core, table)?;
    let Ok(now) = measured(core, watch, &at, table) else { return Ok(()) };
    let total = now.heights.iter().sum::<i64>() + now.gap * (now.heights.len() as i64 + 1);
    let tbl = model_mut(core, table)?;
    if total > i64::from(tbl.common.height) {
        set_total(tbl, total);
        // 표가 놓인 줄의 높이는 표를 만들 때의 것이다.
        remeasure(core, &TextPos { section: table.section, para: table.para, cell: table.cell.clone(), offset: 0 });
        core.refresh_section_native(at.section as usize).map_err(rhwp_refused("붙인 표의 높이"))?;
    }
    Ok(())
}

/// 고치기 전의 표: 그려진 줄 높이와 칸에 적힌 높이.
struct Before<'a> {
    grid: &'a Grid,
    rows: Bands,
    cells: Vec<i64>,
}

impl Before<'_> {
    /// 칸에 적을 높이(모형 칸 순번, HU). `ask`는 높이를 정할 덩이와 그 값, `real`은 고친 뒤 그려질 줄 높이다. 다른 칸은 그대로 둔다.
    fn cells(&self, ask: &[Option<i64>], real: &[i64]) -> Vec<(usize, i64)> {
        let rows = &self.rows;
        let own = |b: usize| rows.rows(b).len() == 1 && self.grid.cells.iter().any(|g| g.row_span == 1 && g.row == rows.starts[b]);
        let mut out = Vec::new();
        for g in &self.grid.cells {
            let end = g.row.saturating_add(g.row_span);
            let inside: Vec<usize> = (0..ask.len()).filter(|b| g.row <= rows.starts[*b] && rows.starts[*b] < end).collect();
            let (Some(&last), Some(&old)) = (inside.last(), self.cells.get(g.idx)) else { continue };
            // 합친 칸만 지나가는 덩이의 높이는 그 덩이에서 끝나는 합친 칸이 정한다.
            let new = match ask[last].filter(|_| g.row_span == 1 || !own(last)) {
                Some(h) => rows.span(real, g.row, end) - real[last] + h,
                None if inside.iter().any(|b| ask[*b].is_some()) => {
                    // 그 밖의 합친 칸은 줄을 밀지 않게 한다. 적힌 높이가 그려진 합보다 작았으면 그만큼은 계속 작게 둔다.
                    rows.span(real, g.row, end) - (rows.span(&rows.heights, g.row, end) - old).max(0)
                }
                None => continue,
            };
            out.push((g.idx, new));
        }
        out
    }
}

fn cell_heights(table: &Table) -> Vec<i64> {
    // rhwp는 적힌 값을 부호 있는 수로 읽어 더한다.
    table.cells.iter().map(|c| i64::from(c.height as i32)).collect()
}

/// 표에 적힌 높이. hwp는 개체 머리의 바이트에도 같은 값이 있다.
pub(in crate::engine) fn set_total(table: &mut Table, height: i64) {
    /// 개체 머리(`raw_ctrl_data`)에서 높이의 자리.
    const HEIGHT: std::ops::Range<usize> = 16..20;
    table.common.height = u32::try_from(height).unwrap_or(1).max(1);
    if let Some(raw) = table.raw_ctrl_data.get_mut(HEIGHT) {
        raw.copy_from_slice(&table.common.height.to_le_bytes());
    }
}

/// 칸 높이와 표 높이를 적고 다시 짜게 한다.
fn write(core: &mut DocumentCore, at: &TableAt, table: &TableRef, cells: &[(usize, i64)], total: i64) -> Result<(), EngineError> {
    let resize = |core: &mut DocumentCore, json: Vec<serde_json::Value>| {
        core.resize_table_cells_by_cell_path_native(at.section as usize, at.para as usize, &at.path, &serde_json::Value::Array(json).to_string())
            .map(drop)
            .map_err(rhwp_refused("줄 높이"))
    };
    let tbl = model_mut(core, table)?;
    // rhwp는 '표 높이 - 적힌 줄의 합'을 여분으로 보고 새 합에 더한다. 글 때문에 자란 몫까지 여분으로 세지 않게 비워 둔다.
    set_total(tbl, 1);
    let old = cell_heights(tbl);
    let delta = |(i, h): &(usize, i64)| (*i, h - old[*i]);
    let deltas: Vec<_> = cells.iter().map(delta).filter(|(_, d)| *d != 0).map(|(i, d)| serde_json::json!({ "cellIdx": i, "heightDelta": d })).collect();
    if !deltas.is_empty() {
        resize(core, deltas)?;
    }
    set_total(model_mut(core, table)?, total);
    resize(core, vec![serde_json::json!({ "cellIdx": 0, "heightDelta": 0 })])
}

/// 묶음 안에서 부른다. 고른 줄을 `height`로 하고 나머지 줄은 그려지던 높이로 둔다. 답은 고른 덩이마다 그려진 높이(글이 더 높으면 글 높이).
fn set_rows(core: &mut DocumentCore, watch: &mut Watch, at: &TableAt, table: &TableRef, top: u16, bottom: u16, height: i64) -> Result<Vec<i64>, EngineError> {
    set_bands(core, watch, at, table, |rows| rows.chosen(top, bottom).iter().map(|n| (*n > 0).then_some(n * height)).collect())
}

/// 묶음 안에서 부른다. 표 전체의 높이를 `height`로: 줄마다 그려진 높이를 같은 비율로 바꾼다. 글이 더 높은 줄은 글 높이에 머문다.
pub(super) fn scale_to(core: &mut DocumentCore, watch: &mut Watch, at: &TableAt, table: &TableRef, height: i64) -> Result<(), EngineError> {
    let aim = |rows: &Bands| {
        let sum = rows.heights.iter().sum::<i64>().max(1);
        let room = (height - rows.gap * (rows.heights.len() as i64 + 1)).max(1);
        let edges = rows.heights.iter().scan(0, |y, h| {
            *y += h;
            Some(*y * room / sum)
        });
        let mut last = 0;
        edges.map(|y| Some((y - std::mem::replace(&mut last, y)).max(i64::from(*ROW_HEIGHT_HU.start())))).collect()
    };
    set_bands(core, watch, at, table, aim).map(drop)
}

/// 묶음 안에서 부른다. `aim`이 답한 덩이는 그 높이로 하고 나머지는 그려지던 높이로 둔다.
fn set_bands(core: &mut DocumentCore, watch: &mut Watch, at: &TableAt, table: &TableRef, aim: impl FnOnce(&Bands) -> Vec<Option<i64>>) -> Result<Vec<i64>, EngineError> {
    let rows = measured(core, watch, at, table)?;
    let tbl = model(core, table)?;
    let before = Before { grid: &at.grid, rows, cells: cell_heights(tbl) };
    let was = &before.rows.heights;
    let hit = aim(&before.rows);
    let sum = |rows: &[i64]| rows.iter().sum::<i64>() + before.rows.gap * (rows.len() as i64 + 1);
    let chosen = |now: &Bands| -> Vec<i64> { (0..hit.len()).filter(|b| hit[*b].is_some()).map(|b| now.heights[b]).collect() };
    // 글 높이는 그려 봐야 안다. 본문에 글자처럼 놓인 표는 표 높이가 작으면 줄을 줄이고, 그 밖의 표(칸 안의 표도)는 크면 끝 줄을 늘이므로
    // 그 반대쪽으로 어림한다.
    let tac = tbl.common.treat_as_char && at.in_body();
    let guess: Vec<i64> = hit.iter().zip(was).map(|(h, w)| h.map_or(*w, |h| if tac { h.max(*w) } else { h })).collect();
    let aim: Vec<i64> = hit.iter().zip(was).map(|(h, w)| h.unwrap_or(*w)).collect();
    let mut ask = hit.clone();
    let (mut cells, mut total) = (before.cells(&ask, &aim), sum(&guess));
    // 많아야 네 번: 처음 적기, 늘어나 있던 줄 붙들기, 글 높이에 맞춰 표와 합친 칸 고치기.
    for _ in 0..4 {
        write(core, at, table, &cells, total)?;
        let now = measured(core, watch, at, table)?;
        let moved: Vec<usize> = (0..hit.len()).filter(|b| ask[*b].is_none() && (now.heights[*b] - was[*b]).abs() > SAME_HU).collect();
        if !moved.is_empty() {
            moved.into_iter().for_each(|b| ask[b] = Some(was[b]));
            (cells, total) = (before.cells(&ask, &aim), sum(&guess));
            continue;
        }
        let real: Vec<i64> = (0..hit.len()).map(|b| if hit[b].is_some() { now.heights[b] } else { was[b] }).collect();
        let next = before.cells(&ask, &real);
        let near = next.iter().zip(&cells).all(|(a, b)| (a.1 - b.1).abs() <= SAME_HU);
        if near && (sum(&real) - total).abs() <= SAME_HU {
            return Ok(chosen(&now));
        }
        (cells, total) = (next, sum(&real));
    }
    Ok(chosen(&measured(core, watch, at, table)?))
}

fn in_range(height: i64) -> i64 {
    height.clamp(i64::from(*ROW_HEIGHT_HU.start()), i64::from(*ROW_HEIGHT_HU.end()))
}

fn uneven(rows: &[i64]) -> bool {
    let most = rows.iter().max().copied().unwrap_or(0);
    rows.iter().any(|h| most - h > EVEN_HU)
}

/// 평균을 적고 그려서, 글이 더 높은 줄이 있으면 모두 그 높이로 다시 적는다. 그래도 고르지 않으면 거절한다.
fn equal_rows(core: &mut DocumentCore, watch: &mut Watch, at: &TableAt, table: &TableRef, top: u16, bottom: u16, mean: i64) -> Result<(), EngineError> {
    let mut now = set_rows(core, watch, at, table, top, bottom, in_range(mean))?;
    let most = now.iter().max().copied().unwrap_or(mean);
    if most > mean + SAME_HU {
        now = set_rows(core, watch, at, table, top, bottom, in_range(most))?;
    }
    if uneven(&now) { Err(bad_args("줄 높이가 고르게 되지 않음")) } else { Ok(()) }
}

pub(super) fn exec(
    core: &mut DocumentCore,
    journal: &mut EditJournal,
    cmd: &EditCmd,
) -> Result<(Applied, Option<CellSel>), EngineError> {
    let mut watch = std::mem::take(&mut journal.watch);
    let done = exec_watched(core, journal, &mut watch, cmd);
    journal.watch = watch;
    done
}

fn exec_watched(
    core: &mut DocumentCore,
    journal: &mut EditJournal,
    watch: &mut Watch,
    cmd: &EditCmd,
) -> Result<(Applied, Option<CellSel>), EngineError> {
    let nothing = |table: &TableRef, grid: &Grid| {
        let first = CellRange { top: 0, left: 0, bottom: 0, right: 0 };
        Ok((unchanged(table, grid, &first), None))
    };
    match cmd {
        EditCmd::TableRowHeight { table, top, bottom, height } => {
            let at = resolve(core, table)?;
            let now = measured(core, watch, &at, table)?;
            let ask: Vec<Option<i64>> = now.chosen(*top, *bottom).iter().map(|n| (*n > 0).then_some(n * i64::from(*height))).collect();
            let (cells, total) = (cell_heights(model(core, table)?), i64::from(model(core, table)?.common.height));
            let drawn_so = ask.iter().zip(&now.heights).all(|(a, h)| a.is_none_or(|a| (a - h).abs() <= SAME_HU));
            let before = Before { grid: &at.grid, rows: now, cells };
            if drawn_so && before.cells(&ask, &before.rows.heights).iter().all(|(i, h)| *h == before.cells[*i]) {
                return nothing(table, &at.grid);
            }
            // 글이 바란 높이보다 높고 칸에는 이미 그 높이가 적혔으면, 해 봐도 달라지는 것이 없다.
            let mut idle = false;
            let op = |core: &mut DocumentCore, at: &TableAt| {
                set_rows(core, watch, at, table, *top, *bottom, i64::from(*height))?;
                let tbl = model(core, table)?;
                idle = cell_heights(tbl) == before.cells && (i64::from(tbl.common.height) - total).abs() <= SAME_HU;
                if idle { Err(bad_args("할 일 없음")) } else { Ok(()) }
            };
            match run(core, journal, cmd, table, op, |_| (0, 0)) {
                Err(_) if idle => nothing(table, &at.grid),
                done => Ok((done?, None)),
            }
        }
        EditCmd::TableEqualize { table, range, .. } => {
            let at = resolve(core, table)?;
            let now = measured(core, watch, &at, table)?;
            let count = now.chosen(range.top, range.bottom);
            if count.iter().enumerate().any(|(b, n)| *n > 0 && now.rows(b).len() > 1) {
                return Err(bad_args("높이를 잴 수 없는 줄"));
            }
            let rows: Vec<i64> = count.iter().zip(&now.heights).filter(|(n, _)| **n > 0).map(|(_, h)| *h).collect();
            let mean = rows.iter().sum::<i64>() / rows.len().max(1) as i64;
            if rows.iter().all(|h| *h <= mean + SAME_HU) {
                return nothing(table, &at.grid);
            }
            let op = |core: &mut DocumentCore, at: &TableAt| equal_rows(core, watch, at, table, range.top, range.bottom, mean);
            Ok((run(core, journal, cmd, table, op, |_| (0, 0))?, None))
        }
        _ => Err(EngineError::bad_position()),
    }
}
