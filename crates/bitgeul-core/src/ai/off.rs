//! 문서마다 AI 끄기(`<data_dir>/ai_off.json`). 문서 번호만 적는다: 경로도 글도 없고, 문서 파일에는 아무 표시도 하지 않는다.
//!
//! 번호는 녹음을 잇는 번호와 같다(`DocManager::rec_key`): 받은 문서는 빛글이 저장해도 그대로이고, 새 문서는 저장할 때마다 옮겨 적는다
//! (`session::save::relink_new_doc`). 다른 프로그램이 고친 파일은 다른 문서로 보이므로 끔이 풀린다.
//!
//! 끈 문서는 저장할 때마다 방금 쓴 파일의 번호도 적고([`carry`]), 끌 때는 지금 디스크에 있는 파일의 번호도 적는다. 보관함은 번호마다 마지막
//! 저장본 하나만 알아서, 다른 곳에 저장해 남은 앞 파일이나 베껴 둔 파일은 나중에 처음 보는 문서로 열리기 때문이다. 켤 때는 문서와 지금
//! 파일만 뺀다: 따로 남은 옛 파일은 꺼진 채다. 적은 것을 스스로 버리지 않는다. [`MOST`]에 닿으면 더 적지 않고 모두 끈 것으로 친다.
//!
//! 모르면 막는다. 파일이 없으면 끈 문서가 없는 것이지만, 있는데 읽지 못하면 모든 문서를 끈 것으로 본다. 글이 깨진 것이면 그 문서들을
//! 하나씩 다시 켤 수 있다([`Stored::all`]). 읽기 자체가 안 되면 덮어쓰지 않으려고 켜고 끄는 것도 거절한다.
//! 모두 제거: `wipe::DATA_ENTRIES`의 `ai_off.json`.

use std::collections::BTreeSet;
use std::path::Path;
use std::sync::{Mutex, MutexGuard};

use serde::{Deserialize, Serialize};

use crate::archive::ArchiveId;
use crate::fsio;
use crate::protocol::ErrorCode;

/// 파일 이름(데이터 폴더 바로 아래).
pub const FILE_NAME: &str = "ai_off.json";
const VERSION: u32 = 1;
/// 끈 번호를 이만큼까지 적는다(하나에 35바이트). 끈 문서를 이만큼 저장해야 닿는다.
const MOST: usize = 50_000;

#[derive(Serialize, Deserialize, Default)]
struct Stored {
    version: u32,
    /// 앞의 기록을 읽지 못했거나 더 적을 자리가 없다: `on`에 없는 문서는 모두 끈 것이다.
    #[serde(default)]
    all: bool,
    #[serde(default)]
    off: BTreeSet<ArchiveId>,
    /// `all`일 때 사용자가 다시 켠 문서.
    #[serde(default)]
    on: BTreeSet<ArchiveId>,
}

impl Stored {
    fn is_off(&self, doc: &str) -> bool {
        self.off.contains(doc) || (self.all && !self.on.contains(doc))
    }

    fn set(&mut self, doc: &str, off: bool) {
        self.off.remove(doc);
        self.on.remove(doc);
        if off && self.off.len() < MOST {
            self.off.insert(doc.to_owned());
        } else if off {
            // `on`에서는 뺐으므로 이 문서도 꺼져 있다.
            self.all = true;
        } else if self.all {
            self.on.insert(doc.to_owned());
        }
    }
}

/// 켜고 끄기와 번호 옮기기를 한 줄로 세운다. 번호가 바뀌는 사이에 껐다고 해도 새 번호에 적힌다.
/// 쥔 채로 문서의 저장 잠금과 녹음 메타 잠금을 잡는다. 그것들을 쥐고 여기로 오지 않는다.
fn guard() -> MutexGuard<'static, ()> {
    static LOCK: Mutex<()> = Mutex::new(());
    LOCK.lock().unwrap_or_else(|e| e.into_inner())
}

/// 껐는데 새 번호를 적지 못한 문서. 앱을 끌 때까지 여기서 막고, 다음에 저장할 때 다시 적는다.
fn unwritten() -> MutexGuard<'static, BTreeSet<ArchiveId>> {
    static LEFT: Mutex<BTreeSet<ArchiveId>> = Mutex::new(BTreeSet::new());
    LEFT.lock().unwrap_or_else(|e| e.into_inner())
}

/// 없으면 빈 기록, 글이 깨졌거나 모르는 판이면 모두 끈 기록. 읽지 못하면 오류.
fn load(data_dir: &Path) -> Result<Stored, ErrorCode> {
    match fsio::read_plain(&data_dir.join(FILE_NAME)) {
        Ok(bytes) => Ok(serde_json::from_slice::<Stored>(&bytes)
            .ok()
            .filter(|s| s.version == VERSION)
            .unwrap_or_else(|| Stored { all: true, ..Stored::default() })),
        Err(ErrorCode::NotFound) => Ok(Stored::default()),
        Err(code) => Err(code),
    }
}

fn store(data_dir: &Path, s: &mut Stored) -> Result<(), ErrorCode> {
    s.version = VERSION;
    let bytes = serde_json::to_vec(s).map_err(|_| ErrorCode::WriteFailed)?;
    fsio::ensure_private_dir(data_dir)?;
    fsio::write_atomic(&data_dir.join(FILE_NAME), &bytes)
}

/// 이 문서에서 AI를 껐는가. 번호를 모르면(`None`) 끈 문서가 하나라도 있을 때 막는다.
pub fn is_off(data_dir: &Path, doc: Option<&str>) -> bool {
    match (load(data_dir), doc) {
        (Err(_), _) => true,
        (Ok(s), Some(doc)) => s.is_off(doc) || unwritten().contains(doc),
        (Ok(s), None) => s.all || !s.off.is_empty(),
    }
}

/// 켜고 끈다. 번호들(문서와 지금 디스크에 있는 파일)은 잠금 안에서 묻는다. 모르면 `NotReady`, 적지 못하면 `WriteFailed`이고 앞의 것이
/// 그대로다.
pub fn set(data_dir: &Path, off: bool, docs: impl FnOnce() -> Option<Vec<ArchiveId>>) -> Result<(), ErrorCode> {
    let _g = guard();
    let docs = docs().ok_or(ErrorCode::NotReady)?;
    write_all(data_dir, off, &docs)?;
    let mut left = unwritten();
    docs.iter().for_each(|d| {
        left.remove(d);
    });
    Ok(())
}

/// 잠금([`guard`])을 쥐고 부른다.
fn write_all(data_dir: &Path, off: bool, docs: &[ArchiveId]) -> Result<(), ErrorCode> {
    let mut s = load(data_dir).map_err(|_| ErrorCode::WriteFailed)?;
    docs.iter().for_each(|d| s.set(d, off));
    store(data_dir, &mut s)
}

/// 문서 `old`의 글이 다른 번호로도 놓인다(저장한 파일, 사본, 바깥에서 바뀐 것을 그 자리에서 다시 읽음). `old`가 꺼져 있으면 `new`도 모두
/// 끈다. 이어서 `then`을 부른다: 같은 잠금 안이라, 그사이 끄면 `then`이 적은 뒤의 파일이 꺼진다.
pub(crate) fn carry<T>(data_dir: &Path, old: Option<&str>, new: impl FnOnce() -> Vec<ArchiveId>, then: impl FnOnce() -> T) -> T {
    let _g = guard();
    if is_off(data_dir, old) {
        let new = new();
        if let Err(code) = write_all(data_dir, true, &new) {
            eprintln!("빛글: AI 끔 기록을 더 적지 못함: {code:?}");
            unwritten().extend(new);
        }
    }
    then()
}

/// 문서 번호가 `old`에서 `new`로 바뀐다. `moving`(녹음과 문서가 새 번호를 적는 일)을 부르는 동안에는 둘 다 적혀 있어 빈틈이 없다.
/// 끈 문서의 `old`는 지우지 않는다: 그 번호의 파일이 남아 있을 수 있다. 적지 못해도 저장은 그대로 끝나고, 끈 문서는 앱을 끌 때까지 꺼져 있다.
pub(crate) fn relink(data_dir: &Path, old: &str, new: &str, moving: impl FnOnce()) {
    let _g = guard();
    let mut kept = load(data_dir).ok();
    let known = match &kept {
        _ if unwritten().contains(old) => Some(true),
        Some(s) if s.off.contains(old) => Some(true),
        Some(s) if s.on.contains(old) => Some(false),
        // 적힌 것이 없는 문서가 거의 전부다: 파일을 쓰지 않는다.
        Some(_) => None,
        // 읽지 못하는 동안에는 모두 막혀 있다. 다시 읽히게 된 뒤에도 막는다.
        None => Some(true),
    };
    let Some(off) = known else { return moving() };
    let mut write = |edit: &dyn Fn(&mut Stored)| {
        let done = kept.as_mut().ok_or(ErrorCode::ReadFailed).and_then(|s| {
            edit(s);
            store(data_dir, s)
        });
        if let Err(code) = done {
            eprintln!("빛글: AI 끔 기록을 옮겨 적지 못함: {code:?}");
        }
        done.is_ok()
    };
    let missed = unwritten().contains(old);
    let written = write(&|s| {
        s.set(new, off);
        if missed {
            s.set(old, true);
        }
    });
    if off && !written {
        unwritten().insert(new.to_owned());
    }
    moving();
    if written && !off {
        write(&|s| {
            s.on.remove(old);
        });
    }
    if written {
        unwritten().remove(old);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Dir(std::path::PathBuf);
    impl Dir {
        fn new(tag: &str) -> Dir {
            let dir = std::env::temp_dir().join(format!("bitgeul-aioff-{}-{tag}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            Dir(dir)
        }
        fn write(&self, text: &str) {
            std::fs::write(self.0.join(FILE_NAME), text).unwrap();
        }
        fn read(&self) -> String {
            std::fs::read_to_string(self.0.join(FILE_NAME)).unwrap_or_default()
        }
    }
    impl Drop for Dir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn put(dir: &Path, doc: &str, off: bool) -> Result<(), ErrorCode> {
        set(dir, off, || Some(vec![doc.to_owned()]))
    }

    #[test]
    fn turns_off_one_document_at_a_time() {
        let d = Dir::new("one");
        let dir = &d.0;
        assert!(!is_off(dir, Some("a")) && !is_off(dir, None));
        put(dir, "a", true).unwrap();
        assert_eq!((is_off(dir, Some("a")), is_off(dir, Some("b")), is_off(dir, None)), (true, false, true));
        put(dir, "a", true).unwrap();
        put(dir, "a", false).unwrap();
        assert_eq!((is_off(dir, Some("a")), is_off(dir, None)), (false, false));
        assert_eq!(set(dir, true, || None), Err(ErrorCode::NotReady));
        // 같은 글이 다른 번호를 얻으면 끔도 따라간다. 켜진 문서면 번호도 묻지 않는다.
        let mut done = 0;
        carry(dir, Some("a"), || unreachable!(), || done += 1);
        put(dir, "a", true).unwrap();
        carry(dir, Some("a"), || vec!["c".into()], || done += 1);
        assert_eq!(done, 2);
        assert_eq!(["a", "b", "c"].map(|k| is_off(dir, Some(k))), [true, false, true]);
    }

    /// 읽지 못하는 기록은 막는 쪽이다. 깨진 글이면 하나씩 다시 켤 수 있고, 끈 것은 그대로 끈 것이다.
    #[test]
    fn a_record_that_cannot_be_read_blocks() {
        for broken in ["", "{", "[]", "{\"version\":2,\"off\":[]}", "\u{0}\u{0}"] {
            let d = Dir::new("broken");
            let dir = &d.0;
            d.write(broken);
            assert!(is_off(dir, Some("a")) && is_off(dir, None), "{broken:?}");
            put(dir, "a", false).unwrap();
            assert_eq!((is_off(dir, Some("a")), is_off(dir, Some("b"))), (false, true), "{broken:?}");
            put(dir, "a", true).unwrap();
            assert!(is_off(dir, Some("a")), "{broken:?}");
        }
        // 그 자리에 폴더가 있으면 읽을 수도 쓸 수도 없다.
        let d = Dir::new("folder");
        std::fs::create_dir(d.0.join(FILE_NAME)).unwrap();
        assert!(is_off(&d.0, Some("a")));
        assert_eq!(put(&d.0, "a", false), Err(ErrorCode::WriteFailed));
    }

    /// 더 적을 자리가 없으면 잊지 않고 모두 막는다. 쓸 문서는 하나씩 켠다.
    #[test]
    fn a_full_record_blocks_every_document() {
        let d = Dir::new("full");
        let dir = &d.0;
        let many: BTreeSet<ArchiveId> = (0..MOST).map(|i| format!("{i:032x}")).collect();
        store(dir, &mut Stored { off: many, ..Stored::default() }).unwrap();
        assert!(!is_off(dir, Some("a")));
        carry(dir, Some(&format!("{:032x}", 7)), || vec!["b".into()], || {});
        assert_eq!(["b", "a"].map(|k| is_off(dir, Some(k))), [true, true]);
        assert!(is_off(dir, Some(&format!("{:032x}", 7))));
        assert!(d.read().len() < 40 * MOST);
        put(dir, "a", false).unwrap();
        assert_eq!(["b", "a"].map(|k| is_off(dir, Some(k))), [true, false]);
        put(dir, "a", true).unwrap();
        assert!(is_off(dir, Some("a")));
    }

    #[test]
    fn follows_a_changed_number_without_a_gap() {
        let d = Dir::new("relink");
        let dir = &d.0;
        relink(dir, "a", "b", || {});
        assert_eq!(d.read(), "", "적힌 것이 없으면 쓰지 않는다");
        put(dir, "a", true).unwrap();
        put(dir, "z", true).unwrap();
        relink(dir, "a", "b", || assert!(is_off(dir, Some("a")) && is_off(dir, Some("b"))));
        // 옛 번호의 파일이 남아 있을 수 있다: 끈 채로 둔다.
        assert_eq!(["a", "b", "z"].map(|k| is_off(dir, Some(k))), [true, true, true]);
        // 새 번호를 적지 못해도 막혀 있고, 다음에 저장할 때 적는다.
        let file = dir.join(FILE_NAME);
        let kept = std::fs::read(&file).unwrap();
        std::fs::remove_file(&file).unwrap();
        std::fs::create_dir(&file).unwrap();
        relink(dir, "z", "y-unwritten", || {});
        std::fs::remove_dir(&file).unwrap();
        std::fs::write(&file, kept).unwrap();
        assert!(is_off(dir, Some("y-unwritten")));
        relink(dir, "y-unwritten", "x-written", || {});
        assert!(is_off(dir, Some("x-written")) && d.read().contains("x-written"));
        // 모두 끈 기록에서 켠 문서는 번호가 바뀌어도 켜져 있다.
        d.write("깨짐");
        put(dir, "a", false).unwrap();
        relink(dir, "a", "b", || {});
        assert_eq!(["a", "b", "z"].map(|k| is_off(dir, Some(k))), [true, false, true]);
    }
}
