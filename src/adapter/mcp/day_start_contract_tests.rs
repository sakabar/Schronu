use super::test_support::*;
use crate::application::interface::TaskRepositoryTrait;

#[test]
fn generic_repositoryの予定範囲もtransactionごとの開始設定を使いreload変更に追従する() {
    let storage = McpCacheTestStorage::new();
    let config = storage.path.join("config.yaml");
    let now = Local
        .with_ymd_and_hms(2030, 1, 11, 12, 0, 0)
        .single()
        .unwrap();
    let start = Local
        .with_ymd_and_hms(2030, 1, 12, 3, 0, 0)
        .single()
        .unwrap();
    let task = TaskHandle::with_identity("configured range contract", Uuid::new_v4(), now).unwrap();
    task.set_start_time(start).unwrap();
    task.set_pending_until(start).unwrap();
    task.set_orig_status(Status::Pending).unwrap();
    let repository = RecordingRepository::new(vec![task]);
    let saves = repository.save_count.clone();
    fs::write(
        &config,
        "start_of_day_time: '01:00'\nend_of_day_offset_minutes: -360\n",
    )
    .unwrap();
    let mut server = initialized_server(repository)
        .with_config_path(Some(config.clone().into_os_string()))
        .unwrap();
    for (hour, expected) in [(1, 1), (6, 0), (1, 1)] {
        fs::write(
            &config,
            format!("start_of_day_time: '{hour:02}:00'\nend_of_day_offset_minutes: -360\n"),
        )
        .unwrap();
        let response = run_tool_at(
            &mut server,
            now,
            tool_call_request("range", "get_schedule", json!({"from":"2030-01-12"})),
        );
        assert_eq!(response["result"]["isError"], false, "{response}");
        assert_eq!(
            response["result"]["structuredContent"]["schedule"]
                .as_array()
                .unwrap()
                .len(),
            expected
        );
        assert_eq!(
            server
                .repository
                .logical_date_time_policy()
                .start_of_day_time()
                .format("%H:%M")
                .to_string(),
            "06:00"
        );
    }
    assert_eq!(saves.get(), 0);
}

#[test]
fn 開始設定変更は同じ移動内容でもfill_leeway承認を失効させ保存しない() {
    let now = Local
        .with_ymd_and_hms(2030, 1, 11, 12, 0, 0)
        .single()
        .unwrap();
    let target = Local
        .with_ymd_and_hms(2030, 1, 12, 9, 0, 0)
        .single()
        .unwrap();
    let source = target + Duration::days(3);
    let anchor = TaskHandle::with_identity("fill target contract", Uuid::new_v4(), now).unwrap();
    anchor.set_start_time(target).unwrap();
    anchor.set_pending_until(target).unwrap();
    anchor.set_orig_status(Status::Pending).unwrap();
    let candidate =
        TaskHandle::with_identity("fill candidate contract", Uuid::new_v4(), now).unwrap();
    candidate.set_start_time(target).unwrap();
    candidate.set_pending_until(source).unwrap();
    candidate.set_orig_status(Status::Pending).unwrap();
    candidate.set_priority(10).unwrap();
    let repository = RecordingRepository::new(vec![anchor, candidate.clone()]);
    let saves = repository.save_count.clone();
    let mut server = initialized_server(repository);
    let args = json!({"dist_date":target.date_naive()});
    let before = run_tool_at(
        &mut server,
        now,
        tool_call_request("preview", "fill_leeway", args.clone()),
    );
    assert_eq!(before["result"]["isError"], false, "{before}");
    let before = &before["result"]["structuredContent"];
    assert!(!before["moves"].as_array().unwrap().is_empty());
    server.availability.policy =
        crate::entity::datetime::LogicalDateTimePolicy::with_start_of_day_time(
            chrono::NaiveTime::from_hms_opt(1, 0, 0).unwrap(),
            30,
        );
    let after = run_tool_at(
        &mut server,
        now,
        tool_call_request("preview-new", "fill_leeway", args.clone()),
    );
    assert_eq!(after["result"]["isError"], false, "{after}");
    let after = &after["result"]["structuredContent"];
    assert_eq!(before["moves"], after["moves"]);
    assert_ne!(before["plan_id"], after["plan_id"]);
    let mut approved = args;
    approved["approved_plan"] = before["plan_id"].clone();
    let response = run_tool_at(
        &mut server,
        now,
        tool_call_request("apply", "fill_leeway", approved),
    );
    assert_eq!(response["result"]["isError"], true, "{response}");
    assert_eq!(candidate.get_pending_until().unwrap(), source);
    assert_eq!(saves.get(), 0);
}
