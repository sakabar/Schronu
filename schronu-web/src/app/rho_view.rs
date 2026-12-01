use super::load_view_format::{weekday_class, weekday_jp};
use super::rho_graph::RhoGraph;
use crate::client::state::RhoViewState;
use chrono::{Datelike, NaiveDate};
use dioxus::prelude::*;

#[component]
pub(super) fn RhoView(
    state: RhoViewState,
    blocked: bool,
    on_select: EventHandler<NaiveDate>,
) -> Element {
    let RhoViewState {
        day,
        last_date,
        report,
        activity,
        loading,
        error,
    } = state;
    rsx! {
        RhoDateControls { day, last_date, blocked, on_select }
        if day > last_date {
            p { role: "status", "対象範囲外です。" }
        } else {
            if let Some(message) = error {
                p { role: "alert", "{message}" }
            }
            if let Some(report) = report {
                RhoGraph { key: "{day}", report, activity }
            } else if loading {
                p { role: "status", "ρ推移を取得しています…" }
            } else {
                p { role: "status", "ρ推移は未取得です。" }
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
) -> Element {
    let can_select = move |date| first_date.is_none_or(|first| date >= first) && date <= last_date;
    let weekday = day.weekday();
    let previous = day.pred_opt().filter(|d| can_select(*d));
    let next = day.succ_opt().filter(|d| can_select(*d));
    rsx! {
        div { class: "rho-date-controls",
            button { r#type: "button", disabled: blocked || previous.is_none(),
                onclick: move |_| if let Some(prev) = previous {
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
            button { r#type: "button", disabled: blocked || next.is_none(),
                onclick: move |_| if let Some(next) = next {
                    on_select.call(next);
                }, "翌日" }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn 対象範囲外でも一覧と共有する日付を表示する() {
        let mut dom = VirtualDom::new(|| {
            rsx! {
                RhoView {
                    state: RhoViewState {
                        day: NaiveDate::from_ymd_opt(2026, 10, 25).unwrap(),
                        last_date: NaiveDate::from_ymd_opt(2026, 10, 24).unwrap(),
                        report: None,
                        activity: Default::default(),
                        loading: false,
                        error: None,
                    },
                    blocked: false,
                    on_select: |_| {},
                }
            }
        });
        dom.rebuild_in_place();
        let html = dioxus::ssr::render(&dom);
        assert!(html.contains("value=\"2026-10-25\""), "{html}");
        assert!(html.contains("max=\"2026-10-24\""), "{html}");
        assert!(html.contains("対象範囲外です。"), "{html}");
    }
}
