#[test]
fn component_actionはrank非0の手動session追加を拒否する() {
    let storage = MemoryStorage::default();
    let (mut state, _) = initialize_client(&storage, 1_000);

    assert_eq!(
        reduce_component_action_at(
            &mut state,
            &storage,
            1_000,
            ComponentAction::AddSession {
                task: task(RECORD_ID),
                is_leaf: false,
            },
        ),
        ClientEffect::None
    );

    assert!(state.sessions().is_empty());
}

#[test]
fn reloadは前回一覧と入力を復元しbackground更新中もlocal追加を許可する() {
    let storage = MemoryStorage::default();
    let cached_row = ScheduledTaskRow {
        task: task(RECORD_ID).into(),
        display_task_name: None,
        advanceable_days: 0,
        occurrence: crate::ScheduleOccurrence::Actual {
            task_id: RECORD_ID.to_owned(),
        },
        schedule_start_epoch_ms: 1_789_000_000_000,
        schedule_end_epoch_ms: 1_789_000_600_000,
        deadline_epoch_ms: None,
        deadline_label: "____/__/__".to_owned(),
        misses_deadline: false,
        task_display_kind: crate::TaskDisplayKind::NonRepetitive,
        deadline_display_kind: crate::DeadlineDisplayKind::None,
        is_leaf: true,
        defer_plan: Some(crate::DeferPlan {
            mode: crate::DeferMode::Normal,
            requested_pending_until_epoch_ms: 1_789_086_000_000,
            effective_pending_until_epoch_ms: None,
            repetition_interval_days: None,
        }),
    };
    store_view_state(
        &storage,
        &ViewState {
            selected_logical_date: None,
            snapshot: ServerSnapshot {
                start_of_day_minutes: 360,
                observed_at_epoch_ms: 1_789_000_000_000,
                logical_date: "2026-09-09".to_owned(),
                buffer_seconds: 60,
            },
            list_mode: crate::client::state::ListMode::Scheduled,
            list: Some(StoredActiveList::Scheduled {
                logical_date: "2026-09-12".to_owned(),
                rows: vec![cached_row.clone()],
            }),
            active_tab: ActiveTab::List,
            task_name_filter: "設計".to_owned(),
            date_input_text: "2026/9/12".to_owned(),
        },
    )
    .unwrap();

    let mut orchestrator = ComponentOrchestrator::new();
    assert!(matches!(
        orchestrator.mount(&storage, 1_789_000_100_000),
        ClientEffect::Bootstrap { request_id: 1 }
    ));
    let state = orchestrator.state().unwrap();
    assert_eq!(state.active_tab(), ActiveTab::List);
    assert_eq!(state.selected_logical_date(), Some("2026-09-12"));
    assert_eq!(state.scheduled_rows(), std::slice::from_ref(&cached_row));
    assert_eq!(orchestrator.task_name_filter(), "設計");
    assert_eq!(orchestrator.date_input().text(), "2026/9/12");
    assert!(orchestrator.background_refreshing());
    assert!(orchestrator.server_actions_blocked());
    assert!(!orchestrator.server_effect_in_flight());

    assert_eq!(
        orchestrator.action(
            &storage,
            1_000,
            ComponentAction::AddSession {
                task: cached_row.task.actionable_task().unwrap(),
                is_leaf: true,
            },
        ),
        ClientEffect::None
    );
    assert_eq!(orchestrator.state().unwrap().sessions().len(), 1);
    orchestrator.action(
        &storage,
        1_001,
        ComponentAction::Tick {
            wall_now_epoch_ms: 1_500,
        },
    );
    assert_eq!(
        orchestrator.action(
            &storage,
            1_002,
            ComponentAction::RestartSessionWithoutRecording(RECORD_ID.to_owned()),
        ),
        ClientEffect::None
    );
    assert_eq!(
        orchestrator.state().unwrap().sessions()[0].started_at_epoch_ms,
        1_500,
        "local再開は背景更新中も許可する"
    );

    for blocked in [
        ComponentAction::SelectDate("2026-09-13".to_owned()),
        ComponentAction::AutoSession,
        ComponentAction::DeferTask {
            task_id: COMPLETE_ID.to_owned(),
            expected_plan: crate::DeferPlan {
                mode: crate::DeferMode::Normal,
                requested_pending_until_epoch_ms: 1_000,
                effective_pending_until_epoch_ms: None,
                repetition_interval_days: None,
            },
        },
        ComponentAction::DiscardSession(RECORD_ID.to_owned()),
        ComponentAction::RecordSession(RECORD_ID.to_owned()),
        ComponentAction::CompleteSession(RECORD_ID.to_owned()),
        ComponentAction::CompleteSessionWithoutRecording(RECORD_ID.to_owned()),
        ComponentAction::ConfirmCompletionConflict(RECORD_ID.to_owned()),
    ] {
        assert_eq!(
            orchestrator.action(&storage, 1_001, blocked),
            ClientEffect::None
        );
    }
    assert_eq!(orchestrator.state().unwrap().sessions().len(), 1);
}

#[test]
fn 保存済み完了一覧はbootstrap後に同じ日を完了endpointで背景更新する() {
    let storage = MemoryStorage::default();
    let cached_row = CompletedTaskRow {
        task_id: RECORD_ID.to_owned(),
        task_name: "完了済み".to_owned(),
        project_name: "Schronu".to_owned(),
        completed_at_epoch_ms: 1_789_000_000_000,
        actual_work_seconds: 120,
        estimated_work_seconds: 60,
        task_display_kind: Default::default(),
    };
    store_view_state(
        &storage,
        &ViewState {
            selected_logical_date: None,
            snapshot: ServerSnapshot {
                start_of_day_minutes: 360,
                observed_at_epoch_ms: 1_789_000_000_000,
                logical_date: "2026-09-08".to_owned(),
                buffer_seconds: 60,
            },
            list_mode: crate::client::state::ListMode::Completed,
            list: Some(StoredActiveList::Completed {
                logical_date: "2026-09-08".to_owned(),
                rows: vec![cached_row.clone()],
                in_progress_actual_work_seconds: Some(60),
                total_actual_work_seconds: 180,
                available_seconds: 600,
                recorded_percentage: Some(30),
            }),
            active_tab: ActiveTab::List,
            task_name_filter: String::new(),
            date_input_text: String::new(),
        },
    )
    .unwrap();

    let mut orchestrator = ComponentOrchestrator::new();
    let bootstrap = orchestrator.mount(&storage, 1_789_000_100_000);
    assert!(orchestrator.effect_is_background(&bootstrap));
    assert_eq!(
        orchestrator.state().unwrap().completed_rows(),
        std::slice::from_ref(&cached_row)
    );

    let follow_up = orchestrator.apply_response(
        &storage,
        ClientResponse::Bootstrap {
            request_id: 1,
            result: Ok(ServerSnapshot {
                start_of_day_minutes: 360,
                observed_at_epoch_ms: 1_789_100_000_000,
                logical_date: "2026-09-10".to_owned(),
                buffer_seconds: 30,
            }),
        },
    );
    assert!(matches!(
        follow_up,
        ClientEffect::ListCompletedTasks {
            request_id: 2,
            request: ref list_request,
        } if list_request.logical_date == "2026-09-08"
    ));
    assert!(orchestrator.effect_is_background(&follow_up));
    assert_eq!(
        orchestrator.state().unwrap().completed_rows(),
        std::slice::from_ref(&cached_row)
    );
    let report = orchestrator.state().unwrap().completed_report().unwrap();
    assert_eq!(report.in_progress_actual_work_seconds, None);
    assert_eq!(report.total_actual_work_seconds, 120);
    assert_eq!(report.recorded_percentage, Some(20));
}

#[test]
fn 背景更新中の完了modeから一覧への復帰は再取得を発行しない() {
    let storage = MemoryStorage::default();
    let cached_row = CompletedTaskRow {
        task_id: RECORD_ID.to_owned(),
        task_name: "完了済み".to_owned(),
        project_name: "Schronu".to_owned(),
        completed_at_epoch_ms: 1_789_000_000_000,
        actual_work_seconds: 120,
        estimated_work_seconds: 60,
        task_display_kind: Default::default(),
    };
    store_view_state(
        &storage,
        &ViewState {
            selected_logical_date: None,
            snapshot: snapshot(1_789_000_000_000),
            list_mode: crate::client::state::ListMode::Completed,
            list: Some(StoredActiveList::Completed {
                logical_date: "2026-09-08".to_owned(),
                rows: vec![cached_row.clone()],
                in_progress_actual_work_seconds: None,
                total_actual_work_seconds: 120,
                available_seconds: 600,
                recorded_percentage: Some(20),
            }),
            active_tab: ActiveTab::Session,
            task_name_filter: String::new(),
            date_input_text: String::new(),
        },
    )
    .unwrap();

    let mut orchestrator = ComponentOrchestrator::new();
    assert!(matches!(
        orchestrator.mount(&storage, 1_789_000_100_000),
        ClientEffect::Bootstrap { request_id: 1 }
    ));

    assert_eq!(
        orchestrator.action(&storage, 1_000, ComponentAction::SwitchTab(ActiveTab::List),),
        ClientEffect::None
    );
    assert_eq!(
        orchestrator.state().unwrap().active_tab(),
        ActiveTab::Session
    );
    assert_eq!(
        orchestrator.state().unwrap().list_mode(),
        crate::client::state::ListMode::Completed
    );

    let follow_up = orchestrator.apply_response(
        &storage,
        ClientResponse::Bootstrap {
            request_id: 1,
            result: Ok(snapshot(1_789_100_000_000)),
        },
    );
    assert!(matches!(
        follow_up,
        ClientEffect::ListCompletedTasks {
            request_id: 2,
            request: ref list_request,
        } if list_request.logical_date == "2026-09-08"
    ));
    orchestrator.apply_response(
        &storage,
        ClientResponse::ListCompletedTasks {
            request_id: 2,
            requested_date: "2026-09-08".to_owned(),
            result: Ok(WebSuccess {
                snapshot: snapshot(1_789_100_000_001),
                data: crate::CompletedTaskReport {
                    rows: vec![cached_row],
                    in_progress_actual_work_seconds: None,
                    total_actual_work_seconds: 120,
                    available_seconds: 600,
                    recorded_percentage: Some(20),
                },
            }),
        },
    );

    assert!(matches!(
        orchestrator.action(
            &storage,
            1_001,
            ComponentAction::SwitchTab(ActiveTab::List),
        ),
        ClientEffect::ListTasks {
            request: ref list_request,
            ..
        } if list_request.logical_date == "2026-09-08"
    ));
}

#[test]
#[cfg(feature = "web")]
fn mode切替先の取得失敗時はcomponent_projectionに異modeの旧rowを渡さない() {
    let storage = MemoryStorage::default();
    let (mut state, _) = initialize_client(&storage, 1_000);
    state.apply_bootstrap_result(1, Ok(snapshot(1_001)));

    let (completed_id, completed_date) =
        match state.switch_list_mode(crate::client::state::ListMode::Completed) {
            ClientEffect::ListCompletedTasks {
                request_id,
                request,
            } => (request_id, request.logical_date),
            effect => panic!("完了一覧effectを期待しました: {effect:?}"),
        };
    state.apply_completed_list_result(
        completed_id,
        &completed_date,
        Ok(WebSuccess {
            snapshot: snapshot(1_002),
            data: CompletedTaskReport {
                rows: vec![CompletedTaskRow {
                    task_id: RECORD_ID.to_owned(),
                    task_name: "A日の完了".to_owned(),
                    project_name: "Schronu".to_owned(),
                    completed_at_epoch_ms: 1_789_000_000_000,
                    actual_work_seconds: 120,
                    estimated_work_seconds: 60,
                    task_display_kind: Default::default(),
                }],
                in_progress_actual_work_seconds: None,
                total_actual_work_seconds: 120,
                available_seconds: 600,
                recorded_percentage: Some(20),
            },
        }),
    );
    let _ = state.switch_list_mode(crate::client::state::ListMode::Scheduled);
    let (scheduled_id, scheduled_date) = match state.select_logical_date("2026-09-06") {
        ClientEffect::ListTasks {
            request_id,
            request,
        } => (request_id, request.logical_date),
        effect => panic!("予定一覧effectを期待しました: {effect:?}"),
    };
    state.apply_list_result(
        scheduled_id,
        &scheduled_date,
        Ok(WebSuccess {
            snapshot: snapshot(1_003),
            data: Vec::new(),
        }),
    );
    let (failed_id, failed_date) =
        match state.switch_list_mode(crate::client::state::ListMode::Completed) {
            ClientEffect::ListCompletedTasks {
                request_id,
                request,
            } => (request_id, request.logical_date),
            effect => panic!("完了一覧effectを期待しました: {effect:?}"),
        };
    state.apply_completed_list_result(
        failed_id,
        &failed_date,
        Err(ServerFailure::Transport("secret".to_owned())),
    );

    assert_eq!(state.selected_logical_date(), Some("2026-09-06"));
    assert!(project_active_completed_report(&state).is_none());
    assert!(state.display_error().is_some());
}

#[test]
fn local画面変更はview_stateへ保存して次のmountで復元する() {
    let storage = MemoryStorage::default();
    let mut orchestrator = mounted_orchestrator(&storage);

    orchestrator.edit_task_name_filter(&storage, "実装".to_owned());
    orchestrator.edit_date_input(&storage, "9/20".to_owned());
    assert!(matches!(
        orchestrator.submit_date_input(&storage, crate::client::state::ListMode::Scheduled),
        Some(ComponentAction::SelectDate(ref date)) if date == "2026-09-20"
    ));
    orchestrator.clear_date_input(&storage);
    assert_eq!(orchestrator.date_input().text(), "");
    orchestrator.edit_date_input(&storage, "9/20".to_owned());
    orchestrator.action(
        &storage,
        2_000,
        ComponentAction::SwitchTab(ActiveTab::Session),
    );

    let mut restored = ComponentOrchestrator::new();
    restored.mount(&storage, 3_000);
    assert_eq!(restored.state().unwrap().active_tab(), ActiveTab::Session);
    assert_eq!(restored.task_name_filter(), "実装");
    assert_eq!(restored.date_input().text(), "9/20");
}

#[test]
fn 存在しない保存tabからmountしても入力を維持する() {
    let storage = MemoryStorage::default();
    let mut original = mounted_orchestrator(&storage);
    original.edit_task_name_filter(&storage, "契約タスク".to_owned());
    original.edit_date_input(&storage, "9/20".to_owned());
    let mut saved: serde_json::Value = serde_json::from_str(
        storage
            .values
            .borrow()
            .get(crate::client::view_state::VIEW_STATE_STORAGE_KEY)
            .unwrap(),
    )
    .unwrap();
    saved["active_tab"] = serde_json::json!("removed_tab");
    storage.values.borrow_mut().insert(
        crate::client::view_state::VIEW_STATE_STORAGE_KEY.to_owned(),
        saved.to_string(),
    );

    let mut restored = ComponentOrchestrator::new();
    assert!(matches!(
        restored.mount(&storage, 3_000),
        ClientEffect::Bootstrap { .. }
    ));
    assert_eq!(restored.state().unwrap().active_tab(), ActiveTab::Session);
    assert_eq!(restored.task_name_filter(), "契約タスク");
    assert_eq!(restored.date_input().text(), "9/20");
}

#[test]
fn bootstrap後は保存日付を再取得し成功時だけ一覧をatomic置換する() {
    let storage = MemoryStorage::default();
    let cached_row = ScheduledTaskRow {
        task: task(RECORD_ID).into(),
        display_task_name: None,
        advanceable_days: 0,
        occurrence: crate::ScheduleOccurrence::Actual {
            task_id: RECORD_ID.to_owned(),
        },
        schedule_start_epoch_ms: 1_789_000_000_000,
        schedule_end_epoch_ms: 1_789_000_600_000,
        deadline_epoch_ms: None,
        deadline_label: "____/__/__".to_owned(),
        misses_deadline: false,
        task_display_kind: crate::TaskDisplayKind::NonRepetitive,
        deadline_display_kind: crate::DeadlineDisplayKind::None,
        is_leaf: true,
        defer_plan: Some(crate::DeferPlan {
            mode: crate::DeferMode::Normal,
            requested_pending_until_epoch_ms: 1_789_086_000_000,
            effective_pending_until_epoch_ms: None,
            repetition_interval_days: None,
        }),
    };
    store_view_state(
        &storage,
        &ViewState {
            selected_logical_date: None,
            snapshot: snapshot(1_789_000_000_000),
            list_mode: crate::client::state::ListMode::Scheduled,
            list: Some(StoredActiveList::Scheduled {
                logical_date: "2026-09-12".to_owned(),
                rows: vec![cached_row.clone()],
            }),
            active_tab: ActiveTab::List,
            task_name_filter: String::new(),
            date_input_text: String::new(),
        },
    )
    .unwrap();
    let mut orchestrator = ComponentOrchestrator::new();
    let bootstrap_effect = orchestrator.mount(&storage, 1_789_000_100_000);
    assert!(orchestrator.effect_is_background(&bootstrap_effect));

    let follow_up = orchestrator.apply_response(
        &storage,
        ClientResponse::Bootstrap {
            request_id: 1,
            result: Ok(ServerSnapshot {
                start_of_day_minutes: 360,
                observed_at_epoch_ms: 1_789_100_000_000,
                logical_date: "2026-09-10".to_owned(),
                buffer_seconds: 30,
            }),
        },
    );
    assert!(matches!(
        follow_up,
        ClientEffect::ListTasks {
            request_id: 2,
            request: ref list_request,
        } if list_request.logical_date == "2026-09-12"
    ));
    assert!(orchestrator.effect_is_background(&follow_up));
    assert_eq!(orchestrator.state().unwrap().scheduled_rows(), [cached_row]);
    assert!(orchestrator.background_refreshing());

    orchestrator.apply_response(
        &storage,
        ClientResponse::ListTasks {
            request_id: 2,
            requested_date: "2026-09-12".to_owned(),
            result: Err(ServerFailure::Transport("offline".to_owned())),
        },
    );
    assert_eq!(orchestrator.state().unwrap().scheduled_rows().len(), 1);
    assert!(orchestrator.refresh_failed());

    assert!(matches!(
        orchestrator.action(&storage, 1_000, ComponentAction::RetryRefresh),
        ClientEffect::Bootstrap { request_id: 4 }
    ));
    let list_effect = orchestrator.apply_response(
        &storage,
        ClientResponse::Bootstrap {
            request_id: 4,
            result: Ok(ServerSnapshot {
                start_of_day_minutes: 360,
                observed_at_epoch_ms: 1_789_200_000_000,
                logical_date: "2026-09-11".to_owned(),
                buffer_seconds: 20,
            }),
        },
    );
    assert!(matches!(
        list_effect,
        ClientEffect::ListTasks { request_id: 5, .. }
    ));
    let refreshed_row = ScheduledTaskRow {
        task: task(COMPLETE_ID).into(),
        display_task_name: None,
        advanceable_days: 0,
        occurrence: crate::ScheduleOccurrence::Actual {
            task_id: COMPLETE_ID.to_owned(),
        },
        schedule_start_epoch_ms: 1_789_300_000_000,
        schedule_end_epoch_ms: 1_789_300_600_000,
        deadline_epoch_ms: None,
        deadline_label: "____/__/__".to_owned(),
        misses_deadline: false,
        task_display_kind: crate::TaskDisplayKind::NonRepetitive,
        deadline_display_kind: crate::DeadlineDisplayKind::None,
        is_leaf: true,
        defer_plan: None,
    };
    orchestrator.apply_response(
        &storage,
        ClientResponse::ListTasks {
            request_id: 5,
            requested_date: "2026-09-12".to_owned(),
            result: Ok(WebSuccess {
                snapshot: ServerSnapshot {
                    start_of_day_minutes: 360,
                    observed_at_epoch_ms: 1_789_300_000_000,
                    logical_date: "2026-09-12".to_owned(),
                    buffer_seconds: 20,
                },
                data: vec![refreshed_row.clone()],
            }),
        },
    );
    assert_eq!(
        orchestrator.state().unwrap().scheduled_rows(),
        std::slice::from_ref(&refreshed_row)
    );
    assert!(orchestrator.state().unwrap().has_scheduled_list());
    let warnings = orchestrator.state().unwrap().all_storage_warnings();
    assert!(warnings.is_empty(), "{warnings:?}");
    assert!(!orchestrator.background_refreshing());
    assert!(!orchestrator.server_actions_blocked());

    let mut restored = ComponentOrchestrator::new();
    restored.mount(&storage, 1_789_300_100_000);
    assert_eq!(restored.state().unwrap().scheduled_rows(), [refreshed_row]);
}

#[test]
fn 古いview_stateを破棄した後はbootstrapの現在論理日を新規取得する() {
    let storage = MemoryStorage::default();
    storage
        .set(
            "schronu_web.view_state.v1",
            r#"{"version":1,"snapshot":{"observed_at_epoch_ms":1789000000000,"logical_date":"2026-09-09","buffer_seconds":0},"list":null,"active_tab":"list","task_name_filter":"","date_input_text":""}"#,
        )
        .unwrap();
    let mut orchestrator = ComponentOrchestrator::new();
    assert_eq!(
        orchestrator.mount(&storage, 1_789_000_100_000),
        ClientEffect::Bootstrap { request_id: 1 }
    );

    let follow_up = orchestrator.apply_response(
        &storage,
        ClientResponse::Bootstrap {
            request_id: 1,
            result: Ok(ServerSnapshot {
                start_of_day_minutes: 360,
                observed_at_epoch_ms: 1_789_100_000_000,
                logical_date: "2026-09-10".to_owned(),
                buffer_seconds: 30,
            }),
        },
    );

    assert!(matches!(
        follow_up,
        ClientEffect::ListTasks { request, .. }
            if request.logical_date == "2026-09-10"
    ));
}

#[test]
fn bootstrap失敗でも前回一覧を維持し再試行を提供する() {
    let storage = MemoryStorage::default();
    let mut orchestrator = ComponentOrchestrator::new();
    orchestrator.mount(&storage, 1_000);
    orchestrator.apply_response(
        &storage,
        ClientResponse::Bootstrap {
            request_id: 1,
            result: Err(ServerFailure::Transport("offline".to_owned())),
        },
    );

    assert!(orchestrator.refresh_failed());
    assert!(matches!(
        orchestrator.action(&storage, 2_000, ComponentAction::RetryRefresh),
        ClientEffect::Bootstrap { request_id: 3 }
    ));
    assert!(orchestrator.background_refreshing());
}

#[test]
fn background再試行は一度だけ発行し古いresponseで完了しない() {
    let storage = MemoryStorage::default();
    let mut orchestrator = ComponentOrchestrator::new();
    orchestrator.mount(&storage, 1_000);
    orchestrator.apply_response(
        &storage,
        ClientResponse::Bootstrap {
            request_id: 1,
            result: Err(ServerFailure::Transport("offline".to_owned())),
        },
    );

    assert!(matches!(
        orchestrator.action(&storage, 2_000, ComponentAction::RetryRefresh),
        ClientEffect::Bootstrap { request_id: 3 }
    ));
    assert_eq!(
        orchestrator.action(&storage, 2_001, ComponentAction::RetryRefresh),
        ClientEffect::None
    );
    orchestrator.apply_response(
        &storage,
        ClientResponse::Bootstrap {
            request_id: 1,
            result: Ok(snapshot(2_000)),
        },
    );
    assert!(orchestrator.background_refreshing());
    assert!(orchestrator.server_actions_blocked());

    orchestrator.apply_response(
        &storage,
        ClientResponse::Bootstrap {
            request_id: 3,
            result: Ok(snapshot(2_001)),
        },
    );
    assert!(!orchestrator.background_refreshing());
    assert!(!orchestrator.server_actions_blocked());
}

#[test]
fn native_ssrはbrowser_storageへ触れず非blockingな復元shellを描画する() {
    let mut dom = VirtualDom::new(app);
    dom.rebuild_in_place();
    let html = dioxus::ssr::render(&dom);

    assert!(!html.contains("Schronu"), "{html}");
    assert!(html.contains("画面を復元しています…"), "{html}");
    assert!(html.contains("role=\"status\""), "{html}");
    assert!(html.contains("id=\"schronu-web-ready\""), "{html}");
    assert!(!html.contains("通信中…"), "{html}");
    assert!(!html.contains("loading-overlay"), "{html}");
    assert!(!html.contains("loading-spinner"), "{html}");
    assert!(
        html.contains("class=\"task-copy-notice\" role=\"status\" aria-live=\"polite\""),
        "{html}"
    );
    assert!(!html.contains("aria-busy=\"true\""), "{html}");
    assert!(!html.contains("id=\"schronu-web-loading\""), "{html}");
    assert!(!html.contains("inert"), "{html}");
    assert!(!html.contains("schronu-buffer-ready"), "{html}");
    assert!(!html.contains("schronu 今"), "{html}");
    assert!(!html.contains(">更新<"), "{html}");
}

fn ready_buffer() -> Element {
    rsx! {
        InteractiveShell { blocked: false,
            BufferPanel { value: Some(3_661), mode: TimeDisplayMode::Sleep }
        }
    }
}

#[test]
fn bufferは基準睡眠時間を加えた睡眠時間としてready_shellへ表示する() {
    let mut ready_dom = VirtualDom::new(ready_buffer);
    ready_dom.rebuild_in_place();
    let ready_html = dioxus::ssr::render(&ready_dom);
    assert!(
        ready_html.contains("id=\"schronu-web-ready\""),
        "{ready_html}"
    );
    assert!(
        ready_html.contains("id=\"schronu-buffer-ready\""),
        "{ready_html}"
    );
    assert!(
        ready_html.contains("aria-label=\"睡眠時間\""),
        "{ready_html}"
    );
    assert!(ready_html.contains(">睡眠時間<"), "{ready_html}");
    assert!(!ready_html.contains("基準より"), "{ready_html}");
    assert!(ready_html.contains("08:01:01"), "{ready_html}");
    assert!(!ready_html.contains("is-negative"), "{ready_html}");
}

fn negative_buffer() -> Element {
    rsx! { BufferPanel { value: Some(-60), mode: TimeDisplayMode::Sleep } }
}

fn exhausted_sleep_buffer() -> Element {
    rsx! { BufferPanel { value: Some(-(7 * 60 * 60)), mode: TimeDisplayMode::Sleep } }
}

fn negative_sleep_buffer() -> Element {
    rsx! { BufferPanel { value: Some(-(7 * 60 * 60) - 1), mode: TimeDisplayMode::Sleep } }
}

fn unavailable_buffer() -> Element {
    rsx! { BufferPanel { value: None, mode: TimeDisplayMode::Sleep } }
}

#[test]
fn 負のbufferは睡眠時間が正でも赤色にする() {
    let mut dom = VirtualDom::new(negative_buffer);
    dom.rebuild_in_place();
    let html = dioxus::ssr::render(&dom);

    assert!(html.contains("06:59:00"), "{html}");
    assert!(html.contains("buffer-value is-negative"), "{html}");
    assert!(
        html.contains("aria-label=\"睡眠時間 06:59:00、基準より00:01:00不足\""),
        "{html}"
    );
    assert!(html.contains(">睡眠時間<"), "{html}");
}

#[test]
fn bufferが基準睡眠時間と同じ負値なら睡眠時間を0にする() {
    let mut dom = VirtualDom::new(exhausted_sleep_buffer);
    dom.rebuild_in_place();
    let html = dioxus::ssr::render(&dom);

    assert!(html.contains("00:00:00"), "{html}");
    assert!(html.contains("buffer-value is-negative"), "{html}");
    assert!(
        html.contains("aria-label=\"睡眠時間 00:00:00、基準より07:00:00不足\""),
        "{html}"
    );
}

#[test]
fn bufferが基準睡眠時間を超えて不足したら負の睡眠時間を表示する() {
    let mut dom = VirtualDom::new(negative_sleep_buffer);
    dom.rebuild_in_place();
    let html = dioxus::ssr::render(&dom);

    assert!(html.contains("-00:00:01"), "{html}");
    assert!(html.contains("buffer-value is-negative"), "{html}");
    assert!(
        html.contains("aria-label=\"睡眠時間 -00:00:01、基準より07:00:01不足\""),
        "{html}"
    );
}

#[test]
fn 未取得bufferも睡眠時間labelを表示する() {
    let mut dom = VirtualDom::new(unavailable_buffer);
    dom.rebuild_in_place();
    let html = dioxus::ssr::render(&dom);

    assert!(html.contains("aria-label=\"睡眠時間\""), "{html}");
    assert!(html.contains(">睡眠時間<"), "{html}");
    assert!(html.contains(">未取得<"), "{html}");
    assert!(!html.contains("基準より"), "{html}");
}

fn ready_buffer_during_follow_up_load() -> Element {
    rsx! {
        InteractiveShell { blocked: true,
            BufferPanel { value: Some(60), mode: TimeDisplayMode::Sleep }
        }
        LoadingOverlay {}
    }
}

#[test]
fn 初回取得後の通常通信中は確定済みbufferを維持する() {
    let mut dom = VirtualDom::new(ready_buffer_during_follow_up_load);
    dom.rebuild_in_place();
    let html = dioxus::ssr::render(&dom);

    assert!(html.contains("id=\"schronu-web-ready\""), "{html}");
    assert!(html.contains("id=\"schronu-buffer-ready\""), "{html}");
    assert!(html.contains("07:01:00"), "{html}");
    assert!(html.contains("loading-overlay"), "{html}");
}

#[test]
fn 共通chromeはsessionだけに表示する() {
    fn chrome_root(active_tab: ActiveTab) -> Element {
        rsx! {
            SessionChrome { active_tab,
                aside { class: "carry-lock-bar", "lock" }
                section { class: "buffer-panel", "buffer" }
            }
        }
    }

    for (active_tab, visible) in [
        (ActiveTab::Session, true),
        (ActiveTab::List, false),
        (ActiveTab::Create, false),
    ] {
        let mut dom = VirtualDom::new_with_props(chrome_root, active_tab);
        dom.rebuild_in_place();
        let html = dioxus::ssr::render(&dom);
        assert_eq!(html.contains("carry-lock-bar"), visible, "{html}");
        assert_eq!(html.contains("buffer-panel"), visible, "{html}");
    }
}

fn interactive_shell_transition() -> Element {
    let mut blocked = use_signal(|| true);
    rsx! {
        InteractiveShell { blocked: blocked(),
            button { onclick: move |_| blocked.set(false), "response受理" }
        }
    }
}

#[test]
fn 通信完了時は製品mainからinert属性自体を除去する() {
    let mut dom = VirtualDom::new(interactive_shell_transition);
    let click_ids = rebuild_with_click_listeners(&mut dom);
    assert_eq!(click_ids.len(), 1);
    assert!(dioxus::ssr::render(&dom).contains(" inert"));

    dispatch_click(&dom, click_ids[0]);
    let mutations = dom.render_immediate_to_vec().edits;

    assert!(
        mutations.iter().any(|mutation| matches!(
            mutation,
            Mutation::SetAttribute {
                name: "inert",
                value: AttributeValue::None,
                ..
            }
        )),
        "{mutations:?}"
    );
    assert!(!dioxus::ssr::render(&dom).contains(" inert"));
}

#[test]
fn 製品orchestratorは全server_effectの完了まで通信中を保持する() {
    let mut orchestrator = ComponentOrchestrator::new();

    assert!(!orchestrator.server_effect_in_flight());
    orchestrator.begin_server_effect();
    assert!(orchestrator.server_effect_in_flight());
    orchestrator.begin_server_effect();
    orchestrator.finish_server_effect();
    assert!(orchestrator.server_effect_in_flight());
    orchestrator.finish_server_effect();
    assert!(!orchestrator.server_effect_in_flight());
}

#[test]
fn 製品orchestratorはmountを一度に制限しresponseとtickを同じstateへ適用する() {
    let storage = MemoryStorage::default();
    let mut orchestrator = ComponentOrchestrator::new();

    let first = orchestrator.mount(&storage, 1_000);
    assert!(matches!(first, ClientEffect::Bootstrap { request_id: 1 }));
    assert_eq!(orchestrator.mount(&storage, 2_000), ClientEffect::None);

    orchestrator.apply_response(
        &storage,
        ClientResponse::Bootstrap {
            request_id: 1,
            result: Ok(ServerSnapshot {
                start_of_day_minutes: 360,
                observed_at_epoch_ms: 1_000,
                logical_date: "2026-09-05".to_owned(),
                buffer_seconds: 60,
            }),
        },
    );
    assert_eq!(
        orchestrator
            .state()
            .unwrap()
            .snapshot()
            .unwrap()
            .buffer_seconds,
        60
    );
    assert_eq!(
        orchestrator.action(
            &storage,
            3_000,
            ComponentAction::Tick {
                wall_now_epoch_ms: 3_000,
            }
        ),
        ClientEffect::None
    );
    assert_eq!(orchestrator.state().unwrap().tick_now_epoch_ms(), 3_000);
}

#[test]
fn 最後のsessionを即時削除した時だけsessionから一覧tabへ移る() {
    let storage = MemoryStorage::default();
    let mut orchestrator = mounted_orchestrator(&storage);
    add_session(&mut orchestrator, &storage, RECORD_ID);
    add_session(&mut orchestrator, &storage, COMPLETE_ID);

    assert!(matches!(
        orchestrator.action(
            &storage,
            2_000,
            ComponentAction::DiscardSession(RECORD_ID.to_owned()),
        ),
        ClientEffect::ListTasks { .. }
    ));
    assert_eq!(
        orchestrator.state().unwrap().active_tab(),
        ActiveTab::Session,
        "sessionが残る場合は遷移しない"
    );

    assert!(matches!(
        orchestrator.action(
            &storage,
            2_001,
            ComponentAction::DiscardSession(COMPLETE_ID.to_owned()),
        ),
        ClientEffect::ListTasks { .. }
    ));
    assert_eq!(orchestrator.state().unwrap().active_tab(), ActiveTab::List);

    let other_storage = MemoryStorage::default();
    let mut other = mounted_orchestrator(&other_storage);
    add_session(&mut other, &other_storage, RECORD_ID);
    other.action(
        &other_storage,
        2_000,
        ComponentAction::SwitchTab(ActiveTab::Create),
    );
    other.action(
        &other_storage,
        2_001,
        ComponentAction::DiscardSession(RECORD_ID.to_owned()),
    );
    assert_eq!(other.state().unwrap().active_tab(), ActiveTab::Create);
}

#[test]
fn server応答で最後のsessionが消えた時だけ一覧tabへ移る() {
    let multiple_storage = MemoryStorage::default();
    let mut multiple = mounted_orchestrator(&multiple_storage);
    add_session(&mut multiple, &multiple_storage, RECORD_ID);
    add_session(&mut multiple, &multiple_storage, COMPLETE_ID);
    let request_id = mutation_request_id(&multiple.action(
        &multiple_storage,
        2_000,
        ComponentAction::RecordSession(RECORD_ID.to_owned()),
    ));
    assert!(matches!(
        multiple.apply_response(
            &multiple_storage,
            ClientResponse::RecordSession {
                request_id,
                result: Ok(WebSuccess {
                    snapshot: snapshot(2_000),
                    data: RecordSessionResult {
                        actual_work_seconds: 1,
                    },
                }),
            },
        ),
        ClientEffect::ListTasks { .. }
    ));
    assert_eq!(multiple.state().unwrap().sessions().len(), 1);
    assert_eq!(multiple.state().unwrap().active_tab(), ActiveTab::Session);

    for complete in [false, true] {
        let storage = MemoryStorage::default();
        let mut orchestrator = mounted_orchestrator(&storage);
        add_session(&mut orchestrator, &storage, RECORD_ID);
        let effect = orchestrator.action(
            &storage,
            2_000,
            if complete {
                ComponentAction::CompleteSession(RECORD_ID.to_owned())
            } else {
                ComponentAction::RecordSession(RECORD_ID.to_owned())
            },
        );
        let request_id = mutation_request_id(&effect);
        let response = if complete {
            ClientResponse::CompleteSession {
                request_id,
                result: Ok(crate::WebSuccess {
                    snapshot: snapshot(2_000),
                    data: None,
                }),
            }
        } else {
            ClientResponse::RecordSession {
                request_id,
                result: Ok(WebSuccess {
                    snapshot: snapshot(2_000),
                    data: RecordSessionResult {
                        actual_work_seconds: 1,
                    },
                }),
            }
        };

        assert!(matches!(
            orchestrator.apply_response(&storage, response),
            ClientEffect::ListTasks { .. }
        ));
        assert!(orchestrator.state().unwrap().sessions().is_empty());
        assert_eq!(orchestrator.state().unwrap().active_tab(), ActiveTab::List);
    }
}

#[test]
fn 一時許可中のauto_sessionで最初のsessionが追加されると即時再ロックする() {
    let storage = MemoryStorage::default();
    let mut orchestrator = mounted_orchestrator(&storage);
    orchestrator.action(&storage, 1_000, ComponentAction::EnableCarryLock);
    orchestrator.action(&storage, 2_000, ComponentAction::ArmCarryLock);
    let request_id = match orchestrator.action(&storage, 2_001, ComponentAction::AutoSession) {
        ClientEffect::AutoSession { request_id, .. } => request_id,
        effect => panic!("auto_session effectを期待しました: {effect:?}"),
    };

    assert!(matches!(
        orchestrator.apply_response(
            &storage,
            ClientResponse::AutoSession {
                request_id,
                result: Ok(WebSuccess {
                    snapshot: snapshot(2_001),
                    data: Some(task(RECORD_ID)),
                }),
            },
        ),
        ClientEffect::LoadBand { .. }
    ));

    let state = orchestrator.state().unwrap();
    assert_eq!(state.sessions().len(), 1);
    assert_eq!(
        state.carry_lock_mode(),
        crate::client::carry_lock::CarryLockMode::Locked
    );
}

#[test]
fn auto_sessionが追加しない応答では一時許可を維持する() {
    for result in [
        Ok(WebSuccess {
            snapshot: snapshot(2_001),
            data: None,
        }),
        Err(ServerFailure::Transport("切断".to_owned())),
    ] {
        let storage = MemoryStorage::default();
        let mut orchestrator = mounted_orchestrator(&storage);
        orchestrator.action(&storage, 1_000, ComponentAction::EnableCarryLock);
        orchestrator.action(&storage, 2_000, ComponentAction::ArmCarryLock);
        let request_id = match orchestrator.action(&storage, 2_001, ComponentAction::AutoSession) {
            ClientEffect::AutoSession { request_id, .. } => request_id,
            effect => panic!("auto_session effectを期待しました: {effect:?}"),
        };

        orchestrator.apply_response(&storage, ClientResponse::AutoSession { request_id, result });

        let state = orchestrator.state().unwrap();
        assert!(state.sessions().is_empty());
        assert_eq!(
            state.carry_lock_mode(),
            crate::client::carry_lock::CarryLockMode::ArmedUntil(17_001)
        );
    }
}

#[test]
fn auto_sessionのtaskあり応答でも0件から1件以外では一時許可を維持する() {
    for existing_task_id in [RECORD_ID, COMPLETE_ID] {
        let storage = MemoryStorage::default();
        let mut orchestrator = mounted_orchestrator(&storage);
        add_session(&mut orchestrator, &storage, RECORD_ID);
        orchestrator.action(&storage, 1_600, ComponentAction::EnableCarryLock);
        orchestrator.action(&storage, 2_000, ComponentAction::ArmCarryLock);
        let request_id = match orchestrator.action(&storage, 2_001, ComponentAction::AutoSession) {
            ClientEffect::AutoSession { request_id, .. } => request_id,
            effect => panic!("auto_session effectを期待しました: {effect:?}"),
        };

        orchestrator.apply_response(
            &storage,
            ClientResponse::AutoSession {
                request_id,
                result: Ok(WebSuccess {
                    snapshot: snapshot(2_001),
                    data: Some(task(existing_task_id)),
                }),
            },
        );

        let state = orchestrator.state().unwrap();
        let expected_session_count = if existing_task_id == RECORD_ID { 1 } else { 2 };
        assert_eq!(state.sessions().len(), expected_session_count);
        assert_eq!(
            state.carry_lock_mode(),
            crate::client::carry_lock::CarryLockMode::ArmedUntil(17_001)
        );
    }

    let failing_storage = MemoryStorage::failing_writes();
    let mut failing = mounted_orchestrator(&failing_storage);
    failing.action(&failing_storage, 1_000, ComponentAction::EnableCarryLock);
    failing.action(&failing_storage, 2_000, ComponentAction::ArmCarryLock);
    let request_id = match failing.action(&failing_storage, 2_001, ComponentAction::AutoSession) {
        ClientEffect::AutoSession { request_id, .. } => request_id,
        effect => panic!("auto_session effectを期待しました: {effect:?}"),
    };

    failing.apply_response(
        &failing_storage,
        ClientResponse::AutoSession {
            request_id,
            result: Ok(WebSuccess {
                snapshot: snapshot(2_001),
                data: Some(task(RECORD_ID)),
            }),
        },
    );

    let state = failing.state().unwrap();
    assert!(state.sessions().is_empty());
    assert_eq!(
        state.carry_lock_mode(),
        crate::client::carry_lock::CarryLockMode::ArmedUntil(17_001)
    );
}

#[test]
fn session削除失敗と他tabでは一覧へ強制遷移しない() {
    let failure_storage = MemoryStorage::default();
    let mut failure = mounted_orchestrator(&failure_storage);
    add_session(&mut failure, &failure_storage, RECORD_ID);
    let request_id = mutation_request_id(&failure.action(
        &failure_storage,
        2_000,
        ComponentAction::RecordSession(RECORD_ID.to_owned()),
    ));
    assert_eq!(
        failure.apply_response(
            &failure_storage,
            ClientResponse::RecordSession {
                request_id,
                result: Err(ServerFailure::Transport("切断".to_owned())),
            },
        ),
        ClientEffect::None
    );
    assert_eq!(failure.state().unwrap().active_tab(), ActiveTab::Session);
    assert_eq!(failure.state().unwrap().sessions().len(), 1);

    let storage_failure = MemoryStorage::default();
    let mut blocked = mounted_orchestrator(&storage_failure);
    add_session(&mut blocked, &storage_failure, RECORD_ID);
    let request_id = mutation_request_id(&blocked.action(
        &storage_failure,
        2_000,
        ComponentAction::RecordSession(RECORD_ID.to_owned()),
    ));
    storage_failure.set_fail_writes(true);
    assert!(matches!(
        blocked.apply_response(
            &storage_failure,
            ClientResponse::RecordSession {
                request_id,
                result: Ok(WebSuccess {
                    snapshot: snapshot(2_000),
                    data: RecordSessionResult {
                        actual_work_seconds: 1,
                    },
                }),
            },
        ),
        ClientEffect::ListTasks { .. }
    ));
    assert_eq!(blocked.state().unwrap().active_tab(), ActiveTab::Session);
    assert_eq!(blocked.state().unwrap().sessions().len(), 1);

    storage_failure.set_fail_writes(false);
    assert!(matches!(
        blocked.action(
            &storage_failure,
            2_001,
            ComponentAction::ConfirmRepositoryChecked,
        ),
        ClientEffect::ListTasks { request, .. } if request.logical_date == "2026-09-05"
    ));
    assert!(blocked.state().unwrap().sessions().is_empty());
    assert_eq!(blocked.state().unwrap().active_tab(), ActiveTab::List);

    let conflict_storage = MemoryStorage::default();
    let mut conflict = mounted_orchestrator(&conflict_storage);
    add_session(&mut conflict, &conflict_storage, COMPLETE_ID);
    let request_id = mutation_request_id(&conflict.action(
        &conflict_storage,
        2_000,
        ComponentAction::CompleteSession(COMPLETE_ID.to_owned()),
    ));
    assert_eq!(
        conflict.apply_response(
            &conflict_storage,
            ClientResponse::CompleteSession {
                request_id,
                result: Err(ServerFailure::Operation(WebError {
                    code: web_error_codes::ACTUAL_WORK_CONFLICT.to_owned(),
                    message: "競合".to_owned(),
                    retry_advice: RetryAdvice::ManualCheck,
                    current_actual_work_seconds: Some(1),
                })),
            },
        ),
        ClientEffect::None
    );
    assert_eq!(conflict.state().unwrap().active_tab(), ActiveTab::Session);
    assert_eq!(conflict.state().unwrap().sessions().len(), 1);
    assert_eq!(
        conflict.action(
            &conflict_storage,
            2_500,
            ComponentAction::ResumeCompletionConflict(COMPLETE_ID.to_owned()),
        ),
        ClientEffect::None
    );
    assert_eq!(conflict.state().unwrap().active_tab(), ActiveTab::Session);
    assert_eq!(conflict.state().unwrap().sessions().len(), 1);

    let other_storage = MemoryStorage::default();
    let mut other = mounted_orchestrator(&other_storage);
    add_session(&mut other, &other_storage, COMPLETE_ID);
    let request_id = mutation_request_id(&other.action(
        &other_storage,
        2_000,
        ComponentAction::CompleteSession(COMPLETE_ID.to_owned()),
    ));
    other.action(
        &other_storage,
        2_001,
        ComponentAction::SwitchTab(ActiveTab::Create),
    );
    assert!(matches!(
        other.apply_response(
            &other_storage,
            ClientResponse::CompleteSession {
                request_id,
                result: Ok(crate::WebSuccess {
                    snapshot: snapshot(2_000),
                    data: None
                }),
            },
        ),
        ClientEffect::ListTasks { .. }
    ));
    assert!(other.state().unwrap().sessions().is_empty());
    assert_eq!(other.state().unwrap().active_tab(), ActiveTab::Create);
}

fn mounted_orchestrator(storage: &MemoryStorage) -> ComponentOrchestrator {
    let mut orchestrator = ComponentOrchestrator::new();
    assert!(matches!(
        orchestrator.mount(storage, 1_000),
        ClientEffect::Bootstrap { request_id: 1 }
    ));
    orchestrator.apply_response(
        storage,
        ClientResponse::Bootstrap {
            request_id: 1,
            result: Ok(snapshot(1_000)),
        },
    );
    orchestrator
}

fn add_session(orchestrator: &mut ComponentOrchestrator, storage: &MemoryStorage, task_id: &str) {
    assert_eq!(
        orchestrator.action(
            storage,
            1_500,
            ComponentAction::AddSession {
                task: task(task_id),
                is_leaf: true,
            },
        ),
        ClientEffect::None
    );
}

fn mutation_request_id(effect: &ClientEffect) -> u64 {
    match effect {
        ClientEffect::RecordSession { request_id, .. }
        | ClientEffect::CompleteSession { request_id, .. } => *request_id,
        effect => panic!("mutation effectを期待しました: {effect:?}"),
    }
}

fn snapshot(observed_at_epoch_ms: i64) -> ServerSnapshot {
    ServerSnapshot {
        start_of_day_minutes: 360,
        observed_at_epoch_ms,
        logical_date: "2026-09-05".to_owned(),
        buffer_seconds: 60,
    }
}

fn task(task_id: &str) -> SessionTask {
    SessionTask {
        estimate_success_percentage: None,
        start_time_epoch_ms: None,
        pending_until_epoch_ms: None,
        task_id: task_id.to_owned(),
        task_name: format!("task {task_id}"),
        estimated_work_seconds: 600,
        actual_work_seconds: 0,
    }
}

const RECORD_ID: &str = "123e4567-e89b-12d3-a456-426614174000";
const COMPLETE_ID: &str = "123e4567-e89b-12d3-a456-426614174001";

#[derive(Default)]
struct MemoryStorage {
    values: RefCell<HashMap<String, String>>,
    fail_reads: bool,
    fail_writes: Cell<bool>,
    fail_carry_lock_reads: bool,
}

impl MemoryStorage {
    fn failing_reads() -> Self {
        Self {
            values: RefCell::new(HashMap::new()),
            fail_reads: true,
            fail_writes: Cell::new(false),
            fail_carry_lock_reads: false,
        }
    }

    fn failing_writes() -> Self {
        Self {
            values: RefCell::new(HashMap::new()),
            fail_reads: false,
            fail_writes: Cell::new(true),
            fail_carry_lock_reads: false,
        }
    }

    #[cfg(feature = "web")]
    fn failing_carry_lock_reads() -> Self {
        Self {
            values: RefCell::new(HashMap::new()),
            fail_reads: false,
            fail_writes: Cell::new(false),
            fail_carry_lock_reads: true,
        }
    }

    fn set_fail_writes(&self, fail_writes: bool) {
        self.fail_writes.set(fail_writes);
    }
}

impl KeyValueStorage for MemoryStorage {
    fn get(&self, key: &str) -> Result<Option<String>, StorageError> {
        if self.fail_reads {
            return Err(StorageError::ReadFailed);
        }
        if key == "schronu_web.carry_lock.v1" && self.fail_carry_lock_reads {
            return Err(StorageError::ReadFailed);
        }
        Ok(self.values.borrow().get(key).cloned())
    }

    fn set(&self, key: &str, value: &str) -> Result<(), StorageError> {
        if self.fail_writes.get() {
            return Err(StorageError::WriteFailed);
        }
        self.values
            .borrow_mut()
            .insert(key.to_owned(), value.to_owned());
        Ok(())
    }
}

#[test]
fn complete_response_starts_parent_at_receipt_and_keeps_session_tab() {
    for record in [true, false] {
        let storage = MemoryStorage::default();
        let mut client = mounted_orchestrator(&storage);
        add_session(&mut client, &storage, RECORD_ID);
        let action = if record {
            ComponentAction::CompleteSession(RECORD_ID.to_owned())
        } else {
            ComponentAction::CompleteSessionWithoutRecording(RECORD_ID.to_owned())
        };
        let request_id = mutation_request_id(&client.action(&storage, 2_000, action));
        assert!(matches!(
            client.apply_response_at(
                &storage,
                ClientResponse::CompleteSession {
                    request_id,
                    result: Ok(WebSuccess {
                        snapshot: snapshot(3_000),
                        data: Some(task(COMPLETE_ID)),
                    }),
                },
                9_123,
            ),
            ClientEffect::ListTasks { .. }
        ));
        let state = client.state().unwrap();
        assert_eq!(state.active_tab(), ActiveTab::Session);
        assert_eq!(state.sessions().len(), 1);
        assert_eq!(state.sessions()[0].task_id, COMPLETE_ID);
        assert_eq!(state.sessions()[0].started_at_epoch_ms, 9_123);
    }
}

#[test]
fn 最後のセッション終了は選択日にかかわらず最新の今日の予定一覧へ戻る() {
    for date in ["2026-09-01", "2026-09-12"] {
        for selection in 0..3 {
            let mode = if selection == 1 {
                crate::client::state::ListMode::Completed
            } else {
                crate::client::state::ListMode::Scheduled
            };
            for operation in 0..4 {
                let storage = MemoryStorage::default();
                let mut client = mounted_orchestrator(&storage);
                client.action(&storage, 1_500, ComponentAction::SwitchListMode(mode));
                client.action(&storage, 1_500, ComponentAction::SelectDate(date.into()));
                if selection == 2 {
                    client.action(&storage, 1_500, ComponentAction::SelectAllTasks);
                }
                client.edit_date_input(&storage, "2026/9/12".into());
                add_session(&mut client, &storage, RECORD_ID);
                let action = match operation {
                    0 => ComponentAction::DiscardSession(RECORD_ID.into()),
                    1 => ComponentAction::RecordSession(RECORD_ID.into()),
                    2 => ComponentAction::CompleteSession(RECORD_ID.into()),
                    _ => ComponentAction::CompleteSessionWithoutRecording(RECORD_ID.into()),
                };
                let effect = client.action(&storage, 2_000, action);
                let expected_day = if operation == 0 {
                    "2026-09-05"
                } else {
                    "2026-09-06"
                };
                let effect = if operation == 0 {
                    effect
                } else {
                    let request_id = mutation_request_id(&effect);
                    let mut snapshot = snapshot(3_000);
                    snapshot.logical_date = expected_day.into();
                    let response = if operation == 1 {
                        ClientResponse::RecordSession {
                            request_id,
                            result: Ok(WebSuccess {
                                snapshot,
                                data: RecordSessionResult {
                                    actual_work_seconds: 1,
                                },
                            }),
                        }
                    } else {
                        ClientResponse::CompleteSession {
                            request_id,
                            result: Ok(WebSuccess {
                                snapshot,
                                data: None,
                            }),
                        }
                    };
                    client.apply_response(&storage, response)
                };
                let ClientEffect::ListTasks {
                    request_id,
                    request,
                } = effect
                else {
                    panic!("予定一覧の取得が必要: {effect:?}");
                };
                assert_eq!(request.logical_date, expected_day);
                let state = client.state().unwrap();
                assert_eq!(state.active_tab(), ActiveTab::List);
                assert_eq!(state.list_mode(), crate::client::state::ListMode::Scheduled);
                assert_eq!(
                    state.list_selection(),
                    crate::client::state::ListSelection::Date
                );
                assert_eq!(state.selected_logical_date(), Some(expected_day));
                assert_eq!(client.date_input().text(), "");
                let response = || ClientResponse::ListTasks {
                    request_id,
                    requested_date: expected_day.into(),
                    result: Ok(WebSuccess {
                        snapshot: ServerSnapshot {
                            start_of_day_minutes: 360,
                            logical_date: expected_day.into(),
                            ..snapshot(4_000)
                        },
                        data: Vec::new(),
                    }),
                };
                assert!(matches!(
                    client.apply_response(&storage, response()),
                    ClientEffect::LoadBand { .. }
                ));
                assert_eq!(
                    client.apply_response(&storage, response()),
                    ClientEffect::None
                );
            }
        }
    }
}

#[test]
fn rho日付選択後は経由画面によらず過去の完了と当日の予定を開く() {
    use crate::client::state::ListMode;
    let storage = MemoryStorage::default();
    let (mut state, _) = initialize_client(&storage, 0);
    state.apply_bootstrap_result(1, Ok(snapshot(1)));
    for (date, expected) in [
        ("2026-09-04", ListMode::Completed),
        ("2026-09-05", ListMode::Scheduled),
    ] {
        reduce_component_action_at(
            &mut state,
            &storage,
            0,
            ComponentAction::SwitchTab(ActiveTab::Load),
        );
        reduce_component_action_at(
            &mut state,
            &storage,
            0,
            ComponentAction::SelectRhoDate(date.parse().unwrap()),
        );
        reduce_component_action_at(
            &mut state,
            &storage,
            0,
            ComponentAction::SwitchTab(ActiveTab::Session),
        );
        let effect = reduce_component_action_at(
            &mut state,
            &storage,
            0,
            ComponentAction::SwitchTab(ActiveTab::List),
        );
        assert_eq!(state.list_mode(), expected);
        assert_eq!(state.selected_logical_date(), Some(date));
        match effect {
            ClientEffect::ListCompletedTasks { request, .. } => {
                assert_eq!(request.logical_date, date)
            }
            ClientEffect::ListTasks { request, .. } => assert_eq!(request.logical_date, date),
            other => panic!("expected list request: {other:?}"),
        }
    }
}

#[test]
fn 背景更新中は日付によるmode変更が必要な一覧再進入だけを拒否する() {
    use crate::client::state::ListMode;
    for date in ["2026-09-04", "2026-09-05"] {
        for mode in [ListMode::Scheduled, ListMode::Completed] {
            let storage = MemoryStorage::default();
            store_view_state(
                &storage,
                &ViewState {
                    selected_logical_date: Some(date.to_owned()),
                    snapshot: snapshot(1),
                    list_mode: mode,
                    list: None,
                    active_tab: ActiveTab::Load,
                    task_name_filter: String::new(),
                    date_input_text: String::new(),
                },
            )
            .unwrap();
            let mut orchestrator = ComponentOrchestrator::new();
            orchestrator.mount(&storage, 2);
            let effect =
                orchestrator.action(&storage, 0, ComponentAction::SwitchTab(ActiveTab::List));
            assert_eq!(effect, ClientEffect::None);
            let target = if date == "2026-09-04" {
                ListMode::Completed
            } else {
                ListMode::Scheduled
            };
            assert_eq!(
                orchestrator.state().unwrap().active_tab(),
                if mode == target {
                    ActiveTab::List
                } else {
                    ActiveTab::Load
                }
            );
            assert_eq!(orchestrator.state().unwrap().list_mode(), mode);
        }
    }
}

#[test]
fn 過去の完了modeから負荷の日付を選ぶと指定日の予定だけを取得する() {
    use crate::client::state::ListMode;
    let storage = MemoryStorage::default();
    let (mut state, _) = initialize_client(&storage, 0);
    state.apply_bootstrap_result(1, Ok(snapshot(1)));
    state.select_logical_date("2026-09-04");
    state.switch_list_mode(ListMode::Completed);
    state.switch_tab(ActiveTab::Load);
    let effect = reduce_component_action_at(
        &mut state,
        &storage,
        0,
        ComponentAction::SelectLoadDate("2026-09-06".to_owned()),
    );
    assert_eq!(state.active_tab(), ActiveTab::List);
    assert_eq!(state.list_mode(), ListMode::Scheduled);
    assert!(
        matches!(effect, ClientEffect::ListTasks { request, .. } if request.logical_date == "2026-09-06")
    );
}
