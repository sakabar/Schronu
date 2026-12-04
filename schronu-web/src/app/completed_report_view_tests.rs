#![cfg(feature = "server")]

use super::date_navigation::DateButtonViewModel;
use super::list_view::{CompletedListView, ListModeControl};
use crate::client::state::ListMode;
use crate::{CompletedTaskReport, CompletedTaskRow};
use chrono::{Local, TimeZone};
use dioxus::prelude::*;
use std::{cell::RefCell, rc::Rc};

use super::view_test_support::{
    dispatch_click, dispatch_platform_event, event_listener_for_control,
    rebuild_with_named_event_listeners, Control,
};
use dioxus::html::SerializedFormData;

#[component]
fn CompletedControlsHarness(events: Rc<RefCell<Vec<String>>>, blocked: bool) -> Element {
    let date_events = Rc::clone(&events);
    let submit_events = Rc::clone(&events);
    rsx! {
        CompletedListView {
            dates: Vec::new(),
            report: None,
            selected_logical_date: None,
            date_input_text: "invalid".to_owned(),
            date_input_error: Some("有効な日付を入力してください。".to_owned()),
            filter_text: "検索対象".to_owned(),
            server_actions_blocked: blocked,
            on_select_date: move |_| {},
            on_date_input_change: move |text| date_events.borrow_mut().push(format!("date:{text}")),
            on_submit_date_input: move |_| submit_events.borrow_mut().push("submit".to_owned()),
            on_filter_change: move |text| events.borrow_mut().push(format!("filter:{text}")),
        }
    }
}

#[test]
fn 完了一覧は日付送信と検索を分離して共通操作領域を表示する() {
    for blocked in [false, true] {
        let events = Rc::new(RefCell::new(Vec::new()));
        let mut dom = VirtualDom::new_with_props(
            CompletedControlsHarness,
            CompletedControlsHarnessProps {
                events: Rc::clone(&events),
                blocked,
            },
        );
        let listeners = rebuild_with_named_event_listeners(&mut dom);
        let html = dioxus::ssr::render(&dom);
        assert!(html.contains("aria-label=\"入力した日付を表示\""), "{html}");
        assert!(html.contains(">→</button>"), "{html}");
        assert!(html.contains("aria-invalid=true"), "{html}");
        assert!(
            html.contains("aria-describedby=\"date-input-error\""),
            "{html}"
        );
        assert!(html.find("</form>").unwrap() < html.find("id=\"date-input-error\"").unwrap());
        assert!(
            html.find("class=\"task-name-filter\"").unwrap()
                < html.find("id=\"date-input-error\"").unwrap()
        );
        assert_eq!(html.contains("disabled=true"), blocked);

        assert_eq!(
            listeners.iter().filter(|(name, _)| name == "input").count(),
            2
        );
        for (label, value) in [("表示する日付", "11/7"), ("タスク名を検索", "確認")]
        {
            let id =
                event_listener_for_control(&dom, "input", Control::Attribute("aria-label", label));
            dispatch_platform_event(
                &dom,
                "input",
                id,
                Box::new(SerializedFormData::new(value.to_owned(), Vec::new())),
            );
        }
        let clear = listeners
            .iter()
            .find(|(name, _)| name == "click")
            .unwrap()
            .1;
        dispatch_click(&dom, clear);
        assert_eq!(*events.borrow(), ["date:11/7", "filter:確認", "filter:"]);
        let submit = listeners
            .iter()
            .find(|(name, _)| name == "submit")
            .unwrap()
            .1;
        dispatch_platform_event(
            &dom,
            "submit",
            submit,
            Box::new(SerializedFormData::new(String::new(), Vec::new())),
        );
        assert_eq!(
            events.borrow().last().unwrap(),
            if blocked { "filter:" } else { "submit" }
        );
    }
}

fn completed_root() -> Element {
    completed_root_with_offset(None)
}

fn completed_root_with_offset(display_offset: Option<Callback<i64, Option<i32>>>) -> Element {
    rsx! {
        div {
            ListModeControl {
                selected_mode: ListMode::Completed,
                on_switch_list_mode: move |_| {},
            }
            CompletedListView {
                display_offset,
                dates: vec![DateButtonViewModel {
                    logical_date: "2026-09-16".to_owned(),
                    label: "水 今日".to_owned(),
                    selected: true,
                }],
                report: Some(CompletedTaskReport {
                    rows: vec![
                        CompletedTaskRow {
                        task_id: "00000000-0000-4000-8000-000000000001".to_owned(),
                        task_name: "設計を仕上げる".to_owned(),
                        project_name: "Schronu".to_owned(),
                        completed_at_epoch_ms: 1_789_551_723_000,
                        actual_work_seconds: 360_001,
                        estimated_work_seconds: 359_999,
                        task_display_kind: Default::default(),
                        },
                        CompletedTaskRow {
                        task_id: "00000000-0000-4000-8000-000000000002".to_owned(),
                        task_name: "差分なし".to_owned(),
                        project_name: "個人".to_owned(),
                        completed_at_epoch_ms: 1_789_551_724_000,
                        actual_work_seconds: 0,
                        estimated_work_seconds: 0,
                        task_display_kind: Default::default(),
                        },
                        CompletedTaskRow {
                        task_id: "00000000-0000-4000-8000-000000000003".to_owned(),
                        task_name: "見積内".to_owned(),
                        project_name: "個人".to_owned(),
                        completed_at_epoch_ms: 1_789_551_725_000,
                        actual_work_seconds: 1,
                        estimated_work_seconds: 3,
                        task_display_kind: Default::default(),
                        },
                    ],
                    in_progress_actual_work_seconds: None,
                    total_actual_work_seconds: 360_001,
                    available_seconds: 288_000,
                    recorded_percentage: Some(125),
                }),
                selected_logical_date: Some("2026-09-16".to_owned()),
                date_input_text: String::new(),
                date_input_error: None,
                filter_text: String::new(),
                on_select_date: move |_| {},
                on_date_input_change: move |_| {},
                on_submit_date_input: move |_| {},
                on_filter_change: move |_| {},
            }
        }
    }
}

#[test]
fn 完了modeはread_only表と件数と全情報を表示する() {
    let mut dom = VirtualDom::new(completed_root);
    dom.rebuild_in_place();
    let html = dioxus::ssr::render(&dom);

    for text in [
        "予定",
        "完了",
        "9月16日の完了",
        "3件",
        "実績",
        "Project",
        "タスク",
        "100:00:01",
        "+00:00:02",
        "+00:00:00",
        "-00:00:02",
        "Schronu",
        "設計を仕上げる",
    ] {
        assert!(html.contains(text), "missing {text}: {html}");
    }
    assert!(!html.contains(">全て<"), "{html}");
    assert!(!html.contains("session-start"), "{html}");
    assert!(!html.contains("task-defer"), "{html}");
    assert!(!html.contains("<th scope=\"col\">見積</th>"), "{html}");
    assert!(
        html.contains("<th class=\"completed-difference\" scope=\"col\">予実差</th>"),
        "{html}"
    );
    assert!(
        !html.contains("<th class=\"completed-difference\" scope=\"col\">差</th>"),
        "{html}"
    );
    assert!(!html.contains(">99:59:59</td>"), "{html}");
    assert!(
        html.contains("<th class=\"completed-subject\" scope=\"col\">タスク / Project</th>"),
        "{html}"
    );
    assert!(!html.contains("<th scope=\"col\">Project</th>"), "{html}");
    assert!(!html.contains("<th scope=\"col\">タスク</th>"), "{html}");
    assert!(
        html.contains(concat!(
            "<th class=\"completed-subject\" scope=\"row\" ",
            "aria-label=\"単発タスク: 設計を仕上げる; Project: Schronu\">",
            "<div class=\"completed-subject-scroll\" tabindex=0>",
            "<strong class=\"completed-task-name task-kind-non-repetitive\">",
            "<button class=\"task-id-copy\" type=\"button\" title=\"タスクIDをコピー\" aria-label=\"設計を仕上げる: タスクIDをコピー\">設計を仕上げる</button></strong>",
            "<span class=\"completed-project\">Schronu</span>",
            "</div></th>"
        )),
        "{html}"
    );
    assert!(html.contains("completed-task-table-scroll"), "{html}");
    assert!(html.contains("<time"), "{html}");
    let expected_local_time = Local
        .timestamp_millis_opt(1_789_551_723_000)
        .single()
        .expect("valid timestamp")
        .format("%H:%M")
        .to_string();
    assert!(html.contains(&expected_local_time), "{html}");
    let seconds_precision = Local
        .timestamp_millis_opt(1_789_551_723_000)
        .single()
        .expect("valid timestamp")
        .format("%H:%M:%S")
        .to_string();
    assert!(
        !html.contains(&format!(">{seconds_precision}</time>")),
        "{html}"
    );
}

#[test]
fn 予実差は正を赤_負を青_zeroをmuted色で表示する() {
    let mut dom = VirtualDom::new(completed_root);
    dom.rebuild_in_place();
    let html = dioxus::ssr::render(&dom);

    assert!(
        html.contains(concat!(
            "class=\"completed-number completed-difference is-overrun\"",
            " aria-label=\"実績と見積の差 +00:00:02\">+00:00:02</td>"
        )),
        "{html}"
    );
    assert!(
        html.contains(concat!(
            "class=\"completed-number completed-difference is-underrun\"",
            " aria-label=\"実績と見積の差 -00:00:02\">-00:00:02</td>"
        )),
        "{html}"
    );
    assert!(
        html.contains(concat!(
            "class=\"completed-number completed-difference is-zero\"",
            " aria-label=\"実績と見積の差 +00:00:00\">+00:00:00</td>"
        )),
        "{html}"
    );

    let css = include_str!("../../assets/main.css");
    assert!(css.contains("--blue-dark: #255d99;"));
    assert!(css.contains(".completed-difference.is-overrun {\n    color: var(--red);"));
    assert!(css.contains(".completed-difference.is-underrun {\n    color: var(--blue-dark);"));
    assert!(css.contains(".completed-difference.is-zero {\n    color: var(--muted);"));
}

#[test]
fn 完了task名は予定と同じtask種別classと意味labelを使う() {
    fn task_kind_root() -> Element {
        let report: CompletedTaskReport = serde_json::from_value(serde_json::json!({
            "rows": [
                {
                    "task_id": "00000000-0000-4000-8000-000000000011",
                    "task_name": "固定完了",
                    "project_name": "Schronu",
                    "completed_at_epoch_ms": 1_789_551_723_000_i64,
                    "actual_work_seconds": 60,
                    "estimated_work_seconds": 60,
                    "task_display_kind": "fixed"
                },
                {
                    "task_id": "00000000-0000-4000-8000-000000000012",
                    "task_name": "繰返完了",
                    "project_name": "Schronu",
                    "completed_at_epoch_ms": 1_789_551_724_000_i64,
                    "actual_work_seconds": 60,
                    "estimated_work_seconds": 60,
                    "task_display_kind": "repetitive"
                },
                {
                    "task_id": "00000000-0000-4000-8000-000000000013",
                    "task_name": "単発完了",
                    "project_name": "Schronu",
                    "completed_at_epoch_ms": 1_789_551_725_000_i64,
                    "actual_work_seconds": 60,
                    "estimated_work_seconds": 60,
                    "task_display_kind": "non_repetitive"
                }
            ],
            "total_actual_work_seconds": 180,
            "available_seconds": 28_800,
            "recorded_percentage": 1
        }))
        .unwrap();
        rsx! {
            CompletedListView {
                dates: Vec::new(),
                report: Some(report),
                selected_logical_date: Some("2026-09-16".to_owned()),
                date_input_text: String::new(),
                date_input_error: None,
                filter_text: String::new(),
                on_select_date: move |_| {},
                on_date_input_change: move |_| {},
                on_submit_date_input: move |_| {},
                on_filter_change: move |_| {},
            }
        }
    }

    let mut dom = VirtualDom::new(task_kind_root);
    dom.rebuild_in_place();
    let html = dioxus::ssr::render(&dom);

    for expected in [
        "aria-label=\"固定タスク: 固定完了; Project: Schronu\"",
        "class=\"completed-task-name task-kind-fixed\"><button class=\"task-id-copy\" type=\"button\" title=\"タスクIDをコピー\" aria-label=\"固定完了: タスクIDをコピー\">固定完了</button></strong>",
        "aria-label=\"繰返タスク: 繰返完了; Project: Schronu\"",
        "class=\"completed-task-name task-kind-repetitive\"><button class=\"task-id-copy\" type=\"button\" title=\"タスクIDをコピー\" aria-label=\"繰返完了: タスクIDをコピー\">繰返完了</button></strong>",
        "aria-label=\"単発タスク: 単発完了; Project: Schronu\"",
        "class=\"completed-task-name task-kind-non-repetitive\"><button class=\"task-id-copy\" type=\"button\" title=\"タスクIDをコピー\" aria-label=\"単発完了: タスクIDをコピー\">単発完了</button></strong>",
    ] {
        assert!(html.contains(expected), "missing {expected}: {html}");
    }
}

#[test]
fn 完了modeの表現不能な完了時刻は分精度placeholderへ退避する() {
    fn invalid_time_root() -> Element {
        rsx! {
            CompletedListView {
                dates: Vec::new(),
                report: Some(CompletedTaskReport {
                    rows: vec![CompletedTaskRow {
                        task_id: "00000000-0000-4000-8000-000000000001".to_owned(),
                        task_name: "範囲外".to_owned(),
                        project_name: "Schronu".to_owned(),
                        completed_at_epoch_ms: i64::MAX,
                        actual_work_seconds: 1,
                        estimated_work_seconds: 1,
                        task_display_kind: Default::default(),
                    }],
                    in_progress_actual_work_seconds: None,
                    total_actual_work_seconds: 1,
                    available_seconds: 1,
                    recorded_percentage: Some(100),
                }),
                selected_logical_date: Some("2026-09-16".to_owned()),
                date_input_text: String::new(),
                date_input_error: None,
                filter_text: String::new(),
                on_select_date: move |_| {},
                on_date_input_change: move |_| {},
                on_submit_date_input: move |_| {},
                on_filter_change: move |_| {},
            }
        }
    }

    let mut dom = VirtualDom::new(invalid_time_root);
    dom.rebuild_in_place();
    let html = dioxus::ssr::render(&dom);
    assert!(html.contains("aria-label=\"完了時刻 --:--\""), "{html}");
    assert!(html.contains(">--:--</time>"), "{html}");
    assert!(!html.contains("--:--:--"), "{html}");
}

#[test]
fn 完了modeは検索に依存しないsemanticな日次集計を表示する() {
    fn filtered_root() -> Element {
        rsx! {
            CompletedListView {
                dates: Vec::new(),
                report: Some(CompletedTaskReport {
                    rows: vec![CompletedTaskRow {
                        task_id: "00000000-0000-4000-8000-000000000001".to_owned(),
                        task_name: "検索対象外".to_owned(),
                        project_name: "Schronu".to_owned(),
                        completed_at_epoch_ms: 1_789_551_723_000,
                        actual_work_seconds: 360_001,
                        estimated_work_seconds: 360_001,
                        task_display_kind: Default::default(),
                    }],
                    in_progress_actual_work_seconds: Some(900),
                    total_actual_work_seconds: 360_901,
                    available_seconds: 288_000,
                    recorded_percentage: Some(125),
                }),
                selected_logical_date: Some("2026-09-16".to_owned()),
                date_input_text: String::new(),
                date_input_error: None,
                filter_text: "不一致".to_owned(),
                on_select_date: move |_| {},
                on_date_input_change: move |_| {},
                on_submit_date_input: move |_| {},
                on_filter_change: move |_| {},
            }
        }
    }

    let mut dom = VirtualDom::new(filtered_root);
    dom.rebuild_in_place();
    let html = dioxus::ssr::render(&dom);

    assert!(html.contains("completed-report-summary"), "{html}");
    assert!(html.contains("<dl"), "{html}");
    for text in [
        "完了日の集計",
        "進行中",
        "00:15:00",
        "実績合計",
        "100:15:01",
        "利用可能",
        "80:00:00",
        "記録率",
        "125%",
        "0件",
        "一致するタスクがありません。",
    ] {
        assert!(html.contains(text), "missing {text}: {html}");
    }
}

#[test]
fn 完了modeの予実比は完了task全体を合算して四捨五入し検索と進行中実績に依存しない() {
    fn ratio_root() -> Element {
        rsx! {
            CompletedListView {
                dates: Vec::new(),
                report: Some(CompletedTaskReport {
                    rows: vec![
                        CompletedTaskRow {
                            task_id: "00000000-0000-4000-8000-000000000001".to_owned(),
                            task_name: "短い実績".to_owned(),
                            project_name: "Schronu".to_owned(),
                            completed_at_epoch_ms: 1_789_551_723_000,
                            actual_work_seconds: 1,
                            estimated_work_seconds: 6,
                            task_display_kind: Default::default(),
                        },
                        CompletedTaskRow {
                            task_id: "00000000-0000-4000-8000-000000000002".to_owned(),
                            task_name: "長い実績".to_owned(),
                            project_name: "Schronu".to_owned(),
                            completed_at_epoch_ms: 1_789_551_724_000,
                            actual_work_seconds: 12,
                            estimated_work_seconds: 2,
                            task_display_kind: Default::default(),
                        },
                    ],
                    in_progress_actual_work_seconds: Some(900),
                    total_actual_work_seconds: 913,
                    available_seconds: 730,
                    recorded_percentage: Some(125),
                }),
                selected_logical_date: Some("2026-09-16".to_owned()),
                date_input_text: String::new(),
                date_input_error: None,
                filter_text: "不一致".to_owned(),
                on_select_date: move |_| {},
                on_date_input_change: move |_| {},
                on_submit_date_input: move |_| {},
                on_filter_change: move |_| {},
            }
        }
    }

    let mut dom = VirtualDom::new(ratio_root);
    dom.rebuild_in_place();
    let html = dioxus::ssr::render(&dom);

    assert!(html.contains("<dt>予実比</dt><dd>163%</dd>"), "{html}");
    assert!(html.contains("0件"), "{html}");
    let recorded_index = html.find("記録率").expect("記録率を表示する");
    let ratio_index = html.find("予実比").expect("予実比を表示する");
    assert!(recorded_index < ratio_index, "{html}");
}

#[test]
fn 完了modeの予実比は完了taskがあっても見積合計ゼロなら未定義として表示する() {
    fn zero_estimate_root() -> Element {
        rsx! {
            CompletedListView {
                dates: Vec::new(),
                report: Some(CompletedTaskReport {
                    rows: vec![CompletedTaskRow {
                        task_id: "00000000-0000-4000-8000-000000000001".to_owned(),
                        task_name: "見積なし".to_owned(),
                        project_name: "Schronu".to_owned(),
                        completed_at_epoch_ms: 1_789_551_723_000,
                        actual_work_seconds: 7,
                        estimated_work_seconds: 0,
                        task_display_kind: Default::default(),
                    }],
                    in_progress_actual_work_seconds: None,
                    total_actual_work_seconds: 7,
                    available_seconds: 7,
                    recorded_percentage: Some(100),
                }),
                selected_logical_date: Some("2026-09-16".to_owned()),
                date_input_text: String::new(),
                date_input_error: None,
                filter_text: String::new(),
                on_select_date: move |_| {},
                on_date_input_change: move |_| {},
                on_submit_date_input: move |_| {},
                on_filter_change: move |_| {},
            }
        }
    }

    let mut dom = VirtualDom::new(zero_estimate_root);
    dom.rebuild_in_place();
    let html = dioxus::ssr::render(&dom);

    assert!(html.contains("<dt>予実比</dt><dd>--</dd>"), "{html}");
}

#[test]
fn 完了modeの予実比はi64範囲を超えても上限なしで表示する() {
    fn large_ratio_root() -> Element {
        rsx! {
            CompletedListView {
                dates: Vec::new(),
                report: Some(CompletedTaskReport {
                    rows: vec![CompletedTaskRow {
                        task_id: "00000000-0000-4000-8000-000000000001".to_owned(),
                        task_name: "大きな実績".to_owned(),
                        project_name: "Schronu".to_owned(),
                        completed_at_epoch_ms: 1_789_551_723_000,
                        actual_work_seconds: i64::MAX,
                        estimated_work_seconds: 1,
                        task_display_kind: Default::default(),
                    }],
                    in_progress_actual_work_seconds: None,
                    total_actual_work_seconds: i64::MAX,
                    available_seconds: i64::MAX,
                    recorded_percentage: Some(100),
                }),
                selected_logical_date: Some("2026-09-16".to_owned()),
                date_input_text: String::new(),
                date_input_error: None,
                filter_text: String::new(),
                on_select_date: move |_| {},
                on_date_input_change: move |_| {},
                on_submit_date_input: move |_| {},
                on_filter_change: move |_| {},
            }
        }
    }

    let mut dom = VirtualDom::new(large_ratio_root);
    dom.rebuild_in_place();
    let html = dioxus::ssr::render(&dom);

    assert!(
        html.contains("<dt>予実比</dt><dd>922337203685477580700%</dd>"),
        "{html}"
    );
}

#[test]
fn 完了modeの検索はtask名だけを対象にする() {
    #[component]
    fn FilteredRoot(filter_text: String) -> Element {
        rsx! {
            CompletedListView {
                dates: Vec::new(),
                report: Some(CompletedTaskReport {
                    rows: vec![CompletedTaskRow {
                        task_id: "00000000-0000-4000-8000-000000000001".to_owned(),
                        task_name: "資料レビュー2 メガネ".to_owned(),
                        project_name: "SCHRONU".to_owned(),
                        completed_at_epoch_ms: 1_789_551_723_000,
                        actual_work_seconds: 1,
                        estimated_work_seconds: 2,
                        task_display_kind: Default::default(),
                    }],
                    in_progress_actual_work_seconds: None,
                    total_actual_work_seconds: 1,
                    available_seconds: 2,
                    recorded_percentage: Some(50),
                }),
                selected_logical_date: Some("2026-09-16".to_owned()),
                date_input_text: String::new(),
                date_input_error: None,
                filter_text,
                on_select_date: move |_| {},
                on_date_input_change: move |_| {},
                on_submit_date_input: move |_| {},
                on_filter_change: move |_| {},
            }
        }
    }

    let mut dom = VirtualDom::new_with_props(
        FilteredRoot,
        FilteredRootProps {
            filter_text: " schronu ".to_owned(),
        },
    );
    dom.rebuild_in_place();
    let html = dioxus::ssr::render(&dom);
    assert!(html.contains("一致するタスクがありません。"), "{html}");
    assert!(html.contains("9月16日の完了"), "{html}");
    assert!(html.contains("0件"), "{html}");
    assert!(!html.contains(">SCHRONU<"), "{html}");

    for query in ["れびゅー", "レビュー", "ﾚﾋﾞｭｰ", "れひゅー", "めか"] {
        let mut dom = VirtualDom::new_with_props(
            FilteredRoot,
            FilteredRootProps {
                filter_text: query.to_owned(),
            },
        );
        dom.rebuild_in_place();
        let html = dioxus::ssr::render(&dom);
        assert!(html.contains("1件"), "{query}: {html}");
        assert!(html.contains("資料レビュー2 メガネ"), "{query}: {html}");
    }
}

#[test]
fn 完了modeの空結果を明示する() {
    fn empty_root() -> Element {
        rsx! {
            CompletedListView {
                dates: Vec::new(),
                report: Some(CompletedTaskReport {
                    rows: Vec::new(),
                    in_progress_actual_work_seconds: None,
                    total_actual_work_seconds: 0,
                    available_seconds: 28_800,
                    recorded_percentage: Some(0),
                }),
                selected_logical_date: Some("2026-09-16".to_owned()),
                date_input_text: String::new(),
                date_input_error: None,
                filter_text: String::new(),
                on_select_date: move |_| {},
                on_date_input_change: move |_| {},
                on_submit_date_input: move |_| {},
                on_filter_change: move |_| {},
            }
        }
    }

    let mut dom = VirtualDom::new(empty_root);
    dom.rebuild_in_place();
    let html = dioxus::ssr::render(&dom);
    assert!(html.contains("0件"), "{html}");
    assert!(!html.contains("進行中"), "{html}");
    assert!(
        html.contains("この日に完了したタスクはありません。"),
        "{html}"
    );
    for text in [
        "実績合計",
        "00:00:00",
        "利用可能",
        "08:00:00",
        "記録率",
        "0%",
        "予実比",
    ] {
        assert!(html.contains(text), "missing {text}: {html}");
    }
    assert!(html.contains("<dt>予実比</dt><dd>--</dd>"), "{html}");
}

#[test]
fn 完了modeは利用可能時間ゼロの記録率を未定義として表示する() {
    fn unavailable_root() -> Element {
        rsx! {
            CompletedListView {
                dates: Vec::new(),
                report: Some(CompletedTaskReport {
                    rows: Vec::new(),
                    in_progress_actual_work_seconds: None,
                    total_actual_work_seconds: 0,
                    available_seconds: 0,
                    recorded_percentage: None,
                }),
                selected_logical_date: Some("2026-09-16".to_owned()),
                date_input_text: String::new(),
                date_input_error: None,
                filter_text: String::new(),
                on_select_date: move |_| {},
                on_date_input_change: move |_| {},
                on_submit_date_input: move |_| {},
                on_filter_change: move |_| {},
            }
        }
    }

    let mut dom = VirtualDom::new(unavailable_root);
    dom.rebuild_in_place();
    let html = dioxus::ssr::render(&dom);
    assert!(html.contains("記録率"), "{html}");
    assert!(html.contains(">--<"), "{html}");
}

#[test]
fn 完了report未取得時は集計を表示しない() {
    fn unloaded_root() -> Element {
        rsx! {
            CompletedListView {
                dates: Vec::new(),
                report: None,
                selected_logical_date: Some("2026-09-16".to_owned()),
                date_input_text: String::new(),
                date_input_error: None,
                filter_text: String::new(),
                on_select_date: move |_| {},
                on_date_input_change: move |_| {},
                on_submit_date_input: move |_| {},
                on_filter_change: move |_| {},
            }
        }
    }

    let mut dom = VirtualDom::new(unloaded_root);
    dom.rebuild_in_place();
    let html = dioxus::ssr::render(&dom);
    assert!(!html.contains("completed-report-summary"), "{html}");
    assert!(
        html.contains("この日に完了したタスクはありません。"),
        "{html}"
    );
}

#[test]
fn 完了reportの日次集計契約をdocumentationへ明記する() {
    let readme = include_str!("../../../README.md");
    let requirements = include_str!("../../../docs/design/schronu_web_ui_requirements.md");
    let specification = include_str!("../../../docs/design/schronu_web_ui_specification.md");

    for document in [readme, requirements, specification] {
        for text in ["進行中", "実績合計", "利用可能", "記録率", "予実比"] {
            assert!(document.contains(text), "missing {text}");
        }
        assert!(!document.contains("日次合計は表示しない"));
    }
    assert!(readme.contains("実績が0秒の場合は見積時間"));
}

#[test]
fn url_suffix_is_hidden_in_completed_task_and_project_names() {
    fn root() -> Element {
        rsx! {
            CompletedListView {
                dates: Vec::new(),
                report: Some(CompletedTaskReport {
                    rows: vec![CompletedTaskRow {
                        task_id: "completed-url".to_owned(),
                        task_name: "completed task http://example.com/task".to_owned(),
                        project_name: "project https://example.com/project".to_owned(),
                        completed_at_epoch_ms: 1_789_551_723_000,
                        actual_work_seconds: 60,
                        estimated_work_seconds: 60,
                        task_display_kind: Default::default(),
                    }],
                    in_progress_actual_work_seconds: None,
                    total_actual_work_seconds: 60,
                    available_seconds: 60,
                    recorded_percentage: Some(100),
                }),
                selected_logical_date: Some("2026-09-16".to_owned()),
                date_input_text: String::new(),
                date_input_error: None,
                filter_text: "example.com/task".to_owned(),
                on_select_date: move |_| {},
                on_date_input_change: move |_| {},
                on_submit_date_input: move |_| {},
                on_filter_change: move |_| {},
            }
        }
    }
    let mut dom = VirtualDom::new(root);
    dom.rebuild_in_place();
    let html = dioxus::ssr::render(&dom);
    assert!(!html.contains("http://example.com"), "{html}");
    assert!(!html.contains("https://example.com"), "{html}");
    assert!(html.contains("completed task; Project: project"), "{html}");
}

#[test]
fn completed_name_click_copies_the_exact_id() {
    #[component]
    fn CopyCompletedHarness(events: Rc<RefCell<Vec<String>>>) -> Element {
        let copy = use_callback(move |id: String| events.borrow_mut().push(id));
        use_context_provider(|| super::task_id_copy::CopyTaskId { _handler: copy });
        let report = CompletedTaskReport {
            rows: vec![CompletedTaskRow {
                task_id: "00000000-0000-4000-8000-000000000001".to_owned(),
                task_name: "completed contract https://example.com".to_owned(),
                project_name: "contract project".to_owned(),
                completed_at_epoch_ms: 1_789_551_723_000,
                actual_work_seconds: 60,
                estimated_work_seconds: 60,
                task_display_kind: Default::default(),
            }],
            in_progress_actual_work_seconds: None,
            total_actual_work_seconds: 60,
            available_seconds: 3600,
            recorded_percentage: Some(2),
        };
        rsx! {
            CompletedListView {
                dates: Vec::new(), report: Some(report),
                selected_logical_date: Some("2026-09-16".to_owned()),
                date_input_text: String::new(), date_input_error: None, filter_text: String::new(),
                on_select_date: move |_| {}, on_date_input_change: move |_| {},
                on_submit_date_input: move |_| {}, on_filter_change: move |_| {},
            }
        }
    }
    let events = Rc::new(RefCell::new(Vec::new()));
    let mut dom = VirtualDom::new_with_props(
        CopyCompletedHarness,
        CopyCompletedHarnessProps {
            events: events.clone(),
        },
    );
    let listeners = super::view_test_support::rebuild_with_click_listeners(&mut dom);
    let html = dioxus::ssr::render(&dom);
    assert_eq!(listeners.len(), 2);
    assert!(
        html.contains("completed contract: タスクIDをコピー"),
        "{html}"
    );
    assert!(!html.contains("https://example.com"), "{html}");
    dispatch_click(&dom, listeners[1]);
    assert_eq!(*events.borrow(), ["00000000-0000-4000-8000-000000000001"]);
}

#[test]
fn 完了時刻は設定したタイムゾーンで表示し一覧日は維持する() {
    let mut dom = VirtualDom::new(|| {
        let offset = use_callback(|_| Some(-600));
        completed_root_with_offset(Some(offset))
    });
    dom.rebuild_in_place();
    let html = dioxus::ssr::render(&dom);

    let completed = chrono::DateTime::from_timestamp_millis(1_789_551_723_000)
        .unwrap()
        .with_timezone(&chrono::FixedOffset::west_opt(10 * 3_600).unwrap());
    assert!(html.contains("9月16日の完了"), "{html}");
    assert!(
        html.contains(&format!("完了時刻 {}", completed.format("%m/%d %H:%M"))),
        "{html}"
    );
}

#[test]
fn completion_header_toggles_full_timestamps_and_preserves_filtered_totals() {
    fn root() -> Element {
        let mut ascending = use_signal(|| false);
        let midnight = 1_789_603_200_000_i64;
        let rows = [
            ("01", "match before midnight", -1_000),
            ("02", "match first tie", 1_000),
            ("03", "match second tie", 1_000),
            ("04", "match later second", 2_000),
            ("05", "excluded row", 3_000),
        ]
        .into_iter()
        .map(|(id, name, offset)| CompletedTaskRow {
            task_id: format!("00000000-0000-4000-8000-0000000000{id}"),
            task_name: name.into(),
            project_name: "project".into(),
            completed_at_epoch_ms: midnight + offset,
            actual_work_seconds: 60,
            estimated_work_seconds: 60,
            task_display_kind: Default::default(),
        })
        .collect();
        rsx! {
            CompletedListView {
                dates: Vec::new(),
                report: Some(CompletedTaskReport {
                    rows, in_progress_actual_work_seconds: None, total_actual_work_seconds: 300,
                    available_seconds: 600, recorded_percentage: Some(50),
                }),
                display_offset: Callback::new(|_| Some(0)),
                ascending: ascending(), on_toggle_order: move |_| ascending.toggle(),
                selected_logical_date: None, date_input_text: String::new(),
                date_input_error: None, filter_text: "match".to_owned(),
                on_select_date: move |_| {}, on_date_input_change: move |_| {},
                on_submit_date_input: move |_| {}, on_filter_change: move |_| {},
            }
        }
    }
    let mut dom = VirtualDom::new(root);
    let clicks = super::view_test_support::rebuild_with_click_listeners(&mut dom);
    let sort = clicks[0];
    for ascending in [false, true, false] {
        let html = dioxus::ssr::render(&dom);
        let (order, names) = if ascending {
            (
                "ascending",
                ["before midnight", "first tie", "second tie", "later second"],
            )
        } else {
            (
                "descending",
                ["later second", "first tie", "second tie", "before midnight"],
            )
        };
        assert!(html.contains(&format!("aria-sort=\"{order}\"")), "{html}");
        let positions = names.map(|name| html.find(name).unwrap());
        assert!(positions.windows(2).all(|pair| pair[0] < pair[1]));
        assert!(
            html.contains("4件") && html.contains("00:05:00") && !html.contains("excluded row")
        );
        dispatch_click(&dom, sort);
        dom.render_immediate_to_vec();
    }
}

#[test]
fn オフラインの予実比は検索前の全行を用い見積欠落やゼロでは未定義になる() {
    use crate::client::completed::{CompletionId, CompletionRow};
    fn root(estimates: [Option<i64>; 2]) -> Element {
        let rows = estimates
            .into_iter()
            .enumerate()
            .map(|(index, estimate)| CompletionRow {
                id: CompletionId::OfflineSplit(index.to_string()),
                task_name: format!("対象{index}"),
                project_name: None,
                task_display_kind: None,
                completed_at_epoch_ms: 0,
                actual_work_seconds: Some(60),
                estimated_work_seconds: estimate,
            })
            .collect::<Vec<_>>();
        rsx! { CompletedListView {
            dates: vec![], offline_rows: rows, filter_text: "対象0".to_owned(),
            date_input_text: String::new(), on_select_date: |_| {},
            on_date_input_change: |_| {}, on_submit_date_input: |_| {}, on_filter_change: |_| {},
        } }
    }
    for (estimates, expected) in [
        ([Some(30), Some(60)], "133%"),
        ([Some(30), None], "--"),
        ([Some(0), Some(0)], "--"),
    ] {
        let mut dom = VirtualDom::new_with_props(root, estimates);
        dom.rebuild_in_place();
        let html = dioxus::ssr::render(&dom);
        assert!(html.contains("1件"), "{html}");
        assert!(
            html.contains(&format!("<dt>予実比</dt><dd>{expected}</dd>")),
            "{html}"
        );
    }
}
