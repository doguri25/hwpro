//! 잃지 않는 끝내기. 창 닫기(`WindowEvent::CloseRequested`)와 앱 끝내기 요청(`RunEvent::ExitRequested`)을 같은 길로 받는다.
//!
//! - 처음 요청: 막고, 스레드에서 (창이 살아 있으면) 화면에 마무리를 시킨 뒤 남은 저장을 끝낸다(`flush_all`).
//!   마무리: `EXIT_SETTLE {token}`을 보내 화면이 조합 중 글과 아직 보내지 못한 고침을 핵심부에 넣게 하고, 답
//!   `exit_settled {token}`을 기다린다. 기다리는 동안 1초마다 `EXIT_WAITING {token}`으로 남은 일을 묻고 화면은
//!   `exit_busy {token, docs}`로 답한다(화면의 시계에 기대지 않는다: 내려 둔 창의 시계는 느려진다).
//!   - 남은 일이 있다는 답이 `EXIT_SETTLE_WAIT`(5초) 동안 없으면 저장으로 간다(화면이 멈춰도 앱은 끝난다).
//!   - 5초가 지나도 남은 일이 있으면 카드로 묻고(`EXIT_BLOCKED`의 `busy: true`) 그대로 더 기다린다. 다 되면 저장하고 끝낸다.
//!     남은 문서가 바뀌면 카드에 다시 알린다.
//!     카드의 "그만두기"는 `exit_cancelled`(끝내기를 거둔다), "기다리지 않고 끝내기"는 `exit_confirmed`(핵심부에 닿은 것만
//!     `EXIT_HURRY`까지 저장하고 끝낸다)다.
//!   - 옛 token의 답은 무시한다.
//! - 저장하는 동안에도 창은 입력을 받는다. 그래서 저장한 뒤 화면을 한 번 더 마무리시키고(새 token), 저장할 고침이 남았으면
//!   저장과 마무리를 되풀이한다. 첫 저장을 시작하고 `EXIT_AGAIN`(10초)이 지나도 남았으면 같은 카드로 묻고 이어 간다. 물었고
//!   화면이 살아 있으면 고를 때까지 기다린다. 물을 수 없을 때만 `EXIT_FLUSH`(60초)에서 그만둔다.
//! - 그 뒤 저장할 곳 필요·문제인 준비된 문서가 없으면 끝낸다. 있으면 끝내지 않고 화면에 `EXIT_BLOCKED`를 보내고, 다음
//!   요청을 다시 받을 수 있게 처음 상태로 돌린다.
//! - 끝내기로 한 뒤 앱이 꺼지기까지 들어온 고침은 `RunEvent::Exit`에서 `EXIT_HURRY`까지 저장한다([`ExitGate::last_flush`]).
//! - 저장하는 동안 온 요청은 막기만 한다(겹쳐 돌지 않는다).
//! - 화면이 "저장하지 않고 끝내기"를 고르면 `exit_confirmed {discard}`: 카드에 적힌 그 문서들은 기다리지도 묻지도 않고 끝낸다.
//!   카드가 떠 있는 동안 다른 문서에 친 글은 저장하고 끝내며, 그사이 새로 위험해진 문서가 있으면 다시 묻는다. 끝내기로 한
//!   뒤의 요청은 막지 않는다.
//! - 카드의 "취소"는 늘 `exit_cancelled`를 보낸다(카드가 떠 있는 동안 끝내기를 또 눌렀을 수 있다). 거두고 나면 문서 없는
//!   `EXIT_BLOCKED`로 카드를 치운다: 막 나간 카드가 거둔 뒤에 뜨지 않게 한다.
//! - 창이 이미 없어진 뒤 온 끝내기 요청(화면에 물을 수 없다)은 저장만 하고 끝낸다.
//!
//! - 화면이 두 번 이어서 마무리를 답하지 않으면 묻지 않고 끝낸다: 멈춘 화면에는 물어도 답할 사람이 없어 앱이 끝나지 않는다.
//!   늦게라도 답이 오면(느릴 뿐 살아 있는 화면) 다시 센다.
//!
//! 맥의 Cmd+Q·Dock의 종료·로그아웃(`terminate:`)은 `ExitRequested`를 거치지 않고 `RunEvent::Exit`으로 바로 온다. 그래서 맥이
//! 끝내도 되는지 먼저 물을 때(`applicationShouldTerminate:`) 이 문지기에 잇는다([`ExitGate::request_quit`], quit_mac.rs).
//!
//! 끝낸 뒤 다시 켜기(`restart_app`, U2: 새 버전을 깐 뒤): 같은 길로 끝내되 마지막에 `exit(0)` 대신 `request_restart()`를 부른다.
//! - 문서가 막으면 지금처럼 묻는다(`EXIT_BLOCKED`의 `restart: true`). "저장하지 않고 끝내기"를 고르면 끝낸 뒤 다시 켠다.
//!   모두 저장하고 이어 가려면 화면이 `restart_app`을 다시 부른다.
//! - 그만두면 다시 켜기도 잊는다. 따로 알릴 것은 없다: 다시 켤지는 요청마다 새로 정하고(마지막 요청을 따른다), 그만둔 뒤에는
//!   새 요청 없이 끝나는 길이 없다(문지기를 거치지 못한 끝내기는 다시 켜지 않는다).
//! - `request_restart`는 막을 수도 되돌릴 수도 없으므로(tauri 2.13.1 `app.rs`: `prevent_exit`는 `RESTART_EXIT_CODE`를 무시,
//!   `restart_on_exit`는 `OnceLock`) 저장과 물음이 모두 끝난 뒤에만 부른다.
//! - 새 실행이 옛 실행으로 넘어가지 않는 까닭: tauri의 `App::run`은 `RuntimeRunEvent::Exit`에서 우리 `RunEvent::Exit` →
//!   `cleanup_before_exit()` → `process::restart` 차례로 부른다. `cleanup_before_exit`가 자원표를 비우며 single-instance
//!   (2.5.5)의 잠금을 놓으므로(리눅스는 D-Bus 이름 반납, 맥은 소켓 파일 지움) 새 실행은 잠금이 없는 때에 시작한다.
//! - 맥은 `process::restart` 앞에서 우리가 연다(`relaunch.rs`): 우리 `RunEvent::Exit` 안에서 `cleanup_before_exit()`를 먼저 부르고
//!   심부름꾼을 띄운 뒤 끝낸다. 띄우지 못하면 돌아가 위의 차례를 그대로 탄다(`cleanup_before_exit`는 두 번 불러도 된다: 비운
//!   자원표를 다시 비운다).

use std::cell::Cell;
use std::sync::mpsc::{sync_channel, Receiver, RecvTimeoutError};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use bitgeul_core::commands::Core;
use bitgeul_core::protocol::{DocStatus, DocSummary, SaveState};
use serde_json::json;
use tauri::{AppHandle, Emitter, Manager};

use crate::quit_mac;

/// 끝내기를 화면에 물을 때 보내는 이벤트(페이로드: `{docs: [{docId, name}], restart, busy}`). `restart`는 다시 켜기를 물은
/// 것인가, `busy`는 하던 일이 남아 아직 기다리는 중인가(아니면 저장할 곳 필요·문제인 문서가 있어 멈췄다). `docs`가 비었으면
/// 끝내기를 거뒀으니 카드를 치운다.
pub const EXIT_BLOCKED: &str = "bitgeul://exit-blocked";

/// 앱을 끝내기 전 화면에 마무리를 시키는 이벤트(페이로드: `{token}`). 화면은 `exit_settled {token}`으로 답한다.
pub const EXIT_SETTLE: &str = "bitgeul://exit-settle";

/// 앱을 끝낼 때 남은 저장을 기다리는 한도. 카드로 물었고 화면이 살아 있으면 더 기다린다.
pub const EXIT_FLUSH: Duration = Duration::from_secs(60);

/// 마무리하는 동안 화면에 남은 일을 묻는 이벤트(페이로드: `{token}`). 화면은 `exit_busy {token, docs}`로 답한다.
pub const EXIT_WAITING: &str = "bitgeul://exit-waiting";

/// 화면이 남은 일이 있다고 하지 않으면 마무리를 여기까지만 기다린다. 있다고 하면 이만큼 지났을 때 카드로 묻는다.
pub const EXIT_SETTLE_WAIT: Duration = Duration::from_secs(5);

/// 남은 일을 묻는 간격.
const EXIT_PING: Duration = Duration::from_secs(1);

/// 첫 저장을 시작하고 이만큼 지나도 저장할 것이 남았으면 카드로 묻는다(저장이 느리거나, 저장하는 동안 이어 친다).
const EXIT_AGAIN: Duration = Duration::from_secs(10);

/// 저장해도 남은 것이 있어 되풀이할 때 쉬는 틈.
const EXIT_PAUSE: Duration = Duration::from_millis(100);

/// "기다리지 않고 끝내기"를 고른 뒤 남은 저장을 기다리는 한도.
const EXIT_HURRY: Duration = Duration::from_secs(5);

/// 끝내기가 기다리는 한도들(시험은 짧게 준다).
#[derive(Debug, Clone, Copy)]
struct Limits {
    settle: Duration,
    ping: Duration,
    again: Duration,
    pause: Duration,
    flush: Duration,
    hurry: Duration,
}

const LIMITS: Limits =
    Limits { settle: EXIT_SETTLE_WAIT, ping: EXIT_PING, again: EXIT_AGAIN, pause: EXIT_PAUSE, flush: EXIT_FLUSH, hurry: EXIT_HURRY };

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

/// 맥이 끝내도 되는지 물을 때(`applicationShouldTerminate:`) 하는 답.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QuitAnswer {
    /// 지금 끝낸다.
    Now,
    /// 멈춘다. 문지기가 창 닫기와 같은 길로 끝낸다.
    Cancel,
    /// 나중에 답한다.
    Later,
}

/// 맥에 하는 답. 멈춤(`Cancel`)으로 답하면 로그아웃·재시동·시스템 종료(`leaving`)가 통째로 멈추므로 그때만 답을 미룬다.
/// 이미 미뤄 둔 답이 있으면(`held`) 또 미루지 않는다(답은 한 번만 한다).
pub fn quit_answer(on: OnRequest, leaving: bool, held: bool) -> QuitAnswer {
    match on {
        OnRequest::Allow => QuitAnswer::Now,
        _ if leaving && !held => QuitAnswer::Later,
        _ => QuitAnswer::Cancel,
    }
}

/// 카드에서 고른 끝내기를 누가 하는가.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Choice {
    /// 돌고 있는 끝내기 스레드가 따른다.
    Follow,
    Start,
    /// 이미 끝내기로 했다.
    Leave,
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

/// 마무리 기다림의 상태.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
struct SettleState {
    /// 마지막으로 쓴 token.
    token: u64,
    waiting: bool,
    answered: bool,
    /// 남은 일을 묻는 말에 마지막으로 답한 때.
    heard_at: Option<Instant>,
    /// 마지막 답에서 남은 일이 있다던 문서와 그 답이 온 때.
    owing: Vec<String>,
    owed_at: Option<Instant>,
    /// 카드에 알린 문서(비었으면 아직 묻지 않았다).
    told: Vec<String>,
    /// 저장을 시작한 뒤 카드로 물을 때.
    ask_at: Option<Instant>,
    /// 저장하지 않고 끝내기로 한 문서.
    discard: Vec<String>,
    order: Option<Order>,
}

/// 기다리는 동안 사용자가 카드에서 고른 것.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Order {
    /// 끝내기를 거둔다.
    Cancel,
    /// 기다리지 않고 끝낸다.
    Hurry,
}

/// 마무리 기다림이 끝난 까닭.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettleEnd {
    Answered,
    /// 남은 일이 있다는 말이 한도까지 없었다. `alive`는 그 사이 화면이 답은 했는가.
    TimedOut { alive: bool },
    Cancelled,
    Hurried,
}

/// 기다리는 동안 다음에 할 일.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SettleStep {
    Wait,
    /// 카드로 묻고 더 기다린다.
    Ask,
    End(SettleEnd),
}

/// 기다리는 동안 화면에 보낼 것.
#[derive(Debug, PartialEq, Eq)]
enum SettleTell {
    Ping,
    /// 이 문서들에 하던 일이 남았다고 카드로 묻는다.
    Ask(Vec<String>),
}

impl SettleState {
    fn begin(&mut self) -> u64 {
        let token = self.token.wrapping_add(1);
        *self = SettleState { token, waiting: true, ..SettleState::default() };
        token
    }

    /// 저장한 뒤 같은 끝내기에서 마무리를 한 번 더 시킨다. 고른 것과 물은 것은 그대로다.
    fn again(&mut self) -> u64 {
        self.token = self.token.wrapping_add(1);
        self.waiting = true;
        self.answered = false;
        self.owing.clear();
        self.owed_at = None;
        self.token
    }

    /// 화면이 `within` 안에 답했다(카드로 물으면 보고 고를 수 있다).
    fn alive(&self, now: Instant, within: Duration) -> bool {
        self.heard_at.is_some_and(|t| now.saturating_duration_since(t) < within)
    }

    /// 버리기로 한 것을 뺀 문서들.
    fn kept(&self, docs: &[String]) -> Vec<String> {
        docs.iter().filter(|d| !self.discard.contains(d)).cloned().collect()
    }

    /// 남은 문서가 `docs`일 때 카드에 새로 알릴 것(버리기로 한 것은 빼고, 이미 알린 것과 같으면 없다).
    fn news(&self, docs: &[String]) -> Option<Vec<String>> {
        let docs = self.kept(docs);
        let same = docs.len() == self.told.len() && docs.iter().all(|d| self.told.contains(d));
        (!docs.is_empty() && !same).then_some(docs)
    }

    /// 이 문서들은 버린다: 거기 남은 일도 기다리지 않는다.
    fn discard(&mut self, docs: Vec<String>) {
        self.discard = docs;
        self.owing = self.kept(&self.owing);
        if self.owing.is_empty() {
            self.owed_at = None;
        }
    }

    /// 화면의 답 하나. 지금 기다리는 token이면 받는다(옛 token·기다리지 않을 때의 답은 무시).
    fn answer(&mut self, token: u64) -> bool {
        let ok = self.waiting && self.token == token;
        self.answered |= ok;
        ok
    }

    /// 화면이 남은 일을 말했다(`docs`가 비었으면 없다).
    fn busy(&mut self, token: u64, docs: Vec<String>, now: Instant) -> bool {
        let ok = self.waiting && self.token == token;
        if ok {
            self.heard_at = Some(now);
            self.owing = self.kept(&docs);
            if !self.owing.is_empty() {
                self.owed_at = Some(now);
            }
        }
        ok
    }

    /// 저장을 시작하고 오래 지났거나, 이미 카드로 물었다(남은 문서가 바뀌면 곧바로 고쳐 알린다).
    fn late(&self, now: Instant) -> bool {
        !self.told.is_empty() || self.ask_at.is_some_and(|t| now >= t)
    }

    /// `start`에 시작한 기다림이 `now`에 할 일.
    fn step(&self, start: Instant, now: Instant, limit: Duration) -> SettleStep {
        let since = |t: Instant| now.saturating_duration_since(t);
        // 그만두기가 먼저다: 다 됐더라도 사용자는 앱을 더 쓰려 한다.
        if self.order == Some(Order::Cancel) {
            SettleStep::End(SettleEnd::Cancelled)
        } else if self.answered {
            SettleStep::End(SettleEnd::Answered)
        } else if self.order == Some(Order::Hurry) {
            SettleStep::End(SettleEnd::Hurried)
        } else if since(self.owed_at.unwrap_or(start)) >= limit {
            SettleStep::End(SettleEnd::TimedOut { alive: self.alive(now, limit) })
        } else if (since(start) >= limit || self.late(now)) && self.news(&self.owing).is_some() {
            SettleStep::Ask
        } else {
            SettleStep::Wait
        }
    }
}

/// 화면의 마무리 답을 기다리는 곳(저장 스레드가 기다리고, 화면의 명령이 깨운다).
#[derive(Debug, Default)]
pub struct SettleWait {
    state: Mutex<SettleState>,
    cv: Condvar,
}

impl SettleWait {
    fn lock(&self) -> MutexGuard<'_, SettleState> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// 새 token으로 시작한다(앞선 token의 답과 앞서 고른 것은 이제 무시된다).
    fn begin(&self) -> u64 {
        self.lock().begin()
    }

    fn again(&self) -> u64 {
        self.lock().again()
    }

    fn token(&self) -> u64 {
        self.lock().token
    }

    fn discard(&self, docs: Vec<String>) {
        self.lock().discard(docs);
        self.cv.notify_all();
    }

    fn discarding(&self) -> bool {
        !self.lock().discard.is_empty()
    }

    fn kept(&self, docs: &[String]) -> Vec<String> {
        self.lock().kept(docs)
    }

    /// 화면의 답. 받았으면 true.
    fn answer(&self, token: u64) -> bool {
        let mut g = self.lock();
        let ok = g.answer(token);
        if ok {
            g.heard_at = Some(Instant::now());
        }
        drop(g);
        self.cv.notify_all();
        ok
    }

    fn alive(&self, within: Duration) -> bool {
        self.lock().alive(Instant::now(), within)
    }

    /// 카드로 물었고 화면이 살아 있다: 사용자가 고를 때까지 기다린다.
    fn asked(&self, within: Duration) -> bool {
        let g = self.lock();
        !g.told.is_empty() && g.alive(Instant::now(), within)
    }

    fn saving(&self, ask_at: Instant) {
        self.lock().ask_at.get_or_insert(ask_at);
    }

    fn busy(&self, token: u64, docs: Vec<String>) -> bool {
        self.lock().busy(token, docs, Instant::now())
    }

    fn order(&self, o: Order) {
        self.lock().order = Some(o);
        self.cv.notify_all();
    }

    /// 시작한 마무리의 답을 기다린다. 남은 일이 있다는 말 없이 `limit`이 지나면 그만둔다. `ping`마다, 그리고 카드로 물을 때
    /// `tell`을 부른다(잠금을 놓고).
    fn wait(&self, limit: Duration, ping: Duration, mut tell: impl FnMut(SettleTell)) -> SettleEnd {
        let start = Instant::now();
        let mut next = start + ping;
        let mut g = self.lock();
        let end = loop {
            let now = Instant::now();
            let what = match g.step(start, now, limit) {
                SettleStep::End(end) => break end,
                SettleStep::Ask => {
                    let docs = g.news(&g.owing).unwrap_or_default();
                    g.told.clone_from(&docs);
                    SettleTell::Ask(docs)
                }
                SettleStep::Wait if now >= next => {
                    next = now + ping;
                    SettleTell::Ping
                }
                SettleStep::Wait => {
                    let until = next.min(g.owed_at.unwrap_or(start) + limit);
                    g = self.cv.wait_timeout(g, until - now).unwrap_or_else(|e| e.into_inner()).0;
                    continue;
                }
            };
            drop(g);
            tell(what);
            g = self.lock();
        };
        g.waiting = false;
        g.owing.clear();
        g.owed_at = None;
        end
    }

    /// `done`이 끝났다고 알릴 때까지 `until`까지 기다린다. 끝났으면 true, 사용자가 그만두면 바로, 기다리지 않겠다고 하면
    /// `hurry`까지만 기다린다. 기다리는 동안에도 화면에 남은 일을 묻고, 오래 걸리면 저장할 것이 남은 문서(`left`)를 카드로
    /// 묻는다. 물은 뒤에는 화면이 살아 있는 한 `until`이 지나도 고를 때까지 기다린다. 버리기로 한 문서만 남았어도 `hurry`까지다.
    fn wait_flush(
        &self,
        done: &Receiver<bool>,
        until: Instant,
        l: &Limits,
        left: impl Fn() -> Vec<String>,
        mut tell: impl FnMut(SettleTell),
    ) -> bool {
        let mut next = Instant::now() + l.ping;
        let mut hurry = None;
        self.lock().waiting = true;
        let ok = loop {
            let mut docs = left();
            let now = Instant::now();
            let mut g = self.lock();
            match g.order {
                Some(Order::Cancel) => break false,
                Some(Order::Hurry) => _ = hurry.get_or_insert(now + l.hurry),
                None if !g.discard.is_empty() && g.kept(&docs).is_empty() => _ = hurry.get_or_insert(now + l.hurry),
                None => {}
            }
            let alive = g.alive(now, l.settle);
            if alive && g.late(now) && hurry.is_none() {
                let more: Vec<String> = g.owing.iter().filter(|d| !docs.contains(d)).cloned().collect();
                docs.extend(more);
                if let Some(docs) = g.news(&docs) {
                    g.told.clone_from(&docs);
                    drop(g);
                    tell(SettleTell::Ask(docs));
                    continue;
                }
            }
            let over = match hurry {
                Some(t) => now >= t,
                None => now >= until && (g.told.is_empty() || !alive),
            };
            drop(g);
            if now >= next {
                next = now + l.ping;
                tell(SettleTell::Ping);
            }
            match done.recv_timeout(if over { Duration::ZERO } else { l.ping.min(Duration::from_millis(100)) }) {
                Ok(ok) => break ok,
                Err(RecvTimeoutError::Disconnected) => break false,
                Err(RecvTimeoutError::Timeout) if over => break false,
                Err(RecvTimeoutError::Timeout) => {}
            }
        };
        self.lock().waiting = false;
        ok
    }

    fn hurried(&self) -> bool {
        self.lock().order == Some(Order::Hurry)
    }

    fn cancelled(&self) -> bool {
        self.lock().order == Some(Order::Cancel)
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
    /// 맥에 답을 미뤄 두었다([`QuitAnswer::Later`]). 끝내기로 하거나 멈출 때 한 번 답한다.
    held: bool,
    /// 앞선 마무리에 화면이 답하지 않았다.
    silent: bool,
}

impl Default for ExitGate {
    fn default() -> Self {
        ExitGate { state: Mutex::new(GateState { phase: Phase::Idle, restart: false, held: false, silent: false }), settle: SettleWait::default() }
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
        g.restart = restart_after(g.phase, g.restart, restart);
        self.enter(&mut g, next);
        out
    }

    /// 맥이 물은 끝내기 하나를 받아 상태를 옮긴다(다시 켜지 않는다).
    fn step_quit(&self, window_alive: bool, leaving: bool) -> (OnRequest, QuitAnswer) {
        let mut g = self.lock();
        let (out, next) = on_request(g.phase, window_alive);
        let answer = quit_answer(out, leaving, g.held);
        g.restart = restart_after(g.phase, g.restart, false);
        self.enter(&mut g, next);
        g.held |= answer == QuitAnswer::Later;
        (out, answer)
    }

    fn set(&self, p: Phase) {
        self.lock().phase = p;
    }

    /// 다음 상태로 옮긴다. 끝내기를 시작하면 앞선 끝내기에서 고른 것은 잊는다.
    fn enter(&self, g: &mut GateState, next: Phase) {
        if g.phase == Phase::Idle && next == Phase::Flushing {
            self.settle.begin();
        }
        g.phase = next;
    }

    /// 카드에서 끝내기를 골랐다(`discard`: 버릴 문서, 비었으면 "기다리지 않고 끝내기"). 끝내는 중이면 끝내기 스레드가 따른다.
    /// 아니면 이제 그렇게 끝내기를 시작한다: 카드가 떠 있는 동안 다른 문서에 친 글은 저장한다.
    fn choose(&self, discard: Vec<String>) -> Choice {
        let mut g = self.lock();
        let choice = match g.phase {
            Phase::Confirmed => return Choice::Leave,
            Phase::Flushing => Choice::Follow,
            Phase::Idle => Choice::Start,
        };
        self.enter(&mut g, Phase::Flushing);
        if discard.is_empty() {
            self.settle.order(Order::Hurry);
        } else {
            self.settle.discard(discard);
        }
        choice
    }

    /// 끝낼지 멈출지 정해졌다. 맥에 미뤄 둔 답이 있었으면 true(부른 쪽이 답한다. 한 번만 true다).
    fn decide(&self, p: Phase) -> bool {
        let mut g = self.lock();
        g.phase = p;
        std::mem::take(&mut g.held)
    }

    /// 상태는 두고 맥에 미뤄 둔 답만 꺼낸다.
    fn take_held(&self) -> bool {
        std::mem::take(&mut self.lock().held)
    }

    /// 마무리가 끝난 뒤 화면에 물어도 되는가. 두 번 이어 답하지 않은 화면에는 묻지 않는다.
    fn can_ask(&self, ask: bool, silent: bool) -> bool {
        let was = std::mem::replace(&mut self.lock().silent, silent);
        ask && !(silent && was)
    }

    /// 화면의 마무리 답. 기다리지 않는 답(늦은 답)이어도 화면이 살아 있다는 뜻이다.
    fn settled(&self, token: u64) {
        if !self.settle.answer(token) {
            self.lock().silent = false;
        }
    }

    /// 화면이 남은 일을 답했다. 늦은 답도 화면이 살아 있다는 뜻이다.
    fn busy(&self, token: u64, docs: Vec<String>) {
        if !self.settle.busy(token, docs) {
            self.lock().silent = false;
        }
    }

    /// 카드에서 고른 것. 끝내는 중이면 끝내기 스레드가 따르게 하고 true. 끝내는 중이 아니면 false(그만둘 것이 없다).
    fn order(&self, o: Order) -> bool {
        let flushing = self.phase() == Phase::Flushing;
        if flushing {
            self.settle.order(o);
        }
        flushing
    }

    pub fn phase(&self) -> Phase {
        self.lock().phase
    }

    /// 앱이 꺼지는 마지막 자리(`RunEvent::Exit`)에서 남은 저장을 기다릴 한도. 문지기를 거치지 않은 끝내기는 여기서 저장하고,
    /// 거쳤으면 끝내기로 한 뒤에 들어온 고침(`left`)이 있을 때만 짧게 한다.
    pub fn last_flush(&self, left: impl FnOnce() -> Vec<String>) -> Option<Duration> {
        if self.phase() != Phase::Confirmed {
            Some(EXIT_FLUSH)
        } else {
            (!self.settle.hurried() && !self.settle.kept(&left()).is_empty()).then_some(EXIT_HURRY)
        }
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

    /// 맥이 끝내도 되는지 묻는다(quit_mac.rs). `leaving`은 로그아웃·재시동·시스템 종료인가. [`QuitAnswer::Later`]면 정해진 뒤
    /// `quit_mac::reply`로 답한다.
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    pub fn request_quit(self: &Arc<Self>, app: &AppHandle, window_alive: bool, leaving: bool) -> QuitAnswer {
        let (out, answer) = self.step_quit(window_alive, leaving);
        if self.start(app, out) {
            answer
        } else {
            // 저장 스레드가 없으면 물을 수도 미룰 수도 없다. `RunEvent::Exit`에서 저장만 하고 끝낸다.
            self.decide(Phase::Idle);
            QuitAnswer::Now
        }
    }

    fn request_as(self: &Arc<Self>, app: &AppHandle, window_alive: bool, restart: bool) -> bool {
        let out = self.step(window_alive, restart);
        if !self.start(app, out) {
            // 막아 둔 채 아무도 풀지 않으면 앱이 끝나지 않는다. 처음 상태로 돌려 다음 요청을 받는다.
            self.set(Phase::Idle);
        }
        out != OnRequest::Allow
    }

    /// 저장을 시작해야 하면 스레드를 띄운다. 띄우지 못했으면 false.
    fn start(self: &Arc<Self>, app: &AppHandle, out: OnRequest) -> bool {
        let OnRequest::PreventAndFlush { ask } = out else { return true };
        let gate = self.clone();
        let app = app.clone();
        let spawned = std::thread::Builder::new()
            .name("exit-flush".into())
            .spawn(move || gate.flush_then_decide(&app, ask));
        if let Err(e) = &spawned {
            eprintln!("빛글: 종료 저장 스레드를 만들지 못함: {e}");
        }
        spawned.is_ok()
    }

    /// 저장 스레드: (창이 있으면) 화면에 마무리를 시키고, 남은 저장을 끝내고 위험한 문서를 본 뒤 끝내거나 화면에 묻는다.
    fn flush_then_decide(&self, app: &AppHandle, ask: bool) {
        let core = app.try_state::<Arc<Core>>().map(|c| c.inner().clone());
        let host = AppHost { gate: self, app, core: core.as_ref(), asked: Cell::new(false) };
        let silent = self.finish(&host, ask, &LIMITS);
        let ask = self.can_ask(ask, silent);
        if self.settle.cancelled() {
            // 상태를 돌리기 앞에 치운다: 그 뒤에 새로 묻는 카드를 치우지 않게.
            self.clear_card(app);
            if self.decide(Phase::Idle) {
                quit_mac::reply(false);
            }
            return;
        }
        // 이름 없는 문서(M3f)는 따로 다루지 않는다: 고쳐서 저장된 것은 `at_risk`에 없고(다음 시작에 되살아난다), 손대지 않은
        // 것은 `flush_all`/닫기가 파일을 지운다(핵심부 시험 `at_risk_skips_saved_untitled`).
        let risky = core.map_or_else(Vec::new, |c| c.docs.at_risk());
        let ids: Vec<String> = risky.iter().map(|d| d.doc_id.clone()).collect();
        let (next, phase) = after_flush(ask, !self.settle.kept(&ids).is_empty());
        match next {
            AfterFlush::Exit => self.leave(app),
            // 이벤트를 보낸 뒤가 아니라 앞에서 상태를 돌린다(화면이 곧바로 다시 끝내기를 눌러도 받게). 버리기로 한 문서도 함께
            // 적는다: 다음에 고를 때 다시 묻지 않는다.
            AfterFlush::AskUi => {
                self.ask(app, &risky, false, Some(phase));
                show(app);
            }
        }
    }

    /// 마무리와 저장. 저장하는 동안에도 창은 입력을 받으므로, 저장한 뒤 화면을 한 번 더 마무리시키고 저장할 것이 남았으면
    /// 되풀이한다. 오래 걸리면 카드로 묻고 고를 때까지 이어 가며, 물을 수 없으면 `flush`까지만 한다. "기다리지 않고 끝내기"를
    /// 고르면 한 번만 저장한다. 화면이 끝내 답하지 않았으면 true.
    fn finish(&self, host: &impl Host, ask: bool, l: &Limits) -> bool {
        let mut token = self.settle.token();
        let mut silent = false;
        let mut until = None;
        loop {
            // 답하지 않던 화면은 다시 답하기 시작했을 때만 또 시킨다.
            if needs_settle(ask) && (!silent || self.settle.alive(l.settle)) {
                silent = self.settle_screen(host, token, l) == SettleEnd::TimedOut { alive: false };
            }
            if self.settle.cancelled() {
                break;
            }
            let now = Instant::now();
            let left = self.settle.kept(&host.left());
            // 버릴 문서만 남았으면 저장할 것이 없다.
            if left.is_empty() && self.settle.discarding() {
                break;
            }
            if let Some(until) = until {
                if left.is_empty() || self.settle.hurried() || (now >= until && !self.settle.asked(l.settle)) {
                    break;
                }
                std::thread::sleep(l.pause);
            }
            let until = *until.get_or_insert(now + l.flush);
            self.settle.saving(now + l.again);
            let done = self.settle.wait_flush(&host.save(l.flush), until, l, || host.left(), |what| {
                if ask {
                    host.tell(token, what);
                }
            });
            if self.settle.cancelled() || self.settle.hurried() {
                break;
            }
            if !done {
                eprintln!("빛글: 종료 전 저장을 끝내지 못함");
            }
            token = self.settle.again();
        }
        silent && !self.settle.alive(l.settle)
    }

    /// 화면에 마무리를 시키고 끝나기를 기다린다. 오래 걸리면 카드로 묻고 더 기다린다.
    fn settle_screen(&self, host: &impl Host, token: u64, l: &Limits) -> SettleEnd {
        if !host.settle(token) {
            return SettleEnd::TimedOut { alive: false };
        }
        let end = self.settle.wait(l.settle, l.ping, |what| host.tell(token, what));
        if let SettleEnd::TimedOut { .. } = end {
            eprintln!("빛글: 화면이 {:?} 동안 마무리도 남은 일도 답하지 않음(그대로 저장한다)", l.settle);
        }
        end
    }

    /// 화면에 카드로 묻는다. `phase`가 있으면 먼저 그 상태로 돌린다. 맥이 답을 기다리면 "멈춤"으로 답한다.
    fn ask(&self, app: &AppHandle, docs: &[DocSummary], busy: bool, phase: Option<Phase>) {
        let docs: Vec<_> = docs.iter().map(|s| json!({ "docId": s.doc_id, "name": s.name })).collect();
        let restart = self.lock().restart;
        let held = phase.map_or_else(|| self.take_held(), |p| self.decide(p));
        if let Err(e) = app.emit(EXIT_BLOCKED, json!({ "docs": docs, "restart": restart, "busy": busy })) {
            eprintln!("빛글: 끝내기 확인을 화면에 알리지 못함: {e}");
        }
        if held {
            quit_mac::reply(false);
        }
    }

    fn clear_card(&self, app: &AppHandle) {
        let _ = app.emit(EXIT_BLOCKED, json!({ "docs": [], "restart": false, "busy": false }));
    }

    /// 카드에서 그만뒀다. 끝내는 중이면 끝내기를 거둔다.
    fn cancel(&self, app: &AppHandle) {
        if !self.order(Order::Cancel) {
            self.clear_card(app);
        }
    }

    /// 사용자가 저장하지 않고(`discard`: 카드에 적힌 문서) 또는 기다리지 않고(빈 목록) 끝내기를 골랐다. 다시 켜기를 물은
    /// 것이었으면 다시 켠다.
    fn confirm(self: &Arc<Self>, app: &AppHandle, discard: Vec<String>) {
        let go = match self.choose(discard) {
            Choice::Follow => true,
            Choice::Start => self.start(app, OnRequest::PreventAndFlush { ask: true }),
            Choice::Leave => false,
        };
        if !go {
            self.leave(app);
        }
    }

    /// 이제 끝낸다. 다시 켤 문서를 남기고 맥에서 바꿔 넣는 일은 `RunEvent::Exit`에서 한다(lib.rs).
    fn leave(&self, app: &AppHandle) {
        if self.decide(Phase::Confirmed) {
            // 맥이 답을 기다린다. "끝냄"을 답하면 맥이 `RunEvent::Exit`을 거쳐 앱을 끝낸다.
            quit_mac::reply(true);
        } else if self.restarting() {
            app.request_restart();
        } else {
            app.exit(0);
        }
    }
}

/// 끝내기가 화면과 핵심부에 시키는 일(시험은 앱 없이 이것만 바꿔 끼운다).
trait Host {
    /// 화면에 마무리를 시킨다. 알리지 못했으면 false.
    fn settle(&self, token: u64) -> bool;
    fn tell(&self, token: u64, what: SettleTell);
    /// 저장할 것이 남은 문서.
    fn left(&self) -> Vec<String>;
    /// 남은 저장을 시작한다. 끝나면 알린다.
    fn save(&self, limit: Duration) -> Receiver<bool>;
}

struct AppHost<'a> {
    gate: &'a ExitGate,
    app: &'a AppHandle,
    core: Option<&'a Arc<Core>>,
    asked: Cell<bool>,
}

impl Host for AppHost<'_> {
    fn settle(&self, token: u64) -> bool {
        let sent = self.app.emit(EXIT_SETTLE, json!({ "token": token }));
        if let Err(e) = &sent {
            eprintln!("빛글: 끝내기 마무리를 화면에 알리지 못함: {e}");
        }
        sent.is_ok()
    }

    fn tell(&self, token: u64, what: SettleTell) {
        match what {
            SettleTell::Ping => {
                let _ = self.app.emit(EXIT_WAITING, json!({ "token": token }));
                // 카드로 묻는 동안 온 로그아웃은 붙들지 않는다.
                if self.asked.get() && self.gate.take_held() {
                    quit_mac::reply(false);
                }
            }
            SettleTell::Ask(ids) => {
                let docs = self.core.map_or_else(Vec::new, |core| core.docs.list());
                let docs: Vec<DocSummary> = docs.into_iter().filter(|d| ids.contains(&d.doc_id)).collect();
                // 그사이 모두 닫혔으면 알릴 것이 없다(빈 목록은 카드를 치우는 말이다).
                if docs.is_empty() {
                    return;
                }
                self.gate.ask(self.app, &docs, true, None);
                // 이름만 고쳐 알릴 때는 창을 다시 앞으로 가져오지 않는다.
                if !self.asked.replace(true) {
                    show(self.app);
                }
            }
        }
    }

    fn left(&self) -> Vec<String> {
        self.core.map_or_else(Vec::new, |core| unsaved(core))
    }

    fn save(&self, limit: Duration) -> Receiver<bool> {
        self.core.map_or_else(|| sync_channel(1).1, |core| save_all(core, limit))
    }
}

/// 맥에서는 창을 내려 두거나 다른 앱을 쓰면서도 끝낸다(Dock의 종료). 묻는 카드가 보이게 한다.
fn show(_app: &AppHandle) {
    #[cfg(target_os = "macos")]
    crate::focus_main(_app);
}

/// 저장할 고침이 남은 문서(저장할 곳 필요·문제로 막힌 것은 `at_risk`가 센다).
pub fn unsaved(core: &Core) -> Vec<String> {
    let left = |s: &DocStatus| match s {
        DocStatus::Ready { editable, save, .. } => editable.editable && matches!(save, SaveState::Pending | SaveState::Saving),
        _ => false,
    };
    core.docs.list().into_iter().filter(|d| left(&d.status)).map(|d| d.doc_id).collect()
}

/// 남은 저장을 다른 스레드에서 끝낸다(기다리는 동안 카드에서 고른 것을 따르게).
fn save_all(core: &Arc<Core>, limit: Duration) -> Receiver<bool> {
    let (tx, rx) = sync_channel(1);
    let (saver, done) = (core.clone(), tx.clone());
    let spawned = std::thread::Builder::new().name("exit-save".into()).spawn(move || {
        let _ = done.send(saver.docs.flush_all(limit));
    });
    if spawned.is_err() {
        let _ = tx.send(core.docs.flush_all(limit));
    }
    rx
}

/// 화면의 마무리 답(`exit_settled {token}`). 지금 기다리는 token이 아니면 무시한다.
#[tauri::command]
pub fn exit_settled(token: u64, gate: tauri::State<'_, Arc<ExitGate>>) {
    gate.inner().settled(token);
}

/// 마무리하는 동안 남은 일을 묻는 말의 답(`exit_busy {token, docs}`). `docs`는 아직 핵심부에 닿지 않은 일이 있는 문서.
#[tauri::command]
pub fn exit_busy(token: u64, docs: Vec<String>, gate: tauri::State<'_, Arc<ExitGate>>) {
    gate.inner().busy(token, docs);
}

/// 카드의 "취소"(`exit_cancelled`). 끝내는 중이면 끝내기를 거둔다.
#[tauri::command]
pub fn exit_cancelled(app: AppHandle, gate: tauri::State<'_, Arc<ExitGate>>) {
    gate.inner().cancel(&app);
}

/// 화면의 "저장하지 않고 끝내기"(`discard`: 카드에 적힌 문서)·"기다리지 않고 끝내기"(빈 목록). 앱을 끝낸다.
#[tauri::command]
pub fn exit_confirmed(app: AppHandle, discard: Vec<String>, gate: tauri::State<'_, Arc<ExitGate>>) {
    gate.inner().confirm(&app, discard);
}

/// 앱을 끝내고 다시 켠다(`restart_app`, 새 버전을 깐 뒤). 저장할 곳이 필요한 문서가 있으면 끝내기와 같이 묻는다.
#[tauri::command]
pub fn restart_app(app: AppHandle, gate: tauri::State<'_, Arc<ExitGate>>) {
    gate.inner().request_restart(&app);
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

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
        // 문지기를 거치지 못한 끝내기.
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
    fn mac_is_answered_later_only_when_leaving_and_only_once() {
        let flush = OnRequest::PreventAndFlush { ask: true };
        for (on, leaving, held, want) in [
            // 끝내기로 했으면 까닭을 묻지 않고 지금 끝낸다.
            (OnRequest::Allow, false, false, QuitAnswer::Now),
            (OnRequest::Allow, true, false, QuitAnswer::Now),
            // Cmd+Q, Dock의 종료.
            (flush, false, false, QuitAnswer::Cancel),
            (OnRequest::Prevent, false, false, QuitAnswer::Cancel),
            // 로그아웃. 창 닫기로 이미 저장하는 중이어도 미룬다.
            (flush, true, false, QuitAnswer::Later),
            (OnRequest::Prevent, true, false, QuitAnswer::Later),
            // 미룬 답을 기다리는 동안 온 것.
            (OnRequest::Prevent, false, true, QuitAnswer::Cancel),
            (OnRequest::Prevent, true, true, QuitAnswer::Cancel),
        ] {
            assert_eq!(quit_answer(on, leaving, held), want, "{on:?} {leaving} {held}");
        }
    }

    /// Cmd+Q는 창 닫기와 같은 길을 탄다: 저장을 시작하고, 끝내기로 한 뒤의 물음에는 지금 끝낸다고 답한다.
    #[test]
    fn mac_quit_takes_the_same_way_as_closing_the_window() {
        let gate = ExitGate::default();
        assert_eq!(gate.step_quit(true, false), (OnRequest::PreventAndFlush { ask: true }, QuitAnswer::Cancel));
        assert_eq!(gate.step_quit(true, false), (OnRequest::Prevent, QuitAnswer::Cancel), "연달아 누름");
        assert!(!gate.decide(Phase::Confirmed), "맥이 기다리는 답이 없다: 우리가 끝낸다");
        assert_eq!(gate.step_quit(true, false), (OnRequest::Allow, QuitAnswer::Now));
        // 창이 없으면 묻지 않는다.
        let gate = ExitGate::default();
        assert_eq!(gate.step_quit(false, false).0, OnRequest::PreventAndFlush { ask: false });
    }

    /// 로그아웃: 미뤄 둔 답은 끝내든 묻든 꼭 한 번 한다. 물은 뒤의 Cmd+Q나 다음 로그아웃은 새로 시작한다.
    #[test]
    fn mac_logout_gets_exactly_one_reply() {
        for end in [Phase::Confirmed, Phase::Idle] {
            let gate = ExitGate::default();
            assert_eq!(gate.step_quit(true, true).1, QuitAnswer::Later);
            assert_eq!(gate.step_quit(true, true).1, QuitAnswer::Cancel);
            assert!(gate.decide(end));
            assert!(!gate.decide(end));
        }
        let gate = ExitGate::default();
        gate.step(true, false);
        assert_eq!(gate.step_quit(true, true).1, QuitAnswer::Later, "창 닫기로 저장하는 중에 온 로그아웃");
        assert!(gate.decide(Phase::Idle));
        assert_eq!(gate.step_quit(true, false).1, QuitAnswer::Cancel);
        assert!(!gate.decide(Phase::Idle));
        assert_eq!(gate.step_quit(true, true).1, QuitAnswer::Later);
    }

    /// 새 버전으로 다시 켜기를 묻는 카드가 떠 있을 때의 Cmd+Q·로그아웃은 다시 켜지 않는다.
    #[test]
    fn mac_quit_forgets_the_restart() {
        for leaving in [false, true] {
            let gate = asked_to_restart();
            gate.step_quit(true, leaving);
            gate.decide(Phase::Confirmed);
            assert!(!gate.restarting());
        }
    }

    /// 멈춘 화면에 되풀이해 묻느라 앱이 끝나지 않는 일은 없다. 느려도 답하는 화면에는 늘 묻는다.
    #[test]
    fn a_screen_silent_twice_in_a_row_is_not_asked() {
        let gate = ExitGate::default();
        assert!(gate.can_ask(true, true));
        assert!(!gate.can_ask(true, true));
        assert!(gate.can_ask(true, false), "답했다");
        assert!(gate.can_ask(true, true));
        let late = gate.settle.begin();
        assert_eq!(gate.settle.wait(Duration::ZERO, LONG, |_| {}), SettleEnd::TimedOut { alive: false });
        gate.settled(late);
        assert!(gate.can_ask(true, true), "늦은 답이 왔다");
        // 창이 없으면 어느 때나 묻지 않는다.
        assert!(!ExitGate::default().can_ask(false, false));
    }

    /// 남은 일이 있다고 답한 화면은 이어서 몇 번을 끝내도 묻는다(멈춘 화면으로 세지 않는다).
    #[test]
    fn a_screen_with_work_left_is_asked_every_time() {
        let gate = ExitGate::default();
        for _ in 0..3 {
            assert_eq!(gate.step(true, false), OnRequest::PreventAndFlush { ask: true });
            let token = gate.settle.begin();
            // 한도가 지나기를 기다리지 않고 바로 묻게 한다: 한도가 짧으면 붐비는 기계가 멈칫할 때 답이 없는 것으로 센다.
            gate.settle.saving(Instant::now());
            let end = gate.settle.wait(LONG, Duration::from_millis(5), |what| match what {
                SettleTell::Ping => gate.busy(token, doc()),
                SettleTell::Ask(ids) => {
                    assert_eq!(ids, doc());
                    gate.order(Order::Cancel);
                }
            });
            assert_eq!(end, SettleEnd::Cancelled);
            assert!(gate.can_ask(true, end == SettleEnd::TimedOut { alive: false }));
            gate.set(Phase::Idle);
        }
    }

    #[test]
    fn settle_only_with_a_window() {
        assert!(needs_settle(true));
        // 창이 없으면 화면에 시킬 수 없다: 바로 저장한다.
        assert!(!needs_settle(false));
    }

    fn begun() -> (SettleState, u64, Instant) {
        let mut s = SettleState::default();
        let token = s.begin();
        (s, token, Instant::now())
    }

    fn step_at(s: &SettleState, start: Instant, ms: u64) -> SettleStep {
        s.step(start, start + Duration::from_millis(ms), EXIT_SETTLE_WAIT)
    }

    fn doc() -> Vec<String> {
        vec!["d1".into()]
    }

    #[test]
    fn settle_answer_ends_the_wait() {
        let (mut s, t, start) = begun();
        assert_eq!(step_at(&s, start, 0), SettleStep::Wait);
        assert!(s.answer(t));
        assert_eq!(step_at(&s, start, 10), SettleStep::End(SettleEnd::Answered));
    }

    #[test]
    fn settle_times_out_without_an_answer() {
        let (s, _, start) = begun();
        assert_eq!(step_at(&s, start, 4999), SettleStep::Wait);
        assert_eq!(step_at(&s, start, 5000), SettleStep::End(SettleEnd::TimedOut { alive: false }));
    }

    /// 남은 일이 있다는 화면은 5초가 지나도 기다리고, 그때 카드로 묻는다. 남은 문서가 바뀌면 다시 알린다. 말이 끊기면 거기서부터 5초다.
    #[test]
    fn a_screen_with_work_left_is_waited_for_and_asked() {
        let (mut s, t, start) = begun();
        for ms in [1000, 2000, 3000, 4000, 4900] {
            assert!(s.busy(t, doc(), start + Duration::from_millis(ms)));
            assert_eq!(step_at(&s, start, ms), SettleStep::Wait);
        }
        assert_eq!(step_at(&s, start, 5000), SettleStep::Ask);
        s.told = doc();
        assert_eq!(step_at(&s, start, 5000), SettleStep::Wait, "같은 목록이면 또 묻지 않는다");
        s.busy(t, vec!["d2".into(), "d1".into()], start + Duration::from_secs(6));
        assert_eq!(step_at(&s, start, 6000), SettleStep::Ask, "남은 문서가 늘었다");
        s.told = vec!["d1".into(), "d2".into()];
        assert_eq!(step_at(&s, start, 6000), SettleStep::Wait, "차례만 다르다");
        s.busy(t, doc(), start + Duration::from_secs(70));
        assert_eq!(step_at(&s, start, 70_000), SettleStep::Ask, "하나가 끝났다");
        s.told = doc();
        assert_eq!(step_at(&s, start, 74_999), SettleStep::Wait, "묻고 나서도 기다린다");
        assert_eq!(step_at(&s, start, 75_000), SettleStep::End(SettleEnd::TimedOut { alive: false }), "화면이 죽었다");
        assert!(s.answer(t));
        assert_eq!(step_at(&s, start, 75_000), SettleStep::End(SettleEnd::Answered));
    }

    /// 남은 일이 없다는 답은 기다리는 때를 늘리지 않는다(커서 놓기만 밀린 문서). 다만 화면은 살아 있다.
    #[test]
    fn a_screen_that_owes_nothing_is_not_waited_for() {
        let (mut s, t, start) = begun();
        s.busy(t, vec![], start + Duration::from_secs(4));
        assert_eq!(step_at(&s, start, 5000), SettleStep::End(SettleEnd::TimedOut { alive: true }));
        // 남은 일이 끝나면 그 뒤로는 묻지 않는다.
        let (mut s, t, start) = begun();
        s.busy(t, doc(), start + Duration::from_secs(3));
        s.busy(t, vec![], start + Duration::from_secs(4));
        assert_eq!(step_at(&s, start, 7999), SettleStep::Wait);
        assert_eq!(step_at(&s, start, 8000), SettleStep::End(SettleEnd::TimedOut { alive: true }));
    }

    #[test]
    fn choices_on_the_card_end_the_wait() {
        let (mut s, t, start) = begun();
        s.busy(t, doc(), start);
        s.order = Some(Order::Hurry);
        assert_eq!(step_at(&s, start, 10), SettleStep::End(SettleEnd::Hurried));
        // 그 사이 다 됐으면 서두를 것이 없다.
        s.answer(t);
        assert_eq!(step_at(&s, start, 10), SettleStep::End(SettleEnd::Answered));
        // 그만두기는 다 됐어도 따른다.
        s.order = Some(Order::Cancel);
        assert_eq!(step_at(&s, start, 10), SettleStep::End(SettleEnd::Cancelled));
        s.begin();
        assert_eq!(step_at(&s, start, 10), SettleStep::Wait, "다음 끝내기는 새로 시작한다");
    }

    #[test]
    fn settle_ignores_an_old_token() {
        let (mut s, old, start) = begun();
        let t = s.begin();
        assert_ne!(old, t);
        assert!(!s.answer(old));
        assert!(!s.busy(old, doc(), start));
        assert_eq!(step_at(&s, start, 0), SettleStep::Wait);
        // 기다리지 않을 때 온 답도 무시한다.
        assert!(!SettleState::default().answer(0));
    }

    const LONG: Duration = Duration::from_secs(5);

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
        assert_eq!(w.wait(LONG, LONG, |_| {}), SettleEnd::Answered);
        assert!(start.elapsed() < Duration::from_secs(4));
        h.join().unwrap();
        // 끝난 token에 늦게 온 답은 받지 않는다.
        assert!(!w.answer(t));
        w.begin();
        assert_eq!(w.wait(Duration::from_millis(20), LONG, |_| {}), SettleEnd::TimedOut { alive: false });
    }

    /// 묻는 말에 답하는 화면을 한도보다 오래 기다리고, 카드로 물은 뒤 고른 것을 따른다. 목록이 같으면 한 번만 묻는다.
    #[test]
    fn settle_wait_asks_the_screen_and_follows_the_card() {
        for (order, end) in [(Order::Cancel, SettleEnd::Cancelled), (Order::Hurry, SettleEnd::Hurried)] {
            let w = SettleWait::default();
            let t = w.begin();
            let mut told = Vec::new();
            // 답하는 사이가 `limit`을 넘으면 죽은 화면으로 친다. 시험 기계가 잠깐 멈춰도 넘지 않게 넉넉히 둔다.
            let (limit, ping) = (Duration::from_millis(1500), Duration::from_millis(20));
            let start = Instant::now();
            let got = w.wait(limit, ping, |what| {
                match &what {
                    SettleTell::Ping => assert!(w.busy(t, doc())),
                    SettleTell::Ask(ids) => assert_eq!(*ids, doc()),
                }
                told.push(what);
                if start.elapsed() > 2 * limit {
                    w.order(order);
                }
            });
            assert_eq!(got, end);
            assert!(start.elapsed() >= 2 * limit);
            assert_eq!(told.iter().filter(|t| matches!(t, SettleTell::Ask(_))).count(), 1);
        }
    }

    /// 저장하는 동안: 그만두면 바로, 기다리지 않겠다고 하면 짧은 한도까지만 기다린다.
    #[test]
    fn flush_wait_follows_the_card() {
        let w = SettleWait::default();
        let (tx, rx) = sync_channel(1);
        let short = Duration::from_millis(50);
        let wait = |limit: Duration, hurry: Duration| w.wait_flush(&rx, Instant::now() + limit, &Limits { hurry, ..LIMITS }, Vec::new, |_| {});
        w.begin();
        assert!(!wait(short, LONG), "한도");
        w.order(Order::Hurry);
        let start = Instant::now();
        assert!(!wait(LONG, short));
        assert!(start.elapsed() < Duration::from_secs(4));
        w.order(Order::Cancel);
        assert!(!wait(LONG, LONG));
        assert!(start.elapsed() < Duration::from_secs(4));
        w.begin();
        tx.send(true).unwrap();
        assert!(wait(LONG, LONG));
    }

    /// 카드에서 고른 것은 끝내는 중에만 듣는다. 끝내는 중이 아니면 "저장하지 않고 끝내기"는 바로 끝낸다.
    #[test]
    fn the_card_is_heard_only_while_quitting() {
        let gate = ExitGate::default();
        assert!(!gate.order(Order::Cancel));
        gate.step(true, false);
        assert!(gate.order(Order::Cancel));
        assert!(gate.settle.cancelled());
        gate.set(Phase::Idle);
        gate.step(true, false);
        assert!(!gate.settle.cancelled(), "앞선 끝내기에서 고른 것은 잊는다");
    }

    fn ids(docs: &[&str]) -> Vec<String> {
        docs.iter().map(|d| d.to_string()).collect()
    }

    /// 위험 카드의 "저장하지 않고 끝내기": 끝내기를 또 눌러 저장하는 중에 골라도 그 문서로는 다시 묻지 않는다. 새로 위험해진
    /// 문서는 묻는다.
    #[test]
    fn discarded_documents_are_not_asked_about_again() {
        for flushing in [false, true] {
            let gate = asked_to_restart();
            if flushing {
                gate.step(true, true);
            }
            assert_eq!(gate.choose(ids(&["d1"])), if flushing { Choice::Follow } else { Choice::Start });
            assert_eq!(gate.phase(), Phase::Flushing);
            assert!(!gate.settle.hurried(), "다른 문서의 저장은 서두르지 않는다");
            assert!(gate.settle.kept(&doc()).is_empty());
            assert_eq!(gate.settle.kept(&ids(&["d1", "d2"])), ids(&["d2"]));
            gate.decide(Phase::Confirmed);
            assert!(gate.restarting(), "다시 켜기를 물은 카드였다");
            assert_eq!(gate.last_flush(doc), None);
            assert_eq!(gate.last_flush(|| ids(&["d2"])), Some(EXIT_HURRY));
            assert_eq!(gate.choose(doc()), Choice::Leave);
        }
        // 다음 끝내기는 새로 묻는다.
        let gate = ExitGate::default();
        gate.choose(doc());
        gate.set(Phase::Idle);
        gate.step(true, false);
        assert_eq!(gate.settle.kept(&doc()), doc());
        // 기다리는 카드의 "기다리지 않고 끝내기".
        assert_eq!(gate.choose(vec![]), Choice::Follow);
        assert!(gate.settle.hurried());
    }

    /// 버린 문서는 저장하지도 기다리지도 않는다. 카드가 떠 있는 동안 다른 문서에 친 글은 저장한다.
    #[test]
    fn discarding_still_saves_the_other_documents() {
        for (left, log) in [(ids(&["d1"]), "s"), (ids(&["d1", "d2"]), "sfs")] {
            let gate = ExitGate::default();
            let mut h = quitting(&gate);
            gate.choose(doc());
            *h.left.borrow_mut() = left;
            h.on_save = Box::new(|h| {
                *h.left.borrow_mut() = doc();
                Some(true)
            });
            gate.finish(&h, true, &SHORT);
            assert_eq!(*h.log.borrow(), log);
        }
        // 저장하는 중에 골랐다: 버린 문서의 저장이 돌아오지 않아도 끝난다.
        let gate = ExitGate::default();
        let mut h = quitting(&gate);
        *h.left.borrow_mut() = doc();
        h.on_save = Box::new(|h| {
            h.gate.choose(doc());
            None
        });
        let start = Instant::now();
        gate.finish(&h, true, &Limits { flush: LONG, ..SHORT });
        assert!(start.elapsed() < Duration::from_secs(4));
        assert!(h.cards.borrow().is_empty());
    }

    /// 마무리에서 저장으로 넘어가도 카드에는 지금 기다리는 문서가 적힌다.
    #[test]
    fn the_card_names_follow_what_is_left() {
        let w = SettleWait::default();
        let t = w.begin();
        w.lock().told = doc();
        assert!(w.busy(t, vec![]));
        let (_tx, rx) = sync_channel(1);
        let mut cards = Vec::new();
        let start = Instant::now();
        w.wait_flush(&rx, start + LONG, &SHORT, || ids(&["d2"]), |what| match what {
            SettleTell::Ping if start.elapsed() < LONG => assert!(w.busy(t, vec![])),
            SettleTell::Ping => w.order(Order::Cancel),
            SettleTell::Ask(docs) => {
                cards.push(docs);
                w.order(Order::Cancel);
            }
        });
        assert_eq!(cards, [ids(&["d2"])]);
    }

    /// 버리기로 한 문서에 남은 일은 기다리지 않는다.
    #[test]
    fn work_left_in_a_discarded_document_is_not_waited_for() {
        let (mut s, t, start) = begun();
        s.busy(t, doc(), start + Duration::from_secs(20));
        assert_eq!(step_at(&s, start, 20_000), SettleStep::Ask);
        s.discard(doc());
        assert_eq!(step_at(&s, start, 20_000), SettleStep::End(SettleEnd::TimedOut { alive: true }));
        s.busy(t, ids(&["d1", "d2"]), start + Duration::from_secs(20));
        assert_eq!(step_at(&s, start, 20_000), SettleStep::Ask);
        assert_eq!(s.news(&s.owing), Some(ids(&["d2"])));
    }

    /// 카드로 묻는 동안 온 로그아웃: 미뤄 둔 답을 꺼내 곧 답한다. 끝내기는 그대로 이어진다.
    #[test]
    fn a_logout_during_the_card_is_not_held() {
        let gate = ExitGate::default();
        gate.step(true, false);
        assert_eq!(gate.step_quit(true, true).1, QuitAnswer::Later);
        assert!(gate.take_held());
        assert_eq!(gate.phase(), Phase::Flushing);
        assert!(!gate.decide(Phase::Confirmed), "두 번 답하지 않는다");
    }

    /// 저장을 시킬 때 부르는 것. 값을 주면 저장의 결과로 삼는다.
    type OnSave<'a> = Box<dyn Fn(&Fake) -> Option<bool> + 'a>;

    /// 앱 없이 도는 끝내기. `on_*`은 그 일을 시킬 때마다 부른다.
    struct Fake<'a> {
        gate: &'a ExitGate,
        left: RefCell<Vec<String>>,
        /// 시킨 일의 차례: 마무리 s, 저장 f.
        log: RefCell<String>,
        cards: RefCell<Vec<Vec<String>>>,
        /// 화면이 답하는가.
        alive: Cell<bool>,
        on_settle: Box<dyn Fn(&Fake) + 'a>,
        on_save: OnSave<'a>,
        on_ping: Box<dyn Fn(&Fake) + 'a>,
        never: RefCell<Vec<std::sync::mpsc::SyncSender<bool>>>,
    }

    impl Host for Fake<'_> {
        fn settle(&self, token: u64) -> bool {
            self.log.borrow_mut().push('s');
            (self.on_settle)(self);
            if self.alive.get() {
                self.gate.settled(token);
            }
            self.alive.get()
        }

        fn tell(&self, token: u64, what: SettleTell) {
            match what {
                SettleTell::Ping => {
                    if self.alive.get() {
                        self.gate.busy(token, vec![]);
                    }
                    (self.on_ping)(self);
                }
                SettleTell::Ask(docs) => self.cards.borrow_mut().push(docs),
            }
        }

        fn left(&self) -> Vec<String> {
            self.left.borrow().clone()
        }

        fn save(&self, _: Duration) -> Receiver<bool> {
            self.log.borrow_mut().push('f');
            let (tx, rx) = sync_channel(1);
            match (self.on_save)(self) {
                Some(ok) => tx.send(ok).unwrap(),
                None => self.never.borrow_mut().push(tx),
            }
            rx
        }
    }

    const SHORT: Limits = Limits {
        settle: Duration::from_secs(3),
        ping: Duration::from_millis(10),
        again: Duration::from_millis(80),
        pause: Duration::from_millis(1),
        flush: Duration::from_millis(250),
        hurry: Duration::from_millis(30),
    };

    fn quitting(gate: &ExitGate) -> Fake<'_> {
        gate.step(true, false);
        Fake {
            gate,
            left: RefCell::default(),
            log: RefCell::default(),
            cards: RefCell::default(),
            alive: Cell::new(true),
            on_settle: Box::new(|_| {}),
            on_save: Box::new(|_| Some(true)),
            on_ping: Box::new(|_| {}),
            never: RefCell::default(),
        }
    }

    /// 저장하는 동안 핵심부에 들어온 고침도, 화면에만 있던 글도 저장한 뒤에 끝낸다.
    #[test]
    fn text_typed_while_saving_is_saved_before_leaving() {
        let gate = ExitGate::default();
        let mut h = quitting(&gate);
        // 첫 저장이 끝났을 때 새 고침이 핵심부에 있고, 두 번째 마무리가 화면의 글을 하나 더 넣는다.
        h.on_save = Box::new(|h| {
            *h.left.borrow_mut() = if h.log.borrow().as_str() == "sf" { doc() } else { vec![] };
            Some(true)
        });
        assert!(!gate.finish(&h, true, &SHORT));
        assert_eq!(*h.log.borrow(), "sfsfs");
        let mut h = quitting(&gate);
        h.on_settle = Box::new(|h| {
            if h.log.borrow().len() == 3 {
                *h.left.borrow_mut() = doc();
            }
        });
        h.on_save = Box::new(|h| {
            h.left.borrow_mut().clear();
            Some(true)
        });
        gate.finish(&h, true, &SHORT);
        assert_eq!(*h.log.borrow(), "sfsfs");
        assert!(h.cards.borrow().is_empty());
    }

    /// 저장이 오래 걸리거나 이어 쳐서 끝나지 않으면 카드로 묻고, 고를 때까지 기다린다. 저장 한도가 지나도 묻지 않고 끝내지 않는다.
    #[test]
    fn unsaved_edits_are_asked_about_instead_of_leaving() {
        // 저장이 돌아오지 않는다 / 한도까지 못 했다고 돌아온다 / 저장해도 새 고침이 이어진다.
        for saved in [None, Some(false), Some(true)] {
            for order in [Order::Cancel, Order::Hurry] {
                let gate = ExitGate::default();
                let mut h = quitting(&gate);
                *h.left.borrow_mut() = doc();
                h.on_save = Box::new(move |_| saved);
                let start = Instant::now();
                let choose = move |h: &Fake| {
                    if start.elapsed() > 3 * SHORT.flush {
                        assert!(h.gate.order(order));
                    }
                };
                h.on_ping = Box::new(choose);
                h.on_settle = Box::new(choose);
                assert!(!gate.finish(&h, true, &SHORT));
                assert!(start.elapsed() > 3 * SHORT.flush, "{saved:?}");
                assert_eq!(*h.cards.borrow(), [doc()], "{saved:?}");
                assert_eq!(gate.settle.cancelled(), order == Order::Cancel);
            }
        }
    }

    /// 물을 수 없으면(창이 없거나 화면이 멈췄거나 도중에 멈춤) 저장 한도까지만 하고 끝난다.
    #[test]
    fn unsaved_edits_do_not_hold_the_app_when_nobody_can_answer() {
        for saved in [None, Some(false), Some(true)] {
            for how in ["창 없음", "멈춘 화면", "묻고 나서 멈춤"] {
                let gate = ExitGate::default();
                let mut h = quitting(&gate);
                *h.left.borrow_mut() = doc();
                h.on_save = Box::new(move |_| saved);
                h.alive.set(how == "묻고 나서 멈춤");
                let dies = |h: &Fake| {
                    if !h.cards.borrow().is_empty() {
                        h.alive.set(false);
                    }
                };
                h.on_ping = Box::new(dies);
                h.on_settle = Box::new(dies);
                // 붐비는 기계에서도 멈추기 앞에 물을 틈을 둔다.
                let l = if h.alive.get() {
                    Limits { settle: Duration::from_millis(1000), flush: Duration::from_millis(1500), ..SHORT }
                } else {
                    SHORT
                };
                let start = Instant::now();
                let silent = gate.finish(&h, how != "창 없음", &l);
                assert!(start.elapsed() >= l.flush, "{how} {saved:?}");
                assert!(start.elapsed() < Duration::from_secs(20), "{how} {saved:?}");
                assert_eq!(silent, how != "창 없음", "{how} {saved:?}");
                assert_eq!(h.cards.borrow().len(), usize::from(how == "묻고 나서 멈춤"), "{how} {saved:?}");
            }
        }
    }

    /// "기다리지 않고 끝내기"는 한 번만 저장한다.
    #[test]
    fn hurrying_saves_only_once() {
        let gate = ExitGate::default();
        let mut h = quitting(&gate);
        *h.left.borrow_mut() = doc();
        h.on_settle = Box::new(|h| assert!(h.gate.order(Order::Hurry)));
        gate.finish(&h, true, &SHORT);
        assert_eq!(*h.log.borrow(), "sf");
    }

    /// 핵심부까지 이어서: 저장하는 동안 친 글이 다시 연 파일에 있다.
    #[test]
    fn text_typed_while_saving_is_in_the_file() {
        use bitgeul_core::config::CoreConfig;
        use bitgeul_core::protocol::{EditCmd, TextPos};
        let base = std::env::temp_dir().join(format!("bitgeul-exit-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let files = bitgeul_core::testkit::write_fixture_dir(&base.join("fix")).unwrap();
        let file = files.iter().find(|p| p.ends_with("four-pages.hwpx")).unwrap();
        let at = |offset| TextPos { section: 0, para: 0, offset, cell: vec![] };
        let open = |dir: &str| {
            let core = Arc::new(Core::with_config(CoreConfig::new(base.join(dir))));
            let id = core.docs.open_path(file).doc_id;
            core.docs.wait_settled(&id, Duration::from_secs(30)).unwrap();
            (core, id)
        };
        let (core, id) = open("data");
        let put = |text: &str| core.docs.edit(&id, vec![EditCmd::InsertText { at: at(0), text: text.into() }]).map(|_| ()).unwrap();
        put("다");
        let gate = ExitGate::default();
        let mut h = quitting(&gate);
        h.on_settle = Box::new(|h| if h.log.borrow().len() == 3 { put("가") });
        h.on_save = Box::new(|h| {
            let ok = core.docs.flush_all(Duration::from_secs(30));
            if h.log.borrow().len() == 2 {
                put("나");
            }
            Some(ok)
        });
        let h = CoreHost(h, &core);
        gate.finish(&h, true, &LIMITS);
        assert_eq!(unsaved(&core), Vec::<String>::new());
        drop(h);
        let (again, id) = open("again");
        assert_eq!(again.docs.text(&id, at(0), at(3)).unwrap(), "가나다");
        let _ = std::fs::remove_dir_all(&base);
    }

    /// 남은 문서를 진짜 핵심부에 묻는다.
    struct CoreHost<'a>(Fake<'a>, &'a Core);

    impl Host for CoreHost<'_> {
        fn settle(&self, token: u64) -> bool {
            self.0.settle(token)
        }
        fn tell(&self, token: u64, what: SettleTell) {
            self.0.tell(token, what)
        }
        fn left(&self) -> Vec<String> {
            unsaved(self.1)
        }
        fn save(&self, limit: Duration) -> Receiver<bool> {
            self.0.save(limit)
        }
    }

    /// 끝내기로 한 뒤 앱이 꺼지기 직전까지 핵심부에 들어온 고침도 저장한다. 기다리지 않겠다고 했으면 두지 않는다.
    #[test]
    fn edits_that_arrive_after_the_decision_are_saved_at_exit() {
        let gate = ExitGate::default();
        assert_eq!(gate.last_flush(Vec::new), Some(EXIT_FLUSH), "문지기를 거치지 않은 끝내기");
        gate.step(true, false);
        gate.settle.begin();
        assert_eq!(gate.last_flush(Vec::new), Some(EXIT_FLUSH));
        gate.decide(Phase::Confirmed);
        assert_eq!(gate.last_flush(Vec::new), None);
        assert_eq!(gate.last_flush(doc), Some(EXIT_HURRY));
        gate.settle.order(Order::Hurry);
        assert_eq!(gate.last_flush(doc), None);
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
