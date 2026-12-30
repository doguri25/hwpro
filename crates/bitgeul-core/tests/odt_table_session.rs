//! ODT 표 칸의 글을 세션에서 고치고 저장하기. 자리는 `TextPos.cell`(칸 하나 = 화면 표의 칸)이고, 받은 고침은 늘 저장된다.
//! `cargo test -p bitgeul-core --all-features --test odt_table_session`

use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use bitgeul_core::clock::ManualClock;
use bitgeul_core::config::{CoreConfig, SaveTiming};
use bitgeul_core::odt::{OdtMap, Span};
use bitgeul_core::protocol::{CellRange, CellStep, CharProps, DocStatus, EditCmd, ErrorCode, FindMatch, SaveState, TableRef, TextPos};
use bitgeul_core::session::DocManager;
use bitgeul_core::testkit::{make_odt_with_content, odt_content_xml};
use tempfile::TempDir;

const LONG: Duration = Duration::from_secs(60);

struct Env {
    m: DocManager,
    dir: TempDir,
    _data: TempDir,
}

/// 최상위 문단마다 (제 글, 칸마다의 문단 글들).
type Page = Vec<(String, Vec<Vec<String>>)>;

fn env() -> Env {
    let dir = tempfile::tempdir().unwrap();
    let data = tempfile::tempdir().unwrap();
    let mut cfg = CoreConfig::new(data.path().to_path_buf());
    cfg.clock = Arc::new(ManualClock::new(1_000_000));
    cfg.save = SaveTiming { quiet_ms: 50, max_interval_ms: 200 };
    cfg.temp_roots = Vec::new();
    Env { m: DocManager::with_config(Arc::new(cfg)), dir, _data: data }
}

impl Env {
    fn open(&self, name: &str, body: &str) -> Doc<'_> {
        let path = self.dir.path().join(name);
        let orig = make_odt_with_content(&odt_content_xml(body));
        std::fs::write(&path, &orig).unwrap();
        let s = self.m.open_path(&path);
        let s = self.m.wait_settled(&s.doc_id, LONG).unwrap();
        assert!(matches!(s.status, DocStatus::Ready { .. }), "{s:?}");
        let doc = Doc { e: self, id: s.doc_id, path, orig, body: body.to_owned() };
        assert_eq!(doc.page(), page_of(&OdtMap::parse(&doc.orig).unwrap()), "연 직후의 글");
        doc
    }
}

struct Doc<'a> {
    e: &'a Env,
    id: String,
    path: PathBuf,
    orig: Vec<u8>,
    body: String,
}

impl Doc<'_> {
    fn edit(&self, cmds: Vec<EditCmd>) -> Result<TextPos, ErrorCode> {
        self.e.m.edit(&self.id, cmds).map(|r| r.caret.pos)
    }

    fn ok(&self, cmds: Vec<EditCmd>) -> TextPos {
        self.edit(cmds.clone()).unwrap_or_else(|e| panic!("{e:?}: {cmds:?}"))
    }

    /// 거절하고 아무것도 바뀌지 않는다.
    fn refused(&self, cmds: Vec<EditCmd>, code: ErrorCode) {
        let before = self.page();
        assert_eq!(self.edit(cmds.clone()), Err(code), "{cmds:?}");
        assert_eq!(self.page(), before);
    }

    fn page(&self) -> Page {
        let out = Arc::new(Mutex::new(Vec::new()));
        let o = out.clone();
        self.e
            .m
            .engine_for_test(&self.id, move |e| {
                *o.lock().unwrap() = e.para_grids();
            })
            .unwrap();
        let v = out.lock().unwrap().clone();
        v
    }

    fn cell(&self, para: u32, cell: u32) -> Vec<String> {
        self.page()[para as usize].1[cell as usize].clone()
    }

    /// 저장하고 본문 바이트를 준다. 저장본의 글이 화면과 같은지 함께 본다.
    fn saved(&self) -> String {
        assert_eq!(self.e.m.save_now(&self.id).unwrap(), SaveState::Saved);
        let map = OdtMap::parse(&std::fs::read(&self.path).unwrap()).unwrap();
        assert_eq!(page_of(&map), self.page(), "저장본의 글");
        body_of(&map)
    }

    fn undo(&self) {
        self.e.m.undo(&self.id).unwrap();
    }

    /// 끝까지 되돌리면 받은 바이트다.
    fn undone(&self, times: usize) {
        for _ in 0..times {
            self.undo();
        }
        assert_eq!(self.e.m.save_now(&self.id).unwrap(), SaveState::Saved);
        assert_eq!(std::fs::read(&self.path).unwrap(), self.orig, "되돌린 뒤 바이트");
    }
}

fn body_of(map: &OdtMap) -> String {
    let xml = String::from_utf8(map.content_xml().to_vec()).unwrap();
    xml.split("<office:text>").nth(1).unwrap().split("</office:text>").next().unwrap().to_owned()
}

/// 저장본을 화면과 같은 꼴로.
fn page_of(map: &OdtMap) -> Page {
    let shown = |m: &OdtMap| -> Vec<String> {
        let mut v: Vec<String> = m.spans.iter().filter_map(|s| match s {
            Span::Frag(f) if f.shown => Some(f.plain_text.clone()),
            _ => None,
        }).collect();
        if v.is_empty() {
            v.push(String::new());
        }
        v
    };
    let blocks = map.blocks();
    blocks.iter().map(|(i, _)| match map.table(*i) {
        Some(t) => (String::new(), t.grid.iter().map(|g| g.cell.map_or(vec![String::new()], |c| shown(&t.cells[c].map))).collect()),
        None => (map.frag(*i).unwrap().plain_text.clone(), Vec::new()),
    }).collect()
}

/// 표가 든 문단 `para`의 칸 `cell`, 그 안 문단 `p`의 `offset`. 표는 그 문단의 첫 표다(구역 첫 문단이면 앞에 정의 컨트롤이 둘 있다).
fn at(para: u32, cell: u32, p: u32, offset: u32) -> TextPos {
    let control = if para == 0 { 2 } else { 0 };
    TextPos { section: 0, para, offset, cell: vec![CellStep { control, cell, para: p }] }
}

fn body_at(para: u32, offset: u32) -> TextPos {
    TextPos { section: 0, para, offset, cell: vec![] }
}

fn insert(at: TextPos, text: &str) -> EditCmd {
    EditCmd::InsertText { at, text: text.into() }
}

fn delete(from: TextPos, to: TextPos) -> EditCmd {
    EditCmd::DeleteRange { from, to }
}

fn enter(at: TextPos) -> EditCmd {
    EditCmd::SplitParagraph { at }
}

fn join(at: TextPos) -> EditCmd {
    EditCmd::JoinWithPrevious { at }
}

fn p(text: &str) -> String {
    format!("<text:p text:style-name=\"P1\">{text}</text:p>")
}

fn h(text: &str) -> String {
    format!("<text:h text:style-name=\"H\" text:outline-level=\"2\">{text}</text:h>")
}

fn cell(attrs: &str, inner: &str) -> String {
    format!("<table:table-cell{attrs}>{inner}</table:table-cell>")
}

fn table(rows: &[&str]) -> String {
    let rows: String = rows.iter().map(|r| format!("<table:table-row>{r}</table:table-row>")).collect();
    format!("<table:table table:name=\"표\"><table:table-column/>{rows}</table:table>")
}

/// 이름·값 두 줄 표.
fn form() -> String {
    let row = |a: &str, b: &str| cell("", &p(a)) + &cell(" office:value-type=\"string\"", b);
    p("앞") + &table(&[&row("이름", &p("홍길동")), &row("날짜", "")]) + &p("뒤")
}

#[test]
fn typing_in_a_cell_saves_only_that_paragraph() {
    let e = env();
    let d = e.open("양식.odt", &form());
    let caret = d.ok(vec![insert(at(1, 1, 0, 3), "(대리)")]);
    assert_eq!(caret, at(1, 1, 0, 7));
    assert_eq!(d.saved(), form().replace("홍길동", "홍길동(대리)"));
    d.ok(vec![delete(at(1, 1, 0, 0), at(1, 1, 0, 1))]);
    d.ok(vec![EditCmd::ReplaceRange { start: at(1, 1, 0, 0), end: at(1, 1, 0, 2), text: "a < b".into(), expect: "길동".into() }]);
    assert_eq!(d.saved(), form().replace("홍길동", "a &lt; b(대리)"));
    // 문단이 없던 칸.
    d.ok(vec![insert(at(1, 3, 0, 0), "7월 1일")]);
    let want = form().replace("홍길동", "a &lt; b(대리)").replace(
        "<table:table-cell office:value-type=\"string\"></table:table-cell>",
        "<table:table-cell office:value-type=\"string\"><text:p text:style-name=\"Standard\">7월 1일</text:p></table:table-cell>",
    );
    assert_eq!(d.saved(), want);
    d.undone(4);
}

#[test]
fn table_in_the_first_paragraph() {
    let e = env();
    let body = table(&[&(cell("", &p("가")) + "<table:table-cell/>")]) + &p("뒤");
    let d = e.open("첫표.odt", &body);
    d.ok(vec![insert(at(0, 0, 0, 1), "나")]);
    d.ok(vec![insert(at(0, 1, 0, 0), "새")]);
    let want = body
        .replace(">가<", ">가나<")
        .replace("<table:table-cell/>", "<table:table-cell><text:p text:style-name=\"Standard\">새</text:p></table:table-cell>");
    assert_eq!(d.saved(), want);
    d.undone(2);
}

#[test]
fn split_and_join_inside_a_cell() {
    let e = env();
    let body = |inner: &str| p("앞") + &table(&[&(cell("", inner) + &cell("", &p("옆")))]) + &p("뒤");
    let d = e.open("나누기.odt", &body(&(p("첫째 줄") + &p("둘째"))));
    // 가운데.
    assert_eq!(d.ok(vec![enter(at(1, 0, 0, 2))]), at(1, 0, 1, 0));
    assert_eq!(d.cell(1, 0), ["첫째", " 줄", "둘째"]);
    assert_eq!(d.saved(), body(&(p("첫째") + &p("<text:s/>줄") + &p("둘째"))));
    // 도로 합치기.
    assert_eq!(d.ok(vec![join(at(1, 0, 1, 0))]), at(1, 0, 0, 2));
    assert_eq!(d.saved(), body(&(p("첫째 줄") + &p("둘째"))));
    // 끝에서 새 문단, 맨 앞에서 빈 문단.
    d.ok(vec![enter(at(1, 0, 1, 2)), insert(at(1, 0, 2, 0), "셋째")]);
    assert_eq!(d.saved(), body(&(p("첫째 줄") + &p("둘째") + &p("셋째"))));
    assert_eq!(d.ok(vec![enter(at(1, 0, 1, 0))]), at(1, 0, 2, 0));
    assert_eq!(d.cell(1, 0), ["첫째 줄", "", "둘째", "셋째"]);
    d.saved();
    // 여러 문단에 걸쳐 지우기, 칸 비우기.
    d.ok(vec![delete(at(1, 0, 0, 2), at(1, 0, 3, 1))]);
    assert_eq!(d.saved(), body(&p("첫째째")));
    d.ok(vec![delete(at(1, 0, 0, 0), at(1, 0, 0, 3))]);
    assert_eq!(d.cell(1, 0), [""]);
    d.saved();
    // 칸 맨 앞에서는 옆 칸이나 본문과 합쳐지지 않는다.
    d.ok(vec![join(at(1, 1, 0, 0))]);
    assert_eq!(d.cell(1, 1), ["옆"]);
    d.undone(7);
}

#[test]
fn headings_in_cells() {
    let e = env();
    let body = table(&[&(cell("", &(h("제목") + &p("글"))) + &cell("", &(p("앞") + &h("둘째 제목"))))]) + &p("뒤");
    let d = e.open("제목.odt", &body);
    // 제목 끝에서 Enter면 본문 문단이다.
    d.ok(vec![enter(at(0, 0, 0, 2)), insert(at(0, 0, 1, 0), "새 글")]);
    let saved = d.saved();
    assert!(saved.contains("text:outline-level=\"2\">제목</text:h><text:p") && saved.contains(">새 글</text:p>"), "{saved}");
    // 제목 가운데는 칸 안에서 종류를 보일 길이 없어 나누지 않는다.
    d.refused(vec![enter(at(0, 0, 0, 1))], ErrorCode::OdtEditUnsupported);
    // 맨 앞이면 위에 빈 문단이 생긴다.
    d.ok(vec![enter(at(0, 1, 1, 0))]);
    assert_eq!(d.cell(0, 1), ["앞", "", "둘째 제목"]);
    assert!(d.saved().contains(&h("둘째 제목")));
    d.undone(2);
}

#[test]
fn merged_and_repeated_cells() {
    let e = env();
    let body = p("앞") + &table(&[
        &(cell(" table:number-columns-spanned=\"2\"", &p("제목 칸")) + "<table:covered-table-cell/>"),
        &cell(" table:number-columns-repeated=\"2\"", &p("같은 값")),
        &(cell("", &p("가")) + &cell("", &p("나"))),
    ]);
    let d = e.open("합침.odt", &body);
    // 화면 칸: 합친 칸, 되풀이 둘, 가, 나.
    assert_eq!(d.page()[1].1, [["제목 칸"], ["같은 값"], ["같은 값"], ["가"], ["나"]]);
    d.refused(vec![insert(at(1, 1, 0, 0), "새")], ErrorCode::PartLocked);
    d.refused(vec![insert(at(1, 2, 0, 0), "새")], ErrorCode::PartLocked);
    d.refused(vec![delete(at(1, 2, 0, 0), at(1, 2, 0, 1))], ErrorCode::PartLocked);
    d.refused(vec![enter(at(1, 2, 0, 0))], ErrorCode::PartLocked);
    d.ok(vec![insert(at(1, 0, 0, 0), "큰 ")]);
    d.ok(vec![insert(at(1, 4, 0, 1), "다")]);
    assert_eq!(d.saved(), body.replace("제목 칸", "큰 제목 칸").replace(">나<", ">나다<"));
    d.undone(2);
}

/// 잠긴 칸의 글도 찾되 잠긴 곳이라고 답한다. 그것을 뺀 나머지는 한 번에 바뀐다.
#[test]
fn text_in_locked_cells_is_found_locked() {
    let e = env();
    let body = p("앞 값") + &table(&[&cell(" table:number-columns-repeated=\"2\"", &p("같은 값")), &(cell("", &p("가 값")) + &cell("", &p("나")))]);
    let d = e.open("찾기.odt", &body);
    let found = e.m.find(&d.id, "값".into()).unwrap().matches;
    assert_eq!(found.iter().map(|m| m.locked).collect::<Vec<_>>(), [false, true, true, false]);
    let one = |m: &FindMatch| EditCmd::ReplaceRange { start: m.start.clone(), end: m.end.clone(), text: "수".into(), expect: m.text.clone() };
    d.ok(found.iter().rev().filter(|m| !m.locked).map(one).collect());
    assert_eq!(d.saved(), body.replace("앞 값", "앞 수").replace("가 값", "가 수"));
    d.undone(1);
}

#[test]
fn locked_cells_say_so() {
    let e = env();
    let nested = table(&[&cell("", &p("안"))]);
    let row = [
        cell(" office:value-type=\"float\" office:value=\"1000\"", &p("1,000")),
        cell(" office:value-type=\"date\" office:date-value=\"2026-01-02\"", &p("2026-01-02")),
        cell("", &(nested + &p("밖"))),
        cell("", &format!("<text:list><text:list-item>{}</text:list-item></text:list>", p("항목"))),
        cell("", &(p("줄<text:bookmark text:name=\"b\"/>바꿈") + &p("글"))),
    ]
    .concat();
    let d = e.open("잠김.odt", &(p("앞") + &table(&[&row]) + &p("뒤")));
    for c in 0..4 {
        d.refused(vec![insert(at(1, c, 0, 0), "새")], ErrorCode::PartLocked);
        assert_eq!(e.m.compose(&d.id, at(1, c, 0, 0), "ㄱ".into()).map(|_| ()), Err(ErrorCode::PartLocked));
    }
    // 칸은 열려 있고 문단 하나만 잠겼다.
    d.refused(vec![insert(at(1, 4, 0, 0), "새")], ErrorCode::PartLocked);
    d.refused(vec![join(at(1, 4, 1, 0))], ErrorCode::PartLocked);
    d.ok(vec![insert(at(1, 4, 1, 0), "새 ")]);
    // 표 문단 자체의 글, 없는 칸, 칸과 본문에 걸친 범위.
    d.refused(vec![insert(body_at(1, 0), "새")], ErrorCode::PartLocked);
    d.refused(vec![insert(at(1, 9, 0, 0), "새")], ErrorCode::PartLocked);
    d.refused(vec![insert(at(0, 0, 0, 0), "새")], ErrorCode::PartLocked);
    d.refused(vec![insert(at(1, 4, 9, 0), "새")], ErrorCode::BadPosition);
    d.refused(vec![delete(body_at(0, 0), at(1, 4, 1, 1))], ErrorCode::BadPosition);
    d.refused(vec![delete(body_at(0, 0), body_at(2, 0))], ErrorCode::PartLocked);
    // 칸 합치기는 아직 받지 않는다. 글자 모양은 잠긴 문단만 거절한다.
    d.refused(vec![EditCmd::TableMerge { table: grid_table(1), range: CellRange { top: 0, left: 0, bottom: 0, right: 1 } }], ErrorCode::OdtEditUnsupported);
    let props = CharProps { bold: Some(true), ..Default::default() };
    d.refused(vec![EditCmd::FormatChars { start: at(1, 4, 0, 0), end: at(1, 4, 0, 1), props: props.clone() }], ErrorCode::PartLocked);
    d.ok(vec![EditCmd::FormatChars { start: at(1, 4, 1, 0), end: at(1, 4, 1, 1), props }]);
    d.undone(2);
}

#[test]
fn formatting_inside_cells_is_kept_or_refused() {
    let e = env();
    let t1 = |t: &str| format!("<text:span text:style-name=\"T1\">{t}</text:span>");
    let body = |x: &str| p("앞") + &table(&[&cell("", &p(x))]);
    let d = e.open("서식.odt", &body(&format!("가{}라", t1("나다"))));
    d.ok(vec![insert(at(1, 0, 0, 2), "새")]);
    assert_eq!(d.saved(), body(&format!("가{}라", t1("나새다"))));
    d.ok(vec![enter(at(1, 0, 0, 3))]);
    assert_eq!(d.saved(), body(&format!("가{}</text:p><text:p text:style-name=\"P1\">{}라", t1("나새"), t1("다"))));
    d.undone(2);
}

#[test]
fn editing_around_a_table() {
    let e = env();
    let body = form();
    let d = e.open("둘레.odt", &body);
    // 표를 품은 문단 끝에서 Enter: 표 뒤에 새 문단.
    d.ok(vec![enter(body_at(1, 0)), insert(body_at(2, 0), "사이")]);
    assert_eq!(d.page().iter().map(|r| r.0.as_str()).collect::<Vec<_>>(), ["앞", "", "사이", "뒤"]);
    assert_eq!(d.page()[1].1.len(), 4);
    let saved = d.saved();
    assert!(saved.contains("</table:table><text:p") && saved.contains(">사이</text:p>"), "{saved}");
    // 표 앞에 문단을 더해도 칸 자리는 원본 칸을 가리킨다.
    d.ok(vec![enter(body_at(0, 1)), insert(body_at(1, 0), "새 줄")]);
    assert_eq!(d.page()[2].1.len(), 4);
    d.ok(vec![insert(at(2, 1, 0, 0), "김")]);
    d.ok(vec![enter(at(2, 1, 0, 1))]);
    assert_eq!(d.cell(2, 1), ["김", "홍길동"]);
    let saved = d.saved();
    assert!(saved.contains(&(p("김") + &p("홍길동"))), "{saved}");
    // 표 앞 문단을 지워도 표는 남는다.
    d.ok(vec![delete(body_at(0, 0), body_at(1, 3))]);
    d.saved();
    d.refused(vec![delete(body_at(0, 0), body_at(2, 1))], ErrorCode::PartLocked);
    d.undone(5);
}

#[test]
fn enter_after_a_table_that_opens_the_document() {
    let e = env();
    let body = table(&[&cell("", &p("칸"))]) + &p("뒤");
    let d = e.open("첫표.odt", &body);
    d.ok(vec![enter(body_at(0, 0))]);
    assert_eq!(d.page().iter().map(|r| r.1.len()).collect::<Vec<_>>(), [1, 0, 0]);
    d.saved();
    d.ok(vec![insert(at(0, 0, 0, 0), "새 ")]);
    d.saved();
    d.ok(vec![join(body_at(1, 0))]);
    assert_eq!(d.saved(), body.replace(">칸<", ">새 칸<"));
    d.undone(3);
}

#[test]
fn one_batch_over_many_places() {
    let e = env();
    let d = e.open("한꺼번에.odt", &form());
    // 모두 바꾸기: 본문과 여러 칸.
    let caret = d.ok(vec![insert(body_at(0, 1), "X"), insert(at(1, 0, 0, 0), "X"), insert(at(1, 1, 0, 3), "X"), insert(body_at(2, 0), "X")]);
    assert_eq!(caret, body_at(2, 1));
    let want = form().replace(">앞<", ">앞X<").replace("이름", "X이름").replace("홍길동", "홍길동X").replace(">뒤<", ">X뒤<");
    assert_eq!(d.saved(), want);
    d.undo();
    // 여러 칸 비우기(칸마다 지우기 하나).
    let clear = |c: u32, n: u32| delete(at(1, c, 0, 0), at(1, c, 0, n));
    d.ok(vec![clear(0, 2), clear(1, 3), clear(2, 2)]);
    assert_eq!(d.page()[1].1, [[""], [""], [""], [""]]);
    d.saved();
    d.undo();
    // 칸 안 여러 줄 붙여넣기.
    d.ok(vec![insert(at(1, 1, 0, 0), "가"), enter(at(1, 1, 0, 1)), insert(at(1, 1, 1, 0), "나"), enter(at(1, 1, 1, 1))]);
    assert_eq!(d.cell(1, 1), ["가", "나", "홍길동"]);
    assert!(d.saved().contains(&(p("가") + &p("나") + &p("홍길동"))));
    d.undo();
    // 칸 여럿에 문단 나누기가 섞여도 받는다.
    let caret = d.ok(vec![enter(at(1, 0, 0, 1)), enter(at(1, 1, 0, 1))]);
    assert_eq!(caret, at(1, 1, 1, 0));
    d.saved();
    d.undo();
    // 본문 문단이 늘면 표 자리가 밀리므로 칸과 한 묶음으로는 받지 않는다.
    d.refused(vec![enter(body_at(0, 1)), insert(at(2, 1, 0, 0), "X")], ErrorCode::OdtEditUnsupported);
    d.undone(0);
}

#[test]
fn composing_in_a_cell() {
    let e = env();
    let d = e.open("조합.odt", &form());
    e.m.compose(&d.id, at(1, 1, 0, 3), "ㄱ".into()).unwrap();
    e.m.compose(&d.id, at(1, 1, 0, 3), "가".into()).unwrap();
    e.m.compose(&d.id, at(1, 1, 0, 3), "".into()).unwrap();
    d.ok(vec![insert(at(1, 1, 0, 3), "가")]);
    assert_eq!(d.saved(), form().replace("홍길동", "홍길동가"));
    d.undone(1);
}

#[test]
fn undo_and_redo_reach_saved_states() {
    let e = env();
    let d = e.open("되돌리기.odt", &form());
    d.ok(vec![enter(at(1, 1, 0, 1))]);
    let split = d.saved();
    d.ok(vec![insert(at(1, 1, 1, 2), "님")]);
    let typed = d.saved();
    d.undo();
    assert_eq!(d.saved(), split);
    d.undo();
    assert_eq!(d.saved(), d.body);
    e.m.redo(&d.id).unwrap();
    assert_eq!(d.saved(), split);
    e.m.redo(&d.id).unwrap();
    assert_eq!(d.saved(), typed);
    // 저장한 것을 다시 열어 고친다.
    let again = d.saved();
    let d2 = e.open("다시.odt", &again);
    d2.ok(vec![join(at(1, 1, 1, 0))]);
    assert_eq!(d2.saved(), form().replace("홍길동", "홍길동님"));
}

struct Rng(u64);

impl Rng {
    fn below(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % n.max(1) as u64) as usize
    }
}

/// 칸과 본문을 마구 고치고 되돌린다: 받은 고침은 모두 저장되고, 저장본의 글은 화면과 같고, 끝까지 되돌리면 받은 바이트다.
#[test]
fn random_cell_edits_always_save() {
    let mut r = Rng(0x5eed_0d7c_e115_0001);
    let e = env();
    let t = |x: &str| format!("<text:span text:style-name=\"T1\">{x}</text:span>");
    let (mut accepted, mut denied) = (0, 0);
    for round in 0..3 {
        let cells = [
            cell("", &p(&format!("가나{}바사", t("다라마")))),
            cell("", &(p("하나 둘") + &h("제목") + &p(&t("셋넷")))),
            cell("", ""),
            "<table:table-cell/>".to_owned(),
            cell(" office:value-type=\"float\" office:value=\"1\"", &p("1")),
            cell("", &(p("아자") + &p("줄<text:bookmark text:name=\"b\"/>바꿈") + &p("차카"))),
        ];
        let t1 = table(&[&cells[..3].concat(), &cells[3..].concat()]);
        let body = if round == 0 { t1.clone() + &p("끝") } else { p("처음") + &t1 + &p("사이") + &t1 + &h("끝 제목") };
        let d = e.open(&format!("무작위{round}.odt"), &body);
        let mut depth = 0;
        for _ in 0..40 {
            let page = d.page();
            let para = r.below(page.len()) as u32;
            let grid = &page[para as usize].1;
            let len = |s: &str| s.chars().count();
            let c = (!grid.is_empty() && r.below(6) > 0).then(|| r.below(grid.len()) as u32);
            let paras: Vec<usize> = match c {
                Some(c) => grid[c as usize].iter().map(|s| len(s)).collect(),
                None => page.iter().map(|r| len(&r.0)).collect(),
            };
            let spot = |p, o| c.map_or(body_at(p, o), |c| at(para, c, p, o));
            let q = r.below(paras.len());
            let o = r.below(paras[q] + 1);
            let token = ["a", " ", "b c", "\t", "<&>", "\n"][r.below(6)];
            let cmds = match r.below(9) {
                0 | 1 => vec![insert(spot(q as u32, o as u32), token)],
                2 | 3 => vec![enter(spot(q as u32, o as u32))],
                4 => vec![enter(spot(q as u32, if r.below(2) == 0 { 0 } else { paras[q] as u32 }))],
                5 => vec![join(spot(q as u32, 0))],
                6 | 7 => {
                    let z = (q + r.below(3)).min(paras.len() - 1);
                    let y = r.below(paras[z] + 1);
                    let (a, b) = if z == q { (o.min(y), o.max(y)) } else { (o, y) };
                    let mut v = vec![delete(spot(q as u32, a as u32), spot(z as u32, b as u32))];
                    if r.below(2) == 0 {
                        v.push(insert(spot(q as u32, a as u32), token));
                    }
                    v
                }
                _ => {
                    if depth > 0 {
                        d.undo();
                        depth -= 1;
                    }
                    continue;
                }
            };
            match d.edit(cmds.clone()) {
                Ok(_) => {
                    accepted += 1;
                    depth += 1;
                    d.saved();
                }
                Err(ErrorCode::OdtEditUnsupported | ErrorCode::PartLocked) => {
                    denied += 1;
                    assert_eq!(d.page(), page, "{cmds:?}");
                }
                Err(other) => panic!("{other:?}: {cmds:?}"),
            }
        }
        // 할 일이 없는 고침은 되돌리기 묶음을 남기지 않는다: 되돌릴 것이 없을 때까지.
        for _ in 0..depth {
            let _ = e.m.undo(&d.id);
        }
        assert_eq!(e.m.save_now(&d.id).unwrap(), SaveState::Saved);
        assert_eq!(std::fs::read(&d.path).unwrap(), d.orig, "끝까지 되돌림");
    }
    assert!(accepted > 40 && denied > 5, "{accepted} {denied}");
}

/// 많은 칸을 여는 데 걸리는 시간을 함께 본다(표 하나에 칸 600개).
#[test]
fn many_cells_open_and_save() {
    let e = env();
    let row = cell("", &p("가")) + &cell("", &p("나")) + &cell("", &p("다"));
    let rows: Vec<&str> = (0..200).map(|_| row.as_str()).collect();
    let body = p("앞") + &table(&rows);
    let d = e.open("긴 표.odt", &body);
    d.ok(vec![insert(at(1, 599, 0, 1), "끝")]);
    let k = body.rfind("다</text:p>").unwrap() + "다".len();
    assert_eq!(d.saved(), format!("{}끝{}", &body[..k], &body[k..]));
}

// ───────────────────────── 줄과 칸 ─────────────────────────

fn grid_table(para: u32) -> TableRef {
    TableRef { section: 0, para, cell: vec![], control: if para == 0 { 2 } else { 0 } }
}

fn row_at(para: u32, row: u16, below: bool) -> EditCmd {
    EditCmd::TableInsertRow { table: grid_table(para), row, below }
}

fn col_at(para: u32, col: u16, right: bool) -> EditCmd {
    EditCmd::TableInsertCol { table: grid_table(para), col, right }
}

fn drop_rows(para: u32, top: u16, bottom: u16) -> EditCmd {
    EditCmd::TableDeleteRows { table: grid_table(para), top, bottom }
}

fn drop_cols(para: u32, left: u16, right: u16) -> EditCmd {
    EditCmd::TableDeleteCols { table: grid_table(para), left, right }
}

/// 넣은 줄만 생기고 다른 줄은 바이트까지 그대로다. 새 칸은 위 칸의 모양을 잇고, 고친 칸은 제 줄을 따라간다.
#[test]
fn a_new_row_is_the_only_change() {
    let e = env();
    let d = e.open("줄.odt", &form());
    d.ok(vec![row_at(1, 0, true)]);
    let new = "<table:table-row><table:table-cell><text:p text:style-name=\"P1\"></text:p></table:table-cell><table:table-cell><text:p text:style-name=\"P1\"></text:p></table:table-cell></table:table-row>";
    let first = format!("{}</table:table-row>", cell(" office:value-type=\"string\"", &p("홍길동")));
    assert_eq!(d.saved(), d.body.replacen(&first, &format!("{first}{new}"), 1));
    d.ok(vec![insert(at(1, 2, 0, 0), "새 이름")]);
    d.ok(vec![insert(at(1, 4, 0, 2), " 끝")]);
    d.ok(vec![enter(at(1, 2, 0, 1))]);
    let saved = d.saved();
    assert!(saved.contains(&format!("{}{}", p("새"), p(" 이름").replace("> 이름", "><text:s/>이름"))), "{saved}");
    assert!(saved.contains(&p("날짜 끝")));
    d.ok(vec![drop_rows(1, 0, 0)]);
    let saved = d.saved();
    assert!(!saved.contains("홍길동") && saved.contains("날짜 끝"), "{saved}");
    d.undone(5);
}

#[test]
fn columns_come_and_go() {
    let e = env();
    let body = p("앞") + "<table:table table:name=\"표\"><table:table-column table:style-name=\"A\" table:number-columns-repeated=\"2\"/><table:table-column table:style-name=\"C\"/><table:table-row>"
        + &["가", "나", "다"].map(|t| cell(" table:style-name=\"X\"", &p(t))).concat()
        + "</table:table-row><table:table-row>"
        + &cell(" table:style-name=\"Y\" table:number-columns-spanned=\"2\"", &p("넓은 칸"))
        + "<table:covered-table-cell/>"
        + &cell("", &p("끝"))
        + "</table:table-row></table:table>";
    let d = e.open("칸.odt", &body);
    d.ok(vec![col_at(1, 1, true)]);
    let saved = d.saved();
    assert!(saved.contains("<table:table-column table:style-name=\"A\" table:number-columns-repeated=\"3\"/><table:table-column table:style-name=\"C\"/>"), "{saved}");
    assert!(saved.contains(&format!("{}{}", cell(" table:style-name=\"X\"", &p("나")), cell(" table:style-name=\"X\"", &p("")))), "{saved}");
    d.undone(1);
    d.ok(vec![drop_cols(1, 0, 0)]);
    let saved = d.saved();
    assert!(saved.contains("<table:table-column table:style-name=\"A\"/>") && !saved.contains("가") && saved.contains("넓은 칸"), "{saved}");
    d.undone(1);
    d.refused(vec![drop_cols(1, 0, 2)], ErrorCode::LastCol);
}

/// 제목 줄을 모두 지우면 그 묶음도 없어진다. 제목 줄 아래에 넣은 줄은 제목이 아니다. 되풀이되던 줄은 남은 만큼만 되풀이된다.
#[test]
fn groups_and_repeats() {
    let e = env();
    let row = |attrs: &str, t: &str| format!("<table:table-row{attrs}>{}</table:table-row>", cell("", &p(t)));
    let body = p("앞")
        + "<table:table table:name=\"표\"><table:table-column/><table:table-header-rows>"
        + &row("", "제목")
        + "</table:table-header-rows>"
        + &row(" table:number-rows-repeated=\"3\"", "")
        + &row("", "끝")
        + "</table:table>";
    let d = e.open("묶음.odt", &body);
    d.ok(vec![row_at(1, 0, true)]);
    let saved = d.saved();
    assert!(saved.contains(&format!("</table:table-header-rows>{}", row("", ""))), "{saved}");
    d.undone(1);
    d.ok(vec![drop_rows(1, 0, 0)]);
    assert_eq!(d.saved(), body.replace("<table:table-header-rows>", "").replace("</table:table-header-rows>", "").replace(&row("", "제목"), ""));
    d.undone(1);
    d.ok(vec![drop_rows(1, 2, 2)]);
    assert_eq!(d.saved(), body.replace("repeated=\"3\"", "repeated=\"2\""));
    // 되풀이되던 줄의 가운데에 넣는다.
    d.undone(1);
    d.ok(vec![row_at(1, 2, false)]);
    d.ok(vec![insert(at(1, 2, 0, 0), "가운데")]);
    let saved = d.saved();
    assert!(saved.contains(&format!("{}{}{}", row("", ""), row("", "가운데"), row(" table:number-rows-repeated=\"2\"", ""))), "{saved}");
}

/// 셈식이 든 표의 짜임은 바꾸지 않는다. 표로 옮길 수 없는 표, 다른 표 명령도 받지 않는다.
#[test]
fn shapes_that_cannot_change() {
    let e = env();
    let sum = cell(" office:value-type=\"float\" office:value=\"3\" table:formula=\"ooow:sum &lt;A1:A2&gt;\"", &p("3"));
    let d = e.open("셈.odt", &(p("앞") + &table(&[&cell("", &p("1")), &sum])));
    d.refused(vec![row_at(1, 0, true)], ErrorCode::OdtEditUnsupported);
    d.undone(0);
    let d = e.open("양식.odt", &form());
    d.refused(vec![EditCmd::TableMerge { table: grid_table(1), range: CellRange { top: 0, left: 0, bottom: 0, right: 1 } }], ErrorCode::OdtEditUnsupported);
}

/// 줄·칸 넣기와 빼기, 칸 글 고치기, 되돌리기를 섞어도 받은 고침은 저장되고 저장본의 글이 화면과 같다. 모두 되돌리면 받은 바이트다.
#[test]
fn random_shapes_always_save() {
    let e = env();
    let c = |attrs: &str, t: &str| cell(attrs, &p(t));
    let covered = "<table:covered-table-cell/>";
    let docs = [
        form(),
        p("앞") + &table(&[
            &(c(" table:number-columns-spanned=\"2\" table:number-rows-spanned=\"2\"", "큰 칸") + covered + &c("", "가")),
            &(covered.to_owned() + covered + &c(" table:number-rows-spanned=\"2\"", "긴 칸")),
            &(c("", "나") + &c(" table:style-name=\"X\"", "") + covered),
            &(c(" table:number-columns-repeated=\"2\"", "되풀이") + "<table:table-cell/>"),
        ]) + &p("뒤"),
        p("앞") + "<table:table table:name=\"표\"><table:table-columns><table:table-column table:number-columns-repeated=\"3\"/></table:table-columns><table:table-header-rows><table:table-row>"
            + &["하나", "둘", "셋"].map(|t| c("", t)).concat()
            + "</table:table-row></table:table-header-rows><table:table-rows><table:table-row table:number-rows-repeated=\"3\">"
            + &c("", "") + &c(" table:number-columns-repeated=\"2\"", "")
            + "</table:table-row></table:table-rows></table:table>",
    ];
    let (mut took, mut refused) = (0, 0);
    let rounds: u64 = std::env::var("ODT_ROUNDS").ok().and_then(|v| v.parse().ok()).unwrap_or(3);
    for (n, body) in docs.iter().enumerate() {
        for seed in 1..=rounds {
            let mut rng = Rng(0x9E37_79B9_7F4A_7C15 ^ (n as u64 * 977 + seed));
            let d = e.open(&format!("{n}-{seed}.odt"), body);
            let mut log = Vec::new();
            let mut depth = 0usize;
            for _ in 0..24 {
                let cells = d.page()[1].1.clone();
                let i = rng.below(cells.len());
                let p = rng.below(cells[i].len());
                let len = cells[i][p].chars().count();
                let (a, b) = (rng.below(len + 1), rng.below(len + 1));
                let spot = |o: usize| at(1, i as u32, p as u32, o as u32);
                let (r, k) = (rng.below(5) as u16, rng.below(4) as u16);
                let cmd = match rng.below(11) {
                    0 | 1 => insert(spot(a), ["글", " 띄움", "<&>"][rng.below(3)]),
                    2 => delete(spot(a.min(b)), spot(a.max(b))),
                    3 => enter(spot(a)),
                    4 | 5 => row_at(1, r, rng.below(2) > 0),
                    6 => col_at(1, k, rng.below(2) > 0),
                    7 => drop_rows(1, r, r + rng.below(2) as u16),
                    8 => drop_cols(1, k, k),
                    _ => {
                        d.undo();
                        depth = depth.saturating_sub(1);
                        log.push("되돌리기".to_owned());
                        d.saved();
                        continue;
                    }
                };
                log.push(format!("{cmd:?}"));
                match d.edit(vec![cmd]) {
                    Ok(_) => {
                        took += 1;
                        depth += 1;
                    }
                    Err(ErrorCode::PartLocked | ErrorCode::OdtEditUnsupported | ErrorCode::BadPosition | ErrorCode::LastRow | ErrorCode::LastCol) => refused += 1,
                    Err(c) => panic!("{c:?}\n{}", log.join("\n")),
                }
                println!("문서 {n} 씨앗 {seed}: {}", log.last().unwrap());
                d.saved();
            }
            while e.m.undo(&d.id).unwrap().is_some() {}
            d.undone(0);
        }
    }
    assert!(took > refused, "받은 {took}, 거절 {refused}");
}

/// 보호된 표나 칸이 있으면 줄과 칸을 바꾸지 않는다. 지우면 보호된 것이 없어진다.
#[test]
fn a_protected_table_keeps_its_shape() {
    let e = env();
    let row = |a: &str, b: &str| format!("<table:table-row>{}{}</table:table-row>", cell(a, &p("가")), cell(b, &p("나")));
    let rows = |guard: &str| row("", "") + &row(guard, "") + &row("", "");
    let table = |attr: &str, guard: &str| p("앞") + &format!("<table:table table:name=\"표\"{attr}><table:table-column table:number-columns-repeated=\"2\"/>{}</table:table>", rows(guard)) + &p("뒤");
    let locked = " table:protected=\"true\"";
    for (name, body) in [("표.odt", table(locked, "")), ("칸.odt", table("", locked))] {
        let d = e.open(name, &body);
        for cmd in [drop_rows(1, 1, 1), row_at(1, 0, true), drop_cols(1, 0, 0), col_at(1, 0, true)] {
            d.refused(vec![cmd], ErrorCode::OdtEditUnsupported);
        }
    }
    let d = e.open("안 보호.odt", &table(" table:protected=\"false\"", ""));
    d.ok(vec![drop_rows(1, 1, 1)]);
}
