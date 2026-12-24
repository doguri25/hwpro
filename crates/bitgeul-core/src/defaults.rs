//! hwp·hwpx를 늘 빛글로 열게 할지(첫 실행 때 한 번 묻고, 설정에서 켜고 뺀다). odt·md는 다루지 않는다(이미 쓰는 앱이 있을 수 있다).
//!
//! "우리로 열린다"([`DefaultApps::is_ours`])와 "사람이 정해 우리 것"([`DefaultApps::is_chosen`])을 가른다. 우분투에서는 deb를
//! 깔기만 해도 등록된 앱 이름순으로 우리가 앞설 수 있다: 그때는 정한 것이 없으므로 묻고, 설정에는 켜기와 빼기가 다 보인다.
//!
//! **사람이 그러라고 하기 전에는 아무것도 바꾸지 않는다.** 운영체제를 만지는 일은 [`DefaultApps`] 뒤에 있다:
//! 우분투는 여기의 [`XdgDefaults`], 맥은 앱(`src-tauri/src/defaults_mac.rs`), 시험은 가짜.
//!
//! `settings.json`의 두 칸: `defaultAsked`(물은 적이 있다), `defaultBefore`(종류마다 우리가 바꾸기 전의 것 — 빼기와 모두 제거가 되돌린다).
//! 바꾸기 **전에** 적는다. 이미 우리 것이던 종류는 적지 않는다(되돌릴 것이 없다).

use std::path::{Path, PathBuf};
use std::sync::Arc;

use serde::Serialize;
use serde_json::{Map, Value};

use crate::config::CoreConfig;
use crate::desktop::DESKTOP_ENV;
use crate::fsio;
use crate::protocol::ErrorCode;
use crate::runner::CmdRunner;
use crate::update::settings;

/// 기본 앱을 묻는 파일 종류.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DocKind {
    Hwp,
    Hwpx,
}

impl DocKind {
    pub const ALL: [DocKind; 2] = [DocKind::Hwp, DocKind::Hwpx];

    pub fn ext(self) -> &'static str {
        match self {
            DocKind::Hwp => "hwp",
            DocKind::Hwpx => "hwpx",
        }
    }

    /// `tauri.conf.json`의 `fileAssociations`와 같은 이름. hwp는 shared-mime-info(2.1·2.4)가 알고, hwpx는 우리 deb가 정의한다
    /// (`src-tauri/linux/bitgeul-mime.xml`).
    pub fn mime(self) -> &'static str {
        match self {
            DocKind::Hwp => "application/x-hwp",
            DocKind::Hwpx => "application/hwp+zip",
        }
    }
}

/// 운영체제의 기본 앱 설정.
pub trait DefaultApps: Send + Sync {
    /// 지금 도는 앱을 기본 앱으로 삼을 수 있는 자리인가(설치한 앱인가).
    fn usable(&self) -> bool;
    /// 지금 우리로 열리는가.
    fn is_ours(&self, kind: DocKind) -> Result<bool, ErrorCode>;
    /// 지금 두 번 누르면 우리가 열리는가(화면의 말). [`DefaultApps::is_ours`]는 빼기가 넘겨야 하는 것까지 보아 더 넓을 수 있다.
    fn opens_ours(&self, kind: DocKind) -> Result<bool, ErrorCode> {
        self.is_ours(kind)
    }
    /// 사람이 정해(우리가 적었거나 골라서) 우리 것인가. 등록 순서 때문에 우리로 떨어지는 것은 아니다.
    fn is_chosen(&self, kind: DocKind) -> Result<bool, ErrorCode> {
        self.is_ours(kind)
    }
    /// 바꾸기 전의 것. [`DefaultApps::give_back`]에 그대로 돌려준다. 지금 적힌 것이 이미 우리라 새로 적을 것이 없으면 `None`.
    fn prior(&self, kind: DocKind) -> Result<Option<Value>, ErrorCode>;
    /// 우리를 기본 앱으로.
    fn take(&self, kind: DocKind) -> Result<(), ErrorCode>;
    /// 아직 우리 것이면 `prior`로 되돌린다(사람이 그 뒤에 바꿨으면 그대로 둔다). 되돌릴 길이 없어 사람이 해야 하면 `false`.
    fn give_back(&self, kind: DocKind, prior: &Value) -> Result<bool, ErrorCode>;
    /// 빼기인데 되돌리고도 우리로 열린다: 등록된 다음 앱을 정한다. 정할 앱이 없으면 `false`.
    fn hand_over(&self, _kind: DocKind) -> Result<bool, ErrorCode> {
        Ok(false)
    }
    /// 모두 제거: 남은 우리 흔적을 지운다.
    fn forget(&self) -> Result<(), ErrorCode> {
        Ok(())
    }
}

/// `defaults_*`의 답. 경로도 앱 이름도 없다.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DefaultsStatus {
    /// 이 자리에서 기본 앱을 바꿀 수 있다.
    pub supported: bool,
    /// hwp와 hwpx 모두 사람이 정해 빛글 것이다.
    pub is_default: bool,
    /// 뺄 것이 있다(우리가 바꾼 것이 있거나, 빛글로 열리는 것이 있다).
    pub can_undo: bool,
    /// 지금 한 번 물어도 된다(묻는 때는 화면이 더 가린다).
    pub ask: bool,
    /// 지금 빛글로 열리는 종류(`"hwp"`, `"hwpx"`). 정해 두지 않고 등록 순서만으로 열리는 것도 든다.
    pub opens: Vec<&'static str>,
    /// 방금 뺐는데 빛글 대신 열 앱을 정하지 못해 사람이 시스템에서 바꿔야 하는 종류.
    pub manual: Vec<&'static str>,
}

const ASKED: &str = "defaultAsked";
const BEFORE: &str = "defaultBefore";

fn usable(cfg: &CoreConfig) -> Option<&Arc<dyn DefaultApps>> {
    cfg.default_apps.as_ref().filter(|a| a.usable() && !crate::update::is_misplaced(cfg))
}

fn asked_already(dir: &Path) -> bool {
    settings::field(dir, ASKED) == Some(Value::Bool(true))
}

fn records(dir: &Path) -> Map<String, Value> {
    match settings::field(dir, BEFORE) {
        Some(Value::Object(m)) => m,
        _ => Map::new(),
    }
}

fn keep_records(dir: &Path, records: Map<String, Value>) -> Result<(), ErrorCode> {
    settings::set_field(dir, BEFORE, (!records.is_empty()).then_some(Value::Object(records)))
}

/// 지금 상태. 아무것도 바꾸지 않는다.
pub fn status(cfg: &CoreConfig) -> DefaultsStatus {
    let Some(apps) = usable(cfg) else { return DefaultsStatus::default() };
    let (mut chosen, mut ours_any, mut opens) = (true, false, Vec::new());
    for kind in DocKind::ALL {
        let (Ok(ours), Ok(picked), Ok(shown)) = (apps.is_ours(kind), apps.is_chosen(kind), apps.opens_ours(kind)) else {
            return DefaultsStatus::default();
        };
        chosen &= picked;
        ours_any |= ours;
        if shown {
            opens.push(kind.ext());
        }
    }
    DefaultsStatus {
        supported: true,
        is_default: chosen,
        can_undo: ours_any || !records(&cfg.data_dir).is_empty(),
        ask: !chosen && !asked_already(&cfg.data_dir),
        opens,
        manual: Vec::new(),
    }
}

/// 물음을 보였다: 답이 어떻든(닫거나 지나쳐도) 다시 묻지 않는다.
pub fn asked(cfg: &CoreConfig) -> Result<DefaultsStatus, ErrorCode> {
    settings::set_field(&cfg.data_dir, ASKED, Some(Value::Bool(true)))?;
    Ok(status(cfg))
}

/// 사람이 그러라고 했다. 바꾸지 못하면(삼을 수 없는 자리, 운영체제의 거절) `WRITE_FAILED`.
pub fn set(cfg: &CoreConfig) -> Result<DefaultsStatus, ErrorCode> {
    let apps = usable(cfg).ok_or(ErrorCode::WriteFailed)?;
    settings::set_field(&cfg.data_dir, ASKED, Some(Value::Bool(true)))?;
    for kind in DocKind::ALL {
        if apps.is_chosen(kind).map_err(|_| ErrorCode::WriteFailed)? {
            continue;
        }
        // 지금 것이 곧 "바꾸기 전의 것"이다: 옛 기록이 있어도(그 뒤 사람이 바꿨다) 덮어 적는다.
        if let Some(prior) = apps.prior(kind).map_err(|_| ErrorCode::WriteFailed)? {
            let mut before = records(&cfg.data_dir);
            before.insert(kind.ext().to_owned(), prior);
            keep_records(&cfg.data_dir, before)?;
        }
        apps.take(kind)?;
        if apps.is_chosen(kind) != Ok(true) {
            return Err(ErrorCode::WriteFailed);
        }
    }
    Ok(status(cfg))
}

/// 설정의 빼기: 우리가 바꾼 것을 되돌리고, 그래도 빛글로 열리는 것은 다른 앱에 넘긴다. 빼는 것도 답이라 다시 묻지 않는다.
pub fn unset(cfg: &CoreConfig) -> Result<DefaultsStatus, ErrorCode> {
    let Some(apps) = cfg.default_apps.as_ref() else { return Ok(DefaultsStatus::default()) };
    settings::set_field(&cfg.data_dir, ASKED, Some(Value::Bool(true)))?;
    let manual = give_up(cfg, apps.as_ref(), true)?;
    Ok(DefaultsStatus { manual, ..status(cfg) })
}

/// 되돌린다. `hand_over`가 거짓(모두 제거)이면 적어 둔 것만 되돌리고 남의 앱을 새로 정하지 않는다. 사람이 해야 하는 종류를
/// 돌려준다. 되돌리지 못한 것은 적어 둔 채 `WRITE_FAILED`.
fn give_up(cfg: &CoreConfig, apps: &dyn DefaultApps, hand_over: bool) -> Result<Vec<&'static str>, ErrorCode> {
    let mut before = records(&cfg.data_dir);
    let (mut manual, mut failed) = (Vec::new(), false);
    // 넣은 차례의 거꾸로: 처음 것이 적어 둔 "구역·파일이 없었다"가 마지막에 듣는다.
    for kind in DocKind::ALL.into_iter().rev() {
        let prior = before.get(kind.ext()).cloned();
        if prior.is_none() && !(hand_over && apps.is_ours(kind).map_err(|_| ErrorCode::WriteFailed)?) {
            continue;
        }
        let done = apps.give_back(kind, &prior.unwrap_or(Value::Null)).and_then(|done| {
            if done && hand_over && apps.is_ours(kind)? {
                apps.hand_over(kind)
            } else {
                Ok(done)
            }
        });
        match done {
            Ok(done) => {
                if !done {
                    manual.insert(0, kind.ext());
                }
                before.remove(kind.ext());
            }
            Err(_) => failed = true,
        }
    }
    keep_records(&cfg.data_dir, before)?;
    if failed {
        return Err(ErrorCode::WriteFailed);
    }
    Ok(manual)
}

/// 모두 제거: 되돌리고 남은 흔적을 지운다. 다 했으면 참.
pub(crate) fn wipe(cfg: &CoreConfig) -> bool {
    let Some(apps) = cfg.default_apps.as_ref() else { return true };
    let undone = records(&cfg.data_dir).is_empty() || give_up(cfg, apps.as_ref(), false).is_ok();
    let forgotten = apps.forget().is_ok();
    undone && forgotten
}

// ---- 우분투 ----

const XDG_MIME: &str = "/usr/bin/xdg-mime";
/// deb가 까는 프로그램 항목의 이름(`src-tauri/bitgeul.desktop` 틀, 묶음 이름은 `productName`).
pub const DESKTOP_ID: &str = "bitgeul.desktop";
const LIST: &str = "mimeapps.list";
const DEFAULTS: &[u8] = b"[Default Applications]";
const ADDED: &[u8] = b"[Added Associations]";
const REMOVED: &[u8] = b"[Removed Associations]";

/// 우분투의 기본 앱: 묻는 것은 `xdg-mime query default`, 넣고 빼는 것은 사용자의 `~/.config/mimeapps.list`를 직접 고친다
/// (남의 줄은 바이트까지 그대로, 원자적으로, 링크는 가리키는 파일을. 관리자 권한이 필요 없다).
///
/// `xdg-mime default`를 쓰지 않는 까닭: 그 줄의 전의 값을 지워 버리고(앱을 그냥 지우면 사람이 고른 것이 사라진다),
/// 링크를 보통 파일로 바꾼다. 그 스크립트(1.1.3)가 목록 말고 고치는 것은 KDE 3·4의 설정뿐이고 지원하는 우분투에는 없다.
///
/// 줄의 값은 `bitgeul.desktop;<전의 값>`이다: 파일 관리자와 `xdg-mime`은 앞의 것을, 우리가 지워지면 뒤의 것을 쓴다.
pub struct XdgDefaults {
    runner: Arc<dyn CmdRunner>,
    config_home: PathBuf,
    data_home: PathBuf,
    data_dirs: Vec<PathBuf>,
    config_dirs: Vec<PathBuf>,
    /// `XDG_CURRENT_DESKTOP`의 이름들(소문자): 그 이름이 붙은 목록이 앞선다.
    desktops: Vec<String>,
    usable: bool,
}

impl XdgDefaults {
    /// `config_home`·`data_home`은 `XDG_CONFIG_HOME`·`XDG_DATA_HOME`(없으면 `~/.config`·`~/.local/share`).
    pub fn new(runner: Arc<dyn CmdRunner>, config_home: PathBuf, data_home: PathBuf, usable: bool) -> Self {
        let dirs = |var: &str, unset: &str| {
            let list = std::env::var_os(var).filter(|v| !v.is_empty()).unwrap_or_else(|| unset.into());
            std::env::split_paths(&list).filter(|p| p.is_absolute()).collect::<Vec<_>>()
        };
        let data_dirs = dirs("XDG_DATA_DIRS", "/usr/local/share:/usr/share");
        let config_dirs = dirs("XDG_CONFIG_DIRS", "/etc/xdg");
        let desktops = std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_default();
        let desktops = desktops.split(':').filter(|d| !d.is_empty() && !d.contains('/')).map(str::to_ascii_lowercase).collect();
        XdgDefaults { runner, config_home, data_home, data_dirs, config_dirs, desktops, usable }
    }

    /// 지금 환경의 자리로. deb로 깐 앱(`/usr/bin`의 실행 파일과 프로그램 항목)만 기본 앱으로 삼는다. 홈 폴더를 모르면 `None`.
    pub fn from_env(runner: Arc<dyn CmdRunner>, exe: &Path) -> Option<Self> {
        let dir = |var: &str, under: &str| {
            std::env::var_os(var)
                .map(PathBuf::from)
                .filter(|p| p.is_absolute())
                .or_else(|| std::env::var_os("HOME").map(PathBuf::from).filter(|p| p.is_absolute()).map(|h| h.join(under)))
        };
        let usable = exe.starts_with("/usr/bin") && Path::new("/usr/share/applications").join(DESKTOP_ID).is_file();
        Some(XdgDefaults::new(runner, dir("XDG_CONFIG_HOME", ".config")?, dir("XDG_DATA_HOME", ".local/share")?, usable))
    }

    fn xdg_mime(&self, args: &[&str]) -> Result<String, ErrorCode> {
        let out = self.runner.run(XDG_MIME, args, DESKTOP_ENV).map_err(|_| ErrorCode::WriteFailed)?;
        if !out.ok() {
            return Err(ErrorCode::WriteFailed);
        }
        Ok(out.stdout)
    }

    /// 사용자의 목록. 없으면 `None`.
    fn read(path: &Path) -> Result<Option<Vec<u8>>, ErrorCode> {
        match fsio::read_plain(path) {
            Ok(b) => Ok(Some(b)),
            Err(ErrorCode::NotFound) => Ok(None),
            Err(code) => Err(code),
        }
    }

    /// 링크(설정 파일을 따로 모아 둔 사람)는 가리키는 파일을 고친다. 가리키는 곳이 없는 링크는 건드리지 않고 실패한다.
    fn write(path: &Path, bytes: &[u8]) -> Result<(), ErrorCode> {
        let real = match std::fs::canonicalize(path) {
            Ok(real) => real,
            Err(_) if std::fs::symlink_metadata(path).is_ok() => return Err(ErrorCode::WriteFailed),
            Err(_) => {
                if let Some(dir) = path.parent() {
                    std::fs::create_dir_all(dir).map_err(|_| ErrorCode::WriteFailed)?;
                }
                path.to_path_buf()
            }
        };
        fsio::write_atomic(&real, bytes)
    }

    /// 사용자 목록의 `[Default Applications]`에서 그 형식의 첫 앱이 우리인가.
    fn line_is_ours(&self, kind: DocKind) -> Result<bool, ErrorCode> {
        let bytes = Self::read(&self.config_home.join(LIST))?.unwrap_or_default();
        let lines: Vec<&[u8]> = bytes.split_inclusive(|&b| b == b'\n').collect();
        Ok(default_line(&lines, kind.mime()).is_some_and(|(_, v)| first_is_ours(v)))
    }

    fn app_dirs(&self) -> impl Iterator<Item = PathBuf> + '_ {
        std::iter::once(&self.data_home).chain(&self.data_dirs).map(|d| d.join("applications"))
    }

    /// 그 이름의 프로그램 항목이 지금 깔려 있는가.
    fn installed(&self, app: &str) -> bool {
        !app.contains('/') && self.app_dirs().any(|d| d.join(app).is_file() || d.join(app.replacen('-', "/", 1)).is_file())
    }

    /// 정한 줄이 없을 때 파일 관리자(GIO)가 보는 차례의 깔린 앱들: 사용자가 더한 연결, 그다음 `mimeinfo.cache`. 뺀 연결은 건너뛴다.
    fn associated<'a>(&'a self, mime: &str, list: &[u8]) -> impl Iterator<Item = String> + 'a {
        let removed = section_entries(list, REMOVED, mime);
        let mut found = section_entries(list, ADDED, mime);
        for dir in self.app_dirs() {
            if let Ok(cache) = fsio::read_plain(&dir.join("mimeinfo.cache")) {
                found.extend(section_entries(&cache, b"[MIME Cache]", mime));
            }
        }
        found.into_iter().filter(move |app| !removed.contains(app) && self.installed(app))
    }

    /// 그 형식을 열 수 있다고 등록한, 우리 말고 다음 앱.
    fn next_app(&self, mime: &str, list: &[u8]) -> Option<String> {
        self.associated(mime, list).find(|app| app != DESKTOP_ID)
    }

    /// 정한 앱이 적힐 수 있는 목록들, 파일 관리자가 보는 차례: 설정 폴더들, 그다음 자료 폴더들(옛 `defaults.list`까지).
    fn default_lists(&self) -> Vec<PathBuf> {
        let mut lists = Vec::new();
        let settings = std::iter::once(&self.config_home).chain(&self.config_dirs).map(|d| (d.clone(), false));
        for (dir, old) in settings.chain(self.app_dirs().map(|d| (d, true))) {
            lists.extend(self.desktops.iter().map(|d| dir.join(format!("{d}-{LIST}"))));
            lists.push(dir.join(LIST));
            if old {
                lists.push(dir.join("defaults.list"));
            }
        }
        lists
    }

    /// 정한 앱([`Self::default_lists`]) 가운데 파일 관리자가 보는 것: 깔린 첫 앱. 정한 것이 없으면 `None`.
    fn listed_default(&self, mime: &str) -> Option<String> {
        self.default_lists()
            .iter()
            .find_map(|path| section_entries(&fsio::read_plain(path).ok()?, DEFAULTS, mime).into_iter().find(|app| self.installed(app)))
    }

    /// 파일 관리자(GIO)가 우리를 여는가: 정한 앱([`Self::default_lists`]) 가운데 깔린 첫 것, 없으면 [`Self::associated`]의 첫 것.
    /// `xdg-mime`은 더한 연결을 보지 않고 정한 줄의 첫 앱만 보아 답이 다를 수 있다.
    fn file_manager_opens_ours(&self, kind: DocKind) -> Result<bool, ErrorCode> {
        let list = Self::read(&self.config_home.join(LIST))?.unwrap_or_default();
        let first = self.listed_default(kind.mime()).or_else(|| self.associated(kind.mime(), &list).next());
        Ok(first.as_deref() == Some(DESKTOP_ID))
    }

    fn xdg_mime_says_ours(&self, kind: DocKind) -> Result<bool, ErrorCode> {
        Ok(self.xdg_mime(&["query", "default", kind.mime()])?.trim() == DESKTOP_ID)
    }
}

/// 줄의 글과 줄 끝(`\n`·`\r\n`·없음).
fn split_eol(line: &[u8]) -> (&[u8], &[u8]) {
    let mut end = line.len();
    while end > 0 && matches!(line[end - 1], b'\n' | b'\r') {
        end -= 1;
    }
    line.split_at(end)
}

/// `키=값` 줄이 `mime`의 것이면 값. `=` 둘레의 빈칸은 파일 관리자(GKeyFile)처럼 건너뛴다.
fn value_of<'a>(text: &'a [u8], mime: &str) -> Option<&'a [u8]> {
    let eq = text.iter().position(|&b| b == b'=')?;
    (text[..eq].trim_ascii() == mime.as_bytes()).then(|| text[eq + 1..].trim_ascii_start())
}

/// `[Default Applications]` 구역에서 `mime` 줄의 자리와 `=` 뒤의 값.
fn default_line<'a>(lines: &[&'a [u8]], mime: &str) -> Option<(usize, &'a [u8])> {
    let mut inside = false;
    for (i, line) in lines.iter().enumerate() {
        let (text, _) = split_eol(line);
        if text.starts_with(b"[") {
            inside = text.starts_with(DEFAULTS);
        } else if inside {
            if let Some(value) = value_of(text, mime) {
                return Some((i, value));
            }
        }
    }
    None
}

/// `header` 구역의 `mime` 줄에 적힌 앱들.
fn section_entries(bytes: &[u8], header: &[u8], mime: &str) -> Vec<String> {
    let mut inside = false;
    let mut found = Vec::new();
    for line in bytes.split_inclusive(|&b| b == b'\n') {
        let (text, _) = split_eol(line);
        if text.starts_with(b"[") {
            inside = text.starts_with(header);
        } else if inside {
            if let Some(value) = value_of(text, mime) {
                let entries = value.split(|&b| b == b';').filter_map(|e| std::str::from_utf8(e.trim_ascii()).ok());
                found.extend(entries.filter(|e| !e.is_empty()).map(str::to_owned));
            }
        }
    }
    found
}

/// `[Default Applications]`의 `mime` 줄을 `value`로 바꾸거나 넣은 새 내용. 구역이 없으면 만든다.
fn with_default(bytes: &[u8], mime: &str, value: &[u8]) -> Vec<u8> {
    let lines: Vec<&[u8]> = bytes.split_inclusive(|&b| b == b'\n').collect();
    let line = [mime.as_bytes(), b"=", value].concat();
    let mut out: Vec<Vec<u8>> = lines.iter().map(|l| l.to_vec()).collect();
    if let Some((at, _)) = default_line(&lines, mime) {
        let eol = split_eol(lines[at]).1.to_vec();
        out[at] = [line, eol].concat();
        return out.concat();
    }
    // 구역의 마지막 글줄 뒤에 넣는다(구역 끝의 빈 줄 앞).
    let at = lines.iter().position(|l| l.starts_with(DEFAULTS)).map(|head| {
        let body = lines[head + 1..].iter().map(|l| split_eol(l).0);
        head + 1 + body.take_while(|t| !t.starts_with(b"[")).enumerate().filter(|(_, t)| !t.is_empty()).map(|(i, _)| i + 1).last().unwrap_or(0)
    });
    let at = at.unwrap_or(out.len());
    if at > 0 && !out[at - 1].ends_with(b"\n") {
        out[at - 1].push(b'\n');
    }
    let mut new = Vec::new();
    if !lines.iter().any(|l| l.starts_with(DEFAULTS)) {
        if !bytes.is_empty() {
            new.push(b"\n".to_vec());
        }
        new.push([DEFAULTS, b"\n"].concat());
    }
    new.push([line.as_slice(), b"\n"].concat());
    out.splice(at..at, new);
    out.concat()
}

fn first_is_ours(value: &[u8]) -> bool {
    value.split(|&b| b == b';').next().is_some_and(is_ours_entry)
}

fn is_ours_entry(entry: &[u8]) -> bool {
    entry.trim_ascii() == DESKTOP_ID.as_bytes()
}

/// 구역에 빈 줄밖에 없으면 머리와 그 앞의 빈 줄 하나를 뺀다(`xdg-mime`이 구역을 만들 때 둘을 붙인다).
fn drop_empty_defaults(lines: &mut Vec<Vec<u8>>) {
    let Some(at) = lines.iter().position(|l| split_eol(l).0.starts_with(DEFAULTS)) else { return };
    let empty = lines[at + 1..].iter().map(|l| split_eol(l).0).take_while(|t| !t.starts_with(b"[")).all(|t| t.is_empty());
    if empty {
        lines.remove(at);
        if at > 0 && split_eol(&lines[at - 1]).0.is_empty() {
            lines.remove(at - 1);
        }
    }
}

/// `키=앱;…` 줄(줄 끝 없이)에서 우리를 뺀 줄. 우리가 없으면 `None`, 남는 앱이 없으면 `Some(None)`.
fn line_without_us(text: &[u8]) -> Option<Option<Vec<u8>>> {
    let eq = text.iter().position(|&b| b == b'=')?;
    let entries: Vec<&[u8]> = text[eq + 1..].split(|&b| b == b';').collect();
    if !entries.iter().any(|e| is_ours_entry(e)) {
        return None;
    }
    let rest: Vec<&[u8]> = entries.into_iter().filter(|e| !is_ours_entry(e)).collect();
    let left = rest.iter().any(|e| !e.trim_ascii().is_empty());
    Some(left.then(|| [&text[..=eq], &rest.join(&b';')].concat()))
}

/// 연결 구역의 목록들에서 우리만 뺀다. 우리만 있던 줄은 없앤다. 바뀐 것이 없으면 `None`.
fn without_us(bytes: &[u8]) -> Option<Vec<u8>> {
    let mut inside = false;
    let mut changed = false;
    let mut out = Vec::with_capacity(bytes.len());
    for line in bytes.split_inclusive(|&b| b == b'\n') {
        let (text, eol) = split_eol(line);
        if text.starts_with(b"[") {
            inside = [DEFAULTS, ADDED, REMOVED].iter().any(|h| text.starts_with(h));
        } else if inside {
            if let Some(kept) = line_without_us(text) {
                changed = true;
                if let Some(kept) = kept {
                    out.extend_from_slice(&kept);
                    out.extend_from_slice(eol);
                }
                continue;
            }
        }
        out.extend_from_slice(line);
    }
    changed.then_some(out)
}

impl DefaultApps for XdgDefaults {
    fn usable(&self) -> bool {
        self.usable
    }

    fn opens_ours(&self, kind: DocKind) -> Result<bool, ErrorCode> {
        self.file_manager_opens_ours(kind)
    }

    /// `xdg-mime`이나 파일 관리자 가운데 하나라도 우리를 열면 우리로 열리는 것이다(빼기는 둘 다 넘긴다).
    fn is_ours(&self, kind: DocKind) -> Result<bool, ErrorCode> {
        Ok(self.xdg_mime_says_ours(kind)? || self.file_manager_opens_ours(kind)?)
    }

    fn is_chosen(&self, kind: DocKind) -> Result<bool, ErrorCode> {
        // 데스크톱 이름이 붙은 목록이 앞설 수 있어 묻는 답도 함께 본다.
        Ok(self.line_is_ours(kind)? && self.xdg_mime_says_ours(kind)?)
    }

    /// 사용자의 목록에 있던 그 형식의 줄, 구역과 파일이 있었는지, 파일이 줄 바꿈으로 끝났는지.
    fn prior(&self, kind: DocKind) -> Result<Option<Value>, ErrorCode> {
        let bytes = Self::read(&self.config_home.join(LIST))?;
        let file = bytes.is_some();
        let bytes = bytes.unwrap_or_default();
        let lines: Vec<&[u8]> = bytes.split_inclusive(|&b| b == b'\n').collect();
        let line = match default_line(&lines, kind.mime()) {
            Some((_, value)) if first_is_ours(value) => return Ok(None),
            Some((at, _)) => Some(std::str::from_utf8(split_eol(lines[at]).0).map_err(|_| ErrorCode::WriteFailed)?),
            None => None,
        };
        let section = lines.iter().any(|l| l.starts_with(DEFAULTS));
        let newline = bytes.is_empty() || bytes.ends_with(b"\n");
        Ok(Some(serde_json::json!({ "line": line, "section": section, "file": file, "newline": newline })))
    }

    fn take(&self, kind: DocKind) -> Result<(), ErrorCode> {
        let path = self.config_home.join(LIST);
        let bytes = Self::read(&path)?.unwrap_or_default();
        let lines: Vec<&[u8]> = bytes.split_inclusive(|&b| b == b'\n').collect();
        let former = default_line(&lines, kind.mime()).map_or(&b""[..], |(_, v)| v);
        let mut value = vec![DESKTOP_ID.as_bytes()];
        value.extend(former.split(|&b| b == b';').filter(|e| !is_ours_entry(e) && !e.trim_ascii().is_empty()));
        Self::write(&path, &with_default(&bytes, kind.mime(), &value.join(&b';')))
    }

    fn give_back(&self, kind: DocKind, prior: &Value) -> Result<bool, ErrorCode> {
        let path = self.config_home.join(LIST);
        let Some(bytes) = Self::read(&path)? else { return Ok(true) };
        let lines: Vec<&[u8]> = bytes.split_inclusive(|&b| b == b'\n').collect();
        let Some((at, value)) = default_line(&lines, kind.mime()) else { return Ok(true) };
        // 첫 자리가 우리가 아니면 그 뒤에 사람이 바꾼 것이다.
        if !first_is_ours(value) {
            return Ok(true);
        }
        let mut lines: Vec<Vec<u8>> = lines.iter().map(|l| l.to_vec()).collect();
        // 적어 둔 줄에 줄 바꿈이 들어 있으면(설정 파일이 상했으면) 우리 줄을 빼기만 한다.
        let old = prior.get("line").and_then(Value::as_str).filter(|l| !l.contains(['\n', '\r']));
        let (text, eol) = split_eol(&lines[at]);
        // 적어 둔 줄이 없으면(기록이 없거나 전에 줄이 없었다) 우리만 뺀다. 뒤에 남긴 앱이 있으면 그 줄은 남는다.
        let new = match old {
            Some(old) => Some(old.as_bytes().to_vec()),
            None => line_without_us(text).flatten(),
        };
        let removed = new.is_none();
        match new {
            Some(new) => lines[at] = [new.as_slice(), eol].concat(),
            None => {
                lines.remove(at);
            }
        }
        if prior.get("section") == Some(&Value::Bool(false)) {
            drop_empty_defaults(&mut lines);
        }
        let mut bytes = lines.concat();
        if removed && prior.get("newline") == Some(&Value::Bool(false)) && bytes.ends_with(b"\n") {
            bytes.pop();
        }
        if prior.get("file") == Some(&Value::Bool(false)) && bytes.trim_ascii().is_empty() {
            std::fs::remove_file(&path).map_err(|_| ErrorCode::WriteFailed)?;
        } else {
            Self::write(&path, &bytes)?;
        }
        Ok(true)
    }

    fn hand_over(&self, kind: DocKind) -> Result<bool, ErrorCode> {
        let path = self.config_home.join(LIST);
        let before = Self::read(&path)?;
        let bytes = before.clone().unwrap_or_default();
        let lines: Vec<&[u8]> = bytes.split_inclusive(|&b| b == b'\n').collect();
        let former: Vec<&[u8]> = default_line(&lines, kind.mime())
            .map_or(&b""[..], |(_, v)| v)
            .split(|&b| b == b';')
            .map(<[u8]>::trim_ascii)
            .filter(|e| !e.is_empty())
            .collect();
        // 사용자 목록에 줄이 없는데 파일 관리자가 다른 목록이 정한 남의 앱을 연다(`xdg-mime`만 우리를 답한다): 적지 않는다.
        if former.is_empty() && self.listed_default(kind.mime()).is_some_and(|app| app != DESKTOP_ID) {
            return Ok(true);
        }
        let usable = |e: &&[u8]| !is_ours_entry(e) && std::str::from_utf8(e).is_ok_and(|a| self.installed(a));
        // 줄의 첫 앱이 깔려 있으면 사람이 정한 것이 듣고 있다(우리를 여는 것은 더 앞서는 다른 목록이다). 손대지 않는다.
        if former.first().is_some_and(usable) {
            return Ok(false);
        }
        // 줄의 앱이 지워졌으면 줄의 다음 앱, 그것도 없으면 등록된 다음 앱을 앞에 적는다. 남은 값은 뒤에 둔다.
        let listed = former.iter().copied().find(|e| usable(e)).map(<[u8]>::to_vec);
        let Some(app) = listed.or_else(|| self.next_app(kind.mime(), &bytes).map(String::into_bytes)) else { return Ok(false) };
        let mut value = vec![app.as_slice()];
        value.extend(former.iter().copied().filter(|e| !is_ours_entry(e) && *e != app.as_slice()));
        Self::write(&path, &with_default(&bytes, kind.mime(), &value.join(&b';')))?;
        if !self.is_ours(kind)? {
            return Ok(true);
        }
        // 더 앞서는 목록이 있어 적어도 듣지 않는다: 적은 것을 거둔다.
        match before {
            Some(before) => Self::write(&path, &before)?,
            None => std::fs::remove_file(&path).map_err(|_| ErrorCode::WriteFailed)?,
        }
        Ok(false)
    }

    /// 사용자의 연결 목록 모두(데스크톱 이름이 붙은 것과 옛 자리까지)에서 우리를 뺀다. 파일 관리자에서 직접 고른 것도 여기서 빠진다.
    fn forget(&self) -> Result<(), ErrorCode> {
        let mut lists: Vec<PathBuf> = std::fs::read_dir(&self.config_home)
            .into_iter()
            .flatten()
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.file_name().and_then(|n| n.to_str()).is_some_and(|n| n == LIST || n.ends_with("-mimeapps.list")))
            .collect();
        lists.push(self.data_home.join("applications").join(LIST));
        let mut result = Ok(());
        for path in lists {
            let done = Self::read(&path).and_then(|b| match b.as_deref().and_then(without_us) {
                Some(new) => Self::write(&path, &new),
                None => Ok(()),
            });
            result = result.and(done);
        }
        result
    }
}
