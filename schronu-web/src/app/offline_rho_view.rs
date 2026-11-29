use crate::app::rho_graph::RhoGraph;
use crate::app::rho_view::RhoDateControls;
use crate::client::local_time::jst_logical_date;
use crate::client::offline::OfflineState;
use chrono::NaiveDate;
use dioxus::prelude::*;
use std::rc::Rc;

#[component]
pub(super) fn SavedRhoView(state: Rc<OfflineState>, now_ms: ReadSignal<i64>) -> Element {
    let mut selected = use_signal(|| None::<NaiveDate>);
    let initial_day = use_hook(|| jst_logical_date(*now_ms.peek()));
    let days = &state.bundle.rho_days;
    let Some(((&first, _), (&last, _))) = days.first_key_value().zip(days.last_key_value()) else {
        return rsx! { p { role: "status", "この保存データにはρ推移がありません" } };
    };
    let day = selected()
        .or(initial_day)
        .unwrap_or(first)
        .clamp(first, last);
    let Some(report) = days.get(&day) else {
        return rsx! { p { role: "status", "この日付のρ推移は保存されていません" } };
    };
    rsx! {
        RhoDateControls { day, first_date: first, last_date: last, on_select: move |date| selected.set(Some(date)) }
        {rsx! { RhoGraph { key: "{day}", report: report.history.clone(), offline_clock: (day, now_ms), completions: state.rho_completions(&report.tasks) } }}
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
            |state: Rc<OfflineState>| rsx! { SavedRhoView { state, now_ms: 0_i64 } },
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
            |state: Rc<OfflineState>| rsx! { SavedRhoView { state, now_ms: 0_i64 } },
            Rc::new(state),
        );
        dom.rebuild_in_place();
        assert!(dioxus::ssr::render(&dom).contains("この保存データにはρ推移がありません"));
    }
}
