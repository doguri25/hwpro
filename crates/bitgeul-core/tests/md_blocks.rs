//! W2: 마크다운에서 제목과 목록 만들기(세션 길). 종류 바꾸기, Enter·합치기 뒤의 종류, 되돌리기, 저장 바이트, 거절, 그리고
//! 무작위 고침이 늘 저장되는지. 줄머리·빈 줄 규칙의 글자 그대로의 기대는 `markdown/write.rs` 단위 시험에 있다.
//! `cargo test -p bitgeul-core --all-features --test md_blocks`

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use bitgeul_core::clock::ManualClock;
use bitgeul_core::config::{CoreConfig, SaveTiming};
use bitgeul_core::engine::ParaKind;
use bitgeul_core::markdown::{self, FragKind, SourceMap};
use bitgeul_core::protocol::{
    Align, BlockKind, CellStep, DocStatus, EditCmd, EditResult, ErrorCode, ParaProps, SaveState, TableRef, TextPos,
};
use bitgeul_core::session::DocManager;
use tempfile::TempDir;

const LONG: Duration = Duration::from_secs(60);
const BODY: ParaKind = ParaKind::Body;
const DASH: ParaKind = ParaKind::Item { depth: 0, ordered: false };

struct Env {
    m: DocManager,
    dir: TempDir,
    clock: Arc<ManualClock>,
    _data: TempDir,
}

fn env() -> Env {
    let dir = tempfile::tempdir().unwrap();
    let data = tempfile::tempdir().unwrap();
    let clock = Arc::new(ManualClock::new(1_000_000));
    let mut cfg = CoreConfig::new(data.path().to_path_buf());
    cfg.clock = clock.clone();
    cfg.save = SaveTiming { quiet_ms: 50, max_interval_ms: 200 };
    cfg.temp_roots = Vec::new();
    Env { m: DocManager::with_config(Arc::new(cfg)), dir, clock, _data: data }
}

impl Env {
    fn open_file(&self, path: &Path) -> String {
        let s = self.m.open_path(path);
        let s = self.m.wait_settled(&s.doc_id, LONG).unwrap();
        assert!(matches!(s.status, DocStatus::Ready { .. }), "{s:?}");
        s.doc_id
    }

    fn open(&self, src: &str) -> Doc<'_> {
        let path = self.dir.path().join("글.md");
        std::fs::write(&path, src).unwrap();
        Doc { e: self, id: self.open_file(&path), path }
    }
}

/// 열린 마크다운 문서 하나.
struct Doc<'a> {
    e: &'a Env,
    id: String,
    path: PathBuf,
}

impl Doc<'_> {
    fn edit(&self, cmds: Vec<EditCmd>) -> Result<EditResult, ErrorCode> {
        self.e.m.edit(&self.id, cmds)
    }

    #[track_caller]
    fn ok(&self, cmd: EditCmd) -> EditResult {
        self.edit(vec![cmd]).unwrap()
    }

    #[track_caller]
    fn many(&self, cmds: Vec<EditCmd>) -> EditResult {
        self.edit(cmds).unwrap()
    }

    fn undo(&self) {
        assert!(self.e.m.undo(&self.id).unwrap().is_some());
    }

    /// 지금 최상위 문단마다 (종류, 글).
    fn screen(&self) -> Vec<(ParaKind, String)> {
        let out = Arc::new(Mutex::new(Vec::new()));
        let o = out.clone();
        self.e
            .m
            .engine_for_test(&self.id, move |e| {
                let rows = e.para_texts().into_iter().map(|r| {
                    let kind = e.para_kind(r.1).unwrap_or_else(|| panic!("지은 모양이어야 한다: {} {}", r.1, r.2));
                    (kind, r.2)
                });
                *o.lock().unwrap() = rows.collect();
            })
            .unwrap();
        let v = out.lock().unwrap().clone();
        v
    }

    /// 저장하고 파일 글을 준다. 다시 읽은 종류·글이 화면(빈 문단 빼고)과 같은지도 본다.
    #[track_caller]
    fn save(&self) -> String {
        let shown = self.screen();
        assert_eq!(self.e.m.save_now(&self.id).unwrap(), SaveState::Saved, "저장이 막혔다: {shown:?}");
        let saved = String::from_utf8(std::fs::read(&self.path).unwrap()).unwrap();
        let shown: Vec<_> = shown.into_iter().filter(|r| !r.1.is_empty()).collect();
        assert_eq!(read_back(&saved), shown, "다시 읽은 것 = 화면\n{saved}");
        saved
    }

    /// 문단의 표의 (컨트롤, 세로줄 수).
    fn table(&self, para: u32) -> (u32, usize) {
        let out = Arc::new(Mutex::new((0, 0)));
        let o = out.clone();
        self.e.m.engine_for_test(&self.id, move |e| *o.lock().unwrap() = e.table_shape(para).unwrap()).unwrap();
        let v = *out.lock().unwrap();
        v
    }

    fn close(self) {
        self.e.m.close(&self.id).unwrap();
    }
}

/// 화면 글에서 칸을 가르는 글자.
const CELL: char = '\u{1f}';

/// 파일을 다시 읽은 조각마다 (종류, 글). 지운 조각의 자리에 남긴 빈칸 하나짜리 글은 뺀다.
fn read_back(src: &str) -> Vec<(ParaKind, String)> {
    let map = SourceMap::parse(src.as_bytes()).unwrap();
    let rows = map.blocks().into_iter().map(|b| {
        let depth = b.depth.saturating_sub(1);
        let kind = match &b.kind {
            FragKind::Heading { level, .. } => ParaKind::Heading(*level),
            FragKind::Para if b.depth == 0 => BODY,
            FragKind::Para => ParaKind::Follow { depth },
            FragKind::ListItemPara { marker } => ParaKind::Item { depth, ordered: marker.starts_with(|c: char| c.is_ascii_digit()) },
            FragKind::CodeBlock => ParaKind::Code,
            _ => BODY,
        };
        // 표는 칸마다의 글로 견준다(화면 글도 그렇다).
        let cells = |t: &markdown::Table| t.rows.iter().flat_map(|r| &r.cells).map(|c| format!("{CELL}{}", c.text)).collect();
        let text = match &b.table {
            Some(t) => cells(t),
            None if b.kind == FragKind::Rule => "―――".to_owned(),
            // 문서 폴더에 없는 그림은 글로 보인다.
            None if b.pic.is_some() => format!("[그림] {} ({})", b.text, b.pic.as_ref().unwrap().path),
            None => b.text,
        };
        (kind, text)
    });
    rows.filter(|r| r.1 != " ").collect()
}

fn pos(para: u32, offset: u32) -> TextPos {
    TextPos { section: 0, para, offset, cell: vec![] }
}

fn put(para: u32, offset: u32, text: &str) -> EditCmd {
    EditCmd::InsertText { at: pos(para, offset), text: text.into() }
}

fn enter(para: u32, offset: u32) -> EditCmd {
    EditCmd::SplitParagraph { at: pos(para, offset) }
}

fn join(para: u32) -> EditCmd {
    EditCmd::JoinWithPrevious { at: pos(para, 0) }
}

fn set(from: u32, to: u32, block: BlockKind) -> EditCmd {
    EditCmd::SetBlockKind { start: pos(from, 0), end: pos(to, 0), block }
}

fn rows(want: &[(ParaKind, &str)]) -> Vec<(ParaKind, String)> {
    want.iter().map(|(k, t)| (*k, t.to_string())).collect()
}

#[test]
fn typed_mark_becomes_heading_and_undo_returns_the_mark() {
    let e = env();
    let d = e.open("");
    // 화면이 보내는 그대로: `# `까지 친 뒤 커서 자리에서 "종류 정하고 기호 지우기"를 한 요청으로.
    d.ok(put(0, 0, "# "));
    let kind = EditCmd::SetBlockKind { start: pos(0, 2), end: pos(0, 2), block: BlockKind::Heading(1) };
    let r = d.many(vec![kind, EditCmd::DeleteRange { from: pos(0, 0), to: pos(0, 2) }]);
    assert_eq!((r.caret.pos.para, r.caret.pos.offset), (0, 0));
    assert_eq!(d.screen(), rows(&[(ParaKind::Heading(1), "")]));
    // 되돌리면 커서가 친 글자 뒤에 있어 이어 칠 수 있다.
    let back = e.m.undo(&d.id).unwrap().unwrap();
    assert_eq!((back.caret.pos.para, back.caret.pos.offset), (0, 2));
    assert_eq!(d.screen(), rows(&[(BODY, "# ")]));
    assert_eq!(d.save(), "\\# ".replace("\\# ", "\\#&#32;"));
    e.m.redo(&d.id).unwrap().unwrap();
    d.ok(put(0, 0, "제목"));
    assert_eq!(d.save(), "# 제목");
}

#[test]
fn write_a_whole_document_by_hand() {
    let e = env();
    let d = e.open("");
    d.ok(set(0, 0, BlockKind::Heading(1)));
    d.ok(put(0, 0, "제목"));
    let r = d.ok(enter(0, 2));
    assert_eq!((r.caret.pos.para, r.caret.pos.offset), (1, 0));
    d.ok(set(1, 1, BlockKind::Bullet));
    d.ok(put(1, 0, "하나"));
    d.ok(enter(1, 2));
    d.ok(put(2, 0, "둘"));
    d.ok(enter(2, 1));
    // 빈 항목에서 Enter: 문단이 늘지 않고 본문이 된다.
    let r = d.ok(enter(3, 0));
    assert_eq!((r.caret.pos.para, r.caret.pos.offset), (3, 0));
    d.ok(put(3, 0, "본문"));
    assert_eq!(d.screen(), rows(&[(ParaKind::Heading(1), "제목"), (DASH, "하나"), (DASH, "둘"), (BODY, "본문")]));
    assert_eq!(d.save(), "# 제목\n\n- 하나\n- 둘\n\n본문");
    // 다시 열어도 같은 종류다.
    let (path, shown) = (d.path.clone(), d.screen());
    d.close();
    let d = Doc { e: &e, id: e.open_file(&path), path };
    assert_eq!(d.screen(), shown);
}

#[test]
fn set_kind_changes_only_its_line_and_undo_restores_bytes() {
    let e = env();
    let src = "# 제목\n\n첫 문단\n\n둘째 문단  \n\n* 가\n* 나\n\n1. 하나\n2. 둘\n\n끝\n";
    let d = e.open(src);
    let step = |cmd: EditCmd, want: &str| {
        d.ok(cmd);
        assert_eq!(d.save(), want);
        d.undo();
        assert_eq!(d.save(), src);
    };
    step(set(1, 1, BlockKind::Heading(3)), &src.replace("첫 문단", "### 첫 문단"));
    step(set(2, 2, BlockKind::Bullet), &src.replace("둘째 문단  \n\n", "* 둘째 문단\n"));
    step(set(0, 0, BlockKind::Body), &src.replace("# 제목", "제목"));
    step(set(3, 3, BlockKind::Body), &src.replace("* 가\n", "가\n\n"));
    step(set(6, 6, BlockKind::Heading(2)), &src.replace("1. 하나\n2. 둘", "1. 하나\n\n## 둘"));
    // 범위의 문단 모두, 되돌리기 한 번에 모두.
    step(set(1, 2, BlockKind::Number), &src.replace("첫 문단\n\n둘째 문단  ", "1. 첫 문단\n2. 둘째 문단"));
    // 저장한 뒤 처음 종류로 돌려도 처음 바이트가 된다.
    for (p, turned, first, want) in [
        (1, BlockKind::Heading(2), BlockKind::Body, src.replace("첫 문단", "## 첫 문단")),
        (3, BlockKind::Body, BlockKind::Bullet, src.replace("* 가\n", "가\n\n")),
    ] {
        d.ok(set(p, p, turned));
        assert_eq!(d.save(), want);
        d.ok(set(p, p, first));
        assert_eq!(d.save(), src);
    }
    // 이미 그 종류면 바뀌지 않는다.
    d.ok(set(3, 4, BlockKind::Bullet));
    assert_eq!(d.save(), src);
}

#[test]
fn enter_rules() {
    let e = env();
    let d = e.open("# 제목 글\n\n- 가나\n- 다\n");
    // 제목 끝 → 본문, 가운데 → 둘 다 제목, 맨 앞 → 위에 빈 본문.
    d.ok(enter(0, 4));
    assert_eq!(d.screen()[..2], rows(&[(ParaKind::Heading(1), "제목 글"), (BODY, "")]));
    d.undo();
    d.ok(enter(0, 2));
    assert_eq!(d.screen()[..2], rows(&[(ParaKind::Heading(1), "제목"), (ParaKind::Heading(1), " 글")]));
    d.undo();
    let r = d.ok(enter(0, 0));
    assert_eq!((r.caret.pos.para, r.caret.pos.offset), (1, 0));
    d.ok(put(0, 0, "머리"));
    assert_eq!(d.screen()[..2], rows(&[(BODY, "머리"), (ParaKind::Heading(1), "제목 글")]));
    assert_eq!(d.save(), "머리\n\n# 제목 글\n\n- 가나\n- 다\n");
    d.undo();
    d.undo();
    // 목록 항목 → 같은 목록의 다음 항목.
    d.ok(enter(1, 1));
    assert_eq!(d.screen()[1..3], rows(&[(DASH, "가"), (DASH, "나")]));
    assert_eq!(d.save(), "# 제목 글\n\n- 가\n- 나\n- 다\n");
    // 목록 가운데의 빈 항목 → 본문(목록이 둘로 갈라진다). 되돌리기 한 번이면 빈 항목이 돌아온다.
    d.ok(enter(2, 1));
    d.ok(enter(3, 0));
    assert_eq!(d.screen()[3], (BODY, String::new()));
    d.ok(put(3, 0, "사이"));
    assert_eq!(d.save(), "# 제목 글\n\n- 가\n- 나\n\n사이\n\n- 다\n");
    d.undo();
    d.undo();
    assert_eq!(d.screen()[3], (DASH, String::new()));
}

#[test]
fn join_rules() {
    let e = env();
    let src = "# 제목\n\n본문\n\n- 가\n- 나\n\n## 끝\n";
    let d = e.open(src);
    // 앞 종류를 따른다. 제목에 붙은 글도 제목 글자다(되읽기가 되는 것이 그 증거다).
    let r = d.ok(join(1));
    assert_eq!((r.caret.pos.para, r.caret.pos.offset), (0, 2));
    assert_eq!(d.screen()[0], (ParaKind::Heading(1), "제목본문".into()));
    assert_eq!(d.save(), "# 제목본문\n\n- 가\n- 나\n\n## 끝\n");
    d.undo();
    assert_eq!(d.save(), src);
    d.ok(join(4));
    assert_eq!(d.screen()[3], (DASH, "나끝".into()));
    assert_eq!(d.save(), "# 제목\n\n본문\n\n- 가\n- 나끝\n");
    // 되돌리면 커서가 Backspace를 친 자리(뒤 문단 처음)로 온다.
    let back = e.m.undo(&d.id).unwrap().unwrap();
    assert_eq!((back.caret.pos.para, back.caret.pos.offset), (4, 0));
    // 앞 문단이 비었으면 뒤 문단의 종류를 지킨다.
    d.ok(EditCmd::DeleteRange { from: pos(1, 0), to: pos(1, 2) });
    d.ok(join(2));
    assert_eq!(d.screen()[1], (DASH, "가".into()));
    assert_eq!(d.save(), "# 제목\n\n- 가\n- 나\n\n## 끝\n");
    d.undo();
    d.undo();
    // 여러 문단 지우기: 앞에 남는 글이 있으면 앞 종류, 없으면 뒤 종류.
    d.ok(EditCmd::DeleteRange { from: pos(0, 1), to: pos(2, 0) });
    assert_eq!(d.screen()[0], (ParaKind::Heading(1), "제가".into()));
    assert_eq!(d.save(), "# 제가\n\n- 나\n\n## 끝\n");
    d.undo();
    d.ok(EditCmd::DeleteRange { from: pos(0, 0), to: pos(1, 1) });
    assert_eq!(d.screen()[0], (BODY, "문".into()));
    assert_eq!(d.save(), "문\n\n- 가\n- 나\n\n## 끝\n");
    d.undo();
    assert_eq!(d.save(), src);
}

#[test]
fn locked_and_nested_are_refused() {
    let e = env();
    let src = "- 가\n  - 안\n- 나\n\n  딸린 글\n- 다\n\n밑줄 제목\n===\n\n<b>표</b>\n\n![굵게](a.png)\n\n끝\n";
    let d = e.open(src);
    let shown = d.screen();
    let at = |t: &str| shown.iter().position(|r| r.1 == t).unwrap_or_else(|| panic!("{t}: {shown:?}")) as u32;
    for (t, code) in [
        ("가", ErrorCode::MdBlockKind),
        ("안", ErrorCode::MdBlockKind),
        ("나", ErrorCode::MdBlockKind),
        ("딸린 글", ErrorCode::MdBlockKind),
        ("밑줄 제목", ErrorCode::MdBlockKind),
        ("[그림] 굵게 (a.png)", ErrorCode::PartLocked),
    ] {
        assert_eq!(d.edit(vec![set(at(t), at(t), BlockKind::Heading(2))]).map(|_| ()), Err(code), "{t}");
        assert_eq!(e.m.format_state(&d.id, pos(at(t), 0), pos(at(t), 0)).unwrap().block, None, "{t}");
    }
    // 하나라도 안 되면 묶음 전체를 하지 않는다. 틀린 수준도 거절이다.
    assert!(d.edit(vec![put(at("끝"), 0, "가"), set(at("[그림] 굵게 (a.png)"), at("끝"), BlockKind::Body)]).is_err());
    for n in [0, 7] {
        assert_eq!(d.edit(vec![set(at("끝"), at("끝"), BlockKind::Heading(n))]).map(|_| ()), Err(ErrorCode::BadArgs));
    }
    assert_eq!(d.screen(), shown);
    assert_eq!(d.save(), src);
    // 되는 문단의 종류는 모양 상태에 실린다.
    let state = |a, b| e.m.format_state(&d.id, pos(a, 0), pos(b, 0)).unwrap().block;
    assert_eq!(state(at("다"), at("다")), Some(BlockKind::Bullet));
    assert_eq!(state(at("끝"), at("끝")), Some(BlockKind::Body));
}

#[test]
fn hancom_refuses_block_kind_and_odt_refuses_new_headings() {
    let e = env();
    let hwpx = e.dir.path().join("글.hwpx");
    std::fs::write(&hwpx, bitgeul_core::testkit::hwpx_fixture(1)).unwrap();
    let id = e.open_file(&hwpx);
    assert_eq!(e.m.edit(&id, vec![set(0, 0, BlockKind::Bullet)]).map(|_| ()), Err(ErrorCode::BadArgs));
    assert_eq!(e.m.format_state(&id, pos(0, 0), pos(0, 0)).unwrap().block, None);
    let odt = e.dir.path().join("글.odt");
    let orig = bitgeul_core::testkit::odt_sample();
    std::fs::write(&odt, &orig).unwrap();
    let id = e.open_file(&odt);
    let state = |id: &str, p: u32| e.m.format_state(id, pos(p, 0), pos(p, 0)).unwrap().block;
    assert_eq!(state(&id, 0), Some(BlockKind::Heading(1)));
    // ODT에서는 제목으로 바꾸지 못한다. 글머리표와 번호 목록, 본문은 된다(`tests/odt_list.rs`).
    for p in [0, 1] {
        assert_eq!(e.m.edit(&id, vec![set(p, p, BlockKind::Heading(2))]).map(|_| ()), Err(ErrorCode::OdtEditUnsupported));
    }
    e.m.edit(&id, vec![set(0, 1, BlockKind::Bullet)]).unwrap();
    assert_eq!([0, 1, 2].map(|p| state(&id, p)), [Some(BlockKind::Bullet), Some(BlockKind::Bullet), Some(BlockKind::Body)]);
    assert_eq!(e.m.save_now(&id).unwrap(), SaveState::Saved);
    let copy = odt.with_file_name("다시.odt");
    std::fs::copy(&odt, &copy).unwrap();
    let again = e.open_file(&copy);
    assert_eq!([0, 1, 2].map(|p| state(&again, p)), [0, 1, 2].map(|p| state(&id, p)));
    e.m.undo(&id).unwrap().unwrap();
    assert_eq!(e.m.save_now(&id).unwrap(), SaveState::Saved);
    assert!(std::fs::read(&odt).unwrap() == orig, "되돌리면 받은 바이트");
}

#[test]
fn screen_numbers_start_from_the_source() {
    let e = env();
    let d = e.open("7. 가\n8. 나\n\n본문\n\n- 다\n  - 라\n");
    let svg = || {
        // 글자 사이 태그를 걷어 낸 글.
        let s = e.m.render_svg(&d.id, 0).unwrap();
        let mut out = String::new();
        s.split('<').for_each(|p| out.push_str(p.split_once('>').map_or("", |x| x.1)));
        out.replace([' ', '\n'], "")
    };
    let text = svg();
    for want in ["7.가", "8.나", "•다", "◦라"] {
        assert!(text.contains(want), "{want}: {text}");
    }
    // 가운데 본문을 번호로: 앞 목록에서 이어 센다.
    d.ok(set(2, 2, BlockKind::Number));
    assert!(svg().contains("9.본문"), "{}", svg());
    // 앞 항목이 본문이 되면 원문 번호에서 다시 시작한다.
    d.undo();
    d.ok(set(0, 0, BlockKind::Body));
    assert!(svg().contains("8.나"), "{}", svg());
}

/// 여러 줄을 한 묶음으로 넣을 때(붙여넣기·요약 넣기)는 빈 줄에서도 문단이 늘어난다: 뒤 명령의 자리가 그렇게 셈해져 온다.
#[test]
fn pasted_blank_lines_keep_every_paragraph() {
    let e = env();
    let paste = |p: u32, o: u32| vec![put(p, o, "가"), enter(p, o + 1), enter(p + 1, 0), put(p + 2, 0, "나")];
    let d = e.open("- 하나\n- 둘\n\n끝\n");
    d.many(paste(0, 2));
    assert_eq!(d.screen().into_iter().map(|r| r.1).collect::<Vec<_>>(), ["하나가", "", "나", "둘", "끝"]);
    let saved = d.save();
    assert_eq!(saved, "- 하나가\n- 나\n- 둘\n\n끝\n");
    d.undo();
    assert_eq!(d.save(), "- 하나\n- 둘\n\n끝\n");
    // 마지막 항목과 빈 항목에서도 같다.
    let d = e.open("- 하나\n");
    d.many(paste(0, 2));
    assert_eq!(d.save(), "- 하나가\n- 나\n");
    // 고른 글을 지우며 친 Enter는 그대로 Enter다.
    let d = e.open("- 하나\n- 둘\n");
    d.many(vec![EditCmd::DeleteRange { from: pos(1, 0), to: pos(1, 1) }, enter(1, 0)]);
    assert_eq!(d.screen(), rows(&[(DASH, "하나"), (BODY, "")]));
}

/// 매달릴 항목이 없어져도 글은 저장된다: 빈 항목에 빈칸을 두거나, 빠진 층에 빈칸 항목을 놓는다.
#[test]
fn orphaned_items_still_save() {
    let e = env();
    // 글을 지운 항목에 딸린 글이 있다.
    let d = e.open("- 가\n\n  딸린 글\n- 나\n");
    d.ok(EditCmd::DeleteRange { from: pos(0, 0), to: pos(0, 1) });
    assert_eq!(d.save(), "- &#32;\n\n  딸린 글\n- 나\n");
    // 바깥 항목을 지워 새 안쪽 항목의 부모가 없다.
    let d = e.open("- 가\n  - 나\n    - 다\n  - 라\n");
    d.ok(enter(2, 1));
    d.ok(put(3, 0, "새"));
    d.ok(EditCmd::DeleteRange { from: pos(0, 1), to: pos(2, 1) });
    let saved = d.save();
    assert_eq!(saved, "- 가\n  - &#32;\n    - 새\n  - 라\n");
    let shown: Vec<_> = d.screen().into_iter().filter(|r| !r.1.is_empty()).collect();
    assert_eq!(read_back(&saved), shown);
}

// ───────────────────────── 무작위 ─────────────────────────

struct Rng(u64);

impl Rng {
    fn below(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % n.max(1) as u64) as usize
    }
}

/// 표에 하는 고침 하나.
fn in_table(d: &Doc, para: u32, shown: &str, words: &[&str], rng: &mut Rng) -> EditCmd {
    let (control, cols) = d.table(para);
    let cells: Vec<&str> = shown.split(CELL).skip(1).collect();
    let rows = cells.len() / cols;
    let table = TableRef { section: 0, para, cell: vec![], control };
    let i = rng.below(cells.len());
    let len = cells[i].chars().count();
    let at = |o: usize| TextPos { section: 0, para, offset: o as u32, cell: vec![CellStep { control, cell: i as u32, para: 0 }] };
    let (row, col) = (rng.below(rows) as u16, rng.below(cols) as u16);
    let (a, b) = (rng.below(len + 1), rng.below(len + 1));
    match rng.below(12) {
        0..=2 => EditCmd::InsertText { at: at(a), text: words[rng.below(words.len())].into() },
        3 => EditCmd::SplitParagraph { at: at(a) },
        4 | 5 => EditCmd::DeleteRange { from: at(a.min(b)), to: at(a.max(b)) },
        6 => EditCmd::TableInsertRow { table, row, below: rng.below(2) > 0 },
        7 => EditCmd::TableInsertCol { table, col, right: rng.below(2) > 0 },
        8 => EditCmd::TableDeleteRows { table, top: row, bottom: (row + rng.below(2) as u16).min(rows as u16 - 1) },
        9 => EditCmd::TableDeleteCols { table, left: col, right: col },
        10 => {
            let align = [Align::Left, Align::Center, Align::Right, Align::Justify][rng.below(4)];
            EditCmd::FormatParas { start: at(0), end: at(0), props: ParaProps { align: Some(align), ..ParaProps::default() } }
        }
        _ => EditCmd::TableDelete { table },
    }
}

/// 넣기·나누기·합치기·여러 문단 지우기·종류 바꾸기·되돌리기를 섞어도 저장이 늘 되고, 다시 읽은 글·종류가 화면과 같다.
/// 받지 않은 명령은 정해진 까닭(잠김, 바꿀 수 없는 종류)뿐이다. 모두 되돌리면 처음 바이트로 돌아온다.
#[test]
fn random_edits_always_save_and_read_back() {
    let docs = [
        "",
        "가\n",
        "# 제목\n글\n## 둘째\n- 가\n- 나\n- 다\n\n끝",
        "- 가\n  - 나\n    - 다\n  - 라\n- 마\n\n  딸린 글\n- 바\n\n본문\n",
        "9. 가\n   - 나\n10. 다\n11. 라\n\n    딸린 글\n\n1. 새\n1. 새둘\n\n* 별\n* 표\n",
        "밑줄 제목\n===\n\n가\n* 나\n+ 다\n1) 라\n\n| 표 |\n|---|\n| 칸 |\n\n끝\n",
        "\u{feff}---\ntitle: 글\n---\n\n# 가 ##\n\n- # 목록 안 제목\n- 나\n\n```\n코드\n```\n- - 다\n  - 라\n",
        "가\r\n\r\n- 나\r\n- 다\r\n\r\n1. 라\r\n   1. 마\r\n\r\n바",
        "글\n\n이름 | 값\n:-- | --:\n가 | `1\\|2`\n**나**\n\n| 줄  | 맞춤 |\n| --- | ---- |\n| 1   | 2<br>3 |\n",
        "> 인용\n\n- 가\n\n- 나\n\n<!-- 줄 -->\n\n- 다\n-\n- 라\n\n\n\n마\n***\n바\n",
    ];
    let words = ["가나", "- 빼기", "# 샵", "1. 번호", " 앞", "뒤 ", "*별*", "=", "+", "한 줄 글", "|", "    네 칸"];
    let env = env();
    let mut refused = 0;
    let check = |d: &Doc, log: &[String], n: usize, seed: u64| {
        let (shown, src) = (d.screen(), docs[n]);
        let state = env.m.save_now(&d.id).unwrap();
        let saved = String::from_utf8(std::fs::read(&d.path).unwrap()).unwrap();
        assert_eq!(state, SaveState::Saved, "문서 {n} 씨앗 {seed} {src:?}\n{}\n화면 {shown:#?}", log.join("\n"));
        // 빈칸 하나짜리 글은 지운 조각의 자리와 가릴 수 없어 양쪽에서 뺀다.
        let want: Vec<_> = shown.into_iter().filter(|r| !r.1.is_empty() && r.1 != " ").collect();
        assert_eq!(read_back(&saved), want, "문서 {n} 씨앗 {seed} {src:?}\n{}\n{saved}", log.join("\n"));
    };
    // 문서마다 씨앗 하나와, 만들면서 저장이 막히는 자리를 찾아낸 씨앗들. `MD_BLOCKS_ROUNDS`를 주면 그만큼 더 돈다.
    // 500번부터는 빈 줄이 낀 여러 줄 넣기(붙여넣기)도 섞는다.
    let found = [(1, 2), (3, 12), (3, 29), (3, 54), (6, 3), (3, 501), (4, 501), (6, 501)];
    let rounds: u64 = std::env::var("MD_BLOCKS_ROUNDS").ok().and_then(|v| v.parse().ok()).unwrap_or(1);
    for (n, src) in docs.iter().enumerate() {
        for seed in (1..=rounds).chain(found.iter().filter(|f| f.0 == n && f.1 > rounds).map(|f| f.1)) {
            let mut rng = Rng(0x9E37_79B9_7F4A_7C15 ^ (n as u64 * 131 + seed));
            let d = env.open(src);
            let mut log: Vec<String> = Vec::new();
            for _ in 0..36 {
                let shown = d.screen();
                let table = |p: usize| shown[p].1.starts_with(CELL);
                let len = |p: usize| if table(p) { 0 } else { shown[p].1.chars().count() };
                let p = rng.below(shown.len());
                let spot = |rng: &mut Rng, p: usize| match rng.below(3) {
                    0 => 0,
                    1 => len(p) as u32,
                    _ => rng.below(len(p) + 1) as u32,
                };
                let o = spot(&mut rng, p);
                // 연달아 친 글이 한 묶음으로 합쳐지지 않게 한다.
                env.clock.advance(5_000);
                if table(p) && rng.below(4) > 0 {
                    let cmd = in_table(&d, p as u32, &shown[p].1, &words, &mut rng);
                    log.push(format!("{cmd:?}"));
                    match d.edit(vec![cmd]) {
                        Ok(_) => {}
                        Err(ErrorCode::PartLocked | ErrorCode::LastRow | ErrorCode::LastCol) => refused += 1,
                        Err(c) => panic!("문서 {n} 씨앗 {seed}: {c:?}\n{}", log.join("\n")),
                    }
                    check(&d, &log, n, seed);
                    continue;
                }
                if seed >= 500 && rng.below(5) == 0 {
                    let (x, y) = (words[rng.below(words.len())], words[rng.below(words.len())]);
                    let (l, p32) = (x.chars().count() as u32, p as u32);
                    let cmds = vec![put(p32, o, x), enter(p32, o + l), enter(p32 + 1, 0), put(p32 + 2, 0, y)];
                    log.push(format!("여러 줄 {cmds:?}"));
                    match d.edit(cmds) {
                        Ok(_) => {
                            // 줄마다 제 문단에 들어가고 다른 문단은 그대로다.
                            let mut want: Vec<String> = shown.iter().map(|r| r.1.clone()).collect();
                            let at = want[p].char_indices().nth(o as usize).map_or(want[p].len(), |c| c.0);
                            let tail = want[p].split_off(at);
                            want[p].push_str(x);
                            want.splice(p + 1..p + 1, [String::new(), format!("{y}{tail}")]);
                            let got: Vec<String> = d.screen().into_iter().map(|r| r.1).collect();
                            assert_eq!(got, want, "문서 {n} 씨앗 {seed}\n{}", log.join("\n"));
                        }
                        Err(ErrorCode::PartLocked | ErrorCode::MdBlockKind) => refused += 1,
                        Err(c) => panic!("문서 {n} 씨앗 {seed}: {c:?}\n{}", log.join("\n")),
                    }
                    check(&d, &log, n, seed);
                    continue;
                }
                let cmd = match rng.below(13) {
                    12 => EditCmd::TableCreate { at: pos(p as u32, o), rows: 1 + rng.below(3) as u16, cols: 1 + rng.below(3) as u16 },
                    0..=2 => put(p as u32, o, words[rng.below(words.len())]),
                    3..=5 => enter(p as u32, o),
                    6 if p > 0 => join(p as u32),
                    7 => {
                        let q = (p + rng.below(3)).min(shown.len() - 1);
                        let (a, b) = (o, spot(&mut rng, q));
                        let (a, b) = if p == q { (a.min(b), a.max(b)) } else { (a, b) };
                        EditCmd::DeleteRange { from: pos(p as u32, a), to: pos(q as u32, b) }
                    }
                    8 => {
                        let _ = env.m.undo(&d.id).unwrap();
                        log.push("되돌리기".into());
                        continue;
                    }
                    9 => {
                        let _ = env.m.redo(&d.id).unwrap();
                        log.push("다시 하기".into());
                        continue;
                    }
                    k => {
                        let kinds = [BlockKind::Body, BlockKind::Heading(1), BlockKind::Heading(3), BlockKind::Bullet, BlockKind::Number];
                        let q = if k == 10 { p } else { (p + rng.below(3)).min(shown.len() - 1) };
                        set(p as u32, q as u32, kinds[rng.below(kinds.len())])
                    }
                };
                log.push(format!("{cmd:?}"));
                match d.edit(vec![cmd]) {
                    Ok(_) => {}
                    Err(ErrorCode::PartLocked | ErrorCode::MdBlockKind) => refused += 1,
                    // 목록 가운데처럼 표를 두면 뒤 항목이 자리를 잃는 곳이 있다.
                    Err(ErrorCode::MdEditUnsupported) if log.last().is_some_and(|l| l.starts_with("TableCreate")) => refused += 1,
                    Err(c) => panic!("문서 {n} 씨앗 {seed}: {c:?}\n{}", log.join("\n")),
                }
                check(&d, &log, n, seed);
            }
            while env.m.undo(&d.id).unwrap().is_some() {}
            assert_eq!(d.save(), *src, "모두 되돌리면 처음 바이트");
            d.close();
        }
    }
    assert!(refused > 0, "거절되는 조합도 섞여야 한다");
}

/// 굵은 글로 시작하는 항목도 할 일이 된다. 상자가 뒤 글의 굵게를 이으면 다른 프로그램은 할 일로 읽지 않는다.
#[test]
fn a_task_box_before_bold_text_is_plain() {
    let e = env();
    for (src, want) in [("- **중요** 일\n", "- [ ] **중요** 일\n"), ("- ~~지난~~ 일\n", "- [ ] ~~지난~~ 일\n"), ("- 그냥 일\n", "- [ ] 그냥 일\n")] {
        let d = e.open(src);
        d.ok(put(0, 0, "☐ "));
        assert_eq!(d.save(), want);
        d.undo();
        assert_eq!(d.save(), src);
        d.close();
    }
}

/// 원문 보기: 가로줄 앞에 빈 문단이 있어도 뒤의 줄이 제 문단을 가리킨다.
#[test]
fn a_rule_after_a_blank_paragraph_keeps_the_lines_in_step() {
    let e = env();
    let d = e.open("가\n\n---\n\n나\n\n다\n");
    d.ok(enter(0, 1));
    let lines = e.m.source(&d.id).unwrap().lines;
    let of = |t: &str| lines.iter().find(|l| l.text == t).map(|l| (l.para, l.changed));
    assert_eq!((of("---"), of("나"), of("다")), (Some((Some(2), false)), Some((Some(3), false)), Some((Some(4), false))));
    d.close();
}
