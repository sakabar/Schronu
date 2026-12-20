use super::*;
use crate::adapter::controller::{OfflineOperationDto, OfflineOperationKind};
use chrono::DateTime;

fn operation(
    kind: OfflineOperationKind,
    task_id: Uuid,
    start: DateTime<Local>,
    seconds: i64,
    expected_actual: i64,
) -> OfflineOperationDto {
    OfflineOperationDto {
        operation_id: Uuid::new_v4(),
        task_id,
        kind,
        started_at_epoch_ms: start.timestamp_millis(),
        ended_at_epoch_ms: (start + Duration::seconds(seconds)).timestamp_millis(),
        expected_actual_work_seconds: expected_actual,
        expected_estimated_work_seconds: None,
    }
}

#[test]
fn 保存範囲と分割可否は同じ時点のオンライン一覧と負荷に一致する() {
    let fixture = WebReadServiceFixture::new();
    let now = Local.with_ymd_and_hms(2026, 9, 5, 5, 59, 59).unwrap();
    let (routine, occurrence) = fixture.seed_repetition_task(now);
    let mut service = WebService::new(fixture.storage.clone(), fixture.config());
    let bundle = service.prepare_offline_at(now, &[]).unwrap();
    assert_eq!(bundle.snapshot.logical_date, "2026-09-04");
    assert_eq!(bundle.days.len(), 7);
    assert_eq!(bundle.days.last_key_value().unwrap().0, "2026-09-10");
    assert_eq!(bundle.load.band_days.len(), 14);
    assert_eq!(bundle.load.routine_load.horizon_day_count, 28);
    assert_eq!(bundle.load, service.load_band_at(now).unwrap().data);
    assert!(bundle.splittable_task_ids.contains(&occurrence.to_string()));
    assert!(!bundle.splittable_task_ids.contains(&routine.to_string()));
    assert!(!bundle.handoff_children.contains_key(&routine.to_string()));
    assert_eq!(bundle.rho_days.len(), bundle.days.len());
    for (date, rows) in bundle.days {
        assert_eq!(
            bundle.rho_days[&date.parse::<chrono::NaiveDate>().unwrap()],
            service.rho_history_at(now, date.parse().unwrap()).unwrap()
        );
        assert_eq!(
            rows,
            service
                .list_tasks_at(now, date.parse().unwrap())
                .unwrap()
                .data
        );
    }
}

#[test]
fn 保存した実タスクと計測中タスクのリンクをオンラインと同じ規則で解決する() {
    let fixture = WebReadServiceFixture::new();
    let now = Local.with_ymd_and_hms(2026, 9, 5, 12, 0, 0).unwrap();
    let (parent, child, no_link) = fixture.seed_parent_child_and_pending_leaf(now);
    let own_link = Uuid::new_v4();
    let active = Uuid::new_v4();
    let unrelated = Uuid::new_v4();
    let mut repository = TaskRepository::new(fixture.storage.to_str().unwrap());
    repository.reload_if_changed(now).unwrap();
    let root = repository.get_by_id(parent).unwrap().unwrap();
    root.set_name("親 https://example.com/parent").unwrap();
    root.create_child(TaskAttr::with_identity(
        "直接リンク http://example.com/child",
        own_link,
        now,
    ))
    .unwrap()
    .set_estimated_work_seconds(600)
    .unwrap();
    for (id, name) in [
        (active, "計測中 https://example.com/active"),
        (unrelated, "期間外 https://example.com/unrelated"),
    ] {
        let task = TaskHandle::with_identity(name, id, now).unwrap();
        task.set_estimated_work_seconds(600).unwrap();
        task.set_start_time(now + Duration::days(10)).unwrap();
        repository.start_new_project(task).unwrap();
    }
    repository.save().unwrap();

    let mut config = fixture.config();
    config.obsidian_vault_name = "検証 & Work=Notes".into();
    let mut service = WebService::new(fixture.storage.clone(), config);
    let bundle = service
        .prepare_offline_at(now, &[active, active, Uuid::new_v4()])
        .unwrap();
    let saved_ids: std::collections::BTreeSet<_> = bundle
        .days
        .values()
        .flatten()
        .filter_map(|row| row.task.task_id.as_deref())
        .collect();
    for id in [parent, child, own_link, no_link] {
        assert!(saved_ids.contains(id.to_string().as_str()), "{id}");
    }
    assert!(!saved_ids.contains(active.to_string().as_str()));
    assert_eq!(
        bundle.task_links,
        std::collections::BTreeMap::from([
            (parent.to_string(), "https://example.com/parent".into()),
            (child.to_string(), "https://example.com/parent".into()),
            (own_link.to_string(), "http://example.com/child".into()),
            (active.to_string(), "https://example.com/active".into()),
        ])
    );
    let search_uri = |root| {
        format!("obsidian://search?vault=%E6%A4%9C%E8%A8%BC%20%26%20Work%3DNotes&query={root}")
    };
    assert_eq!(
        bundle.obsidian_search_uris,
        std::collections::BTreeMap::from([
            (parent.to_string(), search_uri(parent)),
            (child.to_string(), search_uri(parent)),
            (own_link.to_string(), search_uri(parent)),
            (no_link.to_string(), search_uri(no_link)),
            (active.to_string(), search_uri(active)),
        ])
    );
}

#[test]
fn 完了前の基準値に含まれる当日の作業秒数を保存する() {
    let fixture = WebReadServiceFixture::new();
    let now = Local.with_ymd_and_hms(2026, 9, 5, 8, 0, 0).unwrap();
    let task_id = fixture.seed_task_split_by_fixed_blocker(now);
    let mut service = WebService::new(fixture.storage.clone(), fixture.config());
    let before = service.prepare_offline_at(now, &[]).unwrap();
    let id = task_id.to_string();
    assert_eq!(
        before.days[&before.snapshot.logical_date]
            .iter()
            .filter(|row| row.task.task_id.as_ref() == Some(&id))
            .count(),
        2
    );
    assert_eq!(before.buffer_work_seconds_by_task[&id], 3600);

    service
        .sync_offline_operation_at(
            now,
            operation(
                OfflineOperationKind::CompleteWithoutRecording,
                task_id,
                now,
                0,
                0,
            ),
        )
        .unwrap();
    let after = service.prepare_offline_at(now, &[]).unwrap();
    assert!(!after.buffer_work_seconds_by_task.contains_key(&id));
    assert_eq!(
        after.snapshot.buffer_seconds - before.snapshot.buffer_seconds,
        3600
    );
}

#[test]
fn rho予測は実体の反復残量と翌日の見込み回を区別する() {
    let fixture = WebReadServiceFixture::new();
    let now = Local.with_ymd_and_hms(2026, 9, 5, 8, 0, 0).unwrap();
    let (routine, occurrence) = fixture.seed_repetition_task(now);
    let mut repository = TaskRepository::new(fixture.storage.to_str().unwrap());
    repository.reload_if_changed(now).unwrap();
    repository
        .get_by_id(routine)
        .unwrap()
        .unwrap()
        .set_repetition_interval_days_opt(Some(1))
        .unwrap();
    repository.save().unwrap();
    let mut service = WebService::new(fixture.storage.clone(), fixture.config());
    let bundle = service.prepare_offline_at(now, &[]).unwrap();
    let today = &bundle.rho_days[&now.date_naive()];
    let task = &today.tasks[&occurrence.to_string()];
    assert!(task.repetitive);
    assert!(task.work > 0);
    assert!(!task.segments.is_empty());
    assert!(task.segments.iter().all(|&i| today.forecast[i].repetitive));
    assert!(bundle
        .rho_days
        .values()
        .any(|day| day.tasks.is_empty() && day.repeat > 0));
    let projected = bundle
        .rho_days
        .values()
        .find(|day| day.tasks.is_empty() && day.repeat > 0)
        .unwrap();
    let reservations = projected.reservations.as_ref().unwrap();
    assert!(reservations
        .iter()
        .all(|reservation| reservation.task_id.is_none()));
    assert_eq!(
        reservations
            .iter()
            .map(|reservation| reservation.plan.work)
            .sum::<i64>(),
        projected.repeat
    );
}

#[test]
fn rho保存は分割タスクと固定枠の時刻と作業量を区別する() {
    let fixture = WebReadServiceFixture::new();
    let now = Local.with_ymd_and_hms(2026, 9, 5, 6, 0, 0).unwrap();
    let id = fixture.seed_task_split_by_fixed_blocker(now).to_string();
    let before = fixture.persisted_bytes();
    let mut service = WebService::new(fixture.storage.clone(), fixture.config());
    let bundle = service.prepare_offline_at(now, &[]).unwrap();
    let history = &bundle.rho_days[&now.date_naive()];
    let reservations = history.reservations.as_ref().unwrap();
    let movable: Vec<_> = reservations
        .iter()
        .filter(|reservation| reservation.task_id.as_deref() == Some(&id))
        .collect();
    assert_eq!(movable.len(), 2);
    assert!(movable.iter().all(|reservation| !reservation.fixed));
    assert_eq!(
        movable
            .iter()
            .map(|reservation| reservation.plan.work)
            .sum::<i64>(),
        3600
    );
    let fixed = reservations
        .iter()
        .find(|reservation| reservation.fixed)
        .unwrap();
    assert_eq!(fixed.plan.start, (now + Duration::minutes(30)).timestamp());
    assert_eq!(fixed.plan.end - fixed.plan.start, 60);
    assert_eq!(fixed.plan.work, 60);
    assert_eq!(fixture.persisted_bytes(), before);
}

#[test]
fn 引き継ぎ候補には保存した親と未完了の直接の子だけが入る() {
    let fixture = WebReadServiceFixture::new();
    let now = Local.with_ymd_and_hms(2026, 9, 5, 12, 0, 0).unwrap();
    let (parent, child, pending) = fixture.seed_parent_child_and_pending_leaf(now);
    let mut repository = TaskRepository::new(fixture.storage.to_str().unwrap());
    repository.reload_if_changed(now).unwrap();
    repository
        .get_by_id(pending)
        .unwrap()
        .unwrap()
        .set_start_time(now + Duration::days(1))
        .unwrap();
    let root = repository.get_by_id(parent).unwrap().unwrap();
    let done = root
        .create_child(TaskAttr::with_identity("完了済みの子", Uuid::new_v4(), now))
        .unwrap();
    done.set_orig_status(Status::Done).unwrap();
    repository.save().unwrap();
    let mut service = WebService::new(fixture.storage.clone(), fixture.config());
    let bundle = service.prepare_offline_at(now, &[]).unwrap();
    let pending_id = pending.to_string();
    assert!(
        bundle.days[&(now + Duration::days(1)).date_naive().to_string()]
            .iter()
            .any(|row| row.task.task_id.as_ref() == Some(&pending_id))
    );
    assert!(!bundle.buffer_work_seconds_by_task.contains_key(&pending_id));
    assert_eq!(
        bundle.project_names[&child.to_string()],
        root.get_name().unwrap()
    );
    assert!(!bundle
        .project_names
        .contains_key(&done.get_id().unwrap().to_string()));
    assert_eq!(
        bundle.handoff_children,
        std::collections::BTreeMap::from([(
            parent.to_string(),
            std::collections::BTreeSet::from([child.to_string()])
        )])
    );
}

#[test]
fn 記録分割完了の再送は終了時刻と回数を保持する() {
    let fixture = WebReadServiceFixture::new();
    let start = Local.with_ymd_and_hms(2026, 9, 5, 19, 0, 0).unwrap();
    let now = start + Duration::hours(5);
    let task_id = fixture.seed_unconstrained_task(start);
    let mut service = WebService::new(fixture.storage.clone(), fixture.config());

    let record = operation(OfflineOperationKind::Record, task_id, start, 40, 0);
    let mut split = operation(
        OfflineOperationKind::Split,
        task_id,
        start + Duration::seconds(40),
        300,
        40,
    );
    split.expected_estimated_work_seconds = Some(1800);
    let complete = operation(
        OfflineOperationKind::Complete,
        task_id,
        start + Duration::seconds(340),
        180,
        40,
    );
    for op in [&record, &split, &complete] {
        service.sync_offline_operation_at(now, op.clone()).unwrap();
    }
    let revision = fs::read(fixture.storage.join(".revision")).unwrap();
    let mut restarted = WebService::new(fixture.storage.clone(), fixture.config());
    for op in [&record, &split, &complete] {
        restarted
            .sync_offline_operation_at(now, op.clone())
            .unwrap();
    }
    assert_eq!(
        revision,
        fs::read(fixture.storage.join(".revision")).unwrap()
    );
    let mut repository = TaskRepository::new(fixture.storage.to_str().unwrap());
    repository.reload_if_changed(now).unwrap();
    let parent = repository.get_by_id(task_id).unwrap().unwrap();
    assert_eq!(parent.get_actual_work_seconds().unwrap(), 220);
    assert_eq!(parent.get_estimated_work_seconds().unwrap(), 1500);
    assert_eq!(
        parent.get_end_time_opt().unwrap(),
        Some(start + Duration::seconds(520))
    );
    let children = parent.get_children().unwrap();
    assert_eq!(children.len(), 1);
    assert_eq!(children[0].get_actual_work_seconds().unwrap(), 300);
    assert_eq!(
        children[0].get_end_time_opt().unwrap(),
        Some(start + Duration::seconds(340))
    );
}

#[test]
fn 競合した分割を確定せず内容が異なる再送を拒否する() {
    let fixture = WebReadServiceFixture::new();
    let now = Local.with_ymd_and_hms(2026, 9, 5, 19, 0, 0).unwrap();
    let task_id = fixture.seed_unconstrained_task(now);
    let mut service = WebService::new(fixture.storage.clone(), fixture.config());
    let mut split = operation(
        OfflineOperationKind::Split,
        task_id,
        now - Duration::seconds(60),
        60,
        0,
    );
    split.expected_estimated_work_seconds = Some(2000);
    assert!(matches!(
        service.sync_offline_operation_at(now, split.clone()),
        Err(WebReadError::OfflineConflict)
    ));
    split.expected_estimated_work_seconds = Some(1800);
    service
        .sync_offline_operation_at(now, split.clone())
        .unwrap();
    split.started_at_epoch_ms += 1000;
    assert!(matches!(
        service.sync_offline_operation_at(now, split),
        Err(WebReadError::OfflineConflict)
    ));
}

#[test]
fn commit後の障害から復旧した直後の再送でも子は一つだけ作られる() {
    let fixture = WebReadServiceFixture::new();
    let now = Local.with_ymd_and_hms(2026, 9, 5, 19, 0, 0).unwrap();
    let task_id = fixture.seed_unconstrained_task(now);
    let mut split = operation(
        OfflineOperationKind::Split,
        task_id,
        now - Duration::seconds(60),
        60,
        0,
    );
    split.expected_estimated_work_seconds = Some(1800);
    let io = Arc::new(RecordingIo::new(vec![FaultRule {
        operation: RecordingOperation::WriteFile,
        path_matcher: PathMatcher::FileNamePrefix("..schronu-offline-receipts.json."),
        occurrence: 1,
        error_kind: std::io::ErrorKind::Other,
        error_message: "injected receipt publication failure",
    }]));
    let mut service = WebService::new(fixture.storage.clone(), fixture.config());
    service.set_mutation_repository_factory(move |storage_path| {
        TaskRepository::new_with_storage_transaction_io(storage_path, io.clone())
    });
    assert!(matches!(
        service.sync_offline_operation_at(now, split.clone()),
        Err(WebReadError::RepositoryStateUncertain(_))
    ));
    let mut restarted = WebService::new(fixture.storage.clone(), fixture.config());
    restarted.sync_offline_operation_at(now, split).unwrap();
    let mut repository = TaskRepository::new(fixture.storage.to_str().unwrap());
    repository.reload_if_changed(now).unwrap();
    let task = repository.get_by_id(task_id).unwrap().unwrap();
    assert_eq!(task.get_children().unwrap().len(), 1);
    assert_eq!(task.get_estimated_work_seconds().unwrap(), 1740);
}

#[test]
fn 完了の再送で次回の繰返タスクを重複生成しない() {
    let finished = Local.with_ymd_and_hms(2026, 9, 5, 19, 0, 0).unwrap();
    let synced = finished + Duration::hours(5);
    for (kind, expected_actual, expected_samples) in [
        (OfflineOperationKind::Complete, 330, 1),
        (OfflineOperationKind::CompleteWithoutRecording, 300, 0),
    ] {
        let fixture = WebReadServiceFixture::new();
        let (routine, occurrence) = fixture.seed_repetition_task(finished - Duration::minutes(1));
        let mut service = WebService::new(fixture.storage.clone(), fixture.config());
        let mut complete = operation(kind, occurrence, finished - Duration::seconds(30), 30, 299);
        let before = fixture.persisted_bytes();
        assert!(matches!(
            service.sync_offline_operation_at(synced, complete.clone()),
            Err(WebReadError::Application(
                crate::application::task_use_case::ApplicationError::ActualWorkConflict { .. }
            ))
        ));
        assert_eq!(fixture.persisted_bytes(), before);

        complete.expected_actual_work_seconds = 300;
        service
            .sync_offline_operation_at(synced, complete.clone())
            .unwrap();
        let mut restarted = WebService::new(fixture.storage.clone(), fixture.config());
        restarted
            .sync_offline_operation_at(synced, complete)
            .unwrap();
        let mut repository = TaskRepository::new(fixture.storage.to_str().unwrap());
        repository.reload_if_changed(synced).unwrap();
        let routine = repository.get_by_id(routine).unwrap().unwrap();
        assert_eq!(routine.get_children().unwrap().len(), 2);
        assert_eq!(
            routine.duration_statistics().unwrap().values().0,
            expected_samples
        );
        let done = repository.get_by_id(occurrence).unwrap().unwrap();
        assert_eq!(done.get_status().unwrap(), Status::Done);
        assert_eq!(done.get_actual_work_seconds().unwrap(), expected_actual);
        assert_eq!(done.get_end_time_opt().unwrap(), Some(finished));
    }
}

#[test]
fn current_restoreは実績と処理済み記録を同じ世代へ戻す() {
    use crate::adapter::gateway::storage_snapshot::{
        create_snapshot, restore_current_snapshot, verify_snapshot,
    };
    let fixture = WebReadServiceFixture::new();
    let now = Local.with_ymd_and_hms(2026, 9, 5, 19, 0, 0).unwrap();
    let task_id = fixture.seed_unconstrained_task(now);
    let old = fixture.root.join("before-record");
    let new = fixture.root.join("after-record");
    create_snapshot(&fixture.storage, &old).unwrap();
    let mut service = WebService::new(fixture.storage.clone(), fixture.config());
    let record = operation(
        OfflineOperationKind::Record,
        task_id,
        now - Duration::seconds(60),
        60,
        0,
    );
    service
        .sync_offline_operation_at(now, record.clone())
        .unwrap();
    create_snapshot(&fixture.storage, &new).unwrap();
    for (source, pre_backup_name, expected_actual) in [
        (&old, "current-before-old-restore", 0),
        (&new, "current-before-new-restore", 60),
    ] {
        let backup = fixture.root.join(pre_backup_name);
        {
            let lock = StorageLock::acquire(&fixture.storage, LockMode::Cli).unwrap();
            restore_current_snapshot(&fixture.storage, source, &backup, &lock).unwrap();
        }
        verify_snapshot(&backup).unwrap();
        let mut repository = TaskRepository::new(fixture.storage.to_str().unwrap());
        repository.reload_if_changed(now).unwrap();
        let actual = |repo: &TaskRepository| {
            repo.get_by_id(task_id)
                .unwrap()
                .unwrap()
                .get_actual_work_seconds()
                .unwrap()
        };
        assert_eq!(actual(&repository), expected_actual);
        let before = repository.repository_revision();
        service
            .sync_offline_operation_at(now, record.clone())
            .unwrap();
        repository.reload_if_changed(now).unwrap();
        assert_eq!(actual(&repository), 60);
        // The replay reapplies after rollback to the old generation, and
        // needs no save when the restored generation already contains it.
        assert_eq!(
            before == repository.repository_revision(),
            expected_actual == 60
        );
    }
}
