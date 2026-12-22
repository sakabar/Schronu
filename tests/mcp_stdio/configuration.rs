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
