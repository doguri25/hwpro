//! 자동 업데이트의 앱 쪽: 언제 확인하는가, 화면에 알리기, 끌 때 할 일. 확인·받기·깔기 자체는 핵심부(`bitgeul_core::update`)가 한다.
//!
//! - 켜고 15초 뒤와 그 뒤 세 시간마다 저절로 확인한다(자동 업데이트를 켰을 때만). 인터넷에 닿지 못했거나 꺼 두었으면 10분마다
//!   다시 본다(노트북을 열자마자 켜면 15초 안에 아직 이어지지 않은 때가 많다. 그때마다 세 시간을 미루면 새 버전이 늦게 온다).
//! - 상태가 바뀔 때마다 `bitgeul://update`를 보낸다(내용: `UpdateStatus`, 경로 없음).
//! - 끌 때([`on_exit`]): 문서 저장이 끝난 뒤 맥이면 받아 둔 새 버전으로 바꿔 넣고, 다시 열 문서를 남기거나 지운다.

use std::sync::Arc;
use std::time::Duration;

use bitgeul_core::commands::Core;
use bitgeul_core::config::CoreConfig;
use bitgeul_core::protocol::ErrorCode;
use bitgeul_core::update;
use tauri::{AppHandle, Emitter};

/// 업데이트 상태가 바뀔 때 화면에 보내는 이벤트(페이로드: `UpdateStatus`).
pub const UPDATE: &str = "bitgeul://update";

/// 켜고 첫 확인까지. 시작할 때 할 일(문서 열기, 화면 그리기)과 겹치지 않게 한다.
const FIRST_CHECK: Duration = Duration::from_secs(15);
/// 확인할 때가 됐는지 보는 간격. 벽시계로 재므로 잠자기에서 깬 뒤에도 늦지 않는다.
const LOOK_EVERY: Duration = Duration::from_secs(10 * 60);
/// 끌 때 하던 확인·받기가 멈추기를 기다리는 한도.
const STOP_WAIT: Duration = Duration::from_secs(2);
/// 끌 때 이미 까는 중이면 끝나기를 기다리는 한도(깔기를 가운데서 끊지 않게).
const INSTALL_WAIT: Duration = Duration::from_secs(60);

/// 알림을 잇고 저절로 확인하기를 시작한다. 이 판이 업데이트를 받지 못하면(개발 빌드) 아무것도 하지 않는다.
pub fn start(app: &AppHandle, core: &Arc<Core>) {
    let cfg = core.config();
    if cfg.update.is_none() {
        return;
    }
    let handle = app.clone();
    cfg.updater.set_listener(move |s| {
        let _ = handle.emit(UPDATE, s);
    });
    #[cfg(target_os = "macos")]
    {
        let handle = app.clone();
        cfg.updater.set_before_swap(move || crate::open::wake_panels(&handle));
    }
    let core = core.clone();
    let spawned = std::thread::Builder::new().name("update-timer".into()).spawn(move || {
        std::thread::sleep(FIRST_CHECK);
        let mut last = None;
        loop {
            look(core.config(), &mut last);
            std::thread::sleep(LOOK_EVERY);
        }
    });
    if let Err(e) = spawned {
        eprintln!("빛글: 업데이트 확인 스레드를 만들지 못함: {e}");
    }
}

/// 확인할 때가 됐으면 시작한다. `last`는 저절로 확인을 시작한 때다. 사람이 누른 확인도 확인으로 친다.
fn look(cfg: &CoreConfig, last: &mut Option<u64>) {
    let now = cfg.clock.now_ms();
    let s = update::status(cfg);
    // 닿지 못한 확인은 하지 않은 것으로 친다.
    let latest = if s.error == Some(ErrorCode::UpdateOffline) { None } else { (*last).max(s.checked_at) };
    if update::auto_due(latest, now) && update::auto_check(cfg) {
        *last = Some(now);
    }
}

/// 앱이 끝나기 바로 앞(`RunEvent::Exit`), 문서 저장이 끝난 뒤. 문지기를 거친 끝내기와 거치지 못한 끝내기가 모두
/// 여기로 온다. 열어 둔 탭 목록은 화면이 탭이 바뀔 때마다 적어 두므로 여기서 지우지 않는다. `restarting`이면 지금 열린
/// 문서를 한 번 더 남긴다.
/// 무엇이 실패해도 끝내기는 이어진다.
pub fn on_exit(core: &Core, restarting: bool) {
    let cfg = core.config();
    if cfg.update.is_some() {
        update::stop(cfg, STOP_WAIT);
        update::install_on_exit(cfg, INSTALL_WAIT);
    }
    // 기다린 깔기가 목록을 남겼을 수 있으므로 그 뒤에 정한다.
    if restarting && update::remember_open_docs(cfg, &core.docs).is_err() {
        eprintln!("빛글: 다시 켠 뒤 열 문서 목록을 남기지 못함");
    }
    // 정상으로 끝난다: 여는 중에 끈 것을 '앱이 죽은 것'으로 세지 않는다.
    core.docs.session_clean_exit();
}

#[cfg(test)]
mod tests {
    use super::*;
    use bitgeul_core::update::reopen;
    use bitgeul_core::testkit::write_fixture_dir;
    use bitgeul_core::update::UpdateConfig;

    #[test]
    fn looks_every_three_hours_and_only_when_auto_is_on() {
        let base = std::env::temp_dir().join(format!("bitgeul-update-timer-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let mut cfg = CoreConfig::new(base.join("data"));
        cfg.update = Some(UpdateConfig::fake());
        let every = update::AUTO_EVERY.as_millis() as u64;
        assert_eq!(every, 3 * 60 * 60 * 1000);
        let mut last = None;
        update::set_auto(&cfg, false).unwrap();
        look(&cfg, &mut last);
        assert_eq!(last, None, "꺼 두었으면 하지 않는다");
        update::set_auto(&cfg, true).unwrap();
        look(&cfg, &mut last);
        let first = last.expect("켜면 다음에 볼 때 한다");
        look(&cfg, &mut last);
        assert_eq!(last, Some(first), "세 시간이 지나지 않았다");
        // 사람이 누른 확인이 있었으면 그때부터 센다(가짜는 확인한 때를 곧바로 적는다).
        let mut old = Some(first - 2 * every);
        look(&cfg, &mut old);
        assert_eq!(old, Some(first - 2 * every));
        let _ = std::fs::remove_dir_all(&base);
    }

    /// 인터넷에 닿지 못한 확인은 세 시간을 기다리지 않고 다음에 볼 때 다시 한다.
    #[test]
    fn looks_again_soon_after_being_offline() {
        use bitgeul_core::update::{install::Target, testsign::TestKey, Source, UpdatePhase};
        let base = std::env::temp_dir().join(format!("bitgeul-update-offline-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        // 붙었다가 놓은 포트라 아무도 듣지 않는다.
        let port = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
        let source = Source::test_server(&format!("http://127.0.0.1:{port}")).unwrap();
        let mut cfg = CoreConfig::new(base.join("data"));
        let version = "0.1.0".parse().unwrap();
        cfg.update = UpdateConfig::new(Target::Ubuntu2404Amd64, base.join("bitgeul"), version, vec![TestKey::from_seed(1).public()], source);
        let mut last = None;
        look(&cfg, &mut last);
        let deadline = std::time::Instant::now() + Duration::from_secs(60);
        while update::status(&cfg).phase != UpdatePhase::Idle {
            assert!(std::time::Instant::now() < deadline, "확인이 끝나지 않음");
            std::thread::sleep(Duration::from_millis(20));
        }
        assert_eq!(update::status(&cfg).error, Some(ErrorCode::UpdateOffline));
        let old = last.unwrap() - 1000;
        last = Some(old);
        look(&cfg, &mut last);
        assert!(last.unwrap() > old, "다시 확인을 시작했다");
        update::stop(&cfg, Duration::from_secs(10));
        let _ = std::fs::remove_dir_all(&base);
    }

    /// 다시 켤 때 열린 문서를 남기고, 보통 끝내기도 남은 목록을 지우지 않는다.
    #[test]
    fn open_documents_are_kept_only_for_a_restart() {
        let base = std::env::temp_dir().join(format!("bitgeul-update-exit-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let files = write_fixture_dir(&base.join("fix")).unwrap();
        let four = files.iter().find(|p| p.ends_with("four-pages.hwpx")).unwrap();
        let data = base.join("data");
        let core = Core::with_config(CoreConfig::new(data.clone()));
        let id = core.docs.open_path(four).doc_id;
        core.docs.wait_settled(&id, Duration::from_secs(30)).unwrap();
        on_exit(&core, true);
        assert!(data.join(reopen::FILE_NAME).is_file());
        on_exit(&core, false);
        assert!(data.join(reopen::FILE_NAME).is_file());
        let _ = std::fs::remove_dir_all(&base);
    }
}
