//! 본문 편집 명령: 위치 검사, 실행, 역연산 잡기·실행(계획서 "편집 모형").
//!
//! - 위치 검사는 두 단계다. `precheck`는 문서를 보지 않는 검사(줄바꿈 글, 합치기 offset, 범위 순서,
//!   컨테이너 섞임), `validate`는 지금 문서에 맞는지까지 본다. 한 요청의 뒤 명령은 앞 명령 결과 위에서
//!   해석되므로 `DocEngine::apply`가 명령마다 실행 직전에 `validate`를 부른다.
//! - 명령의 모든 위치가 칸 안이면 `cell.rs`로 넘긴다(본문·칸이 섞이면 `BAD_POSITION`). 머리말·꼬리말·각주 안이면 `zone_edit.rs`가 맡는다.
//! - rhwp 결과 JSON은 읽지 않는다(성공·실패만). 결과 커서는 "편집 모형" 규칙으로 계산한다.
//! - 편집 지도는 rhwp를 부르기 직전에 `touch`(처음이면 항등 지도)하고, 성공한 뒤에 갱신한다.
//! - 개체를 지키는 지우기(T2b): 범위 경계(`from`의 글 위치 a, `to`의 글 위치 b)에 붙은 표·그림은 글 지우기로
//!   지우지 않는다. rhwp 글자 축 범위 지우기가 경계 개체를 건드리지 않으면 그대로 쓰고, 건드리면
//!   `plan_protected_delete`의 계획대로 합치기 + 안쪽 개체 지우기 + 글만 지우기로 풀어 쓴다.
//!   넣기 되돌리기(`Undo::Delete`)는 늘 글만 지운다.

use rhwp::model::control::Control;
use rhwp::model::paragraph::{LineSeg, ParaMeta, Paragraph};
use rhwp::{DocumentCore, HwpError};

use super::caret::{cmp_pos, same_container};
use super::cell;
use super::cut_slot;
use super::ends;
use super::erase::{self, Spread};
use super::error::EngineError;
use super::far_ends;
use super::format::{self, Saves};
use super::journal::{EditJournal, JournalSnapshot};
use super::left_marks;
use super::look::{keeping_space_marks, look_to_split, look_to_type, looks_of, needs_fragment, put_joined, put_looks, splits_back, Look};
use super::marks;
use super::{anchor, memo_change, memo_make};
use super::note_make;
use super::pens;
use super::picture;
use super::quick;
use super::seam;
use super::swap;
use super::table;
use super::slot;
use super::zone;
use super::zone_edit::{self, ParasSave};
use super::zone_make;
use crate::protocol::{EditCmd, ErrorCode, PicRef, TextPos};

/// 역연산 하나. 실행은 `exec_undo`(본문)·`cell::exec_undo`(칸).
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Undo {
    /// 넣은 글 지우기(`from == to`면 할 일 없음).
    Delete { from: TextPos, to: TextPos },
    /// `undo`를 한 뒤 `look`을 되살린다: 글을 넣으면 rhwp가 지우는 값이 있던 문단에 글을 넣은 명령([`look_to_type`]).
    Typed { undo: Box<Undo>, look: Look },
    /// 지운 글 되살리기(지울 범위 문단에 컨트롤 따위가 없을 때, `needs_fragment`). `at`에서부터 조각을 차례로 넣고 `looks`를 되살린다.
    Reinsert { at: TextPos, pieces: Vec<Piece>, looks: Vec<Look> },
    /// 나눈 문단 다시 합치기. `at`은 나뉜 뒤 문단의 처음, `look`은 나누기 전 문단의 것.
    Join { at: TextPos, look: Look },
    /// 합친 문단 다시 나누기. `at`은 합친 자리, `meta`는 사라졌던 뒤 문단의 메타, `looks`는 두 문단의 것.
    Split { at: TextPos, meta: ParaMeta, looks: Vec<Look> },
    /// rhwp 문단 조각(`capture_delete_range_native`)으로 되살리기. 복원은 전체 재조판이라 비싸다.
    Fragment { section: u32, frag: u32 },
    /// 바꾼 글 되돌리기: `[start, end)`(새 글)를 `old.text`로 바꾸고 `old.runs`와 `looks`를 입힌다(조각 없음).
    /// `old.next_meta`는 늘 None이다.
    Unreplace { start: TextPos, end: TextPos, old: Piece, looks: Vec<Look> },
    /// 그림 명령 되돌리기(M3c, `picture.rs`): 명령 **전에** 그 최상위 문단 하나를 잡은 rhwp 조각(`frag`)과 뒤 문단들의
    /// 배치 표지(`marks`)로 되살린다(줄 배치·화면까지 명령 전으로 돌아온다). `inserted`는 넣기면 넣은 그림 자리
    /// (결과·커서). 조각 수명은 `Fragment`와 같다.
    PicRestore { section: u32, frag: u32, marks: picture::LayoutMarks, inserted: Option<PicRef> },
    /// 개체·필드·형광펜 곁의 글을 바꾼 명령 되돌리기(`swap.rs`): 바꾸기 전 문단의 사본. `at`은 옛 글의 끝(커서).
    Paragraph { at: TextPos, before: swap::Before },
    /// 모양 명령 되돌리기(M3d, `format.rs`): 명령 **전에** 잡은 문단마다의 글자 모양 구간·문단 모양 id·스타일 id.
    /// 거꾸로 차례로 지금 값과 다른 것만 되살린다. 문단들은 한 그릇 안의 이어진 무리다.
    Restyle { saves: Saves },
    /// 표 명령 되돌리기(M3e, `table::Guard`): 명령 **전에** 잡은 문서 사본(`save_snapshot_native`)과 그때의 지도.
    /// 실행 뒤 최상위 문단 수나 DocInfo 지문이 바뀐 표 명령만 이것을 쓴다(그 밖은 `Fragment`). 되돌리면 사본을
    /// 되살리고 지도를 되살린 뒤 사본을 버린다.
    Snapshot { id: u32, journal: JournalSnapshot },
    /// 머리말·꼬리말·각주 글 명령 되돌리기(N5·N6, `zone_edit.rs`): 명령 **전** 그 컨트롤의 문단 목록 사본.
    Paras(ParasSave),
    /// 같은 요청의 앞 명령이 잡은 `Fragment`(`hold.rs`)나 `Restyle`(`format::gather`)이 이 명령까지 되돌린다. 되돌릴 때 건너뛴다.
    Held,
}

/// 지운 문단 하나 몫의 글. `runs`는 `get_char_shape_runs_*` JSON 그대로(offset은 원래 문단 기준이며,
/// 되살릴 때 넣는 자리와 같다). `next_meta`가 있으면 이 조각 뒤에서 문단을 나누고 새 문단에 메타를 입힌다.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Piece {
    pub text: String,
    pub runs: String,
    pub next_meta: Option<ParaMeta>,
}

/// 실행한 명령 하나. `forward`는 정규화한 명령(경계 지우기 → 합치기), `caret`은 결과 커서.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Applied {
    pub forward: EditCmd,
    pub undo: Undo,
    pub caret: TextPos,
}

pub(crate) fn rhwp_err(what: &'static str) -> impl Fn(HwpError) -> EngineError {
    move |e| EngineError::edit_failed(format!("{what}: {e}"))
}

/// 그림 자리를 품은 문단의 글 자리(글자 0). 그림 명령의 위치 검사·잠금 질문이 쓴다(`PicRef`는 칸 길을
/// 가진 문단 번호가 아니라 최상위 문단 번호를 품는다).
pub(crate) fn pic_para_pos(r: &PicRef) -> TextPos {
    TextPos { section: r.section, para: r.para, offset: 0, cell: vec![] }
}

/// 명령에 든 위치들. 그림 명령 중 `PicRef`를 든 것은 그 그림을 품은 최상위 문단의 처음(`pic_para_pos`).
pub(crate) fn positions(cmd: &EditCmd) -> Vec<TextPos> {
    match cmd {
        EditCmd::InsertText { at, .. }
        | EditCmd::SplitParagraph { at }
        | EditCmd::JoinWithPrevious { at }
        | EditCmd::PageBreak { at, .. }
        | EditCmd::DropZone { at }
        | EditCmd::SplitOddEven { at, .. }
        | EditCmd::InsertZoneField { at, .. }
        | EditCmd::MakeNote { at, .. }
        | EditCmd::DropNote { at, .. }
        | EditCmd::MakeEndnote { at, .. }
        | EditCmd::DropEndnote { at, .. }
        | EditCmd::InsertTextAfter { at, .. }
        | EditCmd::PasteRich { at, .. }
        | EditCmd::SetMemo { at, .. }
        | EditCmd::DropMemo { at, .. }
        | EditCmd::AddBookmark { at, .. }
        | EditCmd::DropBookmark { at, .. }
        | EditCmd::InsertPicture { at, .. }
        | EditCmd::MakeToc { at, .. }
        | EditCmd::InsertBox { at, .. } => vec![at.clone()],
        EditCmd::SetPageNumber { .. } | EditCmd::MakeZone { .. } | EditCmd::HideOnFirst { .. } => vec![start_pos(cmd)],
        EditCmd::SetPage { section, .. } => vec![super::page_setup::section_start(*section)],
        EditCmd::DeleteRange { from, to } => vec![from.clone(), to.clone()],
        EditCmd::ReplaceRange { start, end, .. } => vec![start.clone(), end.clone()],
        EditCmd::SetPicture { target, .. } | EditCmd::ShapePicture { target, .. } | EditCmd::PictureCaption { target, .. } | EditCmd::SetBox { target, .. } | EditCmd::DeletePicture { target } => {
            vec![pic_para_pos(target)]
        }
        EditCmd::PasteFormat { start, end, .. }
        | EditCmd::FormatChars { start, end, .. }
        | EditCmd::FormatParas { start, end, .. }
        | EditCmd::ApplyStyle { start, end, .. }
        | EditCmd::SetBlockKind { start, end, .. }
        | EditCmd::AddMemo { start, end, .. }
        | EditCmd::SetLink { start, end, .. } => vec![start.clone(), end.clone()],
        // 표 명령(M3e): 표를 품은 최상위 문단의 처음. 새 표는 넣을 자리.
        EditCmd::TableCreate { at, .. } | EditCmd::TablePasteNew { at, .. } => vec![at.clone()],
        EditCmd::TableInsertRow { table, .. }
        | EditCmd::TableInsertCol { table, .. }
        | EditCmd::TableDeleteRows { table, .. }
        | EditCmd::TableDeleteCols { table, .. }
        | EditCmd::TableMerge { table, .. }
        | EditCmd::TableSplit { table, .. }
        | EditCmd::TableMoveLine { table, .. }
        | EditCmd::TableFill { table, .. }
        | EditCmd::TableBorder { table, .. }
        | EditCmd::TableAlign { table, .. }
        | EditCmd::TablePad { table, .. }
        | EditCmd::TableTitle { table, .. }
        | EditCmd::TablePaste { table, .. }
        | EditCmd::TableSet { table, .. }
        | EditCmd::TableCaption { table, .. }
        | EditCmd::TableMove { table, .. }
        | EditCmd::TableRowHeight { table, .. }
        | EditCmd::TableEqualize { table, .. }
        | EditCmd::TableDelete { table } => vec![pic_para_pos(table)],
    }
}

/// 글과 글 자리를 그대로 두는 명령인가: 그 뒤 화면은 커서를 옮기지 않고 보던 자리에 머문다(`EditResult.keep_caret`).
pub(crate) fn keeps_caret(cmd: &EditCmd) -> bool {
    matches!(
        cmd,
        EditCmd::SetPage { .. }
            | EditCmd::TableMoveLine { .. }
            | EditCmd::TableRowHeight { .. }
            | EditCmd::TableEqualize { .. }
            | EditCmd::TableTitle { .. }
            | EditCmd::TableSet { .. }
            | EditCmd::TableCaption { .. }
            | EditCmd::AddMemo { .. }
            | EditCmd::SetMemo { .. }
            | EditCmd::DropMemo { .. }
            | EditCmd::SetLink { .. }
            | EditCmd::AddBookmark { .. }
            | EditCmd::DropBookmark { .. }
    )
}

/// 명령이 시작하는 위치(되돌린 뒤 커서·묶기 비교에 쓴다).
pub(crate) fn start_pos(cmd: &EditCmd) -> TextPos {
    match cmd {
        EditCmd::InsertText { at, .. }
        | EditCmd::SplitParagraph { at }
        | EditCmd::JoinWithPrevious { at }
        | EditCmd::PageBreak { at, .. }
        | EditCmd::DropZone { at }
        | EditCmd::SplitOddEven { at, .. }
        | EditCmd::InsertZoneField { at, .. }
        | EditCmd::MakeNote { at, .. }
        | EditCmd::DropNote { at, .. }
        | EditCmd::MakeEndnote { at, .. }
        | EditCmd::DropEndnote { at, .. }
        | EditCmd::InsertTextAfter { at, .. }
        | EditCmd::PasteRich { at, .. }
        | EditCmd::InsertPicture { at, .. }
        | EditCmd::MakeToc { at, .. }
        | EditCmd::InsertBox { at, .. } => at.clone(),
        // 놓을 구역의 처음. 엔진이 고르기 전이면 첫 구역이다(문서에 늘 있다).
        EditCmd::MakeZone { spot, .. } => super::page_setup::section_start(spot.map_or(0, |s| s.section)),
        EditCmd::HideOnFirst { section, .. } => super::page_setup::section_start(*section),
        // 구역 처음(N2).
        EditCmd::SetPageNumber { section, .. } => TextPos { section: *section, para: 0, offset: 0, cell: vec![] },
        EditCmd::SetPage { section, .. } => super::page_setup::section_start(*section),
        EditCmd::DeleteRange { from, .. } => from.clone(),
        EditCmd::ReplaceRange { start, .. } => start.clone(),
        EditCmd::SetPicture { target, .. } | EditCmd::ShapePicture { target, .. } | EditCmd::PictureCaption { target, .. } | EditCmd::SetBox { target, .. } | EditCmd::DeletePicture { target } => pic_para_pos(target),
        EditCmd::PasteFormat { start, .. }
        | EditCmd::FormatChars { start, .. }
        | EditCmd::FormatParas { start, .. }
        | EditCmd::ApplyStyle { start, .. }
        | EditCmd::SetBlockKind { start, .. }
        | EditCmd::AddMemo { start, .. }
        | EditCmd::SetLink { start, .. } => start.clone(),
        EditCmd::SetMemo { at, .. } | EditCmd::DropMemo { at, .. } | EditCmd::AddBookmark { at, .. } | EditCmd::DropBookmark { at, .. } => at.clone(),
        EditCmd::TableCreate { at, .. } | EditCmd::TablePasteNew { at, .. } => at.clone(),
        EditCmd::TableInsertRow { table, .. }
        | EditCmd::TableInsertCol { table, .. }
        | EditCmd::TableDeleteRows { table, .. }
        | EditCmd::TableDeleteCols { table, .. }
        | EditCmd::TableMerge { table, .. }
        | EditCmd::TableSplit { table, .. }
        | EditCmd::TableMoveLine { table, .. }
        | EditCmd::TableFill { table, .. }
        | EditCmd::TableBorder { table, .. }
        | EditCmd::TableAlign { table, .. }
        | EditCmd::TablePad { table, .. }
        | EditCmd::TableTitle { table, .. }
        | EditCmd::TablePaste { table, .. }
        | EditCmd::TableSet { table, .. }
        | EditCmd::TableCaption { table, .. }
        | EditCmd::TableMove { table, .. }
        | EditCmd::TableRowHeight { table, .. }
        | EditCmd::TableEqualize { table, .. }
        | EditCmd::TableDelete { table } => pic_para_pos(table),
    }
}

/// 칸 안 명령인가. 본문·칸이 섞였으면 `BAD_POSITION`.
pub(crate) fn is_cell_cmd(cmd: &EditCmd) -> Result<bool, EngineError> {
    let ps = positions(cmd);
    let in_cell = !ps[0].cell.is_empty();
    if ps.iter().any(|p| p.cell.is_empty() == in_cell) {
        return Err(EngineError::bad_position());
    }
    Ok(in_cell)
}

/// 아무것도 바꾸지 않는 명령인가(빈 글 넣기, 빈 범위 지우기, 컨테이너 첫 문단에서 합치기).
pub(crate) fn is_noop(cmd: &EditCmd) -> bool {
    match cmd {
        EditCmd::InsertText { text, .. } | EditCmd::InsertTextAfter { text, .. } => text.is_empty(),
        EditCmd::DeleteRange { from, to } => from == to,
        EditCmd::ReplaceRange { .. } => false,
        EditCmd::SplitParagraph { .. } => false,
        EditCmd::JoinWithPrevious { at } => at.cell.last().map_or(at.para, |s| s.para) == 0,
        EditCmd::SetPicture { .. } | EditCmd::ShapePicture { .. } | EditCmd::SetBox { .. } => picture::is_noop(cmd),
        EditCmd::PictureCaption { .. } => false,
        EditCmd::InsertPicture { .. } | EditCmd::InsertBox { .. } | EditCmd::DeletePicture { .. } => false,
        EditCmd::PasteRich { .. } => false,
        // 이미 그런 상태인지는 문서를 봐야 안다(`page_break`·`page_number`·`page_setup`의 `exec`가 `None`으로 답한다).
        EditCmd::PageBreak { .. } | EditCmd::MakeToc { .. } | EditCmd::SetPageNumber { .. } | EditCmd::SetPage { .. } => false,
        EditCmd::MakeZone { .. }
        | EditCmd::DropZone { .. }
        | EditCmd::SplitOddEven { .. }
        | EditCmd::HideOnFirst { .. }
        | EditCmd::InsertZoneField { .. }
        | EditCmd::MakeNote { .. }
        | EditCmd::DropNote { .. }
        | EditCmd::MakeEndnote { .. }
        | EditCmd::DropEndnote { .. }
        | EditCmd::AddMemo { .. }
        | EditCmd::SetMemo { .. }
        | EditCmd::DropMemo { .. }
        | EditCmd::SetLink { .. }
        | EditCmd::AddBookmark { .. }
        | EditCmd::DropBookmark { .. } => false,
        // 모양 명령의 같은 값 판단은 실행 뒤에 한다(T2, `Executed::Unchanged`).
        EditCmd::PasteFormat { .. }
        | EditCmd::FormatChars { .. }
        | EditCmd::FormatParas { .. }
        | EditCmd::ApplyStyle { .. }
        | EditCmd::SetBlockKind { .. } => false,
        // 금을 옮기지 않는 금 옮기기는 할 일이 없다(M3e T5). 다른 표 명령은 모두 문서를 바꾼다.
        EditCmd::TableMoveLine { delta, .. } => *delta == 0,
        EditCmd::TableInsertRow { .. }
        | EditCmd::TableInsertCol { .. }
        | EditCmd::TableDeleteRows { .. }
        | EditCmd::TableDeleteCols { .. }
        | EditCmd::TableMerge { .. }
        | EditCmd::TableSplit { .. }
        | EditCmd::TableFill { .. }
        | EditCmd::TableBorder { .. }
        | EditCmd::TableCreate { .. }
        | EditCmd::TableAlign { .. }
        | EditCmd::TablePad { .. }
        | EditCmd::TableTitle { .. }
        | EditCmd::TablePaste { .. }
        | EditCmd::TablePasteNew { .. }
        | EditCmd::TableSet { .. }
        | EditCmd::TableCaption { .. }
        | EditCmd::TableMove { .. }
        | EditCmd::TableRowHeight { .. }
        | EditCmd::TableEqualize { .. }
        | EditCmd::TableDelete { .. } => false,
    }
}

/// 문단 안 줄 나눔(hwp 0x000A, hwpx `<hp:lineBreak/>`)을 넣는 글. 앞뒤 글과 한 묶음으로 되돌리지 않는다.
pub(crate) const LINE_BREAK: &str = "\n";

/// 문서를 보지 않는 검사. 틀리면 `BAD_POSITION`.
pub(crate) fn precheck(cmd: &EditCmd) -> Result<(), EngineError> {
    if let EditCmd::AddMemo { start, end, text, author, .. } = cmd {
        return memo_make::precheck(start, end, text, author);
    }
    if memo_change::is_change(cmd) {
        return memo_change::precheck(cmd);
    }
    if anchor::is_anchor(cmd) {
        return anchor::precheck(cmd);
    }
    picture::precheck(cmd)?;
    is_cell_cmd(cmd)?;
    match cmd {
        EditCmd::InsertText { text, .. } | EditCmd::InsertTextAfter { text, .. } => {
            // 문단 안 줄 나눔(Shift+Enter)은 홀로 온다. 문단을 나누는 줄바꿈은 나누기 명령으로 오므로 다른 글과 섞인 것은 받지
            // 않는다(붙여 넣은 글의 문단이 말없이 합쳐지지 않게). 탭 말고 다른 제어 글자도 받지 않는다.
            if text != LINE_BREAK && text.chars().any(|c| c.is_control() && c != '\t') {
                return Err(EngineError::bad_position());
            }
        }
        EditCmd::DeleteRange { from, to } => {
            if !same_container(from, to) || cmp_pos(from, to).is_gt() {
                return Err(EngineError::bad_position());
            }
        }
        EditCmd::ReplaceRange { start, end, text, .. } => {
            // 한 문단(같은 컨테이너, 같은 가장 안쪽 문단) 안의 비지 않은 범위만. 새 글 규칙은 넣기와 같다.
            if !same_container(start, end)
                || leaf(start) != leaf(end)
                || start.offset >= end.offset
                || text.chars().any(|c| c.is_control() && c != '\t')
            {
                return Err(EngineError::bad_position());
            }
        }
        EditCmd::SplitParagraph { .. } => {}
        EditCmd::PasteRich { rich, .. } => {
            if rich.is_none() {
                return Err(EngineError::new(ErrorCode::BadArgs, "기억한 글이 없음"));
            }
        }
        EditCmd::PageBreak { at, .. } => super::page_break::precheck(at)?,
        EditCmd::MakeToc { at, depth, refresh } => super::toc::precheck(at, *depth, *refresh)?,
        EditCmd::SetPageNumber { pos, style, .. } => super::page_number::precheck(*pos, *style)?,
        EditCmd::SetPage { .. } => super::page_setup::precheck(cmd)?,
        // 각주는 본문과 본문 표의 칸에만, 미주는 본문에만 넣는다. 지우기가 가리키는 것은 `note_make::validate`가 본다.
        EditCmd::MakeZone { .. }
        | EditCmd::HideOnFirst { .. }
        | EditCmd::MakeNote { .. }
        | EditCmd::DropNote { .. }
        | EditCmd::MakeEndnote { .. }
        | EditCmd::DropEndnote { .. }
        | EditCmd::AddMemo { .. }
        | EditCmd::SetMemo { .. }
        | EditCmd::DropMemo { .. }
        | EditCmd::SetLink { .. }
        | EditCmd::AddBookmark { .. }
        | EditCmd::DropBookmark { .. } => {}
        // 머리말·꼬리말을 가리켜야 한다. 정말 그것인지는 `zone::check`와 실행 직전 검사가 본다.
        EditCmd::DropZone { at } | EditCmd::SplitOddEven { at, .. } | EditCmd::InsertZoneField { at, .. } => {
            if at.cell.is_empty() {
                return Err(EngineError::bad_position());
            }
        }
        EditCmd::JoinWithPrevious { at } => {
            if at.offset != 0 {
                return Err(EngineError::bad_position());
            }
        }
        // 그림 명령의 문서를 보지 않는 검사는 위 `picture::precheck`가 했다.
        EditCmd::InsertPicture { .. } | EditCmd::InsertBox { .. } | EditCmd::SetPicture { .. } | EditCmd::ShapePicture { .. } | EditCmd::PictureCaption { .. } | EditCmd::SetBox { .. } | EditCmd::DeletePicture { .. } => {}
        // 모양 명령: 범위 규칙은 `DeleteRange`와 같고 값 검사는 `BAD_ARGS`(`format::precheck`).
        EditCmd::PasteFormat { .. }
        | EditCmd::FormatChars { .. }
        | EditCmd::FormatParas { .. }
        | EditCmd::ApplyStyle { .. }
        | EditCmd::SetBlockKind { .. } => {
            format::precheck(cmd)?;
        }
        // 표 명령(M3e): 범위 순서·크기 같은 문서를 보지 않는 값 검사는 `BAD_ARGS`·`TABLE_SIZE`(`table::precheck`).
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
        | EditCmd::TableAlign { .. }
        | EditCmd::TablePad { .. }
        | EditCmd::TableTitle { .. }
        | EditCmd::TablePaste { .. }
        | EditCmd::TablePasteNew { .. }
        | EditCmd::TableSet { .. }
        | EditCmd::TableCaption { .. }
        | EditCmd::TableMove { .. }
        | EditCmd::TableRowHeight { .. }
        | EditCmd::TableEqualize { .. }
        | EditCmd::TableDelete { .. } => table::precheck(cmd)?,
    }
    Ok(())
}

/// 지금 문서에 맞는지까지 본다. 틀리면 `BAD_POSITION`, 머리말·꼬리말·각주 자리에서 안 되는 명령이면 `ZONE_UNSUPPORTED`.
pub(crate) fn validate(core: &DocumentCore, cmd: &EditCmd) -> Result<(), EngineError> {
    zone::check(core, cmd)?;
    precheck(cmd)?;
    if table::is_table_cmd(cmd) {
        // 표 자리·좌표(`BAD_POSITION`)는 잠금 검사 전에 본다. 잠금은 `check_locks`, 명령별 검사는 `exec_table`.
        return table::validate(core, cmd);
    }
    if let Some(target) = picture::target_of(cmd) {
        // 바꾸기·지우기는 그 자리가 그림이어야 한다(칸 길도 여기서 본다).
        picture::object(core, target)?;
    }
    if note_make::is_note_cmd(cmd) {
        return note_make::validate(core, cmd);
    }
    if let EditCmd::AddMemo { start, end, .. } = cmd {
        return memo_make::validate(core, start, end);
    }
    if memo_change::is_change(cmd) {
        return memo_change::validate(core, cmd);
    }
    if anchor::is_anchor(cmd) {
        return anchor::validate(core, cmd);
    }
    if let EditCmd::InsertTextAfter { at, control, .. } | EditCmd::PasteRich { at, after: Some(control), .. } = cmd {
        return note_make::check_after(core, at, *control);
    }
    if is_cell_cmd(cmd)? {
        return if zone_edit::is_in(core, &start_pos(cmd)) { zone_edit::validate(core, cmd) } else { cell::validate(core, cmd) };
    }
    for p in &positions(cmd) {
        let (_, len) = container_len(core, p)?;
        if p.offset > len {
            return Err(EngineError::bad_position());
        }
    }
    if let EditCmd::ReplaceRange { start, end, expect, .. } = cmd {
        let para = &core.document().sections[start.section as usize].paragraphs[start.para as usize];
        check_replace(para, start.offset, end.offset, expect)?;
    }
    Ok(())
}

/// 가장 안쪽 문단 번호(본문이면 최상위 문단, 칸이면 마지막 `CellStep.para`).
fn leaf(p: &TextPos) -> u32 {
    p.cell.last().map_or(p.para, |s| s.para)
}

/// 문단 글 `[a, b)`(스칼라 순번). 범위를 넘으면 있는 데까지.
pub(crate) fn range_text(p: &Paragraph, a: u32, b: u32) -> String {
    p.text.chars().skip(a as usize).take(b.saturating_sub(a) as usize).collect()
}

/// `[start, end)` 안쪽(양 끝 제외)에 컨트롤이 붙어 있거나 첫 글자가 자동 번호의 자리표인가. 바꾸면 그 개체가 지워지거나 번호가
/// 제 글자를 잃는다. 닿아 있는 것의 자리를 지킬 수 없는 곳도 함께 거절한다.
pub(crate) fn control_inside(p: &Paragraph, start: u32, end: u32) -> bool {
    let (start, end) = (start as usize, end as usize);
    let owned = |c: &Control| matches!(c, Control::AutoNumber(_)) && p.text.chars().nth(start).is_some_and(|c| matches!(c, ' ' | '\u{FFFC}'));
    positions_of(p).into_iter().zip(&p.controls).any(|(at, c)| (start < at && at < end) || (at == start && owned(c)))
        || swap::is_adrift(p, start, end)
}

/// 바꾸기 범위의 지금 문서 검사: 글이 `expect`와 글자 그대로 같고 안쪽에 컨트롤이 없다. 틀리면 `BAD_POSITION`.
pub(crate) fn check_replace(p: &Paragraph, start: u32, end: u32, expect: &str) -> Result<(), EngineError> {
    if range_text(p, start, end) != expect || control_inside(p, start, end) {
        return Err(EngineError::bad_position());
    }
    Ok(())
}

/// `pos`의 컨테이너 문단 수와 그 문단 길이. 없는 구역·문단이면 `BAD_POSITION`.
pub(crate) fn container_len(core: &DocumentCore, pos: &TextPos) -> Result<(u32, u32), EngineError> {
    if !pos.cell.is_empty() {
        return Ok((cell::para_count(core, pos)?, cell::para_len(core, pos)?));
    }
    let count = core
        .get_paragraph_count_native(pos.section as usize)
        .map_err(|_| EngineError::bad_position())?;
    if pos.para as usize >= count {
        return Err(EngineError::bad_position());
    }
    let len = core
        .get_paragraph_length_native(pos.section as usize, pos.para as usize)
        .map_err(|_| EngineError::bad_position())?;
    Ok((count as u32, len as u32))
}

fn body_para_len(core: &DocumentCore, section: u32, para: u32) -> Result<u32, EngineError> {
    core.get_paragraph_length_native(section as usize, para as usize)
        .map(|n| n as u32)
        .map_err(rhwp_err("문단 길이"))
}

pub(crate) fn touch(core: &DocumentCore, journal: &mut EditJournal, section: u32) -> Result<(), EngineError> {
    let count = core.get_paragraph_count_native(section as usize).map_err(rhwp_err("문단 수"))?;
    journal.touch(section, count as u32);
    Ok(())
}

fn at(pos: &TextPos, para: u32, offset: u32) -> TextPos {
    TextPos { section: pos.section, para, offset, cell: pos.cell.clone() }
}

pub(crate) fn noop(cmd: &EditCmd) -> Applied {
    let p = start_pos(cmd);
    Applied { forward: cmd.clone(), undo: Undo::Delete { from: p.clone(), to: p.clone() }, caret: p }
}

/// 명령 하나를 실행한다. `validate`를 통과한 명령만 온다.
pub(crate) fn exec(
    core: &mut DocumentCore,
    journal: &mut EditJournal,
    cmd: &EditCmd,
) -> Result<Applied, EngineError> {
    if format::is_format_cmd(cmd) {
        // 모양 명령은 본문·칸 모두 `format.rs`가 실행한다(잠금은 `DocEngine::exec_format`이 거른다).
        return format::exec_plain(core, journal, cmd);
    }
    if table::is_table_cmd(cmd) {
        // 칸 안 새 표(`TableCreate.at`이 칸 자리)도 칸 명령이 아니다(다시 하기가 여기로 온다, M3e T7).
        return table::exec_table(core, journal, cmd).map(|(a, _)| a);
    }
    if zone_make::is_arrange(cmd) {
        // 다시 하기만 여기로 온다(처음은 `DocEngine::arrange`).
        return Ok(zone_make::exec(core, journal, cmd)?.unwrap_or_else(|| noop(cmd)));
    }
    if note_make::is_note_cmd(cmd) {
        // 이것도 다시 하기만 온다(처음은 `DocEngine::change_note`).
        return note_make::exec(core, journal, cmd);
    }
    if matches!(cmd, EditCmd::AddMemo { .. }) {
        return memo_make::exec(core, journal, cmd);
    }
    if memo_change::is_change(cmd) {
        return memo_change::exec(core, journal, cmd);
    }
    if anchor::is_anchor(cmd) {
        return anchor::exec(core, journal, cmd);
    }
    seam::following(core, journal, cmd, |core, journal| {
        slot::keeping(core, journal, cmd, |core, journal| match joined_or_split(cmd) {
            Some((near, span)) => keeping_space_marks(core, near, span, |core| exec_text(core, journal, cmd)),
            None => exec_text(core, journal, cmd),
        })
    })
}

/// 문단을 나누거나 합칠 수 있는 글 명령이면 그 자리와, 그 그릇에서 닿는 문단들(첫 번호, 끝 번호). 쪽 나누기는 `page_break`가 스스로 지킨다.
fn joined_or_split(cmd: &EditCmd) -> Option<(&TextPos, (u32, u32))> {
    let para = |p: &TextPos| p.cell.last().map_or(p.para, |step| step.para);
    match cmd {
        EditCmd::SplitParagraph { at } => Some((at, (para(at), para(at)))),
        EditCmd::JoinWithPrevious { at } => Some((at, (para(at).checked_sub(1)?, para(at)))),
        EditCmd::DeleteRange { from, to } => Some((from, (para(from), para(to)))),
        EditCmd::ReplaceRange { start, .. } => Some((start, (para(start), para(start)))),
        _ => None,
    }
}

/// 문단의 줄과 그 뒤 문단의 자리를 다시 잰다. 실패하면 로그만 남긴다.
pub(super) fn remeasure(core: &mut DocumentCore, at: &TextPos) {
    if let Err(e) = swap::reflow(core, at) {
        eprintln!("빛글: 줄 다시 재기 실패: {}", e.detail);
    }
}

/// 글 명령을 그 자리(본문·칸·머리말·꼬리말·각주)의 길로 실행한다.
fn exec_there(core: &mut DocumentCore, journal: &mut EditJournal, cmd: &EditCmd) -> Result<Applied, EngineError> {
    if let Some(erase) = swap::erasing_memo(core, cmd)? {
        return Ok(Applied { forward: cmd.clone(), ..exec_text(core, journal, &erase)? });
    }
    if is_cell_cmd(cmd)? {
        return if zone_edit::is_in(core, &start_pos(cmd)) { zone_edit::exec(core, journal, cmd) } else { cell::exec(core, journal, cmd) };
    }
    if is_noop(cmd) {
        return Ok(noop(cmd));
    }
    let s = |p: &TextPos| p.section as usize;
    match cmd {
        EditCmd::InsertText { at: p, text } => {
            let caret = at(p, p.para, p.offset + text.chars().count() as u32);
            touch(core, journal, p.section)?;
            let mark = journal.marked().then(|| marks::typed_at(core, p));
            let seam = journal.seam_for(core, p, None);
            slot::typed(core, p, text, seam.as_ref(), |core| {
                core.insert_text_native(s(p), p.para as usize, p.offset as usize, text).map(drop).map_err(rhwp_err("넣기"))
            })?;
            if let Some(m) = mark {
                marks::settle(core, p, caret.offset - p.offset, m)?;
            }
            Ok(Applied {
                forward: cmd.clone(),
                undo: Undo::Delete { from: p.clone(), to: caret.clone() },
                caret,
            })
        }
        EditCmd::InsertTextAfter { at: p, control, text } => {
            let caret = at(p, p.para, p.offset + text.chars().count() as u32);
            touch(core, journal, p.section)?;
            let seam = journal.seam_for(core, p, Some(*control));
            note_make::put_after(core, p, *control, text, seam.as_ref())?;
            Ok(Applied { forward: cmd.clone(), undo: Undo::Delete { from: p.clone(), to: caret.clone() }, caret })
        }
        EditCmd::DeleteRange { from, to } => {
            let from_len = body_para_len(core, from.section, from.para)?;
            if to.para == from.para + 1 && to.offset == 0 && from.offset == from_len {
                // 문단 경계만 지우면 합치기로 바꿔 실행한다(되돌리기가 정확해지도록). 다시 할 때도 지우기여야 이어 넣을 자리를 안다(`seam.rs`).
                let join = EditCmd::JoinWithPrevious { at: to.clone() };
                return Ok(Applied { forward: cmd.clone(), ..exec_text(core, journal, &join)? });
            }
            let plan = plan_protected_delete(
                &core.document().sections[s(from)].paragraphs,
                (from.para, from.offset),
                (to.para, to.offset),
                false,
            )?;
            let undo = if journal.holds(from) { Undo::Held } else { capture_delete(core, from, to)? };
            touch(core, journal, from.section)?;
            let deleted = match &plan {
                None => pens::along(core, from, to, |core| {
                    core.delete_range_native(
                        s(from),
                        from.para as usize,
                        from.offset as usize,
                        to.para as usize,
                        to.offset as usize,
                        None,
                    )
                })
                    .map(drop)
                    .map_err(|e| (rhwp_err("지우기")(e), false)),
                Some(plan) => delete_protected(core, from, to, plan),
            };
            if let Err((e, changed)) = deleted {
                if let Undo::Fragment { frag, .. } = undo {
                    if changed {
                        restore_after_failure(core, frag);
                    }
                    core.discard_delete_fragment_native(frag);
                }
                return Err(e);
            }
            journal.remove(from.section, from.para, to.para);
            Ok(Applied { forward: cmd.clone(), undo, caret: from.clone() })
        }
        EditCmd::ReplaceRange { start, end, text, .. } => {
            if let Some(done) = swap::exec(core, journal, start, end, text)? {
                return Ok(done);
            }
            let (sec, para) = (s(start), start.para as usize);
            let (a, b) = (start.offset, end.offset);
            // 옛 글·구간은 rhwp를 부르기 전에 잡는다(조각은 쓰지 않는다).
            let paragraph = &core.document().sections[sec].paragraphs[para];
            let old_text = range_text(paragraph, a, b);
            let looks = looks_of(std::slice::from_ref(paragraph), start.para);
            let old_runs = core
                .get_char_shape_runs_native(sec, para, a as usize, b as usize)
                .map_err(rhwp_err("바꿀 글자 모양 구간"))?;
            touch(core, journal, start.section)?;
            erase::replace(core, start, b - a, text, Spread::Refuse).map_err(rhwp_err("바꾸기"))?;
            let caret = at(start, start.para, a + text.chars().count() as u32);
            let old = Piece { text: old_text, runs: old_runs, next_meta: None };
            Ok(Applied {
                forward: cmd.clone(),
                undo: Undo::Unreplace { start: start.clone(), end: caret.clone(), old, looks },
                caret,
            })
        }
        EditCmd::SplitParagraph { at: p } => {
            let look = look_to_split(&core.document().sections[s(p)].paragraphs[p.para as usize], p.para, p.offset);
            touch(core, journal, p.section)?;
            // 원문을 따로 지키는 문서의 표나 그림만 든 문단: 제자리에 있어야 원문의 것으로 남으므로 새 문단을 아래에 만든다.
            let keep = if journal.sourced() && holds_object_only(core, p) { EndKeep::Host } else { EndKeep::Inline };
            split_body(core, p, keep, None, "나누기")?;
            journal.split(p.section, p.para);
            let next = at(p, p.para + 1, 0);
            Ok(Applied { forward: cmd.clone(), undo: Undo::Join { at: next.clone(), look }, caret: next })
        }
        EditCmd::JoinWithPrevious { at: p } => {
            let prev_len = body_para_len(core, p.section, p.para - 1)?;
            let paragraphs = &core.document().sections[s(p)].paragraphs;
            let meta = paragraphs[p.para as usize].capture_meta();
            let caret = at(p, p.para - 1, prev_len);
            // 앞 문단 끝에 개체가 있으면 다시 나눌 때 그 개체가 뒤 문단으로 넘어가고, 뒤 문단의 것 가운데 앞에 남는 것도 있다
            // (`splits_back`). 빈 문단에 표만 든 문단이 붙으면 rhwp는 다시 나눌 때 표를 앞에 두고 뒤에 빈 문단을 만든다. 그럴 때는 조각으로
            // 되돌린다.
            let next = &paragraphs[p.para as usize];
            let bare = prev_len == 0 && next.text.is_empty() && !next.controls.is_empty();
            let undo = if bare || has_control_at_end(&paragraphs[p.para as usize - 1]) || !splits_back(next) {
                let frag = core
                    .capture_delete_range_native(s(p), p.para as usize - 1, p.para as usize)
                    .map_err(rhwp_err("조각 잡기"))?;
                Undo::Fragment { section: p.section, frag }
            } else {
                Undo::Split { at: caret.clone(), meta, looks: looks_of(&paragraphs[p.para as usize - 1..=p.para as usize], p.para - 1) }
            };
            touch(core, journal, p.section)?;
            if let Err(e) = core.merge_paragraph_native(s(p), p.para as usize) {
                discard_undo(core, &undo);
                return Err(rhwp_err("합치기")(e));
            }
            ends::settle(core, &caret);
            journal.join(p.section, p.para);
            Ok(Applied { forward: cmd.clone(), undo, caret })
        }
        // 다시 하기만 여기로 온다(처음은 `DocEngine::exec_page_break`). 할 일이 있던 명령만 기록에 남는다.
        EditCmd::PageBreak { .. } => Ok(super::page_break::exec(core, journal, cmd)?.unwrap_or_else(|| noop(cmd))),
        // 차례는 글 명령들로 풀려 들어온다(`toc.rs`).
        EditCmd::MakeToc { .. } => Err(EngineError::bad_position()),
        EditCmd::SetPageNumber { .. } => Ok(super::page_number::exec(core, journal, cmd)?.unwrap_or_else(|| noop(cmd))),
        EditCmd::SetPage { .. } => Ok(super::page_setup::exec(core, journal, cmd)?.unwrap_or_else(|| noop(cmd))),
        // 만들고 지우는 것은 위에서 갔고, 필드 넣기는 머리말·꼬리말 자리에만 온다.
        EditCmd::MakeZone { .. }
        | EditCmd::DropZone { .. }
        | EditCmd::SplitOddEven { .. }
        | EditCmd::HideOnFirst { .. }
        | EditCmd::InsertZoneField { .. }
        | EditCmd::MakeNote { .. }
        | EditCmd::DropNote { .. }
        | EditCmd::MakeEndnote { .. }
        | EditCmd::DropEndnote { .. }
        | EditCmd::AddMemo { .. }
        | EditCmd::SetMemo { .. }
        | EditCmd::DropMemo { .. }
        | EditCmd::SetLink { .. }
        | EditCmd::AddBookmark { .. }
        | EditCmd::DropBookmark { .. } => Err(EngineError::bad_position()),
        // 그림 명령은 `picture::exec_cmd`가 실행한다(그림 표가 있어야 한다). 여기로 오지 않는다.
        EditCmd::InsertPicture { .. } | EditCmd::InsertBox { .. } | EditCmd::SetPicture { .. } | EditCmd::ShapePicture { .. } | EditCmd::PictureCaption { .. } | EditCmd::SetBox { .. } | EditCmd::DeletePicture { .. } => {
            Err(EngineError::bad_position())
        }
        // 다른 명령으로 풀려 실행되고 기록된다(`DocEngine::exec_paste`, `DocEngine::unfold_rich`). 여기로 오지 않는다.
        EditCmd::PasteFormat { .. } | EditCmd::PasteRich { .. } => Err(EngineError::bad_position()),
        // 모양 명령은 위에서 `format::exec_plain`으로 갔다. 여기로 오지 않는다.
        EditCmd::FormatChars { .. }
        | EditCmd::FormatParas { .. }
        | EditCmd::ApplyStyle { .. }
        | EditCmd::SetBlockKind { .. } => {
            format::exec_plain(core, journal, cmd)
        }
        // 표 명령(M3e)은 `table::exec_table`이 실행한다(지도·되돌리기 틀이 다르다). 여기로 오지 않는다.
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
        | EditCmd::TableAlign { .. }
        | EditCmd::TablePad { .. }
        | EditCmd::TableTitle { .. }
        | EditCmd::TablePaste { .. }
        | EditCmd::TablePasteNew { .. }
        | EditCmd::TableSet { .. }
        | EditCmd::TableCaption { .. }
        | EditCmd::TableMove { .. }
        | EditCmd::TableRowHeight { .. }
        | EditCmd::TableEqualize { .. }
        | EditCmd::TableDelete { .. } => table::exec_table(core, journal, cmd).map(|(a, _)| a),
    }
}

/// 글 명령이 고칠 본문 문단들(구역, 첫 문단, 끝 문단). 칸 안이면 `None`.
fn span_of(cmd: &EditCmd) -> Option<(usize, usize, usize)> {
    let (from, to) = match cmd {
        EditCmd::InsertText { at, .. } | EditCmd::InsertTextAfter { at, .. } | EditCmd::SplitParagraph { at } => (at, at.para),
        EditCmd::JoinWithPrevious { at } => (at, at.para),
        EditCmd::DeleteRange { from, to } => (from, to.para),
        EditCmd::ReplaceRange { start, .. } => (start, start.para),
        _ => return None,
    };
    let back = u32::from(matches!(cmd, EditCmd::JoinWithPrevious { .. }));
    from.cell.is_empty().then(|| Some((from.section as usize, from.para.checked_sub(back)? as usize, to as usize)))?
}

/// 되돌리기가 고칠 본문 문단들. 조각과 사본은 줄 자리까지 되살리므로 뺀다.
fn undo_span(u: &Undo) -> Option<(usize, usize, usize)> {
    let (at, back) = match u {
        Undo::Delete { from: at, .. } | Undo::Reinsert { at, .. } | Undo::Split { at, .. } | Undo::Unreplace { start: at, .. } => (at, 0),
        Undo::Join { at, .. } => (at, 1),
        _ => return None,
    };
    at.cell.is_empty().then(|| Some((at.section as usize, at.para.checked_sub(back)? as usize, at.para as usize)))?
}

/// 글 명령을 실행한다. 글을 넣을 때 rhwp가 지우는 값은 역연산에 실어 둔다.
fn exec_text(core: &mut DocumentCore, journal: &mut EditJournal, cmd: &EditCmd) -> Result<Applied, EngineError> {
    // 문단이 많은 묶음은 조판을 끝으로 미룬다. 그 길로 못 할 명령이면 밀린 조판부터 맞춘다.
    if let Some(done) = quick::exec(core, journal, cmd)? {
        return Ok(done);
    }
    quick::catch_up(core, journal)?;
    let look = match cmd {
        EditCmd::InsertText { at, .. } | EditCmd::InsertTextAfter { at, .. } => look_to_type(core, at),
        _ => None,
    };
    let done = with_below(core, span_of(cmd), |core| exec_there(core, journal, cmd))?;
    let Some(look) = look else { return Ok(done) };
    Ok(Applied { undo: Undo::Typed { undo: Box::new(done.undo), look }, ..done })
}

/// 개체를 지키는 지우기 계획. 범위의 문단들을 첫 문단으로 합친 뒤(합치기는 컨트롤을 차례대로 잇는다)
/// 그 문단에서 `interior` 컨트롤을 지우고 글 `[a, end)`만 지운다.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Protected {
    /// 합친 문단에서 함께 지울 표·그림: (컨트롤 번호, 표인가). 번호 오름차순.
    pub interior: Vec<(usize, bool)>,
    /// 합친 문단에서 지울 글의 끝(스칼라 수).
    pub end: u32,
}

/// 글 지우기가 함께 지우는 개체(rhwp 글자 축 범위 지우기가 지우는 종류).
pub(crate) fn is_object(c: &Control) -> bool {
    matches!(c, Control::Table(_) | Control::Picture(_))
}

/// rhwp `Paragraph::is_split_movable_control`(pub(crate))과 같은 판정.
pub(crate) fn is_split_movable(c: &Control) -> bool {
    matches!(
        c,
        Control::Shape(_)
            | Control::Table(_)
            | Control::Picture(_)
            | Control::Equation(_)
            | Control::Form(_)
            | Control::Footnote(_)
            | Control::Endnote(_)
            | Control::AutoNumber(_)
            | Control::CharOverlap(_)
            | Control::Ruby(_)
    )
}

pub(crate) fn has_fields(p: &Paragraph) -> bool {
    !p.field_ranges.is_empty()
        || !p.orphan_field_ends.is_empty()
        || p.controls.iter().any(|c| matches!(c, Control::Field(_)))
}

fn para_text_len(p: &Paragraph) -> usize {
    p.text.chars().count()
}

/// 컨트롤마다 글 위치(없으면 글 끝).
pub(crate) fn positions_of(p: &Paragraph) -> Vec<usize> {
    let pos = p.control_text_positions();
    let len = para_text_len(p);
    (0..p.controls.len()).map(|i| pos.get(i).copied().unwrap_or(len)).collect()
}

/// 글 끝에서 나눌 때 끝에 붙은 개체 가운데 앞 문단에 남길 것.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum EndKeep {
    /// 남기지 않는다: 나누는 자리에 있는 것은 모두 뒤 문단 것이다(합치기·지우기 되돌리기).
    Nothing,
    /// 각주와 글자처럼 놓인 개체만 남긴다(Enter). 떠 있는 개체는 새 문단으로 간다. 다만 떠 있는 개체 뒤에 각주가 오면
    /// 둘 사이를 rhwp가 나누지 못해 떠 있는 개체도 함께 남는다.
    Inline,
    /// 모두 남긴다(쪽 나누기: 새 쪽으로 넘기지 않는다).
    All,
    /// 글이 없는 문단이어도 모두 남긴다(그 아래에 빈 문단이 생긴다).
    Host,
}

/// 글 없이 표나 그림만 든 본문 문단인가.
fn holds_object_only(core: &DocumentCore, at: &TextPos) -> bool {
    let para = core.document().sections.get(at.section as usize).and_then(|s| s.paragraphs.get(at.para as usize));
    para.is_some_and(|p| p.text.is_empty() && p.controls.iter().any(|c| matches!(c, Control::Table(_) | Control::Picture(_))))
}

/// 글 자리(`TextPos.offset`)를 rhwp가 문단을 나눌 때 받는 칸 자리로 바꾼다. rhwp는 글자와 "칸을 차지하는" 컨트롤을
/// 하나씩 센다. 그 규칙은 `Paragraph::occupies_split_slot`(0.9.2 model/paragraph.rs:843)인데 `pub(crate)`라 부를 수 없다.
/// 그 함수가 하는 일이 공개된 `Control::is_logical_inline` 한 줄이라 같은 것을 부른다(글자처럼 놓인 개체·각주·미주·글자
/// 겹침·덧말. 떠 있는 개체·필드·책갈피·자동 번호·구역 정의는 세지 않는다). rhwp 판을 올리면 다시 견준다.
/// 자리에 딱 놓인 개체는 뒤 글과 함께 간다(넣은 글도 그 앞에 들어간다). 글 끝만 `keep`을 따른다.
pub(crate) fn split_slot(p: &Paragraph, offset: u32, keep: EndKeep) -> usize {
    let (offset, len) = (offset as usize, para_text_len(p));
    let at_end = offset >= len && len > 0;
    if keep == EndKeep::Host || (at_end && keep == EndKeep::All) {
        return len + p.controls.len() + 1;
    }
    let stays = |at: usize| at < offset || (at_end && keep == EndKeep::Inline);
    let before = positions_of(p)
        .into_iter()
        .zip(&p.controls)
        .filter(|&(at, c)| c.is_logical_inline() && stays(at))
        .count();
    offset + before
}

/// 고칠 문단들(`first..=last`)이나 그 바로 뒤가 줄 배치 없이 받은 문단일 때, 고친 뒤의 줄 자리를 바로잡을 셈.
///
/// 빛글이 스타일을 바꿔 저장한 문단은 줄 배치가 없다(한/글이 열 때 스스로 잰다). rhwp(`recalculate_section_vpos`)는 그런 문단 곁에서 두
/// 가지를 틀린다.
/// - 문단을 나누거나 합치면 뒤 문단을 그만큼 미는데, 바로 뒤가 줄 없는 문단이면 '고치기 전의 끝'을 새 문단의 빈 자리값이나 합친 뒤의
///   끝에서 읽는다. Enter를 칠 때마다 그 아래가 점점 벌어지고 지워도 돌아오지 않는다.
/// - 줄 없는 문단을 고치면 새로 잰 줄이 세로 자리 0에서 시작한다. 0은 '쪽의 처음'이라는 뜻이라 쪽이 갈린다. 줄 없는 문단의 바로 뒤
///   문단을 고치면 그 높이만큼 위로 올라간다.
///
/// 그래서 고치기 전의 자리를 적어 두었다가, 고친 문단은 있던 자리로 옮기고 뒤 문단은 rhwp의 이어 밀기(`format::carry_vpos`)를 바르게 다시
/// 한다. 줄 없는 문단이 있던 자리는 앞뒤 문단의 줄 사이를 그 수로 나누어 짐작한다.
struct Below {
    first: usize,
    /// 첫 문단이 있던 자리.
    top: Top,
    end: Option<i32>,
    lines: Vec<Vec<i32>>,
}

#[derive(Clone, Copy)]
struct Top {
    y: i32,
    /// 앞에 이어진 줄 없는 문단의 수. 자리를 짐작할 뒤 문단이 없었을 때만 그 수만큼 더 내린다.
    blind: i32,
}

impl Below {
    fn of(core: &DocumentCore, s: usize, first: usize, last: usize) -> Option<Below> {
        let paras = core.document().sections.get(s)?.paragraphs.as_slice();
        if !near_bare(paras, first, last) {
            return None;
        }
        // 받은 줄이 하나도 없는 구역이면 rhwp가 위에서부터 차례로 놓는다. 여기서 잰 줄에 기대어 자리를 적으면 그 차례가 어긋난다.
        let received = |l: &LineSeg| l.tag & LineSeg::TAG_IMPLEMENTATION_PROPERTY == 0;
        if !paras.iter().flat_map(|p| &p.line_segs).any(received) {
            return None;
        }
        // 줄 없는 문단 `i`의 (위, 아래). 뒤 문단이 새 쪽의 처음이거나 없으면 아래를 모른다.
        let place = |i: usize| {
            let above = paras[..i].iter().rposition(|p| !p.line_segs.is_empty());
            let from = above.and_then(|a| super::format::seg_end(&paras[a])).unwrap_or(0);
            let (before, below) = (i - above.map_or(0, |a| a + 1), paras[i..].iter().position(|p| !p.line_segs.is_empty()));
            let room = below.and_then(|b| Some((b, paras[i + b].line_segs.first()?.vertical_pos.checked_sub(from)?))).filter(|(_, h)| *h > 0);
            match room {
                Some((b, h)) => {
                    let part = |n: usize| from + (i64::from(h) * n as i64 / (before + b) as i64) as i32;
                    (Top { y: part(before), blind: 0 }, Some(part(before + 1)))
                }
                None => (Top { y: from, blind: before as i32 }, None),
            }
        };
        let top = paras.get(first)?.line_segs.first().map_or_else(|| place(first).0, |l| Top { y: l.vertical_pos, blind: 0 });
        let end = super::format::seg_end(paras.get(last)?).or_else(|| place(last).1);
        let lines = paras.get(last + 1..)?.iter().map(|p| p.line_segs.iter().map(|l| l.vertical_pos).collect()).collect();
        Some(Below { first, top, end, lines })
    }

    fn follow(&self, core: &mut DocumentCore, s: usize) {
        let Some(paras) = core.document_mut().sections.get_mut(s).map(|s| &mut s.paragraphs) else { return };
        let Some(tail) = paras.len().checked_sub(self.lines.len()).filter(|t| *t > self.first) else { return };
        let (made, rest) = paras.split_at_mut(tail);
        // 그림 옆의 글이면 rhwp가 뒤 문단의 줄까지 새로 재고 그 높이만큼 민다. 그 자리는 그림 옆을 맞추는 쪽(`band`)이 본다.
        if rest.iter().zip(&self.lines).any(|(p, was)| p.line_segs.len() != was.len()) {
            return;
        }
        let made = &mut made[self.first..];
        if let Some(l) = made[0].line_segs.first() {
            let Top { y, blind } = self.top;
            let by = y.saturating_add(blind.saturating_mul(super::format::seg_advance(l))).saturating_sub(l.vertical_pos);
            made.iter_mut().flat_map(|p| &mut p.line_segs).for_each(|l| l.vertical_pos = l.vertical_pos.saturating_add(by));
        }
        let Some((now, end)) = made.last().and_then(super::format::seg_end).zip(self.end) else { return };
        for (p, was) in rest.iter_mut().zip(&self.lines) {
            p.line_segs.iter_mut().zip(was).for_each(|(l, y)| l.vertical_pos = *y);
        }
        super::format::carry_vpos(rest, now, Some(end), now.saturating_sub(end));
    }
}

/// 문단들(`first..=last`)이나 그 바로 앞뒤에 줄 없는 문단이 있는가.
fn near_bare(paras: &[Paragraph], first: usize, last: usize) -> bool {
    [first.wrapping_sub(1), first, last, last + 1].into_iter().any(|i| paras.get(i).is_some_and(|p| p.line_segs.is_empty()))
}

/// 조합 중인 글을 넣기 전의 줄: 그 문단의 것과 뒤 문단들의 자리. 줄 없는 문단이 가까이 있을 때만 든다([`Below`]). 임시 글을 지우며 되돌려
/// 놓지 않으면 줄이 없던 문단에 줄이 남아, 조합을 끝내고 넣는 글이 엉뚱한 자리에 놓인다.
#[derive(Debug, Clone)]
pub(super) struct Rest {
    at: (usize, usize),
    own: Vec<LineSeg>,
    below: Vec<Vec<i32>>,
}

impl Rest {
    pub(super) fn of(core: &DocumentCore, at: &TextPos) -> Option<Rest> {
        let (s, p) = (at.section as usize, at.para as usize);
        let paras = core.document().sections.get(s)?.paragraphs.as_slice();
        if !at.cell.is_empty() || !near_bare(paras, p, p) {
            return None;
        }
        let below = paras.get(p + 1..)?.iter().map(|p| p.line_segs.iter().map(|l| l.vertical_pos).collect()).collect();
        Some(Rest { at: (s, p), own: paras.get(p)?.line_segs.clone(), below })
    }

    pub(super) fn put(&self, core: &mut DocumentCore) -> Result<(), EngineError> {
        let (s, p) = self.at;
        let paras = core.document_mut().sections.get_mut(s).and_then(|s| s.paragraphs.get_mut(p..)).ok_or_else(EngineError::bad_position)?;
        let (own, below) = paras.split_first_mut().ok_or_else(EngineError::bad_position)?;
        own.line_segs.clone_from(&self.own);
        for (p, was) in below.iter_mut().zip(&self.below) {
            p.line_segs.iter_mut().zip(was).for_each(|(l, y)| l.vertical_pos = *y);
        }
        core.refresh_section_native(s).map_err(rhwp_err("조합 지우기: 다시 맞추기"))
    }
}

/// 본문 문단 `at`에 글을 넣는 일 `f`를 하고 줄 자리를 바로잡는다. 칸이면 하기만 한다.
pub(super) fn with_below_at<T, E>(core: &mut DocumentCore, at: &TextPos, f: impl FnOnce(&mut DocumentCore) -> Result<T, E>) -> Result<T, E> {
    let (s, p) = (at.section as usize, at.para as usize);
    with_below(core, at.cell.is_empty().then_some((s, p, p)), f)
}

/// 본문 문단 `span`(구역, 첫 문단, 끝 문단)을 고치는 일 `f`를 하고 줄 자리를 바로잡는다([`Below`]).
fn with_below<T, E>(
    core: &mut DocumentCore,
    span: Option<(usize, usize, usize)>,
    f: impl FnOnce(&mut DocumentCore) -> Result<T, E>,
) -> Result<T, E> {
    let below = span.and_then(|(s, first, last)| Some((s, Below::of(core, s, first, last)?)));
    let done = f(core)?;
    if let Some((s, below)) = below {
        below.follow(core, s);
    }
    Ok(done)
}

/// 본문 문단을 글 자리 `at`에서 나눈다.
pub(crate) fn split_body(
    core: &mut DocumentCore,
    at: &TextPos,
    keep: EndKeep,
    meta: Option<ParaMeta>,
    what: &'static str,
) -> Result<(), EngineError> {
    let (s, p) = (at.section as usize, at.para as usize);
    let para = core.document().sections.get(s).and_then(|s| s.paragraphs.get(p)).ok_or_else(EngineError::bad_position)?;
    let slot = split_slot(para, at.offset, keep);
    left_marks::carrying(core, at, keep, |core| core.split_paragraph_native(s, p, slot, meta).map(drop).map_err(rhwp_err(what)))
}

/// 문단 글 끝 자리에 컨트롤이 있는가(나누면 그 컨트롤이 뒤 문단으로 넘어간다).
pub(crate) fn has_control_at_end(p: &Paragraph) -> bool {
    let len = para_text_len(p);
    positions_of(p).contains(&len)
}

fn unsupported_boundary() -> EngineError {
    EngineError::edit_failed("개체가 붙은 경계를 지키며 지울 수 없는 범위(필드·같은 자리의 여러 개체·사이 문단의 다른 개체)")
}

/// 범위 `[(p1,a), (p2,b))`(컨테이너 문단들 `paras` 기준)를 rhwp 글자 축 범위 지우기로 지우면 경계의
/// 표·그림(`p1`의 a 자리, `p2`의 b 자리)이 지워지는가. 지워지지 않으면 `None`(지금처럼 rhwp로 지운다).
/// 지워지면 경계를 지키는 계획을 돌려주고, 계획대로 할 수 없으면 `EDIT_FAILED`(문서를 바꾸기 전).
///
/// rhwp 규칙(text_editing.rs `delete_paragraph_boundary`·`delete_cell_range`): 첫 문단은 `a <= at`
/// (한 문단이면 `at < b`도), 끝 문단은 `at < b` 또는 (`at == b`이고 b가 문단 끝)인 표·그림을 지운다.
/// 계획의 안쪽 = 첫 문단 `a < at`(한 문단이면 `at < b`도), 사이 문단 전부, 끝 문단 `at < b`.
/// 거절 조건은 rhwp가 같은 선택을 거절하는 조건(`boundary_controls_to_delete`,
/// `cell_boundary_has_objects`)을 안쪽 선택에 그대로 적용하고, 사이 문단에 표·그림 말고 다른
/// 컨트롤이나 필드·범위 표지가 있으면 거절한다(합치기로 풀어 쓰면 rhwp와 달리 남기 때문).
pub(crate) fn plan_protected_delete(
    paras: &[Paragraph],
    (p1, a): (u32, u32),
    (p2, b): (u32, u32),
    in_cell: bool,
) -> Result<Option<Protected>, EngineError> {
    let (p1, a, p2, b) = (p1 as usize, a as usize, p2 as usize, b as usize);
    let (Some(first), Some(last)) = (paras.get(p1), paras.get(p2)) else {
        return Err(EngineError::bad_position());
    };
    let object_at = |p: &Paragraph, at: usize| {
        p.controls.iter().zip(positions_of(p)).any(|(c, pos)| is_object(c) && pos == at)
    };
    let threatened = object_at(first, a) || (b >= para_text_len(last) && object_at(last, b));
    if !threatened && !(p1 == p2 && !in_cell && refused_at_edges(first, a, b)) {
        return Ok(None);
    }
    let mut interior = Vec::new();
    let mut base = 0usize;
    let mut end = b;
    for (p, para) in paras.iter().enumerate().take(p2 + 1).skip(p1) {
        let positions = positions_of(para);
        let middle = p != p1 && p != p2;
        let mut selected = Vec::new();
        for (i, (c, &at)) in para.controls.iter().zip(&positions).enumerate() {
            let inside = match (p == p1, p == p2) {
                (true, true) => a < at && at < b,
                (true, false) => a < at,
                (false, true) => at < b,
                (false, false) => true,
            };
            if !inside {
                continue;
            }
            if middle && !is_object(c) {
                return Err(unsupported_boundary());
            }
            if is_object(c) {
                interior.push((base + i, matches!(c, Control::Table(_))));
            }
            selected.push(i);
        }
        if middle {
            if has_fields(para) || !para.range_tags.is_empty() || !para.markpen_marks.is_empty() {
                return Err(unsupported_boundary());
            }
        } else if !selection_supported(para, &positions, &selected, in_cell) {
            return Err(unsupported_boundary());
        }
        base += para.controls.len();
        if p < p2 {
            end += para_text_len(para);
        }
    }
    Ok(Some(Protected { interior, end: end as u32 }))
}

/// 한 문단의 `[a, b)`를 rhwp 범위 지우기가 경계에 붙은 개체 때문에 거절하는가. rhwp는 경계의 각주 번호까지 지울 것으로 세고, 문단에 필드가
/// 있거나 그 자리에 개체가 둘이면 거절한다. 번호는 지울 글 밖에 있으니 글만 지우면 된다(`가¹[이박]나`의 이박, `가¹¹`의 가).
fn refused_at_edges(p: &Paragraph, a: usize, b: usize) -> bool {
    let at_edges = p.controls.iter().zip(positions_of(p)).filter(|(c, at)| is_split_movable(c) && (*at == a || (*at == b && b >= para_text_len(p))));
    let spots: Vec<usize> = at_edges.map(|x| x.1).collect();
    !spots.is_empty() && has_fields(p) || spots.windows(2).any(|w| w[0] == w[1])
}

/// rhwp가 같은 선택을 받아들이는가(본문 `boundary_controls_to_delete`, 칸 `cell_boundary_has_objects`).
fn selection_supported(
    para: &Paragraph,
    positions: &[usize],
    selected: &[usize],
    in_cell: bool,
) -> bool {
    let shares_position = |i: usize| {
        para.controls.iter().enumerate().any(|(other, c)| {
            other != i && is_split_movable(c) && positions[other] == positions[i]
        })
    };
    if in_cell {
        let selected: Vec<usize> = selected
            .iter()
            .copied()
            .filter(|&i| {
                !matches!(
                    para.controls[i],
                    Control::SectionDef(_) | Control::ColumnDef(_) | Control::Field(_)
                )
            })
            .collect();
        if !selected.iter().any(|&i| is_object(&para.controls[i])) {
            return true;
        }
        if !para.range_tags.is_empty() || !para.markpen_marks.is_empty() || has_fields(para) {
            return false;
        }
        return selected.iter().all(|&i| is_object(&para.controls[i]) && !shares_position(i));
    }
    let selected: Vec<usize> =
        selected.iter().copied().filter(|&i| is_split_movable(&para.controls[i])).collect();
    if selected.is_empty() {
        return true;
    }
    if has_fields(para) {
        return false;
    }
    selected.iter().all(|&i| {
        matches!(
            para.controls[i],
            Control::Table(_)
                | Control::Picture(_)
                | Control::Shape(_)
                | Control::Equation(_)
                | Control::Footnote(_)
                | Control::Endnote(_)
                | Control::Form(_)
        ) && !shares_position(i)
    })
}

/// 본문에서 계획대로 지운다: 문단 합치기 → 안쪽 표·그림 지우기 → 글만 지우기.
/// 실패하면 오류와, 그 전에 문서를 바꿨는지를 돌려준다.
fn delete_protected(
    core: &mut DocumentCore,
    from: &TextPos,
    to: &TextPos,
    plan: &Protected,
) -> Result<(), (EngineError, bool)> {
    let (s, p) = (from.section as usize, from.para as usize);
    let mut changed = false;
    for _ in from.para..to.para {
        core.merge_paragraph_native(s, p + 1).map_err(|e| (rhwp_err("지우기: 합치기")(e), changed))?;
        changed = true;
    }
    ends::settle(core, from);
    for &(i, _) in plan.interior.iter().rev() {
        cut_slot::cut_at(core, from, i, |core| core.delete_control_native(s, p, i).map_err(rhwp_err("지우기: 개체"))).map_err(|e| (e, changed))?;
        changed = true;
    }
    if plan.end > from.offset {
        let end = TextPos { offset: plan.end, ..from.clone() };
        pens::along(core, from, &end, |core| erase::delete(core, from, plan.end - from.offset, Spread::Refuse))
            .map_err(|e| (rhwp_err("지우기: 글")(e), changed))?;
    }
    Ok(())
}

/// 개체를 지키는 지우기가 중간에 실패했을 때 잡아 둔 조각으로 문단들을 되살린다(되살리지 못하면 로그만).
pub(crate) fn restore_after_failure(core: &mut DocumentCore, frag: u32) {
    if let Err(e) = core.restore_delete_fragment_native(frag) {
        eprintln!("빛글: 실패한 지우기 되살리기 실패: {e}");
    }
}

/// 지우기 전에 역연산을 잡는다. 범위 문단에 컨트롤이 하나라도 있으면 문단 조각, 아니면 글·글자 모양 구간.
fn capture_delete(core: &mut DocumentCore, from: &TextPos, to: &TextPos) -> Result<Undo, EngineError> {
    let sec = from.section as usize;
    let paragraphs = &core.document().sections[sec].paragraphs;
    if paragraphs[from.para as usize..=to.para as usize].iter().any(needs_fragment) {
        let frag = core
            .capture_delete_range_native(sec, from.para as usize, to.para as usize)
            .map_err(rhwp_err("조각 잡기"))?;
        return Ok(Undo::Fragment { section: from.section, frag });
    }
    let mut pieces = Vec::with_capacity((to.para - from.para + 1) as usize);
    for p in from.para..=to.para {
        let len = body_para_len(core, from.section, p)?;
        let start = if p == from.para { from.offset } else { 0 };
        let end = if p == to.para { to.offset } else { len };
        let (text, runs) = if start == end {
            (String::new(), "[]".to_string())
        } else {
            let text = core
                .get_text_range_native(sec, p as usize, start as usize, (end - start) as usize)
                .map_err(rhwp_err("지울 글"))?;
            let runs = core
                .get_char_shape_runs_native(sec, p as usize, start as usize, end as usize)
                .map_err(rhwp_err("글자 모양 구간"))?;
            (text, runs)
        };
        let next_meta = (p < to.para)
            .then(|| core.document().sections[sec].paragraphs[(p + 1) as usize].capture_meta());
        pieces.push(Piece { text, runs, next_meta });
    }
    let looks = looks_of(&core.document().sections[sec].paragraphs[from.para as usize..=to.para as usize], from.para);
    Ok(Undo::Reinsert { at: from.clone(), pieces, looks })
}

/// 역연산의 기준 위치(본문·칸 가르기에 쓴다). 조각은 늘 본문 길로 되돌린다.
fn undo_pos(u: &Undo) -> Option<&TextPos> {
    match u {
        Undo::Delete { from, .. } => Some(from),
        Undo::Reinsert { at, .. } | Undo::Join { at, .. } | Undo::Split { at, .. } => Some(at),
        Undo::Unreplace { start, .. } => Some(start),
        Undo::Restyle { saves } => saves.first().map(|s| &s.at),
        // 본문과 칸을 `swap.rs`가 함께 되돌린다. `Typed`는 품은 것을 되돌릴 때 가른다.
        Undo::Paragraph { .. } | Undo::Typed { .. } => None,
        Undo::Fragment { .. } | Undo::PicRestore { .. } | Undo::Snapshot { .. } | Undo::Paras(_) | Undo::Held => None,
    }
}

/// `older` 바로 뒤의 명령을 되돌리는 `u`를 건너뛰어도 되는가: 둘 다 같은 머리말·꼬리말·각주의 사본이면 더 오래된 것이 덮어쓴다.
/// 이어 친 글은 글자마다 사본이 있는데, 되살릴 때마다 구역 전체를 다시 조판하지 않게 한다. 갈무리를 함께 쓰는 모양 명령들도 그렇다.
/// `Held`는 앞의 것이 덮어쓴다.
pub(crate) fn overwritten(u: &Undo, older: &Undo) -> bool {
    match (u, older) {
        (Undo::Held, _) => true,
        (Undo::Paras(a), Undo::Paras(b)) => a.at() == b.at(),
        (Undo::Restyle { saves }, Undo::Restyle { saves: older }) => saves.shares(older),
        _ => false,
    }
}

/// 한 요청에서 한 일들을 거꾸로 되돌린다. 실패하면 거기서 멈춘다.
pub(crate) fn undo_all(core: &mut DocumentCore, journal: &mut EditJournal, done: &[Applied]) -> Result<(), EngineError> {
    for (i, a) in done.iter().enumerate().rev() {
        if i == 0 || !overwritten(&a.undo, &done[i - 1].undo) {
            exec_undo(core, journal, &a.undo)?;
        }
    }
    Ok(())
}

/// 역연산 하나를 실행하고 그 뒤 커서를 돌려준다(Delete → from, Reinsert → 되살린 글 끝,
/// Join → 합친 자리, Split → 나눈 자리, Fragment → 되살린 첫 문단 처음, Unreplace → 옛 글 끝).
///
/// 편집 지도는 할 수 있는 만큼만 따라간다: Reinsert가 다시 만든 문단과 Fragment가 되살린 문단은
/// 원본 번호를 모르므로(None이거나 그대로) 되돌리기(T5)·실패 되돌리기(`apply`)는 이것을 부른 뒤
/// 미리 떠 둔 `JournalSnapshot`으로 지도를 되돌려야 한다.
pub(crate) fn exec_undo(
    core: &mut DocumentCore,
    journal: &mut EditJournal,
    u: &Undo,
) -> Result<TextPos, EngineError> {
    format::close(core, journal)?;
    if matches!(u, Undo::PicRestore { .. }) {
        return picture::exec_undo(core, journal, u);
    }
    if let Undo::Restyle { saves } = u {
        // 본문·칸 모두 `format.rs`가 되살린다.
        return format::undo_restyle(core, journal, saves);
    }
    if let Undo::Typed { undo, look } = u {
        // 어느 줄이 바뀌는지는 품은 것이 안다.
        let at = exec_undo(core, journal, undo)?;
        put_looks(core, &at, std::slice::from_ref(look))?;
        return Ok(at);
    }
    if undo_pos(u).is_some_and(|p| !p.cell.is_empty()) {
        return cell::exec_undo(core, journal, u);
    }
    with_below(core, undo_span(u), |core| undo_there(core, journal, u))
}

/// 본문의 글 역연산.
fn undo_there(core: &mut DocumentCore, journal: &mut EditJournal, u: &Undo) -> Result<TextPos, EngineError> {
    match u {
        Undo::Delete { from, to } => {
            if from == to {
                return Ok(from.clone());
            }
            // 넣은 글만 지운다(같은 자리의 개체는 남긴다). 넣기는 한 문단 안이다.
            if from.para != to.para || to.offset < from.offset {
                return Err(EngineError::edit_failed("되돌리기: 넣은 글 범위가 한 문단이 아님"));
            }
            touch(core, journal, from.section)?;
            let n = to.offset - from.offset;
            erase::taking_back(core, from, n, |core| erase::delete(core, from, n, Spread::Allow)).map_err(rhwp_err("되돌리기: 지우기"))?;
            Ok(from.clone())
        }
        Undo::Reinsert { at: start, pieces, looks } => {
            let sec = start.section as usize;
            touch(core, journal, start.section)?;
            let mut cur = start.clone();
            for piece in pieces {
                let n = piece.text.chars().count() as u32;
                if n > 0 {
                    let put = |core: &mut DocumentCore| {
                        core.insert_text_native(sec, cur.para as usize, cur.offset as usize, &piece.text).map(drop).map_err(rhwp_err("되돌리기: 넣기"))
                    };
                    if far_ends::once(core, &cur, &piece.text, put)? {
                        swap::reflow(core, &cur)?;
                    }
                    core.set_char_shape_runs_native(
                        sec,
                        cur.para as usize,
                        cur.offset as usize,
                        (cur.offset + n) as usize,
                        &piece.runs,
                    )
                    .map_err(rhwp_err("되돌리기: 글자 모양"))?;
                    cur.offset += n;
                }
                if let Some(meta) = &piece.next_meta {
                    split_body(core, &cur, EndKeep::Nothing, Some(meta.clone()), "되돌리기: 나누기")?;
                    journal.split(cur.section, cur.para);
                    cur = at(&cur, cur.para + 1, 0);
                }
            }
            put_looks(core, start, looks)?;
            Ok(cur)
        }
        Undo::Join { at: p, look } => {
            let prev_len = body_para_len(core, p.section, p.para - 1)?;
            touch(core, journal, p.section)?;
            core.merge_paragraph_native(p.section as usize, p.para as usize)
                .map_err(rhwp_err("되돌리기: 합치기"))?;
            journal.join(p.section, p.para);
            let joined = at(p, p.para - 1, prev_len);
            ends::settle(core, &joined);
            put_joined(core, &joined, look)?;
            Ok(joined)
        }
        Undo::Split { at: p, meta, looks } => {
            touch(core, journal, p.section)?;
            split_body(core, p, EndKeep::Nothing, Some(meta.clone()), "되돌리기: 나누기")?;
            journal.split(p.section, p.para);
            put_looks(core, p, looks)?;
            Ok(p.clone())
        }
        Undo::Unreplace { start, end, old, looks } => {
            let (sec, para) = (start.section as usize, start.para as usize);
            if end.para != start.para || end.offset < start.offset {
                return Err(EngineError::edit_failed("되돌리기: 바꾼 글 범위가 한 문단이 아님"));
            }
            let n = old.text.chars().count() as u32;
            touch(core, journal, start.section)?;
            // 새 글을 옛 글로 바꾼 뒤(메모 범위도 바꾸기 규칙대로 따라간다) 옛 구간을 그대로 입힌다.
            erase::replace(core, start, end.offset - start.offset, &old.text, Spread::Allow).map_err(rhwp_err("되돌리기: 바꾸기"))?;
            let shaped = !core.document().sections[sec].paragraphs[para].char_shapes.is_empty();
            if n > 0 && shaped {
                core.set_char_shape_runs_native(
                    sec,
                    para,
                    start.offset as usize,
                    (start.offset + n) as usize,
                    &old.runs,
                )
                .map_err(rhwp_err("되돌리기: 글자 모양"))?;
            }
            put_looks(core, start, looks)?;
            Ok(at(start, start.para, start.offset + n))
        }
        Undo::Fragment { section, frag } => {
            let json = core
                .restore_delete_fragment_native(*frag)
                .map_err(rhwp_err("되돌리기: 조각"))?;
            // 결과 JSON의 paraIdx만 커서에 쓴다(없으면 구역 처음).
            let para = serde_json::from_str::<serde_json::Value>(&json)
                .ok()
                .and_then(|v| v.get("paraIdx").and_then(|p| p.as_u64()))
                .unwrap_or(0) as u32;
            Ok(TextPos { section: *section, para, offset: 0, cell: Vec::new() })
        }
        // 앞의 조각이 되살린다. 돌려주는 자리는 쓰이지 않는다.
        Undo::Held => Ok(TextPos { section: 0, para: 0, offset: 0, cell: Vec::new() }),
        Undo::Paragraph { .. } => swap::restore(core, journal, u),
        // 위에서 따로 갔다.
        Undo::PicRestore { .. } | Undo::Restyle { .. } | Undo::Typed { .. } => Err(EngineError::edit_failed("되돌리기: 갈래")),
        Undo::Paras(save) => {
            touch(core, journal, save.at().section)?;
            save.put(core)?;
            Ok(save.at().clone())
        }
        Undo::Snapshot { id, journal: before } => {
            // 문서를 통째로 되살린다. 커서는 부르는 쪽이 정한다(기록은 묶음의 `caret_before`).
            core.restore_snapshot_native(*id).map_err(rhwp_err("되돌리기: 표 명령 전 사본"))?;
            journal.restore(before);
            core.discard_snapshot_native(*id);
            Ok(TextPos { section: before.sections().next().unwrap_or(0), para: 0, offset: 0, cell: Vec::new() })
        }
    }
}

/// 역연산이 들고 있는 rhwp 문단 조각을 버린다(기록에서 빠질 때 불러야 메모리가 풀린다).
pub(crate) fn discard_undo(core: &mut DocumentCore, u: &Undo) {
    match u {
        Undo::Fragment { frag, .. } | Undo::PicRestore { frag, .. } => core.discard_delete_fragment_native(*frag),
        Undo::Snapshot { id, .. } => core.discard_snapshot_native(*id),
        _ => {}
    }
}

// ---- 시험용 보기(testkit) ----

/// 시험용: 마지막 `apply`가 실행한 명령과 역연산의 모양.
#[cfg(feature = "testkit")]
#[doc(hidden)]
#[derive(Debug, Clone, PartialEq)]
pub struct AppliedView {
    pub forward: EditCmd,
    pub undo: UndoView,
    pub caret: TextPos,
}

#[cfg(feature = "testkit")]
#[doc(hidden)]
#[derive(Debug, Clone, PartialEq)]
pub enum UndoView {
    Delete { from: TextPos, to: TextPos },
    Reinsert { at: TextPos, pieces: Vec<PieceView> },
    Join { at: TextPos },
    Split { at: TextPos },
    Fragment { section: u32 },
    Unreplace { start: TextPos, end: TextPos, old: PieceView },
    PicRemove { target: PicRef },
    /// 모양 명령 되돌리기: 잡아 둔 문단들의 처음 자리.
    Restyle { paras: Vec<TextPos> },
    /// 표 명령 되돌리기 중 문서 사본(M3e).
    Snapshot,
    /// 개체 곁의 글을 바꾸기 전 문단의 사본.
    Paragraph { at: TextPos },
    /// 머리말·꼬리말·각주의 문단 목록 사본(N5·N6).
    Paras { at: TextPos },
    /// 같은 요청의 앞 명령의 것이 되돌린다.
    Held,
}

#[cfg(feature = "testkit")]
#[doc(hidden)]
#[derive(Debug, Clone, PartialEq)]
pub struct PieceView {
    pub text: String,
    pub runs: String,
    pub next_meta: bool,
}

#[cfg(feature = "testkit")]
impl Applied {
    pub(crate) fn view(&self) -> AppliedView {
        let undo = match &self.undo {
            Undo::Typed { undo, .. } => Applied { undo: Undo::clone(undo), ..self.clone() }.view().undo,
            Undo::Delete { from, to } => UndoView::Delete { from: from.clone(), to: to.clone() },
            Undo::Reinsert { at, pieces, .. } => UndoView::Reinsert {
                at: at.clone(),
                pieces: pieces
                    .iter()
                    .map(|p| PieceView {
                        text: p.text.clone(),
                        runs: p.runs.clone(),
                        next_meta: p.next_meta.is_some(),
                    })
                    .collect(),
            },
            Undo::Join { at, .. } => UndoView::Join { at: at.clone() },
            Undo::Split { at, .. } => UndoView::Split { at: at.clone() },
            Undo::Fragment { section, .. } => UndoView::Fragment { section: *section },
            Undo::Unreplace { start, end, old, .. } => UndoView::Unreplace {
                start: start.clone(),
                end: end.clone(),
                old: PieceView { text: old.text.clone(), runs: old.runs.clone(), next_meta: false },
            },
            Undo::PicRestore { inserted: Some(target), .. } => UndoView::PicRemove { target: target.clone() },
            Undo::PicRestore { section, inserted: None, .. } => UndoView::Fragment { section: *section },
            Undo::Restyle { saves } => UndoView::Restyle { paras: saves.iter().map(|s| s.at.clone()).collect() },
            Undo::Snapshot { .. } => UndoView::Snapshot,
            Undo::Paragraph { at, .. } => UndoView::Paragraph { at: at.clone() },
            Undo::Paras(save) => UndoView::Paras { at: save.at().clone() },
            Undo::Held => UndoView::Held,
        };
        AppliedView { forward: self.forward.clone(), undo, caret: self.caret.clone() }
    }
}
