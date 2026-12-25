use super::web_service::{
    build_all_task_rows, build_auto_session_dto, build_band_days, build_scheduled_task_rows,
    DeadlineDisplayKind, DeferModeDto, ScheduledTaskRowDto, TaskDisplayKind,
};
use crate::adapter::gateway::free_time_manager::FreeTimeManager;
use crate::application::daily_capacity::END_OF_DAY_OFFSET_MINUTES;
use crate::application::schedule_use_case::{ScheduleOccurrenceKey, ScheduledTaskView};
use crate::application::task_use_case::get_task;
use crate::entity::task::{Status, TaskAttr, TaskHandle};
use crate::test_support::{TestFreeTimeManager, TestTaskRepository};
use chrono::{DateTime, Duration, Local, NaiveDate, TimeZone};
use uuid::Uuid;

fn scheduled_task_rows(
    repository: &TestTaskRepository,
    schedule: &[ScheduledTaskView],
    logical_date: NaiveDate,
    now: DateTime<Local>,
) -> Vec<ScheduledTaskRowDto> {
    build_scheduled_task_rows(
        repository,
        &mut FreeTimeManager::new(),
        schedule,
        logical_date,
        now,
        END_OF_DAY_OFFSET_MINUTES,
    )
    .unwrap()
}

#[test]
fn daily_and_all_rows_preserve_original_pending_until_for_session_start() {
    use crate::application::schedule_use_case::get_schedule;

    let now = Local.with_ymd_and_hms(2026, 12, 30, 12, 0, 0).unwrap();
    let until = Local.with_ymd_and_hms(2027, 1, 1, 1, 0, 0).unwrap();
    let task = TaskHandle::with_identity("pending metadata contract", Uuid::new_v4(), now).unwrap();
    task.set_estimated_work_seconds(600).unwrap();
    task.set_orig_status(Status::Pending).unwrap();
    task.set_pending_until(until).unwrap();
    let repository = TestTaskRepository::new(vec![task], now);
    let schedule = get_schedule(&repository).unwrap();
    let daily = scheduled_task_rows(
        &repository,
        &schedule,
        NaiveDate::from_ymd_opt(2026, 12, 31).unwrap(),
        now,
    );
    let all = build_all_task_rows(&repository, &schedule, now).unwrap();
    assert!(!daily.is_empty());
    assert!(!all.is_empty());
    for task in daily
        .iter()
        .map(|row| &row.task)
        .chain(all.iter().map(|row| &row.task))
    {
        assert_eq!(task.pending_until_epoch_ms, Some(until.timestamp_millis()));
    }
}

#[test]
fn cli_and_web_place_zero_work_tasks_after_preceding_work() {
    use super::renderer::{DisplayModel, TaskListRow};
    use super::view::{build_show_all_tasks_display_with_config, TaskListDisplayOrder};
    use crate::adapter::gateway::schronu_config::SchronuConfig;
    use crate::application::schedule_use_case::get_schedule;

    let now = Local.with_ymd_and_hms(2026, 9, 5, 9, 0, 0).unwrap();
    let tasks = [
        ("preceding", 90 * 60, 0, 3),
        ("zero-first", 600, 600, 2),
        ("zero-second", 0, 0, 1),
    ]
    .into_iter()
    .map(|(name, estimate, actual, priority)| {
        let task = crate::test_support::new_task_handle_at(name, now).unwrap();
        task.set_start_time(now).unwrap();
        task.set_estimated_work_seconds(estimate).unwrap();
        task.set_actual_work_seconds(actual).unwrap();
        task.set_priority(priority).unwrap();
        task
    })
    .collect::<Vec<_>>();
    let ids = tasks
        .iter()
        .map(|task| task.get_id().unwrap())
        .collect::<Vec<_>>();
    let mut repository = TestTaskRepository::new(tasks, now);
    let schedule = get_schedule(&repository).unwrap();
    let web_rows = scheduled_task_rows(&repository, &schedule, now.date_naive(), now);
    let mut free_time = TestFreeTimeManager::new(600);
    let cli = build_show_all_tasks_display_with_config(
        &mut None,
        &mut repository,
        &mut free_time,
        &None,
        TaskListDisplayOrder::ScheduledStartDesc,
        &SchronuConfig::default(),
    )
    .unwrap();
    let DisplayModel::Sequence(models) = cli else {
        panic!("expected CLI sequence")
    };
    let DisplayModel::TaskList(list) = &models[0] else {
        panic!("expected CLI task list")
    };
    let cli_rows = list
        .rows
        .iter()
        .filter_map(|row| match row {
            TaskListRow::Task(task) => Some(task),
            _ => None,
        })
        .collect::<Vec<_>>();
    assert_eq!(cli_rows.len(), 3);
    assert_eq!(web_rows.len(), 3);
    let end = now + Duration::minutes(90);
    for id in &ids[1..] {
        let cli_row = cli_rows.iter().find(|row| row.task_id == *id).unwrap();
        assert_eq!(cli_row.scheduled_start, end);
        assert_eq!(cli_row.scheduled_end, end);
        assert_eq!(cli_row.estimated_minutes, 0);
        let id = id.hyphenated().to_string();
        let web_row = web_rows
            .iter()
            .find(|row| row.task.task_id.as_ref() == Some(&id))
            .unwrap();
        assert_eq!(web_row.schedule_start_epoch_ms, end.timestamp_millis());
        assert_eq!(web_row.schedule_end_epoch_ms, end.timestamp_millis());
        assert_eq!(
            web_row.task.estimated_work_seconds,
            web_row.task.actual_work_seconds
        );
    }
}

#[test]
fn projected_occurrenceはread_onlyの一覧rowを構築する() {
    let start = Local.with_ymd_and_hms(2026, 9, 5, 7, 0, 0).unwrap();
    let source_task_id = Uuid::from_u128(901);
    let task = TaskHandle::with_identity("projected", source_task_id, start).unwrap();
    task.set_fixed_start(true).unwrap();
    let repository = TestTaskRepository::new(vec![task.clone()], start);
    let schedule = [ScheduledTaskView {
        logical_date_time_policy: crate::entity::datetime::LogicalDateTimePolicy::new(
            crate::entity::datetime::DEFAULT_END_OF_DAY_OFFSET_MINUTES,
        ),
        occurrence: ScheduleOccurrenceKey::Projected {
            source_task_id,
            deadline: start + Duration::days(3),
        },
        task: get_task(&repository, source_task_id)
            .unwrap()
            .unwrap()
            .into(),
        first_available_time: start,
        scheduled_start: start,
        scheduled_end: start + Duration::minutes(10),
        scheduled_work_seconds: 600,
        total_work_seconds: 600,
        rank: 0,
    }];

    let scheduled_rows = scheduled_task_rows(&repository, &schedule, start.date_naive(), start);
    let all_rows = build_all_task_rows(&repository, &schedule, start).unwrap();

    assert_eq!(scheduled_rows.len(), 1);
    assert_eq!(all_rows.len(), 1);
    assert!(scheduled_rows[0].task.task_id.is_none());
    assert!(scheduled_rows[0].defer_plan.is_none());
    assert_eq!(scheduled_rows[0].task.actual_work_seconds, 0);
    let expected_source_task_id = source_task_id.hyphenated().to_string();
    assert!(matches!(
        scheduled_rows[0].occurrence,
        super::web_service::ScheduleOccurrenceDto::Projected { ref source_task_id, .. }
            if source_task_id == &expected_source_task_id
    ));
    assert!(all_rows[0].task.task_id.is_none());
    assert_eq!(
        scheduled_rows[0].task_display_kind,
        TaskDisplayKind::Repetitive
    );
    assert_eq!(all_rows[0].task_display_kind, TaskDisplayKind::Repetitive);
}

#[test]
fn listは指定logical_dateだけを開始時刻のstable昇順でsegment単位に返す() {
    let date = NaiveDate::from_ymd_opt(2026, 9, 5).unwrap();
    let day_start = Local.with_ymd_and_hms(2026, 9, 5, 6, 0, 0).unwrap();
    let first_id = Uuid::from_u128(1);
    let second_id = Uuid::from_u128(2);
    let first_handle = TaskHandle::with_identity("first", first_id, day_start).unwrap();
    let second_handle = TaskHandle::with_identity("second", second_id, day_start).unwrap();
    second_handle.create_as_last_child(crate::test_support::new_task_attr_at("child", day_start));
    let repository = TestTaskRepository::new(vec![first_handle, second_handle.clone()], day_start);
    let first = get_task(&repository, first_id).unwrap().unwrap();
    let second = get_task(&repository, second_id).unwrap().unwrap();
    let schedule = vec![
        ScheduledTaskView {
            logical_date_time_policy: crate::entity::datetime::LogicalDateTimePolicy::new(
                crate::entity::datetime::DEFAULT_END_OF_DAY_OFFSET_MINUTES,
            ),
            occurrence: ScheduleOccurrenceKey::Actual { task_id: first_id },
            task: first.clone().into(),
            first_available_time: day_start - Duration::minutes(1),
            scheduled_start: day_start - Duration::minutes(1),
            scheduled_end: day_start,
            scheduled_work_seconds: 60,
            total_work_seconds: 1_200,
            rank: 0,
        },
        ScheduledTaskView {
            logical_date_time_policy: crate::entity::datetime::LogicalDateTimePolicy::new(
                crate::entity::datetime::DEFAULT_END_OF_DAY_OFFSET_MINUTES,
            ),
            occurrence: ScheduleOccurrenceKey::Actual { task_id: first_id },
            task: first.clone().into(),
            first_available_time: day_start,
            scheduled_start: day_start + Duration::hours(3),
            scheduled_end: day_start + Duration::hours(3) + Duration::seconds(600),
            scheduled_work_seconds: 600,
            total_work_seconds: 1_200,
            rank: 0,
        },
        ScheduledTaskView {
            logical_date_time_policy: crate::entity::datetime::LogicalDateTimePolicy::new(
                crate::entity::datetime::DEFAULT_END_OF_DAY_OFFSET_MINUTES,
            ),
            occurrence: ScheduleOccurrenceKey::Actual { task_id: second_id },
            task: second.into(),
            first_available_time: day_start,
            scheduled_start: day_start + Duration::hours(1),
            scheduled_end: day_start + Duration::hours(1) + Duration::seconds(900),
            scheduled_work_seconds: 900,
            total_work_seconds: 900,
            rank: 0,
        },
        ScheduledTaskView {
            logical_date_time_policy: crate::entity::datetime::LogicalDateTimePolicy::new(
                crate::entity::datetime::DEFAULT_END_OF_DAY_OFFSET_MINUTES,
            ),
            occurrence: ScheduleOccurrenceKey::Actual { task_id: first_id },
            task: first.clone().into(),
            first_available_time: day_start,
            scheduled_start: day_start + Duration::hours(1),
            scheduled_end: day_start + Duration::hours(1) + Duration::seconds(300),
            scheduled_work_seconds: 300,
            total_work_seconds: 1_200,
            rank: 0,
        },
        ScheduledTaskView {
            logical_date_time_policy: crate::entity::datetime::LogicalDateTimePolicy::new(
                crate::entity::datetime::DEFAULT_END_OF_DAY_OFFSET_MINUTES,
            ),
            occurrence: ScheduleOccurrenceKey::Actual { task_id: first_id },
            task: first.into(),
            first_available_time: day_start,
            scheduled_start: day_start + Duration::days(1),
            scheduled_end: day_start + Duration::days(1) + Duration::seconds(300),
            scheduled_work_seconds: 300,
            total_work_seconds: 1_200,
            rank: 0,
        },
    ];

    let rows = scheduled_task_rows(&repository, &schedule, date, day_start);
    let all_rows = build_all_task_rows(&repository, &schedule, day_start).unwrap();

    for row in &rows {
        assert_eq!(
            row.task.start_time_epoch_ms,
            Some(day_start.timestamp_millis())
        );
    }
    for row in &all_rows {
        assert_eq!(
            row.task.start_time_epoch_ms,
            Some(day_start.timestamp_millis())
        );
    }
    assert_eq!(rows.len(), 3);
    assert_eq!(
        rows[0].task.task_id,
        Some(second_id.hyphenated().to_string())
    );
    assert_eq!(
        rows[1].task.task_id,
        Some(first_id.hyphenated().to_string())
    );
    assert_eq!(
        rows[2].task.task_id,
        Some(first_id.hyphenated().to_string())
    );
    assert_eq!(
        rows[0].schedule_start_epoch_ms,
        rows[1].schedule_start_epoch_ms
    );
    assert_eq!(
        rows.iter()
            .map(|row| row.display_task_name.as_str())
            .collect::<Vec<_>>(),
        ["second", "<5/20>first", "<10/20>first"]
    );
    assert_eq!(
        all_rows
            .iter()
            .map(|row| row.display_task_name.as_str())
            .collect::<Vec<_>>(),
        [
            "<1/20>first",
            "<10/20>first",
            "second",
            "<5/20>first",
            "<5/20>first",
        ]
    );
}

#[test]
fn listのdtoはtask値とdeadlineとleaf判定を情報を落とさず返す() {
    let date = NaiveDate::from_ymd_opt(2026, 9, 5).unwrap();
    let start = Local.with_ymd_and_hms(2026, 9, 5, 8, 0, 0).unwrap();
    let task_id = Uuid::from_u128(3);
    let task_handle = TaskHandle::with_identity("DTO task", task_id, start).unwrap();
    task_handle.set_estimated_work_seconds(1_800).unwrap();
    task_handle.set_actual_work_seconds(300).unwrap();
    task_handle
        .set_deadline_time_opt(Some(start + Duration::hours(8)))
        .unwrap();
    let repository = TestTaskRepository::new(vec![task_handle], start);
    let task = get_task(&repository, task_id).unwrap().unwrap();
    let deadline = task.deadline_time.unwrap();

    let rows = scheduled_task_rows(
        &repository,
        &[ScheduledTaskView {
            logical_date_time_policy: crate::entity::datetime::LogicalDateTimePolicy::new(
                crate::entity::datetime::DEFAULT_END_OF_DAY_OFFSET_MINUTES,
            ),
            occurrence: ScheduleOccurrenceKey::Actual { task_id },
            task: task.into(),
            first_available_time: start,
            scheduled_start: start,
            scheduled_end: start + Duration::seconds(1_200),
            scheduled_work_seconds: 1_200,
            total_work_seconds: 1_200,
            rank: 0,
        }],
        date,
        start,
    );

    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].task.task_id, Some(task_id.hyphenated().to_string()));
    assert_eq!(rows[0].task.task_name, "DTO task");
    assert_eq!(rows[0].task.estimated_work_seconds, 1_800);
    assert_eq!(rows[0].task.actual_work_seconds, 300);
    assert_eq!(rows[0].schedule_start_epoch_ms, start.timestamp_millis());
    assert_eq!(
        rows[0].schedule_end_epoch_ms,
        (start + Duration::seconds(1_200)).timestamp_millis()
    );
    assert_eq!(rows[0].deadline_epoch_ms, Some(deadline.timestamp_millis()));
    assert_eq!(rows[0].deadline_label, "____-07:40");
    assert!(!rows[0].misses_deadline);
    assert!(rows[0].is_leaf);
    let defer_plan = rows[0].defer_plan.as_ref().unwrap();
    assert_eq!(defer_plan.mode, DeferModeDto::DeadlineLimited);
    assert_eq!(
        defer_plan.requested_pending_until_epoch_ms,
        Local
            .with_ymd_and_hms(2026, 9, 6, 6, 0, 0)
            .unwrap()
            .timestamp_millis()
    );
    assert_eq!(
        defer_plan.effective_pending_until_epoch_ms,
        Some(
            Local
                .with_ymd_and_hms(2026, 9, 5, 15, 25, 0)
                .unwrap()
                .timestamp_millis()
        )
    );

    let encoded = serde_json::to_string(&rows[0]).unwrap();
    let decoded = serde_json::from_str(&encoded).unwrap();
    assert_eq!(rows[0], decoded);
}

#[test]
fn listのdtoは予定終了が締切を過ぎる場合だけmisses_deadlineにする() {
    let date = NaiveDate::from_ymd_opt(2026, 9, 5).unwrap();
    let start = Local.with_ymd_and_hms(2026, 9, 5, 8, 0, 0).unwrap();
    let scheduled_end = start + Duration::hours(1);
    let cases = [
        (None, "____/__/__", false),
        (
            Some(scheduled_end + Duration::minutes(1)),
            "____-00:01",
            false,
        ),
        (Some(scheduled_end), "____-00:00", false),
        (
            Some(scheduled_end - Duration::minutes(1)),
            "+00:01____",
            true,
        ),
    ];
    let handles = cases
        .iter()
        .enumerate()
        .map(|(index, (deadline, _, _))| {
            let task = TaskHandle::with_identity(
                "deadline case",
                Uuid::from_u128(100 + index as u128),
                start,
            )
            .unwrap();
            task.set_deadline_time_opt(*deadline).unwrap();
            task
        })
        .collect::<Vec<_>>();
    let repository = TestTaskRepository::new(handles.clone(), start);
    let schedule = handles
        .iter()
        .map(|handle| ScheduledTaskView {
            logical_date_time_policy: crate::entity::datetime::LogicalDateTimePolicy::new(
                crate::entity::datetime::DEFAULT_END_OF_DAY_OFFSET_MINUTES,
            ),
            occurrence: ScheduleOccurrenceKey::Actual {
                task_id: handle.get_id().unwrap(),
            },
            task: get_task(&repository, handle.get_id().unwrap())
                .unwrap()
                .unwrap()
                .into(),
            first_available_time: start,
            scheduled_start: start,
            scheduled_end,
            scheduled_work_seconds: 3_600,
            total_work_seconds: 3_600,
            rank: 0,
        })
        .collect::<Vec<_>>();

    let rows = scheduled_task_rows(&repository, &schedule, date, start);

    for (row, (_, expected_label, expected_miss)) in rows.iter().zip(cases) {
        assert_eq!(row.deadline_label, expected_label);
        assert_eq!(row.misses_deadline, expected_miss);
    }
}

#[test]
fn listは固定・祖先から継承した繰返・単発を分類する() {
    let date = NaiveDate::from_ymd_opt(2026, 9, 5).unwrap();
    let start = Local.with_ymd_and_hms(2026, 9, 5, 8, 0, 0).unwrap();
    let fixed = TaskHandle::with_identity("fixed", Uuid::from_u128(201), start).unwrap();
    fixed.set_fixed_start(true).unwrap();
    let repetitive = TaskHandle::with_identity("repetitive", Uuid::from_u128(202), start).unwrap();
    repetitive
        .set_repetition_interval_days_opt(Some(7))
        .unwrap();
    let repetitive_child =
        repetitive.create_as_last_child(crate::test_support::new_task_attr_at("child", start));
    let plain = TaskHandle::with_identity("plain", Uuid::from_u128(203), start).unwrap();
    let ids = [
        fixed.get_id().unwrap(),
        repetitive_child.get_id().unwrap(),
        plain.get_id().unwrap(),
    ];
    let repository = TestTaskRepository::new(vec![fixed, repetitive, plain], start);
    let schedule = ids
        .into_iter()
        .enumerate()
        .map(|(index, id)| ScheduledTaskView {
            logical_date_time_policy: crate::entity::datetime::LogicalDateTimePolicy::new(
                crate::entity::datetime::DEFAULT_END_OF_DAY_OFFSET_MINUTES,
            ),
            occurrence: ScheduleOccurrenceKey::Actual { task_id: id },
            task: get_task(&repository, id).unwrap().unwrap().into(),
            first_available_time: start,
            scheduled_start: start + Duration::minutes(index as i64 * 10),
            scheduled_end: start + Duration::minutes(index as i64 * 10 + 5),
            scheduled_work_seconds: 300,
            total_work_seconds: 300,
            rank: 0,
        })
        .collect::<Vec<_>>();

    let rows = scheduled_task_rows(&repository, &schedule, date, start);

    assert_eq!(rows[0].task_display_kind, TaskDisplayKind::Fixed);
    assert_eq!(rows[1].task_display_kind, TaskDisplayKind::Repetitive);
    assert_eq!(rows[2].task_display_kind, TaskDisplayKind::NonRepetitive);
}

#[test]
fn listは締切なし・超過・当日・将来をlogical_date境界で分類する() {
    let date = NaiveDate::from_ymd_opt(2026, 9, 5).unwrap();
    let start = Local.with_ymd_and_hms(2026, 9, 5, 8, 0, 0).unwrap();
    let scheduled_end = start + Duration::hours(1);
    let next_logical_date_start = Local.with_ymd_and_hms(2026, 9, 6, 6, 0, 0).unwrap();
    let deadlines = [
        None,
        Some(scheduled_end - Duration::seconds(1)),
        Some(next_logical_date_start - Duration::seconds(1)),
        Some(next_logical_date_start),
    ];
    let handles = deadlines
        .iter()
        .enumerate()
        .map(|(index, deadline)| {
            let task = TaskHandle::with_identity(
                "deadline kind",
                Uuid::from_u128(210 + index as u128),
                start,
            )
            .unwrap();
            task.set_deadline_time_opt(*deadline).unwrap();
            task
        })
        .collect::<Vec<_>>();
    let repository = TestTaskRepository::new(handles.clone(), start);
    let schedule = handles
        .iter()
        .map(|handle| ScheduledTaskView {
            logical_date_time_policy: crate::entity::datetime::LogicalDateTimePolicy::new(
                crate::entity::datetime::DEFAULT_END_OF_DAY_OFFSET_MINUTES,
            ),
            occurrence: ScheduleOccurrenceKey::Actual {
                task_id: handle.get_id().unwrap(),
            },
            task: get_task(&repository, handle.get_id().unwrap())
                .unwrap()
                .unwrap()
                .into(),
            first_available_time: start,
            scheduled_start: start,
            scheduled_end,
            scheduled_work_seconds: 3_600,
            total_work_seconds: 3_600,
            rank: 0,
        })
        .collect::<Vec<_>>();

    let rows = scheduled_task_rows(&repository, &schedule, date, start);

    assert_eq!(rows[0].deadline_display_kind, DeadlineDisplayKind::None);
    assert_eq!(rows[1].deadline_display_kind, DeadlineDisplayKind::Overrun);
    assert_eq!(rows[2].deadline_display_kind, DeadlineDisplayKind::Today);
    assert_eq!(rows[3].deadline_display_kind, DeadlineDisplayKind::Future);
}

#[test]
fn listのleaf判定はtask_treeの子ではなくschedule_rank_0だけを採用する() {
    let date = NaiveDate::from_ymd_opt(2026, 9, 5).unwrap();
    let start = Local.with_ymd_and_hms(2026, 9, 5, 8, 0, 0).unwrap();
    let rank_zero_id = Uuid::from_u128(30);
    let rank_one_id = Uuid::from_u128(31);
    let rank_zero_handle = TaskHandle::with_identity("rank zero", rank_zero_id, start).unwrap();
    let completed_child = rank_zero_handle.create_as_last_child(
        crate::test_support::new_task_attr_at("completed child", start),
    );
    completed_child.set_orig_status(Status::Done).unwrap();
    let rank_one_handle = TaskHandle::with_identity("rank one", rank_one_id, start).unwrap();
    let repository = TestTaskRepository::new(
        vec![rank_zero_handle.clone(), rank_one_handle.clone()],
        start,
    );
    let rank_zero_task = get_task(&repository, rank_zero_id).unwrap().unwrap();
    let rank_one_task = get_task(&repository, rank_one_id).unwrap().unwrap();

    assert!(!rank_zero_task.child_ids.is_empty());
    assert!(rank_one_task.child_ids.is_empty());

    let rows = scheduled_task_rows(
        &repository,
        &[
            ScheduledTaskView {
                logical_date_time_policy: crate::entity::datetime::LogicalDateTimePolicy::new(
                    crate::entity::datetime::DEFAULT_END_OF_DAY_OFFSET_MINUTES,
                ),
                occurrence: ScheduleOccurrenceKey::Actual {
                    task_id: rank_zero_id,
                },
                task: rank_zero_task.into(),
                first_available_time: start,
                scheduled_start: start,
                scheduled_end: start + Duration::minutes(10),
                scheduled_work_seconds: 600,
                total_work_seconds: 600,
                rank: 0,
            },
            ScheduledTaskView {
                logical_date_time_policy: crate::entity::datetime::LogicalDateTimePolicy::new(
                    crate::entity::datetime::DEFAULT_END_OF_DAY_OFFSET_MINUTES,
                ),
                occurrence: ScheduleOccurrenceKey::Actual {
                    task_id: rank_one_id,
                },
                task: rank_one_task.into(),
                first_available_time: start,
                scheduled_start: start + Duration::minutes(10),
                scheduled_end: start + Duration::minutes(20),
                scheduled_work_seconds: 600,
                total_work_seconds: 600,
                rank: 1,
            },
        ],
        date,
        start,
    );

    assert!(rows[0].is_leaf);
    assert!(!rows[1].is_leaf);
}

#[test]
fn 負荷は空日で累積を進めず前倒し可能量へtask見積値を使う() {
    let operation_now = Local.with_ymd_and_hms(2026, 9, 5, 8, 0, 0).unwrap();
    let first_id = Uuid::from_u128(401);
    let adjustable_id = Uuid::from_u128(402);
    let first = TaskHandle::with_identity("first load", first_id, operation_now).unwrap();
    first.set_estimated_work_seconds(600).unwrap();
    let adjustable =
        TaskHandle::with_identity("adjustable load", adjustable_id, operation_now).unwrap();
    adjustable.set_estimated_work_seconds(3_600).unwrap();
    let repository = TestTaskRepository::new(vec![first, adjustable], operation_now);
    let first_view = get_task(&repository, first_id).unwrap().unwrap();
    let adjustable_view = get_task(&repository, adjustable_id).unwrap().unwrap();
    let schedule = vec![
        ScheduledTaskView {
            logical_date_time_policy: crate::entity::datetime::LogicalDateTimePolicy::new(
                crate::entity::datetime::DEFAULT_END_OF_DAY_OFFSET_MINUTES,
            ),
            occurrence: ScheduleOccurrenceKey::Actual { task_id: first_id },
            task: first_view.into(),
            first_available_time: operation_now,
            scheduled_start: operation_now,
            scheduled_end: operation_now + Duration::minutes(10),
            scheduled_work_seconds: 600,
            total_work_seconds: 600,
            rank: 0,
        },
        ScheduledTaskView {
            logical_date_time_policy: crate::entity::datetime::LogicalDateTimePolicy::new(
                crate::entity::datetime::DEFAULT_END_OF_DAY_OFFSET_MINUTES,
            ),
            occurrence: ScheduleOccurrenceKey::Actual {
                task_id: adjustable_id,
            },
            task: adjustable_view.into(),
            first_available_time: operation_now,
            scheduled_start: operation_now + Duration::days(2),
            scheduled_end: operation_now + Duration::days(2) + Duration::minutes(30),
            scheduled_work_seconds: 1_800,
            total_work_seconds: 3_600,
            rank: 0,
        },
    ];
    let mut free_time = TestFreeTimeManager::new(60);

    let rows = build_band_days(&repository, &mut free_time, &schedule, operation_now, 120).unwrap();

    assert_eq!(rows.len(), 14);
    assert_eq!(rows[0].accumulated_free_diff_seconds, -50 * 60);
    assert_eq!(rows[1].accumulated_free_diff_seconds, -50 * 60);
    assert_eq!(rows[2].accumulated_free_diff_seconds, -80 * 60);
    assert_eq!(rows[2].durations.non_repetitive_seconds, 30 * 60);
}

#[test]
fn 負荷は遅延したprojected回の見積をoccurrence単位で前倒し可能量へ数える() {
    let operation_now = Local.with_ymd_and_hms(2026, 9, 5, 8, 0, 0).unwrap();
    let first_id = Uuid::from_u128(403);
    let source_task_id = Uuid::from_u128(404);
    let first = TaskHandle::with_identity("first load", first_id, operation_now).unwrap();
    first.set_estimated_work_seconds(600).unwrap();
    let source =
        TaskHandle::with_identity("projected load", source_task_id, operation_now).unwrap();
    source.set_estimated_work_seconds(3_600).unwrap();
    let repository = TestTaskRepository::new(vec![first, source], operation_now);
    let first_view = get_task(&repository, first_id).unwrap().unwrap();
    let projected_view = get_task(&repository, source_task_id).unwrap().unwrap();
    let occurrence = ScheduleOccurrenceKey::Projected {
        source_task_id,
        deadline: operation_now + Duration::days(3),
    };
    let delayed_start = operation_now + Duration::days(2);
    let schedule = vec![
        ScheduledTaskView {
            logical_date_time_policy: crate::entity::datetime::LogicalDateTimePolicy::new(
                crate::entity::datetime::DEFAULT_END_OF_DAY_OFFSET_MINUTES,
            ),
            occurrence: ScheduleOccurrenceKey::Actual { task_id: first_id },
            task: first_view.into(),
            first_available_time: operation_now,
            scheduled_start: operation_now,
            scheduled_end: operation_now + Duration::minutes(10),
            scheduled_work_seconds: 600,
            total_work_seconds: 600,
            rank: 0,
        },
        ScheduledTaskView {
            logical_date_time_policy: crate::entity::datetime::LogicalDateTimePolicy::new(
                crate::entity::datetime::DEFAULT_END_OF_DAY_OFFSET_MINUTES,
            ),
            occurrence,
            task: projected_view.clone().into(),
            first_available_time: operation_now,
            scheduled_start: delayed_start,
            scheduled_end: delayed_start + Duration::minutes(30),
            scheduled_work_seconds: 1_800,
            total_work_seconds: 3_600,
            rank: 0,
        },
        ScheduledTaskView {
            logical_date_time_policy: crate::entity::datetime::LogicalDateTimePolicy::new(
                crate::entity::datetime::DEFAULT_END_OF_DAY_OFFSET_MINUTES,
            ),
            occurrence,
            task: projected_view.into(),
            first_available_time: operation_now,
            scheduled_start: delayed_start + Duration::minutes(30),
            scheduled_end: delayed_start + Duration::hours(1),
            scheduled_work_seconds: 1_800,
            total_work_seconds: 3_600,
            rank: 0,
        },
    ];

    let rows = build_band_days(
        &repository,
        &mut TestFreeTimeManager::new(120),
        &schedule,
        operation_now,
        120,
    )
    .unwrap();

    assert_eq!(rows[0].accumulated_free_diff_seconds, -6_600);
    assert_eq!(rows[1].accumulated_free_diff_seconds, -6_600);
    assert_eq!(rows[2].accumulated_free_diff_seconds, -7_200);
    assert_eq!(rows[2].durations.repetitive_seconds, 3_600);
}

#[test]
fn 負荷は06時境界とend_of_day_offsetで当日経過を計算する() {
    let before_boundary = Local.with_ymd_and_hms(2026, 9, 5, 5, 59, 0).unwrap();
    let at_boundary = Local.with_ymd_and_hms(2026, 9, 5, 6, 0, 0).unwrap();
    let repository = TestTaskRepository::new(vec![], before_boundary);
    let mut free_time = TestFreeTimeManager::new(600);

    let before_rows =
        build_band_days(&repository, &mut free_time, &[], before_boundary, 120).unwrap();
    let at_rows = build_band_days(
        &TestTaskRepository::new(vec![], at_boundary),
        &mut free_time,
        &[],
        at_boundary,
        120,
    )
    .unwrap();

    assert_eq!(
        before_rows[0].logical_date,
        NaiveDate::from_ymd_opt(2026, 9, 4).unwrap()
    );
    assert_eq!(
        at_rows[0].logical_date,
        NaiveDate::from_ymd_opt(2026, 9, 5).unwrap()
    );

    let evening = Local.with_ymd_and_hms(2026, 9, 5, 20, 0, 0).unwrap();
    let evening_rows = build_band_days(
        &TestTaskRepository::new(vec![], evening),
        &mut TestFreeTimeManager::new(600),
        &[],
        evening,
        120,
    )
    .unwrap();
    assert_eq!(evening_rows[0].durations.unavailable_seconds, 840 * 60);
    assert_eq!(evening_rows[0].durations.elapsed_seconds, 240 * 60);
}

#[test]
fn 負荷は祖先から継承した繰返を単発から分離する() {
    let operation_now = Local.with_ymd_and_hms(2026, 9, 5, 8, 0, 0).unwrap();
    let parent = TaskHandle::with_identity("routine", Uuid::from_u128(410), operation_now).unwrap();
    parent.set_repetition_interval_days_opt(Some(7)).unwrap();
    let child = parent
        .create_child(TaskAttr::with_identity(
            "occurrence",
            Uuid::from_u128(411),
            operation_now,
        ))
        .unwrap();
    child.set_estimated_work_seconds(600).unwrap();
    let child_id = child.get_id().unwrap();
    let repository = TestTaskRepository::new(vec![parent], operation_now);
    let child_view = get_task(&repository, child_id).unwrap().unwrap();
    let schedule = [ScheduledTaskView {
        logical_date_time_policy: crate::entity::datetime::LogicalDateTimePolicy::new(
            crate::entity::datetime::DEFAULT_END_OF_DAY_OFFSET_MINUTES,
        ),
        occurrence: ScheduleOccurrenceKey::Actual { task_id: child_id },
        task: child_view.into(),
        first_available_time: operation_now,
        scheduled_start: operation_now,
        scheduled_end: operation_now + Duration::minutes(10),
        scheduled_work_seconds: 600,
        total_work_seconds: 600,
        rank: 0,
    }];

    let rows = build_band_days(
        &repository,
        &mut TestFreeTimeManager::new(600),
        &schedule,
        operation_now,
        120,
    )
    .unwrap();

    assert_eq!(rows[0].durations.repetitive_seconds, 600);
    assert_eq!(rows[0].durations.non_repetitive_seconds, 0);
}

#[test]
fn auto_sessionは候補をdtoで返しtask_treeを変更しない() {
    let now = Local.with_ymd_and_hms(2026, 9, 5, 12, 0, 0).unwrap();
    let task = TaskHandle::with_identity("auto task", Uuid::from_u128(4), now).unwrap();
    task.set_estimated_work_seconds(900).unwrap();
    task.set_actual_work_seconds(120).unwrap();
    let before = task.snapshot().unwrap();
    let task_id = task.get_id().unwrap();
    let mut repository = TestTaskRepository::new(vec![task.clone()], now);
    repository.set_highest_priority_leaf_task_id(Some(task_id));

    let dto = build_auto_session_dto(&mut repository).unwrap().unwrap();

    assert_eq!(dto.task_id, task_id.hyphenated().to_string());
    assert_eq!(dto.task_name, "auto task");
    assert_eq!(dto.start_time_epoch_ms, Some(now.timestamp_millis()));
    assert_eq!(dto.estimated_work_seconds, 900);
    assert_eq!(dto.actual_work_seconds, 120);
    assert_eq!(task.snapshot().unwrap(), before);
    assert_eq!(repository.save_count(), 0);
}

#[test]
fn auto_sessionは候補なしを正常なnoneとして返す() {
    let now = Local.with_ymd_and_hms(2026, 9, 5, 12, 0, 0).unwrap();
    let mut repository = TestTaskRepository::new(vec![], now);

    assert_eq!(build_auto_session_dto(&mut repository), Ok(None));
}

#[test]
fn 一覧の前倒し日数は保留解除と予測回の論理日差を使う() {
    let now = Local.with_ymd_and_hms(2026, 9, 5, 7, 0, 0).unwrap();
    let task_id = Uuid::from_u128(902);
    let task = TaskHandle::with_identity("advance contract", task_id, now).unwrap();
    let repository = TestTaskRepository::new(vec![task], now);
    for (projected, rank, other_side, start_offset, available_offset, scheduled_offset, expected) in [
        (false, 0, false, 0, 3, 7, 3),
        (false, 0, false, 1, 3, 7, 2),
        (false, 0, false, -3, 3, 7, 3),
        (false, 0, false, 0, 0, 7, 0),
        (false, 1, false, 0, 3, 7, 0),
        (false, 0, true, 0, 3, 7, 0),
        (true, 0, false, 0, 1, 3, 2),
        (true, 0, false, 0, 3, 1, 0),
    ] {
        let mut payload = crate::application::schedule_use_case::ScheduledTaskPayload::from(
            get_task(&repository, task_id).unwrap().unwrap(),
        );
        payload.start_time = now + Duration::days(start_offset);
        payload.is_on_other_side = other_side;
        let segment = ScheduledTaskView {
            logical_date_time_policy: crate::entity::datetime::LogicalDateTimePolicy::new(
                crate::entity::datetime::DEFAULT_END_OF_DAY_OFFSET_MINUTES,
            ),
            occurrence: if projected {
                ScheduleOccurrenceKey::Projected {
                    source_task_id: task_id,
                    deadline: now + Duration::days(10),
                }
            } else {
                ScheduleOccurrenceKey::Actual { task_id }
            },
            task: payload,
            first_available_time: now + Duration::days(available_offset),
            scheduled_start: now + Duration::days(scheduled_offset),
            scheduled_end: now + Duration::days(scheduled_offset) + Duration::minutes(10),
            scheduled_work_seconds: 600,
            total_work_seconds: 600,
            rank,
        };
        let schedule = [segment];
        let date = schedule[0].scheduled_start.date_naive();
        let daily = scheduled_task_rows(&repository, &schedule, date, now);
        let all = build_all_task_rows(&repository, &schedule, now).unwrap();
        for value in [
            serde_json::to_value(&daily[0]).unwrap(),
            serde_json::to_value(&all[0]).unwrap(),
        ] {
            assert_eq!(value["advanceable_days"], expected);
        }
    }
}

#[test]
fn 一覧の前倒し日数は午前6時を日付境界にする() {
    let now = Local.with_ymd_and_hms(2026, 9, 5, 7, 0, 0).unwrap();
    let task_id = Uuid::from_u128(903);
    let task = TaskHandle::with_identity("logical boundary contract", task_id, now).unwrap();
    let repository = TestTaskRepository::new(vec![task], now);
    for (minute, expected) in [(59, 0), (60, 1)] {
        let segment = ScheduledTaskView {
            logical_date_time_policy: crate::entity::datetime::LogicalDateTimePolicy::new(
                crate::entity::datetime::DEFAULT_END_OF_DAY_OFFSET_MINUTES,
            ),
            occurrence: ScheduleOccurrenceKey::Actual { task_id },
            task: get_task(&repository, task_id).unwrap().unwrap().into(),
            first_available_time: now + Duration::hours(22) + Duration::minutes(minute),
            scheduled_start: now + Duration::days(2),
            scheduled_end: now + Duration::days(2) + Duration::minutes(10),
            scheduled_work_seconds: 600,
            total_work_seconds: 600,
            rank: 0,
        };
        let schedule = [segment];
        let daily = scheduled_task_rows(
            &repository,
            &schedule,
            schedule[0].scheduled_start.date_naive(),
            now,
        );
        let all = build_all_task_rows(&repository, &schedule, now).unwrap();
        assert_eq!(daily[0].advanceable_days, expected);
        assert_eq!(all[0].advanceable_days, expected);
    }
}
