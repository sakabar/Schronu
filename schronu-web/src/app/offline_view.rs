use super::carry_lock_view::{CarryLockBar, CarryLockViewModel};
use super::component::{BufferPanel, DisplayTimezone, NavigationTabs, OfflineMenuAction};
use super::component_models::{browser_monotonic_now_ms, browser_now_epoch_ms};
use super::component_runtime::load_date_input_text;
use super::load_view::LoadView;
use super::long_press_browser::BrowserLongPressScheduler;
use super::long_press_controller::LongPressSchedulerHandle;
use super::obsidian::{
    browser_supports_obsidian, launch_obsidian_uri, offline_obsidian_uri, open_offline_obsidian,
};
use super::session_links::{open_session_link, saved_session_uri};
use super::session_view::{OfflineSessionDetails, SessionAction, SessionActionKind, SessionView};
use super::task_name::display_task_name;
use super::timer_shortcut::{
    browser_supports_timer_shortcut, launch_timer_url, open_offline_timer,
};
use crate::client::carry_lock::{load_carry_lock, CarryLockMode};
use crate::client::date_input::DateInputState;
use crate::client::local_time::{jst_logical_date_with_start, JAPAN_UTC_OFFSET_MINUTES};
use crate::client::offline::{format_jst, OfflineState};
use crate::client::state::{ActiveTab, ListMode, ListSelection};
use crate::client::time_model::session_timing;
use crate::client::view_projection::project_session_card_with_start;
use crate::client::view_state::{load_view_state, store_view_state};
use crate::client::work_sessions::BrowserLocalStorage;
use crate::OfflineOperationKind;
use chrono::NaiveDate;
use dioxus::prelude::*;
use schronu_shared::task_name::is_http_task_link;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

mod schedule;
use schedule::Schedule;
use wasm_bindgen::prelude::*;

#[wasm_bindgen]
extern "C" {
    #[wasm_bindgen(catch, js_namespace = crypto, js_name = randomUUID)]
    fn random_operation_id() -> Result<String, JsValue>;
}

enum Action {
    Start(String),
    Finish(String, OfflineOperationKind),
    Restart(String),
    Release(String),
    DiscardConflict(String),
}

fn apply(state: &mut OfflineState, action: Action, now: i64) -> Result<(), &'static str> {
    match action {
        Action::Start(id) => state.start(&id, now),
        Action::Finish(id, kind) => {
            let operation_id =
                random_operation_id().map_err(|_| "操作IDを生成できませんでした。")?;
            state.finish(&id, kind, now, operation_id)
        }
        Action::Restart(id) => state.restart(&id, now),
        Action::Release(id) => {
            state.release(&id);
            Ok(())
        }
        Action::DiscardConflict(id) => {
            state.discard_conflict(&id);
            Ok(())
        }
    }
}

#[component]
pub(super) fn OfflineView(
    state: OfflineState,
    busy: bool,
    on_change: EventHandler<OfflineState>,
    on_sync: EventHandler<()>,
) -> Element {
    let timezone = use_signal(DisplayTimezone::restore);
    let offset_at = use_callback(move |epoch: i64| timezone.read().offset_at(epoch));
    let mut view = use_signal(|| {
        state.restore_view(
            load_view_state(&BrowserLocalStorage).into_state(),
            browser_now_epoch_ms(),
        )
    });
    let snapshot = state.bundle.snapshot.clone();
    use_effect(use_reactive((&snapshot,), move |(snapshot,)| {
        if view.peek().snapshot != snapshot {
            view.write().snapshot = snapshot;
        }
    }));
    let mut view_save_failed = use_signal(|| false);
    use_effect(move || {
        view_save_failed.set(store_view_state(&BrowserLocalStorage, &view.read()).is_err());
    });
    let mut list_selection = use_signal(|| ListSelection::Date);
    let mut date_error = use_signal(|| None::<String>);
    let deviation_order = use_signal(|| false);
    let completed_ascending = use_signal(|| false);
    let select_date = use_callback(move |(date, input): (String, String)| {
        let mut view = view.write();
        view.selected_logical_date = Some(date);
        view.date_input_text = input;
        date_error.set(None);
        list_selection.set(ListSelection::Date);
    });
    let switch_tab = use_callback(move |next| {
        let previous_mode = view.peek().list_mode;
        view.write()
            .switch_offline_tab(next, browser_now_epoch_ms());
        if next == ActiveTab::List && previous_mode != view.peek().list_mode {
            list_selection.set(ListSelection::Date);
        }
    });
    super::component::use_tab_shortcuts(move |key| {
        let next = super::component::adjacent_tab(view.peek().active_tab, key, true)?;
        switch_tab.call(next);
        Some(())
    });
    let mut now_ms = use_signal(browser_now_epoch_ms);
    let today = use_memo(move || {
        jst_logical_date_with_start(now_ms(), view.read().snapshot.start_of_day_minutes)
    });
    let mut local_error = use_signal(|| None::<&'static str>);
    let mut lock = use_signal(|| load_carry_lock(&BrowserLocalStorage));
    let scheduler = use_hook(|| LongPressSchedulerHandle::new(BrowserLongPressScheduler));
    let mut observed_monotonic = use_signal(browser_monotonic_now_ms);
    use_future(move || async move {
        loop {
            gloo_timers::future::TimeoutFuture::new(1_000).await;
            now_ms.set(browser_now_epoch_ms());
            if matches!(lock.peek().mode(), CarryLockMode::ArmedUntil(_)) {
                let now = browser_monotonic_now_ms();
                lock.write().observe_monotonic_time(now);
                observed_monotonic.set(now);
            }
        }
    });
    let count = state.sessions.len();
    let mut previous_count = use_signal(|| count);
    use_effect(use_reactive((&count,), move |(count,)| {
        let previous = *previous_count.peek();
        if count > previous {
            view.write().task_name_filter.clear();
            if previous == 0 {
                lock.write().relock();
            }
            switch_tab.call(ActiveTab::Session);
        } else if view.write().return_to_today_after_session_removal(
            previous,
            count,
            browser_now_epoch_ms(),
        ) {
            list_selection.set(ListSelection::Date);
            date_error.set(None);
        }
        previous_count.set(count);
    }));
    let lock_model = CarryLockViewModel::new(lock.read().mode(), observed_monotonic());
    let lock_warning = lock.read().warning().map(str::to_owned);
    let blocked = busy || lock_model.mutations_locked();
    let authorize = use_callback(move |()| {
        if busy {
            return false;
        }
        let now = browser_monotonic_now_ms();
        let mut guard = lock.write();
        guard.observe_monotonic_time(now);
        guard.authorize_mutation(now)
    });
    let state = Rc::new(state);
    let for_actions = state.clone();
    let on_action = use_callback(move |action: Action| {
        if matches!(action, Action::Start(_)) {
            if busy {
                return;
            }
            lock.write()
                .observe_monotonic_time(browser_monotonic_now_ms());
        } else if !authorize.call(()) {
            return;
        }
        let now = browser_now_epoch_ms();
        let mut candidate = (*for_actions).clone();
        match apply(&mut candidate, action, now) {
            Ok(()) => {
                local_error.set(None);
                on_change.call(candidate);
            }
            Err(message) => local_error.set(Some(message)),
        }
    });
    let last_date = state
        .bundle
        .days
        .keys()
        .next_back()
        .cloned()
        .unwrap_or_default();
    let saved = format_jst(state.bundle.snapshot.observed_at_epoch_ms, "%m/%d %H:%M");
    let pending = state.pending.len();
    let active_tab = view.read().active_tab;
    let selected_date = view
        .read()
        .selected_logical_date
        .clone()
        .unwrap_or_else(|| state.bundle.snapshot.logical_date.clone());
    let today = today();
    let current_logical_date = today
        .map(|day| day.to_string())
        .unwrap_or_else(|| state.bundle.snapshot.logical_date.clone());
    let on_select_date = move |date| select_date.call((date, String::new()));
    let on_date_input_change = move |text| {
        date_error.set(None);
        view.write().date_input_text = text;
    };
    let submission_base = current_logical_date.clone();
    let submit_date_input = use_callback(move |input_mode: ListMode| {
        let mut input = DateInputState::default();
        input.edit(view.peek().date_input_text.clone());
        if let Some(date) = input.submit_for_mode(&submission_base, input_mode) {
            select_date.call((date, input.text().to_owned()));
        } else {
            date_error.set(input.error().map(|reason| reason.to_string()));
        }
    });
    rsx! {
        main { class: "shell offline-shell", id: "schronu-web-ready",
            if view_save_failed() { p { class: "error", role: "alert", "画面状態を保存できませんでした。" } }
            if let Some(error) = local_error() { p { class: "error", role: "alert", "{error}" } }
            if let Some(error) = lock_warning { p { class: "error", role: "alert", "{error}" } }
            if !state.conflicts.is_empty() {
                ConflictList { state: state.clone(), blocked, on_action }
            }
            if active_tab == ActiveTab::Session {
                CarryLockBar {
                    model: lock_model, scheduler: scheduler.clone(),
                    on_enable: move |_| lock.write().enable(&BrowserLocalStorage),
                    on_arm: move |_| lock.write().arm(browser_monotonic_now_ms()),
                    on_relock: move |_| lock.write().relock(),
                    on_disable: move |_| lock.write().disable(&BrowserLocalStorage),
                }
                Sessions { state: state.clone(), offset_at, blocked, busy, authorize, on_action }
            } else if active_tab == ActiveTab::List {
                Schedule { state: state.clone(), date: selected_date.clone(), view, list_selection, date_error, deviation_order, completed_ascending, timezone, today, current_logical_date, busy, on_action,
                    on_select: select_date,
                    on_select_date,
                    on_date_input_change,
                    submit_date_input,
                    offline_action: OfflineMenuAction::Sync { blocked, busy, saved, pending },
                    on_sync: move |_| if authorize.call(()) { on_sync.call(()) },
                }
            } else {
                LoadView {
                    rows: state.bundle.load.band_days.clone(),
                    routine_load_report: Some(state.bundle.load.routine_load.clone()),
                    observed_at_epoch_ms: Some(state.bundle.snapshot.observed_at_epoch_ms),
                    loading: false, error: None, offline_last_schedule_date: last_date.clone(),
                    offline_rho: rsx! { if let Ok(day) = selected_date.parse::<NaiveDate>() {
                        super::offline_rho_view::SavedRhoView { state: state.clone(), now_ms, day,
                            today,
                            date_input_text: view.read().date_input_text.clone(),
                            date_input_error: date_error(),
                            on_select_date,
                            on_date_input_change,
                            on_submit_date_input: move |_| submit_date_input.call(ListMode::Scheduled),
                            on_select: move |day: NaiveDate| select_date.call((day.to_string(), day.format("%Y/%-m/%-d").to_string())),
                        }
                    } },
                    on_refresh: move |_| {},
                    on_select_date: move |date: String| {
                        let input = load_date_input_text(&date, state.bundle.days.contains_key(&date));
                        select_date.call((date, input));
                        switch_tab.call(ActiveTab::List);
                    },
                }
            }
            NavigationTabs { active_tab, create_disabled: true,
                on_switch: move |next| switch_tab.call(next)
            }
        }
    }
}

#[component]
fn Sessions(
    state: Rc<OfflineState>,
    offset_at: Callback<i64, Option<i32>>,
    authorize: Callback<(), bool>,
    blocked: bool,
    busy: bool,
    on_action: EventHandler<Action>,
) -> Element {
    let mut now = use_signal(browser_now_epoch_ms);
    use_future(move || async move {
        loop {
            gloo_timers::future::TimeoutFuture::new(1_000).await;
            now.set(browser_now_epoch_ms());
        }
    });
    let epoch = now();
    let timer_supported = use_hook(browser_supports_timer_shortcut);
    let obsidian_supported = use_hook(browser_supports_obsidian);
    let timer_state = state.clone();
    let obsidian_state = state.clone();
    let mut open_link_error = use_signal(|| None::<&'static str>);
    let date = &state.bundle.snapshot.logical_date;
    let mut details = HashMap::new();
    let mut linkable_task_ids = HashSet::new();
    let mut obsidian_ready_task_ids = HashSet::new();
    let cards = state
        .sessions
        .iter()
        .map(|session| {
            let id = &session.task_id;
            if saved_task_link(&state, id).is_some() {
                linkable_task_ids.insert(id.clone());
            }
            if obsidian_supported
                && offline_obsidian_uri(&state.bundle.obsidian_search_uris, id).is_some()
            {
                obsidian_ready_task_ids.insert(id.clone());
            }
            let timing = session_timing(
                session.started_at_epoch_ms,
                session.estimated_work_seconds_at_start,
                session.actual_work_seconds_at_start,
                epoch,
            );
            details.insert(
                id.clone(),
                OfflineSessionDetails {
                    can_split: state.bundle.splittable_task_ids.contains(id)
                        && timing.elapsed_seconds > 0,
                },
            );
            let mut card = project_session_card_with_start(
                session,
                timing,
                epoch,
                false,
                &|ms| offset_at.call(ms),
                &|_| Some(JAPAN_UTC_OFFSET_MINUTES),
                state.bundle.snapshot.start_of_day_minutes,
            );
            card.manual_check_blocked = state.needs_review(id);
            card
        })
        .collect();
    let estimate_basis = if state.prior_day_estimate(epoch) {
        format!("前日以前の推定 ({date})")
    } else {
        format!("{date}の推定")
    };
    rsx! {
        if let Some(error) = open_link_error() {
            section { class: "error", role: "alert", p { "{error}" } }
        }
        BufferPanel { value: Some(state.display_buffer_seconds(epoch)), estimate_basis: Some(estimate_basis) }
        SessionView {
            sessions: cards, offline_sessions: details, global_blocked: blocked, mutations_locked: blocked,
            linkable_task_ids,
            on_open_link: move |id: String| {
                if let Some(url) = saved_task_link(&state, &id) {
                    open_link_error.set(open_session_link(url).err());
                }
            },
            obsidian_supported,
            obsidian_ready_task_ids,
            obsidian_server_busy: busy,
            on_open_obsidian: move |id: String| {
                open_offline_obsidian(
                    &obsidian_state.sessions, &obsidian_state.bundle.obsidian_search_uris,
                    browser_supports_obsidian(), busy, &id, launch_obsidian_uri,
                )
            },
            timer_shortcut_supported: timer_supported,
            on_open_timer: move |id: String| {
                open_offline_timer(&timer_state, &id, browser_now_epoch_ms(), browser_supports_timer_shortcut(),
                    || authorize.call(()), launch_timer_url)
            },
            on_auto_session: move |_| {},
            on_action: move |SessionAction { task_id, kind }| {
                let action = match kind {
                    SessionActionKind::RestartWithoutRecording => Action::Restart(task_id),
                    SessionActionKind::Discard => Action::Release(task_id),
                    SessionActionKind::Record => Action::Finish(task_id, OfflineOperationKind::Record),
                    SessionActionKind::WorkSlice => Action::Finish(task_id, OfflineOperationKind::Split),
                    SessionActionKind::Complete => Action::Finish(task_id, OfflineOperationKind::Complete),
                    SessionActionKind::CompleteWithoutRecording => Action::Finish(task_id, OfflineOperationKind::CompleteWithoutRecording),
                    SessionActionKind::ResumeCompletionConflict | SessionActionKind::ConfirmCompletionConflict => return,
                };
                on_action.call(action);
            },
        }
    }
}

fn saved_task_link<'a>(state: &'a OfflineState, id: &str) -> Option<&'a str> {
    saved_session_uri(&state.bundle.task_links, id).filter(|url| is_http_task_link(url))
}

#[component]
fn ConflictList(
    state: Rc<OfflineState>,
    blocked: bool,
    on_action: EventHandler<Action>,
) -> Element {
    let mut confirming = use_signal(|| None::<String>);
    rsx! {
        section { class: "offline-conflicts", aria_label: "同期で要確認となった記録",
            for (id, reason) in &state.conflicts {
                {
                    let id = id.clone();
                    let name = display_task_name(state.review_task_name(&id).unwrap_or(&id));
                    let choose = id.clone();
                    let discard = id.clone();
                    rsx! { article { key: "{id}",
                        strong { "要確認・{name}" }
                        p { "{reason}" }
                        ul {
                            for op in state.pending.iter().filter(|op| op.task_id == id) {
                                {
                                    let action = match op.kind {
                                        OfflineOperationKind::Record => "記録して解除",
                                        OfflineOperationKind::Split => "記録して分割",
                                        OfflineOperationKind::Complete => "記録して完了",
                                        OfflineOperationKind::CompleteWithoutRecording => "計測を破棄して完了",
                                    };
                                    let from = format_jst(op.started_at_epoch_ms, "%m/%d %H:%M:%S");
                                    let until = format_jst(op.ended_at_epoch_ms, "%m/%d %H:%M:%S");
                                    rsx! { li { key: "{op.operation_id}", "{action}・{from} ～ {until} JST" } }
                                }
                            }
                        }
                        if confirming().as_ref() == Some(&id) {
                            p { "このタスクの未送信記録をすべて端末から削除しますか?" }
                            button { r#type: "button", onclick: move |_| confirming.set(None), "キャンセル" }
                            button { r#type: "button", disabled: blocked,
                                onclick: move |_| { confirming.set(None); on_action.call(Action::DiscardConflict(discard.clone())); }, "削除を確定" }
                        } else {
                            button { r#type: "button", disabled: blocked, onclick: move |_| confirming.set(Some(choose.clone())), "手動で確認した記録を削除" }
                        }
                    } }
                }
            }
        }
    }
}
