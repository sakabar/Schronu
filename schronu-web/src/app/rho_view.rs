use super::rho_graph::RhoGraph;
use crate::client::state::RhoViewState;
use dioxus::prelude::*;

#[component]
pub(super) fn RhoView(state: RhoViewState, navigation: Element) -> Element {
    let RhoViewState {
        day,
        last_date,
        report,
        activity,
        loading,
        error,
    } = state;
    rsx! {
        {navigation}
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::date_navigation::{project_date_buttons, DateNavigation, DateSteps};
    use crate::client::date_buttons::logical_date_buttons;
    use chrono::NaiveDate;

    #[test]
    fn 対象範囲外でも一覧と共有する日付を表示する() {
        let mut dom = VirtualDom::new(|| {
            let day = NaiveDate::from_ymd_opt(2026, 10, 25).unwrap();
            let last_date = day.pred_opt().unwrap();
            let dates = logical_date_buttons("2026-09-27").unwrap();
            let steps = DateSteps {
                day,
                first_date: None,
                last_date,
                on_select: EventHandler::new(|_| {}),
            };
            rsx! {
                RhoView {
                    state: RhoViewState {
                        day,
                        last_date,
                        report: None,
                        activity: Default::default(),
                        loading: false,
                        error: None,
                    },
                    navigation: rsx! {
                        DateNavigation {
                            dates: project_date_buttons(dates, Some("2026-10-25")),
                            date_input_text: "2026/10/25".to_owned(),
                            date_input_error: None,
                            steps,
                            on_select_date: |_| {},
                            on_date_input_change: |_| {},
                            on_submit_date_input: |_| {},
                        }
                    },
                }
            }
        });
        dom.rebuild_in_place();
        let html = dioxus::ssr::render(&dom);
        assert!(html.contains("class=\"date-jump-form\""), "{html}");
        assert_eq!(html.matches("class=\"date-pill\"").count(), 8, "{html}");
        assert!(!html.contains(">全て</button>"), "{html}");
        assert!(html.contains("datetime=\"2026-10-25\""), "{html}");
        assert!(html.contains("value=\"2026/10/25\""), "{html}");
        assert!(html.contains(">前日</button>"), "{html}");
        assert!(html.contains("disabled=true>翌日</button>"), "{html}");
        assert!(html.contains("対象範囲外です。"), "{html}");
    }
}
