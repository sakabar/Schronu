use super::test_support::*;
use super::DeferAvailability;
use crate::adapter::gateway::schronu_config::SchronuConfig;
use crate::entity::task::TaskAttr;
use crate::test_support::weekly_busy_time_slots_yaml;
use chrono::NaiveTime;

#[test]
fn repetition_pending_mcp_persists_the_configured_first_free_time() {
    let fixture = McpCacheTestStorage::new();
    let now = fixed_now();
    let source = new_task_handle("recurrence source").unwrap();
    source.set_repetition_interval_days_opt(Some(7)).unwrap();
    source
        .set_repetition_start_time_opt(Some(NaiveTime::from_hms_opt(9, 0, 0).unwrap()))
        .unwrap();
    source
        .set_repetition_deadline_time_opt(Some(NaiveTime::from_hms_opt(18, 0, 0).unwrap()))
        .unwrap();
    let current = source.create_as_last_child(new_task_attr("current occurrence"));
    current
        .set_deadline_time_opt(Some(now + Duration::hours(6)))
        .unwrap();
    let current_id = current.get_id().unwrap();
    let source_id = source.get_id().unwrap();
    let mut repository = TaskRepository::new(fixture.path.to_str().unwrap());
    repository.sync_clock(now).unwrap();
    repository.start_new_project(source).unwrap();
    repository.save().unwrap();
    let path = fixture.path.join("busy.yaml");
    fs::write(&path, weekly_busy_time_slots_yaml(|_| &[("06:00", 90)])).unwrap();
    let mut server = initialized_server(repository);
    server.availability = DeferAvailability::from_config(
        SchronuConfig {
            busy_time_slots_yaml_path: path,
            ..SchronuConfig::default()
        },
        true,
    );

    let response = run_tool_at(
        &mut server,
        now,
        tool_call_request(
            "complete",
            "complete_task",
            json!({
                "task_id": current_id.to_string()
            }),
        ),
    );

    assert_eq!(response["result"]["isError"], false, "{response}");
    let mut repository = TaskRepository::new(fixture.path.to_str().unwrap());
    repository.reload_if_changed(now).unwrap();
    let source = repository.get_by_id(source_id).unwrap().unwrap();
    let next_id = Uuid::parse_str(
        response["result"]["structuredContent"]["next_repetition_task_id"]
            .as_str()
            .unwrap(),
    )
    .unwrap();
    let next = repository.get_by_id(next_id).unwrap().unwrap();
    assert_eq!(source.get_children().unwrap().len(), 2);
    assert_eq!(
        repository
            .get_by_id(current_id)
            .unwrap()
            .unwrap()
            .get_orig_status()
            .unwrap(),
        Status::Done
    );
    assert_eq!(next.get_orig_status().unwrap(), Status::Pending);
    assert_eq!(
        next.get_pending_until().unwrap(),
        Local.with_ymd_and_hms(2026, 8, 18, 7, 30, 0).unwrap()
    );
}

#[test]
fn repetition_pending_mcp_requires_valid_configuration_only_for_recurrence() {
    let fixture = McpCacheTestStorage::new();
    for repeating in [false, true] {
        let now = fixed_now();
        let root = new_task_handle("completion target").unwrap();
        let target = if repeating {
            root.set_repetition_interval_days_opt(Some(7)).unwrap();
            root.create_as_last_child(TaskAttr::with_identity(
                "current occurrence",
                Uuid::new_v4(),
                now,
            ))
        } else {
            root.clone()
        };
        let before = root.snapshot().unwrap();
        let repository = RecordingRepository::new(vec![root.clone()]);
        let save_count = Rc::clone(&repository.save_count);
        let mut server = initialized_server(repository);
        server.availability = DeferAvailability::from_config(
            SchronuConfig {
                busy_time_slots_yaml_path: fixture.path.join("missing.yaml"),
                ..SchronuConfig::default()
            },
            true,
        );

        let response = run_tool_at(
            &mut server,
            now,
            tool_call_request(
                "complete",
                "complete_task",
                json!({
                    "task_id": target.get_id().unwrap().to_string()
                }),
            ),
        );

        assert_eq!(response["result"]["isError"], repeating, "{response}");
        if repeating {
            assert_eq!(
                response["result"]["structuredContent"]["error"]["code"],
                "configuration_error"
            );
            assert_eq!(root.snapshot().unwrap(), before);
            assert_eq!(save_count.get(), 0);
        } else {
            assert_eq!(target.get_orig_status().unwrap(), Status::Done);
            assert_eq!(save_count.get(), 1);
        }
    }
}
