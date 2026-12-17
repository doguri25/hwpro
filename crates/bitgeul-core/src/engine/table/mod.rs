//! 표 명령(M3e): 줄·칸 넣기·지우기, 합치기·나누기, 금 옮기기, 배경·테두리, 새 표·표 지우기.
//!
//! 이 파일은 T2가 만든 자리다. 모든 표 명령은 아직 `BAD_ARGS "아직"`으로 답한다(T3~T7이 채운다).
//! 문서를 보지 않는 값 검사(`precheck`)는 여기서 끝낸다.

use rhwp::DocumentCore;

use super::edit::Applied;
use super::error::EngineError;
use crate::protocol::{
    CellRange, EditCmd, ErrorCode, TableRef, SPLIT_MAX, TABLE_MAX_COLS, TABLE_MAX_ROWS,
};

pub(crate) mod create;
pub(crate) mod grid;
pub(crate) mod merge;
pub(crate) mod paint;
pub(crate) mod rows;
pub(crate) mod width;

/// 표 명령인가.
pub(crate) fn is_table_cmd(cmd: &EditCmd) -> bool {
    matches!(
        cmd,
        EditCmd::TableInsertRow { .. }
            | EditCmd::TableInsertCol { .. }
            | EditCmd::TableDeleteRows { .. }
            | EditCmd::TableDeleteCols { .. }
            | EditCmd::TableMerge { .. }
            | EditCmd::TableSplit { .. }
            | EditCmd::TableMoveLine { .. }
            | EditCmd::TableFill { .. }
            | EditCmd::TableBorder { .. }
            | EditCmd::TableCreate { .. }
            | EditCmd::TableDelete { .. }
    )
}

/// 표 명령이 가리키는 표(`TableCreate`는 표가 아직 없으니 None).
pub(crate) fn table_of(cmd: &EditCmd) -> Option<&TableRef> {
    match cmd {
        EditCmd::TableInsertRow { table, .. }
        | EditCmd::TableInsertCol { table, .. }
        | EditCmd::TableDeleteRows { table, .. }
        | EditCmd::TableDeleteCols { table, .. }
        | EditCmd::TableMerge { table, .. }
        | EditCmd::TableSplit { table, .. }
        | EditCmd::TableMoveLine { table, .. }
        | EditCmd::TableFill { table, .. }
        | EditCmd::TableBorder { table, .. }
        | EditCmd::TableDelete { table } => Some(table),
        _ => None,
    }
}

fn bad_args(why: &'static str) -> EngineError {
    EngineError::new(ErrorCode::BadArgs, why)
}

/// 범위가 `top ≤ bottom`, `left ≤ right`인가.
fn range_ordered(r: &CellRange) -> bool {
    r.top <= r.bottom && r.left <= r.right
}

/// `#rrggbb`(소문자·대문자 16진)인가.
fn color_ok(c: &str) -> bool {
    c.len() == 7 && c.starts_with('#') && c.bytes().skip(1).all(|b| b.is_ascii_hexdigit())
}

/// 문서를 보지 않는 검사. 범위 순서·분할 수·색 모양은 `BAD_ARGS`, 새 표 크기는 `TABLE_SIZE`.
pub(crate) fn precheck(cmd: &EditCmd) -> Result<(), EngineError> {
    match cmd {
        EditCmd::TableDeleteRows { top, bottom, .. } if top > bottom => Err(bad_args("줄 범위 순서")),
        EditCmd::TableDeleteCols { left, right, .. } if left > right => Err(bad_args("칸 범위 순서")),
        EditCmd::TableMerge { range, .. } | EditCmd::TableBorder { range, .. } if !range_ordered(range) => {
            Err(bad_args("칸 범위 순서"))
        }
        EditCmd::TableFill { range, color, .. } => {
            if !range_ordered(range) || color.as_deref().is_some_and(|c| !color_ok(c)) {
                return Err(bad_args("칸 범위 순서 또는 색"));
            }
            Ok(())
        }
        // 나누기 수는 1~10, 둘 다 1이면 나눌 것이 없다(합침 풀기는 `into: None`).
        EditCmd::TableSplit { into: Some([n, m]), .. } if *n < 1 || *m < 1 || *n > SPLIT_MAX || *m > SPLIT_MAX || (*n == 1 && *m == 1) => {
            Err(bad_args("나누기 수"))
        }
        EditCmd::TableCreate { rows, cols, .. } => {
            if *rows < 1 || *cols < 1 || *rows > TABLE_MAX_ROWS || *cols > TABLE_MAX_COLS {
                Err(EngineError::new(ErrorCode::TableSize, "표 크기 밖"))
            } else {
                Ok(())
            }
        }
        _ => Ok(()),
    }
}

/// 표 명령 실행. T3~T7이 명령별로 채운다. 그 전에는 모두 `BAD_ARGS "아직"`이다.
pub(crate) fn exec_table(_core: &mut DocumentCore, _cmd: &EditCmd) -> Result<Applied, EngineError> {
    Err(bad_args("아직"))
}
