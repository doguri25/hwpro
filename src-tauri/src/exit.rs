//! 잃지 않는 끝내기. 창 닫기(`WindowEvent::CloseRequested`)와 앱 끝내기 요청(`RunEvent::ExitRequested`)을 같은 길로 받는다.
//!
//! - 처음 요청: 막고, 스레드에서 (창이 살아 있으면) 화면에 마무리를 시킨 뒤 남은 저장을 끝낸다(`flush_all`).
//!   마무리: `EXIT_SETTLE {token}`을 보내 화면이 조합 중 글과 아직 보내지 못한 고침을 핵심부에 넣게 하고, 답
//!   `exit_settled {token}`을 `EXIT_SETTLE_WAIT`(5초)까지 기다린다. 답이 없거나 늦으면 그대로 저장으로 간다(화면이
//!   멈춰도 앱은 끝난다). 옛 token의 답은 무시한다. 그 뒤 저장할 곳 필요·문제인 준비된 문서가
//!   없으면 끝낸다. 있으면 끝내지 않고 화면에 `EXIT_BLOCKED`를 보내고, 다음 요청을 다시 받을 수 있게 처음 상태로 돌린다.
//! - 저장하는 동안 온 요청은 막기만 한다(겹쳐 돌지 않는다).
//! - 화면이 "저장하지 않고 끝내기"를 고르면 `exit_confirmed` → 확인 표시를 세우고 끝낸다. 확인된 뒤의 요청은 막지 않는다.
//! - 창이 이미 없어진 뒤 온 끝내기 요청(화면에 물을 수 없다)은 저장만 하고 끝낸다.
//!
//! 맥의 Cmd+Q(기본 메뉴의 끝내기 = `terminate:`)는 tao 0.38에서 `applicationWillTerminate` → `RunEvent::Exit`으로 오고
//! `ExitRequested`를 거치지 않는다(읽은 근거, 맥에서 확인하지 못함). 그래서 막을 수는 없고, `Exit`에서 남은 저장만 한다.
//! 이 길은 화면에 마무리를 시키지 못하므로 화면에 남은 글(조합 중 글, 아직 보내지 못한 고침)은 못 건진다.
//!
//! 끝낸 뒤 다시 켜기(`restart_app`, U2: 새 버전을 깐 뒤): 같은 길로 끝내되 마지막에 `exit(0)` 대신 `request_restart()`를 부른다.
//! - 문서가 막으면 지금처럼 묻는다(`EXIT_BLOCKED`의 `restart: true`). "저장하지 않고 끝내기"를 고르면 끝낸 뒤 다시 켠다.
//!   모두 저장하고 이어 가려면 화면이 `restart_app`을 다시 부른다.
//! - 그만두면 다시 켜기도 잊는다. 따로 알릴 것은 없다: 다시 켤지는 요청마다 새로 정하고(마지막 요청을 따른다), 그만둔 뒤에는
//!   새 요청 없이 끝나는 길이 없다(문지기를 거치지 않는 맥 Cmd+Q는 다시 켜지 않는다).
//! - `request_restart`는 막을 수도 되돌릴 수도 없으므로(tauri 2.13.1 `app.rs`: `prevent_exit`는 `RESTART_EXIT_CODE`를 무시,
//!   `restart_on_exit`는 `OnceLock`) 저장과 물음이 모두 끝난 뒤에만 부른다.
//! - 새 실행이 옛 실행으로 넘어가지 않는 까닭: tauri의 `App::run`은 `RuntimeRunEvent::Exit`에서 우리 `RunEvent::Exit` →
//!   `cleanup_before_exit()` → `process::restart` 차례로 부른다. `cleanup_before_exit`가 자원표를 비우며 single-instance
//!   (2.5.5)의 잠금을 놓으므로(리눅스는 D-Bus 이름 반납, 맥은 소켓 파일 지움) 새 실행은 잠금이 없는 때에 시작한다.
//! - 맥은 `process::restart` 앞에서 우리가 연다(`relaunch.rs`): 우리 `RunEvent::Exit` 안에서 `cleanup_before_exit()`를 먼저 부르고
//!   심부름꾼을 띄운 뒤 끝낸다. 띄우지 못하면 돌아가 위의 차례를 그대로 탄다(`cleanup_before_exit`는 두 번 불러도 된다: 비운
//!   자원표를 다시 비운다).

use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use bitgeul_core::commands::Core;
use bitgeul_core::protocol::DocSummary;
use serde_json::json;
use tauri::{AppHandle, Emitter, Manager};

/// 끝내기가 멈췄을 때 화면에 보내는 이벤트(페이로드: `{docs: [{docId, name}], restart}`, `restart`는 다시 켜기를 물은 것인가).
pub const EXIT_BLOCKED: &str = "bitgeul://exit-blocked";

/// 앱을 끝내기 전 화면에 마무리를 시키는 이벤트(페이로드: `{token}`). 화면은 `exit_settled {token}`으로 답한다.
pub const EXIT_SETTLE: &str = "bitgeul://exit-settle";

/// 앱을 끝낼 때 남은 저장을 기다리는 한도.
pub const EXIT_FLUSH: Duration = Duration::from_secs(60);

/// 화면의 마무리 답을 기다리는 한도.
pub const EXIT_SETTLE_WAIT: Duration = Duration::from_secs(5);

/// 끝내기 상태.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Phase {
    /// 아무 요청도 처리하지 않는 중.
    Idle,
    /// 남은 저장을 끝내는 중(요청을 막고 기다린다).
    Flushing,
    /// 끝내도 된다(저장이 끝났고 위험한 문서가 없거나, 사용자가 저장하지 않고 끝내기를 골랐다).
    Confirmed,
}

/// 끝내기 요청 하나를 어떻게 할지.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OnRequest {
    /// 막지 않는다.
    Allow,
    /// 막기만 한다(이미 저장하는 중).
    Prevent,
    /// 막고 저장을 시작한다. `ask`면 저장 뒤 위험한 문서가 있을 때 화면에 묻는다(창이 있다).
    PreventAndFlush { ask: bool },
}

/// 저장이 끝난 뒤 할 일.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AfterFlush {
    Exit,
    AskUi,
}

/// 요청이 왔을 때: 지금 상태와 화면에 물을 수 있는지(창이 살아 있는지)로 정한다. (할 일, 다음 상태)
pub fn on_request(phase: Phase, window_alive: bool) -> (OnRequest, Phase) {
    match phase {
        Phase::Confirmed => (OnRequest::Allow, Phase::Confirmed),
        Phase::Flushing => (OnRequest::Prevent, Phase::Flushing),
        Phase::Idle => (OnRequest::PreventAndFlush { ask: window_alive }, Phase::Flushing),
    }
}

/// 저장이 끝났을 때: 물을 수 있고 위험한 문서가 있으면 묻고 처음 상태로, 아니면 끝낸다. (할 일, 다음 상태)
pub fn after_flush(ask: bool, at_risk: bool) -> (AfterFlush, Phase) {
    if ask && at_risk {
        (AfterFlush::AskUi, Phase::Idle)
    } else {
        (AfterFlush::Exit, Phase::Confirmed)
    }
}

/// 요청이 온 뒤의 "끝낸 뒤 다시 켜기": 마지막 요청을 따른다. 이미 끝내기로 했으면(`Confirmed`) 바꾸지 않는다
/// (우리 `exit(0)`·`request_restart()`가 부른 요청도 여기로 온다).
pub fn restart_after(phase: Phase, was: bool, wants: bool) -> bool {
    if phase == Phase::Confirmed { was } else { wants }
}

/// 저장 전에 화면에 마무리를 시킬지: 창이 살아 있어 물을 수 있을 때만(`ask`).
pub fn needs_settle(ask: bool) -> bool {
    ask
}

/// 마무리 기다림의 상태: 다음에 쓸 token, 지금 기다리는 token, 그 답이 왔는가.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct SettleState {
    next: u64,
    waiting: Option<u64>,
    answered: bool,
}

/// 마무리 기다림이 끝난 까닭.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettleEnd {
    Answered,
    TimedOut,
}

/// 새 마무리를 시작한다. (token, 다음 상태)
pub fn settle_begin(s: SettleState) -> (u64, SettleState) {
    let token = s.next.wrapping_add(1);
    (token, SettleState { next: token, waiting: Some(token), answered: false })
}

/// 화면의 답 하나. 지금 기다리는 token이면 받는다(옛 token·기다리지 않을 때의 답은 무시). (받았는가, 다음 상태)
pub fn settle_answer(s: SettleState, token: u64) -> (bool, SettleState) {
    if s.waiting == Some(token) {
        (true, SettleState { answered: true, ..s })
    } else {
        (false, s)
    }
}

/// 기다림을 끝낼지: 답이 왔으면 `Answered`, 한도를 넘었으면 `TimedOut`, 아니면 계속(None).
pub fn settle_poll(s: SettleState, token: u64, elapsed: Duration, limit: Duration) -> Option<SettleEnd> {
    if s.waiting == Some(token) && s.answered {
        Some(SettleEnd::Answered)
    } else if elapsed >= limit {
        Some(SettleEnd::TimedOut)
    } else {
        None
    }
}

/// 화면의 마무리 답을 기다리는 곳(저장 스레드가 기다리고, `exit_settled` 명령이 깨운다).
#[derive(Debug, Default)]
pub struct SettleWait {
    state: Mutex<SettleState>,
    cv: Condvar,
}

impl SettleWait {
    /// 새 token으로 기다리기를 시작한다(앞선 token의 답은 이제 무시된다).
    pub fn begin(&self) -> u64 {
        let mut g = self.state.lock().unwrap_or_else(|e| e.into_inner());
        let (token, next) = settle_begin(*g);
        *g = next;
        token
    }

    /// 화면의 답. 받았으면 true.
    pub fn answer(&self, token: u64) -> bool {
        let mut g = self.state.lock().unwrap_or_else(|e| e.into_inner());
        let (ok, next) = settle_answer(*g, token);
        *g = next;
        if ok {
            self.cv.notify_all();
        }
        ok
    }

    /// `token`의 답을 `limit`까지 기다린다. 끝나면 기다리지 않는 상태로 돌린다.
    pub fn wait(&self, token: u64, limit: Duration) -> SettleEnd {
        let start = Instant::now();
        let mut g = self.state.lock().unwrap_or_else(|e| e.into_inner());
        let end = loop {
            let elapsed = start.elapsed();
            if let Some(end) = settle_poll(*g, token, elapsed, limit) {
                break end;
            }
            g = self.cv.wait_timeout(g, limit - elapsed).unwrap_or_else(|e| e.into_inner()).0;
        };
        if g.waiting == Some(token) {
            g.waiting = None;
            g.answered = false;
        }
        end
    }
}

/// 앱 상태로 두는 끝내기 문지기.
#[derive(Debug)]
pub struct ExitGate {
    state: Mutex<GateState>,
    settle: SettleWait,
}

#[derive(Debug, Clone, Copy)]
struct GateState {
    phase: Phase,
    /// 끝낸 뒤 다시 켠다. 요청마다 새로 정한다([`restart_after`]).
    restart: bool,
}

impl Default for ExitGate {
    fn default() -> Self {
        ExitGate { state: Mutex::new(GateState { phase: Phase::Idle, restart: false }), settle: SettleWait::default() }
    }
}

impl ExitGate {
    fn lock(&self) -> MutexGuard<'_, GateState> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// 요청 하나를 받아 상태를 옮긴다.
    fn step(&self, window_alive: bool, restart: bool) -> OnRequest {
        let mut g = self.lock();
        let (out, next) = on_request(g.phase, window_alive);
        *g = GateState { phase: next, restart: restart_after(g.phase, g.restart, restart) };
        out
    }

    fn set(&self, p: Phase) {
        self.lock().phase = p;
    }

    pub fn phase(&self) -> Phase {
        self.lock().phase
    }

    /// 끝내기로 했고, 끝낸 뒤 다시 켜는가.
    pub fn restarting(&self) -> bool {
        let g = self.lock();
        g.phase == Phase::Confirmed && g.restart
    }

    /// 끝내기 요청 하나. 막아야 하면 true(부른 쪽이 `prevent_close`/`prevent_exit`를 부른다).
    /// 저장을 시작해야 하면 스레드를 띄운다.
    pub fn request(self: &Arc<Self>, app: &AppHandle, window_alive: bool) -> bool {
        self.request_as(app, window_alive, false)
    }

    /// 끝낸 뒤 다시 켜기(`restart_app`).
    pub fn request_restart(self: &Arc<Self>, app: &AppHandle) {
        self.request_as(app, app.get_webview_window("main").is_some(), true);
    }

    fn request_as(self: &Arc<Self>, app: &AppHandle, window_alive: bool, restart: bool) -> bool {
        match self.step(window_alive, restart) {
            OnRequest::Allow => false,
            OnRequest::Prevent => true,
            OnRequest::PreventAndFlush { ask } => {
                let gate = self.clone();
                let app = app.clone();
                let spawned = std::thread::Builder::new()
                    .name("exit-flush".into())
                    .spawn(move || gate.flush_then_decide(&app, ask));
                if let Err(e) = spawned {
                    eprintln!("빛글: 종료 저장 스레드를 만들지 못함: {e}");
                    // 막아 둔 채 아무도 풀지 않으면 앱이 끝나지 않는다. 처음 상태로 돌려 다음 요청을 받는다.
                    self.set(Phase::Idle);
                }
                true
            }
        }
    }

    /// 저장 스레드: (창이 있으면) 화면에 마무리를 시키고, 남은 저장을 끝내고 위험한 문서를 본 뒤 끝내거나 화면에 묻는다.
    fn flush_then_decide(&self, app: &AppHandle, ask: bool) {
        if needs_settle(ask) {
            let token = self.settle.begin();
            match app.emit(EXIT_SETTLE, json!({ "token": token })) {
                Ok(()) => {
                    if self.settle.wait(token, EXIT_SETTLE_WAIT) == SettleEnd::TimedOut {
                        eprintln!("빛글: 화면이 {EXIT_SETTLE_WAIT:?} 안에 마무리를 답하지 않음(그대로 저장한다)");
                    }
                }
                Err(e) => eprintln!("빛글: 끝내기 마무리를 화면에 알리지 못함: {e}"),
            }
        }
        let risky: Vec<DocSummary> = match app.try_state::<Arc<Core>>() {
            Some(core) => {
                if !core.docs.flush_all(EXIT_FLUSH) {
                    eprintln!("빛글: 종료 전 저장을 {EXIT_FLUSH:?} 안에 끝내지 못함");
                }
                // 이름 없는 문서(M3f)는 따로 다루지 않는다: 고쳐서 저장된 것은 `at_risk`에 없고(다음 시작에 되살아난다),
                // 손대지 않은 것은 `flush_all`/닫기가 파일을 지운다(핵심부 시험 `at_risk_skips_saved_untitled`).
                core.docs.at_risk()
            }
            None => Vec::new(),
        };
        let (next, phase) = after_flush(ask, !risky.is_empty());
        match next {
            AfterFlush::Exit => self.leave(app),
            AfterFlush::AskUi => {
                let docs: Vec<_> = risky.iter().map(|s| json!({ "docId": s.doc_id, "name": s.name })).collect();
                // 이벤트를 보낸 뒤가 아니라 앞에서 상태를 돌린다(화면이 곧바로 다시 끝내기를 눌러도 받게).
                let restart = self.lock().restart;
                self.set(phase);
                if let Err(e) = app.emit(EXIT_BLOCKED, json!({ "docs": docs, "restart": restart })) {
                    eprintln!("빛글: 끝내기 확인을 화면에 알리지 못함: {e}");
                }
            }
        }
    }

    /// 사용자가 저장하지 않고 끝내기를 골랐다. 다시 켜기를 물은 것이었으면 다시 켠다.
    pub fn confirm(&self, app: &AppHandle) {
        self.leave(app);
    }

    /// 이제 끝낸다. 다시 켤 문서를 남기고 맥에서 바꿔 넣는 일은 `RunEvent::Exit`에서 한다(lib.rs).
    fn leave(&self, app: &AppHandle) {
        self.set(Phase::Confirmed);
        if self.restarting() {
            app.request_restart();
        } else {
            app.exit(0);
        }
    }
}

/// 화면의 마무리 답(`exit_settled {token}`). 지금 기다리는 token이 아니면 무시한다.
#[tauri::command]
pub fn exit_settled(token: u64, gate: tauri::State<'_, Arc<ExitGate>>) {
    gate.inner().settle.answer(token);
}

/// 화면의 "저장하지 않고 끝내기"(`exit_confirmed`). 확인 표시를 세우고 앱을 끝낸다.
#[tauri::command]
pub fn exit_confirmed(app: AppHandle, gate: tauri::State<'_, Arc<ExitGate>>) {
    gate.inner().confirm(&app);
}

/// 앱을 끝내고 다시 켠다(`restart_app`, 새 버전을 깐 뒤). 저장할 곳이 필요한 문서가 있으면 끝내기와 같이 묻는다.
#[tauri::command]
pub fn restart_app(app: AppHandle, gate: tauri::State<'_, Arc<ExitGate>>) {
    gate.inner().request_restart(&app);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `restart_app` 뒤 저장할 곳을 묻는 카드가 뜬 문지기.
    fn asked_to_restart() -> ExitGate {
        let gate = ExitGate::default();
        assert_eq!(gate.step(true, true), OnRequest::PreventAndFlush { ask: true });
        assert!(!gate.restarting(), "아직 저장하는 중");
        gate.set(after_flush(true, true).1);
        assert!(!gate.restarting(), "아직 묻는 중");
        gate
    }

    /// 카드에서 "저장하지 않고 끝내기": 끝낸 뒤 다시 켠다.
    #[test]
    fn restart_survives_discarding_from_the_card() {
        let gate = asked_to_restart();
        gate.set(Phase::Confirmed);
        assert!(gate.restarting());
        // 우리 `request_restart()`가 부른 요청은 막지 않고 뜻도 바꾸지 않는다.
        assert_eq!(gate.step(true, false), OnRequest::Allow);
        assert!(gate.restarting());
    }

    /// 카드가 뜬 뒤 모두 저장하고 이어 감(화면이 `restart_app`을 다시 부른다): 끝낸 뒤 다시 켠다.
    #[test]
    fn restart_survives_saving_everything_from_the_card() {
        let gate = asked_to_restart();
        assert_eq!(gate.step(true, true), OnRequest::PreventAndFlush { ask: true });
        gate.set(after_flush(true, false).1);
        assert!(gate.restarting());
    }

    /// 카드에서 그만둠: 다시 켜기를 잊는다. 그 뒤 창을 닫거나 끝내면 다시 켜지 않는다.
    #[test]
    fn restart_is_forgotten_after_cancelling_the_card() {
        let gate = asked_to_restart();
        // 문지기를 거치지 않는 끝내기(맥 Cmd+Q).
        assert!(!gate.restarting());
        // 창 닫기: 곧바로 끝나든, 또 묻고 저장하지 않고 끝내기를 고르든.
        for asks_again in [false, true] {
            let gate = asked_to_restart();
            assert_eq!(gate.step(true, false), OnRequest::PreventAndFlush { ask: true });
            gate.set(after_flush(true, asks_again).1);
            gate.set(Phase::Confirmed);
            assert!(!gate.restarting());
        }
    }

    /// 저장하는 동안 온 요청은 마지막 것을 따른다.
    #[test]
    fn restart_follows_the_last_request_while_flushing() {
        for (first, second) in [(true, false), (false, true)] {
            let gate = ExitGate::default();
            gate.step(true, first);
            assert_eq!(gate.step(true, second), OnRequest::Prevent);
            gate.set(Phase::Confirmed);
            assert_eq!(gate.restarting(), second);
        }
    }

    #[test]
    fn first_request_prevents_and_flushes() {
        assert_eq!(on_request(Phase::Idle, true), (OnRequest::PreventAndFlush { ask: true }, Phase::Flushing));
        // 창이 없어진 뒤: 저장은 하되 묻지 않는다.
        assert_eq!(on_request(Phase::Idle, false), (OnRequest::PreventAndFlush { ask: false }, Phase::Flushing));
    }

    #[test]
    fn request_while_flushing_is_only_prevented() {
        for alive in [true, false] {
            assert_eq!(on_request(Phase::Flushing, alive), (OnRequest::Prevent, Phase::Flushing));
        }
    }

    #[test]
    fn confirmed_requests_are_allowed() {
        for alive in [true, false] {
            assert_eq!(on_request(Phase::Confirmed, alive), (OnRequest::Allow, Phase::Confirmed));
        }
    }

    #[test]
    fn after_flush_asks_only_with_risky_docs_and_a_window() {
        assert_eq!(after_flush(true, true), (AfterFlush::AskUi, Phase::Idle));
        assert_eq!(after_flush(true, false), (AfterFlush::Exit, Phase::Confirmed));
        assert_eq!(after_flush(false, true), (AfterFlush::Exit, Phase::Confirmed));
        assert_eq!(after_flush(false, false), (AfterFlush::Exit, Phase::Confirmed));
    }

    #[test]
    fn settle_only_with_a_window() {
        assert!(needs_settle(true));
        // 창이 없으면 화면에 시킬 수 없다: 바로 저장한다.
        assert!(!needs_settle(false));
    }

    #[test]
    fn settle_answer_ends_the_wait() {
        let (t, s) = settle_begin(SettleState::default());
        assert_eq!(settle_poll(s, t, Duration::ZERO, EXIT_SETTLE_WAIT), None);
        let (ok, s) = settle_answer(s, t);
        assert!(ok);
        assert_eq!(settle_poll(s, t, Duration::from_millis(10), EXIT_SETTLE_WAIT), Some(SettleEnd::Answered));
    }

    #[test]
    fn settle_times_out_without_an_answer() {
        let (t, s) = settle_begin(SettleState::default());
        assert_eq!(settle_poll(s, t, EXIT_SETTLE_WAIT - Duration::from_millis(1), EXIT_SETTLE_WAIT), None);
        assert_eq!(settle_poll(s, t, EXIT_SETTLE_WAIT, EXIT_SETTLE_WAIT), Some(SettleEnd::TimedOut));
    }

    #[test]
    fn settle_ignores_an_old_token() {
        let (old, s) = settle_begin(SettleState::default());
        let (t, s) = settle_begin(s);
        assert_ne!(old, t);
        let (ok, s) = settle_answer(s, old);
        assert!(!ok);
        assert_eq!(settle_poll(s, t, Duration::ZERO, EXIT_SETTLE_WAIT), None);
        // 기다리지 않을 때 온 답도 무시한다.
        assert!(!settle_answer(SettleState::default(), 1).0);
    }

    #[test]
    fn settle_wait_wakes_on_answer_and_times_out_otherwise() {
        let w = Arc::new(SettleWait::default());
        let t = w.begin();
        let w2 = w.clone();
        let h = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(30));
            assert!(!w2.answer(t + 100));
            assert!(w2.answer(t));
        });
        let start = Instant::now();
        assert_eq!(w.wait(t, Duration::from_secs(5)), SettleEnd::Answered);
        assert!(start.elapsed() < Duration::from_secs(4));
        h.join().unwrap();
        // 끝난 token에 늦게 온 답은 받지 않는다.
        assert!(!w.answer(t));
        let t2 = w.begin();
        assert_eq!(w.wait(t2, Duration::from_millis(20)), SettleEnd::TimedOut);
    }

    /// 묻고 난 뒤(처음 상태)의 다음 요청은 다시 저장부터 한다. 확인된 뒤 우리 `exit(0)`이 부른 요청은 막지 않는다.
    #[test]
    fn cycle_ask_then_request_again_then_confirm() {
        assert_eq!(on_request(Phase::Idle, true).1, Phase::Flushing);
        let (_, p) = after_flush(true, true);
        assert_eq!(p, Phase::Idle);
        let (r, p) = on_request(p, true);
        assert_eq!(r, OnRequest::PreventAndFlush { ask: true });
        assert_eq!(p, Phase::Flushing);
        let (r, p) = after_flush(true, false);
        assert_eq!(r, AfterFlush::Exit);
        assert_eq!(on_request(p, true).0, OnRequest::Allow);
    }
}
