//! 맥: 새 판으로 바꾼 바로 뒤, 아직 도는 옛 판이 API 키를 새 판에게 넘긴다.
//!
//! 까닭: 임시 서명한 앱이 열쇠고리에 넣은 것은 그 판의 해시(cdhash)에 묶여, 새 판이 읽으면 맥이 로그인 암호를 묻는다. 새 판이
//! 스스로 넣은 것은 묻지 않는다. 애플 개발자 인증서로 서명한 판에는 필요 없지만 해도 달라지는 것이 없다.
//!
//! 차례([`hand_over`]): 옛 판이 키를 읽는다 → 새 판을 [`TAKE_ARG`]로 띄운다 → 새 판이 받을 준비가 됐다고 하면([`READY`]) 그때
//! 지우고 → 표준 입력으로 준다 → 새 판([`take`])이 넣고, 읽어 보고, 0으로 끝난다. 아니면 옛 판이 다시 넣는다.
//! - **지우기가 먼저여야 한다:** 옛 판이 넣은 것이 남아 있으면 `keyring`의 맥 구현(`set_generic_password`)이 고치려고 그 암호를
//!   읽는다(→ 묻는다). 지우기(`SecItemDelete`)는 읽지 않는다.
//! - **지우기는 새 판이 준비된 다음에만 한다:** 새 판이 뜨지 못하거나 이 인자를 모르는 판이면 아무것도 건드리지 않는다. 키가
//!   저장소에 없는 동안도 새 판이 넣는 잠깐뿐이다.
//! - 읽기부터 되돌리기까지 저장소가 사람에게 묻지 못하게 해 둔다([`SecretStore::quietly`]). 옛 판에도 권한이 없으면 읽기가
//!   실패하고, 거기서 그만둔다(다음에 켠 새 판이 지금까지처럼 묻는다).
//! - 키는 표준 입력으로만 간다. 인자·환경 변수·파일·기록·오류에는 나오지 않는다.

use std::io::{self, Read, Write};
use std::time::Duration;

use crate::runner::CmdRunner;
use crate::secret::{Secret, SecretKey, SecretStore};

/// 새 판이 키를 받아 넣기만 하고 끝나게 하는 인자. 앱은 창·single-instance보다 먼저 이것을 본다.
pub const TAKE_ARG: &str = "--take-key";
/// 새 판이 받을 준비가 됐을 때 표준 출력에 쓰는 한 줄.
pub const READY: &str = "bitgeul-take-key";
/// 새 판이 준비되기까지, 그리고 키를 준 뒤 끝나기까지의 한도(각각).
const WAIT: Duration = Duration::from_secs(5);
/// 넘기는 키의 가장 긴 길이. 파이프에 한 번에 들어간다.
const MAX_LEN: usize = 4096;
/// 되돌려 넣기를 다시 해 보기 전에 쉬는 때.
const RETRY: [Duration; 3] = [Duration::ZERO, Duration::from_millis(100), Duration::from_millis(500)];
const KEY: SecretKey = SecretKey::Anthropic;

/// 넘기기의 끝. 키는 들어 있지 않다.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Handed {
    /// 새 판이 넣었다.
    Taken,
    /// 넘기지 않았다. 옛 판이 넣은 것이 저장소에 그대로 있거나(다시 넣은 것 포함), 처음부터 없다.
    Kept,
    /// 넘기지도 다시 넣지도 못했다(저장소가 도중에 막힘). 사람이 설정에서 다시 넣어야 한다.
    Lost,
}

/// 옛 판: 새 판의 실행 파일 `exe`에게 키를 넘긴다. 실패해도 업데이트는 이어진다.
pub(super) fn hand_over(store: &dyn SecretStore, runner: &dyn CmdRunner, exe: &str) -> Handed {
    let mut end = Handed::Kept;
    if !store.quietly(&mut || end = hand_over_quietly(store, runner, exe)) {
        eprintln!("빛글: 새 판에 키를 넘기지 않음(저장소가 묻지 못하게 할 수 없음)");
    }
    end
}

fn hand_over_quietly(store: &dyn SecretStore, runner: &dyn CmdRunner, exe: &str) -> Handed {
    let Ok(Some(key)) = store.get(KEY) else { return Handed::Kept };
    if key.expose().is_empty() || key.expose().len() > MAX_LEN || key.expose().contains('\n') {
        return Handed::Kept;
    }
    let mut touched = false;
    let taken = runner.hand(exe, &[TAKE_ARG], &["HOME", "USER", "LOGNAME"], READY, WAIT, &mut |to| {
        // 지우기가 오류를 내도 이미 지워졌을 수 있다.
        touched = true;
        store.delete(KEY).map_err(|_| io::ErrorKind::Other)?;
        to.write_all(key.expose().as_bytes())?;
        // 줄 끝까지 와야 온전한 것이다(옛 판이 쓰다가 꺼지면 새 판이 넣지 않는다).
        to.write_all(b"\n")
    });
    if taken == Ok(true) {
        return Handed::Taken;
    }
    eprintln!("빛글: 새 판에 키를 넘기지 못함");
    if !touched || put_back(store, &key) {
        return Handed::Kept;
    }
    eprintln!("빛글: 키를 다시 넣지 못함");
    Handed::Lost
}

/// 지운 키를 다시 넣는다. 그사이 저장소에 있으면(지워지지 않았거나 사람이 새로 넣음) 그대로 둔다.
fn put_back(store: &dyn SecretStore, key: &Secret) -> bool {
    RETRY.iter().any(|wait| {
        std::thread::sleep(*wait);
        matches!(store.get(KEY), Ok(Some(_))) || store.set(KEY, key.expose()).is_ok()
    })
}

/// 새 판(`--take-key`): 준비됐다고 알리고, 표준 입력으로 받은 키를 넣는다. 넣고 읽어 보기까지 됐으면 참.
pub fn take(store: &dyn SecretStore, input: impl Read, mut ready: impl Write) -> bool {
    if writeln!(ready, "{READY}").and_then(|()| ready.flush()).is_err() {
        return false;
    }
    let Some(line) = read_line(input) else { return false };
    let Some(key) = line.expose().strip_suffix('\n').filter(|k| !k.is_empty()) else { return false };
    let mut done = false;
    let asked = store.quietly(&mut || {
        // 비어 있을 때만 넣는다. 있던 것을 고치려면 읽어야 해서 물어야 한다.
        if !matches!(store.get(KEY), Ok(None)) || store.set(KEY, key).is_err() {
            return;
        }
        done = matches!(store.get(KEY), Ok(Some(saved)) if saved.expose() == key);
        if !done {
            let _ = store.delete(KEY);
        }
    });
    asked && done
}

/// 끝까지 읽은 한 줄(줄 끝 포함). 너무 길거나 글이 아니면 `None`.
fn read_line(input: impl Read) -> Option<Secret> {
    let most = MAX_LEN + 1;
    // 자라면서 옛 자리에 사본을 남기지 않게 처음부터 넉넉히 잡는다.
    let mut buf = Vec::with_capacity(2 * most);
    input.take(most as u64 + 1).read_to_end(&mut buf).ok()?;
    let line = Secret::new(String::from_utf8(buf).ok()?);
    (line.expose().len() <= most).then_some(line)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol::ErrorCode;
    use crate::secret::MemoryStore;
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::SeqCst};
    use std::sync::Mutex;

    const FAKE: &str = "test-key-not-real";
    const EXE: &str = "/Applications/빛글.app/Contents/MacOS/bitgeul";

    /// 부른 차례를 적고 정해 둔 데서 실패하는 저장소. 묻지 못하게 해 두지 않고 쓰면 패닉한다.
    #[derive(Default)]
    struct Store {
        inner: MemoryStore,
        log: Mutex<Vec<&'static str>>,
        quiet: AtomicBool,
        cannot_quiet: bool,
        /// 권한이 없어 읽기가 실패한다.
        no_read: AtomicBool,
        /// 지우기가 실패한다(지운 뒤에 실패하면 `Some(true)`).
        bad_delete: Option<bool>,
        /// 앞으로 실패할 넣기의 수.
        bad_set: AtomicUsize,
    }

    impl Store {
        fn with(key: &str) -> Store {
            let s = Store::default();
            s.inner.set(KEY, key).unwrap();
            s
        }

        fn note(&self, what: &'static str) {
            assert!(self.quiet.load(SeqCst), "묻지 못하게 해 두고 써야 한다: {what}");
            self.log.lock().unwrap().push(what);
        }

        fn saved(&self) -> Option<String> {
            self.inner.get(KEY).unwrap().map(|s| s.expose().to_owned())
        }

        fn log(&self) -> Vec<&'static str> {
            self.log.lock().unwrap().clone()
        }
    }

    impl SecretStore for Store {
        fn get(&self, k: SecretKey) -> Result<Option<Secret>, ErrorCode> {
            self.note("get");
            if self.no_read.load(SeqCst) {
                return Err(ErrorCode::KeyStoreUnavailable);
            }
            self.inner.get(k)
        }
        fn set(&self, k: SecretKey, v: &str) -> Result<(), ErrorCode> {
            self.note("set");
            if self.bad_set.load(SeqCst) > 0 {
                self.bad_set.fetch_sub(1, SeqCst);
                return Err(ErrorCode::KeyStoreUnavailable);
            }
            self.inner.set(k, v)
        }
        fn delete(&self, k: SecretKey) -> Result<(), ErrorCode> {
            self.note("delete");
            if self.bad_delete != Some(false) {
                self.inner.delete(k)?;
            }
            self.bad_delete.map_or(Ok(()), |_| Err(ErrorCode::KeyStoreUnavailable))
        }
        fn available(&self) -> bool {
            true
        }
        fn quietly(&self, f: &mut dyn FnMut()) -> bool {
            if self.cannot_quiet {
                return false;
            }
            self.quiet.store(true, SeqCst);
            f();
            self.quiet.store(false, SeqCst);
            true
        }
    }

    /// 새 판을 흉내 낸다. `NewApp::Takes`는 진짜 [`take`]를 같은 저장소로 돌린다.
    #[derive(Clone, Copy, PartialEq, Debug)]
    enum NewApp {
        Takes,
        DoesNotStart,
        NeverReady,
        ClosesInput,
        ExitsWithError,
        Hangs,
    }

    struct Runner<'a> {
        store: &'a Store,
        app: NewApp,
        calls: Mutex<Vec<String>>,
    }

    struct Closed;
    impl Write for Closed {
        fn write(&mut self, _: &[u8]) -> io::Result<usize> {
            Err(io::ErrorKind::BrokenPipe.into())
        }
        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    impl CmdRunner for Runner<'_> {
        fn run(&self, _: &str, _: &[&str], _: &[&str]) -> Result<crate::runner::RunOut, ErrorCode> {
            unreachable!("키를 넘길 때는 `hand`만 쓴다")
        }
        fn hand(
            &self,
            prog: &str,
            args: &[&str],
            env_keep: &[&str],
            ready: &str,
            limit: Duration,
            give: &mut dyn FnMut(&mut dyn Write) -> io::Result<()>,
        ) -> Result<bool, ErrorCode> {
            self.calls.lock().unwrap().push(format!("{prog} {args:?} {env_keep:?} {ready} {limit:?}"));
            assert_eq!(self.store.saved().as_deref(), Some(FAKE), "새 판이 준비되기 전에는 지우지 않는다");
            let mut pipe = Vec::new();
            match self.app {
                NewApp::DoesNotStart => return Err(ErrorCode::NotFound),
                NewApp::NeverReady => return Ok(false),
                NewApp::ClosesInput => {
                    let _ = give(&mut Closed);
                    return Ok(false);
                }
                _ => {
                    let _ = give(&mut pipe);
                }
            }
            if self.app != NewApp::Takes {
                return Ok(false);
            }
            // 새 판은 다른 프로세스라 제가 따로 묻지 못하게 한다.
            self.store.quiet.store(false, SeqCst);
            let done = take(self.store, &pipe[..], io::sink());
            self.store.quiet.store(true, SeqCst);
            Ok(done)
        }
    }

    fn run(store: &Store, app: NewApp) -> (Handed, Vec<String>) {
        let r = Runner { store, app, calls: Mutex::default() };
        let got = hand_over(store, &r, EXE);
        (got, r.calls.into_inner().unwrap())
    }

    #[test]
    fn the_new_version_stores_the_key_itself() {
        let s = Store::with(FAKE);
        let (got, calls) = run(&s, NewApp::Takes);
        assert_eq!(got, Handed::Taken);
        assert_eq!(s.saved().as_deref(), Some(FAKE));
        // 옛 판: 읽기 → 지우기. 새 판: 비었는지 보기 → 넣기 → 읽어 보기.
        assert_eq!(s.log(), ["get", "delete", "get", "set", "get"]);
        assert_eq!(calls, [format!("{EXE} [\"--take-key\"] [\"HOME\", \"USER\", \"LOGNAME\"] {READY} 5s")]);
    }

    #[test]
    fn nothing_happens_without_a_key_or_without_permission() {
        let empty = Store::default();
        assert_eq!(run(&empty, NewApp::Takes), (Handed::Kept, vec![]));
        assert_eq!(empty.log(), ["get"]);
        // 옛 판에게도 권한이 없다(묻지 못하게 했으므로 읽기가 실패한다).
        let denied = Store { no_read: true.into(), ..Store::with(FAKE) };
        assert_eq!(run(&denied, NewApp::Takes), (Handed::Kept, vec![]));
        assert_eq!((denied.saved().as_deref(), denied.log()), (Some(FAKE), vec!["get"]));
        // 묻지 못하게 할 수 없으면 읽지도 않는다.
        let loud = Store { cannot_quiet: true, ..Store::with(FAKE) };
        assert_eq!(run(&loud, NewApp::Takes), (Handed::Kept, vec![]));
        assert_eq!((loud.saved().as_deref(), loud.log()), (Some(FAKE), vec![]));
    }

    /// 새 판이 받을 준비가 됐다고 하지 않으면 지우지도 않는다(이 인자를 모르는 판, 뜨지 못한 판).
    #[test]
    fn the_key_is_not_touched_until_the_new_version_is_ready() {
        for app in [NewApp::DoesNotStart, NewApp::NeverReady] {
            let s = Store::with(FAKE);
            assert_eq!(run(&s, app).0, Handed::Kept, "{app:?}");
            assert_eq!((s.saved().as_deref(), s.log()), (Some(FAKE), vec!["get"]), "{app:?}");
        }
    }

    /// 어디서 실패해도 끝에는 키가 저장소에 있다. 되돌려 넣기도 두 번까지 실패할 수 있다.
    #[test]
    fn the_key_never_disappears() {
        use NewApp::*;
        for app in [ClosesInput, ExitsWithError, Hangs, Takes] {
            for bad_delete in [None, Some(false), Some(true)] {
                for bad_set in 0..=2 {
                    let s = Store { bad_delete, bad_set: bad_set.into(), ..Store::with(FAKE) };
                    let (got, _) = run(&s, app);
                    assert_eq!(s.saved().as_deref(), Some(FAKE), "{app:?} {bad_delete:?} {bad_set}");
                    assert_ne!(got, Handed::Lost);
                }
            }
        }
        // 저장소가 아예 막히면 되돌릴 길이 없다. 그것을 숨기지 않는다.
        let s = Store { bad_set: usize::MAX.into(), ..Store::with(FAKE) };
        assert_eq!(run(&s, ExitsWithError).0, Handed::Lost);
    }

    /// 한 줄로 온전히 보낼 수 없는 값은 넘기지 않는다.
    #[test]
    fn odd_values_stay_where_they_are() {
        for odd in ["two\nlines".to_owned(), "x".repeat(MAX_LEN + 1), String::new()] {
            let s = Store::with(&odd);
            assert_eq!(run(&s, NewApp::Takes), (Handed::Kept, vec![]));
            assert_eq!((s.saved().as_deref(), s.log()), (Some(odd.as_str()), vec!["get"]));
        }
    }

    #[test]
    fn take_stores_only_a_whole_key_into_an_empty_place() {
        let line = format!("{FAKE}\n");
        let mut said = Vec::new();
        let s = Store::default();
        assert!(take(&s, line.as_bytes(), &mut said));
        assert_eq!(s.saved().as_deref(), Some(FAKE));
        assert_eq!(String::from_utf8(said).unwrap(), format!("{READY}\n"), "키를 되뇌지 않는다");
        // 끊긴 것(줄 끝이 없음), 빈 것, 긴 것, 글이 아닌 것은 넣지 않는다.
        let long = [vec![b'x'; MAX_LEN + 1], b"\n".to_vec()].concat();
        for bad in [&FAKE.as_bytes()[..7], b"", b"\n", &long, &[0xff, 0xfe, b'\n']] {
            let s = Store::default();
            assert!(!take(&s, bad, io::sink()));
            assert_eq!((s.saved(), s.log()), (None, vec![]));
        }
        // 이미 있는 것은 고치지 않는다(고치려면 읽어야 해서 맥이 묻는다).
        let s = Store::with("test-key-other");
        assert!(!take(&s, line.as_bytes(), io::sink()));
        assert_eq!((s.saved().as_deref(), s.log()), (Some("test-key-other"), vec!["get"]));
        // 넣지 못했거나 묻지 못하게 할 수 없으면 실패로 끝난다.
        let s = Store { bad_set: 1.into(), ..Store::default() };
        assert!(!take(&s, line.as_bytes(), io::sink()));
        let s = Store { cannot_quiet: true, ..Store::default() };
        assert!(!take(&s, line.as_bytes(), io::sink()));
        assert_eq!(s.saved(), None);
        // 준비됐다는 말을 전하지 못하면 받지 않는다.
        let s = Store::default();
        assert!(!take(&s, line.as_bytes(), Closed));
        assert_eq!(s.saved(), None);
    }
}
