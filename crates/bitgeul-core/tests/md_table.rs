//! 마크다운 표(최상위 표)를 진짜 표로 보이고 고치고 저장하기. 고친 칸의 바이트만 바뀐다.
//! `cargo test -p bitgeul-core --all-features --test md_table`

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use bitgeul_core::clock::ManualClock;
use bitgeul_core::config::{CoreConfig, SaveTiming};
use bitgeul_core::protocol::{
    Align, CellRange, CellStep, CharProps, DocFormat, DocStatus, EditCmd, ErrorCode, ParaProps, SaveState, TableRef, TextPos,
};
use bitgeul_core::session::DocManager;
use tempfile::TempDir;

const LONG: Duration = Duration::from_secs(60);

struct Env {
    m: DocManager,
    dir: TempDir,
    _data: TempDir,
}

fn env() -> Env {
    let dir = tempfile::tempdir().unwrap();
    let data = tempfile::tempdir().unwrap();
    let clock = Arc::new(ManualClock::new(1_000_000));
    let mut cfg = CoreConfig::new(data.path().to_path_buf());
    cfg.clock = clock;
    cfg.save = SaveTiming { quiet_ms: 50, max_interval_ms: 200 };
    cfg.temp_roots = Vec::new();
    Env { m: DocManager::with_config(Arc::new(cfg)), dir, _data: data }
}

impl Env {
    fn put(&self, name: &str, bytes: &[u8]) -> PathBuf {
        let p = self.dir.path().join(name);
        std::fs::write(&p, bytes).unwrap();
        p
    }

    fn open(&self, path: &Path) -> String {
        let s = self.m.open_path(path);
        let s = self.m.wait_settled(&s.doc_id, LONG).unwrap();
        assert!(matches!(s.status, DocStatus::Ready { .. }), "Ready여야 한다: {s:?}");
        assert_eq!(s.format, Some(DocFormat::Markdown));
        s.doc_id
    }

    fn edit(&self, id: &str, cmds: Vec<EditCmd>) -> Result<(), ErrorCode> {
        self.m.edit(id, cmds).map(|_| ())
    }

    fn save(&self, id: &str) -> SaveState {
        self.m.save_now(id).unwrap()
    }

}

fn pos(para: u32, offset: u32) -> TextPos {
    TextPos { section: 0, para, offset, cell: vec![] }
}


const TABLE: &str = "# 일정\n\n| 날짜 | 할 일 |\n|---|---|\n| 3월 | **모임** 준비 |\n| 4월 | 발표 |\n\n끝 글.\n";

/// 표가 든 문단 `para`의 칸 `cell`, 글자 `offset`. 문서의 첫 문단에는 구역 정의가 있어 컨트롤 순번이 다르다.
fn at(control: u32, para: u32, cell: u32, offset: u32) -> TextPos {
    TextPos { section: 0, para, offset, cell: vec![CellStep { control, cell, para: 0 }] }
}

fn table(para: u32) -> TableRef {
    TableRef { section: 0, para, cell: vec![], control: 0 }
}

fn typed(at: TextPos, text: &str) -> EditCmd {
    EditCmd::InsertText { at, text: text.into() }
}

struct Doc {
    e: Env,
    id: String,
    path: PathBuf,
    orig: String,
}

fn doc(text: &str) -> Doc {
    let e = env();
    let path = e.put("표.md", text.as_bytes());
    let id = e.open(&path);
    Doc { e, id, path, orig: text.into() }
}

impl Doc {
    fn edit(&self, cmds: Vec<EditCmd>) -> &Self {
        self.e.edit(&self.id, cmds.clone()).unwrap_or_else(|c| panic!("{c:?}: {cmds:?}"));
        self
    }

    fn refuse(&self, cmd: EditCmd, code: ErrorCode) -> &Self {
        assert_eq!(self.e.edit(&self.id, vec![cmd.clone()]), Err(code), "{cmd:?}");
        self
    }

    fn undo(&self) -> &Self {
        assert!(self.e.m.undo(&self.id).unwrap().is_some());
        self
    }

    fn redo(&self) -> &Self {
        assert!(self.e.m.redo(&self.id).unwrap().is_some());
        self
    }

    /// 저장한 파일이 원문에서 이만큼만 다른가(줄마다 바꾼 것).
    #[track_caller]
    fn saved(&self, want: &str) -> &Self {
        assert_eq!(self.e.save(&self.id), SaveState::Saved);
        assert_eq!(std::fs::read_to_string(&self.path).unwrap(), want);
        self
    }

    #[track_caller]
    fn saved_with(&self, from: &str, to: &str) -> &Self {
        assert_eq!(self.orig.matches(from).count(), 1, "{from}");
        self.saved(&self.orig.replacen(from, to, 1))
    }

    /// 표 칸마다의 글.
    fn cells(&self, para: u32) -> Vec<String> {
        let out = Arc::new(Mutex::new(Vec::new()));
        let o = out.clone();
        self.e.m.engine_for_test(&self.id, move |e| *o.lock().unwrap() = e.table_texts(para)).unwrap();
        let v = out.lock().unwrap().clone();
        v
    }
}

#[test]
fn a_table_is_one_paragraph_of_cells() {
    let d = doc(TABLE);
    assert_eq!(d.cells(1), ["날짜", "할 일", "3월", "모임 준비", "4월", "발표"]);
    d.saved(TABLE);
}

/// 고친 칸의 글자만 바뀐다. 되돌리면 원문과 같다.
#[test]
fn only_the_edited_cell_changes() {
    let d = doc(TABLE);
    d.edit(vec![typed(at(0, 1, 3, 5), " 끝")]).saved_with("**모임** 준비", "**모임** 준비 끝");
    d.edit(vec![EditCmd::DeleteRange { from: at(0, 1, 2, 0), to: at(0, 1, 2, 2) }]);
    d.saved(&TABLE.replace("**모임** 준비", "**모임** 준비 끝").replace("| 3월 |", "|  |"));
    d.undo().undo().saved(TABLE);
    d.redo().saved_with("**모임** 준비", "**모임** 준비 끝");
}

/// 칸 안의 Enter는 `<br>`이고 `|`는 막아 쓴다.
#[test]
fn breaks_and_bars_in_a_cell() {
    let d = doc(TABLE);
    d.edit(vec![typed(at(0, 1, 5, 2), "|표")]).edit(vec![EditCmd::SplitParagraph { at: at(0, 1, 5, 2) }]);
    assert_eq!(d.cells(1)[5], "발표\n|표");
    d.saved_with("| 발표 |", "| 발표<br>\\|표 |");
    // 다시 열어도 같은 글이다.
    let again = doc(&std::fs::read_to_string(&d.path).unwrap());
    assert_eq!(again.cells(1)[5], "발표\n|표");
    again.edit(vec![typed(at(0, 1, 5, 0), "큰 ")]).saved_with("발표<br>", "큰 발표<br>");
}

#[test]
fn bold_and_code_in_a_cell() {
    let d = doc(TABLE);
    let set = |props: CharProps, a: u32, b: u32| EditCmd::FormatChars { start: at(0, 1, 5, a), end: at(0, 1, 5, b), props };
    d.edit(vec![set(CharProps { bold: Some(true), ..CharProps::default() }, 0, 1)]).saved_with("| 발표 |", "| **발**표 |");
    d.undo().edit(vec![set(CharProps { code: Some(true), ..CharProps::default() }, 0, 2)]).saved_with("| 발표 |", "| `발표` |");
    // 이어 친 글은 앞 글자의 모양을 잇지 않는다(코드의 끝).
    d.edit(vec![EditCmd::FormatChars { start: at(0, 1, 3, 0), end: at(0, 1, 3, 2), props: CharProps { bold: Some(false), ..CharProps::default() } }]);
    d.saved(&TABLE.replace("| 발표 |", "| `발표` |").replace("**모임**", "모임"));
}

/// 줄을 넣고 지우면 그 줄만 생기거나 없어지고, 고친 칸은 제 줄을 따라간다.
#[test]
fn rows_come_and_go() {
    let d = doc(TABLE);
    d.edit(vec![EditCmd::TableInsertRow { table: table(1), row: 1, below: true }]);
    d.saved_with("| 4월 |", "|  |  |\n| 4월 |");
    d.edit(vec![typed(at(0, 1, 4, 0), "봄")]).edit(vec![typed(at(0, 1, 6, 0), "음력 ")]);
    let want = TABLE.replace("| 4월 |", "| 봄 |  |\n| 음력 4월 |");
    d.saved(&want);
    d.edit(vec![EditCmd::TableDeleteRows { table: table(1), top: 1, bottom: 1 }]);
    d.saved(&want.replace("| 3월 | **모임** 준비 |\n", ""));
    d.undo().saved(&want).undo().undo().undo().saved(TABLE);
    d.redo().redo().redo().redo().saved(&want.replace("| 3월 | **모임** 준비 |\n", ""));
}

/// 머리를 지우면 다음 줄이 머리가 된다.
#[test]
fn the_head_can_go() {
    let d = doc(TABLE);
    d.edit(vec![EditCmd::TableDeleteRows { table: table(1), top: 0, bottom: 0 }]);
    d.saved("# 일정\n\n| 3월 | **모임** 준비 |\n|---|---|\n| 4월 | 발표 |\n\n끝 글.\n");
    d.undo().edit(vec![EditCmd::TableInsertRow { table: table(1), row: 0, below: false }]).edit(vec![typed(at(0, 1, 0, 0), "새")]);
    d.saved("# 일정\n\n| 새 |  |\n|---|---|\n| 날짜 | 할 일 |\n| 3월 | **모임** 준비 |\n| 4월 | 발표 |\n\n끝 글.\n");
}

#[test]
fn columns_come_and_go() {
    let d = doc(TABLE);
    d.edit(vec![EditCmd::TableInsertCol { table: table(1), col: 0, right: true }]).edit(vec![typed(at(0, 1, 1, 0), "곳")]);
    let want = "# 일정\n\n| 날짜 | 곳 | 할 일 |\n|---|---|---|\n| 3월 |  | **모임** 준비 |\n| 4월 |  | 발표 |\n\n끝 글.\n";
    d.saved(want);
    d.edit(vec![EditCmd::TableDeleteCols { table: table(1), left: 0, right: 0 }]);
    d.saved("# 일정\n\n| 곳 | 할 일 |\n|---|---|\n|  | **모임** 준비 |\n|  | 발표 |\n\n끝 글.\n");
    d.undo().saved(want).undo().undo().saved(TABLE);
    d.refuse(EditCmd::TableDeleteCols { table: table(1), left: 0, right: 1 }, ErrorCode::LastCol);
}

/// 맞춤은 세로줄 전체의 것이다.
#[test]
fn alignment_is_for_the_column() {
    let d = doc(TABLE);
    let to = |cell: u32, align: Align| EditCmd::FormatParas {
        start: at(0, 1, cell, 0),
        end: at(0, 1, cell, 1),
        props: ParaProps { align: Some(align), ..ParaProps::default() },
    };
    d.edit(vec![to(3, Align::Center)]).saved_with("|---|---|", "|---|:---:|");
    d.edit(vec![to(0, Align::Right), to(2, Align::Right)]).saved_with("|---|---|", "|---:|:---:|");
    d.edit(vec![to(1, Align::Justify)]).saved_with("|---|---|", "|---:|---|");
    d.undo().undo().undo().saved(TABLE);
}

/// 새 표는 글 뒤에 제 문단으로 들어가고, 지우면 자리도 없어진다.
#[test]
fn a_new_table_and_its_end() {
    let d = doc("# 일정\n\n가나다라\n\n끝 글.\n");
    d.edit(vec![EditCmd::TableCreate { at: pos(1, 2), rows: 2, cols: 2 }]);
    let new = (0..8).find(|p| !d.cells(*p).is_empty()).unwrap();
    d.edit(vec![typed(at(0, new, 0, 0), "이름")]).edit(vec![typed(at(0, new, 3, 0), "값")]);
    d.saved("# 일정\n\n가나\n\n| 이름 |  |\n| --- | --- |\n|  | 값 |\n\n다라\n\n끝 글.\n");
    d.edit(vec![EditCmd::TableDelete { table: table(new) }]).saved("# 일정\n\n가나\n\n다라\n\n끝 글.\n");
    d.undo().undo().undo().undo().saved(&d.orig);
}

#[test]
fn the_table_of_the_file_can_go() {
    let d = doc(TABLE);
    d.edit(vec![EditCmd::TableDelete { table: table(1) }]).saved("# 일정\n\n끝 글.\n");
    // 표가 있던 빈 문단에 글을 친다.
    d.edit(vec![typed(pos(1, 0), "표 대신")]).saved("# 일정\n\n표 대신\n\n끝 글.\n");
    d.undo().undo().saved(TABLE);
    // 앞뒤 문단에서 통째로 고른 표도 지운다.
    d.edit(vec![EditCmd::DeleteRange { from: pos(0, 1), to: pos(2, 1) }]).saved("# 일 글.\n");
    d.undo().saved(TABLE);
}

/// 표로 끝나는 문서에도 글을 이어 쓴다.
#[test]
fn writing_goes_on_below_a_table() {
    let text = "| 가 | 나 |\n|---|---|\n| 1 | 2 |\n";
    let d = doc(text);
    let c = (0..4).find(|c| d.e.edit(&d.id, vec![typed(at(*c, 0, 2, 1), "0")]).is_ok()).unwrap();
    d.saved("| 가 | 나 |\n|---|---|\n| 10 | 2 |\n");
    d.edit(vec![EditCmd::SplitParagraph { at: pos(0, 0) }]);
    assert_eq!(d.cells(0).len(), 4, "표는 제자리에 있다");
    d.edit(vec![typed(pos(1, 0), "이어서")]).saved("| 가 | 나 |\n|---|---|\n| 10 | 2 |\n\n이어서\n");
    d.edit(vec![EditCmd::DeleteRange { from: pos(1, 0), to: pos(1, 3) }]).edit(vec![EditCmd::JoinWithPrevious { at: pos(1, 0) }]);
    d.saved("| 가 | 나 |\n|---|---|\n| 10 | 2 |\n");
    d.edit(vec![typed(at(c, 0, 3, 1), "5")]).saved("| 가 | 나 |\n|---|---|\n| 10 | 25 |\n");
    for _ in 0..5 {
        d.undo();
    }
    d.undo().saved(text);
}

/// 마크다운에 적을 자리가 없는 표 고침은 받지 않는다. 글을 읽지 못한 칸만 잠긴다.
#[test]
fn what_a_table_cannot_hold() {
    let d = doc("| 그림 | 글 |\n|---|---|\n| ![산](산.png) | 둘 |\n\n글\n\n- 가\n\n  | 안 | 표 |\n  |---|---|\n");
    let c = (0..4).find(|c| d.e.edit(&d.id, vec![typed(at(*c, 0, 3, 0), "가")]).is_ok()).unwrap();
    d.refuse(typed(at(c, 0, 2, 0), "가"), ErrorCode::PartLocked).saved_with("| 둘 |", "| 가둘 |");
    let t = TableRef { control: c, ..table(0) };
    let range = CellRange { top: 0, left: 0, bottom: 0, right: 1 };
    d.refuse(EditCmd::TableMerge { table: t.clone(), range }, ErrorCode::MdEditUnsupported);
    d.refuse(EditCmd::TableFill { table: t.clone(), range, color: None }, ErrorCode::MdEditUnsupported);
    d.refuse(typed(pos(0, 0), "가"), ErrorCode::PartLocked);
    d.refuse(EditCmd::TableCreate { at: at(c, 0, 3, 0), rows: 1, cols: 1 }, ErrorCode::MdEditUnsupported);
    d.refuse(EditCmd::JoinWithPrevious { at: pos(1, 0) }, ErrorCode::PartLocked);
    // 잠긴 칸이 있어도 줄은 넣고 지운다. 잠긴 칸의 글은 그대로다.
    d.edit(vec![EditCmd::TableInsertRow { table: t, row: 0, below: true }]);
    d.saved(&d.orig.replace("| 둘 |", "| 가둘 |").replace("| ![", "|  |  |\n| !["));
}

/// 칸 너비를 맞춰 쓴 표는 맞춘 채로, 줄 끝에 `|`가 없는 표는 그대로 고친다.
#[test]
fn the_way_it_was_written_stays() {
    let d = doc("| 이름   | 값  |\n| ------ | --- |\n| 사과   | 10  |\n");
    let c = (0..4).find(|c| d.e.edit(&d.id, vec![typed(at(*c, 0, 2, 2), "2")]).is_ok()).unwrap();
    d.saved_with("| 사과   |", "| 사과2  |");
    let e = doc("이름 | 값\n--- | ---\n사과 | 10\n");
    e.edit(vec![typed(at(c, 0, 3, 2), "0")]).saved_with("사과 | 10", "사과 | 100");
    let first = EditCmd::DeleteRange { from: at(c, 0, 2, 0), to: at(c, 0, 2, 2) };
    e.edit(vec![first]).saved("| 이름 | 값 |\n| --- | --- |\n|  | 100 |\n");
}

/// 칸에 여러 줄을 붙이면 줄 나눔으로 들어간다. 나눈 뒤의 글도 그 칸에 온다.
#[test]
fn several_lines_go_into_a_cell() {
    let d = doc("| 가 | 나 |\n| --- | --- |\n| 하나 | 둘 |\n");
    let cell = |para: u32, offset: u32| {
        // 첫 문단의 표는 구역과 단 정의 뒤에 있다.
        let mut p = at(2, 0, 2, offset);
        p.cell[0].para = para;
        p
    };
    d.edit(vec![
        typed(cell(0, 1), "ㄱㄴ"),
        EditCmd::SplitParagraph { at: cell(0, 3) },
        typed(cell(1, 0), "ㄷ"),
        EditCmd::SplitParagraph { at: cell(1, 1) },
        EditCmd::SplitParagraph { at: cell(2, 0) },
        typed(cell(3, 0), "ㄹ"),
    ])
    .saved("| 가 | 나 |\n| --- | --- |\n| 하ㄱㄴ<br>ㄷ<br><br>ㄹ나 | 둘 |\n");
    d.undo().saved("| 가 | 나 |\n| --- | --- |\n| 하나 | 둘 |\n");
}
