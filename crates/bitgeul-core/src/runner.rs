//! 바깥 프로그램 실행 자리(인쇄의 `lpstat`·`lp` 따위). 첫 바퀴 P0이 틀만 판다.
//!
//! - 셸을 거치지 않는다(`sh -c` 금지). 프로그램 이름과 인자를 따로 넘겨 인자 안의 글자가 명령으로 읽히지 않는다.
//! - 자식 환경은 비우고 `PATH`(부모 값)와 `LANG=C`만 둔다. 더 넘길 이름은 `env_keep`으로 하나씩 받는다.
//! - 표준 입력은 비운다(`null`). 시간 제한은 아직 없다(두 번째 바퀴).
//! - 시험은 `FakeRunner`(정해 둔 답을 차례로 주고 부른 것을 적는다)를 쓴다.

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
}

/// 실제 프로그램을 띄우는 실행기.
#[derive(Debug, Default, Clone, Copy)]
pub struct SystemRunner;

impl CmdRunner for SystemRunner {
    fn run(&self, prog: &str, args: &[&str], env_keep: &[&str]) -> Result<RunOut, ErrorCode> {
        let mut cmd = std::process::Command::new(prog);
        cmd.args(args).env_clear().stdin(std::process::Stdio::null());
        if let Some(path) = std::env::var_os("PATH") {
            cmd.env("PATH", path);
        }
        cmd.env("LANG", "C");
        for name in env_keep {
            if *name == "PATH" || *name == "LANG" {
                continue;
            }
            if let Some(v) = std::env::var_os(name) {
                cmd.env(name, v);
            }
        }
        let out = cmd.output().map_err(|e| match e.kind() {
            std::io::ErrorKind::NotFound => ErrorCode::NotFound,
            _ => ErrorCode::ReadFailed,
        })?;
        Ok(RunOut {
            code: out.status.code(),
            stdout: String::from_utf8_lossy(&out.stdout).into_owned(),
            stderr: String::from_utf8_lossy(&out.stderr).into_owned(),
        })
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
}
