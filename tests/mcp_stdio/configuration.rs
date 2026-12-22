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
