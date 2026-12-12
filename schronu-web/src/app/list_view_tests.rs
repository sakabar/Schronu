#![cfg(feature = "server")]

use std::{
    cell::RefCell,
    rc::Rc,
    sync::{Arc, Mutex},
};

use super::component_runtime::{
    component_action_from_date_button, component_action_from_date_input, ComponentAction,
};
use super::date_navigation::DateButtonViewModel;
use super::list_view::{
    DeferConfirmationKind, DeferConfirmationViewModel, ListRowViewModel, ListView,
};
use super::view_test_support::{
    dispatch_click, dispatch_platform_event, event_listener_for_control,
    rebuild_with_click_listeners, rebuild_with_event_listeners, rebuild_with_named_event_listeners,
    render_with_click_listeners, Control,
};
use crate::client::date_input::DateInputState;
use crate::client::view_projection::ScheduleDisplayViewModel;
use crate::{DeadlineDisplayKind, DeferMode, SessionTask, TaskDisplayKind};
use dioxus::html::SerializedFormData;
use dioxus::prelude::*;

#[derive(Clone)]
struct RootProps {
    dates: Vec<DateButtonViewModel>,
    rows: Vec<ListRowViewModel>,
    active_task_ids: Vec<String>,
    filter_text: String,
    events: Arc<Mutex<Vec<String>>>,
}

fn root(props: RootProps) -> Element {
    let date_events = Arc::clone(&props.events);
    let date_input_events = Arc::clone(&props.events);
    let date_submit_events = Arc::clone(&props.events);
    let task_events = Arc::clone(&props.events);
    let defer_events = Arc::clone(&props.events);
    rsx! {
        ListView {
            dates: props.dates,
            rows: props.rows,
            active_task_ids: props.active_task_ids,
            date_input_text: String::new(),
            date_input_error: None,
            filter_text: props.filter_text,
            mutations_locked: false,
            on_select_date: move |date: String| date_events.lock().unwrap().push(format!("date:{date}")),
            on_date_input_change: move |date: String| date_input_events
                .lock()
                .unwrap()
                .push(format!("date-input:{date}")),
            on_submit_date_input: move |_| date_submit_events
                .lock()
                .unwrap()
                .push("date-submit".to_owned()),
            on_start_session: move |(task, is_leaf): (SessionTask, bool)| task_events
                .lock()
                .unwrap()
                .push(format!("task:{}:{}:{is_leaf}", task.task_id, task.task_name)),
            on_defer_task: move |(task_id, _): (String, crate::DeferPlan)| defer_events
                .lock()
                .unwrap()
                .push(format!("defer:{task_id}")),
            on_filter_change: move |filter: String| props.events
                .lock()
                .unwrap()
                .push(format!("filter:{filter}")),
        }
    }
}

fn globally_blocked_root(props: RootProps) -> Element {
    let defer_events = Arc::clone(&props.events);
    rsx! {
        ListView {
            dates: props.dates,
            rows: props.rows,
            active_task_ids: props.active_task_ids,
            date_input_text: String::new(),
            date_input_error: None,
            filter_text: props.filter_text,
            mutation_globally_blocked: true,
            on_select_date: move |_| {},
            on_date_input_change: move |_| {},
            on_submit_date_input: move |_| {},
            on_start_session: move |_| {},
            on_defer_task: move |(task_id, _): (String, crate::DeferPlan)| defer_events
                .lock()
                .unwrap()
                .push(format!("defer:{task_id}")),
            on_filter_change: move |_| {},
        }
    }
}

#[test]
fn mutation_safety全体停止は先送りbuttonを無効化する() {
    let events = Arc::new(Mutex::new(Vec::new()));
    let mut dom = VirtualDom::new_with_props(
        globally_blocked_root,
        RootProps {
            dates: Vec::new(),
            rows: vec![row("task-id", false, true), row("parent", false, false)],
            active_task_ids: Vec::new(),
            filter_text: String::new(),
            events: Arc::clone(&events),
        },
    );
    let listeners = rebuild_with_click_listeners(&mut dom);
    let html = dioxus::ssr::render(&dom);
    assert!(!html.contains("class=\"session-start\" disabled"), "{html}");
    assert!(html.contains("先送り\" disabled=true"), "{html}");

    assert!(html.contains("task parent: 先送り\" disabled=true"));
    for id in listeners {
        dispatch_click(&dom, id);
    }
    assert!(events.lock().unwrap().is_empty());
}

#[test]
fn carry_lock中もsession追加と日付選択は可能で先送りは拒否する() {
    let events = Arc::new(Mutex::new(Vec::new()));
    let mut dom = VirtualDom::new_with_props(
        root,
        RootProps {
            dates: vec![DateButtonViewModel {
                logical_date: "2026-09-12".to_owned(),
                label: "土".to_owned(),
                selected: false,
            }],
            rows: vec![row("task-id", false, true), row("parent", false, false)],
            active_task_ids: Vec::new(),
            filter_text: String::new(),
            events: Arc::clone(&events),
        },
    );
    dom.rebuild_in_place();
    let unlocked = dioxus::ssr::render(&dom);
    assert!(!unlocked.contains("class=\"session-start\" disabled"));
    assert!(!unlocked.contains("先送り\" disabled=true"));

    fn locked_root(props: RootProps) -> Element {
        let date_events = Arc::clone(&props.events);
        let task_events = Arc::clone(&props.events);
        let defer_events = Arc::clone(&props.events);
        rsx! {
            ListView {
                dates: props.dates,
                rows: props.rows,
                active_task_ids: props.active_task_ids,
                date_input_text: String::new(),
                date_input_error: None,
                filter_text: props.filter_text,
                mutations_locked: true,
                on_select_date: move |date: String| date_events.lock().unwrap().push(format!("date:{date}")),
                on_date_input_change: move |_| {},
                on_submit_date_input: move |_| {},
                on_start_session: move |(task, is_leaf): (SessionTask, bool)| task_events
                    .lock()
                    .unwrap()
                    .push(format!("task:{}:{is_leaf}", task.task_id)),
                on_defer_task: move |_| defer_events.lock().unwrap().push("defer".to_owned()),
                on_filter_change: move |filter: String| props.events
                    .lock()
                    .unwrap()
                    .push(format!("filter:{filter}")),
            }
        }
    }

    let mut locked = VirtualDom::new_with_props(
        locked_root,
        RootProps {
            dates: vec![DateButtonViewModel {
                logical_date: "2026-09-12".to_owned(),
                label: "土".to_owned(),
                selected: false,
            }],
            rows: vec![row("task-id", false, true), row("parent", false, false)],
            active_task_ids: Vec::new(),
            filter_text: String::new(),
            events: Arc::clone(&events),
        },
    );
    locked.rebuild_in_place();
    let html = dioxus::ssr::render(&locked);
    assert!(html.contains("task task-id: セッションに追加\""), "{html}");
    assert!(!html.contains("セッションに追加\" disabled=true"), "{html}");
    assert!(html.contains("先送り\" disabled=true"), "{html}");
    click_control(&locked, Control::Attribute("title", "2026-09-12"));
    for label in [
        "task task-id: セッションに追加",
        "task task-id: 先送り",
        "task parent: 先送り",
    ] {
        click_control(&locked, Control::Attribute("aria-label", label));
    }
    assert_eq!(
        *events.lock().unwrap(),
        ["date:2026-09-12", "task:task-id:true"]
    );
}

fn build(props: RootProps) -> (VirtualDom, Vec<dioxus::dioxus_core::ElementId>) {
    let mut dom = VirtualDom::new_with_props(root, props);
    let listeners = rebuild_with_click_listeners(&mut dom);
    (dom, listeners)
}

fn click_control(dom: &VirtualDom, control: Control<'_>) {
    dispatch_click(dom, event_listener_for_control(dom, "click", control));
}

fn task(task_id: &str, task_name: &str) -> SessionTask {
    SessionTask {
        estimate_success_percentage: None,
        start_time_epoch_ms: None,
        pending_until_epoch_ms: None,
        task_id: task_id.to_owned(),
        task_name: task_name.to_owned(),
        estimated_work_seconds: 900,
        actual_work_seconds: 300,
    }
}

fn row(task_id: &str, misses_deadline: bool, is_leaf: bool) -> ListRowViewModel {
    named_row(
        task_id,
        &format!("task {task_id}"),
        misses_deadline,
        is_leaf,
    )
}

fn named_row(
    task_id: &str,
    task_name: &str,
    misses_deadline: bool,
    is_leaf: bool,
) -> ListRowViewModel {
    ListRowViewModel {
        row_key: format!("row:{task_id}"),
        task: task(task_id, task_name).into(),
        display_task_name: task_name.to_owned(),
        advanceable_days: 0,
        occurrence: crate::ScheduleOccurrence::Actual {
            task_id: task_id.to_owned(),
        },
        deadline_time: None,
        deadline_label: "____-01:00".to_owned(),
        schedule_display: ScheduleDisplayViewModel::Daily {
            start_hh_mm: "11:25".to_owned(),
            duration_minutes: Some(3),
        },
        gap_before: None,
        date_boundary_before: false,
        misses_deadline,
        task_display_kind: TaskDisplayKind::NonRepetitive,
        deadline_display_kind: if misses_deadline {
            DeadlineDisplayKind::Overrun
        } else {
            DeadlineDisplayKind::None
        },
        is_leaf,
        defer_plan: Some(crate::DeferPlan {
            mode: DeferMode::Normal,
            requested_pending_until_epoch_ms: 1_000,
            effective_pending_until_epoch_ms: None,
            repetition_interval_days: None,
        }),
        defer_confirmation: None,
    }
}

#[test]
fn 予定一覧の見出しは検索後の実taskと見込み予定を重複なく数える() {
    let first = named_row("actual-a", "対象A", false, true);
    let mut split = first.clone();
    split.row_key = "row:actual-a:second-segment".to_owned();
    let mut projected = named_row("unused", "対象B", false, true);
    projected.task.task_id = None;
    projected.occurrence = crate::ScheduleOccurrence::Projected {
        occurrence_key: "source:1000".to_owned(),
        source_task_id: "source".to_owned(),
    };
    let mut next_projected = projected.clone();
    next_projected.row_key = "row:next-projection".to_owned();
    next_projected.occurrence = crate::ScheduleOccurrence::Projected {
        occurrence_key: "source:2000".to_owned(),
        source_task_id: "source".to_owned(),
    };
    let (dom, _) = build(RootProps {
        dates: Vec::new(),
        rows: vec![
            first,
            split,
            projected,
            next_projected,
            named_row("other", "別件", false, true),
        ],
        active_task_ids: Vec::new(),
        filter_text: "対象".to_owned(),
        events: Arc::new(Mutex::new(Vec::new())),
    });
    let html = dioxus::ssr::render(&dom);
    assert!(html.contains("aria-label=\"タスク 3件\""), "{html}");
    assert!(
        html.contains("class=\"task-heading-count\"> (3)</span>"),
        "{html}"
    );
}

#[test]
fn 検索結果が空でも件数ゼロの列見出しを表示する() {
    let (dom, _) = build(RootProps {
        dates: Vec::new(),
        rows: vec![named_row("actual", "対象", false, true)],
        active_task_ids: Vec::new(),
        filter_text: "不一致".to_owned(),
        events: Arc::new(Mutex::new(Vec::new())),
    });
    let html = dioxus::ssr::render(&dom);
    assert!(html.contains("aria-label=\"タスク 0件\""), "{html}");
    assert!(
        html.contains("class=\"task-heading-count\"> (0)</span>"),
        "{html}"
    );
    assert!(html.contains("一致するタスクがありません。"), "{html}");
}

#[test]
fn 分割task表示名は一覧へ無加工で描画し操作には正規名を使う() {
    let events = Arc::new(Mutex::new(Vec::new()));
    let mut split_row = named_row("split", "タスク", false, true);
    split_row.display_task_name = "<10/15>タスク".to_owned();
    let (dom, listeners) = build(RootProps {
        dates: Vec::new(),
        rows: vec![split_row],
        active_task_ids: Vec::new(),
        filter_text: "タスク".to_owned(),
        events: Arc::clone(&events),
    });

    let html = dioxus::ssr::render(&dom);
    assert!(
        html.contains("aria-label=\"単発タスク: &#60;10/15&#62;タスク\""),
        "{html}"
    );
    assert!(html.contains("&#60;10/15&#62;タスク"), "{html}");

    for listener in listeners {
        dispatch_click(&dom, listener);
    }
    let events = events.lock().unwrap();
    assert!(
        events.iter().any(|event| event == "task:split:タスク:true"),
        "{events:?}"
    );
}

#[test]
fn projected行は繰返色で見込みと元taskを表示しsessionと先送り操作を描画しない() {
    let mut projected = named_row("unused", "筋トレ(9/8)", false, true);
    projected.task.task_id = None;
    projected.task_display_kind = TaskDisplayKind::Repetitive;
    projected.occurrence = crate::ScheduleOccurrence::Projected {
        occurrence_key: "parent:1788876000000".to_owned(),
        source_task_id: "00000000-0000-0000-0000-000000000010".to_owned(),
    };
    projected.defer_plan = None;
    let (dom, _) = build(RootProps {
        dates: Vec::new(),
        rows: vec![projected],
        active_task_ids: Vec::new(),
        filter_text: String::new(),
        events: Arc::new(Mutex::new(Vec::new())),
    });

    let html = dioxus::ssr::render(&dom);
    assert!(
        html.contains("class=\"projected-task-badge\">見込み</span>"),
        "{html}"
    );
    assert!(
        html.contains("class=\"task-name task-kind-repetitive is-leaf\""),
        "{html}"
    );
    assert!(
        html.contains("aria-label=\"繰返タスク: 筋トレ(9/8)\""),
        "{html}"
    );
    assert!(
        html.contains("元: 00000000-0000-0000-0000-000000000010"),
        "{html}"
    );
    assert!(!html.contains("class=\"session-start\""), "{html}");
    assert!(!html.contains("class=\"task-defer\""), "{html}");
}

#[test]
fn 日付別の空き時間行は4列を結合し検索中は表示しない() {
    let mut gap_row = row("gap", false, true);
    gap_row.gap_before = Some("15分間の空き時間".to_owned());
    let render = |filter_text: &str| {
        let (dom, _) = build(RootProps {
            dates: Vec::new(),
            rows: vec![gap_row.clone()],
            active_task_ids: Vec::new(),
            filter_text: filter_text.to_owned(),
            events: Arc::new(Mutex::new(Vec::new())),
        });
        dioxus::ssr::render(&dom)
    };

    let unfiltered = render("");
    assert!(
        unfiltered.contains("class=\"task-gap-row\""),
        "{unfiltered}"
    );
    assert!(unfiltered.contains("colspan=\"4\""), "{unfiltered}");
    assert!(unfiltered.contains("15分間の空き時間"), "{unfiltered}");

    let filtered = render("task");
    assert!(!filtered.contains("task-gap-row"), "{filtered}");
}

#[test]
fn 日付別のlogical_date境界は次task行のmodifierだけで表示し検索中は隠す() {
    let mut boundary_row = row("boundary", false, true);
    boundary_row.date_boundary_before = true;
    let render = |filter_text: &str| {
        let (dom, _) = build(RootProps {
            dates: Vec::new(),
            rows: vec![boundary_row.clone()],
            active_task_ids: Vec::new(),
            filter_text: filter_text.to_owned(),
            events: Arc::new(Mutex::new(Vec::new())),
        });
        dioxus::ssr::render(&dom)
    };

    let unfiltered = render("");
    assert!(
        unfiltered.contains("class=\"task-row has-logical-date-boundary\""),
        "{unfiltered}"
    );
    assert!(
        !unfiltered.contains("task-date-boundary-row"),
        "{unfiltered}"
    );
    assert!(!unfiltered.contains("colspan=\"4\""), "{unfiltered}");

    let filtered = render("task");
    assert!(filtered.contains("class=\"task-row\""), "{filtered}");
    assert!(
        !filtered.contains("has-logical-date-boundary"),
        "{filtered}"
    );
}

#[test]
fn all一覧は検索中も投影済みの空き時間とlogical_date境界を表示する() {
    use super::list_view::AllTasksViewStatus;

    #[component]
    fn AllFilteredSeparatorsHarness(rows: Vec<ListRowViewModel>) -> Element {
        rsx! {
            ListView {
                dates: Vec::new(),
                rows,
                active_task_ids: Vec::new(),
                date_input_text: String::new(),
                date_input_error: None,
                filter_text: "task".to_owned(),
                all_tasks_status: Some(AllTasksViewStatus::Loaded),
                on_select_date: move |_| {},
                on_date_input_change: move |_| {},
                on_submit_date_input: move |_| {},
                on_start_session: move |_| {},
                on_filter_change: move |_| {},
            }
        }
    }

    let mut gap_row = row("all-gap", false, true);
    gap_row.gap_before = Some("3日間の空き時間".to_owned());
    let mut boundary_row = row("all-boundary", false, true);
    boundary_row.date_boundary_before = true;

    let mut dom = VirtualDom::new_with_props(
        AllFilteredSeparatorsHarness,
        AllFilteredSeparatorsHarnessProps {
            rows: vec![gap_row, boundary_row],
        },
    );
    dom.rebuild_in_place();
    let html = dioxus::ssr::render(&dom);

    assert!(html.contains("class=\"task-gap-row\""), "{html}");
    assert!(html.contains("3日間の空き時間"), "{html}");
    assert!(
        html.contains("class=\"task-row has-logical-date-boundary\""),
        "{html}"
    );
}

#[test]
fn listはtask種類と締切種類を親子にかかわらずclassへ反映する() {
    let events = Arc::new(Mutex::new(Vec::new()));
    let mut fixed = named_row("fixed", "fixed leaf", false, true);
    fixed.task_display_kind = TaskDisplayKind::Fixed;
    fixed.deadline_display_kind = DeadlineDisplayKind::None;
    let mut repetitive = named_row("repetitive", "repetitive parent", false, false);
    repetitive.task_display_kind = TaskDisplayKind::Repetitive;
    repetitive.deadline_display_kind = DeadlineDisplayKind::Today;
    let mut non_repetitive = named_row("one-shot", "one-shot leaf", false, true);
    non_repetitive.task_display_kind = TaskDisplayKind::NonRepetitive;
    non_repetitive.deadline_display_kind = DeadlineDisplayKind::Future;
    let mut overrun_parent = named_row("overrun", "overrun parent", true, false);
    overrun_parent.deadline_display_kind = DeadlineDisplayKind::Overrun;
    let (dom, _) = build(RootProps {
        dates: Vec::new(),
        rows: vec![fixed, repetitive, non_repetitive, overrun_parent],
        active_task_ids: Vec::new(),
        filter_text: String::new(),
        events,
    });
    let html = dioxus::ssr::render(&dom);

    assert!(
        html.contains("class=\"task-name task-kind-fixed is-leaf\""),
        "{html}"
    );
    assert!(
        html.contains("class=\"task-name task-kind-repetitive\""),
        "{html}"
    );
    assert!(
        html.contains("class=\"task-name task-kind-non-repetitive is-leaf\""),
        "{html}"
    );
    assert!(
        html.contains("class=\"schedule-time deadline-kind-today\""),
        "{html}"
    );
    assert!(
        html.contains("class=\"schedule-time deadline-kind-future\""),
        "{html}"
    );
    assert_eq!(
        html.matches("schedule-time deadline-kind-overrun").count(),
        1,
        "{html}"
    );
    for accessible_label in [
        "aria-label=\"固定タスク: fixed leaf\"",
        "aria-label=\"繰返タスク: repetitive parent\"",
        "aria-label=\"単発タスク: one-shot leaf\"",
        "aria-label=\"単発タスク: overrun parent\"",
        "、締切なし\"",
        "、当日締切: ____-01:00\"",
        "、将来締切: ____-01:00\"",
        "、締切超過: ____-01:00\"",
    ] {
        assert!(html.contains(accessible_label), "{html}");
    }
}

#[test]
fn list配色は意味別tokenを使いleafは太字だけを担う() {
    let css = include_str!("../../assets/main.css");
    for token in [
        "--task-fixed: #af00af;",
        "--task-repetitive: #0069c2;",
        "--task-non-repetitive: #a44a00;",
        "--deadline-today: #754300;",
        "--deadline-future: #10553a;",
    ] {
        assert!(css.contains(token), "missing token: {token}");
    }
    for palette in [
        "--schedule-deadline-surface: #ffe1e3;",
        "--schedule-deadline-surface: #ffeaba;",
        "--schedule-deadline-surface: #d8f3e5;",
        "color: var(--schedule-deadline-ink);",
    ] {
        assert!(css.contains(palette), "missing palette rule: {palette}");
    }
    assert!(css.contains(".task-kind-fixed {\n    color: var(--task-fixed);"));
    assert!(css.contains(".task-kind-repetitive {\n    color: var(--task-repetitive);"));
    assert!(css.contains(".task-kind-non-repetitive {\n    color: var(--task-non-repetitive);"));
    let leaf_rule = css
        .split_once(".task-name.is-leaf {")
        .expect("leaf rule")
        .1
        .split_once('}')
        .unwrap()
        .0;
    assert!(leaf_rule.contains("font-weight: 750;"));
    assert!(!leaf_rule.contains("color:"), "{leaf_rule}");
}

#[test]
fn 締切なしにも白い縁取りを付けて日付別の予定分数の位置を揃える() {
    let css = include_str!("../../assets/main.css");
    assert!(css.contains(concat!(
        ".schedule-date-time {\n",
        "    padding: 0.15em 0.2em;\n",
        "    border-radius: 0.2rem;\n",
        "    background: var(--schedule-deadline-surface, var(--surface));",
    )));
    assert!(css.contains(concat!(
        ".schedule-daily {\n",
        "    display: inline-grid;\n",
        "    grid-template-columns: calc(5ch + 0.4em) auto;",
    )));
}

fn confirmation_row(task_id: &str, kind: DeferConfirmationKind) -> ListRowViewModel {
    let mut row = named_row(task_id, &format!("task {task_id}"), false, true);
    row.defer_confirmation = Some(DeferConfirmationViewModel {
        kind,
        detail_label: "9/12 05:59".to_owned(),
    });
    row.defer_plan.as_mut().unwrap().mode = match kind {
        DeferConfirmationKind::DeadlineLimited => DeferMode::DeadlineLimited,
        DeferConfirmationKind::RoutinePeriod => DeferMode::RoutinePeriod,
    };
    row
}

#[test]
fn task_name_matchesはtrim_unicode_lowercase部分一致と空検索を共有する() {
    use crate::client::view_projection::task_name_matches;

    assert!(task_name_matches("  PLAn  ", "週次 Planning"));
    assert!(task_name_matches("ω", "Ωタスク"));
    assert!(task_name_matches("   ", "任意"));
    assert!(!task_name_matches("設計", "実装"));
}

#[test]
fn all一覧は先頭buttonとinline状態を表示する() {
    use super::list_view::AllTasksViewStatus;

    let mut dom = VirtualDom::new(|| {
        rsx! {
            ListView {
                dates: eight_dates(),
                rows: Vec::new(),
                active_task_ids: Vec::new(),
                date_input_text: String::new(),
                date_input_error: None,
                filter_text: "hidden".to_owned(),
                all_tasks_status: Some(AllTasksViewStatus::Loading),
                on_select_date: move |_| {},
                on_date_input_change: move |_| {},
                on_submit_date_input: move |_| {},
                on_start_session: move |_| {},
                on_filter_change: move |_| {},
            }
        }
    });
    dom.rebuild_in_place();
    let html = dioxus::ssr::render(&dom);
    let all_position = html.find("全て").unwrap();
    let today_position = html.find("土 今日").unwrap();
    assert!(all_position < today_position, "{html}");
    assert_eq!(html.matches("aria-pressed=true").count(), 1, "{html}");
    assert!(html.contains("全てのタスクを取得中です。"), "{html}");
    assert!(html.contains("class=\"date-jump-form\""), "{html}");
    assert!(!html.contains("class=\"task-name-filter\""), "{html}");
    assert!(!html.contains("class=\"task-table-scroll\""), "{html}");
    assert!(!html.contains("class=\"task-heading-count\""), "{html}");
}

#[test]
fn all取得失敗は再試行でき無効化時は自動再取得待ちを表示する() {
    use super::list_view::AllTasksViewStatus;

    #[derive(Clone)]
    struct StatusHarnessProps {
        status: AllTasksViewStatus,
        events: Arc<Mutex<Vec<String>>>,
    }
    fn status_harness(props: StatusHarnessProps) -> Element {
        let retry_events = Arc::clone(&props.events);
        rsx! {
            ListView {
                dates: Vec::new(),
                rows: Vec::new(),
                active_task_ids: Vec::new(),
                date_input_text: String::new(),
                date_input_error: None,
                filter_text: String::new(),
                all_tasks_status: Some(props.status),
                on_select_date: move |_| {},
                on_select_all_tasks: move |_| props.events.lock().unwrap().push("refresh".to_owned()),
                on_retry_all_tasks: move |_| retry_events.lock().unwrap().push("retry".to_owned()),
                on_date_input_change: move |_| {},
                on_submit_date_input: move |_| {},
                on_start_session: move |_| {},
                on_filter_change: move |_| {},
            }
        }
    }

    let failed_events = Arc::new(Mutex::new(Vec::new()));
    let mut failed = VirtualDom::new_with_props(
        status_harness,
        StatusHarnessProps {
            status: AllTasksViewStatus::Failed("再取得してください。".to_owned()),
            events: Arc::clone(&failed_events),
        },
    );
    let failed_ids = rebuild_with_click_listeners(&mut failed);
    let failed_html = dioxus::ssr::render(&failed);
    assert!(
        failed_html.contains("再取得してください。"),
        "{failed_html}"
    );
    assert!(
        !failed_html.contains("class=\"task-heading-count\""),
        "{failed_html}"
    );
    click_control(&failed, Control::ButtonText("再試行"));
    assert_eq!(*failed_events.lock().unwrap(), ["retry"]);

    let invalidated_events = Arc::new(Mutex::new(Vec::new()));
    let mut invalidated = VirtualDom::new_with_props(
        status_harness,
        StatusHarnessProps {
            status: AllTasksViewStatus::Invalidated,
            events: Arc::clone(&invalidated_events),
        },
    );
    let invalidated_ids = rebuild_with_click_listeners(&mut invalidated);
    let invalidated_html = dioxus::ssr::render(&invalidated);
    assert!(
        invalidated_html.contains("タスクが更新されました。自動再取得を待っています。"),
        "{invalidated_html}"
    );
    assert!(
        !invalidated_html.contains("class=\"task-heading-count\""),
        "{invalidated_html}"
    );
    assert!(!invalidated_html.contains(">更新<"), "{invalidated_html}");
    assert_eq!(invalidated_ids.len(), failed_ids.len() - 1);
    assert!(invalidated_events.lock().unwrap().is_empty());
}

#[test]
fn all一覧は501行を一度に描画し親は空操作cellとなる() {
    use super::list_view::AllTasksViewStatus;

    let rows = (0..501)
        .map(|index| {
            named_row(
                &format!("task-{index}"),
                &format!("task {index}"),
                false,
                index != 499,
            )
        })
        .map(|mut row| {
            row.defer_plan = None;
            row
        })
        .collect();
    #[component]
    fn AllRowsHarness(rows: Vec<ListRowViewModel>) -> Element {
        rsx! {
        ListView {
                dates: Vec::new(),
                rows,
                active_task_ids: vec!["task-0".to_owned()],
                date_input_text: String::new(),
                date_input_error: None,
                filter_text: String::new(),
                all_tasks_status: Some(AllTasksViewStatus::Loaded),
                matching_task_count: Some(501),
                on_select_date: move |_| {},
                on_date_input_change: move |_| {},
                on_submit_date_input: move |_| {},
                on_start_session: move |_| {},
                on_filter_change: move |_| {},
            }
        }
    }
    let mut dom = VirtualDom::new_with_props(AllRowsHarness, AllRowsHarnessProps { rows });
    dom.rebuild_in_place();
    let html = dioxus::ssr::render(&dom);
    assert_eq!(html.matches("class=\"task-row\"").count(), 501);
    assert!(html.contains("aria-label=\"タスク 501件\""), "{html}");
    assert!(!html.contains("さらに表示"));
    assert!(
        html.contains("class=\"task-table all-task-table\""),
        "{html}"
    );
    assert!(!html.contains("先送り"), "{html}");
    assert!(html.contains("セッション追加済み"), "{html}");
    assert!(html.contains("<td class=\"session-cell\"></td>"), "{html}");
}

#[test]
fn 日付別一覧は500行を超えても段階描画しない() {
    #[component]
    fn DailyRowsHarness(rows: Vec<ListRowViewModel>) -> Element {
        rsx! {
            ListView {
                dates: Vec::new(),
                rows,
                active_task_ids: Vec::new(),
                date_input_text: String::new(),
                date_input_error: None,
                filter_text: String::new(),
                on_select_date: move |_| {},
                on_date_input_change: move |_| {},
                on_submit_date_input: move |_| {},
                on_start_session: move |_| {},
                on_filter_change: move |_| {},
            }
        }
    }

    let rows = (0..501)
        .map(|index| row(&format!("daily-{index}"), false, true))
        .collect();
    let mut dom = VirtualDom::new_with_props(DailyRowsHarness, DailyRowsHarnessProps { rows });
    dom.rebuild_in_place();
    let html = dioxus::ssr::render(&dom);
    assert_eq!(html.matches("class=\"task-row\"").count(), 501, "{html}");
    assert!(!html.contains("さらに表示"), "{html}");
}

#[test]
fn all一覧は狭いviewportで予定列を圧縮する() {
    let css = include_str!("../../assets/main.css");
    let universal = css.split_once("@media (max-width: 46rem)").unwrap().0;
    assert!(universal.contains(
        ".task-table.all-task-table thead tr,\n.task-table.all-task-table .task-row {\n    grid-template-columns: 44px 8.25rem 60px minmax(0, 1fr);"
    ));
    assert!(universal.contains("grid-template-columns: 44px 7.125rem 60px minmax(0, 1fr);"));
    for breakpoint in ["320px", "360px", "46rem", "1024px"] {
        assert!(!css.contains(&format!(
            "@media (max-width: {breakpoint}) {{\n    .all-task-table"
        )));
    }
}

fn eight_dates() -> Vec<DateButtonViewModel> {
    ["土 今日", "日 明日", "月", "火", "水", "木", "金", "土"]
        .into_iter()
        .enumerate()
        .map(|(index, label)| DateButtonViewModel {
            logical_date: format!("2026-09-{:02}", 5 + index),
            label: label.to_owned(),
            selected: index == 0,
        })
        .collect()
}

#[test]
fn list_renders_eight_dates_selected_row_fields_and_visual_states() {
    let events = Arc::new(Mutex::new(Vec::new()));
    let (dom, _) = build(RootProps {
        dates: eight_dates(),
        rows: vec![row("leaf", true, true), row("late", false, false)],
        active_task_ids: Vec::new(),
        filter_text: String::new(),
        events: Arc::clone(&events),
    });
    let html = dioxus::ssr::render(&dom);

    assert_eq!(
        html.matches("<button class=\"date-pill").count(),
        9,
        "{html}"
    );
    assert!(html.contains("土 今日"));
    assert!(html.contains("日 明日"));
    assert!(html.contains("date-pill is-selected"));
    assert!(html.contains("____-01:00"));
    assert!(
        html.contains("aria-label=\"予定開始11:25、予定時間3分、締切超過: ____-01:00\""),
        "{html}"
    );
    assert!(
        html.contains("11:25</span><span class=\"schedule-duration\">(3)</span>"),
        "{html}"
    );
    assert!(html.contains("task-name task-kind-non-repetitive is-leaf"));
    assert_eq!(
        html.matches("schedule-time deadline-kind-overrun").count(),
        1
    );
    assert_eq!(html.matches("<button class=\"session-start\"").count(), 1);
    assert!(
        html.contains("aria-label=\"task leaf: セッションに追加\""),
        "{html}"
    );
    assert!(
        html.contains("class=\"session-start-compact-label\" aria-hidden=\"true\">＋</span>"),
        "{html}"
    );
    assert!(html.contains(">セッション</span>"), "{html}");
    assert!(html.contains("aria-label=\"task leaf: 先送り\""), "{html}");
    assert!(html.contains("先送り</span>"), "{html}");
    assert!(
        html.contains("class=\"task-defer-compact-label\" aria-hidden=\"true\">→</span>"),
        "{html}"
    );
    assert!(
        !html.contains("aria-label=\"task late: セッションに追加\""),
        "{html}"
    );
    assert!(!html.contains("<a"));
    assert!(events.lock().unwrap().is_empty());
}

#[test]
fn 予定表示は分数の各桁と全件日付を省略せずariaへ保持する() {
    let mut rows = [3_u64, 22, 125, 1_000]
        .into_iter()
        .enumerate()
        .map(|(index, duration_minutes)| {
            let mut row = row(&format!("duration-{index}"), false, true);
            row.schedule_display = ScheduleDisplayViewModel::Daily {
                start_hh_mm: "23:07".to_owned(),
                duration_minutes: Some(duration_minutes),
            };
            row
        })
        .collect::<Vec<_>>();
    let mut all_tasks_row = row("all-date", false, true);
    all_tasks_row.schedule_display = ScheduleDisplayViewModel::AllTasksDate {
        label: "2026/09/06(日)".to_owned(),
    };
    all_tasks_row.deadline_display_kind = DeadlineDisplayKind::Future;
    rows.push(all_tasks_row);
    let events = Arc::new(Mutex::new(Vec::new()));
    let (dom, _) = build(RootProps {
        dates: Vec::new(),
        rows,
        active_task_ids: Vec::new(),
        filter_text: String::new(),
        events,
    });
    let html = dioxus::ssr::render(&dom);

    for minutes in [3_u64, 22, 125, 1_000] {
        assert!(
            html.contains(&format!(
                "aria-label=\"予定開始23:07、予定時間{minutes}分、締切なし\""
            )),
            "{html}"
        );
        assert!(
            html.contains(&format!(
                "23:07</span><span class=\"schedule-duration\">({minutes})</span>"
            )),
            "{html}"
        );
    }
    assert!(
        html.contains("aria-label=\"予定日2026/09/06(日)、将来締切: ____-01:00\""),
        "{html}"
    );
    assert!(html.contains(">2026/09/06(日)</span>"), "{html}");
}

#[test]
fn 日付別一覧は見積もり0秒の予定分数だけ括弧ごと赤くする() {
    let rows = [
        ("zero", "10:00", 0, 0),
        ("positive", "11:00", 1, 0),
        ("scheduled", "12:00", 0, 1),
    ]
    .into_iter()
    .map(|(id, start, estimate, minutes)| {
        let mut row = row(id, false, true);
        row.task.estimated_work_seconds = estimate;
        row.schedule_display = ScheduleDisplayViewModel::Daily {
            start_hh_mm: start.to_owned(),
            duration_minutes: Some(minutes),
        };
        row
    })
    .collect();
    let (dom, _) = build(RootProps {
        dates: Vec::new(),
        rows,
        active_task_ids: Vec::new(),
        filter_text: String::new(),
        events: Arc::new(Mutex::new(Vec::new())),
    });
    let html = dioxus::ssr::render(&dom);

    assert!(
        html.contains("10:00</span><span class=\"schedule-duration is-zero-estimate\">(0)</span>"),
        "{html}"
    );
    assert!(
        html.contains("11:00</span><span class=\"schedule-duration\">(0)</span>"),
        "{html}"
    );
    assert!(
        html.contains("12:00</span><span class=\"schedule-duration\">(1)</span>"),
        "{html}"
    );
    assert!(include_str!("../../assets/main.css")
        .contains(".schedule-duration.is-zero-estimate {\n    color: var(--red);"));
}

#[test]
fn list_rowはresponsive表示用の意味別cellとlabelを持つ() {
    let events = Arc::new(Mutex::new(Vec::new()));
    let (dom, _) = build(RootProps {
        dates: Vec::new(),
        rows: vec![row("labeled", false, true)],
        active_task_ids: Vec::new(),
        filter_text: String::new(),
        events,
    });
    let html = dioxus::ssr::render(&dom);

    assert!(!html.contains("data-label=\"締切\""), "{html}");
    assert!(
        html.contains("class=\"schedule-time\" data-label=\"予定\""),
        "{html}"
    );
    assert!(!html.contains("class=\"deadline-heading\""), "{html}");
    assert!(html.contains("class=\"schedule-heading\""), "{html}");
    assert!(html.contains("class=\"task-heading\""), "{html}");
    assert!(html.contains("class=\"session-heading\""), "{html}");
    assert!(html.contains("class=\"task-name-scroll\""), "{html}");
    assert!(html.contains("tabindex=0"), "{html}");
    assert!(html.contains("class=\"session-cell\""), "{html}");

    let session_heading_position = html.find("class=\"session-heading\"").unwrap();
    let schedule_heading_position = html.find("class=\"schedule-heading\"").unwrap();
    let deviation_heading_position = html.find("class=\"deviation-heading\"").unwrap();
    let task_heading_position = html.find("class=\"task-heading\"").unwrap();
    assert!(
        session_heading_position < schedule_heading_position
            && schedule_heading_position < deviation_heading_position
            && deviation_heading_position < task_heading_position,
        "{html}"
    );

    let action_position = html.find("class=\"session-cell\"").unwrap();
    let schedule_position = html.find("class=\"schedule-time\"").unwrap();
    let deviation_position = html.find("class=\"task-deviation\"").unwrap();
    let task_position = html.find("class=\"task-name ").unwrap();
    assert!(
        action_position < schedule_position
            && schedule_position < deviation_position
            && deviation_position < task_position,
        "{html}"
    );
}

#[test]
fn listは全幅で可視header付きの高密度な一行tableになる() {
    let css = include_str!("../../assets/main.css");
    let (universal_list_layout, responsive_layout) = css
        .split_once("@media (max-width: 46rem)")
        .expect("navigation breakpoint must exist");
    let mobile_only_layout = responsive_layout
        .split_once("@media (max-width: 34rem)")
        .expect("narrow viewport rule must exist")
        .0;

    for required in [
        ".task-table-scroll {\n    overflow-x: visible;",
        ".task-table {\n    display: block;\n    min-width: 0;",
        ".task-table thead {\n    display: block;",
        ".task-table thead tr,\n.task-row {\n    display: grid;",
        "grid-template-columns: 88px 6rem 60px minmax(0, 1fr);",
        "grid-template-areas: \"action schedule deviation task\";",
        ".task-row {\n    min-height: 32px;",
        ".task-row:not(:last-child) {\n    border-bottom: 1px solid var(--line);",
        ".task-row:has(+ .task-row.has-logical-date-boundary) {\n    border-bottom: 0;",
        ".task-row.has-logical-date-boundary {\n    border-top: 2px solid var(--muted);",
        ".task-gap-row {\n    display: block;\n    min-height: 32px;",
        ".task-table .task-gap-row td {\n    display: flex;\n    min-height: 32px;\n    align-items: center;\n    justify-content: center;",
        ".task-table td {\n    display: flex;\n    min-width: 0;\n    align-items: center;\n    padding: 0.125rem 0.35rem;",
        ".task-table .session-cell {\n    padding: 0;",
        ".schedule-time {\n    font-size: 0.68rem;",
        ".schedule-duration {\n    display: inline-block;\n    min-width: 5ch;\n    margin-left: 1ch;\n    text-align: right;",
        ".task-name {\n    overflow: hidden;\n    font-size: 0.75rem;",
        ".task-name-scroll {\n    min-width: 0;\n    overflow-x: auto;\n    overflow-y: hidden;\n    overscroll-behavior-inline: contain;\n    white-space: nowrap;",
        "touch-action: pan-x pan-y pinch-zoom;",
        ".session-cell .session-start,\n.session-cell .task-defer {\n    width: 44px;\n    min-height: 32px;",
        ".session-start-compact-label {\n    display: inline;",
        ".task-defer-compact-label {\n    display: inline;",
        ".session-start-full-label,\n.task-defer-full-label {\n    display: none;",
    ] {
        assert!(
            universal_list_layout.contains(required),
            "missing universal rule: {required}"
        );
    }

    for removed_card_style in [
        "gap: 0.75rem;",
        "border-radius: 1rem;",
        "box-shadow: var(--shadow);",
    ] {
        let row_rule = universal_list_layout
            .split_once(".task-row {")
            .expect("universal task row rule must exist")
            .1
            .split_once('}')
            .unwrap()
            .0;
        assert!(!row_rule.contains(removed_card_style), "{row_rule}");
    }

    for selector in [
        ".task-list-view",
        ".list-controls",
        ".date-pills",
        ".date-pill",
        ".task-name-filter-input",
        ".date-jump-input",
        ".task-table",
        ".task-row",
        ".task-name-scroll",
        ".session-start-compact-label",
        ".task-defer-compact-label",
        ".session-start-full-label",
        ".task-defer-full-label",
    ] {
        assert!(
            !mobile_only_layout.contains(selector),
            "list layout must not depend on viewport width: {selector}"
        );
    }
}

#[test]
fn 一覧操作領域は通常36pxで検索clearを内包する() {
    let css = include_str!("../../assets/main.css");
    let (universal_layout, responsive_layout) = css
        .split_once("@media (max-width: 46rem)")
        .expect("navigation breakpoint must exist");
    let narrow_layout = responsive_layout
        .split_once("@media (max-width: 34rem)")
        .expect("narrow viewport rule must exist")
        .1;

    for required in [
        ".task-list-view {\n    display: grid;\n    gap: 0.5rem;",
        ".date-pills {\n    display: flex;\n    gap: 0.5rem;\n    overflow-x: auto;\n    padding: 0.125rem 0.1rem 0.25rem;",
        ".date-pill {\n    flex: 0 0 auto;\n    height: 36px;\n    border-radius: 999px;\n    padding: 0.35rem 0.9rem;",
        ".task-name-filter-input {\n    width: 100%;\n    min-width: 0;\n    height: 36px;\n    min-height: 36px;\n    padding: 0.4rem 0.7rem;",
        ".task-name-filter-clear {\n    position: absolute;\n    inset-block-start: 0;\n    inset-inline-end: 0;\n    width: 36px;\n    height: 36px;\n    min-width: 36px;\n    min-height: 36px;\n    padding: 0.25rem;",
    ] {
        assert!(universal_layout.contains(required), "missing: {required}");
    }

    assert!(
        !narrow_layout.contains(".date-pill {"),
        "date pill sizing must be owned by the universal layout"
    );
}

#[test]
fn 日付移動ボタンは入力欄の内側で中央に配置する() {
    let css = include_str!("../../assets/main.css");
    let button = css
        .split_once(".date-jump-submit {\n    display: flex;")
        .unwrap()
        .1
        .split_once('}')
        .unwrap()
        .0;
    for required in [
        "align-items: center;",
        "justify-content: center;",
        "width: var(--date-control-size);",
        "padding: 0;",
        "border: 0;",
        "border-left: 1px solid var(--line);",
    ] {
        assert!(button.contains(required), "missing: {required}");
    }
}

#[test]
fn 幅34rem以下はbufferと曜日間隔を圧縮する() {
    let css = include_str!("../../assets/main.css");
    let narrow_layout = css
        .split_once("@media (max-width: 34rem)")
        .expect("narrow viewport rule must exist")
        .1;

    for required in [
        ".buffer-panel {\n        margin-block: 0.75rem 1rem;\n        padding: 1.25rem 1rem;",
        ".buffer-value {\n        font-size: 3rem;",
        ".date-pills {\n        gap: 0.35rem;",
    ] {
        assert!(narrow_layout.contains(required), "missing: {required}");
    }
}

#[test]
fn active_uuid_disables_every_matching_row_but_not_other_tasks() {
    let events = Arc::new(Mutex::new(Vec::new()));
    let (dom, _) = build(RootProps {
        dates: Vec::new(),
        rows: vec![
            row("same", false, true),
            row("same", false, true),
            row("other", false, true),
        ],
        active_task_ids: vec!["same".to_owned()],
        filter_text: String::new(),
        events,
    });
    let html = dioxus::ssr::render(&dom);

    assert_eq!(
        html.matches("セッション追加済み\" disabled=true").count(),
        2,
        "{html}"
    );
    assert_eq!(html.matches(">✓</span>").count(), 2, "{html}");
    assert_eq!(html.matches(">＋</span>").count(), 1, "{html}");
    assert_eq!(html.matches("セッション追加済み").count(), 2, "{html}");
    assert_eq!(
        html.matches(": 先送り\" disabled=true").count(),
        2,
        "{html}"
    );
}

#[test]
fn misses_deadlineがfalseなら超過classを付けない() {
    let events = Arc::new(Mutex::new(Vec::new()));
    let (dom, _) = build(RootProps {
        dates: Vec::new(),
        rows: vec![row("equal", false, false)],
        active_task_ids: Vec::new(),
        filter_text: String::new(),
        events,
    });
    assert!(!dioxus::ssr::render(&dom).contains("deadline-kind-overrun"));
}

#[test]
fn date_and_leaf_task_clicks_dispatch_exact_payload_once() {
    let events = Arc::new(Mutex::new(Vec::new()));
    let (date_dom, _) = build(RootProps {
        dates: vec![DateButtonViewModel {
            logical_date: "2026-09-12".to_owned(),
            label: "土".to_owned(),
            selected: false,
        }],
        rows: Vec::new(),
        active_task_ids: Vec::new(),
        filter_text: String::new(),
        events: Arc::clone(&events),
    });
    click_control(&date_dom, Control::Attribute("title", "2026-09-12"));
    assert_eq!(*events.lock().unwrap(), ["date:2026-09-12"]);

    events.lock().unwrap().clear();
    let (task_dom, _) = build(RootProps {
        dates: Vec::new(),
        rows: vec![row("task-id", false, true)],
        active_task_ids: Vec::new(),
        filter_text: String::new(),
        events: Arc::clone(&events),
    });
    click_control(
        &task_dom,
        Control::Attribute("aria-label", "task task-id: セッションに追加"),
    );
    assert_eq!(*events.lock().unwrap(), ["task:task-id:task task-id:true"]);

    events.lock().unwrap().clear();
    click_control(
        &task_dom,
        Control::Attribute("aria-label", "task task-id: 先送り"),
    );
    assert_eq!(*events.lock().unwrap(), ["defer:task-id"]);
}

#[test]
fn 期限余裕不足の先送りは確認後だけdispatchしキャンセルできる() {
    let events = Arc::new(Mutex::new(Vec::new()));
    let (mut cancel_dom, _) = build(RootProps {
        dates: Vec::new(),
        rows: vec![confirmation_row(
            "due-today",
            DeferConfirmationKind::DeadlineLimited,
        )],
        active_task_ids: Vec::new(),
        filter_text: String::new(),
        events: Arc::clone(&events),
    });
    click_control(
        &cancel_dom,
        Control::Attribute("aria-label", "task due-today: 先送り"),
    );
    cancel_dom.render_immediate_to_vec();
    let html = dioxus::ssr::render(&cancel_dom);
    assert!(events.lock().unwrap().is_empty());
    assert!(html.contains("締切までの余裕がありません"), "{html}");
    assert!(html.contains("9/12 05:59"), "{html}");
    assert!(html.contains("tabindex=\"-1\""), "{html}");
    assert!(html.contains("aria-live=\"assertive\""), "{html}");
    assert!(html.contains("キャンセル"), "{html}");
    assert!(html.contains("先送りする"), "{html}");
    click_control(&cancel_dom, Control::ButtonText("キャンセル"));
    cancel_dom.render_immediate_to_vec();
    assert!(events.lock().unwrap().is_empty());
    assert!(!dioxus::ssr::render(&cancel_dom).contains("締切までの余裕がありません"));

    let (mut confirm_dom, _) = build(RootProps {
        dates: Vec::new(),
        rows: vec![confirmation_row(
            "routine",
            DeferConfirmationKind::RoutinePeriod,
        )],
        active_task_ids: Vec::new(),
        filter_text: String::new(),
        events: Arc::clone(&events),
    });
    click_control(
        &confirm_dom,
        Control::Attribute("aria-label", "task routine: 先送り"),
    );
    confirm_dom.render_immediate_to_vec();
    let html = dioxus::ssr::render(&confirm_dom);
    assert!(html.contains("次の周期へ送ります"), "{html}");
    click_control(
        &confirm_dom,
        Control::Attribute("class", "task-defer-confirm"),
    );
    assert_eq!(*events.lock().unwrap(), ["defer:routine"]);
}

#[component]
fn ReplacingConfirmationRowsHarness(events: Rc<RefCell<Vec<String>>>) -> Element {
    let mut show_first = use_signal(|| true);
    let rows = if show_first() {
        vec![
            confirmation_row("first", DeferConfirmationKind::DeadlineLimited),
            confirmation_row("second", DeferConfirmationKind::DeadlineLimited),
        ]
    } else {
        vec![confirmation_row(
            "second",
            DeferConfirmationKind::DeadlineLimited,
        )]
    };
    let defer_events = Rc::clone(&events);
    rsx! {
        button {
            r#type: "button",
            aria_label: "先頭rowを除去",
            onclick: move |_| show_first.set(false),
            "先頭rowを除去"
        }
        ListView {
            dates: Vec::new(),
            rows,
            active_task_ids: Vec::new(),
            date_input_text: String::new(),
            date_input_error: None,
            filter_text: String::new(),
            on_select_date: move |_| {},
            on_date_input_change: move |_| {},
            on_submit_date_input: move |_| {},
            on_start_session: move |_| {},
            on_defer_task: move |(task_id, _): (String, crate::DeferPlan)| defer_events.borrow_mut().push(task_id),
            on_filter_change: move |_| {},
        }
    }
}

#[test]
fn row差替えで先送り確認stateを別taskへ継承しない() {
    let events = Rc::new(RefCell::new(Vec::new()));
    let mut dom = VirtualDom::new_with_props(
        ReplacingConfirmationRowsHarness,
        ReplacingConfirmationRowsHarnessProps {
            events: Rc::clone(&events),
        },
    );
    rebuild_with_click_listeners(&mut dom);
    click_control(&dom, Control::Attribute("aria-label", "task first: 先送り"));
    dom.render_immediate_to_vec();
    assert!(dioxus::ssr::render(&dom).contains("task firstは締切までの余裕がありません"));

    click_control(&dom, Control::Attribute("aria-label", "先頭rowを除去"));
    dom.render_immediate_to_vec();
    let html = dioxus::ssr::render(&dom);
    assert!(!html.contains("先送りしますか?"), "{html}");
    assert!(html.contains("task second"), "{html}");
    assert!(events.borrow().is_empty());
}

#[test]
fn rank非0のtaskはsession追加なしで先送りをdispatchする() {
    let events = Arc::new(Mutex::new(Vec::new()));
    let (dom, listeners) = build(RootProps {
        dates: Vec::new(),
        rows: vec![row("non-leaf", false, false)],
        active_task_ids: Vec::new(),
        filter_text: String::new(),
        events: Arc::clone(&events),
    });

    assert_eq!(
        listeners.len(),
        3,
        "全て・IDコピー・先送りがclick listenerを持つ"
    );
    assert!(!dioxus::ssr::render(&dom).contains("session-start"));
    assert!(
        dioxus::ssr::render(&dom).contains("aria-label=\"task non-leaf: 先送り\""),
        "rank非0でも先送りを表示する"
    );
    assert!(events.lock().unwrap().is_empty());
    click_control(
        &dom,
        Control::Attribute("aria-label", "task non-leaf: 先送り"),
    );
    assert_eq!(*events.lock().unwrap(), ["defer:non-leaf"]);
}

#[test]
fn disabled_active_task_does_not_dispatch() {
    let events = Arc::new(Mutex::new(Vec::new()));
    let (dom, listeners) = build(RootProps {
        dates: Vec::new(),
        rows: vec![row("active", false, true)],
        active_task_ids: vec!["active".to_owned()],
        filter_text: String::new(),
        events: Arc::clone(&events),
    });
    for listener in listeners {
        dispatch_click(&dom, listener);
    }
    assert!(events.lock().unwrap().is_empty());
}

#[test]
fn task_name_filterは前後空白を除いた大小無視の部分一致で全segmentを絞る() {
    let events = Arc::new(Mutex::new(Vec::new()));
    let rows = vec![
        named_row("planning", "週次 Planning", false, true),
        named_row("implementation", "実装", false, true),
        named_row("planning", "週次 Planning", false, true),
    ];
    let (dom, _) = build(RootProps {
        dates: Vec::new(),
        rows,
        active_task_ids: Vec::new(),
        filter_text: "  PLAn  ".to_owned(),
        events,
    });
    let html = dioxus::ssr::render(&dom);

    assert_eq!(
        html.matches("aria-label=\"単発タスク: 週次 Planning\"")
            .count(),
        2,
        "{html}"
    );
    assert!(!html.contains("実装"), "{html}");

    for query in ["れびゅー", "レビュー", "ﾚﾋﾞｭｰ", "れひゅー", "めか", "資料"]
    {
        let (japanese_dom, _) = build(RootProps {
            dates: Vec::new(),
            rows: vec![
                named_row("review", "資料レビュー2 メガネ", false, true),
                named_row("check", "資料れびゅー確認 めがね", false, true),
                named_row("implementation", "実装", false, true),
            ],
            active_task_ids: Vec::new(),
            filter_text: query.to_owned(),
            events: Arc::new(Mutex::new(Vec::new())),
        });
        let html = dioxus::ssr::render(&japanese_dom);
        assert!(html.contains("資料レビュー2 メガネ"), "{query}: {html}");
        assert!(html.contains("資料れびゅー確認 めがね"), "{query}: {html}");
        assert!(!html.contains("実装"), "{query}: {html}");
    }
}

#[test]
fn 空白だけのfilterは全rowを表示する() {
    let events = Arc::new(Mutex::new(Vec::new()));
    let (dom, _) = build(RootProps {
        dates: Vec::new(),
        rows: vec![
            named_row("design", "設計", false, true),
            named_row("implementation", "実装", false, true),
        ],
        active_task_ids: Vec::new(),
        filter_text: "   ".to_owned(),
        events,
    });
    let html = dioxus::ssr::render(&dom);

    assert!(html.contains("設計"), "{html}");
    assert!(html.contains("実装"), "{html}");
}

#[test]
fn 検索欄は日付buttonの下かつtableの上にあり入力を通知する() {
    let events = Arc::new(Mutex::new(Vec::new()));
    let mut dom = VirtualDom::new_with_props(
        root,
        RootProps {
            dates: eight_dates(),
            rows: vec![row("task-id", false, true)],
            active_task_ids: Vec::new(),
            filter_text: String::new(),
            events: Arc::clone(&events),
        },
    );
    let input_listeners = rebuild_with_event_listeners(&mut dom, "input");
    let html = dioxus::ssr::render(&dom);
    let dates_position = html.find("class=\"date-pills\"").unwrap();
    let controls_position = html.find("class=\"list-controls\"").unwrap();
    let date_input_position = html.find("class=\"date-jump-form\"").unwrap();
    let filter_position = html.find("class=\"task-name-filter\"").unwrap();
    let table_position = html.find("class=\"task-table-scroll\"").unwrap();

    assert!(
        dates_position < controls_position
            && controls_position < date_input_position
            && date_input_position < filter_position
            && filter_position < table_position
    );
    assert!(html.contains("aria-label=\"表示する日付\""), "{html}");
    assert!(html.contains("placeholder=\"例: 6/18\""), "{html}");
    assert!(html.contains("aria-label=\"入力した日付を表示\""), "{html}");
    assert!(html.contains(">→</button>"), "{html}");
    assert!(html.contains("aria-label=\"タスク名を検索\""), "{html}");
    assert!(html.contains("placeholder=\"タスク名を検索\""), "{html}");
    assert_eq!(input_listeners.len(), 2);

    dispatch_platform_event(
        &dom,
        "input",
        event_listener_for_control(
            &dom,
            "input",
            Control::Attribute("aria-label", "タスク名を検索"),
        ),
        Box::new(SerializedFormData::new("設計".to_owned(), Vec::new())),
    );
    assert_eq!(*events.lock().unwrap(), ["filter:設計"]);
}

#[test]
fn 日付入力とform_submitは別々のeventを通知する() {
    let events = Arc::new(Mutex::new(Vec::new()));
    let mut dom = VirtualDom::new_with_props(
        root,
        RootProps {
            dates: Vec::new(),
            rows: Vec::new(),
            active_task_ids: Vec::new(),
            filter_text: String::new(),
            events: Arc::clone(&events),
        },
    );
    let listeners = rebuild_with_named_event_listeners(&mut dom);
    let date_input_id = event_listener_for_control(
        &dom,
        "input",
        Control::Attribute("aria-label", "表示する日付"),
    );
    let submit_id = listeners
        .iter()
        .find_map(|(name, id)| (name == "submit").then_some(*id))
        .unwrap();

    dispatch_platform_event(
        &dom,
        "input",
        date_input_id,
        Box::new(SerializedFormData::new("9/16".to_owned(), Vec::new())),
    );
    dispatch_platform_event(
        &dom,
        "submit",
        submit_id,
        Box::new(SerializedFormData::new(String::new(), Vec::new())),
    );

    assert_eq!(*events.lock().unwrap(), ["date-input:9/16", "date-submit"]);
}

#[test]
fn 日付入力errorはfieldと関連付けて表示する() {
    let mut dom = VirtualDom::new(|| {
        rsx! {
            ListView {
                dates: Vec::new(),
                rows: Vec::new(),
                active_task_ids: Vec::new(),
                date_input_text: "bad".to_owned(),
                date_input_error: Some("M/DまたはYYYY/M/D形式で入力してください。".to_owned()),
                filter_text: String::new(),
                on_select_date: move |_| {},
                on_date_input_change: move |_| {},
                on_submit_date_input: move |_| {},
                on_start_session: move |_| {},
                on_filter_change: move |_| {},
            }
        }
    });
    dom.rebuild_in_place();
    let html = dioxus::ssr::render(&dom);

    assert!(html.contains("aria-invalid=true"), "{html}");
    assert!(
        html.contains("aria-describedby=\"date-input-error\""),
        "{html}"
    );
    assert!(html.contains("id=\"date-input-error\""), "{html}");
    assert!(
        html.contains("class=\"date-input-error\" role=\"alert\""),
        "{html}"
    );
}

#[test]
fn clear_buttonは入力中だけ表示して空文字を一度通知する() {
    let events = Arc::new(Mutex::new(Vec::new()));
    let (dom, listeners) = build(RootProps {
        dates: Vec::new(),
        rows: Vec::new(),
        active_task_ids: Vec::new(),
        filter_text: "設計".to_owned(),
        events: Arc::clone(&events),
    });
    let html = dioxus::ssr::render(&dom);

    assert!(html.contains("aria-label=\"検索文字列をクリア\""), "{html}");
    assert_eq!(listeners.len(), 2);
    click_control(&dom, Control::Attribute("aria-label", "検索文字列をクリア"));
    assert_eq!(*events.lock().unwrap(), ["filter:"]);

    let (empty_dom, _) = build(RootProps {
        dates: Vec::new(),
        rows: Vec::new(),
        active_task_ids: Vec::new(),
        filter_text: String::new(),
        events,
    });
    assert!(!dioxus::ssr::render(&empty_dom).contains("検索文字列をクリア"));
}

#[test]
fn filter一致なしはstatusを表示してtask操作を生成しない() {
    let events = Arc::new(Mutex::new(Vec::new()));
    let (dom, listeners) = build(RootProps {
        dates: Vec::new(),
        rows: vec![named_row("design", "設計", false, true)],
        active_task_ids: Vec::new(),
        filter_text: "実装".to_owned(),
        events,
    });
    let html = dioxus::ssr::render(&dom);

    assert!(html.contains("role=\"status\""), "{html}");
    assert!(html.contains("一致するタスクがありません。"), "{html}");
    assert!(!html.contains("session-start"), "{html}");
    assert_eq!(
        listeners.len(),
        2,
        "all button and clear button remain clickable"
    );
}

#[test]
fn task_name_filterは全幅でcompactなclear操作を使う() {
    let css = include_str!("../../assets/main.css");
    let universal_layout = css
        .split_once("@media (max-width: 46rem)")
        .expect("navigation breakpoint must exist")
        .0;

    for required in [
        ".task-name-filter {",
        "width: 100%;",
        "min-width: 0;",
        ".task-name-filter-clear {",
        "width: 36px;",
        "height: 36px;",
        "min-width: 36px;",
        "min-height: 36px;",
    ] {
        assert!(universal_layout.contains(required), "missing: {required}");
    }
}

#[test]
fn 日付入力と検索は固定幅と可変幅の1行に並ぶ() {
    let css = include_str!("../../assets/main.css");
    let controls = css
        .split_once(".list-controls {")
        .unwrap()
        .1
        .split_once('}')
        .unwrap()
        .0;
    for required in [
        "display: grid;",
        "grid-template-columns: var(--date-jump-width) minmax(0, 1fr);",
        "gap: 0.5rem;",
        "min-width: 0;",
    ] {
        assert!(controls.contains(required), "missing: {required}");
    }
    let date = css
        .split_once(".date-jump-controls {")
        .unwrap()
        .1
        .split_once('}')
        .unwrap()
        .0;
    for required in [
        "grid-template-columns: minmax(0, 1fr) var(--date-control-size);",
        "border: 1px solid var(--line);",
        "height: var(--date-control-size);",
    ] {
        assert!(date.contains(required), "missing: {required}");
    }
    let error = css
        .split_once(".date-input-error {")
        .unwrap()
        .1
        .split_once('}')
        .unwrap()
        .0;
    assert!(error.contains("grid-column: 1 / -1;"));
    assert!(css.contains("padding-inline-end: 36px;"));
    assert!(css.contains("--date-jump-width: 154px;"));
    assert!(css.contains("--date-control-size: 36px;"));
    assert!(css.contains(".date-stepper .date-jump-form {\n    width: var(--date-jump-width);"));
}

#[test]
fn タッチ時の一覧入力は44pxで日付の入力幅を維持する() {
    let css = include_str!("../../assets/main.css");
    let coarse = css
        .split("@media (pointer: coarse)")
        .find(|block| block.contains("--date-jump-width: 162px;"))
        .expect("coarse pointer controls must exist");
    for required in [
        "height: 44px;",
        "min-height: 44px;",
        "width: 44px;",
        "--date-control-size: 44px;",
        "padding-inline-end: 44px;",
        "font-size: 16px;",
    ] {
        assert!(coarse.contains(required), "missing: {required}");
    }
}

#[component]
fn StatefulDateInputHarness(events: Rc<RefCell<Vec<String>>>) -> Element {
    let mut show_list = use_signal(|| true);
    let mut date_input = use_signal(DateInputState::default);
    let input_text = date_input.read().text().to_owned();
    let input_error = date_input.read().error().map(|error| error.to_string());
    let button_events = Rc::clone(&events);
    let submit_events = Rc::clone(&events);

    rsx! {
        button {
            r#type: "button",
            aria_label: "一覧tab切替",
            onclick: move |_| {
                let next = !*show_list.read();
                show_list.set(next);
            },
            "一覧tab切替"
        }
        if *show_list.read() {
            ListView {
                dates: vec![DateButtonViewModel {
                    logical_date: "2026-09-17".to_owned(),
                    label: "木".to_owned(),
                    selected: false,
                }],
                rows: Vec::new(),
                active_task_ids: Vec::new(),
                date_input_text: input_text,
                date_input_error: input_error,
                filter_text: String::new(),
                on_select_date: move |date| {
                    let action = component_action_from_date_button(&mut date_input.write(), date);
                    if let ComponentAction::SelectDate(date) = action {
                        button_events.borrow_mut().push(format!("server:{date}"));
                    }
                },
                on_date_input_change: move |text| date_input.write().edit(text),
                on_submit_date_input: move |_| {
                    if let Some(ComponentAction::SelectDate(date)) =
                        component_action_from_date_input(
                            &mut date_input.write(),
                            "2026-09-16",
                            crate::client::state::ListMode::Scheduled,
                        )
                    {
                        submit_events.borrow_mut().push(format!("server:{date}"));
                    }
                },
                on_start_session: move |_| {},
                on_filter_change: move |_| {},
            }
        }
    }
}

#[test]
fn 日付入力は正規化後もtab往復で保持され日付buttonでclearされる() {
    let events = Rc::new(RefCell::new(Vec::new()));
    let mut dom = VirtualDom::new_with_props(
        StatefulDateInputHarness,
        StatefulDateInputHarnessProps {
            events: Rc::clone(&events),
        },
    );
    let listeners = rebuild_with_named_event_listeners(&mut dom);
    let toggle_id = listeners
        .iter()
        .find_map(|(name, id)| (name == "click").then_some(*id))
        .unwrap();
    let date_input_id = event_listener_for_control(
        &dom,
        "input",
        Control::Attribute("aria-label", "表示する日付"),
    );
    let submit_id = listeners
        .iter()
        .find_map(|(name, id)| (name == "submit").then_some(*id))
        .unwrap();

    dispatch_platform_event(
        &dom,
        "input",
        date_input_id,
        Box::new(SerializedFormData::new("9/16".to_owned(), Vec::new())),
    );
    dispatch_platform_event(
        &dom,
        "submit",
        submit_id,
        Box::new(SerializedFormData::new(String::new(), Vec::new())),
    );
    dom.render_immediate_to_vec();
    let submitted_html = dioxus::ssr::render(&dom);
    assert!(
        submitted_html.contains("value=\"2026/9/16\""),
        "{submitted_html}"
    );
    assert_eq!(*events.borrow(), ["server:2026-09-16"]);

    dispatch_click(&dom, toggle_id);
    dom.render_immediate_to_vec();
    dispatch_click(&dom, toggle_id);
    let restored_click_ids = render_with_click_listeners(&mut dom);
    let restored_html = dioxus::ssr::render(&dom);
    assert!(
        restored_html.contains("value=\"2026/9/16\""),
        "{restored_html}"
    );

    assert_eq!(restored_click_ids.len(), 2);
    click_control(&dom, Control::Attribute("title", "2026-09-17"));
    dom.render_immediate_to_vec();
    let cleared_html = dioxus::ssr::render(&dom);
    assert!(cleared_html.contains("class=\"date-jump-input\" type=\"text\" value=\"\""));
    assert_eq!(*events.borrow(), ["server:2026-09-16", "server:2026-09-17"]);
}

#[component]
fn BackgroundBlockedDateHarness(events: Rc<RefCell<Vec<String>>>) -> Element {
    let date_events = Rc::clone(&events);
    let defer_events = Rc::clone(&events);
    rsx! {
        ListView {
            dates: vec![DateButtonViewModel {
                logical_date: "2026-09-17".to_owned(),
                label: "木".to_owned(),
                selected: false,
            }],
            rows: vec![row("defer", false, true), row("parent", false, false)],
            active_task_ids: Vec::new(),
            date_input_text: "9/17".to_owned(),
            date_input_error: None,
            filter_text: String::new(),
            server_actions_blocked: true,
            on_select_date: move |_| date_events.borrow_mut().push("date".to_owned()),
            on_date_input_change: move |_| {},
            on_submit_date_input: move |_| events.borrow_mut().push("submit".to_owned()),
            on_start_session: move |_| {},
            on_defer_task: move |_| defer_events.borrow_mut().push("defer".to_owned()),
            on_filter_change: move |_| {},
        }
    }
}

#[test]
fn background更新中は日付buttonとenter送信をuiで拒否する() {
    let events = Rc::new(RefCell::new(Vec::new()));
    let mut dom = VirtualDom::new_with_props(
        BackgroundBlockedDateHarness,
        BackgroundBlockedDateHarnessProps {
            events: Rc::clone(&events),
        },
    );
    let listeners = rebuild_with_named_event_listeners(&mut dom);
    let html = dioxus::ssr::render(&dom);
    assert_eq!(html.matches("disabled").count(), 4, "{html}");
    assert!(html.contains("task parent: 先送り\" disabled=true"));
    for (name, id) in &listeners {
        if name == "click" {
            dispatch_click(&dom, *id);
        }
    }
    assert!(events.borrow().is_empty());

    let submit_id = listeners
        .iter()
        .find_map(|(name, id)| (name == "submit").then_some(*id))
        .unwrap();
    dispatch_platform_event(
        &dom,
        "submit",
        submit_id,
        Box::new(SerializedFormData::new(String::new(), Vec::new())),
    );
    assert!(events.borrow().is_empty());
}

#[component]
fn StatefulFilterHarness(events: Rc<RefCell<Vec<String>>>) -> Element {
    let mut show_list = use_signal(|| true);
    let mut filter_text = use_signal(String::new);
    let date_events = Rc::clone(&events);
    let session_events = Rc::clone(&events);

    rsx! {
        button {
            r#type: "button",
            aria_label: "一覧tab切替",
            onclick: move |_| {
                let next = !*show_list.read();
                show_list.set(next);
            },
            "一覧tab切替"
        }
        if *show_list.read() {
            ListView {
                dates: Vec::new(),
                rows: vec![
                    named_row("design", "画面設計", false, false),
                    named_row("implementation", "実装", false, false),
                ],
                active_task_ids: Vec::new(),
                date_input_text: String::new(),
                date_input_error: None,
                filter_text: filter_text.read().clone(),
                on_select_date: move |_| date_events.borrow_mut().push("server:date".to_owned()),
                on_date_input_change: move |_| {},
                on_submit_date_input: move |_| {},
                on_start_session: move |_| session_events.borrow_mut().push("storage:session".to_owned()),
                on_filter_change: move |filter| filter_text.set(filter),
            }
        }
    }
}

#[test]
fn filter入力とclearは副作用なく再描画されtab往復でも条件を保持する() {
    let events = Rc::new(RefCell::new(Vec::new()));
    let mut dom = VirtualDom::new_with_props(
        StatefulFilterHarness,
        StatefulFilterHarnessProps {
            events: Rc::clone(&events),
        },
    );
    let listeners = rebuild_with_named_event_listeners(&mut dom);
    let toggle_id = listeners
        .iter()
        .find_map(|(name, id)| (name == "click").then_some(*id))
        .unwrap();
    let input_id = event_listener_for_control(
        &dom,
        "input",
        Control::Attribute("aria-label", "タスク名を検索"),
    );

    dispatch_platform_event(
        &dom,
        "input",
        input_id,
        Box::new(SerializedFormData::new("設計".to_owned(), Vec::new())),
    );
    let clear_ids = render_with_click_listeners(&mut dom);
    let filtered_html = dioxus::ssr::render(&dom);
    assert!(filtered_html.contains("画面設計"), "{filtered_html}");
    assert!(!filtered_html.contains(">実装<"), "{filtered_html}");
    assert!(events.borrow().is_empty());

    dispatch_click(&dom, toggle_id);
    render_with_click_listeners(&mut dom);
    dispatch_click(&dom, toggle_id);
    let restored_clear_ids = render_with_click_listeners(&mut dom);
    let restored_html = dioxus::ssr::render(&dom);
    assert!(restored_html.contains("value=\"設計\""), "{restored_html}");
    assert!(restored_html.contains("画面設計"), "{restored_html}");
    assert!(!restored_html.contains(">実装<"), "{restored_html}");
    assert!(events.borrow().is_empty());

    assert_eq!(clear_ids.len(), 1);
    assert_eq!(restored_clear_ids.len(), 4);
    click_control(&dom, Control::Attribute("aria-label", "検索文字列をクリア"));
    render_with_click_listeners(&mut dom);
    let cleared_html = dioxus::ssr::render(&dom);
    assert!(cleared_html.contains("画面設計"), "{cleared_html}");
    assert!(cleared_html.contains(">実装<"), "{cleared_html}");
    assert!(!cleared_html.contains("検索文字列をクリア"));
    assert!(events.borrow().is_empty());
}

#[test]
fn url_suffix_is_hidden_in_list_but_search_and_session_action_keep_original_name() {
    for (name, expected) in [
        ("list task https://example.com/search-token", "list task"),
        ("https://example.com/search-token", "(タスク名なし)"),
    ] {
        let mut task_row = named_row("url-task", name, false, true);
        task_row.display_task_name = format!("<3/6>{name}");
        let events = Arc::new(Mutex::new(Vec::new()));
        let (dom, _) = build(RootProps {
            dates: Vec::new(),
            rows: vec![task_row],
            active_task_ids: Vec::new(),
            filter_text: "search-token".to_owned(),
            events: Arc::clone(&events),
        });
        let html = dioxus::ssr::render(&dom);
        assert!(!html.contains("https://example.com"), "{html}");
        assert!(html.contains(&format!("&#60;3/6&#62;{expected}")), "{html}");
        assert!(
            html.contains(&format!("aria-label=\"{expected}: セッションに追加\"")),
            "{html}"
        );
        click_control(
            &dom,
            Control::Attribute("aria-label", &format!("{expected}: セッションに追加")),
        );
        assert!(events
            .lock()
            .unwrap()
            .contains(&format!("task:url-task:{name}:true")));
    }
}

#[test]
fn url_suffix_is_hidden_in_all_tasks_and_defer_confirmation() {
    fn root() -> Element {
        let mut task_row = confirmation_row("url-task", DeferConfirmationKind::DeadlineLimited);
        task_row.task.task_name = "all task https://example.com/all".to_owned();
        task_row.display_task_name = task_row.task.task_name.clone();
        rsx! {
            ListView {
                dates: Vec::new(),
                rows: vec![task_row],
                active_task_ids: Vec::new(),
                all_tasks_status: Some(super::list_view::AllTasksViewStatus::Loaded),
                date_input_text: String::new(),
                date_input_error: None,
                filter_text: String::new(),
                on_select_date: move |_| {},
                on_date_input_change: move |_| {},
                on_submit_date_input: move |_| {},
                on_start_session: move |_| {},
                on_filter_change: move |_| {},
            }
        }
    }
    let mut dom = VirtualDom::new(root);
    rebuild_with_click_listeners(&mut dom);
    let html = dioxus::ssr::render(&dom);
    assert!(html.contains("all task: 先送り"), "{html}");
    assert!(!html.contains("https://example.com"), "{html}");
    click_control(&dom, Control::Attribute("aria-label", "all task: 先送り"));
    render_with_click_listeners(&mut dom);
    let html = dioxus::ssr::render(&dom);
    assert!(
        html.contains("all taskは締切までの余裕がありません(9/12 05:59)。先送りしますか?"),
        "{html}"
    );
    assert!(
        html.contains("aria-label=\"all task: 先送りの確認\""),
        "{html}"
    );
    assert!(!html.contains("https://example.com"), "{html}");
}

#[test]
fn 親taskの先送りは期限と周期の確認後だけdispatchする() {
    for kind in [
        DeferConfirmationKind::DeadlineLimited,
        DeferConfirmationKind::RoutinePeriod,
    ] {
        let events = Arc::new(Mutex::new(Vec::new()));
        let mut parent = confirmation_row("parent", kind);
        parent.is_leaf = false;
        let (mut dom, ids) = build(RootProps {
            dates: Vec::new(),
            rows: vec![parent],
            active_task_ids: Vec::new(),
            filter_text: String::new(),
            events: Arc::clone(&events),
        });
        assert_eq!(ids.len(), 3);
        click_control(
            &dom,
            Control::Attribute("aria-label", "task parent: 先送り"),
        );
        dom.render_immediate_to_vec();
        assert!(events.lock().unwrap().is_empty());
        assert!(dioxus::ssr::render(&dom).contains("先送りしますか?"));
        click_control(&dom, Control::Attribute("class", "task-defer-confirm"));
        assert_eq!(*events.lock().unwrap(), ["defer:parent"]);
    }
}

#[test]
fn session中の親taskは先送りをdispatchしない() {
    let events = Arc::new(Mutex::new(Vec::new()));
    let (dom, _) = build(RootProps {
        dates: Vec::new(),
        rows: vec![row("parent", false, false)],
        active_task_ids: vec!["parent".to_owned()],
        filter_text: String::new(),
        events: Arc::clone(&events),
    });
    assert!(dioxus::ssr::render(&dom).contains("先送り\" disabled=true"));
    click_control(
        &dom,
        Control::Attribute("aria-label", "task parent: 先送り"),
    );
    assert!(events.lock().unwrap().is_empty());
}

#[test]
fn 前倒しバッジは日付別と全件で正の日数だけを見込みの後に表示する() {
    #[component]
    fn BadgeHarness(rows: Vec<ListRowViewModel>, all: bool) -> Element {
        rsx! {
            ListView {
                dates: Vec::new(), rows, active_task_ids: Vec::new(),
                date_input_text: String::new(), date_input_error: None,
                filter_text: String::new(),
                all_tasks_status: if all { Some(super::list_view::AllTasksViewStatus::Loaded) } else { None },
                on_select_date: move |_| {}, on_date_input_change: move |_| {},
                on_submit_date_input: move |_| {}, on_start_session: move |_| {},
                on_filter_change: move |_| {},
            }
        }
    }
    for all in [false, true] {
        for days in [0, 3] {
            for projected in [false, true] {
                let mut task_row = named_row("advance", "契約タスク", false, true);
                task_row.advanceable_days = days;
                if all {
                    task_row.schedule_display = ScheduleDisplayViewModel::AllTasksDate {
                        label: "9/5(土)".to_owned(),
                    };
                }
                if projected {
                    task_row.task.task_id = None;
                    task_row.occurrence = crate::ScheduleOccurrence::Projected {
                        occurrence_key: "source:1788568200000".to_owned(),
                        source_task_id: "source".to_owned(),
                    };
                    task_row.defer_plan = None;
                }
                let mut dom = VirtualDom::new_with_props(
                    BadgeHarness,
                    BadgeHarnessProps {
                        rows: vec![task_row],
                        all,
                    },
                );
                dom.rebuild_in_place();
                let html = dioxus::ssr::render(&dom);
                assert_eq!(html.contains("advanceable-task-badge"), days > 0, "{html}");
                if days > 0 {
                    assert!(html.contains("aria-label=\"3日前倒し可能\""), "{html}");
                    assert!(html.contains(">前3</span>"), "{html}");
                    let badge_index = html.find("advanceable-task-badge").unwrap();
                    assert!(badge_index < html.rfind("契約タスク").unwrap(), "{html}");
                    if projected {
                        assert!(html.find("projected-task-badge").unwrap() < badge_index);
                    }
                }
                assert!(
                    html.contains("class=\"task-name-scroll\" tabindex=0"),
                    "{html}"
                );
            }
        }
    }
}

#[path = "session_start_color_tests.rs"]
mod session_start_color_tests;

#[test]
fn actual_names_are_copy_buttons_and_projected_names_are_plain_text() {
    for all in [false, true] {
        #[component]
        fn CopyHarness(all: bool, events: Rc<RefCell<Vec<String>>>) -> Element {
            let copy = use_callback(move |id: String| events.borrow_mut().push(id));
            use_context_provider(|| super::task_id_copy::CopyTaskId { _handler: copy });
            let mut projected = row("unused", false, true);
            projected.task.task_id = None;
            projected.defer_plan = None;
            projected.occurrence = crate::ScheduleOccurrence::Projected {
                occurrence_key: "source:1788568200000".to_owned(),
                source_task_id: "source".to_owned(),
            };
            rsx! {
                ListView {
                    dates: Vec::new(), rows: vec![row("leaf", false, true), row("parent", false, false), row("leaf", false, true), projected],
                    active_task_ids: vec!["leaf".to_owned()], mutations_locked: true,
                    date_input_text: String::new(), date_input_error: None, filter_text: String::new(),
                    all_tasks_status: if all { Some(super::list_view::AllTasksViewStatus::Loaded) } else { None },
                    on_select_date: move |_| {}, on_date_input_change: move |_| {},
                    on_submit_date_input: move |_| {}, on_start_session: move |_| {},
                    on_filter_change: move |_| {},
                }
            }
        }
        let events = Rc::new(RefCell::new(Vec::new()));
        let mut dom = VirtualDom::new_with_props(
            CopyHarness,
            CopyHarnessProps {
                all,
                events: events.clone(),
            },
        );
        let listeners = rebuild_with_click_listeners(&mut dom);
        let html = dioxus::ssr::render(&dom);
        assert_eq!(html.matches("class=\"task-id-copy\"").count(), 3, "{html}");
        assert!(html.contains("task leaf: タスクIDをコピー"), "{html}");
        assert!(html.contains("task parent: タスクIDをコピー"), "{html}");
        assert!(!html.contains("task unused: タスクIDをコピー"), "{html}");
        for id in listeners {
            dispatch_click(&dom, id);
        }
        assert_eq!(*events.borrow(), ["leaf", "parent", "leaf"]);
    }
}

#[test]
fn deviation_header_toggles_between_descending_and_schedule_order() {
    fn root() -> Element {
        let mut sorted = use_signal(|| false);
        let rows = [
            ("first fixture", Some(480)),
            ("missing fixture", None),
            ("largest fixture", Some(1_080)),
            ("zero fixture", Some(0)),
        ]
        .into_iter()
        .map(|(name, deviation)| {
            let mut row = named_row(name, name, false, false);
            row.task.duration_stddev_seconds = deviation;
            row
        })
        .collect::<Vec<_>>();
        rsx! {
            ListView {
                dates: Vec::new(), rows, deviation_order: sorted(),
                on_toggle_deviation_order: move |_| sorted.toggle(),
                active_task_ids: Vec::new(), date_input_text: String::new(),
                date_input_error: None, filter_text: String::new(),
                on_select_date: move |_| {}, on_date_input_change: move |_| {},
                on_submit_date_input: move |_| {}, on_start_session: move |_| {},
                on_filter_change: move |_| {},
            }
        }
    }
    let mut dom = VirtualDom::new(root);
    let ids = rebuild_with_event_listeners(&mut dom, "change");
    let initial = dioxus::ssr::render(&dom);
    assert!(initial.contains("aria-sort=\"none\""));
    let sort = *ids.last().expect("sort control");
    let change = |dom: &VirtualDom| {
        dispatch_platform_event(
            dom,
            "change",
            sort,
            Box::new(SerializedFormData::new(String::new(), Vec::new())),
        );
    };
    change(&dom);
    dom.render_immediate_to_vec();
    let sorted = dioxus::ssr::render(&dom);
    let positions = [
        "largest fixture",
        "first fixture",
        "zero fixture",
        "missing fixture",
    ]
    .map(|name| sorted.find(name).unwrap());
    assert!(positions.windows(2).all(|pair| pair[0] < pair[1]));
    assert!(sorted.contains(">00:18</td>"));
    change(&dom);
    dom.render_immediate_to_vec();
    assert_eq!(dioxus::ssr::render(&dom), initial);
}

#[derive(Clone)]
struct SkipHarnessProps {
    blocked: bool,
    completion: bool,
    events: Arc<Mutex<Vec<crate::RepetitionSkipRequest>>>,
}

fn skip_harness(props: SkipHarnessProps) -> Element {
    let source_id = "00000000-0000-4000-8000-000000000001";
    let deadline = 1_797_685_200_000;
    let mut projected = row("forecast occurrence", false, true);
    projected.task.task_id = None;
    projected.occurrence = crate::ScheduleOccurrence::Projected {
        occurrence_key: format!("{source_id}:{deadline}"),
        source_task_id: source_id.to_owned(),
    };
    let source = crate::RepetitionSkipSource {
        source_task_id: source_id.to_owned(),
        source_name: "recurrence source".to_owned(),
        generation_token: "generation-token".to_owned(),
        completion_anchor: props.completion,
        skipped_deadline_epoch_ms: vec![],
        skip_next_occurrence: false,
        first_projected_deadline_epoch_ms: Some(deadline),
    };
    rsx! {
        ListView {
            dates: vec![], rows: vec![projected], repetition_skip_sources: vec![source], active_task_ids: vec![],
            date_input_text: String::new(), date_input_error: None, filter_text: String::new(),
            mutations_locked: props.blocked,
            on_select_date: move |_| {}, on_date_input_change: move |_| {}, on_submit_date_input: move |_| {},
            on_start_session: move |_| {}, on_filter_change: move |_| {},
            on_repetition_skip: move |request| props.events.lock().unwrap().push(request),
        }
    }
}

#[test]
fn repetition_skip_menu_confirms_anchor_specific_request_and_obeys_lock() {
    for completion in [false, true] {
        let events = Arc::new(Mutex::new(Vec::new()));
        let mut dom = VirtualDom::new_with_props(
            skip_harness,
            SkipHarnessProps {
                blocked: false,
                completion,
                events: Arc::clone(&events),
            },
        );
        let menu = super::view_test_support::rebuild_with_click_listener_for_label(
            &mut dom,
            "task forecast occurrence: 見込みの操作",
        );
        let html = dioxus::ssr::render(&dom);
        assert!(html.contains("task-skip-menu"), "{html}");
        assert!(!html.contains("session-start"), "{html}");
        dispatch_click(&dom, menu);
        let confirmation = render_with_click_listeners(&mut dom);
        let html = dioxus::ssr::render(&dom);
        assert!(
            html.contains(if completion {
                "次の1回をスキップ"
            } else {
                "この回をスキップ"
            }),
            "{html}"
        );
        assert!(events.lock().unwrap().is_empty());
        dispatch_click(&dom, *confirmation.last().unwrap());
        assert_eq!(events.lock().unwrap().len(), 1);
        let request = &events.lock().unwrap()[0];
        assert_eq!(request.deadline_epoch_ms.is_none(), completion);
        assert_eq!(
            request.expected_first_deadline_epoch_ms.is_some(),
            completion
        );
        assert!(request.skipped);
    }
    let events = Arc::new(Mutex::new(Vec::new()));
    let mut locked = VirtualDom::new_with_props(
        skip_harness,
        SkipHarnessProps {
            blocked: true,
            completion: false,
            events: Arc::clone(&events),
        },
    );
    let listeners = rebuild_with_click_listeners(&mut locked);
    for listener in listeners {
        dispatch_click(&locked, listener);
    }
    locked.render_immediate_to_vec();
    assert!(!dioxus::ssr::render(&locked).contains("task-skip-confirmation"));
    assert!(events.lock().unwrap().is_empty());
}
