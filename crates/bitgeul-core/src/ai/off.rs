//! 문서마다 AI 끄기(`<data_dir>/ai_off.bin`). 번호만 적는다: 경로도 글도 없고, 문서 파일에는 아무 표시도 하지 않는다.
//!
//! 두 가지를 따로 적는다([`Side`]).
//! - 글은 **파일의 번호**(바이트의 지문)로 가린다. 켜기는 지금 연 파일만 켜므로, 같은 받은 파일에서 나온 다른 벌은 꺼진 채다.
//! - 녹음은 **문서의 번호**(`DocManager::rec_key`)로 가린다. 같은 받은 파일에서 나온 벌들은 녹음 목록도 함께 쓴다.
//!
//! 파일은 열 때 한 번 가린다. 열린 뒤에는 문서가 스스로 끔을 지니고(`SaveInner::ai_off`), 글을 새 파일로 쓸 때마다 그 파일의 번호를
//! 적는다([`AiOff::follow`]). 그래서 끈 문서는 어떻게 저장해도 꺼진 채이고, 켜진 문서는 우연히 끈 파일과 같은 바이트로 저장해도 켜진
//! 채다. 끈 번호는 `/ai 켜기`와 기록 비우기로만 뺀다: 저장하다 말없이 풀리는 길이 없다.
//! 다른 프로그램이 앱을 닫은 사이에 고친 파일은 다른 문서로 보이므로 끔이 풀린다.
//!
//! 모르면 막는다. 파일이 없으면 끈 문서가 없는 것이지만, 있는데 읽지 못하거나 깨졌으면 모든 문서를 끈 것으로 본다. 한쪽에 [`MOST`]개가
//! 차도 그렇다. 이때는 까닭을 따로 말하고([`ErrorCode::AiOffUnread`], [`ErrorCode::AiOffFull`]), 문서마다 켜거나 기록을 비울 수 있다.
//! 모두 제거: `wipe::DATA_ENTRIES`의 `ai_off.bin`.
//!
//! 꼴: 17바이트 줄의 이어짐. 첫 줄은 [`HEAD`], 나머지는 한 일 하나(글자 하나와 번호 16바이트)다. 덧붙이기만 하고, 읽을 때 처음부터 다시
//! 한다. 쓰다 만 끝 줄은 버린다: 적기를 마친 뒤에야 파일을 쓰거나 껐다고 말하므로, 그 줄이 말하는 일은 아직 없던 것이다.

use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::{Mutex, MutexGuard};

use crate::archive::ArchiveId;
use crate::fsio;
use crate::protocol::ErrorCode;

/// 파일 이름(데이터 폴더 바로 아래).
pub const FILE_NAME: &str = "ai_off.bin";
const ROW: usize = 17;
const HEAD: &[u8; ROW] = b"#bitgeul ai off 1";
/// 한쪽에 이만큼까지 적는다. 끈 문서는 자동 저장마다 하나씩 느니, 1분에 다섯 번 저장하면 3,300시간이다.
const MOST: usize = 1_000_000;

/// 무엇의 번호인가.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Side {
    /// 글: 파일 바이트의 번호.
    File,
    /// 녹음: 녹음한 문서의 번호.
    Rec,
}

type Key = u128;
/// 한 일 하나: 이 번호를 끄거나(`true`) 켠다.
type Op = (Side, Key, bool);

fn key(id: &str) -> Option<Key> {
    Key::from_str_radix(id, 16).ok()
}

/// 모두 막은 까닭.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum All {
    Full,
    Unread,
}

#[derive(Default)]
struct Marks {
    off: HashSet<Key>,
    /// 모두 막은 뒤에 사용자가 켠 것.
    on: HashSet<Key>,
}

#[derive(Default)]
struct Book {
    files: Marks,
    recs: Marks,
    all: Option<All>,
    /// 이어 적을 파일이 있는가. 없거나 깨졌으면 새로 쓴다.
    stored: bool,
}

impl Book {
    fn side(&self, side: Side) -> &Marks {
        match side {
            Side::File => &self.files,
            Side::Rec => &self.recs,
        }
    }

    /// 막혔으면 그 까닭. 번호를 모르면(여는 중이다) 끈 것이 하나라도 있을 때 막는다.
    fn stop(&self, side: Side, key: Option<Key>) -> Option<ErrorCode> {
        let marks = self.side(side);
        let known = match key {
            Some(k) => marks.off.contains(&k),
            None => !self.files.off.is_empty() || !self.recs.off.is_empty(),
        };
        let all = self.all.filter(|_| !key.is_some_and(|k| marks.on.contains(&k)));
        match all {
            _ if known => Some(ErrorCode::AiOff),
            Some(All::Full) => Some(ErrorCode::AiOffFull),
            Some(All::Unread) => Some(ErrorCode::AiOffUnread),
            None => None,
        }
    }

    fn put(&mut self, (side, key, off): Op) {
        let all = self.all;
        let marks = match side {
            Side::File => &mut self.files,
            Side::Rec => &mut self.recs,
        };
        if off {
            marks.on.remove(&key);
            if marks.off.len() < MOST {
                marks.off.insert(key);
            } else {
                self.all = all.or(Some(All::Full));
            }
        } else {
            marks.off.remove(&key);
            if all.is_some() && marks.on.len() < MOST {
                marks.on.insert(key);
            }
        }
    }

    /// 깨졌으면 모두 막은 기록.
    fn read(bytes: &[u8]) -> Book {
        let mut book = Book { stored: true, ..Book::default() };
        let mut rows = bytes.as_chunks::<ROW>().0.iter();
        let whole = rows.next().is_some_and(|row| row == HEAD)
            && rows.all(|row| {
                let key = Key::from_be_bytes(row[1..].try_into().unwrap_or_default());
                match row[0] {
                    b'F' => book.put((Side::File, key, true)),
                    b'f' => book.put((Side::File, key, false)),
                    b'R' => book.put((Side::Rec, key, true)),
                    b'r' => book.put((Side::Rec, key, false)),
                    b'!' => book.all = Some(All::Unread),
                    _ => return false,
                }
                true
            });
        if whole { book } else { Book { all: Some(All::Unread), ..Book::default() } }
    }

    fn row((side, key, off): Op) -> [u8; ROW] {
        let mut row = [0; ROW];
        row[0] = match (side, off) {
            (Side::File, true) => b'F',
            (Side::File, false) => b'f',
            (Side::Rec, true) => b'R',
            (Side::Rec, false) => b'r',
        };
        row[1..].copy_from_slice(&key.to_be_bytes());
        row
    }
}

#[derive(Default)]
struct Inner {
    /// 읽은 기록. 아직 읽지 않았거나 읽지 못했으면 없다(다음에 물을 때 다시 읽는다).
    book: Option<Book>,
    /// 일어났지만 아직 파일에 적지 못한 일. 앱을 끌 때까지 지니고 다음에 적을 때 함께 적는다.
    left: Vec<Op>,
}

/// 끈 기록 하나(앱에 하나).
///
/// 잠금: 켜고 끄기와 글을 새 파일로 쓰는 일을 한 줄로 세운다. 쥔 채로 관리자, 문서, 녹음 메타의 잠금을 잡는다. 그것들을 쥐고 여기로
/// 오지 않는다.
pub(crate) struct AiOff {
    dir: PathBuf,
    inner: Mutex<Inner>,
}

impl AiOff {
    pub(crate) fn new(dir: PathBuf) -> AiOff {
        AiOff { dir, inner: Mutex::default() }
    }

    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// 아직 읽지 않았으면 읽는다.
    fn load<'a>(&self, inner: &'a mut Inner) -> Result<&'a mut Book, ErrorCode> {
        if inner.book.is_none() {
            let mut book = match fsio::read_plain(&self.dir.join(FILE_NAME)) {
                Ok(bytes) => Book::read(&bytes),
                Err(ErrorCode::NotFound) => Book::default(),
                Err(code) => return Err(code),
            };
            inner.left.iter().for_each(|op| book.put(*op));
            inner.book = Some(book);
        }
        inner.book.as_mut().ok_or(ErrorCode::ReadFailed)
    }

    /// 파일에 먼저 적고 기록에 넣는다. 적지 못하면 앞의 것이 그대로다.
    fn write(&self, inner: &mut Inner, ops: &[Op]) -> Result<(), ErrorCode> {
        let left = inner.left.clone();
        let book = self.load(inner).map_err(|_| ErrorCode::WriteFailed)?;
        let rows: Vec<u8> = left.iter().chain(ops).flat_map(|op| Book::row(*op)).collect();
        let path = self.dir.join(FILE_NAME);
        if book.stored {
            fsio::append_rows(&path, &rows, ROW)?;
        } else {
            let mut whole = HEAD.to_vec();
            if book.all == Some(All::Unread) {
                whole.extend([b'!'; ROW]);
            }
            whole.extend(rows);
            fsio::ensure_private_dir(&self.dir)?;
            fsio::write_atomic(&path, &whole)?;
            book.stored = true;
        }
        ops.iter().for_each(|op| book.put(*op));
        inner.left.clear();
        Ok(())
    }

    /// 막혔으면 그 까닭.
    pub(crate) fn stop(&self, side: Side, id: Option<&str>) -> Option<ErrorCode> {
        match self.load(&mut self.lock()) {
            Ok(book) => book.stop(side, id.and_then(key)),
            Err(_) => Some(ErrorCode::AiOffUnread),
        }
    }

    /// 켜고 끈다. `ids`(지금 파일과 녹음의 번호)와 `done`(문서에 적기)은 잠금 안에서 부른다. `done`이 거짓이면 그사이 문서가 바뀐 것이라
    /// 처음부터 다시 한다. 번호를 모르면 `NotReady`, 적지 못하면 `WriteFailed`이고 앞의 것이 그대로다. 끄는 것이면 밀린 일도 적는다: 이미 꺼진
    /// 문서의 번호가 거기 있을 수 있다.
    pub(crate) fn set(
        &self,
        off: bool,
        ids: impl Fn() -> Result<Vec<(Side, ArchiveId)>, ErrorCode>,
        done: impl Fn() -> bool,
    ) -> Result<(), ErrorCode> {
        let mut inner = self.lock();
        loop {
            let ids = ids()?;
            let book = self.load(&mut inner).map_err(|_| ErrorCode::WriteFailed)?;
            let ops: Vec<Op> = ids
                .iter()
                .filter_map(|(side, id)| Some((*side, key(id)?, off)))
                .filter(|(side, key, _)| book.stop(*side, Some(*key)).is_some() != off)
                .collect();
            if !ops.is_empty() || (off && !inner.left.is_empty()) {
                self.write(&mut inner, &ops)?;
            }
            if done() {
                return Ok(());
            }
        }
    }

    /// 문서의 글이나 녹음이 다른 번호로도 놓인다(저장, 사본, 지난 모습으로 돌아가기, 다시 불러오기). 꺼진 문서면 그 번호들도 끈다. 켜진
    /// 문서면 적지 않는다: 그 번호를 끈 것은 다른 파일을 두고 한 말일 수 있다(모두 막은 때만, 따로 끄지 않은 번호를 켠 것으로 적는다).
    /// 이어서 `then`을 부른다: 같은 잠금 안이라 그사이 끄고 켤 수 없다. 적지 못하면 앱을 끌 때까지 지니고 있고, `then`에 꺼진 문서인데 다
    /// 적지 못했다고(`true`) 알린다. 하던 일은 막지 않는다: 읽지 못하는 기록은 모든 문서를 막으므로, 막으면 아무 문서도 저장할 수 없다.
    pub(crate) fn follow<T>(
        &self,
        off: impl FnOnce() -> bool,
        ids: impl FnOnce() -> Vec<(Side, ArchiveId)>,
        then: impl FnOnce(bool) -> T,
    ) -> T {
        let mut inner = self.lock();
        let off = off();
        let all = self.load(&mut inner).map_or(true, |b| b.all.is_some());
        if off || all {
            let want = |stop: Option<ErrorCode>| match stop {
                None => off,
                Some(ErrorCode::AiOff) => false,
                Some(_) => !off,
            };
            let mut ops: Vec<Op> = ids().iter().filter_map(|(side, id)| Some((*side, key(id)?, off))).collect();
            match self.load(&mut inner) {
                Ok(book) => ops.retain(|(side, key, _)| want(book.stop(*side, Some(*key)))),
                // 읽지 못하는 동안에는 모두 막혀 있다. 다시 읽히게 된 뒤에도 끈 것은 끈 것이다.
                Err(_) => ops.retain(|_| off),
            }
            if !(ops.is_empty() && inner.left.is_empty()) {
                if let Err(code) = self.write(&mut inner, &ops) {
                    eprintln!("빛글: AI 끔 기록을 더 적지 못함: {code:?}");
                    if let Some(book) = &mut inner.book {
                        ops.iter().for_each(|op| book.put(*op));
                    }
                    inner.left.extend(ops);
                }
            }
        }
        then(off && !inner.left.is_empty())
    }

    /// 파일을 지웠다(모두 제거): 아는 것도 잊는다. 다음에 물으면 파일부터 다시 본다.
    pub(crate) fn forget(&self) {
        *self.lock() = Inner::default();
    }

    /// 기록을 비운다: 모든 문서가 켜진다. `done`은 잠금 안에서 부른다.
    pub(crate) fn clear(&self, done: impl FnOnce()) -> Result<(), ErrorCode> {
        let mut inner = self.lock();
        fsio::ensure_private_dir(&self.dir)?;
        fsio::write_atomic(&self.dir.join(FILE_NAME), HEAD)?;
        *inner = Inner { book: Some(Book { stored: true, ..Book::default() }), left: Vec::new() };
        done();
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Dir(PathBuf);
    impl Dir {
        fn new(tag: &str) -> Dir {
            let dir = std::env::temp_dir().join(format!("bitgeul-aioff-{}-{tag}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            Dir(dir)
        }
        fn book(&self) -> AiOff {
            AiOff::new(self.0.clone())
        }
        fn file(&self) -> PathBuf {
            self.0.join(FILE_NAME)
        }
        fn size(&self) -> u64 {
            std::fs::metadata(self.file()).map_or(0, |m| m.len())
        }
    }
    impl Drop for Dir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    const OFF: Option<ErrorCode> = Some(ErrorCode::AiOff);
    const UNREAD: Option<ErrorCode> = Some(ErrorCode::AiOffUnread);

    fn put(book: &AiOff, id: &str, off: bool) -> Result<(), ErrorCode> {
        book.set(off, || Ok(vec![(Side::File, id.to_owned())]), || true)
    }
    /// 꺼진 문서인데 다 적지 못했는가.
    fn follow(book: &AiOff, off: bool, id: &str) -> bool {
        book.follow(|| off, || vec![(Side::File, id.to_owned())], |lost| lost)
    }
    fn file(book: &AiOff, id: &str) -> Option<ErrorCode> {
        book.stop(Side::File, Some(id))
    }

    /// 적은 것은 다시 켠 앱도 안다. 글과 녹음은 따로다. 바뀌는 것이 없으면 쓰지 않는다.
    #[test]
    fn files_and_recordings_are_kept_apart_and_survive_a_restart() {
        let d = Dir::new("one");
        let book = d.book();
        assert_eq!((file(&book, "a"), book.stop(Side::File, None)), (None, None));
        follow(&book, false, "a");
        put(&book, "a", false).unwrap();
        assert_eq!(d.size(), 0);
        put(&book, "a", true).unwrap();
        assert_eq!(d.size(), 2 * ROW as u64);
        put(&book, "a", true).unwrap();
        follow(&book, true, "a");
        follow(&book, false, "a");
        assert_eq!(d.size(), 2 * ROW as u64);
        follow(&book, true, "b");
        book.set(true, || Ok(vec![(Side::Rec, "c".into())]), || true).unwrap();
        for book in [book, d.book()] {
            assert_eq!(["a", "b", "c", "d"].map(|k| file(&book, k)), [OFF, OFF, None, None]);
            assert_eq!(["a", "c"].map(|k| book.stop(Side::Rec, Some(k))), [None, OFF]);
            // 번호를 모르면 끈 것이 하나라도 있을 때 막는다.
            assert_eq!((book.stop(Side::File, None), book.stop(Side::Rec, None)), (OFF, OFF));
        }
        let book = d.book();
        put(&book, "a", false).unwrap();
        for book in [book, d.book()] {
            assert_eq!(["a", "b"].map(|k| file(&book, k)), [None, OFF]);
        }
        assert_eq!(d.book().set(true, || Err(ErrorCode::NotReady), || true), Err(ErrorCode::NotReady));
    }

    /// 쓰다 만 끝 줄은 없던 일이고, 그 뒤에 이어 적는다.
    #[test]
    fn a_row_cut_short_is_dropped() {
        let d = Dir::new("cut");
        put(&d.book(), "a", true).unwrap();
        put(&d.book(), "b", true).unwrap();
        let whole = std::fs::read(d.file()).unwrap();
        std::fs::write(d.file(), &whole[..whole.len() - 5]).unwrap();
        let book = d.book();
        assert_eq!(["a", "b"].map(|k| file(&book, k)), [OFF, None]);
        put(&book, "c", true).unwrap();
        assert_eq!(["a", "b", "c"].map(|k| file(&d.book(), k)), [OFF, None, OFF]);
    }

    /// 읽지 못하는 기록은 막는 쪽이다. 깨진 것이면 하나씩 다시 켤 수 있고, 켠 문서는 저장해도 켜져 있다.
    #[test]
    fn a_record_that_cannot_be_read_blocks() {
        let mut odd = HEAD.to_vec();
        odd.extend([0; ROW]);
        for broken in [&b""[..], b"{", b"#bitgeul ai off 2", &odd] {
            let d = Dir::new("broken");
            std::fs::write(d.file(), broken).unwrap();
            assert_eq!((file(&d.book(), "a"), d.book().stop(Side::Rec, None)), (UNREAD, UNREAD), "{broken:?}");
            let book = d.book();
            put(&book, "a", false).unwrap();
            put(&book, "b", false).unwrap();
            put(&book, "b", true).unwrap();
            follow(&book, false, "c");
            // 켠 문서가 끈 파일과 똑같이 저장돼도 그 파일은 꺼진 채다.
            follow(&book, false, "b");
            for book in [book, d.book()] {
                assert_eq!(["a", "b", "c", "d"].map(|k| file(&book, k)), [None, OFF, None, UNREAD], "{broken:?}");
            }
            d.book().clear(|| {}).unwrap();
            assert_eq!(["b", "d"].map(|k| file(&d.book(), k)), [None, None], "{broken:?}");
        }
        // 그 자리에 폴더가 있으면 읽을 수도 쓸 수도 없다.
        let d = Dir::new("folder");
        std::fs::create_dir(d.file()).unwrap();
        let book = d.book();
        assert_eq!(file(&book, "a"), UNREAD);
        assert_eq!((put(&book, "a", false), book.clear(|| {})), (Err(ErrorCode::WriteFailed), Err(ErrorCode::WriteFailed)));
        // 그사이 끈 문서가 저장한 파일은 지니고 있다가, 적을 수 있게 되면 적는다.
        assert_eq!([(true, "b"), (true, "b"), (false, "c")].map(|(off, id)| follow(&book, off, id)), [true, true, false]);
        std::fs::remove_dir(d.file()).unwrap();
        assert_eq!(["a", "b", "c"].map(|k| file(&book, k)), [None, OFF, None]);
        assert_eq!(file(&d.book(), "b"), None);
        assert!(!follow(&book, true, "d"));
        assert_eq!(["b", "d"].map(|k| file(&d.book(), k)), [OFF, OFF]);
    }

    /// 더 적을 자리가 없으면 잊지 않고 모두 막고, 까닭이 다르다. 백만 개를 읽고 하나 더하는 데 오래 걸리지 않는다.
    #[test]
    fn a_full_record_blocks_every_document() {
        let d = Dir::new("full");
        let mut rows = HEAD.to_vec();
        (0..MOST as Key).for_each(|k| rows.extend(Book::row((Side::File, k, true))));
        std::fs::write(d.file(), rows).unwrap();
        let book = d.book();
        assert_eq!((file(&book, "7"), file(&book, "ffffff")), (OFF, None));
        follow(&book, true, "eeeeee");
        for book in [book, d.book()] {
            assert_eq!(["7", "eeeeee", "ffffff"].map(|k| file(&book, k)), [OFF, Some(ErrorCode::AiOffFull), Some(ErrorCode::AiOffFull)]);
        }
        assert_eq!(d.size(), (MOST as u64 + 2) * ROW as u64);
        let book = d.book();
        put(&book, "ffffff", false).unwrap();
        assert_eq!(["7", "eeeeee", "ffffff"].map(|k| file(&book, k)), [OFF, Some(ErrorCode::AiOffFull), None]);
        book.clear(|| {}).unwrap();
        assert_eq!((["7", "eeeeee"].map(|k| file(&d.book(), k)), d.size()), ([None, None], ROW as u64));
    }

    /// 켜고 끄는 사이 문서가 바뀌었으면 새 번호로 다시 한다.
    #[test]
    fn a_document_swapped_while_turning_off_is_asked_again() {
        let d = Dir::new("again");
        let turn = std::cell::Cell::new(0);
        let ids = || Ok(vec![(Side::File, ["a", "b"][turn.get()].to_owned())]);
        d.book().set(true, ids, || turn.replace(1) == 1).unwrap();
        assert_eq!(["a", "b"].map(|k| file(&d.book(), k)), [OFF, OFF]);
    }
}
