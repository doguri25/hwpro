//! 마크다운의 링크 걸기·고치기·떼기(`SetLink`), 제목으로 가는 링크, 문단 안 줄 나눔(세션 길).
//! `cargo test -p bitgeul-core --all-features --test md_links`

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use bitgeul_core::clock::ManualClock;
use bitgeul_core::config::{CoreConfig, SaveTiming};
use bitgeul_core::markdown::SourceMap;
use bitgeul_core::protocol::{CellStep, CharProps, DocStatus, EditCmd, EditResult, ErrorCode, SaveState, TextPos};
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
        let path = self.dir.path().join("글.md");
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

fn cell(para: u32, cell: u32, offset: u32) -> TextPos {
    TextPos { section: 0, para, offset, cell: vec![CellStep { control: 0, cell, para: 0 }] }
}

fn link(start: TextPos, to: u32, address: Option<&str>) -> EditCmd {
    EditCmd::SetLink { end: TextPos { offset: to, ..start.clone() }, start, address: address.map(str::to_owned) }
}

fn put(para: u32, offset: u32, text: &str) -> EditCmd {
    EditCmd::InsertText { at: pos(para, offset), text: text.into() }
}

impl Doc<'_> {
    fn edit(&self, cmd: EditCmd) -> Result<EditResult, ErrorCode> {
        self.e.clock.advance(5_000);
        self.e.m.edit(&self.id, vec![cmd])
    }

    #[track_caller]
    fn ok(&self, cmd: EditCmd) -> &Self {
        self.edit(cmd).unwrap();
        self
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

    fn link_of(&self, a: TextPos, b: u32) -> Option<String> {
        self.e.m.format_state(&self.id, a.clone(), TextPos { offset: b, ..a }).unwrap().link
    }
}

#[test]
fn a_link_is_made_changed_and_removed() {
    let e = env();
    let src = "자세한 **내용은 누리집** 보기\n\n* 하나 [둘](<주 소> \"제목\") 셋\n";
    let d = e.open(src);
    d.ok(link(pos(0, 8), 11, Some("https://a.com/b?c=1&d=2")));
    assert_eq!(d.link_of(pos(0, 9), 9).as_deref(), Some("https://a.com/b?c=1&d=2"));
    let made = src.replace("누리집**", "[누리집](https://a.com/b?c=1&d=2)**");
    d.saved(&made);
    // 다시 같은 주소면 아무 일도 없다.
    let same = d.edit(link(pos(0, 9), 9, Some("https://a.com/b?c=1&d=2"))).unwrap();
    assert_eq!(same.revision, d.edit(link(pos(0, 0), 1, None)).unwrap().revision, "뗄 것이 없는 떼기");
    // 커서만 두어도 그 링크의 주소를 바꾼다. 제목은 지킨다.
    d.ok(link(pos(1, 4), 4, Some("mailto:a@b.com")));
    d.saved(&made.replace("<주 소>", "mailto:a@b.com"));
    d.undo().undo().saved(src);
    // 떼면 글만 남는다. 여럿이면 함께 뗀다.
    d.ok(link(pos(1, 0), 2, Some("https://b.com"))).ok(link(pos(1, 0), 6, None));
    d.saved(&src.replace("[둘](<주 소> \"제목\")", "둘"));
    assert_eq!(d.link_of(pos(1, 3), 4), None);
}

#[test]
fn links_meet_like_in_hancom_documents() {
    let e = env();
    let d = e.open("가 [나다](a) 라 [마](b) 바\n\n가 <b>나</b>\n\n끝\n");
    let to = Some("https://c.com");
    assert_eq!(d.edit(link(pos(0, 3), 6, to)).unwrap_err(), ErrorCode::NotEditable, "반만 걸친 링크");
    assert_eq!(d.edit(link(pos(0, 0), 0, to)).unwrap_err(), ErrorCode::BadArgs, "글이 없다");
    assert_eq!(d.edit(link(pos(2, 0), 1, Some("file:///etc/passwd"))).unwrap_err(), ErrorCode::BadArgs);
    assert_eq!(d.edit(link(pos(1, 0), 1, to)).unwrap_err(), ErrorCode::PartLocked);
    let across = EditCmd::SetLink { start: pos(0, 0), end: pos(2, 1), address: to.map(str::to_owned) };
    assert_eq!(d.edit(across).unwrap_err(), ErrorCode::BadArgs);
    // 통째로 품으면 한 링크가 된다.
    d.ok(link(pos(0, 0), 10, to)).saved("[가 나다 라 마 바](https://c.com)\n\n가 <b>나</b>\n\n끝\n");
    // 가운데를 나누면 둘 다 링크이고 다시 붙이면 하나다.
    d.ok(EditCmd::SplitParagraph { at: pos(0, 4) });
    d.saved("[가 나다](https://c.com)\n\n[ 라 마 바](https://c.com)\n\n가 <b>나</b>\n\n끝\n".replace("[ 라", "[&#32;라").as_str());
    d.undo().saved("[가 나다 라 마 바](https://c.com)\n\n가 <b>나</b>\n\n끝\n");
}

#[test]
fn links_in_cells_and_headings() {
    let e = env();
    let src = "# 추진 배경\n\n## 추진 배경\n\n| 가 | 나 |\n|---|---|\n| 다 | 라마 |\n";
    let d = e.open(src);
    d.ok(link(cell(2, 3, 0), 1, Some("https://a.com/x|y")));
    d.ok(link(pos(0, 0), 2, Some("#추진 배경")));
    d.ok(link(cell(2, 0, 0), 1, Some("#추진-배경-1")));
    d.saved("# [추진](#추진-배경) 배경\n\n## 추진 배경\n\n| [가](#추진-배경-1) | 나 |\n|---|---|\n| 다 | [라](https://a.com/x%7Cy)마 |\n");
    assert_eq!(d.edit(link(pos(1, 0), 1, Some("#없는 제목"))).unwrap_err(), ErrorCode::BadArgs);
    // 책갈피의 목록 자리에는 제목들이 온다.
    let marks = e.m.bookmarks(&d.id).unwrap();
    let names: Vec<_> = marks.bookmarks.iter().map(|b| (b.name.as_str(), b.at.as_ref().map(|a| a.para), b.page, b.fixed)).collect();
    assert_eq!(names, [("추진 배경", Some(0), Some(0), true), ("추진 배경", Some(1), Some(0), true)]);
}

#[test]
fn shift_enter_breaks_the_line_only() {
    let e = env();
    let src = "가나다  \n라\n\n- 하나\n- 둘\n\n# 제목\n";
    let d = e.open(src);
    d.ok(put(0, 2, "\n")).saved(&src.replace("가나다", "가나  \n다"));
    d.ok(put(1, 1, "\n")).saved("가나  \n다  \n라\n\n- 하  \n  나\n- 둘\n\n# 제목\n");
    // 문단 끝에서 먼저 나누고 이어 친다.
    d.ok(put(2, 1, "\n")).saved("가나  \n다  \n라\n\n- 하  \n  나\n- 둘<br>\n\n# 제목\n");
    d.ok(put(2, 2, "셋")).saved("가나  \n다  \n라\n\n- 하  \n  나\n- 둘  \n  셋\n\n# 제목\n");
    // 한 줄 제목에는 `<br>`이다.
    d.ok(put(3, 1, "\n")).saved("가나  \n다  \n라\n\n- 하  \n  나\n- 둘  \n  셋\n\n# 제<br>목\n");
    for _ in 0..5 {
        d.undo();
    }
    d.saved(src);
    // 줄 나눔만 남은 문단은 빈 문단처럼 적지 않는다.
    d.ok(put(2, 1, "\n")).ok(EditCmd::DeleteRange { from: pos(2, 0), to: pos(2, 1) });
    d.saved("가나다  \n라\n\n- 하나\n\n# 제목\n");
    d.undo().undo();
    d.ok(EditCmd::DeleteRange { from: pos(0, 3), to: pos(0, 4) }).saved(&src.replace("  \n라", "라"));
}

struct Rng(u64);

impl Rng {
    fn below(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % n as u64) as usize
    }
}

/// 링크와 줄 나눔, 굵게를 마구 섞어도 저장이 늘 되고 다시 읽은 글과 주소가 화면과 같다. `MD_LINK_ROUNDS`로 더 돈다.
#[test]
fn random_links_always_save_and_read_back() {
    let rounds: u64 = std::env::var("MD_LINK_ROUNDS").ok().and_then(|v| v.parse().ok()).unwrap_or(2);
    let docs = ["", "가 [나다](a \"제\") **라** <https://b.c/d_e>\n\n- 가 [나](b)\n- 다  \n  라\n", "# 가 나\n\n가 _나_ [다\n라](c)\n바<br>사\n"];
    let words = ["가", "나 다", "\n", "\"말\"", "[", "](", "*", "은", " ", "_", "|"];
    let addresses = ["https://a.com", "https://a.com/(b)_c", "mailto:a@b.com", "#가 나"];
    let e = env();
    let (mut done, mut refused) = (0, 0);
    for (n, src) in docs.iter().enumerate() {
        for seed in 1..=rounds {
            let mut rng = Rng(0x9E37_79B9_7F4A_7C15 ^ (n as u64 * 977 + seed * 131));
            let d = e.open(src);
            let mut log = Vec::new();
            for turn in 0..40 {
                let shown = shown(&d);
                let p = rng.below(shown.len());
                let len = shown[p].len();
                let (x, y) = (rng.below(len + 1) as u32, rng.below(len + 1) as u32);
                let (a, b, p) = (x.min(y), x.max(y), p as u32);
                let cmd = match rng.below(11) {
                    0..=2 => put(p, x, words[rng.below(words.len())]),
                    3 => EditCmd::SplitParagraph { at: pos(p, x) },
                    4 if p > 0 => EditCmd::JoinWithPrevious { at: pos(p, 0) },
                    5 => EditCmd::DeleteRange { from: pos(p, a), to: pos(p, b.min(a + 3)) },
                    6 => link(pos(p, a), b, None),
                    7 => EditCmd::FormatChars { start: pos(p, a), end: pos(p, b), props: CharProps { bold: Some(rng.below(3) > 0), ..Default::default() } },
                    8 => {
                        drop(if rng.below(3) > 0 { e.m.undo(&d.id) } else { e.m.redo(&d.id) }.unwrap());
                        log.push("되돌리기나 다시 하기".to_string());
                        continue;
                    }
                    _ => link(pos(p, a), b, Some(addresses[rng.below(addresses.len())])),
                };
                log.push(format!("{cmd:?}"));
                match d.edit(cmd) {
                    Ok(_) => done += 1,
                    Err(ErrorCode::BadArgs | ErrorCode::NotEditable | ErrorCode::PartLocked | ErrorCode::MdEditUnsupported) => refused += 1,
                    Err(c) => panic!("문서 {n} 씨앗 {seed}: {c:?}\n{}", log.join("\n")),
                }
                if turn % 2 == 1 {
                    let state = e.m.save_now(&d.id).unwrap();
                    let saved = std::fs::read_to_string(&d.path).unwrap();
                    let at = || format!("문서 {n} 씨앗 {seed} {src:?}\n{}\n{saved}", log.join("\n"));
                    assert_eq!(state, SaveState::Saved, "{}", at());
                    let want: Vec<_> = self::shown(&d).into_iter().filter(|p| p.iter().any(|c| c.0 != '\n') && !matches!(p[..], [(' ', _)])).collect();
                    assert_eq!(read_back(&saved), want, "{}", at());
                }
            }
            e.m.close(&d.id).unwrap();
        }
    }
    eprintln!("한 고침 {done}, 거절 {refused}");
    assert!(done > refused, "너무 많이 거절했다: {refused}/{done}");
}

type Linked = Vec<(char, Option<String>)>;

/// 화면의 문단마다 글자와 그 링크의 주소. 링크의 끝에 놓인 줄 나눔은 저장하며 링크를 뗀다.
fn shown(d: &Doc) -> Vec<Linked> {
    let (tx, rx) = std::sync::mpsc::channel();
    let read = move |e: &mut bitgeul_core::engine::DocEngine| {
        let all: Vec<_> = (0..).map_while(|p| e.para_rich(p)).collect();
        tx.send(all).unwrap();
    };
    d.e.m.engine_for_test(&d.id, read).unwrap();
    let all = rx.recv().unwrap();
    all.iter()
        .zip(0..)
        .map(|(r, p)| {
            let r = r.tidy();
            let marks: Vec<_> = r.chars().collect();
            marks.iter().zip(0..).map(|((c, m), i)| (*c, if m.link > 0 { d.link_of(pos(p, i), i + 1) } else { None })).collect()
        })
        .collect()
}

fn read_back(src: &str) -> Vec<Linked> {
    let map = SourceMap::parse(src.as_bytes()).unwrap();
    let address = |n: u16| {
        let tail = &map.links()[usize::from(n) - 1];
        let one = SourceMap::parse(format!("[가{tail}\n").as_bytes()).unwrap();
        assert_eq!(one.links(), std::slice::from_ref(tail));
        // 제목과 꺾쇠를 뗀 주소.
        let inner = tail.trim_start_matches("](").trim_end_matches(')');
        inner.split(" \"").next().unwrap().replace("&amp;", "&")
    };
    map.blocks().iter().filter(|b| b.text != " ").map(|b| b.rich().chars().map(|(c, m)| (c, (m.link > 0).then(|| address(m.link)))).collect()).collect()
}
