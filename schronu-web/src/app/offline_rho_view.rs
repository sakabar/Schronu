use crate::app::date_navigation::{saved_schedule_date_buttons, DateNavigation, DateSteps};
use crate::app::rho_graph::RhoGraph;
use crate::client::offline::OfflineState;
use crate::client::rho_activity::RhoActivity;
use chrono::NaiveDate;
use dioxus::prelude::*;
use std::rc::Rc;

#[component]
pub(super) fn SavedRhoView(
    state: Rc<OfflineState>,
    now_ms: ReadSignal<i64>,
    day: NaiveDate,
    today: Option<NaiveDate>,
    #[props(default)] date_input_text: String,
    date_input_error: Option<String>,
    #[props(default)] on_select_date: EventHandler<String>,
    #[props(default)] on_date_input_change: EventHandler<String>,
    #[props(default)] on_submit_date_input: EventHandler<()>,
    on_select: EventHandler<NaiveDate>,
) -> Element {
    let days = &state.bundle.rho_days;
    let Some(((&first, _), (&last, _))) = days.first_key_value().zip(days.last_key_value()) else {
        return rsx! { p { role: "status", "{day} この保存データにはρ推移がありません" } };
    };
    let date_buttons =
        saved_schedule_date_buttons(state.bundle.days.keys(), today, &day.to_string());
    rsx! {
        DateNavigation {
            dates: date_buttons,
            date_input_text,
            date_input_error,
            steps: DateSteps { day, first_date: Some(first), last_date: last, on_select },
            on_select_date,
            on_date_input_change,
            on_submit_date_input,
        }
        if let Some(report) = days.get(&day) {
            RhoGraph { activity: RhoActivity {
                sessions: state.sessions.iter().map(|session| (session.clone(), now_ms().div_euclid(1000))).collect(),
                recorded: state.rho_intervals(day, report.observed),
                completed_tasks: report.tasks.keys().filter(|id| state.completed(id)).cloned().collect(),
            }, key: "{day}", report: report.clone(), offline_clock: (day, now_ms), completions: state.rho_completions(&report.tasks) }
        } else {
            p { role: "status", "この日のデータは保存されていません。" }
            if day < first || day > last {
                button { r#type: "button", onclick: move |_| on_select.call(day.clamp(first, last)),
                    if day < first { "保存初日を表示" } else { "保存最終日を表示" }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn 保存日時と両rhoの専用欄を省き選択時刻の値を表示する() {
        use schronu_shared::rho::RhoHistory;
        let mut state = crate::client::offline::tests::family();
        let date = state.bundle.snapshot.logical_date.parse().unwrap();
        state.bundle.rho_days.insert(
            date,
            RhoHistory {
                start: 0,
                end: 600,
                observed: 0,
                today: true,
                last_selectable_date: date.to_string(),
                one: 300,
                repeat: 0,
                unfinished_count: 1,
                reservations: None,
                forecast: vec![],
                completed: vec![],
                free_minutes: vec![true; 10],
                tasks: Default::default(),
            },
        );
        let mut dom = VirtualDom::new_with_props(
            |state: Rc<OfflineState>| rsx! { SavedRhoView { day: state.bundle.snapshot.logical_date.parse::<NaiveDate>().unwrap(), state, now_ms: 0_i64, on_select: |_| {} } },
            Rc::new(state),
        );
        dom.rebuild_in_place();
        let html = dioxus::ssr::render(&dom);
        assert!(!html.contains("保存時点"), "{html}");
        assert_eq!(html.matches("rho-equation rep").count(), 1);
        assert_eq!(html.matches("rho-equation one").count(), 1);
        assert_eq!(html.matches("= 0.50, Lq = 1.0").count(), 2);
    }

    #[test]
    fn rho未保存の旧形式から復元した画面に案内を出す() {
        let mut json = serde_json::to_value(crate::client::offline::tests::family()).unwrap();
        json["bundle"].as_object_mut().unwrap().remove("rho_days");
        let state: OfflineState = serde_json::from_value(json).unwrap();
        let mut dom = VirtualDom::new_with_props(
            |state: Rc<OfflineState>| rsx! { SavedRhoView { day: state.bundle.snapshot.logical_date.parse::<NaiveDate>().unwrap(), state, now_ms: 0_i64, on_select: |_| {} } },
            Rc::new(state),
        );
        dom.rebuild_in_place();
        assert!(dioxus::ssr::render(&dom).contains("この保存データにはρ推移がありません"));
    }
}
