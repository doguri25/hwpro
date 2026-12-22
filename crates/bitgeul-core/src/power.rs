//! 배터리로 쓰고 있는가(`app_power`). WebKit에는 `navigator.getBattery`가 없어 핵심부가 읽어 화면에 넘긴다.
//! 화면은 배터리면 빛 무대를 낮춘다. 알 수 없으면 `Unknown`이고, 그때 화면은 아무것도 바꾸지 않는다.
//!
//! - 우분투: `/sys/class/power_supply/*`의 `type`·`online`·`status`를 읽는다.
//! - 맥: `/usr/bin/pmset -g batt`의 첫 줄. 1초 안에 답이 없으면 `Unknown`.

use std::path::Path;
use std::sync::{mpsc, Arc};
use std::time::Duration;

use serde::Serialize;

use crate::runner::CmdRunner;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Power {
    Battery,
    Mains,
    Unknown,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct AppPower {
    pub power: Power,
}

const SYS_POWER: &str = "/sys/class/power_supply";
const PMSET_WAIT: Duration = Duration::from_secs(1);

pub fn app_power(runner: &Arc<dyn CmdRunner>) -> AppPower {
    let power = if cfg!(target_os = "macos") {
        from_pmset(runner.clone(), PMSET_WAIT)
    } else {
        from_sys(Path::new(SYS_POWER))
    };
    AppPower { power }
}

/// `root` 아래 전원 장치들로 정한다. 마우스·키보드 따위의 배터리(`scope`가 `Device`)는 세지 않는다.
/// 배터리가 없는 컴퓨터(데스크톱)는 `Mains`.
fn from_sys(root: &Path) -> Power {
    let Ok(entries) = std::fs::read_dir(root) else { return Power::Unknown };
    let (mut adapter_on, mut adapter_off, mut usb_on) = (false, false, false);
    let (mut battery, mut draining, mut fed, mut unread) = (false, false, false, false);
    for entry in entries {
        let Ok(entry) = entry else {
            unread = true;
            continue;
        };
        let read = |name: &str| std::fs::read_to_string(entry.path().join(name)).ok().map(|s| s.trim().to_owned());
        if read("scope").as_deref() == Some("Device") {
            continue;
        }
        let Some(kind) = read("type") else {
            unread = true;
            continue;
        };
        let online = read("online");
        match kind.as_str() {
            "Battery" if read("present").as_deref() != Some("0") => {
                battery = true;
                match read("status").as_deref() {
                    Some("Discharging") => draining = true,
                    Some("Charging" | "Full" | "Not charging") => fed = true,
                    _ => {}
                }
            }
            "Mains" => match online.as_deref() {
                Some("1") => adapter_on = true,
                Some("0") => adapter_off = true,
                _ => {}
            },
            k if k.starts_with("USB") => usb_on |= online.as_deref() == Some("1"),
            _ => {}
        }
    }
    // 어댑터가 꽂혔으면 전원. 약한 USB 충전기처럼 꽂혀도 배터리가 줄면 배터리로 본다.
    if adapter_on {
        Power::Mains
    } else if draining {
        Power::Battery
    } else if usb_on || fed {
        Power::Mains
    } else if battery {
        if adapter_off {
            Power::Battery
        } else {
            Power::Unknown
        }
    } else if unread {
        Power::Unknown
    } else {
        Power::Mains
    }
}

/// `pmset -g batt`의 첫 줄(`Now drawing from 'Battery Power'`). UPS로 쓰는 것은 정전이므로 배터리로 본다.
fn parse_pmset(out: &str) -> Power {
    let first = out.lines().next().unwrap_or("");
    if first.contains("'Battery Power'") || first.contains("'UPS Power'") {
        Power::Battery
    } else if first.contains("'AC Power'") {
        Power::Mains
    } else {
        Power::Unknown
    }
}

/// 실행기에는 시간 제한이 없어 따로 띄우고 `wait`만 기다린다.
// ponytail: 늦은 pmset은 스레드째 두고 간다(분에 한 번뿐). 쌓이는 일이 보이면 실행기에 시간 제한을 넣는다.
fn from_pmset(runner: Arc<dyn CmdRunner>, wait: Duration) -> Power {
    let (send, recv) = mpsc::channel();
    let spawned = std::thread::Builder::new().name("pmset".into()).spawn(move || {
        let _ = send.send(runner.run("/usr/bin/pmset", &["-g", "batt"], &[]));
    });
    match (spawned, recv.recv_timeout(wait)) {
        (Ok(_), Ok(Ok(out))) if out.ok() => parse_pmset(&out.stdout),
        _ => Power::Unknown,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol::ErrorCode;
    use crate::runner::{FakeRunner, RunOut};

    /// 장치마다 `(파일, 내용)` 목록으로 `/sys/class/power_supply` 모양의 폴더를 만든다.
    fn sys(devices: &[&[(&str, &str)]]) -> tempfile::TempDir {
        let root = tempfile::tempdir().unwrap();
        for (i, files) in devices.iter().enumerate() {
            let dir = root.path().join(format!("dev{i}"));
            std::fs::create_dir(&dir).unwrap();
            for (name, value) in *files {
                std::fs::write(dir.join(name), format!("{value}\n")).unwrap();
            }
        }
        root
    }

    fn power(devices: &[&[(&str, &str)]]) -> Power {
        from_sys(sys(devices).path())
    }

    const PLUGGED: &[(&str, &str)] = &[("type", "Mains"), ("online", "1")];
    const UNPLUGGED: &[(&str, &str)] = &[("type", "Mains"), ("online", "0")];
    const CHARGING: &[(&str, &str)] = &[("type", "Battery"), ("status", "Charging")];
    const DRAINING: &[(&str, &str)] = &[("type", "Battery"), ("status", "Discharging")];
    const MOUSE: &[(&str, &str)] = &[("type", "Battery"), ("scope", "Device"), ("status", "Discharging")];

    #[test]
    fn sys_power_supply_cases() {
        assert_eq!(power(&[PLUGGED, CHARGING]), Power::Mains, "전원 연결");
        assert_eq!(power(&[UNPLUGGED, DRAINING]), Power::Battery, "배터리만");
        assert_eq!(power(&[DRAINING]), Power::Battery, "어댑터 항목이 없는 노트북");
        assert_eq!(power(&[]), Power::Mains, "배터리 없는 데스크톱");
        assert_eq!(power(&[PLUGGED]), Power::Mains);
        assert_eq!(power(&[MOUSE]), Power::Mains, "무선 마우스 배터리는 세지 않음");
        assert_eq!(power(&[PLUGGED, MOUSE]), Power::Mains);
        assert_eq!(power(&[&[("type", "Battery")]]), Power::Unknown, "상태를 읽지 못함");
        assert_eq!(power(&[&[]]), Power::Unknown, "종류를 읽지 못함");
        assert_eq!(from_sys(Path::new("/nonexistent/power_supply")), Power::Unknown);
    }

    #[test]
    fn pmset_first_line() {
        assert_eq!(parse_pmset("Now drawing from 'Battery Power'\n -InternalBattery-0\t80%; discharging\n"), Power::Battery);
        assert_eq!(parse_pmset("Now drawing from 'AC Power'\n -InternalBattery-0\t100%; charged\n"), Power::Mains);
        assert_eq!(parse_pmset("Now drawing from 'UPS Power'\n"), Power::Battery);
        assert_eq!(parse_pmset("\nNow drawing from 'Battery Power'\n"), Power::Unknown, "첫 줄만 본다");
        assert_eq!(parse_pmset(""), Power::Unknown);
    }

    struct Slow;
    impl CmdRunner for Slow {
        fn run(&self, _: &str, _: &[&str], _: &[&str]) -> Result<RunOut, ErrorCode> {
            std::thread::sleep(Duration::from_secs(2));
            Ok(RunOut { code: Some(0), stdout: "Now drawing from 'Battery Power'\n".into(), stderr: String::new() })
        }
    }

    #[test]
    fn pmset_failed_or_slow_is_unknown() {
        let out = RunOut { code: Some(0), stdout: "Now drawing from 'Battery Power'\n".into(), stderr: String::new() };
        let ok = Arc::new(FakeRunner::new(vec![("/usr/bin/pmset", out.clone())]));
        assert_eq!(from_pmset(ok.clone(), PMSET_WAIT), Power::Battery);
        assert_eq!(ok.calls()[0].args, ["-g", "batt"]);
        let failed = Arc::new(FakeRunner::new(vec![("/usr/bin/pmset", RunOut { code: Some(1), ..out })]));
        assert_eq!(from_pmset(failed, PMSET_WAIT), Power::Unknown);
        assert_eq!(from_pmset(Arc::new(FakeRunner::default()), PMSET_WAIT), Power::Unknown, "프로그램이 없음");
        assert_eq!(from_pmset(Arc::new(Slow), Duration::from_millis(20)), Power::Unknown);
        assert_eq!(serde_json::to_string(&AppPower { power: Power::Battery }).unwrap(), r#"{"power":"battery"}"#);
    }
}
