//! 잃지 않는 끝내기. 창 닫기(`WindowEvent::CloseRequested`)와 앱 끝내기 요청(`RunEvent::ExitRequested`)을 같은 길로 받는다.
//!
//! - 처음 요청: 막고, 스레드에서 남은 저장을 끝낸다(`flush_all`). 그 뒤 저장할 곳 필요·문제인 준비된 문서가
//!   없으면 끝낸다. 있으면 끝내지 않고 화면에 `EXIT_BLOCKED`를 보내고, 다음 요청을 다시 받을 수 있게 처음 상태로 돌린다.
//! - 저장하는 동안 온 요청은 막기만 한다(겹쳐 돌지 않는다).
//! - 화면이 "저장하지 않고 끝내기"를 고르면 `exit_confirmed` → 확인 표시를 세우고 끝낸다. 확인된 뒤의 요청은 막지 않는다.
//! - 창이 이미 없어진 뒤 온 끝내기 요청(화면에 물을 수 없다)은 저장만 하고 끝낸다.
//!
//! 맥의 Cmd+Q(기본 메뉴의 끝내기 = `terminate:`)는 tao 0.38에서 `applicationWillTerminate` → `RunEvent::Exit`으로 오고
//! `ExitRequested`를 거치지 않는다(읽은 근거, 맥에서 확인하지 못함). 그래서 막을 수는 없고, `Exit`에서 남은 저장만 한다.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use bitgeul_core::commands::Core;
use bitgeul_core::protocol::DocSummary;
use serde_json::json;
use tauri::{AppHandle, Emitter, Manager};

/// 끝내기가 멈췄을 때 화면에 보내는 이벤트(페이로드: `{docs: [{docId, name}]}`).
pub const EXIT_BLOCKED: &str = "bitgeul://exit-blocked";

/// 앱을 끝낼 때 남은 저장을 기다리는 한도.
pub const EXIT_FLUSH: Duration = Duration::from_secs(60);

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

/// 앱 상태로 두는 끝내기 문지기.
#[derive(Debug)]
pub struct ExitGate {
    phase: Mutex<Phase>,
}

impl Default for ExitGate {
    fn default() -> Self {
        ExitGate { phase: Mutex::new(Phase::Idle) }
    }
}

impl ExitGate {
    fn step<T>(&self, f: impl FnOnce(Phase) -> (T, Phase)) -> T {
        let mut g = self.phase.lock().unwrap_or_else(|e| e.into_inner());
        let (out, next) = f(*g);
        *g = next;
        out
    }

    fn set(&self, p: Phase) {
        *self.phase.lock().unwrap_or_else(|e| e.into_inner()) = p;
    }

    pub fn phase(&self) -> Phase {
        *self.phase.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// 끝내기 요청 하나. 막아야 하면 true(부른 쪽이 `prevent_close`/`prevent_exit`를 부른다).
    /// 저장을 시작해야 하면 스레드를 띄운다.
    pub fn request(self: &Arc<Self>, app: &AppHandle, window_alive: bool) -> bool {
        match self.step(|p| on_request(p, window_alive)) {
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

    /// 저장 스레드: 남은 저장을 끝내고 위험한 문서를 본 뒤 끝내거나 화면에 묻는다.
    fn flush_then_decide(&self, app: &AppHandle, ask: bool) {
        let risky: Vec<DocSummary> = match app.try_state::<Arc<Core>>() {
            Some(core) => {
                if !core.docs.flush_all(EXIT_FLUSH) {
                    eprintln!("빛글: 종료 전 저장을 {EXIT_FLUSH:?} 안에 끝내지 못함");
                }
                core.docs.at_risk()
            }
            None => Vec::new(),
        };
        let (next, phase) = after_flush(ask, !risky.is_empty());
        match next {
            AfterFlush::Exit => {
                self.set(phase);
                app.exit(0);
            }
            AfterFlush::AskUi => {
                let docs: Vec<_> = risky.iter().map(|s| json!({ "docId": s.doc_id, "name": s.name })).collect();
                // 이벤트를 보낸 뒤가 아니라 앞에서 상태를 돌린다(화면이 곧바로 다시 끝내기를 눌러도 받게).
                self.set(phase);
                if let Err(e) = app.emit(EXIT_BLOCKED, json!({ "docs": docs })) {
                    eprintln!("빛글: 끝내기 확인을 화면에 알리지 못함: {e}");
                }
            }
        }
    }

    /// 사용자가 저장하지 않고 끝내기를 골랐다.
    pub fn confirm(&self, app: &AppHandle) {
        self.set(Phase::Confirmed);
        app.exit(0);
    }
}

/// 화면의 "저장하지 않고 끝내기"(`exit_confirmed`). 확인 표시를 세우고 앱을 끝낸다.
#[tauri::command]
pub fn exit_confirmed(app: AppHandle, gate: tauri::State<'_, Arc<ExitGate>>) {
    gate.inner().confirm(&app);
}

#[cfg(test)]
mod tests {
    use super::*;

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
