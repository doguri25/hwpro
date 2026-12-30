//! odt·마크다운 시험이 함께 쓰는 것: 문서를 열고, 화면의 문서와 저장본을 새로 연 문서를 통째로 견준다.
#![allow(dead_code)]

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use bitgeul_core::clock::ManualClock;
use bitgeul_core::config::{CoreConfig, SaveTiming};
use bitgeul_core::engine::DocEngine;
use bitgeul_core::protocol::{CellStep, DocStatus, EditCmd, SaveState, TextPos};
use bitgeul_core::session::DocManager;
use bitgeul_core::testkit::svgs;
use tempfile::TempDir;

/// 문서 하나와 그 파일.
pub struct Bench {
    pub m: DocManager,
    pub id: String,
    pub path: PathBuf,
    pub orig: Vec<u8>,
    _dirs: [TempDir; 2],
}

pub fn open(m: &DocManager, path: &Path) -> String {
    let s = m.open_path(path);
    let s = m.wait_settled(&s.doc_id, Duration::from_secs(60)).unwrap();
    assert!(matches!(s.status, DocStatus::Ready { .. }), "{s:?}");
    s.doc_id
}

impl Bench {
    pub fn new(name: &str, bytes: &[u8]) -> Bench {
        let (dir, data) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let mut cfg = CoreConfig::new(data.path().to_path_buf());
        cfg.clock = Arc::new(ManualClock::new(1_000_000));
        cfg.save = SaveTiming { quiet_ms: 50, max_interval_ms: 200 };
        cfg.temp_roots = Vec::new();
        let m = DocManager::with_config(Arc::new(cfg));
        let path = dir.path().join(name);
        std::fs::write(&path, bytes).unwrap();
        let id = open(&m, &path);
        Bench { m, id, path, orig: bytes.to_vec(), _dirs: [dir, data] }
    }

    #[track_caller]
    pub fn run(&self, cmd: EditCmd) {
        self.m.edit(&self.id, vec![cmd.clone()]).unwrap_or_else(|e| panic!("{e:?}: {cmd:?}"));
    }

    fn of<T: Send + 'static>(&self, id: &str, f: impl FnOnce(&mut DocEngine) -> T + Send + 'static) -> T {
        let out = Arc::new(Mutex::new(None));
        let o = out.clone();
        self.m.engine_for_test(id, move |e| *o.lock().unwrap() = Some(f(e))).unwrap();
        let v = out.lock().unwrap().take();
        v.unwrap()
    }

    pub fn now<T: Send + 'static>(&self, f: impl FnOnce(&mut DocEngine) -> T + Send + 'static) -> T {
        self.of(&self.id, f)
    }

    /// 저장하고 그 파일을 새로 열어 본다.
    #[track_caller]
    pub fn again<T: Send + 'static>(&self, f: impl FnOnce(&mut DocEngine) -> T + Send + 'static) -> T {
        assert_eq!(self.m.save_now(&self.id).unwrap(), SaveState::Saved);
        let copy = self.path.with_file_name(format!("다시-{}", self.path.file_name().unwrap().to_str().unwrap()));
        std::fs::copy(&self.path, &copy).unwrap();
        let id = open(&self.m, &copy);
        let v = self.of(&id, f);
        self.m.close(&id).unwrap();
        v
    }

    /// 모두 되돌려 저장하면 받은 바이트다.
    #[track_caller]
    pub fn back(&self) {
        while self.m.undo(&self.id).unwrap().is_some() {}
        assert_eq!(self.m.save_now(&self.id).unwrap(), SaveState::Saved);
        assert!(std::fs::read(&self.path).unwrap() == self.orig, "되돌린 바이트가 받은 것과 다르다");
    }
}

pub fn at(para: usize, offset: usize) -> TextPos {
    TextPos { section: 0, para: para as u32, offset: offset as u32, cell: vec![] }
}

/// 표 문단 `para`의 칸 `cell`, 그 칸의 `inner`번 문단.
pub fn cell(para: usize, cell: usize, inner: usize, offset: usize) -> TextPos {
    TextPos { cell: vec![CellStep { control: 0, cell: cell as u32, para: inner as u32 }], ..at(para, offset) }
}

/// 본문 문단마다 글자 수.
pub fn lens(e: &mut DocEngine) -> Vec<usize> {
    e.core_for_test().document().sections[0].paragraphs.iter().map(|p| p.text.chars().count()).collect()
}

/// 쪽마다 줄의 (세로 자리, 글).
pub fn rows(e: &mut DocEngine) -> Vec<Vec<(f64, String)>> {
    let page = |svg: &String| {
        let mut out: Vec<(f64, String)> = Vec::new();
        for part in svg.split("<text ").skip(1) {
            let y = part.split(" y=\"").nth(1).and_then(|r| r.split('"').next()).and_then(|y| y.parse().ok()).unwrap_or(f64::NAN);
            let text = part.split('>').nth(1).and_then(|r| r.split('<').next()).unwrap_or("").to_owned();
            match out.last_mut() {
                Some((at, line)) if *at == y => line.push_str(&text),
                _ => out.push((y, text)),
            }
        }
        out
    };
    svgs(e).iter().map(page).collect()
}

/// 두 화면의 쪽과 줄이 다르면 그 까닭. 자리는 한글 단위 몇 개까지 같은 것으로 본다.
pub fn moved(now: &[Vec<(f64, String)>], then: &[Vec<(f64, String)>]) -> Option<String> {
    if now.len() != then.len() {
        return Some(format!("쪽 수: 화면 {} 저장본 {}", now.len(), then.len()));
    }
    let same = |a: &(f64, String), b: &(f64, String)| a.1 == b.1 && (a.0 - b.0).abs() < 0.1;
    let page = now.iter().zip(then).position(|(a, b)| a.len() != b.len() || !a.iter().zip(b).all(|(a, b)| same(a, b)))?;
    let off = now[page].iter().zip(&then[page]).find(|(a, b)| !same(a, b));
    Some(format!("{page}쪽 줄: 화면 {}줄 저장본 {}줄, 처음 다른 줄 {off:?}", now[page].len(), then[page].len()))
}

pub struct Rng(pub u64);

impl Rng {
    pub fn below(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % n.max(1) as u64) as usize
    }
}
