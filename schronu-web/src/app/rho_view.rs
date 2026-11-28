use super::rho_graph::RhoGraph;
use crate::ListCompletedTasksRequest;
use chrono::NaiveDate;
use dioxus::prelude::*;
use schronu_shared::rho::RhoHistory;
use std::{cell::RefCell, collections::VecDeque, rc::Rc};

#[derive(Clone, Default)]
pub(super) struct HistoryCache(Rc<RefCell<VecDeque<(RequestKey, RhoHistory)>>>);

#[derive(Clone, Eq, PartialEq)]
struct RequestKey {
    date: NaiveDate,
    // A date that was previously "today" must be fetched as a historical day.
    today_version: Option<i64>,
}

impl HistoryCache {
    fn get(&self, key: &RequestKey) -> Option<RhoHistory> {
        self.0
            .borrow()
            .iter()
            .find(|(k, _)| k == key)
            .map(|(_, r)| r.clone())
    }

    fn insert(&self, key: RequestKey, report: RhoHistory) {
        let mut entries = self.0.borrow_mut();
        entries.retain(|(k, _)| k.date != key.date);
        entries.push_front((key, report));
        entries.truncate(8);
    }
}

#[component]
pub(super) fn RhoView(today: NaiveDate, version: i64, blocked: bool) -> Element {
    let mut chosen = use_signal(|| None::<NaiveDate>);
    let mut observed_day = use_signal(|| today);
    let today = today.max(observed_day());
    let day = chosen().unwrap_or(today).min(today);
    let mut refresh = use_signal(|| 0u64);
    let cache = use_hook(|| try_consume_context::<HistoryCache>().unwrap_or_default());
    let cache_for_refresh = cache.clone();
    let today_version = (day == today).then_some(version);
    rsx! {
        div { class: "rho-date-controls",
            button { r#type: "button", disabled: blocked, onclick: move |_| chosen.set(day.pred_opt()), "前日" }
            input { r#type: "date", aria_label: "ρ推移の日付", value: "{day}", max: "{today}", disabled: blocked,
                onchange: move |event| {
                    if let Ok(date) = event.value().parse::<NaiveDate>() {
                        if date <= today { chosen.set((date != today).then_some(date)); }
                    }
                }
            }
            button { r#type: "button", disabled: blocked || day >= today, onclick: move |_| {
                chosen.set(day.succ_opt().filter(|d| *d < today));
            }, "翌日" }
            button { r#type: "button", disabled: blocked, aria_label: "ρ推移を更新",
                onclick: move |_| {
                    cache_for_refresh.0.borrow_mut().retain(|(key, _)| key.date != day);
                    refresh += 1;
                }, "更新"
            }
        }
        if !blocked {
            HistoryRequest { key: "{day}-{today_version:?}-{refresh}", day, today_version, cache, on_observe: move |day:NaiveDate| { if day > today { observed_day.set(day); } } }
        }
    }
}

impl PartialEq for HistoryCache {
    fn eq(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.0, &other.0)
    }
}

// The keyed component owns its request: switching dates drops the previous future.
#[component]
fn HistoryRequest(
    day: NaiveDate,
    today_version: Option<i64>,
    cache: HistoryCache,
    on_observe: EventHandler<NaiveDate>,
) -> Element {
    let result = use_resource(move || {
        let cache = cache.clone();
        async move {
            let key = RequestKey {
                date: day,
                today_version,
            };
            let report = if let Some(report) = cache.get(&key) {
                report
            } else {
                let report = super::web_endpoint::rho_history(ListCompletedTasksRequest {
                    logical_date: day.to_string(),
                })
                .await
                .map_err(|_| "ρ推移を取得できませんでした。".to_string())?
                .map_err(|e| e.message)?;
                cache.insert(key, report.clone());
                report
            };
            if let Some(day) = crate::client::local_time::logical_date_with_offset(
                report.observed.saturating_mul(1000),
                &|_| Some(crate::client::local_time::JAPAN_UTC_OFFSET_MINUTES),
            ) {
                on_observe.call(day);
            }
            Ok::<_, String>(report)
        }
    });
    match &*result.read_unchecked() {
        Some(Ok(report)) => rsx! { RhoGraph { report: report.clone() } },
        Some(Err(message)) => rsx! { p { role:"alert", "{message}" } },
        None => rsx! { p { role:"status", "ρ推移を取得しています…" } },
    }
}
