//! 마크다운 차례 만들기와 새로 고치기(`MakeToc`, 세션 길): 제목으로 가는 링크만 든 겹 글머리표 목록.
//! 저장 바이트, 되돌리기, 다시 읽기, 거절, 그리고 무작위 고침.
//! `cargo test -p bitgeul-core --all-features --test md_toc` (`MD_TOC_ROUNDS`, `MD_TOC_SEED`)

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use bitgeul_core::clock::ManualClock;
use bitgeul_core::config::{CoreConfig, SaveTiming};
use bitgeul_core::markdown::{Block, FragKind, SourceMap};
use bitgeul_core::protocol::{BlockKind, CellStep, DocStatus, EditCmd, EditResult, ErrorCode, SaveState, TextPos};
use bitgeul_core::session::DocManager;
use tempfile::TempDir;

struct Env {
    m: DocManager,
    dir: TempDir,
    clock: Arc<ManualClock>,
    _data: TempDir,
}

fn env() -> Env {
    let (dir, data) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let clock = Arc::new(ManualClock::new(1_000_000));
    let mut cfg = CoreConfig::new(data.path().to_path_buf());
    cfg.clock = clock.clone();
    cfg.save = SaveTiming { quiet_ms: 50, max_interval_ms: 200 };
    cfg.temp_roots = Vec::new();
    Env { m: DocManager::with_config(Arc::new(cfg)), dir, clock, _data: data }
}

struct Doc<'a> {
    e: &'a Env,
    id: String,
    path: PathBuf,
}

impl Env {
    fn open(&self, src: &str) -> Doc<'_> {
        self.open_as("글.md", src)
    }

    fn open_as(&self, name: &str, src: &str) -> Doc<'_> {
        let path = self.dir.path().join(name);
        std::fs::write(&path, src).unwrap();
        let s = self.m.open_path(&path);
        let s = self.m.wait_settled(&s.doc_id, Duration::from_secs(60)).unwrap();
        assert!(matches!(s.status, DocStatus::Ready { .. }), "{s:?}");
        Doc { e: self, id: s.doc_id, path }
    }
}

fn pos(para: u32, offset: u32) -> TextPos {
    TextPos { section: 0, para, offset, cell: vec![] }
}

fn toc(para: u32, depth: Option<u8>, refresh: bool) -> EditCmd {
    EditCmd::MakeToc { at: pos(para, 0), depth, refresh }
}

impl Doc<'_> {
    fn edit(&self, cmd: EditCmd) -> Result<EditResult, ErrorCode> {
        self.e.clock.advance(5_000);
        self.e.m.edit(&self.id, vec![cmd])
    }

    #[track_caller]
    fn ok(&self, cmd: EditCmd) -> EditResult {
        self.edit(cmd).unwrap()
    }

    #[track_caller]
    fn undo(&self) -> &Self {
        assert!(self.e.m.undo(&self.id).unwrap().is_some());
        self
    }

    #[track_caller]
    fn saved(&self, want: &str) -> &Self {
        assert_eq!(self.e.m.save_now(&self.id).unwrap(), SaveState::Saved);
        assert_eq!(std::fs::read_to_string(&self.path).unwrap(), want);
        self
    }

    fn disk(&self) -> String {
        assert_eq!(self.e.m.save_now(&self.id).unwrap(), SaveState::Saved);
        std::fs::read_to_string(&self.path).unwrap()
    }
}

#[test]
fn a_toc_is_made_of_nested_links_and_undone_at_once() {
    let e = env();
    let src = "# 계획서\n\n머리글\n\n## 추진 배경\n\n글\n\n### 필요성\n\n#### 깊은 것\n\n## 추진 배경\n\n##\n\n## [링크]가 든 **굵은** `제목` *a_b*\n\n끝\n";
    let d = e.open(src);
    let r = d.ok(toc(1, None, false));
    let list = "- [추진 배경](#추진-배경)\n  - [필요성](#필요성)\n    - [깊은 것](#깊은-것)\n- [추진 배경](#추진-배경-1)\n- [\\[링크\\]가 든 굵은 제목 a\\_b](#링크가-든-굵은-제목-a_b)\n";
    let want = src.replace("머리글\n\n", &format!("머리글\n\n{list}\n"));
    d.saved(&want);
    // 커서는 차례 바로 뒤의 문단.
    assert_eq!(r.caret.pos, pos(7, 0));
    // 다시 읽어도 같다: 새로 고칠 것이 없다.
    let again = e.open_as("다시.md", &want);
    let same = again.ok(toc(0, None, true));
    assert_eq!(same.revision, again.ok(toc(0, None, true)).revision);
    again.saved(&want);
    // 되돌리기 한 번.
    d.undo().saved(src);
}

#[test]
fn levels_follow_the_title_and_the_asked_depth() {
    let e = env();
    // 1수준이 둘이면 1수준부터.
    let src = "# 하나\n\n## 가\n\n### 나\n\n# 둘\n";
    let d = e.open(src);
    d.ok(toc(0, Some(2), false));
    d.saved("# 하나\n\n- [하나](#하나)\n  - [가](#가)\n- [둘](#둘)\n\n## 가\n\n### 나\n\n# 둘\n");
    // 맨 앞의 하나뿐인 1수준은 뺀다. 한 수준만.
    let src = "# 이름\n\n## 가\n\n### 나\n\n## 다\n";
    let d = e.open_as("2.md", src);
    d.ok(toc(0, Some(1), false));
    d.saved("# 이름\n\n- [가](#가)\n- [다](#다)\n\n## 가\n\n### 나\n\n## 다\n");
    // 기본은 세 수준. 건너뛴 수준은 한 단계만.
    let src = "글\n\n## 가\n\n#### 나\n\n##### 다\n\n###### 라\n";
    let d = e.open_as("3.md", src);
    d.ok(toc(0, None, false));
    d.saved("글\n\n- [가](#가)\n  - [나](#나)\n    - [다](#다)\n\n## 가\n\n#### 나\n\n##### 다\n\n###### 라\n");
}

/// 마크다운의 목록은 세 겹까지만 고칠 수 있다. 더 깊이 물어도 세 수준까지 담고, 설명을 단 줄의 제목이 더 깊어지면 그 줄은 셋째 겹에 남는다.
#[test]
fn a_toc_goes_three_levels_deep() {
    let e = env();
    let heads = "## 가\n\n### 나\n\n#### 다\n\n##### 라\n\n###### 마\n\n## 바\n";
    let three = format!("글\n\n- [가](#가)\n  - [나](#나)\n    - [다](#다)\n- [바](#바)\n\n{heads}");
    for depth in [4, 5, 7] {
        let d = e.open_as(&format!("깊이 {depth}.md"), &format!("글\n\n{heads}"));
        d.ok(toc(0, Some(depth), false));
        d.saved(&three);
        // 차례 안에서 물어도, 이어서 새로 고쳐도 그대로다.
        d.ok(toc(1, Some(depth), false));
        d.ok(toc(0, None, true));
        d.saved(&three).undo().saved(&format!("글\n\n{heads}"));
        settles(&e, &format!("있던 것 {depth}"), &format!("글\n\n- [가](#가)\n- [바](#바)\n\n{heads}"), Some(depth), &three);
    }
    let told = "글\n\n- [가](#가)\n  - [나](#나)\n    - [다](#다)\n    - [라](#라 \"설명\")\n\n## 가\n\n### 나\n\n#### 다\n\n#### 라\n";
    let lines = "- [가](#가)\n  - [나](#나)\n    - [다](#다)\n    - [라](#라 \"설명\")\n";
    let same = |name: &str, src: &str, edits: &[Vec<EditCmd>], want: &str| assert_eq!(after(&e, name, src, edits), (want.to_owned(), want.to_owned()), "{name}");
    let down = told.replace("#### 라", "##### 라");
    settles(&e, "넷째 수준으로", &down, None, &down);
    same("다른 제목도 고침", told, &[vec![kind(8, BlockKind::Heading(5))], vec![put(5, 0, "새 ")]], &lines.replace("[가](#가)", "[새 가](#새-가)"));
    assert_eq!(after(&e, "글도 고침", told, &[vec![kind(8, BlockKind::Heading(5)), put(8, 0, "새 ")]]).0, lines.replace("[라](#라 ", "[새 라](#새-라 "));
    // 셋째 겹보다 깊은 바깥 제목은 함께 담지 않는다.
    let fifth = format!("글\n\n- [가](#가)\n  - [마](#마 \"설명\")\n- [바](#바)\n\n{heads}");
    let want = format!("글\n\n- [가](#가)\n  - [나](#나)\n    - [다](#다)\n    - [마](#마 \"설명\")\n- [바](#바)\n\n{heads}");
    settles(&e, "다섯째 수준", &fifth, None, &want);
    settles(&e, "얕게 물음", &fifth, Some(1), &want);
    // 설명을 단 문서의 이름이 맨 바깥이면 그 아래로 두 수준이다.
    let heads = "# 이름\n\n## 가\n\n### 나\n\n#### 다\n";
    let named = "- [이름](#이름 \"말\")\n  - [가](#가)\n";
    for depth in [None, Some(3), Some(4)] {
        let want = if depth.is_none() { named.to_owned() } else { format!("{named}    - [나](#나)\n") };
        settles(&e, &format!("문서의 이름 {depth:?}"), &format!("{named}\n{heads}"), depth, &format!("{want}\n{heads}"));
    }
}

#[test]
fn refresh_touches_only_changed_lines() {
    let e = env();
    let src = "# 이름\r\n\r\n*  [가](#가)\r\n\r\n    *  [나](#나 \"말\")\r\n\r\n*  [다](#다)\r\n\r\n## 가\r\n\r\n### 나\r\n\r\n## 다\r\n";
    let d = e.open(src);
    let same = d.ok(toc(0, None, true));
    assert_eq!(same.revision, d.ok(toc(1, None, false)).revision, "차례 안에서 /차례도 새로 고침");
    d.saved(src);
    assert_eq!(d.e.m.undo(&d.id).unwrap(), None, "바꾼 것이 없으면 되돌릴 것도 없다");
    // 제목 하나의 글을 바꾼다: 그 줄만.
    d.ok(EditCmd::InsertText { at: pos(6, 1), text: "음".into() });
    let edited = src.replace("## 다\r\n", "## 다음\r\n");
    d.saved(&edited);
    d.ok(toc(0, None, true));
    let want = edited.replace("[다](#다)", "[다음](#다음)");
    d.saved(&want);
    d.undo().saved(&edited);
    // 제목을 더하고 뺀다.
    d.ok(toc(0, None, true));
    d.ok(EditCmd::SetBlockKind { start: pos(5, 0), end: pos(5, 0), block: BlockKind::Body });
    d.ok(toc(0, None, true));
    d.saved("# 이름\r\n\r\n*  [가](#가)\r\n\r\n*  [다음](#다음)\r\n\r\n## 가\r\n\r\n나\r\n\r\n## 다음\r\n");
}

#[test]
fn refresh_adds_lines_in_the_lists_own_style() {
    let e = env();
    let src = "글\n\n+ [나](#나)\n\n## 가\n\n## 나\n\n## 다\n";
    let d = e.open(src);
    d.ok(toc(0, None, true));
    d.saved(&src.replace("+ [나](#나)\n", "+ [가](#가)\n+ [나](#나)\n+ [다](#다)\n"));
    d.undo().saved(src);
}

#[test]
fn a_hand_made_list_is_left_alone() {
    let e = env();
    for (i, list) in [
        "- [누리집](https://a.com)\n- [가](#가)\n",
        "- [가](#가)\n- 그냥 글\n",
        "- [가](#가) 보기\n",
        "- [저기](#없는-것)\n- [여기](#또-없는-것)\n- [가](#가)\n",
        "1. [가](#가)\n2. [나](#나)\n",
        "- [가](#가)\n\n  덧붙임\n",
    ]
    .iter()
    .enumerate()
    {
        let src = format!("글\n\n{list}\n## 가\n\n## 나\n");
        let d = e.open_as(&format!("{i}.md"), &src);
        assert_eq!(d.edit(toc(0, None, true)).unwrap_err(), ErrorCode::NoToc, "{list}");
        d.saved(&src);
    }
}

#[test]
fn places_that_cannot_take_a_toc() {
    let e = env();
    let src = "# 가\n\n- 항목\n\n## 나\n\n| ㄱ |\n|---|\n| ㄴ |\n";
    let d = e.open(src);
    assert_eq!(d.edit(toc(1, None, false)).unwrap_err(), ErrorCode::NotEditable, "목록 안");
    assert_eq!(d.edit(toc(0, None, false)).unwrap_err(), ErrorCode::NotEditable, "글머리표 목록 바로 앞");
    let cell = TextPos { section: 0, para: 3, offset: 0, cell: vec![CellStep { control: 0, cell: 1, para: 0 }] };
    assert_eq!(d.edit(EditCmd::MakeToc { at: cell, depth: None, refresh: false }).unwrap_err(), ErrorCode::NotEditable);
    assert_eq!(d.edit(toc(9, None, false)).unwrap_err(), ErrorCode::BadPosition);
    assert_eq!(d.edit(toc(0, Some(8), false)).unwrap_err(), ErrorCode::BadArgs);
    assert_eq!(d.edit(toc(0, None, true)).unwrap_err(), ErrorCode::NoToc);
    d.saved(src);
    for (i, src) in ["", "글\n", "# 이름뿐\n\n글\n", "##\n"].iter().enumerate() {
        let d = e.open_as(&format!("{i}.md"), src);
        assert_eq!(d.edit(toc(0, None, false)).unwrap_err(), ErrorCode::NoHeadings, "{src:?}");
    }
}

#[test]
fn a_toc_goes_after_any_top_paragraph() {
    let e = env();
    // 제목 뒤, 표 뒤, 문서 끝.
    let d = e.open("## 가\n\n| ㄱ |\n|---|\n| ㄴ |\n");
    d.ok(toc(0, None, false));
    d.saved("## 가\n\n- [가](#가)\n\n| ㄱ |\n|---|\n| ㄴ |\n");
    d.undo().saved("## 가\n\n| ㄱ |\n|---|\n| ㄴ |\n");
    d.ok(toc(1, None, false));
    d.saved("## 가\n\n| ㄱ |\n|---|\n| ㄴ |\n\n- [가](#가)\n");
    // 새 빈 문단이면 그 자리.
    let d = e.open_as("2.md", "## 가\n\n글\n");
    d.ok(EditCmd::SplitParagraph { at: pos(1, 1) });
    d.ok(toc(2, None, false));
    d.saved("## 가\n\n글\n\n- [가](#가)\n");
}

/// 차례를 새로 고친 바이트를 내고, 다시 읽어 더 고칠 것이 없는지와 되돌리기를 본다.
#[track_caller]
fn refreshed(e: &Env, name: &str, src: &str, want: &str) {
    let d = e.open_as(name, src);
    d.ok(toc(0, None, true));
    d.saved(want);
    d.undo().saved(src);
}

#[test]
fn refresh_at_the_edges_of_the_document() {
    let e = env();
    // 문서 맨 앞의 차례: 앞에 넣고 첫 줄을 뺀다.
    refreshed(&e, "1.md", "* [나](#나)\n\n## 가\n\n## 나\n", "* [가](#가)\n* [나](#나)\n\n## 가\n\n## 나\n");
    refreshed(&e, "2.md", "* [옛](#옛)\n* [가](#가)\n\n## 가\n", "* [가](#가)\n\n## 가\n");
    // 표 바로 뒤의 차례에서 첫 줄과 끝 줄.
    let table = "| ㄱ |\n|---|\n| ㄴ |\n";
    let src = format!("{table}\n- [옛](#옛)\n- [가](#가)\n- [나](#나)\n- [끝](#끝)\n\n## 가\n\n## 나\n");
    refreshed(&e, "3.md", &src, &format!("{table}\n- [가](#가)\n- [나](#나)\n\n## 가\n\n## 나\n"));
    let src = format!("{table}\n- [나](#나)\n\n## 가\n\n## 나\n");
    refreshed(&e, "4.md", &src, &format!("{table}\n- [가](#가)\n- [나](#나)\n\n## 가\n\n## 나\n"));
    // 문서 끝의 차례.
    refreshed(&e, "5.md", "## 가\n\n- [가](#가)\n- [옛](#옛)", "## 가\n\n- [가](#가)");
    // 부모의 수준이 바뀌어 아래 줄의 들여쓰기가 달라진다.
    let d = e.open_as("6.md", "글\n\n- [가](#가)\n  - [나](#나)\n    - [다](#다)\n\n## 가\n\n## 나\n\n#### 다\n");
    d.ok(toc(0, None, true));
    d.saved("글\n\n- [가](#가)\n- [나](#나)\n  - [다](#다)\n\n## 가\n\n## 나\n\n#### 다\n");
}

#[test]
fn any_heading_text_stays_a_working_link() {
    let e = env();
    // 태그와 그림은 차례의 글에 들지 않는다.
    let bare = [("![그림](a.png) 뒤", "뒤"), ("<b> & $x^2$ | \\", "& $x^2$ | \\")];
    let texts = ["a ] b [ c", bare[0].0, "`코드` 와 ~~줄~~", bare[1].0, "# 앞 샵 #", "[x] 상자", "☐ 상자", "1) 번호", "- 줄표", "끝\\", "🙂 웃음", "[^1] 각주", "http://a.com 주소", "A  B"];
    for (i, text) in texts.iter().enumerate() {
        for (end, lead) in [("\n", ""), ("", "\u{feff}")] {
            let src = format!("{lead}글\n\n## {text}{end}");
            let d = e.open_as(&format!("{i}{}.md", lead.len()), &src);
            d.ok(toc(0, None, false));
            let out = d.disk();
            assert_eq!(out.ends_with('\n'), !end.is_empty(), "{out:?}");
            assert_eq!(out.starts_with('\u{feff}'), !lead.is_empty(), "{out:?}");
            // 다시 읽으면 링크 하나이고 제목의 글과 이름을 그대로 가리킨다.
            let map = SourceMap::parse(out.as_bytes()).unwrap();
            let blocks = map.blocks();
            let item = blocks.iter().find(|b| matches!(b.kind, FragKind::ListItemPara { .. })).unwrap();
            let want = bare.iter().find(|b| b.0 == *text).map_or(blocks.last().unwrap().text.trim(), |b| b.1);
            assert_eq!(item.text, want, "{out:?}");
            let link = d.e.m.format_state(&d.id, pos(1, 0), pos(1, 1)).unwrap().link.unwrap();
            assert_eq!(address(&map, item), link, "{out:?}");
            let again = e.open_as(&format!("{i}{}b.md", lead.len()), &out);
            let same = again.ok(toc(0, None, true));
            assert_eq!(same.revision, again.ok(toc(0, None, true)).revision);
            again.saved(&out);
            d.undo().saved(&src);
        }
    }
}

/// 새로 고친 바이트, 되돌리기와 다시하기, 그리고 그 파일을 다시 열어 새로 고쳐도 그대로인지를 본다.
#[track_caller]
fn settles(e: &Env, name: &str, src: &str, depth: Option<u8>, want: &str) {
    let d = e.open_as(&format!("{name}.md"), src);
    d.ok(toc(0, depth, true));
    d.saved(want);
    if src != want {
        d.undo().saved(src);
        assert!(e.m.redo(&d.id).unwrap().is_some());
        d.saved(want);
    }
    d.ok(toc(0, depth, true));
    d.saved(want);
    let again = e.open_as(&format!("{name} 다시.md"), want);
    again.ok(toc(0, depth, true));
    again.saved(want);
}

/// 커서 문단 0에서 넣은 바이트와 되돌리기, 다시 열어 새로 고쳐도 그대로인지를 본다.
#[track_caller]
fn lays(e: &Env, name: &str, src: &str, want: &str) {
    let d = e.open_as(&format!("{name}.md"), src);
    d.ok(toc(0, None, false));
    d.saved(want);
    d.undo().saved(src);
    let again = e.open_as(&format!("{name} 다시.md"), want);
    again.ok(toc(0, None, true));
    again.saved(want);
}

const TABLE: &str = "| ㄱ |\n|---|\n| ㄴ |\n";

/// 차례가 문서 맨 앞이거나 표 바로 뒤이고 기호 뒤가 넓은 목록이어도 저장되고, 그 뒤에 친 글도 저장된다.
#[test]
fn wide_lists_at_the_edges_are_saved() {
    let e = env();
    let heads = "# 가\n\n## 다\n\n# 라\n";
    for (i, (pad, deep)) in [("\t", "    - "), ("   ", "    - "), (" ", "  - ")].iter().enumerate() {
        for (j, lead) in ["", TABLE].iter().enumerate() {
            let lead = if lead.is_empty() { String::new() } else { format!("{lead}\n") };
            let src = format!("{lead}-{pad}[가](#가)\n-{pad}[라](#라)\n\n{heads}");
            let want = format!("{lead}-{pad}[가](#가)\n{deep}[다](#다)\n-{pad}[라](#라)\n\n{heads}");
            settles(&e, &format!("{i}{j}"), &src, Some(3), &want);
            // 첫 줄이 사라지는 때.
            let src = format!("{lead}-{pad}[옛](#옛)\n-{pad}[가](#가)\n-{pad}[라](#라)\n\n{heads}");
            settles(&e, &format!("{i}{j}b"), &src, Some(3), &want);
        }
    }
    let d = e.open("-   [가](#가)\n-   [라](#라)\n\n# 가\n\n## 다\n\n# 라\n");
    d.ok(toc(0, Some(3), true));
    d.ok(EditCmd::InsertText { at: pos(5, 1), text: " 끝".into() });
    d.saved("-   [가](#가)\n    - [다](#다)\n-   [라](#라)\n\n# 가\n\n## 다\n\n# 라 끝\n");
}

/// 첫 줄이 지워져도 고치지 않은 다음 줄은 바이트까지 그대로다.
#[test]
fn the_line_after_a_removed_first_line_keeps_its_bytes() {
    let e = env();
    for (i, lead) in [String::new(), format!("{TABLE}\n"), "글\n\n".to_owned()].iter().enumerate() {
        let src = format!("{lead}- [옛](#옛)\n- [가_a](#가_a)\n- [`나`](#나 '말')\n\n## 가_a\n\n## `나`\n");
        settles(&e, &i.to_string(), &src, None, &src.replace("- [옛](#옛)\n", ""));
    }
    // 겹 줄이 맨 위로 올라온다.
    settles(&e, "올림", "- [옛](#옛)\n  - [가](#가)\n  - [나](#나)\n\n## 가\n\n## 나\n", None, "- [가](#가)\n- [나](#나)\n\n## 가\n\n## 나\n");
}

/// 탭으로 겹친 목록이 있는 문서에도 넣는다.
#[test]
fn a_toc_can_be_laid_beside_tab_lists() {
    let e = env();
    let src = "글\n\n## 가\n\n### 나\n\n#### 다\n\n- 하나\n\t- 둘\n\t\t- 셋\n";
    lays(&e, "탭", src, &src.replacen("글\n\n", "글\n\n- [가](#가)\n\t- [나](#나)\n\t\t- [다](#다)\n\n", 1));
    let src = "글\n\n## 가\n\n### 나\n\n#### 다\n\n1.\t하나\n\t- 둘\n\t\t- 셋\n\n-\t넓은 것\n";
    let d = e.open_as("탭 번호.md", src);
    d.ok(toc(0, None, false));
    let (list, _) = read(&d.disk());
    assert_eq!(list[..3].iter().map(|l| (l.0, l.1.as_str())).collect::<Vec<_>>(), [(1, "가"), (2, "나"), (3, "다")]);
    d.undo().saved(src);
}

/// 새 줄이 겹 줄을 데리고 앞에 들어가도 그 목록의 기호를 잇는다.
#[test]
fn new_lines_before_the_list_join_it() {
    let e = env();
    let tail = "## 소개\n\n### 왜\n\n## 설치\n\n### 맥\n\n## 쓰기\n\n";
    for (i, (mark, other)) in [("*", "-"), ("-", "*"), ("+", "-")].iter().enumerate() {
        let old = format!("{mark} [설치](#설치)\n  {mark} [맥](#맥)\n{mark} [쓰기](#쓰기)\n");
        let body: String = (0..6).map(|n| format!("{other} {n}째\n")).collect();
        let src = format!("# 설명서\n\n{old}\n{tail}{body}");
        let want = format!("# 설명서\n\n{mark} [소개](#소개)\n  {mark} [왜](#왜)\n{old}\n{tail}{body}");
        settles(&e, &i.to_string(), &src, None, &want);
    }
}

/// 바로 앞의 다른 목록에 새 줄이 붙지 않는다.
#[test]
fn new_lines_stay_out_of_the_list_above() {
    let e = env();
    let heads = "## 가\n\n## 나\n";
    settles(&e, "1", &format!("* 메모\n\n- [나](#나)\n\n{heads}"), None, &format!("* 메모\n\n- [가](#가)\n- [나](#나)\n\n{heads}"));
    settles(&e, "2", &format!("* 메모\n  - 겹\n\n- [나](#나 \"말\")\n\n{heads}"), None, &format!("* 메모\n  - 겹\n\n- [가](#가)\n- [나](#나 \"말\")\n\n{heads}"));
    settles(&e, "3", "1. 메모\n\n- [나_b](#나_b)\n\n## 가\n\n## 나_b\n", None, "1. 메모\n\n- [가](#가)\n- [나_b](#나_b)\n\n## 가\n\n## 나_b\n");
    // 받은 첫 줄이 사라지고, 앞서 넣은 줄이 맨 앞이 될 때도.
    let d = e.open_as("넣은 줄.md", "- 할 일\n\n*\t[다](#다)\n*\t[**라**](#라 \"말\")\n\n## 다\n\n## 라\n");
    let kind = |p, b| EditCmd::SetBlockKind { start: pos(p, 0), end: pos(p, 0), block: b };
    d.ok(EditCmd::SplitParagraph { at: pos(3, 1) });
    d.ok(kind(4, BlockKind::Heading(2)));
    d.ok(EditCmd::InsertText { at: pos(4, 0), text: "나".into() });
    d.ok(toc(0, None, true));
    d.saved("- 할 일\n\n*\t[다](#다)\n*\t[나](#나)\n*\t[**라**](#라 \"말\")\n\n## 다\n\n## 나\n\n## 라\n");
    d.ok(kind(4, BlockKind::Body));
    d.ok(toc(0, None, true));
    d.saved("- 할 일\n\n*\t[나](#나)\n*\t[**라**](#라 \"말\")\n\n다\n\n## 나\n\n## 라\n");
    // 뒤의 목록에도 붙지 않는다.
    settles(&e, "4", &format!("- [가](#가)\n\n* 메모\n\n{heads}"), None, &format!("- [가](#가)\n- [나](#나)\n\n* 메모\n\n{heads}"));
}

/// 줄이 다 새로 적히거나 깊이가 바뀌어도, 글머리표는 이웃 목록이 아니라 제 목록의 것이다.
#[test]
fn rewritten_lines_keep_their_own_bullet() {
    let e = env();
    let heads = "#### 가\n\n# 나\n\n## 다\n";
    settles(
        &e,
        "뒤 이웃",
        &format!("글\n\n+\t[가](#가)\n+\t[다](#다)\n\n- 뒤 목록\n\n{heads}"),
        None,
        &format!("글\n\n+\t[가](#가)\n+\t[나](#나)\n    + [다](#다)\n\n- 뒤 목록\n\n{heads}"),
    );
    let heads = "## 나\n\n## 다\n";
    settles(
        &e,
        "앞 이웃",
        &format!("이름\n\n- 할 일\n  - 겹\n\n* [이름](#이름)\n    * [나](#나)\n* [다](#다)\n\n{heads}"),
        None,
        &format!("이름\n\n- 할 일\n  - 겹\n\n* [나](#나)\n* [다](#다)\n\n{heads}"),
    );
    settles(
        &e,
        "겹 항목만 남음",
        "글\n\n+\t[이름](#이름)\n\t+\t[나](#나)\n\n- 뒤 목록\n\n## 나\n",
        None,
        "글\n\n+\t[나](#나)\n\n- 뒤 목록\n\n## 나\n",
    );
}

/// 글을 고친 제목은 수준이 바뀌고 바로 뒤에 옛 수준의 새 제목이 들어와도 원문의 적힌 꼴을 지킨다.
#[test]
fn an_edited_heading_keeps_its_source_when_a_new_one_follows() {
    let e = env();
    let src = "- [이름](#이름)\n  - [1\\. 개요](#1-개요--표 \"말\")\n- [끝](#끝)\n\n# 이름\n\n## 1\\. 개요 \\* 표\n\n# 끝\n";
    let d = e.open(src);
    d.ok(EditCmd::InsertText { at: pos(4, 9), text: "고".into() });
    let kind = |p, b| EditCmd::SetBlockKind { start: pos(p, 0), end: pos(p, 0), block: b };
    d.ok(kind(4, BlockKind::Heading(1)));
    d.ok(EditCmd::SplitParagraph { at: pos(4, 10) });
    d.ok(kind(5, BlockKind::Heading(2)));
    d.ok(EditCmd::InsertText { at: pos(5, 0), text: "다".into() });
    d.ok(toc(0, None, true));
    d.saved("- [이름](#이름)\n- [1. 개요 \\* 표고](#1-개요--표고 \"말\")\n  - [다](#다)\n- [끝](#끝)\n\n# 이름\n\n# 1\\. 개요 \\* 표고\n\n## 다\n\n# 끝\n");
}

/// 1수준 제목이 하나 더해져 모두 한 단계 깊어져도 담던 줄은 남는다.
#[test]
fn a_second_title_keeps_the_lines() {
    let e = env();
    let heads = "## 가\n\n### 세부\n\n## 나\n\n# 부록\n";
    settles(
        &e,
        "1",
        &format!("# 이름\n\n- [가](#가)\n- [나](#나)\n\n{heads}"),
        None,
        &format!("# 이름\n\n- [이름](#이름)\n  - [가](#가)\n  - [나](#나)\n- [부록](#부록)\n\n{heads}"),
    );
    // 고칠 수 있는 목록은 세 단계까지다.
    let heads = "## 가\n\n### 나\n\n#### 다\n\n# 부록\n";
    settles(
        &e,
        "2",
        &format!("# 이름\n\n- [가](#가)\n  - [나](#나)\n    - [다](#다)\n\n{heads}"),
        None,
        &format!("# 이름\n\n- [이름](#이름)\n  - [가](#가)\n    - [나](#나)\n- [부록](#부록)\n\n{heads}"),
    );
}

/// 설명과 글자 모양은 같은 이름의 제목을 따라간다.
#[test]
fn descriptions_and_marks_follow_their_heading() {
    let e = env();
    let heads = "### `foo()` 쓰기\n\n### `bar()` 쓰기\n";
    let (foo, bar) = ("[`foo()` 쓰기](#foo-쓰기 \"foo 설명\")", "[`bar()` 쓰기](#bar-쓰기 \"bar 설명\")");
    settles(&e, "1", &format!("글\n\n- [개요](#개요 \"개요 설명\")\n  - {foo}\n  - {bar}\n\n{heads}"), None, &format!("글\n\n- {foo}\n- {bar}\n\n{heads}"));
    // 차례가 뒤바뀐 제목.
    settles(&e, "2", &format!("글\n\n- {bar}\n- {foo}\n\n{heads}"), None, &format!("글\n\n- {foo}\n- {bar}\n\n{heads}"));
    // 이름이 바뀐 제목은 제자리의 설명을 잇고, 그 앞에 새로 생긴 제목은 잇지 않는다.
    let src = "글\n\n- [**설치** 방법](#설치-방법 \"하나\")\n- [쓰기](#쓰기 \"둘\")\n\n## 새 것\n\n## 설치 방법 안내\n\n## 쓰기\n";
    settles(&e, "3", src, None, &src.replace("- [**설치** 방법](#설치-방법 \"하나\")", "- [새 것](#새-것)\n- [**설치** 방법 안내](#설치-방법-안내 \"하나\")"));
    // 이름이 바뀐 제목이 하나뿐이면 닮지 않아도 자리로 잇는다.
    let src = "글\n\n- [가](#가 \"하나\")\n- [나](#나 \"둘\")\n- [다](#다 \"셋\")\n\n## 가\n\n## 바뀐 것\n\n## 다\n";
    settles(&e, "4", src, None, &src.replace("[나](#나 \"둘\")", "[바뀐 것](#바뀐-것 \"둘\")"));
    // 지워진 제목의 설명은 다른 제목으로 가지 않는다.
    let src = "글\n\n- [가](#가 \"하나\")\n- [나](#나 \"둘\")\n- [다](#다)\n\n## 나\n\n## 다\n\n## 라\n";
    settles(&e, "5", src, None, &src.replace("- [가](#가 \"하나\")\n", "").replace("- [다](#다)\n", "- [다](#다)\n- [라](#라)\n"));
}

fn put(para: u32, offset: u32, text: &str) -> EditCmd {
    EditCmd::InsertText { at: pos(para, offset), text: text.into() }
}

fn kind(para: u32, block: BlockKind) -> EditCmd {
    EditCmd::SetBlockKind { start: pos(para, 0), end: pos(para, 0), block }
}

/// 화면의 문단마다의 글.
fn shown(e: &Env, id: &str) -> Vec<String> {
    let out = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let o = out.clone();
    e.m.engine_for_test(id, move |x: &mut bitgeul_core::engine::DocEngine| *o.lock().unwrap() = (0..).map_while(|p| x.para_rich(p)).map(|r| r.text).collect()).unwrap();
    let v = out.lock().unwrap().clone();
    v
}

/// 문단 `para` 앞에 수준 2의 제목을 넣는 묶음. `end`는 그 앞 문단의 글자 수다.
fn new_head(para: u32, end: u32, text: &str) -> Vec<EditCmd> {
    vec![EditCmd::SplitParagraph { at: pos(para - 1, end) }, kind(para, BlockKind::Heading(2)), put(para, 0, text)]
}

/// 고친 뒤 새로 고친 차례의 줄들. 고친 문서에서 바로 한 것과, 저장하고 다시 연 뒤에 한 것이다.
fn after(e: &Env, name: &str, src: &str, edits: &[Vec<EditCmd>]) -> (String, String) {
    let toc_of = |s: &str| s.lines().filter(|l| l.contains("](#")).map(|l| format!("{l}\n")).collect::<String>();
    let d = e.open_as(&format!("{name}.md"), src);
    for cmds in edits {
        e.clock.advance(5_000);
        e.m.edit(&d.id, cmds.clone()).unwrap();
    }
    let changed = d.disk();
    d.edit(toc(0, None, true)).unwrap_or_else(|x| panic!("{name}: {x:?} {changed}"));
    let now = d.disk();
    d.ok(toc(0, None, true));
    d.saved(&now).undo().saved(&changed);
    let again = e.open_as(&format!("{name} 다시.md"), &changed);
    again.edit(toc(0, None, true)).unwrap_or_else(|x| panic!("{name}, 다시 연 뒤: {x:?} {changed}"));
    let later = again.disk();
    again.undo().saved(&changed);
    (toc_of(&now), toc_of(&later))
}

/// 이름이 같은 제목이 여럿이어도 설명은 저마다의 제목을 따라간다. 앞의 것이 달라져 뒤의 이름(`#개요-1`)이 당겨지거나 밀려도 그렇다.
#[test]
fn same_named_headings_keep_their_own_descriptions() {
    let e = env();
    let two = "글\n\n- [개요](#개요 \"1장 개요\")\n- [개요](#개요-1 \"2장 개요\")\n\n## 개요\n\n가\n\n## 개요\n\n나\n";
    let three = "글\n\n- [개요](#개요 \"하나\")\n- [**개요**](#개요-1 \"둘\")\n- [개요](#개요-2 \"셋\")\n\n## 개요\n\n가\n\n## 개요\n\n나\n\n## 개요\n\n다\n";
    let nested = "글\n\n- [1장](#1장)\n  - [개요](#개요 \"하나\")\n- [2장](#2장)\n  - [개요](#개요-1 \"둘\")\n\n## 1장\n\n### 개요\n\n## 2장\n\n### 개요\n";
    let same = |name: &str, src: &str, edits: &[Vec<EditCmd>], want: &str| {
        let (now, later) = after(&e, name, src, edits);
        assert_eq!(now, want, "{name}");
        assert_eq!(later, want, "{name}: 다시 연 뒤");
    };
    same("앞의 것을 고침", two, &[vec![put(3, 0, "1장 ")]], "- [1장 개요](#1장-개요 \"1장 개요\")\n- [개요](#개요 \"2장 개요\")\n");
    same("뒤의 것을 고침", two, &[vec![put(5, 0, "2장 ")]], "- [개요](#개요 \"1장 개요\")\n- [2장 개요](#2장-개요 \"2장 개요\")\n");
    same("둘 다 고침", two, &[vec![put(3, 0, "1장 ")], vec![toc(0, None, true)], vec![put(5, 0, "2장 ")]], "- [1장 개요](#1장-개요 \"1장 개요\")\n- [2장 개요](#2장-개요 \"2장 개요\")\n");
    same(
        "셋 가운데 처음",
        three,
        &[vec![put(4, 0, "1장 ")]],
        "- [1장 개요](#1장-개요 \"하나\")\n- **[개요](#개요 \"둘\")**\n- [개요](#개요-1 \"셋\")\n",
    );
    same(
        "셋 가운데 가운데",
        three,
        &[vec![put(6, 0, "2장 ")]],
        "- [개요](#개요 \"하나\")\n- **[2장 개요](#2장-개요 \"둘\")**\n- [개요](#개요-1 \"셋\")\n",
    );
    same(
        "새로 고친 뒤에 또 고침",
        three,
        &[vec![put(4, 0, "1장 ")], vec![toc(0, None, true)], vec![put(6, 0, "2장 ")]],
        "- [1장 개요](#1장-개요 \"하나\")\n- **[2장 개요](#2장-개요 \"둘\")**\n- [개요](#개요 \"셋\")\n",
    );
    same(
        "겹 차례",
        nested,
        &[vec![put(6, 0, "배경 ")]],
        "- [1장](#1장)\n  - [배경 개요](#배경-개요 \"하나\")\n- [2장](#2장)\n  - [개요](#개요 \"둘\")\n",
    );
    // 다시 연 문서에서는 어느 것이 지워지거나 새로 온 것인지 알 수 없다. 그때는 줄의 링크를 믿고 설명을 옮기지 않는다.
    let (now, later) = after(&e, "앞의 것을 지움", two, &[vec![kind(3, BlockKind::Body)]]);
    assert_eq!(now, "- [개요](#개요 \"2장 개요\")\n");
    assert_eq!(later, "- [개요](#개요 \"1장 개요\")\n");
    let (now, later) = after(&e, "앞에 새로 넣음", two, &[new_head(3, 2, "개요")]);
    assert_eq!(now, "- [개요](#개요)\n- [개요](#개요-1 \"1장 개요\")\n- [개요](#개요-2 \"2장 개요\")\n");
    assert_eq!(later, "- [개요](#개요 \"1장 개요\")\n- [개요](#개요-1 \"2장 개요\")\n- [개요](#개요-2)\n");
    // 제목의 맨 앞에서 나눠 넣으면 원래 문단의 자리는 새 제목이 이어받는다. 그래도 설명은 글이 그대로인 제목의 것이다.
    let split = vec![EditCmd::SplitParagraph { at: pos(3, 0) }, kind(3, BlockKind::Heading(2)), put(3, 0, "머리")];
    let (now, _) = after(&e, "맨 앞에서 나눔", two, &[split]);
    assert_eq!(now, "- [머리](#머리)\n- [개요](#개요 \"1장 개요\")\n- [개요](#개요-1 \"2장 개요\")\n");
    // 이름을 고친 제목 바로 뒤에 전과 같은 글의 본문이 와도, 제목은 고친 것이다.
    let edits = [new_head(4, 2, "개요"), vec![toc(0, None, true)], vec![put(4, 0, "1장 ")], vec![kind(5, BlockKind::Body)]];
    assert_eq!(after(&e, "같은 글의 본문", two, &edits).0, "- [1장 개요](#1장-개요 \"1장 개요\")\n- [개요](#개요 \"2장 개요\")\n");
    // 그 제목의 맨 앞에서 Enter를 쳐 자리를 빈 문단에 내준 뒤에도 그렇다.
    let edits = [new_head(4, 2, "개요"), vec![EditCmd::SplitParagraph { at: pos(3, 0) }], vec![toc(0, None, true)], vec![put(5, 0, "1장 ")], vec![kind(6, BlockKind::Body)]];
    assert_eq!(after(&e, "빈 문단 뒤", two, &edits).0, "- [1장 개요](#1장-개요 \"1장 개요\")\n- [개요](#개요 \"2장 개요\")\n");
    // 조금 고친 제목 뒤에 전과 같은 이름의 새 제목이 와도 그렇다.
    for (edit, first, end) in [(put(3, 2, " "), "- [개요](#개요 \"1장 개요\")\n- [개요](#개요-1)\n- [개요](#개요-2", 3), (put(3, 0, "1장 "), "- [1장 개요](#1장-개요 \"1장 개요\")\n- [개요](#개요)\n- [개요](#개요-1", 5)] {
        let edits = [vec![edit], new_head(4, end, "개요")];
        assert_eq!(after(&e, &format!("같은 이름의 새 제목 {end}"), two, &edits).0, format!("{first} \"2장 개요\")\n"));
    }
    // 제목이 지워진 줄이, 글이 같은 다른 줄의 제목을 차지하지 않는다.
    let src = "글\n\n- [개요](#개요 \"하나\")\n- [개요](#개요-2 \"셋\")\n\n## 개요\n\n가\n\n#### 개요\n\n나\n\n## 개요\n\n다\n";
    let edits = [vec![kind(5, BlockKind::Body)], vec![toc(0, None, true)], vec![kind(3, BlockKind::Body)], new_head(9, 1, "끝")];
    assert_eq!(after(&e, "앞의 것이 사라짐", src, &edits).0, "- [개요](#개요 \"셋\")\n- [끝](#끝)\n");
    let one = "글\n\n- [개요](#개요 \"처음 것\")\n\n## 개요\n";
    assert_eq!(after(&e, "하나 앞에 새로 넣음", one, &[new_head(2, 2, "개요")]).0, "- [개요](#개요)\n- [개요](#개요-1 \"처음 것\")\n");
    // 글은 달라도 이름의 바탕이 같은 제목.
    let near = "글\n\n- [가 2](#가-2 \"하나\")\n- [가 2\\*](#가-2-1 \"둘\")\n\n## 가 2\n\n## 가 2\\*\n";
    same("바탕만 같음", near, &[vec![put(3, 0, "새 ")]], "- [새 가 2](#새-가-2 \"하나\")\n- [가 2\\*](#가-2 \"둘\")\n");
    // 새로 고치며 줄을 더한 뒤에도, 연 그대로인 줄은 연 때의 제목을 따라간다. 이어서 또 새로 고쳐도 그대로다(`after`).
    let grown = "글\n\n- [개요](#개요 \"하나\")\n\n## 개요\n\n## 개요\n\n끝\n";
    let edits = [vec![toc(0, None, true)], vec![put(4, 2, "가")], vec![put(3, 2, " 1")], new_head(3, 2, "개요")];
    assert_eq!(after(&e, "줄을 더한 뒤", grown, &edits).0, "- [개요](#개요)\n- [개요 1](#개요-1 \"하나\")\n- [개요가](#개요가)\n");
    let back = "# 이름\n\n- [예산](#예산 \"하나\")\n- [다](#다)\n\n#### 예산\n\n### 다\n\n글\n\n## 일정\n";
    let edits = [vec![toc(0, None, true)], new_head(5, 2, "다"), vec![kind(8, BlockKind::Body)]];
    assert_eq!(after(&e, "더한 줄이 다시 사라짐", back, &edits).0, "- [예산](#예산 \"하나\")\n- [다](#다)\n  - [다](#다-1)\n");
    // 얕게 새로 고쳐 설명이 있는 줄만 깊게 남은 차례도, 이어서 또 새로 고치면 그대로다.
    let d = e.open_as("얕게.md", "글\n\n- [가](#가)\n  - [**개요**](#개요 \"하나\")\n\n## 가\n\n### 개요\n\n### 개요\n\n끝\n");
    let above = vec![EditCmd::SplitParagraph { at: pos(3, 1) }, kind(4, BlockKind::Heading(3)), put(4, 0, "개요")];
    for cmds in [vec![kind(5, BlockKind::Body)], above, vec![toc(0, None, true)], vec![put(6, 2, " 일정")], new_head(6, 2, "나"), vec![toc(0, None, true)]] {
        e.clock.advance(5_000);
        e.m.edit(&d.id, cmds).unwrap();
    }
    for depth in [None, Some(1), Some(2), Some(1), None] {
        d.edit(toc(0, depth, true)).unwrap();
        let now = d.disk();
        d.edit(toc(0, depth, true)).unwrap();
        assert_eq!(d.disk(), now, "{depth:?}");
    }
    // 어느 줄의 제목이 남은 것인지 모르면 설명이 있는 줄을 남긴다.
    let heads = "## 개요\n\n## 끝\n";
    let gone = format!("글\n\n- [개요](#개요)\n- [개요](#개요-1 \"둘\")\n- [끝](#끝)\n\n{heads}");
    settles(&e, "하나만 남음", &gone, None, &format!("글\n\n- [개요](#개요 \"둘\")\n- [끝](#끝)\n\n{heads}"));
}

/// 글이 번호로 끝나는 제목(`개요 1`)의 이름은 이름이 같은 제목들의 번호(`#개요-1`)와 섞인다. 그것이 달라져도 설명은 저마다의 제목을 따라간다.
#[test]
fn headings_that_end_in_a_number_keep_their_own_descriptions() {
    let e = env();
    let doc = |lines: &[&str], heads: &[&str]| format!("글\n\n{}\n\n{}", lines.join("\n"), heads.iter().map(|h| format!("## {h}\n\n글\n")).collect::<Vec<_>>().join("\n"));
    let same = |name: &str, src: &str, edits: &[Vec<EditCmd>], want: &[&str]| {
        let (now, later) = after(&e, name, src, edits);
        let want: String = want.iter().map(|l| format!("{l}\n")).collect();
        assert_eq!(now, want, "{name}");
        assert_eq!(later, want, "{name}: 다시 연 뒤");
    };
    let one = ["개요", "개요 1", "개요"];
    let three = doc(&["- [개요](#개요 \"하나\")", "- [개요 1](#개요-1 \"하나1\")", "- [개요](#개요-2 \"둘\")"], &one);
    let bare = doc(&["- [개요](#개요)", "- [개요 1](#개요-1 \"하나1\")", "- [개요](#개요-2)"], &one);
    let bold = doc(&["- [개요](#개요)", "- [**개요 1**](#개요-1)", "- [개요](#개요-2)"], &one);
    let new = || vec![put(6, 0, "새 ")];
    same("모두 설명", &three, &[new()], &["- [개요](#개요 \"하나\")", "- [새 개요 1](#새-개요-1 \"하나1\")", "- [개요](#개요-1 \"둘\")"]);
    same("가운데만 설명", &bare, &[new()], &["- [개요](#개요)", "- [새 개요 1](#새-개요-1 \"하나1\")", "- [개요](#개요-1)"]);
    same("굵게만", &bold, &[new()], &["- [개요](#개요)", "- **[새 개요 1](#새-개요-1)**", "- [개요](#개요-1)"]);
    same("뒤에 붙임", &three, &[vec![put(6, 4, "장")]], &["- [개요](#개요 \"하나\")", "- [개요 1장](#개요-1장 \"하나1\")", "- [개요](#개요-1 \"둘\")"]);
    same("처음 것을 고침", &three, &[vec![put(4, 0, "새 ")]], &["- [새 개요](#새-개요 \"하나\")", "- [개요 1](#개요-1 \"하나1\")", "- [개요](#개요 \"둘\")"]);
    same("끝의 것을 고침", &three, &[vec![put(8, 0, "새 ")]], &["- [개요](#개요 \"하나\")", "- [개요 1](#개요-1 \"하나1\")", "- [새 개요](#새-개요 \"둘\")"]);
    same("되돌려 고침", &three, &[new(), vec![toc(0, None, true)], vec![EditCmd::DeleteRange { from: pos(6, 0), to: pos(6, 2) }]], &["- [개요](#개요 \"하나\")", "- [개요 1](#개요-1 \"하나1\")", "- [개요](#개요-2 \"둘\")"]);
    // 지운 제목의 줄만 사라진다.
    for (name, edit) in [("본문으로", kind(6, BlockKind::Body)), ("지움", EditCmd::DeleteRange { from: pos(5, 1), to: pos(6, 4) })] {
        assert_eq!(after(&e, name, &three, &[vec![edit]]).0, "- [개요](#개요 \"하나\")\n- [개요](#개요-1 \"둘\")\n", "{name}");
    }
    let four = doc(&["- [붙임](#붙임 \"가\")", "- [붙임 1](#붙임-1 \"나\")", "- [붙임 2](#붙임-2 \"다\")", "- [붙임](#붙임-3 \"라\")"], &["붙임", "붙임 1", "붙임 2", "붙임"]);
    same("붙임 1", &four, &[vec![put(7, 0, "새 ")]], &["- [붙임](#붙임 \"가\")", "- [새 붙임 1](#새-붙임-1 \"나\")", "- [붙임 2](#붙임-2 \"다\")", "- [붙임](#붙임-1 \"라\")"]);
    same("붙임 둘 다", &four, &[vec![put(7, 0, "새 ")], vec![put(9, 0, "새 ")]], &["- [붙임](#붙임 \"가\")", "- [새 붙임 1](#새-붙임-1 \"나\")", "- [새 붙임 2](#새-붙임-2 \"다\")", "- [붙임](#붙임-1 \"라\")"]);
    let table = doc(&["- [표](#표 \"가\")", "- [표 2](#표-2 \"나\")", "- [표](#표-1 \"다\")", "- [표](#표-3 \"라\")"], &["표", "표 2", "표", "표"]);
    same("표 2", &table, &[vec![put(7, 0, "새 ")]], &["- [표](#표 \"가\")", "- [새 표 2](#새-표-2 \"나\")", "- [표](#표-1 \"다\")", "- [표](#표-2 \"라\")"]);
    // 앞에 이름이 같은 제목이 새로 와도 그렇다.
    let two = doc(&["- [개요](#개요 \"하나\")", "- [개요 1](#개요-1 \"하나1\")"], &["개요", "개요 1"]);
    let (now, _) = after(&e, "앞에 새로 넣음", &two, &[new_head(3, 4, "개요")]);
    assert_eq!(now, "- [개요](#개요)\n- [개요](#개요-1 \"하나\")\n- [개요 1](#개요-1-1 \"하나1\")\n");
    // 번호로 끝나는 제목의 줄만 있는 차례.
    let only = doc(&["- [개요 1](#개요-1 \"하나1\")"], &one);
    let (now, _) = after(&e, "그 줄만", &only, &[vec![put(4, 0, "새 ")]]);
    assert_eq!(now, "- [개요](#개요)\n- [새 개요 1](#새-개요-1 \"하나1\")\n- [개요](#개요-1)\n");
}

/// 줄의 글 앞에서 친 Enter로 생긴 빈 줄을 지울 때, 그 뒤의 줄은 받은 바이트 그대로 남는다.
#[test]
fn the_line_after_a_split_off_blank_keeps_its_bytes() {
    let e = env();
    let src = "글\n\n* [\\- 줄](#--줄 '하나')\n* [1\\. 개요](<#1-개요>)\n    * [`다`](#다)\n\n뒤\n\n## \\- 줄\n\n## 1. 개요\n\n### `다`\n";
    for lines in [&[1][..], &[2], &[3], &[3, 2, 1]] {
        for p in 0..6 {
            let d = e.open_as(&format!("{lines:?} {p}.md"), src);
            for l in lines {
                d.ok(EditCmd::SplitParagraph { at: pos(*l, 0) });
            }
            let blank = d.disk();
            d.ok(toc(p, None, true));
            d.saved(src);
            assert_eq!(shown(&e, &d.id).len(), 8, "{lines:?} {p}");
            d.undo().saved(&blank);
        }
    }
}

/// 설명을 달아 담은 문서의 이름만 남고 나머지 줄의 제목이 사라져도, 차례는 문서의 이름 아래 한 수준을 담는다.
#[test]
fn a_described_title_is_not_left_alone() {
    let e = env();
    let src = "- [이름](#이름 \"하나\")\n- [`코드`](#개요)\n\n# 이름\n\n## 개요\n\n글\n\n## 개요\n\n### 깊은 것\n";
    assert_eq!(after(&e, "문서의 이름", src, &[vec![kind(3, BlockKind::Body)]]).0, "- [이름](#이름 \"하나\")\n  - [`개요`](#개요)\n");
}

/// 설명을 달아 담은 문서의 이름이 있어도, 이미 새로 고친 차례를 다시 새로 고치면 그대로다.
#[test]
fn a_described_title_does_not_deepen_the_next_refresh() {
    let e = env();
    let src = "# 이름\n\n- [`코드`](#이름 \"하나\")\n- [다](#다)\n\n#### 가\n\n글\n\n# 다\n\n끝\n";
    let d = e.open_as("이어서 이름.md", src);
    d.edit(toc(0, None, true)).unwrap();
    // 같은 이름의 새 제목이 차례 앞에 오고, 전부터 있던 제목은 깊어진다.
    for edit in new_head(1, 2, "다").into_iter().chain([kind(6, BlockKind::Heading(3))]) {
        d.edit(edit).unwrap();
    }
    d.edit(toc(0, None, true)).unwrap();
    let once = d.disk();
    d.edit(toc(0, None, true)).unwrap();
    assert_eq!(d.disk(), once);
}

/// 새로 고치며 글만 바뀐 줄도 링크와 설명이 연 그대로이면 연 때의 제목을 따라간다.
#[test]
fn a_line_whose_text_alone_was_refreshed_keeps_its_heading() {
    let e = env();
    let src = "# 이름\n\n- [`코드`](#다 \"하나\")\n- [예산](#예산)\n- [다](#다-1 \"둘\")\n\n### 다\n\n글\n\n## 예산\n\n글\n\n## 다\n\n끝\n";
    let d = e.open_as("글만 바뀐 줄.md", src);
    d.edit(toc(0, None, true)).unwrap();
    d.edit(put(4, 1, " 1")).unwrap();
    d.edit(kind(6, BlockKind::Heading(1))).unwrap();
    d.edit(toc(0, None, true)).unwrap();
    let now = d.disk();
    let of = |w: &str| now.lines().find(|l| l.contains(w)).unwrap_or_default().trim_start().to_owned();
    assert_eq!((of("하나"), of("둘")), ("- [`다 1`](#다-1 \"하나\")".into(), "- [다](#다 \"둘\")".into()), "{now}");
}

/// 제목의 이름을 많이 고치면서 그 옆에 새 제목을 넣어도 설명은 그 제목에 남는다.
#[test]
fn a_renamed_heading_beside_a_new_one_keeps_its_description() {
    let e = env();
    let src = "글\n\n- [가](#가 \"하나\")\n- [나](#나 \"둘\")\n\n## 가\n\n글\n\n## 나\n\n끝\n";
    let first = "- [새로 지은 긴 가](#새로-지은-긴-가 \"하나\")\n";
    assert_eq!(after(&e, "뒤에 새로", src, &[vec![put(3, 0, "새로 지은 긴 ")], new_head(5, 1, "다")]).0, format!("{first}- [다](#다)\n- [나](#나 \"둘\")\n"));
    assert_eq!(after(&e, "앞에 새로", src, &[vec![put(3, 0, "새로 지은 긴 ")], new_head(3, 1, "다")]).0, format!("- [다](#다)\n{first}- [나](#나 \"둘\")\n"));
    // 이름을 앞의 제목에 물려주어도 저마다의 제목을 따라간다.
    let name = |p: u32, text: &str| vec![EditCmd::DeleteRange { from: pos(p, 0), to: pos(p, 1) }, put(p, 0, text)];
    assert_eq!(after(&e, "이름을 물려줌", src, &[name(5, "라"), name(3, "나")]).0, "- [나](#나 \"하나\")\n- [라](#라 \"둘\")\n");
    assert_eq!(after(&e, "이름을 맞바꿈", src, &[name(5, "라"), name(3, "나"), name(5, "가")]).0, "- [나](#나 \"둘\")\n- [가](#가 \"하나\")\n");
}

/// 글이 없는 줄은 저장되지 않으므로 차례를 알아보는 데 걸리지 않고, 새로 고치면 사라진다.
#[test]
fn blank_lines_in_a_toc_are_passed_over() {
    let e = env();
    let src = "글\n\n- [가](#가)\n- [나](#나)\n- [라](#라)\n\n뒤\n\n## 가\n\n## 나\n\n## 다\n\n## 라\n";
    let want = src.replace("- [라]", "- [다](#다)\n- [라]");
    let empty = |p: u32| EditCmd::DeleteRange { from: pos(p, 0), to: pos(p, 1) };
    let enter = |p: u32, o: u32| EditCmd::SplitParagraph { at: pos(p, o) };
    let texts = |d: &Doc| shown(&e, &d.id);
    for (n, edit) in [empty(1), empty(2), empty(3), enter(1, 1), enter(2, 0), enter(3, 1)].into_iter().enumerate() {
        for (p, refresh) in [(0, true), (1, true), (2, true), (2, false), (3, true), (4, true)] {
            let d = e.open_as(&format!("{n} {p} {refresh}.md"), src);
            d.ok(edit.clone());
            let blank = d.disk();
            d.edit(toc(p, None, refresh)).unwrap_or_else(|x| panic!("{edit:?} {p}: {x:?}"));
            d.saved(&want);
            assert_eq!(texts(&d), ["글", "가", "나", "다", "라", "뒤", "가", "나", "다", "라"], "{edit:?} {p}");
            d.undo().saved(&blank).undo().saved(src);
        }
    }
    // 고칠 것이 빈 줄뿐이어도 된다.
    for (n, edit) in [enter(1, 1), enter(2, 0), enter(4, 1)].into_iter().enumerate() {
        let d = e.open_as(&format!("그대로 {n}.md"), &want);
        d.ok(edit.clone());
        d.ok(toc(2, None, true));
        d.saved(&want);
        assert_eq!(texts(&d).len(), 10, "{edit:?}");
    }
    // 겹 줄과 설명.
    let src = "글\n\n- [가](#가 \"하나\")\n  - [나](#나 \"둘\")\n- [다](#다)\n\n## 가\n\n### 나\n\n## 다\n";
    let d = e.open_as("겹.md", src);
    d.ok(enter(2, 1));
    d.ok(toc(0, None, true));
    d.saved(src);
    d.ok(empty(3));
    d.ok(toc(0, None, true));
    d.saved(src);
    // 줄이 모두 비었으면 차례가 아니다.
    let d = e.open_as("모두.md", "글\n\n- [가](#가)\n- [나](#나)\n\n## 가\n\n## 나\n");
    d.ok(empty(1));
    d.ok(empty(2));
    assert_eq!(d.edit(toc(0, None, true)).unwrap_err(), ErrorCode::NoToc);
}

/// 받은 줄이 다 사라지고 이번에 넣은 줄만 남아도, 기호가 다른 뒤의 목록에 붙지 않는다.
#[test]
fn added_lines_alone_stay_out_of_the_list_below() {
    let e = env();
    for (n, (mark, other)) in [("-", "*"), ("*", "-"), ("+", "-")].iter().enumerate() {
        let below = format!("{other} 뒤 목록\n\n");
        for between in [false, true] {
            // 앞에 새 제목을 넣어 새로 고친 뒤 받은 제목을 본문으로.
            let d = e.open_as(&format!("가 {n} {between}.md"), &format!("앞\n\n{mark} [가](#가)\n\n{below}## 가\n\n다\n"));
            e.m.edit(&d.id, new_head(3, 4, "새")).unwrap();
            d.ok(toc(0, None, true));
            if between {
                d.saved(&format!("앞\n\n{mark} [새](#새)\n{mark} [가](#가)\n\n{below}## 새\n\n## 가\n\n다\n"));
            }
            d.ok(kind(5, BlockKind::Body));
            d.ok(toc(0, None, true));
            d.saved(&format!("앞\n\n{mark} [새](#새)\n\n{below}## 새\n\n가\n\n다\n"));
            // 이름이 같은 제목.
            let d = e.open_as(&format!("나 {n} {between}.md"), &format!("앞\n\n{mark} [개요](#개요)\n{mark} [개요](#개요-1)\n\n{below}## 개요\n\n## 개요\n\n다\n"));
            d.ok(put(4, 0, "1장 "));
            d.ok(toc(0, None, true));
            if between {
                d.saved(&format!("앞\n\n{mark} [1장 개요](#1장-개요)\n{mark} [개요](#개요)\n\n{below}## 1장 개요\n\n## 개요\n\n다\n"));
            }
            d.ok(kind(5, BlockKind::Body));
            d.ok(toc(0, None, true));
            d.saved(&format!("앞\n\n{mark} [1장 개요](#1장-개요)\n\n{below}## 1장 개요\n\n개요\n\n다\n"));
        }
        // 새 줄이 여럿 남을 때.
        let d = e.open_as(&format!("다 {n}.md"), &format!("앞\n\n{mark} [가](#가)\n\n{below}## 가\n\n다\n"));
        e.m.edit(&d.id, new_head(4, 1, "끝")).unwrap();
        e.m.edit(&d.id, new_head(3, 4, "새")).unwrap();
        d.ok(toc(0, None, true));
        d.ok(kind(6, BlockKind::Body));
        d.ok(toc(0, None, true));
        d.saved(&format!("앞\n\n{mark} [새](#새)\n{mark} [끝](#끝)\n\n{below}## 새\n\n가\n\n## 끝\n\n다\n"));
    }
}

/// 설명이 있는 줄은 그 제목이 문서에 있는 동안 사라지지 않는다.
#[test]
fn a_described_line_stays_while_its_heading_does() {
    let e = env();
    // 담는 깊이를 줄여도 설명이 있는 줄과 그 바깥 줄은 남는다.
    let heads = "## 가\n\n### 나\n\n#### 다\n\n### 라\n\n## 마\n";
    settles(
        &e,
        "1",
        &format!("글\n\n- [가](#가)\n  - [나](#나)\n    - [다](#다 \"말\")\n  - [라](#라)\n- [마](#마)\n\n{heads}"),
        Some(1),
        &format!("글\n\n- [가](#가)\n  - [나](#나)\n    - [다](#다 \"말\")\n- [마](#마)\n\n{heads}"),
    );
    // 문서의 이름이 된 제목.
    let src = "# 이름\n\n- [이름](#이름 \"말\")\n  - [가](#가)\n\n## 가\n";
    settles(&e, "2", src, None, src);
    // 한 제목으로 가는 줄이 둘이고 둘 다 설명이 있으면 하나로 합칠 수 없다.
    let src = "글\n\n- [가](#가 \"하나\")\n- [가](#가 \"둘\")\n\n## 가\n\n## 나\n";
    let d = e.open_as("3.md", src);
    assert_eq!(d.edit(toc(0, None, true)).unwrap_err(), ErrorCode::MdEditUnsupported);
    d.saved(src);
    // 하나에만 있으면 그 줄이 남는다.
    settles(&e, "4", "글\n\n- [가](#가)\n- [가](#가 \"둘\")\n\n## 가\n", None, "글\n\n- [가](#가 \"둘\")\n\n## 가\n");
}

/// 되던 링크(GitHub의 이름이거나 앱이 그 제목을 찾는 이름)는 다시 쓰지 않는다.
#[test]
fn working_links_are_not_rewritten() {
    let e = env();
    for (i, (line, head)) in [
        ("[① 추진](#-추진)", "① 추진"),
        ("[⚙\u{fe0f} 설치](#\u{fe0f}-설치)", "⚙\u{fe0f} 설치"),
        ("[½ x² Ⅳ](#-x-ⅳ)", "½ x² Ⅳ"),
        ("[Ⅱ. 추진 계획](#ⅱ-추진-계획)", "Ⅱ. 추진 계획"),
        ("[ⓐ 목적](#ⓐ-목적)", "ⓐ 목적"),
        ("[การ ตั้งค่า](#การ-ตั้งค่า)", "การ ตั้งค่า"),
        ("[हिन्दी](#हिन्दी)", "हिन्दी"),
        ("[Cafe\u{301}](#cafe\u{301})", "Cafe\u{301}"),
        ("[a‿b](#a‿b)", "a‿b"),
        ("[설치](#설치)", "<a name=\"install\"></a>설치"),
        ("[설치](#-설치)", "<a name=\"install\"></a> 설치"),
        ("[설치](#install)", "<a name=\"install\"></a>설치"),
        ("[이름](#이름-)", "이름 ![배지](https://a.com/b.svg)"),
        ("[앞 뒤](#앞뒤)", "앞<br>뒤"),
        // 예전 규칙으로 적힌 이름.
        ("[① 추진](#①-추진)", "① 추진"),
        ("[½ 컵](#½-컵)", "½ 컵"),
        ("[앞 뒤](#앞-뒤)", "앞<br>뒤"),
        ("[가 나](#가%20나)", "가 나"),
    ]
    .iter()
    .enumerate()
    {
        let src = format!("글\n\n- {line}\n- [끝](#끝)\n\n## {head}\n\n## 끝\n");
        settles(&e, &i.to_string(), &src, None, &src);
    }
}

/// 새로 적는 이름은 GitHub의 것이고, 누르면 그 제목으로 간다.
#[test]
fn new_names_are_githubs() {
    let e = env();
    for (i, (head, line)) in [
        ("① 추진", "[① 추진](#-추진)"),
        ("⚙\u{fe0f} 설치", "[⚙\u{fe0f} 설치](#\u{fe0f}-설치)"),
        ("<a name=\"install\"></a>설치", "[설치](#설치)"),
        ("<b>굵은</b> ![배지](a.svg) 것", "[굵은  것](#굵은--것)"),
        ("1. 개요 (안)", "[1. 개요 (안)](#1-개요-안)"),
        ("ΑΣ Привет", "[ΑΣ Привет](#ας-привет)"),
        ("Ⅰ. 추진 배경", "[Ⅰ. 추진 배경](#ⅰ-추진-배경)"),
        ("Ⅳ", "[Ⅳ](#ⅳ)"),
        ("Ⓐ 목적", "[Ⓐ 목적](#ⓐ-목적)"),
        ("〇 개요", "[〇 개요](#〇-개요)"),
        ("ＡＢＣ 안내", "[ＡＢＣ 안내](#ａｂｃ-안내)"),
        ("२०२७ 계획", "[२०२७ 계획](#२०२७-계획)"),
        ("`<b>` 태그", "[<b> 태그](#b-태그)"),
    ]
    .iter()
    .enumerate()
    {
        let src = format!("글\n\n## {head}\n");
        let d = e.open_as(&format!("{i}.md"), &src);
        d.ok(toc(0, None, false));
        let plain = d.disk().replace("\\<", "<").replace("\\>", ">");
        assert_eq!(plain, format!("글\n\n- {line}\n\n## {head}\n"));
        let caret = e.m.caret(&d.id, pos(1, 1)).unwrap().unwrap().rect;
        let link = e.m.link_at(&d.id, caret.page, caret.x - 2.0, caret.y + caret.height / 2.0).unwrap().unwrap();
        assert_eq!(link.to, Some(pos(2, 0)), "{head}: {link:?}");
        d.undo().saved(&src);
    }
}

/// 겹치는 이름은 빈 이름이 나올 때까지 번호를 올린다.
#[test]
fn numbered_names_do_not_collide() {
    let e = env();
    lays(
        &e,
        "1",
        "글\n\n## 예제\n\n## 예제 1\n\n## 예제\n",
        "글\n\n- [예제](#예제)\n- [예제 1](#예제-1)\n- [예제](#예제-2)\n\n## 예제\n\n## 예제 1\n\n## 예제\n",
    );
    lays(
        &e,
        "2",
        "글\n\n## 예제\n\n## 예제\n\n## 예제 1\n",
        "글\n\n- [예제](#예제)\n- [예제](#예제-1)\n- [예제 1](#예제-1-1)\n\n## 예제\n\n## 예제\n\n## 예제 1\n",
    );
}

/// 기호뿐인 제목은 없는 것처럼 센다.
#[test]
fn nameless_headings_do_not_count() {
    let e = env();
    let src = "글\n\n## 가\n\n### 🎉\n\n#### 다\n\n## 라\n";
    lays(&e, "1", src, &src.replacen("글\n\n", "글\n\n- [가](#가)\n  - [다](#다)\n- [라](#라)\n\n", 1));
    let src = "## ★★★\n\n### 나\n";
    lays(&e, "2", src, "## ★★★\n\n- [나](#나)\n\n### 나\n");
    let heads = "## ★\n\n### 가\n\n## 나\n";
    for (i, lead) in ["글\n\n", ""].iter().enumerate() {
        settles(&e, &format!("새로 {i}"), &format!("{lead}- [끝](#끝)\n  - [가](#가)\n- [나](#나)\n\n{heads}"), None, &format!("{lead}- [가](#가)\n- [나](#나)\n\n{heads}"));
    }
    // 그림뿐인 1수준 제목 뒤의 것이 문서의 이름이다.
    let d = e.open_as("3.md", "# ![로고](a.png)\n\n# 이름\n\n## 가\n");
    d.ok(toc(1, None, false));
    d.saved("# ![로고](a.png)\n\n# 이름\n\n- [가](#가)\n\n## 가\n");
}

/// 새 문서(받은 글이 없다)에서 친 제목으로도 겹 차례를 만들고 고친다.
#[test]
fn a_new_document_gets_a_nested_toc() {
    let e = env();
    let d = e.open("");
    d.ok(EditCmd::InsertText { at: pos(0, 0), text: "머리".into() });
    for (i, (level, text)) in [(2, "가"), (3, "나"), (4, "다")].into_iter().enumerate() {
        let p = i as u32;
        d.ok(EditCmd::SplitParagraph { at: pos(p, if p == 0 { 2 } else { 1 }) });
        d.ok(EditCmd::SetBlockKind { start: pos(p + 1, 0), end: pos(p + 1, 0), block: BlockKind::Heading(level) });
        d.ok(EditCmd::InsertText { at: pos(p + 1, 0), text: text.into() });
    }
    let src = "머리\n\n## 가\n\n### 나\n\n#### 다";
    d.saved(src);
    d.ok(toc(0, None, false));
    d.saved("머리\n\n- [가](#가)\n  - [나](#나)\n    - [다](#다)\n\n## 가\n\n### 나\n\n#### 다");
    d.ok(EditCmd::InsertText { at: pos(6, 1), text: "음".into() });
    d.ok(toc(0, None, true));
    d.saved("머리\n\n- [가](#가)\n  - [나](#나)\n    - [다음](#다음)\n\n## 가\n\n### 나\n\n#### 다음");
}

// ───────────────────────── 무작위 ─────────────────────────

struct Rng(u64);

impl Rng {
    fn below(&mut self, n: u64) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0 % n
    }
}

/// 차례 줄: (깊이, 글, 주소).
type Line = (u8, String, String);

/// 다시 읽은 블록들: 차례(글머리표 링크)와 제목.
fn read(src: &str) -> (Vec<Line>, Vec<(u8, String)>) {
    let map = SourceMap::parse(src.as_bytes()).unwrap();
    let (mut list, mut heads) = (Vec::new(), Vec::new());
    for b in map.blocks() {
        match &b.kind {
            FragKind::Heading { level, .. } if !b.text.trim().is_empty() => heads.push((*level, b.text.trim().to_owned())),
            FragKind::ListItemPara { .. } => list.push((b.depth, b.text.clone(), address(&map, &b))),
            _ => {}
        }
    }
    (list, heads)
}

fn address(map: &SourceMap, b: &Block) -> String {
    let n = b.runs.first().map_or(0, |r| r.1.link);
    if n == 0 || b.runs.iter().any(|r| r.1.link != n) {
        return String::new();
    }
    let tail = &map.links()[usize::from(n) - 1];
    tail.trim_start_matches("](").trim_end_matches(')').split(' ').next().unwrap().to_owned()
}

/// 제목들이 이 깊이까지면 차례가 어때야 하는가. 이름은 겹치지 않고 `slug`는 글 그대로인 글만 쓴다.
fn expected(heads: &[(u8, String)], depth: u8) -> Vec<Line> {
    let skip = usize::from(heads.first().is_some_and(|h| h.0 == 1) && heads.iter().filter(|h| h.0 == 1).count() == 1);
    let mut stack: Vec<u8> = Vec::new();
    let mut seen = std::collections::HashMap::new();
    let mut out = Vec::new();
    for (i, (level, text)) in heads.iter().enumerate() {
        let n = seen.entry(text.clone()).and_modify(|n| *n += 1).or_insert(0);
        let slug = if *n == 0 { format!("#{text}") } else { format!("#{text}-{n}") };
        if i < skip {
            continue;
        }
        while stack.last().is_some_and(|l| l >= level) {
            stack.pop();
        }
        stack.push(*level);
        if stack.len() as u8 <= depth {
            out.push((stack.len() as u8, text.clone(), slug));
        }
    }
    out
}

#[test]
fn random_changes_then_refresh() {
    let env_num = |k: &str, d: u64| std::env::var(k).ok().and_then(|v| v.parse().ok()).unwrap_or(d);
    let (rounds, seed) = (env_num("MD_TOC_ROUNDS", 25), env_num("MD_TOC_SEED", 7));
    let e = env();
    let mut tally = [0u32; 2];
    for round in 0..rounds {
        let mut rng = Rng(seed.wrapping_mul(0x9E37_79B9).wrapping_add(round * 1009 + 1));
        let eol = if rng.below(2) == 0 { "\n" } else { "\r\n" };
        let mut parts = vec!["## 처음".to_owned(), "머리".to_owned()];
        for i in 0..2 + rng.below(5) {
            parts.push(format!("{} 제목{}", "#".repeat(2 + rng.below(3) as usize), rng.below(4)));
            if rng.below(2) == 0 {
                parts.push(format!("글{i}"));
            }
        }
        let src = parts.join(&eol.repeat(2)) + eol;
        let d = e.open_as(&format!("r{round}.md"), &src);
        d.ok(toc(1, None, false));
        let mut cur = d.disk();
        // 사람이 다른 글머리 기호로 고쳐 둔 차례.
        let mark = ["- ", "* ", "+ "][rng.below(3) as usize];
        cur = cur.split_inclusive('\n').map(|l| if l.trim_start().starts_with("- [") { l.replacen("- ", mark, 1) } else { l.to_owned() }).collect();
        let mut log = vec![src.clone(), cur.clone()];
        for step in 0..8 {
            // 제목을 더하거나 지우거나 바꾼다. 문단은 저장본을 읽은 차례(빈 문단 없음)로 센다.
            let fresh = e.open_as(&format!("r{round}-{step}.md"), &cur);
            let map = SourceMap::parse(cur.as_bytes()).unwrap();
            let blocks = map.blocks();
            let heads: Vec<u32> = (0..blocks.len() as u32).filter(|i| matches!(blocks[*i as usize].kind, FragKind::Heading { .. })).collect();
            let pick = heads[rng.below(heads.len() as u64) as usize];
            let len = blocks[pick as usize].text.chars().count() as u32;
            match rng.below(4) {
                0 => {
                    fresh.ok(EditCmd::SplitParagraph { at: pos(pick, len) });
                    let level = 1 + rng.below(4) as u8;
                    fresh.ok(EditCmd::SetBlockKind { start: pos(pick + 1, 0), end: pos(pick + 1, 0), block: BlockKind::Heading(level) });
                    fresh.ok(EditCmd::InsertText { at: pos(pick + 1, 0), text: format!("새{}", rng.below(3)) });
                }
                1 if heads.len() > 2 => {
                    fresh.ok(EditCmd::SetBlockKind { start: pos(pick, 0), end: pos(pick, 0), block: BlockKind::Body });
                }
                2 => {
                    let level = 1 + rng.below(4) as u8;
                    fresh.ok(EditCmd::SetBlockKind { start: pos(pick, 0), end: pos(pick, 0), block: BlockKind::Heading(level) });
                }
                _ => {
                    fresh.ok(EditCmd::InsertText { at: pos(pick, len), text: "고".into() });
                }
            }
            let before = fresh.disk();
            let heads = read(&before).1;
            // 있던 차례가 담던 깊이는 맞는 줄 가운데 가장 깊은 것이다. 깊이를 정해 고친다.
            let depth = 1 + rng.below(3) as u8;
            let got = fresh.edit(toc(0, Some(depth), true));
            tally[usize::from(got.is_ok())] += 1;
            log.push(before.clone());
            if got == Err(ErrorCode::NoToc) {
                // 거의 다 바뀌어 차례로 알아보지 못했다.
                break;
            }
            got.unwrap_or_else(|c| panic!("{c:?} {log:?}"));
            let after = fresh.disk();
            let (list, heads_after) = read(&after);
            assert_eq!(heads_after, heads, "{log:?}");
            assert_eq!(list, expected(&heads, depth), "{log:?}\n{after:?}");
            // 남은 줄의 글머리 기호는 그대로다.
            assert!(after.lines().filter(|l| l.trim_start().contains("](#")).all(|l| l.trim_start().starts_with(mark)), "{log:?}\n{after:?}");
            assert_eq!(after.matches('\r').count() > 0, eol == "\r\n", "{after:?}");
            if after != before {
                fresh.undo();
                assert_eq!(fresh.disk(), before, "{log:?}");
                assert!(fresh.e.m.redo(&fresh.id).unwrap().is_some());
                assert_eq!(fresh.disk(), after, "{log:?}");
            }
            // 다음 걸음은 저장본에서.
            cur = after;
        }
    }
    // 거의 모든 걸음이 차례를 새로 고친다.
    assert!(tally[1] > tally[0] * 10, "{tally:?}");
    eprintln!("새로 고침 {}번, 알아보지 못함 {}번", tally[1], tally[0]);
}

// ───────────────────────── 무작위 문서 ─────────────────────────

impl Rng {
    fn pick<'a>(&mut self, of: &[&'a str]) -> &'a str {
        of[self.below(of.len() as u64) as usize]
    }

    fn one(&mut self, n: u64) -> bool {
        self.below(n) == 0
    }
}

/// 제목의 글에서 태그를 뺀 것(이 시험이 쓰는 것만).
fn label(text: &str) -> String {
    text.replace("<b>", "").replace("</b>", "").trim().to_owned()
}

/// 제목들의 이름. 이 시험이 쓰는 글자에서만 맞다.
fn slugs(heads: &[(u8, String)]) -> Vec<String> {
    let mut used: Vec<String> = Vec::new();
    for (_, text) in heads {
        let keep = |c: char| if c == ' ' { Some('-') } else { Some(c).filter(|c| (c.is_alphanumeric() && *c != '①') || matches!(c, '-' | '_')) };
        let base: String = label(text).to_lowercase().chars().filter_map(keep).collect();
        let next = (1..).map(|n| format!("{base}-{n}")).find(|s| !used.contains(s)).unwrap();
        used.push(if used.contains(&base) { next } else { base });
    }
    used
}

/// 제목들을 `depth`까지 담은 차례. `told`는 설명이 있던 줄이 가리킨 이름들로, 그 제목은 더 깊거나 문서의 이름이어도 남는다(셋째 겹까지).
fn wanted(heads: &[(u8, String)], depth: u8, told: &[&str]) -> Vec<Line> {
    let all: Vec<(u8, String, String)> = heads.iter().zip(slugs(heads)).filter(|(_, s)| !s.is_empty()).map(|((l, t), s)| (*l, label(t), s)).collect();
    let title = all.first().is_some_and(|h| h.0 == 1) && all.iter().filter(|h| h.0 == 1).count() == 1;
    let named = title && told.contains(&all[0].2.as_str());
    let mut path: Vec<(u8, usize)> = Vec::new();
    let (mut lines, mut keep) = (Vec::new(), Vec::new());
    for (level, text, slug) in all.into_iter().skip(usize::from(title && !named)) {
        path.retain(|p| p.0 < level);
        path.push((level, lines.len()));
        keep.push(path.len() as u8 <= (depth + u8::from(named)).min(3));
        if told.contains(&slug.as_str()) {
            path.iter().take(3).for_each(|p| keep[p.1] = true);
            *keep.last_mut().unwrap() = true;
        }
        lines.push((path.len().min(3) as u8, text, format!("#{slug}")));
    }
    lines.into_iter().zip(keep).filter(|l| l.1).map(|l| l.0).collect()
}

/// 목록마다 (줄, 원문 줄)들. 글머리표가 아닌 것의 깊이는 99다.
fn listed(src: &str) -> Vec<Vec<(Line, String)>> {
    let map = SourceMap::parse(src.as_bytes()).unwrap();
    let mut out: Vec<Vec<(Line, String)>> = Vec::new();
    let mut now = None;
    for b in map.blocks() {
        if b.list.is_some() && b.list != now {
            out.push(Vec::new());
        }
        now = b.list;
        if now.is_none() {
            continue;
        }
        let r = map.spans[b.frag].range();
        let from = src[..r.start].rfind(['\n', '\r']).map_or(0, |i| i + 1);
        let to = src[r.end..].find(['\n', '\r']).map_or(src.len(), |i| r.end + i);
        let bullet = matches!(&b.kind, FragKind::ListItemPara { marker } if !marker.starts_with(|c: char| c.is_ascii_digit()));
        out.last_mut().unwrap().push(((if bullet { b.depth } else { 99 }, b.text.clone(), address(&map, &b)), src[from..to].trim_start_matches('\u{feff}').to_owned()));
    }
    out
}

/// 차례 줄과 빈 줄을 뺀 줄들. 끝 줄바꿈이 없던 마지막 줄 뒤에 글이 올 수 있으므로 끝을 맞춘다.
fn others(src: &str) -> Vec<String> {
    let toc = |l: &str| l.trim_start().starts_with(['-', '*', '+']) && l.contains("](#");
    let all = src.trim_start_matches('\u{feff}').to_owned() + if src.contains("\r\n") { "\r\n" } else { "\n" };
    all.split('\n').filter(|l| !l.trim().is_empty() && !toc(l)).map(str::to_owned).collect()
}

fn said(raw: &str) -> Option<&str> {
    raw.contains("\"설명").then(|| raw.split('"').nth(1).unwrap())
}

/// 무작위 문서의 문단마다 붙인 번호로, 설명이 달린 줄의 제목을 이름과 상관없이 따라간다.
struct Known {
    /// 화면의 문단마다.
    ids: Vec<u32>,
    next: u32,
    /// 설명마다 그 제목의 번호와, 연 뒤로 그대로인 줄이면 그 링크.
    words: std::collections::HashMap<String, (u32, String)>,
    /// 설명마다 연 때의 제목.
    first: std::collections::HashMap<String, u32>,
    /// 한 번이라도 둘 이상이 함께 쓴 이름의 바탕과 그 글.
    twins: std::collections::HashSet<String>,
}

impl Known {
    fn new(e: &Env, id: &str, src: &str) -> Known {
        let n = shown(e, id).len() as u32;
        let mut k = Known { ids: (0..n).collect(), next: n, words: Default::default(), first: Default::default(), twins: Default::default() };
        let (heads, names) = (k.look(e, id, src), slugs(&read(src).1));
        for (line, raw) in listed(src).iter().flatten() {
            if let (Some(w), Some(h)) = (said(raw), names.iter().position(|n| line.2.strip_prefix('#') == Some(n))) {
                k.words.insert(w.into(), (heads[h], line.2.clone()));
                k.first.insert(w.into(), heads[h]);
            }
        }
        k
    }

    fn is_blank(&self, e: &Env, id: &str, para: u32) -> bool {
        shown(e, id)[para as usize].is_empty()
    }

    /// 명령을 따라 번호를 옮긴다. `blank`는 앞 문단이 비었는가이다.
    fn follow(&mut self, cmd: &EditCmd, blank: bool) {
        match cmd {
            EditCmd::SplitParagraph { at } => {
                self.ids.insert(at.para as usize + usize::from(at.offset > 0), self.next);
                self.next += 1;
            }
            EditCmd::JoinWithPrevious { at } => {
                self.ids.remove(at.para as usize - usize::from(blank));
            }
            _ => {}
        }
    }

    /// 지금 제목들의 번호.
    fn look(&mut self, e: &Env, id: &str, src: &str) -> Vec<u32> {
        let heads = read(src).1;
        let bases: Vec<String> = heads.iter().map(|h| format!("#{}", slugs(std::slice::from_ref(h))[0])).collect();
        for (i, base) in bases.iter().enumerate().filter(|(i, b)| bases.iter().position(|x| x == *b) != Some(*i)) {
            self.twins.extend([base.clone(), label(&heads[i].1)]);
        }
        let marks = e.m.bookmarks(id).unwrap().bookmarks;
        assert_eq!(marks.len(), heads.len(), "{src:?}");
        marks.iter().map(|b| self.ids[b.at.as_ref().unwrap().para as usize]).collect()
    }

    /// 이름이 같은 제목이 있(었)던 줄인가.
    fn is_twin(&self, line: &Line) -> bool {
        let stem = line.2.rsplit_once('-').filter(|(_, n)| n.bytes().all(|b| b.is_ascii_digit())).map(|x| x.0);
        self.twins.contains(&line.1) || self.twins.contains(&line.2) || stem.is_some_and(|s| self.twins.contains(s))
    }

    /// 새로 고친 뒤: 제목은 그대로이고 차례의 줄만 달라졌다.
    fn moved(&mut self, e: &Env, id: &str, heads: &[u32], names: &[String], new: &[(Line, String)]) {
        let n = shown(e, id).len() as u32;
        self.ids = (self.next..self.next + n).collect();
        self.next += n;
        let marks = e.m.bookmarks(id).unwrap().bookmarks;
        marks.iter().zip(heads).for_each(|(b, id)| self.ids[b.at.as_ref().unwrap().para as usize] = *id);
        for (line, raw) in new {
            let Some(w) = said(raw) else { continue };
            let Some(h) = names.iter().position(|x| *x == line.2[1..]) else { continue };
            let same = self.words.get(w).is_some_and(|(i, to)| *i == heads[h] && *to == line.2);
            self.words.insert(w.into(), (heads[h], if same { line.2.clone() } else { String::new() }));
        }
    }
}

const PLAIN: [&str; 7] = ["가", "나", "다", "라", "추진 배경", "일정", "예산"];
const ODD: [&str; 17] = [
    "가 1", "가-1", "`foo` 함수", "A &amp; B", "a\\_b", "\\[x\\] 상자", "**굵은** 것", "[링](http://a.com) 크", "1. 개요", "- 줄", "끝\\\\", "<b>태그</b>", "🙂 웃음", "가\\|나", "① 하나", "🎉", "가 2",
];

/// 온갖 모양의 차례가 든 문서를 한 자리에서 고치고 새로 고친다: 문서 맨 앞과 표 바로 뒤, 탭과 넓은 목록, 설명과 모양이 든 줄, 이웃한 목록, 1수준 제목.
/// 제목이 많아도 넣기·되돌리기·다시하기·새로 고치기가 저마다 문단 수의 제곱으로 느려지지 않는다. 전에는 이 문서에서 1분이 넘게 걸렸다.
#[test]
fn a_thousand_headings_take_seconds() {
    let e = env();
    let heads: String = (0..1000).map(|i| format!("## 제목 {i}\n\n글 {i}\n\n")).collect();
    let list: String = (0..1000).map(|i| format!("- [제목 {i}](#제목-{i})\n")).collect();
    let (src, want) = (format!("글\n\n{heads}"), format!("글\n\n{list}\n{heads}"));
    let old = want.replace("5](#제목-", "5](#옛-제목-");
    let start = std::time::Instant::now();
    let d = e.open(&src);
    d.ok(toc(0, None, false));
    d.saved(&want).undo().saved(&src);
    assert!(e.m.redo(&d.id).unwrap().is_some());
    d.saved(&want);
    let d = e.open_as("옛.md", &old);
    d.ok(toc(0, None, true));
    d.saved(&want).undo().saved(&old);
    assert!(start.elapsed() < Duration::from_secs(60), "{:?}", start.elapsed());
}

/// 저장, 되돌리기와 다시하기, 다시 열어 새로 고치기까지 본다. (`MD_TOC_DOCS`, `MD_TOC_SEED`)
#[test]
fn random_documents_then_refresh() {
    let env_num = |k: &str, d: u64| std::env::var(k).ok().and_then(|v| v.parse().ok()).unwrap_or(d);
    let (rounds, seed) = (env_num("MD_TOC_DOCS", 30), env_num("MD_TOC_SEED", 7));
    let e = env();
    let mut tally = std::collections::BTreeMap::<String, u32>::new();
    for round in 0..rounds {
        let mut r = Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15).wrapping_add(round.wrapping_mul(0x1234_5678_9ABC_DEF1)) | 1);
        for _ in 0..5 {
            r.below(2);
        }
        let odd = r.one(2);
        let head = |r: &mut Rng| if odd && r.one(2) { r.pick(&ODD) } else { r.pick(&PLAIN) }.to_owned();
        let mut parts: Vec<String> = Vec::new();
        // 차례 앞: 없음(문서 맨 앞), 표, 그 밖.
        match r.below(4) {
            0 => {}
            1 => parts.push(TABLE.trim_end().into()),
            _ => {
                if r.one(6) {
                    parts.push("---\ntitle: x\n---".into());
                }
                if r.one(2) {
                    parts.push("# 이름".into());
                }
                for _ in 0..r.below(3) {
                    parts.push(r.pick(&["머리", TABLE.trim_end(), "```\n# 거짓 제목\n```", "<!-- toc -->", "> 인용", "* 메모 하나\n* 메모 둘", "- 할 일\n  - 겹", "1. 첫째\n2. 둘째", "+ 더함\n\n+ 느슨", "두 줄\n글", "***"]).into());
                }
            }
        }
        let mut body: Vec<String> = Vec::new();
        for _ in 0..2 + r.below(5) {
            body.push(format!("{} {}", "#".repeat(1 + r.below(4) as usize), head(&mut r)));
            if r.one(2) {
                body.push(r.pick(&["글", "- 항목\n  - 겹", "-\t항목\n\t- 겹", "* 항목", TABLE.trim_end(), "```\nx\n```", "글 [가](#가) 참조", "1. 번호"]).into());
            }
        }
        let all = [parts.join("\n\n"), body.join("\n\n")].join("\n\n") + "\n";
        let lines = wanted(&read(&all).1, 1 + r.below(3) as u8, &[]);
        let marks = [["-", "*", "+"], ["*", "*", "*"], ["+", "+", "+"], ["-", "-", "-"]][r.below(4) as usize];
        let (ind, pad) = [("    ", " "), ("\t", "\t"), ("    ", "   "), ("  ", " ")][r.below(4) as usize];
        let mut rows = Vec::new();
        for (n, (d, text, to)) in lines.iter().enumerate() {
            let plain = bitgeul_core::markdown::escape(text);
            let (text, to) = match r.below(14) {
                0 => ("옛것".to_owned(), "#옛것".to_owned()),
                1 if !plain.contains(['`', '\\']) => (format!("**{plain}**"), to.clone()),
                2 => ("`코드`".to_owned(), to.clone()),
                3 => continue,
                _ => (plain, to.clone()),
            };
            let title = if r.one(4) { format!(" \"설명{n}\"") } else { String::new() };
            rows.push(format!("{}{}{pad}[{text}]({to}{title})", ind.repeat(*d as usize - 1), marks[(*d as usize - 1).min(2)]));
        }
        let have = !rows.is_empty() && !r.one(8);
        parts.push(if have { rows.join(if r.one(4) { "\n\n" } else { "\n" }) } else { "여기".into() });
        parts.extend(["* 뒤 목록", "- 뒤 목록", "<!-- tocstop -->", "1. 뒤 번호", "[r]: http://a.com"].get(r.below(9) as usize).map(|s| s.to_string()));
        parts.extend(body);
        let mut src = parts.join("\n\n");
        if !r.one(4) {
            src.push('\n');
        }
        if r.one(6) {
            src.insert(0, '\u{feff}');
        }
        if r.one(4) {
            src = src.replace('\n', "\r\n");
        }
        let d = e.open_as(&format!("f{round}.md"), &src);
        let mut log = vec![format!("{src:?}")];
        let mut known = Known::new(&e, &d.id, &src);
        for step in 0..6 {
            for _ in 0..r.below(4) {
                let heads = e.m.bookmarks(&d.id).unwrap().bookmarks;
                if heads.is_empty() {
                    break;
                }
                let h = &heads[r.below(heads.len() as u64) as usize];
                let (p, len) = (h.at.as_ref().unwrap().para, h.name.chars().count() as u32);
                let kind = |p, level| EditCmd::SetBlockKind { start: pos(p, 0), end: pos(p, 0), block: BlockKind::Heading(level) };
                let cmds = match r.below(8) {
                    0 => vec![EditCmd::InsertText { at: pos(p, len), text: r.pick(&["고", " 1", "*", "]", " "]).into() }],
                    1 => vec![EditCmd::DeleteRange { from: pos(p, 0), to: pos(p, 1) }],
                    2 | 3 => vec![kind(p, 1 + r.below(4) as u8)],
                    4 => vec![EditCmd::SetBlockKind { start: pos(p, 0), end: pos(p, 0), block: BlockKind::Body }],
                    5 | 6 => {
                        let text = r.pick(&PLAIN).into();
                        vec![EditCmd::SplitParagraph { at: pos(p, len) }, kind(p + 1, 1 + r.below(4) as u8), EditCmd::InsertText { at: pos(p + 1, 0), text }]
                    }
                    _ if p > 0 => vec![EditCmd::JoinWithPrevious { at: pos(p, 0) }],
                    _ => continue,
                };
                e.clock.advance(5_000);
                let blank = p > 0 && known.is_blank(&e, &d.id, p - 1);
                let ok = e.m.edit(&d.id, cmds.clone()).map(|_| ());
                if ok.is_ok() {
                    known.follow(&cmds[0], blank);
                }
                log.push(format!("{cmds:?} => {ok:?}"));
            }
            if r.one(5) {
                let cmd = EditCmd::SplitParagraph { at: pos(r.below(6) as u32, 0) };
                let ok = d.edit(cmd.clone()).map(|_| ());
                if ok.is_ok() {
                    known.follow(&cmd, false);
                }
                log.push(format!("{cmd:?} => {ok:?}"));
            }
            assert_eq!(e.m.save_now(&d.id).unwrap(), SaveState::Saved, "{log:#?}");
            let before = d.disk();
            let ids = known.look(&e, &d.id, &before);
            let refresh = have || !r.one(3);
            let depth = if r.one(2) { None } else { Some(1 + r.below(3) as u8) };
            let caret = if r.one(2) { 0 } else { r.below(12) as u32 };
            let got = d.edit(toc(caret, depth, refresh)).map(|_| ());
            log.push(format!("앞 {before:?}\n    {caret} {depth:?} {refresh} => {got:?}"));
            *tally.entry(format!("{} {got:?}", if refresh { "새로" } else { "넣기" })).or_default() += 1;
            // 받았든 거절했든 저장된다.
            assert_eq!(e.m.save_now(&d.id).unwrap(), SaveState::Saved, "{log:#?}");
            let after = d.disk();
            if got.is_err() {
                assert_eq!(after, before, "{log:#?}");
                match got {
                    Err(ErrorCode::NoToc | ErrorCode::NoHeadings) => break,
                    Err(ErrorCode::MdEditUnsupported) => eprintln!("거절 {log:#?}"),
                    _ => {}
                }
                continue;
            }
            log.push(format!("뒤 {after:?}"));
            let (heads, olds, news) = (read(&before).1, listed(&before), listed(&after));
            assert_eq!(read(&after).1, heads, "제목이 달라짐 {log:#?}");
            assert_eq!(others(&after), others(&before), "다른 줄이 달라짐 {log:#?}");
            // 고친 차례는 있던 목록 하나에서 왔고, 기대한 그대로 한 목록으로 있다.
            let names = slugs(&heads);
            let tocs = olds.iter().filter(|l| l.iter().all(|x| x.0 .2.starts_with('#')));
            let from: Vec<&[(Line, String)]> = if refresh { tocs.map(Vec::as_slice).collect() } else { vec![&[]] };
            // 사이의 제목을 비워 저장본에서 차례가 이웃 목록과 하나로 읽히면 어느 줄이 차례인지 가릴 수 없다. 그대로인 것만 본다.
            if from.is_empty() && after == before {
                continue;
            }
            let fits = |old: &[(Line, String)]| {
                // 설명이 있는 줄의 제목: 링크가 가는 것, 없으면 글이 같은 것(다른 줄의 것이 아니면).
                let of = |(_, text, to): &Line| {
                    let named = names.iter().position(|n| *n == to[1..]);
                    named.or_else(|| (0..heads.len()).find(|h| label(&heads[*h].1) == *text && !old.iter().any(|o| o.0 .2[1..] == names[*h])))
                };
                let words = || old.iter().filter_map(|x| Some((&x.0, said(&x.1)?)));
                news.iter().find(|new| {
                    // 이름이 같은 제목이 있던 줄과 끊긴 줄은 간 곳을 보고, 그것이 맞는지는 아래에서 따로 본다.
                    let gone_to = |w: &str| new.iter().find(|n| said(&n.1) == Some(w)).and_then(|n| names.iter().position(|x| *x == n.0 .2[1..]));
                    let told: Vec<&str> = words().filter_map(|(l, w)| if known.is_twin(l) { gone_to(w) } else { of(l).or_else(|| gone_to(w)) }).map(|h| names[h].as_str()).collect();
                    let mut deep = depth.map_or(1..=8, |d| d..=d);
                    deep.any(|d| new.iter().map(|x| &x.0).eq(&wanted(&heads, d, &told)))
                })
            };
            let Some((old, new)) = from.iter().find_map(|old| fits(old).map(|new| (*old, new))) else {
                panic!("기대한 차례가 한 목록으로 없음 {log:#?}\n{news:#?}");
            };
            // 문서에 있는 제목의 설명은 그 제목에 있고, 사라진 제목의 것은 없던 줄에만 간다.
            for (line, raw) in old {
                let Some(words) = said(raw) else { continue };
                let now: Vec<&(Line, String)> = new.iter().filter(|n| said(&n.1) == Some(words)).collect();
                assert!(now.len() <= 1, "설명이 둘로 {log:#?}");
                let linked = names.iter().any(|n| *n == line.2[1..]);
                if known.is_twin(line) || !linked {
                    let place = now.first().and_then(|n| names.iter().position(|x| *x == n.0 .2[1..]));
                    let own = known.words.get(words).and_then(|(id, _)| ids.iter().position(|x| x == id));
                    // 연 뒤로 그대로인 줄은 꼭 제 제목에 있다. 그 밖에는 링크가 가는 제목에 둔 것까지 맞다.
                    let sure = known.words.get(words).is_some_and(|(_, to)| *to == line.2);
                    let how = match (own, place) {
                        (Some(h), Some(p)) if h == p => "제 제목",
                        (None, _) => "제목이 사라짐",
                        (Some(_), Some(p)) if names[p] == line.2[1..] => "링크를 믿음",
                        (Some(_), Some(_)) => "다른 제목",
                        (Some(_), None) => "잃음",
                    };
                    let what = if linked { "같은 이름" } else { "끊긴 줄" };
                    *tally.entry(format!("{what}: {how}{}", if sure { " (연 그대로)" } else { "" })).or_default() += 1;
                    if how == "다른 제목" || how == "잃음" || (sure && how == "링크를 믿음") {
                        eprintln!("{how} {sure} {words} {log:#?}");
                    }
                    continue;
                }
                assert!(now.len() == 1 && now[0].0 .2 == line.2, "{words}이 제자리에 없음 {log:#?}");
            }
            // 글과 이름이 같은 줄은 바이트까지 그대로다(들여쓰기는 깊이를 따른다). 제목의 차례가 바뀌어 다른 줄을 건너간 줄은 새로 적히므로 글자 모양까지만 본다.
            let text = |raw: &str| raw[raw.find('[').unwrap()..].to_owned();
            let place = |of: &[(Line, String)], name: &str| of.iter().position(|x| x.0 .2 == name);
            let crossed = |name: &str| {
                let (a, b) = (place(old, name), place(new, name));
                old.iter().any(|o| place(new, &o.0 .2).is_some_and(|n| (place(old, &o.0 .2) < a) != (Some(n) < b) && o.0 .2 != name))
            };
            for (line, raw) in old {
                let Some((_, now)) = new.iter().find(|n| (&n.0 .1, &n.0 .2) == (&line.1, &line.2)) else { continue };
                if old.iter().filter(|o| o.0 .2 == line.2).count() > 1 || known.is_twin(line) {
                    continue;
                }
                // 이름이 같은 다른 제목에 붙었던 설명이 연 때의 제목으로 돌아온 줄.
                let home = names.iter().position(|n| *n == line.2[1..]).map(|h| ids[h]);
                if said(now) != said(raw) && said(now).is_some_and(|w| known.first.get(w).copied() == home) {
                    continue;
                }
                let same = if crossed(&line.2) {
                    let bold = |raw: &str| (text(raw).replace("**", ""), raw.contains("**"));
                    bold(now) == bold(raw)
                } else {
                    // 글 앞에서 친 Enter로 새로 적혔던 줄은 받은 바이트로 돌아올 수 있다.
                    text(now) == text(raw) || listed(&src).iter().flatten().any(|(_, r)| r.ends_with(&text(now)))
                };
                assert!(same, "줄이 달라짐 {raw:?} {log:#?}");
            }
            known.moved(&e, &d.id, &ids, &names, new);
            if after != before {
                d.undo();
                assert_eq!(d.disk(), before, "되돌리기 {log:#?}");
                assert!(e.m.redo(&d.id).unwrap().is_some());
                assert_eq!(d.disk(), after, "다시하기 {log:#?}");
            }
            // 이어서, 그리고 다시 열어 새로 고쳐도 그대로다. 차례로 보이는 목록이 하나일 때만 어느 것인지 안다.
            if news.iter().filter(|l| l.iter().all(|x| x.0 .2.starts_with('#'))).count() == 1 {
                d.edit(toc(0, depth, true)).unwrap_or_else(|c| panic!("이어서 새로 {c:?} {log:#?}"));
                assert_eq!(d.disk(), after, "이어서 새로 {log:#?}");
                let again = e.open_as(&format!("g{round}-{step}.md"), &after);
                again.edit(toc(0, depth, true)).unwrap_or_else(|c| panic!("다시 열어 새로 {c:?} {log:#?}"));
                assert_eq!(again.disk(), after, "다시 열어 새로 {log:#?}");
                e.m.close(&again.id).unwrap();
            }
        }
        e.m.close(&d.id).unwrap();
    }
    eprintln!("{tally:#?}");
    let count = |k: &str| tally.iter().filter(|(t, _)| t.contains(k)).map(|(_, n)| n).sum::<u32>();
    assert!(count("새로 Ok") > 10 * count("MdEditUnsupported"), "{tally:?}");
}
