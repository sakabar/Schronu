use crate::app::rho_graph::RhoGraph;
use crate::app::rho_view::RhoDateControls;
use crate::client::offline::OfflineState;
use crate::client::rho_activity::{RhoActivity, WorkInterval};
use chrono::NaiveDate;
use dioxus::prelude::*;
use std::rc::Rc;

#[component]
pub(super) fn SavedRhoView(
    state: Rc<OfflineState>,
    now_ms: ReadSignal<i64>,
    day: NaiveDate,
    on_select: EventHandler<NaiveDate>,
) -> Element {
    let days = &state.bundle.rho_days;
    let Some(((&first, _), (&last, _))) = days.first_key_value().zip(days.last_key_value()) else {
        return rsx! { p { role: "status", "{day} この保存データにはρ推移がありません" } };
    };
    rsx! {
        RhoDateControls { day, first_date: first, last_date: last, on_select }
        if let Some(report) = days.get(&day) {
            RhoGraph { activity: RhoActivity {
                sessions: state.sessions.iter().map(|session| (session.clone(), now_ms().div_euclid(1000))).collect(),
                recorded: state.completions_on(&day.to_string()).into_iter().filter_map(|row| {
                    let end = row.completed_at_epoch_ms.div_euclid(1000);
                    Some(WorkInterval { start: end.saturating_sub(row.actual_work_seconds?), end, estimate: row.estimated_work_seconds })
                }).collect(),
            }, key: "{day}", report: report.history.clone(), offline_clock: (day, now_ms), completions: state.rho_completions(&report.tasks) }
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
        use schronu_shared::rho::{RhoHistory, SavedRhoDay};
        let mut state = crate::client::offline::tests::family();
        let date = state.bundle.snapshot.logical_date.parse().unwrap();
        state.bundle.rho_days.insert(
            date,
            SavedRhoDay {
                history: RhoHistory {
                    start: 0,
                    end: 600,
                    observed: 0,
                    today: true,
                    last_selectable_date: date.to_string(),
                    one: 300,
                    repeat: 0,
                    unfinished_count: 1,
                    forecast: vec![],
                    completed: vec![],
                    free_minutes: vec![true; 10],
                },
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
