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
#[cfg(target_os = "linux")]
use bitgeul_core::runner::SystemRunner;
use bitgeul_core::runner::{FakeRunner, RunOut};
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
    fn prior(&self, kind: DocKind) -> Result<Option<Value>, ErrorCode> {
        Ok(Some(json!(self.app(kind))))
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

/// `opens`: 지금 빛글로 열리는 종류. `manual`: 방금 뺐는데 사람이 시스템에서 바꿔야 하는 종류.
fn told(supported: bool, is_default: bool, can_undo: bool, ask: bool, opens: &[&str], manual: &[&str]) -> Value {
    json!({ "supported": supported, "isDefault": is_default, "canUndo": can_undo, "ask": ask, "opens": opens, "manual": manual })
}

const NONE: &[&str] = &[];
const HWP: &[&str] = &["hwp"];
const HWPX: &[&str] = &["hwpx"];
const BOTH: &[&str] = &["hwp", "hwpx"];

#[test]
fn when_to_ask() {
    use DocKind::{Hwp, Hwpx};
    let office: &[(DocKind, &str)] = &[(Hwp, "office")];
    let both: &[(DocKind, &str)] = &[(Hwp, "bitgeul"), (Hwpx, "bitgeul")];
    let half: &[(DocKind, &str)] = &[(Hwpx, "bitgeul")];
    for (what, os, want) in [
        ("다른 앱", FakeOs::with(office), told(true, false, false, true, NONE, NONE)),
        ("아무것도 없음", FakeOs::with(&[]), told(true, false, false, true, NONE, NONE)),
        ("한 가지만 우리", FakeOs::with(half), told(true, false, true, true, HWPX, NONE)),
        ("이미 기본 앱", FakeOs::with(both), told(true, true, true, false, BOTH, NONE)),
        ("삼을 수 없는 자리", FakeOs { unusable: true, ..FakeOs::with(office) }, told(false, false, false, false, NONE, NONE)),
    ] {
        let os = Arc::new(os);
        assert_eq!(call(&env(&os), "defaults_status").unwrap(), want, "{what}");
    }
    // 운영체제를 다루는 것이 없는 실행(개발 서버).
    assert_eq!(call(&env_with(None, |_| {}), "defaults_status").unwrap(), told(false, false, false, false, NONE, NONE));
    // 업데이트할 수 없는 자리의 앱(맥의 dmg 안).
    let os = Arc::new(FakeOs::with(office));
    let t = env_with(Some(os), |cfg| cfg.update = Some(UpdateConfig::fake()));
    fake_reset(t.core.config(), false, true);
    assert_eq!(call(&t, "defaults_status").unwrap(), told(false, false, false, false, NONE, NONE));
    assert_eq!(call(&t, "defaults_set"), Err(ErrorCode::WriteFailed));
}

#[test]
fn asked_once_and_nothing_changes_without_a_yes() {
    let os = Arc::new(FakeOs::with(&[(DocKind::Hwp, "office")]));
    let t = env(&os);
    assert_eq!(call(&t, "defaults_asked").unwrap(), told(true, false, false, false, NONE, NONE));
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
    assert_eq!(call(&t, "defaults_set").unwrap(), told(true, true, true, false, BOTH, NONE));
    // 두 번 눌러도 처음에 적은 것이 남는다.
    assert_eq!(call(&t, "defaults_set").unwrap(), told(true, true, true, false, BOTH, NONE));
    assert_eq!(call(&t, "defaults_unset").unwrap(), told(true, false, false, false, NONE, NONE));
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
    assert_eq!(call(&t, "defaults_unset").unwrap(), told(true, false, false, false, NONE, NONE));
    assert_eq!(os.app(DocKind::Hwp).as_deref(), Some("viewer"));
}

/// 8번(2번): 밖에서 바꾼 뒤 다시 켰으면, 되돌릴 곳은 방금 전의 앱이다.
#[test]
fn taking_it_again_remembers_the_latest_app() {
    for undo in ["defaults_unset", "wipe_run"] {
        let os = Arc::new(FakeOs::with(&[(DocKind::Hwp, "office")]));
        let t = env(&os);
        call(&t, "defaults_set").unwrap();
        os.now.lock().unwrap().insert("hwp", "viewer".into());
        call(&t, "defaults_set").unwrap();
        call(&t, undo).unwrap();
        assert_eq!(os.app(DocKind::Hwp).as_deref(), Some("viewer"), "{undo}");
    }
}

#[test]
fn a_refused_change_is_an_error_and_can_still_be_undone() {
    let os = Arc::new(FakeOs::with(&[(DocKind::Hwp, "office")]));
    *os.refuses.lock().unwrap() = Some(DocKind::Hwpx);
    let t = env(&os);
    assert_eq!(call(&t, "defaults_set"), Err(ErrorCode::WriteFailed));
    assert_eq!(call(&t, "defaults_status").unwrap(), told(true, false, true, false, HWP, NONE));
    call(&t, "defaults_unset").unwrap();
    assert_eq!(os.app(DocKind::Hwp).as_deref(), Some("office"));
}

#[test]
fn without_a_former_app_the_person_is_told_to_do_it() {
    let os = Arc::new(FakeOs { cannot_clear: true, ..FakeOs::default() });
    let t = env(&os);
    call(&t, "defaults_set").unwrap();
    assert_eq!(call(&t, "defaults_unset").unwrap(), told(true, true, true, false, BOTH, BOTH));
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
fn xdg_mime_only_answers_with_fixed_arguments() {
    let t = xdg();
    t.runner.push("/usr/bin/xdg-mime", Ok(said("bitgeul.desktop\n")));
    t.runner.push("/usr/bin/xdg-mime", Ok(said("libreoffice-writer.desktop\n")));
    assert_eq!(t.apps.is_ours(DocKind::Hwpx), Ok(true));
    assert_eq!(t.apps.is_ours(DocKind::Hwp), Ok(false));
    // 넣기는 프로그램을 부르지 않고 사용자 목록을 고친다(폴더도 만든다).
    assert_eq!(t.apps.take(DocKind::Hwp), Ok(()));
    assert_eq!(std::fs::read(t.tmp.path().join("config/mimeapps.list")).unwrap(), b"[Default Applications]\napplication/x-hwp=bitgeul.desktop\n");
    let calls = t.runner.calls();
    assert_eq!(calls.len(), 2);
    assert_eq!(calls[0].args, ["query", "default", "application/hwp+zip"]);
    assert_eq!(calls[1].args, ["query", "default", "application/x-hwp"]);
    for c in &calls {
        for name in ["HOME", "XDG_CONFIG_HOME", "XDG_DATA_HOME", "XDG_CURRENT_DESKTOP"] {
            assert!(c.env_keep.iter().any(|k| k == name), "{name}");
        }
    }
    // 프로그램이 실패하면 오류다.
    t.runner.push("/usr/bin/xdg-mime", Ok(RunOut { code: Some(2), ..RunOut::default() }));
    assert!(t.apps.is_ours(DocKind::Hwp).is_err());
}

const OTHERS: &[u8] = b"# \xea\xb0\x80 \xec\xa3\xbc\xec\x84\x9d\n\n[Added Associations]\ntext/plain=gedit.desktop;\n\n[Default Applications]\ntext/plain=gedit.desktop\napplication/pdf = evince.desktop;\r\n";

fn list(t: &Xdg) -> PathBuf {
    let p = t.tmp.path().join("config/mimeapps.list");
    std::fs::create_dir_all(p.parent().unwrap()).unwrap();
    p
}

/// 넣은 뒤 되돌리면 처음 바이트 그대로다.
#[test]
fn giving_back_restores_the_bytes() {
    let ours = "application/x-hwp=bitgeul.desktop\n";
    // (무엇, 바꾸기 전의 파일, 바꾼 뒤의 파일)
    type Case = (&'static str, Option<Vec<u8>>, Vec<u8>);
    let cases: [Case; 6] = [
        ("파일이 없었다", None, format!("[Default Applications]\n{ours}").into_bytes()),
        (
            "구역이 없었다",
            Some(b"# a\n[Added Associations]\nx/y=z.desktop;\n".to_vec()),
            format!("# a\n[Added Associations]\nx/y=z.desktop;\n\n[Default Applications]\n{ours}").into_bytes(),
        ),
        ("그 형식 줄이 없었다", Some(OTHERS.to_vec()), [OTHERS, ours.as_bytes()].concat()),
        (
            "구역 끝의 빈 줄과 다음 구역",
            Some(b"[Default Applications]\na/b=c.desktop\n\n[Added Associations]\n".to_vec()),
            format!("[Default Applications]\na/b=c.desktop\n{ours}\n[Added Associations]\n").into_bytes(),
        ),
        (
            "줄 바꿈 없이 끝났다",
            Some(b"[Default Applications]\na/b=c.desktop".to_vec()),
            format!("[Default Applications]\na/b=c.desktop\n{ours}").into_bytes(),
        ),
        (
            "다른 앱 줄이 있었다",
            Some(b"[Default Applications]\napplication/x-hwp = office.desktop;viewer.desktop;\r\na/b=c.desktop\n".to_vec()),
            b"[Default Applications]\napplication/x-hwp=bitgeul.desktop;office.desktop;viewer.desktop\r\na/b=c.desktop\n".to_vec(),
        ),
    ];
    for (what, before, after) in cases {
        let t = xdg();
        let p = list(&t);
        if let Some(b) = &before {
            std::fs::write(&p, b).unwrap();
        }
        let prior = t.apps.prior(DocKind::Hwp).unwrap().unwrap();
        t.apps.take(DocKind::Hwp).unwrap();
        assert_eq!(String::from_utf8_lossy(&std::fs::read(&p).unwrap()), String::from_utf8_lossy(&after), "{what}");
        assert_eq!(t.apps.prior(DocKind::Hwp), Ok(None), "{what}");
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
    assert_eq!(t.apps.give_back(DocKind::Hwp, &json!({ "line": "application/x-hwp=office.desktop", "section": true, "file": true, "newline": true })), Ok(true));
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

/// 진짜 `xdg-mime`을 쓰는 시험: 설정 자리를 임시 폴더로 바꾼 자식 프로세스에서 `body`를 돌린다. `xdg-mime`이 없으면 건너뛴다.
/// `data/applications`에는 bitgeul·office·roller 항목이 있고, 시스템 자리(`share`)는 시험이 채운다.
#[cfg(target_os = "linux")]
fn in_temp_home(name: &str, body: impl FnOnce(&Path)) {
    if !Path::new("/usr/bin/xdg-mime").exists() {
        eprintln!("xdg-mime이 없어 건너뜀");
        return;
    }
    const CHILD: &str = "BITGEUL_TEST_XDG_HOME";
    let Some(home) = std::env::var_os(CHILD).map(PathBuf::from) else {
        let tmp = tempfile::tempdir().unwrap();
        let h = tmp.path();
        let out = std::process::Command::new(std::env::current_exe().unwrap())
            .args([name, "--exact", "--nocapture"])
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
        assert!(out.status.success(), "{}\n{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
        assert!(String::from_utf8_lossy(&out.stdout).contains("1 passed"));
        return;
    };
    let apps_dir = home.join("data/applications");
    std::fs::create_dir_all(&apps_dir).unwrap();
    std::fs::create_dir_all(home.join("config")).unwrap();
    for name in ["bitgeul", "office", "roller"] {
        std::fs::write(apps_dir.join(format!("{name}.desktop")), format!("[Desktop Entry]\nType=Application\nName={name}\nExec=true %F\n")).unwrap();
    }
    body(&home);
}

#[cfg(target_os = "linux")]
fn real(home: &Path) -> Env {
    let apps = XdgDefaults::new(Arc::new(SystemRunner), home.join("config"), home.join("data"), true);
    env_with(Some(Arc::new(apps)), |_| {})
}

#[cfg(target_os = "linux")]
fn opens(mime: &str) -> String {
    let out = std::process::Command::new("/usr/bin/xdg-mime").args(["query", "default", mime]).output().unwrap();
    String::from_utf8_lossy(&out.stdout).trim().to_owned()
}

#[cfg(target_os = "linux")]
fn list_text(home: &Path) -> Option<String> {
    std::fs::read_to_string(home.join("config/mimeapps.list")).ok()
}

/// 7번: deb를 깔기만 한 우분투. 목록에 정한 것이 없고 `mimeinfo.cache`에서 우리가 이름순으로 앞선다.
#[cfg(target_os = "linux")]
#[test]
fn ours_only_by_fallback_is_asked_and_can_be_handed_over() {
    in_temp_home("ours_only_by_fallback_is_asked_and_can_be_handed_over", |home| {
        let cache = home.join("data/applications/mimeinfo.cache");
        std::fs::write(&cache, "[MIME Cache]\napplication/x-hwp=bitgeul.desktop;office.desktop;\napplication/hwp+zip=bitgeul.desktop;\n").unwrap();
        assert_eq!(opens("application/x-hwp"), "bitgeul.desktop");
        let t = real(home);
        assert_eq!(call(&t, "defaults_status").unwrap(), told(true, false, true, true, BOTH, NONE));

        assert_eq!(call(&t, "defaults_set").unwrap(), told(true, true, true, false, BOTH, NONE));
        let text = list_text(home).unwrap();
        assert!(text.contains("application/x-hwp=bitgeul.desktop\n") && text.contains("application/hwp+zip=bitgeul.desktop\n"), "{text}");

        // 빼기: hwp는 등록된 다음 앱을 적고, hwpx는 적을 앱이 없어 그렇게 알린다.
        assert_eq!(call(&t, "defaults_unset").unwrap(), told(true, false, true, false, HWPX, HWPX));
        assert_eq!(opens("application/x-hwp"), "office.desktop");
        assert_eq!(opens("application/hwp+zip"), "bitgeul.desktop");
        let text = list_text(home).unwrap();
        assert!(!text.contains("hwp+zip"), "{text}");

        // 모두 제거는 우리 줄만 빼고 남의 줄을 새로 적지 않는다.
        std::fs::remove_file(home.join("config/mimeapps.list")).unwrap();
        call(&t, "defaults_set").unwrap();
        assert_eq!(call(&t, "wipe_run").unwrap()["leftover"], 0);
        assert_eq!(list_text(home), None);
    });
}

/// 1번: 정한 줄 없이 `[Added Associations]`에 다른 앱이 있으면 파일 관리자(GIO)는 그 앱으로 연다.
#[cfg(target_os = "linux")]
#[test]
fn another_apps_association_is_not_taken_for_our_default() {
    in_temp_home("another_apps_association_is_not_taken_for_our_default", |home| {
        let cache = home.join("data/applications/mimeinfo.cache");
        std::fs::write(&cache, "[MIME Cache]\napplication/x-hwp=bitgeul.desktop;\napplication/hwp+zip=bitgeul.desktop;\n").unwrap();
        let p = home.join("config/mimeapps.list");
        std::fs::write(&p, "[Added Associations]\napplication/hwp+zip=roller.desktop;\n").unwrap();
        let t = real(home);
        assert_eq!(call(&t, "defaults_status").unwrap()["isDefault"], false);
        assert_eq!(call(&t, "defaults_set").unwrap()["isDefault"], true);
        let text = list_text(home).unwrap();
        assert!(text.contains("[Default Applications]") && text.contains("application/hwp+zip=bitgeul.desktop\n"), "{text}");
        // 빼면 그 사람이 쓰던 앱을 적는다.
        call(&t, "defaults_unset").unwrap();
        assert_eq!(opens("application/hwp+zip"), "roller.desktop");
    });
}

/// 3번: 전의 값을 우리 뒤에 남긴다. 앱을 그냥 지워도 파일 관리자는 전의 앱으로 연다.
#[cfg(target_os = "linux")]
#[test]
fn the_former_app_stays_behind_us_in_the_line() {
    in_temp_home("the_former_app_stays_behind_us_in_the_line", |home| {
        let p = home.join("config/mimeapps.list");
        let before = "# mine\n[Default Applications]\napplication/x-hwp=office.desktop;\ntext/plain=office.desktop\n";
        std::fs::write(&p, before).unwrap();
        let t = real(home);
        call(&t, "defaults_set").unwrap();
        let text = list_text(home).unwrap();
        assert!(text.contains("\napplication/x-hwp=bitgeul.desktop;office.desktop\n"), "{text}");
        call(&t, "defaults_unset").unwrap();
        assert_eq!(list_text(home).unwrap(), before);
    });
}

/// 4번: 링크인 목록은 링크로 남는다. 가리키는 파일이 없는 링크는 건드리지 않고 실패한다.
#[cfg(target_os = "linux")]
#[test]
fn a_linked_list_stays_a_link() {
    in_temp_home("a_linked_list_stays_a_link", |home| {
        let p = home.join("config/mimeapps.list");
        let real_file = home.join("dotfiles");
        let before = "[Default Applications]\ntext/plain=office.desktop\n";
        std::fs::write(&real_file, before).unwrap();
        std::os::unix::fs::symlink(&real_file, &p).unwrap();
        let t = real(home);
        let link = || std::fs::symlink_metadata(&p).unwrap().file_type().is_symlink();
        call(&t, "defaults_set").unwrap();
        assert!(link());
        assert!(std::fs::read_to_string(&real_file).unwrap().contains("x-hwp=bitgeul.desktop"));
        call(&t, "defaults_unset").unwrap();
        assert!(link());
        assert_eq!(std::fs::read_to_string(&real_file).unwrap(), before);

        std::fs::remove_file(&real_file).unwrap();
        assert_eq!(call(&t, "defaults_set"), Err(ErrorCode::WriteFailed));
        assert!(link() && !real_file.exists());
    });
}

/// 두 번째 검토 1번: 전의 앱을 지운 뒤에 빼도 다음 앱으로 넘긴다. 켠 적 없이 없는 앱 줄만 남은 때도 같다.
#[cfg(target_os = "linux")]
#[test]
fn a_former_app_that_is_gone_is_passed_over() {
    in_temp_home("a_former_app_that_is_gone_is_passed_over", |home| {
        let apps = home.join("data/applications");
        let p = home.join("config/mimeapps.list");
        std::fs::write(apps.join("mimeinfo.cache"), "[MIME Cache]\napplication/x-hwp=bitgeul.desktop;office.desktop;\n").unwrap();
        std::fs::write(&p, "[Default Applications]\napplication/x-hwp=roller.desktop\n").unwrap();
        let t = real(home);
        call(&t, "defaults_set").unwrap();
        std::fs::remove_file(apps.join("roller.desktop")).unwrap();
        // 여기의 hwpx는 캐시에 없어 줄만 빼면 더는 빛글로 열리지 않는다.
        assert_eq!(call(&t, "defaults_unset").unwrap()["manual"], json!([]));
        assert_eq!(opens("application/x-hwp"), "office.desktop");
        assert!(list_text(home).unwrap().contains("\napplication/x-hwp=office.desktop;roller.desktop\n"), "{:?}", list_text(home));

        // 켠 적 없이 없는 앱 줄만 있다(앱 자료도 새것).
        for (line, want) in [("gone.desktop", "office.desktop;gone.desktop"), ("gone.desktop;office.desktop", "office.desktop;gone.desktop")] {
            std::fs::write(&p, format!("[Default Applications]\napplication/x-hwp={line}\n")).unwrap();
            let t = real(home);
            assert_eq!(call(&t, "defaults_unset").unwrap()["manual"], json!([]), "{line}");
            assert_eq!(opens("application/x-hwp"), "office.desktop", "{line}");
            assert_eq!(list_text(home).unwrap(), format!("[Default Applications]\napplication/x-hwp={want}\n"), "{line}");
        }
    });
}

/// 두 번째 검토 3번: `xdg-mime`은 더 앞선 자리의 다른 앱을 답해도, 파일 관리자는 더한 연결의 우리를 연다.
#[cfg(target_os = "linux")]
#[test]
fn an_added_association_of_ours_is_still_taken_back() {
    in_temp_home("an_added_association_of_ours_is_still_taken_back", |home| {
        std::fs::write(home.join("data/applications/mimeinfo.cache"), "[MIME Cache]\napplication/x-hwp=office.desktop;\n").unwrap();
        let p = home.join("config/mimeapps.list");
        let ours = "[Added Associations]\napplication/x-hwp=bitgeul.desktop;\napplication/hwp+zip=bitgeul.desktop;\n";
        std::fs::write(&p, format!("[Default Applications]\napplication/x-hwp=bitgeul.desktop\napplication/hwp+zip=bitgeul.desktop\n\n{ours}")).unwrap();
        let t = real(home);
        assert_eq!(call(&t, "defaults_unset").unwrap(), told(true, false, true, false, HWPX, HWPX));
        let text = list_text(home).unwrap();
        assert!(text.contains("\napplication/x-hwp=office.desktop\n") && text.ends_with(ours), "{text}");

        // 정한 줄 없이 더한 연결만 있어도 빼기가 보이고 듣는다.
        std::fs::write(&p, "[Added Associations]\napplication/x-hwp=bitgeul.desktop;\n").unwrap();
        assert_eq!(opens("application/x-hwp"), "office.desktop");
        assert_eq!(call(&t, "defaults_status").unwrap()["opens"], json!(["hwp"]));
        assert_eq!(call(&t, "defaults_unset").unwrap()["opens"], json!([]));
        assert!(list_text(home).unwrap().contains("application/x-hwp=office.desktop\n"));
    });
}

/// 두 번째 검토 4번: 기록 없이 뺄 때는 우리만 빼고 뒤에 남긴 앱을 살린다(이름순 다음 앱이 아니어도).
#[cfg(target_os = "linux")]
#[test]
fn without_a_record_only_our_entry_is_taken_out() {
    in_temp_home("without_a_record_only_our_entry_is_taken_out", |home| {
        std::fs::write(home.join("data/applications/mimeinfo.cache"), "[MIME Cache]\napplication/x-hwp=bitgeul.desktop;office.desktop;roller.desktop;\n").unwrap();
        std::fs::write(home.join("config/mimeapps.list"), "[Default Applications]\napplication/x-hwp=bitgeul.desktop;roller.desktop\n").unwrap();
        let t = real(home);
        call(&t, "defaults_unset").unwrap();
        assert_eq!(opens("application/x-hwp"), "roller.desktop");
        assert_eq!(list_text(home).unwrap(), "[Default Applications]\napplication/x-hwp=roller.desktop\n");
    });
}

/// 두 번째 검토 5번: 설정에서 뺀 것도 답이다(모두 제거는 아니다 — 자료를 통째로 지운다).
#[test]
fn taking_it_out_in_settings_answers_the_question() {
    let os = Arc::new(FakeOs::with(&[(DocKind::Hwp, "bitgeul")]));
    let t = env(&os);
    assert_eq!(call(&t, "defaults_status").unwrap()["ask"], true);
    assert_eq!(call(&t, "defaults_unset").unwrap()["ask"], false);
    assert_eq!(call(&t, "defaults_status").unwrap()["ask"], false);
}

/// 파일 관리자의 답(`gio`가 있으면 모형과 같은지 본다).
#[cfg(target_os = "linux")]
fn gio_opens(mime: &str) -> Option<String> {
    let out = std::process::Command::new("/usr/bin/gio").args(["mime", mime]).env("LC_ALL", "C.UTF-8").output().ok()?;
    let first = String::from_utf8_lossy(&out.stdout).lines().next()?.to_owned();
    Some(first.rsplit(' ').next()?.to_owned())
}

/// 마지막 검토 2번: 사용자 목록 밖에 정해 둔 앱은 켰다가 빼면 그대로 돌아온다. 켠 적 없으면 우리로 열린다고 하지 않는다.
#[cfg(target_os = "linux")]
#[test]
fn a_default_set_outside_the_persons_list_is_left_alone() {
    in_temp_home("a_default_set_outside_the_persons_list_is_left_alone", |home| {
        std::env::set_var("XDG_CURRENT_DESKTOP", "GNOME");
        std::fs::write(home.join("data/applications/mimeinfo.cache"), "[MIME Cache]\napplication/x-hwp=bitgeul.desktop;office.desktop;roller.desktop;\n").unwrap();
        let mine = home.join("config/mimeapps.list");
        for place in ["etc/mimeapps.list", "data/applications/mimeapps.list", "share/applications/defaults.list", "config/gnome-mimeapps.list"] {
            let theirs = home.join(place);
            std::fs::create_dir_all(theirs.parent().unwrap()).unwrap();
            let text = "[Default Applications]\napplication/x-hwp=roller.desktop\n";
            std::fs::write(&theirs, text).unwrap();
            let t = real(home);
            assert_eq!(call(&t, "defaults_status").unwrap()["opens"], json!([]), "{place}");
            assert_eq!(gio_opens("application/x-hwp").unwrap_or("roller.desktop".into()), "roller.desktop", "{place}");
            // 사용자 목록이 앞서지 않는 자리(데스크톱 목록)는 켤 수 없어 건너뛴다.
            if place != "config/gnome-mimeapps.list" {
                call(&t, "defaults_set").unwrap();
                assert_eq!(call(&t, "defaults_unset").unwrap()["manual"], json!([]), "{place}");
                // `xdg-mime`은 옛 `defaults.list`를 읽지 않는다: 파일 관리자의 답으로 본다.
                if place.ends_with("defaults.list") {
                    assert_eq!(gio_opens("application/x-hwp").unwrap_or("roller.desktop".into()), "roller.desktop", "{place}");
                } else {
                    assert_eq!(opens("application/x-hwp"), "roller.desktop", "{place}");
                }
                assert_eq!(list_text(home), None, "{place}");
            } else {
                call(&t, "defaults_unset").unwrap();
                assert!(!mine.exists(), "{place}");
            }
            std::fs::remove_file(&theirs).unwrap();
        }
    });
}

/// 마지막 검토 3번: "지금 빛글로 열린다"는 말은 파일 관리자의 답만 따른다. 빼기 단추는 남는다.
#[cfg(target_os = "linux")]
#[test]
fn what_opens_is_what_the_file_manager_opens() {
    in_temp_home("what_opens_is_what_the_file_manager_opens", |home| {
        std::fs::write(home.join("data/applications/mimeinfo.cache"), "[MIME Cache]\napplication/x-hwp=bitgeul.desktop;office.desktop;\n").unwrap();
        std::fs::write(home.join("config/mimeapps.list"), "[Added Associations]\napplication/x-hwp=office.desktop;\n").unwrap();
        let t = real(home);
        assert_eq!(call(&t, "defaults_status").unwrap(), told(true, false, true, true, NONE, NONE));
        call(&t, "defaults_unset").unwrap();
        assert_eq!(opens("application/x-hwp"), "office.desktop");
    });
}

/// 진짜 `xdg-mime`으로 넣고 묻고 뺀다.
#[cfg(target_os = "linux")]
#[test]
fn real_xdg_mime_in_a_temporary_home() {
    in_temp_home("real_xdg_mime_in_a_temporary_home", |home| {
        let p = home.join("config/mimeapps.list");
        let before = "# mine\n[Default Applications]\napplication/x-hwp=office.desktop\ntext/plain=office.desktop\n\n[Added Associations]\ntext/plain=office.desktop;\n";
        std::fs::write(&p, before).unwrap();
        let t = real(home);
        assert_eq!(call(&t, "defaults_set").unwrap()["isDefault"], true);
        assert_eq!(opens("application/x-hwp"), "bitgeul.desktop");
        assert_eq!(opens("application/hwp+zip"), "bitgeul.desktop");
        call(&t, "defaults_unset").unwrap();
        assert_eq!(list_text(home).unwrap(), before);
    });
}
