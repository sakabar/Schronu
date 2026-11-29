#![cfg(feature = "server")]

use std::sync::{Arc, Mutex};

use super::session_view::{SessionAction, SessionCardViewModel, SessionView};
use super::view_test_support::{
    dispatch_click, rebuild_with_click_listeners, render_with_click_listeners,
};
use crate::client::view_projection::CompletionConflictViewModel;
use dioxus::dioxus_core::ElementId;
use dioxus::dioxus_core::ScopeId;
use dioxus::prelude::*;
use std::sync::atomic::{AtomicBool, Ordering};

#[derive(Clone)]
struct RootProps {
    sessions: Vec<SessionCardViewModel>,
    global_blocked: bool,
    events: Arc<Mutex<Vec<String>>>,
}

fn test_root(props: RootProps) -> Element {
    let auto_events = Arc::clone(&props.events);
    let action_events = Arc::clone(&props.events);
    let open_events = Arc::clone(&props.events);
    let linkable_task_ids = props
        .sessions
        .iter()
        .map(|session| session.task_id.clone())
        .collect();
    rsx! {
        SessionView {
            sessions: props.sessions,
            linkable_task_ids,
            global_blocked: props.global_blocked,
            mutations_locked: false,
            on_auto_session: move |_| auto_events.lock().unwrap().push("auto".to_owned()),
            on_action: move |action: SessionAction| action_events
                .lock()
                .unwrap()
                .push(format!("{}:{:?}", action.task_id, action.kind)),
            on_open_link: move |task_id: String| open_events.lock().unwrap().push(format!("open:{task_id}")),
        }
    }
}

#[test]
fn sessionのtask名はlink操作を対象idで通知する() {
    let events = Arc::new(Mutex::new(Vec::new()));
    let (dom, ids) = build_dom(vec![card("task-link")], false, Arc::clone(&events));
    let html = dioxus::ssr::render(&dom);
    assert!(html.contains("class=\"session-task-link\""), "{html}");
    assert!(html.contains("aria-label=\"コピーをせん: 開\""), "{html}");
    dispatch_click(&dom, ids[0]);
    assert_eq!(*events.lock().unwrap(), ["open:task-link"]);
}

#[test]
fn url未確認または存在しないtask名は操作できない通常の文字になる() {
    let events = Arc::new(Mutex::new(Vec::new()));
    let mut dom = VirtualDom::new_with_props(
        no_link_root,
        RootProps {
            sessions: vec![card("without-link")],
            global_blocked: false,
            events: Arc::clone(&events),
        },
    );
    let ids = rebuild_with_click_listeners(&mut dom);
    let html = dioxus::ssr::render(&dom);
    assert!(html.contains("コピーをせん"), "{html}");
    assert!(!html.contains("session-task-link"), "{html}");
    assert!(!html.contains("コピーをせん ↗"), "{html}");
    for id in ids {
        dispatch_click(&dom, id);
    }
    assert!(!events
        .lock()
        .unwrap()
        .iter()
        .any(|event| event.starts_with("open:")));
}

fn no_link_root(props: RootProps) -> Element {
    let events = Arc::clone(&props.events);
    rsx! {
        SessionView {
            sessions: props.sessions,
            global_blocked: props.global_blocked,
            on_auto_session: move |_| {},
            on_action: move |_: SessionAction| {},
            on_open_link: move |task_id: String| events.lock().unwrap().push(format!("open:{task_id}")),
        }
    }
}

#[derive(Clone)]
struct AutoRootProps {
    in_flight: bool,
    events: Arc<Mutex<Vec<String>>>,
}

fn auto_root(props: AutoRootProps) -> Element {
    rsx! {
        SessionView {
            sessions: Vec::new(),
            global_blocked: true,
            mutations_locked: false,
            auto_session_in_flight: props.in_flight,
            on_auto_session: move |_| props.events.lock().unwrap().push("auto".to_owned()),
            on_action: move |_: SessionAction| {},
        }
    }
}

#[test]
fn carry_lockはauto_sessionと六操作をすべて無効化する() {
    let events = Arc::new(Mutex::new(Vec::new()));
    let mut empty = VirtualDom::new_with_props(
        locked_root,
        RootProps {
            sessions: Vec::new(),
            global_blocked: false,
            events: Arc::clone(&events),
        },
    );
    let empty_ids = rebuild_with_click_listeners(&mut empty);
    let empty_html = dioxus::ssr::render(&empty);
    assert!(empty_html.contains("disabled"), "{empty_html}");
    for id in empty_ids {
        dispatch_click(&empty, id);
    }

    let mut session = VirtualDom::new_with_props(
        locked_root,
        RootProps {
            sessions: vec![card("locked")],
            global_blocked: false,
            events: Arc::clone(&events),
        },
    );
    let ids = rebuild_with_click_listeners(&mut session);
    assert_eq!(dioxus::ssr::render(&session).matches("disabled").count(), 6);
    for id in ids {
        dispatch_click(&session, id);
    }
    assert_eq!(*events.lock().unwrap(), ["open:locked"]);
}

fn locked_root(props: RootProps) -> Element {
    let auto_events = Arc::clone(&props.events);
    let action_events = Arc::clone(&props.events);
    let open_events = Arc::clone(&props.events);
    let linkable_task_ids = props
        .sessions
        .iter()
        .map(|session| session.task_id.clone())
        .collect();
    rsx! {
        SessionView {
            sessions: props.sessions,
            linkable_task_ids,
            global_blocked: props.global_blocked,
            mutations_locked: true,
            on_auto_session: move |_| auto_events.lock().unwrap().push("auto".to_owned()),
            on_action: move |action: SessionAction| action_events.lock().unwrap().push(format!("{}:{:?}", action.task_id, action.kind)),
            on_open_link: move |task_id: String| open_events.lock().unwrap().push(format!("open:{task_id}")),
        }
    }
}

#[derive(Clone)]
struct ReactiveLockRootProps {
    locked: Arc<AtomicBool>,
}

fn reactive_lock_root(props: ReactiveLockRootProps) -> Element {
    rsx! {
        SessionView {
            sessions: vec![card("reactive-lock")],
            global_blocked: false,
            mutations_locked: props.locked.load(Ordering::SeqCst),
            on_auto_session: move |_| {},
            on_action: move |_: SessionAction| {},
        }
    }
}

#[test]
fn falseからtrueへ再描画されたcarry_lock_propは完了確認を閉じる() {
    let locked = Arc::new(AtomicBool::new(false));
    let mut dom = VirtualDom::new_with_props(
        reactive_lock_root,
        ReactiveLockRootProps {
            locked: Arc::clone(&locked),
        },
    );
    let action_ids = rebuild_with_click_listeners(&mut dom)
        .into_iter()
        .rev()
        .collect::<Vec<_>>();
    dispatch_click(&dom, action_ids[4]);
    render_with_click_listeners(&mut dom);
    assert!(dioxus::ssr::render(&dom).contains("タスクを完了しますか?"));

    locked.store(true, Ordering::SeqCst);
    dom.mark_dirty(ScopeId::APP);
    render_with_click_listeners(&mut dom);
    render_with_click_listeners(&mut dom);

    let html = dioxus::ssr::render(&dom);
    assert!(!html.contains("タスクを完了しますか?"), "{html}");
    assert_eq!(html.matches("disabled").count(), 6, "{html}");
}

fn render(sessions: Vec<SessionCardViewModel>, global_blocked: bool) -> (String, Vec<String>) {
    let events = Arc::new(Mutex::new(Vec::new()));
    let (dom, _) = build_dom(sessions, global_blocked, Arc::clone(&events));
    let html = dioxus::ssr::render(&dom);
    let rendered_events = events.lock().unwrap().clone();
    (html, rendered_events)
}

fn build_dom(
    sessions: Vec<SessionCardViewModel>,
    global_blocked: bool,
    events: Arc<Mutex<Vec<String>>>,
) -> (VirtualDom, Vec<ElementId>) {
    let card_listener_count = sessions.first().map(|session| {
        if session.completion_conflict.is_some() {
            3
        } else {
            7
        }
    });
    let mut dom = VirtualDom::new_with_props(
        test_root,
        RootProps {
            sessions,
            global_blocked,
            events,
        },
    );
    let mut listener_ids = rebuild_with_click_listeners(&mut dom);
    if let Some(card_listener_count) = card_listener_count {
        // Conditional task-name buttons are emitted after each card's static action buttons.
        for card_ids in listener_ids.chunks_mut(card_listener_count) {
            card_ids.rotate_right(1);
        }
    }
    (dom, listener_ids)
}

fn card(task_id: &str) -> SessionCardViewModel {
    SessionCardViewModel {
        estimate_success_percentage: None,
        future_pending_date_label: None,
        task_id: task_id.to_owned(),
        task_name: "コピーをせん".to_owned(),
        started_at_hh_mm: "11:25".to_owned(),
        completion_hh_mm: Some("11:28".to_owned()),
        actual_work_seconds_at_start: 8 * 60,
        progress_percent: Some(133),
        normal_bar_percent: 100,
        overrun_bar_percent: 33,
        remaining_seconds: -3,
        elapsed_seconds: 0,
        in_flight: false,
        manual_check_blocked: false,
        server_committed: false,
        completion_conflict: None,
    }
}

#[test]
fn empty_session_view_only_offers_auto_session_without_firing_callbacks() {
    let (html, events) = render(Vec::new(), false);

    assert!(html.contains("自動セッション"));
    assert!(!html.contains("session-card"));
    assert!(events.is_empty());
}

#[test]
fn future_pending_card_has_attention_color_and_an_unparenthesized_full_date() {
    for kind in ["開始可能", "着手予定"] {
        let mut future = card("future-contract");
        future.task_name = "pending contract".to_owned();
        future.future_pending_date_label = Some(format!("2026/12/31 {kind}"));
        let (html, _) = render(vec![future], false);
        assert!(
            html.contains("class=\"session-card is-future-pending\""),
            "{html}"
        );
        assert!(html.contains("class=\"session-pending-date\""), "{html}");
        assert!(
            html.contains(&format!(">2026/12/31 {kind}</span>")),
            "{html}"
        );
        assert!(!html.contains(&format!("(2026/12/31 {kind})")), "{html}");
        for label in ["記録して解除", "記録して完了", "計測を破棄して解除"] {
            assert!(html.contains(label), "{html}");
        }
    }
    let (normal, _) = render(vec![card("today-contract")], false);
    assert!(!normal.contains("is-future-pending"), "{normal}");
    assert!(!normal.contains("着手予定"), "{normal}");
}

#[test]
fn session_card_renders_time_progress_overrun_and_six_typed_actions() {
    let (html, events) = render(vec![card("task-1")], false);

    for text in [
        "コピーをせん",
        "11:25",
        "11:28",
        "133%",
        "超過",
        "00:03",
        "開始時実績 08:00",
        "計測を破棄して再開",
        "計測を破棄して解除",
        "記録して解除",
        "記録して分割",
        "計測を破棄して完了",
        "記録して完了",
    ] {
        assert!(html.contains(text), "missing {text}: {html}");
    }
    assert!(!html.contains("自動セッション"));
    assert!(html.contains("session-progress-normal"));
    assert!(html.contains("role=\"progressbar\""), "{html}");
    assert!(html.contains("aria-label=\"コピーをせんの進捗\""), "{html}");
    assert!(html.contains("aria-valuemin=\"0\""), "{html}");
    assert!(html.contains("aria-valuemax=\"100\""), "{html}");
    assert!(html.contains("aria-valuenow=\"100\""), "{html}");
    assert!(html.contains("aria-valuetext=\"133%\""), "{html}");
    assert!(html.contains("width:calc(100% / 1.5)"));
    assert!(html.contains("session-progress-overrun"));
    assert!(html.contains("width:calc(33% / 1.5)"));
    assert!(html.contains("session-remaining is-overrun"));
    for label in [
        "計測を破棄して再開",
        "計測を破棄して解除",
        "記録して解除",
        "記録して分割",
        "計測を破棄して完了",
        "記録して完了",
    ] {
        assert!(
            html.contains(&format!("aria-label=\"コピーをせん: {label}\"")),
            "{html}"
        );
    }
    let mut action_cursor = 0;
    for label in [
        "計測を破棄して解除",
        "記録して解除",
        "計測を破棄して再開",
        "記録して分割",
        "計測を破棄して完了",
        "記録して完了",
    ] {
        let aria_label = format!("aria-label=\"コピーをせん: {label}\"");
        let offset = html[action_cursor..]
            .find(&aria_label)
            .unwrap_or_else(|| panic!("{label} must follow the previous action: {html}"));
        action_cursor += offset + aria_label.len();
    }
    assert!(events.is_empty());
}

#[test]
fn session_progress_barは150_percentで全幅になり超過後も右へ伸びる() {
    for (progress, normal, overrun) in [
        (33, 33, 0),
        (100, 100, 0),
        (133, 100, 33),
        (150, 100, 50),
        (180, 100, 80),
    ] {
        let mut session = card("task-1");
        session.progress_percent = Some(progress);
        session.normal_bar_percent = normal;
        session.overrun_bar_percent = overrun;
        let (html, _) = render(vec![session], false);

        assert!(
            html.contains(&format!("width:calc({normal}% / 1.5)")),
            "{progress}%の通常bar幅が150%基準ではありません: {html}"
        );
        assert!(
            html.contains(&format!("width:calc({overrun}% / 1.5)")),
            "{progress}%の超過bar幅が150%基準ではありません: {html}"
        );
        assert!(html.contains("aria-valuemax=\"100\""), "{html}");
        assert!(
            html.contains(&format!("aria-valuetext=\"{progress}%\"")),
            "{html}"
        );
        assert!(
            html.contains("class=\"session-progress-estimate-marker\" aria-hidden=\"true\""),
            "{html}"
        );
    }
}

#[test]
fn zero_remaining_session_bar_is_full_while_numeric_and_aria_progress_are_preserved() {
    use crate::client::time_model::session_timing;

    for (estimated, actual) in [(0, 0), (60, 60), (60, 120)] {
        for elapsed in [0, 90] {
            let timing = session_timing(0, estimated, actual, elapsed * 1_000);
            let mut session = card("zero-remaining");
            session.task_name = "zero remaining task".to_owned();
            session.progress_percent = timing.progress_percent;
            session.normal_bar_percent = timing.normal_bar_percent;
            session.overrun_bar_percent = timing.overrun_bar_percent;
            let (html, _) = render(vec![session], false);

            assert!(
                html.contains("class=\"session-progress-normal\" style=\"width:calc(100% / 1.5)\""),
                "{html}"
            );
            assert!(
                html.contains("class=\"session-progress-overrun\" style=\"width:calc(50% / 1.5)\""),
                "{html}"
            );
            let progress_text = timing
                .progress_percent
                .map_or_else(|| "--%".to_owned(), |value| format!("{value}%"));
            assert!(html.contains(&format!(">{progress_text}<")), "{html}");
            let aria_text = timing.progress_percent.map_or_else(
                || "進捗を計算できません".to_owned(),
                |value| format!("{value}%"),
            );
            assert!(
                html.contains(&format!("aria-valuetext=\"{aria_text}\"")),
                "{html}"
            );
            if timing.progress_percent.is_some() {
                assert!(html.contains("aria-valuenow=\"100\""), "{html}");
            } else {
                assert!(!html.contains("aria-valuenow"), "{html}");
            }
        }
    }
}

#[test]
fn session_cardは残り超過を主表示にして時刻と開始時実績を補助表示する() {
    let mut active = card("active");
    active.started_at_hh_mm = "12:43".to_owned();
    active.completion_hh_mm = Some("13:43".to_owned());
    active.remaining_seconds = 58 * 60 + 4;
    let (active_html, _) = render(vec![active], false);
    assert_session_timing(
        &active_html,
        "12:43",
        "13:43",
        "58:04",
        "残り時間",
        "session-remaining",
    );

    let mut overrun = card("overrun");
    overrun.remaining_seconds = -3;
    let (overrun_html, _) = render(vec![overrun], false);
    assert_session_timing(
        &overrun_html,
        "11:25",
        "11:28",
        "00:03",
        "超過時間",
        "session-remaining is-overrun",
    );

    let mut unavailable = card("unavailable");
    unavailable.completion_hh_mm = None;
    unavailable.remaining_seconds = 10;
    let (unavailable_html, _) = render(vec![unavailable], false);
    assert_session_timing(
        &unavailable_html,
        "11:25",
        "--:--",
        "00:10",
        "残り時間",
        "session-remaining",
    );
}

fn assert_session_timing(
    html: &str,
    started_at: &str,
    completion: &str,
    remaining: &str,
    remaining_kind: &str,
    remaining_class: &str,
) {
    let card = session_card_subtree(html);
    let timing = session_timing_subtree(card);

    assert_direct_text_node(
        timing,
        "time",
        started_at,
        None,
        &format!("開始時刻 {started_at}"),
    );
    assert_direct_text_node(
        timing,
        "time",
        completion,
        None,
        &format!("完了予定時刻 {completion}"),
    );
    assert_direct_text_node(
        timing,
        "strong",
        remaining,
        Some(remaining_class),
        &format!("{remaining_kind} {remaining}"),
    );
    assert!(timing.contains("→"), "missing arrow in {timing}");
    assert_eq!(timing.matches("<time").count(), 2, "{timing}");
    assert!(timing.contains("開始時実績 08:00"), "{timing}");
    assert!(timing.contains("session-countdown-label"), "{timing}");
    assert!(
        timing.contains("class=\"session-countdown-label\" aria-hidden=\"true\""),
        "{timing}"
    );
    assert!(timing.contains("session-timing-meta"), "{timing}");
}

#[test]
fn session_cardは100分以上の開始時実績を総分数で表示する() {
    let mut session = card("long-actual");
    session.actual_work_seconds_at_start = 6_001;

    let (html, _) = render(vec![session], false);

    assert!(html.contains("開始時実績 100:01"), "{html}");
    assert!(
        html.contains("aria-label=\"セッション開始時点の実績 100:01\""),
        "{html}"
    );
}

fn assert_direct_text_node(
    html: &str,
    tag: &str,
    text: &str,
    expected_class: Option<&str>,
    expected_aria_label: &str,
) {
    let opening_tag = opening_tag_for_direct_text(html, tag, text);
    assert!(
        opening_tag.contains(&format!("aria-label=\"{expected_aria_label}\"")),
        "missing aria-label on {opening_tag}"
    );
    if let Some(expected_class) = expected_class {
        assert!(
            opening_tag.contains(&format!("class=\"{expected_class}\"")),
            "unexpected class on {opening_tag}"
        );
    }
}

fn opening_tag_for_direct_text<'a>(html: &'a str, tag: &str, text: &str) -> &'a str {
    let opening_prefix = format!("<{tag}");
    let closing_tag = format!("</{tag}>");
    let mut search_start = 0;

    while let Some(relative_start) = html[search_start..].find(&opening_prefix) {
        let node_start = search_start + relative_start;
        let opening_end = html[node_start..]
            .find('>')
            .map(|offset| node_start + offset)
            .expect("candidate node must close its opening tag");
        let text_start = opening_end + 1;
        let closing_start = html[text_start..]
            .find(&closing_tag)
            .map(|offset| text_start + offset)
            .expect("candidate node must have a closing tag");
        if &html[text_start..closing_start] == text {
            return &html[node_start..=opening_end];
        }
        search_start = opening_end + 1;
    }

    panic!("missing <{tag}> node with direct text {text:?} in {html}");
}

fn session_card_subtree(html: &str) -> &str {
    let card_start = html
        .find("class=\"session-card\"")
        .expect("rendered variant must have one session card");
    let card_end = html[card_start..]
        .find("</article>")
        .map(|offset| card_start + offset)
        .expect("session card must close");

    &html[card_start..card_end]
}

fn session_timing_subtree(html: &str) -> &str {
    let timing_start = html
        .find("class=\"session-timing\"")
        .expect("session card must have one timing container");
    let timing_end = html[timing_start..]
        .find("</div>")
        .map(|offset| timing_start + offset)
        .expect("timing container must close");

    &html[timing_start..timing_end]
}

#[test]
fn session操作は意味別classと縦順2列layoutを持つ() {
    let (html, _) = render(vec![card("task-1")], false);
    let mut previous_position = 0;
    for class in [
        "session-action-discard",
        "session-action-record",
        "session-action-restart",
        "session-action-work-slice",
        "session-action-complete-without-recording",
        "session-action-complete",
    ] {
        let position = html
            .find(&format!("class=\"{class}\""))
            .unwrap_or_else(|| panic!("missing {class}: {html}"));
        assert!(position > previous_position, "{class} is out of order");
        previous_position = position;
    }

    let css = include_str!("../../assets/main.css");
    assert!(!css.contains(".session-actions button:nth-child"));
    let layout = css_rule_body(css, ".session-actions");
    assert!(layout.contains("grid-template-columns: repeat(2, minmax(0, 1fr));"));
    assert!(layout.contains("grid-template-rows: repeat(3, auto);"));
    assert!(layout.contains("grid-auto-flow: column;"));
    let buttons = css_rule_body(css, ".session-actions button");
    assert!(buttons.contains("min-width: 0;"));
    assert!(buttons.contains("overflow-wrap: anywhere;"));
    for (selector, border, color) in [
        (
            ".session-action-restart",
            "border-color: var(--muted);",
            "color: var(--muted);",
        ),
        (
            ".session-action-discard",
            "border-color: var(--muted);",
            "color: var(--muted);",
        ),
        (
            ".session-action-record",
            "border-color: var(--blue);",
            "color: var(--blue-dark);",
        ),
        (
            ".session-action-work-slice",
            "border-color: var(--green-dark);",
            "color: var(--green-dark);",
        ),
        (
            ".session-action-complete-without-recording",
            "border-color: var(--red);",
            "color: var(--red);",
        ),
        (
            ".session-action-complete",
            "border-color: var(--green-dark);",
            "color: var(--green-dark);",
        ),
    ] {
        let rule = css_rule_body(css, selector);
        assert!(rule.contains(border), "{selector} must contain {border}");
        assert!(rule.contains(color), "{selector} must contain {color}");
    }
    let narrow_layout = css
        .split_once("@media (max-width: 34rem)")
        .expect("narrow viewport rule must exist")
        .1;
    assert!(!narrow_layout.contains(".session-actions {"));
    assert!(!css_rule_body(css, ".session-action-restart").contains("grid-column:"));
    assert!(!css_rule_body(css, ".session-action-work-slice").contains("grid-column:"));
}

fn css_rule_body<'a>(css: &'a str, selector: &str) -> &'a str {
    let (_, after_selector) = css
        .split_once(selector)
        .unwrap_or_else(|| panic!("CSS selector must exist: {selector}"));
    let (_, after_opening_brace) = after_selector
        .split_once('{')
        .unwrap_or_else(|| panic!("CSS rule must open a block: {selector}"));
    after_opening_brace
        .split_once('}')
        .unwrap_or_else(|| panic!("CSS rule must close a block: {selector}"))
        .0
}

#[test]
fn unavailable_completion_and_progress_render_placeholders() {
    let mut unavailable = card("task-1");
    unavailable.completion_hh_mm = None;
    unavailable.progress_percent = None;
    unavailable.normal_bar_percent = 0;
    unavailable.overrun_bar_percent = 0;

    let (html, _) = render(vec![unavailable], false);

    assert!(html.contains("--:--"));
    assert!(html.contains("--%"));
    assert!(
        html.contains("aria-valuetext=\"進捗を計算できません\""),
        "{html}"
    );
    assert!(!html.contains("aria-valuenow"), "{html}");
}

#[test]
fn each_block_reason_disables_only_the_affected_session_actions() {
    for blocked_card in [
        SessionCardViewModel {
            in_flight: true,
            ..card("blocked")
        },
        SessionCardViewModel {
            server_committed: true,
            ..card("blocked")
        },
    ] {
        let (html, _) = render(vec![blocked_card, card("active")], false);
        assert_eq!(html.matches("disabled").count(), 6, "{html}");
    }

    let manually_blocked = SessionCardViewModel {
        manual_check_blocked: true,
        ..card("blocked")
    };
    let (html, _) = render(vec![manually_blocked, card("active")], false);
    assert_eq!(html.matches("disabled").count(), 5, "{html}");

    let (globally_blocked, _) = render(vec![card("one"), card("two")], true);
    assert_eq!(globally_blocked.matches("disabled").count(), 10);
}

#[test]
fn 完了実績競合は計測方針に応じた確認文とtyped_actionだけを表示する() {
    for (records, message, confirm_label) in [
        (
            true,
            "タスクの実績時間が更新されています。現在の実績 01:01:01 に、このセッションの計測 00:01:02 を加えて完了しますか?",
            "加算して完了",
        ),
        (
            false,
            "タスクの実績時間が更新されています。現在の実績 01:01:01 を維持して完了しますか?",
            "実績を維持して完了",
        ),
    ] {
        let events = Arc::new(Mutex::new(Vec::new()));
        let conflicted = SessionCardViewModel {
            completion_conflict: Some(CompletionConflictViewModel {
                current_actual_work_seconds: 3_661,
                measured_elapsed_seconds: 62,
                record_elapsed_seconds: records,
            }),
            ..card("conflicted")
        };
        let (dom, ids) = build_dom(vec![conflicted], false, Arc::clone(&events));
        let html = dioxus::ssr::render(&dom);

        assert!(html.contains("role=\"group\""), "{html}");
        assert!(html.contains(message), "{html}");
        assert!(html.contains("計測を再開"), "{html}");
        assert!(html.contains(confirm_label), "{html}");
        for normal_action in ["計測を破棄して再開", "計測を破棄して解除", "記録して解除", "記録して分割", "計測を破棄して完了", "記録して完了"] {
            assert!(!html.contains(normal_action), "{html}");
        }
        assert_eq!(ids.len(), 3);
        for id in ids.into_iter().rev().take(2) {
            dispatch_click(&dom, id);
        }
        assert_eq!(
            *events.lock().unwrap(),
            [
                "conflicted:ResumeCompletionConflict",
                "conflicted:ConfirmCompletionConflict",
            ]
        );
    }
}

#[test]
fn 計測破棄完了はcard内で確認し確定時だけtyped_callbackを送る() {
    let events = Arc::new(Mutex::new(Vec::new()));
    let (mut cancel_dom, action_ids) = build_dom(vec![card("task-a")], false, Arc::clone(&events));
    assert_eq!(action_ids.len(), 7);
    let action_ids: Vec<_> = action_ids.into_iter().rev().take(6).collect();

    dispatch_click(&cancel_dom, action_ids[4]);
    assert!(events.lock().unwrap().is_empty());
    let confirm_ids = render_with_click_listeners(&mut cancel_dom);
    let html = dioxus::ssr::render(&cancel_dom);
    assert!(html.contains("このセッションの計測時間は記録されません。タスクを完了しますか?"));
    assert!(html.contains("class=\"session-discard-completion-confirmation\""));
    assert_eq!(confirm_ids.len(), 2);
    dispatch_click(&cancel_dom, confirm_ids[0]);
    render_with_click_listeners(&mut cancel_dom);
    assert!(!dioxus::ssr::render(&cancel_dom).contains("タスクを完了しますか?"));
    assert!(events.lock().unwrap().is_empty());

    events.lock().unwrap().clear();
    let (mut confirm_dom, action_ids) = build_dom(vec![card("task-b")], false, Arc::clone(&events));
    let action_ids: Vec<_> = action_ids.into_iter().rev().take(6).collect();
    dispatch_click(&confirm_dom, action_ids[4]);
    let confirm_ids = render_with_click_listeners(&mut confirm_dom);
    dispatch_click(&confirm_dom, confirm_ids[1]);
    assert_eq!(*events.lock().unwrap(), ["task-b:CompleteWithoutRecording"]);
}

#[test]
fn 計測破棄完了の確認状態は選択したcardだけに保持する() {
    let events = Arc::new(Mutex::new(Vec::new()));
    let (mut dom, action_ids) = build_dom(
        vec![card("task-a"), card("task-b")],
        false,
        Arc::clone(&events),
    );
    let action_ids: Vec<_> = action_ids.into_iter().rev().take(6).collect();

    dispatch_click(&dom, action_ids[4]);
    render_with_click_listeners(&mut dom);
    let html = dioxus::ssr::render(&dom);

    assert_eq!(html.matches("タスクを完了しますか?").count(), 1, "{html}");
    assert_eq!(
        html.matches("class=\"session-actions\"").count(),
        1,
        "{html}"
    );
    assert!(events.lock().unwrap().is_empty());
}

#[test]
fn enabled_buttons_dispatch_the_exact_typed_callback_once() {
    let events = Arc::new(Mutex::new(Vec::new()));
    let (auto_dom, auto_ids) = build_dom(Vec::new(), false, Arc::clone(&events));
    assert_eq!(auto_ids.len(), 1);
    dispatch_click(&auto_dom, auto_ids[0]);
    assert_eq!(*events.lock().unwrap(), ["auto"]);

    events.lock().unwrap().clear();
    let (action_dom, action_ids) = build_dom(vec![card("task-a")], false, Arc::clone(&events));
    assert_eq!(action_ids.len(), 7);
    for (element_id, expected) in action_ids.into_iter().rev().take(6).zip([
        Some("task-a:Discard"),
        Some("task-a:Record"),
        Some("task-a:RestartWithoutRecording"),
        Some("task-a:WorkSlice"),
        None,
        Some("task-a:Complete"),
    ]) {
        dispatch_click(&action_dom, element_id);
        if let Some(expected) = expected {
            assert_eq!(events.lock().unwrap().last().unwrap(), expected);
        }
    }
    assert_eq!(
        *events.lock().unwrap(),
        [
            "task-a:Discard",
            "task-a:Record",
            "task-a:RestartWithoutRecording",
            "task-a:WorkSlice",
            "task-a:Complete"
        ]
    );

    events.lock().unwrap().clear();
    let (other_dom, other_ids) = build_dom(vec![card("task-b")], false, Arc::clone(&events));
    dispatch_click(&other_dom, other_ids[4]);
    assert_eq!(*events.lock().unwrap(), ["task-b:RestartWithoutRecording"]);
}

#[test]
fn safety_blocks_keep_read_and_local_discard_available() {
    let events = Arc::new(Mutex::new(Vec::new()));
    let (auto_dom, auto_ids) = build_dom(Vec::new(), true, Arc::clone(&events));
    for element_id in auto_ids {
        dispatch_click(&auto_dom, element_id);
    }
    assert_eq!(*events.lock().unwrap(), ["auto"]);

    events.lock().unwrap().clear();
    let manually_blocked = SessionCardViewModel {
        manual_check_blocked: true,
        ..card("blocked")
    };
    let (action_dom, action_ids) = build_dom(vec![manually_blocked], true, Arc::clone(&events));
    for element_id in action_ids {
        dispatch_click(&action_dom, element_id);
    }
    assert_eq!(*events.lock().unwrap(), ["open:blocked", "blocked:Discard"]);
}

#[test]
fn in_flight_and_committed_sessions_reject_every_action_callback() {
    for blocked in [
        SessionCardViewModel {
            in_flight: true,
            ..card("blocked")
        },
        SessionCardViewModel {
            server_committed: true,
            ..card("blocked")
        },
    ] {
        let events = Arc::new(Mutex::new(Vec::new()));
        let (action_dom, action_ids) = build_dom(vec![blocked], false, Arc::clone(&events));
        for element_id in action_ids {
            dispatch_click(&action_dom, element_id);
        }

        assert_eq!(*events.lock().unwrap(), ["open:blocked"]);
    }
}

#[test]
fn auto_session_is_disabled_only_while_its_own_request_is_in_flight() {
    for (in_flight, expected) in [(false, ["auto"].as_slice()), (true, [].as_slice())] {
        let events = Arc::new(Mutex::new(Vec::new()));
        let mut dom = VirtualDom::new_with_props(
            auto_root,
            AutoRootProps {
                in_flight,
                events: Arc::clone(&events),
            },
        );
        let listener_ids = rebuild_with_click_listeners(&mut dom);
        assert_eq!(listener_ids.len(), 1);
        let html = dioxus::ssr::render(&dom);
        assert_eq!(html.contains("disabled"), in_flight, "{html}");
        dispatch_click(&dom, listener_ids[0]);
        assert_eq!(*events.lock().unwrap(), expected);
    }
}

#[test]
fn url_suffix_is_hidden_in_session_text_and_labels_without_changing_open_target() {
    for (name, expected) in [
        ("session task https://example.com/session", "session task"),
        ("https://example.com/session", "(タスク名なし)"),
    ] {
        let mut session = card("url-task");
        session.task_name = name.to_owned();
        let events = Arc::new(Mutex::new(Vec::new()));
        let (dom, ids) = build_dom(vec![session], false, Arc::clone(&events));
        let html = dioxus::ssr::render(&dom);
        assert!(!html.contains("https://example.com"), "{html}");
        assert!(
            html.contains(&format!("aria-label=\"{expected}: 開\"")),
            "{html}"
        );
        assert!(html.contains(&format!("{expected} ↗")), "{html}");
        dispatch_click(&dom, ids[0]);
        assert_eq!(*events.lock().unwrap(), ["open:url-task"]);
    }
}

#[test]
fn estimate_probability_appears_below_the_countdown_only_when_present() {
    let mut session = card("recurring");
    session.estimate_success_percentage = Some(89);
    let (html, _) = render(vec![session.clone()], false);
    let caption = "見積もりを超過してしまう確率";
    let index = html.find(caption).unwrap();
    assert!(html.find("session-countdown").unwrap() < index);
    assert!(html[index..].contains("<strong style=\"color:var(--green-dark);\">11%</strong>"));
    session.remaining_seconds -= 60;
    assert!(render(vec![session], false)
        .0
        .contains("<strong style=\"color:var(--green-dark);\">11%</strong>"));
    for (success, overrun, color) in [
        (0, 100, "--red"),
        (50, 50, "--red"),
        (51, 49, "--green-dark"),
        (100, 0, "--green-dark"),
    ] {
        let mut session = card("recurring");
        session.estimate_success_percentage = Some(success);
        let (html, _) = render(vec![session], false);
        let index = html.find(caption).unwrap();
        assert!(html[index..].contains(&format!(
            "<strong style=\"color:var({color});\">{overrun}%</strong>"
        )));
    }
    assert!(!render(vec![card("ordinary")], false).0.contains(caption));
}

#[test]
fn 通常セッションでも経過時間を補助情報として表示する() {
    for (elapsed, expected) in [(0, "00:00:00"), (1, "00:00:01"), (3661, "01:01:01")] {
        let mut session = card("elapsed-task");
        session.task_name = "経過表示の検証".to_owned();
        session.elapsed_seconds = elapsed;
        let (html, _) = render(vec![session], false);
        assert!(
            html.contains(&format!(
                "class=\"session-timing-meta\"><span>経過 {expected}</span>"
            )),
            "{html}"
        );
    }
}

#[test]
fn オフラインセッションの経過欄には開始日とタイムゾーンを表示しない() {
    let mut dom = VirtualDom::new(|| {
        let mut session = card("elapsed-display-task");
        session.task_name = "経過表示の検証".to_owned();
        session.elapsed_seconds = 3661;
        rsx! {
            SessionView {
                sessions: vec![session],
                offline_sessions: std::collections::HashMap::from([(
                    "elapsed-display-task".to_owned(),
                    super::session_view::OfflineSessionDetails {
                        can_split: false,
                    },
                )]),
                global_blocked: false,
                on_auto_session: move |_| {},
                on_action: move |_| {},
            }
        }
    });
    dom.rebuild_in_place();
    let html = dioxus::ssr::render(&dom);
    assert!(
        html.contains("class=\"session-timing-meta\"><span>経過 01:01:01</span>"),
        "{html}"
    );
}
