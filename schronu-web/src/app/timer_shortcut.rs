#[cfg(any(test, all(feature = "web", target_arch = "wasm32")))]
use crate::client::{state::ClientState, time_model::session_timing};

#[cfg_attr(
    not(any(test, all(feature = "web", target_arch = "wasm32"))),
    allow(dead_code)
)]
pub(super) fn supports_timer_shortcut(platform: Option<&str>) -> bool {
    platform.is_some_and(|platform| {
        platform.starts_with("Mac") || matches!(platform, "iPad" | "iPhone")
    })
}

#[cfg(all(feature = "web", target_arch = "wasm32"))]
pub(super) fn browser_supports_timer_shortcut() -> bool {
    let Some(window) = web_sys::window() else {
        return false;
    };
    let navigator = window.navigator();
    supports_timer_shortcut(navigator.platform().ok().as_deref())
}

#[cfg_attr(
    not(any(test, all(feature = "web", target_arch = "wasm32"))),
    allow(dead_code)
)]
pub(super) fn timer_enabled(
    session: &crate::client::view_projection::SessionCardViewModel,
    global_blocked: bool,
    mutations_locked: bool,
    server_busy: bool,
) -> bool {
    session.remaining_seconds > 0
        && timer_available(session, global_blocked, mutations_locked, server_busy)
}

fn timer_available(
    session: &crate::client::view_projection::SessionCardViewModel,
    global_blocked: bool,
    mutations_locked: bool,
    server_busy: bool,
) -> bool {
    !global_blocked
        && !mutations_locked
        && !server_busy
        && !session.in_flight
        && !session.server_committed
        && !session.manual_check_blocked
        && session.completion_conflict.is_none()
}

#[cfg(any(test, all(feature = "web", target_arch = "wasm32")))]
pub(super) fn open_timer_shortcut(
    state: &mut ClientState,
    supported: bool,
    server_busy: bool,
    task_id: &str,
    now_epoch_ms: i64,
    monotonic_now_ms: u64,
    open: impl FnOnce(&str) -> Result<(), String>,
) -> Option<Result<(), String>> {
    state.observe_carry_lock_time(monotonic_now_ms);
    if !supported || server_busy || state.active_tab() != crate::client::state::ActiveTab::Session {
        return None;
    }
    if !state.authorize_carry_lock_mutation(monotonic_now_ms) {
        return None;
    }
    let session = state
        .sessions()
        .iter()
        .find(|session| session.task_id == task_id)?;
    let card = crate::client::view_projection::project_session_cards(state, 0)
        .into_iter()
        .find(|card| card.task_id == task_id)?;
    if !timer_available(
        &card,
        state.mutation_globally_blocked(),
        state.carry_lock_locked(),
        server_busy,
    ) {
        return None;
    }
    open_running_timer(session, now_epoch_ms, open)
}

#[cfg(any(test, all(feature = "web", target_arch = "wasm32")))]
pub(super) fn open_offline_timer(
    state: &crate::client::offline::OfflineState,
    id: &str,
    now_epoch_ms: i64,
    supported: bool,
    authorize: impl FnOnce() -> bool,
    open: impl FnOnce(&str) -> Result<(), String>,
) -> Option<Result<(), String>> {
    let session = state
        .sessions
        .iter()
        .find(|session| session.task_id == id)?;
    if !supported || state.needs_review(id) || !authorize() {
        return None;
    }
    open_running_timer(session, now_epoch_ms, open)
}

#[cfg(any(test, all(feature = "web", target_arch = "wasm32")))]
fn open_running_timer(
    session: &crate::client::work_sessions::WorkSession,
    now_epoch_ms: i64,
    open: impl FnOnce(&str) -> Result<(), String>,
) -> Option<Result<(), String>> {
    let remaining = session_timing(
        session.started_at_epoch_ms,
        session.estimated_work_seconds_at_start,
        session.actual_work_seconds_at_start,
        now_epoch_ms,
    )
    .remaining_seconds;
    if remaining <= 0 {
        return None;
    }
    let url = format!("shortcuts://run-shortcut?name=TimerForSchronu&input=text&text={remaining}");
    Some(open(&url))
}

#[cfg(all(feature = "web", target_arch = "wasm32"))]
pub(super) fn launch_timer_url(url: &str) -> Result<(), String> {
    let browser = web_sys::window().ok_or_else(|| "browserを利用できません。".to_owned())?;
    browser.location().assign(url).map_err(|_| {
        "タイマーを開けませんでした。ブラウザの設定を確認して再試行してください。".to_owned()
    })
}

#[cfg(test)]
#[test]
fn オフラインの時計は押下時の残秒と現在のロックや競合を確認する() {
    use crate::client::offline::tests::{family, TASK};
    let mut state = family();
    let start = state.bundle.snapshot.observed_at_epoch_ms;
    state.start(TASK, start).unwrap();
    let session = &state.sessions[0];
    let remaining = session_timing(
        start,
        session.estimated_work_seconds_at_start,
        session.actual_work_seconds_at_start,
        start + 3_500,
    )
    .remaining_seconds;
    let expected =
        format!("shortcuts://run-shortcut?name=TimerForSchronu&input=text&text={remaining}");
    assert!(remaining > 0);
    assert_eq!(
        open_offline_timer(
            &state,
            TASK,
            start + 3_500,
            true,
            || true,
            |url| {
                assert_eq!(url, expected);
                Ok(())
            }
        ),
        Some(Ok(()))
    );
    for (supported, unlocked, now) in [
        (false, true, start),
        (true, false, start),
        (true, true, start + 86_400_000),
    ] {
        assert_eq!(
            open_offline_timer(&state, TASK, now, supported, || unlocked, |_| panic!()),
            None
        );
    }
    state.mark_sync_conflict(TASK.to_owned(), "検証用の競合".into());
    assert_eq!(
        open_offline_timer(&state, TASK, start, true, || true, |_| panic!()),
        None
    );
}
