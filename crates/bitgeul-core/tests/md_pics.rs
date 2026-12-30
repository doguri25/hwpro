//! 마크다운의 그림: 상대 경로의 그림을 종이에 보이고, 넣으면 문서 옆 `<이름>.assets`에 파일을 두고 상대 경로를 적는다.
//! `cargo test -p bitgeul-core --all-features --test md_pics`
//!
//! 시계는 `ManualClock`이라 자동 저장은 돌지 않는다. 저장은 `save_now`(강제)로만 한다.

use std::io::Cursor;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use bitgeul_core::clock::ManualClock;
use bitgeul_core::config::{CoreConfig, SaveTiming};
use bitgeul_core::engine::DocEngine;
use bitgeul_core::protocol::{DocFormat, DocStatus, EditCmd, ErrorCode, PicRef, Placement, SaveState, TextPos};
use bitgeul_core::session::DocManager;
use tempfile::TempDir;

const LONG: Duration = Duration::from_secs(60);

fn png(w: u32, h: u32, seed: u8) -> Vec<u8> {
    let img = image::RgbImage::from_fn(w, h, |x, y| image::Rgb([(x as u8).wrapping_add(seed), y as u8, seed]));
    let mut out = Cursor::new(Vec::new());
    img.write_to(&mut out, image::ImageFormat::Png).unwrap();
    out.into_inner()
}

struct Env {
    m: DocManager,
    dir: TempDir,
    _data: TempDir,
}

fn env() -> Env {
    let (dir, data) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let mut cfg = CoreConfig::new(data.path().to_path_buf());
    cfg.clock = Arc::new(ManualClock::new(1_000_000));
    cfg.save = SaveTiming { quiet_ms: 50, max_interval_ms: 200 };
    cfg.temp_roots = Vec::new();
    Env { m: DocManager::with_config(Arc::new(cfg)), dir, _data: data }
}

impl Env {
    fn put(&self, name: &str, bytes: &[u8]) -> PathBuf {
        let p = self.dir.path().join(name);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(&p, bytes).unwrap();
        p
    }

    fn open(&self, path: &std::path::Path) -> String {
        let s = self.m.open_path(path);
        let s = self.m.wait_settled(&s.doc_id, LONG).unwrap();
        assert!(matches!(s.status, DocStatus::Ready { .. }), "{s:?}");
        s.doc_id
    }

    fn edit(&self, id: &str, cmds: Vec<EditCmd>) -> Result<Option<PicRef>, ErrorCode> {
        self.m.edit(id, cmds).map(|r| r.picture)
    }

    fn save(&self, id: &str) {
        assert_eq!(self.m.save_now(id), Ok(SaveState::Saved));
    }

    /// 그림이 종이에 몇 장 그려지는가.
    fn drawn(&self, id: &str) -> usize {
        self.m.pictures(id, vec![0]).unwrap().pages.iter().map(|p| p.pictures.len()).sum()
    }

    fn insert(&self, id: &str, at: TextPos, bytes: Vec<u8>) -> Result<Option<PicRef>, ErrorCode> {
        let name = self.m.put_picture_bytes(id, bytes).unwrap().name;
        self.edit(id, vec![EditCmd::InsertPicture { at, name, width: None, height: None, placement: Placement::Wrap }])
    }

    fn read(&self, name: &str) -> String {
        std::fs::read_to_string(self.dir.path().join(name)).unwrap()
    }
}

fn pos(para: u32, offset: u32) -> TextPos {
    TextPos { section: 0, para, offset, cell: vec![] }
}

fn text(at: TextPos, text: &str) -> EditCmd {
    EditCmd::InsertText { at, text: text.into() }
}

#[test]
fn relative_pictures_are_drawn_and_kept() {
    let e = env();
    e.put("그림/가 나.png", &png(40, 30, 1));
    e.put("b.png", &png(20, 20, 2));
    e.put("가짜.png", b"not a picture");
    let src = "# 제목\n\n![가](그림/가%20나.png)\n\n- [![](./b.png \"제목\")](https://a.kr)\n\n![](https://a.kr/c.png)\n\n![없음](없음.png)\n\n![](가짜.png)\n\n끝\n";
    let path = e.put("글.md", src.as_bytes());
    let id = e.open(&path);
    assert_eq!(e.drawn(&id), 2);
    let find = |q: &str| e.m.find(&id, q.to_string()).unwrap().total;
    assert_eq!((find("https://a.kr/c.png"), find("없음.png"), find("가짜.png")), (1, 1, 1), "보일 수 없는 그림은 경로를 적는다");
    // 딴 곳을 고쳐도 그림 줄은 바이트까지 그대로다.
    e.edit(&id, vec![text(pos(6, 1), "!")]).unwrap();
    e.save(&id);
    assert_eq!(e.read("글.md"), src.replace("끝", "끝!"));
    let locked = |id: &str| e.m.pictures(id, vec![0]).unwrap().pages[0].pictures.iter().map(|p| p.locked).collect::<Vec<_>>();
    assert_eq!(locked(&id), [false, false]);
    let quoted = e.put("인용.md", "> ![](b.png)\n".as_bytes());
    let other = e.open(&quoted);
    assert_eq!(locked(&other), [true], "인용 안은 고칠 수 없다");
    e.m.close(&other).unwrap();
    // 그림 문단에 글을 칠 수 없다. 그림의 크기와 모양은 마크다운에 적을 수 없다.
    assert_eq!(e.edit(&id, vec![text(pos(1, 0), "가")]), Err(ErrorCode::PartLocked));
    let target = PicRef { section: 0, para: 1, cell: vec![], control: 0 };
    let turn = EditCmd::ShapePicture { target, crop: None, angle: Some(90), flip: None };
    assert_eq!(e.edit(&id, vec![turn]), Err(ErrorCode::MdEditUnsupported));
}

#[test]
fn a_new_picture_goes_beside_the_document() {
    let e = env();
    let path = e.put("보고서 1.md", "앞뒤\n\n끝\n".as_bytes());
    let id = e.open(&path);
    let pic = png(50, 40, 3);
    let at = e.insert(&id, pos(0, 1), pic.clone()).unwrap().unwrap();
    assert_eq!((at.para, e.drawn(&id)), (1, 1));
    // 저장하기 전에도 원문 보기가 적을 줄을 보인다.
    let line = "![그림1](보고서%201.assets/그림1.png)";
    let lines = e.m.source(&id).unwrap().lines;
    assert!(lines.iter().any(|l| l.text == line && l.para == Some(1) && l.changed), "{lines:?}");
    assert!(!e.dir.path().join("보고서 1.assets").exists(), "저장하기 전에는 파일을 두지 않는다");
    e.save(&id);
    assert_eq!(e.read("보고서 1.md"), format!("앞\n\n{line}\n\n뒤\n\n끝\n"));
    assert_eq!(std::fs::read(e.dir.path().join("보고서 1.assets/그림1.png")).unwrap(), pic);
    // 같은 그림은 같은 파일, 다른 그림은 다음 번호.
    e.insert(&id, pos(3, 1), pic.clone()).unwrap();
    e.insert(&id, pos(4, 0), png(10, 10, 9)).unwrap();
    e.save(&id);
    let now = e.read("보고서 1.md");
    assert!(now.ends_with(&format!("끝\n\n{line}\n\n![그림2](보고서%201.assets/그림2.png)\n")), "{now}");
    // 다시 열어도 그림 셋이 그대로 보이고, 저장해도 바이트가 그대로다.
    e.m.close(&id).unwrap();
    let id = e.open(&path);
    assert_eq!(e.drawn(&id), 3);
    e.save(&id);
    assert_eq!(e.read("보고서 1.md"), now);
}

#[test]
fn undo_redo_and_delete() {
    let e = env();
    e.put("a.png", &png(30, 30, 4));
    let src = "앞\n\n![](a.png)\n\n뒤\n";
    let path = e.put("글.md", src.as_bytes());
    let id = e.open(&path);
    let given = PicRef { section: 0, para: 1, cell: vec![], control: 0 };
    e.edit(&id, vec![EditCmd::DeletePicture { target: given }]).unwrap();
    assert_eq!(e.drawn(&id), 0);
    e.save(&id);
    assert_eq!(e.read("글.md"), "앞\n\n뒤\n");
    assert!(e.dir.path().join("a.png").exists(), "그림 파일은 지우지 않는다");
    // 비운 자리에 글을 치면 글 문단이 된다.
    e.edit(&id, vec![text(pos(1, 0), "가운데")]).unwrap();
    e.save(&id);
    assert_eq!(e.read("글.md"), "앞\n\n가운데\n\n뒤\n");
    e.m.undo(&id).unwrap();
    e.m.undo(&id).unwrap();
    assert_eq!(e.drawn(&id), 1);
    e.save(&id);
    assert_eq!(e.read("글.md"), src);
    // 넣기 하나는 되돌리기 한 번이다.
    e.insert(&id, pos(0, 1), png(10, 10, 5)).unwrap();
    assert_eq!(e.drawn(&id), 2);
    e.m.undo(&id).unwrap();
    e.save(&id);
    assert_eq!((e.drawn(&id), e.read("글.md")), (1, src.to_string()));
    e.m.redo(&id).unwrap();
    e.save(&id);
    assert_eq!((e.drawn(&id), e.read("글.md")), (2, "앞\n\n![그림1](글.assets/그림1.png)\n\n![](a.png)\n\n뒤\n".to_string()));
}

#[test]
fn enter_and_delete_around_a_picture() {
    let e = env();
    e.put("a.png", &png(30, 30, 4));
    let path = e.put("글.md", "앞\n\n![](a.png)\n\n뒤\n".as_bytes());
    let id = e.open(&path);
    // 그림에서 Enter는 아래에 빈 본문을 연다.
    e.edit(&id, vec![EditCmd::SplitParagraph { at: pos(1, 0) }]).unwrap();
    e.edit(&id, vec![text(pos(2, 0), "아래")]).unwrap();
    e.save(&id);
    assert_eq!(e.read("글.md"), "앞\n\n![](a.png)\n\n아래\n\n뒤\n");
    // 아래의 빈 문단은 백스페이스로 지워지고, 글이 있으면 그림과 합치지 않는다.
    assert_eq!(e.edit(&id, vec![EditCmd::JoinWithPrevious { at: pos(2, 0) }]), Err(ErrorCode::PartLocked));
    e.edit(&id, vec![EditCmd::DeleteRange { from: pos(2, 0), to: pos(2, 2) }]).unwrap();
    e.edit(&id, vec![EditCmd::JoinWithPrevious { at: pos(2, 0) }]).unwrap();
    assert_eq!(e.drawn(&id), 1);
    // 그림을 품은 범위를 지우면 그림도 지워진다.
    e.edit(&id, vec![EditCmd::DeleteRange { from: pos(0, 1), to: pos(2, 0) }]).unwrap();
    e.save(&id);
    assert_eq!((e.drawn(&id), e.read("글.md")), (0, "앞뒤\n".to_string()));
}

#[test]
fn names_never_cover_other_files() {
    let e = env();
    let (mine, other) = (png(12, 12, 6), png(13, 13, 7));
    e.put("글.assets/그림1.png", &other);
    let path = e.put("글.md", "가\n".as_bytes());
    let id = e.open(&path);
    e.insert(&id, pos(0, 1), mine.clone()).unwrap();
    e.save(&id);
    assert!(e.read("글.md").contains("(글.assets/그림2.png)"));
    assert_eq!(std::fs::read(e.dir.path().join("글.assets/그림1.png")).unwrap(), other);
    // 그사이 누가 그 파일을 바꿨다: 덮어쓰지 않고 새 이름으로 둔다.
    e.put("글.assets/그림2.png", &other);
    e.edit(&id, vec![text(pos(0, 1), "나")]).unwrap();
    e.save(&id);
    assert!(e.read("글.md").contains("(글.assets/그림3.png)"));
    assert_eq!(std::fs::read(e.dir.path().join("글.assets/그림2.png")).unwrap(), other);
    // 사본에는 사본 옆에 그림을 둔다.
    let copy = e.dir.path().join("다른 곳/사본.md");
    std::fs::create_dir_all(copy.parent().unwrap()).unwrap();
    e.m.save_copy(&id, &copy).unwrap();
    assert!(e.read("다른 곳/사본.md").contains("![그림1](사본.assets/그림1.png)"));
    assert_eq!(std::fs::read(e.dir.path().join("다른 곳/사본.assets/그림1.png")).unwrap(), mine);
}

#[test]
fn a_blocked_folder_keeps_the_document() {
    let e = env();
    let path = e.put("글.md", "가\n".as_bytes());
    // 폴더를 만들 자리에 파일이 있다.
    e.put("글.assets", b"x");
    let id = e.open(&path);
    e.insert(&id, pos(0, 1), png(9, 9, 1)).unwrap();
    assert!(!matches!(e.m.save_now(&id), Ok(SaveState::Saved)));
    assert_eq!(e.read("글.md"), "가\n");
}

/// 저장이 막히면 이번에 만든 그림 폴더도 남지 않는다. 전부터 있던 것은 그대로다.
#[test]
fn a_failed_save_leaves_nothing_behind() {
    let e = env();
    let path = e.put("글.md", "가\n".as_bytes());
    let id = e.open(&path);
    e.insert(&id, pos(0, 1), png(9, 9, 1)).unwrap();
    // 그사이 파일이 바깥에서 바뀌었다: 문서를 쓰지 않는다.
    e.put("글.md", "바뀜\n".as_bytes());
    assert!(!matches!(e.m.save_now(&id), Ok(SaveState::Saved)));
    assert!(!e.dir.path().join("글.assets").exists());
    // 폴더와 다른 그림이 이미 있으면 그것은 둔다.
    let mine = png(5, 5, 5);
    e.put("글.assets/그림1.png", &mine);
    let to = e.dir.path().join("딴 곳/글.md");
    e.put("딴 곳/글.assets/그림1.png", &mine);
    e.m.force_verify_failure_for_test(&id).unwrap();
    assert!(e.m.save_copy(&id, &to).is_err());
    let names = |d: &str| std::fs::read_dir(e.dir.path().join(d)).unwrap().map(|f| f.unwrap().file_name().into_string().unwrap()).collect::<Vec<_>>();
    assert_eq!((names("글.assets"), names("딴 곳/글.assets"), to.exists()), (vec!["그림1.png".to_string()], vec!["그림1.png".to_string()], false));
}

/// 다른 폴더에 사본을 만들거나 다른 곳에 저장하면 받은 그림도 같은 상대 경로로 함께 간다. 글은 바뀌지 않는다.
#[test]
fn given_pictures_go_along_to_another_folder() {
    let e = env();
    let (a, b, c) = (png(40, 30, 1), png(20, 20, 2), png(15, 15, 3));
    e.put("원본/보고.assets/그림 1.png", &a);
    e.put("원본/b.png", &b);
    e.put("원본/안 쓰는 것.png", &c);
    let src = "![가](보고.assets/그림%201.png)\n\n글에 섞인 ![](./b.png) 그림\n\n![](https://a.kr/c.png)\n\n![없음](없음.png)\n\n끝\n";
    let id = e.open(&e.put("원본/보고.md", src.as_bytes()));
    let at = |name: &str| e.dir.path().join(name);
    std::fs::create_dir_all(at("사본")).unwrap();
    let made = e.m.save_copy(&id, &at("사본/보고 (사본).md")).unwrap();
    assert_eq!((made.pictures_left, e.read("사본/보고 (사본).md").as_str()), (0, src), "고친 것이 없는 사본은 바이트까지 같다");
    let files = |d: &str| {
        let mut all = Vec::new();
        let mut left = vec![at(d)];
        while let Some(dir) = left.pop() {
            for f in std::fs::read_dir(dir).unwrap().map(|f| f.unwrap().path()) {
                if f.is_dir() { left.push(f) } else { all.push(f.strip_prefix(at(d)).unwrap().to_str().unwrap().to_owned()) }
            }
        }
        all.sort();
        all
    };
    assert_eq!(files("사본"), ["b.png", "보고 (사본).md", "보고.assets/그림 1.png"]);
    assert_eq!((std::fs::read(at("사본/b.png")).unwrap(), std::fs::read(at("사본/보고.assets/그림 1.png")).unwrap()), (b.clone(), a.clone()));
    let copy = e.open(&at("사본/보고 (사본).md"));
    assert_eq!(e.drawn(&copy), 1);
    e.m.close(&copy).unwrap();
    // 한 번 더 해도 같은 파일을 그대로 쓴다.
    assert_eq!(e.m.save_copy(&id, &at("사본/또.md")).unwrap().pictures_left, 0);

    // 다른 곳에 저장: 새 그림과 받은 그림이 함께 간다. 원본 폴더는 그대로다.
    e.insert(&id, pos(4, 1), c.clone()).unwrap();
    std::fs::create_dir_all(at("새 곳")).unwrap();
    let saved = e.m.save_as_told(&id, &at("새 곳/새 이름.md")).unwrap();
    assert_eq!((saved.pictures_left, saved.summary.name.as_str()), (0, "새 이름.md"));
    assert_eq!(files("새 곳"), ["b.png", "보고.assets/그림 1.png", "새 이름.assets/그림1.png", "새 이름.md"]);
    assert_eq!(files("원본"), ["b.png", "보고.assets/그림 1.png", "보고.md", "안 쓰는 것.png"]);
    e.m.close(&id).unwrap();
    let id = e.open(&at("새 곳/새 이름.md"));
    assert_eq!(e.drawn(&id), 2);
}

/// 저장하기 전에 지운 그림은 따라가지 않고, 되돌려 다시 쓰이면 다음 저장에서 따라간다.
#[test]
fn only_pictures_in_use_go_along() {
    let e = env();
    e.put("원본/b.png", &png(20, 20, 2));
    let id = e.open(&e.put("원본/글.md", "가\n\n![](b.png)\n\n나\n".as_bytes()));
    e.edit(&id, vec![EditCmd::DeletePicture { target: PicRef { section: 0, para: 1, cell: vec![], control: 0 } }]).unwrap();
    let to = e.dir.path().join("새 곳");
    std::fs::create_dir_all(&to).unwrap();
    e.m.save_as(&id, &to.join("글.md")).unwrap();
    assert!(!to.join("b.png").exists());
    e.m.undo(&id).unwrap();
    e.save(&id);
    assert!(e.read("새 곳/글.md").contains("![](b.png)") && to.join("b.png").exists());
}

/// 새 폴더에 둘 수 없는 그림은 두지 않고 센다: 문서 폴더 밖의 것, 다른 내용의 같은 이름, 링크로 밖을 가리키는 폴더.
#[test]
fn pictures_that_cannot_go_are_counted() {
    let e = env();
    let (a, b) = (png(40, 30, 1), png(20, 20, 2));
    for name in ["밖.png", "원본/같은 이름.png", "원본/링크/c.png", "원본/d.png", "원본/e/f.png"] {
        e.put(name, &a);
    }
    let at = |name: &str| e.dir.path().join(name);
    let mut text = "![](../밖.png)\n\n![](같은%20이름.png)\n\n![](링크/c.png)\n\n![](d.png)\n\n![](e/f.png)\n".to_owned();
    e.put("깊은/새 곳/같은 이름.png", &b);
    // `e`라는 이름의 파일이 있어 폴더를 만들 수 없다.
    e.put("깊은/새 곳/e", b"x");
    e.put("바깥/놓지 말 것", b"x");
    let mut want = 3;
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(at("바깥"), at("깊은/새 곳/링크")).unwrap();
        std::os::unix::fs::symlink(at("밖.png"), at("원본/밖으로.png")).unwrap();
        text.push_str("\n![](밖으로.png)\n");
        want += 2;
    }
    let id = e.open(&e.put("원본/글.md", text.as_bytes()));
    let made = e.m.save_copy(&id, &at("깊은/새 곳/글.md")).unwrap();
    assert_eq!(made.pictures_left, want);
    assert_eq!(serde_json::to_value(&made).unwrap()["picturesLeft"], want);
    assert_eq!(std::fs::read(at("깊은/새 곳/같은 이름.png")).unwrap(), b);
    assert_eq!(std::fs::read(at("깊은/새 곳/d.png")).unwrap(), a);
    assert_eq!(std::fs::read_dir(at("바깥")).unwrap().count(), 1);
    assert!(!at("깊은/밖.png").exists());
    // `../`라도 새 자리에서 같은 그림이 보이면 잃는 것이 아니다.
    std::fs::create_dir_all(at("옆")).unwrap();
    let made = e.m.save_copy(&id, &at("옆/글.md")).unwrap();
    assert_eq!(made.pictures_left, u32::from(cfg!(unix)));
}

#[test]
fn a_document_without_a_name_has_no_side() {
    let e = env();
    let s = e.m.new_doc(DocFormat::Markdown).unwrap();
    let s = e.m.wait_settled(&s.doc_id, LONG).unwrap();
    assert_eq!(e.insert(&s.doc_id, pos(0, 0), png(9, 9, 1)), Err(ErrorCode::MdPictureUnsaved));
}

/// 화면 글에서 표의 칸이 시작하는 표시.
const CELL: char = '\u{1f}';

struct Rng(u64);

impl Rng {
    fn below(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % n.max(1) as u64) as usize
    }
}

/// 섞어 고쳐도 저장이 되고, 저장한 파일의 그림과 글이 화면과 같다. `MD_PICS_ROUNDS`를 주면 그만큼 돈다.
#[test]
fn random_edits_save_what_is_shown() {
    let docs = ["", "글\n", "앞\n\n![](a.png)\n\n뒤\n", "# 제목\n\n- 하나\n- ![](a.png)\n- 둘\n\n![](a.png)\n\n![](b.png)", "1. 가\n\n   ![](b.png)\n\n2. 나\n\n| 가 | 나 |\n|---|---|\n| 1 | 2 |\n\n![](없음.png)\n"];
    let rounds: u64 = std::env::var("MD_PICS_ROUNDS").ok().and_then(|v| v.parse().ok()).unwrap_or(2);
    let (mut done, mut refused) = (0, 0);
    for (n, src) in docs.iter().enumerate() {
        for seed in 1..=rounds {
            let e = env();
            e.put("a.png", &png(20, 20, 1));
            e.put("b.png", &png(21, 21, 2));
            let path = e.put("글.md", src.as_bytes());
            let id = e.open(&path);
            let mut rng = Rng(0x9E37_79B9_7F4A_7C15 ^ (n as u64 * 977 + seed));
            let mut log: Vec<String> = Vec::new();
            // (문단마다의 글, 그림이 든 문단)
            let shown = |id: &str| -> (Vec<String>, Vec<PicRef>) {
                let out = Arc::new(Mutex::new((Vec::new(), Vec::new())));
                let o = out.clone();
                let read = move |e: &mut DocEngine| {
                    let texts: Vec<String> = e.para_texts().into_iter().map(|r| r.2).collect();
                    let pics = (0..texts.len() as u32).filter_map(|p| e.picture_ref_for_test(p)).collect();
                    *o.lock().unwrap() = (texts, pics);
                };
                e.m.engine_for_test(id, read).unwrap();
                let v = out.lock().unwrap().clone();
                v
            };
            for _ in 0..24 {
                let (texts, pics) = shown(&id);
                let p = rng.below(texts.len());
                // 표가 든 문단의 글 자리는 처음뿐이다.
                let size = |p: usize| if texts[p].contains(CELL) { 0 } else { texts[p].chars().count() };
                let len = size(p);
                let o = [0, len, rng.below(len + 1)][rng.below(3)] as u32;
                let p = p as u32;
                let r = match rng.below(9) {
                    0 | 1 => {
                        log.push(format!("그림 {p}:{o}"));
                        let bytes = png(10 + rng.below(3) as u32, 10, 7);
                        e.insert(&id, pos(p, o), bytes).map(drop)
                    }
                    2 if !pics.is_empty() => {
                        let target = pics[rng.below(pics.len())].clone();
                        log.push(format!("그림 지우기 {}", target.para));
                        e.edit(&id, vec![EditCmd::DeletePicture { target }]).map(drop)
                    }
                    3 => {
                        log.push("되돌리기".into());
                        e.m.undo(&id).map(drop)
                    }
                    4 => {
                        log.push("다시 하기".into());
                        e.m.redo(&id).map(drop)
                    }
                    k => {
                        let q = (p as usize + rng.below(3)).min(texts.len() - 1);
                        let last = size(q) as u32;
                        let cmd = match k {
                            5 => text(pos(p, o), ["가", "나 다", "- 라", "![x](y)"][rng.below(4)]),
                            6 => EditCmd::SplitParagraph { at: pos(p, o) },
                            7 if p > 0 => EditCmd::JoinWithPrevious { at: pos(p, 0) },
                            _ => EditCmd::DeleteRange { from: pos(p, if q as u32 == p { o.min(last) } else { o }), to: pos(q as u32, last) },
                        };
                        log.push(format!("{cmd:?}"));
                        e.edit(&id, vec![cmd]).map(drop)
                    }
                };
                match r {
                    Ok(()) => done += 1,
                    Err(ErrorCode::PartLocked | ErrorCode::MdBlockKind | ErrorCode::MdEditUnsupported) => refused += 1,
                    Err(c) => panic!("문서 {n} 씨앗 {seed}: {c:?}\n{}", log.join("\n")),
                }
                e.save(&id);
                let copy = e.put("다시.md", e.read("글.md").as_bytes());
                let again = e.open(&copy);
                let (now, back) = (shown(&id), shown(&again));
                e.m.close(&again).unwrap();
                let told = || format!("문서 {n} 씨앗 {seed}\n{}\n---\n{}\n---\n{now:?}\n{back:?}", log.join("\n"), e.read("글.md"));
                assert_eq!(back.1.len(), now.1.len(), "{}", told());
                let words = |t: &[String]| t.iter().map(|t| t.trim()).filter(|t| !t.is_empty()).map(str::to_owned).collect::<Vec<_>>();
                assert_eq!(words(&back.0), words(&now.0), "{}", told());
            }
        }
    }
    assert!(done > refused * 2, "{done} {refused}");
}

/// 고칠 수 없는 자리(인용 안)의 그림은 받은 그림이다. 딴 곳을 고쳐 저장해도 새 그림으로 보고 파일을 만들지 않는다.
#[test]
fn a_locked_picture_is_not_a_new_one() {
    let e = env();
    e.put("b.png", &png(20, 20, 2));
    let id = e.open(&e.put("글.md", "> ![](b.png)\n\n끝\n".as_bytes()));
    assert_eq!(e.drawn(&id), 1);
    e.edit(&id, vec![text(pos(1, 1), "!")]).unwrap();
    e.save(&id);
    assert_eq!(e.read("글.md"), "> ![](b.png)\n\n끝!\n");
    assert!(!e.dir.path().join("글.assets").exists(), "새 그림이 없다");
}
