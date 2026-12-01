use crate::{RepetitionSkipRequest, RepetitionSkipSource, ScheduleOccurrence};
use chrono::{DateTime, FixedOffset};
use dioxus::prelude::*;

#[cfg_attr(
    not(any(test, all(feature = "web", target_arch = "wasm32"))),
    allow(dead_code)
)]
pub(super) fn skip_request_for_row(
    occurrence: &ScheduleOccurrence,
    sources: &[RepetitionSkipSource],
) -> Option<RepetitionSkipRequest> {
    let (id, deadline) = occurrence.projected_identity()?;
    let source_id = id.to_string();
    let source = sources
        .iter()
        .find(|source| source.source_task_id == source_id)?;
    if source.completion_anchor
        && (source.skip_next_occurrence
            || source.first_projected_deadline_epoch_ms != Some(deadline))
    {
        return None;
    }
    Some(RepetitionSkipRequest {
        source_task_id: source.source_task_id.clone(),
        deadline_epoch_ms: (!source.completion_anchor).then_some(deadline),
        expected_first_deadline_epoch_ms: source.completion_anchor.then_some(deadline),
        expected_generation_token: source
            .completion_anchor
            .then(|| source.generation_token.clone()),
        skipped: true,
    })
}

#[derive(Clone, Debug, PartialEq)]
pub struct SkipSettingViewModel {
    pub source_name: String,
    pub description: String,
    pub request: RepetitionSkipRequest,
}

#[cfg_attr(
    not(any(test, all(feature = "web", target_arch = "wasm32"))),
    allow(dead_code)
)]
pub(super) fn skip_settings(
    sources: &[RepetitionSkipSource],
    offset_at: &dyn Fn(i64) -> Option<i32>,
) -> Vec<SkipSettingViewModel> {
    let mut settings = Vec::new();
    for source in sources {
        for &deadline in &source.skipped_deadline_epoch_ms {
            let label = offset_at(deadline)
                .and_then(|offset| FixedOffset::east_opt(offset * 60))
                .and_then(|offset| {
                    DateTime::from_timestamp_millis(deadline).map(|datetime| {
                        datetime
                            .with_timezone(&offset)
                            .format("%Y/%m/%d %H:%M:%S")
                            .to_string()
                    })
                })
                .unwrap_or_else(|| "日時を表示できません".to_owned());
            settings.push(SkipSettingViewModel {
                source_name: super::task_name::display_task_name(&source.source_name),
                description: format!("{label} 締切の回"),
                request: RepetitionSkipRequest {
                    source_task_id: source.source_task_id.clone(),
                    deadline_epoch_ms: Some(deadline),
                    expected_first_deadline_epoch_ms: None,
                    expected_generation_token: None,
                    skipped: false,
                },
            });
        }
        if source.skip_next_occurrence {
            settings.push(SkipSettingViewModel {
                source_name: super::task_name::display_task_name(&source.source_name),
                description: "次の1回 · 次回生成時に適用".to_owned(),
                request: RepetitionSkipRequest {
                    source_task_id: source.source_task_id.clone(),
                    deadline_epoch_ms: None,
                    expected_first_deadline_epoch_ms: None,
                    expected_generation_token: None,
                    skipped: false,
                },
            });
        }
    }
    settings
}

#[cfg(any(
    all(test, feature = "server"),
    all(feature = "web", target_arch = "wasm32")
))]
#[component]
pub(super) fn SkipSettings(
    settings: Vec<SkipSettingViewModel>,
    #[props(default)] read_only: bool,
    blocked: bool,
    #[props(default)] on_change: EventHandler<RepetitionSkipRequest>,
) -> Element {
    let mut opened = use_signal(|| false);
    if settings.is_empty() {
        return rsx! {};
    }
    rsx! {
        div { class: "skip-settings",
            button { class: "skip-settings-toggle", r#type: "button", aria_expanded: opened(), onclick: move |_| opened.toggle(),
                "スキップ設定 ({settings.len()}) "
                span { aria_hidden: "true", if opened() { "⌃" } else { "⌄" } }
            }
            if opened() {
                section { class: "skip-settings-panel", aria_label: "スキップ設定",
                    for setting in settings {
                        div { class: "skip-setting",
                            key: "{setting.request.source_task_id}:{setting.request.deadline_epoch_ms:?}",
                            div { span { "{setting.source_name}" } p { "{setting.description}" } }
                            if !read_only {
                                button { r#type: "button", disabled: blocked,
                                    aria_label: format!("{}: {}のスキップを取り消す", setting.source_name, setting.description),
                                    onclick: move |_| if !blocked { on_change.call(setting.request.clone()); },
                                    "取り消す"
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

#[component]
pub(super) fn SkipConfirmation(
    request: RepetitionSkipRequest,
    task_name: String,
    deadline_label: String,
    blocked: bool,
    on_cancel: EventHandler<()>,
    on_change: EventHandler<RepetitionSkipRequest>,
) -> Element {
    let label = if request.deadline_epoch_ms.is_some() {
        "この回をスキップ"
    } else {
        "次の1回をスキップ"
    };
    let description = if request.deadline_epoch_ms.is_some() {
        format!("{task_name} · {deadline_label}締切の回を飛ばします。")
    } else {
        format!("{task_name} · 実際の完了日から計算される次回を1回飛ばします。")
    };
    rsx! {
        tr { class: "task-defer-confirmation-row",
            td { colspan: "4",
                div { class: "task-skip-confirmation", role: "group", tabindex: "-1",
                    aria_label: "スキップの確認", aria_live: "polite",
                    onmounted: move |element| async move { let _ = element.data().set_focus(true).await; },
                    p { "{description}" }
                    div { class: "task-defer-confirmation-actions",
                        button { r#type: "button", onclick: move |_| on_cancel.call(()), "キャンセル" }
                        button { r#type: "button", disabled: blocked,
                            onclick: move |_| if !blocked { on_change.call(request.clone()); }, "{label}"
                        }
                    }
                }
            }
        }
    }
}

#[cfg(all(test, feature = "server"))]
mod tests {
    use super::*;
    use crate::app::view_test_support::{
        dispatch_click, rebuild_with_click_listeners, render_with_click_listeners,
    };
    use std::sync::{Arc, Mutex};

    #[test]
    fn completion_skip_eligibility_uses_server_first_occurrence() {
        let id = "00000000-0000-4000-8000-000000000001";
        let occurrence = |deadline| ScheduleOccurrence::Projected {
            source_task_id: id.to_owned(),
            occurrence_key: format!("{id}:{deadline}"),
        };
        let mut source = RepetitionSkipSource {
            source_task_id: id.to_owned(),
            source_name: "recurrence source".to_owned(),
            generation_token: "generation-token".to_owned(),
            completion_anchor: true,
            skipped_deadline_epoch_ms: vec![],
            skip_next_occurrence: false,
            first_projected_deadline_epoch_ms: Some(1_000),
        };
        assert!(skip_request_for_row(&occurrence(1_000), &[source.clone()]).is_some());
        assert!(skip_request_for_row(&occurrence(2_000), &[source.clone()]).is_none());
        source.skip_next_occurrence = true;
        assert!(skip_request_for_row(&occurrence(1_000), &[source.clone()]).is_none());
        source.completion_anchor = false;
        source.skip_next_occurrence = false;
        assert!(skip_request_for_row(&occurrence(2_000), &[source]).is_some());
    }

    #[derive(Clone)]
    struct SettingsHarnessProps {
        events: Arc<Mutex<Vec<RepetitionSkipRequest>>>,
    }

    fn settings_harness(props: SettingsHarnessProps) -> Element {
        let mut reserved = use_signal(|| true);
        let source = RepetitionSkipSource {
            source_task_id: "00000000-0000-4000-8000-000000000001".to_owned(),
            source_name: "recurrence source".to_owned(),
            generation_token: "generation-token".to_owned(),
            completion_anchor: true,
            skipped_deadline_epoch_ms: vec![],
            skip_next_occurrence: reserved(),
            first_projected_deadline_epoch_ms: None,
        };
        rsx! { SkipSettings { settings:skip_settings(&[source], &|_| Some(540)), blocked:false,
            on_change: move |request| {
                props.events.lock().unwrap().push(request);
                reserved.set(false);
            },
        } }
    }

    #[test]
    fn settings_panel_cancels_saved_reservation_without_task_actions() {
        let events = Arc::new(Mutex::new(Vec::new()));
        let mut dom = VirtualDom::new_with_props(
            settings_harness,
            SettingsHarnessProps {
                events: Arc::clone(&events),
            },
        );
        let initial = rebuild_with_click_listeners(&mut dom);
        dispatch_click(&dom, initial[0]);
        let opened = render_with_click_listeners(&mut dom);
        assert!(dioxus::ssr::render(&dom).contains("次の1回 · 次回生成時に適用"));
        dispatch_click(&dom, *opened.last().unwrap());
        render_with_click_listeners(&mut dom);
        let cleared = dioxus::ssr::render(&dom);
        assert!(!cleared.contains("スキップ設定"));
        assert!(!cleared.contains("skip-settings"));
        let events = events.lock().unwrap();
        assert_eq!(events.len(), 1);
        assert!(!events[0].skipped);
        assert!(events[0].deadline_epoch_ms.is_none());
    }
}
