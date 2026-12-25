use super::{
    CompleteSessionRequest, DeferModeDto, DeferPlanRequest, DeferTaskRequest, RecordSessionRequest,
    TaskDisplayKind, WebReadError, WebService,
};
use crate::adapter::gateway::schronu_config::SchronuConfig;
use crate::adapter::gateway::storage_lock::{LockMode, StorageLock, StorageLockErrorKind};
use crate::adapter::gateway::storage_transaction_test_support::{
    FaultRule, PathMatcher, RecordingIo, RecordingOperation,
};
use crate::adapter::gateway::task_repository::TaskRepository;
#[cfg(feature = "benchmarking")]
use crate::application::capture_schedule_metrics;
use crate::application::interface::TaskRepositoryTrait;
use crate::application::task_use_case::{ApplicationError, DeferMode, TaskCreationDay};
use crate::entity::task::{Status, TaskAttr, TaskHandle};
use crate::test_support::weekly_busy_time_slots_yaml;
use chrono::{Duration, Local, NaiveDate, NaiveTime, TimeZone, Weekday};
use std::fs;
use std::path::PathBuf;
use std::sync::Arc;
use uuid::Uuid;

struct WebReadServiceFixture {
    root: PathBuf,
    storage: PathBuf,
    busy_time_slots: PathBuf,
}

#[test]
fn resolve_task_linkは子から親へ最初のurlを探し保存しない() {
    let fixture = WebReadServiceFixture::new();
    let now = Local.with_ymd_and_hms(2026, 9, 5, 12, 0, 0).unwrap();
    let parent_id = Uuid::new_v4();
    let child_id = Uuid::new_v4();
    let own_link_id = Uuid::new_v4();
    let no_link_id = Uuid::new_v4();
    let parent =
        TaskHandle::with_identity("parent https://example.com/parent", parent_id, now).unwrap();
    parent
        .create_child(TaskAttr::with_identity("child", child_id, now))
        .unwrap();
    parent
        .create_child(TaskAttr::with_identity(
            "child https://example.com/child",
            own_link_id,
            now,
        ))
        .unwrap();
    let no_link = TaskHandle::with_identity("without link", no_link_id, now).unwrap();
    let mut repository = TaskRepository::new(fixture.storage.to_str().unwrap());
    repository.sync_clock(now).unwrap();
    repository.load().unwrap();
    repository.start_new_project(parent).unwrap();
    repository.start_new_project(no_link).unwrap();
    repository.save().unwrap();

    let mut service = WebService::new(fixture.storage.clone(), fixture.config());
    assert_eq!(
        service.resolve_task_link_at(now, child_id).unwrap(),
        Some("https://example.com/parent".to_owned())
    );
    assert_eq!(
        service.resolve_task_link_at(now, parent_id).unwrap(),
        Some("https://example.com/parent".to_owned())
    );
    assert_eq!(
        service.resolve_task_link_at(now, own_link_id).unwrap(),
        Some("https://example.com/child".to_owned())
    );
    assert_eq!(service.resolve_task_link_at(now, no_link_id).unwrap(), None);
    assert!(matches!(
        service.resolve_task_link_at(now, Uuid::new_v4()),
        Err(WebReadError::Application(
            crate::application::task_use_case::ApplicationError::TaskNotFound(_)
        ))
    ));
}

#[test]
fn obsidian検索はrootと子孫のuuidと設定vaultを解決し保存しない() {
    let fixture = WebReadServiceFixture::new();
    let now = Local.with_ymd_and_hms(2026, 9, 5, 12, 0, 0).unwrap();
    let ids = [Uuid::from_u128(1), Uuid::from_u128(2), Uuid::from_u128(3)];
    let root = TaskHandle::with_identity("root search contract", ids[0], now).unwrap();
    let child = root
        .create_child(TaskAttr::with_identity(
            "child search contract",
            ids[1],
            now,
        ))
        .unwrap();
    child
        .create_child(TaskAttr::with_identity(
            "descendant search contract",
            ids[2],
            now,
        ))
        .unwrap();
    let mut repository = TaskRepository::new(fixture.storage.to_str().unwrap());
    repository.sync_clock(now).unwrap();
    repository.load().unwrap();
    repository.start_new_project(root).unwrap();
    repository.save().unwrap();
    let before = fixture.persisted_bytes();
    for (vault, encoded) in [
        ("Obsidian-Work", "Obsidian-Work"),
        (
            "検証 & Work=Notes",
            "%E6%A4%9C%E8%A8%BC%20%26%20Work%3DNotes",
        ),
    ] {
        let mut config = fixture.config();
        config.obsidian_vault_name = vault.into();
        let mut service = WebService::new(fixture.storage.clone(), config);
        for id in ids {
            assert_eq!(
                service.resolve_obsidian_search_uri_at(now, id).unwrap(),
                format!("obsidian://search?vault={encoded}&query={}", ids[0])
            );
        }
        assert!(matches!(
            service.resolve_obsidian_search_uri_at(now, Uuid::from_u128(4)),
            Err(WebReadError::Application(
                crate::application::task_use_case::ApplicationError::TaskNotFound(_)
            ))
        ));
    }
    assert_eq!(fixture.persisted_bytes(), before);
}

impl WebReadServiceFixture {
    fn new() -> Self {
        let root = std::env::temp_dir().join(format!(
            "schronu-web-read-service-{}",
            Uuid::new_v4().hyphenated()
        ));
        let storage = root.join("storage");
        fs::create_dir_all(&storage).unwrap();
        let busy_time_slots = root.join("busy_time_slots.yaml");
        fs::write(&busy_time_slots, busy_time_slots_yaml()).unwrap();
        Self {
            root,
            storage,
            busy_time_slots,
        }
    }

    fn config(&self) -> SchronuConfig {
        SchronuConfig {
            busy_time_slots_yaml_path: self.busy_time_slots.clone(),
            end_of_day_offset_minutes: 120,
            ..SchronuConfig::default()
        }
    }

    fn seed_fixed_task(&self, now: chrono::DateTime<Local>) -> Uuid {
        self.seed_fixed_task_with_actual(now, 5 * 60, false)
    }

    fn seed_unconstrained_task(&self, now: chrono::DateTime<Local>) -> Uuid {
        let task_id = Uuid::from_u128(0x2026_0905_0003);
        let task = TaskHandle::with_identity("defer service task", task_id, now).unwrap();
        task.set_estimated_work_seconds(30 * 60).unwrap();

        let mut repository = TaskRepository::new(self.storage.to_str().unwrap());
        repository.sync_clock(now).unwrap();
        repository.load().unwrap();
        repository.start_new_project(task).unwrap();
        repository.save().unwrap();
        task_id
    }

    fn seed_fixed_tasks(&self, now: chrono::DateTime<Local>, count: usize) -> Vec<Uuid> {
        let mut repository = TaskRepository::new(self.storage.to_str().unwrap());
        repository.sync_clock(now).unwrap();
        repository.load().unwrap();
        let ids = (0..count)
            .map(|index| {
                let task_id = Uuid::new_v4();
                let task = TaskHandle::with_identity("paged service task", task_id, now).unwrap();
                task.set_estimated_work_seconds(60).unwrap();
                task.set_start_time(now + Duration::minutes(index as i64 * 2))
                    .unwrap();
                task.set_fixed_start(true).unwrap();
                if index == 0 {
                    task.set_deadline_time_opt(Some(now + Duration::hours(1)))
                        .unwrap();
                }
                repository.start_new_project(task).unwrap();
                task_id
            })
            .collect::<Vec<_>>();
        repository.save().unwrap();
        ids
    }

    fn seed_fixed_task_with_actual(
        &self,
        now: chrono::DateTime<Local>,
        actual_work_seconds: i64,
        completed: bool,
    ) -> Uuid {
        self.seed_fixed_task_with_work(now, 30 * 60, actual_work_seconds, completed)
    }

    fn seed_fixed_task_with_work(
        &self,
        now: chrono::DateTime<Local>,
        estimated_work_seconds: i64,
        actual_work_seconds: i64,
        completed: bool,
    ) -> Uuid {
        let task_id = Uuid::from_u128(0x2026_0905);
        let task = TaskHandle::with_identity("service task", task_id, now).unwrap();
        task.set_estimated_work_seconds(estimated_work_seconds)
            .unwrap();
        task.set_actual_work_seconds(actual_work_seconds).unwrap();
        task.set_start_time(Local.with_ymd_and_hms(2026, 9, 5, 19, 0, 0).unwrap())
            .unwrap();
        task.set_fixed_start(true).unwrap();
        task.set_deadline_time_opt(Some(Local.with_ymd_and_hms(2026, 9, 5, 21, 0, 0).unwrap()))
            .unwrap();
        if completed {
            task.set_orig_status(Status::Done).unwrap();
        }

        let mut repository = TaskRepository::new(self.storage.to_str().unwrap());
        repository.sync_clock(now).unwrap();
        repository.load().unwrap();
        repository.start_new_project(task).unwrap();
        repository.save().unwrap();
        task_id
    }

    fn seed_repetition_task(&self, now: chrono::DateTime<Local>) -> (Uuid, Uuid) {
        let parent_id = Uuid::from_u128(0x2026_0905_0001);
        let child_id = Uuid::from_u128(0x2026_0905_0002);
        let parent = TaskHandle::with_identity("routine", parent_id, now).unwrap();
        parent.set_repetition_interval_days_opt(Some(7)).unwrap();
        parent.set_estimated_work_seconds(600).unwrap();
        parent
            .set_repetition_start_time_opt(Some(NaiveTime::from_hms_opt(19, 0, 0).unwrap()))
            .unwrap();
        parent
            .set_repetition_deadline_time_opt(Some(NaiveTime::from_hms_opt(20, 0, 0).unwrap()))
            .unwrap();
        let child = parent
            .create_child(TaskAttr::with_identity("occurrence", child_id, now))
            .unwrap();
        child.set_estimated_work_seconds(600).unwrap();
        child.set_actual_work_seconds(300).unwrap();
        child
            .set_deadline_time_opt(Some(now + Duration::hours(1)))
            .unwrap();

        let mut repository = TaskRepository::new(self.storage.to_str().unwrap());
        repository.sync_clock(now).unwrap();
        repository.load().unwrap();
        repository.start_new_project(parent).unwrap();
        repository.save().unwrap();
        (parent_id, child_id)
    }

    fn seed_fixed_repetition_task(&self, now: chrono::DateTime<Local>) -> Uuid {
        let parent_id = Uuid::from_u128(0x2026_0905_0011);
        let child_id = Uuid::from_u128(0x2026_0905_0012);
        let parent = TaskHandle::with_identity("fixed routine", parent_id, now).unwrap();
        parent.set_repetition_interval_days_opt(Some(7)).unwrap();
        parent.set_estimated_work_seconds(600).unwrap();
        let child = parent
            .create_child(TaskAttr::with_identity("fixed occurrence", child_id, now))
            .unwrap();
        child.set_estimated_work_seconds(600).unwrap();
        child.set_start_time(now).unwrap();
        child.set_fixed_start(true).unwrap();

        let mut repository = TaskRepository::new(self.storage.to_str().unwrap());
        repository.sync_clock(now).unwrap();
        repository.load().unwrap();
        repository.start_new_project(parent).unwrap();
        repository.save().unwrap();
        child_id
    }

    fn seed_parent_child_and_pending_leaf(
        &self,
        now: chrono::DateTime<Local>,
    ) -> (Uuid, Uuid, Uuid) {
        let parent_id = Uuid::new_v4();
        let child_id = Uuid::new_v4();
        let pending_id = Uuid::new_v4();
        let parent = TaskHandle::with_identity("all parent", parent_id, now).unwrap();
        parent.set_estimated_work_seconds(1_200).unwrap();
        let child = parent
            .create_child(TaskAttr::with_identity("all child", child_id, now))
            .unwrap();
        child.set_estimated_work_seconds(600).unwrap();
        let pending = TaskHandle::with_identity("pending leaf", pending_id, now).unwrap();
        pending.set_estimated_work_seconds(600).unwrap();
        pending.set_pending_until(now + Duration::days(1)).unwrap();

        let mut repository = TaskRepository::new(self.storage.to_str().unwrap());
        repository.sync_clock(now).unwrap();
        repository.load().unwrap();
        repository.start_new_project(parent).unwrap();
        repository.start_new_project(pending).unwrap();
        repository.save().unwrap();
        (parent_id, child_id, pending_id)
    }

    fn seed_task_split_by_fixed_blocker(&self, now: chrono::DateTime<Local>) -> Uuid {
        let task_id = Uuid::new_v4();
        let task = TaskHandle::with_identity("split all task", task_id, now).unwrap();
        task.set_estimated_work_seconds(3_600).unwrap();
        let blocker = TaskHandle::with_identity("fixed blocker", Uuid::new_v4(), now).unwrap();
        blocker.set_estimated_work_seconds(60).unwrap();
        blocker.set_start_time(now + Duration::minutes(30)).unwrap();
        blocker.set_fixed_start(true).unwrap();

        let mut repository = TaskRepository::new(self.storage.to_str().unwrap());
        repository.sync_clock(now).unwrap();
        repository.load().unwrap();
        repository.start_new_project(task).unwrap();
        repository.start_new_project(blocker).unwrap();
        repository.save().unwrap();
        task_id
    }

    fn persisted_bytes(&self) -> Vec<(PathBuf, Vec<u8>)> {
        let mut paths = vec![self.storage.join(".revision")];
        for entry in fs::read_dir(&self.storage).unwrap() {
            let path = entry.unwrap().path().join("project.yaml");
            if path.is_file() {
                paths.push(path);
            }
        }
        paths.sort();
        paths
            .into_iter()
            .map(|path| {
                let bytes = fs::read(&path).unwrap();
                (path, bytes)
            })
            .collect()
    }
}

#[test]
fn 日付別と全件serviceは繰り返しの将来回をread_only行として返す() {
    let operation_now = Local.with_ymd_and_hms(2026, 9, 5, 19, 0, 0).unwrap();
    let fixture = WebReadServiceFixture::new();
    let (parent_id, child_id) = fixture.seed_repetition_task(operation_now);
    let mut service = WebService::new(fixture.storage.clone(), fixture.config());

    let future = service
        .list_tasks_at(operation_now, NaiveDate::from_ymd_opt(2026, 9, 12).unwrap())
        .unwrap();
    let all = service.list_all_tasks_at(operation_now, None).unwrap();

    assert_eq!(future.data.len(), 1);
    assert!(future.data[0].task.task_id.is_none());
    assert_eq!(future.data[0].occurrence.source_task_id(), Some(parent_id));
    assert_eq!(future.data[0].task.actual_work_seconds, 0);
    assert_eq!(future.data[0].task.task_name, "routine(9/12)");
    assert!(all.data.rows.iter().any(|row| {
        row.task.task_id.is_none() && row.occurrence.source_task_id() == Some(parent_id)
    }));
    assert!(all
        .data
        .rows
        .iter()
        .any(|row| { row.task.task_id.as_deref() == Some(&child_id.hyphenated().to_string()) }));
}

#[test]
fn 全件serviceはprojected行を含めても500行境界とsnapshot順序を保つ() {
    let operation_now = Local.with_ymd_and_hms(2026, 9, 5, 6, 0, 0).unwrap();
    let fixture = WebReadServiceFixture::new();
    fixture.seed_fixed_tasks(operation_now, 501);
    let (parent_id, _) = fixture.seed_repetition_task(operation_now);
    let mut service = WebService::new(fixture.storage.clone(), fixture.config());

    let first = service.list_all_tasks_at(operation_now, None).unwrap();
    assert_eq!(first.data.rows.len(), 500);
    let second = service
        .list_all_tasks_at(operation_now, first.data.next_cursor)
        .unwrap();

    assert!(second.data.rows.iter().any(|row| {
        row.occurrence.source_task_id() == Some(parent_id) && row.task.task_id.is_none()
    }));
    assert!(second.data.next_cursor.is_none());
}

#[test]
fn 全件serviceは実repositoryの501segmentをsnapshot固定してpage解放する() {
    let operation_now = Local.with_ymd_and_hms(2026, 9, 5, 6, 0, 0).unwrap();
    let fixture = WebReadServiceFixture::new();
    let task_ids = fixture.seed_fixed_tasks(operation_now, 501);
    let mut service = WebService::new(fixture.storage.clone(), fixture.config());

    let first = service.list_all_tasks_at(operation_now, None).unwrap();
    assert_eq!(first.data.rows.len(), 500);
    assert_eq!(first.data.rows[0].segment_index, 0);
    assert_eq!(first.data.rows[499].segment_index, 499);
    assert_eq!(
        first
            .data
            .rows
            .iter()
            .filter_map(|row| row.task.task_id.clone())
            .collect::<Vec<_>>(),
        task_ids[..500]
            .iter()
            .map(|id| id.hyphenated().to_string())
            .collect::<Vec<_>>()
    );
    assert!(first
        .data
        .rows
        .iter()
        .all(|row| row.is_leaf && row.schedule_date.len() == 10 && !row.deadline_label.is_empty()));
    assert!(first.data.rows[0].deadline_epoch_ms.is_some());
    let cursor = first.data.next_cursor.clone().unwrap();
    let cursor_id = cursor.split(':').next().unwrap();
    for invalid in [
        "missing-separator".to_owned(),
        "not-a-uuid:500".to_owned(),
        format!("{cursor_id}:nope"),
        format!("{cursor_id}:0"),
        format!("{cursor_id}:1"),
        format!("{cursor_id}:1000"),
        format!("{cursor_id}:500:extra"),
    ] {
        assert!(matches!(
            service.list_all_tasks_at(operation_now, Some(invalid)),
            Err(WebReadError::InvalidCursor)
        ));
    }

    let added_id = fixture.seed_unconstrained_task(operation_now + Duration::seconds(1));
    let second = service
        .list_all_tasks_at(operation_now + Duration::seconds(1), Some(cursor.clone()))
        .unwrap();
    assert_eq!(second.snapshot, first.snapshot);
    assert_eq!(second.data.rows.len(), 1);
    assert_eq!(second.data.rows[0].segment_index, 500);
    assert_eq!(
        second.data.rows[0].task.task_id,
        Some(task_ids[500].hyphenated().to_string())
    );
    assert_ne!(
        second.data.rows[0].task.task_id,
        Some(added_id.hyphenated().to_string())
    );
    assert_eq!(second.data.next_cursor, None);
    assert!(matches!(
        service.list_all_tasks_at(operation_now, Some(cursor)),
        Err(WebReadError::InvalidCursor)
    ));
}

#[test]
fn 負荷serviceは今日から空日を含む14日を返す() {
    let operation_now = Local.with_ymd_and_hms(2026, 9, 5, 8, 0, 0).unwrap();
    let fixture = WebReadServiceFixture::new();
    fixture.seed_fixed_task(operation_now);
    let mut service = WebService::new(fixture.storage.clone(), fixture.config());

    let response = service.load_band_at(operation_now).unwrap();

    assert_eq!(response.data.band_days.len(), 14);
    assert_eq!(
        response.data.band_days[0].logical_date,
        NaiveDate::from_ymd_opt(2026, 9, 5).unwrap()
    );
    assert_eq!(
        response.data.band_days[13].logical_date,
        NaiveDate::from_ymd_opt(2026, 9, 18).unwrap()
    );
    assert!(response
        .data
        .band_days
        .iter()
        .all(|row| row.durations.unavailable_seconds >= 0));
    for pair in response.data.band_days.windows(2) {
        assert_eq!(
            pair[1].logical_date,
            pair[0].logical_date + Duration::days(1)
        );
        assert_eq!(
            pair[1].accumulated_rho_diff_seconds,
            pair[0].accumulated_rho_diff_seconds
        );
        assert_eq!(
            pair[1].accumulated_free_diff_seconds,
            pair[0].accumulated_free_diff_seconds
        );
    }
    assert_eq!(
        response.data.routine_load.start_date,
        NaiveDate::from_ymd_opt(2026, 9, 5).unwrap()
    );
    assert_eq!(
        response.data.routine_load.end_date,
        NaiveDate::from_ymd_opt(2026, 10, 2).unwrap()
    );
    assert_eq!(response.data.routine_load.horizon_day_count, 28);
    assert_eq!(
        response
            .data
            .routine_load
            .full_day_available_seconds_by_date
            .len(),
        28
    );
    assert!(response
        .data
        .routine_load
        .full_day_available_seconds_by_date
        .values()
        .all(|seconds| *seconds == 19 * 60 * 60));
}

#[test]
fn 負荷serviceは14日目のtaskと累積を含め15日目を除外する() {
    let now = Local.with_ymd_and_hms(2026, 9, 5, 8, 0, 0).unwrap();
    let fixture = WebReadServiceFixture::new();
    let mut repository = TaskRepository::new(fixture.storage.to_str().unwrap());
    repository.sync_clock(now).unwrap();
    repository.load().unwrap();
    for offset in [13, 14] {
        let task = TaskHandle::with_identity("horizon boundary task", Uuid::new_v4(), now).unwrap();
        task.set_start_time(now + Duration::days(offset)).unwrap();
        task.set_fixed_start(true).unwrap();
        task.set_estimated_work_seconds(30 * 60).unwrap();
        repository.start_new_project(task).unwrap();
    }
    repository.save().unwrap();
    let mut service = WebService::new(fixture.storage.clone(), fixture.config());
    let response = service.load_band_at(now).unwrap();
    assert_eq!(response.data.band_days.len(), 14);
    let preceding = &response.data.band_days[12];
    let last = &response.data.band_days[13];
    assert_eq!(last.logical_date, now.date_naive() + Duration::days(13));
    assert_eq!(last.durations.non_repetitive_seconds, 30 * 60);
    assert_ne!(
        last.accumulated_rho_diff_seconds,
        preceding.accumulated_rho_diff_seconds
    );
    assert_ne!(
        last.accumulated_free_diff_seconds,
        preceding.accumulated_free_diff_seconds
    );
    assert!(response
        .data
        .band_days
        .iter()
        .all(|day| day.logical_date < now.date_naive() + Duration::days(14)));
}

#[test]
fn 負荷serviceはactualとprojectedを同じ繰返負荷へ集計する() {
    let operation_now = Local.with_ymd_and_hms(2026, 9, 5, 8, 0, 0).unwrap();
    let fixture = WebReadServiceFixture::new();
    let (routine_id, _) = fixture.seed_repetition_task(operation_now);
    let mut repository = TaskRepository::new(fixture.storage.to_str().unwrap());
    repository.sync_clock(operation_now).unwrap();
    repository.load().unwrap();
    repository
        .get_by_id(routine_id)
        .unwrap()
        .unwrap()
        .set_duration_statistics(
            crate::entity::task::DurationStatistics::new(1, 420.0, 0.0).unwrap(),
        )
        .unwrap();
    repository.save().unwrap();
    let mut service = WebService::new(fixture.storage.clone(), fixture.config());

    let response = service.load_band_at(operation_now).unwrap();

    assert_eq!(response.data.routine_load.rows.len(), 1);
    let row = &response.data.routine_load.rows[0];
    assert_eq!(row.project_name, "routine");
    assert_eq!(row.routine_name, "routine");
    assert_eq!(row.repetition_interval_days, 7);
    assert_eq!(row.total_work_seconds, 2_100);
    assert_eq!(row.occurrence_day_count, 4);
    assert_eq!(row.average_work_seconds, 525);
    assert_eq!(row.peak_date, NaiveDate::from_ymd_opt(2026, 9, 12).unwrap());
    assert_eq!(row.peak_work_seconds, 600);
    assert_eq!(row.work_seconds_by_date.len(), 4);
    assert_eq!(
        row.historical_mean_difference_seconds_by_date,
        [(operation_now.date_naive(), 180)].into()
    );
    let forecast = &response.data.routine_load.forecast_by_date;
    assert_eq!(forecast.len(), 28);
    assert_eq!(
        forecast[&operation_now.date_naive()].mean_remaining_seconds,
        300.0
    );
    assert_eq!(forecast[&row.peak_date].mean_remaining_seconds, 600.0);
    assert_eq!(forecast[&row.peak_date].estimated_occurrence_count, 1);
    assert_eq!(forecast[&row.peak_date].variance_seconds_squared, 0.0);

    let mut legacy = serde_json::to_value(row).unwrap();
    let legacy = legacy.as_object_mut().unwrap();
    let difference = legacy
        .remove("historical_mean_difference_seconds_by_date")
        .unwrap();
    legacy.insert("estimate_difference_seconds_by_date".to_owned(), difference);
    let restored: super::RoutineLoadRowDto =
        serde_json::from_value(serde_json::Value::Object(legacy.clone())).unwrap();
    assert!(restored
        .historical_mean_difference_seconds_by_date
        .is_empty());
    assert_eq!(
        row.work_seconds_by_date.values().sum::<i64>(),
        row.total_work_seconds
    );
    assert_eq!(
        row.work_seconds_by_date.get(&row.peak_date),
        Some(&row.peak_work_seconds)
    );
}

#[cfg(feature = "benchmarking")]
#[test]
fn 負荷serviceは日別負荷と繰返負荷でscheduleを再生成しない() {
    let operation_now = Local.with_ymd_and_hms(2026, 9, 5, 8, 0, 0).unwrap();
    let fixture = WebReadServiceFixture::new();
    fixture.seed_repetition_task(operation_now);
    let mut service = WebService::new(fixture.storage.clone(), fixture.config());

    let (response, metrics) =
        capture_schedule_metrics(|| service.load_band_at(operation_now).unwrap());

    assert_eq!(response.data.band_days.len(), 14);
    assert_eq!(response.data.routine_load.horizon_day_count, 28);
    assert_eq!(metrics.schedule_rebuild_count, 1);
}

#[test]
fn 全件serviceの九個目開始は最古snapshotだけをfifoで失効させる() {
    let operation_now = Local.with_ymd_and_hms(2026, 9, 5, 6, 0, 0).unwrap();
    let fixture = WebReadServiceFixture::new();
    fixture.seed_fixed_tasks(operation_now, 501);
    let mut service = WebService::new(fixture.storage.clone(), fixture.config());

    let cursors = (0..9)
        .map(|index| {
            service
                .list_all_tasks_at(operation_now + Duration::seconds(index), None)
                .unwrap()
                .data
                .next_cursor
                .unwrap()
        })
        .collect::<Vec<_>>();

    assert!(matches!(
        service.list_all_tasks_at(operation_now, Some(cursors[0].clone())),
        Err(WebReadError::InvalidCursor)
    ));
    for cursor in &cursors[1..] {
        assert!(service
            .list_all_tasks_at(operation_now, Some(cursor.clone()))
            .is_ok());
    }
}

#[test]
fn 全件serviceは実repositoryの親葉pending葉をschedule順のrowへ変換する() {
    let operation_now = Local.with_ymd_and_hms(2026, 9, 5, 6, 0, 0).unwrap();
    let fixture = WebReadServiceFixture::new();
    let (parent_id, child_id, pending_id) =
        fixture.seed_parent_child_and_pending_leaf(operation_now);
    let mut service = WebService::new(fixture.storage.clone(), fixture.config());

    let page = service.list_all_tasks_at(operation_now, None).unwrap().data;
    assert_eq!(
        page.rows
            .iter()
            .map(|row| row.segment_index)
            .collect::<Vec<_>>(),
        (0..page.rows.len()).collect::<Vec<_>>()
    );
    let parent = page
        .rows
        .iter()
        .find(|row| row.task.task_id == Some(parent_id.hyphenated().to_string()))
        .unwrap();
    let child = page
        .rows
        .iter()
        .find(|row| row.task.task_id == Some(child_id.hyphenated().to_string()))
        .unwrap();
    let pending = page
        .rows
        .iter()
        .find(|row| row.task.task_id == Some(pending_id.hyphenated().to_string()))
        .unwrap();
    assert!(!parent.is_leaf);
    assert!(child.is_leaf);
    assert!(pending.is_leaf);
    assert_eq!(pending.schedule_date.len(), 10);
}

#[test]
fn 全件serviceは同じtaskの複数segmentを別rowとして保持する() {
    let operation_now = Local.with_ymd_and_hms(2026, 9, 5, 6, 0, 0).unwrap();
    let fixture = WebReadServiceFixture::new();
    let task_id = fixture.seed_task_split_by_fixed_blocker(operation_now);
    let mut service = WebService::new(fixture.storage.clone(), fixture.config());

    let page = service.list_all_tasks_at(operation_now, None).unwrap().data;
    let task_rows = page
        .rows
        .iter()
        .filter(|row| row.task.task_id == Some(task_id.hyphenated().to_string()))
        .collect::<Vec<_>>();
    assert_eq!(task_rows.len(), 2);
    assert_ne!(task_rows[0].segment_index, task_rows[1].segment_index);
}

impl Drop for WebReadServiceFixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

fn busy_time_slots_yaml() -> String {
    let mut yaml = String::from("days_of_week:\n");
    for day_of_week in ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"] {
        yaml.push_str(&format!(
            "  - day_of_week: {day_of_week}\n    busy_time_slots:\n      - start_time: '20:00'\n        duration_minutes: 60\n        name: fixed rest\n"
        ));
    }
    yaml
}

#[test]
fn 自動セッションの分数指定は予定区間の厳密な上限で選定する() {
    let now = Local.with_ymd_and_hms(2026, 9, 5, 19, 0, 0).unwrap();
    let fixture = WebReadServiceFixture::new();
    let task_id = fixture.seed_unconstrained_task(now);
    let before = fixture.persisted_bytes();
    let mut service = WebService::new(fixture.storage.clone(), fixture.config());

    assert_eq!(
        service
            .auto_session_at_with_minutes(now, Some(30))
            .unwrap()
            .data,
        None
    );
    assert_eq!(
        service
            .auto_session_at_with_minutes(now, Some(31))
            .unwrap()
            .data
            .unwrap()
            .task_id,
        task_id.hyphenated().to_string()
    );
    assert_eq!(
        service
            .auto_session_at_with_minutes(now, None)
            .unwrap()
            .data
            .unwrap()
            .task_id,
        task_id.hyphenated().to_string()
    );
    for invalid_minutes in [0, -1, i64::MAX] {
        assert!(service
            .auto_session_at_with_minutes(now, Some(invalid_minutes))
            .is_err());
    }
    assert_eq!(fixture.persisted_bytes(), before);
}

#[test]
fn serviceの4read操作は実storageを同期して同一snapshotとtyped_dataを返し保存しない() {
    let seeded_at = Local.with_ymd_and_hms(2026, 9, 5, 18, 0, 0).unwrap();
    let operation_now = Local.with_ymd_and_hms(2026, 9, 5, 19, 0, 59).unwrap();
    let fixture = WebReadServiceFixture::new();
    let task_id = fixture.seed_fixed_task(seeded_at);
    let before = fixture.persisted_bytes();
    let mut service = WebService::new(fixture.storage.clone(), fixture.config());

    let bootstrap = service.bootstrap_at(operation_now).unwrap();
    let listed = service
        .list_tasks_at(operation_now, NaiveDate::from_ymd_opt(2026, 9, 5).unwrap())
        .unwrap();
    let all = service.list_all_tasks_at(operation_now, None).unwrap();
    let selected = service.auto_session_at(operation_now).unwrap();

    assert_eq!(
        bootstrap.observed_at_epoch_ms,
        operation_now.timestamp_millis()
    );
    assert_eq!(bootstrap.logical_date, "2026-09-05");
    assert_eq!(bootstrap.buffer_seconds, 20_041);
    assert_eq!(listed.snapshot, bootstrap);
    assert_eq!(all.snapshot, bootstrap);
    assert_eq!(selected.snapshot, bootstrap);
    assert_eq!(listed.data.len(), 1);
    assert_eq!(all.data.rows.len(), 1);
    assert_eq!(all.data.next_cursor, None);
    assert_eq!(all.data.rows[0].segment_index, 0);
    assert_eq!(all.data.rows[0].schedule_date, "2026-09-05");
    assert_eq!(
        all.data.rows[0].task.task_id,
        Some(task_id.hyphenated().to_string())
    );
    assert_eq!(
        all.data.rows[0].deadline_label,
        listed.data[0].deadline_label
    );
    assert_eq!(
        all.data.rows[0].misses_deadline,
        listed.data[0].misses_deadline
    );
    assert_eq!(all.data.rows[0].is_leaf, listed.data[0].is_leaf);
    assert_eq!(
        listed.data[0].task.task_id,
        Some(task_id.hyphenated().to_string())
    );
    assert_eq!(listed.data[0].task.actual_work_seconds, 300);
    assert_eq!(
        listed.data[0].schedule_start_epoch_ms,
        operation_now.timestamp_millis()
    );
    assert_eq!(
        selected.data.unwrap().task_id,
        task_id.hyphenated().to_string()
    );
    assert_eq!(fixture.persisted_bytes(), before);
}

#[test]
fn 完了report_serviceはbusy_time_slotと補正済み実績を同一transactionで返す() {
    let seeded_at = Local.with_ymd_and_hms(2026, 9, 5, 18, 0, 0).unwrap();
    let operation_now = Local.with_ymd_and_hms(2026, 9, 5, 21, 0, 0).unwrap();
    let fixture = WebReadServiceFixture::new();
    let task_id = fixture.seed_fixed_task_with_actual(seeded_at, 0, false);
    let mut service = WebService::new(fixture.storage.clone(), fixture.config());
    service
        .complete_session_at(
            operation_now,
            CompleteSessionRequest {
                task_id: task_id.to_string(),
                started_at_epoch_ms: operation_now.timestamp_millis() - 60_000,
                ended_at_epoch_ms: None,
                expected_actual_work_seconds: 0,
                record_elapsed_seconds: false,
            },
        )
        .unwrap();

    let report = service
        .list_completed_tasks_at(operation_now, NaiveDate::from_ymd_opt(2026, 9, 5).unwrap())
        .unwrap()
        .data;

    assert_eq!(report.rows.len(), 1);
    assert_eq!(report.rows[0].actual_work_seconds, 1_800);
    assert_eq!(report.total_actual_work_seconds, 1_800);
    assert_eq!(report.available_seconds, 50_400);
    assert_eq!(report.recorded_percentage, Some(4));
}

#[test]
fn 完了reportはprojected_occurrenceを行として返さない() {
    let operation_now = Local.with_ymd_and_hms(2026, 9, 5, 8, 0, 0).unwrap();
    let projected_date = NaiveDate::from_ymd_opt(2026, 9, 12).unwrap();
    let fixture = WebReadServiceFixture::new();
    fixture.seed_repetition_task(operation_now);
    let mut service = WebService::new(fixture.storage.clone(), fixture.config());

    let scheduled = service
        .list_tasks_at(operation_now, projected_date)
        .unwrap()
        .data;
    assert!(scheduled.iter().any(|row| row.task.task_id.is_none()));

    let completed = service
        .list_completed_tasks_at(operation_now, projected_date)
        .unwrap()
        .data;
    assert!(completed.rows.is_empty());
    assert_eq!(completed.total_actual_work_seconds, 0);
}

#[test]
fn 完了reportは予定と同じtask種別分類を保持する() {
    let seeded_at = Local.with_ymd_and_hms(2026, 9, 5, 6, 0, 0).unwrap();
    let operation_now = Local.with_ymd_and_hms(2026, 9, 5, 21, 0, 0).unwrap();
    let fixture = WebReadServiceFixture::new();
    let fixed_id = fixture.seed_fixed_task(seeded_at);
    let single_id = fixture.seed_unconstrained_task(seeded_at);
    let (_, repetitive_id) = fixture.seed_repetition_task(seeded_at);
    let fixed_repetitive_id = fixture.seed_fixed_repetition_task(seeded_at);
    let mut service = WebService::new(fixture.storage.clone(), fixture.config());
    let scheduled = service.list_all_tasks_at(operation_now, None).unwrap().data;

    for (task_id, expected_kind) in [
        (fixed_id, TaskDisplayKind::Fixed),
        (fixed_repetitive_id, TaskDisplayKind::Fixed),
        (repetitive_id, TaskDisplayKind::Repetitive),
        (single_id, TaskDisplayKind::NonRepetitive),
    ] {
        let scheduled_kind = scheduled
            .rows
            .iter()
            .find(|row| row.task.task_id == Some(task_id.hyphenated().to_string()))
            .unwrap()
            .task_display_kind;
        assert_eq!(scheduled_kind, expected_kind);
        service
            .complete_session_at(
                operation_now,
                CompleteSessionRequest {
                    task_id: task_id.hyphenated().to_string(),
                    started_at_epoch_ms: operation_now.timestamp_millis(),
                    ended_at_epoch_ms: None,
                    expected_actual_work_seconds: if task_id == fixed_id || task_id == repetitive_id
                    {
                        300
                    } else {
                        0
                    },
                    record_elapsed_seconds: false,
                },
            )
            .unwrap();
    }

    let report = service
        .list_completed_tasks_at(operation_now, NaiveDate::from_ymd_opt(2026, 9, 5).unwrap())
        .unwrap()
        .data;

    for (task_id, expected_kind) in [
        (fixed_id, TaskDisplayKind::Fixed),
        (fixed_repetitive_id, TaskDisplayKind::Fixed),
        (repetitive_id, TaskDisplayKind::Repetitive),
        (single_id, TaskDisplayKind::NonRepetitive),
    ] {
        let row = report
            .rows
            .iter()
            .find(|row| row.task_id == task_id.hyphenated().to_string())
            .unwrap();
        assert_eq!(row.task_display_kind, expected_kind);
    }
}

#[test]
fn serviceはweb_lock競合をrepository読込前にtyped_errorで返す() {
    let now = Local.with_ymd_and_hms(2026, 9, 5, 19, 0, 59).unwrap();
    let fixture = WebReadServiceFixture::new();
    let _cli_lock = StorageLock::acquire(&fixture.storage, LockMode::Cli).unwrap();
    let mut service = WebService::new(fixture.storage.clone(), fixture.config());

    let error = service.bootstrap_at(now).unwrap_err();

    match error {
        WebReadError::Lock(source) => {
            assert_eq!(source.kind(), StorageLockErrorKind::Contended);
            assert_eq!(source.path(), fixture.storage.join(".lock"));
        }
        other => panic!("unexpected error: {other:?}"),
    }
}

#[test]
fn serviceはbusy_time_slot読込失敗を元情報付きtyped_errorで返す() {
    let now = Local.with_ymd_and_hms(2026, 9, 5, 19, 0, 59).unwrap();
    let fixture = WebReadServiceFixture::new();
    let missing = fixture.root.join("missing.yaml");
    let config = SchronuConfig {
        busy_time_slots_yaml_path: missing.clone(),
        ..fixture.config()
    };
    let mut service = WebService::new(fixture.storage.clone(), config);

    let error = service.bootstrap_at(now).unwrap_err();

    match error {
        WebReadError::BusyTimeSlots(source) => {
            assert_eq!(source.path(), missing);
            assert_eq!(source.field_path(), "$");
            assert!(source.source().is_some());
        }
        other => panic!("unexpected error: {other:?}"),
    }
}

#[test]
fn create_taskは選択した論理日の06時を保留解除時刻として保存する() {
    for (creation_day, hour, minute, expected_day) in [
        (TaskCreationDay::Today, 5, 59, 4),
        (TaskCreationDay::Today, 6, 0, 5),
        (TaskCreationDay::SevenDaysLater, 5, 59, 11),
        (TaskCreationDay::SevenDaysLater, 6, 0, 12),
    ] {
        let operation_now = Local.with_ymd_and_hms(2026, 9, 5, hour, minute, 0).unwrap();
        let fixture = WebReadServiceFixture::new();
        let mut service = WebService::new(fixture.storage.clone(), fixture.config());

        let (snapshot, task_id, pending_until_epoch_ms) = service
            .create_task_at(
                operation_now,
                "contract task".to_owned(),
                Some(25),
                creation_day,
            )
            .unwrap();

        let pending_until = Local
            .with_ymd_and_hms(2026, 9, expected_day, 6, 0, 0)
            .unwrap();
        assert_eq!(
            snapshot.observed_at_epoch_ms,
            operation_now.timestamp_millis()
        );
        assert_eq!(pending_until_epoch_ms, pending_until.timestamp_millis());
        let mut repository = TaskRepository::new(fixture.storage.to_str().unwrap());
        repository.reload_if_changed(operation_now).unwrap();
        let task = repository
            .get_by_id(Uuid::parse_str(&task_id).unwrap())
            .unwrap()
            .unwrap();
        assert_eq!(task.get_name().unwrap(), "contract task");
        assert_eq!(task.get_estimated_work_seconds().unwrap(), 25 * 60);
        assert_eq!(task.get_orig_status().unwrap(), Status::Pending);
        assert_eq!(task.get_pending_until().unwrap(), pending_until);
    }
}

#[test]
fn create_taskは不正な名前と見積で保存しない() {
    let operation_now = Local.with_ymd_and_hms(2026, 9, 5, 19, 0, 0).unwrap();
    let fixture = WebReadServiceFixture::new();
    let mut service = WebService::new(fixture.storage.clone(), fixture.config());

    for (name, minutes) in [(" ", None), ("123", None), ("contract task", Some(-1))] {
        assert!(matches!(
            service.create_task_at(
                operation_now,
                name.to_owned(),
                minutes,
                TaskCreationDay::SevenDaysLater
            ),
            Err(WebReadError::Application(_))
        ));
    }
    assert!(!fixture.storage.join(".revision").exists());
}

#[test]
fn create_taskは見積省略で15分にする() {
    let operation_now = Local.with_ymd_and_hms(2026, 9, 5, 19, 0, 0).unwrap();
    let fixture = WebReadServiceFixture::new();
    let mut service = WebService::new(fixture.storage.clone(), fixture.config());
    let (_, task_id, _) = service
        .create_task_at(
            operation_now,
            "default estimate task".to_owned(),
            None,
            TaskCreationDay::SevenDaysLater,
        )
        .unwrap();
    let mut repository = TaskRepository::new(fixture.storage.to_str().unwrap());
    repository.reload_if_changed(operation_now).unwrap();
    let task = repository
        .get_by_id(Uuid::parse_str(&task_id).unwrap())
        .unwrap()
        .unwrap();
    assert_eq!(task.get_estimated_work_seconds().unwrap(), 15 * 60);
}

#[test]
fn defer_taskは未来の表示日の翌日の空き時刻まで延期して1回保存する() {
    let seeded_at = Local.with_ymd_and_hms(2026, 9, 8, 18, 0, 0).unwrap();
    let operation_now = Local.with_ymd_and_hms(2026, 9, 5, 19, 0, 59).unwrap();
    let expected_until = Local.with_ymd_and_hms(2026, 9, 9, 8, 0, 0).unwrap();
    let fixture = WebReadServiceFixture::new();
    fs::write(
        &fixture.busy_time_slots,
        weekly_busy_time_slots_yaml(|day| match day {
            Weekday::Wed => &[("05:30", 120), ("07:00", 45), ("07:45", 15)],
            _ => &[],
        }),
    )
    .unwrap();
    let task_id = fixture.seed_unconstrained_task(seeded_at);
    let revision_before = fs::read(fixture.storage.join(".revision")).unwrap();
    let mut service = WebService::new(fixture.storage.clone(), fixture.config());
    let selected_date = seeded_at.date_naive();
    let rows = service
        .list_tasks_at(operation_now, selected_date)
        .unwrap()
        .data;
    let plan = rows[0].defer_plan.as_ref().unwrap();
    assert_eq!(plan.mode, DeferModeDto::Normal);
    assert_eq!(
        plan.requested_pending_until_epoch_ms,
        expected_until.timestamp_millis()
    );

    let response = service
        .defer_task_at(
            operation_now,
            DeferTaskRequest {
                task_id: task_id.to_string(),
                selected_logical_date: selected_date.to_string(),
                expected_plan: DeferPlanRequest {
                    mode: DeferMode::Normal,
                    requested_pending_until_epoch_ms: plan.requested_pending_until_epoch_ms,
                    effective_pending_until_epoch_ms: None,
                    repetition_interval_days: None,
                },
            },
        )
        .unwrap();

    assert_eq!(
        response.observed_at_epoch_ms,
        operation_now.timestamp_millis()
    );
    assert_ne!(
        fs::read(fixture.storage.join(".revision")).unwrap(),
        revision_before
    );
    let mut repository = TaskRepository::new(fixture.storage.to_str().unwrap());
    repository.reload_if_changed(operation_now).unwrap();
    let task = repository.get_by_id(task_id).unwrap().unwrap();
    assert_eq!(task.get_orig_status().unwrap(), Status::Pending);
    assert_eq!(task.get_pending_until().unwrap(), expected_until);
}

#[test]
fn defer_taskは空きのない日を繰り越し固定予定変更後の古い案では保存しない() {
    let now = Local.with_ymd_and_hms(2026, 9, 5, 12, 0, 0).unwrap();
    let fixture = WebReadServiceFixture::new();
    let task_id = fixture.seed_unconstrained_task(now);
    let mut config = fixture.config();
    config.end_of_day_offset_minutes = -360;
    let mut service = WebService::new(fixture.storage.clone(), config);
    let write_week = |monday_morning_minutes| {
        let monday = [("05:30", monday_morning_minutes)];
        fs::write(
            &fixture.busy_time_slots,
            weekly_busy_time_slots_yaml(|day| match day {
                Weekday::Sun => &[("06:00", 720)],
                Weekday::Mon => &monday,
                _ => &[],
            }),
        )
        .unwrap();
    };
    write_week(120);
    let date = now.date_naive();
    let rows = service.list_tasks_at(now, date).unwrap().data;
    let plan = rows[0].defer_plan.as_ref().unwrap();
    let expected = Local.with_ymd_and_hms(2026, 9, 7, 7, 30, 0).unwrap();
    assert_eq!(plan.mode, DeferModeDto::Normal);
    assert_eq!(
        plan.requested_pending_until_epoch_ms,
        expected.timestamp_millis()
    );
    let request = DeferTaskRequest {
        task_id: task_id.to_string(),
        selected_logical_date: date.to_string(),
        expected_plan: DeferPlanRequest {
            mode: DeferMode::Normal,
            requested_pending_until_epoch_ms: plan.requested_pending_until_epoch_ms,
            effective_pending_until_epoch_ms: None,
            repetition_interval_days: None,
        },
    };
    let before = fixture.persisted_bytes();

    write_week(180);
    assert!(matches!(
        service.defer_task_at(now, request.clone()),
        Err(WebReadError::Application(
            crate::application::task_use_case::ApplicationError::DeferPlanChanged {
                actual: Some(DeferMode::Normal),
                ..
            }
        ))
    ));
    let rows = service.list_tasks_at(now, date).unwrap().data;
    assert_eq!(
        rows[0]
            .defer_plan
            .as_ref()
            .unwrap()
            .requested_pending_until_epoch_ms,
        (expected + Duration::hours(1)).timestamp_millis()
    );
    assert_eq!(fixture.persisted_bytes(), before);

    fs::write(
        &fixture.busy_time_slots,
        weekly_busy_time_slots_yaml(|_| &[("06:00", 720)]),
    )
    .unwrap();
    let rows = service.list_tasks_at(now, date).unwrap().data;
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].defer_plan, None);
    assert!(matches!(
        service.defer_task_at(now, request),
        Err(WebReadError::Application(
            crate::application::task_use_case::ApplicationError::DeferPlanChanged {
                actual: None,
                ..
            }
        ))
    ));
    assert_eq!(fixture.persisted_bytes(), before);
}

#[test]
fn defer_taskは次周期の空きを再確認して開始時刻と別に保存する() {
    let now = Local.with_ymd_and_hms(2026, 9, 5, 16, 0, 0).unwrap();
    let date = now.date_naive();
    let fixture = WebReadServiceFixture::new();
    let (_, task_id) = fixture.seed_repetition_task(now);
    let mut service = WebService::new(fixture.storage.clone(), fixture.config());
    let write_week = |saturday_busy_minutes| {
        let saturday_slots = [("19:00", saturday_busy_minutes)];
        fs::write(
            &fixture.busy_time_slots,
            weekly_busy_time_slots_yaml(|day| match day {
                Weekday::Sat => &saturday_slots,
                _ => &[],
            }),
        )
        .unwrap();
    };

    write_week(15);
    let rows = service.list_tasks_at(now, date).unwrap().data;
    let task_id_text = task_id.to_string();
    let plan = rows
        .iter()
        .find(|row| row.task.task_id.as_deref() == Some(task_id_text.as_str()))
        .unwrap()
        .defer_plan
        .as_ref()
        .unwrap();
    assert_eq!(plan.mode, DeferModeDto::RoutinePeriod);
    assert_eq!(plan.repetition_interval_days, Some(7));
    assert_eq!(plan.effective_pending_until_epoch_ms, None);
    assert_eq!(
        plan.requested_pending_until_epoch_ms,
        Local
            .with_ymd_and_hms(2026, 9, 6, 6, 0, 0)
            .unwrap()
            .timestamp_millis()
    );
    let request = DeferTaskRequest {
        task_id: task_id_text.clone(),
        selected_logical_date: date.to_string(),
        expected_plan: DeferPlanRequest {
            mode: DeferMode::RoutinePeriod,
            requested_pending_until_epoch_ms: plan.requested_pending_until_epoch_ms,
            effective_pending_until_epoch_ms: None,
            repetition_interval_days: Some(7),
        },
    };
    let before = fixture.persisted_bytes();

    write_week(60);
    assert!(matches!(
        service.defer_task_at(now, request.clone()),
        Err(WebReadError::Application(
            ApplicationError::DeferPlanChanged {
                expected: DeferMode::RoutinePeriod,
                actual: None,
            }
        ))
    ));
    assert_eq!(fixture.persisted_bytes(), before);
    let rows = service.list_tasks_at(now, date).unwrap().data;
    let row = rows
        .iter()
        .find(|row| row.task.task_id.as_deref() == Some(task_id_text.as_str()))
        .unwrap();
    assert_eq!(row.defer_plan, None);

    write_week(25);
    service.defer_task_at(now, request).unwrap();
    let mut repository = TaskRepository::new(fixture.storage.to_str().unwrap());
    repository.reload_if_changed(now).unwrap();
    let task = repository.get_by_id(task_id).unwrap().unwrap();
    assert_eq!(task.get_orig_status().unwrap(), Status::Pending);
    assert_eq!(
        task.get_start_time().unwrap(),
        Local.with_ymd_and_hms(2026, 9, 12, 19, 0, 0).unwrap()
    );
    assert_eq!(
        task.get_deadline_time_opt().unwrap(),
        Some(Local.with_ymd_and_hms(2026, 9, 12, 20, 0, 0).unwrap())
    );
    assert_eq!(
        task.get_pending_until().unwrap(),
        Local.with_ymd_and_hms(2026, 9, 12, 19, 25, 0).unwrap()
    );
}

#[test]
fn defer_taskは短い空きから着手でき固定予定変更後の希望時刻で締切を判定する() {
    let now = Local.with_ymd_and_hms(2026, 9, 5, 12, 0, 0).unwrap();
    let date = now.date_naive();
    let opened_at = Local.with_ymd_and_hms(2026, 9, 6, 6, 0, 0).unwrap();
    let deadline = opened_at + Duration::minutes(85);
    let fixture = WebReadServiceFixture::new();
    let task_id = fixture.seed_unconstrained_task(now);
    let mut repository = TaskRepository::new(fixture.storage.to_str().unwrap());
    repository.reload_if_changed(now).unwrap();
    repository
        .get_by_id(task_id)
        .unwrap()
        .unwrap()
        .set_deadline_time_opt(Some(deadline))
        .unwrap();
    repository.save().unwrap();
    let mut service = WebService::new(fixture.storage.clone(), fixture.config());

    for (slots, expected_until, mode, effective) in [
        (&[("06:05", 85)][..], opened_at, DeferModeDto::Normal, None),
        (
            &[("05:30", 120)][..],
            opened_at + Duration::minutes(90),
            DeferModeDto::DeadlineLimited,
            Some(deadline - Duration::minutes(35)),
        ),
    ] {
        fs::write(
            &fixture.busy_time_slots,
            weekly_busy_time_slots_yaml(|_| slots),
        )
        .unwrap();
        let rows = service.list_tasks_at(now, date).unwrap().data;
        let plan = rows[0].defer_plan.as_ref().unwrap();
        assert_eq!(plan.mode, mode);
        assert_eq!(
            plan.requested_pending_until_epoch_ms,
            expected_until.timestamp_millis()
        );
        assert_eq!(
            plan.effective_pending_until_epoch_ms,
            effective.map(|time| time.timestamp_millis())
        );
    }
}

#[test]
fn defer_taskは不正uuidを保存前に拒否する() {
    let operation_now = Local.with_ymd_and_hms(2026, 9, 5, 19, 0, 59).unwrap();
    let fixture = WebReadServiceFixture::new();
    fixture.seed_fixed_task(operation_now - Duration::hours(1));
    let before = fixture.persisted_bytes();
    let mut service = WebService::new(fixture.storage.clone(), fixture.config());

    assert!(matches!(
        service.defer_task_at(
            operation_now,
            DeferTaskRequest {
                task_id: "not-a-uuid".to_owned(),
                selected_logical_date: "2026-09-05".to_owned(),
                expected_plan: DeferPlanRequest {
                    mode: DeferMode::Normal,
                    requested_pending_until_epoch_ms: operation_now.timestamp_millis(),
                    effective_pending_until_epoch_ms: None,
                    repetition_interval_days: None,
                },
            }
        ),
        Err(WebReadError::InvalidInput(_))
    ));
    assert_eq!(fixture.persisted_bytes(), before);
}

#[test]
fn defer_taskは一覧後にmodeが変わった場合に保存しない() {
    let operation_now = Local.with_ymd_and_hms(2026, 9, 5, 19, 0, 59).unwrap();
    let fixture = WebReadServiceFixture::new();
    let task_id = fixture.seed_fixed_task(operation_now - Duration::hours(1));
    let before = fixture.persisted_bytes();
    let mut service = WebService::new(fixture.storage.clone(), fixture.config());

    assert!(matches!(
        service.defer_task_at(
            operation_now,
            DeferTaskRequest {
                task_id: task_id.to_string(),
                selected_logical_date: "2026-09-05".to_owned(),
                expected_plan: DeferPlanRequest {
                    mode: DeferMode::Normal,
                    requested_pending_until_epoch_ms: Local
                        .with_ymd_and_hms(2026, 9, 6, 6, 0, 0)
                        .unwrap()
                        .timestamp_millis(),
                    effective_pending_until_epoch_ms: None,
                    repetition_interval_days: None,
                },
            }
        ),
        Err(WebReadError::Application(
            crate::application::task_use_case::ApplicationError::DeferPlanChanged {
                expected: DeferMode::Normal,
                actual: Some(DeferMode::DeadlineLimited),
            }
        ))
    ));
    assert_eq!(fixture.persisted_bytes(), before);
}

#[test]
fn defer_taskはmodeが同じでも一覧後に延期先が変わった場合に保存しない() {
    let operation_now = Local.with_ymd_and_hms(2026, 9, 5, 19, 0, 59).unwrap();
    let fixture = WebReadServiceFixture::new();
    let task_id = fixture.seed_unconstrained_task(operation_now - Duration::hours(1));
    let before = fixture.persisted_bytes();
    let mut service = WebService::new(fixture.storage.clone(), fixture.config());

    assert!(matches!(
        service.defer_task_at(
            operation_now,
            DeferTaskRequest {
                task_id: task_id.to_string(),
                selected_logical_date: "2026-09-05".to_owned(),
                expected_plan: DeferPlanRequest {
                    mode: DeferMode::Normal,
                    requested_pending_until_epoch_ms: Local
                        .with_ymd_and_hms(2026, 9, 7, 6, 0, 0)
                        .unwrap()
                        .timestamp_millis(),
                    effective_pending_until_epoch_ms: None,
                    repetition_interval_days: None,
                },
            }
        ),
        Err(WebReadError::Application(
            crate::application::task_use_case::ApplicationError::DeferPlanChanged {
                expected: DeferMode::Normal,
                actual: Some(DeferMode::Normal),
            }
        ))
    ));
    assert_eq!(fixture.persisted_bytes(), before);
}

#[test]
fn record_sessionは経過ミリ秒をfloor秒へ変換して実績を1回だけ保存する() {
    let seeded_at = Local.with_ymd_and_hms(2026, 9, 5, 18, 0, 0).unwrap();
    let operation_now =
        Local.with_ymd_and_hms(2026, 9, 5, 19, 1, 0).unwrap() + Duration::milliseconds(999);
    let fixture = WebReadServiceFixture::new();
    let task_id = fixture.seed_fixed_task(seeded_at);
    let revision_before = fs::read(fixture.storage.join(".revision")).unwrap();
    let mut service = WebService::new(fixture.storage.clone(), fixture.config());

    let started_at_epoch_ms = operation_now.timestamp_millis() - 65_999;
    let ended_at_epoch_ms = operation_now.timestamp_millis() - 5_999;
    let response = service
        .record_session_at(
            operation_now,
            RecordSessionRequest {
                task_id: task_id.hyphenated().to_string(),
                started_at_epoch_ms,
                ended_at_epoch_ms: Some(ended_at_epoch_ms),
                expected_actual_work_seconds: 300,
            },
        )
        .unwrap();

    assert_eq!(response.data.actual_work_seconds, 360);
    assert_eq!(
        response.snapshot.observed_at_epoch_ms,
        operation_now.timestamp_millis()
    );
    assert_ne!(
        fs::read(fixture.storage.join(".revision")).unwrap(),
        revision_before
    );
    let mut repository = TaskRepository::new(fixture.storage.to_str().unwrap());
    repository.reload_if_changed(operation_now).unwrap();
    assert_eq!(
        repository
            .get_by_id(task_id)
            .unwrap()
            .unwrap()
            .get_actual_work_seconds()
            .unwrap(),
        360
    );
}

#[test]
fn complete_work_sliceは完了子を1回だけ保存し再送を拒否する() {
    let seeded_at = Local.with_ymd_and_hms(2026, 9, 5, 18, 0, 0).unwrap();
    let operation_now = Local.with_ymd_and_hms(2026, 9, 5, 19, 1, 0).unwrap();
    let fixture = WebReadServiceFixture::new();
    let task_id = fixture.seed_fixed_task_with_work(seeded_at, 0, 300, false);
    let request = RecordSessionRequest {
        task_id: task_id.to_string(),
        started_at_epoch_ms: operation_now.timestamp_millis() - 15 * 60 * 1_000,
        ended_at_epoch_ms: Some(operation_now.timestamp_millis()),
        expected_actual_work_seconds: 300,
    };
    let mut service = WebService::new(fixture.storage.clone(), fixture.config());
    service
        .complete_work_slice_at(operation_now, request.clone())
        .unwrap();
    let after_first = fixture.persisted_bytes();
    assert!(service
        .complete_work_slice_at(operation_now, request)
        .is_err());
    assert_eq!(fixture.persisted_bytes(), after_first);

    let mut repository = TaskRepository::new(fixture.storage.to_str().unwrap());
    repository.reload_if_changed(operation_now).unwrap();
    let parent = repository.get_by_id(task_id).unwrap().unwrap();
    assert_eq!(parent.get_estimated_work_seconds().unwrap(), 0);
    assert_eq!(parent.get_actual_work_seconds().unwrap(), 300);
    assert_eq!(parent.get_children().unwrap().len(), 1);
    let child = parent.get_children().unwrap().remove(0);
    assert_eq!(child.get_estimated_work_seconds().unwrap(), 1);
    assert_eq!(child.get_actual_work_seconds().unwrap(), 900);
    assert_eq!(child.get_status().unwrap(), Status::Done);
}

#[test]
fn record_sessionの二重送信は競合となり2回目は保存しない() {
    let seeded_at = Local.with_ymd_and_hms(2026, 9, 5, 18, 0, 0).unwrap();
    let operation_now = Local.with_ymd_and_hms(2026, 9, 5, 19, 1, 0).unwrap();
    let fixture = WebReadServiceFixture::new();
    let task_id = fixture.seed_fixed_task(seeded_at);
    let request = RecordSessionRequest {
        task_id: task_id.hyphenated().to_string(),
        started_at_epoch_ms: operation_now.timestamp_millis() - 60_000,
        ended_at_epoch_ms: None,
        expected_actual_work_seconds: 300,
    };
    let mut service = WebService::new(fixture.storage.clone(), fixture.config());
    service
        .record_session_at(operation_now, request.clone())
        .unwrap();
    let after_first = fixture.persisted_bytes();

    let error = service
        .record_session_at(operation_now, request)
        .unwrap_err();

    assert!(matches!(
        error,
        WebReadError::Application(
            crate::application::task_use_case::ApplicationError::ActualWorkConflict { .. }
        )
    ));
    assert_eq!(fixture.persisted_bytes(), after_first);
}

#[test]
fn record_sessionはwire入力errorを分類して保存しない() {
    let operation_now = Local.with_ymd_and_hms(2026, 9, 5, 19, 1, 0).unwrap();
    let fixture = WebReadServiceFixture::new();
    fixture.seed_fixed_task(operation_now - Duration::hours(1));
    let before = fixture.persisted_bytes();
    let mut service = WebService::new(fixture.storage.clone(), fixture.config());

    for request in [
        RecordSessionRequest {
            task_id: "not-a-uuid".to_string(),
            started_at_epoch_ms: operation_now.timestamp_millis(),
            ended_at_epoch_ms: None,
            expected_actual_work_seconds: 0,
        },
        RecordSessionRequest {
            task_id: Uuid::new_v4().to_string(),
            started_at_epoch_ms: operation_now.timestamp_millis() + 1,
            ended_at_epoch_ms: None,
            expected_actual_work_seconds: 0,
        },
        RecordSessionRequest {
            task_id: Uuid::new_v4().to_string(),
            started_at_epoch_ms: i64::MIN,
            ended_at_epoch_ms: None,
            expected_actual_work_seconds: 0,
        },
        RecordSessionRequest {
            task_id: Uuid::new_v4().to_string(),
            started_at_epoch_ms: operation_now.timestamp_millis(),
            ended_at_epoch_ms: None,
            expected_actual_work_seconds: -1,
        },
        RecordSessionRequest {
            task_id: Uuid::new_v4().to_string(),
            started_at_epoch_ms: operation_now.timestamp_millis(),
            ended_at_epoch_ms: Some(operation_now.timestamp_millis() - 1),
            expected_actual_work_seconds: 0,
        },
        RecordSessionRequest {
            task_id: Uuid::new_v4().to_string(),
            started_at_epoch_ms: operation_now.timestamp_millis(),
            ended_at_epoch_ms: Some(i64::MAX),
            expected_actual_work_seconds: 0,
        },
    ] {
        assert!(matches!(
            service.record_session_at(operation_now, request),
            Err(WebReadError::InvalidInput(_))
        ));
    }
    assert_eq!(fixture.persisted_bytes(), before);
}

#[test]
fn record_sessionはbrowser時計がserverより進んでいてもclickまでの経過秒を保存する() {
    let operation_now = Local.with_ymd_and_hms(2026, 9, 5, 19, 1, 0).unwrap();
    let browser_ended_at = operation_now + Duration::minutes(5);
    let fixture = WebReadServiceFixture::new();
    let task_id = fixture.seed_fixed_task(operation_now - Duration::hours(1));
    let mut service = WebService::new(fixture.storage.clone(), fixture.config());

    let response = service
        .record_session_at(
            operation_now,
            RecordSessionRequest {
                task_id: task_id.to_string(),
                started_at_epoch_ms: browser_ended_at.timestamp_millis() - 60_000,
                ended_at_epoch_ms: Some(browser_ended_at.timestamp_millis()),
                expected_actual_work_seconds: 300,
            },
        )
        .unwrap();

    assert_eq!(response.data.actual_work_seconds, 360);
}

#[test]
fn record_sessionは日時として表現不能な開始epochを保存前に拒否する() {
    let operation_now = Local.with_ymd_and_hms(2026, 9, 5, 19, 1, 0).unwrap();
    let fixture = WebReadServiceFixture::new();
    let task_id = fixture.seed_fixed_task(operation_now - Duration::hours(1));
    let before = fixture.persisted_bytes();
    let mut service = WebService::new(fixture.storage.clone(), fixture.config());

    let error = service
        .record_session_at(
            operation_now,
            RecordSessionRequest {
                task_id: task_id.to_string(),
                started_at_epoch_ms: i64::MIN / 2,
                ended_at_epoch_ms: None,
                expected_actual_work_seconds: 300,
            },
        )
        .unwrap_err();

    assert!(matches!(error, WebReadError::InvalidInput(_)));
    assert_eq!(fixture.persisted_bytes(), before);
}

#[test]
fn record_sessionはsnapshot失敗時のmutationを後続requestへ持ち越さない() {
    let operation_now = Local.with_ymd_and_hms(2026, 9, 5, 19, 1, 0).unwrap();
    let fixture = WebReadServiceFixture::new();
    let task_id = fixture.seed_fixed_task_with_actual(operation_now - Duration::hours(1), 0, false);
    let before = fixture.persisted_bytes();
    let mut config = fixture.config();
    config.end_of_day_offset_minutes = i64::MAX;
    let mut service = WebService::new(fixture.storage.clone(), config);
    let request = RecordSessionRequest {
        task_id: task_id.to_string(),
        started_at_epoch_ms: operation_now.timestamp_millis() - 1_000,
        ended_at_epoch_ms: None,
        expected_actual_work_seconds: 0,
    };

    let first = service
        .record_session_at(operation_now, request.clone())
        .unwrap_err();
    let second = service
        .record_session_at(operation_now, request)
        .unwrap_err();

    assert!(matches!(
        first,
        WebReadError::Application(
            crate::application::task_use_case::ApplicationError::LogicalDateEndOutOfRange { .. }
        )
    ));
    assert!(matches!(
        second,
        WebReadError::Application(
            crate::application::task_use_case::ApplicationError::LogicalDateEndOutOfRange { .. }
        )
    ));
    assert_eq!(fixture.persisted_bytes(), before);
}

#[test]
fn record_sessionは未知taskと完了済みtaskと競合と加算overflowで保存しない() {
    let operation_now = Local.with_ymd_and_hms(2026, 9, 5, 19, 1, 0).unwrap();

    for (actual_work_seconds, completed, task_id, expected_kind) in [
        (300, false, Uuid::new_v4(), "not_found"),
        (300, true, Uuid::from_u128(0x2026_0905), "completed"),
        (300, false, Uuid::from_u128(0x2026_0905), "conflict"),
        (i64::MAX, false, Uuid::from_u128(0x2026_0905), "overflow"),
    ] {
        let fixture = WebReadServiceFixture::new();
        fixture.seed_fixed_task_with_actual(
            operation_now - Duration::hours(1),
            actual_work_seconds,
            completed,
        );
        let before = fixture.persisted_bytes();
        let mut service = WebService::new(fixture.storage.clone(), fixture.config());
        let expected = if expected_kind == "conflict" {
            actual_work_seconds - 1
        } else {
            actual_work_seconds
        };
        let started_at_epoch_ms = if expected_kind == "overflow" {
            operation_now.timestamp_millis() - 1_000
        } else {
            operation_now.timestamp_millis()
        };

        let error = service
            .record_session_at(
                operation_now,
                RecordSessionRequest {
                    task_id: task_id.to_string(),
                    started_at_epoch_ms,
                    ended_at_epoch_ms: None,
                    expected_actual_work_seconds: expected,
                },
            )
            .unwrap_err();

        let application_error = match error {
            WebReadError::Application(error) => error,
            other => panic!("unexpected error: {other:?}"),
        };
        assert!(matches!(
            (expected_kind, application_error),
            (
                "not_found",
                crate::application::task_use_case::ApplicationError::TaskNotFound(_)
            ) | (
                "completed",
                crate::application::task_use_case::ApplicationError::TaskAlreadyCompleted(_),
            ) | (
                "conflict",
                crate::application::task_use_case::ApplicationError::ActualWorkConflict { .. },
            ) | (
                "overflow",
                crate::application::task_use_case::ApplicationError::InvalidInput {
                    field: "additional_actual_work_seconds",
                    reason: "actual work seconds overflow",
                },
            )
        ));
        assert_eq!(fixture.persisted_bytes(), before);
    }
}

#[test]
fn complete_session_returns_cli_parent_handoff() {
    for record_elapsed_seconds in [true, false] {
        for (parent_status, future_start, sibling_status, returns_parent) in [
            (Status::Todo, false, None, true),
            (Status::Pending, false, None, true),
            (Status::Todo, true, None, true),
            (Status::Todo, false, Some(Status::Done), true),
            (Status::Todo, false, Some(Status::Todo), false),
            (Status::Todo, false, Some(Status::Pending), false),
        ] {
            let now = Local.with_ymd_and_hms(2026, 9, 5, 19, 0, 0).unwrap();
            let fixture = WebReadServiceFixture::new();
            let parent_id = Uuid::new_v4();
            let parent = TaskHandle::with_identity("handoff parent", parent_id, now).unwrap();
            parent.set_estimated_work_seconds(600).unwrap();
            parent.set_actual_work_seconds(120).unwrap();
            parent.set_orig_status(parent_status).unwrap();
            if parent_status == Status::Pending {
                parent.set_pending_until(now + Duration::days(2)).unwrap();
            }
            if future_start {
                parent.set_start_time(now + Duration::hours(1)).unwrap();
            }
            let child_id = Uuid::new_v4();
            parent
                .create_child(TaskAttr::with_identity("completed child", child_id, now))
                .unwrap();
            if let Some(status) = sibling_status {
                let sibling = parent
                    .create_child(TaskAttr::with_identity(
                        "sibling contract",
                        Uuid::new_v4(),
                        now,
                    ))
                    .unwrap();
                sibling.set_orig_status(status).unwrap();
                if status == Status::Pending {
                    sibling.set_pending_until(now + Duration::hours(1)).unwrap();
                }
            }
            let mut repository = TaskRepository::new(fixture.storage.to_str().unwrap());
            repository.sync_clock(now).unwrap();
            repository.load().unwrap();
            repository.start_new_project(parent).unwrap();
            repository.save().unwrap();
            let mut service = WebService::new(fixture.storage.clone(), fixture.config());
            let response = service
                .complete_session_at(
                    now,
                    CompleteSessionRequest {
                        task_id: child_id.to_string(),
                        started_at_epoch_ms: now.timestamp_millis() - 60_000,
                        ended_at_epoch_ms: None,
                        expected_actual_work_seconds: 0,
                        record_elapsed_seconds,
                    },
                )
                .unwrap();
            let value = serde_json::to_value(response).unwrap();
            if returns_parent {
                assert_eq!(value["data"]["task_id"], parent_id.to_string());
                assert_eq!(value["data"]["task_name"], "handoff parent");
                assert_eq!(
                    value["data"]["start_time_epoch_ms"],
                    (if future_start {
                        now + Duration::hours(1)
                    } else {
                        now
                    })
                    .timestamp_millis()
                );
                assert_eq!(value["data"]["estimated_work_seconds"], 600);
                assert_eq!(value["data"]["actual_work_seconds"], 120);
                if parent_status == Status::Pending {
                    assert_eq!(
                        value["data"]["pending_until_epoch_ms"],
                        (now + Duration::days(2)).timestamp_millis()
                    );
                } else {
                    assert!(value["data"]["pending_until_epoch_ms"].is_null());
                }
            } else {
                assert!(value["data"].is_null());
            }
        }
    }
}

#[test]
fn complete_sessionは経過秒加算と完了を1回の保存で反映して親なしでは移行先を返さない() {
    let seeded_at = Local.with_ymd_and_hms(2026, 9, 5, 18, 0, 0).unwrap();
    let operation_now =
        Local.with_ymd_and_hms(2026, 9, 5, 19, 1, 0).unwrap() + Duration::milliseconds(999);
    let fixture = WebReadServiceFixture::new();
    let task_id = fixture.seed_fixed_task_with_work(seeded_at, 0, 300, false);
    let mut service = WebService::new(fixture.storage.clone(), fixture.config());

    let started_at_epoch_ms = operation_now.timestamp_millis() - 65_999;
    let ended_at_epoch_ms = operation_now.timestamp_millis() - 5_999;
    let response = service
        .complete_session_at(
            operation_now,
            CompleteSessionRequest {
                task_id: task_id.to_string(),
                started_at_epoch_ms,
                ended_at_epoch_ms: Some(ended_at_epoch_ms),
                expected_actual_work_seconds: 300,
                record_elapsed_seconds: true,
            },
        )
        .unwrap();

    assert_eq!(
        response.snapshot.observed_at_epoch_ms,
        operation_now.timestamp_millis()
    );
    assert_eq!(response.snapshot.logical_date, "2026-09-05");
    assert_eq!(response.data, None);
    let mut repository = TaskRepository::new(fixture.storage.to_str().unwrap());
    repository.reload_if_changed(operation_now).unwrap();
    let completed = repository.get_by_id(task_id).unwrap().unwrap();
    assert_eq!(completed.get_actual_work_seconds().unwrap(), 360);
    assert_eq!(completed.get_status().unwrap(), Status::Done);
    assert_eq!(completed.get_estimated_work_seconds().unwrap(), 1);
    assert_eq!(
        completed
            .get_end_time_opt()
            .unwrap()
            .map(|finished_at| finished_at.timestamp()),
        Some(ended_at_epoch_ms / 1_000)
    );
}

#[test]
fn complete_sessionはbrowser時計がserverより進んでいても未来の完了時刻を保存しない() {
    let operation_now = Local.with_ymd_and_hms(2026, 9, 5, 19, 1, 0).unwrap();
    let browser_ended_at = operation_now + Duration::minutes(5);

    for (record_elapsed_seconds, expected_actual_work_seconds) in [(true, 360), (false, 300)] {
        let fixture = WebReadServiceFixture::new();
        let task_id = fixture.seed_fixed_task(operation_now - Duration::hours(1));
        let mut service = WebService::new(fixture.storage.clone(), fixture.config());

        service
            .complete_session_at(
                operation_now,
                CompleteSessionRequest {
                    task_id: task_id.to_string(),
                    started_at_epoch_ms: browser_ended_at.timestamp_millis() - 60_000,
                    ended_at_epoch_ms: Some(browser_ended_at.timestamp_millis()),
                    expected_actual_work_seconds: 300,
                    record_elapsed_seconds,
                },
            )
            .unwrap();

        let mut repository = TaskRepository::new(fixture.storage.to_str().unwrap());
        repository.reload_if_changed(operation_now).unwrap();
        let completed = repository.get_by_id(task_id).unwrap().unwrap();
        assert_eq!(completed.get_estimated_work_seconds().unwrap(), 30 * 60);
        assert_eq!(
            completed.get_actual_work_seconds().unwrap(),
            expected_actual_work_seconds
        );
        assert_eq!(
            completed
                .get_end_time_opt()
                .unwrap()
                .map(|finished_at| finished_at.timestamp()),
            Some(operation_now.timestamp())
        );
    }
}

#[test]
fn complete_sessionは計測破棄指定時に実績を加算せずtaskを完了する() {
    let seeded_at = Local.with_ymd_and_hms(2026, 9, 5, 18, 0, 0).unwrap();
    let operation_now = Local.with_ymd_and_hms(2026, 9, 5, 19, 1, 0).unwrap();
    let fixture = WebReadServiceFixture::new();
    let task_id = fixture.seed_fixed_task_with_work(seeded_at, 0, 300, false);
    let mut service = WebService::new(fixture.storage.clone(), fixture.config());

    service
        .complete_session_at(
            operation_now,
            CompleteSessionRequest {
                task_id: task_id.to_string(),
                started_at_epoch_ms: i64::MAX,
                ended_at_epoch_ms: None,
                expected_actual_work_seconds: 300,
                record_elapsed_seconds: false,
            },
        )
        .unwrap();

    let mut repository = TaskRepository::new(fixture.storage.to_str().unwrap());
    repository.reload_if_changed(operation_now).unwrap();
    let completed = repository.get_by_id(task_id).unwrap().unwrap();
    assert_eq!(completed.get_actual_work_seconds().unwrap(), 300);
    assert_eq!(completed.get_status().unwrap(), Status::Done);
    assert_eq!(completed.get_estimated_work_seconds().unwrap(), 1);
    assert_eq!(
        completed
            .get_end_time_opt()
            .unwrap()
            .map(|finished_at| finished_at.timestamp()),
        Some(operation_now.timestamp())
    );
}

#[test]
fn complete_sessionは計測破棄指定でも期待実績競合時に状態を変更しない() {
    let operation_now = Local.with_ymd_and_hms(2026, 9, 5, 19, 1, 0).unwrap();
    let fixture = WebReadServiceFixture::new();
    let task_id =
        fixture.seed_fixed_task_with_work(operation_now - Duration::hours(1), 0, 300, false);
    let before = fixture.persisted_bytes();
    let mut service = WebService::new(fixture.storage.clone(), fixture.config());

    let error = service
        .complete_session_at(
            operation_now,
            CompleteSessionRequest {
                task_id: task_id.to_string(),
                started_at_epoch_ms: i64::MAX,
                ended_at_epoch_ms: Some(operation_now.timestamp_millis() + 300_000),
                expected_actual_work_seconds: 299,
                record_elapsed_seconds: false,
            },
        )
        .unwrap_err();

    assert!(matches!(
        error,
        WebReadError::Application(
            crate::application::task_use_case::ApplicationError::ActualWorkConflict { .. }
        )
    ));
    assert_eq!(fixture.persisted_bytes(), before);
}

#[test]
fn complete_sessionは期待実績競合時にtaskと永続dataを変更しない() {
    let operation_now = Local.with_ymd_and_hms(2026, 9, 5, 19, 1, 0).unwrap();
    let fixture = WebReadServiceFixture::new();
    let task_id =
        fixture.seed_fixed_task_with_work(operation_now - Duration::hours(1), 0, 300, false);
    let before = fixture.persisted_bytes();
    let mut service = WebService::new(fixture.storage.clone(), fixture.config());

    let error = service
        .complete_session_at(
            operation_now,
            CompleteSessionRequest {
                task_id: task_id.to_string(),
                started_at_epoch_ms: operation_now.timestamp_millis() + 240_000,
                ended_at_epoch_ms: Some(operation_now.timestamp_millis() + 300_000),
                expected_actual_work_seconds: 299,
                record_elapsed_seconds: true,
            },
        )
        .unwrap_err();

    assert!(matches!(
        error,
        WebReadError::Application(
            crate::application::task_use_case::ApplicationError::ActualWorkConflict { .. }
        )
    ));
    assert_eq!(fixture.persisted_bytes(), before);
}

#[test]
fn duration_statistics_exclusion_web_retry_preserves_record_or_discard_choice() {
    let operation_now = Local.with_ymd_and_hms(2026, 9, 5, 19, 1, 0).unwrap();
    for (record_elapsed_seconds, expected_actual_work_seconds, expected_statistics) in
        [(true, 301, (1, 301.0, 0.0)), (false, 300, (0, 0.0, 0.0))]
    {
        let fixture = WebReadServiceFixture::new();
        let (parent_id, child_id) =
            fixture.seed_repetition_task(operation_now - Duration::hours(1));
        let mut service = WebService::new(fixture.storage.clone(), fixture.config());

        let mut request = CompleteSessionRequest {
            task_id: child_id.to_string(),
            started_at_epoch_ms: operation_now.timestamp_millis() - 1_000,
            ended_at_epoch_ms: Some(operation_now.timestamp_millis()),
            expected_actual_work_seconds: 299,
            record_elapsed_seconds,
        };
        let before = fixture.persisted_bytes();
        assert!(matches!(
            service.complete_session_at(operation_now, request.clone()),
            Err(WebReadError::Application(
                crate::application::task_use_case::ApplicationError::ActualWorkConflict { .. }
            ))
        ));
        assert_eq!(fixture.persisted_bytes(), before);
        request.expected_actual_work_seconds = 300;
        let response = service.complete_session_at(operation_now, request).unwrap();

        assert_eq!(response.data, None);
        let mut repository = TaskRepository::new(fixture.storage.to_str().unwrap());
        repository.reload_if_changed(operation_now).unwrap();
        let parent = repository.get_by_id(parent_id).unwrap().unwrap();
        assert_eq!(
            parent.duration_statistics().unwrap().values(),
            expected_statistics
        );
        let children = parent.get_children().unwrap();
        assert_eq!(children.len(), 2);
        let completed = repository.get_by_id(child_id).unwrap().unwrap();
        assert_eq!(completed.get_status().unwrap(), Status::Done);
        assert_eq!(
            completed.get_actual_work_seconds().unwrap(),
            expected_actual_work_seconds
        );
        assert!(children
            .iter()
            .any(|child| child.get_id().unwrap() != child_id));
    }
}

#[test]
fn duration_statistics_exclusion_survives_reload_and_only_skips_the_affected_occurrence() {
    use crate::entity::task::DurationStatistics;

    let now = Local.with_ymd_and_hms(2026, 9, 5, 19, 0, 0).unwrap();
    let fixture = WebReadServiceFixture::new();
    let (source_id, body_id) = fixture.seed_repetition_task(now);
    let mut repository = TaskRepository::new(fixture.storage.to_str().unwrap());
    repository.reload_if_changed(now).unwrap();
    let source = repository.get_by_id(source_id).unwrap().unwrap();
    let history = DurationStatistics::new(2, 500.0, 20_000.0).unwrap();
    source.set_duration_statistics(history).unwrap();
    let body = repository.get_by_id(body_id).unwrap().unwrap();
    let step_id = Uuid::new_v4();
    let leaf_id = Uuid::new_v4();
    let step = body
        .create_child(TaskAttr::with_identity("step", step_id, now))
        .unwrap();
    let leaf = step
        .create_child(TaskAttr::with_identity("leaf", leaf_id, now))
        .unwrap();
    leaf.set_actual_work_seconds(120).unwrap();
    repository.save().unwrap();

    // Open a new service for each operation to exercise the saved YAML.
    let complete = |id: Uuid, expected: i64, measured: Option<i64>| {
        WebService::new(fixture.storage.clone(), fixture.config())
            .complete_session_at(
                now,
                CompleteSessionRequest {
                    task_id: id.to_string(),
                    started_at_epoch_ms: now.timestamp_millis() - measured.unwrap_or(0) * 1_000,
                    ended_at_epoch_ms: Some(now.timestamp_millis()),
                    expected_actual_work_seconds: expected,
                    record_elapsed_seconds: measured.is_some(),
                },
            )
            .unwrap();
    };
    complete(leaf_id, 120, None);
    complete(step_id, 0, Some(40));
    complete(body_id, 300, Some(20));
    repository.reload_if_changed(now).unwrap();
    let source = repository.get_by_id(source_id).unwrap().unwrap();
    assert_eq!(source.duration_statistics().unwrap(), history);
    // The accounted total is 320 + 40 + 120. The estimate moves from 600 to 570.
    assert_eq!(source.get_estimated_work_seconds().unwrap(), 570);
    let next = source
        .get_children()
        .unwrap()
        .into_iter()
        .find(|child| child.get_orig_status().unwrap() != Status::Done)
        .unwrap();
    assert_eq!(next.get_estimated_work_seconds().unwrap(), 570);
    complete(next.get_id().unwrap(), 0, Some(800));
    repository.reload_if_changed(now).unwrap();
    assert_eq!(
        repository
            .get_by_id(source_id)
            .unwrap()
            .unwrap()
            .duration_statistics()
            .unwrap()
            .values(),
        (3, 600.0, 80_000.0)
    );
}

#[test]
fn complete_sessionは計測破棄指定でも未完了childがあれば保存しない() {
    let operation_now = Local.with_ymd_and_hms(2026, 9, 5, 19, 1, 0).unwrap();
    let fixture = WebReadServiceFixture::new();
    let parent_id = fixture.seed_fixed_task(operation_now - Duration::hours(1));
    let mut repository = TaskRepository::new(fixture.storage.to_str().unwrap());
    repository.reload_if_changed(operation_now).unwrap();
    repository
        .get_by_id(parent_id)
        .unwrap()
        .unwrap()
        .create_child(TaskAttr::with_identity(
            "undone child",
            Uuid::from_u128(0x2026_0905_0003),
            operation_now,
        ))
        .unwrap();
    repository.save().unwrap();
    let before = fixture.persisted_bytes();
    let mut service = WebService::new(fixture.storage.clone(), fixture.config());

    let error = service
        .complete_session_at(
            operation_now,
            CompleteSessionRequest {
                task_id: parent_id.to_string(),
                started_at_epoch_ms: i64::MAX,
                ended_at_epoch_ms: None,
                expected_actual_work_seconds: 300,
                record_elapsed_seconds: false,
            },
        )
        .unwrap_err();

    assert!(matches!(
        error,
        WebReadError::Application(
            crate::application::task_use_case::ApplicationError::HasUndoneChildren(id)
        ) if id == parent_id
    ));
    assert_eq!(fixture.persisted_bytes(), before);
}

#[test]
fn complete_sessionは計測破棄指定のcommit前保存失敗後に同一requestを再試行できる() {
    let operation_now = Local.with_ymd_and_hms(2026, 9, 5, 19, 1, 0).unwrap();
    let fixture = WebReadServiceFixture::new();
    let task_id =
        fixture.seed_fixed_task_with_work(operation_now - Duration::hours(1), 0, 300, false);
    let before = fixture.persisted_bytes();
    let request = CompleteSessionRequest {
        task_id: task_id.to_string(),
        started_at_epoch_ms: i64::MAX,
        ended_at_epoch_ms: None,
        expected_actual_work_seconds: 300,
        record_elapsed_seconds: false,
    };
    let io = Arc::new(RecordingIo::new(vec![FaultRule {
        operation: RecordingOperation::CreateDirectory,
        path_matcher: PathMatcher::FileName(".schronu-transactions"),
        occurrence: 1,
        error_kind: std::io::ErrorKind::Other,
        error_message: "injected pre-commit failure",
    }]));
    let mut service = WebService::new(fixture.storage.clone(), fixture.config());
    service.set_mutation_repository_factory(move |storage_path| {
        TaskRepository::new_with_storage_transaction_io(storage_path, io.clone())
    });

    assert!(matches!(
        service.complete_session_at(operation_now, request.clone()),
        Err(WebReadError::RepositorySaveFailed(_))
    ));
    assert_eq!(fixture.persisted_bytes(), before);
    service.complete_session_at(operation_now, request).unwrap();

    let mut repository = TaskRepository::new(fixture.storage.to_str().unwrap());
    repository.reload_if_changed(operation_now).unwrap();
    let completed = repository.get_by_id(task_id).unwrap().unwrap();
    assert_eq!(completed.get_actual_work_seconds().unwrap(), 300);
    assert_eq!(completed.get_status().unwrap(), Status::Done);
    assert_eq!(completed.get_estimated_work_seconds().unwrap(), 1);
}

#[test]
fn record_sessionはcommit前save失敗後に同一requestを再試行できる() {
    let operation_now = Local.with_ymd_and_hms(2026, 9, 5, 19, 1, 0).unwrap();
    let fixture = WebReadServiceFixture::new();
    let task_id = fixture.seed_fixed_task(operation_now - Duration::hours(1));
    let request = RecordSessionRequest {
        task_id: task_id.to_string(),
        started_at_epoch_ms: operation_now.timestamp_millis() - 60_000,
        ended_at_epoch_ms: None,
        expected_actual_work_seconds: 300,
    };
    let io = Arc::new(RecordingIo::new(vec![FaultRule {
        operation: RecordingOperation::CreateDirectory,
        path_matcher: PathMatcher::FileName(".schronu-transactions"),
        occurrence: 1,
        error_kind: std::io::ErrorKind::Other,
        error_message: "injected pre-commit failure",
    }]));
    let mut service = WebService::new(fixture.storage.clone(), fixture.config());
    service.set_mutation_repository_factory(move |storage_path| {
        TaskRepository::new_with_storage_transaction_io(storage_path, io.clone())
    });

    assert!(matches!(
        service.record_session_at(operation_now, request.clone()),
        Err(WebReadError::RepositorySaveFailed(_))
    ));
    assert_eq!(
        service
            .record_session_at(operation_now, request)
            .unwrap()
            .data
            .actual_work_seconds,
        360
    );
}

#[test]
fn record_sessionはcommit後save失敗で後続mutationを拒否する() {
    let operation_now = Local.with_ymd_and_hms(2026, 9, 5, 19, 1, 0).unwrap();
    let fixture = WebReadServiceFixture::new();
    let task_id = fixture.seed_fixed_task(operation_now - Duration::hours(1));
    let request = RecordSessionRequest {
        task_id: task_id.to_string(),
        started_at_epoch_ms: operation_now.timestamp_millis() - 60_000,
        ended_at_epoch_ms: None,
        expected_actual_work_seconds: 300,
    };
    let io = Arc::new(RecordingIo::new(vec![FaultRule {
        operation: RecordingOperation::WriteFile,
        path_matcher: PathMatcher::FileNamePrefix(".project.yaml."),
        occurrence: 1,
        error_kind: std::io::ErrorKind::Other,
        error_message: "injected post-commit failure",
    }]));
    let mut service = WebService::new(fixture.storage.clone(), fixture.config());
    service.set_mutation_repository_factory(move |storage_path| {
        TaskRepository::new_with_storage_transaction_io(storage_path, io.clone())
    });

    assert!(matches!(
        service.record_session_at(operation_now, request.clone()),
        Err(WebReadError::RepositoryStateUncertain(_))
    ));
    assert!(matches!(
        service.record_session_at(operation_now, request),
        Err(WebReadError::RepositoryPoisoned)
    ));
}

#[test]
fn defer_taskは未完了の子を持つ親の一覧planで先送りを保存する() {
    let now = Local.with_ymd_and_hms(2026, 9, 5, 6, 0, 0).unwrap();
    let fixture = WebReadServiceFixture::new();
    let (parent_id, child_id, _) = fixture.seed_parent_child_and_pending_leaf(now);
    let mut service = WebService::new(fixture.storage.clone(), fixture.config());
    let date = NaiveDate::from_ymd_opt(2026, 9, 5).unwrap();
    let rows = service.list_tasks_at(now, date).unwrap().data;
    let parent = rows
        .iter()
        .find(|row| row.task.task_id == Some(parent_id.to_string()))
        .unwrap();
    assert!(!parent.is_leaf);
    let plan = parent.defer_plan.as_ref().unwrap();
    let expected_until = Local.with_ymd_and_hms(2026, 9, 6, 6, 0, 0).unwrap();
    assert_eq!(
        plan.requested_pending_until_epoch_ms,
        expected_until.timestamp_millis()
    );
    let revision_before = fs::read(fixture.storage.join(".revision")).unwrap();
    service
        .defer_task_at(
            now,
            DeferTaskRequest {
                task_id: parent_id.to_string(),
                selected_logical_date: date.to_string(),
                expected_plan: DeferPlanRequest {
                    mode: DeferMode::Normal,
                    requested_pending_until_epoch_ms: plan.requested_pending_until_epoch_ms,
                    effective_pending_until_epoch_ms: plan.effective_pending_until_epoch_ms,
                    repetition_interval_days: plan.repetition_interval_days,
                },
            },
        )
        .unwrap();
    assert_ne!(
        fs::read(fixture.storage.join(".revision")).unwrap(),
        revision_before
    );
    let mut repository = TaskRepository::new(fixture.storage.to_str().unwrap());
    repository.reload_if_changed(now).unwrap();
    let parent = repository.get_by_id(parent_id).unwrap().unwrap();
    assert_eq!(parent.get_orig_status().unwrap(), Status::Pending);
    assert_eq!(parent.get_pending_until().unwrap(), expected_until);
    let child = repository.get_by_id(child_id).unwrap().unwrap();
    assert_eq!(child.get_orig_status().unwrap(), Status::Todo);
}

#[test]
fn recurring_session_handoff_predicts_the_same_total_that_completion_records() {
    use crate::entity::task::DurationStatistics;
    let now = Local.with_ymd_and_hms(2026, 9, 5, 19, 0, 0).unwrap();
    let fixture = WebReadServiceFixture::new();
    let source = TaskHandle::with_identity("routine", Uuid::new_v4(), now).unwrap();
    source.set_repetition_interval_days_opt(Some(1)).unwrap();
    source
        .set_duration_statistics(DurationStatistics::new(2, 2_100.0, 480.0_f64.powi(2)).unwrap())
        .unwrap();
    let body_id = Uuid::new_v4();
    let body = source
        .create_child(TaskAttr::with_identity("occurrence", body_id, now))
        .unwrap();
    body.set_estimated_work_seconds(1_200).unwrap();
    let child_id = Uuid::new_v4();
    let child = body
        .create_child(TaskAttr::with_identity("step", child_id, now))
        .unwrap();
    child.set_estimated_work_seconds(600).unwrap();
    assert_eq!(
        crate::application::task_use_case::estimate_success_percentage(&child).unwrap(),
        None
    );
    let source_id = source.get_id().unwrap();
    let mut repository = TaskRepository::new(fixture.storage.to_str().unwrap());
    repository.sync_clock(now).unwrap();
    repository.load().unwrap();
    repository.start_new_project(source).unwrap();
    repository.save().unwrap();

    let mut service = WebService::new(fixture.storage.clone(), fixture.config());
    let request = |id: Uuid, seconds: i64, end: chrono::DateTime<Local>| CompleteSessionRequest {
        task_id: id.to_string(),
        started_at_epoch_ms: end.timestamp_millis() - seconds * 1_000,
        ended_at_epoch_ms: None,
        expected_actual_work_seconds: 0,
        record_elapsed_seconds: true,
    };
    let next = service
        .complete_session_at(now, request(child_id, 1_500, now))
        .unwrap()
        .data
        .unwrap();
    assert_eq!(next.task_id, body_id.to_string());
    assert_eq!(next.estimate_success_percentage, Some(89));
    let body_id_text = body_id.to_string();
    let daily = service.list_tasks_at(now, now.date_naive()).unwrap();
    assert!(daily
        .data
        .iter()
        .any(|row| row.task.task_id.as_deref() == Some(&body_id_text)
            && row.task.estimate_success_percentage == Some(89)
            && row.task.duration_stddev_seconds == Some(480)));
    let all = service.list_all_tasks_at(now, None).unwrap();
    assert!(all
        .data
        .rows
        .iter()
        .any(|row| row.task.task_id.as_deref() == Some(&body_id_text)
            && row.task.estimate_success_percentage == Some(89)
            && row.task.duration_stddev_seconds == Some(480)));
    let load = service.load_band_at(now).unwrap();
    assert_eq!(
        load.data.routine_load.rows[0].duration_stddev_seconds,
        Some(480)
    );
    let automatic = service.auto_session_at(now).unwrap().data.unwrap();
    assert_eq!(automatic.task_id, body_id_text);
    assert_eq!(automatic.estimate_success_percentage, Some(89));

    let end = now + Duration::minutes(20);
    service
        .complete_session_at(end, request(body_id, 1_200, end))
        .unwrap();
    let mut repository = TaskRepository::new(fixture.storage.to_str().unwrap());
    repository.sync_clock(end).unwrap();
    repository.load().unwrap();
    let statistics = repository
        .get_by_id(source_id)
        .unwrap()
        .unwrap()
        .duration_statistics()
        .unwrap();
    // The former two samples averaged 2100 seconds; a new sample of 2700 yields 2300.
    assert_eq!(statistics.values().0, 3);
    assert_eq!(statistics.values().1, 2_300.0);
}

#[path = "web_offline_contract_tests.rs"]
mod offline;

#[path = "web_repetition_skip_contract_tests.rs"]
mod repetition_skip;

#[path = "web_repetition_pending_contract_tests.rs"]
mod repetition_pending;

#[test]
fn rho_historyは当日の分割予定を一度だけ数え設定の終端と拘束分を返す() {
    let observed = Local.with_ymd_and_hms(2026, 9, 5, 6, 0, 0).unwrap();
    let fixture = WebReadServiceFixture::new();
    fixture.seed_task_split_by_fixed_blocker(observed);
    let before = fixture.persisted_bytes();
    let mut service = WebService::new(fixture.storage.clone(), fixture.config());

    let history = service
        .rho_history_at(observed, observed.date_naive())
        .unwrap();
    assert!(history.today);
    assert_eq!(
        (history.one, history.repeat, history.unfinished_count),
        (3660, 0, 2)
    );
    assert_eq!(
        history
            .forecast
            .iter()
            .map(|segment| segment.work)
            .sum::<i64>(),
        3660
    );
    assert_eq!(history.forecast.len(), 3);
    assert_eq!(history.start, observed.timestamp());
    assert_eq!(history.end - history.start, 20 * 3600);
    assert_eq!(history.free_minutes.len(), 20 * 60);
    assert!(history.free_minutes[..14 * 60].iter().all(|free| *free));
    assert!(history.free_minutes[14 * 60..15 * 60]
        .iter()
        .all(|free| !free));
    assert!(history.free_minutes[15 * 60..].iter().all(|free| *free));
    assert_eq!(fixture.persisted_bytes(), before);
}

#[test]
fn rho_historyは固定の繰返子を反復に含め終端後完了も元の論理日に含める() {
    let today = NaiveDate::from_ymd_opt(2026, 9, 5).unwrap();
    let observed = Local.with_ymd_and_hms(2026, 9, 5, 20, 0, 0).unwrap();
    let fixture = WebReadServiceFixture::new();
    let id = fixture.seed_fixed_repetition_task(observed);
    let mut service = WebService::new(fixture.storage.clone(), fixture.config());
    let history = service.rho_history_at(observed, today).unwrap();
    assert_eq!(history.repeat, 600);
    let late = Local.with_ymd_and_hms(2026, 9, 6, 2, 10, 0).unwrap();
    service
        .complete_session_at(
            late,
            CompleteSessionRequest {
                task_id: id.to_string(),
                started_at_epoch_ms: (late - Duration::minutes(1)).timestamp_millis(),
                ended_at_epoch_ms: None,
                expected_actual_work_seconds: 0,
                record_elapsed_seconds: false,
            },
        )
        .unwrap();
    let past = service
        .rho_history_at(late + Duration::hours(6), today)
        .unwrap();
    assert!(!past.today);
    assert_eq!((past.one, past.repeat, past.unfinished_count), (0, 0, 0));
    assert_eq!(past.completed.len(), 1);
    let task = &past.completed[0];
    assert!(task.repetitive);
    assert_eq!(
        (task.end, task.estimate, task.actual),
        (late.timestamp(), 600, 0)
    );
    assert!(task.end > past.end);
    assert!(matches!(
        service.rho_history_at(observed, today + Duration::days(28)),
        Err(WebReadError::Application(
            crate::application::task_use_case::ApplicationError::InvalidInput {
                field: "logical_date",
                ..
            }
        ))
    ));
}

#[test]
fn rho_historyは未来の反復発生を含め二十八日範囲を検証する() {
    let now = Local.with_ymd_and_hms(2026, 9, 5, 8, 0, 0).unwrap();
    let fixture = WebReadServiceFixture::new();
    fixture.seed_repetition_task(now);
    let before = fixture.persisted_bytes();
    let mut service = WebService::new(fixture.storage.clone(), fixture.config());
    for offset in [7, 14, 21] {
        let history = service
            .rho_history_at(now, now.date_naive() + Duration::days(offset))
            .unwrap();
        assert!(!history.today);
        assert_eq!(history.last_selectable_date, "2026-10-02");
        assert_eq!(
            (history.one, history.repeat, history.unfinished_count),
            (0, 600, 1)
        );
        assert_eq!(
            history
                .forecast
                .iter()
                .map(|segment| segment.work)
                .sum::<i64>(),
            600
        );
        assert!(history.forecast.iter().all(|segment| segment.repetitive));
    }
    let limit = service
        .rho_history_at(now, now.date_naive() + Duration::days(27))
        .unwrap();
    assert_eq!(limit.last_selectable_date, "2026-10-02");
    assert!(service
        .rho_history_at(now, now.date_naive() + Duration::days(28))
        .is_err());
    assert_eq!(fixture.persisted_bytes(), before);
}

#[test]
fn rho_historyは固定予約の作業量を論理日境界で配賦する() {
    let now = Local.with_ymd_and_hms(2026, 9, 5, 8, 0, 0).unwrap();
    let fixture = WebReadServiceFixture::new();
    let task = TaskHandle::with_identity("cross boundary allocation", Uuid::new_v4(), now).unwrap();
    let id = task.get_id().unwrap().to_string();
    task.set_estimated_work_seconds(3600).unwrap();
    task.set_actual_work_seconds(2400).unwrap();
    let start = Local.with_ymd_and_hms(2026, 9, 6, 5, 30, 0).unwrap();
    task.set_start_time(start).unwrap();
    task.set_deadline_time_opt(Some(start + Duration::hours(1)))
        .unwrap();
    task.set_fixed_start(true).unwrap();
    let mut repository = TaskRepository::new(fixture.storage.to_str().unwrap());
    repository.sync_clock(now).unwrap();
    repository.load().unwrap();
    repository.start_new_project(task).unwrap();
    repository.save().unwrap();
    let mut service = WebService::new(fixture.storage.clone(), fixture.config());
    let current = service.rho_history_at(now, now.date_naive()).unwrap();
    assert_eq!(current.one, 1200);
    assert!(current
        .forecast
        .iter()
        .all(|segment| segment.start > current.end));
    let future = service
        .rho_history_at(now, now.date_naive().succ_opt().unwrap())
        .unwrap();
    assert_eq!(future.one, 600);
    assert_eq!(future.unfinished_count, 1);
    assert_eq!(future.forecast.len(), 1);
    assert_eq!(future.forecast[0].start, future.start);
    assert_eq!(future.forecast[0].end - future.forecast[0].start, 1800);
    assert_eq!(future.forecast[0].work, 600);
    let saved = service.prepare_offline_at(now, &[]).unwrap();
    for (date, expected) in [
        (now.date_naive(), current),
        (now.date_naive().succ_opt().unwrap(), future),
    ] {
        let day = &saved.rho_days[&date];
        assert_eq!(*day, expected);
        assert_eq!(day.tasks[&id].work, expected.one);
        assert_eq!(day.tasks[&id].segments, [0]);
    }
}

#[test]
fn 現在の開始設定は17時間容量とsnapshotと過去完了とrhoの再分類に一致する() {
    let fixture = WebReadServiceFixture::new();
    fs::write(
        &fixture.busy_time_slots,
        weekly_busy_time_slots_yaml(|_| &[("00:00", 60), ("18:00", 359)]),
    )
    .unwrap();
    let now = Local
        .with_ymd_and_hms(2030, 1, 12, 12, 0, 0)
        .single()
        .unwrap();
    let completed = Local
        .with_ymd_and_hms(2030, 1, 11, 3, 0, 0)
        .single()
        .unwrap();
    let root = TaskHandle::with_identity("completed boundary contract", Uuid::new_v4(), completed)
        .unwrap();
    root.set_actual_work_seconds(120).unwrap();
    root.set_end_time_opt(Some(completed)).unwrap();
    root.set_orig_status(Status::Done).unwrap();
    let mut repository = TaskRepository::new(fixture.storage.to_str().unwrap());
    repository.sync_clock(now).unwrap();
    repository.load().unwrap();
    repository.start_new_project(root).unwrap();
    repository.save().unwrap();
    let selected = completed.date_naive();
    for (hour, offset, expected_rows) in [(6, 30, 0), (1, -360, 1), (6, 30, 0)] {
        let config = SchronuConfig {
            start_of_day_time: NaiveTime::from_hms_opt(hour, 0, 0).unwrap(),
            end_of_day_offset_minutes: offset,
            ..fixture.config()
        };
        let mut service = WebService::new(fixture.storage.clone(), config);
        let snapshot = service.bootstrap_at(now).unwrap();
        assert_eq!(snapshot.start_of_day_minutes, hour as u16 * 60);
        let report = service.list_completed_tasks_at(now, selected).unwrap();
        assert_eq!(report.data.rows.len(), expected_rows);
        let history = service.rho_history_at(now, selected).unwrap();
        assert_eq!(history.completed.len(), expected_rows);
        let expected_start = Local
            .with_ymd_and_hms(2030, 1, 11, hour, 0, 0)
            .single()
            .unwrap();
        assert_eq!(history.start, expected_start.timestamp());
        if hour == 1 {
            assert_eq!(history.free_minutes.len(), 17 * 60);
            assert!(history.free_minutes.iter().all(|minute| *minute));
            assert_eq!(report.data.available_seconds, 17 * 60 * 60);
        }
    }
}
