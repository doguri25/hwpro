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
    let texts = ["a ] b [ c", "![그림](a.png) 뒤", "`코드` 와 ~~줄~~", "<b> & $x^2$ | \\", "# 앞 샵 #", "[x] 상자", "☐ 상자", "1) 번호", "- 줄표", "끝\\", "🙂 웃음", "[^1] 각주", "http://a.com 주소", "A  B"];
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
            assert_eq!(item.text, blocks.last().unwrap().text.trim(), "{out:?}");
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
