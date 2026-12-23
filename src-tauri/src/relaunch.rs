//! 맥에서 끝낸 뒤 다시 켜기(새 버전을 깐 뒤). **옛 실행이 끝난 다음에** `/usr/bin/open -n <앱 묶음>`으로 연다.
//!
//! - `tauri::process::restart`(2.13.1 `process.rs`)는 옛 실행이 아직 살아 있을 때 `open -n -g`를 부른다. 그러면 Dock은 둘이 함께
//!   도는 것으로 보고 아이콘을 하나 더 만들고, 옛것은 점 없이 남는다. `-g`라 새 창이 뒤에 뜨기도 한다.
//! - 그래서 새 자리의 실행 파일을 심부름꾼([`WAIT_ARG`])으로 먼저 띄운다. 심부름꾼은 창도 single-instance도 띄우지 않고 표준 입력이
//!   닫히기를 기다린다. 쓰는 쪽은 옛 실행이 쥐고 있으므로 닫혔으면 옛 실행이 끝난 것이다(번호를 들여다보지 않아도 된다).
//! - 부르는 자리는 `cleanup_before_exit()` 뒤다(single-instance 잠금이 풀린 뒤, `exit.rs` 머리말).
//! - 물러서는 차례: 심부름꾼을 띄우지 못하면 여기서 바로 `open -n`, 그것도 안 되면 tauri의 다시 켜기.
//!
//! `open`은 자기 환경을 새 앱에 물려주므로 환경을 비우는 `CmdRunner`로 부르지 않는다(비우면 새 앱에 `HOME`도 없다).

use std::io::{self, Read};
use std::path::Path;
use std::process::{ChildStdin, Command, Stdio};
use std::time::Duration;

use bitgeul_core::commands::Core;
use bitgeul_core::update::install::bundle_of;
use bitgeul_core::update::restart_exe;

/// 옛 실행이 끝나기를 기다렸다가 앱을 여는 심부름꾼으로 켜는 인자.
pub const WAIT_ARG: &str = "--open-after-exit";

/// 옛 실행이 끝나기를 기다리는 한도. 넘으면 그냥 연다(잠금은 이미 풀려 있다).
const EXIT_WAIT: Duration = Duration::from_secs(20);
/// 옛 실행이 끝난 것을 Dock이 알아차릴 틈.
const DOCK_SETTLE: Duration = Duration::from_millis(500);

/// 다시 켜기로 하고 끝날 때(`RunEvent::Exit`의 맨 끝). 맥에서 다시 켤 준비가 되면 여기서 끝낸다. 우분투이거나 켜지 못하면
/// 그대로 돌아가고, tauri의 다시 켜기가 이어진다.
pub fn at_exit(app: &tauri::AppHandle, core: &Core) {
    let Some(exe) = restart_exe(core.config()) else { return };
    app.cleanup_before_exit();
    if relaunch(&exe) {
        std::process::exit(0);
    }
}

/// 다시 켤 준비를 마쳤으면 참(부른 쪽은 곧바로 끝낸다). 거짓이면 tauri의 다시 켜기로 물러선다.
fn relaunch(exe: &Path) -> bool {
    if bundle_of(exe).is_none() {
        return false;
    }
    match start_helper(exe) {
        Ok(held) => {
            // 떨어뜨리면 지금 닫힌다. 이 실행이 끝날 때 운영체제가 닫게 한다.
            std::mem::forget(held);
            true
        }
        Err(e) => {
            eprintln!("빛글: 다시 켤 심부름꾼을 띄우지 못함: {:?}", e.kind());
            open_bundle(exe)
        }
    }
}

/// 심부름꾼을 띄운다. 돌려준 것이 닫히면(이 실행이 끝나면) 심부름꾼이 앱을 연다.
fn start_helper(exe: &Path) -> io::Result<ChildStdin> {
    let mut child = apart(Command::new(exe).arg(WAIT_ARG)).stdin(Stdio::piped()).spawn()?;
    child.stdin.take().ok_or_else(|| io::ErrorKind::BrokenPipe.into())
}

/// 이 실행이 끝나도 함께 끝나지 않게: 표준 입출력과 프로세스 묶음을 나누지 않는다.
fn apart(cmd: &mut Command) -> &mut Command {
    #[cfg(unix)]
    std::os::unix::process::CommandExt::process_group(cmd, 0);
    cmd.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null())
}

/// 심부름꾼이 하는 일: `alive`가 닫히거나 `limit`이 지나면 `settle`만큼 두었다가 앱을 연다.
/// 여는 길을 차례로 해 보고, 하나라도 되면 참.
fn open_after(mut alive: impl Read + Send + 'static, limit: Duration, settle: Duration, ways: &[&dyn Fn() -> bool]) -> bool {
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let _ = io::copy(&mut alive, &mut io::sink());
        let _ = tx.send(());
    });
    let _ = rx.recv_timeout(limit);
    std::thread::sleep(settle);
    ways.iter().any(|open| open())
}

/// 심부름꾼의 `main`. 돌려준 값은 끝 코드다.
pub fn helper_main() -> i32 {
    let Ok(exe) = std::env::current_exe() else { return 1 };
    // `open`이 안 되면 실행 파일을 바로 띄운다. 이때는 아이콘이 따로 뜨더라도 켜지는 것이 먼저다.
    let direct = || apart(&mut Command::new(&exe)).spawn().is_ok();
    let opened = open_after(io::stdin(), EXIT_WAIT, DOCK_SETTLE, &[&|| open_bundle(&exe), &direct]);
    i32::from(!opened)
}

/// `/usr/bin/open -n <앱 묶음>`. 연 것을 확인했으면 참.
fn open_bundle(exe: &Path) -> bool {
    let Some(app) = bundle_of(exe) else { return false };
    apart(Command::new("/usr/bin/open").arg("-n").arg(app)).status().is_ok_and(|s| s.success())
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::cell::RefCell;
    use std::time::Instant;

    const LONG: Duration = Duration::from_secs(30);

    #[test]
    fn opens_only_after_the_old_run_is_gone() {
        let (alive, old_run) = std::io::pipe().unwrap();
        let start = Instant::now();
        let h = std::thread::spawn(move || {
            let opened = RefCell::new(None);
            let ok = open_after(alive, LONG, Duration::ZERO, &[&|| opened.replace(Some(start.elapsed())).is_none()]);
            (ok, opened.into_inner())
        });
        std::thread::sleep(Duration::from_millis(200));
        assert!(!h.is_finished(), "옛 실행이 아직 돈다");
        drop(old_run);
        let (ok, at) = h.join().unwrap();
        assert!(ok);
        assert!(at.unwrap() >= Duration::from_millis(200));
    }

    #[test]
    fn opens_anyway_when_the_old_run_hangs() {
        let (alive, _old_run) = std::io::pipe().unwrap();
        assert!(open_after(alive, Duration::from_millis(50), Duration::ZERO, &[&|| true]));
    }

    #[test]
    fn tries_the_next_way_when_one_fails() {
        let log = RefCell::new(Vec::new());
        let way = |name: &'static str, ok: bool| {
            let log = &log;
            move || {
                log.borrow_mut().push(name);
                ok
            }
        };
        let (open, direct, never) = (way("open", false), way("direct", true), way("never", true));
        assert!(open_after(io::empty(), LONG, Duration::ZERO, &[&open, &direct, &never]));
        assert_eq!(*log.borrow(), ["open", "direct"]);
        assert!(!open_after(io::empty(), LONG, Duration::ZERO, &[&open]));
    }

    /// 진짜 프로세스로: 심부름꾼은 정한 인자로 뜨고, 쥔 것을 놓을 때까지 기다린다.
    #[test]
    fn helper_starts_from_the_given_program_and_waits_for_us() {
        use std::os::unix::fs::PermissionsExt;
        let dir = std::env::temp_dir().join(format!("bitgeul-relaunch-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let (exe, up, done) = (dir.join("빛글"), dir.join("up"), dir.join("done"));
        let text = format!("#!/bin/sh\necho \"$*\" > '{}'\ncat\nmv '{}' '{}'\n", up.display(), up.display(), done.display());
        std::fs::write(&exe, text).unwrap();
        std::fs::set_permissions(&exe, std::fs::Permissions::from_mode(0o755)).unwrap();
        let wait_for = |p: &Path| {
            let end = Instant::now() + LONG;
            while !p.exists() {
                assert!(Instant::now() < end, "{p:?}");
                std::thread::sleep(Duration::from_millis(10));
            }
        };
        let held = start_helper(&exe).unwrap();
        wait_for(&up);
        std::thread::sleep(Duration::from_millis(100));
        assert!(!done.exists());
        drop(held);
        wait_for(&done);
        assert_eq!(std::fs::read_to_string(&done).unwrap(), format!("{WAIT_ARG}\n"));
        assert!(start_helper(&dir.join("없음")).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// 앱 묶음이 아니면(개발 빌드) 여기서 켜지 않고 tauri에 맡긴다.
    #[test]
    fn programs_outside_a_bundle_are_left_to_tauri() {
        assert!(!relaunch(Path::new("/usr/bin/bitgeul")));
        assert!(!open_bundle(Path::new("/usr/bin/bitgeul")));
    }
}
