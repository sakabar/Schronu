use super::super::load_view::LoadView;
use super::super::view_test_support::{
    class_click_listeners, dispatch_click, rebuild_with_class_click_listeners,
};
use crate::{BandDay, BandDurations};
use dioxus::prelude::*;
use std::sync::{Arc, Mutex};

#[derive(Clone)]
struct Props {
    selected: Arc<Mutex<Vec<String>>>,
    start_date: Option<chrono::NaiveDate>,
}

fn root(props: Props) -> Element {
    let rows = [(1, -1, 1), (0, 0, 0), (-1, 123 * 3600 + 45 * 60, -1)]
        .into_iter()
        .enumerate()
        .map(|(index, (rho, free, day_difference))| BandDay {
            logical_date: format!("2026-11-{:02}", index + 7),
            accumulated_rho_diff_seconds: rho,
            accumulated_free_diff_seconds: free,
            durations: BandDurations {
                unavailable_seconds: 8 * 3600,
                elapsed_seconds: 0,
                repetitive_seconds: 0,
                non_repetitive_seconds: 16 * 3600 + day_difference,
                rho_leeway_seconds: 0,
            },
        })
        .collect();
    rsx! {
        LoadView {
            rows,
            observed_at_epoch_ms: None,
            loading: false,
            error: None,
            on_refresh: move |_| {},
            on_select_date: move |date| props.selected.lock().unwrap().push(date),
        }
    }
}

fn render() -> String {
    let mut dom = VirtualDom::new_with_props(
        root,
        Props {
            selected: Arc::default(),
            start_date: None,
        },
    );
    dom.rebuild_to_vec();
    dioxus::ssr::render(&dom)
}

#[test]
fn 日別負荷は共通見出しと日付数値帯の順に表示する() {
    let html = render();
    let heading = html
        .split("load-column-headings")
        .nth(1)
        .unwrap()
        .split("load-days")
        .next()
        .unwrap();
    let labels = ["日付", "余差累", "超過", "時間内訳", "失敗"];
    let positions = labels.map(|label| heading.find(label).unwrap());
    assert!(positions.windows(2).all(|pair| pair[0] < pair[1]));
    assert!(
        html.contains("<span>11/7</span><span class=\"load-weekday is-saturday\">(土)</span>"),
        "{html}"
    );
    assert!(!html.contains("load-today"));
    assert!(!html.contains("一覧を見る"));
    assert!(!html.contains("load-overview-caption"));
    assert!(!html.contains("24:00"));
    for row in html.split("<button class=\"load-day").skip(1) {
        let row = row.split("</button>").next().unwrap();
        let date = row.find("class=\"load-date\"").unwrap();
        let first_value = row.find("class=\"load-metric-value").unwrap();
        let bands = row.find("class=\"load-bands\"").unwrap();
        assert!(date < first_value && first_value < bands, "{row}");
        assert_eq!(row.matches("class=\"load-metric-value").count(), 2);
    }
}

#[test]
fn 日別負荷は余差累と超過のゼロを灰色にし丸め前の正負を維持する() {
    let html = render();
    let rows = html
        .split("<button class=\"load-day")
        .skip(1)
        .collect::<Vec<_>>();
    let expected = [
        [("is-over", "+00:00"), ("is-over", "00:00")],
        [("is-zero", "+00:00"), ("is-zero", "0:00")],
        [("is-within", "-00:00"), ("is-within", "-00:00")],
    ];
    let aria_values = ["超過0時間0分1秒", "超過0時間0分", "超過マイナス0時間0分1秒"];
    assert_eq!(rows.len(), expected.len());
    for ((row, values), aria_value) in rows.iter().zip(expected).zip(aria_values) {
        assert!(row.contains(&format!("{aria_value}、")), "{row}");
        let rendered = row
            .split("</button>")
            .next()
            .unwrap()
            .split("<strong class=\"load-metric-value ")
            .skip(1)
            .collect::<Vec<_>>();
        assert_eq!(rendered.len(), 2);
        for (actual, (class, value)) in rendered.iter().zip(values) {
            assert!(
                actual.starts_with(&format!("{class}\">{value}</strong>")),
                "{actual}"
            );
        }
    }
}

#[test]
fn 日別負荷の各行は対象日の一覧選択を通知する() {
    let selected = Arc::default();
    let mut dom = VirtualDom::new_with_props(
        root,
        Props {
            selected: Arc::clone(&selected),
            start_date: None,
        },
    );
    let listeners = rebuild_with_class_click_listeners(&mut dom, "load-day");
    assert_eq!(listeners.len(), 3);
    for id in &listeners {
        dispatch_click(&dom, *id);
    }
    assert_eq!(
        *selected.lock().unwrap(),
        ["2026-11-07", "2026-11-08", "2026-11-09"]
    );
}

fn fourteen_day_root(props: Props) -> Element {
    fourteen_day_view(props, None)
}

fn fourteen_day_view(props: Props, offline_last_schedule_date: Option<String>) -> Element {
    let start = props
        .start_date
        .unwrap_or_else(|| chrono::NaiveDate::from_ymd_opt(2026, 11, 25).unwrap());
    let rows = (0..14)
        .map(|offset| BandDay {
            logical_date: (start + chrono::Duration::days(offset)).to_string(),
            accumulated_rho_diff_seconds: 0,
            accumulated_free_diff_seconds: 0,
            durations: BandDurations {
                unavailable_seconds: 8 * 3600,
                elapsed_seconds: 4 * 3600 * i64::from(offset == 0),
                repetitive_seconds: 5 * 3600,
                non_repetitive_seconds: if offset == 0 { 330 * 60 } else { 2 * 3600 },
                rho_leeway_seconds: 3600,
            },
        })
        .collect();
    rsx! {
        LoadView {
            rows,
            offline_last_schedule_date,
            observed_at_epoch_ms: None,
            loading: false,
            error: None,
            on_refresh: move |_| {},
            on_select_date: move |date| props.selected.lock().unwrap().push(date),
        }
    }
}

#[test]
fn オフライン日別負荷は十四日すべての行から選択日を開く() {
    let selected = Arc::default();
    let mut dom = VirtualDom::new_with_props(
        |props| fourteen_day_view(props, Some("2026-12-01".to_owned())),
        Props {
            selected: Arc::clone(&selected),
            start_date: None,
        },
    );
    let tabs = rebuild_with_class_click_listeners(&mut dom, "load-mode-tab");
    let initial_html = dioxus::ssr::render(&dom);
    assert!(
        initial_html.contains("aria-pressed=true>ρ推移"),
        "{initial_html}"
    );
    dispatch_click(&dom, tabs[1]);
    let listeners = class_click_listeners(dom.render_immediate_to_vec().edits, "load-day");
    let html = dioxus::ssr::render(&dom);
    assert!(html.contains("2026-11-25から14日の負荷"));
    assert!(html.contains("<div class=\"load-horizon-divider\">7日後以降は予定の保存範囲外</div>"));
    assert_eq!(html.matches("予定の明細は保存範囲外です。").count(), 7);
    let refresh = html
        .split_once("class=\"load-refresh\"")
        .unwrap()
        .1
        .split_once("</button>")
        .unwrap()
        .0;
    assert!(refresh.contains("hidden=true") && refresh.contains("disabled=true"));
    for id in &listeners {
        dispatch_click(&dom, *id);
    }
    let dates = selected.lock().unwrap();
    assert_eq!(dates.len(), 14);
    assert_eq!(dates.first().unwrap(), "2026-11-25");
    assert_eq!(dates.last().unwrap(), "2026-12-08");
}

#[test]
fn 日別負荷の超過は余差を除き帯の余差と空きを維持する() {
    let mut dom = VirtualDom::new_with_props(
        fourteen_day_root,
        Props {
            selected: Arc::default(),
            start_date: None,
        },
    );
    dom.rebuild_to_vec();
    let html = dioxus::ssr::render(&dom);
    let today = html
        .split_once("<button class=\"load-day is-today\"")
        .unwrap()
        .1
        .split_once("</button>")
        .unwrap()
        .0;
    assert!(today.contains("load-metric-value is-within\">-01:30</strong>"));
    assert!(today.contains("超過マイナス1時間30分、繰返作業の失敗確率未算出。"));
    let failure_value = today
        .split_once("class=\"load-failure-value\"")
        .unwrap()
        .1
        .split_once("</strong>")
        .unwrap()
        .0;
    assert!(failure_value.ends_with(">—"));
    assert!(!failure_value.contains("color:var("));
    assert!(today.contains("余差1時間0分、空き0時間30分"));
    assert_eq!(
        today
            .matches("load-overflow-fill is-zero\" style=\"width:0.0000%")
            .count(),
        2
    );
    assert!(today.contains("load-band-segment is-leeway\" style=\"width:4.1667%"));
    assert!(today.contains("load-band-segment is-free\" style=\"width:2.0833%"));
}

#[test]
fn 日別負荷は開始曜日にかかわらず七日後の直前に区切りを表示する() {
    for (day, earlier_in_week) in [(25, 2), (30, 0)] {
        let mut dom = VirtualDom::new_with_props(
            fourteen_day_root,
            Props {
                selected: Arc::default(),
                start_date: chrono::NaiveDate::from_ymd_opt(2026, 11, day),
            },
        );
        dom.rebuild_to_vec();
        let html = dioxus::ssr::render(&dom);
        let (before, after) = html
            .split_once("<div class=\"load-horizon-divider\">7日後以降</div>")
            .expect("日別負荷に7日後以降の区切りが必要");
        let day_button = "<button class=\"load-day";
        assert_eq!(before.matches(day_button).count(), 7);
        assert_eq!(after.matches(day_button).count(), 7);
        assert_eq!(html.matches("load-horizon-divider").count(), 1);
        let week = before.rsplit_once("<div class=\"load-week\">").unwrap().1;
        assert_eq!(week.matches(day_button).count(), earlier_in_week);
    }
    assert!(!render().contains("load-horizon-divider"));
}

#[test]
fn 日別負荷は月境界を跨ぐ14日を表示し最終日を選択できる() {
    let selected = Arc::default();
    let mut dom = VirtualDom::new_with_props(
        fourteen_day_root,
        Props {
            selected: Arc::clone(&selected),
            start_date: None,
        },
    );
    let listeners = rebuild_with_class_click_listeners(&mut dom, "load-day");
    let html = dioxus::ssr::render(&dom);
    assert!(html.contains("今日から14日の負荷"), "{html}");
    assert_eq!(html.matches("<button class=\"load-day").count(), 14);
    assert!(html.contains("<span>11/25</span><span class=\"load-weekday\">(水)</span>"));
    assert!(html.contains("<span>12/8</span><span class=\"load-weekday\">(火)</span>"));
    assert!(!html.contains("14日間"));
    assert!(!html.contains('〜'));
    assert_eq!(listeners.len(), 14);
    dispatch_click(&dom, *listeners.last().unwrap());
    assert_eq!(*selected.lock().unwrap(), ["2026-12-08"]);
}

#[test]
fn 日別負荷は日曜と月曜の間で週を分け月境界でも日付選択を維持する() {
    let selected = Arc::default();
    let mut dom = VirtualDom::new_with_props(
        fourteen_day_root,
        Props {
            selected: Arc::clone(&selected),
            start_date: None,
        },
    );
    let listeners = rebuild_with_class_click_listeners(&mut dom, "load-day");
    let html = dioxus::ssr::render(&dom);
    let weeks = html
        .split("<div class=\"load-week\">")
        .skip(1)
        .collect::<Vec<_>>();
    assert_eq!(weeks.len(), 3, "{html}");
    let dates = [
        ("11/25", "11/29", 5),
        ("11/30", "12/6", 7),
        ("12/7", "12/8", 2),
    ];
    for (week, (first, last, count)) in weeks.iter().zip(dates) {
        assert_eq!(week.matches("<button class=\"load-day").count(), count);
        assert!(week.contains(&format!("<span>{first}</span>")));
        assert!(week.contains(&format!("<span>{last}</span>")));
    }
    for id in &listeners {
        dispatch_click(&dom, *id);
    }
    let start = chrono::NaiveDate::from_ymd_opt(2026, 11, 25).unwrap();
    let expected = (0..14)
        .map(|offset| (start + chrono::Duration::days(offset)).to_string())
        .collect::<Vec<_>>();
    assert_eq!(*selected.lock().unwrap(), expected);
}

#[test]
fn 日別負荷は月曜開始時に先頭の空週を追加しない() {
    for (start, first, second) in [
        ((2026, 11, 30), "11/30", "12/7"),
        ((2026, 5, 25), "5/25", "6/1"),
    ] {
        let mut dom = VirtualDom::new_with_props(
            fourteen_day_root,
            Props {
                selected: Arc::default(),
                start_date: chrono::NaiveDate::from_ymd_opt(start.0, start.1, start.2),
            },
        );
        dom.rebuild_to_vec();
        let html = dioxus::ssr::render(&dom);
        let weeks = html
            .split("<div class=\"load-week\">")
            .skip(1)
            .collect::<Vec<_>>();
        assert_eq!(weeks.len(), 2, "{html}");
        for (week, date) in weeks.iter().zip([first, second]) {
            assert!(week.contains(&format!(
                "<span>{date}</span><span class=\"load-weekday\">(月)</span>"
            )));
            assert_eq!(week.matches("<button class=\"load-day").count(), 7);
        }
    }
}

#[test]
fn 日別負荷は更新時刻を表示せず括弧を含む週末曜日を色分けする() {
    let html = render();
    assert!(!html.contains("load-updated"));
    assert!(
        html.contains("<span class=\"load-weekday is-saturday\">(土)</span>"),
        "{html}"
    );
    assert!(
        html.contains("<span class=\"load-weekday is-sunday\">(日)</span>"),
        "{html}"
    );
    assert!(
        html.contains("<span class=\"load-weekday\">(月)</span>"),
        "{html}"
    );
    assert!(!html.contains("空差累"));
}

fn bounded_values_root() -> Element {
    rsx! {
        LoadView {
            rows: vec![BandDay {
                logical_date: "2026-12-31".to_owned(),
                accumulated_rho_diff_seconds: -100 * 3600,
                accumulated_free_diff_seconds: 100 * 3600,
                durations: BandDurations {
                    unavailable_seconds: 0, elapsed_seconds: 0,
                    repetitive_seconds: 0, non_repetitive_seconds: 147 * 3600,
                    rho_leeway_seconds: 0,
                },
            }],
            observed_at_epoch_ms: None, loading: false, error: None,
            on_refresh: move |_| {}, on_select_date: move |_| {},
        }
    }
}

#[test]
fn 日別負荷の2桁表示は上限を超える実値をariaへ保持する() {
    let mut dom = VirtualDom::new(bounded_values_root);
    dom.rebuild_to_vec();
    let html = dioxus::ssr::render(&dom);
    assert!(html.contains(">-99:59</strong>"));
    assert!(html.contains(">99:59</strong>"));
    assert!(html.contains("余差累-100:00、超過123時間0分"));
    assert!(html.contains("<span>12/31</span><span class=\"load-weekday\">(木)</span>"));
}

#[test]
fn single_task_buffer_restores_the_saved_choice_and_defaults_to_on() {
    use super::super::load_view::{load_single_task_buffer, store_single_task_buffer};
    use crate::client::work_sessions::{KeyValueStorage, StorageError};
    use std::cell::RefCell;

    #[derive(Default)]
    struct Storage {
        value: RefCell<Option<String>>,
        fails: bool,
    }

    impl KeyValueStorage for Storage {
        fn get(&self, key: &str) -> Result<Option<String>, StorageError> {
            assert_eq!(key, "schronu_web.single_task_buffer.v1");
            if self.fails {
                return Err(StorageError::ReadFailed);
            }
            Ok(self.value.borrow().clone())
        }

        fn set(&self, key: &str, value: &str) -> Result<(), StorageError> {
            assert_eq!(key, "schronu_web.single_task_buffer.v1");
            if self.fails {
                return Err(StorageError::WriteFailed);
            }
            self.value.replace(Some(value.to_owned()));
            Ok(())
        }
    }

    let storage = Storage::default();
    assert!(load_single_task_buffer(&storage));
    store_single_task_buffer(&storage, false).unwrap();
    assert!(!load_single_task_buffer(&storage));
    store_single_task_buffer(&storage, true).unwrap();
    assert_eq!(storage.value.borrow().as_deref(), Some("true"));
    assert!(load_single_task_buffer(&storage));
    storage.value.replace(Some("invalid".to_owned()));
    assert!(load_single_task_buffer(&storage));

    let unavailable = Storage {
        fails: true,
        ..Storage::default()
    };
    assert!(load_single_task_buffer(&unavailable));
    assert_eq!(
        store_single_task_buffer(&unavailable, false),
        Err(StorageError::WriteFailed)
    );
}

#[test]
fn failure_probability_uses_unclipped_single_work_and_the_selected_buffer() {
    use super::super::load_view::failure_percentage;
    use crate::RoutineLoadForecast;

    let mut durations = BandDurations {
        unavailable_seconds: 50_400,
        elapsed_seconds: 18_000,
        repetitive_seconds: 30_000,
        non_repetitive_seconds: 10_000,
        rho_leeway_seconds: 0,
    };
    let forecast = RoutineLoadForecast {
        mean_remaining_seconds: 5_000.0,
        variance_seconds_squared: 1_000_000.0,
        estimated_occurrence_count: 0,
    };
    assert_eq!(
        failure_percentage(durations, Some(forecast), false),
        Some(0)
    );
    assert_eq!(
        failure_percentage(durations, Some(forecast), true),
        Some(50)
    );
    assert_eq!(failure_percentage(durations, None, true), None);
    durations.non_repetitive_seconds = 0;
    assert_eq!(
        failure_percentage(durations, Some(forecast), false),
        failure_percentage(durations, Some(forecast), true)
    );

    let empty_forecast = RoutineLoadForecast {
        mean_remaining_seconds: 0.0,
        variance_seconds_squared: 0.0,
        estimated_occurrence_count: 0,
    };
    durations.non_repetitive_seconds = 18_000;
    assert_eq!(
        failure_percentage(durations, Some(empty_forecast), false),
        Some(0)
    );
    assert_eq!(
        failure_percentage(durations, Some(empty_forecast), true),
        Some(100)
    );
}

#[test]
fn buffered_fractional_capacity_preserves_the_median_and_negative_capacity() {
    use super::super::load_view::failure_percentage;
    let durations = BandDurations {
        unavailable_seconds: 85_400,
        elapsed_seconds: 0,
        repetitive_seconds: 0,
        non_repetitive_seconds: 573,
        rho_leeway_seconds: 0,
    };
    let forecast = crate::RoutineLoadForecast {
        mean_remaining_seconds: 255.1,
        variance_seconds_squared: 100.0,
        estimated_occurrence_count: 0,
    };
    // 1,000 - 573 × 1.3 = 255.1 seconds, exactly at the mean.
    assert_eq!(
        failure_percentage(durations, Some(forecast), true),
        Some(50)
    );
    let negative_tenth = BandDurations {
        unavailable_seconds: 86_378,
        non_repetitive_seconds: 17,
        ..durations
    };
    // 22 - 17 × 1.3 = -0.1 seconds. The negative-capacity rule takes priority.
    assert_eq!(
        failure_percentage(negative_tenth, Some(forecast), true),
        Some(100)
    );
}

#[test]
fn daily_load_radio_changes_all_fourteen_forecasts_without_refreshing() {
    use super::super::view_test_support::{dispatch_platform_event, event_listener_ids};
    use chrono::{Duration, NaiveDate};

    fn root() -> Element {
        let start = NaiveDate::from_ymd_opt(2026, 11, 14).unwrap();
        let rows: Vec<_> = (0..14)
            .map(|offset| BandDay {
                logical_date: (start + Duration::days(offset)).to_string(),
                accumulated_rho_diff_seconds: 0,
                accumulated_free_diff_seconds: 0,
                durations: BandDurations {
                    unavailable_seconds: 50_400,
                    elapsed_seconds: 18_000,
                    repetitive_seconds: 5_000,
                    non_repetitive_seconds: 10_000,
                    rho_leeway_seconds: 0,
                },
            })
            .collect();
        let report = crate::RoutineLoadReport {
            start_date: start.to_string(),
            end_date: (start + Duration::days(27)).to_string(),
            horizon_day_count: 28,
            full_day_available_seconds_by_date: Default::default(),
            forecast_by_date: rows
                .iter()
                .enumerate()
                .map(|(day, row)| {
                    let (mean, variance) = match day {
                        0 => (4_940.0, 5_400.0_f64.powi(2)),
                        1 => (8_000.0, 0.0),
                        _ => (5_000.0, 1_000_000.0),
                    };
                    (
                        row.logical_date.clone(),
                        crate::RoutineLoadForecast {
                            mean_remaining_seconds: mean,
                            variance_seconds_squared: variance,
                            estimated_occurrence_count: 0,
                        },
                    )
                })
                .collect(),
            rows: Vec::new(),
        };
        rsx! {
            LoadView {
                rows, routine_load_report: Some(report), observed_at_epoch_ms: None,
                loading: false, error: None,
                on_refresh: move |_| -> () { panic!("buffer changes must stay local") },
                on_select_date: move |_| {},
            }
        }
    }
    let mut dom = VirtualDom::new(root);
    let ids = event_listener_ids(dom.rebuild_to_vec().edits, "change");
    let initial = dioxus::ssr::render(&dom);
    assert_eq!(initial.matches("繰返作業の失敗確率50%").count(), 12);
    assert_eq!(initial.matches("繰返作業の失敗確率49%").count(), 1);
    assert_eq!(initial.matches("繰返作業の失敗確率100%").count(), 1);
    assert!(initial.contains("color:var(--green-dark);\">49%"));
    assert!(initial.contains("color:var(--red);\">50%"));
    let off = ids[0];
    dispatch_platform_event(
        &dom,
        "change",
        off,
        Box::new(dioxus::html::SerializedFormData::new(
            "off".to_owned(),
            Vec::new(),
        )),
    );
    dom.render_immediate_to_vec();
    let changed = dioxus::ssr::render(&dom);
    assert_eq!(changed.matches("繰返作業の失敗確率0%").count(), 13);
    assert_eq!(changed.matches("繰返作業の失敗確率28%").count(), 1);
    assert!(changed.contains("color:var(--green-dark);\">0%"));
    let bands = |html: &str| html.matches("class=\"load-band-segment").count();
    assert_eq!(bands(&initial), bands(&changed));
}
