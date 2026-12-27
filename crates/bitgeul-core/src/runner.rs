//! 바깥 프로그램 실행 자리(인쇄의 `lpstat`·`lp` 따위). 첫 바퀴 P0이 틀만 판다.
//!
//! - 셸을 거치지 않는다(`sh -c` 금지). 프로그램 이름과 인자를 따로 넘겨 인자 안의 글자가 명령으로 읽히지 않는다.
//! - 자식 환경은 비우고 `PATH`(부모 값)와 `LANG=C`만 둔다(인쇄 명령에는 빈 `SOFTWARE`도). 더 넘길 이름은 `env_keep`으로
//!   하나씩 받는다.
//! - 표준 입력은 비운다(`null`). `run`에는 시간 제한이 없다. 답하지 않을 수 있는 것은 [`CmdRunner::run_within`]으로 부른다.
//!   비밀 하나를 표준 입력으로 주는 것만 따로 있고([`CmdRunner::hand`]) 이것에도 시간 제한이 있다.
//! - 시험은 `FakeRunner`(정해 둔 답을 차례로 주고 부른 것을 적는다)를 쓴다.

use std::io::{self, Read, Write};
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::mpsc::Receiver;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use crate::protocol::ErrorCode;

/// 실행 결과. `code`는 신호로 끝났으면 `None`. 출력은 UTF-8로 읽고 깨진 바이트는 대체 글자로 바꾼다.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct RunOut {
    pub code: Option<i32>,
    pub stdout: String,
    pub stderr: String,
}

impl RunOut {
    /// 0으로 끝났는가.
    pub fn ok(&self) -> bool {
        self.code == Some(0)
    }
}

/// 바깥 프로그램 실행기. 앱·개발 서버는 `SystemRunner`, 시험은 `FakeRunner`.
pub trait CmdRunner: Send + Sync {
    /// `prog`를 `args`로 실행하고 끝나기를 기다린다. `env_keep`: `PATH`·`LANG` 밖에 부모에서 넘길 환경 변수 이름.
    /// 프로그램이 없으면 `NOT_FOUND`, 띄우지 못했으면 `READ_FAILED`(부르는 기능이 자기 코드로 바꾼다).
    /// 0이 아닌 종료 코드는 오류가 아니라 `RunOut.code`로 돌려준다.
    fn run(&self, prog: &str, args: &[&str], env_keep: &[&str]) -> Result<RunOut, ErrorCode>;

    /// `run`과 같되 `limit` 안에 끝나지 않으면 그 자식만 끄고 거둔 뒤 `None`. 기본은 한도 없이 `run`(시험용 실행기).
    fn run_within(&self, prog: &str, args: &[&str], env_keep: &[&str], limit: Duration) -> Result<Option<RunOut>, ErrorCode> {
        let _ = limit;
        self.run(prog, args, env_keep).map(Some)
    }

    /// 창을 띄우는 프로그램(파일 관리자 따위)을 부른다. 환경은 `run`과 같은 규칙. 출력은 받지 않는다(띄운 창이 쥐고 있어도 막히지
    /// 않게). `limit` 안에 끝났으면 0인지가 답이고, 아직 돌고 있으면 띄운 것으로 보고 참(끄지 않는다).
    fn launch(&self, prog: &str, args: &[&str], env_keep: &[&str], limit: Duration) -> Result<bool, ErrorCode> {
        let _ = limit;
        self.run(prog, args, env_keep).map(|o| o.ok())
    }

    /// 비밀 하나를 `prog`의 **표준 입력으로만** 넘긴다(인자·환경 변수에 두지 않는다. 환경은 `run`과 같은 규칙).
    ///
    /// `prog`가 표준 출력의 첫 줄에 `ready`를 쓰면 `give`를 한 번 부르고 입력을 닫은 뒤 끝나기를 기다린다. 다른 말을 하거나
    /// 말하기 전에 끝나거나 `limit` 안에 말하지 않으면 `give`를 부르지 않는다. 준 뒤에도 `limit` 안에 끝나야 한다. 넘으면 끈다.
    /// 0으로 끝났으면 참. 띄우지 못했으면 `run`과 같은 오류. 돌려줄 때 `prog`는 이미 끝나 있다.
    fn hand(
        &self,
        prog: &str,
        args: &[&str],
        env_keep: &[&str],
        ready: &str,
        limit: Duration,
        give: &mut dyn FnMut(&mut dyn Write) -> io::Result<()>,
    ) -> Result<bool, ErrorCode> {
        let _ = (prog, args, env_keep, ready, limit, give);
        Err(ErrorCode::NotFound)
    }
}

/// 실제 프로그램을 띄우는 실행기.
#[derive(Debug, Default, Clone, Copy)]
pub struct SystemRunner;

impl SystemRunner {
    /// 환경을 비우고 `PATH`·`LANG=C`와 `env_keep`만 넣은 명령. 표준 입력은 비어 있다.
    fn command(prog: &str, args: &[&str], env_keep: &[&str]) -> Command {
        let mut cmd = Command::new(prog);
        cmd.args(args).env_clear().stdin(Stdio::null());
        if let Some(path) = std::env::var_os("PATH") {
            cmd.env("PATH", path);
        }
        cmd.env("LANG", "C");
        // 맥의 CUPS는 `SOFTWARE`가 없으면 `LANG`을 보지 않고 시스템 언어로 답한다(cups/language.c). 빈 값이면 된다.
        if matches!(prog, "lpstat" | "lpoptions" | "lp") {
            cmd.env("SOFTWARE", "");
        }
        for name in env_keep {
            // `LANG`은 달라고 하면 부모 값을 넘긴다(창을 띄우는 프로그램이 한국어로 뜨게).
            if *name == "PATH" {
                continue;
            }
            if let Some(v) = std::env::var_os(name) {
                cmd.env(name, v);
            }
        }
        cmd
    }
}

/// 띄우지 못한 까닭.
fn not_started(e: io::Error) -> ErrorCode {
    match e.kind() {
        io::ErrorKind::NotFound => ErrorCode::NotFound,
        _ => ErrorCode::ReadFailed,
    }
}

/// `from`을 따로 읽어 모은다(받는 쪽이 쓰다가 막히지 않게). 다 읽으면 알린다. 손자가 파이프를 쥐고 있으면 끝나지 않으므로
/// 읽는 스레드는 기다려 거두지 않는다.
fn collect(from: Option<impl Read + Send + 'static>) -> (Arc<Mutex<Vec<u8>>>, Receiver<()>) {
    let got = Arc::new(Mutex::new(Vec::new()));
    let (tx, rx) = std::sync::mpsc::channel();
    let into = got.clone();
    std::thread::spawn(move || {
        let Some(mut from) = from else { return };
        let mut chunk = [0u8; 8192];
        loop {
            match from.read(&mut chunk) {
                Ok(0) => break,
                Ok(n) => into.lock().unwrap_or_else(|e| e.into_inner()).extend_from_slice(&chunk[..n]),
                Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
                Err(_) => break,
            }
        }
        let _ = tx.send(());
    });
    (got, rx)
}

/// `out`의 첫 줄이 `ready`인지 `limit` 안에 본다. 그 뒤의 출력은 버린다(받는 쪽이 쓰다가 막히지 않게 끝까지 읽는다).
fn says_ready(out: impl Read + Send + 'static, ready: &str, limit: Duration) -> bool {
    let want = format!("{ready}\n").into_bytes();
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let mut out = out;
        let mut first = vec![0u8; want.len()];
        let _ = tx.send(out.read_exact(&mut first).is_ok() && first == want);
        let _ = io::copy(&mut out, &mut io::sink());
    });
    rx.recv_timeout(limit).unwrap_or(false)
}

/// `limit` 안에 스스로 끝났으면 그 상태.
fn wait_within(child: &mut Child, limit: Duration) -> Option<ExitStatus> {
    let deadline = Instant::now() + limit;
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return Some(status),
            Ok(None) if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(10)),
            _ => return None,
        }
    }
}

impl CmdRunner for SystemRunner {
    fn run(&self, prog: &str, args: &[&str], env_keep: &[&str]) -> Result<RunOut, ErrorCode> {
        let out = Self::command(prog, args, env_keep).output().map_err(not_started)?;
        Ok(RunOut {
            code: out.status.code(),
            stdout: String::from_utf8_lossy(&out.stdout).into_owned(),
            stderr: String::from_utf8_lossy(&out.stderr).into_owned(),
        })
    }

    fn run_within(&self, prog: &str, args: &[&str], env_keep: &[&str], limit: Duration) -> Result<Option<RunOut>, ErrorCode> {
        let deadline = Instant::now() + limit;
        let mut cmd = Self::command(prog, args, env_keep);
        cmd.stdout(Stdio::piped()).stderr(Stdio::piped());
        let mut child = cmd.spawn().map_err(not_started)?;
        let (stdout, stdout_done) = collect(child.stdout.take());
        let (stderr, stderr_done) = collect(child.stderr.take());
        let Some(status) = wait_within(&mut child, limit) else {
            let _ = child.kill();
            let _ = child.wait();
            return Ok(None);
        };
        // 끝난 자식의 남은 출력을 마저 받는다(남은 한도, 적어도 0.2초).
        let grace = Instant::now() + Duration::from_millis(200);
        for done in [stdout_done, stderr_done] {
            let _ = done.recv_timeout(deadline.max(grace).saturating_duration_since(Instant::now()));
        }
        let text = |b: Arc<Mutex<Vec<u8>>>| String::from_utf8_lossy(&b.lock().unwrap_or_else(|e| e.into_inner())).into_owned();
        Ok(Some(RunOut { code: status.code(), stdout: text(stdout), stderr: text(stderr) }))
    }

    fn launch(&self, prog: &str, args: &[&str], env_keep: &[&str], limit: Duration) -> Result<bool, ErrorCode> {
        let mut cmd = Self::command(prog, args, env_keep);
        cmd.stdout(Stdio::null()).stderr(Stdio::null());
        let mut child = cmd.spawn().map_err(not_started)?;
        match wait_within(&mut child, limit) {
            Some(status) => Ok(status.success()),
            None => {
                // 끝나면 거둔다(좀비를 남기지 않게).
                std::thread::spawn(move || child.wait());
                Ok(true)
            }
        }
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
        let mut cmd = Self::command(prog, args, env_keep);
        cmd.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null());
        let mut child = cmd.spawn().map_err(not_started)?;
        let given = match (child.stdin.take(), child.stdout.take()) {
            // `to`는 여기서 떨어져 닫힌다.
            (Some(mut to), Some(out)) => says_ready(out, ready, limit) && give(&mut to).is_ok(),
            _ => false,
        };
        let status = if given { wait_within(&mut child, limit) } else { None };
        // 이미 끝났으면 아무 일도 하지 않는다.
        let _ = child.kill();
        let _ = child.wait();
        Ok(status.is_some_and(|s| s.success()))
    }
}

#[cfg(test)]
mod env_tests {
    use super::*;

    fn env_of(prog: &str) -> Vec<(String, Option<String>)> {
        let cmd = SystemRunner::command(prog, &[], &[]);
        cmd.get_envs().map(|(k, v)| (k.to_string_lossy().into_owned(), v.map(|v| v.to_string_lossy().into_owned()))).collect()
    }

    /// 맥의 CUPS는 `SOFTWARE`가 없으면 `LANG`을 보지 않고 시스템 언어로 답한다. 인쇄 명령에만 빈 값을 둔다.
    #[test]
    fn print_commands_get_an_empty_software_beside_lang_c() {
        let software = ("SOFTWARE".to_string(), Some(String::new()));
        let lang = ("LANG".to_string(), Some("C".to_string()));
        for prog in ["lpstat", "lpoptions", "lp"] {
            let env = env_of(prog);
            assert!(env.contains(&software) && env.contains(&lang), "{prog}: {env:?}");
        }
        assert!(env_of("xdg-open").iter().all(|(k, _)| k != "SOFTWARE"));
    }
}

/// 시험용 부름 기록 하나.
#[cfg(any(test, feature = "testkit"))]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunCall {
    pub prog: String,
    pub args: Vec<String>,
    pub env_keep: Vec<String>,
}

/// 시험용 실행기. `script`의 답을 앞에서부터 하나씩 준다. 부른 프로그램 이름이 다음 답의 이름과 다르면 `BAD_ARGS`,
/// 답이 다 떨어졌으면 `NOT_FOUND`(프로그램이 없는 것처럼). 부른 것은 모두 `calls()`에 남는다.
#[cfg(any(test, feature = "testkit"))]
#[derive(Debug, Default)]
pub struct FakeRunner {
    script: std::sync::Mutex<std::collections::VecDeque<(String, Result<RunOut, ErrorCode>)>>,
    calls: std::sync::Mutex<Vec<RunCall>>,
}

#[cfg(any(test, feature = "testkit"))]
impl FakeRunner {
    pub fn new(script: Vec<(&str, RunOut)>) -> Self {
        let r = Self::default();
        for (prog, out) in script {
            r.push(prog, Ok(out));
        }
        r
    }

    /// 답 하나를 뒤에 더한다(오류 답도 된다).
    pub fn push(&self, prog: &str, out: Result<RunOut, ErrorCode>) {
        self.script.lock().unwrap().push_back((prog.to_owned(), out));
    }

    /// 지금까지 부른 것(차례대로).
    pub fn calls(&self) -> Vec<RunCall> {
        self.calls.lock().unwrap().clone()
    }
}

#[cfg(any(test, feature = "testkit"))]
impl CmdRunner for FakeRunner {
    fn run(&self, prog: &str, args: &[&str], env_keep: &[&str]) -> Result<RunOut, ErrorCode> {
        self.calls.lock().unwrap().push(RunCall {
            prog: prog.to_owned(),
            args: args.iter().map(|s| (*s).to_owned()).collect(),
            env_keep: env_keep.iter().map(|s| (*s).to_owned()).collect(),
        });
        let mut script = self.script.lock().unwrap();
        match script.front() {
            None => Err(ErrorCode::NotFound),
            Some((p, _)) if p != prog => Err(ErrorCode::BadArgs),
            Some(_) => script.pop_front().map(|(_, out)| out).unwrap_or(Err(ErrorCode::NotFound)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fake_runner_records_calls() {
        let r = FakeRunner::new(vec![
            ("lpstat", RunOut { code: Some(0), stdout: "printer a is idle.\n".into(), stderr: String::new() }),
            ("lp", RunOut { code: Some(1), stdout: String::new(), stderr: "no".into() }),
        ]);
        let a = r.run("lpstat", &["-p", "-d"], &[]).unwrap();
        assert!(a.ok());
        assert_eq!(a.stdout, "printer a is idle.\n");
        // 이름이 다르면 답을 쓰지 않는다.
        assert_eq!(r.run("lpstat", &[], &[]), Err(ErrorCode::BadArgs));
        let b = r.run("lp", &["-d", "a b; rm -rf x", "f.pdf"], &["CUPS_SERVER"]).unwrap();
        assert!(!b.ok());
        assert_eq!(r.run("lp", &[], &[]), Err(ErrorCode::NotFound), "답이 다 떨어짐");
        let calls = r.calls();
        assert_eq!(calls.len(), 4);
        assert_eq!(calls[0], RunCall { prog: "lpstat".into(), args: vec!["-p".into(), "-d".into()], env_keep: vec![] });
        assert_eq!(calls[2].args, ["-d", "a b; rm -rf x", "f.pdf"], "인자는 낱낱이 그대로");
        assert_eq!(calls[2].env_keep, ["CUPS_SERVER"]);
    }

    /// 실제 실행기: 셸을 거치지 않고, 자식 환경에는 PATH와 LANG=C만 남는다.
    #[cfg(unix)]
    #[test]
    fn system_runner_clears_env_and_skips_shell() {
        let r = SystemRunner;
        let out = r.run("env", &[], &[]).unwrap();
        assert!(out.ok());
        let mut names: Vec<&str> = out.stdout.lines().filter_map(|l| l.split('=').next()).collect();
        names.sort_unstable();
        let mut want = vec!["LANG"];
        if std::env::var_os("PATH").is_some() {
            want.push("PATH");
        }
        want.sort_unstable();
        assert_eq!(names, want, "{}", out.stdout);
        assert!(out.stdout.lines().any(|l| l == "LANG=C"));
        // 셸 글자는 인자 그대로 간다(셸이 풀지 않는다).
        let echo = r.run("echo", &["$HOME;", "a|b"], &[]).unwrap();
        assert_eq!(echo.stdout, "$HOME; a|b\n");
        assert_eq!(r.run("bitgeul-no-such-program-xyz", &[], &[]), Err(ErrorCode::NotFound));
    }

    /// 띄우기: 끝난 것은 종료 코드를, 아직 도는 것은 띄운 것으로. 띄운 것은 끄지 않는다.
    #[cfg(unix)]
    #[test]
    fn launch_does_not_wait_for_a_window_to_close() {
        let limit = Duration::from_millis(300);
        let launch = |script: &str| SystemRunner.launch("/bin/sh", &["-c", script], &["LANG"], limit);
        assert_eq!(launch("exit 0"), Ok(true));
        assert_eq!(launch("exit 3"), Ok(false));
        assert_eq!(SystemRunner.launch("/no/such", &[], &[], limit), Err(ErrorCode::NotFound));
        let tmp = tempfile::tempdir().unwrap();
        let late = tmp.path().join("late");
        let started = Instant::now();
        assert_eq!(launch(&format!("sleep 1; echo x > {}", late.display())), Ok(true));
        assert!(started.elapsed() < Duration::from_secs(1));
        while !late.exists() {
            assert!(started.elapsed() < Duration::from_secs(20), "띄운 것을 껐다");
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    /// 한도 안에 끝나면 `run`과 같은 답, 넘으면 `None`이고 자식은 꺼져 거둬졌다.
    #[cfg(unix)]
    #[test]
    fn run_within_stops_what_hangs_and_leaves_no_child() {
        let limit = Duration::from_millis(300);
        let ok = SystemRunner.run_within("/bin/sh", &["-c", "echo out; echo err >&2; exit 3"], &[], Duration::from_secs(10));
        let ok = ok.unwrap().expect("한도 안");
        assert_eq!((ok.code, ok.stdout.as_str(), ok.stderr.as_str()), (Some(3), "out\n", "err\n"));
        assert_eq!(SystemRunner.run_within("/no/such", &[], &[], limit), Err(ErrorCode::NotFound));
        // 파이프에 담기는 양보다 많이 써도 막히지 않는다.
        let big = SystemRunner.run_within("/bin/sh", &["-c", "head -c 1000000 /dev/zero"], &[], Duration::from_secs(20));
        assert_eq!(big.unwrap().expect("한도 안").stdout.len(), 1_000_000);

        let tmp = tempfile::tempdir().unwrap();
        let pid_file = tmp.path().join("pid");
        let started = Instant::now();
        let script = format!("echo $$ > {}; exec sleep 30", pid_file.display());
        assert_eq!(SystemRunner.run_within("/bin/sh", &["-c", &script], &[], limit), Ok(None));
        assert!(started.elapsed() < Duration::from_secs(10), "{:?}", started.elapsed());
        let pid = std::fs::read_to_string(&pid_file).unwrap().trim().to_owned();
        // 좀비도 남지 않는다(거두지 않으면 `kill -0`이 성공한다).
        assert!(!SystemRunner.run("/bin/sh", &["-c", &format!("kill -0 {pid}")], &[]).unwrap().ok(), "자식이 남음: {pid}");

        // 손자가 출력을 쥐고 있어도 돌아온다(손자는 끄지 않는다).
        let started = Instant::now();
        assert_eq!(SystemRunner.run_within("/bin/sh", &["-c", "sleep 3; :"], &[], limit), Ok(None));
        assert!(started.elapsed() < Duration::from_secs(2), "{:?}", started.elapsed());
    }

    // ---- 비밀 넘기기 ----

    const FAKE: &str = "test-key-not-real";

    /// `/bin/sh` 글 하나를 받는 쪽으로 삼아 가짜 키를 넘긴다. `give`를 부른 수와 걸린 때도 준다.
    #[cfg(unix)]
    fn hand(script: &str, limit_ms: u64) -> (Result<bool, ErrorCode>, u32, Duration) {
        let started = std::time::Instant::now();
        let mut gave = 0;
        let got = SystemRunner.hand("/bin/sh", &["-c", script], &["HOME"], "READY", Duration::from_millis(limit_ms), &mut |to| {
            gave += 1;
            writeln!(to, "{FAKE}")
        });
        (got, gave, started.elapsed())
    }

    #[cfg(unix)]
    #[test]
    fn hand_gives_the_secret_only_on_stdin_and_only_when_ready() {
        // 받은 것이 맞고, 인자와 환경에는 없다.
        let ok = format!("echo READY; read k; rest=$(cat); [ \"$k\" = {FAKE} ] && [ -z \"$rest\" ] && ! env | grep -q not-real");
        let (got, gave, _) = hand(&ok, 10_000);
        assert_eq!((got, gave), (Ok(true), 1));
        for (script, gave) in [
            ("echo READY; read k; exit 3", 1),
            ("echo OTHER; read k; exit 0", 0),
            ("exit 0", 0),
        ] {
            let (got, n, _) = hand(script, 10_000);
            assert_eq!(n, gave, "{script}");
            assert_eq!(got, Ok(false), "{script}");
        }
        assert_eq!(SystemRunner.hand("/no/such", &[], &[], "READY", Duration::from_secs(1), &mut |_| panic!()), Err(ErrorCode::NotFound));
    }

    /// 준비됐다고 하지 않는 것, 받고 끝나지 않는 것은 한도에서 끈다. 돌아왔을 때는 이미 끝나 있다.
    #[cfg(unix)]
    #[test]
    fn hand_stops_what_hangs() {
        for (script, gave) in [("exec sleep 30", 0), ("echo READY; read k; exec sleep 30", 1)] {
            let (got, n, took) = hand(script, 300);
            assert_eq!((got, n), (Ok(false), gave), "{script}");
            assert!(took < Duration::from_secs(10), "{script}: {took:?}");
        }
        let tmp = tempfile::tempdir().unwrap();
        let late = tmp.path().join("late");
        let _ = hand(&format!("echo READY; read k; sleep 1; echo x > {}", late.display()), 200);
        std::thread::sleep(Duration::from_millis(1500));
        assert!(!late.exists(), "끈 뒤에는 아무 일도 하지 못한다");
    }

    /// 넘기는 쪽이 도중에 그만두면(지우지 못함 등) 입력만 닫힌다.
    #[cfg(unix)]
    #[test]
    fn hand_closes_stdin_when_the_giver_gives_up() {
        let got = SystemRunner.hand("/bin/sh", &["-c", "echo READY; read k && exit 0; exit 4"], &[], "READY", Duration::from_secs(10), &mut |_| {
            Err(io::ErrorKind::Other.into())
        });
        assert_eq!(got, Ok(false));
    }
}
