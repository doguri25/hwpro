//! 받은 파일을 까는 일. 갈래([`Target`])마다 길이 다르다. 바깥 프로그램은 [`CmdRunner`]로만 부른다(셸을 거치지 않는다).
//!
//! 어느 갈래든 깔기 바로 앞에 파일을 다시 읽어 크기와 SHA-256을 본다. 다르면 아무것도 하지 않고 `UPDATE_REJECTED`.
//!
//! **우분투**: `pkexec /usr/bin/apt-get … install <받은 deb>`. 관리자 권한은 이 한 줄에만 쓴다. 암호 창을 닫으면(끝 코드 126)
//! `UPDATE_CANCELLED`. 받은 파일은 사용자 폴더에 있으므로, 같은 사용자로 도는 나쁜 프로그램이 확인과 설치 사이에 파일을
//! 바꿔치기하는 것까지는 막지 못한다(알려진 한계).
//!
//! **맥**: 지금 앱과 같은 폴더에 푼다(이름 바꾸기가 한 번에 되려면 같은 파일 시스템이어야 한다) → `codesign --verify`와
//! 식별자 확인 → `renamex_np(RENAME_SWAP)`로 한 번에 맞바꾼다. 맞바꾸기를 못 하는 파일 시스템이면 옛 앱을 옆으로 옮기고
//! 새 앱을 넣고, 넣지 못하면 옛 앱을 되돌린다. 되돌리기까지 실패하면 옛 앱이 든 폴더를 지우지 않는다.
//! 앱을 응용 프로그램 폴더로 옮기지 않고 열었으면(`AppTranslocation`, dmg 안 `/Volumes/`) 바꿀 수 없으므로 `UPDATE_MOVE_APP`.

use std::io;
use std::path::{Path, PathBuf};
use std::time::Duration;

use super::manifest::{FileEntry, APP_ID};
use crate::protocol::ErrorCode;
use crate::runner::CmdRunner;
use crate::stt::model::hash_file;

/// 설치된 판의 갈래. 묶을 때 `BITGEUL_UPDATE_TARGET`으로 넣는다.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Target {
    MacosArm64,
    Ubuntu2204Amd64,
    Ubuntu2404Amd64,
}

impl Target {
    pub fn parse(s: &str) -> Option<Target> {
        [Target::MacosArm64, Target::Ubuntu2204Amd64, Target::Ubuntu2404Amd64].into_iter().find(|t| t.name() == s)
    }

    /// 목록의 `files` 칸 이름.
    pub fn name(self) -> &'static str {
        match self {
            Target::MacosArm64 => "macos-arm64",
            Target::Ubuntu2204Amd64 => "ubuntu22.04-amd64",
            Target::Ubuntu2404Amd64 => "ubuntu24.04-amd64",
        }
    }

    pub fn is_macos(self) -> bool {
        self == Target::MacosArm64
    }

    /// 이 갈래가 깔 수 있는 파일 이름의 끝.
    pub fn suffix(self) -> &'static str {
        if self.is_macos() {
            ".app.tar.gz"
        } else {
            ".deb"
        }
    }
}

/// 깔 것 하나.
pub struct Install<'a> {
    pub target: Target,
    /// 지금 도는 실행 파일(맥에서 바꿀 앱 폴더를 여기서 거슬러 찾는다).
    pub exe: &'a Path,
    /// 받아 둔 파일(절대 경로).
    pub file: &'a Path,
    pub entry: &'a FileEntry,
    pub runner: &'a dyn CmdRunner,
}

/// 확인하고 깐다. 실패하면 지금 앱은 그대로다.
/// `UPDATE_REJECTED`면 부른 쪽이 받은 파일을 지운다.
pub fn install(job: &Install<'_>) -> Result<(), ErrorCode> {
    install_with(job, &SystemMover)
}

fn install_with(job: &Install<'_>, mover: &dyn Mover) -> Result<(), ErrorCode> {
    // 바꿀 수 없는 자리면 파일을 읽을 것도 없다.
    let bundle = if job.target.is_macos() { Some(app_bundle(job.exe)?) } else { None };
    if !matches_entry(job.file, job.entry, &|| false) {
        return Err(ErrorCode::UpdateRejected);
    }
    match bundle {
        Some(app) => install_app(job, &app, mover),
        None => install_deb(job),
    }
}

/// 파일의 크기와 SHA-256이 목록과 같은가. 읽지 못하거나 그만두면 거짓.
pub(super) fn matches_entry(file: &Path, entry: &FileEntry, cancelled: &dyn Fn() -> bool) -> bool {
    hash_file(file, cancelled).is_some_and(|(len, hex)| len == entry.bytes && hex == entry.sha256)
}

// ---- 우분투 ----

const PKEXEC: &str = "/usr/bin/pkexec";
/// `pkexec`: 사용자가 암호 창을 닫았다.
const PKEXEC_DISMISSED: i32 = 126;

fn install_deb(job: &Install<'_>) -> Result<(), ErrorCode> {
    // `apt-get`은 `/`로 시작하고 `.deb`로 끝나는 인자만 파일로 읽는다.
    let file = job.file.to_str().filter(|p| p.starts_with('/')).ok_or(ErrorCode::UpdateFailed)?;
    let args = ["/usr/bin/apt-get", "-y", "-q", "-o", "DPkg::Lock::Timeout=60", "install", file];
    let out = job.runner.run(PKEXEC, &args, &[]).map_err(|_| ErrorCode::UpdateFailed)?;
    match out.code {
        Some(0) => Ok(()),
        Some(PKEXEC_DISMISSED) => Err(ErrorCode::UpdateCancelled),
        code => {
            eprintln!("빛글: 업데이트 설치 실패(apt-get 끝 코드 {code:?})");
            Err(ErrorCode::UpdateFailed)
        }
    }
}

// ---- 맥 ----

/// 스테이징 폴더 이름의 앞부분(앱 폴더 옆, `.bitgeul-update-<pid>`).
const STAGE_PREFIX: &str = ".bitgeul-update-";
/// 이만큼 지난 스테이징 폴더는 꺼졌을 때 남은 것으로 본다.
const STALE_STAGE: Duration = Duration::from_secs(60 * 60);

/// `X.app/Contents/MacOS/<실행 파일>`에서 `X.app`. 앱 묶음 안의 것이 아니면 `None`.
pub fn bundle_of(exe: &Path) -> Option<PathBuf> {
    let macos = exe.parent().filter(|p| p.ends_with("Contents/MacOS"))?;
    let app = macos.parent()?.parent()?;
    (app.extension().is_some_and(|e| e == "app") && app.is_absolute()).then(|| app.to_path_buf())
}

/// 업데이트할 수 있는 자리의 앱 묶음. 옮기지 않고 연 앱이거나 앱 묶음이 아니면 `UPDATE_MOVE_APP`.
fn app_bundle(exe: &Path) -> Result<PathBuf, ErrorCode> {
    let translocated = exe.components().any(|c| c.as_os_str() == "AppTranslocation");
    if translocated || exe.starts_with("/Volumes") {
        return Err(ErrorCode::UpdateMoveApp);
    }
    bundle_of(exe).ok_or(ErrorCode::UpdateMoveApp)
}

/// 폴더 옮기기. 시험이 실패를 흉내 내려고 갈라 둔다.
trait Mover {
    /// 두 폴더를 한 번에 맞바꾼다. 못 하는 곳이면 오류(아무것도 바뀌지 않는다).
    fn swap(&self, a: &Path, b: &Path) -> io::Result<()>;
    fn rename(&self, from: &Path, to: &Path) -> io::Result<()>;
}

struct SystemMover;

impl Mover for SystemMover {
    #[cfg(target_os = "macos")]
    fn swap(&self, a: &Path, b: &Path) -> io::Result<()> {
        use std::os::unix::ffi::OsStrExt;
        let a = std::ffi::CString::new(a.as_os_str().as_bytes())?;
        let b = std::ffi::CString::new(b.as_os_str().as_bytes())?;
        // SAFETY: 둘 다 이 부름이 끝날 때까지 사는 NUL로 끝나는 문자열이다.
        match unsafe { libc::renamex_np(a.as_ptr(), b.as_ptr(), libc::RENAME_SWAP) } {
            0 => Ok(()),
            _ => Err(io::Error::last_os_error()),
        }
    }

    #[cfg(not(target_os = "macos"))]
    fn swap(&self, _: &Path, _: &Path) -> io::Result<()> {
        Err(io::ErrorKind::Unsupported.into())
    }

    fn rename(&self, from: &Path, to: &Path) -> io::Result<()> {
        std::fs::rename(from, to)
    }
}

/// 스테이징 폴더. 떨어질 때 통째로 지운다. `keep`이면(옛 앱을 되돌리지 못해 안에 들어 있으면) 지우지 않는다.
struct Stage {
    dir: PathBuf,
    keep: bool,
}

impl Stage {
    fn new(parent: &Path) -> Result<Stage, ErrorCode> {
        remove_stale_stages(parent);
        let dir = parent.join(format!("{STAGE_PREFIX}{}", std::process::id()));
        // 같은 번호의 남은 것(앞서 실패한 설치가 지우지 못한 것 등). 옛 앱이 든 것일 수 있으면 건드리지 않는다.
        if dir.join(OLD_APP).exists() {
            return Err(ErrorCode::UpdateFailed);
        }
        let _ = std::fs::remove_dir_all(&dir);
        let mut b = std::fs::DirBuilder::new();
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt;
            b.mode(0o700);
        }
        b.create(&dir).map_err(|e| match e.kind() {
            // dmg처럼 읽기 전용 자리에서 연 앱.
            io::ErrorKind::ReadOnlyFilesystem => ErrorCode::UpdateMoveApp,
            _ => ErrorCode::UpdateFailed,
        })?;
        Ok(Stage { dir, keep: false })
    }
}

impl Drop for Stage {
    fn drop(&mut self) {
        if !self.keep {
            let _ = std::fs::remove_dir_all(&self.dir);
        }
    }
}

/// 꺼졌을 때 남은 스테이징 폴더를 지운다. 지금 앱이 제자리에서 돌고 있으므로(여기까지 왔다) 안에 든 것은 쓰지 않는다.
/// 다른 사용자가 지금 까는 중일 수 있으므로 오래된 것만 지운다.
fn remove_stale_stages(parent: &Path) {
    let Ok(rd) = std::fs::read_dir(parent) else { return };
    for e in rd.flatten() {
        let name = e.file_name();
        let ours = name
            .to_str()
            .and_then(|n| n.strip_prefix(STAGE_PREFIX))
            .is_some_and(|pid| !pid.is_empty() && pid.bytes().all(|b| b.is_ascii_digit()));
        let old = || {
            let m = std::fs::symlink_metadata(e.path()).ok()?;
            Some(m.is_dir() && m.modified().ok()?.elapsed().ok()? > STALE_STAGE)
        };
        if ours && old() == Some(true) {
            let _ = std::fs::remove_dir_all(e.path());
        }
    }
}

const NEW_DIR: &str = "new";
const OLD_APP: &str = "old.app";

fn install_app(job: &Install<'_>, app: &Path, mover: &dyn Mover) -> Result<(), ErrorCode> {
    let parent = app.parent().ok_or(ErrorCode::UpdateFailed)?;
    if !is_real_dir(app) {
        return Err(ErrorCode::UpdateFailed);
    }
    let mut stage = Stage::new(parent)?;
    let new_dir = stage.dir.join(NEW_DIR);
    std::fs::create_dir(&new_dir).map_err(|_| ErrorCode::UpdateFailed)?;
    let (file, dir) = match (job.file.to_str(), new_dir.to_str()) {
        (Some(f), Some(d)) => (f, d),
        _ => return Err(ErrorCode::UpdateFailed),
    };
    // 앱 이름이 한글이다. 실행기가 넣는 `LANG=C`에서는 맥의 tar가 한글 이름을 풀지 못할 수 있어 UTF-8을 정해 준다.
    run_ok(job.runner, "/usr/bin/env", &["LC_ALL=en_US.UTF-8", "/usr/bin/tar", "-xzf", file, "-C", dir])
        .map_err(|_| ErrorCode::UpdateFailed)?;
    let fresh = only_app(&new_dir).ok_or(ErrorCode::UpdateRejected)?;
    let fresh_text = fresh.to_str().ok_or(ErrorCode::UpdateFailed)?;
    let requirement = format!("=identifier \"{APP_ID}\"");
    run_ok(job.runner, "/usr/bin/codesign", &["--verify", "--deep", "--strict", "-R", &requirement, fresh_text]).map_err(
        |ran| if ran { ErrorCode::UpdateRejected } else { ErrorCode::UpdateFailed },
    )?;
    if mover.swap(&fresh, app).is_ok() {
        return Ok(());
    }
    let old = stage.dir.join(OLD_APP);
    replace(&fresh, app, &old, mover).map_err(|lost| {
        // 옛 앱을 되돌리지 못했다. 이 폴더를 지우면 앱이 사라지므로 남긴다.
        stage.keep = lost;
        ErrorCode::UpdateFailed
    })
}

/// 0으로 끝나야 한다. 오류 값: 프로그램이 돌기는 했는가(돌았는데 0이 아니면 참).
fn run_ok(runner: &dyn CmdRunner, prog: &str, args: &[&str]) -> Result<(), bool> {
    match runner.run(prog, args, &[]) {
        Ok(out) if out.ok() => Ok(()),
        Ok(out) => {
            eprintln!("빛글: 업데이트 설치: {prog} 끝 코드 {:?}", out.code);
            Err(out.code.is_some())
        }
        Err(_) => Err(false),
    }
}

/// 두 번 이름 바꾸기: 옛 앱을 옆(`old`)으로 → 새 앱을 그 자리로. 두 번째가 안 되면 옛 앱을 되돌린다.
/// 오류 값: 옛 앱이 제자리에 없고 `old`에 남아 있는가.
fn replace(fresh: &Path, app: &Path, old: &Path, mover: &dyn Mover) -> Result<(), bool> {
    mover.rename(app, old).map_err(|_| false)?;
    if mover.rename(fresh, app).is_ok() {
        return Ok(());
    }
    for _ in 0..5 {
        if mover.rename(old, app).is_ok() {
            return Err(false);
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    eprintln!("빛글: 업데이트에 실패한 뒤 앱을 제자리로 되돌리지 못함");
    Err(true)
}

/// 링크가 아닌 폴더인가.
fn is_real_dir(p: &Path) -> bool {
    std::fs::symlink_metadata(p).is_ok_and(|m| m.is_dir())
}

/// 푼 것의 맨 위에는 앱 묶음 하나만 있어야 한다(맥이 덧붙이는 `._*`는 본체가 아니므로 보지 않는다).
fn only_app(dir: &Path) -> Option<PathBuf> {
    let mut found = None;
    for e in std::fs::read_dir(dir).ok()? {
        let p = e.ok()?.path();
        if p.file_name().is_some_and(|n| n.as_encoded_bytes().starts_with(b"._")) {
            continue;
        }
        if found.is_some() || p.extension().is_none_or(|x| x != "app") || !is_real_dir(&p) {
            return None;
        }
        found = Some(p);
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::runner::{FakeRunner, RunCall, RunOut};
    use sha2::{Digest, Sha256};
    use std::sync::Mutex;

    fn out(code: i32) -> RunOut {
        RunOut { code: Some(code), ..RunOut::default() }
    }

    fn entry(bytes: &[u8], name: &str) -> FileEntry {
        let sha256 = Sha256::digest(bytes).iter().map(|b| format!("{b:02x}")).collect();
        FileEntry { name: name.into(), bytes: bytes.len() as u64, sha256 }
    }

    #[test]
    fn targets() {
        for t in ["macos-arm64", "ubuntu22.04-amd64", "ubuntu24.04-amd64"] {
            assert_eq!(Target::parse(t).unwrap().name(), t);
        }
        assert_eq!(Target::parse(""), None);
        assert_eq!(Target::parse("macos-x64"), None);
    }

    // ---- 우분투 ----

    fn deb(runner: &FakeRunner, on_disk: &[u8], listed: &[u8]) -> (Result<(), ErrorCode>, String) {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("bitgeul_1.deb");
        std::fs::write(&file, on_disk).unwrap();
        let e = entry(listed, "bitgeul_1.deb");
        let job = Install { target: Target::Ubuntu2404Amd64, exe: Path::new("/usr/bin/bitgeul"), file: &file, entry: &e, runner };
        (install(&job), file.to_str().unwrap().to_owned())
    }

    #[test]
    fn deb_goes_through_pkexec_apt_get() {
        let r = FakeRunner::new(vec![("/usr/bin/pkexec", out(0))]);
        let (res, file) = deb(&r, b"deb", b"deb");
        assert_eq!(res, Ok(()));
        let args = ["/usr/bin/apt-get", "-y", "-q", "-o", "DPkg::Lock::Timeout=60", "install", &file];
        let want = RunCall { prog: "/usr/bin/pkexec".into(), args: args.map(str::to_owned).to_vec(), env_keep: vec![] };
        assert_eq!(r.calls(), [want]);
    }

    #[test]
    fn deb_failures_map_to_codes() {
        for (code, want) in [(126, ErrorCode::UpdateCancelled), (127, ErrorCode::UpdateFailed), (100, ErrorCode::UpdateFailed)] {
            let r = FakeRunner::new(vec![("/usr/bin/pkexec", out(code))]);
            assert_eq!(deb(&r, b"deb", b"deb").0, Err(want), "{code}");
        }
        // pkexec이 없는 기계.
        assert_eq!(deb(&FakeRunner::default(), b"deb", b"deb").0, Err(ErrorCode::UpdateFailed));
    }

    #[test]
    fn changed_file_is_never_installed() {
        for on_disk in [&b"dex"[..], b"de", b""] {
            let r = FakeRunner::new(vec![("/usr/bin/pkexec", out(0))]);
            assert_eq!(deb(&r, on_disk, b"deb").0, Err(ErrorCode::UpdateRejected));
            assert!(r.calls().is_empty(), "바깥 프로그램을 부르지 않는다");
        }
    }

    // ---- 맥 ----

    #[test]
    fn app_bundle_is_found_from_the_executable() {
        let ok = app_bundle(Path::new("/Applications/빛글.app/Contents/MacOS/bitgeul"));
        assert_eq!(ok, Ok(PathBuf::from("/Applications/빛글.app")));
        for bad in [
            "/private/var/folders/x/T/AppTranslocation/1-2/d/빛글.app/Contents/MacOS/bitgeul",
            "/Volumes/빛글/빛글.app/Contents/MacOS/bitgeul",
            "/usr/local/bin/bitgeul",
            "/Applications/빛글/Contents/MacOS/bitgeul",
            "빛글.app/Contents/MacOS/bitgeul",
        ] {
            assert_eq!(app_bundle(Path::new(bad)), Err(ErrorCode::UpdateMoveApp), "{bad}");
        }
    }

    /// 앱 하나가 깔린 폴더. 실행 파일 글이 판을 나타낸다.
    struct Mac {
        dir: tempfile::TempDir,
        app: PathBuf,
        exe: PathBuf,
        file: PathBuf,
        entry: FileEntry,
    }

    fn make_app(app: &Path, text: &str) {
        std::fs::create_dir_all(app.join("Contents/MacOS")).unwrap();
        std::fs::write(app.join("Contents/MacOS/bitgeul"), text).unwrap();
    }

    /// 새 앱을 진짜 `/usr/bin/tar`로 묶는다. `extra`가 있으면 맨 위에 그 이름의 파일도 넣는다.
    fn mac(new_name: &str, extra: Option<&str>) -> Mac {
        let dir = tempfile::tempdir().unwrap();
        let app = dir.path().join("Applications/빛글.app");
        make_app(&app, "옛 판");
        let src = dir.path().join("src");
        make_app(&src.join(new_name), "새 판");
        let file = dir.path().join("new.app.tar.gz");
        let mut tar = std::process::Command::new("/usr/bin/tar");
        tar.arg("-czf").arg(&file).arg("-C").arg(&src).arg(new_name);
        if let Some(name) = extra {
            std::fs::write(src.join(name), b"x").unwrap();
            tar.arg(name);
        }
        assert!(tar.status().unwrap().success());
        let entry = entry(&std::fs::read(&file).unwrap(), "new.app.tar.gz");
        Mac { exe: app.join("Contents/MacOS/bitgeul"), app, file, entry, dir }
    }

    impl Mac {
        fn run(&self, runner: &dyn CmdRunner, mover: &dyn Mover) -> Result<(), ErrorCode> {
            let job = Install { target: Target::MacosArm64, exe: &self.exe, file: &self.file, entry: &self.entry, runner };
            install_with(&job, mover)
        }

        fn installed(&self) -> String {
            std::fs::read_to_string(&self.exe).unwrap_or_else(|_| "앱이 없다".into())
        }

        /// 응용 프로그램 폴더에 남은 이름들.
        fn names(&self) -> Vec<String> {
            let rd = std::fs::read_dir(self.dir.path().join("Applications")).unwrap();
            rd.map(|e| e.unwrap().file_name().into_string().unwrap()).collect()
        }
    }

    /// tar는 진짜로 돌리고 codesign은 정해 둔 끝 코드를 준다.
    struct MacRunner {
        codesign: Result<RunOut, ErrorCode>,
        calls: Mutex<Vec<Vec<String>>>,
    }

    impl MacRunner {
        fn new(codesign: Result<RunOut, ErrorCode>) -> Self {
            MacRunner { codesign, calls: Mutex::default() }
        }
    }

    impl CmdRunner for MacRunner {
        fn run(&self, prog: &str, args: &[&str], keep: &[&str]) -> Result<RunOut, ErrorCode> {
            self.calls.lock().unwrap().push([&[prog], args].concat().iter().map(|s| s.to_string()).collect());
            match prog {
                "/usr/bin/env" => crate::runner::SystemRunner.run(prog, args, keep),
                "/usr/bin/codesign" => self.codesign.clone(),
                _ => Err(ErrorCode::NotFound),
            }
        }
    }

    /// 정해 둔 차례의 이름 바꾸기를 실패시킨다. `swap`이 참이면 맞바꾸기를 흉내 낸다.
    #[derive(Default)]
    struct FakeMover {
        swap: bool,
        fail: Vec<usize>,
        n: Mutex<usize>,
    }

    impl Mover for FakeMover {
        fn swap(&self, a: &Path, b: &Path) -> io::Result<()> {
            if !self.swap {
                return Err(io::ErrorKind::Unsupported.into());
            }
            let t = a.with_extension("t");
            std::fs::rename(a, &t)?;
            std::fs::rename(b, a)?;
            std::fs::rename(&t, b)
        }

        fn rename(&self, from: &Path, to: &Path) -> io::Result<()> {
            let mut n = self.n.lock().unwrap();
            *n += 1;
            if self.fail.contains(&n) {
                return Err(io::ErrorKind::PermissionDenied.into());
            }
            std::fs::rename(from, to)
        }
    }

    #[test]
    fn mac_app_is_replaced_both_ways() {
        for swap in [true, false] {
            let m = mac("빛글.app", None);
            let r = MacRunner::new(Ok(out(0)));
            assert_eq!(m.run(&r, &FakeMover { swap, ..Default::default() }), Ok(()));
            assert_eq!(m.installed(), "새 판");
            assert_eq!(m.names(), ["빛글.app"], "스테이징이 남지 않는다");
            let calls = r.calls.lock().unwrap();
            assert_eq!(calls.len(), 2);
            assert_eq!(calls[0][..4], ["/usr/bin/env", "LC_ALL=en_US.UTF-8", "/usr/bin/tar", "-xzf"]);
            let sign = ["/usr/bin/codesign", "--verify", "--deep", "--strict", "-R", "=identifier \"kr.bitgeul.editor\""];
            assert_eq!(calls[1][..6], sign);
            // 맥의 tar는 한글 이름을 자모로 풀어 쓴다. 바꿔 넣은 앱의 이름은 원래대로다(위의 `names`).
            let decomposed = "/new/\u{1107}\u{1175}\u{11be}\u{1100}\u{1173}\u{11af}.app";
            assert!(["/new/빛글.app", decomposed].iter().any(|n| calls[1][6].ends_with(n)), "{:?}", calls[1][6]);
        }
    }

    /// 사용자가 앱 이름을 바꿔 두었으면 그 이름 그대로 바꾼다. 이 기계의 실제 이름 바꾸기로 본다.
    #[test]
    fn mac_keeps_the_name_the_user_gave() {
        let mut m = mac("빛글.app", None);
        let renamed = m.app.with_file_name("내 빛글.app");
        std::fs::rename(&m.app, &renamed).unwrap();
        m.exe = renamed.join("Contents/MacOS/bitgeul");
        assert_eq!(m.run(&MacRunner::new(Ok(out(0))), &SystemMover), Ok(()));
        assert_eq!(m.installed(), "새 판");
        assert_eq!(m.names(), ["내 빛글.app"]);
    }

    /// 실패의 모든 갈래에서 옛 앱이 제자리에 있고 스테이징이 남지 않는다.
    #[test]
    fn mac_failures_leave_the_old_app() {
        let ok = || MacRunner::new(Ok(out(0)));
        let check = |m: &Mac, r: &dyn CmdRunner, mover: &FakeMover, want: ErrorCode, what: &str| {
            assert_eq!(m.run(r, mover), Err(want), "{what}");
            assert_eq!(m.installed(), "옛 판", "{what}");
            assert_eq!(m.names(), ["빛글.app"], "{what}");
        };
        let none = FakeMover::default();
        let m = mac("빛글.app", None);
        check(&m, &FakeRunner::default(), &none, ErrorCode::UpdateFailed, "tar가 없음");
        check(&m, &FakeRunner::new(vec![("/usr/bin/env", out(1))]), &none, ErrorCode::UpdateFailed, "tar 실패");
        check(&m, &FakeRunner::new(vec![("/usr/bin/env", out(0))]), &none, ErrorCode::UpdateRejected, "풀린 것이 없음");
        check(&m, &MacRunner::new(Ok(out(1))), &none, ErrorCode::UpdateRejected, "서명이 깨짐");
        check(&m, &MacRunner::new(Ok(out(3))), &none, ErrorCode::UpdateRejected, "다른 식별자");
        check(&m, &MacRunner::new(Err(ErrorCode::NotFound)), &none, ErrorCode::UpdateFailed, "codesign이 없음");
        let first = FakeMover { fail: vec![1], ..Default::default() };
        check(&m, &ok(), &first, ErrorCode::UpdateFailed, "옛 앱을 옮기지 못함");
        let second = FakeMover { fail: vec![2], ..Default::default() };
        check(&m, &ok(), &second, ErrorCode::UpdateFailed, "새 앱을 넣지 못해 되돌림");
        let twice = FakeMover { fail: vec![2, 3, 4], ..Default::default() };
        check(&m, &ok(), &twice, ErrorCode::UpdateFailed, "되돌리기를 다시 해서 됨");
        check(&mac("빛글.app", Some("덤.txt")), &ok(), &none, ErrorCode::UpdateRejected, "맨 위에 다른 것");
        check(&mac("빛글", None), &ok(), &none, ErrorCode::UpdateRejected, "앱 묶음이 아님");
        let mut changed = mac("빛글.app", None);
        changed.entry.bytes += 1;
        check(&changed, &ok(), &none, ErrorCode::UpdateRejected, "받은 파일이 바뀜");
        // 같은 파일로 다시 하면 된다.
        assert_eq!(m.run(&ok(), &FakeMover::default()), Ok(()));
        assert_eq!(m.installed(), "새 판");
    }

    /// 되돌리기까지 끝내 실패하면 옛 앱이 든 폴더를 지우지 않고, 다음 설치도 그것을 지우지 않는다.
    #[test]
    fn mac_old_app_is_never_deleted_when_it_cannot_be_put_back() {
        let m = mac("빛글.app", None);
        let stuck = FakeMover { fail: (2..=20).collect(), ..Default::default() };
        assert_eq!(m.run(&MacRunner::new(Ok(out(0))), &stuck), Err(ErrorCode::UpdateFailed));
        let names = m.names();
        assert_eq!(names.len(), 1);
        let kept = m.app.with_file_name(&names[0]).join(OLD_APP).join("Contents/MacOS/bitgeul");
        assert_eq!(std::fs::read_to_string(&kept).unwrap(), "옛 판");
        make_app(&m.app, "손으로 다시 깐 판");
        assert_eq!(m.run(&MacRunner::new(Ok(out(0))), &FakeMover::default()), Err(ErrorCode::UpdateFailed));
        assert!(kept.exists());
        assert_eq!(m.installed(), "손으로 다시 깐 판");
    }

    #[cfg(unix)]
    #[test]
    fn mac_linked_app_folder_is_left_alone() {
        let mut m = mac("빛글.app", None);
        let link = m.app.with_file_name("링크.app");
        std::os::unix::fs::symlink(&m.app, &link).unwrap();
        m.exe = link.join("Contents/MacOS/bitgeul");
        assert_eq!(m.run(&MacRunner::new(Ok(out(0))), &FakeMover::default()), Err(ErrorCode::UpdateFailed));
        assert_eq!(m.installed(), "옛 판");
    }
}
