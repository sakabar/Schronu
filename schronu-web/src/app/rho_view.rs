use super::load_view_format::{weekday_class, weekday_jp};
use super::rho_graph::RhoGraph;
use crate::ListCompletedTasksRequest;
use chrono::{Datelike, NaiveDate};
use dioxus::prelude::*;
use schronu_shared::rho::RhoHistory;
use std::{cell::RefCell, collections::VecDeque, rc::Rc};

#[derive(Clone, Default)]
pub(super) struct HistoryCache(Rc<RefCell<VecDeque<(RequestKey, RhoHistory)>>>);

#[derive(Clone, Eq, PartialEq)]
struct RequestKey {
    date: NaiveDate,
    // Current and future plans expire on mutations and logical-day rollover.
    plan_version: Option<(NaiveDate, i64)>,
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
    let mut observed_limit = use_signal(|| None::<(NaiveDate, NaiveDate)>);
    let last_date = observed_limit()
        .filter(|(day, _)| *day == today)
        .map(|(_, limit)| limit)
        .unwrap_or_else(|| {
            today
                .checked_add_signed(chrono::Duration::days(27))
                .unwrap_or(NaiveDate::MAX)
        });
    let day = chosen().unwrap_or(today).min(last_date);
    let mut refresh = use_signal(|| 0u64);
    let cache = use_hook(|| try_consume_context::<HistoryCache>().unwrap_or_default());
    let cache_for_refresh = cache.clone();
    let plan_version = (day >= today).then_some((today, version));
    rsx! {
        RhoDateControls { day, last_date, blocked,
            on_select: move |date| chosen.set((date != today).then_some(date)),
            on_refresh: move |_| {
                cache_for_refresh.0.borrow_mut().retain(|(key, _)| key.date != day);
                refresh += 1;
            }
        }
        if !blocked {
            HistoryRequest {
                key: "{day}-{plan_version:?}-{refresh}", day, plan_version, cache,
                on_observe: move |(day, limit):(NaiveDate,NaiveDate)| {
                    if day > today {
                        observed_day.set(day);
                    }
                    if observed_limit() != Some((day, limit)) {
                        observed_limit.set(Some((day, limit)));
                    }
                }
            }
        }
    }
}

#[component]
pub(super) fn RhoDateControls(
    day: NaiveDate,
    first_date: Option<NaiveDate>,
    last_date: NaiveDate,
    #[props(default)] blocked: bool,
    on_select: EventHandler<NaiveDate>,
    on_refresh: Option<EventHandler<()>>,
) -> Element {
    let can_select = move |date| first_date.is_none_or(|first| date >= first) && date <= last_date;
    let weekday = day.weekday();
    rsx! {
        div { class: "rho-date-controls",
            button { r#type: "button", disabled: blocked || Some(day) == first_date,
                onclick: move |_| if let Some(prev) = day.pred_opt().filter(|d| can_select(*d)) {
                    on_select.call(prev);
                }, "前日" }
            div { class: "rho-date-field",
                input { r#type: "date", aria_label: "ρ推移の日付", value: "{day}",
                    min: first_date.map(|date| date.to_string()), max: "{last_date}", disabled: blocked,
                    onchange: move |event| if let Ok(date) = event.value().parse::<NaiveDate>() {
                        if can_select(date) { on_select.call(date); }
                    }
                }
                span { class: "rho-date-weekday",
                    "("
                    span { class: weekday_class(weekday), "{weekday_jp(weekday)}" }
                    ")"
                }
            }
            button { r#type: "button", disabled: blocked || day >= last_date,
                onclick: move |_| if let Some(next) = day.succ_opt().filter(|d| can_select(*d)) {
                    on_select.call(next);
                }, "翌日" }
            if let Some(refresh) = on_refresh {
                button { r#type: "button", disabled: blocked, aria_label: "ρ推移を更新",
                    onclick: move |_| refresh.call(()), "更新" }
            }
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
    plan_version: Option<(NaiveDate, i64)>,
    cache: HistoryCache,
    on_observe: EventHandler<(NaiveDate, NaiveDate)>,
) -> Element {
    let result = use_resource(move || {
        let cache = cache.clone();
        async move {
            let key = RequestKey {
                date: day,
                plan_version,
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
                if let Ok(limit) = report.last_selectable_date.parse() {
                    on_observe.call((day, limit));
                }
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn 未来日のキャッシュは変更世代と論理日変更で失効し過去日は再利用する() {
        let today = NaiveDate::from_ymd_opt(2026, 9, 5).unwrap();
        let future = today.succ_opt().unwrap();
        let key = RequestKey {
            date: future,
            plan_version: Some((today, 1)),
        };
        let report = RhoHistory {
            start: 0,
            end: 60,
            observed: -60,
            today: false,
            last_selectable_date: "2026-10-02".into(),
            forecast: vec![],
            completed: vec![],
            one: 60,
            repeat: 0,
            unfinished_count: 1,
            free_minutes: vec![true],
        };
        let cache = HistoryCache::default();
        cache.insert(key.clone(), report.clone());
        assert_eq!(cache.get(&key), Some(report.clone()));
        assert!(cache
            .get(&RequestKey {
                date: future,
                plan_version: Some((today, 2))
            })
            .is_none());
        assert!(cache
            .get(&RequestKey {
                date: future,
                plan_version: Some((future, 1))
            })
            .is_none());
        assert!(cache
            .get(&RequestKey {
                date: future,
                plan_version: None
            })
            .is_none());
        let history = RequestKey {
            date: today.pred_opt().unwrap(),
            plan_version: None,
        };
        cache.insert(history.clone(), report.clone());
        assert_eq!(cache.get(&history), Some(report));
    }
}
