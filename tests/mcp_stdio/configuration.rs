use super::*;

fn configured_session(storage: &TestStorageDirectory) -> McpSession {
    let child = mcp_command(storage.path())
        .current_dir(&storage.root)
        .env("SCHRONU_CONFIG_PATH", "schronu.yaml")
        .spawn()
        .unwrap();
    let mut session = McpSession::from_child(child);
    session.initialize("configuration");
    session
}

#[test]
fn configuration_reload_updates_busy_path_and_offset_without_restart() {
    let storage = TestStorageDirectory::new();
    let task_id = seed_defer_task(storage.path(), None);
    let date = Local::now().date_naive() + Days::new(2);
    let mut session = configured_session(&storage);
    let call = |session: &mut McpSession| {
        session.call_tool(
            "defer",
            "defer_task",
            json!({
                "task_id": task_id, "pending_until_date": date.to_string(),
            }),
        )
    };
    let initial = call(&mut session);
    assert_eq!(
        initial["result"]["structuredContent"]["pending_until"],
        local_time(date, 6, 0).to_rfc3339()
    );
    fs::write(storage.root.join("replacement.yaml"), busy_time_slots_yaml(|_| "\n      - start_time: '06:00'\n        duration_minutes: 120\n        name: recurring slot\n")).unwrap();
    fs::write(
        &storage.config_path,
        "busy_time_slots_yaml_path: replacement.yaml\nend_of_day_offset_minutes: -1020\n",
    )
    .unwrap();
    // 終端07:00まで空きがないため、別の日へ進めても空きは見つかりません。
    let before = persistent_storage_bytes(storage.path());
    assert_eq!(call(&mut session)["result"]["isError"], true);
    assert_eq!(persistent_storage_bytes(storage.path()), before);
    fs::write(
        &storage.config_path,
        "busy_time_slots_yaml_path: replacement.yaml\nend_of_day_offset_minutes: -120\n",
    )
    .unwrap();
    let changed = call(&mut session);
    assert_eq!(
        changed["result"]["structuredContent"]["pending_until"],
        local_time(date, 8, 0).to_rfc3339()
    );
    fs::write(
        storage.root.join("replacement.yaml"),
        empty_busy_time_slots_yaml(),
    )
    .unwrap();
    let restored = call(&mut session);
    assert_eq!(
        restored["result"]["structuredContent"]["pending_until"],
        local_time(date, 6, 0).to_rfc3339()
    );
    assert_process_succeeded(&session.finish());
}

#[test]
fn configuration_reload_failure_blocks_every_tool_and_recovers_after_repair() {
    let storage = TestStorageDirectory::new();
    let task_id = seed_defer_task(storage.path(), None);
    let (routine_id, _, _) = seed_routine_task(storage.path(), 8, 10);
    let mut session = configured_session(&storage);
    let before = persistent_storage_bytes(storage.path());
    let date = (Local::now().date_naive() + Days::new(2)).to_string();
    let calls = [
        ("get_focus", json!({})),
        ("get_task", json!({"task_id": task_id})),
        ("list_tasks", json!({})),
        ("get_schedule", json!({})),
        ("create_task", json!({"name": "configuration contract"})),
        (
            "breakdown_task",
            json!({"parent_id": task_id, "names": ["configuration child"]}),
        ),
        (
            "update_task",
            json!({"task_id": task_id, "name": "configuration update"}),
        ),
        (
            "defer_task",
            json!({"task_id": task_id, "pending_until_date": date}),
        ),
        ("defer_routine_task", json!({"task_id": routine_id})),
        ("complete_task", json!({"task_id": routine_id})),
        ("fill_leeway", json!({"dist_date": date})),
    ];
    for invalid in [
        Some("unknown: value\n"),
        Some("busy_time_slots_yaml_path: [\n"),
        None,
    ] {
        if let Some(contents) = invalid {
            fs::write(&storage.config_path, contents).unwrap();
        } else {
            fs::remove_file(&storage.config_path).unwrap();
        }
        for (tool, arguments) in &calls {
            let response = session.call_tool(tool, tool, arguments.clone());
            assert_eq!(response["result"]["isError"], true, "{tool}: {response}");
            assert_eq!(
                response["result"]["structuredContent"]["error"]["code"], "configuration_error",
                "{tool}: {response}"
            );
            assert_eq!(persistent_storage_bytes(storage.path()), before);
        }
        fs::write(
            &storage.config_path,
            "busy_time_slots_yaml_path: busy_time_slots.yaml\n",
        )
        .unwrap();
        let response = session.call_tool("repaired", "get_task", json!({"task_id": task_id}));
        assert_eq!(response["result"]["isError"], false);
    }
    assert_process_succeeded(&session.finish());
}

fn seed_fill_plan(storage: &TestStorageDirectory) -> NaiveDate {
    let now = Local::now().with_nanosecond(0).unwrap();
    let date = now.date_naive() + Days::new(2);
    let mut repo = TaskRepository::new(storage.path().to_str().unwrap());
    repo.sync_clock(now).unwrap();
    repo.load().unwrap();
    for (name, pending_date, seconds) in [
        ("target contract", None, 3600),
        ("movable contract", Some(date + Days::new(2)), 1800),
    ] {
        let task = TaskHandle::with_identity(name, Uuid::new_v4(), now).unwrap();
        task.set_start_time(local_time(date, 6, 0)).unwrap();
        task.set_estimated_work_seconds(seconds).unwrap();
        if let Some(pending_date) = pending_date {
            task.set_pending_until(local_time(pending_date, 6, 0))
                .unwrap();
            task.set_orig_status(Status::Pending).unwrap();
        }
        repo.start_new_project(task).unwrap();
    }
    repo.save().unwrap();
    date
}

#[test]
fn configuration_changes_require_fill_reapproval_even_with_identical_moves() {
    for change_busy in [false, true] {
        let storage = TestStorageDirectory::new();
        let date = seed_fill_plan(&storage);
        let mut session = configured_session(&storage);
        let preview = session.call_tool("preview", "fill_leeway", json!({"dist_date": date}));
        let plan = &preview["result"]["structuredContent"];
        assert!(!plan["moves"].as_array().unwrap().is_empty(), "{preview}");
        if change_busy {
            storage.write_busy_time_slots(|_| "\n      - start_time: '06:00'\n        duration_minutes: 60\n        name: recurring slot\n");
        } else {
            fs::write(&storage.config_path, "busy_time_slots_yaml_path: busy_time_slots.yaml\nend_of_day_offset_minutes: -120\n").unwrap();
        }
        let changed = session.call_tool("changed", "fill_leeway", json!({"dist_date": date}));
        let new_plan = &changed["result"]["structuredContent"];
        assert_eq!(new_plan["moves"], plan["moves"]);
        assert_ne!(new_plan["before_seconds"], plan["before_seconds"]);
        let before = persistent_storage_bytes(storage.path());
        let rejected = session.call_tool(
            "stale",
            "fill_leeway",
            json!({"dist_date":date, "approved_plan":plan["plan_id"]}),
        );
        assert_eq!(rejected["result"]["isError"], true, "{rejected}");
        assert_eq!(persistent_storage_bytes(storage.path()), before);
        // コメント・予定名・無関係なCLI表示設定は計算を変えません。
        let contents = fs::read_to_string(&storage.config_path).unwrap();
        fs::write(
            &storage.config_path,
            format!("{contents}calendar_blank_line_weekday: Fri\n# equivalent settings\n"),
        )
        .unwrap();
        if change_busy {
            let yaml = fs::read_to_string(storage.busy_time_slots_path()).unwrap();
            fs::write(
                storage.busy_time_slots_path(),
                yaml.replace("recurring slot", "renamed recurring slot"),
            )
            .unwrap();
        }
        let applied = session.call_tool(
            "approved",
            "fill_leeway",
            json!({"dist_date":date, "approved_plan":new_plan["plan_id"]}),
        );
        assert_eq!(
            applied["result"]["structuredContent"]["applied"], true,
            "{applied}"
        );
        assert_process_succeeded(&session.finish());
    }
}

#[test]
fn busy_configuration_failures_block_related_mutations_but_allow_reads() {
    let storage = TestStorageDirectory::new();
    let task_id = seed_defer_task(storage.path(), None);
    let (routine_id, _, _) = seed_routine_task(storage.path(), 8, 10);
    let date = Local::now().date_naive() + Days::new(2);
    let mut session = configured_session(&storage);
    let before = persistent_storage_bytes(storage.path());
    for invalid in [None, Some("days_of_week: invalid\n")] {
        if let Some(contents) = invalid {
            fs::write(storage.busy_time_slots_path(), contents).unwrap();
        } else {
            fs::remove_file(storage.busy_time_slots_path()).unwrap();
        }
        for (tool, arguments) in [
            (
                "defer_task",
                json!({"task_id": task_id, "pending_until_date": date}),
            ),
            ("defer_routine_task", json!({"task_id": routine_id})),
            ("complete_task", json!({"task_id": routine_id})),
            ("fill_leeway", json!({"dist_date": date})),
        ] {
            let response = session.call_tool(tool, tool, arguments);
            assert_eq!(response["result"]["isError"], true, "{tool}: {response}");
            assert_eq!(
                response["result"]["structuredContent"]["error"]["code"], "configuration_error",
                "{response}"
            );
            assert_eq!(persistent_storage_bytes(storage.path()), before);
        }
        let read = session.call_tool("read", "get_task", json!({"task_id": task_id}));
        assert_eq!(read["result"]["isError"], false);
        fs::write(storage.busy_time_slots_path(), empty_busy_time_slots_yaml()).unwrap();
    }
    assert_process_succeeded(&session.finish());
}
