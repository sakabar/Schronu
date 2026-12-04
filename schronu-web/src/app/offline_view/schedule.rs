use super::{Action, DisplayTimezone, OfflineState};
use crate::app::component::{DisplayTimezoneSettings, OfflineMenuAction};
use crate::app::component_models::browser_now_epoch_ms;
use crate::app::list_view::{
    AllTasksViewStatus, CompletedListView, DateButtonViewModel, ListModeControl, ListScreen,
    ListView,
};
use crate::app::repetition_skip_view::{skip_settings, SkipSettings};
use crate::client::date_buttons::{logical_date_buttons_for_mode, scheduled_date_button};
use crate::client::date_input::DateInputState;
use crate::client::state::{ListMode, ListSelection};
use crate::client::view_projection::{project_daily_rows, project_offline_all_task_rows};
use crate::client::view_state::ViewState;
use chrono::NaiveDate;
use dioxus::prelude::*;
use std::collections::BTreeMap;
use std::rc::Rc;

#[component]
pub(super) fn Schedule(
    state: Rc<OfflineState>,
    date: String,
    mut list_selection: Signal<ListSelection>,
    mut view: Signal<ViewState>,
    mut date_error: Signal<Option<String>>,
    mut deviation_order: Signal<bool>,
    mut completed_ascending: Signal<bool>,
    timezone: Signal<DisplayTimezone>,
    today: Option<NaiveDate>,
    blocked: bool,
    on_action: EventHandler<Action>,
    on_select: EventHandler<(String, String)>,
    offline_action: OfflineMenuAction,
    on_sync: EventHandler<()>,
) -> Element {
    let mode = view.read().list_mode;
    let filter = view.read().task_name_filter.clone();
    let date_input = view.read().date_input_text.clone();
    let base = today
        .map(|day| day.to_string())
        .unwrap_or_else(|| state.bundle.snapshot.logical_date.clone());
    let on_select_date = move |date| on_select.call((date, String::new()));
    let on_date_input_change = move |text| {
        date_error.set(None);
        view.write().date_input_text = text;
    };
    let input_base = base.clone();
    let on_submit_date_input = move |_| {
        let mut input = DateInputState::default();
        input.edit(view.peek().date_input_text.clone());
        if let Some(date) = input.submit_for_mode(&input_base, mode) {
            on_select.call((date, input.text().to_owned()));
        } else {
            date_error.set(input.error().map(|reason| reason.to_string()));
        }
    };
    let on_filter_change = move |text| view.write().task_name_filter = text;
    let display_offset = use_callback(move |epoch| timezone.read().offset_at(epoch));
    let content = if mode == ListMode::Completed {
        let dates = logical_date_buttons_for_mode(&base, ListMode::Completed)
            .unwrap_or_default()
            .into_iter()
            .map(|day| DateButtonViewModel {
                selected: day.logical_date == date,
                logical_date: day.logical_date,
                label: day.label,
            })
            .collect();
        rsx! {
            CompletedListView {
                dates, offline_rows: state.completions_on(&date), selected_logical_date: date.clone(),
                ascending: completed_ascending(), display_offset,
                on_toggle_order: move |_| { let next = !completed_ascending(); completed_ascending.set(next); },
                date_input_text: date_input, date_input_error: date_error(), filter_text: filter,
                on_select_date, on_date_input_change, on_submit_date_input, on_filter_change,
            }
        }
    } else {
        let dates = state
            .bundle
            .days
            .keys()
            .filter_map(|key| {
                let day = NaiveDate::parse_from_str(key, "%Y-%m-%d").ok()?;
                let label = today.map_or_else(
                    || key.clone(),
                    |today| scheduled_date_button(day, today).label,
                );
                Some(DateButtonViewModel {
                    logical_date: key.clone(),
                    label,
                    selected: key == &date,
                })
            })
            .collect();
        let all_selected = list_selection() == ListSelection::All;
        let offset_at = |epoch| timezone.read().offset_at(epoch);
        let (mut rows, matching_task_count) = if all_selected {
            let all = project_offline_all_task_rows(&state, &filter, deviation_order(), &offset_at);
            (all.rows, Some(all.matching_task_count))
        } else {
            (
                project_daily_rows(
                    state.visible_schedule(&date),
                    Some(&date),
                    Some(&state.bundle.snapshot),
                    &offset_at,
                    true,
                ),
                None,
            )
        };
        for row in &mut rows {
            if let Some(id) = row.task.task_id.as_deref() {
                row.is_leaf = state.effective_leaf(id, row.is_leaf);
            }
        }
        let statuses: BTreeMap<_, _> = rows
            .iter()
            .filter_map(|row| {
                let id = row.task.task_id.as_ref()?;
                state.needs_review(id).then(|| (id.clone(), "要確認"))
            })
            .collect();
        let active_task_ids = state
            .sessions
            .iter()
            .map(|session| session.task_id.clone())
            .collect();
        rsx! {
            ListView {
                dates, rows, active_task_ids, offline_row_status: statuses,
                all_tasks_status: all_selected.then_some(AllTasksViewStatus::Loaded),
                unsaved_date: (!all_selected && !state.bundle.days.contains_key(&date)).then(|| date.clone()),
                matching_task_count,
                deviation_order: deviation_order(),
                on_toggle_deviation_order: move |_| { let next = !deviation_order(); deviation_order.set(next); },
                mutations_locked: blocked, now_epoch_ms: browser_now_epoch_ms(),
                date_input_text: date_input, date_input_error: date_error(), filter_text: filter,
                on_select_date, on_date_input_change, on_submit_date_input, on_filter_change,
                on_select_all_tasks: move |_| list_selection.set(ListSelection::All),
                on_start_session: move |(task, _): (crate::SessionTask, bool)| on_action.call(Action::Start(task.task_id)),
            }
        }
    };
    let date_basis = timezone.read().list_date_label();
    rsx! {
        ListScreen { focus_blocked: false,
            div { class: "list-toolbar",
                ListModeControl {
                    selected_mode: mode, on_switch_list_mode: move |next| {
                        if mode == next { return; }
                        if next == ListMode::Completed && list_selection() == ListSelection::All {
                            on_select.call((base.clone(), String::new()));
                        }
                        date_error.set(None);
                        view.write().list_mode = next;
                    }
                }
                DisplayTimezoneSettings { timezone, offline_action, on_offline_action: on_sync,
                    skip_settings: (mode == ListMode::Scheduled).then(|| rsx! {
                        SkipSettings {
                            settings: skip_settings(&state.bundle.load.repetition_skip_sources, &|ms| timezone.read().offset_at(ms)),
                            read_only: true, blocked: true,
                        }
                    }),
                }
            }
            if let Some(label) = date_basis {
                p { class: "list-date-basis", "{label}" }
            }
            {content}
        }
    }
}
