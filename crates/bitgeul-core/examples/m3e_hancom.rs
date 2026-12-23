//! 한컴 한글 확인 꾸러미(M3e 표 고치기): testkit 표 문서만으로 형식마다 스무 파일 남짓과 `읽어보세요.md`를 만든다.
//!
//! `cargo run -p bitgeul-core --features testkit --example m3e_hancom -- <out_dir>`
//!
//! 입력 인자는 없고 출력 폴더 하나뿐이다. 제3자 문서는 쓰지 않는다. 파일은 제품 길
//! (`DocEngine::apply` → `export_for_save` → `merge` → `verify_units` → `verify`)로 만든다. 저장이 거절되는 고침은
//! 파일을 쓰지 않고 `읽어보세요.md`에 거절 이유를 적는다(오류가 아니다).
//!
//! 자체 검사: 파일마다 쓰기 전에 저장한 바이트를 다시 열어 표 지도(`table_walk`, 줄 투영 `project_rows`)가 rhwp 저장본(R1)과
//! 같은지, 고친 표의 줄·칸 수가 뜻한 값인지, "다른 표는 그대로"인 항목이면 고치지 않은 표의 지도가 원본과 같은지 본다.
//! 하나라도 어긋나면 그 파일을 쓰지 않고 0이 아닌 코드로 끝난다(조용히 건너뛰지 않는다).
//!
//! 파일 이름은 `hwp_`·`hwpx_` 앞붙이, 가운데는 항목 글자와 짧은 영어 이름이다. 안내문의 "확인 번호"는 계획서
//! (`docs/superpowers/plans/2026-12-16-m3e-tables.md` Task 17 Step 2)의 1~11번이다.

use std::fmt::Write as _;
use std::io::{Cursor, Read};
use std::path::Path;
use std::process::ExitCode;

use bitgeul_core::engine::DocEngine;
use bitgeul_core::preserve::{merge, project_rows, table_walk, verify, verify_units, PreserveOptions, TableMap};
use bitgeul_core::protocol::{BorderKind, CellAt, CellRange, CellStep, EditCmd, NotEditableReason, PicRef, TableRef, TextPos};
use bitgeul_core::testkit::{big_table_fixture, locked_table_fixture, table_fixture2, TABLE2_FIRST_CONTROL, TABLE2_MAIN_PARA};
use rhwp::DocumentCore;

/// 쪽 넘는 표 문서의 줄 수(10칸). 2쪽을 넘는다.
const LONG_ROWS: u16 = 60;

// ---- 자리 ----

fn t_at(para: u32, control: u32) -> TableRef {
    PicRef { section: 0, para, cell: Vec::new(), control }
}
fn main_t() -> TableRef {
    t_at(TABLE2_MAIN_PARA, 0)
}
/// 큰 표 칸 13((3,3))의 칸 문단 1의 안쪽 2×2 표.
fn inner_t() -> TableRef {
    PicRef { section: 0, para: TABLE2_MAIN_PARA, cell: vec![CellStep { control: 0, cell: 13, para: 1 }], control: 0 }
}
fn rg(top: u16, left: u16, bottom: u16, right: u16) -> CellRange {
    CellRange { top, left, bottom, right }
}
fn body(para: u32, offset: u32) -> TextPos {
    TextPos { section: 0, para, offset, cell: Vec::new() }
}

// ---- 명령 ----

fn row(t: TableRef, row: u16, below: bool) -> EditCmd {
    EditCmd::TableInsertRow { table: t, row, below }
}
fn col(t: TableRef, col: u16, right: bool) -> EditCmd {
    EditCmd::TableInsertCol { table: t, col, right }
}
fn del_rows(t: TableRef, top: u16, bottom: u16) -> EditCmd {
    EditCmd::TableDeleteRows { table: t, top, bottom }
}
fn del_cols(t: TableRef, left: u16, right: u16) -> EditCmd {
    EditCmd::TableDeleteCols { table: t, left, right }
}
fn merge_cells(t: TableRef, range: CellRange) -> EditCmd {
    EditCmd::TableMerge { table: t, range }
}
fn split(t: TableRef, row: u16, col: u16, into: Option<[u16; 2]>) -> EditCmd {
    EditCmd::TableSplit { table: t, at: CellAt { row, col }, into }
}
fn line(t: TableRef, line: u16, delta: i32) -> EditCmd {
    EditCmd::TableMoveLine { table: t, line, delta }
}
fn fill(t: TableRef, range: CellRange, color: Option<&str>) -> EditCmd {
    EditCmd::TableFill { table: t, range, color: color.map(str::to_owned) }
}
fn border(t: TableRef, range: CellRange, kind: BorderKind) -> EditCmd {
    EditCmd::TableBorder { table: t, range, kind, line: None }
}

// ---- 항목 ----

/// 저장본에서 볼 표 하나: 표 지도 자리(`TableMap.path`)와 뜻한 줄·칸 수.
struct Want {
    path: &'static str,
    rows: u16,
    cols: u16,
}

struct Item {
    /// `A_row_insert` 같은 이름(앞붙이·확장자 제외).
    name: &'static str,
    /// 확인 번호(계획 Task 17 Step 2의 1~11).
    checks: &'static str,
    /// 기준 원본 파일 이름 가운데(`Z0_orig` 따위).
    base: &'static str,
    orig: Vec<u8>,
    what: String,
    look: String,
    /// 한 줄이 `apply` 한 번.
    steps: Vec<EditCmd>,
    undos: usize,
    want: Vec<Want>,
    /// 고친 표(`want`의 자리) 말고 다른 표의 지도가 원본과 같아야 한다(최상위 문단 수가 그대로인 항목만).
    others_same: bool,
}

#[allow(clippy::too_many_arguments)]
fn item(
    name: &'static str,
    checks: &'static str,
    base: &'static str,
    orig: Vec<u8>,
    what: &str,
    look: &str,
    steps: Vec<EditCmd>,
    want: Vec<Want>,
) -> Item {
    Item { name, checks, base, orig, what: what.to_string(), look: look.to_string(), steps, undos: 0, want, others_same: true }
}

enum Outcome {
    Made { bytes: Vec<u8>, result: String },
    Refused(String),
}

struct Row {
    file: String,
    checks: &'static str,
    what: String,
    look: String,
    out: Outcome,
}

fn open(bytes: &[u8]) -> Result<DocEngine, String> {
    let mut e = DocEngine::open(bytes).map_err(|e| format!("열기: {:?} {}", e.code, e.detail))?;
    if e.editability().reason == Some(NotEditableReason::HwpxNotReady) {
        e.force_editable_for_test();
    }
    e.ensure_base_for_test().map_err(|e| format!("기준: {:?}", e.code))?;
    Ok(e)
}

fn walk(bytes: &[u8]) -> Result<Vec<TableMap>, String> {
    let core = DocumentCore::from_bytes(bytes).map_err(|e| format!("다시 열기: {e:?}"))?;
    Ok(table_walk(&core))
}

fn projected(maps: &[TableMap]) -> Vec<TableMap> {
    maps.iter().map(project_rows).collect()
}

/// hwpx 본문(`Contents/section0.xml`)의 `subList` 수와 `linkListIDRef="0"` 수. hwp면 None.
fn sublists(bytes: &[u8]) -> Option<(usize, usize)> {
    let mut z = zip::ZipArchive::new(Cursor::new(bytes)).ok()?;
    let mut f = z.by_name("Contents/section0.xml").ok()?;
    let mut s = String::new();
    f.read_to_string(&mut s).ok()?;
    Some((s.matches(":subList ").count(), s.matches("linkListIDRef=\"0\"").count()))
}

fn build(it: &Item, hwpx: bool) -> Result<Row, String> {
    let ext = if hwpx { "hwpx" } else { "hwp" };
    let file = format!("{ext}_{}.{ext}", it.name);
    let row = |out: Outcome| Row { file: file.clone(), checks: it.checks, what: it.what.clone(), look: it.look.clone(), out };

    let mut e = open(&it.orig).map_err(|m| format!("{file}: {m}"))?;
    let orig_pages = e.page_count();
    let orig_maps = walk(&it.orig).map_err(|m| format!("{file}: 원본 {m}"))?;
    for (k, cmd) in it.steps.iter().enumerate() {
        if let Err(err) = e.apply(std::slice::from_ref(cmd), 10_000 * (k as u64 + 1)) {
            return Ok(row(Outcome::Refused(format!("고치기 거절({:?}): {}", err.code, err.detail))));
        }
    }
    for k in 0..it.undos {
        e.undo(1_000_000 + k as u64).map_err(|err| format!("{file}: 되돌리기 {:?}", err.code))?.ok_or_else(|| format!("{file}: 되돌릴 것이 없음"))?;
    }
    let edited_pages = e.page_count();

    let snap = e.export_for_save().map_err(|err| format!("{file}: 내보내기 {:?} {}", err.code, err.detail))?;
    let (out, report) = match merge(&snap.base, &snap.r1, &snap.journal, &PreserveOptions::default()) {
        Ok(v) => v,
        Err(err) => return Ok(row(Outcome::Refused(format!("병합 거절: {err}")))),
    };
    if let Err(f) = verify_units(&snap.base, &out, &snap.r1, &snap.journal) {
        return Ok(row(Outcome::Refused(format!("단위 검사 거절: {f:?}"))));
    }
    let v = match verify(&out, &snap.r1, &snap.text, &snap.pictures, &snap.shapes) {
        Ok(v) => v,
        Err(f) => return Ok(row(Outcome::Refused(format!("검증 거절: {f:?}")))),
    };

    // 자체 검사.
    let back = walk(&out).map_err(|m| format!("{file}: {m}"))?;
    let r1 = walk(&snap.r1).map_err(|m| format!("{file}: R1 {m}"))?;
    if projected(&back) != projected(&r1) {
        return Err(format!("{file}: 저장본 표 지도가 R1과 다름(파일을 쓰지 않음)"));
    }
    for w in &it.want {
        let t = back.iter().find(|t| t.path == w.path).ok_or_else(|| {
            let have: Vec<&str> = back.iter().map(|t| t.path.as_str()).collect();
            format!("{file}: 저장본에 표 {}가 없음(있는 표: {})", w.path, have.join(", "))
        })?;
        if (t.rows, t.cols) != (w.rows, w.cols) {
            return Err(format!("{file}: 표 {} 줄·칸 {}×{}, 기대 {}×{}", w.path, t.rows, t.cols, w.rows, w.cols));
        }
    }
    if it.others_same {
        // 고친 표와 그 안쪽 표(자리가 고친 표 자리로 시작)는 빼고 견준다.
        let touched = |p: &str| it.want.iter().any(|w| p == w.path || p.starts_with(&format!("{}>", w.path)));
        let a: Vec<&TableMap> = orig_maps.iter().filter(|t| !touched(&t.path)).collect();
        let b: Vec<&TableMap> = back.iter().filter(|t| !touched(&t.path)).collect();
        if a != b {
            return Err(format!("{file}: 고치지 않은 표의 지도가 원본과 다름(파일을 쓰지 않음)"));
        }
    }

    let saved_pages = DocEngine::open(&out).ok().map(|d| d.page_count());
    let mut result = format!(
        "검증 통과(보존본 {}쪽, rhwp 저장본 {}쪽). 자체 검사 통과(표 {}개 지도). 쪽 수: 원본 {orig_pages}, 편집 직후 {edited_pages}",
        v.page_count,
        v.r1_page_count,
        back.len()
    );
    if let Some(p) = saved_pages {
        let _ = write!(result, ", 저장본 {p}");
    }
    if it.others_same {
        result.push_str(". 다른 표는 원본과 같음");
    }
    let _ = write!(result, ". 병합: 원본 그대로 {}·줄 배치 이식 {}·새로 쓴 문단 단위 {}", report.kept, report.grafted, report.rewritten);
    let _ = write!(result, ". DocInfo·머리 {}", if report.docinfo_original { "원본 그대로" } else { "바뀜" });
    if !report.header_appended.is_empty() {
        let added: Vec<String> = report.header_appended.iter().map(|(k, n)| format!("{k} {n}")).collect();
        let _ = write!(result, "(덧붙임: {})", added.join(", "));
    }
    if let (Some((s0, l0)), Some((s1, l1))) = (sublists(&it.orig), sublists(&out)) {
        let _ = write!(result, ". subList {s0}→{s1}개, linkListIDRef=\"0\" {l0}→{l1}개");
    }
    if it.undos > 0 {
        let _ = write!(result, ". 받은 파일과 바이트가 {}", if out == it.orig { "같음" } else { "다름" });
    }
    Ok(row(Outcome::Made { bytes: out, result }))
}

const T2_DOC: &str = "문단 5개: 1번째 문단 = 2×2 표(\"첫00\"~\"첫11\"), \"표 앞 문단\", 4×4 큰 표(칸 글 \"칸00\"~\"칸33\". 왼쪽 첫 칸 2·3번째 줄이 세로로 합친 칸 \"칸10\", 첫 줄 3·4번째 칸이 가로로 합친 칸 \"칸02\", 오른쪽 아래 칸 \"칸33\" 안에 2×2 표 \"안00\"~\"안11\"), \"표 뒤 문단\", 2×2 끝 표(\"끝00\"~\"끝11\")";

fn items(hwpx: bool) -> Vec<Item> {
    let t2 = || table_fixture2(hwpx);
    // 표 지도 자리: 큰 표는 문단 2 컨트롤 0, 안쪽 표는 그 칸 13의 칸 문단 1 컨트롤 0.
    let main = |rows, cols| Want { path: "0:2.0", rows, cols };
    let inner = |rows, cols| Want { path: "0:2.0>13:1.0", rows, cols };
    let mut v = vec![
        item(
            "A_row_insert",
            "1, 7",
            "Z0_orig",
            t2(),
            "큰 표 1번째 줄 아래에 줄 넣기(새 2번째 줄)",
            "큰 표가 5줄인가. 새 줄 칸의 테두리·글자 모양이 바로 위 줄과 같은가. 새 줄 3·4번째 칸이 가로로 합쳐져 있지 않은가(한컴이 넣은 줄과 같은가). **다른 칸(특히 \"칸10\"~\"칸33\")의 너비·테두리가 Z0과 같은가**",
            vec![row(main_t(), 0, true)],
            vec![main(5, 4)],
        ),
        item(
            "B_col_insert_fit",
            "1, 3",
            "Z0_orig",
            t2(),
            "큰 표 2번째 칸 오른쪽에 칸 넣기(새 3번째 칸). 표가 본문 폭을 넘게 되어 모든 칸을 같은 비율로 줄여 본문 폭 안에 둠",
            "큰 표가 5칸이고 표 오른쪽 끝이 본문 오른쪽 여백 안에 있는가(Z0의 표와 같은 너비). 칸들이 같은 비율로 좁아졌는가. 한컴에서 같은 칸 넣기를 하면 표가 본문 폭을 넘는가, 아니면 한컴도 줄이는가(따로 물을 것 ③)",
            vec![col(main_t(), 1, true)],
            vec![main(4, 5)],
        ),
        item(
            "C_merge",
            "1",
            "Z0_orig",
            t2(),
            "큰 표 2~3번째 줄 × 2~3번째 칸(\"칸11\" \"칸12\" \"칸21\" \"칸22\") 네 칸 합치기",
            "네 칸이 한 칸이 되었고, 그 칸에 \"칸11\" \"칸12\" \"칸21\" \"칸22\"가 이 차례로 문단 넷으로 들어 있는가. 테두리가 자연스러운가",
            vec![merge_cells(main_t(), rg(1, 1, 2, 2))],
            vec![main(4, 4)],
        ),
        item(
            "D_row_through_vmerge",
            "9",
            "Z0_orig",
            t2(),
            "큰 표 2번째 줄 아래에 줄 넣기. 2번째 줄은 세로로 합친 칸 \"칸10\"(2~3번째 줄)의 가운데라 새 줄이 그 합친 칸을 지난다",
            "합친 칸 \"칸10\"이 세 줄 높이로 늘었는가(새 줄의 첫 칸이 따로 생기지 않음). 한컴에서 같은 자리에 줄을 넣은 결과와 같은가(따로 물을 것 ⑨)",
            vec![row(main_t(), 1, true)],
            vec![main(5, 4)],
        ),
        item(
            "E_delete_vmerge_anchor_row",
            "6, 9",
            "Z0_orig",
            t2(),
            "큰 표 2번째 줄 지우기. 세로로 합친 칸 \"칸10\"이 시작하는 줄이다",
            "큰 표가 3줄이고, 합친 칸이 남은 한 줄(\"칸10\" 글은 남은 칸에)로 줄었는가. 한컴에서 같은 줄을 지운 결과와 같은가(따로 물을 것 ⑨). DocInfo 결과 칸을 볼 것(⑥)",
            vec![del_rows(main_t(), 1, 1)],
            vec![main(3, 4)],
        ),
        item(
            "F_delete_col_through_hmerge",
            "9",
            "Z0_orig",
            t2(),
            "큰 표 3번째 칸 지우기. 첫 줄의 가로로 합친 칸 \"칸02\"(3~4번째 칸)를 지난다",
            "큰 표가 3칸이고, 첫 줄의 합친 칸이 한 칸 너비로 줄었는가(\"칸02\" 글은 남음). 한컴에서 같은 칸을 지운 결과와 같은가(⑨)",
            vec![del_cols(main_t(), 2, 2)],
            vec![main(4, 3)],
        ),
        item(
            "G_split_2x1",
            "1",
            "Z0_orig",
            t2(),
            "큰 표 \"칸11\"(2번째 줄 2번째 칸)을 2줄 1칸으로 나누기",
            "\"칸11\"이 위아래 두 칸이 되었고(같은 줄의 다른 칸은 두 줄 높이로 합쳐 보임), 나뉜 두 칸의 높이가 같은가",
            vec![split(main_t(), 1, 1, Some([2, 1]))],
            vec![main(5, 4)],
        ),
        item(
            "H_line_move",
            "1, 7",
            "Z0_orig",
            t2(),
            "큰 표 1번째와 2번째 칸 사이 세로 금을 오른쪽으로 1,500HU(약 5.3mm) 옮김",
            "1번째 칸이 넓어지고 2번째 칸이 그만큼 좁아졌는가. **표 전체 너비와 3·4번째 칸 너비, 모든 칸 테두리는 Z0과 같은가**",
            vec![line(main_t(), 1, 1_500)],
            vec![main(4, 4)],
        ),
        item(
            "I1_fill",
            "1",
            "Z0_orig",
            t2(),
            "큰 표 \"칸11\" 칸 배경을 노랑(#fff2cc)으로",
            "\"칸11\" 칸만 연한 노랑인가. 다른 칸 배경은 그대로(없음)인가",
            vec![fill(main_t(), rg(1, 1, 1, 1), Some("#fff2cc"))],
            vec![main(4, 4)],
        ),
        item(
            "I2_fill_twice",
            "10",
            "Z0_orig",
            t2(),
            "큰 표 \"칸11\" 배경을 노랑으로 바꾼 뒤 다시 하늘(#ddebf7)로(두 번). hwpx는 문서 정보에 쓰이지 않는 테두리·배경 정의(노랑)가 하나 남는다",
            "\"칸11\"만 연한 하늘색인가. 열 때 경고가 없는가(hwpx: 쓰이지 않는 borderFill이 중간에 끼어 있음, 따로 물을 것 ⑩)",
            vec![fill(main_t(), rg(1, 1, 1, 1), Some("#fff2cc")), fill(main_t(), rg(1, 1, 1, 1), Some("#ddebf7"))],
            vec![main(4, 4)],
        ),
        item(
            "J1_border_outside_none",
            "7",
            "Z0_orig",
            t2(),
            "큰 표 2~3번째 줄 × 2~3번째 칸 네 칸의 테두리를 \"선 없음\"으로 한 뒤 \"바깥 선\"으로(두 번)",
            "네 칸 묶음의 바깥에만 선이 있고 안쪽 십자 선이 없는가. **네 칸 밖의 칸(이웃 칸 포함) 테두리가 Z0과 같아 보이는가**(빛글은 공유 변을 맞추려 이웃 칸의 테두리 번호를 바꾼다. 보이는 선이 같아야 한다)",
            vec![border(main_t(), rg(1, 1, 2, 2), BorderKind::None), border(main_t(), rg(1, 1, 2, 2), BorderKind::Outside)],
            vec![main(4, 4)],
        ),
        item(
            "J2_border_none",
            "7",
            "Z0_orig",
            t2(),
            "큰 표 \"칸11\" 한 칸의 테두리를 \"선 없음\"으로",
            "\"칸11\" 둘레 네 변이 보이지 않는가(이웃 칸과 함께 쓰는 변도). 다른 칸의 나머지 변은 그대로인가",
            vec![border(main_t(), rg(1, 1, 1, 1), BorderKind::None)],
            vec![main(4, 4)],
        ),
        Item {
            others_same: false,
            ..item(
                "K1_new_table_body",
                "2, 4",
                "Z0_orig",
                t2(),
                "\"표 앞 문단\" 끝(2번째 문단 끝)에 3줄 4칸 새 표(`/표 3x4`). 표는 본문 폭 − 566HU를 네 칸에 고르게",
                "새 표가 \"표 앞 문단\" 아래에 있고, 표 아래에 빈 문단이 하나 있는가. **한컴에서 같은 자리에 새 표(3×4)를 넣은 것과 모양이 같은가**: 칸 여백 왼쪽·오른쪽 1.8mm(510HU)·위·아래 0.5mm(141HU), 세로 가운데 정렬, 모든 선 실선, 표 너비(따로 물을 것 ④). hwpx는 새 칸 문단 목록(subList)의 linkListIDRef=\"0\"이 문제없는가(②)",
                vec![EditCmd::TableCreate { at: body(1, 6), rows: 3, cols: 4 }],
                vec![],
            )
        },
        item(
            "K2_new_table_in_cell",
            "4, 11",
            "Z0_orig",
            t2(),
            "큰 표 첫 칸 \"칸00\" 글 끝에 2줄 2칸 새 표(칸 안 표, 글자처럼 취급)",
            "\"칸00\" 칸 안에 2×2 표가 들어 있고 칸 밖으로 넘치지 않는가. 새 표 모양이 한컴의 칸 안 새 표와 같은가(④). hwpx 칸 안 표가 문제없이 열리는가(⑪)",
            vec![EditCmd::TableCreate {
                at: TextPos { section: 0, para: TABLE2_MAIN_PARA, offset: 3, cell: vec![CellStep { control: 0, cell: 0, para: 0 }] },
                rows: 2,
                cols: 2,
            }],
            vec![main(4, 4), Want { path: "0:2.0>0:1.0", rows: 2, cols: 2 }],
        ),
        Item {
            others_same: false,
            ..item(
                "L1_delete_table",
                "5, 6",
                "Z0_orig",
                t2(),
                "끝 표(5번째 문단의 2×2 \"끝00\"~\"끝11\") 지우기",
                "끝 표가 없어지고 \"표 뒤 문단\"까지 Z0과 같은가. **다른 문단(글·모양·줄 나눔)이 Z0과 달라진 곳이 없는가**(⑤). DocInfo 결과 칸(⑥)",
                vec![EditCmd::TableDelete { table: t_at(4, 0) }],
                vec![],
            )
        },
        Item {
            others_same: false,
            ..item(
            "L2_delete_first_para_table",
            "5, 6",
            "Z0_orig",
            t2(),
            "구역 첫 문단의 2×2 표(\"첫00\"~\"첫11\") 지우기. 그 문단에는 구역·단 정의가 함께 있다",
            "첫 표가 없어지고 쪽 모양(용지·여백)이 Z0과 같은가. 다른 문단이 달라진 곳이 없는가(⑤)",
            vec![EditCmd::TableDelete { table: t_at(0, TABLE2_FIRST_CONTROL) }],
            vec![],
        )
        },
        item(
            "L3_delete_rows",
            "6",
            "Z0_orig",
            t2(),
            "큰 표 3~4번째 줄 지우기(4번째 줄의 \"칸33\" 안 표도 함께 없어짐)",
            "큰 표가 2줄인가. 세로로 합친 칸 \"칸10\"이 한 줄로 줄었는가. DocInfo 결과 칸(⑥)",
            vec![del_rows(main_t(), 2, 3)],
            vec![main(2, 4)],
        ),
        item(
            "M_long_table_row",
            "1",
            "Z1_long_orig",
            big_table_fixture(hwpx, LONG_ROWS),
            "쪽을 넘는 60줄×10칸 표의 30번째 줄 아래에 줄 넣기",
            "표가 61줄이고 쪽을 넘는 자리에서 표가 자연스럽게 이어지는가(머리줄 되풀이 없음). 쪽 수가 Z1과 같거나 한 줄만큼만 밀렸는가",
            vec![row(t_at(1, 0), 29, true)],
            vec![Want { path: "0:1.0", rows: LONG_ROWS + 1, cols: 10 }],
        ),
        Item {
            want: vec![main(4, 4), inner(3, 3)],
            ..item(
                "N1_inner_ops",
                "11",
                "Z0_orig",
                t2(),
                "칸 안 표(\"칸33\" 안의 2×2)에: 1번째 줄 아래 줄 넣기, 1번째 칸 오른쪽 칸 넣기, 1~2번째 줄 × 1~2번째 칸 합치기(세 번)",
                "안쪽 표가 3줄 3칸이고 왼쪽 위 네 칸이 한 칸으로 합쳐져 있는가. 안쪽 표가 바깥 칸 \"칸33\" 밖으로 넘치지 않는가. 바깥 큰 표의 칸 너비는 Z0과 같은가(⑪)",
                vec![row(inner_t(), 0, true), col(inner_t(), 0, true), merge_cells(inner_t(), rg(0, 0, 1, 1))],
                vec![],
            )
        },
        Item {
            want: vec![main(4, 4), inner(2, 2)],
            ..item(
                "N2_inner_fill_border",
                "10, 11",
                "Z0_orig",
                t2(),
                "칸 안 표 \"안00\" 칸 배경을 분홍(#fce4d6)으로, 안쪽 표 전체 테두리를 \"바깥 선\"으로",
                "\"안00\"만 연한 분홍이고 안쪽 표 안쪽 선이 없어졌는가(⑪)",
                vec![fill(inner_t(), rg(0, 0, 0, 0), Some("#fce4d6")), border(inner_t(), rg(0, 0, 1, 1), BorderKind::Outside)],
                vec![],
            )
        },
        Item {
            undos: 3,
            ..item(
                "O_undo_all",
                "1",
                "Z0_orig",
                t2(),
                "큰 표에 줄 넣기 → 배경 노랑 → 칸 지우기를 한 뒤 되돌리기 세 번으로 모두 되돌리고 저장",
                "Z0과 똑같이 보이는가. 바이트 같음/다름은 결과 칸을 볼 것",
                vec![row(main_t(), 0, true), fill(main_t(), rg(1, 1, 1, 1), Some("#fff2cc")), del_cols(main_t(), 3, 3)],
                vec![main(4, 4)],
            )
        },
        item(
            "P_locked_doc_open_table",
            "1",
            "Z2_locked_orig",
            locked_table_fixture(hwpx),
            "잠긴 표(4번째 문단, \"잠00\"~)가 있는 문서에서 열린 표(6번째 문단, \"열00\"~)의 1번째 줄 아래에 줄 넣기",
            "열린 표가 3줄인가. 잠긴 표와 그 밖의 문단이 Z2와 같은가",
            vec![row(t_at(5, 0), 0, true)],
            vec![Want { path: "0:5.0", rows: 3, cols: 2 }],
        ),
    ];
    // 이름 차례로.
    v.sort_by(|a, b| a.name.cmp(b.name));
    v
}

/// 이 계획의 한컴 글쇠(계획서 "한컴 글쇠" 표 그대로). 한컴과 같은지 사람이 견준다(⑧).
const KEYS: &[(&str, &str, &str)] = &[
    ("Tab", "커서가 칸 안", "다음 칸(줄 우선) 첫 자리. **마지막 칸이면 아래에 줄을 넣고 새 줄 첫 칸**"),
    ("Shift+Tab", "칸 안", "앞 칸. 첫 칸이면 그대로"),
    ("Ctrl+Enter", "칸 안", "아래에 줄 넣기"),
    ("F5", "칸 안, 칸 선택 없음", "지금 칸 고르기"),
    ("←↑→↓", "칸 선택 중", "한 칸짜리 선택을 옮긴다"),
    ("Shift+←↑→↓", "칸 선택 중", "닻은 두고 끝을 옮겨 넓히거나 좁힌다(합친 칸은 통째로 덮는다)"),
    ("Esc", "칸 선택 중", "선택을 풀고 커서는 닻 칸"),
    ("M", "칸 선택 중", "합치기"),
    ("S", "칸 선택 중", "합친 칸 하나면 풀기, 아니면 나누기 줄·칸 수를 묻는다(빛글은 입력 막대에 `/나누기 `)"),
    ("Delete·Backspace", "칸 선택 중", "고른 칸의 글을 지운다(칸은 그대로)"),
    ("Alt+Insert", "칸 안", "넣기 목록(줄 위·줄 아래·칸 왼쪽·칸 오른쪽)"),
    ("Alt+Delete", "칸 안", "지우기 목록(줄 지우기·칸 지우기·표 지우기)"),
    ("글자", "칸 선택 중", "선택을 풀고 커서 칸에 입력"),
];

fn guide(rows: &[Row]) -> String {
    let mut s = String::new();
    s.push_str("# 빛글 표 고치기(M3e) 한컴 한글 확인 꾸러미\n\n");
    s.push_str("빛글이 표를 고쳐(줄·칸 넣기와 지우기, 합치기·나누기, 칸 너비, 배경·테두리, 새 표, 표 지우기) 저장한 파일입니다. **한컴 한글에서 열어 보고, 아래 표의 \"한컴에서 볼 것\"과 맨 아래 물음에 답해 주세요.**\n\n");
    s.push_str("모든 파일은 빛글 시험 문서(testkit)로 만들었습니다. 고친 파일은 빛글이 저장하는 길 그대로(편집 명령 → 원본 보존 병합 → 단위 검사 → 검증) 만든 것이고, 고치지 않은 부분은 원본 바이트 그대로입니다. 파일을 쓰기 전에 프로그램이 저장본을 다시 열어 표마다 줄·칸 수, 칸 자리·너비·테두리·배경·칸 글이 빛글이 편집한 결과와 같은지, 고치지 않은 표는 원본과 같은지 견줬습니다(어긋나면 파일을 만들지 않고 프로그램이 멈춥니다).\n\n");
    s.push_str("줄·칸 번호는 표 왼쪽 위에서 1번째부터 셉니다. 문단 번호는 문서 처음부터 셉니다. 파일 이름 앞의 `hwp_`·`hwpx_`가 형식입니다.\n\n");
    let _ = writeln!(s, "`Z0`~`Z2`는 **받은 원본 그대로**입니다. 먼저 이 셋이 열리는지 보고, 나머지를 \"기준\" 칸의 Z와 견주세요.\n");
    let _ = writeln!(s, "- `Z0_orig`: {T2_DOC}.");
    let _ = writeln!(s, "- `Z1_long_orig`: \"표 앞 문단\", 쪽을 넘는 {LONG_ROWS}줄×10칸 표(칸 글 \"줄-칸\", 0부터), \"표 뒤 문단\".");
    s.push_str("- `Z2_locked_orig`: 문단 7개: 글 문단, 2×2 표(칸 안에 1×1 표. 칸 글만 고칠 수 있는 표), 글 문단, 잠긴 2×2 표(\"잠00\"~), \"가운데\", 열린 2×2 표(\"열00\"~), \"끝\". 잠긴 표는 빛글이 고치지 않는 표입니다.\n\n");
    s.push_str("## 파일\n\n| 파일 | 확인 번호 | 무엇을 고쳤나 | 한컴에서 볼 것 | 결과 |\n|---|---|---|---|---|\n");
    for r in rows {
        let result = match &r.out {
            Outcome::Made { result, .. } => result.clone(),
            Outcome::Refused(why) => format!("**저장 거절이라 파일 없음**: {why}"),
        };
        let file = match &r.out {
            Outcome::Made { .. } => format!("`{}`", r.file),
            Outcome::Refused(_) => format!("(없음) {}", r.file),
        };
        let _ = writeln!(s, "| {file} | {} | {} | {} | {result} |", r.checks, r.what.replace('|', "/"), r.look.replace('|', "/"));
    }
    s.push_str("\n## 따로 물을 것\n\n각 번호마다 \"같다 / 다르다(어떻게)\"로 답해 주세요. 파일 표의 \"확인 번호\" 칸이 이 번호입니다.\n\n");
    for (n, q) in [
        ("①", "줄·칸 넣기의 새 칸 모양, 합친 칸, 칸 너비, 쪽 넘는 표가 경고 없이 열리고 빛글에서 본 것과 같게 보이는가(A·B·C·G·H·I1·M·O·P)."),
        ("②", "hwpx 새 칸 문단 목록(`subList`)의 `linkListIDRef=\"0\"`·`linkListNextIDRef=\"0\"`이 문제없는가: hwpx 파일이 경고 없이 열리고, 열어서 다시 저장해도 표가 그대로인가(K1·A·B 등 줄·칸을 넣은 hwpx)."),
        ("③", "칸 넣기 뒤 본문 폭 맞춤: 빛글은 표가 본문 폭을 넘게 되면 모든 칸을 같은 비율로 줄인다(B). 한컴에서 Z0의 같은 칸 오른쪽에 칸을 넣으면 표가 본문 폭을 넘는가, 줄이는가. 넘는다면 한컴이 넘은 표를 어떻게 그리는가(잘림·여백 밖으로 나감)."),
        ("④", "새 표의 기본 모양(칸 여백 510/510/141/141HU, 세로 가운데, 모든 선 실선 0.12mm, 너비 = 본문 폭 − 566HU)이 한컴에서 새로 넣은 표와 같은가(K1 본문, K2 칸 안). 다르면 한컴 새 표의 값을 적어 주세요."),
        ("⑤", "표 지우기가 다른 문단을 바꾼 곳이 없는가(L1·L2): 표가 있던 문단 앞뒤 문단의 글·글자 모양·문단 모양·줄 나눔이 Z0과 같은가."),
        ("⑥", "표·줄 지우기 뒤 문서 정보(DocInfo, 글꼴·테두리 목록 따위)가 원본과 달라진 경우가 있는가(E·L1·L2·L3의 결과 칸 \"DocInfo·머리\"). 한컴에서 열 때 문제가 없는가."),
        ("⑦", "**고치지 않은 칸의 크기와 테두리가 그대로인가**: A(줄 넣기)·H(금 옮기기)·J1·J2(테두리)에서 고친 칸 밖 칸의 너비·높이·테두리를 Z0과 견주어 주세요."),
        ("⑧", "아래 \"글쇠\" 표가 한컴과 같은가. 특히 마지막 칸 Tab(줄이 더해지는가), 칸 선택 중 M·S, F5 뒤 화살표·Shift+화살표, Ctrl+Enter, Alt+Insert·Alt+Delete. 다른 것은 한컴의 동작을 적어 주세요. (빛글 화면에서 직접 눌러 보는 항목입니다. 파일은 없습니다.)"),
        ("⑨", "합친 칸을 지나는 줄·칸 넣기와 지우기(D·E·F)의 결과가 한컴에서 같은 연산을 한 결과와 같은가."),
        ("⑩", "배경을 두 번 바꾼 hwpx(I2, N2): 문서 정보에 쓰이지 않는 테두리·배경 정의가 중간에 남아 있어도 경고 없이 열리고 다시 저장되는가."),
        ("⑪", "칸 안 표의 hwpx 연산(K2·N1·N2)이 문제없이 열리고 보이는가."),
    ] {
        let _ = writeln!(s, "- {n} {q}");
    }
    s.push_str("\n## 글쇠(⑧)\n\n| 글쇠 | 언제 | 빛글이 하는 일 | 한컴과 같은가 |\n|---|---|---|---|\n");
    for (k, when, what) in KEYS {
        let _ = writeln!(s, "| {k} | {when} | {what} | |");
    }
    s.push_str("\n칸 안 탭 글자(한컴 Ctrl+Tab)는 빛글이 넣지 않습니다(Ctrl+Tab이 빛글의 탭 바꾸기라서). 맥 자판에는 Insert가 없어 맥에서는 `/` 명령과 표 도구가 넣기·지우기 길입니다.\n");
    s
}

fn run(dir: &Path) -> Result<usize, String> {
    std::fs::create_dir_all(dir).map_err(|e| format!("폴더 만들기: {e}"))?;
    let mut rows = Vec::new();
    let mut written = 0;
    for hwpx in [false, true] {
        let ext = if hwpx { "hwpx" } else { "hwp" };
        for (name, bytes) in [
            ("Z0_orig", table_fixture2(hwpx)),
            ("Z1_long_orig", big_table_fixture(hwpx, LONG_ROWS)),
            ("Z2_locked_orig", locked_table_fixture(hwpx)),
        ] {
            let file = format!("{ext}_{name}.{ext}");
            std::fs::write(dir.join(&file), &bytes).map_err(|e| format!("{file}: {e}"))?;
            written += 1;
            let what = match name {
                "Z0_orig" => format!("받은 원본 그대로. {T2_DOC}"),
                "Z1_long_orig" => format!("받은 원본 그대로. 쪽을 넘는 {LONG_ROWS}줄×10칸 표"),
                _ => "받은 원본 그대로. 잠긴 표가 있는 문서".to_string(),
            };
            rows.push(Row {
                file,
                checks: "-",
                what,
                look: "열리는가. 아래 파일들의 기준".to_string(),
                out: Outcome::Made { bytes: Vec::new(), result: "원본".to_string() },
            });
        }
        for it in items(hwpx) {
            let r = build(&it, hwpx)?;
            if let Outcome::Made { bytes, .. } = &r.out {
                std::fs::write(dir.join(&r.file), bytes).map_err(|e| format!("{}: {e}", r.file))?;
                written += 1;
            }
            let base = format!("기준 {ext}_{}.{ext}. ", it.base);
            rows.push(Row { look: format!("{base}{}", r.look), ..r });
        }
    }
    std::fs::write(dir.join("읽어보세요.md"), guide(&rows)).map_err(|e| format!("안내문: {e}"))?;
    let refused: Vec<&str> = rows.iter().filter(|r| matches!(r.out, Outcome::Refused(_))).map(|r| r.file.as_str()).collect();
    if !refused.is_empty() {
        eprintln!("저장 거절(안내문에 적음): {}", refused.join(", "));
    }
    Ok(written)
}

fn main() -> ExitCode {
    let Some(dir) = std::env::args().nth(1) else {
        eprintln!("쓰는 법: m3e_hancom <나가는 폴더>");
        return ExitCode::from(2);
    };
    match run(Path::new(&dir)) {
        Ok(n) => {
            println!("파일 {n}개와 읽어보세요.md를 {dir}에 썼습니다.");
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("실패: {e}");
            ExitCode::FAILURE
        }
    }
}
