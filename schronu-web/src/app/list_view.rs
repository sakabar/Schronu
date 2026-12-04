use super::repetition_skip_view::{skip_request_for_row, SkipConfirmation};
use super::task_id_copy::TaskIdCopyButton;
use dioxus::prelude::*;
use std::rc::Rc;

use crate::client::completed::{CompletionId, CompletionRow};
use crate::client::state::ListMode;
use crate::client::time_model::format_hh_mm_ss;
#[cfg(test)]
pub(crate) use crate::client::view_projection::DeferConfirmationViewModel;
use crate::client::view_projection::ScheduleDisplayViewModel;
use crate::client::view_projection::{
    count_unique_list_tasks, format_display_time, task_name_matches,
};
pub(crate) use crate::client::view_projection::{DeferConfirmationKind, ListRowViewModel};
use crate::{CompletedTaskReport, DeadlineDisplayKind, DeferPlan, SessionTask, TaskDisplayKind};
use chrono::{Datelike, Local, NaiveDate, TimeZone};

#[derive(Clone, Debug, Eq, PartialEq)]
#[cfg_attr(not(all(feature = "web", target_arch = "wasm32")), allow(dead_code))]
pub enum AllTasksViewStatus {
    Loading,
    Loaded,
    Failed(String),
    Invalidated,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DateButtonViewModel {
    pub logical_date: String,
    pub label: String,
    pub selected: bool,
}

#[cfg(all(feature = "web", target_arch = "wasm32"))]
#[derive(Clone, Copy)]
struct ListEntryFocus {
    blocked: ReadSignal<bool>,
    pending: Signal<bool>,
}

#[cfg(all(feature = "web", target_arch = "wasm32"))]
#[component]
pub(super) fn ListScreen(focus_blocked: ReadSignal<bool>, children: Element) -> Element {
    let pending = use_signal(|| true);
    use_context_provider(|| ListEntryFocus {
        blocked: focus_blocked,
        pending,
    });
    rsx! { section { class: "list-screen", {children} } }
}

#[component]
pub(super) fn DeviationSortHeading(
    class: &'static str,
    descending: bool,
    on_toggle: EventHandler<()>,
) -> Element {
    rsx! {
        th { class, scope: "col",
            aria_sort: if descending { "descending" } else { "none" },
            label { class: "deviation-sort",
                input {
                    r#type: "checkbox",
                    checked: descending,
                    aria_label: "標準偏差の降順",
                    onchange: move |_| on_toggle.call(()),
                }
                "標準偏差"
                span { class: if descending { "deviation-arrow" } else { "deviation-arrow is-hidden" }, aria_hidden: "true", "↓" }
            }
        }
    }
}

#[component]
pub fn ListView(
    dates: Vec<DateButtonViewModel>,
    unsaved_date: Option<String>,
    offline_row_status: Option<std::collections::BTreeMap<String, &'static str>>,
    #[props(default)] deviation_order: bool,
    #[props(default)] on_toggle_deviation_order: EventHandler<()>,
    rows: Vec<ListRowViewModel>,
    #[props(default)] repetition_skip_sources: Vec<crate::RepetitionSkipSource>,
    #[props(default)] on_repetition_skip: EventHandler<crate::RepetitionSkipRequest>,
    #[props(default)] now_epoch_ms: i64,
    active_task_ids: Vec<String>,
    date_input_text: String,
    date_input_error: Option<String>,
    filter_text: String,
    #[props(default)] all_tasks_status: Option<AllTasksViewStatus>,
    #[props(default)] matching_task_count: Option<usize>,
    #[props(default)] mutations_locked: bool,
    #[props(default)] mutation_globally_blocked: bool,
    #[props(default)] server_actions_blocked: bool,
    on_select_date: EventHandler<String>,
    #[props(default)] on_select_all_tasks: EventHandler<()>,
    #[props(default)] on_retry_all_tasks: EventHandler<()>,
    on_date_input_change: EventHandler<String>,
    on_submit_date_input: EventHandler<()>,
    on_start_session: EventHandler<(SessionTask, bool)>,
    #[props(default)] on_defer_task: EventHandler<(String, DeferPlan)>,
    on_filter_change: EventHandler<String>,
) -> Element {
    let offline = offline_row_status.is_some();
    let search_available = matching_task_count.is_some()
        || all_tasks_status
            .as_ref()
            .is_none_or(|status| matches!(status, AllTasksViewStatus::Loaded));
    let all_selected = all_tasks_status.is_some();
    let mut matching_rows = rows;
    if !all_selected || matching_task_count.is_none() {
        matching_rows.retain(|row| task_name_matches(&filter_text, &row.task.task_name));
    }
    let show_separators = !deviation_order && (all_selected || filter_text.trim().is_empty());
    if deviation_order && !all_selected {
        matching_rows.sort_by_key(|row| std::cmp::Reverse(row.task.duration_stddev_seconds));
    }
    let task_count = matching_task_count.unwrap_or_else(|| count_unique_list_tasks(&matching_rows));
    let no_matches = !filter_text.trim().is_empty() && matching_rows.is_empty();
    let table_class = if all_selected {
        "task-table all-task-table"
    } else {
        "task-table"
    };
    let dates = dates
        .into_iter()
        .map(|mut date| {
            if all_selected {
                date.selected = false;
            }
            date
        })
        .collect::<Vec<_>>();

    rsx! {
        section { class: "task-list-view",
            nav { class: "date-pills", aria_label: "logical date",
                button {
                    class: if all_selected { "date-pill is-selected" } else { "date-pill" },
                    r#type: "button",
                    aria_pressed: all_selected,
                    onclick: move |_| on_select_all_tasks.call(()),
                    "全て"
                }
                for date in dates {
                    DateButton { date, disabled: server_actions_blocked, on_select_date }
                }
            }
            ListControls {
                date_input_text,
                date_input_error,
                filter_text,
                search_available,
                server_actions_blocked,
                on_date_input_change,
                on_submit_date_input,
                on_filter_change,
            }
            if let Some(status) = all_tasks_status.as_ref() {
                match status {
                    AllTasksViewStatus::Loading => rsx! {
                        p { class: "all-tasks-status", role: "status", "全てのタスクを取得中です。" }
                    },
                    AllTasksViewStatus::Failed(message) => rsx! {
                        div { class: "all-tasks-status", role: "alert",
                            p { "{message}" }
                            button { r#type: "button", onclick: move |_| on_retry_all_tasks.call(()), "再試行" }
                        }
                    },
                    AllTasksViewStatus::Invalidated => rsx! {
                        div { class: "all-tasks-status", role: "status",
                            p { "タスクが更新されました。自動再取得を待っています。" }
                        }
                    },
                    AllTasksViewStatus::Loaded => rsx! {},
                }
            }
            if let Some(date) = unsaved_date {
                p { role: "status", "{date} この日のデータは保存されていません。" }
            } else if search_available {
                div { class: "task-table-scroll",
                    table { class: table_class,
                        thead {
                            tr {
                                th { class: "session-heading", aria_label: "task操作", "" }
                                th { class: "schedule-heading", "予定" }
                                DeviationSortHeading {
                                    class: "deviation-heading",
                                    descending: deviation_order,
                                    on_toggle: on_toggle_deviation_order,
                                }
                                th { class: "task-heading", aria_label: "タスク {task_count}件",
                                    "タスク"
                                    span { class: "task-heading-count", " ({task_count})" }
                                }
                            }
                        }
                        tbody {
                            for row in matching_rows {
                                TaskRow {
                                    key: "{row.row_key}",
                                    show_separators,
                                    future_start: row.task.start_time_epoch_ms.is_some_and(|start| start > now_epoch_ms),
                                    active: row.task.task_id.as_ref().is_some_and(|row_task_id| {
                                        active_task_ids.iter().any(|task_id| task_id == row_task_id)
                                    }),
                                    status: row.task.task_id.as_ref().and_then(|id| offline_row_status.as_ref()?.get(id).copied()),
                                    skip_request: if offline { None } else { skip_request_for_row(&row.occurrence, &repetition_skip_sources) },
                                    row,
                                    mutations_locked,
                                    mutation_globally_blocked,
                                    server_actions_blocked: server_actions_blocked || offline,
                                    on_start_session,
                                    on_defer_task,
                                    on_repetition_skip,
                                }
                            }
                        }
                    }
                }
                if no_matches {
                    p { class: "task-filter-empty", role: "status", "一致するタスクがありません。" }
                }
            }
        }
    }
}

#[component]
pub fn ListModeControl(
    #[props(default)] completed_disabled: bool,
    selected_mode: ListMode,
    on_switch_list_mode: EventHandler<ListMode>,
) -> Element {
    rsx! {
        nav { class: "list-mode-control", role: "tablist", aria_label: "一覧の種類",
            ListModeButton {
                label: "予定",
                mode: ListMode::Scheduled,
                selected: selected_mode == ListMode::Scheduled,
                on_switch_list_mode,
            }
            ListModeButton {
                label: "完了",
                mode: ListMode::Completed,
                disabled: completed_disabled,
                selected: selected_mode == ListMode::Completed,
                on_switch_list_mode,
            }
        }
    }
}

#[component]
pub fn CompletedListView(
    dates: Vec<DateButtonViewModel>,
    report: Option<CompletedTaskReport>,
    offline_rows: Option<Vec<CompletionRow>>,
    #[props(default)] ascending: bool,
    #[props(default)] on_toggle_order: EventHandler<()>,
    #[props(default)] display_offset: Option<Callback<i64, Option<i32>>>,
    selected_logical_date: Option<String>,
    date_input_text: String,
    date_input_error: Option<String>,
    filter_text: String,
    #[props(default)] server_actions_blocked: bool,
    on_select_date: EventHandler<String>,
    on_date_input_change: EventHandler<String>,
    on_submit_date_input: EventHandler<()>,
    on_filter_change: EventHandler<String>,
) -> Element {
    let (rows, summary) = if let Some(rows) = offline_rows {
        let total = rows
            .iter()
            .map(|row| row.actual_work_seconds.map(i128::from))
            .sum::<Option<i128>>();
        let ratio = actual_estimate_percentage(
            rows.iter()
                .map(|row| (row.actual_work_seconds, row.estimated_work_seconds)),
        );
        (rows, Some(CompletionSummary::Offline { total, ratio }))
    } else {
        let summary = report.as_ref().map(|report| {
            CompletionSummary::Online(CompletedReportSummary {
                in_progress_actual_work_seconds: report.in_progress_actual_work_seconds,
                total_actual_work_seconds: report.total_actual_work_seconds,
                available_seconds: report.available_seconds,
                recorded_percentage: report.recorded_percentage,
                actual_estimate_percentage: actual_estimate_percentage(report.rows.iter().map(
                    |row| {
                        (
                            Some(row.actual_work_seconds),
                            Some(row.estimated_work_seconds),
                        )
                    },
                )),
            })
        });
        let rows = report
            .into_iter()
            .flat_map(|report| report.rows)
            .map(CompletionRow::from)
            .collect();
        (rows, summary)
    };
    let mut matching_rows = rows
        .into_iter()
        .filter(|row| task_name_matches(&filter_text, &row.task_name))
        .collect::<Vec<_>>();
    matching_rows.sort_by(|left, right| {
        let time_order = left.completed_at_epoch_ms.cmp(&right.completed_at_epoch_ms);
        let time_order = if ascending {
            time_order
        } else {
            time_order.reverse()
        };
        time_order.then_with(|| left.id.as_str().cmp(right.id.as_str()))
    });
    let no_matches = !filter_text.trim().is_empty() && matching_rows.is_empty();
    rsx! {
        section { class: "task-list-view completed-list-view",
            nav { class: "date-pills", aria_label: "logical date",
                for date in dates {
                    DateButton { date, disabled: server_actions_blocked, on_select_date }
                }
            }
            ListControls {
                date_input_text,
                date_input_error,
                filter_text,
                search_available: true,
                server_actions_blocked,
                on_date_input_change,
                on_submit_date_input,
                on_filter_change,
            }
            CompletedTaskTable {
                logical_date: selected_logical_date,
                display_offset,
                rows: matching_rows,
                ascending,
                on_toggle_order,
                summary,
                empty_message: no_matches.then_some("一致するタスクがありません。".to_owned()),
            }
        }
    }
}

#[component]
fn ListControls(
    date_input_text: String,
    date_input_error: Option<String>,
    filter_text: String,
    search_available: bool,
    server_actions_blocked: bool,
    on_date_input_change: EventHandler<String>,
    on_submit_date_input: EventHandler<()>,
    on_filter_change: EventHandler<String>,
) -> Element {
    rsx! {
        div { class: "list-controls",
            form {
                class: "date-jump-form",
                aria_label: "日付へ移動",
                onsubmit: move |event| {
                    event.prevent_default();
                    if !server_actions_blocked {
                        on_submit_date_input.call(());
                    }
                },
                div { class: "date-jump-controls",
                    input {
                        class: "date-jump-input",
                        r#type: "text",
                        value: date_input_text.clone(),
                        aria_label: "表示する日付",
                        aria_invalid: date_input_error.is_some(),
                        aria_describedby: date_input_error
                            .as_ref()
                            .map(|_| "date-input-error"),
                        placeholder: "例: 6/18",
                        autocomplete: "off",
                        oninput: move |event| on_date_input_change.call(event.value()),
                    }
                    button {
                        class: "date-jump-submit",
                        r#type: "submit",
                        disabled: date_input_text.trim().is_empty() || server_actions_blocked,
                        aria_label: "入力した日付を表示",
                        "→"
                    }
                }
            }
            if search_available {
                TaskNameFilter { filter_text, on_filter_change }
            }
            if let Some(ref error) = date_input_error {
                p { id: "date-input-error", class: "date-input-error", role: "alert", "{error}" }
            }
        }
    }
}

#[component]
fn TaskNameFilter(filter_text: String, on_filter_change: EventHandler<String>) -> Element {
    let mut filter_input = use_signal(|| None::<Rc<MountedData>>);
    #[cfg(all(feature = "web", target_arch = "wasm32"))]
    {
        let entry_focus = try_use_context::<ListEntryFocus>();
        use_effect(move || {
            let Some(mut entry_focus) = entry_focus else {
                return;
            };
            if !*entry_focus.pending.peek() || (entry_focus.blocked)() {
                return;
            }
            if let Some(input) = filter_input.cloned() {
                entry_focus.pending.set(false);
                spawn(async move {
                    let _ = input.set_focus(true).await;
                });
            }
        });
    }
    rsx! {
        div { class: "task-name-filter", role: "search",
            input {
                class: "task-name-filter-input",
                r#type: "text",
                value: filter_text.clone(),
                aria_label: "タスク名を検索",
                placeholder: "タスク名を検索",
                onmounted: move |element| filter_input.set(Some(element.data())),
                oninput: move |event| on_filter_change.call(event.value()),
            }
            if !filter_text.is_empty() {
                button {
                    class: "task-name-filter-clear",
                    r#type: "button",
                    aria_label: "検索文字列をクリア",
                    onclick: move |_| async move {
                        on_filter_change.call(String::new());
                        if let Some(input) = filter_input.cloned() {
                            let _ = input.set_focus(true).await;
                        }
                    },
                    "×"
                }
            }
        }
    }
}

#[component]
fn ListModeButton(
    #[props(default)] disabled: bool,
    label: &'static str,
    mode: ListMode,
    selected: bool,
    on_switch_list_mode: EventHandler<ListMode>,
) -> Element {
    rsx! {
        button {
            class: if selected { "list-mode-button is-selected" } else { "list-mode-button" },
            role: "tab",
            disabled,
            r#type: "button",
            aria_selected: selected,
            aria_pressed: selected,
            onclick: move |_| {
                if !disabled && !selected {
                    on_switch_list_mode.call(mode);
                }
            },
            "{label}"
        }
    }
}

#[component]
fn CompletedTaskTable(
    logical_date: Option<String>,
    display_offset: Option<Callback<i64, Option<i32>>>,
    rows: Vec<CompletionRow>,
    ascending: bool,
    on_toggle_order: EventHandler<()>,
    summary: Option<CompletionSummary>,
    empty_message: Option<String>,
) -> Element {
    let list_date = logical_date
        .as_deref()
        .and_then(|date| NaiveDate::parse_from_str(date, "%Y-%m-%d").ok());
    let title = list_date
        .map(|date| format!("{}月{}日の完了", date.month(), date.day()))
        .unwrap_or_else(|| "完了タスク".to_owned());
    let count = rows.len();
    let empty_message =
        empty_message.unwrap_or_else(|| "この日に完了したタスクはありません。".to_owned());
    if rows.is_empty() {
        return rsx! {
            section { class: "completed-report", aria_label: title.clone(),
                div { class: "completed-report-heading",
                    h2 { "{title}" }
                    span { class: "completed-report-count", "0件" }
                }
                if let Some(summary) = summary {
                    CompletionSummaryView { summary }
                }
                p {
                    class: "completed-report-empty",
                    role: "status",
                    "{empty_message}"
                }
            }
        };
    }
    rsx! {
        section { class: "completed-report", aria_label: title.clone(),
            div { class: "completed-report-heading",
                h2 { "{title}" }
                span { class: "completed-report-count", "{count}件" }
            }
            if let Some(summary) = summary {
                CompletionSummaryView { summary }
            }
            div { class: "completed-task-table-scroll",
                table { class: "completed-task-table",
                    thead {
                        tr {
                            th {
                                class: "completed-time", scope: "col",
                                aria_sort: if ascending { "ascending" } else { "descending" },
                                button {
                                    class: "completed-time-sort", r#type: "button",
                                    aria_label: if ascending { "完了時刻を新しい順にする" } else { "完了時刻を古い順にする" },
                                    onclick: move |_| on_toggle_order.call(()),
                                    if ascending { "完了 ↑" } else { "完了 ↓" }
                                }
                            }
                            th { class: "completed-actual", scope: "col", "実績" }
                            th { class: "completed-difference", scope: "col", "予実差" }
                            th { class: "completed-subject", scope: "col", "タスク / Project" }
                        }
                    }
                    tbody {
                        for row in rows {
                            CompletedTaskTableRow { key: "{row.id.as_str()}", row, list_date, display_offset }
                        }
                    }
                }
            }
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct CompletedReportSummary {
    in_progress_actual_work_seconds: Option<i64>,
    total_actual_work_seconds: i64,
    available_seconds: i64,
    recorded_percentage: Option<i64>,
    actual_estimate_percentage: Option<i128>,
}

#[cfg_attr(not(all(feature = "web", target_arch = "wasm32")), allow(dead_code))]
fn actual_estimate_percentage(
    mut rows: impl Iterator<Item = (Option<i64>, Option<i64>)>,
) -> Option<i128> {
    let (total_actual, total_estimated) = rows.try_fold(
        (0_i128, 0_i128),
        |(total_actual, total_estimated), (actual, estimated)| {
            Some((
                total_actual.checked_add(i128::from(actual?))?,
                total_estimated.checked_add(i128::from(estimated?))?,
            ))
        },
    )?;
    if total_estimated == 0 {
        return None;
    }
    total_actual
        .checked_mul(100)?
        .checked_add(total_estimated / 2)?
        .checked_div(total_estimated)
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[cfg_attr(not(all(feature = "web", target_arch = "wasm32")), allow(dead_code))]
enum CompletionSummary {
    Online(CompletedReportSummary),
    Offline {
        total: Option<i128>,
        ratio: Option<i128>,
    },
}

#[component]
fn CompletionSummaryView(summary: CompletionSummary) -> Element {
    match summary {
        CompletionSummary::Online(summary) => rsx! { CompletedReportSummaryView { summary } },
        CompletionSummary::Offline { total, ratio } => {
            let ratio = ratio.map_or_else(|| "--".to_owned(), |p| format!("{p}%"));
            let value = total.map(format_hh_mm_ss).unwrap_or_else(|| "—".into());
            rsx! {
                dl { class: "completed-report-summary", aria_label: "オフラインの完了日の集計",
                    div { class: "completed-report-summary-item",
                        dt { "オフラインで完了した実績合計" }
                        dd { "{value}" }
                    }
                    div { class: "completed-report-summary-item",
                        dt { "予実比" } dd { "{ratio}" }
                    }
                }
            }
        }
    }
}

#[component]
fn CompletedReportSummaryView(summary: CompletedReportSummary) -> Element {
    let in_progress = summary
        .in_progress_actual_work_seconds
        .map(|seconds| format_hh_mm_ss(i128::from(seconds)));
    let total_actual = format_hh_mm_ss(i128::from(summary.total_actual_work_seconds));
    let available = format_hh_mm_ss(i128::from(summary.available_seconds));
    let recorded_percentage = summary
        .recorded_percentage
        .map_or_else(|| "--".to_owned(), |percentage| format!("{percentage}%"));
    let actual_estimate_percentage = summary
        .actual_estimate_percentage
        .map_or_else(|| "--".to_owned(), |percentage| format!("{percentage}%"));
    rsx! {
        dl { class: "completed-report-summary", aria_label: "完了日の集計",
            if let Some(in_progress) = in_progress {
                div { class: "completed-report-summary-item",
                    dt { "進行中" }
                    dd { "{in_progress}" }
                }
            }
            div { class: "completed-report-summary-item",
                dt { "実績合計" }
                dd { "{total_actual}" }
            }
            div { class: "completed-report-summary-item",
                dt { "利用可能" }
                dd { "{available}" }
            }
            div { class: "completed-report-summary-item",
                dt { "記録率" }
                dd { "{recorded_percentage}" }
            }
            div { class: "completed-report-summary-item",
                dt { "予実比" }
                dd { "{actual_estimate_percentage}" }
            }
        }
    }
}

#[component]
fn ClockLabel(label: String) -> Element {
    if let Some((date, clock)) = label.split_once(' ') {
        rsx! {
            span { class: "list-clock-date", "{date}" }
            "{clock}"
        }
    } else {
        rsx! { "{label}" }
    }
}

#[component]
fn CompletedTaskTableRow(
    row: CompletionRow,
    list_date: Option<NaiveDate>,
    display_offset: Option<Callback<i64, Option<i32>>>,
) -> Element {
    let task_name = super::task_name::display_task_name(&row.task_name);
    let project_name =
        super::task_name::display_task_name(row.project_name.as_deref().unwrap_or("—"));
    let completed_at = Local
        .timestamp_millis_opt(row.completed_at_epoch_ms)
        .single();
    let completed_time = if let Some(offset) = display_offset {
        offset
            .call(row.completed_at_epoch_ms)
            .and_then(|offset| format_display_time(row.completed_at_epoch_ms, offset, list_date))
    } else {
        completed_at
            .as_ref()
            .map(|date| date.format("%H:%M").to_string())
    }
    .unwrap_or_else(|| "--:--".to_owned());
    let completed_datetime = completed_at.map(|date| date.to_rfc3339());
    let actual = row
        .actual_work_seconds
        .map(|n| format_hh_mm_ss(i128::from(n)))
        .unwrap_or_else(|| "—".into());
    let difference = row
        .actual_work_seconds
        .zip(row.estimated_work_seconds)
        .map(|(actual, estimate)| i128::from(actual) - i128::from(estimate));
    let difference_label = match difference {
        Some(n) if n >= 0 => format!("+{}", format_hh_mm_ss(n)),
        Some(n) => format_hh_mm_ss(n),
        None => "—".into(),
    };
    let difference_class = if difference.is_some_and(|n| n > 0) {
        "completed-number completed-difference is-overrun"
    } else if difference.is_some_and(|n| n < 0) {
        "completed-number completed-difference is-underrun"
    } else {
        "completed-number completed-difference is-zero"
    };
    let (task_kind_class, task_kind_label) = row
        .task_display_kind
        .map(task_display_metadata)
        .unwrap_or(("", "タスク"));
    let task_class = format!("completed-task-name {task_kind_class}");
    rsx! {
        tr {
            td { class: "completed-time completed-number",
                time {
                    datetime: completed_datetime,
                    aria_label: format!("完了時刻 {completed_time}"),
                    ClockLabel { label: completed_time.clone() }
                }
            }
            td { class: "completed-actual completed-number", "{actual}" }
            td { class: difference_class, aria_label: format!("実績と見積の差 {difference_label}"), "{difference_label}" }
            th {
                class: "completed-subject",
                scope: "row",
                aria_label: format!("{task_kind_label}: {}; Project: {}", task_name, project_name),
                div { class: "completed-subject-scroll", tabindex: 0,
                    strong {
                        class: task_class,
                        if let CompletionId::Task(id) = &row.id {
                            TaskIdCopyButton { task_id: id.clone(), name: task_name.clone() }
                        } else {
                            "{task_name}"
                        }
                    }
                    span { class: "completed-project", "{project_name}" }
                }
            }
        }
    }
}

#[component]
fn DateButton(
    date: DateButtonViewModel,
    disabled: bool,
    on_select_date: EventHandler<String>,
) -> Element {
    let class = if date.selected {
        "date-pill is-selected"
    } else {
        "date-pill"
    };
    rsx! {
        button {
            class,
            r#type: "button",
            aria_pressed: date.selected,
            disabled,
            title: date.logical_date.clone(),
            onclick: move |_| {
                if !disabled {
                    on_select_date.call(date.logical_date.clone());
                }
            },
            "{date.label}"
        }
    }
}

#[component]
fn TaskRow(
    status: Option<&'static str>,
    future_start: bool,
    row: ListRowViewModel,
    show_separators: bool,
    active: bool,
    mutations_locked: bool,
    mutation_globally_blocked: bool,
    server_actions_blocked: bool,
    on_start_session: EventHandler<(SessionTask, bool)>,
    skip_request: Option<crate::RepetitionSkipRequest>,
    on_repetition_skip: EventHandler<crate::RepetitionSkipRequest>,
    on_defer_task: EventHandler<(String, DeferPlan)>,
) -> Element {
    let task_name = super::task_name::display_task_name(&row.task.task_name);
    let display_task_name =
        if let Some(prefix) = row.display_task_name.strip_suffix(&row.task.task_name) {
            format!("{prefix}{task_name}")
        } else {
            super::task_name::display_task_name(&row.display_task_name)
        };
    let mut confirming_defer = use_signal(|| false);
    let mut confirming_skip = use_signal(|| false);
    let schedule_class = match row.deadline_display_kind {
        DeadlineDisplayKind::None => "schedule-time",
        DeadlineDisplayKind::Overrun => "schedule-time deadline-kind-overrun",
        DeadlineDisplayKind::Today => "schedule-time deadline-kind-today",
        DeadlineDisplayKind::Future => "schedule-time deadline-kind-future",
    };
    let deadline = row.deadline_time.as_deref().unwrap_or(&row.deadline_label);
    let deadline_detail = row
        .deadline_time
        .as_ref()
        .map(|_| row.deadline_label.as_str());
    let deadline_readout = deadline_detail.map_or_else(
        || deadline.to_owned(),
        |detail| format!("{deadline} ({detail})"),
    );
    let deadline_accessible_label = match row.deadline_display_kind {
        DeadlineDisplayKind::None if row.deadline_time.is_none() => "締切なし".to_owned(),
        DeadlineDisplayKind::None => format!("締切: {deadline_readout}"),
        DeadlineDisplayKind::Overrun => format!("締切超過: {deadline_readout}"),
        DeadlineDisplayKind::Today => format!("当日締切: {deadline_readout}"),
        DeadlineDisplayKind::Future => format!("将来締切: {deadline_readout}"),
    };
    let (task_kind_class, task_kind_label) = task_display_metadata(row.task_display_kind);
    let task_class = if row.is_leaf {
        format!("task-name {task_kind_class} is-leaf")
    } else {
        format!("task-name {task_kind_class}")
    };
    let advanceable_label = if row.advanceable_days > 0 {
        format!("、{}日前倒し可能", row.advanceable_days)
    } else {
        String::new()
    };
    let button_label = if active {
        format!("{}: セッション追加済み", task_name)
    } else {
        format!("{}: セッションに追加", task_name)
    };
    let start_class = if future_start {
        "session-start is-future"
    } else {
        "session-start"
    };
    let button_text = if active { "✓" } else { "＋" };
    let task = row.task.actionable_task();
    let defer_task_id = row.task.task_id.clone();
    let defer_task_id_on_confirm = defer_task_id.clone();
    let defer_plan = row.defer_plan.clone();
    let defer_plan_on_confirm = defer_plan.clone();
    let defer_confirmation = row.defer_confirmation.clone();
    let confirmation_message = defer_confirmation.as_ref().map(|confirmation| {
        let status = match confirmation.kind {
            DeferConfirmationKind::DeadlineLimited => "締切までの余裕がありません",
            DeferConfirmationKind::RoutinePeriod => "次の周期へ送ります",
        };
        format!(
            "{}は{}({})。先送りしますか?",
            task_name, status, confirmation.detail_label
        )
    });
    let is_leaf = row.is_leaf;
    let is_projected = row.occurrence.is_projected();
    let source_task_id = row.occurrence.source_task_id().map(str::to_owned);
    let zero_estimate = row.task.estimated_work_seconds == 0;
    let schedule_display = row.schedule_display.clone();
    let schedule_accessible_label = match &schedule_display {
        ScheduleDisplayViewModel::Daily {
            start_hh_mm,
            duration_minutes: Some(duration_minutes),
        } => format!("予定開始{start_hh_mm}、予定時間{duration_minutes}分"),
        ScheduleDisplayViewModel::Daily {
            start_hh_mm,
            duration_minutes: None,
        } => format!("予定開始{start_hh_mm}、予定時間算出不能"),
        ScheduleDisplayViewModel::AllTasksDate { label } => format!("予定日{label}"),
    };
    let row_class = if show_separators && row.date_boundary_before {
        "task-row has-logical-date-boundary"
    } else {
        "task-row"
    };

    rsx! {
        if show_separators {
            if let Some(gap_before) = row.gap_before.as_deref() {
                tr { class: "task-gap-row",
                    td { colspan: "4", "{gap_before}" }
                }
            }
        }
        tr { class: row_class,
            td { class: "session-cell",
                if is_projected && skip_request.is_some() {
                    button { class: "task-skip-menu", r#type: "button",
                        aria_label: format!("{}: 見込みの操作", task_name), aria_expanded: confirming_skip(),
                        disabled: mutations_locked || mutation_globally_blocked || server_actions_blocked,
                        onclick: move |_| if !mutations_locked && !mutation_globally_blocked && !server_actions_blocked { confirming_skip.toggle(); },
                        "⋯"
                    }
                }
                if !is_projected {
                    if let Some(status) = status {
                        span { "{status}" }
                    } else if let (true, Some(task)) = (is_leaf, task) {
                    button {
                        class: start_class,
                        r#type: "button",
                        aria_label: button_label,
                        disabled: active || mutations_locked,
                        onclick: move |_| {
                            if !active && !mutations_locked {
                                on_start_session.call((task.clone(), is_leaf));
                            }
                        },
                        span { class: "session-start-full-label", "セッション" }
                        span { class: "session-start-compact-label", aria_hidden: "true", "{button_text}" }
                    }
                    }
                    if let (Some(defer_plan), Some(defer_task_id)) = (defer_plan, defer_task_id) {
                        button {
                            class: "task-defer",
                            r#type: "button",
                            aria_label: format!("{}: 先送り", task_name),
                            disabled: active || mutations_locked || mutation_globally_blocked || server_actions_blocked,
                            onclick: move |_| {
                                if !active && !mutations_locked && !mutation_globally_blocked && !server_actions_blocked {
                                    if defer_confirmation.is_some() {
                                        confirming_defer.set(true);
                                    } else {
                                        on_defer_task.call((defer_task_id.clone(), defer_plan.clone()));
                                    }
                                }
                            },
                            span { class: "task-defer-full-label", "先送り" }
                            span { class: "task-defer-compact-label", aria_hidden: "true", "→" }
                        }
                    }
                }
            }
            td {
                class: schedule_class,
                "data-label": "予定",
                aria_label: "{schedule_accessible_label}、{deadline_accessible_label}",
                title: row.deadline_time.as_ref().map(|_| deadline_accessible_label.clone()),
                match schedule_display {
                    ScheduleDisplayViewModel::Daily { start_hh_mm, duration_minutes } => {
                        let duration_class = if zero_estimate && duration_minutes == Some(0) {
                            "schedule-duration is-zero-estimate"
                        } else {
                            "schedule-duration"
                        };
                        let duration_label = duration_minutes
                            .map(|minutes| minutes.to_string())
                            .unwrap_or_else(|| "---".to_owned());
                        rsx! {
                            span { class: "schedule-daily", aria_hidden: "true",
                                span { class: "schedule-date-time", ClockLabel { label: start_hh_mm } }
                                span { class: duration_class, "({duration_label})" }
                            }
                        }
                    },
                    ScheduleDisplayViewModel::AllTasksDate { label } => rsx! {
                        span { class: "schedule-date-time", aria_hidden: "true", "{label}" }
                    },
                }
            }
            td { class: "task-deviation",
                if let Some(seconds) = row.task.duration_stddev_seconds {
                    "{super::load_view_format::format_unsigned(seconds)}"
                } else {
                    "—"
                }
            }
            td { class: task_class, aria_label: format!("{task_kind_label}: {}{advanceable_label}", display_task_name),
                div {
                    class: "task-name-scroll",
                    tabindex: 0,
                    if is_projected {
                        span { class: "projected-task-badge", "見込み" }
                    }
                    if row.advanceable_days > 0 {
                        span {
                            class: "advanceable-task-badge",
                            aria_label: format!("{}日前倒し可能", row.advanceable_days),
                            "前{row.advanceable_days}"
                        }
                    }
                    if !is_projected {
                        if let Some(task_id) = row.task.task_id.as_ref() {
                            TaskIdCopyButton { task_id: task_id.clone(), name: display_task_name.clone() }
                        } else {
                            "{display_task_name}"
                        }
                    } else {
                        "{display_task_name}"
                    }
                    if let Some(source_task_id) = source_task_id.as_deref() {
                        span {
                            class: "projected-task-source",
                            aria_label: format!("繰り返し元タスク {source_task_id}"),
                            "元: {source_task_id}"
                        }
                    }
                }
            }
        }
        if confirming_skip() {
            if let Some(request) = skip_request {
                SkipConfirmation { request, task_name: task_name.clone(), deadline_label: deadline.to_owned(),
                    blocked: mutations_locked || mutation_globally_blocked || server_actions_blocked,
                    on_cancel: move |_| confirming_skip.set(false),
                    on_change: move |request| { confirming_skip.set(false); on_repetition_skip.call(request); },
                }
            }
        }
        if confirming_defer() {
            tr { class: "task-defer-confirmation-row",
                td { colspan: "4",
                    div {
                        class: "task-defer-confirmation",
                        role: "group",
                        tabindex: "-1",
                        aria_live: "assertive",
                        aria_label: format!("{}: 先送りの確認", task_name),
                        onmounted: move |element| async move {
                            let _ = element.data().set_focus(true).await;
                        },
                        p { "{confirmation_message.as_deref().unwrap_or_default()}" }
                        div { class: "task-defer-confirmation-actions",
                            button {
                                r#type: "button",
                                onclick: move |_| confirming_defer.set(false),
                                "キャンセル"
                            }
                            button {
                                class: "task-defer-confirm",
                                r#type: "button",
                                disabled: active || mutations_locked || mutation_globally_blocked || server_actions_blocked,
                                onclick: move |_| {
                                    if !active && !mutations_locked && !mutation_globally_blocked && !server_actions_blocked {
                                        confirming_defer.set(false);
                                        if let (Some(task_id), Some(plan)) = (
                                            defer_task_id_on_confirm.clone(),
                                            defer_plan_on_confirm.clone(),
                                        ) {
                                            on_defer_task.call((task_id, plan));
                                        }
                                    }
                                },
                                "先送りする"
                            }
                        }
                    }
                }
            }
        }
    }
}

#[allow(dead_code)]
fn task_display_metadata(kind: TaskDisplayKind) -> (&'static str, &'static str) {
    match kind {
        TaskDisplayKind::Fixed => ("task-kind-fixed", "固定タスク"),
        TaskDisplayKind::Repetitive => ("task-kind-repetitive", "繰返タスク"),
        TaskDisplayKind::NonRepetitive => ("task-kind-non-repetitive", "単発タスク"),
    }
}
