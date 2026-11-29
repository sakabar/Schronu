use crate::app::rho_graph::{RhoGraph, SavedRhoValues};
use crate::app::rho_view::RhoDateControls;
use crate::client::offline::{format_jst, OfflineState};
use chrono::NaiveDate;
use dioxus::prelude::*;
use std::rc::Rc;

#[component]
pub(super) fn SavedRhoView(state: Rc<OfflineState>) -> Element {
    let mut selected = use_signal(|| None::<NaiveDate>);
    let days = &state.bundle.rho_days;
    let Some(((&first, baseline), (&last, _))) = days.first_key_value().zip(days.last_key_value())
    else {
        return rsx! { p { role: "status", "この保存データにはρ推移がありません" } };
    };
    let day = selected().unwrap_or(first).clamp(first, last);
    let Some(report) = days.get(&day) else {
        return rsx! { p { role: "status", "この日付のρ推移は保存されていません" } };
    };
    let saved = format_jst(
        state.bundle.snapshot.observed_at_epoch_ms,
        "%Y/%m/%d %H:%M:%S",
    );
    rsx! {
        SavedRhoValues { report: baseline.history.clone(), saved }
        RhoDateControls { day, first_date: first, last_date: last, on_select: move |date| selected.set(Some(date)) }
        {rsx! { RhoGraph { key: "{day}", report: report.history.clone(), completions: state.rho_completions(&report.tasks) } }}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rho未保存の旧形式から復元した画面に案内を出す() {
        let mut json = serde_json::to_value(crate::client::offline::tests::family()).unwrap();
        json["bundle"].as_object_mut().unwrap().remove("rho_days");
        let state: OfflineState = serde_json::from_value(json).unwrap();
        let mut dom = VirtualDom::new_with_props(
            |state: Rc<OfflineState>| rsx! { SavedRhoView { state } },
            Rc::new(state),
        );
        dom.rebuild_in_place();
        assert!(dioxus::ssr::render(&dom).contains("この保存データにはρ推移がありません"));
    }
}
