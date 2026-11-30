#![cfg_attr(not(all(feature = "web", target_arch = "wasm32")), allow(dead_code))]

use super::load_view_format::{format_unsigned, probability_color, weekday_class, weekday_jp};
use super::routine_load_view::{exceedance_percentage, RoutineLoadTable};
use crate::client::work_sessions::{KeyValueStorage, StorageError};
use crate::{BandDay, BandDurations, RoutineLoadForecast, RoutineLoadReport};
use chrono::{Datelike, Local, TimeZone, Timelike, Weekday};
use dioxus::prelude::*;
use std::cmp::Ordering;

const SECONDS_PER_DAY: i64 = 24 * 60 * 60;
const MAX_VISIBLE_SECONDS: i64 = 99 * 3600 + 59 * 60;

const SINGLE_TASK_BUFFER_TENTHS: i128 = 3;
const SINGLE_TASK_BUFFER_KEY: &str = "schronu_web.single_task_buffer.v1";

pub(super) fn load_single_task_buffer(storage: &impl KeyValueStorage) -> bool {
    storage
        .get(SINGLE_TASK_BUFFER_KEY)
        .ok()
        .flatten()
        .as_deref()
        != Some("false")
}

pub(super) fn store_single_task_buffer(
    storage: &impl KeyValueStorage,
    enabled: bool,
) -> Result<(), StorageError> {
    storage.set(
        SINGLE_TASK_BUFFER_KEY,
        if enabled { "true" } else { "false" },
    )
}

pub(super) fn failure_percentage(
    durations: BandDurations,
    forecast: Option<RoutineLoadForecast>,
    buffer_enabled: bool,
) -> Option<u8> {
    let forecast = forecast?;
    let single_seconds = i128::from(durations.non_repetitive_seconds.max(0));
    let capacity_seconds = i128::from(SECONDS_PER_DAY)
        - i128::from(durations.unavailable_seconds.max(0))
        - i128::from(durations.elapsed_seconds.max(0))
        - single_seconds;
    let buffer_tenths = if buffer_enabled {
        single_seconds * SINGLE_TASK_BUFFER_TENTHS
    } else {
        0
    };
    let capacity_tenths = 10 * capacity_seconds - buffer_tenths;
    Some(if capacity_tenths < 0 {
        100
    } else {
        exceedance_percentage(forecast, capacity_tenths as f64 / 10.0)
    })
}

#[derive(Clone, Copy, PartialEq)]
enum LoadMode {
    Rho,
    Band,
    Routine,
}

#[component]
pub(crate) fn LoadView(
    rows: Vec<BandDay>,
    routine_load_report: Option<RoutineLoadReport>,
    observed_at_epoch_ms: Option<i64>,
    loading: bool,
    error: Option<String>,
    #[props(default)] server_actions_blocked: bool,
    #[props(default)] offline_last_schedule_date: Option<String>,
    #[props(default)] rho_snapshot: Option<(chrono::NaiveDate, i64)>,
    offline_rho: Option<Element>,
    on_refresh: EventHandler<()>,
    on_select_date: EventHandler<String>,
) -> Element {
    let frozen = offline_last_schedule_date.is_some();
    let mut mode = use_signal(|| {
        if frozen {
            LoadMode::Rho
        } else {
            LoadMode::Band
        }
    });
    let mut rho_refresh = use_signal(|| 0u64);
    let mut buffer_enabled = use_signal(|| {
        #[cfg(all(feature = "web", target_arch = "wasm32"))]
        return load_single_task_buffer(&crate::client::work_sessions::BrowserLocalStorage);
        #[cfg(not(all(feature = "web", target_arch = "wasm32")))]
        true
    });
    let mut buffer_save_failed = use_signal(|| false);
    let mut set_buffer = move |enabled: bool| {
        buffer_enabled.set(enabled);
        #[cfg(all(feature = "web", target_arch = "wasm32"))]
        buffer_save_failed.set(
            store_single_task_buffer(&crate::client::work_sessions::BrowserLocalStorage, enabled)
                .is_err(),
        );
        #[cfg(not(all(feature = "web", target_arch = "wasm32")))]
        buffer_save_failed.set(false);
    };
    let buffer_percentage = 10 * SINGLE_TASK_BUFFER_TENTHS;
    let today_remaining_available_seconds =
        routine_today_remaining_available_seconds(&rows, routine_load_report.as_ref());
    let view_class = match (mode(), error.is_some()) {
        (LoadMode::Routine, true) => "load-view is-routine has-error",
        (LoadMode::Routine, false) => "load-view is-routine",
        (LoadMode::Band, true) => "load-view has-error",
        (LoadMode::Band, false) | (LoadMode::Rho, _) => "load-view",
    };
    let updated = observed_at_epoch_ms
        .and_then(|epoch| Local.timestamp_millis_opt(epoch).single())
        .map(|datetime| {
            format!(
                "{}/{} {:02}:{:02} 更新",
                datetime.month(),
                datetime.day(),
                datetime.hour(),
                datetime.minute()
            )
        })
        .unwrap_or_else(|| "未取得".to_owned());
    let rho_selected = mode() == LoadMode::Rho;
    let hide_refresh = frozen || (rho_selected && rho_snapshot.is_none());
    let load_refreshing = !rho_selected && loading;
    let refresh_disabled = hide_refresh || server_actions_blocked || load_refreshing;
    let horizon_label = if frozen {
        rows.first()
            .map_or_else(|| "保存日".to_owned(), |day| day.logical_date.clone())
    } else {
        "今日".to_owned()
    };
    let routine_heading = routine_load_report.as_ref().map_or_else(
        || "繰返負荷".to_owned(),
        |report| format!("{horizon_label}から{}日の負荷", report.horizon_day_count),
    );
    let weeks = rows
        .chunk_by(|_, next| {
            !chrono::NaiveDate::parse_from_str(&next.logical_date, "%Y-%m-%d")
                .is_ok_and(|date| date.weekday() == Weekday::Mon)
        })
        .scan(0, |days_seen, week| {
            let week_start = *days_seen;
            *days_seen += week.len();
            Some((week_start, week))
        });
    rsx! {
        section { class: view_class, aria_label: "負荷",
            div { class: "load-toolbar",
                div {
                    h2 {
                        if mode() == LoadMode::Rho { "ρ推移" } else if mode() == LoadMode::Routine {
                            "{routine_heading}"
                        } else {
                            "{horizon_label}から14日の負荷"
                        }
                    }
                }
                button {
                    class: "load-refresh",
                    aria_label: if rho_selected { "ρ推移を更新".to_owned() } else { format!("負荷を更新。{updated}") },
                    r#type: "button",
                    hidden: hide_refresh,
                    disabled: refresh_disabled,
                    onclick: move |_| {
                        if !refresh_disabled {
                            if rho_selected {
                                rho_refresh += 1;
                            } else {
                                on_refresh.call(());
                            }
                        }
                    },
                    span { if load_refreshing { "更新中" } else { "更新" } }
                }
            }
            div { class: "load-mode-tabs", role: "group", aria_label: "負荷表示",
                button {
                    class: if mode() == LoadMode::Rho { "load-mode-tab is-selected" } else { "load-mode-tab" },
                    r#type: "button", aria_pressed: mode() == LoadMode::Rho,
                    onclick: move |_| mode.set(LoadMode::Rho),
                    "ρ推移"
                }
                button {
                    class: if mode() == LoadMode::Band { "load-mode-tab is-selected" } else { "load-mode-tab" },
                    r#type: "button",
                    aria_pressed: mode() == LoadMode::Band,
                    onclick: move |_| mode.set(LoadMode::Band),
                    "日別負荷"
                }
                button {
                    class: if mode() == LoadMode::Routine { "load-mode-tab is-selected" } else { "load-mode-tab" },
                    r#type: "button",
                    aria_pressed: mode() == LoadMode::Routine,
                    onclick: move |_| mode.set(LoadMode::Routine),
                    "繰返負荷"
                }
            }
            if let Some(error) = error.filter(|_| mode() != LoadMode::Rho) {
                p { class: "load-error", role: "alert", "{error}" }
            }
            if mode() == LoadMode::Rho {
                if frozen {
                    {offline_rho}
                } else if let Some((today,version)) = rho_snapshot {
                    super::rho_view::RhoView { today, version, refresh: rho_refresh(), blocked: server_actions_blocked }
                } else {
                    p { class: "load-status", role: "status", "ρ推移の日付は未取得です。" }
                }
            } else if mode() == LoadMode::Routine {
                RoutineLoadTable {
                    report: routine_load_report,
                    loading,
                    today_remaining_available_seconds,
                }
            } else {
                fieldset { class: "load-single-buffer",
                    legend { "単発バッファ" }
                    label {
                        input {
                            r#type: "radio", name: "single-task-buffer", value: "off",
                            checked: !buffer_enabled(), onchange: move |_| set_buffer(false),
                        }
                        "OFF"
                    }
                    label {
                        input {
                            r#type: "radio", name: "single-task-buffer", value: "on",
                            checked: buffer_enabled(), onchange: move |_| set_buffer(true),
                        }
                        "ON (+{buffer_percentage}%)"
                    }
                }
                if buffer_save_failed() {
                    p { class: "load-error", role: "alert", "単発バッファの設定を保存できませんでした。" }
                }
                BandLegend {}
                if rows.is_empty() && loading {
                    p { class: "load-status", role: "status", "負荷を取得しています…" }
                } else if rows.is_empty() {
                    p { class: "load-status", "負荷は未取得です。" }
                } else {
                    div { class: "load-grid",
                        div { class: "load-column-headings", aria_hidden: "true",
                            span { "日付" }
                            span { "余差累" }
                            span { "超過" }
                            span { "時間内訳" }
                            span { "失敗" }
                        }
                        div { class: "load-days",
                            for (week_start, week) in weeks {
                                div { class: "load-week",
                                    for (day_index, row) in week.iter().cloned().enumerate() {
                                        if week_start + day_index == 7 {
                                            div { class: "load-horizon-divider",
                                                if offline_last_schedule_date.is_some() { "8日目以降は予定の保存範囲外" } else { "8日目以降" }
                                            }
                                        }
                                        BandDayRow {
                                            failure: failure_percentage(
                                                row.durations,
                                                routine_load_report.as_ref()
                                                    .and_then(|report| report.forecast_by_date.get(&row.logical_date))
                                                    .copied(),
                                                buffer_enabled(),
                                            ),
                                            schedule_unsaved: offline_last_schedule_date.as_ref().is_some_and(|last| row.logical_date > *last),
                                            row,
                                            today: week_start == 0 && day_index == 0,
                                            disabled: server_actions_blocked,
                                            on_select_date,
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

pub(super) fn routine_today_remaining_available_seconds(
    rows: &[BandDay],
    report: Option<&RoutineLoadReport>,
) -> Option<i64> {
    let start_date = &report?.start_date;
    let today = rows.iter().find(|row| row.logical_date == *start_date)?;
    let segments = clipped_segments(today.durations);
    Some(remaining_capacity_seconds(&segments))
}

#[component]
fn BandLegend() -> Element {
    rsx! {
        div { class: "band-legend", aria_label: "帯の凡例",
            LegendItem { class: "is-unavailable", symbol: "#", label: "利用不可" }
            LegendItem { class: "is-elapsed", symbol: "x", label: "経過済み" }
            LegendItem { class: "is-repetitive", symbol: "=", label: "繰返" }
            LegendItem { class: "is-single", symbol: "-", label: "単発" }
            LegendItem { class: "is-leeway", symbol: ":", label: "余差" }
            LegendItem { class: "is-free", symbol: ".", label: "空き" }
            LegendItem { class: "is-overflow", symbol: ">", label: "超過" }
        }
    }
}

#[component]
fn LegendItem(class: &'static str, symbol: &'static str, label: &'static str) -> Element {
    rsx! {
        span { class: "band-legend-item",
            span { class: "band-swatch {class}", aria_hidden: "true" }
            "{symbol} {label}"
        }
    }
}

#[component]
fn BandDayRow(
    row: BandDay,
    failure: Option<u8>,
    today: bool,
    #[props(default)] schedule_unsaved: bool,
    disabled: bool,
    on_select_date: EventHandler<String>,
) -> Element {
    let date = chrono::NaiveDate::parse_from_str(&row.logical_date, "%Y-%m-%d").ok();
    let date_label = date
        .map(|date| {
            format!(
                "{}/{}({})",
                date.month(),
                date.day(),
                weekday_jp(date.weekday())
            )
        })
        .unwrap_or_else(|| row.logical_date.clone());
    let segments = clipped_segments(row.durations);
    let remaining_capacity_seconds = remaining_capacity_seconds(&segments);
    let day_difference_seconds = occupied_seconds(row.durations) - SECONDS_PER_DAY;
    let overflow_seconds = day_difference_seconds.max(0);
    let visible_difference = match day_difference_seconds.cmp(&0) {
        Ordering::Less => format_signed(day_difference_seconds.max(-MAX_VISIBLE_SECONDS)),
        Ordering::Equal => "0:00".to_owned(),
        Ordering::Greater => format_unsigned(day_difference_seconds.min(MAX_VISIBLE_SECONDS)),
    };
    let remaining_aria = if today {
        format!(
            "残り枠{}、残り繰返{}、残り単発{}、残り余差{}、残り空き{}。",
            format_duration(remaining_capacity_seconds),
            format_duration(segments.repetitive_seconds),
            format_duration(segments.non_repetitive_seconds),
            format_duration(segments.rho_leeway_seconds),
            format_duration(segments.free_seconds),
        )
    } else {
        String::new()
    };
    let failure_text = failure.map_or_else(|| "—".to_owned(), |value| format!("{value}%"));
    let failure_aria = failure.map_or("未算出", |_| failure_text.as_str());
    let date_hint = if schedule_unsaved {
        "予定の明細は保存範囲外です。"
    } else {
        "押すと一覧を表示します。"
    };
    let disabled = disabled || schedule_unsaved;
    let aria_label = format!(
        "{date_label}。利用不可{}、経過済み{}、繰返{}、単発{}、余差{}、空き{}、余差累{}、超過{}、繰返作業の失敗確率{failure_aria}。{remaining_aria}{date_hint}",
        format_duration(row.durations.unavailable_seconds),
        format_duration(row.durations.elapsed_seconds),
        format_duration(row.durations.repetitive_seconds),
        format_duration(row.durations.non_repetitive_seconds),
        format_duration(row.durations.rho_leeway_seconds),
        format_duration(segments.free_seconds),
        format_signed(row.accumulated_rho_diff_seconds),
        format_day_difference_for_aria(day_difference_seconds),
    );
    let class = if today {
        "load-day is-today"
    } else {
        "load-day"
    };
    let logical_date = row.logical_date.clone();
    rsx! {
        button {
            class,
            r#type: "button",
            disabled,
            aria_label,
            onclick: move |_| {
                if !disabled {
                    on_select_date.call(logical_date.clone())
                }
            },
            span { class: "load-date",
                span {
                    if let Some(date) = date {
                        "{date.month()}/{date.day()}"
                    } else {
                        "{row.logical_date}"
                    }
                }
                if let Some(date) = date {
                    span {
                        class: weekday_class(date.weekday()),
                        "({weekday_jp(date.weekday())})"
                    }
                }
            }
            strong {
                class: signed_metric_class(row.accumulated_rho_diff_seconds),
                "{format_signed(row.accumulated_rho_diff_seconds.clamp(-MAX_VISIBLE_SECONDS, MAX_VISIBLE_SECONDS))}"
            }
            strong {
                class: signed_metric_class(day_difference_seconds),
                "{visible_difference}"
            }
            span { class: "load-bands",
                if today {
                    span { class: "load-focus-group",
                        span { class: "load-band-caption load-focus-caption",
                            span { "残り" }
                            strong { "{format_unsigned(remaining_capacity_seconds)}" }
                        }
                        BandStack {
                            class: "load-focus-stack",
                            overflow_seconds,
                            capacity_seconds: remaining_capacity_seconds,
                            BandSegment { class: "is-repetitive", seconds: segments.repetitive_seconds, capacity_seconds: remaining_capacity_seconds }
                            BandSegment { class: "is-single", seconds: segments.non_repetitive_seconds, capacity_seconds: remaining_capacity_seconds }
                            BandSegment { class: "is-leeway", seconds: segments.rho_leeway_seconds, capacity_seconds: remaining_capacity_seconds }
                            BandSegment { class: "is-free", seconds: segments.free_seconds, capacity_seconds: remaining_capacity_seconds }
                        }
                    }
                }
                BandStack {
                    class: "load-overview-stack",
                    overflow_seconds,
                    capacity_seconds: SECONDS_PER_DAY,
                    BandSegment { class: "is-unavailable", seconds: segments.unavailable_seconds, capacity_seconds: SECONDS_PER_DAY }
                    BandSegment { class: "is-elapsed", seconds: segments.elapsed_seconds, capacity_seconds: SECONDS_PER_DAY }
                    BandSegment { class: "is-repetitive", seconds: segments.repetitive_seconds, capacity_seconds: SECONDS_PER_DAY }
                    BandSegment { class: "is-single", seconds: segments.non_repetitive_seconds, capacity_seconds: SECONDS_PER_DAY }
                    BandSegment { class: "is-leeway", seconds: segments.rho_leeway_seconds, capacity_seconds: SECONDS_PER_DAY }
                    BandSegment { class: "is-free", seconds: segments.free_seconds, capacity_seconds: SECONDS_PER_DAY }
                }
            }
            strong { class: "load-failure-value", color: probability_color(failure), "{failure_text}" }
        }
    }
}

#[component]
fn BandStack(
    class: &'static str,
    overflow_seconds: i64,
    capacity_seconds: i64,
    children: Element,
) -> Element {
    let overflow_width = overflow_percentage(overflow_seconds, capacity_seconds);
    let overflow_class = if overflow_seconds > 0 {
        "load-overflow-fill"
    } else {
        "load-overflow-fill is-zero"
    };
    rsx! {
        span { class: "load-band-stack {class}",
            span { class: "load-band", aria_hidden: "true", {children} }
            span { class: "load-overflow-rail", aria_hidden: "true",
                span { class: overflow_class, style: "width:{overflow_width:.4}%" }
            }
        }
    }
}

#[component]
fn BandSegment(class: &'static str, seconds: i64, capacity_seconds: i64) -> Element {
    let width = if capacity_seconds > 0 {
        seconds.max(0).min(capacity_seconds) as f64 * 100.0 / capacity_seconds as f64
    } else {
        0.0
    };
    rsx! { span { class: "load-band-segment {class}", style: "width:{width:.4}%" } }
}

fn overflow_percentage(overflow_seconds: i64, capacity_seconds: i64) -> f64 {
    if overflow_seconds <= 0 {
        0.0
    } else if capacity_seconds <= 0 {
        100.0
    } else {
        overflow_seconds.min(capacity_seconds) as f64 * 100.0 / capacity_seconds as f64
    }
}

fn occupied_seconds(durations: BandDurations) -> i64 {
    [
        durations.unavailable_seconds,
        durations.elapsed_seconds,
        durations.repetitive_seconds,
        durations.non_repetitive_seconds,
    ]
    .into_iter()
    .fold(0_i64, |sum, value| sum.saturating_add(value.max(0)))
}

fn clipped_segments(durations: BandDurations) -> BandSegments {
    let mut remaining = SECONDS_PER_DAY;
    let mut take = |seconds: i64| {
        let clipped = seconds.max(0).min(remaining);
        remaining -= clipped;
        clipped
    };
    BandSegments {
        unavailable_seconds: take(durations.unavailable_seconds),
        elapsed_seconds: take(durations.elapsed_seconds),
        repetitive_seconds: take(durations.repetitive_seconds),
        non_repetitive_seconds: take(durations.non_repetitive_seconds),
        rho_leeway_seconds: take(durations.rho_leeway_seconds),
        free_seconds: remaining,
    }
}

struct BandSegments {
    unavailable_seconds: i64,
    elapsed_seconds: i64,
    repetitive_seconds: i64,
    non_repetitive_seconds: i64,
    rho_leeway_seconds: i64,
    free_seconds: i64,
}

fn remaining_capacity_seconds(segments: &BandSegments) -> i64 {
    SECONDS_PER_DAY
        .saturating_sub(segments.unavailable_seconds)
        .saturating_sub(segments.elapsed_seconds)
        .max(0)
}

fn signed_metric_class(seconds: i64) -> &'static str {
    match seconds.cmp(&0) {
        Ordering::Less => "load-metric-value is-within",
        Ordering::Equal => "load-metric-value is-zero",
        Ordering::Greater => "load-metric-value is-over",
    }
}

fn format_signed(seconds: i64) -> String {
    let sign = if seconds >= 0 { '+' } else { '-' };
    let minutes = seconds.unsigned_abs() / 60;
    format!("{sign}{:02}:{:02}", minutes / 60, minutes % 60)
}

fn format_duration(seconds: i64) -> String {
    let minutes = seconds.max(0) / 60;
    format!("{}時間{}分", minutes / 60, minutes % 60)
}

fn format_day_difference_for_aria(seconds: i64) -> String {
    let sign = if seconds < 0 { "マイナス" } else { "" };
    let magnitude = seconds.saturating_abs();
    let mut label = format!("{sign}{}", format_duration(magnitude));
    let remainder = magnitude % 60;
    if remainder != 0 {
        label.push_str(&format!("{remainder}秒"));
    }
    label
}
