//! 기본 앱으로 쓸지 묻기·바꾸기·빼기(`defaults_*`)와 모두 제거. `cargo test -p bitgeul-core --all-features --test defaults`
//!
//! **이 기계의 진짜 기본 앱 설정은 바꾸지 않는다.** 가짜 실행기·가짜 운영체제와 임시 폴더만 쓴다. 진짜 `xdg-mime`을 쓰는
//! 시험은 설정 자리(`HOME`·`XDG_*`)를 임시 폴더로 바꾼 자식 프로세스에서만 돈다.
#![cfg(feature = "testkit")]

use std::collections::HashMap;
#[cfg(target_os = "linux")]
use std::path::Path;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use bitgeul_core::commands::{dispatch, Core};
use bitgeul_core::config::CoreConfig;
use bitgeul_core::defaults::{DefaultApps, DocKind, XdgDefaults};
use bitgeul_core::protocol::ErrorCode;
use bitgeul_core::runner::{FakeRunner, RunOut, SystemRunner};
use bitgeul_core::update::{fake_reset, UpdateConfig};
use serde_json::{json, Value};
use tempfile::TempDir;

/// 가짜 운영체제: 종류마다 기본 앱 이름 하나.
#[derive(Default)]
struct FakeOs {
    now: Mutex<HashMap<&'static str, String>>,
    unusable: bool,
    /// 바꾸기를 조용히 무시한다(사람이 맥의 물음에서 거절한 것처럼).
    refuses: Mutex<Option<DocKind>>,
    /// 되돌릴 앱이 없으면 사람이 해야 한다(맥).
    cannot_clear: bool,
    forgot: Mutex<u32>,
}

impl FakeOs {
    fn with(apps: &[(DocKind, &str)]) -> Self {
        let os = FakeOs::default();
        for (k, app) in apps {
            os.now.lock().unwrap().insert(k.ext(), (*app).to_owned());
        }
        os
    }

    fn app(&self, kind: DocKind) -> Option<String> {
        self.now.lock().unwrap().get(kind.ext()).cloned()
    }
}

impl DefaultApps for FakeOs {
    fn usable(&self) -> bool {
        !self.unusable
    }
    fn is_ours(&self, kind: DocKind) -> Result<bool, ErrorCode> {
        Ok(self.app(kind).as_deref() == Some("bitgeul"))
    }
    fn prior(&self, kind: DocKind) -> Result<Value, ErrorCode> {
        Ok(json!(self.app(kind)))
    }
    fn take(&self, kind: DocKind) -> Result<(), ErrorCode> {
        if *self.refuses.lock().unwrap() != Some(kind) {
            self.now.lock().unwrap().insert(kind.ext(), "bitgeul".into());
        }
        Ok(())
    }
    fn give_back(&self, kind: DocKind, prior: &Value) -> Result<bool, ErrorCode> {
        if !self.is_ours(kind)? {
            return Ok(true);
        }
        match prior.as_str() {
            Some(app) => {
                self.now.lock().unwrap().insert(kind.ext(), app.to_owned());
            }
            None if self.cannot_clear => return Ok(false),
            None => {
                self.now.lock().unwrap().remove(kind.ext());
            }
        }
        Ok(true)
    }
    fn forget(&self) -> Result<(), ErrorCode> {
        *self.forgot.lock().unwrap() += 1;
        Ok(())
    }
}

struct Env {
    _tmp: TempDir,
    data: PathBuf,
    core: Core,
}

fn env_with(os: Option<Arc<dyn DefaultApps>>, change: impl FnOnce(&mut CoreConfig)) -> Env {
    let tmp = tempfile::tempdir().unwrap();
    let data = tmp.path().join("app").join("data");
    let mut cfg = CoreConfig::new(data.clone());
    cfg.default_apps = os;
    cfg.temp_roots = Vec::new();
    change(&mut cfg);
    Env { core: Core::with_config(cfg), _tmp: tmp, data }
}

fn env(os: &Arc<FakeOs>) -> Env {
    env_with(Some(os.clone()), |_| {})
}

fn call(t: &Env, name: &str) -> Result<Value, ErrorCode> {
    dispatch(&t.core, name, json!({})).map_err(|e| e.code)
}

fn told(supported: bool, is_default: bool, can_undo: bool, ask: bool, manual: bool) -> Value {
    json!({ "supported": supported, "isDefault": is_default, "canUndo": can_undo, "ask": ask, "manual": manual })
}

#[test]
fn when_to_ask() {
    use DocKind::{Hwp, Hwpx};
    let office: &[(DocKind, &str)] = &[(Hwp, "office")];
    let both: &[(DocKind, &str)] = &[(Hwp, "bitgeul"), (Hwpx, "bitgeul")];
    let half: &[(DocKind, &str)] = &[(Hwpx, "bitgeul")];
    for (what, os, want) in [
        ("다른 앱", FakeOs::with(office), told(true, false, false, true, false)),
        ("아무것도 없음", FakeOs::with(&[]), told(true, false, false, true, false)),
        ("한 가지만 우리", FakeOs::with(half), told(true, false, false, true, false)),
        ("이미 기본 앱", FakeOs::with(both), told(true, true, false, false, false)),
        ("삼을 수 없는 자리", FakeOs { unusable: true, ..FakeOs::with(office) }, told(false, false, false, false, false)),
    ] {
        let os = Arc::new(os);
        assert_eq!(call(&env(&os), "defaults_status").unwrap(), want, "{what}");
    }
    // 운영체제를 다루는 것이 없는 실행(개발 서버).
    assert_eq!(call(&env_with(None, |_| {}), "defaults_status").unwrap(), told(false, false, false, false, false));
    // 업데이트할 수 없는 자리의 앱(맥의 dmg 안).
    let os = Arc::new(FakeOs::with(office));
    let t = env_with(Some(os), |cfg| cfg.update = Some(UpdateConfig::fake()));
    fake_reset(t.core.config(), false, true);
    assert_eq!(call(&t, "defaults_status").unwrap(), told(false, false, false, false, false));
    assert_eq!(call(&t, "defaults_set"), Err(ErrorCode::WriteFailed));
}

#[test]
fn asked_once_and_nothing_changes_without_a_yes() {
    let os = Arc::new(FakeOs::with(&[(DocKind::Hwp, "office")]));
    let t = env(&os);
    assert_eq!(call(&t, "defaults_asked").unwrap(), told(true, false, false, false, false));
    assert_eq!(call(&t, "defaults_status").unwrap()["ask"], false);
    assert_eq!(os.app(DocKind::Hwp).as_deref(), Some("office"));
    assert_eq!(os.app(DocKind::Hwpx), None);
    // 다시 켜도 묻지 않는다.
    let again = Core::with_config({
        let mut cfg = CoreConfig::new(t.data.clone());
        cfg.default_apps = Some(os.clone());
        cfg
    });
    assert_eq!(dispatch(&again, "defaults_status", json!({})).unwrap()["ask"], false);
    // 다른 설정 칸은 그대로다.
    dispatch(&again, "update_auto", json!({ "on": false })).unwrap();
    assert_eq!(dispatch(&again, "defaults_status", json!({})).unwrap()["ask"], false);
}

#[test]
fn set_then_undo_puts_back_what_was_there() {
    use DocKind::{Hwp, Hwpx};
    let os = Arc::new(FakeOs::with(&[(Hwp, "office")]));
    let t = env(&os);
    assert_eq!(call(&t, "defaults_set").unwrap(), told(true, true, true, false, false));
    // 두 번 눌러도 처음에 적은 것이 남는다.
    assert_eq!(call(&t, "defaults_set").unwrap(), told(true, true, true, false, false));
    assert_eq!(call(&t, "defaults_unset").unwrap(), told(true, false, false, false, false));
    assert_eq!(os.app(Hwp).as_deref(), Some("office"));
    assert_eq!(os.app(Hwpx), None);
    assert_eq!(*os.forgot.lock().unwrap(), 0, "빼기는 다른 흔적을 건드리지 않는다");
}

#[test]
fn undo_leaves_alone_what_the_person_changed_since() {
    let os = Arc::new(FakeOs::with(&[(DocKind::Hwp, "office")]));
    let t = env(&os);
    call(&t, "defaults_set").unwrap();
    os.now.lock().unwrap().insert("hwp", "viewer".into());
    assert_eq!(call(&t, "defaults_unset").unwrap(), told(true, false, false, false, false));
    assert_eq!(os.app(DocKind::Hwp).as_deref(), Some("viewer"));
}

#[test]
fn a_refused_change_is_an_error_and_can_still_be_undone() {
    let os = Arc::new(FakeOs::with(&[(DocKind::Hwp, "office")]));
    *os.refuses.lock().unwrap() = Some(DocKind::Hwpx);
    let t = env(&os);
    assert_eq!(call(&t, "defaults_set"), Err(ErrorCode::WriteFailed));
    assert_eq!(call(&t, "defaults_status").unwrap(), told(true, false, true, false, false));
    call(&t, "defaults_unset").unwrap();
    assert_eq!(os.app(DocKind::Hwp).as_deref(), Some("office"));
}

#[test]
fn without_a_former_app_the_person_is_told_to_do_it() {
    let os = Arc::new(FakeOs { cannot_clear: true, ..FakeOs::default() });
    let t = env(&os);
    call(&t, "defaults_set").unwrap();
    assert_eq!(call(&t, "defaults_unset").unwrap(), told(true, true, false, false, true));
}

#[test]
fn wipe_undoes_and_forgets() {
    let os = Arc::new(FakeOs::with(&[(DocKind::Hwp, "office")]));
    let t = env(&os);
    call(&t, "defaults_set").unwrap();
    assert_eq!(call(&t, "wipe_run").unwrap()["leftover"], 0);
    assert_eq!(os.app(DocKind::Hwp).as_deref(), Some("office"));
    assert_eq!(os.app(DocKind::Hwpx), None);
    assert_eq!(*os.forgot.lock().unwrap(), 1);
    assert!(!t.data.exists());
}

// ---- 우분투 ----

struct Xdg {
    tmp: TempDir,
    runner: Arc<FakeRunner>,
    apps: XdgDefaults,
}

fn xdg() -> Xdg {
    let tmp = tempfile::tempdir().unwrap();
    let runner = Arc::new(FakeRunner::default());
    let apps = XdgDefaults::new(runner.clone(), tmp.path().join("config"), tmp.path().join("data"), true);
    Xdg { runner, apps, tmp }
}

fn said(stdout: &str) -> RunOut {
    RunOut { code: Some(0), stdout: stdout.into(), stderr: String::new() }
}

#[test]
fn xdg_mime_is_called_with_fixed_arguments() {
    let t = xdg();
    t.runner.push("/usr/bin/xdg-mime", Ok(said("bitgeul.desktop\n")));
    t.runner.push("/usr/bin/xdg-mime", Ok(said("libreoffice-writer.desktop\n")));
    t.runner.push("/usr/bin/xdg-mime", Ok(said("")));
    assert_eq!(t.apps.is_ours(DocKind::Hwpx), Ok(true));
    assert_eq!(t.apps.is_ours(DocKind::Hwp), Ok(false));
    assert_eq!(t.apps.take(DocKind::Hwp), Ok(()));
    let calls = t.runner.calls();
    assert_eq!(calls[0].args, ["query", "default", "application/hwp+zip"]);
    assert_eq!(calls[1].args, ["query", "default", "application/x-hwp"]);
    assert_eq!(calls[2].args, ["default", "bitgeul.desktop", "application/x-hwp"]);
    for c in &calls {
        for name in ["HOME", "XDG_CONFIG_HOME", "XDG_DATA_HOME", "XDG_CURRENT_DESKTOP"] {
            assert!(c.env_keep.iter().any(|k| k == name), "{name}");
        }
    }
    // 프로그램이 없거나 실패하면 오류다.
    assert!(t.apps.is_ours(DocKind::Hwp).is_err());
    t.runner.push("/usr/bin/xdg-mime", Ok(RunOut { code: Some(2), ..RunOut::default() }));
    assert_eq!(t.apps.take(DocKind::Hwp), Err(ErrorCode::WriteFailed));
}

const OTHERS: &[u8] = b"# \xea\xb0\x80 \xec\xa3\xbc\xec\x84\x9d\n\n[Added Associations]\ntext/plain=gedit.desktop;\n\n[Default Applications]\ntext/plain=gedit.desktop\napplication/pdf = evince.desktop;\r\n";

fn list(t: &Xdg) -> PathBuf {
    let p = t.tmp.path().join("config/mimeapps.list");
    std::fs::create_dir_all(p.parent().unwrap()).unwrap();
    p
}

/// `xdg-mime default`가 하는 것과 같은 고침을 손으로 한 뒤 되돌리면 처음 바이트 그대로다.
#[test]
fn giving_back_restores_the_bytes() {
    let ours = "application/x-hwp=bitgeul.desktop\n";
    // (무엇, 바꾸기 전의 파일, 바꾼 뒤의 파일)
    type Case = (&'static str, Option<Vec<u8>>, Vec<u8>);
    let cases: [Case; 4] = [
        ("파일이 없었다", None, format!("\n[Default Applications]\n{ours}").into_bytes()),
        (
            "구역이 없었다",
            Some(b"# a\n[Added Associations]\nx/y=z.desktop;\n".to_vec()),
            format!("# a\n[Added Associations]\nx/y=z.desktop;\n\n[Default Applications]\n{ours}").into_bytes(),
        ),
        ("그 형식 줄이 없었다", Some(OTHERS.to_vec()), [OTHERS, ours.as_bytes()].concat()),
        (
            "다른 앱 줄이 있었다",
            Some([b"[Default Applications]\napplication/x-hwp=office.desktop;viewer.desktop;\n".as_slice(), b"a/b=c.desktop\n"].concat()),
            format!("[Default Applications]\n{ours}a/b=c.desktop\n").into_bytes(),
        ),
    ];
    for (what, before, after) in cases {
        let t = xdg();
        let p = list(&t);
        if let Some(b) = &before {
            std::fs::write(&p, b).unwrap();
        }
        let prior = t.apps.prior(DocKind::Hwp).unwrap();
        std::fs::write(&p, &after).unwrap();
        assert_eq!(t.apps.give_back(DocKind::Hwp, &prior), Ok(true), "{what}");
        assert_eq!(std::fs::read(&p).ok(), before, "{what}");
    }
}

#[test]
fn giving_back_leaves_a_later_choice() {
    let t = xdg();
    let p = list(&t);
    let now = b"[Default Applications]\napplication/x-hwp=viewer.desktop;bitgeul.desktop;\n";
    std::fs::write(&p, now).unwrap();
    assert_eq!(t.apps.give_back(DocKind::Hwp, &json!({ "value": "office.desktop", "section": true, "file": true })), Ok(true));
    assert_eq!(std::fs::read(&p).unwrap(), now);
}

#[test]
fn forgetting_removes_only_our_entries() {
    let t = xdg();
    let p = list(&t);
    let desk = p.with_file_name("ubuntu-mimeapps.list");
    let old = t.tmp.path().join("data/applications/mimeapps.list");
    std::fs::create_dir_all(old.parent().unwrap()).unwrap();
    let mixed = [
        OTHERS,
        b"application/x-hwp=bitgeul.desktop\nodt/x=bitgeul.desktop;office.desktop;\n[Removed Associations]\na/b=other-bitgeul.desktop;bitgeul.desktop.bak;\nc/d=a.desktop;bitgeul.desktop\r\n[Unknown]\ne/f=bitgeul.desktop\n".as_slice(),
    ]
    .concat();
    let want = [
        OTHERS,
        b"odt/x=office.desktop;\n[Removed Associations]\na/b=other-bitgeul.desktop;bitgeul.desktop.bak;\nc/d=a.desktop\r\n[Unknown]\ne/f=bitgeul.desktop\n".as_slice(),
    ]
    .concat();
    for f in [&p, &desk, &old] {
        std::fs::write(f, &mixed).unwrap();
    }
    assert_eq!(t.apps.forget(), Ok(()));
    for f in [&p, &desk, &old] {
        assert_eq!(String::from_utf8_lossy(&std::fs::read(f).unwrap()), String::from_utf8_lossy(&want), "{f:?}");
    }
    assert!(t.runner.calls().is_empty());
}

#[cfg(unix)]
#[test]
fn forgetting_follows_a_link_and_touches_nothing_without_our_entries() {
    let t = xdg();
    let p = list(&t);
    let real = t.tmp.path().join("dotfiles-mimeapps.list");
    std::fs::write(&real, b"[Default Applications]\nx/y=bitgeul.desktop\nz/w=a.desktop\n").unwrap();
    std::os::unix::fs::symlink(&real, &p).unwrap();
    t.apps.forget().unwrap();
    assert!(std::fs::symlink_metadata(&p).unwrap().file_type().is_symlink());
    assert_eq!(std::fs::read(&real).unwrap(), b"[Default Applications]\nz/w=a.desktop\n");
    let before = std::fs::metadata(&real).unwrap().modified().unwrap();
    t.apps.forget().unwrap();
    assert_eq!(std::fs::metadata(&real).unwrap().modified().unwrap(), before);
}

/// 진짜 `xdg-mime`: 설정 자리를 임시 폴더로 바꾼 자식 프로세스에서 넣고 묻고 뺀다. `xdg-mime`이 없으면 건너뛴다.
#[cfg(target_os = "linux")]
#[test]
fn real_xdg_mime_in_a_temporary_home() {
    if !Path::new("/usr/bin/xdg-mime").exists() {
        eprintln!("xdg-mime이 없어 건너뜀");
        return;
    }
    const CHILD: &str = "BITGEUL_TEST_XDG_HOME";
    let Some(home) = std::env::var_os(CHILD).map(PathBuf::from) else {
        let tmp = tempfile::tempdir().unwrap();
        let h = tmp.path();
        let out = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["real_xdg_mime_in_a_temporary_home", "--exact", "--nocapture"])
            .env_clear()
            .env("PATH", "/usr/bin:/bin")
            .env(CHILD, h)
            .env("HOME", h)
            .env("XDG_CONFIG_HOME", h.join("config"))
            .env("XDG_CONFIG_DIRS", h.join("etc"))
            .env("XDG_DATA_HOME", h.join("data"))
            .env("XDG_DATA_DIRS", h.join("share"))
            .output()
            .unwrap();
        assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stdout));
        assert!(String::from_utf8_lossy(&out.stdout).contains("1 passed"));
        return;
    };
    let apps_dir = home.join("data/applications");
    std::fs::create_dir_all(&apps_dir).unwrap();
    for name in ["bitgeul", "office"] {
        std::fs::write(apps_dir.join(format!("{name}.desktop")), format!("[Desktop Entry]\nType=Application\nName={name}\nExec=true %F\n")).unwrap();
    }
    let p = home.join("config/mimeapps.list");
    std::fs::create_dir_all(p.parent().unwrap()).unwrap();
    let before = b"# mine\n[Default Applications]\napplication/x-hwp=office.desktop\ntext/plain=office.desktop\n\n[Added Associations]\ntext/plain=office.desktop;\n";
    std::fs::write(&p, before).unwrap();
    let apps = XdgDefaults::new(Arc::new(SystemRunner), home.join("config"), home.join("data"), true);
    let priors: Vec<Value> = DocKind::ALL.iter().map(|&k| apps.prior(k).unwrap()).collect();
    for k in DocKind::ALL {
        assert_eq!(apps.is_ours(k), Ok(false), "{k:?}");
        apps.take(k).unwrap();
        assert_eq!(apps.is_ours(k), Ok(true), "{k:?}");
    }
    for (k, prior) in DocKind::ALL.iter().zip(&priors) {
        assert_eq!(apps.give_back(*k, prior), Ok(true));
        assert_eq!(apps.is_ours(*k), Ok(false), "{k:?}");
    }
    assert_eq!(String::from_utf8_lossy(&std::fs::read(&p).unwrap()), String::from_utf8_lossy(before));
}
