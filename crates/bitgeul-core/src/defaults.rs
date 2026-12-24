//! hwp·hwpx를 늘 빛글로 열게 할지(첫 실행 때 한 번 묻고, 설정에서 켜고 뺀다). odt·md는 다루지 않는다(이미 쓰는 앱이 있을 수 있다).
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
    fn is_ours(&self, kind: DocKind) -> Result<bool, ErrorCode>;
    /// 바꾸기 전의 것. [`DefaultApps::give_back`]에 그대로 돌려준다.
    fn prior(&self, kind: DocKind) -> Result<Value, ErrorCode>;
    /// 우리를 기본 앱으로.
    fn take(&self, kind: DocKind) -> Result<(), ErrorCode>;
    /// 아직 우리 것이면 `prior`로 되돌린다(사람이 그 뒤에 바꿨으면 그대로 둔다). 되돌릴 길이 없어 사람이 해야 하면 `false`.
    fn give_back(&self, kind: DocKind, prior: &Value) -> Result<bool, ErrorCode>;
    /// 모두 제거: 남은 우리 흔적을 지운다.
    fn forget(&self) -> Result<(), ErrorCode> {
        Ok(())
    }
}

/// `defaults_*`의 답. 경로도 앱 이름도 없다.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DefaultsStatus {
    /// 이 자리에서 기본 앱을 바꿀 수 있다.
    pub supported: bool,
    /// hwp와 hwpx 모두 빛글로 열린다.
    pub is_default: bool,
    /// 우리가 바꾼 것이 있어 뺄 수 있다.
    pub can_undo: bool,
    /// 지금 한 번 물어도 된다(묻는 때는 화면이 더 가린다).
    pub ask: bool,
    /// 방금 뺀 것 가운데 사람이 시스템 설정에서 바꿔야 하는 것이 있다.
    pub manual: bool,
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
    let mut is_default = true;
    for kind in DocKind::ALL {
        match apps.is_ours(kind) {
            Ok(ours) => is_default &= ours,
            Err(_) => return DefaultsStatus::default(),
        }
    }
    DefaultsStatus {
        supported: true,
        is_default,
        can_undo: !records(&cfg.data_dir).is_empty(),
        ask: !is_default && !asked_already(&cfg.data_dir),
        manual: false,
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
        if apps.is_ours(kind).map_err(|_| ErrorCode::WriteFailed)? {
            continue;
        }
        let mut before = records(&cfg.data_dir);
        if !before.contains_key(kind.ext()) {
            before.insert(kind.ext().to_owned(), apps.prior(kind).map_err(|_| ErrorCode::WriteFailed)?);
            keep_records(&cfg.data_dir, before)?;
        }
        apps.take(kind)?;
        if apps.is_ours(kind) != Ok(true) {
            return Err(ErrorCode::WriteFailed);
        }
    }
    Ok(status(cfg))
}

/// 우리가 바꾼 것을 되돌린다. 되돌리지 못한 것은 적어 둔 채 `WRITE_FAILED`.
pub fn unset(cfg: &CoreConfig) -> Result<DefaultsStatus, ErrorCode> {
    let Some(apps) = cfg.default_apps.as_ref() else { return Ok(DefaultsStatus::default()) };
    let mut before = records(&cfg.data_dir);
    let (mut manual, mut failed) = (false, false);
    for kind in DocKind::ALL {
        let Some(prior) = before.get(kind.ext()) else { continue };
        match apps.give_back(kind, prior) {
            Ok(done) => {
                manual |= !done;
                before.remove(kind.ext());
            }
            Err(_) => failed = true,
        }
    }
    keep_records(&cfg.data_dir, before)?;
    if failed {
        return Err(ErrorCode::WriteFailed);
    }
    Ok(DefaultsStatus { manual, ..status(cfg) })
}

/// 모두 제거: 되돌리고 남은 흔적을 지운다. 다 했으면 참.
pub(crate) fn wipe(cfg: &CoreConfig) -> bool {
    let Some(apps) = cfg.default_apps.as_ref() else { return true };
    let undone = records(&cfg.data_dir).is_empty() || unset(cfg).is_ok();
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

/// 우분투의 기본 앱: 넣고 묻는 것은 `xdg-mime`(사용자의 `~/.config/mimeapps.list`만 바꾼다. 관리자 권한이 필요 없다).
/// 빼는 것은 `xdg-mime`에 길이 없어 그 파일을 직접 고친다(남의 줄은 바이트까지 그대로, 원자적으로).
pub struct XdgDefaults {
    runner: Arc<dyn CmdRunner>,
    config_home: PathBuf,
    data_home: PathBuf,
    usable: bool,
}

impl XdgDefaults {
    /// `config_home`·`data_home`은 `XDG_CONFIG_HOME`·`XDG_DATA_HOME`(없으면 `~/.config`·`~/.local/share`).
    pub fn new(runner: Arc<dyn CmdRunner>, config_home: PathBuf, data_home: PathBuf, usable: bool) -> Self {
        XdgDefaults { runner, config_home, data_home, usable }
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

    /// 링크(설정 파일을 따로 모아 둔 사람)는 가리키는 파일을 고친다.
    fn write(path: &Path, bytes: &[u8]) -> Result<(), ErrorCode> {
        let real = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
        fsio::write_atomic(&real, bytes)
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

/// `[Default Applications]` 구역에서 `mime` 줄의 자리와 `=` 뒤의 값.
fn default_line<'a>(lines: &[&'a [u8]], mime: &str) -> Option<(usize, &'a [u8])> {
    let mut inside = false;
    for (i, line) in lines.iter().enumerate() {
        let (text, _) = split_eol(line);
        if text.starts_with(b"[") {
            inside = text.starts_with(DEFAULTS);
        } else if inside {
            if let Some(value) = text.strip_prefix(mime.as_bytes()).and_then(|r| r.strip_prefix(b"=")) {
                return Some((i, value));
            }
        }
    }
    None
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
            if let Some(eq) = text.iter().position(|&b| b == b'=') {
                let entries: Vec<&[u8]> = text[eq + 1..].split(|&b| b == b';').collect();
                if entries.iter().any(|e| is_ours_entry(e)) {
                    changed = true;
                    let rest: Vec<&[u8]> = entries.into_iter().filter(|e| !is_ours_entry(e)).collect();
                    if rest.iter().any(|e| !e.trim_ascii().is_empty()) {
                        out.extend_from_slice(&text[..=eq]);
                        out.extend_from_slice(&rest.join(&b';'));
                        out.extend_from_slice(eol);
                    }
                    continue;
                }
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

    fn is_ours(&self, kind: DocKind) -> Result<bool, ErrorCode> {
        Ok(self.xdg_mime(&["query", "default", kind.mime()])?.trim() == DESKTOP_ID)
    }

    /// 사용자의 목록에 그 형식의 줄이 있었는지와 그 값, 구역과 파일이 있었는지.
    fn prior(&self, kind: DocKind) -> Result<Value, ErrorCode> {
        let bytes = Self::read(&self.config_home.join(LIST))?;
        let file = bytes.is_some();
        let bytes = bytes.unwrap_or_default();
        let lines: Vec<&[u8]> = bytes.split_inclusive(|&b| b == b'\n').collect();
        let value = match default_line(&lines, kind.mime()) {
            Some((_, v)) => Some(std::str::from_utf8(v).map_err(|_| ErrorCode::WriteFailed)?),
            None => None,
        };
        let section = lines.iter().any(|l| l.starts_with(DEFAULTS));
        Ok(serde_json::json!({ "value": value, "section": section, "file": file }))
    }

    fn take(&self, kind: DocKind) -> Result<(), ErrorCode> {
        self.xdg_mime(&["default", DESKTOP_ID, kind.mime()]).map(|_| ())
    }

    fn give_back(&self, kind: DocKind, prior: &Value) -> Result<bool, ErrorCode> {
        let path = self.config_home.join(LIST);
        let Some(bytes) = Self::read(&path)? else { return Ok(true) };
        let lines: Vec<&[u8]> = bytes.split_inclusive(|&b| b == b'\n').collect();
        let Some((at, value)) = default_line(&lines, kind.mime()) else { return Ok(true) };
        // 첫 자리가 우리가 아니면 그 뒤에 사람이 바꾼 것이다.
        if !value.split(|&b| b == b';').next().is_some_and(is_ours_entry) {
            return Ok(true);
        }
        let mut lines: Vec<Vec<u8>> = lines.iter().map(|l| l.to_vec()).collect();
        match prior.get("value").and_then(Value::as_str) {
            // 적어 둔 값에 줄 바꿈이 들어 있으면(설정 파일이 상했으면) 줄을 빼기만 한다.
            Some(old) if !old.contains(['\n', '\r']) => {
                let (_, eol) = split_eol(&lines[at]);
                let eol = eol.to_vec();
                lines[at] = [kind.mime().as_bytes(), b"=", old.as_bytes(), &eol].concat();
            }
            _ => {
                lines.remove(at);
            }
        }
        if prior.get("section") == Some(&Value::Bool(false)) {
            drop_empty_defaults(&mut lines);
        }
        let bytes = lines.concat();
        if prior.get("file") == Some(&Value::Bool(false)) && bytes.trim_ascii().is_empty() {
            std::fs::remove_file(&path).map_err(|_| ErrorCode::WriteFailed)?;
        } else {
            Self::write(&path, &bytes)?;
        }
        Ok(true)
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
